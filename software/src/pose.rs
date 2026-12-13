//! Head pose from stereo landmarks.
//!
//! On Recenter, the rigid landmarks are triangulated over several frames and averaged into a
//! personal 3D face model. Each frame, the head pose is solved by minimising **reprojection
//! error in both images** (Gauss–Newton with robust Huber/cut-off weights), not by
//! triangulating and then fitting 3D points. Triangulated depth is far noisier than the image
//! measurements, and fitting in 3D lets that noise straight into the pose; the
//! reprojection solve weighs every measurement correctly. Kabsch on triangulated points is only
//! used to get a starting guess after the face was lost.

use crate::calib::StereoCalibration;
use crate::geom::{kabsch, triangulate_midpoint, Intrinsics, Pose};
use nalgebra::{Matrix3, Matrix6, Rotation3, Vector3, Vector6};

/// Calibrated stereo pair, ready for pose maths.
#[derive(Clone, Debug)]
pub struct Rig {
    pub left: Intrinsics,
    pub right: Intrinsics,
    /// X_right = R X_left + T (mm)
    pub right_from_left: Pose,
    /// Right camera centre in the left camera frame.
    right_centre: Vector3<f64>,
}

impl Rig {
    pub fn new(c: &StereoCalibration) -> Rig {
        let rl = c.right_from_left();
        Rig { left: c.left, right: c.right, right_from_left: rl, right_centre: rl.inverse().t }
    }

    /// Centre of lens `v` (0 = left, 1 = right) in the left camera frame.
    pub fn centre(&self, v: usize) -> Vector3<f64> {
        if v == 0 {
            Vector3::zeros()
        } else {
            self.right_centre
        }
    }

    /// Triangulate one point from pixel observations; returns (point in left frame, ray gap mm).
    pub fn triangulate(&self, pl: [f64; 2], pr: [f64; 2]) -> Option<(Vector3<f64>, f64)> {
        let (xl, yl) = self.left.undistort(pl[0], pl[1]);
        let (xr, yr) = self.right.undistort(pr[0], pr[1]);
        let dl = Vector3::new(xl, yl, 1.0);
        let dr = self.right_from_left.r.inverse() * Vector3::new(xr, yr, 1.0);
        triangulate_midpoint(&dl, &self.right_centre, &dr)
    }
}

/// The user's face as measured at Recenter.
#[derive(Clone, Debug)]
pub struct HeadModel {
    /// Landmark index of each model point.
    pub indices: Vec<usize>,
    /// Points relative to their centroid (mm), axes parallel to the left camera at Recenter.
    pub points: Vec<Vector3<f64>>,
    /// Pose at Recenter: rotation identity, translation = centroid in the left camera frame.
    pub reference: Pose,
    /// Head rotation centre in model coordinates (behind the face).
    pub pivot: Vector3<f64>,
}

/// Collects triangulated frames during Recenter.
pub struct ReferenceBuilder {
    pub indices: Vec<usize>,
    frames: Vec<Vec<Option<Vector3<f64>>>>,
    pub target_frames: usize,
}

impl ReferenceBuilder {
    pub fn new(indices: &[usize], target_frames: usize) -> Self {
        ReferenceBuilder { indices: indices.to_vec(), frames: Vec::new(), target_frames }
    }

    pub fn progress(&self) -> f32 {
        self.frames.len() as f32 / self.target_frames as f32
    }

    pub fn is_done(&self) -> bool {
        self.frames.len() >= self.target_frames
    }

    /// Add one frame: pixel observations for each model index (left, right).
    pub fn add(&mut self, rig: &Rig, left: &[[f64; 2]], right: &[[f64; 2]]) {
        let pts = left
            .iter()
            .zip(right)
            .map(|(&l, &r)| match rig.triangulate(l, r) {
                Some((p, gap)) if gap < 8.0 && p.z > 150.0 && p.z < 2500.0 => Some(p),
                _ => None,
            })
            .collect();
        self.frames.push(pts);
    }

