use super::{make_session, regions, sigmoid, Provider};
use crate::capture::GrayImage;
use crate::imgproc::{crop_to_nchw, stretch_contrast, RotatedRect};
use anyhow::{Context, Result};
use ort::session::Session;
use ort::value::TensorRef;
use std::path::Path;

const N: usize = 256;
pub const NUM_LANDMARKS: usize = 478;

#[derive(Clone, Debug)]
pub struct LandmarkResult {
    /// Face-presence probability from the landmark model.
    pub presence: f32,
    /// 478 points: x, y in image pixels; z relative depth in image-pixel scale (negative = toward camera).
    pub points: Vec<[f32; 3]>,
    /// The crop the model saw.
    pub roi: RotatedRect,
}

impl LandmarkResult {
    pub fn xy(&self, i: usize) -> (f32, f32) {
        (self.points[i][0], self.points[i][1])
    }

    pub fn iod(&self) -> f32 {
        let (a, b) = regions::OUTER_EYE_CORNERS;
        let (p, q) = (self.xy(a), self.xy(b));
        ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt()
    }

    /// ROI for the next frame from these landmarks (MediaPipe's landmarks-to-ROI: 1.5x square, eye-levelled).
    pub fn next_roi(&self) -> RotatedRect {
        let (r, l) = (self.xy(33), self.xy(263));
        let angle = (l.1 - r.1).atan2(l.0 - r.0);
        // bounding box of all face points in the eye-aligned frame
        let (s, c) = angle.sin_cos();
        let (mut a0, mut a1, mut b0, mut b1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for p in &self.points[..468] {
            let a = p[0] * c + p[1] * s;
            let b = -p[0] * s + p[1] * c;
            a0 = a0.min(a);
            a1 = a1.max(a);
            b0 = b0.min(b);
            b1 = b1.max(b);
        }
        let (am, bm) = ((a0 + a1) / 2.0, (b0 + b1) / 2.0);
        RotatedRect { cx: am * c - bm * s, cy: am * s + bm * c, size: (a1 - a0).max(b1 - b0) * 1.5, angle }
    }
}

pub struct FaceLandmarker {
    session: Session,
    input: Vec<f32>,
    /// Stretch each crop's contrast before the model sees it (`imgproc::stretch_contrast`).
    pub stretch: bool,
}

impl FaceLandmarker {
    pub fn new(model: &Path, provider: Provider) -> Result<Self> {
        Ok(FaceLandmarker {
            session: make_session(model, provider).with_context(|| format!("loading {}", model.display()))?,
            input: Vec::new(),
            stretch: true,
        })
    }

    /// Run the landmark model on one crop per image (batched in one inference call).
    pub fn run(&mut self, jobs: &[(&GrayImage, RotatedRect)]) -> Result<Vec<LandmarkResult>> {
        let b = jobs.len();
        if b == 0 {
            return Ok(Vec::new());
        }
        let per = 3 * N * N;
        self.input.resize(b * per, 0.0);
        for (k, (img, roi)) in jobs.iter().enumerate() {
            crop_to_nchw(img, roi, N, 1.0 / 255.0, 0.0, &mut self.input[k * per..(k + 1) * per]);
            if self.stretch {
                stretch_contrast(&mut self.input[k * per..(k + 1) * per], N);
            }
        }
        let t = TensorRef::from_array_view(([b, 3, N, N], &self.input[..]))?;
        let out = self.session.run(ort::inputs!["input" => t])?;
        let (_, lm) = out["landmarks"].try_extract_tensor::<f32>()?;
        let (_, sc) = out["score"].try_extract_tensor::<f32>()?;
        let n = N as f32;
        let mut res = Vec::with_capacity(b);
        for (k, (_, roi)) in jobs.iter().enumerate() {
            let zs = roi.size / n;
            let points = (0..NUM_LANDMARKS)
                .map(|i| {
                    let o = (k * NUM_LANDMARKS + i) * 3;
                    let (x, y) = roi.to_image(lm[o], lm[o + 1], n);
                    [x, y, lm[o + 2] * zs]
                })
                .collect();
            res.push(LandmarkResult { presence: sigmoid(sc[k]), points, roi: *roi });
        }
        Ok(res)
    }
}
