//! Paced load benchmark: runs the stereo face pipeline at a fixed frame rate on saved frames and
//! reports CPU time consumed (all threads) and per-frame latency. Watch GPU load externally.
//! Usage: load_bench --frames-dir DIR [--provider cpu|dml] [--fps 120] [--seconds 20] [--threads N]
use anyhow::{Context, Result};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use stereo_headtracker::align::Patch;
use stereo_headtracker::face::{regions, FaceTracker, Provider};
use stereo_headtracker::imgproc::load_gray;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

fn cpu_seconds() -> f64 {
    let (mut c, mut e, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u).ok() };
    let f = |t: FILETIME| ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64 * 1e-7;
    f(k) + f(u)
}

fn main() -> Result<()> {
    let mut dir = None;
    let (mut prov, mut fps, mut secs) = (Provider::DirectMl, 120.0f64, 20.0f64);
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--frames-dir" => dir = it.next().map(PathBuf::from),
            "--provider" => prov = Provider::parse(&it.next().unwrap()).context("provider")?,
            "--fps" => fps = it.next().unwrap().parse()?,
            "--seconds" => secs = it.next().unwrap().parse()?,
            _ => {}
        }
    }
    let dir = dir.context("--frames-dir")?;
    let l = load_gray(&dir.join("left_0000.png"), None)?;
    let r = load_gray(&dir.join("right_0000.png"), None)?;
    let mut tr = FaceTracker::new(&PathBuf::from("models"), prov, 2)?;
    let res = tr.process(&[&l, &r])?;
    let lm = res[0].as_ref().context("no face")?;
    let patches: Vec<Patch> = regions::PATCH_POINTS.iter().map(|&i| Patch::new(&l, lm.points[i][0], lm.points[i][1], 8)).collect();
    for _ in 0..50 {
        tr.process(&[&l, &r])?;
    }
    let period = Duration::from_secs_f64(1.0 / fps);
    let c0 = cpu_seconds();
    let t0 = Instant::now();
    let mut next = Instant::now();
    let mut lat = Vec::new();
    let mut n = 0u64;
    while t0.elapsed().as_secs_f64() < secs {
        let s = Instant::now();
        let res = tr.process(&[&l, &r])?;
        for v in res.iter().flatten() {
            for (k, p) in patches.iter().enumerate() {
                let i = regions::PATCH_POINTS[k];
                let _ = p.align(&l, v.points[i][0], v.points[i][1], 20);
            }
        }
        lat.push(s.elapsed().as_secs_f64() * 1e3);
        n += 1;
        next += period;
        let now = Instant::now();
        if next > now {
            std::thread::sleep(next - now);
        } else {
            next = now;
        }
    }
    let wall = t0.elapsed().as_secs_f64();
    let cpu = cpu_seconds() - c0;
    lat.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!(
        "{prov:?}: {:.1} fps achieved, per-frame {:.2} ms mean / {:.2} ms p99, CPU {:.2} cores busy ({:.1} % of {} logical CPUs)",
        n as f64 / wall,
        lat.iter().sum::<f64>() / lat.len() as f64,
        lat[(lat.len() as f64 * 0.99) as usize],
        cpu / wall,
        100.0 * cpu / wall / std::thread::available_parallelism()?.get() as f64,
        std::thread::available_parallelism()?.get()
    );
    Ok(())
}
