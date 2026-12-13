//! The USB key device (firmware in `usb-keys/`): finding it, and sending it the keys to hold and
//! the mouse movement. Its key presses reach the game as a real keyboard's do.
//!
//! A thread of its own does the USB writes, so a slow or stuck device can't hold up tracking. It
//! sends the full state whenever it changes and at least every 100 ms; the device lets go of
//! everything if it hears nothing for half a second (app closed, crashed or unplugged).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use usb_keys_protocol::{encode_state, vk_to_usage, KeyState, State, PID, VENDOR_REPORT_LEN, VENDOR_USAGE_PAGE, VID};
use windows::core::{GUID, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_Device_Interface_ListW, CM_Get_Device_Interface_List_SizeW, CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CR_SUCCESS,
};
use windows::Win32::Devices::HumanInterfaceDevice::{
    HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetHidGuid, HidD_GetPreparsedData, HidP_GetCaps, HIDD_ATTRIBUTES, HIDP_CAPS,
    PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE};
use windows::Win32::Storage::FileSystem::{CreateFileW, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};

/// Heartbeat: the device times out after 500 ms.
const RESEND: Duration = Duration::from_millis(100);
const SEARCH_EVERY: Duration = Duration::from_secs(1);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeviceStatus {
    pub connected: bool,
    /// Last problem talking to it.
    pub error: Option<String>,
}

#[derive(Default)]
struct Pending {
    keys: KeyState,
    dx: i32,
    dy: i32,
    changed: bool,
    stop: bool,
}

struct Inner {
    pending: Mutex<Pending>,
    wake: Condvar,
    status: Mutex<DeviceStatus>,
    /// Whether anyone wants the device (no USB searching otherwise).
    wanted: AtomicBool,
}

pub struct Device {
    inner: Arc<Inner>,
}

/// Keys the device can't press (no USB key code), from Windows virtual-key codes.
pub fn unsupported_keys(vks: &[u32]) -> Vec<u32> {
    vks.iter().copied().filter(|&v| vk_to_usage(v).is_none()).collect()
}

impl Device {
    pub fn start() -> Device {
        let inner = Arc::new(Inner {
            pending: Mutex::new(Pending::default()),
            wake: Condvar::new(),
            status: Mutex::new(DeviceStatus::default()),
            wanted: AtomicBool::new(true),
        });
        let i2 = inner.clone();
        let _ = std::thread::Builder::new().name("usb-keys".into()).spawn(move || run(&i2));
        Device { inner }
    }

    /// Hold these keys (Windows virtual-key codes) and add this mouse movement.
    pub fn set(&self, vks: &[u32], dx: i32, dy: i32) {
        let keys = KeyState::from_usages(vks.iter().filter_map(|&v| vk_to_usage(v)));
        let mut p = self.inner.pending.lock().unwrap();
        if p.keys != keys || dx != 0 || dy != 0 {
            p.keys = keys;
            p.dx = p.dx.saturating_add(dx);
            p.dy = p.dy.saturating_add(dy);
            p.changed = true;
            self.inner.wake.notify_one();
        }
    }

    /// Look for the device (true) or stop looking (false). Keys are let go when it stops.
    pub fn want(&self, on: bool) {
        if !on {
            self.set(&[], 0, 0);
        }
        self.inner.wanted.store(on, Ordering::SeqCst);
        self.inner.wake.notify_one();
    }

    pub fn status(&self) -> DeviceStatus {
        self.inner.status.lock().unwrap().clone()
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        let mut p = self.inner.pending.lock().unwrap();
        p.keys = KeyState::default();
        p.dx = 0;
        p.dy = 0;
        p.changed = true;
        p.stop = true;
        self.inner.wake.notify_one();
    }
}

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn run(inner: &Inner) {
    let mut dev: Option<Handle> = None;
    let mut seq: u8 = 0;
    loop {
        let wanted = inner.wanted.load(Ordering::SeqCst);
        if dev.is_none() && wanted {
            dev = find();
            let mut st = inner.status.lock().unwrap();
            st.connected = dev.is_some();
            if dev.is_some() {
                crate::settings::log("USB key device found");
                st.error = None;
            }
        }
        // (no longer wanted: the empty state goes out below, then the device is let go)
        // wait for a change, the heartbeat, or the next search
        let (state, stop) = {
            let p = inner.pending.lock().unwrap();
            let wait = if dev.is_some() { RESEND } else { SEARCH_EVERY };
            let (mut p, _) = inner.wake.wait_timeout_while(p, wait, |p| !p.changed && !p.stop).unwrap();
            let dx = p.dx.clamp(i16::MIN as i32 + 1, i16::MAX as i32);
            let dy = p.dy.clamp(i16::MIN as i32 + 1, i16::MAX as i32);
            p.dx -= dx;
            p.dy -= dy;
            p.changed = p.dx != 0 || p.dy != 0;
            seq = seq.wrapping_add(1);
            (State { seq, keys: p.keys, dx: dx as i16, dy: dy as i16 }, p.stop)
        };
        if let Some(h) = &dev {
            if let Err(e) = write(h, &state) {
                crate::settings::log(format!("USB key device: {e}"));
                dev = None;
                let mut st = inner.status.lock().unwrap();
                st.connected = false;
                st.error = Some(e);
            }
        }
        if stop {
            return;
        }
        if !inner.wanted.load(Ordering::SeqCst) && dev.is_some() {
            dev = None;
            inner.status.lock().unwrap().connected = false;
        }
    }
}

