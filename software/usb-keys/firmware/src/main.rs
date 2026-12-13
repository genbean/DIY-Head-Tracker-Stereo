//! Stereo Head Tracker USB key device: an RP2040 board that Windows sees as a USB keyboard and
//! mouse. The app sends the keys to hold and the mouse movement over a vendor HID channel; the
//! board sends them on as an ordinary keyboard and mouse would.
//!
//! All the logic is in `usb_keys_protocol::Bridge` (tested on the PC); this file only connects
//! it to the RP2040's USB. If the app goes quiet for half a second, every key is let go. A
//! hardware watchdog restarts the board if the firmware ever stops running.

#![no_std]
#![no_main]

use panic_halt as _;
use rp2040_hal as hal;

use hal::fugit::ExtU32;
use hal::pac;
use usb_device::class_prelude::UsbBusAllocator;
use usb_device::prelude::*;
use usb_keys_protocol::{Bridge, MANUFACTURER, PID, PRODUCT, REPORT_DESCRIPTOR, VID};
use usbd_hid::hid_class::HIDClass;

/// Second-stage bootloader for the common W25Q-type flash chips.
#[link_section = ".boot2"]
#[used]
pub static BOOT2: [u8; 256] = rp2040_boot2::BOOT_LOADER_GENERIC_03H;

/// Crystal on the Pico, RP2040-Zero and nearly every RP2040 board.
const XTAL_FREQ_HZ: u32 = 12_000_000;

#[hal::entry]
fn main() -> ! {
    let mut pac = pac::Peripherals::take().unwrap();
    let mut watchdog = hal::Watchdog::new(pac.WATCHDOG);
    let clocks = hal::clocks::init_clocks_and_plls(
        XTAL_FREQ_HZ,
        pac.XOSC,
        pac.CLOCKS,
        pac.PLL_SYS,
        pac.PLL_USB,
        &mut pac.RESETS,
        &mut watchdog,
    )
    .ok()
    .unwrap();
    let timer = hal::Timer::new(pac.TIMER, &mut pac.RESETS, &clocks);

    let usb_bus = UsbBusAllocator::new(hal::usb::UsbBus::new(
        pac.USBCTRL_REGS,
        pac.USBCTRL_DPRAM,
        clocks.usb_clock,
        true,
        &mut pac.RESETS,
    ));
    // polled every millisecond
    let mut hid = HIDClass::new(&usb_bus, REPORT_DESCRIPTOR, 1);
    let mut dev = UsbDeviceBuilder::new(&usb_bus, UsbVidPid(VID, PID))
        .strings(&[StringDescriptors::default().manufacturer(MANUFACTURER).product(PRODUCT).serial_number("1")])
        .unwrap()
        .device_class(0)
        .build();

    watchdog.start(1_000.millis());
    let mut bridge = Bridge::new();
    let mut buf = [0u8; 64];
    loop {
        watchdog.feed();
        let now = timer.get_counter().ticks();
        if dev.poll(&mut [&mut hid]) {
            // the app's messages: by the interrupt OUT endpoint (WriteFile) ...
            if let Ok(n) = hid.pull_raw_output(&mut buf) {
                bridge.on_message(&buf[..n], now);
            }
            // ... or by the control pipe (HidD_SetOutputReport)
            if let Ok(info) = hid.pull_raw_report(&mut buf) {
                bridge.on_message(&buf[..info.len.min(buf.len())], now);
            }
        }
        bridge.tick(now);
        if dev.state() == UsbDeviceState::Configured {
            if let Some(r) = bridge.next_report() {
                if hid.push_raw_input(r.bytes()).is_ok() {
                    bridge.sent(&r);
                }
            }
        }
    }
}
