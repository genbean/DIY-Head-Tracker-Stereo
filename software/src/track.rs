//! Per-frame head tracking from the two lenses' landmarks: Recenter (building the head model),
//! the pose solve, and everything that keeps it steady and keeps it going:
//! - blinks hold the pose, and narrowed eyes (looking down) leave the eye points out
//!   ([`crate::blink`]);
//! - if one lens loses the face, the pose is solved from the other lens alone;
//! - the fit check allows for the face being nearer (errors in pixels grow as it comes closer);
//! - the head model picks up more points while tracking ([`regions::EXTRA`]), once each has
//!   been measured consistently, so a turned head still has enough visible points;
//! - when tracking is lost, it says why.
//!
//! The app's worker (`pipeline`) and the offline tools (`track_lab`) both run this.

use crate::align::Patch;
use crate::blink::{EyeGuard, EyeState, EYE_POINTS};
use crate::capture::GrayImage;
use crate::face::{regions, LandmarkResult};
use crate::geom::Pose;
use crate::imgproc::RotatedRect;
use crate::pose::{initial_pose, HeadModel, PoseSolver, ReferenceBuilder, Rig};
use nalgebra::Vector3;
use std::collections::HashMap;
use std::time::Instant;

#[derive(Clone, Copy, Debug)]
pub struct TrackOptions {
    /// Refine the right lens's points by patch alignment to the left lens.
    pub patch_refine: bool,
    pub pivot_depth_mm: f64,
    pub recenter_frames: usize,
    /// Start a Recenter by itself when there is no head model.
    pub auto_recenter: bool,
    /// Hold the pose through blinks; leave the eye points out while the eyes are narrowed.
    pub blink_guard: bool,
    /// Solve from one lens when the other has lost the face.
    pub one_lens: bool,
    /// Add points to the head model while tracking.
    pub grow_model: bool,
    /// Allow larger fit errors (in pixels) when the face is near.
    pub scaled_fit: bool,
    /// Give a lens that has lost the face a crop placed by the head pose (`Step::crops`).
    pub pose_crops: bool,
}

impl TrackOptions {
    pub fn from_settings(s: &crate::settings::Settings) -> Self {
        TrackOptions {
            patch_refine: s.patch_refine,
            pivot_depth_mm: s.pivot_depth_mm,
            recenter_frames: s.recenter_frames,
            auto_recenter: s.auto_recenter,
            ..Self::default()
        }
    }

    /// The tracker as it was before blink handling, one-lens solving, model growth and the
    /// distance-scaled fit check (for comparisons).
    pub fn plain() -> Self {
        TrackOptions { blink_guard: false, one_lens: false, grow_model: false, scaled_fit: false, pose_crops: false, ..Self::default() }
    }
}

impl Default for TrackOptions {
    fn default() -> Self {
        TrackOptions {
            patch_refine: true,
            pivot_depth_mm: 95.0,
            recenter_frames: 45,
            auto_recenter: true,
            blink_guard: true,
            one_lens: true,
            // off: on recorded clips it never kept the face any longer (the face model, not
            // the solver, loses the face) and it raised z jitter and pitch error; see
            // docs/reports/real_tracking.md
            grow_model: false,
            scaled_fit: true,
            pose_crops: true,
        }
    }
}

/// Why there is no pose this frame.
#[derive(Clone, Debug, PartialEq)]
pub enum Lost {
    /// The face isn't found in these lenses (left, right).
    NoFace { left: bool, right: bool },
    /// No head model yet (Recenter running or needed).
    NoModel,
    /// Too few points could be triangulated for a starting pose.
    NoStart,
    /// The solve didn't converge or kept too few points.
    SolveFailed { points: usize },
    /// The best fit is too poor to trust.
    PoorFit { rms_px: f64, limit_px: f64 },
}

