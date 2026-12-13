//! Build step 2: landmark quality test (the go/no-go for marker-less IR tracking).
//!
//! Runs the face detector + 478-point landmark model on a sequence of frames where the head is
//! held still, and measures how much each landmark jitters. It also measures sub-pixel patch
//! alignment at textured points, and (for stereo input) the disparity noise that sets depth noise.
//!
//! Sources:
//!   --image FILE [--frames N] [--noise SIGMA] [--channel luma|red]   synthetic still sequence from one photo
//!   --frames-dir DIR                                                  replay saved left_*.png / right_*.png
//!   --camera [--device N] [--mode M] [--frames N] [--save-frames]     live stereo camera (side-by-side)
//! Options: --provider cpu|dml|both   --out DIR   --models DIR   --label NAME

use anyhow::{bail, Context, Result};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;
use stereo_headtracker::align::Patch;
use stereo_headtracker::capture::{self, GrayImage, StereoLayout};
use stereo_headtracker::face::{regions, FaceTracker, LandmarkResult, Provider};
use stereo_headtracker::imgproc::{load_gray, Canvas};
use stereo_headtracker::source::choose_mode;

enum Source {
    Image { path: PathBuf, frames: usize, noise: f32, channel: Option<usize>, scale: f32 },
    FramesDir(PathBuf),
    Camera { device: Option<usize>, mode: Option<u32>, frames: usize, save: bool },
}

struct Args {
    source: Source,
    providers: Vec<Provider>,
    out: PathBuf,
    models: PathBuf,
    label: String,
}

fn parse_args() -> Result<Args> {
    let mut image = None;
    let mut frames_dir = None;
    let mut camera = false;
    let (mut frames, mut noise, mut channel, mut scale) = (120usize, 2.0f32, None, 1.0f32);
    let (mut device, mut mode, mut save) = (None, None, false);
    let mut providers = vec![Provider::Cpu];
    let mut out = stereo_headtracker::settings::resource_dir().join("../docs/reports/landmark_test");
    let mut models = None;
    let mut label = None;
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        let mut val = || it.next().context(format!("{a} needs a value"));
        match a.as_str() {
            "--image" => image = Some(PathBuf::from(val()?)),
            "--frames-dir" => frames_dir = Some(PathBuf::from(val()?)),
            "--camera" => camera = true,
            "--frames" => frames = val()?.parse()?,
            "--noise" => noise = val()?.parse()?,
            "--scale" => scale = val()?.parse()?,
            "--channel" => {
                channel = match val()?.as_str() {
                    "red" | "r" => Some(0),
                    "green" | "g" => Some(1),
                    "blue" | "b" => Some(2),
                    _ => None,
                }
            }
            "--device" => device = Some(val()?.parse()?),
            "--mode" => mode = Some(val()?.parse()?),
            "--save-frames" => save = true,
            "--provider" => {
                providers = match val()?.as_str() {
                    "both" => vec![Provider::Cpu, Provider::DirectMl],
                    s => vec![Provider::parse(s).context("provider: cpu|dml|both")?],
                }
            }
            "--out" => out = PathBuf::from(val()?),
            "--models" => models = Some(PathBuf::from(val()?)),
            "--label" => label = Some(val()?),
            other => bail!("unknown argument {other}"),
        }
    }
    let source = if let Some(p) = image {
        Source::Image { path: p, frames, noise, channel, scale }
    } else if let Some(d) = frames_dir {
        Source::FramesDir(d)
    } else if camera {
        Source::Camera { device, mode, frames, save }
    } else {
        bail!("give --image FILE, --frames-dir DIR or --camera");
    };
    let models = models.unwrap_or_else(|| {
        let exe_models = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("models")));
        match exe_models {
            Some(m) if m.exists() => m,
            _ => PathBuf::from("models"),
        }
    });
    let label = label.unwrap_or_else(|| match &source {
        Source::Image { path, channel, scale, noise, .. } => format!(
            "{}_{}_x{}_n{}",
            path.file_stem().unwrap_or_default().to_string_lossy(),
            if channel == &Some(0) { "red" } else { "luma" },
            scale,
            noise
        ),
        Source::FramesDir(d) => d.file_name().unwrap_or_default().to_string_lossy().to_string(),
        Source::Camera { .. } => "camera".into(),
    });
    Ok(Args { source, providers, out, models, label })
}

