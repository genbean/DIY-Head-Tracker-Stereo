//! The worker thread: frames in, landmarks, pose, filter, curves, then out to games
//! (TrackIR / freetrack) and optionally UDP. Also runs the calibration board capture. The GUI
//! talks to it through `Cmd` messages and reads `Shared`. Tracking keeps running when the
//! window is minimised.

use crate::align::{lens_offset, LensOffset, Patch};
use crate::calib::guide::{self, assess, guidance, live_check, Assessment, Coverage, GuideKind, LiveBoard, LiveCheck, PoseTags};
use crate::calib::{self, BoardSpec, Corners, DistModel, StereoCalibration};
use crate::capture::{CameraControl, GrayImage};
use crate::face::{regions, FaceTracker, Provider};
use crate::filter::OneEuro;
use crate::game::{GameOutput, GameProtocol};
use crate::geom::Pose;
use crate::mapping::map_all;
use crate::output::UdpOut;
use crate::pose::{initial_pose, to_6dof, HeadModel, PoseSolver, ReferenceBuilder, Rig};
use crate::settings::{self, log, Settings};
use crate::source::{Source, SourceCmd, SourceStatus, StereoFrame};
use std::collections::VecDeque;
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Tracking,
    Calibration,
}

pub enum Cmd {
    ApplySettings(Box<Settings>),
    RestartSource,
    StopSource,
    Recenter,
    SetMode(Mode),
    SetControl(CameraControl, i32, bool),
    StartJitter(f64),
    CalibCapture,
    CalibUndo,
    CalibClear,
    CalibSetAuto(bool),
    /// Put the solved result aside and go back to capturing (keeps the poses).
    CalibAddMore,
    CalibRun,
    CalibSave,
    ReloadCalibration,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Starting,
    LoadingModels,
    Running,
    Stopped,
    Error(String),
}

/// Exponential moving averages of stage times (ms).
#[derive(Clone, Copy, Debug, Default)]
pub struct Timings {
    pub decode: f64,
    pub detect: f64,
    pub landmarks: f64,
    pub refine: f64,
    pub pose: f64,
    /// Frame arrival to UDP send.
    pub latency: f64,
    /// Driver timestamp to arrival, if the driver stamps frames.
    pub transport: Option<f64>,
    pub fps: f64,
}

#[derive(Clone, Debug, Default)]
pub struct ViewOverlay {
    /// All 478 landmarks (image pixels).
    pub landmarks: Option<Vec<[f32; 2]>>,
    /// Pose points: (position, outlier?)
    pub used: Vec<([f32; 2], bool)>,
}

#[derive(Clone, Debug, Default)]
pub struct TrackState {
    pub lost: bool,
    pub have_model: bool,
    pub recenter_progress: Option<f32>,
    pub rms_px: f64,
    pub inliers: usize,
    pub model_points: usize,
}

#[derive(Clone, Debug)]
pub struct Jitter {
    pub seconds: f64,
    pub started: Instant,
    pub raw: Vec<[f64; 6]>,
    pub out: Vec<[f64; 6]>,
    pub lost_frames: usize,
    pub done: bool,
}

impl Jitter {
    pub fn std(v: &[[f64; 6]]) -> [f64; 6] {
        let n = v.len().max(1) as f64;
        std::array::from_fn(|a| {
            let m = v.iter().map(|x| x[a]).sum::<f64>() / n;
            (v.iter().map(|x| (x[a] - m).powi(2)).sum::<f64>() / n).sqrt()
        })
    }
}

#[derive(Clone, Debug)]
pub struct CalibOutcome {
    pub calib: StereoCalibration,
    pub per_view_rms: Vec<f64>,
    pub warnings: Vec<String>,
    /// The captures were the wrong way round and were solved again swapped.
    pub swapped: bool,
    /// How good it is, and what limits it.
    pub assessment: Option<Assessment>,
}

#[derive(Clone, Debug, Default)]
pub struct CalibState {
    pub detected: [Option<Corners>; 2],
    pub captures: usize,
    pub auto: bool,
    /// 0..1, how long the board has been held still.
    pub still: f32,
    pub last_capture: Option<Instant>,
    /// Outline (four outer corners) of each capture in the left image.
    pub coverage: Vec<[[f64; 2]; 4]>,
    pub running: bool,
    pub result: Option<CalibOutcome>,
    /// The result has been saved and tracking uses it.
    pub saved: bool,
    pub message: String,
    pub detect_ms: f64,
    /// What the user should do right now, and what kind of instruction it is.
    pub guide: String,
    pub guide_kind: Option<GuideKind>,
    /// Positions and angles the captured poses cover.
    pub targets: Coverage,
    /// Live accuracy check of the calibration in use (smoothed), and which one it is.
    pub live: Option<LiveCheck>,
    pub live_of: String,
}

/// State of the TrackIR / freetrack output.
#[derive(Clone, Debug, Default)]
pub struct GameStatus {
    pub active: bool,
    /// TrackIR game that has registered (ID, name).
    pub game: Option<(i32, String)>,
    pub error: Option<String>,
    pub dll_dir: String,
}

pub struct Shared {
    pub phase: Phase,
    pub mode: Mode,
    pub source: SourceStatus,
    pub frame_seq: u64,
    /// Half-size copies for display.
    pub display: Option<[Arc<GrayImage>; 2]>,
    pub image_size: (u32, u32),
    pub overlay: [ViewOverlay; 2],
    pub track: TrackState,
    pub raw: [f64; 6],
    /// Head pose after filtering and inversion (sent by UDP).
    pub out: [f64; 6],
    /// `out` after the response curves (sent to games).
    pub mapped: [f64; 6],
    pub game: GameStatus,
    /// (seconds since start, output) for the graphs.
    pub history: VecDeque<(f64, [f64; 6])>,
    pub timings: Timings,
    pub jitter: Option<Jitter>,
    pub calib: CalibState,
    pub calibration_summary: String,
    pub calibration_nominal: bool,
    pub udp_sent: u64,
    pub udp_error: Option<String>,
    pub provider_note: String,
    pub recenters: u64,
    /// Set when the worker has swapped the lens halves itself; the GUI copies it into the
    /// settings it saves (and clears it).
    pub swap_lr: Option<bool>,
    /// Key and mouse output to games.
    pub keys: crate::keymouse::runner::Status,
    /// Where the head's centre was at Recenter, in the left lens image (full-resolution pixels),
    /// and how many pixels 1 cm is at that distance. None until Recenter.
    pub centre: Option<([f32; 2], f32)>,
}

