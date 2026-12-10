//! Per-view face tracking: detect once, then drive the landmark crop from the previous frame's
//! landmarks (as MediaPipe does). Re-detects when the face-presence score drops.

use super::{FaceDetector, FaceLandmarker, LandmarkResult, Provider};
use crate::capture::GrayImage;
use crate::imgproc::RotatedRect;
use anyhow::Result;
use std::path::Path;
use std::time::Instant;

#[derive(Clone, Copy, Debug, Default)]
pub struct Timing {
    /// Detector time this frame (0 when tracking from the previous frame).
    pub detect_ms: f64,
    /// Landmark inference for all views (one batched call).
    pub landmark_ms: f64,
}

pub struct FaceTracker {
    detector: FaceDetector,
    landmarker: FaceLandmarker,
    rois: Vec<Option<RotatedRect>>,
    pub presence_threshold: f32,
    pub timing: Timing,
    pub detections_run: u64,
}

impl FaceTracker {
    pub fn new(model_dir: &Path, provider: Provider, views: usize) -> Result<Self> {
        Ok(FaceTracker {
            detector: FaceDetector::new(&model_dir.join("face_detection_short_range.onnx"), provider)?,
            landmarker: FaceLandmarker::new(&model_dir.join("face_landmarker_Nx3x256x256.onnx"), provider)?,
            rois: vec![None; views],
            presence_threshold: 0.5,
            timing: Timing::default(),
            detections_run: 0,
        })
    }

    pub fn reset(&mut self) {
        self.rois.iter_mut().for_each(|r| *r = None);
    }

    /// Process one frame per view. Returns landmarks for each view where a face was found.
    pub fn process(&mut self, images: &[&GrayImage]) -> Result<Vec<Option<LandmarkResult>>> {
        assert_eq!(images.len(), self.rois.len());
        self.timing = Timing::default();
        let t0 = Instant::now();
        for (v, img) in images.iter().enumerate() {
            if self.rois[v].is_none() {
                self.detections_run += 1;
                let dets = self.detector.detect(img)?;
                self.rois[v] = dets.first().map(|d| d.roi());
            }
        }
        self.timing.detect_ms = t0.elapsed().as_secs_f64() * 1e3;

        let jobs: Vec<(usize, (&GrayImage, RotatedRect))> = images
            .iter()
            .enumerate()
            .filter_map(|(v, img)| self.rois[v].map(|r| (v, (*img, r))))
            .collect();
        let mut out = vec![None; images.len()];
        if jobs.is_empty() {
            return Ok(out);
        }
        let t1 = Instant::now();
        let batch: Vec<(&GrayImage, RotatedRect)> = jobs.iter().map(|(_, j)| *j).collect();
        let results = self.landmarker.run(&batch)?;
        self.timing.landmark_ms = t1.elapsed().as_secs_f64() * 1e3;
        for ((v, _), r) in jobs.into_iter().zip(results) {
            if r.presence >= self.presence_threshold {
                self.rois[v] = Some(r.next_roi());
                out[v] = Some(r);
            } else {
                self.rois[v] = None;
            }
        }
        Ok(out)
    }
}