/// Tiny deterministic Gaussian RNG (xorshift + Box-Muller), to avoid a dependency.
struct Rng(u64);
impl Rng {
    fn next_f32(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 40) as f32 + 0.5) / (1u64 << 24) as f32
    }
    fn gauss(&mut self) -> f32 {
        let (u, v) = (self.next_f32(), self.next_f32());
        (-2.0 * u.ln()).sqrt() * (std::f32::consts::TAU * v).cos()
    }
}

/// Returns frames[f][view].
fn load_frames(src: &Source, out_dir: &Path) -> Result<(Vec<Vec<GrayImage>>, String)> {
    match src {
        Source::Image { path, frames, noise, channel, scale } => {
            let mut base = load_gray(path, *channel)?;
            if (*scale - 1.0).abs() > 1e-3 {
                let (w, h) = ((base.width as f32 * scale).round() as u32, (base.height as f32 * scale).round() as u32);
                let im = image::GrayImage::from_raw(base.width, base.height, base.data.clone()).unwrap();
                let r = image::imageops::resize(&im, w, h, image::imageops::FilterType::Triangle);
                base = GrayImage { width: w, height: h, data: r.into_raw() };
            }
            let mut rng = Rng(0x9E3779B97F4A7C15);
            let seq = (0..*frames)
                .map(|_| {
                    let mut img = base.clone();
                    if *noise > 0.0 {
                        for v in img.data.iter_mut() {
                            *v = (*v as f32 + rng.gauss() * noise).round().clamp(0.0, 255.0) as u8;
                        }
                    }
                    vec![img]
                })
                .collect();
            let desc = format!(
                "Synthetic still sequence: `{}` ({}), {} frames, added Gaussian sensor noise σ = {} grey levels. \
                 The head does not move at all, so all jitter is caused by image noise.",
                path.display(),
                if channel == &Some(0) { "red channel only, a crude stand-in for near-IR" } else { "luminance" },
                frames,
                noise
            );
            Ok((seq, desc))
        }
        Source::FramesDir(dir) => {
            let mut lefts: Vec<PathBuf> = std::fs::read_dir(dir)?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.file_name().map_or(false, |n| n.to_string_lossy().starts_with("left_")))
                .collect();
            lefts.sort();
            if lefts.is_empty() {
                bail!("no left_*.png in {}", dir.display());
            }
            let mut seq = Vec::new();
            for l in &lefts {
                let r = dir.join(l.file_name().unwrap().to_string_lossy().replacen("left_", "right_", 1));
                let mut views = vec![load_gray(l, None)?];
                if r.exists() {
                    views.push(load_gray(&r, None)?);
                }
                seq.push(views);
            }
            Ok((seq, format!("Replayed {} saved frames from `{}`.", lefts.len(), dir.display())))
        }
        Source::Camera { device, mode, frames, save } => {
            let devs = capture::list_devices()?;
            // Like the app: the first camera with a side-by-side mode, unless --device is given.
            let dev = match device {
                Some(d) => *d,
                None => devs
                    .iter()
                    .find(|d| capture::Camera::open(d.index).is_ok_and(|c| choose_mode(c.modes(), None).is_some()))
                    .map(|d| d.index)
                    .context("no stereo camera connected")?,
            };
            let mut cam = capture::Camera::open(dev)?;
            let m = match mode {
                Some(m) => *m,
                None => choose_mode(cam.modes(), None).map(|m| m.index).context("no side-by-side mode; pass --mode")?,
            };
            cam.set_mode(m)?;
            let vm = cam.current_mode().unwrap().clone();
            println!("Capturing {frames} frames from [{dev}] {} in {vm}. Hold your head still.", cam.info.name);
            let t = Instant::now();
            while t.elapsed().as_secs_f32() < 1.0 {
                let _ = cam.read();
            }
            let save_dir = out_dir.join("frames");
            if *save {
                std::fs::create_dir_all(&save_dir)?;
            }
            let mut seq = Vec::new();
            let mut img = GrayImage::default();
            while seq.len() < *frames {
                let Some(f) = cam.read()? else { continue };
                capture::decode_to_gray(vm.format, vm.width, vm.height, &f.data, &mut img)?;
                let (l, r) = capture::split_stereo(&img, StereoLayout::SideBySide, false);
                if *save {
                    let i = seq.len();
                    l.save_png(&save_dir.join(format!("left_{i:04}.png")))?;
                    r.save_png(&save_dir.join(format!("right_{i:04}.png")))?;
                }
                seq.push(vec![l, r]);
            }
            Ok((seq, format!("Live capture: {} frames from {} in {vm}.", frames, cam.info.name)))
        }
    }
}

