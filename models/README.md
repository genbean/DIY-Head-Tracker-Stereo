# Face models

| File | What | Input | Output |
|---|---|---|---|
| `face_detection_short_range.onnx` | MediaPipe BlazeFace short-range detector, for faces within ~2 m | `input` 1×3×128×128, RGB in [-1, 1] | `regressors` N×896×16, `scores` N×896×1 (logits) |
| `face_landmarker_Nx3x256x256.onnx` | MediaPipe Face Landmarker v2 mesh, 478 points (468 face + 10 iris) | `input` N×3×256×256, RGB in [0, 1] | `landmarks` N×478×3 (x, y in crop pixels, z relative), `score` N×1 (face-presence logit) |

## Provenance and licence

- **Original models:** Google MediaPipe Face Landmarker, `face_landmarker.task` (float16, "latest"),
  from `storage.googleapis.com/mediapipe-models`. Licensed **Apache-2.0** by Google.
- **ONNX conversion:** GitHub `yakhyo/mediapipe-face-mesh-onnx`, release `weights`. Apache-2.0.
- **Verified 2026-12-07** with [tools/crosscheck_models.py](../tools/crosscheck_models.py).
  - Fed identical tensors to Google's original TFLite models (run with LiteRT) and to these ONNX files.
  - Maximum output difference was 3.2e-4, at float16 rounding level, on both a real photo and random noise.
  - The ONNX graphs are equivalent to Google's models.
- **Checksums:** in `SHA256SUMS`.

Apache-2.0 allows redistributing these files next to the .exe. Ship this README and the Apache-2.0 licence text with them.

## Landmarks used for pose

Defined in `src/face/regions.rs`:
- **Used:** eye corners, nose bridge and dorsum, nose tip, alae, cheekbones, glabella and the lower forehead.
- **Excluded:** lips, jaw and face contour, eyebrows, eyelids and irises. These move when you talk, squint or blink, or slide with head angle.
