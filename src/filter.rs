//! One-Euro filter (Casiez, Roussel & Vogel, CHI 2012): a low-pass filter whose cutoff rises
//! with speed, so the view is steady when you hold still and follows quickly when you move.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct OneEuroParams {
    /// Cutoff (Hz) when still. Lower = steadier, more lag.
    pub min_cutoff: f64,
    /// How fast the cutoff rises with speed (per unit/s). Higher = less lag when moving.
    pub beta: f64,
    /// Cutoff for the speed estimate (Hz).
    pub d_cutoff: f64,
}

#[derive(Clone, Debug, Default)]
pub struct OneEuro {
    x: Option<f64>,
    dx: f64,
}

fn alpha(cutoff: f64, dt: f64) -> f64 {
    let tau = 1.0 / (std::f64::consts::TAU * cutoff.max(1e-6));
    1.0 / (1.0 + tau / dt)
}

impl OneEuro {
    pub fn reset(&mut self) {
        self.x = None;
        self.dx = 0.0;
    }

    pub fn filter(&mut self, x: f64, dt: f64, p: &OneEuroParams) -> f64 {
        let dt = dt.clamp(1e-4, 0.5);
        let Some(prev) = self.x else {
            self.x = Some(x);
            self.dx = 0.0;
            return x;
        };
        let dx = (x - prev) / dt;
        self.dx += alpha(p.d_cutoff, dt) * (dx - self.dx);
        let cutoff = p.min_cutoff + p.beta * self.dx.abs();
        let y = prev + alpha(cutoff, dt) * (x - prev);
        self.x = Some(y);
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smooths_noise_and_follows_steps() {
        let p = OneEuroParams { min_cutoff: 1.0, beta: 0.05, d_cutoff: 1.0 };
        let mut f = OneEuro::default();
        let mut seed = 1u64;
        let mut out = Vec::new();
        for _ in 0..1200 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let n = ((seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 2.0;
            out.push(f.filter(n, 1.0 / 120.0, &p));
        }
        let m = out[200..].iter().sum::<f64>() / 1000.0;
        let sd = (out[200..].iter().map(|v| (v - m).powi(2)).sum::<f64>() / 1000.0).sqrt();
        assert!(sd < 0.15, "sd {sd}"); // input sd is 0.577
        // a 30-unit step is followed within 0.25 s
        let mut y = 0.0;
        for _ in 0..30 {
            y = f.filter(30.0, 1.0 / 120.0, &p);
        }
        assert!(y > 27.0, "{y}");
    }
}
