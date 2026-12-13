# USB key device

A small RP2040 board that Windows sees as an ordinary USB keyboard and mouse. Stereo Head Tracker
tells it which keys to hold and how far to move the mouse (Game keys tab), and the board sends
them to the PC the way a real keyboard and mouse do.

Why: presses the app sends through Windows (`SendInput`) are marked as coming from a program.
Some games ignore them, and anti-cheat software can see them. The board's presses come from a USB
device, exactly like a second keyboard or a number pad.

## Hardware

Any RP2040 board with 2 MB of flash and USB, for example:

| Board | Notes |
|---|---|
| Waveshare RP2040-Zero | 23 x 18 mm, USB-C, about $4. Small enough to stay plugged in |
| Raspberry Pi Pico | Micro-USB, about $4 |

Nothing is wired to it: it only needs USB. Plug it into any free port on the PC.

## Setting it up

1. Hold the board's BOOT button while plugging it in, then let go. A drive called RPI-RP2 appears.
2. In the app: Game keys > USB key device > **Install**. The app copies the firmware onto the board,
   which restarts as "Stereo Head Tracker keys".

By hand instead: copy `stereo-ht-keys.uf2` onto the RPI-RP2 drive.
The installed app keeps it in `usb-keys\`, and it is in this folder of the source too.

The app finds the board by itself, and "Keys go out by" on the Game keys tab then says
"USB key device". Under "Send through", Automatic uses the board when it is plugged in and
Windows otherwise.

## Safety

- The app sends the full state (every key held) whenever it changes and at least every 100 ms.
- If the board hears nothing for 0.5 s (app closed, crashed, PC asleep), it lets go of every key.
- A hardware watchdog restarts the board if its firmware ever stops running.
- Key presses go to whichever window is in front, as with any keyboard. The app only sends
  while one of your games is in front, and lets go when it leaves.
- The board's presses are real key presses to Windows too. So the app's own recenter and on / off
  keys see them: the Game keys tab warns if a rule uses one of those keys.

## Building

```
rustup target add thumbv6m-none-eabi
cargo build --release --manifest-path usb-keys/firmware/Cargo.toml --target thumbv6m-none-eabi
cargo run --release --bin make_uf2 -- usb-keys/firmware/target/thumbv6m-none-eabi/release/usb-keys-firmware usb-keys/stereo-ht-keys.uf2
```

Run these from `software/`. `installer\build.ps1` does the same for releases.
`make_uf2` ([src/bin/make_uf2.rs](../src/bin/make_uf2.rs)) checks that the second-stage bootloader
is at the start of flash.

## Layout

| | |
|---|---|
| `protocol/` | `no_std` crate shared by the app and the firmware. It holds the USB report descriptor, the app's message, the board's logic (`Bridge`), and Windows key codes to USB key codes. Tested on the PC: `cargo test --manifest-path usb-keys/protocol/Cargo.toml` |
| `firmware/` | The RP2040 program: USB setup and a loop around `Bridge` (its own workspace) |
| `stereo-ht-keys.uf2` | The built firmware |

## USB

- One HID interface, interrupt IN and OUT at 1 ms, with three top-level collections:
  - report 1, keyboard: modifier byte, reserved byte, six key codes;
  - report 2, mouse: three buttons, 16-bit relative X and Y;
  - report 3, vendor page 0xFF00: 63 bytes each way. The app writes its message here. Windows keeps
    the keyboard and mouse collections to itself, but an application can open this one.
- App message (report 3): `0x53 'S'`, version `1`, sequence, modifier bits, six key codes,
  dx (i16 LE), dy (i16 LE). Keys are a full state, so a lost message corrects itself.
  Mouse movement adds up on the board and goes out in reports of at most ±32767.
- **IDs:** VID 0x1209 is pid.codes, for open-source hardware. PID 0x0001 is one of pid.codes'
  *test* IDs. Before boards are handed out, ask pid.codes for a product ID of our own
  (free for open-source hardware; this project is MIT) and set it in `protocol/src/lib.rs`.

## Status

The protocol and board logic are unit-tested on the PC: descriptor structure, messages, key state
only on change, letting go after silence, mouse split into reports, key codes.

Tested on a real RP2040 board (2026-12-13). Each check is an ignored test in the app's library,
run by hand with `cargo test --release --lib -- --ignored NAME --nocapture`:

| Check | Result |
|---|---|
| `live_boot_drive`: find the board in boot mode | RPI-RP2 drive found (UF2 Bootloader v3.0) |
| `live_install`: the Install button's code | Firmware copied; the board restarted as the key device |
| `live_hid`: Windows enumerates it | Keyboard, mouse and vendor collections. The app opens the vendor channel (64-byte output report) |
| `live_device_end_to_end`: app to board to Windows | Found 20 ms after start. F24 down **1 ms** after the app asked, then up. Mouse moved and came back. **No "injected" flag** on any event |
| Same test: app goes silent with F24 held | The board let go by itself after **502 ms** |
| `live_runner_through_device`: the tracker's path | A head tilt past 10° held the key through the board, and coming back let it go. Automatic picked the board |

The end-to-end tests press F24, a key no keyboard has and nothing uses, so they don't type into the
window in front. Mouse moves follow Windows' pointer acceleration on the desktop: 5 counts moved
the cursor 3 px. Games that read raw input get the exact counts.

Still to do: a real game.
