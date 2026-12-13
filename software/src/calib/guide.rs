//! Guidance for the calibration wizard: what the user should do next, how well the captured
//! poses cover what the solver needs, how good a solved calibration is, and a live accuracy
//! check of any calibration against the board.
//!
//! Everything here is pure (corners in, words and numbers out) so it can be tested without a
//! camera.

use super::{BoardSpec, Corners, StereoCalibration};
use crate::pose::Rig;

/// One thing the captured poses should include. A good calibration needs the board seen in
/// every part of the picture (distortion is strongest at the edges), tilted both ways about
/// both axes (that pins down the focal length), and both near and far.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// Board centre in this third of the picture: (row 0..3 from the top, column 0..3 from the left).
    Cell(usize, usize),
    /// The left / right / top / bottom edge of the board (as seen in the picture) turned toward the camera.
    TiltLeft,
    TiltRight,
    TiltTop,
    TiltBottom,
    Near,
    Far,
}

/// The order targets are suggested in: centre first, then the corners, the edges, tilts, distance.
pub const TARGETS: [Target; 15] = [
    Target::Cell(1, 1),
    Target::Cell(0, 0),
    Target::Cell(0, 2),
    Target::Cell(2, 2),
    Target::Cell(2, 0),
    Target::Cell(0, 1),
    Target::Cell(1, 2),
    Target::Cell(2, 1),
    Target::Cell(1, 0),
    Target::TiltLeft,
    Target::TiltRight,
    Target::TiltTop,
    Target::TiltBottom,
    Target::Near,
    Target::Far,
];

/// Width of the board's inner corners in the picture (fraction of the image width) counted as
/// near / far. With the 10 × 7 board of 25 mm squares (corners span 200 mm) and the SVPRO's
/// ~70° lenses these are about 45 and 75 cm.
pub const NEAR_FRAC: f64 = 0.33;
pub const FAR_FRAC: f64 = 0.19;
/// Smaller than this (about 1.1 m away) and the corners are too small to measure well.
pub const TOO_SMALL_FRAC: f64 = 0.13;
/// Ratio of opposite board edge lengths counted as tilted (about 20° at 60 cm).
pub const TILT_RATIO: f64 = 1.10;

impl Target {
    /// What to do to capture this target, in words.
    pub fn instruction(self) -> String {
        let place = |r: usize, c: usize| -> &'static str {
            match (r, c) {
                (1, 1) => "the middle of the picture",
                (0, 0) => "the top-left corner of the picture",
                (0, 2) => "the top-right corner of the picture",
                (2, 2) => "the bottom-right corner of the picture",
                (2, 0) => "the bottom-left corner of the picture",
                (0, 1) => "the top edge of the picture",
                (1, 2) => "the right edge of the picture",
                (2, 1) => "the bottom edge of the picture",
                _ => "the left edge of the picture",
            }
        };
        match self {
            Target::Cell(r, c) => format!("move the board so it shows in {}", place(r, c)),
            Target::TiltLeft => "turn the board so its left side (in the picture) is about 30° closer to the camera".into(),
            Target::TiltRight => "turn the board so its right side (in the picture) is about 30° closer to the camera".into(),
            Target::TiltTop => "tip the board so its top edge is about 30° closer to the camera".into(),
            Target::TiltBottom => "tip the board so its bottom edge is about 30° closer to the camera".into(),
            Target::Near => "bring the board closer, about 40 cm from the camera, keeping all of it in both pictures".into(),
            Target::Far => "move the board further away, about 80–90 cm from the camera".into(),
        }
    }

    /// Short label for the checklist.
    pub fn label(self) -> &'static str {
        match self {
            Target::Cell(..) => "position",
            Target::TiltLeft => "left side closer",
            Target::TiltRight => "right side closer",
            Target::TiltTop => "top closer",
            Target::TiltBottom => "bottom closer",
            Target::Near => "near (~40 cm)",
            Target::Far => "far (~80 cm)",
        }
    }
}

