//! Global keys / mouse buttons through low-level Windows hooks: recenter, and pausing the
//! key and mouse output. The hooks only watch: every event is passed on, so the game still gets
//! the input. Input this program sends itself (key and mouse output) is ignored.
//!
//! Windows removes a low-level hook, silently and for good, if it once takes too long to answer
//! (a busy PC, a blocked thread). So the hook thread runs at the highest priority, the hooks do
//! nothing that can wait on another thread, and a watchdog puts them back if Windows has seen
//! input that they didn't.

use crate::settings::{log, Binding, MouseButton};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, PostThreadMessageW, SetTimer, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, HHOOK, WM_APP,
    KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLMHF_INJECTED, MSG, MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP,
    WM_MBUTTONDOWN, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER, WM_XBUTTONDOWN,
};

/// How often the watchdog checks the hooks (ms), and how far behind Windows' last input they
/// may be before they count as lost (ms).
const WATCH_MS: u32 = 500;
const LOST_AFTER_MS: u32 = 1000;

/// A key-down this long after the last one for the same key is a new press, not auto-repeat
/// (Windows repeats a held key after at most 1 s, then at least 2.5 times a second).
const REPEAT_GAP_MS: u32 = 1100;

struct Hooks {
    binding: Mutex<Option<Binding>>,
    toggle: Mutex<Option<Binding>>,
    toggles: AtomicU64,
    learning: AtomicBool,
    learned: Mutex<Option<Binding>>,
    presses: AtomicU64,
    /// Keys down now, with the GetTickCount of their last key-down (first or auto-repeat).
    down: Mutex<HashMap<u32, u32>>,
    /// Wakes the thread that asks for a repaint (never called from inside a hook).
    notify: Mutex<Option<Sender<()>>>,
    /// GetTickCount of the last event either hook saw.
    last_event: AtomicU32,
    /// Times the hooks were found lost and put back.
    reinstalls: AtomicU64,
    /// The hook thread, for `drop_hooks_for_test`.
    thread: AtomicU32,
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
        down: Mutex::new(HashMap::new()),
        notify: Mutex::new(None),
        last_event: AtomicU32::new(0),
        reinstalls: AtomicU64::new(0),
        thread: AtomicU32::new(0),
    })
}

fn seen() {
    hooks().last_event.store(unsafe { GetTickCount() }, Ordering::Relaxed);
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
    if let Some(tx) = h.notify.lock().unwrap().as_ref() {
        let _ = tx.send(());
    }
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
    if code >= 0 {
        seen();
    }
    if code >= 0 && kb.flags.0 & LLKHF_INJECTED.0 == 0 {
        let msg = wparam.0 as u32;
        let vk = kb.vkCode;
        if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
            // ignore auto-repeat: only the first key-down of a press counts. A key whose key-up
            // never came (the hooks were out when it was let go) isn't held for ever: auto-repeat
            // comes at least every second, so a key-down after a longer gap is a new press.
            let now = kb.time;
            let last = hooks().down.lock().unwrap().insert(vk, now);
            if last.is_none_or(|t| now.wrapping_sub(t) > REPEAT_GAP_MS) {
                fire(Binding::Key(vk));
            }
        } else if msg == WM_KEYUP || msg == WM_SYSKEYUP {
            hooks().down.lock().unwrap().remove(&vk);
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        seen();
    }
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

/// Put in both hooks, new ones first, then take out the old ones (no gap).
unsafe fn install(old: &mut [Option<HHOOK>; 2]) {
    let hinst = GetModuleHandleW(None).ok().map(|m| m.into());
    let kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), hinst, 0);
    let ms = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), hinst, 0);
    if kb.is_err() || ms.is_err() {
        log(format!("installing input hooks failed: kb {:?} mouse {:?}", kb.as_ref().err(), ms.as_ref().err()));
    }
    for (slot, new) in old.iter_mut().zip([kb.ok(), ms.ok()]) {
        if let Some(new) = new {
            if let Some(h) = slot.replace(new) {
                let _ = UnhookWindowsHookEx(h);
            }
        }
    }
    seen();
}