impl Default for Shared {
    fn default() -> Self {
        Shared {
            phase: Phase::Starting,
            mode: Mode::Tracking,
            source: SourceStatus::default(),
            frame_seq: 0,
            display: None,
            image_size: (0, 0),
            overlay: Default::default(),
            track: TrackState::default(),
            raw: [0.0; 6],
            out: [0.0; 6],
            mapped: [0.0; 6],
            game: GameStatus::default(),
            history: VecDeque::new(),
            timings: Timings::default(),
            jitter: None,
            calib: CalibState { auto: true, ..Default::default() },
            calibration_summary: String::new(),
            calibration_nominal: true,
            udp_sent: 0,
            udp_error: None,
            provider_note: String::new(),
            recenters: 0,
            swap_lr: None,
            keys: Default::default(),
            centre: None,
        }
    }
}

pub struct Handle {
    pub tx: Sender<Cmd>,
    pub shared: Arc<Mutex<Shared>>,
}

pub fn spawn(settings: Settings, repaint: Box<dyn Fn() + Send>) -> Handle {
    let (tx, rx) = channel();
    let shared = Arc::new(Mutex::new(Shared::default()));
    let sh = shared.clone();
    std::thread::Builder::new()
        .name("tracker".into())
        .spawn(move || Worker::new(settings, sh, repaint).run(rx))
        .expect("spawn worker");
    Handle { tx, shared }
}

fn half(img: &GrayImage) -> GrayImage {
    let (w, h) = (img.width / 2, img.height / 2);
    let mut out = GrayImage::new(w, h);
    let sw = img.width as usize;
    for y in 0..h as usize {
        for x in 0..w as usize {
            let i = 2 * y * sw + 2 * x;
            let s = img.data[i] as u32 + img.data[i + 1] as u32 + img.data[i + sw] as u32 + img.data[i + sw + 1] as u32;
            out.data[y * w as usize + x] = ((s + 2) / 4) as u8;
        }
    }
    out
}

/// Time step for the smoothing filter: frames since the last processed one × the source's
/// frame period. Arrival times are no good here: the SVPRO camera produces frames evenly at
/// ~116 fps but delivers them in pairs, ~0.01 ms apart, every 16 ms.
fn filter_dt(last_seq: Option<u64>, seq: u64, period_s: f64) -> f64 {
    let frames = match last_seq {
        Some(l) if seq > l => seq - l,
        _ => 1,
    };
    frames as f64 * period_s
}

/// The head's rotation centre at Recenter, seen in the left lens: its pixel position and how
/// many pixels 1 cm of sideways movement is at that distance (for the head position window).
fn centre_in_left(rig: &Rig, m: &HeadModel) -> Option<([f32; 2], f32)> {
    let p = m.reference.apply(&m.pivot);
    let (u, v) = rig.left.project(&p)?;
    Some(([u as f32, v as f32], (rig.left.fx * 10.0 / p.z) as f32))
}

/// A calibration file can be used at this lens image size (same size, or the same aspect ratio scaled).
fn calibration_fits(c: &StereoCalibration, w: u32, h: u32) -> bool {
    (c.width, c.height) == (w, h) || (c.width as f64 / c.height as f64 - w as f64 / h as f64).abs() < 0.01
}

/// Whether a lens measurement shows the halves swapped: `None` until it is clear (enough
/// matches, nearly all disparities one sign). Swapped halves give negative disparities.
fn halves_swapped(o: &LensOffset) -> Option<bool> {
    if o.matches < 12 {
        None
    } else if o.positive > 0.8 {
        Some(false)
    } else if o.positive < 0.2 {
        Some(true)
    } else {
        None
    }
}

/// Solve the stereo calibration from captured board corners. If the result puts the right lens
/// on the left (the halves arrive swapped), solve again with the halves exchanged and say so,
/// so the user never has to fix the lens order by hand.
fn solve_calibration(
    spec: BoardSpec,
    left: &[Corners],
    right: &[Corners],
    (w, h): (u32, u32),
    nominal_b: f64,
) -> anyhow::Result<CalibOutcome> {
    let obj = spec.object_points();
    let solve = |l: &[Corners], r: &[Corners]| {
        calib::calibrate_stereo(&obj, l, r, w, h, DistModel::K1K2P1P2).map(|res| (StereoCalibration::from_result(&res, w, h, spec), res))
    };
    let (mut calib, mut res) = solve(left, right)?;
    let mut swapped = false;
    // the right camera sits at +x in the left camera's frame, so tvec.x is negative
    if calib.tvec[0] > 0.0 {
        if let Ok((c2, r2)) = solve(right, left) {
            if c2.tvec[0] < 0.0 {
                (calib, res, swapped) = (c2, r2, true);
            }
        }
    }
    let mut warnings = Vec::new();
    if calib.tvec[0] > 0.0 {
        warnings.push("The lens order is unclear (the right lens appears to be on the left): recapture with the board fully in view.".to_string());
    }
    let b = calib.baseline_mm();
    if (b - nominal_b).abs() > 0.2 * nominal_b {
        warnings.push(format!("Measured baseline {b:.1} mm is far from the expected {nominal_b:.0} mm: check the square size you entered."));
    }
    if calib.rms > 0.6 {
        warnings.push(format!(
            "Reprojection error {:.2} px is high: hold the board flat and still, make sure it is sharp, and recapture.",
            calib.rms
        ));
    }
    Ok(CalibOutcome { calib, per_view_rms: res.per_view_rms, warnings, swapped, assessment: None })
}

fn ema(old: f64, new: f64) -> f64 {
    if old == 0.0 {
        new
    } else {
        old + 0.1 * (new - old)
    }
}

/// Outer-corner descriptor used to tell board poses apart (normalised by image width).
fn board_descriptor(c: &Corners, spec: &BoardSpec, w: f64) -> [f64; 8] {
    let ids = [0, spec.cols - 1, spec.corner_count() - 1, (spec.rows - 1) * spec.cols];
    let mut d = [0.0; 8];
    for (k, &i) in ids.iter().enumerate() {
        d[2 * k] = c[i][0] / w;
        d[2 * k + 1] = c[i][1] / w;
    }
    d
}

