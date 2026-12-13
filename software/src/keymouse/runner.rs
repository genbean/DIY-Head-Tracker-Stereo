//! Runs key and mouse output each frame: finds the program in front, picks its profile, checks
//! for anti-cheat, and sends (or doesn't) the profile's keys and mouse movement.

use super::anticheat::{self, Finding};
use super::{exe_file_name, profile_for, win, Engine, GameProfile, KeyMouseSettings};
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

        let state = match idx {
            _ if !s.enabled => State::Off,
            _ if self.paused => State::Paused,
            None => State::NoGame,
            Some(i) if !found.is_empty() && !s.profiles[i].allow_with_anticheat => State::Blocked,
            Some(_) if pose.is_none() => State::NotTracking,
            Some(_) => State::Active,
        };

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
        if !events.is_empty() {
            match win::send(&events) {
                Ok(()) => self.error = None,
                Err(e) => {
                    if self.error.as_ref() != Some(&e) {
                        log(format!("key/mouse output: {e}"));
                    }
                    self.error = Some(e);
                }
            }
        }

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
                "Not sending to {}: {} found ({}). Anti-cheat may treat key presses from another program as cheating.",
                game(i),
                found.iter().map(|f| f.name).collect::<Vec<_>>().join(", "),
                found.iter().map(|f| f.evidence.as_str()).collect::<Vec<_>>().join("; ")
            ),
            (State::NotTracking, Some(i)) => format!("{} is in front, but your head isn't being tracked: no keys are held.", game(i)),
            (State::Active, Some(i)) => format!("Sending to {} ({fg_name}).", game(i)),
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
            needs_admin: idx.is_some() && self.fg_elevated && !self.self_elevated,
        }
    }
}

impl Drop for Runner {
    /// Never leave a key held down when the tracker stops.
    fn drop(&mut self) {
        let _ = win::send(&self.engine.release_all());
    }
}