impl std::fmt::Display for Lost {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Lost::NoFace { left: true, right: true } => write!(f, "no face in either lens"),
            Lost::NoFace { left: true, .. } => write!(f, "no face in the left lens"),
            Lost::NoFace { .. } => write!(f, "no face in the right lens"),
            Lost::NoModel => write!(f, "no head model yet: press Recenter"),
            Lost::NoStart => write!(f, "too few points matched between the lenses to start"),
            Lost::SolveFailed { points } => write!(f, "pose solve failed ({points} points)"),
            Lost::PoorFit { rms_px, limit_px } => write!(f, "fit too poor ({rms_px:.1} px, limit {limit_px:.1} px)"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Solved {
    /// Model -> left camera.
    pub pose: Pose,
    pub rms_px: f64,
    pub inliers: usize,
    /// Lenses used (left, right).
    pub views: [bool; 2],
}

#[derive(Clone, Debug)]
pub enum Outcome {
    Tracked(Solved),
    /// A blink: the pose is held at the last one.
    Held,
    Lost(Lost),
}

#[derive(Clone, Debug)]
pub enum RecenterEvent {
    Done { points: usize },
    Failed,
}

#[derive(Clone, Debug)]
pub struct Step {
    pub outcome: Outcome,
    pub eyes: EyeState,
    /// Pose points this frame in each lens: (pixel, outlier?).
    pub used: [Vec<([f32; 2], bool)>; 2],
    pub recenter: Option<RecenterEvent>,
    /// The eyes are blinking: keep the landmark crops where they are.
    pub freeze_crops: bool,
    /// The landmarks haven't fitted the face for a while: drop the crops and detect the face again.
    pub refind_face: bool,
    /// Where the face is in each lens by the head pose (this frame's, or the last one), for
    /// [`crate::face::FaceTracker::guide`].
    pub guides: [Guide; 2],
    pub refine_ms: f64,
    pub pose_ms: f64,
}

pub use crate::face::Guide;

/// Where the landmark model's crop sits on the head, learnt while tracking well: its centre in
/// model coordinates and its size in mm, so the crop can be placed from the head pose.
#[derive(Clone, Copy, Debug)]
struct CropModel {
    centre: Vector3<f64>,
    size_mm: f64,
    samples: usize,
}

impl CropModel {
    /// Learn from a lens's crop for the next frame (`LandmarkResult::next_roi`), with the pose.
    fn learn(me: &mut Option<CropModel>, rig: &Rig, pose: &Pose, v: usize, roi: &RotatedRect) {
        let cam = if v == 0 { &rig.left } else { &rig.right };
        let to_lens = |p: Vector3<f64>| if v == 0 { p } else { rig.right_from_left.apply(&p) };
        let z = to_lens(pose.t).z;
        if z < 50.0 {
            return;
        }
        let (x, y) = cam.undistort(roi.cx as f64, roi.cy as f64);
        let mut p = Vector3::new(x * z, y * z, z);
        if v == 1 {
            p = rig.right_from_left.inverse().apply(&p);
        }
        let centre = pose.inverse().apply(&p);
        let size_mm = roi.size as f64 * z / cam.f();
        match me {
            None => *me = Some(CropModel { centre, size_mm, samples: 1 }),
            Some(c) => {
                c.samples += 1;
                let a = (1.0 / c.samples as f64).max(0.05);
                c.centre += (centre - c.centre) * a;
                c.size_mm += (size_mm - c.size_mm) * a;
            }
        }
    }

    /// The crop in lens `v` for the head at `pose`.
    fn crop(&self, rig: &Rig, m: &HeadModel, pose: &Pose, v: usize, image: (u32, u32)) -> Option<RotatedRect> {
        let cam = if v == 0 { &rig.left } else { &rig.right };
        let to_lens = |p: &Vector3<f64>| {
            let x = pose.apply(p);
            if v == 0 {
                x
            } else {
                rig.right_from_left.apply(&x)
            }
        };
        let c = to_lens(&self.centre);
        if c.z < 50.0 {
            return None;
        }
        let (u, w) = cam.project(&c)?;
        if u < 0.0 || w < 0.0 || u > image.0 as f64 || w > image.1 as f64 {
            return None;
        }
        // the eye line (outer eye corners), as the landmark model's own crop is turned
        let at = |i: usize| m.indices.iter().position(|&k| k == i).map(|k| m.points[k]);
        let (a, b) = match (at(33), at(263)) {
            (Some(a), Some(b)) => (a, b),
            _ => (Vector3::new(-40.0, 0.0, 0.0), Vector3::new(40.0, 0.0, 0.0)),
        };
        let (pa, pb) = (cam.project(&to_lens(&a))?, cam.project(&to_lens(&b))?);
        Some(RotatedRect {
            cx: u as f32,
            cy: w as f32,
            size: (self.size_mm * cam.f() / c.z) as f32,
            angle: ((pb.1 - pa.1).atan2(pb.0 - pa.0)) as f32,
        })
    }
}

/// Largest acceptable reprojection rms: 8 px, or more when the face is near, where the same
/// error on the face (7 mm) covers more pixels.
pub fn fit_limit_px(rig: &Rig, depth_mm: f64) -> f64 {
    const LIMIT_PX: f64 = 8.0;
    const LIMIT_MM: f64 = 7.0;
    if depth_mm <= 1.0 {
        return LIMIT_PX;
    }
    LIMIT_PX.max(LIMIT_MM * rig.left.f() / depth_mm)
}

/// Move `t` along the line from the lens centre `c` through it to depth `z`.
fn hold_depth(c: Vector3<f64>, t: Vector3<f64>, z: f64) -> Vector3<f64> {
    let d = t - c;
    if d.z.abs() < 1.0 {
        return t;
    }
    c + d * ((z - c.z) / d.z)
}

/// A point being measured for the head model: running sums in model coordinates (mm).
#[derive(Clone, Debug, Default)]
struct Sample {
    n: usize,
    sum: Vector3<f64>,
    sq: Vector3<f64>,
}

/// Samples needed before a point joins the model, and how still it must hold (per-axis 1σ).
/// One frame's depth is only good to ~3 mm at 75 cm, but the mean of 60 frames is good to
/// ~0.5 mm; hidden points that the landmark model guesses scatter by centimetres.
const GROW_SAMPLES: usize = 60;
const GROW_MAX_SD_MM: f64 = 4.0;
/// Left and right sight lines must pass this close to sample a point.
const GROW_MAX_GAP_MM: f64 = 3.0;

#[derive(Default)]
pub struct HeadTracker {
    model: Option<HeadModel>,
    builder: Option<ReferenceBuilder>,
    last_pose: Option<Pose>,
    lost_frames: usize,
    /// Consecutive frames with the face in both lenses.
    face_streak: usize,
    solver: PoseSolver,
    eyes: EyeGuard,
    growing: HashMap<usize, Sample>,
    /// Depth of the head (model centre, mm) at the last two-lens solve.
    stereo_depth: Option<f64>,
    /// Points added to the model since Recenter.
    pub grown: usize,
    /// Consecutive frames with landmarks that didn't give a pose.
    bad_fits: usize,
    /// Where the landmark crop sits on the head (for crops from the pose).
    crop: Option<CropModel>,
    /// The last pose that fitted closely in both lenses, and frames since.
    trusted: Option<(Pose, usize)>,
}

/// Frames a trusted pose makes the face in a crop placed from the pose count as followed on
/// ([`Guide::sure`]). After that (a long loss), it must be clearly a face, as a new one.
const TRUST_FRAMES: usize = 30;

/// Look for the face afresh after this many frames of landmarks that don't fit it.
const REFIND_AFTER: usize = 30;

impl HeadTracker {
    pub fn model(&self) -> Option<&HeadModel> {
        self.model.as_ref()
    }

    pub fn recentering(&self) -> bool {
        self.builder.is_some()
    }

    pub fn recenter_progress(&self) -> Option<f32> {
        self.builder.as_ref().map(|b| b.progress())
    }

    pub fn start_recenter(&mut self, frames: usize) {
        self.builder = Some(ReferenceBuilder::new(regions::RIGID, frames.max(5)));
    }

    /// Start from a head model made earlier (offline tools).
    pub fn set_model(&mut self, m: HeadModel) {
        self.drop_model();
        self.last_pose = Some(m.reference);
        self.stereo_depth = Some(m.reference.t.z);
        self.lost_frames = 0;
        self.model = Some(m);
    }

    /// Forget the head model (the rig changed).
    pub fn drop_model(&mut self) {
        self.model = None;
        self.builder = None;
        self.growing.clear();
        self.grown = 0;
        self.crop = None;
        self.trusted = None;
    }

    /// One frame. `dt` is the time since the last frame (s).
    pub fn step(&mut self, rig: &Rig, o: &TrackOptions, img: [&GrayImage; 2], lm: [Option<&LandmarkResult>; 2], dt: f64) -> Step {
            let mut step = self.step_pose(rig, o, img, lm, dt);
        self.trusted = self.trusted.filter(|t| t.1 < TRUST_FRAMES).map(|(p, age)| (p, age + 1));
        if let Outcome::Tracked(s) = &step.outcome {
            // a pose to trust, and to learn where the crop sits on the head from: both lenses, a
            // close fit; not one that only fitted loosely, or one lens, where landmarks guessed by
            // the face model (a face turned nearly side-on) can lead it astray
            let limit = if o.scaled_fit { fit_limit_px(rig, s.pose.t.z) } else { 8.0 };
            if s.views[0] && s.views[1] && s.rms_px < 0.5 * limit && !step.eyes.narrowed {
                self.trusted = Some((s.pose, 0));
                for v in 0..2 {
                    if let Some(l) = lm[v] {
                        CropModel::learn(&mut self.crop, rig, &s.pose, v, &l.next_roi());
                    }
                }
            }
        }
        if o.pose_crops {
            if let (Some(c), Some(m)) = (self.crop.filter(|c| c.samples >= 10), &self.model) {
                let size = (img[0].width, img[0].height);
                for v in 0..2 {
                    step.guides[v] = Guide { crop: self.last_pose.as_ref().and_then(|p| c.crop(rig, m, p, v, size)), sure: self.trusted.is_some() };
                }
            }
        }
        step
    }

    fn step_pose(&mut self, rig: &Rig, o: &TrackOptions, img: [&GrayImage; 2], lm: [Option<&LandmarkResult>; 2], dt: f64) -> Step {
        let mut step = Step {
            outcome: Outcome::Lost(Lost::NoFace { left: lm[0].is_none(), right: lm[1].is_none() }),
            eyes: EyeState::default(),
            used: Default::default(),
            recenter: None,
            freeze_crops: false,
            refind_face: false,
            guides: Default::default(),
            refine_ms: 0.0,
            pose_ms: 0.0,
        };
        let both = lm[0].is_some() && lm[1].is_some();
        self.face_streak = if both { self.face_streak + 1 } else { 0 };
        if o.blink_guard {
            step.eyes = self.eyes.update(&lm, dt);
            step.freeze_crops = step.eyes.blink;
        }
        if lm[0].is_none() && lm[1].is_none() {
            self.lost_frames += 1;
            return step;
        }

        // pixel observations of every point the model has or may get
        let t0 = Instant::now();
        let obs = observations(img, lm, o.patch_refine);
        step.refine_ms = t0.elapsed().as_secs_f64() * 1e3;

        // Recenter: average the rigid points over frames with the face settled in both lenses
        // and the eyes open
        if both && self.face_streak > 5 && !step.eyes.narrowed {
            if let Some(b) = self.builder.as_mut() {
                let l: Vec<[f64; 2]> = regions::RIGID.iter().map(|i| obs[i][0].unwrap()).collect();
                let r: Vec<[f64; 2]> = regions::RIGID.iter().map(|i| obs[i][1].unwrap()).collect();
                b.add(rig, &l, &r);
                if b.is_done() {
                    match b.finish(o.pivot_depth_mm) {
                        Some(m) => {
                            step.recenter = Some(RecenterEvent::Done { points: m.points.len() });
                            self.last_pose = Some(m.reference);
                            self.stereo_depth = Some(m.reference.t.z);
                            self.lost_frames = 0;
                            self.model = Some(m);
                            self.growing.clear();
                            self.grown = 0;
                            // (in the old model's coordinates)
                            self.crop = None;
                            self.trusted = None;
                        }
                        None => step.recenter = Some(RecenterEvent::Failed),
                    }
                    self.builder = None;
                }
            }
        }
        if self.model.is_none() && self.builder.is_none() && o.auto_recenter {
            self.start_recenter(o.recenter_frames);
        }
        // a copy (about a hundred points), so the model can grow below
        let Some(m) = self.model.clone() else {
            step.outcome = Outcome::Lost(Lost::NoModel);
            return step;
        };

        // a blink: hold the pose (the solve would follow the eyelids)
        if step.eyes.blink && self.last_pose.is_some() && self.lost_frames == 0 {
            step.outcome = Outcome::Held;
            return step;
        }
        if !both && !(o.one_lens && self.lost_frames < 10 && self.last_pose.is_some()) {
            self.lost_frames += 1;
            return step;
        }

        let t1 = Instant::now();
        let narrowed = step.eyes.narrowed;
        let pick = |v: usize| -> Vec<Option<[f64; 2]>> {
            m.indices
                .iter()
                .map(|i| if narrowed && EYE_POINTS.contains(i) { None } else { obs.get(i).and_then(|p| p[v]) })
                .collect()
        };
        let (ol, or) = (pick(0), pick(1));
        let init = match self.last_pose {
            Some(p) if self.lost_frames < 10 => Some(p),
            _ => initial_pose(rig, &m, &ol, &or),
        };
        // landmarks that don't fit the face for a while: they may be following something else
        // (the crops are kept at low face scores), so look for the face afresh
        let bad_fit = |me: &mut Self, step: &mut Step, why: Lost| {
            me.lost_frames += 1;
            me.bad_fits += 1;
            step.refind_face = me.bad_fits % REFIND_AFTER == 0;
            step.outcome = Outcome::Lost(why);
        };
        let Some(init) = init else {
            bad_fit(self, &mut step, Lost::NoStart);
            return step;
        };
        let points = ol.iter().chain(&or).filter(|p| p.is_some()).count();
        let sol = self.solver.solve(rig, &m, [&ol, &or], &init);
        step.pose_ms = t1.elapsed().as_secs_f64() * 1e3;
        let Some(sol) = sol else {
            bad_fit(self, &mut step, Lost::SolveFailed { points });
            return step;
        };
        let limit = if o.scaled_fit { fit_limit_px(rig, sol.pose.t.z) } else { 8.0 };
        if sol.rms_px >= limit {
            bad_fit(self, &mut step, Lost::PoorFit { rms_px: sol.rms_px, limit_px: limit });
            return step;
        }
        self.bad_fits = 0;
        for v in 0..2 {
            if let Some(l) = lm[v] {
                step.used[v] = m.indices.iter().enumerate().map(|(k, &i)| ([l.points[i][0], l.points[i][1]], sol.outlier[k][v])).collect();
            }
        }
        let views = [lm[0].is_some(), lm[1].is_some()];
        let mut pose = sol.pose;
        if both {
            self.stereo_depth = Some(pose.t.z);
        } else if let Some(z) = self.stereo_depth {
            // one lens measures depth poorly: keep the last stereo depth, sliding the head
            // along that lens's line of sight so it stays where the lens sees it
            pose.t = hold_depth(rig.centre(if views[0] { 0 } else { 1 }), pose.t, z);
        }
        self.last_pose = Some(pose);
        self.lost_frames = 0;
        if o.grow_model && both && !step.eyes.narrowed && sol.rms_px < 0.5 * limit {
            self.grow(rig, &pose, &obs);
        }
        step.outcome = Outcome::Tracked(Solved { pose, rms_px: sol.rms_px, inliers: sol.inliers, views });
        step
    }

    /// Measure the points the model doesn't have yet in the model's frame, and add each once
    /// it has held still over enough frames.
    fn grow(&mut self, rig: &Rig, pose: &Pose, obs: &HashMap<usize, [Option<[f64; 2]>; 2]>) {
        let Some(m) = self.model.as_mut() else { return };
        let inv = pose.inverse();
        for &i in regions::EXTRA.iter().chain(regions::RIGID) {
            if m.indices.contains(&i) {
                continue;
            }
            let Some([Some(l), Some(r)]) = obs.get(&i) else { continue };
            let Some((p, gap)) = rig.triangulate(*l, *r) else { continue };
            if gap > GROW_MAX_GAP_MM {
                continue;
            }
            let q = inv.apply(&p);
            let s = self.growing.entry(i).or_default();
            s.n += 1;
            s.sum += q;
            s.sq += q.component_mul(&q);
            if s.n >= GROW_SAMPLES {
                let mean = s.sum / s.n as f64;
                let var = s.sq / s.n as f64 - mean.component_mul(&mean);
                if var.iter().all(|&v| v.max(0.0).sqrt() < GROW_MAX_SD_MM) {
                    m.indices.push(i);
                    m.points.push(mean);
                    self.grown += 1;
                    self.growing.remove(&i);
                } else {
                    // too unsteady: measure it afresh
                    *s = Sample::default();
                }
            }
        }
    }
}

/// Observations in each lens for the rigid and extra points, with the right lens's textured
/// points pinned to the left by patch alignment (far finer disparity).
fn observations(img: [&GrayImage; 2], lm: [Option<&LandmarkResult>; 2], patch_refine: bool) -> HashMap<usize, [Option<[f64; 2]>; 2]> {
    let at = |v: usize, i: usize| lm[v].map(|l| [l.points[i][0] as f64, l.points[i][1] as f64]);
    let mut obs: HashMap<usize, [Option<[f64; 2]>; 2]> =
        regions::RIGID.iter().chain(regions::EXTRA).map(|&i| (i, [at(0, i), at(1, i)])).collect();
    if patch_refine && lm[0].is_some() && lm[1].is_some() {
        for &i in regions::PATCH_POINTS {
            let [Some(l), Some(r)] = obs[&i] else { continue };
            let p = Patch::new(img[0], l[0] as f32, l[1] as f32, 7);
            if p.contrast < 4.0 {
                continue;
            }
            let a = p.align(img[1], r[0] as f32, r[1] as f32, 15);
            let moved = ((a.x as f64 - r[0]).powi(2) + (a.y as f64 - r[1]).powi(2)).sqrt();
            if a.converged && a.zncc > 0.85 && moved < 4.0 {
                obs.get_mut(&i).unwrap()[1] = Some([a.x as f64, a.y as f64]);
            }
        }
    }
    obs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calib::StereoCalibration;

    #[test]
    fn one_lens_keeps_depth_on_the_line_of_sight() {
        let c = Vector3::new(60.0, 0.5, 1.0);
        let t = Vector3::new(40.0, 30.0, 700.0);
        let h = hold_depth(c, t, 650.0);
        assert!((h.z - 650.0).abs() < 1e-9);
        // same direction from the lens centre
        assert!(((h - c).normalize() - (t - c).normalize()).norm() < 1e-12);
    }

    #[test]
    fn fit_limit_grows_as_the_face_comes_closer() {
        let rig = Rig::new(&StereoCalibration::nominal(1280, 800, 70.0, 64.0));
        let f = rig.left.f();
        assert_eq!(fit_limit_px(&rig, 900.0), 8.0);
        let near = fit_limit_px(&rig, 350.0);
        assert!((near - 7.0 * f / 350.0).abs() < 1e-9 && near > 15.0, "{near}");
    }
}
