//! Tracking lab: replays recorded camera clips (`record_clip`) through the app's tracker
//! (`track::HeadTracker`, the same code the app runs) with different options, and reports
//! what matters in use: how much of each clip is tracked, why tracking is lost, how far the
//! head can turn before it is lost, and the fast spikes (blinks) in the filtered output.
//!
//! Usage: track_lab CALIBRATION.json MODEL_CLIP CLIP... [--cpu] [--csv DIR] [--only NAME;NAME]
//!                  [--losses] [--dump DIR [--frames A-B]]
//!   The head model is built once from the start of MODEL_CLIP (a still head looking at the
//!   screen) and every configuration starts each clip from that model.
//!   --dump saves the crop each lens's landmark model saw (name: frame, lens, face score).
//!   e.g. track_lab testdata/real/calibration.json testdata/real/blink testdata/real/blink testdata/real/yaw

use anyhow::{Context, Result};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use stereo_headtracker::calib::StereoCalibration;
use stereo_headtracker::capture::GrayImage;
use stereo_headtracker::face::{FaceTracker, LandmarkResult, Provider, DEFAULT_KEEP_THRESHOLD, DEFAULT_ROI_DEADZONE};
use stereo_headtracker::filter::{OneEuro, BLINK_FADE_S};
use stereo_headtracker::imgproc::{crop_to_nchw, load_gray, stretch_contrast, RotatedRect};
use stereo_headtracker::pose::{to_6dof, HeadModel, Rig};
use stereo_headtracker::settings::Settings;
use stereo_headtracker::source::list_replay_pairs;
use stereo_headtracker::track::{HeadTracker, Lost, Outcome, TrackOptions};

struct Clip {
    name: String,
    pairs: Vec<(PathBuf, PathBuf)>,
    period: f64,
}

fn clip(dir: &str) -> Result<Clip> {
    let pairs = list_replay_pairs(dir)?;
    let meta = std::fs::read_to_string(Path::new(dir).join("clip.txt")).unwrap_or_default();
    let period = meta
        .lines()
        .find_map(|l| l.strip_prefix("period_s ").and_then(|v| v.trim().parse().ok()))
        .unwrap_or(1.0 / 60.0);
    let name = Path::new(dir).file_name().map_or(dir.to_string(), |n| n.to_string_lossy().into());
    Ok(Clip { name, pairs, period })
}

#[derive(Clone, Copy)]
struct Config {
    name: &'static str,
    deadzone: f32,
    keep: f32,
    stretch: bool,
    opts: fn() -> TrackOptions,
}

/// The app's settings.
const AFTER: Config = Config {
    name: "after",
    deadzone: DEFAULT_ROI_DEADZONE,
    keep: DEFAULT_KEEP_THRESHOLD,
    stretch: true,
    opts: TrackOptions::default,
};

#[derive(Default)]
struct Run {
    /// Raw and filtered 6DOF per frame (None = lost; held frames repeat the output).
    raw: Vec<Option<[f64; 6]>>,
    out: Vec<Option<[f64; 6]>>,
    held: usize,
    one_lens: usize,
    lost: BTreeMap<&'static str, usize>,
    model_points: usize,
    rms: Vec<f64>,
    eyes: Vec<(bool, bool)>,
    presence: Vec<[f32; 2]>,
    /// What happened each frame.
    why: Vec<String>,
}

fn lost_kind(l: &Lost) -> &'static str {
    match l {
        Lost::NoFace { left: true, right: true } => "no face (both)",
        Lost::NoFace { .. } => "no face (one lens)",
        Lost::NoModel => "no model",
        Lost::NoStart => "no start",
        Lost::SolveFailed { .. } => "solve failed",
        Lost::PoorFit { .. } => "poor fit",
    }
}

/// Save what the landmark model saw in one lens: its crop (contrast-stretched, as the model gets
/// it), with the landmarks drawn when it found a face. The file name has the face score.
fn dump_crop(dir: &Path, frame: usize, v: usize, img: &GrayImage, roi: &RotatedRect, lm: Option<&LandmarkResult>, presence: f32, seeded: bool) -> Result<()> {
    const N: usize = 256;
    std::fs::create_dir_all(dir)?;
    let mut buf = vec![0f32; 3 * N * N];
    crop_to_nchw(img, roi, N, 1.0 / 255.0, 0.0, &mut buf);
    stretch_contrast(&mut buf, N);
    let mut out = GrayImage { width: N as u32, height: N as u32, data: buf[..N * N].iter().map(|v| (v * 255.0) as u8).collect() };
    if let Some(l) = lm {
        let (s, c) = roi.angle.sin_cos();
        for p in &l.points[..468] {
            let (dx, dy) = (p[0] - roi.cx, p[1] - roi.cy);
            let (a, b) = (dx * c + dy * s, -dx * s + dy * c);
            let (u, w) = ((a / roi.size + 0.5) * N as f32, (b / roi.size + 0.5) * N as f32);
            if u >= 0.0 && w >= 0.0 && (u as usize) < N && (w as usize) < N {
                out.data[w as usize * N + u as usize] = 255;
            }
        }
    }
    let name = format!("{frame:04}_{}_{presence:.2}{}.png", ["L", "R"][v], if seeded { "_seeded" } else { "" });
    out.save_png(&dir.join(name))
}

