//! Frame sources: the stereo camera (Media Foundation) or a folder of saved frames.
//! Each runs on its own thread and leaves only the newest frame in a slot, so a slow
//! consumer never builds up latency.

use crate::capture::{
    decode_to_gray, list_devices, split_stereo, system_time_100ns, Camera, CameraControl, ControlRange, GrayImage,
    StereoLayout, VideoMode,
};
use crate::settings::{log, ModePref, Settings, SourceKind};
use anyhow::{anyhow, bail, Context, Result};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub struct StereoFrame {
    pub seq: u64,
    pub left: GrayImage,
    pub right: GrayImage,
    /// When the frame reached this program.
    pub arrived: Instant,
    /// Time from the driver's capture stamp to arrival (ms), when the driver provides it.
    pub transport_ms: Option<f64>,
    pub decode_ms: f64,
    /// Seconds between frames as the source produces them (measured camera rate once known,
    /// else the mode's nominal rate). `seq` counts every frame, including ones replaced in the
    /// slot before they were processed, so `Δseq × period_s` is the true time between two frames.
    pub period_s: f64,
}

#[derive(Default)]
pub struct FrameSlot {
    frame: Mutex<Option<StereoFrame>>,
    cv: Condvar,
}

impl FrameSlot {
    fn put(&self, f: StereoFrame) -> bool {
        let mut g = self.frame.lock().unwrap();
        let dropped = g.is_some();
        *g = Some(f);
        self.cv.notify_one();
        dropped
    }

    /// Wait up to `timeout` for a frame.
    pub fn take(&self, timeout: Duration) -> Option<StereoFrame> {
        let g = self.frame.lock().unwrap();
        let (mut g, _) = self.cv.wait_timeout_while(g, timeout, |f| f.is_none()).unwrap();
        g.take()
    }
}

/// What the source thread reports back.
#[derive(Clone, Debug, Default)]
pub struct SourceStatus {
    pub name: String,
    pub mode: String,
    pub modes: Vec<VideoMode>,
    pub controls: Vec<(CameraControl, ControlRange)>,
    pub frames: u64,
    pub dropped: u64,
    pub fps: f64,
    pub error: Option<String>,
    pub running: bool,
}

pub enum SourceCmd {
    SetControl(CameraControl, i32, bool),
}

pub struct Source {
    pub slot: Arc<FrameSlot>,
    pub status: Arc<Mutex<SourceStatus>>,
    stop: Arc<AtomicBool>,
    cmd: Sender<SourceCmd>,
    thread: Option<JoinHandle<()>>,
}

