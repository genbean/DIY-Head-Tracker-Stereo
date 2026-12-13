//! Runs key and mouse output each frame: finds the program in front, picks its profile, checks
//! for anti-cheat, and sends (or doesn't) the profile's keys and mouse movement.

use super::anticheat::{self, Finding};
use super::device::{Device, DeviceStatus};
use super::{exe_file_name, profile_for, win, Engine, Event, GameProfile, KeyMouseSettings, SendVia};
use crate::settings::log;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum State {
    /// The master switch is off.
    #[default]
    Off,
    /// Paused with the on/off key.
    Paused,
    /// No game from the profiles is in front.
    NoGame,
    /// The game in front has anti-cheat and the profile doesn't allow sending anyway.
    Blocked,
    /// Set to send only through the USB key device, and it isn't plugged in.
    NoDevice,
    /// The game is in front but the head isn't tracked: nothing held.
    NotTracking,
    /// Sending to the game in front.
    Active,
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub state: State,
    /// What is happening, in words.
    pub text: String,
    /// File name of the program in front.
    pub foreground: String,
    /// Profile of the game in front.
    pub profile: Option<usize>,
    /// Profile whose rules `rule_active` describes (the game's, or the one being edited).
    pub shown: Option<usize>,
    pub rule_active: Vec<bool>,
    /// Keys being held down in the game right now.
    pub keys_down: Vec<u32>,
    /// Anti-cheat found for the game in front.
    pub anticheat: Vec<Finding>,
    /// Programs recently in front (newest first), to add as games.
    pub recent: Vec<String>,
    /// Windows refused the input.
    pub error: Option<String>,
    /// The game runs as administrator and this program doesn't: Windows drops the input.
    pub needs_admin: bool,
    /// How input reaches the game now (None: no way, or not sending).
    pub via: Option<Via>,
    pub device: DeviceStatus,
}

/// The path key presses take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Via {
    /// Windows' SendInput (marked as coming from a program).
    Windows,
    /// The USB key device (a real keyboard and mouse to Windows and the game).
    Device,
}

/// Windows' own programs that are never games.
const NOT_GAMES: &[&str] = &[
    "explorer.exe",
    "searchhost.exe",
    "shellexperiencehost.exe",
    "startmenuexperiencehost.exe",
    "applicationframehost.exe",
    "textinputhost.exe",
    "lockapp.exe",
    "taskmgr.exe",
];

pub struct Runner {
    /// The engine whose keys reach the game.
    engine: Engine,
    /// A second engine that only drives the display (nothing is sent from it).
    preview: Engine,
    sending: Option<GameProfile>,
    previewing: Option<GameProfile>,
    fg: Option<PathBuf>,
    fg_elevated: bool,
    self_elevated: bool,
    fg_next: Instant,
    folders: HashMap<PathBuf, Vec<Finding>>,
    procs: (String, Vec<Finding>),
    procs_next: Instant,
    recent: Vec<String>,
    paused: bool,
    toggle_seen: u64,
    t0: Instant,
    last: (State, Option<usize>),
    own_exe: String,
    error: Option<String>,
    /// The USB key device (started the first time it is wanted).
    device: Option<Device>,
    /// Path the keys held now went out by.
    via: Option<Via>,
}

impl Default for Runner {
    fn default() -> Self {
        Runner::new()
    }
}

impl Runner {
    pub fn new() -> Runner {
        let own_exe = std::env::current_exe().map(|p| exe_file_name(&p.to_string_lossy())).unwrap_or_default();
        Runner {
            engine: Engine::new(),
            preview: Engine::new(),
            sending: None,
            previewing: None,
            fg: None,
            fg_elevated: false,
            self_elevated: win::self_elevated(),
            fg_next: Instant::now(),
            folders: HashMap::new(),
            procs: (String::new(), Vec::new()),
            procs_next: Instant::now(),
            recent: Vec::new(),
            paused: false,
            toggle_seen: crate::hotkey::toggle_presses(),
            t0: Instant::now(),
            last: (State::Off, None),
            own_exe,
            error: None,
            device: None,
            via: None,
        }
    }

    /// Send events by one path. The device takes the whole state (keys held now) rather than
    /// the presses and releases, so it is told every step.
    fn deliver(&mut self, via: Option<Via>, events: &[Event]) {
        match via {
            Some(Via::Windows) if !events.is_empty() => match win::send(events) {
                Ok(()) => self.error = None,
                Err(e) => {
                    if self.error.as_ref() != Some(&e) {
                        log(format!("key/mouse output: {e}"));
                    }
                    self.error = Some(e);
                }
            },
            Some(Via::Device) => {
                let (dx, dy) = events.iter().fold((0, 0), |(x, y), e| match e {
                    Event::Mouse { dx, dy } => (x + dx, y + dy),
                    _ => (x, y),
                });
                if let Some(d) = &self.device {
                    d.set(&self.engine.keys_down(), dx, dy);
                }
                self.error = None;
            }
            _ => {}
        }
    }