struct Worker {
    settings: Settings,
    shared: Arc<Mutex<Shared>>,
    repaint: Box<dyn Fn() + Send>,
    source: Option<Source>,
    tracker: Option<FaceTracker>,
    tracker_provider: String,
    mode: Mode,
    calib_file: Option<StereoCalibration>,
    calib: Option<StereoCalibration>,
    rig: Option<Rig>,
    image_size: (u32, u32),
    model: Option<HeadModel>,
    builder: Option<ReferenceBuilder>,
    last_pose: Option<Pose>,
    lost_frames: usize,
    /// consecutive frames with the face in both lenses
    face_streak: usize,
    filters: [OneEuro; 6],
    last_out: [f64; 6],
    last_raw: [f64; 6],
    /// Sequence number of the last frame tracked (the filter's time step counts frames).
    last_seq: Option<u64>,
    udp: Option<UdpOut>,
    game: Option<GameOutput>,
    /// (enabled, protocol) the game output was built for
    game_cfg: Option<(bool, GameProtocol)>,
    solver: PoseSolver,
    hotkey_seen: u64,
    t0: Instant,
    // calibration capture
    captures: Vec<(Corners, Corners)>,
    /// Where each capture is in the picture (for coverage).
    capture_tags: Vec<PoseTags>,
    capture_size: (u32, u32),
    prev_corners: Option<(Corners, Corners)>,
    still_since: Option<Instant>,
    capture_now: bool,
    calib_rx: Option<Receiver<anyhow::Result<CalibOutcome>>>,
    fps_window: (Instant, u32),
    /// When to try the camera again after it failed (unplugged, busy...).
    retry_at: Option<Instant>,
    /// Lens alignment measured from the live image (for the uncalibrated rig), with the image size.
    lens: Option<((u32, u32), LensOffset)>,
    /// Attempts so far and when to try next (a dark or flat scene may give too few matches).
    lens_tries: u32,
    lens_next: Instant,
    /// The lens halves have been swapped automatically once this run (never flip-flop).
    auto_swapped: bool,
    /// Key and mouse output to games, and when it last ran.
    keys: crate::keymouse::runner::Runner,
    keys_at: Instant,
}

impl Worker {
    fn new(settings: Settings, shared: Arc<Mutex<Shared>>, repaint: Box<dyn Fn() + Send>) -> Worker {
        let calib_file = match StereoCalibration::load(&settings::calibration_path()) {
            Ok(c) => Some(c),
            Err(e) => {
                if settings::calibration_path().exists() {
                    log(format!("calibration.json unreadable: {e:#}"));
                }
                None
            }
        };
        Worker {
            settings,
            shared,
            repaint,
            source: None,
            tracker: None,
            tracker_provider: String::new(),
            mode: Mode::Tracking,
            calib_file,
            calib: None,
            rig: None,
            image_size: (0, 0),
            model: None,
            builder: None,
            last_pose: None,
            lost_frames: 0,
            face_streak: 0,
            filters: Default::default(),
            last_out: [0.0; 6],
            last_raw: [0.0; 6],
            last_seq: None,
            udp: None,
            game: None,
            game_cfg: None,
            solver: PoseSolver::default(),
            hotkey_seen: crate::hotkey::presses(),
            t0: Instant::now(),
            captures: Vec::new(),
            capture_tags: Vec::new(),
            capture_size: (0, 0),
            prev_corners: None,
            still_since: None,
            capture_now: false,
            calib_rx: None,
            fps_window: (Instant::now(), 0),
            retry_at: None,
            lens: None,
            lens_tries: 0,
            lens_next: Instant::now(),
            auto_swapped: false,
            keys: crate::keymouse::runner::Runner::new(),
            keys_at: Instant::now(),
        }
    }

    fn sh(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().unwrap()
    }

    fn set_phase(&self, p: Phase) {
        self.sh().phase = p;
        (self.repaint)();
    }

    fn run(mut self, rx: Receiver<Cmd>) {
        self.apply_output_settings();
        crate::hotkey::set_binding(self.settings.recenter_binding);
        crate::hotkey::set_toggle_binding(self.settings.keymouse.toggle_binding);
        self.load_tracker();
        self.start_source();
        loop {
            loop {
                match rx.try_recv() {
                    Ok(c) => self.handle(c),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return,
                }
            }
            let p = crate::hotkey::presses();
            if p != self.hotkey_seen {
                self.hotkey_seen = p;
                self.start_recenter();
            }
            self.poll_calibration();
            let frame = self.source.as_ref().and_then(|s| s.slot.take(Duration::from_millis(50)));
            if let Some(src) = &self.source {
                let st = src.status.lock().unwrap().clone();
                let failed = st.error.clone();
                self.sh().source = st;
                if let Some(e) = failed {
                    if !matches!(self.sh().phase, Phase::Error(_)) {
                        self.set_phase(Phase::Error(e));
                    }
                    // camera unplugged etc.: keep sending the held pose so the game doesn't drop out,
                    // and try the camera again every few seconds
                    self.hold_output();
                    let due = *self.retry_at.get_or_insert_with(|| Instant::now() + Duration::from_secs(3));
                    if Instant::now() >= due {
                        self.retry_at = None;
                        self.source = Some(Source::start(&self.settings));
                    }
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                }
            } else {
                std::thread::sleep(Duration::from_millis(20));
            }
            if let Some(f) = frame {
                self.process(f);
            }
            // no frames (camera stalled, models loading...): let go of any keys held
            if self.keys_at.elapsed() > Duration::from_millis(250) {
                self.key_output(None);
            }
        }
    }

    fn handle(&mut self, c: Cmd) {
        match c {
            Cmd::ApplySettings(s) => {
                let s = *s;
                let restart = s.source != self.settings.source
                    || s.camera_name != self.settings.camera_name
                    || s.camera_mode != self.settings.camera_mode
                    || s.swap_lr != self.settings.swap_lr
                    || s.replay_dir != self.settings.replay_dir
                    || s.replay_fps != self.settings.replay_fps;
                let reload = s.provider != self.settings.provider;
                let calib_change = s.nominal_hfov_deg != self.settings.nominal_hfov_deg
                    || s.nominal_baseline_mm != self.settings.nominal_baseline_mm;
                let remodel = s.pivot_depth_mm != self.settings.pivot_depth_mm;
                self.settings = s;
                self.apply_output_settings();
                crate::hotkey::set_binding(self.settings.recenter_binding);
                crate::hotkey::set_toggle_binding(self.settings.keymouse.toggle_binding);
                if reload {
                    self.tracker = None;
                    self.load_tracker();
                }
                if calib_change {
                    self.calib = None;
                }
                if restart {
                    self.start_source();
                }
                if remodel && self.model.is_some() {
                    self.start_recenter();
                }
            }
            Cmd::RestartSource => self.start_source(),
            Cmd::StopSource => {
                self.source = None;
                self.set_phase(Phase::Stopped);
            }
            Cmd::Recenter => self.start_recenter(),
            Cmd::SetMode(m) => {
                self.mode = m;
                self.prev_corners = None;
                self.still_since = None;
                let mut sh = self.sh();
                sh.mode = m;
                sh.calib.detected = [None, None];
            }
            Cmd::SetControl(c, v, auto) => {
                if let Some(s) = &self.source {
                    s.send(SourceCmd::SetControl(c, v, auto));
                }
            }
            Cmd::StartJitter(secs) => {
                self.sh().jitter =
                    Some(Jitter { seconds: secs, started: Instant::now(), raw: Vec::new(), out: Vec::new(), lost_frames: 0, done: false });
            }
            Cmd::CalibCapture => self.capture_now = true,
            Cmd::CalibUndo => {
                self.captures.pop();
                self.capture_tags.pop();
                let targets = Coverage::of(&self.capture_tags);
                let mut sh = self.sh();
                sh.calib.coverage.pop();
                sh.calib.captures = self.captures.len();
                sh.calib.targets = targets;
                sh.calib.message = "Removed the last pose.".into();
            }
            Cmd::CalibClear => {
                self.captures.clear();
                self.capture_tags.clear();
                let mut sh = self.sh();
                sh.calib.coverage.clear();
                sh.calib.captures = 0;
                sh.calib.targets = Coverage::of(&[]);
                sh.calib.result = None;
                sh.calib.saved = false;
                sh.calib.message.clear();
            }
            Cmd::CalibSetAuto(a) => self.sh().calib.auto = a,
            Cmd::CalibAddMore => {
                let mut sh = self.sh();
                sh.calib.result = None;
                sh.calib.saved = false;
                sh.calib.live = None;
                sh.calib.message = "Add poses where the checklist is still empty, then run the calibration again.".into();
            }
            Cmd::CalibRun => self.run_calibration(),
            Cmd::CalibSave => self.save_calibration(),
            Cmd::ReloadCalibration => {
                self.calib_file = StereoCalibration::load(&settings::calibration_path()).ok();
                self.calib = None;
            }
        }
    }

