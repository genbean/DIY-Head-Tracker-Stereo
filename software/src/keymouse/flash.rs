//! Putting the firmware on the USB key device from the app: an RP2040 board started with its
//! BOOT button held shows up as a small drive (RPI-RP2); copying the UF2 file onto it installs
//! the firmware, and the board restarts as the key device.

use std::path::PathBuf;
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};

const DRIVE_REMOVABLE: u32 = 2;

/// The firmware file shipped with the app (`usb-keys\stereo-ht-keys.uf2`).
pub fn firmware_path() -> PathBuf {
    crate::settings::resource_dir().join("usb-keys").join("stereo-ht-keys.uf2")
}

/// INFO_UF2.TXT of an RP2040 in boot mode says so.
pub fn is_rp2040_boot_info(text: &str) -> bool {
    text.contains("RPI-RP2") || text.contains("RP2040")
}

/// Drives of RP2040 boards in boot mode.
pub fn boot_drives() -> Vec<PathBuf> {
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 2..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let root = format!("{}:\\", (b'A' + i as u8) as char);
        let wide: Vec<u16> = root.encode_utf16().chain([0]).collect();
        // removable drives only: a disconnected network drive can take seconds to answer
        if unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) } != DRIVE_REMOVABLE {
            continue;
        }
        let dir = PathBuf::from(&root);
        if std::fs::read_to_string(dir.join("INFO_UF2.TXT")).is_ok_and(|t| is_rp2040_boot_info(&t)) {
            out.push(dir);
        }
    }
    out
}

/// Copy the firmware onto the first board found in boot mode.
pub fn install() -> Result<String, String> {
    let fw = firmware_path();
    if !fw.is_file() {
        return Err(format!("The firmware file is missing ({}). Reinstall Stereo Head Tracker.", fw.display()));
    }
    let drives = boot_drives();
    let Some(drive) = drives.first() else {
        return Err("No board in boot mode found. Unplug the board, hold its BOOT button while plugging it back in, \
                    let go, then click Install again."
            .into());
    };
    std::fs::copy(&fw, drive.join("stereo-ht-keys.uf2")).map_err(|e| format!("Copying to {}: {e}", drive.display()))?;
    crate::settings::log(format!("USB key device firmware copied to {}", drive.display()));
    Ok(format!(
        "Firmware copied to {}. The board restarts as the key device in a few seconds{}.",
        drive.display(),
        if drives.len() > 1 { " (more than one board was in boot mode: only this one was done)" } else { "" }
    ))
}

#[cfg(test)]
mod tests {
    #[test]
    fn recognises_the_boot_drive() {
        let pico = "UF2 Bootloader v3.0\r\nModel: Raspberry Pi RP2\r\nBoard-ID: RPI-RP2\r\n";
        assert!(super::is_rp2040_boot_info(pico));
        assert!(!super::is_rp2040_boot_info("UF2 Bootloader v3.9\r\nModel: Adafruit Feather nRF52840\r\nBoard-ID: nRF52840-Feather\r\n"));
    }

    /// Run by hand with a board in boot mode: `cargo test --release --lib -- --ignored live_boot_drive --nocapture`.
    #[test]
    #[ignore]
    fn live_boot_drive() {
        let mask = unsafe { super::GetLogicalDrives() };
        for i in 2..26u32 {
            if mask & (1 << i) != 0 {
                let root = format!("{}:\\", (b'A' + i as u8) as char);
                let wide: Vec<u16> = root.encode_utf16().chain([0]).collect();
                let t = unsafe { super::GetDriveTypeW(super::PCWSTR(wide.as_ptr())) };
                eprintln!("{root} type {t}");
            }
        }
        for d in super::boot_drives() {
            eprintln!("boot drive {}:\n{}", d.display(), std::fs::read_to_string(d.join("INFO_UF2.TXT")).unwrap_or_default());
        }
    }

    /// Run by hand to install the firmware on a board in boot mode.
    #[test]
    #[ignore]
    fn live_install() {
        eprintln!("{:?}", super::install());
    }

    #[test]
    fn firmware_ships_with_the_source() {
        // resource_dir() is software\ when run from the source tree
        assert!(super::firmware_path().is_file(), "{} missing", super::firmware_path().display());
    }
}