impl Source {
    pub fn start(settings: &Settings) -> Source {
        let slot = Arc::new(FrameSlot::default());
        let status = Arc::new(Mutex::new(SourceStatus::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = channel();
        let (s2, st2, stop2, set) = (slot.clone(), status.clone(), stop.clone(), settings.clone());
        let thread = std::thread::Builder::new()
            .name("capture".into())
            .spawn(move || {
                st2.lock().unwrap().running = true;
                let r = match set.source {
                    SourceKind::Camera => run_camera(&set, &s2, &st2, &stop2, rx),
                    SourceKind::Replay => run_replay(&set, &s2, &st2, &stop2),
                };
                let mut st = st2.lock().unwrap();
                st.running = false;
                if let Err(e) = r {
                    log(format!("source stopped: {e:#}"));
                    st.error = Some(format!("{e:#}"));
                }
            })
            .expect("spawn capture thread");
        Source { slot, status, stop, cmd: tx, thread: Some(thread) }
    }

    pub fn send(&self, c: SourceCmd) {
        let _ = self.cmd.send(c);
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            // ReadSample returns with the next frame; don't hang the UI if the camera has stalled
            let deadline = Instant::now() + Duration::from_secs(2);
            while !t.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            if t.is_finished() {
                let _ = t.join();
            }
        }
    }
}

fn is_side_by_side(m: &VideoMode) -> bool {
    m.height > 0 && m.width as f64 / m.height as f64 > 2.5
}

/// Pick the camera mode: the saved preference if offered, else the side-by-side mode with the
/// best frame rate (counting anything above 120 fps as 120), then the most pixels, then MJPG.
/// Pixels, not width: the SVPRO camera offers 2560x720, a centre crop of its 2560x800 frame,
/// at the same width and rate, and the crop loses 10 % of the vertical field of view.
pub fn choose_mode(modes: &[VideoMode], pref: Option<&ModePref>) -> Option<VideoMode> {
    if let Some(p) = pref {
        if let Some(m) = modes.iter().find(|m| {
            m.format.to_string() == p.format && m.width == p.width && m.height == p.height && (m.fps() - p.fps).abs() < 0.5
        }) {
            return Some(m.clone());
        }
    }
    let supported = |m: &&VideoMode| {
        matches!(m.format.to_string().as_str(), "MJPG" | "YUY2" | "NV12" | "Y800" | "GREY") || m.format.0 == 0x50
    };
    modes
        .iter()
        .filter(|m| is_side_by_side(m))
        .filter(supported)
        .max_by_key(|m| (m.fps().min(120.0).round() as i64, m.width as u64 * m.height as u64, (m.format.to_string() == "MJPG") as u8))
        .cloned()
}

/// What to set a camera control to when the camera starts: the saved manual value (clamped to
/// the range), else the camera's automatic mode, else its default value.
///
/// The camera keeps control values between programs (the SVPRO camera stays at whatever
/// exposure the last program set), so "not manual" has to be set explicitly, or the app
/// would inherit a stale manual exposure. Returns (value, auto).
pub fn startup_control(range: &ControlRange, saved: Option<i32>) -> (i32, bool) {
    match saved {
        Some(v) => (v.clamp(range.min, range.max), false),
        None => (range.default, range.caps_flags & 1 != 0),
    }
}

fn open_camera(settings: &Settings) -> Result<Camera> {
    let devs = list_devices()?;
    if devs.is_empty() {
        bail!("no camera found - is the stereo camera plugged in?");
    }
    if let Some(name) = &settings.camera_name {
        if let Some(d) = devs.iter().find(|d| &d.name == name) {
            return Camera::open(d.index);
        }
        log(format!("camera '{name}' not found; looking for any stereo camera"));
    }
    for d in &devs {
        match Camera::open(d.index) {
            Ok(c) if c.modes().iter().any(is_side_by_side) => return Ok(c),
            Ok(_) => log(format!("'{}' has no side-by-side stereo mode", d.name)),
            Err(e) => log(format!("opening '{}': {e:#}", d.name)),
        }
    }
    bail!("no camera with a side-by-side stereo mode (aspect > 2.5:1) was found")
}

fn run_camera(settings: &Settings, slot: &FrameSlot, status: &Mutex<SourceStatus>, stop: &AtomicBool, rx: Receiver<SourceCmd>) -> Result<()> {
    let mut cam = open_camera(settings)?;
    let mode = choose_mode(cam.modes(), settings.camera_mode.as_ref()).ok_or_else(|| anyhow!("no usable stereo mode"))?;
    cam.set_mode(mode.index).context("selecting camera mode")?;
    log(format!("camera '{}' mode {mode}", cam.info.name));
    for (c, v) in [(CameraControl::Exposure, settings.exposure), (CameraControl::Gain, settings.gain)] {
        let Some(range) = cam.control_range(c) else { continue };
        let (value, auto) = startup_control(&range, v);
        if let Err(e) = cam.set_control(c, value, auto) {
            log(format!("set {c:?}: {e:#}"));
        }
    }
    {
        let mut st = status.lock().unwrap();
        st.name = cam.info.name.clone();
        st.mode = mode.to_string();
        st.modes = cam.modes().to_vec();
        st.controls = CameraControl::ALL.iter().filter_map(|&c| cam.control_range(c).map(|r| (c, r))).collect();
    }
    let mut full = GrayImage::default();
    let mut seq = 0u64;
    let mut win_start = Instant::now();
    let mut win_frames = 0u32;
    let mut measured_fps = 0.0f64;
    while !stop.load(Ordering::SeqCst) {
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                SourceCmd::SetControl(c, v, auto) => {
                    if let Err(e) = cam.set_control(c, v, auto) {
                        log(format!("set {c:?}: {e:#}"));
                    }
                    if let Some(r) = cam.control_range(c) {
                        let mut st = status.lock().unwrap();
                        if let Some(e) = st.controls.iter_mut().find(|e| e.0 == c) {
                            e.1 = r;
                        }
                    }
                }
            }
        }
        let Some(raw) = cam.read()? else { continue };
        let arrived = Instant::now();
        let transport_ms = raw.device_system_time.map(|d| (raw.received_system_time - d as i64) as f64 / 1e4).filter(|v| *v >= 0.0 && *v < 1000.0);
        let t0 = Instant::now();
        if let Err(e) = decode_to_gray(mode.format, mode.width, mode.height, &raw.data, &mut full) {
            log(format!("decode: {e}"));
            continue;
        }
        let (left, right) = split_stereo(&full, StereoLayout::SideBySide, settings.swap_lr);
        let decode_ms = t0.elapsed().as_secs_f64() * 1e3;
        seq += 1;
        let period_s = 1.0 / if measured_fps > 1.0 { measured_fps } else { mode.fps().max(1.0) };
        let dropped = slot.put(StereoFrame { seq, left, right, arrived, transport_ms, decode_ms, period_s });
        win_frames += 1;
        let mut st = status.lock().unwrap();
        st.frames = seq;
        st.dropped += dropped as u64;
        let el = win_start.elapsed().as_secs_f64();
        if el > 1.0 {
            st.fps = win_frames as f64 / el;
            measured_fps = st.fps;
            win_start = Instant::now();
            win_frames = 0;
        }
    }
    let _ = system_time_100ns;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::FourCC;

    /// The modes the SVPRO "3D Global Shutter Camera" (USB 32e4:9282) reports, in its order.
    fn svpro_modes() -> Vec<VideoMode> {
        let mut v = Vec::new();
        let mut add = |f: FourCC, w: u32, h: u32, fps: &[u32]| {
            for &r in fps {
                v.push(VideoMode { index: v.len() as u32, format: f, width: w, height: h, fps_num: r, fps_den: 1 });
            }
        };
        for (w, h, rates) in [
            (2560, 800, &[120, 60, 25, 15, 10, 5][..]),
            (2560, 720, &[120, 60, 25, 15, 10, 5][..]),
            (1600, 600, &[120, 60, 15, 10, 5][..]),
            (1280, 480, &[120, 60, 25, 15, 10, 5][..]),
            (640, 240, &[210, 150, 120, 60, 25, 15, 10, 5][..]),
        ] {
            for &r in rates {
                add(FourCC::NV12, w, h, &[r]);
                add(FourCC::MJPG, w, h, &[r]);
            }
        }
        add(FourCC::YUY2, 2560, 800, &[5]);
        add(FourCC::YUY2, 2560, 720, &[5]);
        add(FourCC::YUY2, 1280, 480, &[15, 10, 5]);
        v
    }

    #[test]
    fn picks_full_sensor_mjpg_120_on_svpro() {
        // 2560x720 is a centre crop of the 1280x800 sensors: same width and rate, fewer rows.
        let m = choose_mode(&svpro_modes(), None).unwrap();
        assert_eq!((m.format, m.width, m.height, m.fps() as u32), (FourCC::MJPG, 2560, 800, 120));
    }

    #[test]
    fn more_rows_win_regardless_of_mode_order() {
        let mut modes = svpro_modes();
        modes.reverse();
        let m = choose_mode(&modes, None).unwrap();
        assert_eq!((m.format, m.width, m.height), (FourCC::MJPG, 2560, 800));
    }

    // Ranges as the SVPRO camera reports them.
    const EXPOSURE: ControlRange =
        ControlRange { min: -13, max: 0, step: 1, default: -6, current: -9, caps_flags: 3, current_flags: 2 };
    const GAIN: ControlRange =
        ControlRange { min: 0, max: 255, step: 1, default: 100, current: 180, caps_flags: 2, current_flags: 2 };

    #[test]
    fn startup_controls_restore_auto_or_default() {
        // a stale manual exposure left by another program goes back to automatic
        assert_eq!(startup_control(&EXPOSURE, None), (-6, true));
        // gain has no automatic mode: back to the camera default
        assert_eq!(startup_control(&GAIN, None), (100, false));
    }

    #[test]
    fn startup_controls_apply_saved_manual_values() {
        assert_eq!(startup_control(&EXPOSURE, Some(-3)), (-3, false));
        assert_eq!(startup_control(&GAIN, Some(300)), (255, false));
        assert_eq!(startup_control(&EXPOSURE, Some(-20)), (-13, false));
    }

    #[test]
    fn saved_preference_wins() {
        let pref = ModePref { format: "NV12".into(), width: 1280, height: 480, fps: 60.0 };
        let m = choose_mode(&svpro_modes(), Some(&pref)).unwrap();
        assert_eq!((m.format, m.width, m.height, m.fps() as u32), (FourCC::NV12, 1280, 480, 60));
    }
}

