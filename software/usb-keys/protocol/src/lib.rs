//! The USB key device: a small board (RP2040) that shows up in Windows as an ordinary USB
//! keyboard and mouse. Stereo Head Tracker tells it which keys to hold and how far to move the
//! mouse; it sends those to the PC as a real keyboard and mouse do.
//!
//! This crate is shared by the app and the firmware:
//! - the USB report descriptor (keyboard, mouse and a vendor channel for the app's messages),
//! - the app's message (`encode_state` / `decode_state`),
//! - the device's logic (`Bridge`), kept here so it can be tested on the PC,
//! - Windows virtual-key codes to USB key codes (`vk_to_usage`).
//!
//! Safety: the app sends the full state (all keys held) at least every 100 ms. If the device
//! hears nothing for `TIMEOUT_US` (app closed, crashed or unplugged), it lets go of every key.

#![no_std]

/// pid.codes' vendor ID for open-source hardware.
pub const VID: u16 = 0x1209;
/// pid.codes test product ID. Before devices are handed out, a product ID of our own should be
/// requested from pid.codes (free for open-source hardware) and set here.
pub const PID: u16 = 0x0001;
pub const MANUFACTURER: &str = "DIY Head Tracker";
pub const PRODUCT: &str = "Stereo Head Tracker keys";

pub const REPORT_KEYBOARD: u8 = 1;
pub const REPORT_MOUSE: u8 = 2;
pub const REPORT_VENDOR: u8 = 3;
/// Vendor report size on the wire, report ID included (what Windows' WriteFile expects).
pub const VENDOR_REPORT_LEN: usize = 64;

/// Usage page of the vendor channel (how the app finds it among the device's collections).
pub const VENDOR_USAGE_PAGE: u16 = 0xFF00;

/// Without a message for this long the device lets go of everything.
pub const TIMEOUT_US: u64 = 500_000;

const MAGIC: u8 = 0x53;
const VERSION: u8 = 1;

/// HID report descriptor: three top-level collections in one interface.
#[rustfmt::skip]
pub const REPORT_DESCRIPTOR: &[u8] = &[
    // keyboard: modifier bits, a reserved byte, six key codes
    0x05, 0x01, 0x09, 0x06, 0xA1, 0x01, 0x85, REPORT_KEYBOARD,
    0x05, 0x07, 0x19, 0xE0, 0x29, 0xE7, 0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x08, 0x81, 0x02,
    0x95, 0x01, 0x75, 0x08, 0x81, 0x01,
    // (logical maximum in two bytes: a one-byte 0xE7 would read as negative)
    0x95, 0x06, 0x75, 0x08, 0x15, 0x00, 0x26, 0xE7, 0x00, 0x05, 0x07, 0x19, 0x00, 0x29, 0xE7, 0x81, 0x00,
    0xC0,
    // mouse: three buttons, 16-bit relative X and Y
    0x05, 0x01, 0x09, 0x02, 0xA1, 0x01, 0x85, REPORT_MOUSE, 0x09, 0x01, 0xA1, 0x00,
    0x05, 0x09, 0x19, 0x01, 0x29, 0x03, 0x15, 0x00, 0x25, 0x01, 0x95, 0x03, 0x75, 0x01, 0x81, 0x02,
    0x95, 0x01, 0x75, 0x05, 0x81, 0x01,
    0x05, 0x01, 0x09, 0x30, 0x09, 0x31, 0x16, 0x01, 0x80, 0x26, 0xFF, 0x7F, 0x75, 0x10, 0x95, 0x02, 0x81, 0x06,
    0xC0, 0xC0,
    // vendor channel: 63 bytes each way
    0x06, 0x00, 0xFF, 0x09, 0x01, 0xA1, 0x01, 0x85, REPORT_VENDOR,
    0x15, 0x00, 0x26, 0xFF, 0x00, 0x75, 0x08,
    0x95, 0x3F, 0x09, 0x01, 0x91, 0x02,
    0x95, 0x3F, 0x09, 0x02, 0x81, 0x02,
    0xC0,
];

/// Keys held: modifier bits (Ctrl, Shift, Alt, GUI; left then right) and up to six other keys.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyState {
    pub modifiers: u8,
    /// USB key codes, sorted, zeros at the end.
    pub keys: [u8; 6],
}

impl KeyState {
    /// From USB key codes (0xE0..=0xE7 are the modifiers). Past six other keys, the rest are dropped.
    pub fn from_usages(usages: impl IntoIterator<Item = u8>) -> KeyState {
        let mut s = KeyState::default();
        let mut n = 0;
        for u in usages {
            if (0xE0..=0xE7).contains(&u) {
                s.modifiers |= 1 << (u - 0xE0);
            } else if u != 0 && n < 6 && !s.keys[..n].contains(&u) {
                s.keys[n] = u;
                n += 1;
            }
        }
        s.keys[..n].sort_unstable();
        s
    }

