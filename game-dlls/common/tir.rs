//! TrackIR data checksum and per-game encryption, ported from opentrack's npclient.c.
//! Shared by NPClient64.dll and the app's game-client test.
#![allow(dead_code)]

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TirData {
    pub status: i16,
    pub frame: i16,
    pub cksum: u32,
    pub roll: f32,
    pub pitch: f32,
    pub yaw: f32,
    pub tx: f32,
    pub ty: f32,
    pub tz: f32,
    pub padding: [f32; 9],
}

const _: () = assert!(core::mem::size_of::<TirData>() == 68);

/// Checksum TIR5 games verify, over the data with the checksum field zeroed.
/// C `int` arithmetic: wrapping, arithmetic right shifts.
pub fn cksum(buf: &[u8]) -> u32 {
    let size = buf.len();
    if size == 0 {
        return 0;
    }
    let rd16 = |i: usize| i16::from_le_bytes([buf[i], buf[i + 1]]) as i32;
    let mut rounds = size >> 2;
    let rem = size % 4;
    let mut c = size as i32;
    let mut i = 0;
    let mut a2: i32 = 0;
    while rounds != 0 {
        let a0 = rd16(i);
        a2 = rd16(i + 2);
        i += 4;
        c = c.wrapping_add(a0);
        a2 ^= c.wrapping_shl(5);
        a2 = a2.wrapping_shl(11);
        c ^= a2;
        c = c.wrapping_add(c >> 11);
        rounds -= 1;
    }
    match rem {
        3 => {
            let a0 = rd16(i);
            a2 = buf[i + 2] as i8 as i32;
            c = c.wrapping_add(a0);
            a2 = a2.wrapping_shl(2) ^ c;
            c ^= a2.wrapping_shl(16);
            a2 = c >> 11;
        }
        2 => {
            a2 = rd16(i);
            c = c.wrapping_add(a2);
            c ^= c.wrapping_shl(11);
            a2 = c >> 17;
        }
        1 => {
            a2 = buf[i] as i8 as i32;
            c = c.wrapping_add(a2);
            c ^= c.wrapping_shl(10);
            a2 = c >> 1;
        }
        _ => {}
    }
    if rem != 0 {
        c = c.wrapping_add(a2);
    }
    c ^= c.wrapping_shl(3);
    c = c.wrapping_add(c >> 5);
    c ^= c.wrapping_shl(4);
    c = c.wrapping_add(c >> 17);
    c ^= c.wrapping_shl(25);
    c = c.wrapping_add(c >> 6);
    c as u32
}

/// The per-game "enhanced" encryption: walks the buffer from the end.
pub fn enhance(buf: &mut [u8], table: &[u8; 8]) {
    let mut size = buf.len();
    if size == 0 {
        return;
    }
    let mut ptr = 0;
    let mut var: u8 = 0x88;
    loop {
        size -= 1;
        let tmp = buf[size];
        buf[size] = tmp ^ table[ptr] ^ var;
        var = var.wrapping_add(size as u8).wrapping_add(tmp);
        ptr += 1;
        if ptr >= table.len() {
            ptr -= table.len();
        }
        if size == 0 {
            break;
        }
    }
}


/// Inverse of `enhance` (what a game does with the data).
pub fn dehance(buf: &mut [u8], table: &[u8; 8]) {
    let mut size = buf.len();
    if size == 0 {
        return;
    }
    let (mut ptr, mut var) = (0, 0x88u8);
    loop {
        size -= 1;
        let o = buf[size] ^ table[ptr] ^ var;
        buf[size] = o;
        var = var.wrapping_add(size as u8).wrapping_add(o);
        ptr = (ptr + 1) % table.len();
        if size == 0 {
            break;
        }
    }
}
