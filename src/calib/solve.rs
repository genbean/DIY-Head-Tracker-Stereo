//! Camera calibration from checkerboard views (Zhang's method), then stereo bundle adjustment.

use crate::geom::{Intrinsics, Pose};
use crate::lm::{self, BlockProblem, LmOptions};
use anyhow::{bail, Result};
use nalgebra::{DMatrix, Matrix3, Rotation3, Vector3};

/// Distortion terms to estimate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DistModel {
    /// k1, k2, p1, p2 (k3 fixed at 0). Right for most small lenses.
    K1K2P1P2,
    /// k1, k2, p1, p2, k3.
    Full,
}

impl DistModel {
    /// Intrinsic parameter indices (fx, fy, cx, cy, k1, k2, p1, p2, k3) held fixed.
    fn fixed(&self) -> Vec<usize> {
        match self {
            DistModel::K1K2P1P2 => vec![8],
            DistModel::Full => vec![],
        }
    }
}

/// Homography from board plane (x, y) to pixels, by normalised DLT.
pub fn homography(obj: &[[f64; 2]], img: &[[f64; 2]]) -> Option<Matrix3<f64>> {
    let n = obj.len();
    if n < 4 {
        return None;
    }
    let norm = |p: &[[f64; 2]]| -> Matrix3<f64> {
        let (mx, my) = p.iter().fold((0.0, 0.0), |a, q| (a.0 + q[0], a.1 + q[1]));
        let (mx, my) = (mx / n as f64, my / n as f64);
        let d = p.iter().map(|q| ((q[0] - mx).powi(2) + (q[1] - my).powi(2)).sqrt()).sum::<f64>() / n as f64;
        let s = std::f64::consts::SQRT_2 / d.max(1e-12);
        Matrix3::new(s, 0.0, -s * mx, 0.0, s, -s * my, 0.0, 0.0, 1.0)
    };
    let (ta, tb) = (norm(obj), norm(img));
    let mut a = DMatrix::<f64>::zeros(2 * n, 9);
    for k in 0..n {
        let p = ta * Vector3::new(obj[k][0], obj[k][1], 1.0);
        let q = tb * Vector3::new(img[k][0], img[k][1], 1.0);
        let (x, y, u, v) = (p.x, p.y, q.x, q.y);
        let r0 = [-x, -y, -1.0, 0.0, 0.0, 0.0, u * x, u * y, u];
        let r1 = [0.0, 0.0, 0.0, -x, -y, -1.0, v * x, v * y, v];
        for c in 0..9 {
            a[(2 * k, c)] = r0[c];
            a[(2 * k + 1, c)] = r1[c];
        }
    }
    let ata = a.transpose() * &a;
    let eig = ata.symmetric_eigen();
    let (imin, _) = eig.eigenvalues.iter().enumerate().min_by(|a, b| a.1.total_cmp(b.1))?;
    let h = eig.eigenvectors.column(imin);
    let hn = Matrix3::new(h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7], h[8]);
    let hm = tb.try_inverse()? * hn * ta;
    Some(hm / hm[(2, 2)])
}

/// Focal length from homographies, with the principal point at the image centre,
/// square pixels and no skew (Zhang's constraints solved for 1/f²).
fn init_focal(homs: &[Matrix3<f64>], cx: f64, cy: f64, fallback: f64) -> f64 {
    let t = Matrix3::new(1.0, 0.0, -cx, 0.0, 1.0, -cy, 0.0, 0.0, 1.0);
    let (mut num, mut den) = (0.0, 0.0);
    for h in homs {
        let h = t * h;
        let (a1, b1, c1) = (h[(0, 0)], h[(1, 0)], h[(2, 0)]);
        let (a2, b2, c2) = (h[(0, 1)], h[(1, 1)], h[(2, 1)]);
        // (a1a2 + b1b2) x + c1c2 = 0 ;  (a1²+b1²-a2²-b2²) x + (c1²-c2²) = 0, with x = 1/f²
        let rows = [(a1 * a2 + b1 * b2, c1 * c2), (a1 * a1 + b1 * b1 - a2 * a2 - b2 * b2, c1 * c1 - c2 * c2)];
        for (a, b) in rows {
            // scale each equation so all images weigh about the same
            let s = 1.0 / (a.abs() + b.abs() * fallback * fallback).max(1e-300);
            num += -(a * s) * (b * s);
            den += (a * s) * (a * s);
        }
    }
    let x = num / den;
    if x.is_finite() && x > 0.0 {
        let f = 1.0 / x.sqrt();
        if f > 0.2 * fallback && f < 5.0 * fallback {
            return f;
        }
    }
    fallback
}

