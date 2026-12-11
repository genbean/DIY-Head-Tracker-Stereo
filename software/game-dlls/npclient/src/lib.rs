//! NPClient64.dll: the TrackIR client interface that games load, reading the pose from the
//! FT_SharedMem block written by Stereo Head Tracker.
//!
//! Port of opentrack's contrib/npclient/npclient.c (ISC licence), which opentrack describes as
//! a clean-room implementation of the TrackIR client interface. The behaviour matches it
//! exactly, so games that work with opentrack work with this: the same scaling, checksum,
//! per-game encryption and signature reply.
#![allow(non_snake_case)]

#[path = "../../common/ft.rs"]
mod ft;
#[path = "../../common/tir.rs"]
mod tir;

use core::ffi::c_void;
use ft::*;
use tir::*;
use std::sync::Mutex;

const NP_AXIS_MAX: f64 = 16383.0;
const STATUS_OK: i32 = 0;
const STATUS_DISABLED: i32 = 1;


#[repr(C)]
pub struct TirSignature {
    dll_signature: [u8; 200],
    app_signature: [u8; 200],
}

struct State {
    heap: usize,
    encryption_checked: bool,
    encryption: bool,
    table: [u8; 8],
    frame: i32,
    pose: [f64; 6], // r, p, y, tx, ty, tz in TrackIR units; kept if the block goes away
}

static STATE: Mutex<State> =
    Mutex::new(State { heap: 0, encryption_checked: false, encryption: false, table: [0; 8], frame: 0, pose: [0.0; 6] });

fn heap(st: &mut State) -> *mut FtHeap {
    if st.heap == 0 {
        unsafe {
            let m = CreateMutexA(core::ptr::null(), 0, FT_MUTEX.as_ptr());
            if m != 0 {
                CloseHandle(m);
            }
            st.heap = map_heap() as usize;
        }
    }
    st.heap as *mut FtHeap
}

fn clamp(x: f64) -> f32 {
    x.clamp(-NP_AXIS_MAX, NP_AXIS_MAX) as f32
}

#[no_mangle]
pub unsafe extern "system" fn NP_GetData(data: *mut TirData) -> i32 {
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let h = heap(&mut st);
    if h.is_null() || data.is_null() {
        return 0;
    }
    let d = core::ptr::read_volatile(&raw const (*h).data);
    let pi = core::f64::consts::PI;
    st.pose = [
        d.roll as f64 * NP_AXIS_MAX / pi,
        d.pitch as f64 * NP_AXIS_MAX / pi,
        d.yaw as f64 * NP_AXIS_MAX / pi,
        d.x as f64 * NP_AXIS_MAX / 500.0,
        d.y as f64 * NP_AXIS_MAX / 500.0,
        d.z as f64 * NP_AXIS_MAX / 500.0,
    ];
    let game_id = core::ptr::read_volatile(&raw const (*h).game_id);
    let game_id2 = core::ptr::read_volatile(&raw const (*h).game_id2);
    if game_id == game_id2 && !st.encryption_checked {
        st.encryption_checked = true;
        st.table = core::ptr::read_volatile(&raw const (*h).table);
        st.encryption = st.table.iter().any(|&b| b != 0);
    }
    st.frame = st.frame.wrapping_add(1);
    let running = st.pose.iter().any(|&v| v != 0.0);
    let mut out = TirData {
        status: if running { STATUS_OK } else { STATUS_DISABLED } as i16,
        frame: st.frame as i16,
        cksum: 0,
        roll: clamp(st.pose[0]),
        pitch: clamp(st.pose[1]),
        yaw: clamp(st.pose[2]),
        tx: clamp(st.pose[3]),
        ty: clamp(st.pose[4]),
        tz: clamp(st.pose[5]),
        padding: [0.0; 9],
    };
    let bytes = core::slice::from_raw_parts_mut((&raw mut out) as *mut u8, core::mem::size_of::<TirData>());
    let c = cksum(bytes);
    out.cksum = c;
    let bytes = core::slice::from_raw_parts_mut((&raw mut out) as *mut u8, core::mem::size_of::<TirData>());
    if st.encryption {
        let table = st.table;
        enhance(bytes, &table);
    }
    core::ptr::copy_nonoverlapping(bytes.as_ptr(), data as *mut u8, bytes.len());
    if running {
        STATUS_OK
    } else {
        STATUS_DISABLED
    }
}

#[no_mangle]
pub unsafe extern "system" fn NP_RegisterProgramProfileID(id: u16) -> i32 {
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let h = heap(&mut st);
    if !h.is_null() {
        core::ptr::write_volatile(&raw mut (*h).game_id, id as i32);
    }
    0
}

#[no_mangle]
pub unsafe extern "system" fn NP_QueryVersion(version: *mut u16) -> i32 {
    if !version.is_null() {
        *version = 0x0500;
    }
    0
}