fn mean(v: &[f64]) -> f64 {
    if v.is_empty() {
        f64::NAN
    } else {
        v.iter().sum::<f64>() / v.len() as f64
    }
}
fn std(v: &[f64]) -> f64 {
    let m = mean(v);
    (v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / v.len().max(1) as f64).sqrt()
}
fn pct(v: &[f64], p: f64) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    s.get(((s.len() as f64 * p) as usize).min(s.len().saturating_sub(1))).copied().unwrap_or(f64::NAN)
}

/// Per-axis 1σ jitter of a 2D track (sqrt of mean of x and y variances).
fn jitter(track: &[(f64, f64)]) -> f64 {
    let xs: Vec<f64> = track.iter().map(|p| p.0).collect();
    let ys: Vec<f64> = track.iter().map(|p| p.1).collect();
    ((std(&xs).powi(2) + std(&ys).powi(2)) / 2.0).sqrt()
}

/// Remove per-frame 2D similarity motion (fitted on `idx`) so real micro head motion isn't counted as noise.
fn remove_similarity(frames: &[Vec<(f64, f64)>], idx: &[usize]) -> Vec<Vec<(f64, f64)>> {
    let n = frames[0].len();
    let mut meanshape = vec![(0.0, 0.0); n];
    for f in frames {
        for i in 0..n {
            meanshape[i].0 += f[i].0 / frames.len() as f64;
            meanshape[i].1 += f[i].1 / frames.len() as f64;
        }
    }
    frames
        .iter()
        .map(|f| {
            // fit f -> meanshape with s*R*p + t, 2D Umeyama on idx
            let k = idx.len() as f64;
            let (mut ax, mut ay, mut bx, mut by) = (0.0, 0.0, 0.0, 0.0);
            for &i in idx {
                ax += f[i].0 / k;
                ay += f[i].1 / k;
                bx += meanshape[i].0 / k;
                by += meanshape[i].1 / k;
            }
            let (mut sxx, mut sxy, mut var) = (0.0, 0.0, 0.0);
            for &i in idx {
                let (px, py) = (f[i].0 - ax, f[i].1 - ay);
                let (qx, qy) = (meanshape[i].0 - bx, meanshape[i].1 - by);
                sxx += px * qx + py * qy;
                sxy += px * qy - py * qx;
                var += px * px + py * py;
            }
            let a = sxx / var; // s cos
            let b = sxy / var; // s sin
            (0..n)
                .map(|i| {
                    let (px, py) = (f[i].0 - ax, f[i].1 - ay);
                    (a * px - b * py + bx, b * px + a * py + by)
                })
                .collect()
        })
        .collect()
}

struct ViewStats {
    frames_ok: usize,
    iod: f64,
    presence_min: f64,
    rigid_raw: Vec<f64>,
    rigid_resid: Vec<f64>,
    all_resid: Vec<f64>,
    patch_lm: Vec<f64>,
    patch_al: Vec<f64>,
    patch_zncc_min: f64,
    patch_ms: f64,
    tracks: Vec<Vec<(f64, f64)>>,
    patch_tracks: Vec<Vec<(f64, f64)>>,
}