    /// Average the frames (each aligned to the first) into a model.
    pub fn finish(&self, pivot_depth_mm: f64) -> Option<HeadModel> {
        let first = self.frames.first()?;
        let n = self.indices.len();
        let mut sum = vec![Vector3::zeros(); n];
        let mut cnt = vec![0usize; n];
        for f in &self.frames {
            let common: Vec<usize> = (0..n).filter(|&i| f[i].is_some() && first[i].is_some()).collect();
            if common.len() < 6 {
                continue;
            }
            let a: Vec<_> = common.iter().map(|&i| f[i].unwrap()).collect();
            let b: Vec<_> = common.iter().map(|&i| first[i].unwrap()).collect();
            let t = kabsch(&a, &b, &vec![1.0; a.len()]);
            for i in 0..n {
                if let Some(p) = f[i] {
                    sum[i] += t.apply(&p);
                    cnt[i] += 1;
                }
            }
        }
        let need = (self.frames.len() / 2).max(1);
        let keep: Vec<usize> = (0..n).filter(|&i| cnt[i] >= need).collect();
        if keep.len() < 8 {
            return None;
        }
        let pts: Vec<Vector3<f64>> = keep.iter().map(|&i| sum[i] / cnt[i] as f64).collect();
        let c = pts.iter().fold(Vector3::zeros(), |s, p| s + p) / pts.len() as f64;
        let points: Vec<Vector3<f64>> = pts.iter().map(|p| p - c).collect();
        // Face normal from a plane fit, pointing toward the camera (−z).
        let mut cov = Matrix3::zeros();
        for p in &points {
            cov += p * p.transpose();
        }
        let eig = cov.symmetric_eigen();
        let (imin, _) = eig.eigenvalues.iter().enumerate().min_by(|a, b| a.1.total_cmp(b.1))?;
        let mut normal: Vector3<f64> = eig.eigenvectors.column(imin).into_owned();
        if normal.z > 0.0 {
            normal = -normal;
        }
        Some(HeadModel {
            indices: keep.iter().map(|&i| self.indices[i]).collect(),
            points,
            reference: Pose { r: Rotation3::identity(), t: c },
            pivot: -normal * pivot_depth_mm,
        })
    }
}

#[derive(Clone, Debug)]
pub struct PoseSolution {
    /// Model -> left camera.
    pub pose: Pose,
    /// Weighted RMS reprojection error of inliers (px).
    pub rms_px: f64,
    /// Per model point: is it an outlier in the left / right view?
    pub outlier: Vec<[bool; 2]>,
    pub inliers: usize,
    pub iterations: usize,
}

/// Robust stereo reprojection solve.
pub struct PoseSolver {
    pub max_iter: usize,
    /// Noise floor for the robust scale (px).
    pub min_sigma: f64,
}

impl Default for PoseSolver {
    fn default() -> Self {
        PoseSolver { max_iter: 12, min_sigma: 0.4 }
    }
}

