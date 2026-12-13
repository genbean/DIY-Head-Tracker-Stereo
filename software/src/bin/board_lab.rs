//! Run the checkerboard detector over a recorded clip (`record_clip`) and say how often, and at
//! which stage, it misses the board.
//!
//! Usage: board_lab CLIP_DIR [--cols 9 --rows 6] [--save OUT_DIR] [--csv FILE]
//!   --save writes the frames it missed, with the corners it found marked.

use anyhow::{Context, Result};
use std::path::PathBuf;
use stereo_headtracker::calib::detect::{detect, diagnose};
use stereo_headtracker::calib::solve::homography;
use stereo_headtracker::calib::BoardSpec;
use stereo_headtracker::imgproc::load_gray;

fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let dir = PathBuf::from(a.get(1).context("usage: board_lab CLIP_DIR [--save OUT] [--csv FILE]")?);
    let opt = |k: &str| a.iter().position(|x| x == k).and_then(|i| a.get(i + 1));
    let spec = BoardSpec {
        cols: opt("--cols").and_then(|v| v.parse().ok()).unwrap_or(9),
        rows: opt("--rows").and_then(|v| v.parse().ok()).unwrap_or(6),
        ..Default::default()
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
    loop {
        let paths = [dir.join(format!("left_{n:04}.png")), dir.join(format!("right_{n:04}.png"))];
        if !paths[0].exists() {
            break;
        }
        let mut ok = [false; 2];
        for v in 0..2 {
            let img = load_gray(&paths[v], None)?;
            let t = std::time::Instant::now();
            let corners = detect(&img, &spec);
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
        n += 1;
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
