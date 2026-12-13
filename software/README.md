# Stereo Head Tracker: software

A single Windows program with a GUI: capture, stereo calibration, face landmarks, pose, smoothing, response
curves, game output and a recenter hotkey. There is no command-line workflow for users.

End-user instructions are in [installer/README.txt](installer/README.txt), which is installed as "Read me".

All commands below run from this `software` folder.

## Pipeline

1. **Capture** (Media Foundation): the camera's side-by-side mode is picked automatically, and only the latest frame is kept.
2. **Face landmarks:** MediaPipe face detector plus the 478-point Face Landmarker, run through ONNX Runtime
   (`ort`) on DirectML, falling back to CPU. Each lens is processed separately. The models and their licences
   are in [models/](models/README.md). Each face crop's contrast is stretched before the landmark model,
   so a face left dark by a bright room still reads well. A face being followed is kept down to a
   face score of 0.1 (MediaPipe drops it at 0.5, which happens well before its landmarks become unusable when
   the head turns, looks down or comes close); the pose fit decides instead, and after half a second of
   landmarks that don't fit, the face is searched for afresh ([src/face/tracker.rs](src/face/tracker.rs)).
3. **Rigid points only:** eye corners, nose bridge and tip, cheekbones, lower forehead. The mouth, jaw, brows
   and eyelids are never used. Ten of the points are refined with stereo patch alignment ([src/align.rs](src/align.rs)).
4. **Reference model:** Recenter averages about 45 frames of triangulated points into a head model, skipping
   frames where the eyes are closing. The pivot is 95 mm behind the face. The model can also pick up more
   points while tracking (`TrackOptions::grow_model`, `regions::EXTRA`). That is off: on real clips it never
   kept the face any longer, because the face model rather than the solver loses the face, and it added jitter.
5. **Pose:** robust Gauss–Newton on the reprojection error in **both** lenses, using the calibrated intrinsics
   and the measured baseline (not naive triangulate + Kabsch, which is about 10× noisier; see
   [the accuracy comparison](../docs/reports/accuracy_comparison.md)). All of steps 3–5 are in
   [src/track.rs](src/track.rs), which the app and `track_lab` share:
   - **Blinks:** a blink moves the whole upper face mesh about 1 px, which jolted y, z, pitch and roll. When
     the eyes shut quickly from open, the pose is not measured until they reopen ([src/blink.rs](src/blink.rs));
     the view carries on at the speed it was moving, slowing down, so a blink mid-turn doesn't stop it
     (`OneEuro::coast`). Eyes narrowed for longer (looking down, squinting) only leave the eye corners out of
     the solve.
   - **One lens:** if one lens loses the face, the pose comes from the other, keeping the last two-lens distance.
   - **Crops from the pose:** a lens that has lost the face looks for it where the head pose puts it (position,
     distance and eye-line angle, learnt while tracking well), instead of waiting for the face detector, which
     only finds a face looking roughly at the camera. On the recorded turning clip this tracked 510 frames of
     694 instead of 473, to ±68° instead of ±65°. Shifted or tighter crops were tried as well and dropped: for a
     face turned nearly side-on the face model scores them highly with its points on the cheek and ear.
   - The fit check allows larger pixel errors when the face is near (7 mm on the face, at least 8 px).
   - When tracking is lost, the Tracking tab and the log say why (which lens, its face score, or the fit).
6. **One-Euro filter** on each axis, then the **response curves** (Curves tab: a monotone cubic through the
   points you place, mirrored for negative input unless set asymmetric).
7. **Game output**, below.
8. Optional **UDP** in opentrack's "UDP over network" format (six little-endian f64: X, Y, Z in cm, then yaw,
   pitch, roll in degrees), without curves.