impl PoseSolver {
    /// `obs[v][k]`: pixel observation of model point k in view v (0 = left, 1 = right).
    pub fn solve(&self, rig: &Rig, model: &HeadModel, obs: [&[Option<[f64; 2]>]; 2], init: &Pose) -> Option<PoseSolution> {
        let n = model.points.len();
        let cams = [&rig.left, &rig.right];
        // Undistorted, normalised observations, and focal length to scale errors to pixels.
        let norm: Vec<Vec<Option<(f64, f64)>>> = (0..2)
            .map(|v| obs[v].iter().map(|o| o.map(|p| cams[v].undistort(p[0], p[1]))).collect())
            .collect();
        let fpx = [rig.left.f(), rig.right.f()];
        let total_obs: usize = norm.iter().map(|v| v.iter().filter(|o| o.is_some()).count()).sum();
        if total_obs < 8 {
            return None;
        }

        let project = |pose: &Pose, out: &mut Vec<Option<[f64; 2]>>| {
            out.clear();
            for v in 0..2 {
                for k in 0..n {
                    let Some((ox, oy)) = norm[v][k] else {
                        out.push(None);
                        continue;
                    };
                    let mut x = pose.apply(&model.points[k]);
                    if v == 1 {
                        x = rig.right_from_left.apply(&x);
                    }
                    if x.z <= 1.0 {
                        out.push(Some([1e4, 1e4]));
                        continue;
                    }
                    out.push(Some([(x.x / x.z - ox) * fpx[v], (x.y / x.z - oy) * fpx[v]]));
                }
            }
        };

        let mut pose = *init;
        let mut res = Vec::with_capacity(2 * n);
        let mut res_d = Vec::with_capacity(2 * n);
        let mut weights = vec![0.0; 2 * n];
        let mut sigma = 0.0;
        let mut iterations = 0;
        for it in 0..self.max_iter {
            iterations = it + 1;
            project(&pose, &mut res);
            // robust scale from the median error
            let mut errs: Vec<f64> = res.iter().flatten().map(|r| (r[0] * r[0] + r[1] * r[1]).sqrt()).collect();
            errs.sort_by(f64::total_cmp);
            sigma = (errs[errs.len() / 2] / 1.1774).max(self.min_sigma);
            for (w, r) in weights.iter_mut().zip(&res) {
                *w = match r {
                    None => 0.0,
                    Some(r) => {
                        let e = (r[0] * r[0] + r[1] * r[1]).sqrt();
                        if e <= 1.5 * sigma {
                            1.0
                        } else if e <= 5.0 * sigma {
                            1.5 * sigma / e
                        } else {
                            0.0
                        }
                    }
                };
            }
            // Numeric Jacobian for the update [ω, δt]: X = exp(ω) R m + t + δt
            let mut h = Matrix6::<f64>::zeros();
            let mut g = Vector6::<f64>::zeros();
            let eps = [1e-6, 1e-6, 1e-6, 1e-3, 1e-3, 1e-3];
            let mut cols: [Vec<Option<[f64; 2]>>; 6] = Default::default();
            for (j, col) in cols.iter_mut().enumerate() {
                let mut d = [0.0; 6];
                d[j] = eps[j];
                let p2 = perturb(&pose, &d);
                project(&p2, &mut res_d);
                *col = res_d
                    .iter()
                    .zip(&res)
                    .map(|(a, b)| match (a, b) {
                        (Some(a), Some(b)) => Some([(a[0] - b[0]) / eps[j], (a[1] - b[1]) / eps[j]]),
                        _ => None,
                    })
                    .collect();
            }
            for (k, r) in res.iter().enumerate() {
                let (Some(r), w) = (r, weights[k]) else { continue };
                if w == 0.0 {
                    continue;
                }
                for c in 0..2 {
                    let jrow: [f64; 6] = std::array::from_fn(|j| cols[j][k].map_or(0.0, |v| v[c]));
                    for a in 0..6 {
                        g[a] += w * jrow[a] * r[c];
                        for b in a..6 {
                            h[(a, b)] += w * jrow[a] * jrow[b];
                        }
                    }
                }
            }
            for a in 0..6 {
                for b in 0..a {
                    h[(a, b)] = h[(b, a)];
                }
                h[(a, a)] *= 1.0 + 1e-6;
            }
            let delta = h.cholesky()?.solve(&(-g));
            pose = perturb(&pose, delta.as_slice());
            let rot_step = Vector3::new(delta[0], delta[1], delta[2]).norm();
            let tr_step = Vector3::new(delta[3], delta[4], delta[5]).norm();
            if rot_step < 1e-7 && tr_step < 1e-4 && it >= 2 {
                break;
            }
        }
        project(&pose, &mut res);
        let mut outlier = vec![[false; 2]; n];
        let (mut se, mut sw, mut inliers) = (0.0, 0.0, 0);
        for (k, r) in res.iter().enumerate() {
            let Some(r) = r else { continue };
            let e2 = r[0] * r[0] + r[1] * r[1];
            if e2.sqrt() > 4.0 * sigma {
                outlier[k % n][k / n] = true;
            } else {
                se += e2;
                sw += 1.0;
                inliers += 1;
            }
        }
        if inliers < 8 {
            return None;
        }
        Some(PoseSolution { pose, rms_px: (se / sw).sqrt(), outlier, inliers, iterations })
    }
}