    fn apply_output_settings(&mut self) {
        self.udp = None;
        self.sh().udp_error = None;
        if self.settings.udp_enabled {
            match UdpOut::new(&self.settings.udp_host, self.settings.udp_port) {
                Ok(u) => self.udp = Some(u),
                Err(e) => {
                    log(format!("UDP output: {e:#}"));
                    self.sh().udp_error = Some(format!("{e:#}"));
                }
            }
        }
        // rebuild the game output only when its own settings change (curve edits arrive here too)
        let cfg = (self.settings.game_output, self.settings.game_protocol);
        if self.game_cfg != Some(cfg) {
            self.game_cfg = Some(cfg);
            self.game = None;
            let mut status = GameStatus::default();
            if cfg.0 {
                match GameOutput::start(cfg.1) {
                    Ok(g) => {
                        status.active = true;
                        status.dll_dir = g.dll_dir.display().to_string();
                        self.game = Some(g);
                    }
                    Err(e) => {
                        log(format!("game output: {e:#}"));
                        status.error = Some(format!("{e:#}"));
                    }
                }
            }
            self.sh().game = status;
            self.send_outputs();
        }
    }

    /// Send the current pose to the game and UDP outputs; returns the mapped pose.
    fn send_outputs(&mut self) -> [f64; 6] {
        let mapped = map_all(&self.settings.curves, &self.last_out);
        if let Some(g) = &mut self.game {
            g.send(&mapped, &self.last_raw);
        }
        if let Some(u) = &mut self.udp {
            u.send(&self.last_out);
        }
        mapped
    }

    fn load_tracker(&mut self) {
        self.set_phase(Phase::LoadingModels);
        let want = Provider::parse(&self.settings.provider).unwrap_or(Provider::DirectMl);
        let dir = settings::model_dir();
        let t = Instant::now();
        let r = FaceTracker::new(&dir, want, 2).map(|t| (t, want)).or_else(|e| {
            log(format!("loading face models with {want:?} failed: {e:#}"));
            if want == Provider::DirectMl {
                FaceTracker::new(&dir, Provider::Cpu, 2).map(|t| (t, Provider::Cpu))
            } else {
                Err(e)
            }
        });
        match r {
            Ok((t2, p)) => {
                log(format!("face models loaded with {p:?} in {:.2} s", t.elapsed().as_secs_f64()));
                self.tracker = Some(t2);
                self.tracker_provider = format!("{p:?}");
                self.sh().provider_note = if p != want {
                    "GPU (DirectML) unavailable - running on the CPU".into()
                } else if p == Provider::DirectMl {
                    "GPU (DirectML)".into()
                } else {
                    "CPU".into()
                };
                self.set_phase(Phase::Starting);
            }
            Err(e) => self.set_phase(Phase::Error(format!("could not load the face models from {}: {e:#}", dir.display()))),
        }
    }

    fn start_source(&mut self) {
        self.retry_at = None;
        self.source = None;
        // the lens order may have changed: measure the alignment again
        self.lens = None;
        self.lens_tries = 0;
        if self.calib.as_ref().is_some_and(|c| c.nominal) {
            self.calib = None;
        }
        self.set_phase(Phase::Starting);
        self.source = Some(Source::start(&self.settings));
    }

    fn start_recenter(&mut self) {
        self.builder = Some(ReferenceBuilder::new(regions::RIGID, self.settings.recenter_frames.max(5)));
        self.sh().track.recenter_progress = Some(0.0);
        log("recenter started");
    }

    /// Without a usable calibration file, measure how the lenses line up from the live image
    /// (about 40 ms, once; retried every 2 s for a while if the scene has too little texture),
    /// so the nominal rig allows for the vertical offset and swapped halves are put right.
    /// Returns true if it restarted the camera to swap the halves (drop this frame).
    fn measure_lenses(&mut self, f: &StereoFrame) -> bool {
        let size = (f.left.width, f.left.height);
        let file_fits = self.calib_file.as_ref().is_some_and(|c| calibration_fits(c, size.0, size.1));
        if file_fits || self.lens.is_some_and(|(s, _)| s == size) || self.lens_tries >= 15 || Instant::now() < self.lens_next {
            return false;
        }
        self.lens_tries += 1;
        self.lens_next = Instant::now() + Duration::from_secs(2);
        let t = Instant::now();
        let o = lens_offset(&f.left, &f.right);
        let ms = t.elapsed().as_secs_f64() * 1e3;
        let Some((o, swapped)) = o.and_then(|o| halves_swapped(&o).map(|s| (o, s))) else {
            log(format!("lens alignment: not enough texture to measure yet (try {}, {ms:.0} ms)", self.lens_tries));
            return false;
        };
        log(format!(
            "lens alignment: disparity {:+.1} px ({:.0} % positive), right image {:+.1} px vertically, {} points, {ms:.0} ms",
            o.disparity,
            o.positive * 100.0,
            o.dy,
            o.matches
        ));
        if swapped && !self.auto_swapped {
            self.swap_lens_order("the left half shows the right lens");
            return true;
        }
        self.lens = Some((size, o));
        self.calib = None;
        false
    }

