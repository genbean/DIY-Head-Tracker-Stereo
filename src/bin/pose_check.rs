//! Offline pose check on saved frames: runs landmarks + pose exactly like the app and prints
//! per-frame values and jitter. Useful to compare settings on recorded data.
//!
//! Usage: pose_check FRAMES_DIR CALIBRATION.json [--no-patch] [--cpu] [--first N] [--count N]

use anyhow::{Context, Result};
use stereo_headtracker::align::Patch;
use stereo_headtracker::calib::StereoCalibration;
use stereo_headtracker::face::{regions, FaceTracker, Provider};
use stereo_headtracker::imgproc::load_gray;
use stereo_headtracker::pose::{initial_pose, to_6dof, PoseSolver, ReferenceBuilder, Rig};
use stereo_headtracker::source::list_replay_pairs;

fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let dir = a.get(1).context("frames dir")?;
    let cal = StereoCalibration::load(std::path::Path::new(a.get(2).context("calibration json")?))?;
    let patch = !a.iter().any(|x| x == "--no-patch");
    let patch_all = a.iter().any(|x| x == "--patch-all");
    let provider = if a.iter().any(|x| x == "--cpu") { Provider::Cpu } else { Provider::DirectMl };
    let opt = |name: &str| a.iter().position(|x| x == name).and_then(|i| a.get(i + 1)).and_then(|v| v.parse::<usize>().ok());
    let first = opt("--first").unwrap_or(0);
    let pairs = list_replay_pairs(dir)?;
    let count = opt("--count").unwrap_or(pairs.len() - first);
    let rig = Rig::new(&cal);
    let mut ft = FaceTracker::new(&stereo_headtracker::settings::model_dir(), provider, 2)?;
    let idx = regions::RIGID;
    let mut builder = ReferenceBuilder::new(idx, 30);
    let mut model = None;
    let mut last = None;
    let solver = PoseSolver::default();
    let mut out = Vec::new();
    let truth: Option<Vec<(f64, f64)>> = a.iter().position(|x| x == "--truth").and_then(|i| a.get(i + 1)).map(|f| {
        std::fs::read_to_string(f)
            .unwrap_or_default()
            .lines()
            .skip(1)
            .map(|l| {
                let v: Vec<f64> = l.split(',').map(|x| x.parse().unwrap_or(0.0)).collect();
                (v[2], v[3])
            })
            .collect()
    });
    let mut errs: Vec<(f64, f64)> = Vec::new();
    for (k, (lp, rp)) in pairs.iter().enumerate().skip(first).take(count) {
        let (l, r) = (load_gray(lp, None)?, load_gray(rp, None)?);
        let res = ft.process(&[&l, &r])?;
        let (Some(a), Some(b)) = (&res[0], &res[1]) else {
            println!("{k}: face missing");
            continue;
        };
        let left: Vec<[f64; 2]> = idx.iter().map(|&i| [a.points[i][0] as f64, a.points[i][1] as f64]).collect();
        let mut right: Vec<[f64; 2]> = idx.iter().map(|&i| [b.points[i][0] as f64, b.points[i][1] as f64]).collect();
        let mut moved = 0.0f64;
        if patch {
            for (j, &i) in idx.iter().enumerate() {
                if !patch_all && !regions::PATCH_POINTS.contains(&i) {
                    continue;
                }
                let p = Patch::new(&l, left[j][0] as f32, left[j][1] as f32, 7);
                if p.contrast < 4.0 {
                    continue;
                }
                let al = p.align(&r, right[j][0] as f32, right[j][1] as f32, 15);
                let d = ((al.x as f64 - right[j][0]).powi(2) + (al.y as f64 - right[j][1]).powi(2)).sqrt();
                if al.converged && al.zncc > 0.85 && d < 4.0 {
                    moved = moved.max(d);
                    right[j] = [al.x as f64, al.y as f64];
                }
            }
        }
        if model.is_none() {
            if k < first + 5 {
                continue;
            }
            builder.add(&rig, &left, &right);
            if builder.is_done() {
                model = builder.finish(95.0);
                last = model.as_ref().map(|m| m.reference);
                println!("model built at frame {k}");
            }
            continue;
        }
        let m = model.as_ref().unwrap();
        let pick = |pts: &[[f64; 2]]| -> Vec<Option<[f64; 2]>> { m.indices.iter().map(|i| idx.iter().position(|j| j == i).map(|q| pts[q])).collect() };
        let (ol, or) = (pick(&left), pick(&right));
        let init = last.or_else(|| initial_pose(&rig, m, &ol, &or)).unwrap();
        let Some(sol) = solver.solve(&rig, m, [&ol, &or], &init) else {
            println!("{k}: solve failed");
            continue;
        };
        last = Some(sol.pose);
        let d = to_6dof(&sol.pose, m);
        let nout = sol.outlier.iter().filter(|o| o[0] || o[1]).count();
        println!(
            "{k:4}: x {:+6.2} y {:+6.2} z {:+6.2} cm  yaw {:+6.2} pitch {:+6.2} roll {:+6.2}  rms {:.2}px outl {nout} patch-move {moved:.2}",
            d[0], d[1], d[2], d[3], d[4], d[5], sol.rms_px
        );
        if let Some(t) = truth.as_ref().and_then(|t| t.get(k)) {
            errs.push((d[3] - t.0, d[4] - t.1));
        }
        out.push(d);
    }
    if !errs.is_empty() {
        let n = errs.len() as f64;
        let ry = (errs.iter().map(|e| e.0 * e.0).sum::<f64>() / n).sqrt();
        let rp = (errs.iter().map(|e| e.1 * e.1).sum::<f64>() / n).sqrt();
        println!("error vs truth: yaw RMS {ry:.3} pitch RMS {rp:.3} deg over {} frames", errs.len());
    }
    if out.len() > 2 {
        let n = out.len() as f64;
        let sd: Vec<f64> = (0..6)
            .map(|a| {
                let m = out.iter().map(|v| v[a]).sum::<f64>() / n;
                (out.iter().map(|v| (v[a] - m).powi(2)).sum::<f64>() / n).sqrt()
            })
            .collect();
        println!("std: x {:.3} y {:.3} z {:.3} cm | yaw {:.3} pitch {:.3} roll {:.3} deg ({} frames, patch {patch})", sd[0], sd[1], sd[2], sd[3], sd[4], sd[5], out.len());
    }
    Ok(())
}
