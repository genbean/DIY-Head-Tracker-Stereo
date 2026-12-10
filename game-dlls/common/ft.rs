//! Shared by both game DLLs: the FT_SharedMem layout (opentrack's fttypes.h) and the few
//! kernel32 calls needed to open it. No dependencies, so the DLLs stay tiny.
#![allow(dead_code)] // each DLL uses a different subset

use core::ffi::c_void;

pub const FT_HEAP: &[u8] = b"FT_SharedMem\0";
pub const FT_MUTEX: &[u8] = b"FT_Mutext\0";

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FtData {
    pub data_id: u32,
    pub cam_width: i32,
    pub cam_height: i32,
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub raw_yaw: f32,
    pub raw_pitch: f32,
    pub raw_roll: f32,
    pub raw_x: f32,
    pub raw_y: f32,
    pub raw_z: f32,
    pub points: [f32; 8],
}

#[repr(C)]
pub struct FtHeap {
    pub data: FtData,
    pub game_id: i32,
    pub table: [u8; 8],
    pub game_id2: i32,
}

const _: () = assert!(core::mem::size_of::<FtData>() == 92);
const _: () = assert!(core::mem::size_of::<FtHeap>() == 108);

pub type Handle = isize;
pub const PAGE_READWRITE: u32 = 0x04;
pub const FILE_MAP_WRITE: u32 = 0x02;
pub const INVALID_HANDLE_VALUE: Handle = -1;

#[link(name = "kernel32")]
extern "system" {
    pub fn CreateMutexA(attrs: *const c_void, initial_owner: i32, name: *const u8) -> Handle;
    pub fn CloseHandle(h: Handle) -> i32;
    pub fn CreateFileMappingA(file: Handle, attrs: *const c_void, protect: u32, size_hi: u32, size_lo: u32, name: *const u8) -> Handle;
    pub fn MapViewOfFile(h: Handle, access: u32, off_hi: u32, off_lo: u32, bytes: usize) -> *mut c_void;
    pub fn WaitForSingleObject(h: Handle, ms: u32) -> u32;
    pub fn ReleaseMutex(h: Handle) -> i32;
}

/// Open (or create) the shared block. Returns null on failure.
pub unsafe fn map_heap() -> *mut FtHeap {
    let size = core::mem::size_of::<FtHeap>();
    let h = CreateFileMappingA(INVALID_HANDLE_VALUE, core::ptr::null(), PAGE_READWRITE, 0, size as u32, FT_HEAP.as_ptr());
    if h == 0 {
        return core::ptr::null_mut();
    }
    MapViewOfFile(h, FILE_MAP_WRITE, 0, 0, size) as *mut FtHeap
}
