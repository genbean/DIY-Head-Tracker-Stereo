//! Stereo calibration: board, detector, solver, and the saved calibration file.

pub mod board;
pub mod detect;
pub mod guide;
pub mod solve;

pub use board::BoardSpec;
pub use detect::{detect, find_xcorners, Corners};
pub use solve::{calibrate_stereo, DistModel, StereoResult};

use crate::geom::{Intrinsics, Pose};
use nalgebra::{Rotation3, Vector3};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// What is saved to %APPDATA%\StereoHeadTracker\calibration.json.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StereoCalibration {
    /// Size of one lens image the calibration was made at.
    pub width: u32,
    pub height: u32,
    pub left: Intrinsics,
    pub right: Intrinsics,
    /// Right camera from left camera, rotation vector (radians).
    pub rvec: [f64; 3],
    /// Right camera from left camera, translation (mm).
    pub tvec: [f64; 3],
    pub rms_left: f64,
    pub rms_right: f64,
    pub rms: f64,
    pub views: usize,
    pub board: BoardSpec,
    /// Seconds since 1970.
    pub created_unix: u64,
    /// True for the built-in guess used before the first calibration.
    #[serde(default)]
    pub nominal: bool,
}

impl StereoCalibration {
    pub fn from_result(r: &StereoResult, width: u32, height: u32, board: BoardSpec) -> StereoCalibration {
        let p = r.right_from_left.to_params();
        StereoCalibration {
            width,
            height,
            left: r.left,
            right: r.right,
            rvec: [p[0], p[1], p[2]],
            tvec: [p[3], p[4], p[5]],
            rms_left: r.rms_left,
            rms_right: r.rms_right,
            rms: r.rms,
            views: r.used_views,
            board,
            created_unix: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
            nominal: false,
        }
    }

    /// A rough stand-in so tracking can be tried before calibrating: no distortion, the
    /// given field of view, lenses `baseline_mm` apart and parallel.
    pub fn nominal(width: u32, height: u32, hfov_deg: f64, baseline_mm: f64) -> StereoCalibration {
        let k = Intrinsics::nominal(width, height, hfov_deg);
        StereoCalibration {
            width,
            height,
            left: k,
            right: k,
            rvec: [0.0; 3],
            // the right camera sits at +x in the left camera's frame, so X_right = X_left - b
            tvec: [-baseline_mm, 0.0, 0.0],
            rms_left: f64::NAN,
            rms_right: f64::NAN,
            rms: f64::NAN,
            views: 0,
            board: BoardSpec::default(),
            created_unix: 0,
            nominal: true,
        }
    }

    /// The same rig with the right image shifted down by `dy` px (up if negative), as measured
    /// by `align::lens_offset`. Real lenses are never perfectly level: the SVPRO camera's right
    /// image sits about 32 px lower than the left, and a nominal rig without it cannot
    /// triangulate anything (the rays miss each other by ~20 mm at 60 cm).
    pub fn with_vertical_offset(mut self, dy: f64) -> StereoCalibration {
        self.right.cy += dy;
        self
    }

    pub fn right_from_left(&self) -> Pose {
        Pose { r: Rotation3::from_scaled_axis(Vector3::from(self.rvec)), t: Vector3::from(self.tvec) }
    }

    pub fn baseline_mm(&self) -> f64 {
        Vector3::from(self.tvec).norm()
    }

    /// The same calibration for images scaled by `s` (e.g. 0.5 for half resolution).
    pub fn scaled(&self, width: u32, height: u32) -> StereoCalibration {
        let sx = width as f64 / self.width as f64;
        let sy = height as f64 / self.height as f64;
        let sc = |k: &Intrinsics| Intrinsics { fx: k.fx * sx, fy: k.fy * sy, cx: k.cx * sx, cy: k.cy * sy, dist: k.dist };
        StereoCalibration { width, height, left: sc(&self.left), right: sc(&self.right), ..self.clone() }
    }

