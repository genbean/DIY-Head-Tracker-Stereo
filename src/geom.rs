//! Camera model and small geometry helpers.
//!
//! Pixel coordinates are continuous: pixel i spans [i, i+1), so its centre is i + 0.5.
//! The same convention is used by the face landmarks and the checkerboard detector.
//!
//! Camera frame: x right in the image, y down, z forward (out of the lens).

use nalgebra::{Matrix3, Rotation3, Vector3};
use serde::{Deserialize, Serialize};

/// Pinhole camera with Brown–Conrady distortion (OpenCV's k1, k2, p1, p2, k3).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Intrinsics {
    pub fx: f64,
    pub fy: f64,
    pub cx: f64,
    pub cy: f64,
    /// k1, k2, p1, p2, k3
    pub dist: [f64; 5],
}

impl Intrinsics {
    /// A distortion-free camera with the given horizontal field of view.
    pub fn nominal(width: u32, height: u32, hfov_deg: f64) -> Intrinsics {
        let f = width as f64 / 2.0 / (hfov_deg.to_radians() / 2.0).tan();
        Intrinsics { fx: f, fy: f, cx: width as f64 / 2.0, cy: height as f64 / 2.0, dist: [0.0; 5] }
    }

    pub fn to_params(&self) -> [f64; 9] {
        let d = self.dist;
        [self.fx, self.fy, self.cx, self.cy, d[0], d[1], d[2], d[3], d[4]]
    }

    pub fn from_params(p: &[f64]) -> Intrinsics {
        Intrinsics { fx: p[0], fy: p[1], cx: p[2], cy: p[3], dist: [p[4], p[5], p[6], p[7], p[8]] }
    }

    /// Apply lens distortion to a normalised (z = 1) point.
    #[inline]
    pub fn distort(&self, x: f64, y: f64) -> (f64, f64) {
        let [k1, k2, p1, p2, k3] = self.dist;
        let r2 = x * x + y * y;
        let radial = 1.0 + r2 * (k1 + r2 * (k2 + r2 * k3));
        let xd = x * radial + 2.0 * p1 * x * y + p2 * (r2 + 2.0 * x * x);
        let yd = y * radial + p1 * (r2 + 2.0 * y * y) + 2.0 * p2 * x * y;
        (xd, yd)
    }

    /// Normalised point -> pixel.
    #[inline]
    pub fn normalised_to_pixel(&self, x: f64, y: f64) -> (f64, f64) {
        let (xd, yd) = self.distort(x, y);
        (self.fx * xd + self.cx, self.fy * yd + self.cy)
    }

    /// Camera-frame 3D point -> pixel. Returns None behind the camera.
    #[inline]
    pub fn project(&self, p: &Vector3<f64>) -> Option<(f64, f64)> {
        if p.z <= 1e-9 {
            return None;
        }
        Some(self.normalised_to_pixel(p.x / p.z, p.y / p.z))
    }

    /// Pixel -> normalised, distortion removed (iterative inverse).
    pub fn undistort(&self, u: f64, v: f64) -> (f64, f64) {
        let xd = (u - self.cx) / self.fx;
        let yd = (v - self.cy) / self.fy;
        if self.dist.iter().all(|&d| d == 0.0) {
            return (xd, yd);
        }
        // Newton's method on distort(x) = xd, with a numeric 2x2 Jacobian.
        let (mut x, mut y) = (xd, yd);
        for _ in 0..20 {
            let (fx, fy) = self.distort(x, y);
            let (ex, ey) = (fx - xd, fy - yd);
            if ex.abs() < 1e-12 && ey.abs() < 1e-12 {
                break;
            }
            let h = 1e-7;
            let (ax, ay) = self.distort(x + h, y);
            let (bx, by) = self.distort(x, y + h);
            let (j00, j10, j01, j11) = ((ax - fx) / h, (ay - fy) / h, (bx - fx) / h, (by - fy) / h);
            let det = j00 * j11 - j01 * j10;
            if det.abs() < 1e-12 {
                break;
            }
            x -= (j11 * ex - j01 * ey) / det;
            y -= (-j10 * ex + j00 * ey) / det;
        }
        (x, y)
    }

    /// Mean focal length in pixels.
    pub fn f(&self) -> f64 {
        0.5 * (self.fx + self.fy)
    }
}

/// Rigid transform: p' = R p + t.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub r: Rotation3<f64>,
    pub t: Vector3<f64>,
}

impl Pose {
    pub fn identity() -> Pose {
        Pose { r: Rotation3::identity(), t: Vector3::zeros() }
    }

    pub fn from_params(p: &[f64]) -> Pose {
        Pose { r: Rotation3::from_scaled_axis(Vector3::new(p[0], p[1], p[2])), t: Vector3::new(p[3], p[4], p[5]) }
    }

