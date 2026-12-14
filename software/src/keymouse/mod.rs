//! Keyboard and mouse output, for games with no head-tracking support: head movements past a
//! threshold hold or tap a key (lean, crouch...), and head turns can move the mouse (free look).
//!
//! Each game has its own profile, picked automatically when that game's window is in front.
//! Nothing is sent to any other window, and nothing at all when anti-cheat is found for the game
//! (unless the user allows it for that game).
//!
//! The rule engine here is pure (pose in, key and mouse events out) so it can be tested; the
//! Windows side (SendInput, which window is in front, process list) is in `win`.

pub mod anticheat;
pub mod device;
pub mod flash;
pub mod runner;
pub mod win;

use crate::settings::Binding;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Pose axes in the order the tracker gives them: X, Y, Z (cm), yaw, pitch, roll (degrees).
/// X + = right, Y + = up, Z + = back (away from the camera); yaw + = turn right,
/// pitch + = look up, roll + = tilt toward the right shoulder.
pub const AXIS_NAMES: [&str; 6] = ["Move sideways (X)", "Move up / down (Y)", "Move forward / back (Z)", "Turn (yaw)", "Look up / down (pitch)", "Tilt (roll)"];
pub const AXIS_UNITS: [&str; 6] = ["cm", "cm", "cm", "°", "°", "°"];

/// What the two directions of each axis mean, for rule labels: (below the threshold, above it).
pub const AXIS_DIRECTIONS: [(&str, &str); 6] = [
    ("left", "right"),
    ("down", "up"),
    ("forward", "back"),
    ("left", "right"),
    ("down", "up"),
    ("left", "right"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyMode {
    /// Key held down while the head is past the threshold (lean, hold-to-crouch).
    Hold,
    /// One press when the head goes past the threshold and another when it comes back
    /// (games where the key toggles, e.g. toggle-crouch).
    Tap,
}

/// One "head movement → key" rule.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyRule {
    pub enabled: bool,
    /// What it does in the game, for the user's own reference ("Lean left").
    pub label: String,
    /// Index into the pose: 0..3 X, Y, Z; 3..6 yaw, pitch, roll.
    pub axis: usize,
    /// True: fires when the value goes above the point; false: below it.
    pub above: bool,
    /// How far from the centre the head must go, in the rule's direction ([`KeyRule::point`]).
    /// Its sign is ignored: the direction gives it, so "left, 15 cm" can't fire at the centre
    /// (saved as −15 or +15 alike).
    pub threshold: f64,
    /// The key is released only once the value is this far back toward the centre, so it doesn't
    /// flicker while the head hovers at the threshold.
    pub margin: f64,
    /// Windows virtual-key code.
    pub key: u32,
    pub mode: KeyMode,
}

impl KeyRule {
    /// The value the head must go past: the distance, on the rule's side of the centre.
    pub fn point(&self) -> f64 {
        if self.above {
            self.threshold.abs()
        } else {
            -self.threshold.abs()
        }
    }
}

impl Default for KeyRule {
    fn default() -> Self {
        KeyRule { enabled: true, label: String::new(), axis: 5, above: true, threshold: 15.0, margin: 4.0, key: 0x45, mode: KeyMode::Hold }
    }
}

/// Head turns → relative mouse movement (free look).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MouseLook {
    pub enabled: bool,
    /// Mouse counts per degree of head turn, sideways and up / down.
    pub yaw_gain: f64,
    pub pitch_gain: f64,
    /// Head movement inside this many degrees of the centre is ignored.
    pub deadzone_deg: f64,
    pub invert_x: bool,
    pub invert_y: bool,
    /// Move the mouse only while this key is held by the user (e.g. a game's free-look key).
    pub while_key: Option<u32>,
}

impl Default for MouseLook {
    fn default() -> Self {
        MouseLook { enabled: false, yaw_gain: 20.0, pitch_gain: 20.0, deadzone_deg: 2.0, invert_x: false, invert_y: false, while_key: None }
    }
}