    pub fn is_empty(&self) -> bool {
        self.modifiers == 0 && self.keys == [0; 6]
    }
}

/// The app's message: the keys to hold, and mouse movement to add.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub seq: u8,
    pub keys: KeyState,
    pub dx: i16,
    pub dy: i16,
}

/// The vendor report the app writes (report ID first).
pub fn encode_state(s: &State) -> [u8; VENDOR_REPORT_LEN] {
    let mut b = [0u8; VENDOR_REPORT_LEN];
    b[0] = REPORT_VENDOR;
    b[1] = MAGIC;
    b[2] = VERSION;
    b[3] = s.seq;
    b[4] = s.keys.modifiers;
    b[5..11].copy_from_slice(&s.keys.keys);
    b[11..13].copy_from_slice(&s.dx.to_le_bytes());
    b[13..15].copy_from_slice(&s.dy.to_le_bytes());
    b
}

/// Read a vendor report, with or without its report ID byte.
pub fn decode_state(data: &[u8]) -> Option<State> {
    let d = match data.first() {
        Some(&REPORT_VENDOR) if data.get(1) == Some(&MAGIC) => &data[1..],
        _ => data,
    };
    if d.len() < 14 || d[0] != MAGIC || d[1] != VERSION {
        return None;
    }
    let mut keys = [0u8; 6];
    keys.copy_from_slice(&d[4..10]);
    Some(State {
        seq: d[2],
        keys: KeyState { modifiers: d[3], keys },
        dx: i16::from_le_bytes([d[10], d[11]]),
        dy: i16::from_le_bytes([d[12], d[13]]),
    })
}

/// A report for the PC, report ID first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Report {
    Keyboard([u8; 9]),
    Mouse([u8; 6]),
}

impl Report {
    pub fn bytes(&self) -> &[u8] {
        match self {
            Report::Keyboard(b) => b,
            Report::Mouse(b) => b,
        }
    }
}

/// The device's logic: messages in, keyboard and mouse reports out.
#[derive(Clone, Debug, Default)]
pub struct Bridge {
    want: KeyState,
    /// Keyboard state the PC has (None until the first report).
    sent: Option<KeyState>,
    mouse: (i32, i32),
    last_msg_us: Option<u64>,
}

impl Bridge {
    pub const fn new() -> Bridge {
        Bridge { want: KeyState { modifiers: 0, keys: [0; 6] }, sent: None, mouse: (0, 0), last_msg_us: None }
    }

    /// A vendor report from the app. Returns false if it isn't a valid message.
    pub fn on_message(&mut self, data: &[u8], now_us: u64) -> bool {
        let Some(s) = decode_state(data) else { return false };
        self.want = s.keys;
        // keep the backlog bounded if the PC isn't reading mouse reports
        self.mouse.0 = (self.mouse.0 + s.dx as i32).clamp(-100_000, 100_000);
        self.mouse.1 = (self.mouse.1 + s.dy as i32).clamp(-100_000, 100_000);
        self.last_msg_us = Some(now_us);
        true
    }

    /// Let go of everything if the app has gone quiet.
    pub fn tick(&mut self, now_us: u64) {
        if self.last_msg_us.is_some_and(|t| now_us.saturating_sub(t) > TIMEOUT_US) {
            self.want = KeyState::default();
            self.mouse = (0, 0);
            self.last_msg_us = None;
        }
    }

    /// The app has talked to the device recently.
    pub fn connected(&self) -> bool {
        self.last_msg_us.is_some()
    }

    /// The next report to send, if any. Call `sent` once the USB stack has taken it.
    pub fn next_report(&self) -> Option<Report> {
        if self.sent != Some(self.want) {
            let mut b = [0u8; 9];
            b[0] = REPORT_KEYBOARD;
            b[1] = self.want.modifiers;
            b[3..9].copy_from_slice(&self.want.keys);
            return Some(Report::Keyboard(b));
        }
        if self.mouse != (0, 0) {
            let dx = self.mouse.0.clamp(-32767, 32767) as i16;
            let dy = self.mouse.1.clamp(-32767, 32767) as i16;
            let mut b = [0u8; 6];
            b[0] = REPORT_MOUSE;
            b[2..4].copy_from_slice(&dx.to_le_bytes());
            b[4..6].copy_from_slice(&dy.to_le_bytes());
            return Some(Report::Mouse(b));
        }
        None
    }