    /// Calibration matching the current image size (file if it fits, otherwise the nominal one).
    fn ensure_calibration(&mut self, w: u32, h: u32) {
        if self.calib.is_some() && self.image_size == (w, h) {
            return;
        }
        self.image_size = (w, h);
        let lens = self.lens.filter(|(s, _)| *s == (w, h)).map(|(_, o)| o);
        let nominal = || {
            let c = StereoCalibration::nominal(w, h, self.settings.nominal_hfov_deg, self.settings.nominal_baseline_mm);
            // a swapped lens order can't be fixed by an offset; the summary says what to do instead
            match lens {
                Some(o) if o.positive > 0.5 => c.with_vertical_offset(o.dy as f64),
                _ => c,
            }
        };
        let (c, note) = match &self.calib_file {
            Some(f) if (f.width, f.height) == (w, h) => (f.clone(), None),
            Some(f) if calibration_fits(f, w, h) => (f.scaled(w, h), None),
            Some(f) => (
                nominal(),
                Some(format!("calibration was made at {}x{}, camera now gives {w}x{h}: using nominal values", f.width, f.height)),
            ),
            None => (nominal(), None),
        };
        let summary = if c.nominal {
            let mut s = note.unwrap_or_else(|| {
                format!(
                    "Not calibrated: assuming {:.0}° field of view and {:.0} mm baseline. Run the calibration for accurate tracking.",
                    self.settings.nominal_hfov_deg, self.settings.nominal_baseline_mm
                )
            });
            match lens {
                // only after one automatic swap already: the scene is confusing the measurement
                Some(o) if o.positive < 0.5 => s.push_str(
                    " The lens order is unclear: point the camera at a scene with more detail, or run the calibration.",
                ),
                Some(o) if o.dy.abs() >= 1.0 => {
                    s.push_str(&format!(" Measured lens offset: right image {:+.0} px vertically (allowed for).", o.dy))
                }
                _ => {}
            }
            s
        } else {
            format!(
                "Calibrated: {} board poses, RMS {:.2} px, baseline {:.1} mm, focal {:.0} px",
                c.views,
                c.rms,
                c.baseline_mm(),
                c.left.f()
            )
        };
        self.rig = Some(Rig::new(&c));
        let nominal_flag = c.nominal;
        self.calib = Some(c);
        // a new rig invalidates the face model
        if self.model.is_some() {
            self.model = None;
            self.builder = None;
        }
        let mut sh = self.sh();
        sh.calibration_summary = summary;
        sh.calibration_nominal = nominal_flag;
        sh.image_size = (w, h);
    }

    fn process(&mut self, f: StereoFrame) {
        if self.tracker.is_none() && self.mode == Mode::Tracking {
            return;
        }
        if !matches!(self.sh().phase, Phase::Running) {
            self.set_phase(Phase::Running);
        }
        let (w, h) = (f.left.width, f.left.height);
        if self.measure_lenses(&f) {
            return;
        }
        self.ensure_calibration(w, h);
        let (dl, dr) = (Arc::new(half(&f.left)), Arc::new(half(&f.right)));
        match self.mode {
            Mode::Tracking => self.track(&f),
            Mode::Calibration => {
                self.key_output(None);
                self.calibration_frame(&f)
            }
        }
        // frame rate of processed frames
        self.fps_window.1 += 1;
        let el = self.fps_window.0.elapsed().as_secs_f64();
        let fps = if el > 1.0 {
            let v = self.fps_window.1 as f64 / el;
            self.fps_window = (Instant::now(), 0);
            Some(v)
        } else {
            None
        };
        {
            let mut sh = self.sh();
            sh.frame_seq = f.seq;
            sh.display = Some([dl, dr]);
            sh.timings.decode = ema(sh.timings.decode, f.decode_ms);
            if let Some(t) = f.transport_ms {
                sh.timings.transport = Some(ema(sh.timings.transport.unwrap_or(0.0), t));
            }
            if let Some(v) = fps {
                sh.timings.fps = v;
            }
        }
        (self.repaint)();
    }

    /// Key and mouse output for the pose this frame (None: head not tracked, keys let go).
    fn key_output(&mut self, pose: Option<[f64; 6]>) {
        self.keys_at = Instant::now();
        let st = self.keys.update(&self.settings.keymouse, pose.as_ref());
        self.sh().keys = st;
    }

    fn hold_output(&mut self) {
        self.key_output(None);
        let mapped = self.send_outputs();
        let game = self.game.as_ref().and_then(|g| g.game().cloned());
        let mut sh = self.sh();
        sh.mapped = mapped;
        sh.game.game = game;
    }

