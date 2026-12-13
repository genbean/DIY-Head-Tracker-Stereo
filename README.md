# Stereo Head Tracker

Marker-less 6DOF head tracking for flight sims, built around a low-cost stereo USB camera.

- A small 3D-printed pod sits on top of your monitor.
- It holds an off-the-shelf dual OV9281 global-shutter camera and four 850 nm IR LEDs.
- A Windows app finds your face in both lenses and works out your head's position and rotation.
- It feeds that to games through the TrackIR and freetrack interfaces, the way opentrack does, so no other program is needed.

You don't wear anything: no hat clip, no reflectors, no LEDs on your head.

![The camera pod on a curved monitor](docs/images/assembled_front.png)

| | |
|---|---|
| **Camera** | SVPRO / MMlove dual OV9281 USB board: two 1280 × 800 global-shutter sensors, sent side by side as 2560 × 800 MJPG, about 64 mm baseline |
| **Lighting** | 4 × Vishay TSHG6400 850 nm IR LEDs, at a set 40, 60 or 88 mA per string |
| **Mount** | Hooks over the monitor's top, following its curve. It tilts −15° to +15° and has a kickstand behind. |
| **Power** | One USB 2.0 cable. A button on the pod switches the camera on and off, and a green light shows when it is on. |
| **Software** | One Windows program with a GUI: capture, stereo calibration, face landmarks, pose, smoothing, response curves and game output |
| **Games** | 64-bit TrackIR and freetrack games, with opentrack's game list. Optional UDP output in opentrack's format. For games without head tracking: key presses and mouse look (lean, crouch, free look), with a profile per game, picked automatically. It sends nothing where it finds anti-cheat. An optional RP2040 board (about $4) sends them as a real USB keyboard and mouse. |

## Repository layout

| Folder | What's in it |
|---|---|
| [`software/`](software/README.md) | The Windows app (Rust), the DLLs games load, the face models, the installer and the dev tools |
| [`hardware/mount/`](hardware/mount/README.md) | The monitor mount and camera pod (OpenSCAD), printable STLs, assembly |
| [`hardware/led-board/`](hardware/led-board/README.md) | The IR LED and power board (KiCad, generated from `board.py`): schematic, Gerbers, BOM, soldering |
| [`hardware/render/`](hardware/render/README.md) | Scripts that make the 3D renders on this page from the OpenSCAD and KiCad sources |
| [`docs/reports/`](docs/reports) | Accuracy simulations, the camera comparison and the test reports |

## How it works

1. **Capture** (Media Foundation): the app picks the camera's side-by-side mode and keeps only the latest frame.
2. **Face landmarks:** MediaPipe's face detector and 478-point Face Landmarker, run through ONNX Runtime on DirectML (or the CPU) for each lens.
3. **Rigid points only:** eye corners, nose bridge and tip, cheekbones and lower forehead. The mouth, jaw, brows and eyelids are never used, so talking and blinking don't move the view. Ten of the points are refined by stereo patch alignment.
4. **Reference model:** Recenter averages about 45 frames of triangulated points into a model of your head. The pivot is 95 mm behind the face.
5. **Pose:** robust Gauss–Newton on the reprojection error in **both** lenses, using the calibrated lenses and the measured baseline. That is about 10× less noisy than triangulating and fitting the points.
6. **Smoothing and curves:** a One-Euro filter on each axis, then response curves you draw.
7. **Game output:** the pose goes into the shared memory that TrackIR and freetrack games read, through the app's own `NPClient64.dll` and `freetrackclient64.dll`. That includes the encryption newer TrackIR games expect. See [software/README.md](software/README.md#game-output) for details.

The tracker has been tested end to end on synthetic stereo data:
- calibration to 0.115 px RMS;
- yaw error 0.7–0.9° RMS while turning;
- 0.06° jitter when still;
- about 6 ms from frame to game.

The real SVPRO camera has been tested for capture, decode, camera controls and lens geometry: 2560x800 at 115–119 fps, with 2 ms MJPG decode. See the [real camera report](docs/reports/real_camera_test.md). Face tracking with the real camera and use in a real game are **not tested yet**.

## Physical construction

The mount has two halves:
- a **frame and yoke** that hook over the monitor's top;
- a **camera pod** that turns between the yoke's cheeks.

Everything prints in PLA or PETG without supports, apart from a few round cross holes. The only bought hardware is four M2 screws.

![The mount and pod, exploded](docs/images/exploded.png)