    /// `r` (from `next_report`) has been sent.
    pub fn sent(&mut self, r: &Report) {
        match r {
            Report::Keyboard(b) => {
                let mut keys = [0u8; 6];
                keys.copy_from_slice(&b[3..9]);
                self.sent = Some(KeyState { modifiers: b[1], keys });
            }
            Report::Mouse(b) => {
                self.mouse.0 -= i16::from_le_bytes([b[2], b[3]]) as i32;
                self.mouse.1 -= i16::from_le_bytes([b[4], b[5]]) as i32;
            }
        }
    }
}

/// USB key code of a Windows virtual-key code (None for keys a keyboard report can't carry).
pub fn vk_to_usage(vk: u32) -> Option<u8> {
    Some(match vk {
        0x41..=0x5A => 0x04 + (vk - 0x41) as u8, // A..Z
        0x31..=0x39 => 0x1E + (vk - 0x31) as u8, // 1..9
        0x30 => 0x27,
        0x0D => 0x28, // Enter
        0x1B => 0x29, // Esc
        0x08 => 0x2A, // Backspace
        0x09 => 0x2B, // Tab
        0x20 => 0x2C, // Space
        0xBD => 0x2D, // -
        0xBB => 0x2E, // =
        0xDB => 0x2F, // [
        0xDD => 0x30, // ]
        0xDC => 0x31, // backslash
        0xBA => 0x33, // ;
        0xDE => 0x34, // '
        0xC0 => 0x35, // `
        0xBC => 0x36, // ,
        0xBE => 0x37, // .
        0xBF => 0x38, // /
        0x14 => 0x39, // Caps Lock
        0x70..=0x7B => 0x3A + (vk - 0x70) as u8, // F1..F12
        0x7C..=0x87 => 0x68 + (vk - 0x7C) as u8, // F13..F24
        0x2C => 0x46, // Print Screen
        0x91 => 0x47, // Scroll Lock
        0x13 => 0x48, // Pause
        0x2D => 0x49, // Insert
        0x24 => 0x4A, // Home
        0x21 => 0x4B, // Page Up
        0x2E => 0x4C, // Delete
        0x23 => 0x4D, // End
        0x22 => 0x4E, // Page Down
        0x27 => 0x4F, // Right
        0x25 => 0x50, // Left
        0x28 => 0x51, // Down
        0x26 => 0x52, // Up
        0x90 => 0x53, // Num Lock
        0x6F => 0x54, // Numpad /
        0x6A => 0x55, // Numpad *
        0x6D => 0x56, // Numpad -
        0x6B => 0x57, // Numpad +
        0x61..=0x69 => 0x59 + (vk - 0x61) as u8, // Numpad 1..9
        0x60 => 0x62, // Numpad 0
        0x6E => 0x63, // Numpad .
        0x5D => 0x65, // Menu
        0x11 | 0xA2 => 0xE0, // Ctrl / Left Ctrl
        0x10 | 0xA0 => 0xE1, // Shift / Left Shift
        0x12 | 0xA4 => 0xE2, // Alt / Left Alt
        0x5B => 0xE3,        // Left Windows
        0xA3 => 0xE4,        // Right Ctrl
        0xA1 => 0xE5,        // Right Shift
        0xA5 => 0xE6,        // Right Alt
        0x5C => 0xE7,        // Right Windows
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(vks: &[u32]) -> KeyState {
        KeyState::from_usages(vks.iter().filter_map(|&v| vk_to_usage(v)))
    }

    #[test]
    fn messages_round_trip() {
        let s = State { seq: 7, keys: keys(&[0x45, 0xA0, 0x51]), dx: -300, dy: 12 };
        let b = encode_state(&s);
        assert_eq!(b.len(), VENDOR_REPORT_LEN);
        assert_eq!(decode_state(&b), Some(s));
        // the firmware may get the report without its ID byte
        assert_eq!(decode_state(&b[1..]), Some(s));
        assert_eq!(s.keys.modifiers, 0b10); // left shift
        assert_eq!(s.keys.keys, [0x08, 0x14, 0, 0, 0, 0]); // E, Q sorted
        assert_eq!(decode_state(&[REPORT_VENDOR, 0, 1, 2]), None);
        let mut wrong = b;
        wrong[2] = 99;
        assert_eq!(decode_state(&wrong), None);
    }

    #[test]
    fn keyboard_report_only_when_keys_change() {
        let mut br = Bridge::new();
        let msg = |k: &[u32], dx, dy| encode_state(&State { seq: 0, keys: keys(k), dx, dy });
        assert!(br.on_message(&msg(&[0x51], 0, 0), 0));
        let r = br.next_report().unwrap();
        assert_eq!(r, Report::Keyboard([REPORT_KEYBOARD, 0, 0, 0x14, 0, 0, 0, 0, 0]));
        br.sent(&r);
        assert_eq!(br.next_report(), None);
        // the same state again (heartbeat): nothing new
        br.on_message(&msg(&[0x51], 0, 0), 50_000);
        assert_eq!(br.next_report(), None);
        // released
        br.on_message(&msg(&[], 0, 0), 60_000);
        let r = br.next_report().unwrap();
        assert_eq!(r, Report::Keyboard([REPORT_KEYBOARD, 0, 0, 0, 0, 0, 0, 0, 0]));
        br.sent(&r);
        assert!(!br.on_message(&[1, 2, 3], 70_000));
    }

    #[test]
    fn silence_lets_go_of_everything() {
        let mut br = Bridge::new();
        br.on_message(&encode_state(&State { seq: 0, keys: keys(&[0x43, 0x45]), dx: 50, dy: 0 }), 1_000_000);
        let r = br.next_report().unwrap();
        br.sent(&r);
        br.tick(1_000_000 + TIMEOUT_US - 1);
        assert!(br.connected());
        br.tick(1_000_000 + TIMEOUT_US + 1);
        assert!(!br.connected());
        // keys released, and the unsent mouse movement dropped
        let r = br.next_report().unwrap();
        assert_eq!(r, Report::Keyboard([REPORT_KEYBOARD, 0, 0, 0, 0, 0, 0, 0, 0]));
        br.sent(&r);
        assert_eq!(br.next_report(), None);
    }

    #[test]
    fn mouse_movement_adds_up_and_is_split_into_reports() {
        let mut br = Bridge::new();
        br.on_message(&encode_state(&State { seq: 0, keys: KeyState::default(), dx: 30000, dy: -5 }), 0);
        br.on_message(&encode_state(&State { seq: 1, keys: KeyState::default(), dx: 10000, dy: -5 }), 1);
        let (mut x, mut y, mut n) = (0i32, 0i32, 0);
        while let Some(r) = br.next_report() {
            if let Report::Mouse(b) = r {
                x += i16::from_le_bytes([b[2], b[3]]) as i32;
                y += i16::from_le_bytes([b[4], b[5]]) as i32;
                n += 1;
            }
            br.sent(&r);
        }
        assert_eq!((x, y, n), (40000, -10, 2));
    }

    /// Walk the descriptor's items: sizes must line up, collections must close, and every
    /// signed logical minimum / maximum must read as meant.
    #[test]
    fn report_descriptor_is_well_formed() {
        let d = REPORT_DESCRIPTOR;
        let (mut i, mut depth, mut tops, mut report_ids) = (0, 0i32, 0, [0u8; 3]);
        let mut n_ids = 0;
        let (mut lmin, mut lmax) = (0i32, 0i32);
        while i < d.len() {
            let prefix = d[i];
            let size = [0, 1, 2, 4][(prefix & 3) as usize];
            assert!(i + size < d.len(), "item at {i} runs past the end");
            let data = &d[i + 1..i + 1 + size];
            let signed = match size {
                0 => 0,
                1 => data[0] as i8 as i32,
                2 => i16::from_le_bytes([data[0], data[1]]) as i32,
                _ => i32::from_le_bytes([data[0], data[1], data[2], data[3]]),
            };
            match prefix & 0xFC {
                0xA0 => {
                    if depth == 0 {
                        tops += 1;
                    }
                    depth += 1;
                }
                0xC0 => depth -= 1,
                0x84 => {
                    report_ids[n_ids] = data[0];
                    n_ids += 1;
                }
                0x14 => lmin = signed,
                0x24 => lmax = signed,
                0x80 | 0x90 => assert!(lmin <= lmax, "logical min {lmin} > max {lmax} at {i}"),
                _ => {}
            }
            assert!(depth >= 0);
            i += 1 + size;
        }
        assert_eq!(i, d.len());
        assert_eq!(depth, 0);
        assert_eq!(tops, 3);
        assert_eq!(report_ids, [REPORT_KEYBOARD, REPORT_MOUSE, REPORT_VENDOR]);
    }

    #[test]
    fn key_codes() {
        assert_eq!(vk_to_usage(0x41), Some(0x04)); // A
        assert_eq!(vk_to_usage(0x5A), Some(0x1D)); // Z
        assert_eq!(vk_to_usage(0x30), Some(0x27)); // 0
        assert_eq!(vk_to_usage(0x7B), Some(0x45)); // F12
        assert_eq!(vk_to_usage(0x60), Some(0x62)); // Numpad 0
        assert_eq!(vk_to_usage(0x69), Some(0x61)); // Numpad 9
        assert_eq!(vk_to_usage(0x02), None); // right mouse button
        // seven keys: the seventh is dropped, modifiers always fit
        let s = keys(&[0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0xA2]);
        assert_eq!(s.keys, [0x04, 0x05, 0x06, 0x07, 0x08, 0x09]);
        assert_eq!(s.modifiers, 1);
    }
}