/// Windows has had input the hooks didn't see: they were removed (or never got in).
fn hooks_lost() -> bool {
    let mut li = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    if !unsafe { GetLastInputInfo(&mut li) }.as_bool() {
        return false;
    }
    let last = hooks().last_event.load(Ordering::Relaxed);
    // wrapping: tick counts roll over every 49 days
    let behind = li.dwTime.wrapping_sub(last);
    behind < u32::MAX / 2 && behind > LOST_AFTER_MS
}

/// Install the hooks on their own thread (once per process).
pub fn start(repaint: impl Fn() + Send + 'static) {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let (tx, rx) = channel::<()>();
    *hooks().notify.lock().unwrap() = Some(tx);
    let _ = std::thread::Builder::new().name("hotkey-repaint".into()).spawn(move || {
        while rx.recv().is_ok() {
            repaint();
        }
    });
    let _ = std::thread::Builder::new().name("hotkeys".into()).spawn(|| unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        hooks().thread.store(GetCurrentThreadId(), Ordering::SeqCst);
        let mut installed: [Option<HHOOK>; 2] = [None, None];
        install(&mut installed);
        SetTimer(None, 0, WATCH_MS, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == DROP_HOOKS {
                // what Windows does to a hook that answered too slowly
                for h in installed.iter_mut().filter_map(Option::take) {
                    let _ = UnhookWindowsHookEx(h);
                }
                continue;
            }
            if msg.message == WM_TIMER {
                if hooks_lost() {
                    let n = hooks().reinstalls.fetch_add(1, Ordering::SeqCst) + 1;
                    // say so the first few times, so the log shows it without filling up
                    if n <= 5 || n % 100 == 0 {
                        log(format!("input hooks stopped seeing input (Windows removed them?): put back ({n} times so far)"));
                    }
                    // key-ups were missed while they were out
                    hooks().down.lock().unwrap().clear();
                    install(&mut installed);
                }
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}

/// Times the hooks were found lost and put back since the app started.
pub fn reinstalls() -> u64 {
    hooks().reinstalls.load(Ordering::SeqCst)
}

const DROP_HOOKS: u32 = WM_APP + 1;

/// Take the hooks out, as Windows does to a slow one (tests only).
pub fn drop_hooks_for_test() {
    let t = hooks().thread.load(Ordering::SeqCst);
    if t != 0 {
        unsafe {
            let _ = PostThreadMessageW(t, DROP_HOOKS, WPARAM(0), LPARAM(0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// With the USB key device plugged in (it types real key presses): "Set..." catches a key,
    /// and still does after the hooks have been taken out, once the watchdog has put them back.
    /// Run by hand: `cargo test --release --lib -- --ignored live_hooks_recover --nocapture --test-threads=1`.
    #[test]
    #[ignore]
    fn live_hooks_recover() {
        const F24: u32 = 0x87;
        start(|| {});
        let d = crate::keymouse::device::Device::start();
        let t0 = Instant::now();
        while !d.status().connected && t0.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(d.status().connected, "key device not found");
        std::thread::sleep(Duration::from_millis(300));
        let press = || {
            d.set(&[F24], 0, 0);
            std::thread::sleep(Duration::from_millis(150));
            d.set(&[], 0, 0);
            std::thread::sleep(Duration::from_millis(150));
        };
        let learn = |tries: usize| {
            begin_learning();
            for k in 0..tries {
                press();
                if let Some(b) = take_learned() {
                    return Some((b, k + 1));
                }
                std::thread::sleep(Duration::from_millis(400));
            }
            cancel_learning();
            None
        };
        let (b, n) = learn(1).expect("the key press wasn't caught");
        assert_eq!(b, Binding::Key(F24));
        eprintln!("caught on press {n}");

        drop_hooks_for_test();
        std::thread::sleep(Duration::from_millis(200));
        let before = reinstalls();
        let (b, n) = learn(6).expect("the hooks never came back");
        assert_eq!(b, Binding::Key(F24));
        assert!(reinstalls() > before, "caught without the watchdog putting the hooks back?");
        eprintln!("hooks taken out: caught again on press {n}, after {} reinstall(s)", reinstalls() - before);
        d.want(false);
    }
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