/// Board pose from a homography and intrinsics (distortion ignored).
fn pose_from_h(h: &Matrix3<f64>, k: &Intrinsics) -> Pose {
    let kinv = Matrix3::new(1.0 / k.fx, 0.0, -k.cx / k.fx, 0.0, 1.0 / k.fy, -k.cy / k.fy, 0.0, 0.0, 1.0);
    let m = kinv * h;
    let (c1, c2, c3) = (m.column(0).into_owned(), m.column(1).into_owned(), m.column(2).into_owned());
    let mut lam = 1.0 / c1.norm();
    if (c3 * lam).z < 0.0 {
        lam = -lam;
    }
    let r1 = c1 * lam;
    let r2 = c2 * lam;
    let r3 = r1.cross(&r2);
    let r = Matrix3::from_columns(&[r1, r2, r3]);
    let svd = r.svd(true, true);
    let mut ro = svd.u.unwrap() * svd.v_t.unwrap();
    if ro.determinant() < 0.0 {
        ro = -ro;
    }
    Pose { r: Rotation3::from_matrix_unchecked(ro), t: c3 * lam }
}

/// One camera's view of the board.
pub type View = Vec<[f64; 2]>;

struct MonoProblem<'a> {
    obj: &'a [Vector3<f64>],
    views: &'a [View],
}

impl BlockProblem for MonoProblem<'_> {
    fn n_global(&self) -> usize {
        9
    }
    fn n_local(&self) -> usize {
        6
    }
    fn n_blocks(&self) -> usize {
        self.views.len()
    }
    fn residuals(&self, g: &[f64], l: &[f64], b: usize, out: &mut Vec<f64>) {
        out.clear();
        let k = Intrinsics::from_params(g);
        let pose = Pose::from_params(l);
        for (p, q) in self.obj.iter().zip(&self.views[b]) {
            match k.project(&pose.apply(p)) {
                Some((u, v)) => {
                    out.push(u - q[0]);
                    out.push(v - q[1]);
                }
                None => {
                    out.push(1e3);
                    out.push(1e3);
                }
            }
        }
    }
}

pub struct MonoResult {
    pub k: Intrinsics,
    pub poses: Vec<Pose>,
    pub rms: f64,
}

/// Calibrate one camera.
pub fn calibrate_mono(obj: &[Vector3<f64>], views: &[View], width: u32, height: u32, model: DistModel) -> Result<MonoResult> {
    if views.len() < 3 {
        bail!("need at least 3 board views, have {}", views.len());
    }
    let obj2: Vec<[f64; 2]> = obj.iter().map(|p| [p.x, p.y]).collect();
    let homs: Vec<Matrix3<f64>> = views.iter().filter_map(|v| homography(&obj2, v)).collect();
    if homs.len() != views.len() {
        bail!("homography failed for a view");
    }
    let (cx, cy) = (width as f64 / 2.0, height as f64 / 2.0);
    let f = init_focal(&homs, cx, cy, width as f64);
    let k0 = Intrinsics { fx: f, fy: f, cx, cy, dist: [0.0; 5] };
    let mut local: Vec<f64> = homs.iter().flat_map(|h| pose_from_h(h, &k0).to_params()).collect();
    let mut global = k0.to_params().to_vec();
    let prob = MonoProblem { obj, views };
    // First without distortion, then with it.
    lm::solve(&prob, &mut global, &mut local, &LmOptions { fixed: vec![4, 5, 6, 7, 8], max_iter: 50, ..Default::default() });
    let rep = lm::solve(&prob, &mut global, &mut local, &LmOptions { fixed: model.fixed(), max_iter: 200, ..Default::default() });
    let rms = (rep.final_cost / (rep.residual_count as f64 / 2.0)).sqrt();
    Ok(MonoResult {
        k: Intrinsics::from_params(&global),
        poses: local.chunks(6).map(Pose::from_params).collect(),
        rms,
    })
}

struct StereoProblem<'a> {
    obj: &'a [Vector3<f64>],
    left: &'a [View],
    right: &'a [View],
}