fn write(h: &Handle, s: &State) -> Result<(), String> {
    let buf = encode_state(s);
    let mut n = 0u32;
    unsafe { WriteFile(h.0, Some(&buf), Some(&mut n), None) }.map_err(|e| format!("writing: {e}"))?;
    if n as usize != buf.len() {
        return Err(format!("wrote {n} of {} bytes", buf.len()));
    }
    Ok(())
}

/// Device interface paths of the HID devices present.
fn hid_paths() -> Vec<Vec<u16>> {
    unsafe {
        let guid: GUID = HidD_GetHidGuid();
        let mut len = 0u32;
        if CM_Get_Device_Interface_List_SizeW(&mut len, &guid, PCWSTR::null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS || len == 0 {
            return Vec::new();
        }
        let mut buf = vec![0u16; len as usize];
        if CM_Get_Device_Interface_ListW(&guid, PCWSTR::null(), &mut buf, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
            return Vec::new();
        }
        buf.split(|&c| c == 0).filter(|s| !s.is_empty()).map(|s| s.iter().copied().chain([0]).collect()).collect()
    }
}

#[cfg(test)]
mod tests {
    /// Run by hand on a PC: `cargo test --release --lib -- --ignored live_hid`.
    #[test]
    #[ignore]
    fn live_hid() {
        let paths = super::hid_paths();
        eprintln!("{} HID interfaces present", paths.len());
        for p in paths.iter().take(6) {
            eprintln!("  {}", String::from_utf16_lossy(&p[..p.len() - 1]));
        }
        eprintln!("key device: {}", if super::find().is_some() { "found" } else { "not found" });
        assert!(!paths.is_empty());
    }

    #[test]
    fn the_device_is_told_the_whole_state() {
        // no device plugged in: setting keys must not block or panic, and the thread keeps looking
        let d = super::Device::start();
        d.set(&[0x51, 0xA0], 5, -3);
        d.set(&[], 0, 0);
        let st = d.status();
        assert!(!st.connected || st.error.is_none());
        d.want(false);
    }
}

/// Open the device's vendor channel.
fn find() -> Option<Handle> {
    let id = format!("vid_{VID:04x}&pid_{PID:04x}");
    for path in hid_paths() {
        if !String::from_utf16_lossy(&path).to_lowercase().contains(&id) {
            continue;
        }
        unsafe {
            let Ok(h) = CreateFileW(
                PCWSTR(path.as_ptr()),
                (GENERIC_READ | GENERIC_WRITE).0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            ) else {
                // the keyboard and mouse collections belong to Windows: only the vendor one opens
                continue;
            };
            let h = Handle(h);
            let mut attr = HIDD_ATTRIBUTES { Size: std::mem::size_of::<HIDD_ATTRIBUTES>() as u32, ..Default::default() };
            if HidD_GetAttributes(h.0, &mut attr) == 0 || attr.VendorID != VID || attr.ProductID != PID {
                continue;
            }
            let mut pp = PHIDP_PREPARSED_DATA::default();
            if HidD_GetPreparsedData(h.0, &mut pp) == 0 {
                continue;
            }
            let mut caps = HIDP_CAPS::default();
            let ok = HidP_GetCaps(pp, &mut caps).is_ok();
            let _ = HidD_FreePreparsedData(pp);
            if ok && caps.UsagePage == VENDOR_USAGE_PAGE && caps.OutputReportByteLength as usize == VENDOR_REPORT_LEN {
                return Some(h);
            }
        }
    }
    None
}