fn run(cfg: &Config, provider: Provider, rig: &Rig, model: &HeadModel, c: &Clip, dump: Option<&(PathBuf, (usize, usize))>) -> Result<Run> {
    let mut ft = FaceTracker::new(&stereo_headtracker::settings::model_dir(), provider, 2)?;
    ft.roi_deadzone = cfg.deadzone;
    ft.keep_threshold = cfg.keep;
    ft.set_stretch(cfg.stretch);
    let o = (cfg.opts)();
    let mut ht = HeadTracker::default();
    ht.set_model(model.clone());
    let s = Settings::default();
    let mut filters: [OneEuro; 6] = Default::default();
    let mut r = Run::default();
    let mut last_out = None;
    for (k, (lp, rp)) in c.pairs.iter().enumerate() {
        let (l, rr) = (load_gray(lp, None)?, load_gray(rp, None)?);
        let res = ft.process(&[&l, &rr])?;
        if let Some((dir, (from, to))) = dump.filter(|d| k >= d.1 .0 && k <= d.1 .1) {
            let _ = (from, to);
            for (v, img) in [&l, &rr].into_iter().enumerate() {
                if let Some(roi) = ft.used_crop(v) {
                    dump_crop(dir, k, v, img, &roi, res[v].as_ref(), ft.presence[v], ft.seeded[v])?;
                }
            }
        }
        let st = ht.step(rig, &o, [&l, &rr], [res[0].as_ref(), res[1].as_ref()], c.period);
        if st.freeze_crops {
            ft.keep_crops();
        }
        if st.refind_face {
            ft.reset();
        }
        ft.guide(&st.guides);
        r.eyes.push((st.eyes.narrowed, st.eyes.blink));
        r.presence.push([ft.presence[0], ft.presence[1]]);
        let lens = |v: usize| if ft.seeded[v] { " crop from the pose" } else { "" };
        r.why.push(format!(
            "{} | L{} | R{}",
            match &st.outcome {
                Outcome::Tracked(sol) => format!("{} rms {:.2}", if sol.views[0] && sol.views[1] { "both" } else { "one lens" }, sol.rms_px),
                Outcome::Held => "blink".into(),
                Outcome::Lost(l) => l.to_string(),
            },
            lens(0),
            lens(1)
        ));
        match st.outcome {
            Outcome::Tracked(sol) => {
                let d = to_6dof(&sol.pose, ht.model().unwrap());
                let y: [f64; 6] = std::array::from_fn(|a| filters[a].filter(d[a], c.period, if a < 3 { &s.filter_pos } else { &s.filter_rot }));
                r.raw.push(Some(d));
                r.out.push(Some(y));
                r.rms.push(sol.rms_px);
                r.one_lens += !(sol.views[0] && sol.views[1]) as usize;
                last_out = Some(y);
            }
            Outcome::Held => {
                // the view carries on the way it was going, as in the app
                r.held += 1;
                r.raw.push(None);
                if let Some(y) = last_out.as_mut() {
                    for (a, f) in filters.iter_mut().enumerate() {
                        if let Some(v) = f.coast(c.period, BLINK_FADE_S) {
                            y[a] = v;
                        }
                    }
                }
                r.out.push(last_out);
            }
            Outcome::Lost(l) => {
                *r.lost.entry(lost_kind(&l)).or_default() += 1;
                r.raw.push(None);
                r.out.push(None);
            }
        }
    }
    r.model_points = ht.model().map_or(0, |m| m.points.len());
    Ok(r)
}

/// Largest departure of each axis from its running median over ±`half` frames: fast spikes
/// stand out, slow deliberate motion doesn't.
fn spikes(v: &[Option<[f64; 6]>], half: usize) -> [f64; 6] {
    let mut peak = [0.0f64; 6];
    for k in 0..v.len() {
        let Some(x) = v[k] else { continue };
        let lo = k.saturating_sub(half);
        let hi = (k + half + 1).min(v.len());
        for a in 0..6 {
            let mut w: Vec<f64> = v[lo..hi].iter().flatten().map(|p| p[a]).collect();
            if w.len() < half {
                continue;
            }
            w.sort_by(f64::total_cmp);
            peak[a] = peak[a].max((x[a] - w[w.len() / 2]).abs());
        }
    }
    peak
}