    /// One step. `pose` is the filtered head pose this frame, or None when the head isn't tracked.
    pub fn update(&mut self, s: &KeyMouseSettings, pose: Option<&[f64; 6]>) -> Status {
        let now = Instant::now();
        let t = self.t0.elapsed().as_secs_f64();
        let presses = crate::hotkey::toggle_presses();
        if presses != self.toggle_seen {
            self.toggle_seen = presses;
            self.paused = !self.paused;
            log(format!("key/mouse output {}", if self.paused { "paused" } else { "resumed" }));
        }
        if now >= self.fg_next {
            self.fg_next = now + Duration::from_millis(250);
            let fg = win::foreground();
            self.fg_elevated = fg.as_ref().is_some_and(|f| f.elevated);
            self.fg = fg.map(|f| f.exe);
            if let Some(f) = &self.fg {
                let name = exe_file_name(&f.to_string_lossy());
                if name != self.own_exe && !NOT_GAMES.contains(&name.as_str()) {
                    self.recent.retain(|r| *r != name);
                    self.recent.insert(0, name);
                    self.recent.truncate(8);
                }
            }
        }
        let fg_name = self.fg.as_ref().map(|f| exe_file_name(&f.to_string_lossy())).unwrap_or_default();
        let idx = self.fg.as_ref().and_then(|f| profile_for(&s.profiles, &f.to_string_lossy()));

        // anti-cheat for the game in front: its folders once, the process list every few seconds
        let mut found: Vec<Finding> = Vec::new();
        if let (Some(_), Some(exe)) = (idx, &self.fg) {
            let folder = self.folders.entry(exe.clone()).or_insert_with(|| anticheat::scan_game_folders(exe)).clone();
            if self.procs.0 != fg_name || now >= self.procs_next {
                self.procs_next = now + Duration::from_secs(3);
                self.procs = (fg_name.clone(), anticheat::from_processes(&win::process_names(), &fg_name));
            }
            for f in folder.into_iter().chain(self.procs.1.iter().cloned()) {
                if !found.iter().any(|g| g.name == f.name) {
                    found.push(f);
                }
            }
        }

        // the USB key device: looked for unless the user chose Windows only, also while sending
        // is off, so the Game keys tab can say whether it is there (with nothing to send, it is
        // only told "no keys held")
        let want_device = s.send_via != SendVia::Windows;
        if want_device && self.device.is_none() {
            self.device = Some(Device::start());
        }
        if let Some(d) = &self.device {
            d.want(want_device);
        }
        let device = self.device.as_ref().map(Device::status).unwrap_or_default();
        let via = match s.send_via {
            SendVia::Windows => Some(Via::Windows),
            SendVia::UsbDevice => device.connected.then_some(Via::Device),
            // (wait for the first search, so a key isn't sent through Windows just before the device is found)
            SendVia::Auto if !device.searched => None,
            SendVia::Auto => Some(if device.connected { Via::Device } else { Via::Windows }),
        };

        let state = match idx {
            _ if !s.enabled => State::Off,
            _ if self.paused => State::Paused,
            None => State::NoGame,
            Some(i) if !found.is_empty() && !s.profiles[i].allow_with_anticheat => State::Blocked,
            Some(_) if via.is_none() => State::NoDevice,
            Some(_) if pose.is_none() => State::NotTracking,
            Some(_) => State::Active,
        };

        // device plugged in or out, or the setting changed: let go by the old path first
        if via != self.via {
            let up = self.engine.release_all();
            self.deliver(self.via, &up);
            self.sending = None;
            self.via = via;
        }

        // the engine that sends: only for the game in front, and only while allowed
        let mut events = Vec::new();
        match idx.filter(|_| matches!(state, State::Active | State::NotTracking)) {
            Some(i) => {
                let p = &s.profiles[i];
                if self.sending.as_ref() != Some(p) {
                    // new game or edited profile: let go of everything first
                    events.extend(self.engine.release_all());
                    self.sending = Some(p.clone());
                }
                let look = p.mouse.while_key.is_some_and(win::key_held);
                events.extend(self.engine.update(p, pose, t, look));
            }
            None => {
                events.extend(self.engine.release_all());
                self.sending = None;
            }
        }
        self.deliver(via, &events);

        // what the display shows: the sending engine when active, otherwise a dry run of the
        // game's profile or the one being edited
        let shown = idx.or_else(|| (!s.profiles.is_empty()).then(|| s.selected.min(s.profiles.len() - 1)));
        let rule_active = match (state, shown) {
            (State::Active, _) => self.engine.rule_active(),
            (_, Some(i)) => {
                let p = &s.profiles[i];
                if self.previewing.as_ref() != Some(p) {
                    self.preview = Engine::new();
                    self.previewing = Some(p.clone());
                }
                self.preview.update(p, pose, t, false);
                self.preview.rule_active()
            }
            _ => Vec::new(),
        };

        let game = |i: usize| if s.profiles[i].name.is_empty() { fg_name.clone() } else { s.profiles[i].name.clone() };
        let text = match (state, idx) {
            (State::Off, _) => "Off: nothing is sent. Turn on \"Send keys and mouse to games\" to use it.".to_string(),
            (State::Paused, _) => "Paused with the on/off key: nothing is sent. Press the key again to resume.".to_string(),
            (State::NoGame, _) if s.profiles.is_empty() => "No games yet: add one below.".to_string(),
            (State::NoGame, _) => format!(
                "Waiting for one of your games to be in front. Nothing is sent to other programs{}.",
                if fg_name.is_empty() { String::new() } else { format!(" (in front now: {fg_name})") }
            ),
            (State::Blocked, Some(i)) => format!(
                "Not sending to {}: {} found ({}). Its rules may forbid input from other programs or devices. \
                 If you are sure they allow it, tick \"Send even if anti-cheat is found\" for this game.",
                game(i),
                found.iter().map(|f| f.name).collect::<Vec<_>>().join(", "),
                found.iter().map(|f| f.evidence.as_str()).collect::<Vec<_>>().join("; ")
            ),
            (State::NoDevice, Some(i)) if !device.searched => format!("{} is in front: looking for the USB key device...", game(i)),
            (State::NoDevice, Some(i)) => format!(
                "{} is in front, but the USB key device isn't plugged in, so nothing is sent. \
                 Plug it in, or choose another way under \"Send through\".",
                game(i)
            ),
            (State::NotTracking, Some(i)) => format!("{} is in front, but your head isn't being tracked: no keys are held.", game(i)),
            (State::Active, Some(i)) => format!(
                "Sending to {} ({fg_name}) through {}.",
                game(i),
                if via == Some(Via::Device) { "the USB key device" } else { "Windows" }
            ),
            _ => String::new(),
        };
        if (state, idx) != self.last {
            log(format!("key/mouse output: {text}"));
            self.last = (state, idx);
        }
        Status {
            state,
            text,
            foreground: fg_name,
            profile: idx,
            shown,
            rule_active,
            keys_down: self.engine.keys_down(),
            anticheat: found,
            recent: self.recent.clone(),
            error: self.error.clone(),
            needs_admin: idx.is_some() && via == Some(Via::Windows) && self.fg_elevated && !self.self_elevated,
            via,
            device,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymouse::{KeyMode, KeyRule};

    /// With the key device plugged in and someone at the desktop: the program in front is made the
    /// "game", a head tilt past 10° holds F24 (a key nothing uses), and Automatic must pick the device.
    /// Run by hand: `cargo test --release --lib -- --ignored live_runner_through_device --nocapture`.
    #[test]
    #[ignore]
    fn live_runner_through_device() {
        let fg = win::foreground().expect("no window in front (is the screen locked?)");
        let exe = fg.exe.to_string_lossy().into_owned();
        let mut p = GameProfile::fps_preset("test");
        p.exes = vec![exe.clone()];
        p.allow_with_anticheat = false;
        p.rules = vec![KeyRule { axis: 5, above: true, threshold: 10.0, margin: 3.0, key: 0x87, mode: KeyMode::Hold, ..KeyRule::default() }];
        let s = KeyMouseSettings { enabled: true, send_via: SendVia::Auto, profiles: vec![p], ..KeyMouseSettings::default() };
        let mut r = Runner::new();
        let pose = |roll: f64| [0.0, 0.0, 0.0, 0.0, 0.0, roll];
        let step = |r: &mut Runner, roll: f64, ms: u64| {
            let mut st = r.update(&s, Some(&pose(roll)));
            let t = Instant::now();
            while t.elapsed() < Duration::from_millis(ms) {
                std::thread::sleep(Duration::from_millis(8));
                st = r.update(&s, Some(&pose(roll)));
            }
            st
        };
        let st = step(&mut r, 0.0, 2000);
        eprintln!("in front: {exe}\n  {:?} via {:?}: {}", st.state, st.via, st.text);
        assert_eq!(st.via, Some(Via::Device), "Automatic didn't pick the key device");
        assert_eq!(st.state, State::Active);
        let st = step(&mut r, 15.0, 300);
        eprintln!("  tilted 15°: keys held {:?}", st.keys_down);
        assert_eq!(st.keys_down, vec![0x87]);
        let st = step(&mut r, 5.0, 300);
        eprintln!("  back to 5°: keys held {:?}", st.keys_down);
        assert!(st.keys_down.is_empty());
    }
}

impl Drop for Runner {
    /// Never leave a key held down when the tracker stops (the device lets go by itself too,
    /// once it hears nothing for half a second).
    fn drop(&mut self) {
        let up = self.engine.release_all();
        self.deliver(self.via, &up);
    }
}
