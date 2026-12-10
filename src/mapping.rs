//! Response curves ("mapping" in opentrack): how far the game view moves for a given head
//! movement, per axis. Each curve is a set of points (head input, view output) on the
//! positive side, starting from (0, 0). Smooth monotone interpolation runs between points,
//! and output holds at the last point beyond it. The negative side mirrors the positive one,
//! unless the axis is asymmetric and has its own points.

use serde::{Deserialize, Serialize};

pub const AXIS_NAMES: [&str; 6] = ["X", "Y", "Z", "Yaw", "Pitch", "Roll"];
pub const AXIS_UNITS: [&str; 6] = ["cm", "cm", "cm", "°", "°", "°"];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AxisCurve {
    /// Off = this axis always sends 0 (e.g. to ignore roll).
    pub enabled: bool,
    /// Width of the editor's input range (head movement), in cm or degrees.
    pub max_in: f64,
    /// Height of the editor's output range (view movement).
    pub max_out: f64,
    /// Points (input, output) for the positive side, sorted by input, excluding (0, 0).
    pub points: Vec<[f64; 2]>,
    /// Use `points_neg` for negative input instead of mirroring `points`.
    pub asymmetric: bool,
    /// Points for the negative side, as positive magnitudes.
    pub points_neg: Vec<[f64; 2]>,
}

impl Default for AxisCurve {
    fn default() -> AxisCurve {
        AxisCurve::linear(30.0)
    }
}

impl AxisCurve {
    /// Output = input up to `max`.
    pub fn linear(max: f64) -> AxisCurve {
        AxisCurve { enabled: true, max_in: max, max_out: max, points: vec![[max, max]], asymmetric: false, points_neg: vec![[max, max]] }
    }

    fn with(max_in: f64, max_out: f64, points: &[[f64; 2]]) -> AxisCurve {
        AxisCurve { enabled: true, max_in, max_out, points: points.to_vec(), asymmetric: false, points_neg: points.to_vec() }
    }

    /// Curves to start from: 1:1 for position and roll; yaw and pitch amplified so a small
    /// head turn gives a large view turn while the eyes stay on the screen, with a gentle
    /// 1:1 start so small movements stay steady.
    pub fn defaults() -> [AxisCurve; 6] {
        [
            AxisCurve::linear(30.0),
            AxisCurve::linear(30.0),
            AxisCurve::linear(30.0),
            AxisCurve::with(60.0, 180.0, &[[5.0, 5.0], [15.0, 45.0], [25.0, 100.0], [35.0, 150.0], [45.0, 180.0]]),
            AxisCurve::with(45.0, 90.0, &[[5.0, 5.0], [15.0, 30.0], [25.0, 60.0], [35.0, 90.0]]),
            AxisCurve::linear(45.0),
        ]
    }

    pub fn points_for(&self, negative: bool) -> &[[f64; 2]] {
        if negative && self.asymmetric {
            &self.points_neg
        } else {
            &self.points
        }
    }

    pub fn points_for_mut(&mut self, negative: bool) -> &mut Vec<[f64; 2]> {
        if negative && self.asymmetric {
            &mut self.points_neg
        } else {
            &mut self.points
        }
    }

    /// Map a head value to a view value.
    pub fn map(&self, x: f64) -> f64 {
        if !self.enabled || !x.is_finite() {
            return 0.0;
        }
        let y = eval(self.points_for(x < 0.0), x.abs());
        if x < 0.0 {
            -y
        } else {
            y
        }
    }
}

/// Monotone cubic (PCHIP / Fritsch–Butland) through (0, 0) and `pts`; flat beyond the ends.
pub fn eval(pts: &[[f64; 2]], x: f64) -> f64 {
    let mut xs = vec![0.0];
    let mut ys = vec![0.0];
    for p in pts {
        if p[0] > *xs.last().unwrap() + 1e-9 {
            xs.push(p[0]);
            ys.push(p[1]);
        }
    }
    let n = xs.len();
    if n < 2 {
        return x;
    }
    if x >= xs[n - 1] {
        return ys[n - 1];
    }
    let h: Vec<f64> = (0..n - 1).map(|k| xs[k + 1] - xs[k]).collect();
    let d: Vec<f64> = (0..n - 1).map(|k| (ys[k + 1] - ys[k]) / h[k]).collect();
    let mut m = vec![0.0; n];
    m[0] = d[0];
    m[n - 1] = d[n - 2];
    for k in 1..n - 1 {
        m[k] = if d[k - 1] * d[k] <= 0.0 {
            0.0
        } else {
            let (h0, h1) = (h[k - 1], h[k]);
            3.0 * (h0 + h1) / ((2.0 * h1 + h0) / d[k - 1] + (h1 + 2.0 * h0) / d[k])
        };
    }
    let k = (0..n - 1).find(|&k| x < xs[k + 1]).unwrap_or(n - 2);
    let t = (x - xs[k]) / h[k];
    let (t2, t3) = (t * t, t * t * t);
    (2.0 * t3 - 3.0 * t2 + 1.0) * ys[k] + (t3 - 2.0 * t2 + t) * h[k] * m[k] + (-2.0 * t3 + 3.0 * t2) * ys[k + 1] + (t3 - t2) * h[k] * m[k + 1]
}

/// Apply the six curves.
pub fn map_all(curves: &[AxisCurve; 6], v: &[f64; 6]) -> [f64; 6] {
    std::array::from_fn(|a| curves[a].map(v[a]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linear_is_identity_then_flat() {
        let c = AxisCurve::linear(30.0);
        for x in [-29.0, -3.5, 0.0, 0.2, 12.0, 29.9] {
            assert!((c.map(x) - x).abs() < 1e-9, "{x} -> {}", c.map(x));
        }
        assert_eq!(c.map(45.0), 30.0);
        assert_eq!(c.map(-45.0), -30.0);
    }

    #[test]
    fn curve_passes_points_and_is_monotone() {
        let c = &AxisCurve::defaults()[3];
        for p in &c.points {
            assert!((c.map(p[0]) - p[1]).abs() < 1e-9);
            assert!((c.map(-p[0]) + p[1]).abs() < 1e-9);
        }
        let mut last = -1e9;
        for i in -700..=700 {
            let y = c.map(i as f64 * 0.1);
            assert!(y >= last - 1e-12, "not monotone at {}", i as f64 * 0.1);
            last = y;
        }
    }

    #[test]
    fn asymmetric_and_disabled() {
        let mut c = AxisCurve::linear(30.0);
        c.asymmetric = true;
        c.points_neg = vec![[30.0, 15.0]];
        assert!((c.map(10.0) - 10.0).abs() < 1e-9);
        assert!((c.map(-10.0) + 5.0).abs() < 1e-9);
        c.enabled = false;
        assert_eq!(c.map(10.0), 0.0);
    }
}
