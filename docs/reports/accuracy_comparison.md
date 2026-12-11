# Accuracy: stereo face tracking vs single camera + IR LEDs

All numbers are simulated. Nothing is measured on hardware yet. The method is a Monte Carlo of the pose maths:
- same OV9281 camera for every case, a 1280 px wide lens at 70° HFOV
- head about 66 cm from the monitor
- 60 mm stereo baseline

Pose is solved by minimising reprojection error, which is the best a given level of 2D noise allows.
Script: [tools/accuracy_sim.py](../../software/tools/accuracy_sim.py). Full output: [accuracy_sim_output.md](accuracy_sim_output.md).

There are two kinds of error:
- **Jitter (precision):** frame-to-frame noise while you hold still. You see it as a shaking view.
- **Cross-talk (systematic accuracy):** error that appears when you turn. For example, looking left also makes the view lean or zoom. Recenter doesn't remove it.

## Jitter per frame, before filtering (1σ, head facing camera)

| Method | X mm | Y mm | Z mm | yaw ° | pitch ° | roll ° |
|---|---|---|---|---|---|---|
| **Stereo face** (landmark noise 0.5–1 % of eye spacing) | 0.3–0.6 | 0.4–0.7 | 0.8–1.6 | 0.20–0.39 | 0.23–0.46 | 0.09–0.18 |
| Single camera face, same landmark noise, perfect 3D face model | 0.4–0.8 | 0.5–0.9 | 1.4–3.0 | 0.29–0.56 | 0.32–0.64 | 0.12–0.24 |
| Single camera + 3-LED clip (blob noise 0.05–0.15 px) | 0.05–0.15 | 0.07–0.20 | 0.5–1.3 | 0.04–0.12 | 0.04–0.10 | 0.04–0.11 |
| Single camera + 3-LED cap (blob noise 0.05–0.15 px) | 0.05–0.16 | 0.05–0.16 | 0.3–0.8 | 0.03–0.08 | 0.03–0.10 | 0.02–0.07 |

At 30° yaw the ranking stays the same. Stereo Z rises to 1.0–2.2 mm and the clip's yaw rises to 0.10–0.30°.

**Expected after the One-Euro filter while still:**
- For white noise, a 1 Hz cutoff at 120 fps cuts noise to about 0.16×. Landmark noise is partly correlated from frame to frame, so assume 0.15–0.3×.
- That puts stereo face rotation at roughly **0.03–0.14°** and Z at **0.1–0.5 mm**, well under the 0.5° target.
- LED tracking ends up around 0.01–0.03°.

## Cross-talk after Recenter (no noise; RMS over 200 random model errors)

| Method | at yaw 30° | at pitch 20° |
|---|---|---|
| **Stereo face**: uses your own face shape, measured over 1 s at Recenter | yaw 0.35°, X 0.5 mm, Z 1.3 mm | pitch 0.46°, Y 0.6 mm, Z 0.6 mm |
| Single camera face with a generic face model (yours differs by ±12 % depth, ±5 % size) | yaw **2.8°**, X 4 mm, Z **18 mm** | pitch **2.7°**, Y 3.8 mm, Z 7 mm |
| DIY LED clip, dimensions measured to ±2 mm | yaw **3.6°**, X 4 mm, Z 4 mm | pitch 1.2°, Z **11 mm** |
| DIY LED cap, dimensions measured to ±2 mm | yaw 1.2°, X 1.8 mm, Z **11 mm** | pitch 0.8°, Z 1.5 mm |

- A commercial TrackIR clip has exact factory geometry, so its model cross-talk is near zero.
- Every method also needs a pivot (head centre) offset. Getting that wrong adds translation when you rotate, equally for all methods.

## What this says

1. **LEDs are about 5–10× steadier per frame.** A bright LED blob can be located to about 1/20 px. A face landmark from a neural network wobbles by about 0.5–1 px. That gap is physics plus model, and stereo doesn't close it.
2. **Stereo beats a single-camera face tracker modestly on jitter:** about 1.4× on rotation and about 1.8× on Z.
3. **Stereo's big win is cross-talk.** A single camera has to assume a generic 3D face. Any mismatch with your face turns into about 3° of yaw error and about 2 cm of false zoom when you look 30° left. Stereo measures your actual face at Recenter, so that drops to about 0.35° and 1 mm. That also beats a DIY LED clip whose dimensions are measured by hand.
4. **Every axis after filtering:**
   - Stereo should meet the 0.5° target with margin: about 0.03–0.14° rotation and about 0.1–0.5 mm Z.
   - LEDs will be steadier still.
   - Whether you can feel the difference depends on your opentrack curve gain. 0.1° of head jitter at 3× gain is 0.3° of view wobble, noticeable when zoomed onto gauges.
   - A stronger filter trades jitter for lag at the start of a movement.