fn analyse_view(frames: &[&GrayImage], results: &[Option<LandmarkResult>]) -> Option<ViewStats> {
    let ok: Vec<(usize, &LandmarkResult)> =
        results.iter().enumerate().filter_map(|(i, r)| r.as_ref().map(|r| (i, r))).collect();
    if ok.len() < 3 {
        return None;
    }
    let iod = mean(&ok.iter().map(|(_, r)| r.iod() as f64).collect::<Vec<_>>());
    let presence_min = ok.iter().map(|(_, r)| r.presence as f64).fold(f64::MAX, f64::min);
    let pts: Vec<Vec<(f64, f64)>> = ok
        .iter()
        .map(|(_, r)| r.points.iter().map(|p| (p[0] as f64, p[1] as f64)).collect())
        .collect();
    let resid = remove_similarity(&pts, regions::RIGID);
    let track = |set: &Vec<Vec<(f64, f64)>>, i: usize| -> Vec<(f64, f64)> { set.iter().map(|f| f[i]).collect() };
    let rigid_raw = regions::RIGID.iter().map(|&i| jitter(&track(&pts, i))).collect();
    let rigid_resid = regions::RIGID.iter().map(|&i| jitter(&track(&resid, i))).collect();
    let all_resid = (0..468).map(|i| jitter(&track(&resid, i))).collect();

    // Patch alignment: templates from the first good frame, aligned in every later frame
    // starting from that frame's landmark position.
    let radius = ((iod * 0.09).round() as i32).clamp(5, 15);
    let (f0, r0) = ok[0];
    let patches: Vec<Patch> = regions::PATCH_POINTS
        .iter()
        .map(|&i| Patch::new(frames[f0], r0.points[i][0], r0.points[i][1], radius))
        .collect();
    let mut patch_tracks = vec![Vec::new(); patches.len()];
    let mut zmin = f64::MAX;
    let t = Instant::now();
    for &(fi, r) in &ok {
        for (k, p) in patches.iter().enumerate() {
            let li = regions::PATCH_POINTS[k];
            let a = p.align(frames[fi], r.points[li][0], r.points[li][1], 30);
            zmin = zmin.min(a.zncc as f64);
            patch_tracks[k].push((a.x as f64, a.y as f64));
        }
    }
    let patch_ms = t.elapsed().as_secs_f64() * 1e3 / ok.len() as f64;
    let patch_lm = regions::PATCH_POINTS.iter().map(|&i| jitter(&track(&pts, i))).collect();
    let patch_al = patch_tracks.iter().map(|t| jitter(t)).collect();
    Some(ViewStats {
        frames_ok: ok.len(),
        iod,
        presence_min,
        rigid_raw,
        rigid_resid,
        all_resid,
        patch_lm,
        patch_al,
        patch_zncc_min: zmin,
        patch_ms,
        tracks: (0..pts[0].len()).map(|i| track(&pts, i)).collect(),
        patch_tracks,
    })
}

fn overlay(img: &GrayImage, r: &LandmarkResult, patch_radius: f32, path: &Path) -> Result<()> {
    let mut c = Canvas::from_gray(img);
    let rad = ((r.iod() / 60.0).round() as i32).max(1);
    for (i, p) in r.points.iter().enumerate().take(468) {
        let col = if regions::MOBILE_HINT.contains(&i) { [220, 60, 60] } else { [120, 120, 160] };
        c.dot(p[0] - 0.5, p[1] - 0.5, rad.max(1) - 1, col);
    }
    for &i in regions::RIGID {
        c.dot(r.points[i][0] - 0.5, r.points[i][1] - 0.5, rad + 1, [40, 230, 40]);
    }
    for &i in regions::PATCH_POINTS {
        let (x, y) = (r.points[i][0] - 0.5, r.points[i][1] - 0.5);
        c.rect(x - patch_radius, y - patch_radius, x + patch_radius, y + patch_radius, [250, 220, 0]);
    }
    // crop to the landmark ROI so the face fills the picture
    let roi = &r.roi;
    let half = roi.size / 2.0;
    let x0 = (roi.cx - half).max(0.0) as u32;
    let y0 = (roi.cy - half).max(0.0) as u32;
    let x1 = ((roi.cx + half) as u32).min(img.width);
    let y1 = ((roi.cy + half) as u32).min(img.height);
    let (w, h) = (x1 - x0, y1 - y0);
    let mut crop = Vec::with_capacity((w * h * 3) as usize);
    for y in y0..y1 {
        let s = ((y * img.width + x0) * 3) as usize;
        crop.extend_from_slice(&c.rgb[s..s + (w * 3) as usize]);
    }
    image::save_buffer(path, &crop, w, h, image::ExtendedColorType::Rgb8)?;
    Ok(())
}

