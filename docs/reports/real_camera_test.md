# Real camera test (SVPRO dual OV9281)

This is the first run of the PC app against the real camera: an SVPRO "3D Global Shutter Camera", USB `vid_32e4 pid_9282`. It was plugged straight into the PC. The IR LEDs haven't arrived, so everything here is in room light. Repeat the exposure table and the face tests once the LED board is fitted.

Nobody sat in front of the camera, so this covers capture, decode, camera controls, lens geometry and the app's start-up path. It does not cover face tracking accuracy. The steps that need a person or the printed board are listed at the end.

All numbers come from `camprobe` ([camera_modes.md](camera_modes.md)), the GUI started with the live camera (`STEREO_HT_SHOTS`, scratch `STEREO_HT_DATA`, game output off), `landmark_test`, and `pose_check` on the synthetic face sequence.

## What the camera does

| | Measured |
|---|---|
| Devices | One device, 73 modes. Every MJPG mode is also offered as NV12 (decoded by the Windows frame server). YUY2 runs only up to 25 fps. |
| Full sensor | 2560x800 side by side, 1280x800 per lens. **2560x720 is a centre crop of it, not a scaled copy.** |
| Delivered rate | 115–119 fps in every "120 fps" mode. The "210 fps" 640x240 mode also gives only 117 fps. |
| Frame timing | Frames arrive **in pairs**: timestamp interval p5 ≈ 0 ms, p50 16.0 ms. Arrival interval p5 1–2 ms, p50 13–15 ms. No byte-identical repeats, so these are 2 real frames every 16 ms. Lower-rate modes are quantised to 16 ms too. `timeBeginPeriod(1)` made no difference. |
| Driver timestamps | No `DeviceReferenceSystemTime`, so driver→app latency can't be measured. |
| Decode, 2560x800 to luma | MJPG 2.0–2.2 ms mean (p99 2.7–2.9 ms). NV12 0.08 ms. |
| Controls | Exposure −13…0, default −6, auto-capable. Gain 0–255, default 100, manual only. Brightness, Contrast, Gamma and Sharpness are also exposed. |
| Controls persist | **The camera keeps a manual exposure after the program that set it closes**, so the next program inherits it. |

### Exposure (MJPG 2560x800, gain 100, room light, no IR)

| exposure | fps | mean luma L / R |
|---|---|---|
| −13 … −5 | 118 | 14–16 (black level ≈ 16) |
| −4 | 118 | 17 / 16 |
| −3 | 118 | 18 / 17 |
| −2 | 97 | 21 / 19 |
| −1 | 49 | 27 / 24 |
| 0 | 30 | 34 / 31 |
| auto | 115–116 | 45–59 |

−3 is the longest manual exposure that keeps 120 fps. Auto exposure stays near 116 fps and is much brighter than any manual setting that keeps the frame rate, so **auto is the right default**.

### Lens geometry

Matching textured points between the two halves (new `align::lens_offset`, 13–20 points per pair, about 40 ms):
- Disparity x_left − x_right is +34 to +43 px, and 100 % of the matches are positive. **The left half is the left lens**, so no swap is needed.
- **The right image sits +31.6 to +32.0 px lower than the left** in every run, at room depth. The two sensors are mounted out of line.

The uncalibrated (nominal) rig assumes level lenses, so it couldn't triangulate at all with this camera. At 60 cm a 32 px row error makes the left and right rays miss each other by about 20 mm, against the 8 mm limit Recenter uses. Proper calibration fixes this, but the app should work before the board is printed.

## Fixes