/// Settings for one game.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameProfile {
    pub name: String,
    /// Program file names that select this profile when their window is in front ("game.exe").
    pub exes: Vec<String>,
    pub enabled: bool,
    pub rules: Vec<KeyRule>,
    pub mouse: MouseLook,
    /// Send even though anti-cheat was found for this game. Off by default: the user turns it on
    /// only after checking that the game allows input from other programs.
    pub allow_with_anticheat: bool,
}

impl Default for GameProfile {
    fn default() -> Self {
        GameProfile::fps_preset("New game")
    }
}

impl GameProfile {
    /// Lean with head tilt (Q / E held) and crouch by lowering the head (C held). Mouse look off.
    pub fn fps_preset(name: &str) -> GameProfile {
        let rule = |label: &str, axis, above, threshold, key| KeyRule {
            label: label.into(),
            axis,
            above,
            threshold,
            margin: if axis < 3 { 1.5 } else { 4.0 },
            key,
            ..KeyRule::default()
        };
        GameProfile {
            name: name.into(),
            exes: Vec::new(),
            enabled: true,
            rules: vec![
                rule("Lean left", 5, false, -15.0, 0x51),
                rule("Lean right", 5, true, 15.0, 0x45),
                rule("Crouch", 1, false, -6.0, 0x43),
            ],
            mouse: MouseLook::default(),
            allow_with_anticheat: false,
        }
    }

    /// Does this profile belong to the program at `exe` (a path or a file name)?
    pub fn matches(&self, exe: &str) -> bool {
        let file = exe_file_name(exe);
        self.enabled && !file.is_empty() && self.exes.iter().any(|e| exe_file_name(e) == file)
    }
}

/// Lower-case file name of a program path ("C:\Games\X\Game.exe" → "game.exe").
pub fn exe_file_name(exe: &str) -> String {
    exe.trim().rsplit(['\\', '/']).next().unwrap_or("").to_lowercase()
}

/// The profile for the program in front, if any.
pub fn profile_for(profiles: &[GameProfile], exe: &str) -> Option<usize> {
    profiles.iter().position(|p| p.matches(exe))
}

/// How key presses and mouse movement reach the game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SendVia {
    /// The USB key device when it is plugged in, otherwise Windows.
    #[default]
    Auto,
    /// Only the USB key device: nothing is sent while it is unplugged.
    UsbDevice,
    /// Windows' SendInput: no hardware needed, but games and anti-cheat can tell the input came
    /// from a program.
    Windows,
}

/// Everything about keyboard and mouse output, saved with the settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyMouseSettings {
    /// Master switch; off until the user turns it on.
    pub enabled: bool,
    pub send_via: SendVia,
    /// Key or mouse button that pauses and resumes the output.
    pub toggle_binding: Option<Binding>,
    pub profiles: Vec<GameProfile>,
    /// Profile shown in the editor (and previewed when no game is in front).
    pub selected: usize,
}