    fn track(&mut self, f: &StereoFrame) {
        let tracker = self.tracker.as_mut().unwrap();
        let res = match tracker.process(&[&f.left, &f.right]) {
            Ok(r) => r,
            Err(e) => {
                log(format!("landmarks: {e:#}"));
                vec![None, None]
            }
        };
        let tm = tracker.timing;
        let mut overlay: [ViewOverlay; 2] = Default::default();
        for v in 0..2 {
            overlay[v].landmarks = res[v].as_ref().map(|r| r.points.iter().map(|p| [p[0], p[1]]).collect());
        }

        let rig = self.rig.clone().unwrap();
        let mut refine_ms = 0.0;
        let mut pose_ms = 0.0;
        let mut solved: Option<(Pose, f64, usize, Vec<[bool; 2]>)> = None;

        self.face_streak = if res[0].is_some() && res[1].is_some() { self.face_streak + 1 } else { 0 };
        if let (Some(l), Some(r)) = (&res[0], &res[1]) {
            // pixel observations for the rigid set
            let t0 = Instant::now();
            let idx = regions::RIGID;
            let left: Vec<[f64; 2]> = idx.iter().map(|&i| [l.points[i][0] as f64, l.points[i][1] as f64]).collect();
            let mut right: Vec<[f64; 2]> = idx.iter().map(|&i| [r.points[i][0] as f64, r.points[i][1] as f64]).collect();
            if self.settings.patch_refine {
                // pin the right-view point to the left one by patch alignment: far finer disparity
                for (k, &i) in idx.iter().enumerate() {
                    if !regions::PATCH_POINTS.contains(&i) {
                        continue;
                    }
                    let p = Patch::new(&f.left, left[k][0] as f32, left[k][1] as f32, 7);
                    if p.contrast < 4.0 {
                        continue;
                    }
                    let a = p.align(&f.right, right[k][0] as f32, right[k][1] as f32, 15);
                    let moved = ((a.x as f64 - right[k][0]).powi(2) + (a.y as f64 - right[k][1]).powi(2)).sqrt();
                    if a.converged && a.zncc > 0.85 && moved < 4.0 {
                        right[k] = [a.x as f64, a.y as f64];
                    }
                }
            }
            refine_ms = t0.elapsed().as_secs_f64() * 1e3;

            let mut finished = None;
            // wait for the landmark crop to settle after the face is found before averaging
            let settled = self.face_streak > 5;
            if let Some(b) = self.builder.as_mut().filter(|_| settled) {
                b.add(&rig, &left, &right);
                finished = if b.is_done() { Some(b.finish(self.settings.pivot_depth_mm)) } else { None };
                let prog = b.progress();
                self.shared.lock().unwrap().track.recenter_progress = Some(prog);
            }
            if self.builder.is_some() {
                if let Some(result) = finished {
                    match result {
                        Some(m) => {
                            log(format!("recentered: {} model points", m.points.len()));
                            self.last_pose = Some(m.reference);
                            self.model = Some(m);
                            self.filters.iter_mut().for_each(OneEuro::reset);
                            self.sh().recenters += 1;
                        }
                        None => log("recenter failed: too few points triangulated (check calibration / swap L-R)"),
                    }
                    self.builder = None;
                    self.sh().track.recenter_progress = None;
                }
            } else if self.model.is_none() && self.settings.auto_recenter {
                self.start_recenter();
            }

            if let Some(m) = &self.model {
                let t1 = Instant::now();
                let pick = |pts: &[[f64; 2]]| -> Vec<Option<[f64; 2]>> {
                    m.indices.iter().map(|i| idx.iter().position(|j| j == i).map(|k| pts[k])).collect()
                };
                let (ol, or) = (pick(&left), pick(&right));
                let init = match self.last_pose {
                    Some(p) if self.lost_frames < 10 => Some(p),
                    _ => initial_pose(&rig, m, &ol, &or),
                };
                if let Some(init) = init {
                    if let Some(sol) = self.solver.solve(&rig, m, [&ol, &or], &init) {
                        if sol.rms_px < 8.0 {
                            for v in 0..2 {
                                overlay[v].used = m
                                    .indices
                                    .iter()
                                    .enumerate()
                                    .map(|(k, &i)| {
                                        let p = if v == 0 { l.points[i] } else { r.points[i] };
                                        ([p[0], p[1]], sol.outlier[k][v])
                                    })
                                    .collect();
                            }
                            solved = Some((sol.pose, sol.rms_px, sol.inliers, sol.outlier));
                        }
                    }
                }
                pose_ms = t1.elapsed().as_secs_f64() * 1e3;
            }
        } else if self.builder.is_some() {
            // face lost during recenter: keep waiting
        }

        // output
        let dt = filter_dt(self.last_seq, f.seq, f.period_s);
        self.last_seq = Some(f.seq);
        let mut raw = None;
        if let (Some((pose, rms, inl, _)), Some(m)) = (&solved, &self.model) {
            self.last_pose = Some(*pose);
            self.lost_frames = 0;
            let d = to_6dof(pose, m);
            let mut out = [0.0; 6];
            for a in 0..6 {
                let p = if a < 3 { &self.settings.filter_pos } else { &self.settings.filter_rot };
                let y = if self.settings.filter_enabled { self.filters[a].filter(d[a], dt, p) } else { d[a] };
                out[a] = if self.settings.invert[a] { -y } else { y };
            }
            self.last_out = out;
            self.last_raw = d;
            raw = Some(d);
            let mut sh = self.sh();
            sh.track.rms_px = *rms;
            sh.track.inliers = *inl;
        } else {
            self.lost_frames += 1;
        }
        let out = self.last_out;
        self.key_output(raw.is_some().then_some(out));
        let mapped = self.send_outputs();
        let game = self.game.as_ref().and_then(|g| g.game().cloned());
        let latency = f.arrived.elapsed().as_secs_f64() * 1e3;

        let t = self.t0.elapsed().as_secs_f64();
        let lost = raw.is_none();
        let have_model = self.model.is_some();
        let model_points = self.model.as_ref().map_or(0, |m| m.points.len());
        let (sent, uerr) = self.udp.as_ref().map_or((0, None), |u| (u.sent, u.last_error.clone()));
        let centre = self.model.as_ref().and_then(|m| centre_in_left(&rig, m));
        let mut sh = self.sh();
        sh.centre = centre;
        sh.overlay = overlay;
        sh.track.lost = lost;
        sh.track.have_model = have_model;
        sh.track.model_points = model_points;
        if let Some(d) = raw {
            sh.raw = d;
        }
        sh.out = out;
        sh.mapped = mapped;
        sh.game.game = game;
        sh.history.push_back((t, out));
        while sh.history.front().is_some_and(|h| t - h.0 > 10.0) {
            sh.history.pop_front();
        }
        sh.timings.detect = ema(sh.timings.detect, tm.detect_ms);
        sh.timings.landmarks = ema(sh.timings.landmarks, tm.landmark_ms);
        sh.timings.refine = ema(sh.timings.refine, refine_ms);
        sh.timings.pose = ema(sh.timings.pose, pose_ms);
        sh.timings.latency = ema(sh.timings.latency, latency);
        sh.udp_sent = sent;
        sh.udp_error = uerr;
        if let Some(j) = &mut sh.jitter {
            if !j.done {
                match raw {
                    Some(d) => {
                        j.raw.push(d);
                        j.out.push(out);
                    }
                    None => j.lost_frames += 1,
                }
                if j.started.elapsed().as_secs_f64() >= j.seconds {
                    j.done = true;
                }
            }
        }
    }