| Problem found | Fix | Test |
|---|---|---|
| The app picked **MJPG 2560x720 @120**, a crop that loses 80 rows. `choose_mode`'s tie-break preferred width only. | Tie-break on pixel count, then MJPG. It now picks **MJPG 2560x800 @120**. The same bug in `landmark_test --camera` now uses `choose_mode`. | `source::tests::picks_full_sensor_mjpg_120_on_svpro` (the camera's real mode list), `more_rows_win_regardless_of_mode_order` |
| Exposure/gain left on auto were never written, so the app inherited whatever the last program left (e.g. a black −9 from a test). Unticking Manual didn't put auto back. | `source::startup_control`: at every start, and when Manual is unticked, set auto (or the default for gain, which has no auto). Settings text explains it and gives the exposure/fps table. `camprobe` restores the controls on exit. | `startup_controls_restore_auto_or_default`, `startup_controls_apply_saved_manual_values` |
| The nominal rig couldn't track at all with the 32 px vertical lens offset. | The pipeline measures the lens offset from live frames (every 2 s, up to 15 tries, needs ≥ 12 matches all one sign) while no calibration fits. It shifts the nominal right lens's `cy` by it, and the status line says so. If the halves look swapped it says to tick Swap left / right. | `align::tests::lens_offset_finds_disparity_and_vertical_offset`, `calib::tests::nominal_rig_with_vertical_offset_triangulates_misaligned_lenses` |
| The lens order (Swap left / right) had to be ticked by hand when a camera sends its halves the other way round. | Automatic. At start (before calibrating), a clearly negative disparity swaps the halves and restarts the camera, at most once a run. If calibration finds the right lens on the left, it solves again with the captures exchanged and swaps the halves. Either way the GUI saves the setting. Checked live: started with Swap wrongly ticked, the app found 0 % positive disparity at 3 s, swapped, re-measured +34.8 px (100 % positive) and saved the setting. | `pipeline::tests::lens_order_is_decided_only_when_clear`, `calibration_puts_swapped_halves_right_by_itself` |
| Paired frame delivery made the One-Euro filter's dt alternate between ~0 and ~16 ms, so it smoothed less when still. | dt is now frames elapsed (from the sequence number) × the measured frame period, not the arrival gap. | `pipeline::tests::filter_dt_counts_frames_not_arrival_gaps`, `paired_delivery_is_smoothed_like_steady_delivery` |

Effect of the last fix, in a simulation of the app's filter on a noisy pose:

| | turning, RMS error | still, RMS jitter |
|---|---|---|
| steady 120 fps | 1.076 | 0.0057 |
| paired, dt from arrival (before) | 1.138 | 0.0075 (+32 %) |
| paired, dt from frame count (after) | 1.076 | 0.0057 |

### Nominal rig with a misaligned camera (synthetic face, 180 frames)

`pose_check --nominal`, right images shifted 32 px down to copy the real camera:

| rig | frames tracked | reprojection rms | yaw RMS error | pitch RMS error |
|---|---|---|---|---|
| nominal, no lens correction | 0 (5 failed Recenters) | | | |
| nominal + measured offset | 145 / 145 | 0.88 px | 1.08° | 1.12° |
| nominal, lenses not shifted | 145 / 145 | 0.88 px | 1.09° | 1.13° |
| true calibration | 145 / 145 | 0.86 px | 0.92° | 1.26° |

With the offset allowed for, the nominal rig is as good as it is on a perfect camera.

The end-to-end synthetic test still passes after the changes ([e2e_synthetic.md](e2e_synthetic.md)): calibration 0.115 px, yaw 0.73° RMS, still jitter 0.057°, landmarks 10.9 ms, frame to UDP 11.7 ms. The yaw error varies between runs (0.73–1.03° over the last four), because which replayed frames get processed depends on timing.

## The app with the live camera

- Starts the camera in MJPG 2560x800 @120 and shows 115 fps.
- Measured the lens offset on its third try. The status line reads "Measured lens offset: right image +32 px vertically (allowed for)".
- With no face in view the processed rate is **19 fps**. The face detector then takes about 52 ms because it searches 19 tiles in each view. This is by design: it drops to the landmark tracker's rate once a face is found. It does show the processed rate falls while searching.
- The exposure slider reads 0 while on auto.
- On exit the log sometimes shows `landmarks: onnxruntime::TensorTypeBase::GetElementType is not implemented`. This is a shutdown race in the landmark thread and is harmless.

`landmark_test --camera` on 240 frames of the ceiling (DirectML): no face was accepted. In a few frames the landmarker latched onto a dark round object in the right view only. Tracking needs a face in both views, so this is harmless. The right lens's view has a bright patch along its right edge, which looks like something close to the lens (the mount or a cable).

## Calibration on every user's camera

Each camera built will differ: lens spacing, focus, how level the two sensors sit, and possibly the lens order. A user can do all of it in the app, whenever they want, with no tools:

| What | How |
|---|---|
| Video mode | Automatic: the full-sensor 120 fps mode. |
| Exposure and gain | Automatic exposure and default gain, set at every start. Manual values in Settings > Camera if wanted. |
| Lens order | Automatic, at start and during calibration (above). |
| Lens alignment before calibrating | Automatic: the vertical offset is measured from the live image and allowed for. Tracking works straight away, just less accurately. |
| Full stereo calibration | Calibration tab, any time, in four steps (below). The only manual step is the optional ruler check of the printed square size, which scales distances (x/y/z), not angles. |
| Recenter | The Recenter button or hotkey. |