fn perturb(p: &Pose, d: &[f64]) -> Pose {
    Pose {
        r: Rotation3::from_scaled_axis(Vector3::new(d[0], d[1], d[2])) * p.r,
        t: p.t + Vector3::new(d[3], d[4], d[5]),
    }
}

/// Head pose relative to Recenter in opentrack's units and sign convention:
/// X, Y, Z (cm), yaw, pitch, roll (deg).
///
/// Axes: X + = the user's right, Y + = up, Z + = back, away from the camera.
/// Rotations, applied yaw → pitch → roll: yaw + = turn right, pitch + = look up,
/// roll + = tilt toward the right shoulder. This is opentrack's internal convention (its
/// SimConnect and X-Plane outputs pass yaw and roll straight through as heading and bank,
/// which are positive to the right), so the values can go to opentrack and to the game
/// protocols unchanged.
pub fn to_6dof(pose: &Pose, model: &HeadModel) -> [f64; 6] {
    let s = Matrix3::from_diagonal(&Vector3::new(-1.0, -1.0, 1.0));
    let rel = pose.r * model.reference.r.inverse();
    let m = s * rel.matrix() * s;
    // right-handed angles about X right, Y up, Z back (yaw + = left, roll + = left) ...
    let pitch = (-m[(1, 2)]).clamp(-1.0, 1.0).asin();
    let yaw = m[(0, 2)].atan2(m[(2, 2)]);
    let roll = m[(1, 0)].atan2(m[(1, 1)]);
    let p_now = pose.apply(&model.pivot);
    let p_ref = model.reference.apply(&model.pivot);
    let d = s * (p_now - p_ref) / 10.0;
    // ... flipped to opentrack's yaw + = right, roll + = right
    [d.x, d.y, d.z, -yaw.to_degrees(), pitch.to_degrees(), -roll.to_degrees()]
}

