# Build step 2: landmark quality test

**Status:** the tool is built and checked on synthetic data. The go/no-go on real 850 nm IR frames waits for the camera.

## What was built

- **Models:** MediaPipe BlazeFace short-range detector plus the Face Landmarker v2 mesh (478 points), both Apache-2.0.
  The ONNX files were checked against Google's original TFLite models: maximum output difference 3.2e-4, at float16 rounding level.
  See [models/README.md](../../software/models/README.md).
- **Inference:** ONNX Runtime 1.31 through the `ort` crate. DirectML runs on the GPU; any DX12 GPU works, and it ships as one DLL.
  CPU is the fallback.
  - Both lenses go through the landmark model in one batched call.
  - After the first frame, the detector only runs to re-acquire a lost face.
  - Grey frames are copied into all three colour channels.
- **Detector tiling:** the short-range detector couldn't see a face as small as yours will be (about 16 % of frame width at 66 cm).
  If the whole-frame pass finds nothing, the detector now retries on overlapping square tiles at two zoom levels.
- **Patch alignment** ([src/align.rs](../../software/src/align.rs)): inverse-compositional Lucas-Kanade with zero-mean normalisation, so it ignores brightness and contrast changes.
  Unit tests recover a known 1.37 / −0.62 px shift to better than 0.05 px.
- **Test tool:** `landmark_test`.
  - **Sources:** a photo turned into a still sequence with added sensor noise, a folder of saved frames, or the live stereo camera.
  - **Measures:**
    - jitter per landmark, raw and after removing common head micro-motion
    - patch-alignment jitter at the same points
    - stereo disparity noise
    - inference time on CPU and DirectML
  - **Output:** overlay images.

## Results on synthetic data (Google's MediaPipe sample portrait)

The head is perfectly still, so the only jitter source is added sensor noise. That makes these numbers a **lower bound**.
Real video adds micro-motion, lighting changes and real IR skin appearance.
IOD is the outer-eye-corner distance: about 87 px is the expected face size at 1280 px per lens, about 43 px at 640 px.

| Case | IOD px | Landmark jitter, rigid set (residual) | Patch jitter at the same points | Patch gain |
|---|---|---|---|---|
| luma, σ 2 noise | 87 | 0.086 px (0.10 % IOD) | 0.012 px | 9× |
| luma, σ 6 noise (dark pit, high gain) | 87 | 0.136 px (0.16 %) | 0.064 px | 3× |
| luma, σ 2 | 43 | 0.040 px (0.09 %) | 0.015 px | 4× |
| luma, σ 6 | 43 | 0.091 px (0.21 %) | 0.049 px | 2× |
| red channel (crude near-IR stand-in), σ 2 | 88 | 0.075 px (0.08 %) | 0.011 px | 10× |
| red channel, σ 6 | 44 | 0.083 px (0.19 %) | 0.045 px | 2.5× |
| **stereo pair, σ 3** | 87 | L 0.135 / R 0.131 px | L 0.022 / R 0.020 px | 6–7× |

- **Stereo disparity noise:** 0.175 px with landmarks, **0.029 px with patch alignment**.
- **What disparity noise means for depth:** at 66 cm with a 60 mm baseline, every 0.1 px of disparity noise is about 0.8 mm of depth noise per point.

### Timing (RTX 3090 for DirectML, CPU for the rest)

| Stage | Time |
|---|---|
| Landmarks, both views batched, DirectML | 2.9 ms mean / 3.4 ms p99 |
| Landmarks, both views batched, CPU | 5.0 ms mean / 5.7 ms p99 |
| Landmarks, one view, DirectML / CPU | 2.6 / 3.2 ms |
| Detector, whole frame / with tiling (only when acquiring the face) | 1 ms / 7.5 ms |
| Patch alignment, 10 patches, one view | 0.04–0.19 ms |

That leaves plenty of room in a 20 ms end-to-end budget at 120 fps (8.3 ms per frame).

## What this does and doesn't show

- **Shown:** the pipeline works end to end on grey images. The detector and landmarks are correct (see overlays), and it's fast enough.
  Sensor-noise jitter is well below the 0.5–1 % IOD the pose simulation assumed. Patch alignment beats the landmarks by 2–10×.
- **Not shown:** behaviour on **real 850 nm IR frames**. The "red channel" stand-in is only a hint, not a substitute.
  Real video also adds landmark flicker from frame to frame that a static photo can't show.
  That's the real go/no-go, and it needs the camera.

## Running the real test once the camera arrives

Sit about 65 cm away, look at the screen and hold still for a few seconds:

```powershell
cd software; .\target\release\landmark_test.exe --camera --frames 240 --save-frames --provider both
```

That writes `docs\reports\landmark_test\camera\report.md`, overlays for both lenses, and the raw frames.
The frames can be replayed later with `--frames-dir`, for example with and without the IR floodlight or filter.

**Go / no-go thresholds**, set by the pose simulation:
- **Go:** rigid-landmark residual jitter at or below about 1 % IOD in both views, with the face found in every frame. Patch alignment holding ZNCC above 0.9.
- **Rethink lighting or the filter choice:** above 1 % IOD, or a face that's regularly lost.
