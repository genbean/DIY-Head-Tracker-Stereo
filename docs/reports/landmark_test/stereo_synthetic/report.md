# Landmark quality test: stereo_synthetic

Replayed 60 saved synthetic stereo frames (MediaPipe's sample portrait, rendered for both lenses).

Image size 1280x800 per view. Models in `models`.

## Inference time

| provider | first-frame detector ms | landmark ms per frame (2 views batched) mean / p99 | re-detections |
|---|---|---|---|
| Cpu | 7.54 | 4.96 / 5.72 | 0 |
| DirectMl | 7.33 | 2.87 / 3.37 | 0 |

## Landmark jitter (head still)

Jitter = per-axis 1σ position noise over the sequence. **Residual** removes any common 2D motion (similarity transform fitted on the rigid points), which is what's left as noise if the head moved slightly. %IOD = relative to the outer-eye-corner distance. The pose simulation assumed 0.5–1 %IOD.

| view | frames with face | IOD px | min presence | rigid raw px (%IOD) | rigid residual px (%IOD) | rigid residual max px | all 468 residual px |
|---|---|---|---|---|---|---|---|
| left | 60 / 60 | 87.3 | 1.000 | 0.186 (0.21 %) | 0.135 (0.15 %) | 0.208 | 0.174 |
| right | 60 / 60 | 87.3 | 1.000 | 0.179 (0.20 %) | 0.131 (0.15 %) | 0.225 | 0.178 |

## Patch alignment vs landmarks at the same points

Templates are cut from the first frame and aligned to sub-pixel in every frame (ZNCC Lucas-Kanade). This is the precision layer planned for step 4.

| view | point | landmark jitter px | patch jitter px | improvement |
|---|---|---|---|---|
| left | 33 | 0.161 | 0.010 | 16.4× |
| left | 133 | 0.078 | 0.009 | 8.3× |
| left | 362 | 0.113 | 0.011 | 10.4× |
| left | 263 | 0.145 | 0.011 | 12.8× |
| left | 64 | 0.146 | 0.015 | 9.8× |
| left | 294 | 0.186 | 0.015 | 12.5× |
| left | 98 | 0.141 | 0.014 | 9.8× |
| left | 327 | 0.181 | 0.019 | 9.7× |
| left | 4 | 0.188 | 0.057 | 3.3× |
| left | 168 | 0.172 | 0.054 | 3.2× |
| left | **mean** | **0.151** | **0.022** | **7.0×** |

Minimum ZNCC 0.967; patch alignment 0.11 ms per frame for 10 patches.

| right | 33 | 0.204 | 0.008 | 26.4× |
| right | 133 | 0.106 | 0.011 | 9.3× |
| right | 362 | 0.114 | 0.010 | 10.9× |
| right | 263 | 0.132 | 0.011 | 11.7× |
| right | 64 | 0.142 | 0.015 | 9.7× |
| right | 294 | 0.171 | 0.016 | 11.0× |
| right | 98 | 0.137 | 0.016 | 8.3× |
| right | 327 | 0.162 | 0.019 | 8.5× |
| right | 4 | 0.168 | 0.051 | 3.3× |
| right | 168 | 0.167 | 0.041 | 4.0× |
| right | **mean** | **0.150** | **0.020** | **7.6×** |

Minimum ZNCC 0.980; patch alignment 0.10 ms per frame for 10 patches.

## Stereo disparity noise

Std dev over frames of (x_left − x_right) for the same point. This is what turns into depth noise: σ_Z ≈ Z² / (f·B) · σ_disparity.

| method | mean disparity σ px |
|---|---|
| landmarks (rigid set) | 0.175 |
| patch alignment | 0.029 |

## Overlays

`landmark_test` also writes an overlay of the first frame for each lens: green = rigid points used for pose, yellow boxes = alignment patches, red = mobile points (lips, lids, brows; excluded), grey = other mesh points. They aren't kept in the repository because the test image is a photo of a real person.