/// What one captured (or live) board view counts toward.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PoseTags {
    /// Third of the picture the board centre is in (row, column).
    pub cell: (usize, usize),
    /// Board width in the picture as a fraction of the image width.
    pub size: f64,
    /// Image-left edge length / image-right edge length, and top / bottom.
    pub lr_ratio: f64,
    pub tb_ratio: f64,
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// Describe one board view (left lens corners) in picture terms. Works for any board orientation.
pub fn tags(c: &Corners, spec: &BoardSpec, w: u32, h: u32) -> PoseTags {
    let n = c.len().max(1) as f64;
    let cx = c.iter().map(|p| p[0]).sum::<f64>() / n;
    let cy = c.iter().map(|p| p[1]).sum::<f64>() / n;
    let third = |v: f64, size: u32| ((v / size as f64 * 3.0).floor() as i64).clamp(0, 2) as usize;
    let xs = c.iter().map(|p| p[0]);
    let (minx, maxx) = xs.fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
    // the four outer corners in order around the board, then its four edges
    let k = [c[0], c[spec.cols - 1], c[spec.corner_count() - 1], c[(spec.rows - 1) * spec.cols]];
    let edge = |i: usize| (k[i], k[(i + 1) % 4]);
    let mid = |e: ([f64; 2], [f64; 2])| [(e.0[0] + e.1[0]) / 2.0, (e.0[1] + e.1[1]) / 2.0];
    let len = |e: ([f64; 2], [f64; 2])| dist(e.0, e.1);
    let horizontal = |e: ([f64; 2], [f64; 2])| (e.1[0] - e.0[0]).abs() > (e.1[1] - e.0[1]).abs();
    let (mut lr, mut tb) = (1.0, 1.0);
    // opposite edges: (0, 2) and (1, 3)
    for (a, b) in [(edge(0), edge(2)), (edge(1), edge(3))] {
        if horizontal(a) {
            // a pair of top / bottom edges: compare by height in the picture
            let (top, bottom) = if mid(a)[1] < mid(b)[1] { (a, b) } else { (b, a) };
            tb = len(top) / len(bottom).max(1e-9);
        } else {
            let (left, right) = if mid(a)[0] < mid(b)[0] { (a, b) } else { (b, a) };
            lr = len(left) / len(right).max(1e-9);
        }
    }
    PoseTags { cell: (third(cy, h), third(cx, w)), size: (maxx - minx) / w as f64, lr_ratio: lr, tb_ratio: tb }
}

impl PoseTags {
    pub fn meets(&self, t: Target) -> bool {
        match t {
            Target::Cell(r, c) => self.cell == (r, c),
            // a nearer edge looks longer
            Target::TiltLeft => self.lr_ratio > TILT_RATIO,
            Target::TiltRight => self.lr_ratio < 1.0 / TILT_RATIO,
            Target::TiltTop => self.tb_ratio > TILT_RATIO,
            Target::TiltBottom => self.tb_ratio < 1.0 / TILT_RATIO,
            Target::Near => self.size > NEAR_FRAC,
            Target::Far => self.size < FAR_FRAC,
        }
    }
}

/// Which targets the captured poses cover.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Coverage {
    /// Same order as `TARGETS`.
    pub done: Vec<bool>,
}

impl Coverage {
    pub fn of(poses: &[PoseTags]) -> Coverage {
        Coverage { done: TARGETS.iter().map(|&t| poses.iter().any(|p| p.meets(t))).collect() }
    }

    pub fn count(&self) -> usize {
        self.done.iter().filter(|d| **d).count()
    }

    pub fn total(&self) -> usize {
        TARGETS.len()
    }

    pub fn has(&self, t: Target) -> bool {
        TARGETS.iter().position(|&x| x == t).is_some_and(|i| self.done.get(i).copied().unwrap_or(false))
    }

    /// The next target to suggest.
    pub fn next(&self) -> Option<Target> {
        TARGETS.iter().zip(self.done.iter().chain(std::iter::repeat(&false))).find(|(_, d)| !**d).map(|(t, _)| *t)
    }
}

/// Poses to aim for, and the solver's minimum.
pub const GOAL_POSES: usize = 20;
pub const MIN_POSES: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuideKind {
    /// Nothing to work with yet (no board found).
    Searching,
    /// Something needs fixing (board in one lens only, too far, already captured).
    Adjust,
    /// Board found in both lenses: hold still.
    Hold,
    /// Just captured a pose.
    Captured,
    /// Enough poses: run the calibration.
    Ready,
}

