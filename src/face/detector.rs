use super::{make_session, sigmoid, Provider};
use crate::capture::GrayImage;
use crate::imgproc::{crop_to_nchw, RotatedRect};
use anyhow::{Context, Result};
use ort::session::Session;
use ort::value::TensorRef;
use std::path::Path;

const N: usize = 128;

/// One detected face in image coordinates.
#[derive(Clone, Debug)]
pub struct Detection {
    pub score: f32,
    /// Box centre and size (pixels).
    pub cx: f32,
    pub cy: f32,
    pub w: f32,
    pub h: f32,
    /// Keypoints: subject's right eye, left eye, nose tip, mouth, right ear tragion, left ear tragion.
    pub keypoints: [(f32, f32); 6],
}

pub struct FaceDetector {
    session: Session,
    anchors: Vec<(f32, f32)>,
    input: Vec<f32>,
    pub score_threshold: f32,
}

/// SSD anchors for MediaPipe face_detection_short_range: strides [8, 16, 16, 16], fixed size.
/// Stride 8 -> 16x16 cells x 2 anchors; stride 16 (three layers merged) -> 8x8 cells x 6 anchors.
fn make_anchors() -> Vec<(f32, f32)> {
    let mut a = Vec::with_capacity(896);
    for (grid, per_cell) in [(16usize, 2usize), (8, 6)] {
        for y in 0..grid {
            for x in 0..grid {
                for _ in 0..per_cell {
                    a.push(((x as f32 + 0.5) / grid as f32, (y as f32 + 0.5) / grid as f32));
                }
            }
        }
    }
    a
}

fn iou(a: &Detection, b: &Detection) -> f32 {
    let (ax0, ay0, ax1, ay1) = (a.cx - a.w / 2.0, a.cy - a.h / 2.0, a.cx + a.w / 2.0, a.cy + a.h / 2.0);
    let (bx0, by0, bx1, by1) = (b.cx - b.w / 2.0, b.cy - b.h / 2.0, b.cx + b.w / 2.0, b.cy + b.h / 2.0);
    let iw = (ax1.min(bx1) - ax0.max(bx0)).max(0.0);
    let ih = (ay1.min(by1) - ay0.max(by0)).max(0.0);
    let inter = iw * ih;
    inter / (a.w * a.h + b.w * b.h - inter + 1e-6)
}

impl FaceDetector {
    pub fn new(model: &Path, provider: Provider) -> Result<Self> {
        Ok(FaceDetector {
            session: make_session(model, provider).with_context(|| format!("loading {}", model.display()))?,
            anchors: make_anchors(),
            input: vec![0.0; 3 * N * N],
            score_threshold: 0.5,
        })
    }

    /// Detect faces; returns detections sorted by score (weighted NMS applied).
    ///
    /// The short-range model wants the face to fill roughly 20–70 % of its input. A head 60–70 cm from a
    /// wide-angle lens is smaller than that, so if the whole frame finds nothing, overlapping square
    /// tiles are tried at two zoom levels. This only runs when (re)acquiring the face.
    pub fn detect(&mut self, img: &GrayImage) -> Result<Vec<Detection>> {
        let (w, h) = (img.width as f32, img.height as f32);
        let whole = RotatedRect { cx: w / 2.0, cy: h / 2.0, size: w.max(h), angle: 0.0 };
        let d = self.detect_in(img, &whole)?;
        if !d.is_empty() {
            return Ok(d);
        }
        let mut all = Vec::new();
        for frac in [1.0f32, 0.6] {
            let size = w.min(h) * frac;
            let nx = ((w - size) / (size * 0.5)).ceil().max(0.0) as usize + 1;
            let ny = ((h - size) / (size * 0.5)).ceil().max(0.0) as usize + 1;
            for j in 0..ny {
                for i in 0..nx {
                    let cx = if nx == 1 { w / 2.0 } else { size / 2.0 + i as f32 * (w - size) / (nx - 1) as f32 };
                    let cy = if ny == 1 { h / 2.0 } else { size / 2.0 + j as f32 * (h - size) / (ny - 1) as f32 };
                    all.extend(self.detect_in(img, &RotatedRect { cx, cy, size, angle: 0.0 })?);
                }
            }
            if !all.is_empty() {
                break;
            }
        }
        Ok(weighted_nms(all, 0.3))
    }

