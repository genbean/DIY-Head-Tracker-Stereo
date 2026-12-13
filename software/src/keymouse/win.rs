//! The Windows side of key and mouse output: sending input, finding the program in front and
//! the running processes.

use super::Event;
use std::path::PathBuf;
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MAPVK_VK_TO_VSC_EX, MOUSEEVENTF_MOVE, MOUSEINPUT, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

fn key_input(vk: u32, down: bool) -> INPUT {
    // scan codes, not virtual keys: games reading the keyboard through DirectInput or raw input
    // only see the scan code
    let sc = unsafe { MapVirtualKeyW(vk, MAPVK_VK_TO_VSC_EX) };
    let mut flags = KEYEVENTF_SCANCODE;
    if sc & 0xFF00 == 0xE000 {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if !down {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: (sc & 0xFF) as u16, dwFlags: KEYBD_EVENT_FLAGS(flags.0), time: 0, dwExtraInfo: 0 },
        },
    }
}

fn mouse_input(dx: i32, dy: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy, mouseData: 0, dwFlags: MOUSEEVENTF_MOVE, time: 0, dwExtraInfo: 0 } },
    }
}

/// Send key and mouse events to the window in front, as if typed. Fails when Windows refuses
/// (e.g. the game runs as administrator and this program doesn't).
pub fn send(events: &[Event]) -> Result<(), String> {
    if events.is_empty() {
        return Ok(());
    }
    let inputs: Vec<INPUT> = events
        .iter()
        .map(|e| match *e {
            Event::Key { vk, down } => key_input(vk, down),
            Event::Mouse { dx, dy } => mouse_input(dx, dy),
        })
        .collect();
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err(format!("Windows accepted {sent} of {} input events: {}", inputs.len(), windows::core::Error::from_thread()))
    }
}

/// Is the user holding this key (virtual-key code) right now?
pub fn key_held(vk: u32) -> bool {
    unsafe { GetAsyncKeyState(vk as i32) as u16 & 0x8000 != 0 }
}

/// Does this process run as administrator (elevated)?
unsafe fn elevated(process: HANDLE) -> bool {
    let mut token = HANDLE::default();
    if OpenProcessToken(process, TOKEN_QUERY, &mut token).is_err() {
        return false;
    }
    let mut e = TOKEN_ELEVATION::default();
    let mut len = 0u32;
    let ok = GetTokenInformation(token, TokenElevation, Some(&mut e as *mut _ as *mut _), std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut len).is_ok();
    let _ = CloseHandle(token);
    ok && e.TokenIsElevated != 0
}

/// Does this program run as administrator?
pub fn self_elevated() -> bool {
    unsafe { elevated(GetCurrentProcess()) }
}

/// The program whose window is in front.
pub struct Foreground {
    pub exe: PathBuf,
    /// It runs as administrator. Windows then drops input sent by programs that don't, without
    /// saying so.
    pub elevated: bool,
}

pub fn foreground() -> Option<Foreground> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let elevated = elevated(h);
        let _ = CloseHandle(h);
        r.ok()?;
        Some(Foreground { exe: PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])), elevated })
    }
}

#[cfg(test)]
mod tests {
    /// Prints what the live system reports (run by hand: `cargo test --release --lib -- --ignored live_system`).
    #[test]
    #[ignore]
    fn live_system() {
        let hwnd = unsafe { super::GetForegroundWindow() };
        let mut pid = 0u32;
        unsafe { super::GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        eprintln!("foreground window {:?}, process {pid}", hwnd.0);
        let f = super::foreground();
        eprintln!("foreground: {:?} elevated {:?}", f.as_ref().map(|f| &f.exe), f.as_ref().map(|f| f.elevated));
        eprintln!("this program elevated: {}", super::self_elevated());
        let p = super::process_names();
        eprintln!("{} processes, e.g. {:?}", p.len(), &p[..p.len().min(5)]);
        assert!(p.len() > 10);
    }
}

/// Lower-case file names of all running processes.
pub fn process_names() -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            out.push(String::from_utf16_lossy(&e.szExeFile[..n]).to_lowercase());
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}