/// What the board looks like right now, for `guidance`.
#[derive(Clone, Copy, Debug, Default)]
pub struct LiveBoard {
    pub seen: [bool; 2],
    /// Tags of the left-lens view when the board is in both lenses.
    pub tags: Option<PoseTags>,
    /// 0..1, how long it has been held still.
    pub still: f32,
    /// Far enough from every captured pose to be worth capturing.
    pub novel: bool,
    /// A pose was captured in the last second or so.
    pub just_captured: bool,
}

/// The instruction for the user right now.
pub fn guidance(b: &LiveBoard, captures: usize, auto: bool, cov: &Coverage) -> (GuideKind, String) {
    let ready = captures >= GOAL_POSES || (captures >= 12 && cov.next().is_none());
    let next = match cov.next() {
        Some(t) => format!("Next: {}.", t.instruction()),
        None if captures < GOAL_POSES => "Every position is covered: keep adding poses at new places and angles.".into(),
        None => String::new(),
    };
    if b.just_captured {
        let s = if ready {
            format!("Captured pose {captures}. That is enough: press Run calibration below (or keep adding poses).")
        } else {
            format!("Captured pose {captures} of about {GOAL_POSES}. {next}")
        };
        return (GuideKind::Captured, s);
    }
    if ready && !b.seen.iter().any(|s| *s) {
        return (GuideKind::Ready, format!("{captures} poses captured, covering {} of {} positions and angles. Press Run calibration below.", cov.count(), cov.total()));
    }
    match (b.seen, b.tags) {
        ([false, false], _) => {
            let start = if captures == 0 {
                "Looking for the board. Hold it facing the camera, 50–70 cm away, with the whole board in view of both lenses."
            } else {
                "Looking for the board: the whole board must be in view of both lenses, sharp and evenly lit."
            };
            (GuideKind::Searching, if captures == 0 { start.to_string() } else { format!("{start} {next}") })
        }
        ([true, false], _) => (
            GuideKind::Adjust,
            "Only the left lens sees the whole board. Move it a little toward the middle of the picture so the right lens sees all of it too.".into(),
        ),
        ([false, true], _) => (
            GuideKind::Adjust,
            "Only the right lens sees the whole board. Move it a little toward the middle of the picture so the left lens sees all of it too.".into(),
        ),
        (_, Some(t)) if t.size < TOO_SMALL_FRAC => {
            (GuideKind::Adjust, "The board is too far away for accurate corners: bring it closer (under 90 cm).".into())
        }
        (_, _) if !b.novel => (GuideKind::Adjust, format!("This position is already captured. {next}")),
        _ if !auto => (GuideKind::Hold, "Board found in both lenses. Hold it still and press Capture now.".into()),
        _ if b.still > 0.0 => (GuideKind::Hold, "Board found in both lenses. Hold it still: capturing...".into()),
        _ => (GuideKind::Hold, "Board found in both lenses. Hold it still for half a second to capture it.".into()),
    }
}

/// Keeps the instruction on show long enough to read. The board is often found in one frame
/// and missed in the next, so `guidance` can change 100 times a second. A new message replaces
/// the one on show once it has stayed the same for `SETTLE_S` and the old one has been up for
/// `MIN_SHOW_S`. A capture is announced at once.
#[derive(Clone, Debug, Default)]
pub struct SteadyGuide {
    shown: Option<(GuideKind, String, f64)>,
    pending: Option<(GuideKind, String, f64)>,
}

impl SteadyGuide {
    pub const SETTLE_S: f64 = 0.3;
    pub const MIN_SHOW_S: f64 = 1.0;

