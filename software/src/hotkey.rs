//! Global keys / mouse buttons through low-level Windows hooks: recenter, and pausing the
//! key and mouse output. The hooks only watch: every event is passed on, so the game still gets
//! the input. Input this program sends itself (key and mouse output) is ignored.

use crate::settings::{log, Binding, MouseButton};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLMHF_INJECTED, MSG,
    MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP, WM_MBUTTONDOWN, WM_SYSKEYDOWN, WM_SYSKEYUP,
    WM_XBUTTONDOWN,
};

struct Hooks {
    binding: Mutex<Option<Binding>>,
    toggle: Mutex<Option<Binding>>,
    toggles: AtomicU64,
    learning: AtomicBool,
    learned: Mutex<Option<Binding>>,
    presses: AtomicU64,
    down: Mutex<HashSet<u32>>,
    repaint: Mutex<Option<Box<dyn Fn() + Send>>>,
}

fn hooks() -> &'static Hooks {
    static H: OnceLock<Hooks> = OnceLock::new();
    H.get_or_init(|| Hooks {
        binding: Mutex::new(None),
        toggle: Mutex::new(None),
        toggles: AtomicU64::new(0),
        learning: AtomicBool::new(false),
        learned: Mutex::new(None),
        presses: AtomicU64::new(0),
        down: Mutex::new(HashSet::new()),
        repaint: Mutex::new(None),
    })
}

fn fire(b: Binding) {
    let h = hooks();
    if h.learning.load(Ordering::SeqCst) {
        *h.learned.lock().unwrap() = Some(b);
        h.learning.store(false, Ordering::SeqCst);
    } else {
        let recenter = *h.binding.lock().unwrap() == Some(b);
        let toggle = *h.toggle.lock().unwrap() == Some(b);
        if recenter {
            h.presses.fetch_add(1, Ordering::SeqCst);
        }
        if toggle {
            h.toggles.fetch_add(1, Ordering::SeqCst);
        }
        if !recenter && !toggle {
            return;
        }
    }
    if let Some(f) = h.repaint.lock().unwrap().as_ref() {
        f();
    }
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
    if code >= 0 && kb.flags.0 & LLKHF_INJECTED.0 == 0 {
        let msg = wparam.0 as u32;
        let vk = kb.vkCode;
        if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
            // ignore auto-repeat: only the first key-down of a press counts
            let first = hooks().down.lock().unwrap().insert(vk);
            if first {
                fire(Binding::Key(vk));
            }
        } else if msg == WM_KEYUP || msg == WM_SYSKEYUP {
            hooks().down.lock().unwrap().remove(&vk);
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let injected = code >= 0 && (*(lparam.0 as *const MSLLHOOKSTRUCT)).flags & LLMHF_INJECTED != 0;
    if code >= 0 && !injected {
        let msg = wparam.0 as u32;
        if msg == WM_MBUTTONDOWN {
            fire(Binding::Mouse(MouseButton::Middle));
        } else if msg == WM_XBUTTONDOWN {
            let ms = &*(lparam.0 as *const MSLLHOOKSTRUCT);
            match (ms.mouseData >> 16) & 0xFFFF {
                1 => fire(Binding::Mouse(MouseButton::X1)),
                2 => fire(Binding::Mouse(MouseButton::X2)),
                _ => {}
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

/// Install the hooks on their own thread (once per process).
pub fn start(repaint: impl Fn() + Send + 'static) {
    static STARTED: AtomicBool = AtomicBool::new(false);
    *hooks().repaint.lock().unwrap() = Some(Box::new(repaint));
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = std::thread::Builder::new().name("hotkeys".into()).spawn(|| unsafe {
        let module = GetModuleHandleW(None).ok();
        let hinst = module.map(|m| m.into());
        let kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), hinst, 0);
        let ms = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), hinst, 0);
        if kb.is_err() || ms.is_err() {
            log(format!("installing input hooks failed: kb {:?} mouse {:?}", kb.err(), ms.err()));
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}

pub fn set_binding(b: Option<Binding>) {
    *hooks().binding.lock().unwrap() = b;
}

/// The key or button that pauses and resumes key and mouse output.
pub fn set_toggle_binding(b: Option<Binding>) {
    *hooks().toggle.lock().unwrap() = b;
}

/// Number of pause / resume presses so far; compare with the last value seen.
pub fn toggle_presses() -> u64 {
    hooks().toggles.load(Ordering::SeqCst)
}

/// Capture the next key or extra mouse button pressed anywhere.
pub fn begin_learning() {
    *hooks().learned.lock().unwrap() = None;
    hooks().learning.store(true, Ordering::SeqCst);
}

pub fn cancel_learning() {
    hooks().learning.store(false, Ordering::SeqCst);
}

pub fn is_learning() -> bool {
    hooks().learning.load(Ordering::SeqCst)
}

pub fn take_learned() -> Option<Binding> {
    hooks().learned.lock().unwrap().take()
}

/// Number of recenter presses so far; compare with the last value seen.
pub fn presses() -> u64 {
    hooks().presses.load(Ordering::SeqCst)
}