/// Starting pose from triangulated points (Kabsch), for when there is no previous frame.
pub fn initial_pose(rig: &Rig, model: &HeadModel, left: &[Option<[f64; 2]>], right: &[Option<[f64; 2]>]) -> Option<Pose> {
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for k in 0..model.points.len() {
        if let (Some(l), Some(r)) = (left[k], right[k]) {
            if let Some((p, gap)) = rig.triangulate(l, r) {
                if gap < 15.0 {
                    a.push(model.points[k]);
                    b.push(p);
                }
            }
        }
    }
    if a.len() < 6 {
        return None;
    }
    Some(kabsch(&a, &b, &vec![1.0; a.len()]))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rng(u64);
    impl Rng {
        fn u(&mut self) -> f64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((self.0 >> 11) as f64) / ((1u64 << 53) as f64)
        }
        fn g(&mut self) -> f64 {
            let (a, b) = (self.u().max(1e-12), self.u());
            (-2.0 * a.ln()).sqrt() * (std::f64::consts::TAU * b).cos()
        }
    }

    /// A rough rigid face: eye corners, nose, cheeks, forehead (mm, x right, y down, z away).
    fn face() -> Vec<Vector3<f64>> {
        let mut v = vec![
            Vector3::new(-45.0, 0.0, 8.0),
            Vector3::new(-15.0, 0.0, 2.0),
            Vector3::new(15.0, 0.0, 2.0),
            Vector3::new(45.0, 0.0, 8.0),
        ];
        for k in 0..7 {
            v.push(Vector3::new(0.0, k as f64 * 8.0, -4.0 - k as f64 * 3.5));
        }
        for &(x, y, z) in &[(-12.0, 50.0, -5.0), (12.0, 50.0, -5.0), (-18.0, 45.0, 0.0), (18.0, 45.0, 0.0), (-8.0, 54.0, -10.0), (8.0, 54.0, -10.0)] {
            v.push(Vector3::new(x, y, z));
        }
        for &(x, y, z) in &[(-55.0, 25.0, 15.0), (55.0, 25.0, 15.0), (-40.0, 35.0, 5.0), (40.0, 35.0, 5.0), (-30.0, 40.0, 0.0), (30.0, 40.0, 0.0), (-50.0, 15.0, 12.0), (50.0, 15.0, 12.0)] {
            v.push(Vector3::new(x, y, z));
        }
        for &(x, y, z) in &[(0.0, -25.0, 0.0), (0.0, -45.0, 3.0), (-25.0, -40.0, 6.0), (25.0, -40.0, 6.0)] {
            v.push(Vector3::new(x, y, z));
        }
        v
    }

    fn rig() -> Rig {
        Rig::new(&StereoCalibration::nominal(1280, 800, 70.0, 64.0))
    }

    fn observe(rig: &Rig, pts: &[Vector3<f64>], pose: &Pose, sigma: f64, rng: &mut Rng) -> [Vec<Option<[f64; 2]>>; 2] {
        let mut out: [Vec<Option<[f64; 2]>>; 2] = Default::default();
        for p in pts {
            let x = pose.apply(p);
            let (ul, vl) = rig.left.project(&x).unwrap();
            let (ur, vr) = rig.right.project(&rig.right_from_left.apply(&x)).unwrap();
            out[0].push(Some([ul + sigma * rng.g(), vl + sigma * rng.g()]));
            out[1].push(Some([ur + sigma * rng.g(), vr + sigma * rng.g()]));
        }
        out
    }

    fn build_model(rig: &Rig, pts: &[Vector3<f64>], at: &Pose, sigma: f64, rng: &mut Rng) -> HeadModel {
        let idx: Vec<usize> = (0..pts.len()).collect();
        let mut b = ReferenceBuilder::new(&idx, 60);
        while !b.is_done() {
            let o = observe(rig, pts, at, sigma, rng);
            let l: Vec<[f64; 2]> = o[0].iter().map(|p| p.unwrap()).collect();
            let r: Vec<[f64; 2]> = o[1].iter().map(|p| p.unwrap()).collect();
            b.add(rig, &l, &r);
        }
        b.finish(95.0).unwrap()
    }

    fn std(v: &[f64]) -> f64 {
        let m = v.iter().sum::<f64>() / v.len() as f64;
        (v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / v.len() as f64).sqrt()
    }

    /// Head still at 66 cm; landmark noise 0.6 px (≈0.7 % of eye spacing at 1280 px).
    /// Reprojection solve vs triangulate + Kabsch.
    #[test]
    fn jitter_reprojection_vs_kabsch() {
        let rig = rig();
        let pts = face();
        let at = Pose { r: Rotation3::from_scaled_axis(Vector3::new(0.05, 0.1, 0.0)), t: Vector3::new(32.0, 20.0, 660.0) };
        let mut rng = Rng(5);
        let model = build_model(&rig, &pts, &at, 0.6, &mut rng);
        let solver = PoseSolver::default();
        let (mut ours, mut naive) = (vec![Vec::new(); 6], vec![Vec::new(); 6]);
        for _ in 0..400 {
            let o = observe(&rig, &pts, &at, 0.6, &mut rng);
            let sol = solver.solve(&rig, &model, [&o[0], &o[1]], &model.reference).unwrap();
            let k = initial_pose(&rig, &model, &o[0], &o[1]).unwrap();
            let a = to_6dof(&sol.pose, &model);
            let b = to_6dof(&k, &model);
            for i in 0..6 {
                ours[i].push(a[i]);
                naive[i].push(b[i]);
            }
        }
        let so: Vec<f64> = ours.iter().map(|v| std(v)).collect();
        let sn: Vec<f64> = naive.iter().map(|v| std(v)).collect();
        eprintln!("reprojection  X {:.3} Y {:.3} Z {:.3} cm | yaw {:.3} pitch {:.3} roll {:.3} deg", so[0], so[1], so[2], so[3], so[4], so[5]);
        eprintln!("tri + Kabsch  X {:.3} Y {:.3} Z {:.3} cm | yaw {:.3} pitch {:.3} roll {:.3} deg", sn[0], sn[1], sn[2], sn[3], sn[4], sn[5]);
        for i in 3..6 {
            assert!(so[i] < 0.5, "rotation jitter axis {i}: {}", so[i]);
            assert!(so[i] < sn[i], "reprojection should beat Kabsch on axis {i}");
        }
    }

    #[test]
    fn recovers_known_motion_with_outliers() {
        let rig = rig();
        let pts = face();
        let at = Pose { r: Rotation3::identity(), t: Vector3::new(32.0, 0.0, 650.0) };
        let mut rng = Rng(9);
        let model = build_model(&rig, &pts, &at, 0.3, &mut rng);
        // turn 25° left (right-handed head yaw +, opentrack yaw −), look up 10°, move 3 cm right
        let s = Matrix3::from_diagonal(&Vector3::new(-1.0, -1.0, 1.0));
        let rh = Rotation3::from_axis_angle(&Vector3::y_axis(), 25f64.to_radians())
            * Rotation3::from_axis_angle(&Vector3::x_axis(), 10f64.to_radians());
        let rc = Rotation3::from_matrix_unchecked(s * rh.matrix() * s);
        // rotate about the pivot, then shift 30 mm toward the user's right (−x camera)
        let piv = model.reference.apply(&model.pivot);
        let moved_ref = Pose { r: rc * model.reference.r, t: piv + rc * (model.reference.t - piv) + Vector3::new(-30.0, 0.0, 0.0) };
        // true point positions = moved_ref applied to model points (model frame is centred)
        let truth_pts: Vec<Vector3<f64>> = model.points.iter().map(|p| moved_ref.apply(p)).collect();
        let mut o = observe(&rig, &truth_pts, &Pose::identity(), 0.3, &mut rng);
        // three gross outliers
        for k in [0, 5, 12] {
            o[0][k] = o[0][k].map(|p| [p[0] + 25.0, p[1] - 18.0]);
        }
        let init = initial_pose(&rig, &model, &o[0], &o[1]).unwrap();
        let sol = PoseSolver::default().solve(&rig, &model, [&o[0], &o[1]], &init).unwrap();
        let d = to_6dof(&sol.pose, &model);
        eprintln!("6dof {d:?} outliers {:?}", sol.outlier.iter().enumerate().filter(|(_, o)| o[0] || o[1]).map(|(k, _)| k).collect::<Vec<_>>());
        assert!((d[3] + 25.0).abs() < 0.3, "yaw {}", d[3]);
        assert!((d[4] - 10.0).abs() < 0.3, "pitch {}", d[4]);
        assert!(d[5].abs() < 0.3, "roll {}", d[5]);
        assert!((d[0] - 3.0).abs() < 0.15, "x {}", d[0]);
        assert!(d[1].abs() < 0.15 && d[2].abs() < 0.2, "y {} z {}", d[1], d[2]);
        assert!(sol.outlier[0][0] && sol.outlier[5][0] && sol.outlier[12][0]);
    }
}