    /// The message to show at time `now` (seconds, any origin), given this frame's guidance.
    pub fn update(&mut self, now: f64, kind: GuideKind, text: String) -> (GuideKind, String) {
        let switch = match &self.shown {
            None => true,
            Some((k, t, _)) if *k == kind && *t == text => {
                self.pending = None;
                false
            }
            Some(_) if kind == GuideKind::Captured => true,
            Some((_, _, since)) => {
                let same = self.pending.as_ref().is_some_and(|(k, t, _)| *k == kind && *t == text);
                if !same {
                    self.pending = Some((kind, text.clone(), now));
                }
                let settled = self.pending.as_ref().is_some_and(|(_, _, p)| now - p >= Self::SETTLE_S);
                settled && now - since >= Self::MIN_SHOW_S
            }
        };
        if switch {
            self.shown = Some((kind, text, now));
            self.pending = None;
        }
        let (k, t, _) = self.shown.as_ref().expect("set above");
        (*k, t.clone())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Grade {
    Poor,
    Usable,
    Good,
    Excellent,
}

impl Grade {
    pub fn name(self) -> &'static str {
        match self {
            Grade::Excellent => "Excellent",
            Grade::Good => "Good",
            Grade::Usable => "Usable",
            Grade::Poor => "Poor",
        }
    }

    /// What the grade means for tracking.
    pub fn meaning(self) -> &'static str {
        match self {
            Grade::Excellent => "Tracking will be as accurate as this camera allows.",
            Grade::Good => "Tracking will be accurate; the notes below could make it slightly better.",
            Grade::Usable => "Tracking will work but less precisely: follow the notes below and calibrate again when you can.",
            Grade::Poor => "Don't use this: follow the notes below and calibrate again.",
        }
    }
}

/// How good a solved calibration is, with what limits it.
#[derive(Clone, Debug, PartialEq)]
pub struct Assessment {
    pub grade: Grade,
    /// One line per check: (grade, text).
    pub checks: Vec<(Grade, String)>,
}

/// Grade a solved calibration from its fit, the poses used, their coverage and the lens spacing.
pub fn assess(c: &StereoCalibration, poses_given: usize, cov: &Coverage, nominal_baseline_mm: f64) -> Assessment {
    let mut checks = Vec::new();
    let rms = c.rms;
    let g = if rms < 0.25 {
        Grade::Excellent
    } else if rms < 0.4 {
        Grade::Good
    } else if rms < 0.7 {
        Grade::Usable
    } else {
        Grade::Poor
    };
    checks.push((
        g,
        match g {
            Grade::Excellent | Grade::Good => format!("Fit: corners are {rms:.2} px from where the solved lenses put them on average."),
            _ => format!("Fit: corners are {rms:.2} px off on average (should be under 0.4). Usually a board that isn't flat, a blurred or badly lit picture, or the board moving during a capture."),
        },
    ));
    let used = c.views;
    let dropped = poses_given.saturating_sub(used);
    let g = if used >= 15 {
        Grade::Excellent
    } else if used >= 12 {
        Grade::Good
    } else if used >= MIN_POSES {
        Grade::Usable
    } else {
        Grade::Poor
    };
    let drop_note = if dropped > 0 { format!(" ({dropped} dropped as outliers)") } else { String::new() };
    checks.push((
        g,
        if g >= Grade::Good {
            format!("Poses: {used} used{drop_note}.")
        } else {
            format!("Poses: only {used} used{drop_note}; capture at least 15.")
        },
    ));
    // Coverage predicts accuracy away from the captured poses but doesn't measure it (a solve
    // from a few well-spread poses can be excellent), so it can only hold the grade at Good;
    // the live check in step 4 measures the real accuracy.
    let (n, total) = (cov.count(), cov.total());
    let g = if n + 2 >= total {
        Grade::Excellent
    } else if n + 5 >= total {
        Grade::Good
    } else {
        Grade::Usable
    };
    let missing: Vec<&str> = TARGETS
        .iter()
        .zip(&cov.done)
        .filter(|(_, d)| !**d)
        .map(|(t, _)| match t {
            Target::Cell(..) => "some parts of the picture",
            other => other.label(),
        })
        .fold(Vec::new(), |mut v, s| {
            if !v.contains(&s) {
                v.push(s);
            }
            v
        });
    checks.push((
        g,
        if missing.is_empty() {
            format!("Coverage: all {total} positions and angles.")
        } else {
            format!(
                "Coverage: {n} of {total} positions and angles; missing {}. Check the live result in step 4 with the board in those places.",
                missing.join(", ")
            )
        },
    ));
    let coverage_cap = if g == Grade::Excellent { Grade::Excellent } else { Grade::Good };
    let b = c.baseline_mm();
    let off = (b - nominal_baseline_mm).abs() / nominal_baseline_mm;
    let g = if off < 0.1 {
        Grade::Excellent
    } else if off < 0.2 {
        Grade::Usable
    } else {
        Grade::Poor
    };
    checks.push((
        g,
        if g == Grade::Excellent {
            format!("Lens spacing: {b:.1} mm (expected about {nominal_baseline_mm:.0}).")
        } else {
            format!("Lens spacing: {b:.1} mm, but about {nominal_baseline_mm:.0} was expected: check the square size you entered in step 1.")
        },
    ));
    if c.tvec[0] > 0.0 {
        checks.push((Grade::Poor, "Lens order: the right lens appears to be on the left. Recapture with the whole board in view.".into()));
    }
    let measured = checks.iter().filter(|(_, t)| !t.starts_with("Coverage")).map(|(g, _)| *g).min().unwrap_or(Grade::Poor);
    Assessment { grade: measured.min(coverage_cap), checks }
}

