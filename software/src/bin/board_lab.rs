//! Run the checkerboard detector over a recorded clip (`record_clip`) and say how often, and at
//! which stage, it misses the board.
//!
//! Usage: board_lab CLIP_DIR [--cols 9 --rows 6] [--save OUT_DIR] [--csv FILE]
//!   --save writes the frames it missed, with the corners it found marked.

use anyhow::{Context, Result};
use std::path::PathBuf;
use stereo_headtracker::calib::detect::{detect, diagnose};
use stereo_headtracker::calib::solve::homography;
use nalgebra::{Matrix3, Vector3};
use stereo_headtracker::calib::{BoardSpec, StereoCalibration};
use stereo_headtracker::imgproc::load_gray;
use stereo_headtracker::pose::Rig;
use stereo_headtracker::settings;

/// The board's shape, from its corners triangulated in both lenses: each frame's corners get a
/// best-fit plane, and each corner's distance from it is averaged over the frames. A flat board
/// averages to zero everywhere; a bent one keeps its shape while the noise averages out.
struct Flatness {
    sum: Vec<f64>,
    sum2: Vec<f64>,
    frames: usize,
    dist_mm: Vec<f64>,
    square_mm: Vec<f64>,
}

impl Flatness {
    fn new(n: usize) -> Flatness {
        Flatness { sum: vec![0.0; n], sum2: vec![0.0; n], frames: 0, dist_mm: Vec::new(), square_mm: Vec::new() }
    }

    fn add(&mut self, rig: &Rig, spec: &BoardSpec, l: &[[f64; 2]], r: &[[f64; 2]]) {
        let Some(p): Option<Vec<Vector3<f64>>> = l.iter().zip(r).map(|(a, b)| rig.triangulate(*a, *b).map(|t| t.0)).collect() else {
            return;
        };
        let c = p.iter().sum::<Vector3<f64>>() / p.len() as f64;
        let mut m = Matrix3::zeros();
        for q in &p {
            let d = q - c;
            m += d * d.transpose();
        }
        let e = m.symmetric_eigen();
        let k = (0..3).min_by(|&a, &b| e.eigenvalues[a].total_cmp(&e.eigenvalues[b])).unwrap();
        let mut nrm: Vector3<f64> = e.eigenvectors.column(k).into();
        // the normal toward the camera, so "toward you" has the same sign in every frame
        if nrm.dot(&c) > 0.0 {
            nrm = -nrm;
        }
        for (i, q) in p.iter().enumerate() {
            let d = (q - c).dot(&nrm);
            self.sum[i] += d;
            self.sum2[i] += d * d;
        }
        self.frames += 1;
        self.dist_mm.push(c.norm());
        // every square side on the board, averaged
        let (mut s, mut k) = (0.0, 0);
        for j in 0..spec.rows {
            for i in 0..spec.cols {
                let a = p[j * spec.cols + i];
                if i + 1 < spec.cols {
                    s += (p[j * spec.cols + i + 1] - a).norm();
                    k += 1;
                }
                if j + 1 < spec.rows {
                    s += (p[(j + 1) * spec.cols + i] - a).norm();
                    k += 1;
                }
            }
        }
        self.square_mm.push(s / k as f64);
    }

    fn report(&self, spec: &BoardSpec) {
        let n = self.frames.max(1) as f64;
        println!("\nboard shape from {} frames, board {:.0}-{:.0} mm from the camera", self.frames,
            self.dist_mm.iter().copied().fold(f64::MAX, f64::min), self.dist_mm.iter().copied().fold(0.0, f64::max));
        println!("mean distance of each corner from the frame's best-fit plane (mm, + toward the camera):");
        let mean: Vec<f64> = self.sum.iter().map(|s| s / n).collect();
        for j in 0..spec.rows {
            let row: Vec<String> = (0..spec.cols).map(|i| format!("{:+5.2}", mean[j * spec.cols + i])).collect();
            println!("  {}", row.join(" "));
        }
        let shape_rms = (mean.iter().map(|m| m * m).sum::<f64>() / mean.len() as f64).sqrt();
        let (lo, hi) = mean.iter().fold((f64::MAX, f64::MIN), |(a, b), &m| (a.min(m), b.max(m)));
        let noise = (self.sum2.iter().zip(&mean).map(|(s2, m)| s2 / n - m * m).sum::<f64>() / mean.len() as f64).sqrt();
        println!("shape: RMS {shape_rms:.2} mm, {:.2} mm from lowest to highest corner", hi - lo);
        println!("frame-to-frame noise of one corner: {noise:.2} mm RMS (averages out over the frames)");
        let mut sq = self.square_mm.clone();
        sq.sort_by(f64::total_cmp);
        if !sq.is_empty() {
            println!(
                "squares measured {:.2} mm (median of the frames' means; {:.2}-{:.2}), settings say {:.2} mm",
                sq[sq.len() / 2],
                sq[sq.len() / 20],
                sq[sq.len() * 19 / 20],
                spec.square_mm
            );
            // does the scale drift with distance?
            let mut by: Vec<(f64, f64)> = self.dist_mm.iter().copied().zip(self.square_mm.iter().copied()).collect();
            by.sort_by(|a, b| a.0.total_cmp(&b.0));
            for part in by.chunks(by.len().div_ceil(3)) {
                let m = part.iter().map(|x| x.1).sum::<f64>() / part.len() as f64;
                println!("  board {:.0}-{:.0} mm away: squares {m:.2} mm", part[0].0, part[part.len() - 1].0);
            }
        }
    }
}

fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let dir = PathBuf::from(a.get(1).context("usage: board_lab CLIP_DIR [--save OUT] [--csv FILE]")?);
    let opt = |k: &str| a.iter().position(|x| x == k).and_then(|i| a.get(i + 1));
    // the board the app is set up for, unless given
    let app = settings::Settings::load();
    let (app_board, swap_lr) = (app.board, app.swap_lr);
    if a.iter().any(|x| x == "--flat") {
        println!("app settings: {}x{} board, {:.2} mm squares, lens halves swapped: {swap_lr}", app_board.cols, app_board.rows, app_board.square_mm);
    }
    let spec = BoardSpec {
        cols: opt("--cols").and_then(|v| v.parse().ok()).unwrap_or(app_board.cols),
        rows: opt("--rows").and_then(|v| v.parse().ok()).unwrap_or(app_board.rows),
        ..app_board
    };
    let save = opt("--save").map(PathBuf::from);
    if let Some(s) = &save {
        std::fs::create_dir_all(s)?;
    }
    let mut csv = String::from("frame,lens,found,ms,points,best_cells,best_i,best_j\n");
    let mut found = [0usize; 2];
    let mut both = 0;
    let mut n = 0;
    let mut saved = 0;
    let mut worst_fit = 0.0f64;
    // --flat [CAL]: measure the board's shape by triangulating its corners (default: the
    // calibration the app uses)
    let rig = match a.iter().position(|x| x == "--flat") {
        None => None,
        Some(i) => {
            let path = a.get(i + 1).filter(|s| !s.starts_with("--")).map(PathBuf::from).unwrap_or_else(settings::calibration_path);
            let c = StereoCalibration::load(&path).with_context(|| format!("reading {}", path.display()))?;
            println!(
                "calibration {} ({:.3} px, baseline {:.2} mm, solved with {:.2} mm squares)",
                path.display(),
                c.rms,
                c.baseline_mm(),
                c.board.square_mm
            );
            let img = load_gray(&dir.join("left_0000.png"), None)?;
            Some(Rig::new(&c.scaled(img.width, img.height)))
        }
    };
    let mut flat = Flatness::new(spec.corner_count());
    loop {
        let paths = [dir.join(format!("left_{n:04}.png")), dir.join(format!("right_{n:04}.png"))];
        if !paths[0].exists() {
            break;
        }
        let mut ok = [false; 2];
        let mut both_c: [Option<Vec<[f64; 2]>>; 2] = [None, None];
        for v in 0..2 {
            let img = load_gray(&paths[v], None)?;
            let t = std::time::Instant::now();
            let corners = detect(&img, &spec);
            both_c[v] = corners.clone();
            let ms = t.elapsed().as_secs_f64() * 1e3;
            let hit = corners.is_some();
            // a real board is flat: its corners fit a homography to within lens distortion
            if let Some(c) = &corners {
                let obj: Vec<[f64; 2]> = spec.object_points().iter().map(|p| [p.x, p.y]).collect();
                let fit = homography(&obj, c).map_or(f64::INFINITY, |h| {
                    obj.iter()
                        .zip(c)
                        .map(|(o, q)| {
                            let p = h * nalgebra::Vector3::new(o[0], o[1], 1.0);
                            ((p.x / p.z - q[0]).powi(2) + (p.y / p.z - q[1]).powi(2)).sqrt()
                        })
                        .fold(0.0, f64::max)
                });
                worst_fit = worst_fit.max(fit);
            }
            let (d, pts) = diagnose(&img);
            ok[v] = hit;
            found[v] += hit as usize;
            csv += &format!(
                "{n},{},{},{ms:.1},{},{},{},{}\n",
                ["L", "R"][v], hit as u8, d.points, d.best_cells, d.best_dims.0, d.best_dims.1
            );
            if !hit && saved < 40 {
                if let Some(s) = &save {
                    let mut m = img.clone();
                    let w = m.width as i64;
                    let h = m.height as i64;
                    for p in &pts {
                        let (x, y) = (p[0] as i64, p[1] as i64);
                        for k in -4..=4i64 {
                            for (xx, yy) in [(x + k, y), (x, y + k)] {
                                if xx >= 0 && yy >= 0 && xx < w && yy < h {
                                    m.data[(yy * w + xx) as usize] = if k.abs() < 2 { 0 } else { 255 };
                                }
                            }
                        }
                    }
                    m.save_png(&s.join(format!("miss_{n:04}_{}.png", ["L", "R"][v])))?;
                    saved += 1;
                }
            }
        }
        both += (ok[0] && ok[1]) as usize;
        if let (Some(rig), [Some(l), Some(r)]) = (&rig, &both_c) {
            // record_clip saves the halves as the camera sends them; the app may swap them
            if swap_lr {
                flat.add(rig, &spec, r, l);
            } else {
                flat.add(rig, &spec, l, r);
            }
        }
        n += 1;
    }
    if rig.is_some() {
        flat.report(&spec);
    }
    let pct = |k: usize| 100.0 * k as f64 / n.max(1) as f64;
    println!(
        "{n} frames: board found in left {:.0} %, right {:.0} %, both {:.0} % (need {} corners)",
        pct(found[0]),
        pct(found[1]),
        pct(both),
        spec.corner_count()
    );
    println!("worst corner off a flat-board fit: {worst_fit:.1} px");
    if let Some(p) = opt("--csv") {
        std::fs::write(p, csv)?;
    }
    Ok(())
}
