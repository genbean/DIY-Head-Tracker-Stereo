//! Settings, file locations and a small log file.

use crate::calib::BoardSpec;
use crate::filter::OneEuroParams;
use crate::game::GameProtocol;
use crate::mapping::AxisCurve;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

pub const APP_NAME: &str = "Stereo Head Tracker";
const APP_DIR: &str = "StereoHeadTracker";

/// %APPDATA%\StereoHeadTracker (created on first use). The environment variable
/// STEREO_HT_DATA overrides it (used by tests so they never touch the real settings).
pub fn app_data_dir() -> PathBuf {
    let d = match std::env::var_os("STEREO_HT_DATA") {
        Some(p) => PathBuf::from(p),
        None => std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join(APP_DIR),
    };
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn settings_path() -> PathBuf {
    app_data_dir().join("settings.json")
}

pub fn calibration_path() -> PathBuf {
    app_data_dir().join("calibration.json")
}

/// Folder holding the program's own files: next to the .exe when installed,
/// the source tree (`software/`, found above `target\release`) when run with `cargo run`.
pub fn resource_dir() -> PathBuf {
    let exe_dir = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf));
    let Some(exe_dir) = exe_dir else { return PathBuf::from(".") };
    exe_dir
        .ancestors()
        .find(|d| d.join("models").is_dir())
        .map(Path::to_path_buf)
        .unwrap_or(exe_dir)
}

pub fn model_dir() -> PathBuf {
    resource_dir().join("models")
}

static LOG: OnceLock<Mutex<Option<std::fs::File>>> = OnceLock::new();
static START: OnceLock<Instant> = OnceLock::new();

/// Append a line to %APPDATA%\StereoHeadTracker\log.txt (and stderr).
pub fn log(msg: impl AsRef<str>) {
    let t = START.get_or_init(Instant::now).elapsed().as_secs_f64();
    let line = format!("[{t:9.3}] {}\n", msg.as_ref());
    eprint!("{line}");
    let f = LOG.get_or_init(|| {
        let p = app_data_dir().join("log.txt");
        // keep the log small: start fresh when it passes 1 MB
        let big = std::fs::metadata(&p).map(|m| m.len() > 1 << 20).unwrap_or(false);
        let file = std::fs::OpenOptions::new().create(true).append(!big).write(true).truncate(big).open(p).ok();
        Mutex::new(file)
    });
    if let Ok(mut g) = f.lock() {
        if let Some(file) = g.as_mut() {
            let _ = file.write_all(line.as_bytes());
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceKind {
    Camera,
    /// Saved left_*.png / right_*.png frames, for testing without the camera.
    Replay,
}

/// A preferred camera mode, matched by value (mode indices can change between drivers).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModePref {
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MouseButton {
    Middle,
    X1,
    X2,
}

/// A recenter key or mouse button.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Binding {
    /// Windows virtual-key code.
    Key(u32),
    Mouse(MouseButton),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub source: SourceKind,
    /// Camera friendly name; None = the first camera with a side-by-side stereo mode.
    pub camera_name: Option<String>,
    pub camera_mode: Option<ModePref>,
    /// Swap the halves if the left lens arrives on the right. The tracker sets this itself when
    /// it finds them the wrong way round (lens check at start, or calibration).
    pub swap_lr: bool,
    /// Manual exposure / gain (camera units); None = the camera's automatic mode, or its default
    /// value for a control without one (set at every start: the camera keeps values between programs).
    pub exposure: Option<i32>,
    pub gain: Option<i32>,
    pub replay_dir: String,
    pub replay_fps: f64,

    /// "directml" (GPU) or "cpu".
    pub provider: String,
    pub patch_refine: bool,
    pub pivot_depth_mm: f64,
    pub recenter_frames: usize,
    pub auto_recenter: bool,

    pub filter_rot: OneEuroParams,
    pub filter_pos: OneEuroParams,
    pub filter_enabled: bool,

    /// Send to games directly through the TrackIR / freetrack protocols.
    pub game_output: bool,
    pub game_protocol: GameProtocol,
    /// Check opentrack's TrackIR game list for updates at start (at most once a day).
    pub game_list_check: bool,
    /// Response curves, X, Y, Z, yaw, pitch, roll (applied to game output only).
    pub curves: [AxisCurve; 6],

    /// Optional UDP output (opentrack's "UDP over network" format), without curves.
    pub udp_enabled: bool,
    pub udp_host: String,
    pub udp_port: u16,
    /// X, Y, Z, yaw, pitch, roll
    pub invert: [bool; 6],
    pub recenter_binding: Option<Binding>,

    /// Head movements → key presses and mouse movement, per game.
    pub keymouse: crate::keymouse::KeyMouseSettings,

    /// The small always-on-top head position window.
    pub posview: crate::posview::PosViewSettings,

    pub board: BoardSpec,
    /// The printed board as measured with a ruler: all the squares along the long side, then the
    /// short side (mm). `board.square_mm` is worked out from these. 0 = not measured yet.
    pub board_spans_mm: [f64; 2],
    /// Field of view and baseline assumed until the camera is calibrated.
    pub nominal_hfov_deg: f64,
    pub nominal_baseline_mm: f64,

    /// Ask GitHub for a newer release of this program at start.
    pub update_check: bool,
    /// Release tag the user chose to skip (not offered again by the automatic check).
    pub update_skip: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            source: SourceKind::Camera,
            camera_name: None,
            camera_mode: None,
            swap_lr: false,
            exposure: None,
            gain: None,
            replay_dir: String::new(),
            replay_fps: 60.0,
            provider: "directml".into(),
            patch_refine: true,
            pivot_depth_mm: 95.0,
            recenter_frames: 45,
            auto_recenter: true,
            filter_rot: OneEuroParams { min_cutoff: 0.6, beta: 0.02, d_cutoff: 1.0 },
            filter_pos: OneEuroParams { min_cutoff: 0.6, beta: 0.15, d_cutoff: 1.0 },
            filter_enabled: true,
            game_output: true,
            game_protocol: GameProtocol::Both,
            game_list_check: true,
            curves: AxisCurve::defaults(),
            udp_enabled: false,
            udp_host: "127.0.0.1".into(),
            udp_port: 4242,
            invert: [false; 6],
            recenter_binding: None,
            keymouse: Default::default(),
            posview: Default::default(),
            board: BoardSpec::default(),
            board_spans_mm: [0.0; 2],
            nominal_hfov_deg: 70.0,
            nominal_baseline_mm: 64.0,
            update_check: true,
            update_skip: String::new(),
        }
    }
}