impl BlockProblem for StereoProblem<'_> {
    fn n_global(&self) -> usize {
        24
    }
    fn n_local(&self) -> usize {
        6
    }
    fn n_blocks(&self) -> usize {
        self.left.len()
    }
    fn residuals(&self, g: &[f64], l: &[f64], b: usize, out: &mut Vec<f64>) {
        out.clear();
        let kl = Intrinsics::from_params(&g[0..9]);
        let kr = Intrinsics::from_params(&g[9..18]);
        let rl = Pose::from_params(&g[18..24]);
        let pl = Pose::from_params(l);
        let pr = rl.compose(&pl);
        for (cam, pose, view) in [(&kl, &pl, &self.left[b]), (&kr, &pr, &self.right[b])] {
            for (p, q) in self.obj.iter().zip(view) {
                match cam.project(&pose.apply(p)) {
                    Some((u, v)) => {
                        out.push(u - q[0]);
                        out.push(v - q[1]);
                    }
                    None => {
                        out.push(1e3);
                        out.push(1e3);
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct StereoResult {
    pub left: Intrinsics,
    pub right: Intrinsics,
    /// Right camera from left camera: X_right = R X_left + T (mm).
    pub right_from_left: Pose,
    pub rms_left: f64,
    pub rms_right: f64,
    pub rms: f64,
    /// RMS per board pair (both views), in input order; NaN for pairs dropped as outliers.
    pub per_view_rms: Vec<f64>,
    pub used_views: usize,
}

fn rms_of(r: &[f64]) -> f64 {
    (r.iter().map(|v| v * v).sum::<f64>() / (r.len() as f64 / 2.0)).sqrt()
}

fn stereo_once(obj: &[Vector3<f64>], left: &[View], right: &[View], width: u32, height: u32, model: DistModel) -> Result<(StereoResult, Vec<f64>)> {
    let ml = calibrate_mono(obj, left, width, height, model)?;
    let mr = calibrate_mono(obj, right, width, height, model)?;
    // Relative pose per pair; take the one with the median baseline as a robust start.
    let mut rel: Vec<Pose> = ml.poses.iter().zip(&mr.poses).map(|(pl, pr)| pr.compose(&pl.inverse())).collect();
    rel.sort_by(|a, b| a.t.norm().total_cmp(&b.t.norm()));
    let start = rel[rel.len() / 2];
    let mut global: Vec<f64> = ml.k.to_params().iter().chain(mr.k.to_params().iter()).copied().collect();
    global.extend(start.to_params());
    let mut local: Vec<f64> = ml.poses.iter().flat_map(|p| p.to_params()).collect();
    let prob = StereoProblem { obj, left, right };
    let mut fixed = model.fixed();
    fixed.extend(model.fixed().iter().map(|i| i + 9));
    lm::solve(&prob, &mut global, &mut local, &LmOptions { fixed, max_iter: 200, ..Default::default() });

    let mut per = Vec::new();
    let (mut rl, mut rr) = (Vec::new(), Vec::new());
    let mut buf = Vec::new();
    let n = obj.len() * 2;
    for b in 0..left.len() {
        prob.residuals(&global, &local[b * 6..b * 6 + 6], b, &mut buf);
        per.push(rms_of(&buf));
        rl.extend_from_slice(&buf[..n]);
        rr.extend_from_slice(&buf[n..]);
    }
    let all: Vec<f64> = rl.iter().chain(&rr).copied().collect();
    Ok((
        StereoResult {
            left: Intrinsics::from_params(&global[0..9]),
            right: Intrinsics::from_params(&global[9..18]),
            right_from_left: Pose::from_params(&global[18..24]),
            rms_left: rms_of(&rl),
            rms_right: rms_of(&rr),
            rms: rms_of(&all),
            per_view_rms: per.clone(),
            used_views: left.len(),
        },
        per,
    ))
}

/// Full stereo calibration. Pairs whose error is far above the rest (a blurred or
/// mis-detected capture) are dropped once and the solve repeated.
pub fn calibrate_stereo(obj: &[Vector3<f64>], left: &[View], right: &[View], width: u32, height: u32, model: DistModel) -> Result<StereoResult> {
    if left.len() != right.len() {
        bail!("left/right view counts differ");
    }
    if left.len() < 5 {
        bail!("need at least 5 board poses, have {}", left.len());
    }
    let (res, per) = stereo_once(obj, left, right, width, height, model)?;
    let mut sorted = per.clone();
    sorted.sort_by(f64::total_cmp);
    let med = sorted[sorted.len() / 2];
    let limit = (3.0 * med).max(0.5);
    let keep: Vec<usize> = (0..per.len()).filter(|&i| per[i] <= limit).collect();
    if keep.len() == per.len() || keep.len() < 5 {
        return Ok(res);
    }
    let l2: Vec<View> = keep.iter().map(|&i| left[i].clone()).collect();
    let r2: Vec<View> = keep.iter().map(|&i| right[i].clone()).collect();
    let (mut res2, per2) = stereo_once(obj, &l2, &r2, width, height, model)?;
    let mut full = vec![f64::NAN; per.len()];
    for (k, &i) in keep.iter().enumerate() {
        full[i] = per2[k];
    }
    res2.per_view_rms = full;
    res2.used_views = keep.len();
    Ok(res2)
}