Axes (opentrack's convention): X+ right, Y+ up, Z+ back. Yaw+ turns right, pitch+ looks up, roll+ tilts right.

## Game output

[src/game.rs](src/game.rs) is ported from opentrack's proto-ft:

- The pose goes into the `FT_SharedMem` shared-memory block.
- `HKCU\Software\NaturalPoint\NATURALPOINT\NPClient Location` and `HKCU\Software\Freetrack\FreetrackClient`
  get the folder holding our DLLs.
- Games load `NPClient64.dll` (TrackIR) or `freetrackclient64.dll` (freetrack) from there.
- A TrackIR game writes its ID into the block. If its entry in the game table has a key, the key is written
  back, and the DLL encrypts the data with it, as newer TrackIR games expect.
- A stand-in `TrackIR.exe` runs alongside, since some games check for that process.
- The game table ([src/gamelist.rs](src/gamelist.rs)) has 34 built-in games.
  - At start, at most once a day, the app fetches opentrack's
    [`facetracknoir supported games.csv`](https://github.com/opentrack/opentrack/blob/master/settings/facetracknoir%20supported%20games.csv)
    from GitHub through WinHTTP, in the background, and parses it with opentrack's rules.
  - If the list has new games or changed keys, a banner offers Update / Not now / Skip this version.
  - An accepted list is saved as `opentrack games.csv` in the data folder and laid over the built-in games at every start.
  - Settings > Game output has the switch for the automatic check and a "Check now" button.

64-bit games only.

## Game keys (games without head tracking)

[src/keymouse/](src/keymouse/) turns head movements into key presses and mouse movement, for games
that don't read TrackIR / freetrack: lean with a head tilt, crouch by lowering the head, free look by turning.

- **Rules** ([mod.rs](src/keymouse/mod.rs)): axis, direction, how far from the centre and margin (hysteresis),
  key, Hold or Tap. The distance has no sign of its own: the direction gives it, so a "left" rule can't also
  fire at the centre or on the right. Two rules may share a key; it stays down while either is past its point. Tap rules queue their taps, so
  a quick duck-and-up still sends both presses a toggle-crouch game needs.
- **Free look**: head yaw and pitch past a dead zone move the mouse by counts per degree. The fraction left over
  carries to the next frame. Optionally only while a key or mouse button is held; the head position at the press is the start.
- **Profiles per game**: each lists program file names (`game-win64-shipping.exe`). The profile is picked whenever
  that program's window is in front, checked every 250 ms ([runner.rs](src/keymouse/runner.rs)). No match, nothing sent.
  "Add game" offers the programs recently in front. The FPS preset is Q / E on ±15° roll and C below −6 cm.
- **Always let go**: all keys are released when tracking is lost, frames stop for 250 ms, the game leaves the
  front, the profile changes, the Calibration tab is open, output is paused or turned off, or the app exits.
- **On / off key**: a second global binding in [hotkey.rs](src/hotkey.rs). The hooks ignore injected input,
  so the app's own key presses never trigger it. Windows silently removes a low-level hook that once answers
  too slowly; a watchdog puts them back when Windows has had input they didn't see, and a key whose release
  was missed meanwhile counts again on its next press.
- **Sending**, by one of two paths ("Send through": Automatic, USB key device only, Windows only):
  - **USB key device** ([usb-keys/](usb-keys/README.md), [device.rs](src/keymouse/device.rs)): an RP2040 board
    that Windows sees as a USB keyboard and mouse. Its presses reach the game as a real keyboard's.
    The app writes the full key state to the board from its own thread, at every change and every 100 ms.
    The board lets go of everything after 0.5 s without a message.
    Install button: copies the firmware onto a board in boot mode ([flash.rs](src/keymouse/flash.rs)).
  - **Windows** ([win.rs](src/keymouse/win.rs)): `SendInput` with scan codes, which DirectInput / raw-input
    games read. Windows marks these presses as coming from a program. A game running as administrator
    ignores them from a program that isn't; the app detects that and says so.
  - Automatic uses the board when it is plugged in. Keys are released by the old path when the path changes.
- **Anti-cheat** ([anticheat.rs](src/keymouse/anticheat.rs)): before sending, it looks for
  - anti-cheat processes: Easy Anti-Cheat, BattlEye, EA, FACEIT, PunkBuster, GameGuard, XIGNCODE3, ACE.
    Riot Vanguard counts only for Riot's games, since it runs all the time;
  - anti-cheat files in the game's folder and up to three above it, stopping at the library folder:
    `EasyAntiCheat`, `BattlEye`, `*_BE.exe`, `start_protected_game.exe`, ...

  If it finds any, nothing is sent unless the user ticks "Send even if anti-cheat is found" for that game.
  Server-side anti-cheat (VAC, for one) can't be seen, and the tab says so.
- The Game keys tab shows the program in front, the keys held, and which rules are past their point.
  The preview works while sending is off, to try the rules.

Off by default (Game keys > "Send keys and mouse to games").

## Head position window

A small window that stays on top of other programs and shows where the head is compared with
where it was at Recenter. Use it to put your chair or posture back instead of recentering.

- It shows a grid in 2 cm steps, ±10 cm, around the head's rotation centre at Recenter. A ring
  marks "centred", a dot shows the head now, and a bar shows nearer or farther. Behind them is the
  left lens image, cropped to the grid and mirrored, so moving right moves right.
  The grid lines up with the image at the Recenter distance.
- The dot is green inside the "Centred within" distance (2 cm by default), yellow up to twice
  that, and red beyond. The text says which way you've moved, e.g. "3 cm right, 4 cm farther".
- It's always on top, borderless, and kept off the taskbar. Clicks go through it to the game.
  Tick "Drag the window" to move it, anywhere on any screen. Dragging switches "Where" to
  "Where I drag it" and the spot is remembered. The other choices are the corners of the main
  screen.
- It's its own window that repaints itself from the tracker about 30 times a second. So it keeps
  moving while the main window is minimised or behind a game: 85 to 90 repaints in 3 s,
  measured with the main window minimised.
- It shows over games in windowed or borderless mode, not exclusive full screen.

Turn it on with "Position window" in the top bar. Its settings are on the Tracking tab:
corner, size, how solid it is, the centred distance, and the camera image.

## Update check

[src/update.rs](src/update.rs) keeps the program itself current:

- At start, unless "Check for a new version at start" is off (Settings > Program updates), the app asks
  `https://api.github.com/repos/genbean/DIY-Head-Tracker-Stereo/releases/latest` for the latest release, through
  WinHTTP, in a background thread. A failed automatic check (offline, rate-limited) shows nothing. "Check for
  updates" in the same card does it on demand and shows the result.
- The release tag (`v0.3.0`, `0.3.0`, `v0.3`) is compared with `CARGO_PKG_VERSION` as a semantic version: a
  leading `v` is ignored, numbers compare as numbers, a pre-release (`1.0.0-rc.1`) sorts before its release, and
  build metadata (`+abc`) is ignored. A tag that is not a version is never treated as newer.
- If the tag is newer, a banner offers Update... / What's new / Not now / Skip this version. Update... opens a dialog
  that says what will happen, and acts only when you confirm. What it does depends on how the program was installed:

  | Installed as | Detected by | Update... does |
  |---|---|---|
  | git checkout | a folder above the exe holds `.git` | runs `git pull --ff-only` there; then rebuild with `cargo build --release` (Cargo fetches new dependencies) and restart |
  | setup program | Inno Setup's `unins*.exe` next to the exe | opens the release's `*Setup*.exe` download in the browser; you close the app and run it |
  | portable | anything else | opens the release's `*portable*.zip` download in the browser |

  If the release has no matching file, it opens the release page. Only `https://github.com/` links from the
  answer are opened. Nothing downloaded is run by the app.

## Releasing

The update check reads GitHub's "latest release", which skips drafts and pre-releases. A release is seen only when it:

1. is a full release (not a draft, not marked as a pre-release);
2. has a tag that is the version in `Cargo.toml` with a leading `v`, e.g. `v0.3.0` for `version = "0.3.0"`;
3. has both files from `build.ps1` attached: `StereoHeadTracker-Setup-<ver>.exe` (for installed copies) and
   `StereoHeadTracker-<ver>-portable.zip` (for portable copies). Keep those names: the app finds them by
   "setup"/".exe" and "portable"/".zip".

Steps:

1. Bump `version` in `Cargo.toml`, commit and merge to `main`.
2. Build:

   ```powershell
   powershell -ExecutionPolicy Bypass -File software\installer\build.ps1
   ```

3. Tag and publish, from the repository root (requires the GitHub CLI, `gh`):

   ```powershell
   gh release create v0.3.0 software/dist/StereoHeadTracker-Setup-0.3.0.exe software/dist/StereoHeadTracker-0.3.0-portable.zip --title "v0.3.0" --generate-notes
   ```

   This creates the tag on `main`. Leave out `--prerelease`, or the update check won't see the release.
   To make an existing pre-release visible, use `gh release edit v0.3.0 --prerelease=false --latest`.

`cargo test --lib live_update_check -- --ignored --nocapture` asks the real API and prints what it found.

## Layout

| | |
|---|---|
| `src/` | The app (library + `src/app` GUI) |
| `src/bin/` | Dev and test tools (below) |
| `src/trackir/main.rs` | Stand-in `TrackIR.exe`: waits for the app's process to exit |
| `game-dlls/` | Separate workspace with the two DLLs games load. No dependencies, static C runtime |
| `usb-keys/` | The USB key device: shared protocol crate, RP2040 firmware (its own workspace) and the built `.uf2` |
| `models/` | The ONNX face models, with `SHA256SUMS` and their licences |
| `installer/` | `build.ps1`, the Inno Setup script, the end-user readme and third-party licences |
| `assets/` | The app icon and Windows resource file |
| `tools/` | Python: the accuracy simulation and ONNX model checks |

## Building

Requirements: Rust (MSVC toolchain), Visual Studio 2022 Build Tools, Inno Setup 6.

```powershell
cargo build --release
```

```powershell
cargo build --release --manifest-path game-dlls/Cargo.toml --config "target.x86_64-pc-windows-msvc.rustflags=['-C','target-feature=+crt-static']"
```

Run from the source tree, the app finds the DLLs in `game-dlls\target\release`. Installed, it finds them next to the exe.

To build the installer, run this from the repository root or from `software`:

```powershell
powershell -ExecutionPolicy Bypass -File software\installer\build.ps1
```

`build.ps1` does the following:
- Builds the program, the stand-in TrackIR.exe and the game DLLs. It remaps your user folder out of the
  binaries' embedded source paths, so the release files don't carry it.
- Stages the exe, DirectML.dll, the game DLLs, the app-local VC++ runtime, the models (checked against
  `models/SHA256SUMS`), the printable boards, the licences and the readme into `dist\stage`.
- Writes two files:
  - `dist\StereoHeadTracker-Setup-<ver>.exe`: per-user install to `%LOCALAPPDATA%\Programs`, no administrator rights.
    The uninstaller clears the two registry values only if they still point at its folder.
  - `dist\StereoHeadTracker-<ver>-portable.zip`.

Settings, calibration and the log are kept in `%APPDATA%\StereoHeadTracker`.

## Tests and tools

| | |
|---|---|
| `cargo test --release --lib` | Unit tests: geometry, LM, checkerboard detector, stereo calibration recovery, calibration guidance, grading and live check, lens order and offset, pose jitter, UDP packet, curves, game keys (hysteresis, hold / tap, release on loss, mouse look, profile matching, anti-cheat detection), game key table, update check (version comparison, GitHub answers with the network mocked, install detection) |
| `cargo test --release --manifest-path game-dlls/Cargo.toml` | NPClient signature and encryption round trip |
| `cargo test --manifest-path usb-keys/protocol/Cargo.toml` | USB key device: report descriptor, messages, the board's logic, key codes |
| `make_uf2 FIRMWARE.elf OUT.uf2` | Turns the USB key device's firmware into the file its boot drive takes ([usb-keys/README.md](usb-keys/README.md)) |
| `cargo run --release --bin make_testdata` | Renders a synthetic stereo board sequence and a 3D face sequence with ground truth into `testdata/synthetic` |
| `cargo run --release --bin e2e_test` | Headless end to end test: calibration wizard, then tracking, then UDP. Writes [docs/reports/e2e_synthetic.md](../docs/reports/e2e_synthetic.md) |
| `game_client_test --self [game id]` | Acts as a game: loads the DLLs via the registry, registers as a TrackIR game (default 1006, DCS, encrypted), decrypts, checks checksum and values for both protocols |
| `game_client_test [game id] [--secs=N]` | The same against a running Stereo Head Tracker |
| `game_client_test --self --update-list` | Fetches and accepts opentrack's game list, then acts as an encrypted game that only that list knows |
| `pose_check FRAMES_DIR (CAL.json \| --nominal) [--truth csv] [--quiet]` | Offline pose check on recorded frame pairs. `--nominal` uses the uncalibrated rig plus the measured lens offset, as the app does |
| `record_clip NAME [--seconds S]` | Records a clip from the camera into `testdata/real/NAME` (gitignored), with a beep at the start and the end |
| `board_lab CLIP [--save DIR] [--csv FILE] [--flat [CAL]]` | Runs the checkerboard detector over a recorded clip of the board: how often each lens finds it, how far detection got when it didn't, and how flat the found corners are. `--save` writes the missed frames with the corners found marked. `--flat` triangulates the corners with the calibration (default: the app's) and prints the board's shape: each corner's average distance from flat, and the square size it measures |
| `track_lab CAL.json MODEL_CLIP CLIP... [--csv DIR] [--losses] [--only NAME;NAME] [--dump DIR [--frames A-B]]` | Replays recorded clips through the app's tracker, before and after the tracking changes: how much is tracked, why it is lost, the head's range, blink spikes and jitter. `--dump` saves the crop the face model saw in each lens, with its landmarks and face score. See [the real-clip report](../docs/reports/real_tracking.md) |
| `landmark_test` | Runs the landmark stage on recorded, synthetic or live (`--camera --save-frames`) frames; writes a report under `docs/reports/landmark_test` |
| `camprobe` | Lists the cameras' modes and controls into `docs/reports/camera_modes.md`. Then it benchmarks the stereo modes (fps, frame intervals, decode) and checks lens order and vertical offset. `--sweep` adds an exposure table; `--record N --record-dir DIR` saves N frame pairs |
| `make_boards OUT_DIR` | Writes the printable A4 and Letter PDFs and a 300 dpi PNG checkerboard |

The GUI can replay a folder of `left_*.png` / `right_*.png` pairs: Settings > Camera > Source.

## Status

Real SVPRO camera ([real camera report](../docs/reports/real_camera_test.md)):
- MJPG 2560x800 picked automatically, 115–119 fps delivered (in pairs every 16 ms), decode 2 ms.
- Auto exposure is the default. Exposure −3 is the longest manual value that keeps 120 fps.
- The right lens sits 32 px lower than the left. Before calibration the app measures this and allows for it.
- The lens order is checked and swapped automatically, at start and during calibration.
- Calibrated with the real camera (0.19 px RMS). Tracking was tested on recorded clips of a real face
  (blinks, turning, looking down and up, leaning in): [real-clip report](../docs/reports/real_tracking.md).

On synthetic data (see the e2e report):
- Calibration: 0.115 px RMS; baseline within 0.03 mm.
- Tracking a turning 3D face:
  - Yaw RMS error about 0.7–0.9°; yaw sign correct on every frame.
  - Still jitter about 0.06° after filtering.
  - Landmarks 5–16 ms per frame on DirectML.
  - About 6 ms from frame arrival to output at 120 fps.
- Game output: `game_client_test` passes for DCS (encrypted) and MSFS 2020 (plain), in-process and against the running app.
- Game list update: fetched opentrack's live list (745 games, 63 encrypted). The 34 built-in keys match it exactly.
  A game only in that list (Black Shark, encrypted) decrypts correctly after updating.

**Not yet tested with the real camera or a real game.** Still to check:
- How the model handles real faces under 850 nm IR.
- Real latency and jitter.
- Each game's axis directions, roll in particular.
- Game keys in a real game. The rule engine and anti-cheat detection are unit-tested. The process list
  and the window in front were read on the live system.
- The USB key device works on a real RP2040: installed from the app, found in 20 ms, keys pressed 1 ms after
  the app asks, no "injected" flag, and it lets go by itself after 0.5 s of silence
  ([usb-keys/README.md](usb-keys/README.md#status)).