    fn calibration_frame(&mut self, f: &StereoFrame) {
        let spec = self.settings.board;
        let t0 = Instant::now();
        let (dl, dr) = std::thread::scope(|s| {
            let a = s.spawn(|| calib::detect(&f.left, &spec));
            let b = calib::detect(&f.right, &spec);
            (a.join().unwrap_or(None), b)
        });
        let detect_ms = t0.elapsed().as_secs_f64() * 1e3;
        let w = f.left.width as f64;
        let (iw, ih) = (f.left.width, f.left.height);
        let mut still = 0.0;
        let mut captured = false;
        let mut novel_now = false;
        let mut live_tags = None;
        if let (Some(a), Some(b)) = (&dl, &dr) {
            let moved = self.prev_corners.as_ref().map(|(pa, pb)| {
                pa.iter()
                    .zip(a)
                    .chain(pb.iter().zip(b))
                    .map(|(p, q)| ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt())
                    .fold(0.0, f64::max)
            });
            if moved.is_some_and(|m| m < 1.0) {
                self.still_since.get_or_insert_with(Instant::now);
            } else {
                self.still_since = None;
            }
            let held = self.still_since.map_or(0.0, |t| t.elapsed().as_secs_f64());
            still = (held / 0.5).min(1.0) as f32;
            let desc = board_descriptor(a, &spec, w);
            let novel = self.captures.iter().all(|(c, _)| {
                let d = board_descriptor(c, &spec, w);
                desc.iter().zip(&d).map(|(x, y)| (x - y).powi(2)).sum::<f64>().sqrt() > 0.08
            });
            novel_now = novel;
            let t = guide::tags(a, &spec, iw, ih);
            live_tags = Some(t);
            // once solved, the board in view is for the live check: capture only on request
            let auto = {
                let sh = self.sh();
                sh.calib.auto && sh.calib.result.is_none()
            };
            if self.capture_now || (auto && still >= 1.0 && novel) {
                self.capture_now = false;
                if self.captures.is_empty() || self.capture_size == (iw, ih) {
                    self.capture_size = (iw, ih);
                    self.captures.push((a.clone(), b.clone()));
                    self.capture_tags.push(t);
                    captured = true;
                    self.still_since = None;
                }
            }
            self.prev_corners = Some((a.clone(), b.clone()));
        } else {
            self.prev_corners = None;
            self.still_since = None;
            if self.capture_now {
                self.capture_now = false;
                self.sh().calib.message = "Capture needs the whole board visible in both lenses.".into();
            }
        }
        // live accuracy check of the calibration that would be used: a new unsaved result first,
        // then whatever tracking uses now (the saved file, or the uncalibrated guess)
        let pending = {
            let sh = self.sh();
            sh.calib.result.as_ref().filter(|_| !sh.calib.saved).map(|o| o.calib.clone())
        };
        let (rig, live_of) = match pending {
            Some(c) if calibration_fits(&c, iw, ih) => (Some(Rig::new(&c.scaled(iw, ih))), "the new calibration (not saved yet)"),
            _ => match &self.calib {
                Some(c) if c.nominal => (self.rig.clone(), "the uncalibrated guess"),
                Some(_) => (self.rig.clone(), "the saved calibration"),
                None => (None, ""),
            },
        };
        let check = match (&rig, &dl, &dr) {
            (Some(r), Some(a), Some(b)) => live_check(r, &spec, a, b),
            _ => None,
        };
        let n = self.captures.len();
        let targets = Coverage::of(&self.capture_tags);
        let mut sh = self.sh();
        if captured {
            let c = &self.captures[n - 1].0;
            let ids = [0, spec.cols - 1, spec.corner_count() - 1, (spec.rows - 1) * spec.cols];
            sh.calib.coverage.push(std::array::from_fn(|k| c[ids[k]]));
            sh.calib.last_capture = Some(Instant::now());
            sh.calib.message = format!("Captured pose {n}.");
        }
        let just = sh.calib.last_capture.is_some_and(|t| t.elapsed().as_secs_f64() < 1.5);
        let live = LiveBoard { seen: [dl.is_some(), dr.is_some()], tags: live_tags, still, novel: novel_now, just_captured: just };
        let (kind, text) = guidance(&live, n, sh.calib.auto, &targets);
        sh.calib.guide_kind = Some(kind);
        sh.calib.guide = text;
        sh.calib.targets = targets;
        sh.calib.live = match (check, sh.calib.live) {
            // smooth the numbers so they are readable; start afresh when the board reappears
            (Some(c), Some(o)) if sh.calib.live_of == live_of => Some(LiveCheck {
                ray_gap_mm: o.ray_gap_mm + 0.2 * (c.ray_gap_mm - o.ray_gap_mm),
                scale_err: o.scale_err + 0.2 * (c.scale_err - o.scale_err),
                distance_mm: c.distance_mm,
            }),
            (Some(c), _) => Some(c),
            // board out of view: keep the last measurement of the same calibration on show
            (None, o) if sh.calib.live_of == live_of => o,
            (None, _) => None,
        };
        sh.calib.live_of = live_of.into();
        sh.calib.captures = n;
        sh.calib.detected = [dl, dr];
        sh.calib.still = still;
        sh.calib.detect_ms = ema(sh.calib.detect_ms, detect_ms);
    }

    fn run_calibration(&mut self) {
        if self.calib_rx.is_some() {
            return;
        }
        if self.captures.len() < 8 {
            self.sh().calib.message = format!("Capture at least 8 board poses first (have {}).", self.captures.len());
            return;
        }
        let spec = self.settings.board;
        let (w, h) = self.capture_size;
        let left: Vec<_> = self.captures.iter().map(|c| c.0.clone()).collect();
        let right: Vec<_> = self.captures.iter().map(|c| c.1.clone()).collect();
        let nominal_b = self.settings.nominal_baseline_mm;
        let (tx, rx) = channel();
        self.calib_rx = Some(rx);
        {
            let mut sh = self.sh();
            sh.calib.running = true;
            sh.calib.message = format!(
                "Calibrating: working out each lens's focal length, centre and distortion, and exactly where the right lens sits relative to the left, from {} poses. This takes a few seconds.",
                self.captures.len()
            );
        }
        std::thread::spawn(move || {
            let _ = tx.send(solve_calibration(spec, &left, &right, (w, h), nominal_b));
        });
    }