fn main() -> Result<()> {
    let args = parse_args()?;
    let out = args.out.join(&args.label);
    std::fs::create_dir_all(&out)?;
    let (seq, desc) = load_frames(&args.source, &out)?;
    let nviews = seq[0].len();
    println!("{} frames, {} view(s): {}", seq.len(), nviews, desc);

    let mut md = String::new();
    writeln!(md, "# Landmark quality test: {}\n\n{}\n", args.label, desc)?;
    writeln!(md, "Image size {}x{} per view. Models in `{}`.\n", seq[0][0].width, seq[0][0].height, args.models.display())?;

    let mut first_results: Option<Vec<Vec<Option<LandmarkResult>>>> = None;
    writeln!(md, "## Inference time\n\n| provider | first-frame detector ms | landmark ms per frame ({} view{} batched) mean / p99 | re-detections |\n|---|---|---|---|", nviews, if nviews > 1 { "s" } else { "" })?;
    for &prov in &args.providers {
        let mut tr = FaceTracker::new(&args.models, prov, nviews)?;
        // warm-up (GPU kernels, allocators)
        for _ in 0..5 {
            let views: Vec<&GrayImage> = seq[0].iter().collect();
            tr.process(&views)?;
        }
        tr.reset();
        tr.detections_run = 0;
        let mut res: Vec<Vec<Option<LandmarkResult>>> = vec![Vec::new(); nviews];
        let mut lm_ms = Vec::new();
        let mut det_first = 0.0;
        for (fi, frame) in seq.iter().enumerate() {
            let views: Vec<&GrayImage> = frame.iter().collect();
            let r = tr.process(&views)?;
            if fi == 0 {
                det_first = tr.timing.detect_ms;
            } else {
                lm_ms.push(tr.timing.landmark_ms);
            }
            for (v, rv) in r.into_iter().enumerate() {
                res[v].push(rv);
            }
        }
        println!(
            "{prov:?}: detector {det_first:.2} ms, landmarks {:.2} ms mean / {:.2} p99",
            mean(&lm_ms),
            pct(&lm_ms, 0.99)
        );
        writeln!(
            md,
            "| {prov:?} | {det_first:.2} | {:.2} / {:.2} | {} |",
            mean(&lm_ms),
            pct(&lm_ms, 0.99),
            tr.detections_run.saturating_sub(nviews as u64)
        )?;
        if first_results.is_none() {
            first_results = Some(res);
        }
    }
    let res = first_results.unwrap();

    writeln!(md, "\n## Landmark jitter (head still)\n")?;
    writeln!(
        md,
        "Jitter = per-axis 1σ position noise over the sequence. **Residual** removes any common 2D motion \
         (similarity transform fitted on the rigid points), which is what's left as noise if the head moved slightly. \
         %IOD = relative to the outer-eye-corner distance. The pose simulation assumed 0.5–1 %IOD.\n"
    )?;
    writeln!(
        md,
        "| view | frames with face | IOD px | min presence | rigid raw px (%IOD) | rigid residual px (%IOD) | rigid residual max px | all 468 residual px |\n|---|---|---|---|---|---|---|---|"
    )?;
    let names = ["left", "right"];
    let mut stats = Vec::new();
    for v in 0..nviews {
        let frames: Vec<&GrayImage> = seq.iter().map(|f| &f[v]).collect();
        let s = analyse_view(&frames, &res[v]);
        match &s {
            None => writeln!(md, "| {} | {} / {} | face not found | | | | | |", names[v], 0, seq.len())?,
            Some(s) => {
                let (raw, rr) = (mean(&s.rigid_raw), mean(&s.rigid_resid));
                writeln!(
                    md,
                    "| {} | {} / {} | {:.1} | {:.3} | {:.3} ({:.2} %) | {:.3} ({:.2} %) | {:.3} | {:.3} |",
                    names[v],
                    s.frames_ok,
                    seq.len(),
                    s.iod,
                    s.presence_min,
                    raw,
                    raw / s.iod * 100.0,
                    rr,
                    rr / s.iod * 100.0,
                    s.rigid_resid.iter().cloned().fold(0.0, f64::max),
                    mean(&s.all_resid)
                )?;
                println!(
                    "{}: IOD {:.1}px, rigid jitter raw {:.3}px ({:.2}% IOD), residual {:.3}px ({:.2}%)",
                    names[v],
                    s.iod,
                    raw,
                    raw / s.iod * 100.0,
                    rr,
                    rr / s.iod * 100.0
                );
            }
        }
        stats.push(s);
    }

    writeln!(md, "\n## Patch alignment vs landmarks at the same points\n")?;
    writeln!(
        md,
        "Templates are cut from the first frame and aligned to sub-pixel in every frame (ZNCC Lucas-Kanade). \
         This is the precision layer planned for step 4.\n"
    )?;
    writeln!(md, "| view | point | landmark jitter px | patch jitter px | improvement |\n|---|---|---|---|---|")?;
    for (v, s) in stats.iter().enumerate() {
        let Some(s) = s else { continue };
        for (k, &li) in regions::PATCH_POINTS.iter().enumerate() {
            writeln!(
                md,
                "| {} | {} | {:.3} | {:.3} | {:.1}× |",
                names[v],
                li,
                s.patch_lm[k],
                s.patch_al[k],
                s.patch_lm[k] / s.patch_al[k].max(1e-6)
            )?;
        }
        writeln!(
            md,
            "| {} | **mean** | **{:.3}** | **{:.3}** | **{:.1}×** |",
            names[v],
            mean(&s.patch_lm),
            mean(&s.patch_al),
            mean(&s.patch_lm) / mean(&s.patch_al).max(1e-6)
        )?;
        writeln!(md, "\nMinimum ZNCC {:.3}; patch alignment {:.2} ms per frame for {} patches.\n", s.patch_zncc_min, s.patch_ms, s.patch_al.len())?;
        println!(
            "{}: patch jitter {:.3}px vs landmark {:.3}px at the same points",
            names[v],
            mean(&s.patch_al),
            mean(&s.patch_lm)
        );
    }

    if nviews == 2 {
        if let (Some(l), Some(r)) = (&stats[0], &stats[1]) {
            writeln!(md, "## Stereo disparity noise\n")?;
            writeln!(
                md,
                "Std dev over frames of (x_left − x_right) for the same point. This is what turns into depth noise: \
                 σ_Z ≈ Z² / (f·B) · σ_disparity.\n"
            )?;
            let dn = |a: &Vec<(f64, f64)>, b: &Vec<(f64, f64)>| -> f64 {
                let n = a.len().min(b.len());
                let d: Vec<f64> = (0..n).map(|i| a[i].0 - b[i].0).collect();
                std(&d)
            };
            let lm: Vec<f64> = regions::RIGID.iter().map(|&i| dn(&l.tracks[i], &r.tracks[i])).collect();
            let pa: Vec<f64> = (0..l.patch_tracks.len()).map(|k| dn(&l.patch_tracks[k], &r.patch_tracks[k])).collect();
            writeln!(md, "| method | mean disparity σ px |\n|---|---|\n| landmarks (rigid set) | {:.3} |\n| patch alignment | {:.3} |\n", mean(&lm), mean(&pa))?;
        }
    }

    // overlays
    writeln!(md, "## Overlays (first frame)\n")?;
    writeln!(md, "Green = rigid points used for pose, yellow boxes = alignment patches, red = mobile points (lips, lids, brows; excluded), grey = other mesh points.\n")?;
    for v in 0..nviews {
        if let Some(Some(r)) = res[v].iter().find(|r| r.is_some()) {
            let fi = res[v].iter().position(|r| r.is_some()).unwrap();
            let name = format!("overlay_{}.png", names[v]);
            let radius = ((r.iod() as f64 * 0.09).round() as f32).clamp(5.0, 15.0);
            overlay(&seq[fi][v], r, radius, &out.join(&name))?;
            writeln!(md, "![{}]({})\n", names[v], name)?;
        }
    }
    std::fs::write(out.join("report.md"), &md)?;
    println!("wrote {}", out.join("report.md").display());
    Ok(())
}