impl Default for KeyMouseSettings {
    fn default() -> Self {
        KeyMouseSettings { enabled: false, send_via: SendVia::Auto, toggle_binding: None, profiles: Vec::new(), selected: 0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Key { vk: u32, down: bool },
    Mouse { dx: i32, dy: i32 },
}

/// How long a tap holds the key, and the gap after it: long enough for games that read the
/// keyboard once a frame to see both the press and the release.
pub const TAP_SECONDS: f64 = 0.05;

#[derive(Clone, Debug, Default)]
struct RuleState {
    active: bool,
    /// Taps still to send (each edge of a Tap rule adds one).
    pending: u32,
    /// Current tap: key down until the first time, then up until the second.
    tap: Option<(f64, f64)>,
}

/// Turns poses into key and mouse events for one profile.
#[derive(Clone, Debug, Default)]
pub struct Engine {
    rules: Vec<RuleState>,
    down: BTreeSet<u32>,
    look_prev: Option<[f64; 2]>,
    look_rem: [f64; 2],
}

fn deadzone(v: f64, dz: f64) -> f64 {
    if v.abs() <= dz {
        0.0
    } else {
        v - dz * v.signum()
    }
}

impl Engine {
    pub fn new() -> Engine {
        Engine::default()
    }

    /// Which rules are past their threshold now (for the display).
    pub fn rule_active(&self) -> Vec<bool> {
        self.rules.iter().map(|r| r.active).collect()
    }

    /// Keys this engine is holding down.
    pub fn keys_down(&self) -> Vec<u32> {
        self.down.iter().copied().collect()
    }

    /// One step. `pose` is None when the head isn't tracked: everything is released.
    /// `now` is in seconds (any fixed origin); `look_key` says whether the user is holding the
    /// mouse-look key, if the profile has one.
    pub fn update(&mut self, p: &GameProfile, pose: Option<&[f64; 6]>, now: f64, look_key: bool) -> Vec<Event> {
        let Some(pose) = pose else { return self.release_all() };
        self.rules.resize_with(p.rules.len(), RuleState::default);
        let mut want = BTreeSet::new();
        for (r, st) in p.rules.iter().zip(self.rules.iter_mut()) {
            let v = pose[r.axis.min(5)];
            let was = st.active;
            let point = r.point();
            let past = |t: f64| if r.above { v > t } else { v < t };
            let back = if r.above { point - r.margin.abs() } else { point + r.margin.abs() };
            st.active = r.enabled && if was { past(back) } else { past(point) };
            match r.mode {
                KeyMode::Hold => {
                    st.pending = 0;
                    st.tap = None;
                    if st.active {
                        want.insert(r.key);
                    }
                }
                KeyMode::Tap => {
                    if st.active != was {
                        st.pending += 1;
                    }
                    if st.tap.is_some_and(|(_, up_until)| now >= up_until) {
                        st.tap = None;
                    }
                    if st.tap.is_none() && st.pending > 0 {
                        st.pending -= 1;
                        st.tap = Some((now + TAP_SECONDS, now + 2.0 * TAP_SECONDS));
                    }
                    if st.tap.is_some_and(|(down_until, _)| now < down_until) {
                        want.insert(r.key);
                    }
                }
            }
        }
        let mut ev: Vec<Event> = self.down.difference(&want).map(|&vk| Event::Key { vk, down: false }).collect();
        ev.extend(want.difference(&self.down).map(|&vk| Event::Key { vk, down: true }));
        self.down = want;

        let m = &p.mouse;
        if m.enabled && (m.while_key.is_none() || look_key) {
            let target = [m.yaw_gain * deadzone(pose[3], m.deadzone_deg), m.pitch_gain * deadzone(pose[4], m.deadzone_deg)];
            if let Some(prev) = self.look_prev {
                // yaw + = turn right = mouse right; pitch + = look up = mouse up (screen y down)
                let sx = if m.invert_x { -1.0 } else { 1.0 };
                let sy = if m.invert_y { 1.0 } else { -1.0 };
                let fx = sx * (target[0] - prev[0]) + self.look_rem[0];
                let fy = sy * (target[1] - prev[1]) + self.look_rem[1];
                let (dx, dy) = (fx.trunc(), fy.trunc());
                self.look_rem = [fx - dx, fy - dy];
                if dx != 0.0 || dy != 0.0 {
                    ev.push(Event::Mouse { dx: dx as i32, dy: dy as i32 });
                }
            }
            // first step after engaging: this head position becomes the starting point
            self.look_prev = Some(target);
        } else {
            self.look_prev = None;
            self.look_rem = [0.0; 2];
        }
        ev
    }

    /// Release every key held and forget all state.
    pub fn release_all(&mut self) -> Vec<Event> {
        let ev = self.down.iter().map(|&vk| Event::Key { vk, down: false }).collect();
        *self = Engine::default();
        ev
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pose_roll(roll: f64) -> [f64; 6] {
        [0.0, 0.0, 0.0, 0.0, 0.0, roll]
    }

    fn keys(ev: &[Event]) -> Vec<(u32, bool)> {
        ev.iter()
            .filter_map(|e| match e {
                Event::Key { vk, down } => Some((*vk, *down)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn hold_rule_presses_past_threshold_and_releases_with_hysteresis() {
        let p = GameProfile::fps_preset("t");
        let mut e = Engine::new();
        assert!(e.update(&p, Some(&pose_roll(10.0)), 0.0, false).is_empty());
        // past 15° right: E down
        assert_eq!(keys(&e.update(&p, Some(&pose_roll(16.0)), 0.01, false)), vec![(0x45, true)]);
        // back to 12°: still inside the 4° margin, so still held
        assert!(e.update(&p, Some(&pose_roll(12.0)), 0.02, false).is_empty());
        assert_eq!(e.keys_down(), vec![0x45]);
        // below 11°: released
        assert_eq!(keys(&e.update(&p, Some(&pose_roll(10.5)), 0.03, false)), vec![(0x45, false)]);
        // the other way: Q
        assert_eq!(keys(&e.update(&p, Some(&pose_roll(-20.0)), 0.04, false)), vec![(0x51, true)]);
        // crouch at the same time (Y below -6 cm)
        let both = [0.0, -7.0, 0.0, 0.0, 0.0, -20.0];
        assert_eq!(keys(&e.update(&p, Some(&both), 0.05, false)), vec![(0x43, true)]);
        assert_eq!(e.rule_active(), vec![true, false, true]);
    }

    #[test]
    fn a_rule_fires_only_on_its_own_side_whatever_the_sign_of_its_distance() {
        // lean on X as a user set it up: "left, +15 cm" and "right, −15 cm" fired both ways at
        // the centre (0 is below +15 and above −15)
        let mut p = GameProfile::fps_preset("t");
        for (r, (above, t)) in p.rules.iter_mut().zip([(false, 15.0), (true, -15.0)]) {
            r.axis = 0;
            r.above = above;
            r.threshold = t;
        }
        let mut e = Engine::new();
        let x = |x: f64| [x, 0.0, 0.0, 0.0, 0.0, 0.0];
        e.update(&p, Some(&x(0.1)), 0.0, false);
        assert_eq!(e.rule_active(), vec![false, false, false], "centre: neither");
        e.update(&p, Some(&x(21.5)), 0.1, false);
        assert_eq!(e.rule_active(), vec![false, true, false], "right");
        e.update(&p, Some(&x(0.0)), 0.2, false);
        e.update(&p, Some(&x(-31.2)), 0.3, false);
        assert_eq!(e.rule_active(), vec![true, false, false], "left");
    }

    #[test]
    fn losing_the_head_releases_everything() {
        let p = GameProfile::fps_preset("t");
        let mut e = Engine::new();
        e.update(&p, Some(&[0.0, -8.0, 0.0, 0.0, 0.0, 20.0]), 0.0, false);
        let mut up = keys(&e.update(&p, None, 0.1, false));
        up.sort();
        assert_eq!(up, vec![(0x43, false), (0x45, false)]);
        assert!(e.keys_down().is_empty());
        // and nothing is pressed again until the head is back past a threshold
        assert!(e.update(&p, Some(&pose_roll(0.0)), 0.2, false).is_empty());
    }

    #[test]
    fn two_rules_on_one_key_hold_it_while_either_is_active() {
        let mut p = GameProfile::fps_preset("t");
        p.rules = vec![
            KeyRule { axis: 5, above: true, threshold: 15.0, key: 0x45, ..KeyRule::default() },
            KeyRule { axis: 0, above: true, threshold: 5.0, margin: 1.0, key: 0x45, ..KeyRule::default() },
        ];
        let mut e = Engine::new();
        assert_eq!(keys(&e.update(&p, Some(&[6.0, 0.0, 0.0, 0.0, 0.0, 20.0]), 0.0, false)), vec![(0x45, true)]);
        // one rule ends, the other still holds the key: no event
        assert!(e.update(&p, Some(&[6.0, 0.0, 0.0, 0.0, 0.0, 0.0]), 0.01, false).is_empty());
        assert_eq!(keys(&e.update(&p, Some(&[0.0; 6]), 0.02, false)), vec![(0x45, false)]);
    }

    #[test]
    fn tap_rule_taps_on_the_way_in_and_out_even_when_quick() {
        let mut p = GameProfile::fps_preset("t");
        p.rules = vec![KeyRule { axis: 1, above: false, threshold: -6.0, margin: 1.5, key: 0x43, mode: KeyMode::Tap, ..KeyRule::default() }];
        let mut e = Engine::new();
        let y = |v: f64| [0.0, v, 0.0, 0.0, 0.0, 0.0];
        let mut log = Vec::new();
        // duck, and come straight back up 20 ms later: two separate taps must still be sent,
        // or a toggle-crouch game would be left crouching
        let steps = [(0.000, -8.0), (0.010, -8.0), (0.020, 0.0)];
        let mut t = 0.0;
        for (at, v) in steps {
            t = at;
            log.extend(keys(&e.update(&p, Some(&y(v)), t, false)));
        }
        while t < 0.4 {
            t += 0.008;
            log.extend(keys(&e.update(&p, Some(&y(0.0)), t, false)));
        }
        assert_eq!(log, vec![(0x43, true), (0x43, false), (0x43, true), (0x43, false)]);
    }

    #[test]
    fn mouse_look_follows_head_turns_past_the_deadzone() {
        let mut p = GameProfile::fps_preset("t");
        p.rules.clear();
        p.mouse = MouseLook { enabled: true, yaw_gain: 10.0, pitch_gain: 10.0, deadzone_deg: 2.0, ..MouseLook::default() };
        let mut e = Engine::new();
        let look = |yaw: f64, pitch: f64| [0.0, 0.0, 0.0, yaw, pitch, 0.0];
        // first step only sets the starting point
        assert!(e.update(&p, Some(&look(0.0, 0.0)), 0.0, false).is_empty());
        // inside the deadzone: nothing
        assert!(e.update(&p, Some(&look(1.5, 0.0)), 0.01, false).is_empty());
        // 5° right = 3° past the deadzone = 30 counts right
        assert_eq!(e.update(&p, Some(&look(5.0, 0.0)), 0.02, false), vec![Event::Mouse { dx: 30, dy: 0 }]);
        // looking up moves the mouse up (negative y); fractions carry over
        let mut dy = 0;
        for k in 1..=4 {
            for ev in e.update(&p, Some(&look(5.0, 2.0 + 0.125 * k as f64)), 0.02 + 0.01 * k as f64, false) {
                if let Event::Mouse { dy: d, .. } = ev {
                    dy += d;
                }
            }
        }
        assert_eq!(dy, -5);
        // turning back to the centre returns the mouse by the same amount
        let back = e.update(&p, Some(&look(0.0, 2.5)), 0.1, false);
        assert_eq!(back, vec![Event::Mouse { dx: -30, dy: 0 }]);
    }

    #[test]
    fn mouse_look_with_a_key_starts_from_where_the_head_is() {
        let mut p = GameProfile::fps_preset("t");
        p.rules.clear();
        p.mouse = MouseLook { enabled: true, yaw_gain: 10.0, pitch_gain: 10.0, deadzone_deg: 0.0, while_key: Some(0xA4), ..MouseLook::default() };
        let mut e = Engine::new();
        let yaw = |v: f64| [0.0, 0.0, 0.0, v, 0.0, 0.0];
        // turning without the key: nothing
        assert!(e.update(&p, Some(&yaw(10.0)), 0.0, false).is_empty());
        // key pressed at 10°: that is the start, no jump
        assert!(e.update(&p, Some(&yaw(10.0)), 0.01, true).is_empty());
        assert_eq!(e.update(&p, Some(&yaw(12.0)), 0.02, true), vec![Event::Mouse { dx: 20, dy: 0 }]);
        // released: stops
        assert!(e.update(&p, Some(&yaw(20.0)), 0.03, false).is_empty());
    }

    #[test]
    fn profiles_match_program_file_names() {
        let mut p = GameProfile::fps_preset("Game");
        p.exes = vec!["Game-Win64-Shipping.exe".into()];
        assert!(p.matches(r"C:\Games\Game\Binaries\Win64\game-win64-shipping.EXE"));
        assert!(!p.matches(r"C:\Windows\explorer.exe"));
        let off = GameProfile { enabled: false, ..p.clone() };
        assert!(!off.matches("game-win64-shipping.exe"));
        assert_eq!(profile_for(&[off, p], "GAME-WIN64-SHIPPING.EXE"), Some(1));
        assert_eq!(exe_file_name(" D:/x/y/Thing.exe "), "thing.exe");
    }
}