    pub fn to_params(&self) -> [f64; 6] {
        let w = self.r.scaled_axis();
        [w.x, w.y, w.z, self.t.x, self.t.y, self.t.z]
    }

    #[inline]
    pub fn apply(&self, p: &Vector3<f64>) -> Vector3<f64> {
        self.r * p + self.t
    }

    /// self after other: x -> self(other(x)).
    pub fn compose(&self, other: &Pose) -> Pose {
        Pose { r: self.r * other.r, t: self.r * other.t + self.t }
    }

    pub fn inverse(&self) -> Pose {
        let ri = self.r.inverse();
        Pose { r: ri, t: -(ri * self.t) }
    }
}

/// Least-squares rigid alignment (Kabsch): finds R, t minimising Σ w |R a + t - b|².
pub fn kabsch(a: &[Vector3<f64>], b: &[Vector3<f64>], w: &[f64]) -> Pose {
    let sw: f64 = w.iter().sum::<f64>().max(1e-12);
    let ca = a.iter().zip(w).fold(Vector3::zeros(), |s, (p, &wi)| s + p * wi) / sw;
    let cb = b.iter().zip(w).fold(Vector3::zeros(), |s, (p, &wi)| s + p * wi) / sw;
    let mut h = Matrix3::zeros();
    for ((pa, pb), &wi) in a.iter().zip(b).zip(w) {
        h += (pa - ca) * (pb - cb).transpose() * wi;
    }
    let svd = h.svd(true, true);
    let (u, vt) = (svd.u.unwrap(), svd.v_t.unwrap());
    let mut d = Matrix3::identity();
    if (vt.transpose() * u.transpose()).determinant() < 0.0 {
        d[(2, 2)] = -1.0;
    }
    let r = vt.transpose() * d * u.transpose();
    let r = Rotation3::from_matrix_unchecked(r);
    Pose { r, t: cb - r * ca }
}

/// Midpoint triangulation of two rays: camera A at the origin with direction `da`,
/// camera B with centre `cb` and direction `db` (both in A's frame).
/// Returns the 3D point and the closest distance between the rays.
pub fn triangulate_midpoint(da: &Vector3<f64>, cb: &Vector3<f64>, db: &Vector3<f64>) -> Option<(Vector3<f64>, f64)> {
    // Solve s*da - u*db = cb in the least-squares sense.
    let a = da.dot(da);
    let b = da.dot(db);
    let c = db.dot(db);
    let d = da.dot(cb);
    let e = db.dot(cb);
    let den = a * c - b * b;
    if den.abs() < 1e-12 {
        return None;
    }
    let s = (d * c - b * e) / den;
    let u = (b * d - a * e) / den;
    if s <= 0.0 || u <= 0.0 {
        return None;
    }
    let pa = da * s;
    let pb = cb + db * u;
    Some(((pa + pb) * 0.5, (pa - pb).norm()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undistort_inverts_distort() {
        let k = Intrinsics { fx: 900.0, fy: 905.0, cx: 640.0, cy: 400.0, dist: [-0.3, 0.12, 0.001, -0.002, -0.02] };
        for &(x, y) in &[(0.0, 0.0), (0.3, -0.2), (-0.5, 0.35), (0.6, 0.4)] {
            let (u, v) = k.normalised_to_pixel(x, y);
            let (xx, yy) = k.undistort(u, v);
            assert!((xx - x).abs() < 1e-9 && (yy - y).abs() < 1e-9, "{x},{y} -> {xx},{yy}");
        }
    }

    #[test]
    fn kabsch_recovers_transform() {
        let truth = Pose::from_params(&[0.1, -0.2, 0.05, 10.0, -5.0, 600.0]);
        let a: Vec<_> = (0..10).map(|i| Vector3::new(i as f64 * 7.0 - 30.0, (i * i) as f64 - 20.0, (i % 3) as f64 * 15.0)).collect();
        let b: Vec<_> = a.iter().map(|p| truth.apply(p)).collect();
        let est = kabsch(&a, &b, &vec![1.0; a.len()]);
        assert!((est.r.matrix() - truth.r.matrix()).norm() < 1e-9);
        assert!((est.t - truth.t).norm() < 1e-9);
    }

    #[test]
    fn midpoint_triangulation() {
        let p = Vector3::new(30.0, -20.0, 650.0);
        let cb = Vector3::new(64.0, 0.0, 0.0);
        let (x, gap) = triangulate_midpoint(&p, &cb, &(p - cb)).unwrap();
        assert!((x - p).norm() < 1e-9 && gap < 1e-9);
    }
}
