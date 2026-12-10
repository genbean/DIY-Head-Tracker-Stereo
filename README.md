# Stereo Head Tracker

Marker-less 6DOF head tracking for flight sims. It uses the SVPRO / MMlove dual OV9281 stereo
USB camera (2560×800 side-by-side MJPG, about 64 mm baseline) and sends the pose to opentrack over UDP.
It is a single Windows program with a GUI: capture, stereo calibration, face landmarks, pose,
smoothing, output and recenter hotkey. There is no command-line workflow.

End-user instructions are in [installer/README.txt](installer/README.txt). That file is installed
as "Read me".

## How it works

1. **Capture** (Media Foundation): the camera picks the side-by-side mode automatically, and only the latest frame is kept.
2. **Face landmarks**: MediaPipe face detector plus the 478-point Face Landmarker, run through ONNX
   Runtime (`ort`) on DirectML, falling back to CPU. Each lens is processed separately.
3. **Rigid points only**: eye corners, nose bridge and tip, cheekbones, lower forehead.
   The mouth, jaw, brows and eyelids are never used. Ten of the points are refined with stereo patch alignment.
4. **Reference model**: Recenter averages about 45 frames of triangulated points into a head model.
   The pivot is 95 mm behind the face.
5. **Pose**: robust Gauss–Newton on the reprojection error in **both** lenses, using the calibrated
   intrinsics and the measured baseline (not naive triangulate + Kabsch, which is about 10× noisier).
6. **One-Euro filter** on each axis, then **UDP to opentrack**: 127.0.0.1:4242, six little-endian f64
   values: X, Y, Z in cm, then yaw, pitch, roll in degrees.

Axes: X+ right, Y+ up, Z+ back. Yaw+ turns left, pitch+ looks up, roll+ tilts left.

## Building

Requirements: Rust (MSVC toolchain), Visual Studio 2022 Build Tools, Inno Setup 6.

```powershell
cargo build --release --bin StereoHeadTracker
```

```powershell
powershell -ExecutionPolicy Bypass -File installer\build.ps1
```

`build.ps1` does the following:
- Builds the program.
- Stages the exe, DirectML.dll, the app-local VC++ runtime, the models (checked against
  `models/SHA256SUMS`), the printable boards, the licences and the readme into `dist\stage`.
- Writes two files:
  - `dist\StereoHeadTracker-Setup-<ver>.exe`: per-user install to `%LOCALAPPDATA%\Programs`, no administrator rights.
  - `dist\StereoHeadTracker-<ver>-portable.zip`.

Settings, calibration and the log are kept in `%APPDATA%\StereoHeadTracker`.

## Tests and tools

| | |
|---|---|
| `cargo test --release --lib` | Unit tests: geometry, LM, checkerboard detector, stereo calibration recovery, pose jitter, UDP packet |
| `cargo run --release --bin make_testdata` | Renders a synthetic stereo board sequence and a 3D face sequence with ground truth into `testdata/synthetic` |
| `cargo run --release --bin e2e_test` | Headless end to end test: calibration wizard, then tracking, then UDP. Writes [reports/e2e_synthetic.md](reports/e2e_synthetic.md) |
| `pose_check FRAMES_DIR CAL.json [--truth csv]` | Offline pose check on recorded frame pairs |
| `make_boards OUT_DIR` | Writes the printable A4 and Letter PDFs and a 300 dpi PNG checkerboard |

The GUI can replay a folder of `left_*.png` / `right_*.png` pairs: Settings > Camera > Source.

## Status

Tested only on synthetic data (see the e2e report):
- Calibration: 0.115 px RMS; baseline within 0.03 mm.
- Tracking a turning 3D face:
  - Yaw RMS error about 0.9°.
  - Still jitter about 0.06° after filtering.
  - Landmarks 5–11 ms per frame on DirectML.
  - About 6 ms from frame arrival to UDP send at 120 fps.

**Not yet tested with the real camera.** Still to check:
- How the model handles real faces under 850 nm IR.
- Real latency and jitter.
- A side-by-side comparison with opentrack's NeuralNet tracker.