    pub fn load(path: &Path) -> anyhow::Result<StereoCalibration> {
        Ok(serde_json::from_str(&std::fs::read_to_string(path)?)?)
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(path, serde_json::to_string_pretty(self)?)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::GrayImage;

    fn lcg(seed: &mut u64) -> f64 {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((*seed >> 11) as f64) / ((1u64 << 53) as f64)
    }

    fn noisy(mut img: GrayImage, sigma: f64, seed: &mut u64) -> GrayImage {
        for v in img.data.iter_mut() {
            // sum of uniforms ~ gaussian
            let n: f64 = (0..4).map(|_| lcg(seed)).sum::<f64>() - 2.0;
            *v = (*v as f64 + n * sigma * 1.732).round().clamp(0.0, 255.0) as u8;
        }
        img
    }

    fn truth() -> (Intrinsics, Intrinsics, Pose) {
        let kl = Intrinsics { fx: 760.0, fy: 762.0, cx: 322.0, cy: 236.0, dist: [-0.12, 0.05, 0.0005, -0.0004, 0.0] };
        let kr = Intrinsics { fx: 765.0, fy: 766.0, cx: 318.0, cy: 242.0, dist: [-0.10, 0.03, -0.0003, 0.0006, 0.0] };
        let rel = Pose::from_params(&[0.004, -0.01, 0.003, -64.2, 0.4, 0.8]);
        (kl, kr, rel)
    }

    /// Board poses (board -> left camera) spread around like a user would hold it.
    fn board_poses(spec: &BoardSpec, n: usize) -> Vec<Pose> {
        let (bw, bh) = (spec.cols as f64 * spec.square_mm, spec.rows as f64 * spec.square_mm);
        let mut seed = 7u64;
        (0..n)
            .map(|_| {
                let rx = (lcg(&mut seed) - 0.5) * 0.8;
                let ry = (lcg(&mut seed) - 0.5) * 0.8;
                let rz = (lcg(&mut seed) - 0.5) * 0.6;
                let z = 520.0 + lcg(&mut seed) * 280.0;
                let x = (lcg(&mut seed) - 0.5) * 0.25 * z + 32.0;
                let y = (lcg(&mut seed) - 0.5) * 0.18 * z;
                let r = Rotation3::from_scaled_axis(Vector3::new(rx, ry, rz));
                // rotate about the board centre
                let c = Vector3::new(bw / 2.0, bh / 2.0, 0.0);
                Pose { r, t: Vector3::new(x, y, z) - r * c }
            })
            .collect()
    }

    #[test]
    fn detector_finds_board_in_order() {
        let spec = BoardSpec::default();
        let (kl, _, _) = truth();
        let obj = spec.object_points();
        let mut seed = 3u64;
        let mut found = 0;
        let mut max_err: f64 = 0.0;
        let poses = board_poses(&spec, 8);
        for pose in &poses {
            let img = noisy(spec.render(&kl, pose, 640, 480, 110.0), 2.0, &mut seed);
            let Some(c) = detect(&img, &spec) else { continue };
            found += 1;
            assert_eq!(c.len(), obj.len());
            for (p, q) in obj.iter().zip(&c) {
                let (u, v) = kl.project(&pose.apply(p)).unwrap();
                max_err = max_err.max(((u - q[0]).powi(2) + (v - q[1]).powi(2)).sqrt());
            }
        }
        assert!(found >= 7, "found {found} of 8");
        assert!(max_err < 0.35, "max corner error {max_err} px");
    }

    /// Up close, the letters of the caption printed under the board look like X-corners and sit
    /// where the next row of corners would be. The grid used to grow into them and was then
    /// rejected for having too many corners.
    #[test]
    fn detector_ignores_print_beside_the_board() {
        let spec = BoardSpec::default();
        let (kl, _, _) = truth();
        let (bw, bh) = (spec.cols as f64 * spec.square_mm, spec.rows as f64 * spec.square_mm);
        let pose = Pose { r: Rotation3::identity(), t: Vector3::new(-bw / 2.0 + 32.0, -bh / 2.0, 420.0) };
        let plain = spec.render(&kl, &pose, 640, 480, 110.0);
        assert!(detect(&plain, &spec).is_some(), "the plain board must be found");
        // a row of small X marks 1.25 squares below the bottom row of corners: under 7 of the 9
        // columns, and under all 9 (then two complete 9 × 6 blocks could be cut from the grid)
        for marks in [1..8, 0..9] {
            let mut img = plain.clone();
            for i in marks.clone() {
                let p = Vector3::new(i as f64 * spec.square_mm, (spec.rows as f64 + 0.25) * spec.square_mm, 0.0);
                let (u, v) = kl.project(&pose.apply(&p)).unwrap();
                for dy in -6i64..6 {
                    for dx in -6i64..6 {
                        let (x, y) = (u as i64 + dx, v as i64 + dy);
                        img.data[(y * 640 + x) as usize] = if (dx < 0) != (dy < 0) { 20 } else { 235 };
                    }
                }
            }
            let c = detect(&img, &spec).unwrap_or_else(|| panic!("board missed with print under columns {marks:?}"));
            for (p, q) in spec.object_points().iter().zip(&c) {
                let (u, v) = kl.project(&pose.apply(p)).unwrap();
                assert!(((u - q[0]).powi(2) + (v - q[1]).powi(2)).sqrt() < 0.5, "corner off the board ({marks:?})");
            }
        }
    }

    #[test]
    fn detector_handles_upside_down_board() {
        let spec = BoardSpec::default();
        let (kl, _, _) = truth();
        let (bw, bh) = (spec.cols as f64 * spec.square_mm, spec.rows as f64 * spec.square_mm);
        let c = Vector3::new(bw / 2.0, bh / 2.0, 0.0);
        let obj = spec.object_points();
        for ang in [0.0f64, 1.2, std::f64::consts::PI, -2.0] {
            let r = Rotation3::from_scaled_axis(Vector3::new(0.1, 0.15, ang));
            let pose = Pose { r, t: Vector3::new(30.0, 10.0, 600.0) - r * c };
            let img = spec.render(&kl, &pose, 640, 480, 110.0);
            let corners = detect(&img, &spec).expect("board not found");
            let (u, v) = kl.project(&pose.apply(&obj[0])).unwrap();
            assert!((u - corners[0][0]).abs() < 0.5 && (v - corners[0][1]).abs() < 0.5, "angle {ang}: wrong origin");
        }
    }

    #[test]
    fn stereo_calibration_recovers_truth() {
        let spec = BoardSpec::default();
        let (kl, kr, rel) = truth();
        let obj = spec.object_points();
        let mut seed = 11u64;
        let (mut lv, mut rv) = (Vec::new(), Vec::new());
        for pose in board_poses(&spec, 16) {
            let il = noisy(spec.render(&kl, &pose, 640, 480, 110.0), 2.0, &mut seed);
            let ir = noisy(spec.render(&kr, &rel.compose(&pose), 640, 480, 110.0), 2.0, &mut seed);
            if let (Some(a), Some(b)) = (detect(&il, &spec), detect(&ir, &spec)) {
                lv.push(a);
                rv.push(b);
            }
        }
        assert!(lv.len() >= 12, "only {} pairs detected", lv.len());
        let res = calibrate_stereo(&obj, &lv, &rv, 640, 480, DistModel::K1K2P1P2).unwrap();
        eprintln!(
            "rms L {:.3} R {:.3}; fx {:.2}/{:.2}; T {:?}",
            res.rms_left, res.rms_right, res.left.fx, res.right.fx, res.right_from_left.t
        );
        assert!(res.rms < 0.25, "rms {}", res.rms);
        assert!((res.left.fx - kl.fx).abs() / kl.fx < 0.01);
        assert!((res.right.fy - kr.fy).abs() / kr.fy < 0.01);
        assert!((res.left.cx - kl.cx).abs() < 3.0 && (res.left.cy - kl.cy).abs() < 3.0);
        assert!((res.right_from_left.t - rel.t).norm() < 1.0, "T {:?}", res.right_from_left.t);
        assert!(res.right_from_left.r.angle_to(&rel.r).to_degrees() < 0.15);
    }

    #[test]
    fn nominal_rig_with_vertical_offset_triangulates_misaligned_lenses() {
        use crate::pose::Rig;
        let nominal = StereoCalibration::nominal(1280, 800, 70.0, 64.0);
        // a face point 60 cm away, seen by a camera whose right image sits 31.7 px lower
        let p = Vector3::new(30.0, -20.0, 600.0);
        let (ul, vl) = nominal.left.project(&p).unwrap();
        let (ur, vr) = nominal.right.project(&nominal.right_from_left().apply(&p)).unwrap();
        let (pl, pr) = ([ul, vl], [ur, vr + 31.7]);

        let (_, gap) = Rig::new(&nominal).triangulate(pl, pr).unwrap();
        assert!(gap > 8.0, "without the offset the rays miss by {gap:.1} mm (the recenter limit is 8)");

        let (q, gap) = Rig::new(&nominal.clone().with_vertical_offset(31.7)).triangulate(pl, pr).unwrap();
        assert!(gap < 0.01, "gap {gap}");
        assert!((q - p).norm() < 0.01, "{q:?}");
    }

    #[test]
    fn writes_printables() {
        let dir = std::env::temp_dir().join("sht_board_test");
        std::fs::create_dir_all(&dir).unwrap();
        let spec = BoardSpec::default();
        spec.write_pdf(&dir.join("a4.pdf"), 297.0, 210.0, "A4").unwrap();
        spec.write_png(&dir.join("b.png"), 100.0, 10.0).unwrap();
        let pdf = std::fs::read(dir.join("a4.pdf")).unwrap();
        assert!(pdf.starts_with(b"%PDF") && pdf.ends_with(b"%%EOF\n"));
    }

    #[test]
    fn square_size_from_measured_sides() {
        use super::board::parse_inches;
        let b = BoardSpec::default();
        // the print that shrank: 9 7/16 in across 10 squares, 6 9/16 in across 7
        let (l, s) = (parse_inches("9-7/16").unwrap() * 25.4, parse_inches("6 9/16\"").unwrap() * 25.4);
        let sq = b.square_from_spans(l, s).unwrap();
        assert!((sq - (239.7125 + 166.6875) / 17.0).abs() < 1e-9 && (sq - 23.906).abs() < 0.001, "{sq}");
        assert_eq!(b.square_from_spans(250.0, 0.0), Some(25.0));
        assert_eq!(b.square_from_spans(0.0, 175.0), Some(25.0));
        assert_eq!(b.square_from_spans(0.0, 0.0), None);
        assert_eq!(parse_inches("9.4375"), Some(9.4375));
        assert_eq!(parse_inches("7/16"), Some(0.4375));
        assert_eq!(parse_inches("9 7/16 in"), Some(9.4375));
        assert_eq!(parse_inches("9/0"), None);
        assert_eq!(parse_inches("abc"), None);
    }

    /// US Letter: the page is exactly 11 x 8.5 in, squares exactly 25 mm, the viewer is asked
    /// not to scale it, and the check line gives inches too.
    #[test]
    fn letter_pdf_is_true_to_size() {
        let dir = std::env::temp_dir().join("sht_board_test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("letter.pdf");
        BoardSpec::default().write_pdf(&path, 279.4, 215.9, "US Letter landscape").unwrap();
        let pdf = String::from_utf8(std::fs::read(&path).unwrap()).unwrap();
        assert!(pdf.contains("/MediaBox [0 0 792.000 612.000]"));
        assert!(pdf.contains("/PrintScaling /None"));
        assert!(pdf.contains("10 squares across = 250 mm (9.84 in)"));
        let squares: Vec<&str> = pdf.lines().filter(|l| l.ends_with(" re")).collect();
        assert_eq!(squares.len(), 35); // half of 10 x 7
        assert!(squares.iter().all(|l| l.contains(" 70.866 70.866 re")), "25 mm = 70.866 pt");
        // the board spans 10 squares and sits inside the page with room for printer margins
        let xs: Vec<f64> = squares.iter().map(|l| l.split(' ').next().unwrap().parse().unwrap()).collect();
        let (lo, hi) = (xs.iter().cloned().fold(f64::MAX, f64::min), xs.iter().cloned().fold(f64::MIN, f64::max) + 70.866);
        assert!(((hi - lo) / 72.0 * 25.4 - 250.0).abs() < 0.01);
        assert!(lo > 36.0 && 792.0 - hi > 36.0, "half-inch margins");
    }
}
