//! Record a short clip of the stereo camera for replaying through the tracker (`track_lab`),
//! with a beep when recording starts and another when it stops, so the person in front of the
//! camera knows when to move.
//!
//! Usage: record_clip NAME [--seconds S] [--every N] [--swap] [--dir DIR]
//!   Saves left_/right_ PNG pairs of every Nth frame (default 2) to DIR/NAME
//!   (default testdata/real/NAME, which is gitignored) and clip.txt with the frame period.

use anyhow::{Context, Result};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use stereo_headtracker::capture::*;
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONASTERISK, MB_OK};

fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let name = a.get(1).filter(|s| !s.starts_with("--")).context("usage: record_clip NAME [--seconds S] [--every N] [--swap]")?;
    let opt = |k: &str| a.iter().position(|x| x == k).and_then(|i| a.get(i + 1));
    let seconds: f64 = opt("--seconds").and_then(|v| v.parse().ok()).unwrap_or(8.0);
    let every: usize = opt("--every").and_then(|v| v.parse().ok()).unwrap_or(2).max(1);
    let swap = a.iter().any(|x| x == "--swap");
    let dir = opt("--dir").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("testdata/real")).join(name);

    let dev = list_devices()?
        .into_iter()
        .find(|d| Camera::open(d.index).is_ok_and(|c| stereo_headtracker::source::choose_mode(c.modes(), None).is_some()))
        .context("no stereo camera found (is the tracker app still running?)")?;
    let mut cam = Camera::open(dev.index)?;
    let m = stereo_headtracker::source::choose_mode(cam.modes(), None).context("no stereo mode")?;
    for c in [CameraControl::Exposure, CameraControl::Gain] {
        if let Some(r) = cam.control_range(c) {
            let (v, auto) = stereo_headtracker::source::startup_control(&r, None);
            let _ = cam.set_control(c, v, auto);
        }
    }
    cam.set_mode(m.index)?;
    // let auto exposure settle
    let warm = Instant::now();
    while warm.elapsed() < Duration::from_secs(2) {
        let _ = cam.read();
    }
    unsafe {
        let _ = MessageBeep(MB_OK);
    }
    println!("recording {seconds} s from {m}");
    let t = Instant::now();
    let mut raw = Vec::new();
    while t.elapsed().as_secs_f64() < seconds {
        if let Some(f) = cam.read()? {
            raw.push(f.data);
        }
    }
    let el = t.elapsed().as_secs_f64();
    unsafe {
        let _ = MessageBeep(MB_ICONASTERISK);
    }
    drop(cam);
    std::fs::create_dir_all(&dir)?;
    let mut img = GrayImage::default();
    let mut n = 0;
    for data in raw.iter().step_by(every) {
        decode_to_gray(m.format, m.width, m.height, data, &mut img)?;
        let (l, r) = split_stereo(&img, StereoLayout::SideBySide, swap);
        l.save_png(&dir.join(format!("left_{n:04}.png")))?;
        r.save_png(&dir.join(format!("right_{n:04}.png")))?;
        n += 1;
    }
    let period = el / raw.len().max(1) as f64 * every as f64;
    std::fs::write(dir.join("clip.txt"), format!("period_s {period:.6}\nfps {:.2}\nframes {n}\nmode {m}\n", 1.0 / period))?;
    println!("{} frames in {el:.1} s ({:.1} fps); saved {n} pairs, {:.1} fps, to {}", raw.len(), raw.len() as f64 / el, 1.0 / period, dir.display());
    Ok(())
}