- **Frame:** a flat plate lying on the monitor's top, with two hooks far apart over the front bezel. Its front edge follows the monitor's curve (`monitor_r`, 1800R by default; 0 for flat). It fits tops up to 35 mm thick.
- **Yoke:** glued flat onto the frame's rear pad, lined up by four printed dowel pins.
- **Kickstand:** hinged under the rear pad, it reaches down onto the monitor's back. A printed M10 thumbscrew squeezes the hinge lugs to lock its angle.
- **Tilt:** the pod turns on a printed pin on the right and a printed M10 tilt knob on the left. The knob screws into a nut in the pod's wall and clamps the pod at any angle from −15° to +15°.
- **Balance:** the camera's weight sits behind the monitor, so the mount wants to tip backward. The hook lips pressing on the bezel's front and the kickstand's foot pushing on the back stop it, with no clamp or adhesive on the monitor.

![Mount from behind, with the kickstand and USB cable](docs/images/assembled_back.png)

### Inside the pod

![The camera pod, exploded](docs/images/pod_exploded.png)

From front to back:

1. **Lens guards:** the camera's fixed lens bezels pass through the front wall and stand 0.165" ahead of it, each inside a printed guard ring. A tapered lip on each guard laps the bezel's face outside the glass and stops the board going forward.
2. **Front wall:** four IR LEDs and the green power light push through it from inside. Their flanges stop against the wall. A raised bezel between the guards wraps the IR LEDs up to their domes, so they light forward but not sideways; the green light sits inset in it.
3. **[LED / power board](hardware/led-board/README.md):** sits on two pegs on the wall's inside, right behind the LED flanges, with the LED leads soldered through it. A side-push switch on its top edge sits under the **power button plunger**, which pokes up through the pod's top wall.
4. **Camera board:** its bezels bear on the guards' lips. Wires run under its bottom edge to the LED board.
5. **Cover:** an L-shaped lid: the back plate and the pod's floor in one piece. It slides in from the back in slots in the side walls, its front edge seats in a slot in the front wall, and it takes four countersunk M2 × 8 screws. Three pressers on its inside push the camera board forward: two on its part-free ends, one at the middle of its bottom edge. The USB cable passes through a round hole in its back plate, just above the floor.

![Inside the pod with the cover off](docs/images/inside.png)

The full parts list, print orientations, gluing and the 13 assembly steps are in [hardware/mount/README.md](hardware/mount/README.md).

### Bill of materials

| Qty | Part | Notes |
|---|---|---|
| 1 | SVPRO or MMlove dual OV9281 stereo USB camera | The 80 × 16.5 mm board. Check that your lenses pass 850 nm; see the IR checks in the mount README. |
| 1 | LED / power board | Bare board from JLCPCB (`hardware/led-board/fab/led-board-gerbers.zip`), parts from Mouser (`fab/mouser_bom.csv`) |
| 4 | Vishay TSHG6400 850 nm IR LED, 5 mm | Not on the Mouser BOM |
| 1 | USB 2.0 cable | A cut-down USB-A cable; its wires are soldered to the LED board |
| 1 | 4-wire flat cable, under 60 mm | LED board to camera |
| 4 | M2 × 8 countersunk screws | Cover |
| 1 set | Printed parts | frame, yoke, 4 dowels, case, cover, pin, plunger, kickstand, tilt knob, kick knob, 2 nuts |
| | Epoxy or superglue | Yoke to frame, the pin, the board's pegs |
| | Felt or rubber pad | Kickstand foot |

## Electrical construction

The camera's own USB-C socket is left empty. Instead, one USB cable is soldered to the LED / power board, which switches power on to the camera and the IR LEDs and passes the data lines through, with protection against static discharge.

```mermaid
flowchart LR
    PC["PC USB port"] -- "5V, D-, D+, 0V" --> J2["USB IN pads"]
    subgraph board["LED / power board"]
        J2 -- VBUS --> LATCH["Button latch<br/>SW1, U2 Schmitt buffer,<br/>U1 flip-flop"]
        LATCH -- gate --> Q5["Q5 P-MOSFET<br/>power switch"]
        J2 -- VBUS --> Q5
        Q5 -- CAM_5V --> IR["2 IR LED strings<br/>constant-current sinks"]
        Q5 -- CAM_5V --> GREEN["Green power light"]
        Q5 -- CAM_5V --> J3["TO CAMERA pads"]
        J2 -- "D-, D+" --> ESD["U3 USBLC6-2SC6<br/>ESD protection"]
        ESD -- "D-, D+" --> J3
        Q5 -- CAM_5V --> ESD
    end
    J3 -- "4-wire flat cable" --> CAM["Stereo camera board"]
```

![LED / power board, front](docs/images/led_board_front.png)
![LED / power board, back](docs/images/led_board_back.png)

**Power switch.** Q5 (DMG2305UX P-MOSFET) switches USB 5 V onto the camera rail, CAM_5V.
- A 74LVC1G74 flip-flop (U1) drives Q5, wired to toggle.
- The button (SW1, an Alps side-push switch) is debounced by R12/C4 (10 ms) and squared up by a 74LVC1G17 Schmitt buffer (U2), which clocks the flip-flop.
- At plug-in, R13/C6 (100 ms) holds the flip-flop cleared, so the camera always starts **off**.
- R10/C2 slow Q5's gate for a soft start, so the camera's inrush doesn't dip the USB port.
- Only the latch runs from the always-on 5 V, and it draws microamps.

