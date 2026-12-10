//! freetrackclient64.dll: the freetrack 2.0 client interface that games load, reading the
//! pose from the FT_SharedMem block written by Stereo Head Tracker.
//!
//! Port of opentrack's freetrackclient/freetrackclient.c (translated there from the original
//! FreeTrack Delphi sources by Wim Vriend and Ron Hendriks).
#![allow(non_snake_case)]

#[path = "../../common/ft.rs"]
mod ft;

use core::ffi::c_char;
use ft::*;
use std::sync::Mutex;

struct State {
    heap: usize,
    mutex: Handle,
}

static STATE: Mutex<State> = Mutex::new(State { heap: 0, mutex: 0 });

fn open(st: &mut State) -> *mut FtHeap {
    if st.heap == 0 {
        unsafe {
            st.heap = map_heap() as usize;
            if st.heap != 0 {
                st.mutex = CreateMutexA(core::ptr::null(), 0, FT_MUTEX.as_ptr());
            }
        }
    }
    st.heap as *mut FtHeap
}

#[no_mangle]
pub unsafe extern "system" fn FTGetData(data: *mut FtData) -> i32 {
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let h = open(&mut st);
    if h.is_null() {
        return 0;
    }
    if !data.is_null() && st.mutex != 0 && WaitForSingleObject(st.mutex, 16) == 0 {
        *data = core::ptr::read_volatile(&raw const (*h).data);
        if core::ptr::read_volatile(&raw const (*h).data.data_id) > (1 << 29) {
            core::ptr::write_volatile(&raw mut (*h).data.data_id, 0);
        }
        ReleaseMutex(st.mutex);
    }
    1
}

#[no_mangle]
pub extern "system" fn FTReportName(_name: i32) {}

#[no_mangle]
pub extern "system" fn FTReportID(_id: i32) {}

#[no_mangle]
pub extern "system" fn FTGetDllVersion() -> *const c_char {
    c"1.0.0.0".as_ptr()
}

#[no_mangle]
pub extern "system" fn FTProvider() -> *const c_char {
    c"FreeTrack".as_ptr()
}