// The signature a TrackIR client hands to games, stored XOR-split as in npclient.c.
const PART1_1: [u8; 107] = [
    0x1d, 0x79, 0xce, 0x35, 0x1d, 0x95, 0x79, 0xdf, 0x4c, 0x8d, 0x55, 0xeb, 0x20, 0x17, 0x9f, 0x26, 0x3e, 0xf0, 0x88, 0x8e, 0x7a,
    0x08, 0x11, 0x52, 0xfc, 0xd8, 0x3f, 0xb9, 0xd2, 0x5c, 0x61, 0x03, 0x56, 0xfd, 0xbc, 0xb4, 0x0a, 0xf1, 0x13, 0x5d, 0x90, 0x0a,
    0x0e, 0xee, 0x09, 0x19, 0x45, 0x5a, 0xeb, 0xe3, 0xf0, 0x58, 0x5f, 0xac, 0x23, 0x84, 0x1f, 0xc5, 0xe3, 0xa6, 0x18, 0x5d, 0xb8,
    0x47, 0xdc, 0xe6, 0xf2, 0x0b, 0x03, 0x55, 0x61, 0xab, 0xe3, 0x57, 0xe3, 0x67, 0xcc, 0x16, 0x38, 0x3c, 0x11, 0x25, 0x88, 0x8a,
    0x24, 0x7f, 0xf7, 0xeb, 0xf2, 0x5d, 0x82, 0x89, 0x05, 0x53, 0x32, 0x6b, 0x28, 0x54, 0x13, 0xf6, 0xe7, 0x21, 0x1a, 0xc6, 0xe3,
    0xe1, 0xff,
];
const PART1_2: [u8; 107] = [
    0x6d, 0x0b, 0xab, 0x56, 0x74, 0xe6, 0x1c, 0xff, 0x24, 0xe8, 0x34, 0x8f, 0x00, 0x63, 0xed, 0x47, 0x5d, 0x9b, 0xe1, 0xe0, 0x1d,
    0x02, 0x31, 0x22, 0x89, 0xac, 0x1f, 0xc0, 0xbd, 0x29, 0x13, 0x23, 0x3e, 0x98, 0xdd, 0xd0, 0x2a, 0x98, 0x7d, 0x29, 0xff, 0x2a,
    0x7a, 0x86, 0x6c, 0x39, 0x22, 0x3b, 0x86, 0x86, 0xfa, 0x78, 0x31, 0xc3, 0x54, 0xa4, 0x78, 0xaa, 0xc3, 0xca, 0x77, 0x32, 0xd3,
    0x67, 0xbd, 0x94, 0x9d, 0x7e, 0x6d, 0x31, 0x6b, 0xa1, 0xc3, 0x14, 0x8c, 0x17, 0xb5, 0x64, 0x51, 0x5b, 0x79, 0x51, 0xa8, 0xcf,
    0x5d, 0x1a, 0xb4, 0x84, 0x9c, 0x29, 0xf0, 0xe6, 0x69, 0x73, 0x66, 0x0e, 0x4b, 0x3c, 0x7d, 0x99, 0x8b, 0x4e, 0x7d, 0xaf, 0x86,
    0x92, 0xff,
];
const PART2_1: [u8; 99] = [
    0x8b, 0x84, 0xfc, 0x8c, 0x71, 0xb5, 0xd9, 0xaa, 0xda, 0x32, 0xc7, 0xe9, 0x0c, 0x20, 0x40, 0xd4, 0x4b, 0x02, 0x89, 0xca, 0xde,
    0x61, 0x9d, 0xfb, 0xb3, 0x8c, 0x97, 0x8a, 0x13, 0x6a, 0x0f, 0xf8, 0xf8, 0x0d, 0x65, 0x1b, 0xe3, 0x05, 0x1e, 0xb6, 0xf6, 0xd9,
    0x13, 0xad, 0xeb, 0x38, 0xdd, 0x86, 0xfc, 0x59, 0x2e, 0xf6, 0x2e, 0xf4, 0xb0, 0xb0, 0xfd, 0xb0, 0x70, 0x23, 0xfb, 0xc9, 0x1a,
    0x50, 0x89, 0x92, 0xf0, 0x01, 0x09, 0xa1, 0xfd, 0x5b, 0x19, 0x29, 0x73, 0x59, 0x2b, 0x81, 0x83, 0x9e, 0x11, 0xf3, 0xa2, 0x1f,
    0xc8, 0x24, 0x53, 0x60, 0x0a, 0x42, 0x78, 0x7a, 0x39, 0xea, 0xc1, 0x59, 0xad, 0xc5, 0x00,
];
const PART2_2: [u8; 99] = [
    0xe3, 0xe5, 0x8e, 0xe8, 0x06, 0xd4, 0xab, 0xcf, 0xfa, 0x51, 0xa6, 0x84, 0x69, 0x52, 0x21, 0xde, 0x6b, 0x71, 0xe6, 0xac, 0xaa,
    0x16, 0xfc, 0x89, 0xd6, 0xac, 0xe7, 0xf8, 0x7c, 0x09, 0x6a, 0x8b, 0x8b, 0x64, 0x0b, 0x7c, 0xc3, 0x61, 0x7f, 0xc2, 0x97, 0xd3,
    0x33, 0xd9, 0x99, 0x59, 0xbe, 0xed, 0xdc, 0x2c, 0x5d, 0x93, 0x5c, 0xd4, 0xdd, 0xdf, 0x8b, 0xd5, 0x1d, 0x46, 0x95, 0xbd, 0x10,
    0x5a, 0xa9, 0xd1, 0x9f, 0x71, 0x70, 0xd3, 0x94, 0x3c, 0x71, 0x5d, 0x53, 0x1c, 0x52, 0xe4, 0xc0, 0xf1, 0x7f, 0x87, 0xd0, 0x70,
    0xa4, 0x04, 0x07, 0x05, 0x69, 0x2a, 0x16, 0x15, 0x55, 0x85, 0xa6, 0x30, 0xc8, 0xb6, 0x00,
];

