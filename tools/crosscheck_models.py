"""Verify the third-party ONNX models produce the same outputs as Google's official TFLite models."""
import sys
import numpy as np, onnxruntime as ort
from PIL import Image
from ai_edge_litert.interpreter import Interpreter
d = "testdata/downloads/"
img = Image.open(d + "portrait.jpg").convert("RGB")
print("portrait", img.size)

def tfl(path, x):
    it = Interpreter(model_path=path); it.allocate_tensors()
    it.set_tensor(it.get_input_details()[0]["index"], x); it.invoke()
    return [it.get_tensor(o["index"]) for o in it.get_output_details()]

def onx(path, x):
    s = ort.InferenceSession(path, providers=["CPUExecutionProvider"])
    return s.run(None, {s.get_inputs()[0].name: x})

def report(name, a, b):
    a = np.asarray(a, np.float64).ravel(); b = np.asarray(b, np.float64).ravel()
    print(f"  {name}: max|diff| {np.abs(a-b).max():.3g}  (range of values {a.min():.3g}..{a.max():.3g})")

rng = np.random.default_rng(0)
for label, x01 in [("portrait", None), ("random noise", None)]:
    if label == "portrait":
        det = np.asarray(img.resize((128, 128)), np.float32) / 255.0
        w, h = img.size; s = min(w, h)
        crop = img.crop(((w - s) // 2, (h - s) // 2 - s // 8, (w + s) // 2, (h + s) // 2 - s // 8)).resize((256, 256))
        lm = np.asarray(crop, np.float32) / 255.0
    else:
        det = rng.random((128, 128, 3), np.float32); lm = rng.random((256, 256, 3), np.float32)
    print(label)
    # detector expects [-1, 1] in MediaPipe; feed the identical tensor to both
    xd = (det * 2 - 1)[None]
    t = tfl(d + "tflite/face_detector.tflite", xd)
    o = onx(d + "face_detection_short_range.onnx", np.ascontiguousarray(xd.transpose(0, 3, 1, 2)))
    report("detector regressors", t[0], o[0]); report("detector scores", t[1], o[1])
    # also try ONNX with [0,1] input in case normalisation is baked in
    o01 = onx(d + "face_detection_short_range.onnx", np.ascontiguousarray(det[None].transpose(0, 3, 1, 2)))
    report("detector scores if ONNX fed [0,1]", t[1], o01[1])
    xl = lm[None]
    t = tfl(d + "tflite/face_landmarks_detector.tflite", xl)
    o = onx(d + "face_landmarker_Nx3x256x256.onnx", np.ascontiguousarray(xl.transpose(0, 3, 1, 2)))
    report("landmarks", t[0], o[0]); report("face score (tflite Identity_1 vs onnx score)", t[1], o[1])
    print("  tflite Identity_2:", t[2].ravel(), " onnx score:", o[1].ravel())