/// Saved frame pairs in a folder, sorted by name.
pub fn list_replay_pairs(dir: &str) -> Result<Vec<(PathBuf, PathBuf)>> {
    let dir = PathBuf::from(dir);
    let mut lefts: Vec<PathBuf> = std::fs::read_dir(&dir)
        .with_context(|| format!("reading {}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("left_")))
        .collect();
    lefts.sort();
    let pairs: Vec<_> = lefts
        .into_iter()
        .filter_map(|l| {
            let r = l.with_file_name(l.file_name()?.to_string_lossy().replacen("left_", "right_", 1));
            r.exists().then_some((l, r))
        })
        .collect();
    if pairs.is_empty() {
        bail!("no left_*.png / right_*.png pairs in {}", dir.display());
    }
    Ok(pairs)
}

fn run_replay(settings: &Settings, slot: &FrameSlot, status: &Mutex<SourceStatus>, stop: &AtomicBool) -> Result<()> {
    let pairs = list_replay_pairs(&settings.replay_dir)?;
    let load = |p: &PathBuf| crate::imgproc::load_gray(p, None);
    // Keep short sequences in memory so replay speed doesn't depend on the disk.
    let cache: Option<Vec<(GrayImage, GrayImage)>> = if pairs.len() <= 600 {
        Some(pairs.iter().map(|(l, r)| Ok((load(l)?, load(r)?))).collect::<Result<Vec<_>>>()?)
    } else {
        None
    };
    {
        let mut st = status.lock().unwrap();
        st.name = format!("Replay: {}", settings.replay_dir);
        st.mode = format!("{} frame pairs at {:.0} fps", pairs.len(), settings.replay_fps);
    }
    let period = Duration::from_secs_f64(1.0 / settings.replay_fps.clamp(1.0, 500.0));
    let mut next = Instant::now();
    let mut seq = 0u64;
    let mut win_start = Instant::now();
    let mut win_frames = 0;
    while !stop.load(Ordering::SeqCst) {
        let k = (seq as usize) % pairs.len();
        let t0 = Instant::now();
        let (mut left, mut right) = match &cache {
            Some(c) => c[k].clone(),
            None => (load(&pairs[k].0)?, load(&pairs[k].1)?),
        };
        if settings.swap_lr {
            std::mem::swap(&mut left, &mut right);
        }
        let decode_ms = t0.elapsed().as_secs_f64() * 1e3;
        next += period;
        let now = Instant::now();
        if next > now {
            std::thread::sleep(next - now);
        } else {
            next = now;
        }
        seq += 1;
        let dropped = slot.put(StereoFrame {
            seq,
            left,
            right,
            arrived: Instant::now(),
            transport_ms: None,
            decode_ms,
            period_s: period.as_secs_f64(),
        });
        win_frames += 1;
        let mut st = status.lock().unwrap();
        st.frames = seq;
        st.dropped += dropped as u64;
        let el = win_start.elapsed().as_secs_f64();
        if el > 1.0 {
            st.fps = win_frames as f64 / el;
            win_start = Instant::now();
            win_frames = 0;
        }
    }
    Ok(())
}