5. **Design consequence:** the simple "triangulate each landmark, then Kabsch" approach is about **10× worse** (1.9–3.5° yaw jitter). Stereo depth noise per point is large (about 5–10 mm at 60 mm baseline), and an unweighted fit lets it leak into rotation. Step 4 must therefore fit the 6DOF pose to the 2D landmarks in both images, or use a covariance-weighted fit. Plain Kabsch with RANSAC only for outlier rejection isn't enough.

## Software that closes the gap (simulated, 1280 px, raw per-frame 1σ)

| Pipeline | X mm | Y mm | Z mm | yaw ° | pitch ° | roll ° |
|---|---|---|---|---|---|---|
| Baseline: stereo, 12 landmarks, 1 % IOD noise | 0.54 | 0.70 | 1.65 | 0.38 | 0.48 | 0.18 |
| + flip test-time augmentation (run the model on the mirrored image too, then average) | 0.44 | 0.51 | 1.20 | 0.31 | 0.34 | 0.13 |
| 36 landmarks instead of 12 (best case, independent noise) | 0.40 | 0.47 | 0.96 | 0.26 | 0.31 | 0.11 |
| **Sub-pixel patch refinement**, 12 points at 0.15 px | 0.10 | 0.12 | 0.28 | 0.07 | 0.08 | 0.03 |
| **Sub-pixel patch refinement**, 36 points at 0.15 px | 0.07 | 0.09 | 0.17 | 0.05 | 0.06 | 0.02 |
| Sub-pixel patch refinement, 36 points at 0.08 px | 0.04 | 0.05 | 0.09 | 0.03 | 0.03 | 0.01 |
| *Reference: LED clip at 0.05 / 0.15 px* | *0.05 / 0.15* | *0.07 / 0.21* | *0.45 / 1.37* | *0.04 / 0.12* | *0.03 / 0.10* | *0.04 / 0.12* |

**The biggest lever: patch refinement.** The neural landmarks only find the face. Precision comes from classic image alignment:
- Take small patches around stable, textured spots: eye corners, nostrils, the brow ridge edge, the hairline, glasses frames.
- Align each patch to sub-pixel precision against the **Recenter keyframe** and across the left/right pair. Inverse-compositional Lucas-Kanade typically reaches 0.05–0.15 px on good texture.
- Align against the keyframe, not the previous frame, so there's no accumulated drift.
- Re-select patches when the head turns far from the keyframe.
- Patches that disagree with the landmarks are dropped, so the landmarks act as a guard.

With that layer, raw stereo face precision is about the same as a DIY LED clip. Z ends up better than any single camera, because stereo measures depth directly.

**Filtering on top:**
- An adaptive filter (One-Euro, or a constant-velocity Kalman filter with a "still" detector) smooths hard when the head is still and barely at all when it moves. Jitter only shows while holding still, so this gives smooth and responsive at once.
- At 120 fps there are twice as many samples per filter window as at 60 fps. That alone cuts filtered noise by about 1.4×.

**Risk:** at 850 nm, skin looks smoother than in visible light, because IR penetrates and scatters. That reduces patch texture on cheeks. Eye corners, nostrils, brows and hair edges stay sharp. Build step 2 should measure patch-alignment noise on real IR frames alongside landmark noise.

## Not modelled (measured in build steps 2 and 4)

- Real landmark noise on 850 nm IR mono frames. The 0.5–1 % range is an assumption, and this is the step 2 go/no-go.
- Landmark "sliding":
  - Models re-estimate the cheek and temple points as your expression and head angle change. That's a systematic error the sim treats as zero.
  - Eye corners and the nose bridge are the most stable points.
  - This is the main risk to the cross-talk numbers above.
- Lower resolution (640 px per lens). The face covers fewer pixels, so landmark noise probably rises. Needs measuring.
- Glasses glare, IR shadows, and LED or face occlusion at large yaw. LED clips lose a point at about ±60°; face trackers at about ±60–70°.
- opentrack's NeuralNet tracker regresses pose directly rather than fitting landmarks. The "single camera face" row is an idealised stand-in. The real comparison is the side-by-side test in step 4.