impl Settings {
    pub fn load() -> Settings {
        match std::fs::read_to_string(settings_path()) {
            Ok(s) => serde_json::from_str(&s).unwrap_or_else(|e| {
                log(format!("settings.json unreadable ({e}); using defaults"));
                Settings::default()
            }),
            Err(_) => Settings::default(),
        }
    }

    pub fn save(&self) {
        match serde_json::to_string_pretty(self) {
            Ok(s) => {
                if let Err(e) = std::fs::write(settings_path(), s) {
                    log(format!("saving settings: {e}"));
                }
            }
            Err(e) => log(format!("serialising settings: {e}")),
        }
    }
}

/// Human-readable name of a binding.
pub fn binding_name(b: &Binding) -> String {
    match b {
        Binding::Mouse(MouseButton::Middle) => "Middle mouse button".into(),
        Binding::Mouse(MouseButton::X1) => "Mouse button 4 (back)".into(),
        Binding::Mouse(MouseButton::X2) => "Mouse button 5 (forward)".into(),
        Binding::Key(vk) => vk_name(*vk),
    }
}

fn vk_name(vk: u32) -> String {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => format!("{}", vk as u8 as char),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x60..=0x69 => format!("Numpad {}", vk - 0x60),
        0x6A => "Numpad *".into(),
        0x6B => "Numpad +".into(),
        0x6D => "Numpad -".into(),
        0x6E => "Numpad .".into(),
        0x6F => "Numpad /".into(),
        0x08 => "Backspace".into(),
        0x09 => "Tab".into(),
        0x0D => "Enter".into(),
        0x13 => "Pause".into(),
        0x14 => "Caps Lock".into(),
        0x1B => "Esc".into(),
        0x20 => "Space".into(),
        0x21 => "Page Up".into(),
        0x22 => "Page Down".into(),
        0x23 => "End".into(),
        0x24 => "Home".into(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0x2D => "Insert".into(),
        0x2E => "Delete".into(),
        0x90 => "Num Lock".into(),
        0x91 => "Scroll Lock".into(),
        0xA0 => "Left Shift".into(),
        0xA1 => "Right Shift".into(),
        0xA2 => "Left Ctrl".into(),
        0xA3 => "Right Ctrl".into(),
        0xA4 => "Left Alt".into(),
        0xA5 => "Right Alt".into(),
        0xC0 => "`".into(),
        _ => format!("Key 0x{vk:02X}"),
    }
}