/// Live accuracy check: triangulate the board's corners with a calibration and compare with the
/// real board. Independent of the fit: it uses a fresh view the solver never saw.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LiveCheck {
    /// RMS distance (mm) by which the left and right rays to the same corner miss each other.
    /// Near 0 when the calibration describes the camera; the nominal guess gives several mm.
    pub ray_gap_mm: f64,
    /// Measured square size / the board's square size − 1 (fraction).
    pub scale_err: f64,
    /// Distance from the camera to the board centre (mm).
    pub distance_mm: f64,
}

pub fn live_check(rig: &Rig, spec: &BoardSpec, left: &Corners, right: &Corners) -> Option<LiveCheck> {
    let pts: Vec<_> = left.iter().zip(right).map(|(l, r)| rig.triangulate(*l, *r)).collect::<Option<Vec<_>>>()?;
    let n = pts.len() as f64;
    let gap = (pts.iter().map(|(_, g)| g * g).sum::<f64>() / n).sqrt();
    let (mut sum, mut cnt) = (0.0, 0usize);
    for j in 0..spec.rows {
        for i in 0..spec.cols {
            let k = j * spec.cols + i;
            if i + 1 < spec.cols {
                sum += (pts[k + 1].0 - pts[k].0).norm();
                cnt += 1;
            }
            if j + 1 < spec.rows {
                sum += (pts[k + spec.cols].0 - pts[k].0).norm();
                cnt += 1;
            }
        }
    }
    let centre = pts.iter().map(|(p, _)| *p).sum::<nalgebra::Vector3<f64>>() / n;
    Some(LiveCheck { ray_gap_mm: gap, scale_err: sum / cnt.max(1) as f64 / spec.square_mm - 1.0, distance_mm: centre.norm() })
}

