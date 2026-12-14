//! Face detection (BlazeFace short range) and 478-point landmarks (MediaPipe Face Landmarker v2),
//! run through ONNX Runtime. Works on grey images (replicated to 3 channels).
//!
//! Coordinates: continuous image coordinates where pixel i spans [i, i+1) (centre at i + 0.5).

mod detector;
mod landmarker;
pub mod regions;
mod tracker;

pub use detector::{Detection, FaceDetector};
pub use landmarker::{FaceLandmarker, LandmarkResult, NUM_LANDMARKS};
pub use tracker::{settle_roi, FaceTracker, Guide, Timing, DEFAULT_KEEP_THRESHOLD, DEFAULT_ROI_DEADZONE};

use anyhow::{anyhow, Result};
use ort::environment::Environment;
use ort::ep::{self, ExecutionProviderDispatch};
use ort::session::{builder::GraphOptimizationLevel, Session};
use std::path::Path;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Cpu,
    DirectMl,
}

impl Provider {
    pub fn parse(s: &str) -> Option<Provider> {
        match s.to_ascii_lowercase().as_str() {
            "cpu" => Some(Provider::Cpu),
            "dml" | "directml" | "gpu" => Some(Provider::DirectMl),
            _ => None,
        }
    }
}

fn env() -> Result<&'static Environment> {
    static ENV: OnceLock<Environment> = OnceLock::new();
    if let Some(e) = ENV.get() {
        return Ok(e);
    }
    let e = ort::init().with_name("stereo-headtracker").build().map_err(|e| anyhow!("ort init: {e}"))?;
    Ok(ENV.get_or_init(|| e))
}

/// ort's builder errors carry the builder (not Send/Sync); flatten them for anyhow.
fn b<T>(r: std::result::Result<T, ort::Error<ort::session::builder::SessionBuilder>>) -> Result<T> {
    r.map_err(|e| anyhow!("{}", ort::Error::<()>::from(e)))
}

pub(crate) fn make_session(path: &Path, provider: Provider) -> Result<Session> {
    let eps: Vec<ExecutionProviderDispatch> = match provider {
        Provider::Cpu => vec![ep::CPU::default().build()],
        Provider::DirectMl => vec![ep::DirectML::default().build().error_on_failure(), ep::CPU::default().build()],
    };
    let mut sb = Session::builder(env()?).map_err(|e| anyhow!("{e}"))?;
    sb = b(sb.with_optimization_level(GraphOptimizationLevel::Level3))?;
    sb = b(sb.with_execution_providers(eps))?;
    if provider == Provider::Cpu {
        sb = b(sb.with_intra_threads(4))?;
    } else {
        // DirectML requires sequential execution and no memory pattern.
        sb = b(sb.with_memory_pattern(false))?;
        sb = b(sb.with_parallel_execution(false))?;
    }
    sb.commit_from_file(path).map_err(|e| anyhow!("{e}"))
}

#[inline]
pub(crate) fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x.clamp(-100.0, 100.0)).exp())
}