**IR LEDs.** The four LEDs are two strings of two. Each string has its own current sink:
- a BCX56 pass transistor (SOT-89, to carry the heat);
- an MMBT3904 sense transistor that holds about 0.6 V across the sense resistor.

So the current depends only on R3 and R4, not on the LEDs or the USB voltage:

| R3, R4 | Per string | All four LEDs |
|---|---|---|
| 15 Ω | 40 mA | 80 mA |
| **10 Ω (as built)** | **60 mA** | **120 mA** |
| 6.8 Ω | 88 mA | 176 mA |

The strings run from CAM_5V, so the IR is only on while the camera is.

**Power light.** The green LED (with R14, 1.5 kΩ, about 2 mA) runs from CAM_5V too. It is lit exactly when the camera has power. Nothing can turn the camera on while the light is off.

**ESD protection.** The camera's own USB-C socket, and whatever protection sits beside it, is bypassed, so U3 (ST USBLC6-2SC6) guards the data lines instead.
- D+ and D− each run through the chip, pin to pin, and it clamps a static spark on either line to ground.
- Its VBUS pin is on CAM_5V, so the always-on 5 V still feeds only the latch.
- At 3.5 pF a line it is made for USB 2.0 high speed.

**Power budget**, from one USB 2.0 port (500 mA):

| Load | Current |
|---|---|
| Camera | up to about 350 mA (assumed until measured) |
| IR LEDs at 60 mA per string | 120 mA |
| Green light and latch | about 2 mA |
| **Total** | **about 470 mA** |

At the 88 mA setting the total could pass 500 mA if the camera draws its assumed maximum. Measure the camera's current before fitting 6.8 Ω.

**Wiring.** Both pad rows read 5V, D−, D+, 0V. Keep D+ and D− twisted as far as you can.

| From | To |
|---|---|
| USB cable: red, white, green, black | LED board "USB IN": 5V, D−, D+, 0V |
| LED board "TO CAMERA": 5V, D−, D+, 0V | Camera board's four through-holes behind its USB-C socket: 5V, D−, D+, GND |

The schematic is [hardware/led-board/led-board.pdf](hardware/led-board/led-board.pdf). Ordering, soldering order and a power-on check are in [hardware/led-board/README.md](hardware/led-board/README.md).

## Software

Download the installer or the portable zip from [Releases](../../releases). The installer puts the app in `%LOCALAPPDATA%\Programs` and needs no administrator rights. The end-user guide, installed as "Read me", is [software/installer/README.txt](software/installer/README.txt).

To build it yourself, see [software/README.md](software/README.md).

### Updates

At start the app asks GitHub, in the background, for the latest release of this repository. If the release is newer than the running version, a banner offers to update. The update method depends on how the app was installed:

- Installed with the setup program: it opens the new `StereoHeadTracker-Setup-<ver>.exe` download in your browser. Close the app, then run the installer.
- Portable zip: it opens the new portable zip download. Unzip it over the old folder.
- Built from a git checkout: after you confirm, it runs `git pull --ff-only`. Then rebuild with `cargo build --release`.

The app never runs anything it downloads, and asks before every action. It sends nothing about you; when you are offline or GitHub limits requests, it says nothing. Settings > Program updates has the switch for the check at start and a "Check for updates" button.

For maintainers, the check only sees full releases: drafts and pre-releases are skipped. Each release needs a tag that is the version in `software/Cargo.toml` with a leading `v`, and the two files `build.ps1` makes as assets. The steps are in [software/README.md](software/README.md#releasing).

## Regenerating everything

| What | Command (from the repository root) |
|---|---|
| Mount STLs and drawings | `sh hardware/mount/build.sh` |
| LED board: schematic, board, checks, Gerbers, BOM | `sh hardware/led-board/build.sh` |
| The renders on this page | see [hardware/render/README.md](hardware/render/README.md) |
| The app, the DLLs and the installer | `powershell -ExecutionPolicy Bypass -File software\installer\build.ps1` |
| Hardware tests | `python -m pytest hardware/mount/tests hardware/led-board/tests` |

## Licence

[MIT](LICENSE), for the software and the hardware designs alike.

Some parts come from other projects under their own licences, listed in
[software/installer/licenses](software/installer/licenses/THIRD-PARTY-NOTICES.txt):
- the game output is ported from opentrack (ISC);
- the face models are Google's MediaPipe models (Apache-2.0).

TrackIR is a trademark of NaturalPoint, Inc., which does not endorse this project.