impl LiveCheck {
    pub fn grade(&self) -> Grade {
        let (g, s) = (self.ray_gap_mm, self.scale_err.abs());
        if g < 0.5 && s < 0.01 {
            Grade::Excellent
        } else if g < 1.0 && s < 0.02 {
            Grade::Good
        } else if g < 2.5 && s < 0.05 {
            Grade::Usable
        } else {
            Grade::Poor
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::{Intrinsics, Pose};
    use nalgebra::{Rotation3, Vector3};

    fn view(spec: &BoardSpec, k: &Intrinsics, pose: &Pose) -> Corners {
        spec.object_points().iter().map(|q| k.project(&pose.apply(q)).map(|(u, v)| [u, v]).unwrap()).collect()
    }

    /// Board centred at `at` (mm, left camera frame): spun by `rz` in its own plane (π = upside
    /// down), then tilted by `rx` about the horizontal axis and `ry` about the vertical one.
    fn board_at(spec: &BoardSpec, at: [f64; 3], rx: f64, ry: f64, rz: f64) -> Pose {
        let c = Vector3::new(spec.cols as f64 - 1.0, spec.rows as f64 - 1.0, 0.0) * spec.square_mm / 2.0;
        let r = Rotation3::from_axis_angle(&Vector3::y_axis(), ry)
            * Rotation3::from_axis_angle(&Vector3::x_axis(), rx)
            * Rotation3::from_axis_angle(&Vector3::z_axis(), rz);
        Pose { r, t: Vector3::from(at) - r * c }
    }

    fn cam() -> Intrinsics {
        Intrinsics::nominal(1280, 800, 70.0)
    }

    #[test]
    fn tags_place_tilt_and_distance() {
        let spec = BoardSpec::default();
        let k = cam();
        let t = tags(&view(&spec, &k, &board_at(&spec, [0.0, 0.0, 600.0], 0.0, 0.0, 0.0)), &spec, 1280, 800);
        assert_eq!(t.cell, (1, 1));
        assert!((t.lr_ratio - 1.0).abs() < 0.02 && (t.tb_ratio - 1.0).abs() < 0.02, "{t:?}");
        assert!(t.size > FAR_FRAC && t.size < NEAR_FRAC, "60 cm is neither near nor far: {}", t.size);

        // top-left of the picture: up and to the left (image y is down)
        let t = tags(&view(&spec, &k, &board_at(&spec, [-260.0, -150.0, 650.0], 0.0, 0.0, 0.0)), &spec, 1280, 800);
        assert_eq!(t.cell, (0, 0));

        // turning about the vertical axis brings one side closer; check both, and upside down
        for rz in [0.0, std::f64::consts::PI] {
            let a = tags(&view(&spec, &k, &board_at(&spec, [0.0, 0.0, 600.0], 0.0, 0.5, rz)), &spec, 1280, 800);
            let b = tags(&view(&spec, &k, &board_at(&spec, [0.0, 0.0, 600.0], 0.0, -0.5, rz)), &spec, 1280, 800);
            assert!(a.meets(Target::TiltLeft) != b.meets(Target::TiltLeft), "{a:?} {b:?}");
            assert!(a.meets(Target::TiltRight) != b.meets(Target::TiltRight));
            assert!(!a.meets(Target::TiltTop) && !a.meets(Target::TiltBottom));
            let c = tags(&view(&spec, &k, &board_at(&spec, [0.0, 0.0, 600.0], 0.5, 0.0, rz)), &spec, 1280, 800);
            assert!(c.meets(Target::TiltTop) || c.meets(Target::TiltBottom), "{c:?}");
        }
        // positive rotation about y swings the board's right (+x) side toward the camera (-z)
        let a = tags(&view(&spec, &k, &board_at(&spec, [0.0, 0.0, 600.0], 0.0, 0.5, 0.0)), &spec, 1280, 800);
        assert!(a.meets(Target::TiltRight), "{a:?}");

        let near = tags(&view(&spec, &k, &board_at(&spec, [0.0, 0.0, 400.0], 0.0, 0.0, 0.0)), &spec, 1280, 800);
        let far = tags(&view(&spec, &k, &board_at(&spec, [0.0, 0.0, 850.0], 0.0, 0.0, 0.0)), &spec, 1280, 800);
        assert!(near.meets(Target::Near) && far.meets(Target::Far), "{} {}", near.size, far.size);
    }

    #[test]
    fn coverage_suggests_the_next_missing_target() {
        let mut poses = vec![PoseTags { cell: (1, 1), size: 0.3, lr_ratio: 1.0, tb_ratio: 1.0 }];
        let cov = Coverage::of(&poses);
        assert_eq!(cov.count(), 1);
        assert_eq!(cov.next(), Some(Target::Cell(0, 0)));
        assert!(cov.next().unwrap().instruction().contains("top-left"));
        poses.push(PoseTags { cell: (0, 0), size: 0.45, lr_ratio: 1.2, tb_ratio: 1.0 });
        let cov = Coverage::of(&poses);
        assert!(cov.has(Target::Near) && cov.has(Target::TiltLeft) && !cov.has(Target::TiltRight));
        assert_eq!(cov.next(), Some(Target::Cell(0, 2)));
    }

    #[test]
    fn guidance_says_what_to_do() {
        let cov = Coverage::of(&[]);
        let b = LiveBoard::default();
        assert_eq!(guidance(&b, 0, true, &cov).0, GuideKind::Searching);
        let one = LiveBoard { seen: [true, false], ..b };
        assert!(guidance(&one, 0, true, &one_cov()).1.contains("right lens sees"));
        let t = PoseTags { cell: (1, 1), size: 0.3, lr_ratio: 1.0, tb_ratio: 1.0 };
        let both = LiveBoard { seen: [true, true], tags: Some(t), novel: true, ..b };
        assert_eq!(guidance(&both, 0, true, &cov).0, GuideKind::Hold);
        let dup = LiveBoard { novel: false, ..both };
        let (k, s) = guidance(&dup, 3, true, &cov);
        assert_eq!(k, GuideKind::Adjust);
        assert!(s.contains("already captured") && s.contains("Next:"), "{s}");
        let far = LiveBoard { tags: Some(PoseTags { size: 0.1, ..t }), ..both };
        assert!(guidance(&far, 0, true, &cov).1.contains("too far"));
        let done = LiveBoard { just_captured: true, ..both };
        assert!(guidance(&done, 20, true, &cov).1.contains("Run calibration"));
    }

    #[test]
    fn flickering_detection_does_not_flicker_the_message() {
        use GuideKind::*;
        let mut g = SteadyGuide::default();
        let look = || (Searching, "Looking for the board".to_string());
        let left = || (Adjust, "Only the left lens sees the whole board".to_string());
        assert_eq!(g.update(0.0, look().0, look().1), look());
        // the board found every other frame at 116 fps for 2 s: the first message stays
        for i in 1..232 {
            let (k, t) = if i % 2 == 0 { look() } else { left() };
            assert_eq!(g.update(i as f64 / 116.0, k, t), look(), "frame {i}");
        }
        // the new message holds for 0.3 s: it replaces the old one
        let mut shown = look();
        for i in 0..40 {
            shown = g.update(2.0 + i as f64 / 116.0, left().0, left().1);
        }
        assert_eq!(shown, left());
        // too soon after that for another change (the first is up for less than a second)
        for i in 0..40 {
            shown = g.update(2.4 + i as f64 / 116.0, look().0, look().1);
        }
        assert_eq!(shown, left());
        // a capture shows at once
        assert_eq!(g.update(2.8, Captured, "Captured pose 1".into()).0, Captured);
    }

    fn one_cov() -> Coverage {
        Coverage::of(&[])
    }

    fn calib_like(rms: f64, views: usize, baseline: f64) -> StereoCalibration {
        let mut c = StereoCalibration::nominal(1280, 800, 70.0, baseline);
        c.nominal = false;
        c.rms = rms;
        c.views = views;
        c
    }

    #[test]
    fn assessment_grades_by_the_weakest_check() {
        let full = Coverage { done: vec![true; TARGETS.len()] };
        let a = assess(&calib_like(0.15, 20, 64.0), 20, &full, 64.0);
        assert_eq!(a.grade, Grade::Excellent, "{a:?}");
        // high error
        assert_eq!(assess(&calib_like(0.9, 20, 64.0), 20, &full, 64.0).grade, Grade::Poor);
        // wrong square size makes the baseline wrong
        let a = assess(&calib_like(0.15, 20, 80.0), 20, &full, 64.0);
        assert_eq!(a.grade, Grade::Poor);
        assert!(a.checks.iter().any(|(_, s)| s.contains("square size")));
        // poor coverage holds an otherwise excellent result at Good and says what is missing
        let mut part = Coverage { done: vec![false; TARGETS.len()] };
        part.done[0] = true;
        part.done[1] = true;
        let a = assess(&calib_like(0.15, 20, 64.0), 20, &part, 64.0);
        assert_eq!(a.grade, Grade::Good);
        assert!(a.checks.iter().any(|(_, s)| s.contains("missing")));
        // but can't lift a poor one
        assert_eq!(assess(&calib_like(0.9, 20, 64.0), 20, &part, 64.0).grade, Grade::Poor);
    }

    #[test]
    fn live_check_tells_a_true_calibration_from_a_wrong_one() {
        let spec = BoardSpec::default();
        let truth = StereoCalibration::nominal(1280, 800, 70.0, 64.0).with_vertical_offset(32.0);
        let rig = Rig::new(&truth);
        let pose = board_at(&spec, [40.0, -20.0, 620.0], 0.2, -0.3, 0.1);
        let l = view(&spec, &truth.left, &pose);
        let r = view(&spec, &truth.right, &truth.right_from_left().compose(&pose));
        let ok = live_check(&rig, &spec, &l, &r).unwrap();
        assert!(ok.ray_gap_mm < 0.01 && ok.scale_err.abs() < 1e-6, "{ok:?}");
        assert!((ok.distance_mm - 620.0).abs() < 25.0);
        assert_eq!(ok.grade(), Grade::Excellent);
        // the nominal guess (lenses assumed level) misses badly on this camera
        let bad = live_check(&Rig::new(&StereoCalibration::nominal(1280, 800, 70.0, 64.0)), &spec, &l, &r).unwrap();
        assert!(bad.ray_gap_mm > 10.0, "{bad:?}");
        assert_eq!(bad.grade(), Grade::Poor);
    }
}