### The calibration wizard

Each step says what the user does ("You:") and what the app is doing ("App:"). Finished steps fold away to a one-line summary. A large instruction above the pictures always says what to do next.

1. **Print the board.** Opens the A4 or Letter PDF.
2. **Capture board poses.** The app looks for the board in both lenses on every frame and says what is wrong, for example:
   - only one lens sees the whole board;
   - the board is too far away;
   - this position is already captured.

   It captures a pose when the board is held still somewhere new. A checklist of 15 positions and angles tracks coverage: 9 parts of the picture, the board turned with each of its 4 sides nearer, and near and far. The next part of the picture to fill is outlined on the left image, and the instruction names it ("move the board so it shows in the top-left corner of the picture").
3. **Calibrate.** Solves, then grades the result Excellent / Good / Usable / Poor. The grade is the weakest of:
   - the fit (under 0.25 px is excellent);
   - the number of poses used;
   - lens spacing against the expected 64 mm, which catches a wrong square size;
   - lens order.

   Coverage can hold the grade at Good, but it can't fail a calibration on its own: it predicts accuracy rather than measuring it.
4. **Check and save.** A live check measures the board with the calibration on views the solver never saw. The left and right sight lines to each corner should meet, and the squares should come out at their printed size. This works on any calibration, so it also shows how far off the uncalibrated guess is.

On the synthetic board sequence (`e2e_test`):

| | Sight lines meet within | Square size | Live grade |
|---|---|---|---|
| Uncalibrated guess | 1.7–2.2 mm | −9.5 to −14.5 % | Poor |
| New calibration | 0.06–0.09 mm | +0.2 % | Excellent |

The solve was graded Good there: the replayed poses cover only 5 of the 15 checklist items.

### After calibration, during use

The stereo calibration doesn't change once it is saved. What runs continuously during use:
- the camera's own auto exposure;
- the One-Euro filter;
- the robust pose solver, which ignores landmarks that disagree.

The lens offset measurement only runs while there is no calibration. If the mount is knocked or a lens shifts, the calibration no longer matches. Today the only sign is a larger "Pose RMS" on the Tracking tab; the fix is to run the wizard again.

## What still needs you

Run these from `software\` (release builds) in this order. Each takes a few minutes.

1. **Real landmark and pose noise.** Sit 60–70 cm from the camera, facing it, and keep your head still:
   ```
   cargo run --release --bin landmark_test -- --camera --frames 240 --save-frames --provider dml --label real_still
   ```
   Then run the pose check on the saved frames, uncalibrated for now:
   ```
   cargo run --release --bin pose_check -- ..\docs\reports\landmark_test\real_still\frames --nominal --quiet
   ```
   Then in the GUI press Recenter, open the Jitter test and sit still for it.
2. **Calibration.** Print the board (Calibration tab > Open A4 / Letter PDF, at 100 %), fix it to something flat, and follow the Calibration tab's four steps. Note the grade and the live check numbers. Afterwards repeat the pose check with the saved calibration file in place of `--nominal`.
3. **Sensor sync.** Wave a hand quickly across both lenses and record it (`camprobe --record 120 --record-dir <dir>`). The hand should be at the same height in each left/right pair. If the two lenses expose at different times, fast head turns will triangulate badly.
4. **IR, once the LEDs arrive.** Repeat `camprobe --sweep` and steps 1 and 3 with the LED board fitted, in the dark and in room light. The exposure and fps table above will change.

## Tool changes

- `camprobe`: `--only`, `--exposure`, `--gain`, `--sweep` (exposure table), `--record N --record-dir DIR` (left_/right_ PNG pairs). It also reports the app's mode pick, interval percentiles (timestamp and arrival), repeated frames and lens order.
- `pose_check`: `--nominal` (the app's uncalibrated rig plus the measured lens offset; `--no-lens` turns the offset off), `--shift-right-dy N`, `--quiet`. It also applies the app's 8 px rms gate, counts lost frames and failed Recenters, and has the `--truth` yaw sign fixed.
- `camprobe`'s sample frames go to `docs/reports/frames/` and recordings to `docs/reports/recording/`. Both are now gitignored, because they show whatever the camera sees.