    fn poll_calibration(&mut self) {
        let Some(rx) = &self.calib_rx else { return };
        let r = match rx.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!("calibration thread failed")),
        };
        self.calib_rx = None;
        self.sh().calib.running = false;
        match r {
            Ok(mut o) => {
                log(format!(
                    "calibration: rms {:.3} (L {:.3} R {:.3}) baseline {:.2} mm, {} of {} poses{}",
                    o.calib.rms,
                    o.calib.rms_left,
                    o.calib.rms_right,
                    o.calib.baseline_mm(),
                    o.calib.views,
                    o.per_view_rms.len(),
                    if o.swapped { ", lens halves swapped" } else { "" }
                ));
                let mut msg = "Done. The grade and checks are below; hold the board up to see the live check, then save.".to_string();
                if o.swapped {
                    // the solution is for exchanged halves: make the live image and the captures match it
                    for c in &mut self.captures {
                        std::mem::swap(&mut c.0, &mut c.1);
                    }
                    let spec = self.settings.board;
                    let (w, h) = self.capture_size;
                    self.capture_tags = self.captures.iter().map(|(c, _)| guide::tags(c, &spec, w, h)).collect();
                    let ids = [0, spec.cols - 1, spec.corner_count() - 1, (spec.rows - 1) * spec.cols];
                    let coverage = self.captures.iter().map(|(c, _)| std::array::from_fn(|k| c[ids[k]])).collect();
                    self.sh().calib.coverage = coverage;
                    self.swap_lens_order("calibration found the right lens on the left");
                    msg = format!("The camera sends the lens images the other way round, so the app has swapped them. {msg}");
                }
                let targets = Coverage::of(&self.capture_tags);
                o.assessment = Some(assess(&o.calib, o.per_view_rms.len(), &targets, self.settings.nominal_baseline_mm));
                let mut sh = self.sh();
                sh.calib.message = msg;
                sh.calib.targets = targets;
                sh.calib.result = Some(o);
                sh.calib.saved = false;
                sh.calib.live = None;
            }
            Err(e) => {
                log(format!("calibration failed: {e:#}"));
                self.sh().calib.message = format!("Calibration failed: {e:#}");
            }
        }
        (self.repaint)();
    }

    /// Exchange the left and right halves of the camera image (Settings > Camera > Swap), tell
    /// the GUI so it saves the setting, and restart the camera. Done at most once a run, so a
    /// confusing scene can't make it flip back and forth.
    fn swap_lens_order(&mut self, why: &str) {
        self.auto_swapped = true;
        self.settings.swap_lr = !self.settings.swap_lr;
        log(format!("lens order: {why}; swapping the halves (swap_lr = {})", self.settings.swap_lr));
        self.sh().swap_lr = Some(self.settings.swap_lr);
        self.start_source();
    }

    fn save_calibration(&mut self) {
        let Some(o) = self.sh().calib.result.clone() else { return };
        match o.calib.save(&settings::calibration_path()) {
            Ok(()) => {
                log(format!("saved {}", settings::calibration_path().display()));
                self.calib_file = Some(o.calib);
                self.calib = None;
                self.model = None;
                let mut sh = self.sh();
                sh.calib.saved = true;
                sh.calib.message =
                    "Saved. Tracking uses this calibration from now on. Go to the Tracking tab, look at the screen and press Recenter.".into();
            }
            Err(e) => self.sh().calib.message = format!("Saving failed: {e:#}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filter::OneEuroParams;
    use crate::geom::Intrinsics;
    use nalgebra::{Rotation3, Vector3};

    #[test]
    fn lens_order_is_decided_only_when_clear() {
        let o = |positive: f32, matches: usize| LensOffset { disparity: 40.0, dy: 32.0, positive, matches };
        assert_eq!(halves_swapped(&o(1.0, 13)), Some(false));
        assert_eq!(halves_swapped(&o(0.0, 13)), Some(true));
        // mixed signs or too few matches: wait for a better view
        assert_eq!(halves_swapped(&o(0.5, 40)), None);
        assert_eq!(halves_swapped(&o(0.0, 5)), None);
    }

    /// Board corners seen by a stereo camera, projected exactly (no image), for the solver.
    fn board_views(spec: &BoardSpec, kl: &Intrinsics, kr: &Intrinsics, rel: &Pose) -> (Vec<Corners>, Vec<Corners>) {
        let obj = spec.object_points();
        let c = Vector3::new(spec.cols as f64 * spec.square_mm / 2.0, spec.rows as f64 * spec.square_mm / 2.0, 0.0);
        let (mut lv, mut rv) = (Vec::new(), Vec::new());
        for k in 0..14 {
            let a = k as f64;
            let r = Rotation3::from_scaled_axis(Vector3::new(0.35 * (a * 1.3).sin(), 0.4 * (a * 0.7).cos(), 0.2 * (a * 2.1).sin()));
            let t = Vector3::new(32.0 + 90.0 * (a * 0.9).sin(), 60.0 * (a * 1.7).cos(), 550.0 + 20.0 * a);
            let pose = Pose { r, t: t - r * c };
            let proj = |k: &Intrinsics, p: &Pose| -> Corners {
                obj.iter().map(|q| k.project(&p.apply(q)).map(|(u, v)| [u, v]).unwrap()).collect()
            };
            lv.push(proj(kl, &pose));
            rv.push(proj(kr, &rel.compose(&pose)));
        }
        (lv, rv)
    }

    #[test]
    fn calibration_puts_swapped_halves_right_by_itself() {
        let spec = BoardSpec::default();
        let kl = Intrinsics { fx: 760.0, fy: 762.0, cx: 640.0, cy: 400.0, dist: [-0.1, 0.03, 0.0, 0.0, 0.0] };
        let kr = Intrinsics { fx: 765.0, fy: 766.0, cx: 636.0, cy: 432.0, dist: [-0.1, 0.03, 0.0, 0.0, 0.0] };
        let rel = Pose::from_params(&[0.004, -0.01, 0.003, -64.0, 0.4, 0.8]);
        let (lv, rv) = board_views(&spec, &kl, &kr, &rel);

        let ok = solve_calibration(spec, &lv, &rv, (1280, 800), 64.0).unwrap();
        assert!(!ok.swapped && ok.calib.tvec[0] < 0.0, "{:?}", ok.calib.tvec);

        // the camera delivers the right lens in the left half
        let fixed = solve_calibration(spec, &rv, &lv, (1280, 800), 64.0).unwrap();
        assert!(fixed.swapped, "should have noticed the swapped halves");
        assert!(fixed.calib.tvec[0] < 0.0 && (fixed.calib.baseline_mm() - 64.0).abs() < 1.0, "{:?}", fixed.calib.tvec);
        assert!((fixed.calib.left.cy - kl.cy).abs() < 2.0, "left lens is the real left one: cy {}", fixed.calib.left.cy);
        assert!(fixed.warnings.is_empty(), "{:?}", fixed.warnings);
    }

    #[test]
    fn filter_dt_counts_frames_not_arrival_gaps() {
        // first frame: one frame period
        assert!((filter_dt(None, 1, 1.0 / 120.0) - 1.0 / 120.0).abs() < 1e-12);
        // next frame, and three frames later (two replaced in the slot while we were busy)
        assert!((filter_dt(Some(10), 11, 1.0 / 116.0) - 1.0 / 116.0).abs() < 1e-12);
        assert!((filter_dt(Some(10), 13, 1.0 / 116.0) - 3.0 / 116.0).abs() < 1e-12);
        // a restarted source (sequence went back) counts as one frame
        assert!((filter_dt(Some(500), 1, 0.01) - 0.01).abs() < 1e-12);
    }

    /// The SVPRO camera delivers its 120 fps in pairs, ~0.01 ms apart, every 16 ms. Timing the
    /// filter by arrival makes it all but ignore every second frame; counting frames doesn't.
    #[test]
    fn paired_delivery_is_smoothed_like_steady_delivery() {
        let p = Settings::default().filter_rot;
        let noise = |i: u64| {
            let s = (i + 1).wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((s >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 0.4
        };
        // a slow 0.5 Hz, 10° head turn plus landmark noise, sampled evenly at 120 fps
        let turning = |i: u64| 10.0 * (std::f64::consts::TAU * 0.5 * i as f64 / 120.0).sin();
        let still = |_: u64| 0.0;
        let run = |truth: &dyn Fn(u64) -> f64, dts: &dyn Fn(u64) -> f64, p: &OneEuroParams| {
            let mut f = OneEuro::default();
            let errs: Vec<f64> = (0..1200).map(|i| f.filter(truth(i) + noise(i), dts(i), p) - truth(i)).collect();
            (errs[240..].iter().map(|e| e * e).sum::<f64>() / 960.0).sqrt()
        };
        let steady_dt = |_| 1.0 / 120.0;
        let arrival_dt = |i: u64| if i % 2 == 1 { 0.00001 } else { 2.0 / 120.0 };
        let frames_dt = |i: u64| filter_dt(Some(i), i + 1, 1.0 / 120.0);
        for (name, truth) in [("turning", &turning as &dyn Fn(u64) -> f64), ("still", &still)] {
            let steady = run(truth, &steady_dt, &p);
            let paired_arrival = run(truth, &arrival_dt, &p);
            let by_frames = run(truth, &frames_dt, &p);
            eprintln!("{name}: RMS error steady {steady:.4}, paired timed by arrival {paired_arrival:.4}, paired timed by frame count {by_frames:.4}");
            assert!((by_frames - steady).abs() < 1e-9);
            assert!(paired_arrival > steady * 1.05, "{name}: arrival timing should be measurably worse");
        }
    }
}
