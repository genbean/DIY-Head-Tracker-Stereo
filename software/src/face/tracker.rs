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
    /// Presence needed to keep following a face already being tracked.
    pub keep_threshold: f32,
    /// The crop in each view comes from the previous frame's landmarks (not the detector).
    tracking: Vec<bool>,
    /// Keep the landmark crop where it is until the face has moved this fraction of the crop
    /// size (or turned this many radians in the image). 0 = move it every frame.
    pub roi_deadzone: f32,
    /// Crops used for the last frame.
    used: Vec<Option<RotatedRect>>,
    /// Face-presence score in each view last frame (0 where no crop was run).
    pub presence: Vec<f32>,
    pub timing: Timing,
    pub detections_run: u64,
}

/// Presence score needed to keep following a face. The landmark model's score falls below
/// MediaPipe's 0.5 when the head turns past ~45°, looks down ~20° or comes close, long before
/// its landmarks become unusable, and the detector can't find a face at those angles again,
/// so tracking was lost until the head came back. The pose fit decides instead. On recorded
/// clips (`track_lab`) 0.1 kept the face to about ±60° of turn (was −61..+44) and to 26° down
/// (was 20°).
pub const DEFAULT_KEEP_THRESHOLD: f32 = 0.1;

/// Crop dead zone (fraction of the crop size), off. Holding the crop still cut still-head
/// jitter on a synthetic face with added noise, but on a real face the gain was marginal, and
/// in motion the crop then moves in steps that cost accuracy: on the synthetic turning face
/// with ground truth, pitch error rose from 1.0° to 1.14° at 1.5 % and 1.29° at 3 %
/// (`track_lab --truth`).
pub const DEFAULT_ROI_DEADZONE: f32 = 0.0;

/// The crop for the next frame: the old one, unless the new one differs from it by more than
/// `dead` (a fraction of the crop size for position and size, radians for the angle).
pub fn settle_roi(old: &RotatedRect, new: &RotatedRect, dead: f32) -> RotatedRect {
    let shift = ((new.cx - old.cx).powi(2) + (new.cy - old.cy).powi(2)).sqrt() / old.size;
    let scale = (new.size / old.size - 1.0).abs();
    let turn = (new.angle - old.angle).abs();
    if shift < dead && scale < dead && turn < dead {
        *old
    } else {
        *new
    }
}

impl FaceTracker {
    pub fn new(model_dir: &Path, provider: Provider, views: usize) -> Result<Self> {
        Ok(FaceTracker {
            detector: FaceDetector::new(&model_dir.join("face_detection_short_range.onnx"), provider)?,
            landmarker: FaceLandmarker::new(&model_dir.join("face_landmarker_Nx3x256x256.onnx"), provider)?,
            rois: vec![None; views],
            presence_threshold: 0.5,
            keep_threshold: DEFAULT_KEEP_THRESHOLD,
            tracking: vec![false; views],
            roi_deadzone: DEFAULT_ROI_DEADZONE,
            used: vec![None; views],
            presence: vec![0.0; views],
            timing: Timing::default(),
            detections_run: 0,
        })
    }

    /// Stretch each face crop's contrast before the landmark model.
    pub fn set_stretch(&mut self, on: bool) {
        self.landmarker.stretch = on;
    }

    pub fn reset(&mut self) {
        self.rois.iter_mut().for_each(|r| *r = None);
        self.tracking.iter_mut().for_each(|t| *t = false);
    }

    /// Use this frame's crops again next frame (where the face was found), instead of crops
    /// from this frame's landmarks: during a blink those are pulled about by the eyelids.
    pub fn keep_crops(&mut self) {
        for (r, u) in self.rois.iter_mut().zip(&self.used) {
            if r.is_some() && u.is_some() {
                *r = *u;
            }
        }
    }

    /// Process one frame per view. Returns landmarks for each view where a face was found.
    pub fn process(&mut self, images: &[&GrayImage]) -> Result<Vec<Option<LandmarkResult>>> {
        assert_eq!(images.len(), self.rois.len());
        self.timing = Timing::default();
        self.presence.iter_mut().for_each(|p| *p = 0.0);
        let t0 = Instant::now();
        for (v, img) in images.iter().enumerate() {
            if self.rois[v].is_none() {
                self.tracking[v] = false;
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
        self.used = self.rois.clone();
        for ((v, roi), r) in jobs.into_iter().zip(results) {
            self.presence[v] = r.presence;
            // a face found by the detector must be clearly a face; one already being followed
            // may score lower (turned, tilted or near) and still give usable landmarks
            let need = if self.tracking[v] { self.keep_threshold } else { self.presence_threshold };
            self.tracking[v] = r.presence >= need;
            if r.presence >= need {
                let next = r.next_roi();
                self.rois[v] = Some(if self.roi_deadzone > 0.0 { settle_roi(&roi.1, &next, self.roi_deadzone) } else { next });
                out[v] = Some(r);
            } else {
                self.rois[v] = None;
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_holds_still_until_the_face_really_moves() {
        let old = RotatedRect { cx: 600.0, cy: 400.0, size: 300.0, angle: 0.0 };
        let near = RotatedRect { cx: 603.0, cy: 398.0, size: 304.0, angle: 0.01 };
        let moved = RotatedRect { cx: 615.0, ..old };
        let grown = RotatedRect { size: 312.0, ..old };
        let turned = RotatedRect { angle: 0.05, ..old };
        assert_eq!(settle_roi(&old, &near, 0.03).cx, 600.0, "landmark noise: keep the crop");
        for new in [moved, grown, turned] {
            let s = settle_roi(&old, &new, 0.03);
            assert_eq!((s.cx, s.size, s.angle), (new.cx, new.size, new.angle));
        }
    }
}