/// Frame-to-frame jitter: RMS of the second difference / √6 (≈ σ of white noise; slow motion cancels).
fn jitter(v: &[Option<[f64; 6]>]) -> [f64; 6] {
    let mut s = [0.0; 6];
    let mut n = 0.0f64;
    for w in v.windows(3) {
        if let [Some(a), Some(b), Some(c)] = w {
            for i in 0..6 {
                s[i] += (a[i] - 2.0 * b[i] + c[i]).powi(2);
            }
            n += 1.0;
        }
    }
    s.map(|x| (x / n.max(1.0) / 6.0).sqrt())
}

fn longest_gap(v: &[Option<[f64; 6]>]) -> usize {
    let (mut best, mut cur) = (0, 0);
    for p in v {
        cur = if p.is_none() { cur + 1 } else { 0 };
        best = best.max(cur);
    }
    best
}

fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let pos: Vec<&String> =
        a.iter().enumerate().skip(1).filter(|(i, x)| !x.starts_with("--") && !["--csv", "--only", "--truth", "--dump", "--frames"].contains(&a[i - 1].as_str())).map(|(_, x)| x).collect();
    // --dump DIR [--frames A-B]: save the crop each lens's landmark model saw, with its landmarks
    let dump_dir = a.iter().position(|x| x == "--dump").and_then(|i| a.get(i + 1)).map(PathBuf::from);
    let frames: (usize, usize) = a
        .iter()
        .position(|x| x == "--frames")
        .and_then(|i| a.get(i + 1))
        .and_then(|f| f.split_once('-'))
        .and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?)))
        .unwrap_or((0, usize::MAX));
    let cal = StereoCalibration::load(Path::new(pos.first().context("calibration json")?.as_str()))?;
    let provider = if a.iter().any(|x| x == "--cpu") { Provider::Cpu } else { Provider::DirectMl };
    let csv_dir = a.iter().position(|x| x == "--csv").and_then(|i| a.get(i + 1)).map(PathBuf::from);
    let model_clip = clip(pos.get(1).context("model clip")?)?;
    let clips: Vec<Clip> = pos[2..].iter().map(|d| clip(d)).collect::<Result<_>>()?;
    let rig = Rig::new(&cal);

    // head model from the start of the model clip, with the new tracker (skips blinks)
    let model = {
        let mut ft = FaceTracker::new(&stereo_headtracker::settings::model_dir(), provider, 2)?;
        let mut ht = HeadTracker::default();
        let o = TrackOptions { grow_model: false, ..TrackOptions::default() };
        ht.start_recenter(o.recenter_frames);
        let mut m = None;
        for (lp, rp) in &model_clip.pairs {
            let (l, r) = (load_gray(lp, None)?, load_gray(rp, None)?);
            let res = ft.process(&[&l, &r])?;
            ht.step(&rig, &o, [&l, &r], [res[0].as_ref(), res[1].as_ref()], model_clip.period);
            if let Some(mm) = ht.model() {
                m = Some(mm.clone());
                break;
            }
        }
        m.context("could not build a head model from the model clip")?
    };
    println!("head model: {} points; calibration rms {:.2} px, baseline {:.1} mm", model.points.len(), cal.rms, cal.baseline_mm());

    let configs = [
        Config { name: "before", deadzone: 0.0, keep: 0.5, stretch: false, opts: TrackOptions::plain },
        Config { name: "after", ..AFTER },
        // one change taken out at a time (run with --only "after;after, no ...")
        Config { name: "after, with model growth", opts: || TrackOptions { grow_model: true, ..TrackOptions::default() }, ..AFTER },
        Config { name: "after, dead zone 1.5 %", deadzone: 0.015, ..AFTER },
        Config { name: "after, no stretch", stretch: false, ..AFTER },
        Config { name: "after, no dead zone", deadzone: 0.0, ..AFTER },
        Config { name: "after, no blink guard", opts: || TrackOptions { blink_guard: false, ..TrackOptions::default() }, ..AFTER },
        Config { name: "after, no pose crops", opts: || TrackOptions { pose_crops: false, ..TrackOptions::default() }, ..AFTER },
    ];
    // ground truth (make_testdata's face_truth.csv): yaw + = turn left there, opentrack's + = right
    let truth: Option<Vec<(f64, f64)>> = a.iter().position(|x| x == "--truth").and_then(|i| a.get(i + 1)).map(|f| {
        std::fs::read_to_string(f)
            .unwrap_or_default()
            .lines()
            .skip(1)
            .map(|l| {
                let v: Vec<f64> = l.split(',').map(|x| x.parse().unwrap_or(0.0)).collect();
                (-v[2], v[3])
            })
            .collect()
    });
    for c in &clips {
        println!("\n## {} ({} frames at {:.1} fps)\n", c.name, c.pairs.len(), 1.0 / c.period);
        println!("| config | tracked | held (blink) | one lens | lost (why) | longest loss | yaw range | pitch range | z range cm | spikes out: y z mm, pitch roll deg | jitter out: x y z mm, yaw pitch roll deg | model pts |");
        println!("|---|---|---|---|---|---|---|---|---|---|---|---|");
        let only = a.iter().position(|x| x == "--only").and_then(|i| a.get(i + 1));
        // --only NAME[;NAME...]: exact configuration names (they have commas in them)
        for cfg in configs.iter().filter(|c| only.is_none_or(|o| o.split(';').any(|n| n.trim() == c.name))) {
            let dump = dump_dir.as_ref().map(|d| (d.join(&c.name).join(cfg.name.replace([',', ' ', '%'], "_")), frames));
            let r = run(cfg, provider, &rig, &model, c, dump.as_ref())?;
            let tracked = r.raw.iter().filter(|p| p.is_some()).count();
            let range = |a: usize| {
                let v: Vec<f64> = r.raw.iter().flatten().map(|p| p[a]).collect();
                (v.iter().copied().fold(f64::MAX, f64::min), v.iter().copied().fold(f64::MIN, f64::max))
            };
            let (y0, y1) = range(3);
            let (p0, p1) = range(4);
            let (z0, z1) = range(2);
            let sp = spikes(&r.out, (0.25 / c.period) as usize);
            let j = jitter(&r.out);
            let why: Vec<String> = r.lost.iter().map(|(k, n)| format!("{n} {k}")).collect();
            println!(
                "| {} | {tracked} | {} | {} | {} | {} | {y0:+.0}..{y1:+.0} | {p0:+.0}..{p1:+.0} | {z0:+.1}..{z1:+.1} | {:.1} {:.1}, {:.2} {:.2} | {:.2} {:.2} {:.2}, {:.3} {:.3} {:.3} | {} |",
                cfg.name,
                r.held,
                r.one_lens,
                if why.is_empty() { "0".into() } else { why.join(", ") },
                longest_gap(&r.out),
                sp[1] * 10.0,
                sp[2] * 10.0,
                sp[4],
                sp[5],
                j[0] * 10.0,
                j[1] * 10.0,
                j[2] * 10.0,
                j[3],
                j[4],
                j[5],
                r.model_points
            );
            if let Some(t) = &truth {
                let e: Vec<(f64, f64)> =
                    r.raw.iter().zip(t).filter_map(|(p, t)| p.map(|p| (p[3] - t.0, p[4] - t.1))).collect();
                let n = e.len().max(1) as f64;
                let ry = (e.iter().map(|x| x.0 * x.0).sum::<f64>() / n).sqrt();
                let rp = (e.iter().map(|x| x.1 * x.1).sum::<f64>() / n).sqrt();
                println!("|  error vs truth: yaw RMS {ry:.2}°, pitch RMS {rp:.2}° over {} frames | |", e.len());
            }
            if a.iter().any(|x| x == "--losses") {
                for k in 1..r.raw.len() {
                    if r.out[k - 1].is_some() && r.out[k].is_none() {
                        let p = r.out[k - 1].unwrap();
                        let pr: Vec<String> = r.presence[k.saturating_sub(3)..(k + 2).min(r.raw.len())].iter().map(|q| format!("{:.2}/{:.2}", q[0], q[1])).collect();
                        println!("|  lost at frame {k}: last yaw {:+.0} pitch {:+.0} z {:+.1} cm; presence L/R around it {} | |", p[3], p[4], p[2], pr.join(" "));
                    }
                }
            }
            if let Some(d) = &csv_dir {
                std::fs::create_dir_all(d)?;
                let mut s = String::from("frame,pres_l,pres_r,tracked,narrowed,blink,x,y,z,yaw,pitch,roll,out_x,out_y,out_z,out_yaw,out_pitch,out_roll,why\n");
                for k in 0..r.raw.len() {
                    let f = |v: Option<[f64; 6]>| v.map_or(",,,,,".to_string(), |p| p.map(|x| format!("{x:.4}")).join(","));
                    s += &format!(
                        "{k},{:.3},{:.3},{},{},{},{},{},{}\n",
                        r.presence[k][0],
                        r.presence[k][1],
                        r.raw[k].is_some() as u8,
                        r.eyes[k].0 as u8,
                        r.eyes[k].1 as u8,
                        f(r.raw[k]),
                        f(r.out[k]),
                        r.why[k].replace(',', ";")
                    );
                }
                std::fs::write(d.join(format!("{}_{}.csv", c.name, cfg.name.replace([' ', '(', ')'], "_"))), s)?;
            }
        }
    }
    Ok(())
}