    /// Run the detector on one square region of the image.
    fn detect_in(&mut self, img: &GrayImage, rect: &RotatedRect) -> Result<Vec<Detection>> {
        let rect = *rect;
        crop_to_nchw(img, &rect, N, 2.0 / 255.0, -1.0, &mut self.input);
        let t = TensorRef::from_array_view(([1usize, 3, N, N], &self.input[..]))?;
        let out = self.session.run(ort::inputs!["input" => t])?;
        let (_, reg) = out["regressors"].try_extract_tensor::<f32>()?;
        let (_, sc) = out["scores"].try_extract_tensor::<f32>()?;

        let n = N as f32;
        let mut cands = Vec::new();
        for (i, &(ax, ay)) in self.anchors.iter().enumerate() {
            let score = sigmoid(sc[i]);
            if score < self.score_threshold {
                continue;
            }
            let r = &reg[i * 16..i * 16 + 16];
            let to_img = |x: f32, y: f32| rect.to_image(x * n, y * n, n);
            let (cx, cy) = to_img(r[0] / n + ax, r[1] / n + ay);
            let mut keypoints = [(0.0, 0.0); 6];
            for (k, kp) in keypoints.iter_mut().enumerate() {
                *kp = to_img(r[4 + 2 * k] / n + ax, r[5 + 2 * k] / n + ay);
            }
            let s = rect.size / n;
            cands.push(Detection { score, cx, cy, w: r[2] * s, h: r[3] * s, keypoints });
        }
        Ok(weighted_nms(cands, 0.3))
    }
}

/// MediaPipe-style weighted NMS: overlapping boxes are averaged, weighted by score.
fn weighted_nms(mut c: Vec<Detection>, thr: f32) -> Vec<Detection> {
    c.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap());
    let mut out = Vec::new();
    let mut used = vec![false; c.len()];
    for i in 0..c.len() {
        if used[i] {
            continue;
        }
        let mut acc = Detection { score: c[i].score, cx: 0.0, cy: 0.0, w: 0.0, h: 0.0, keypoints: [(0.0, 0.0); 6] };
        let mut wsum = 0.0;
        for j in i..c.len() {
            if used[j] || iou(&c[i], &c[j]) < thr {
                continue;
            }
            used[j] = true;
            let w = c[j].score;
            wsum += w;
            acc.cx += c[j].cx * w;
            acc.cy += c[j].cy * w;
            acc.w += c[j].w * w;
            acc.h += c[j].h * w;
            for k in 0..6 {
                acc.keypoints[k].0 += c[j].keypoints[k].0 * w;
                acc.keypoints[k].1 += c[j].keypoints[k].1 * w;
            }
        }
        acc.cx /= wsum;
        acc.cy /= wsum;
        acc.w /= wsum;
        acc.h /= wsum;
        for k in 0..6 {
            acc.keypoints[k].0 /= wsum;
            acc.keypoints[k].1 /= wsum;
        }
        out.push(acc);
    }
    out
}

impl Detection {
    /// MediaPipe detection -> landmark ROI: square, 1.5x the box, rotated so the eyes are level.
    pub fn roi(&self) -> RotatedRect {
        let (r, l) = (self.keypoints[0], self.keypoints[1]);
        let angle = (l.1 - r.1).atan2(l.0 - r.0);
        RotatedRect { cx: self.cx, cy: self.cy, size: self.w.max(self.h) * 1.5, angle }
    }
}
