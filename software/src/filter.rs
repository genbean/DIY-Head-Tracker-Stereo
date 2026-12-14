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
    /// Speed of the output (per s), smoothed: what a blink coasts on.
    v: f64,
}

/// Cutoff (Hz) for the output speed `coast` carries on with: the output is already smooth, so
/// this can follow a head that starts or stops turning within a few frames.
const SPEED_CUTOFF_HZ: f64 = 5.0;

fn alpha(cutoff: f64, dt: f64) -> f64 {
    let tau = 1.0 / (std::f64::consts::TAU * cutoff.max(1e-6));
    1.0 / (1.0 + tau / dt)
}

impl OneEuro {
    pub fn reset(&mut self) {
        *self = OneEuro::default();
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
        self.v += alpha(SPEED_CUTOFF_HZ, dt) * ((y - prev) / dt - self.v);
        self.x = Some(y);
        y
    }

    /// No measurement this frame (the pose is held through a blink): carry on at the speed the
    /// output was moving, slowing down with time constant `fade_s`, so a turning view doesn't
    /// stop dead for the blink and then jump on. None before the first measurement.
    pub fn coast(&mut self, dt: f64, fade_s: f64) -> Option<f64> {
        let prev = self.x?;
        let dt = dt.clamp(1e-4, 0.5);
        self.v *= (-dt / fade_s).exp();
        let y = prev + self.v * dt;
        self.x = Some(y);
        Some(y)
    }
}

/// How quickly the view slows down while the pose is held through a blink (s). A blink lasts
/// 0.1-0.3 s: the view carries on most of the way the head went, and a long hold comes to a stop.
pub const BLINK_FADE_S: f64 = 0.8;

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

    #[test]
    fn a_blink_while_turning_does_not_stop_the_view() {
        // the app's rotation filter, a head turning at 60°/s, a 0.2 s blink after 1 s
        let p = OneEuroParams { min_cutoff: 0.6, beta: 0.02, d_cutoff: 1.0 };
        let dt = 1.0 / 116.0;
        let run = |coast: bool| {
            let mut f = OneEuro::default();
            let mut out = Vec::new();
            let mut last = 0.0;
            for k in 0..200 {
                let t = k as f64 * dt;
                let blink = (1.0..1.2).contains(&t);
                last = match (blink, coast) {
                    (false, _) => f.filter(60.0 * t, dt, &p),
                    (true, true) => f.coast(dt, BLINK_FADE_S).unwrap(),
                    (true, false) => last,
                };
                out.push(last);
            }
            out
        };
        let steps = |o: &[f64]| o.windows(2).map(|w| w[1] - w[0]).collect::<Vec<_>>();
        let (held, coasted) = (steps(&run(false)), steps(&run(true)));
        let before = coasted[110]; // per-frame step while turning, before the blink
        let around = 112..160;
        let slowest = |s: &[f64]| s[around.clone()].iter().cloned().fold(f64::INFINITY, f64::min);
        let fastest = |s: &[f64]| s[around.clone()].iter().cloned().fold(0.0, f64::max);
        eprintln!("step before {before:.3}; held: {:.3}..{:.3}; coasted: {:.3}..{:.3}", slowest(&held), fastest(&held), slowest(&coasted), fastest(&coasted));
        assert_eq!(slowest(&held), 0.0, "holding stops the view");
        assert!(slowest(&coasted) > 0.5 * before, "coasting keeps it moving");
        // (it catches up the little it fell behind at under twice the turning speed)
        assert!(fastest(&coasted) < 2.0 * before, "and it doesn't jump to catch up");
        assert!(fastest(&held) > 2.0 * before, "where holding does");
    }
}
