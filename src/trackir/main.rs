//! Stand-in TrackIR.exe. Some games only turn on TrackIR head tracking when a process with
//! this name is running (opentrack ships the same trick). Started by Stereo Head Tracker
//! with its process ID; exits when that process exits, so it never lingers.
#![windows_subsystem = "windows"]

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE};

fn main() {
    let Some(pid) = std::env::args().nth(1).and_then(|a| a.parse::<u32>().ok()) else { return };
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(h, INFINITE);
            let _ = CloseHandle(h);
        }
    }
}