pub fn signature() -> TirSignature {
    let mut s = TirSignature { dll_signature: [0; 200], app_signature: [0; 200] };
    for i in 0..PART1_1.len() {
        s.dll_signature[i] = PART1_2[i] ^ PART1_1[i];
    }
    for i in 0..PART2_1.len() {
        s.app_signature[i] = PART2_1[i] ^ PART2_2[i];
    }
    s
}

#[no_mangle]
pub unsafe extern "system" fn NP_GetSignature(sig: *mut TirSignature) -> i32 {
    if !sig.is_null() {
        *sig = signature();
    }
    0
}

// Everything else games may call: accepted and ignored, as in npclient.c.
#[no_mangle]
pub extern "system" fn NP_GetParameter(_a: i32, _b: i32) -> i32 {
    0
}
#[no_mangle]
pub extern "system" fn NP_SetParameter(_a: i32, _b: i32) -> i32 {
    0
}
#[no_mangle]
pub extern "system" fn NP_ReCenter() -> i32 {
    0
}
#[no_mangle]
pub extern "system" fn NP_RegisterWindowHandle(_hwnd: *mut c_void) -> i32 {
    0
}
#[no_mangle]
pub extern "system" fn NP_UnregisterWindowHandle() -> i32 {
    0
}
#[no_mangle]
pub extern "system" fn NP_RequestData(_req: u16) -> i32 {
    0
}
#[no_mangle]
pub extern "system" fn NP_StartCursor() -> i32 {
    0
}
#[no_mangle]
pub extern "system" fn NP_StopCursor() -> i32 {
    0
}
#[no_mangle]
pub extern "system" fn NP_StartDataTransmission() -> i32 {
    0
}
#[no_mangle]
pub extern "system" fn NP_StopDataTransmission() -> i32 {
    0
}
#[no_mangle]
pub extern "system" fn NPPriv_ClientNotify() -> i32 {
    0
}
#[no_mangle]
pub extern "system" fn NPPriv_GetLastError() -> i32 {
    0
}
#[no_mangle]
pub extern "system" fn NPPriv_SetData() -> i32 {
    0
}
#[no_mangle]
pub extern "system" fn NPPriv_SetLastError() -> i32 {
    0
}
#[no_mangle]
pub extern "system" fn NPPriv_SetParameter() -> i32 {
    0
}
#[no_mangle]
pub extern "system" fn NPPriv_SetSignature() -> i32 {
    0
}
#[no_mangle]
pub extern "system" fn NPPriv_SetVersion() -> i32 {
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(b: &[u8]) -> String {
        String::from_utf8_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())]).into_owned()
    }

    #[test]
    fn signature_decodes_to_text() {
        // A typo in the byte tables would show up as garbage characters here.
        let s = signature();
        let (dll, app) = (text(&s.dll_signature), text(&s.app_signature));
        println!("dll: {dll:?}\napp: {app:?}");
        assert!(dll.chars().all(|c| c.is_ascii_graphic() || c == ' ' || c == '\n'), "{dll:?}");
        assert!(app.chars().all(|c| c.is_ascii_graphic() || c == ' ' || c == '\n'), "{app:?}");
        assert!(dll.len() > 90 && app.len() > 90);
    }

    #[test]
    fn enhance_round_trips() {
        let table = [0x9B, 0xFC, 0x88, 0xF6, 0x8F, 0x86, 0x56, 0x05];
        let orig: Vec<u8> = (0..68u8).map(|i| i.wrapping_mul(37)).collect();
        let mut b = orig.clone();
        enhance(&mut b, &table);
        assert_ne!(b, orig);
        dehance(&mut b, &table);
        assert_eq!(b, orig);
    }
}
