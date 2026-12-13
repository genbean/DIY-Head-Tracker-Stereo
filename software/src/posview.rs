//! The head position window: a small always-on-top picture of where the head is compared with
//! where it was at Recenter, so you can fix your chair or posture instead of recentering.
//! Settings and the arithmetic live here; the GUI draws it (`app/posview_ui.rs`).

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    /// Where the user dragged it (`PosViewSettings::at`).
    Custom,
}

impl Corner {
    pub const ALL: [(Corner, &'static str); 5] = [
        (Corner::TopLeft, "Top left"),
        (Corner::TopRight, "Top right"),
        (Corner::BottomLeft, "Bottom left"),
        (Corner::BottomRight, "Bottom right"),
        (Corner::Custom, "Where I drag it"),
    ];
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PosViewSettings {
    pub enabled: bool,
    pub corner: Corner,
    /// Top-left of the window (screen points) for `Corner::Custom`.
    pub at: [f32; 2],
    /// Width of the picture (points).
    pub size: f32,
    /// Accept the mouse so the window can be dragged; otherwise clicks go through to what's below.
    pub movable: bool,
    /// Show the camera image behind the grid.
    pub camera: bool,
    /// How solid the window is, 0.3 to 1.
    pub opacity: f32,
    /// Within this many cm of the centre (sideways, up/down and nearer/farther) counts as centred.
    pub tolerance_cm: f32,
}

impl Default for PosViewSettings {
    fn default() -> Self {
        PosViewSettings {
            enabled: false,
            corner: Corner::TopRight,
            at: [100.0, 100.0],
            size: 220.0,
            movable: false,
            camera: true,
            opacity: 0.9,
            tolerance_cm: 2.0,
        }
    }
}

/// Half the width of the grid, in cm.
pub const RANGE_CM: f32 = 10.0;
/// Grid line spacing, in cm.
pub const STEP_CM: f32 = 2.0;
/// Gap between the window and the screen edge (points).
pub const MARGIN: f32 = 16.0;

/// How far off centre: 0 = within the tolerance, 1 = within twice it, 2 = farther.
pub fn level(off: [f64; 3], tolerance_cm: f32) -> u8 {
    let t = tolerance_cm.max(0.1) as f64;
    let worst = off.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    if worst <= t {
        0
    } else if worst <= 2.0 * t {
        1
    } else {
        2
    }
}

/// "Centred", or which way the head has moved: "3 cm right, 2 cm low, 4 cm farther".
/// `off` is x right, y up, z back (away from the screen) in cm, as the tracker gives it.
pub fn describe(off: [f64; 3], tolerance_cm: f32) -> String {
    let t = tolerance_cm.max(0.1) as f64;
    let names = [("left", "right"), ("low", "high"), ("nearer", "farther")];
    let parts: Vec<String> = off
        .iter()
        .zip(names)
        .filter(|(v, _)| v.abs() > t)
        .map(|(v, (neg, pos))| format!("{:.0} cm {}", v.abs(), if *v < 0.0 { neg } else { pos }))
        .collect();
    if parts.is_empty() {
        "Centred".into()
    } else {
        parts.join(", ")
    }
}

/// Top-left for a window of `size` in a corner of the work area `(left, top, right, bottom)`.
pub fn corner_pos(corner: Corner, work: [f32; 4], size: [f32; 2], custom: [f32; 2]) -> [f32; 2] {
    let [l, t, r, b] = work;
    let (x0, x1) = (l + MARGIN, r - MARGIN - size[0]);
    let (y0, y1) = (t + MARGIN, b - MARGIN - size[1]);
    match corner {
        Corner::TopLeft => [x0, y0],
        Corner::TopRight => [x1, y0],
        Corner::BottomLeft => [x0, y1],
        Corner::BottomRight => [x1, y1],
        Corner::Custom => custom,
    }
}

/// Smooths the position for display (the window is for posture, not for aiming).
#[derive(Default)]
pub struct Smoother {
    v: Option<[f64; 3]>,
}

impl Smoother {
    /// `dt` seconds since the last call; about 0.15 s to settle.
    pub fn update(&mut self, x: [f64; 3], dt: f64) -> [f64; 3] {
        let a = 1.0 - (-dt.max(0.0) / 0.15).exp();
        let v = match self.v {
            Some(v) => [v[0] + a * (x[0] - v[0]), v[1] + a * (x[1] - v[1]), v[2] + a * (x[2] - v[2])],
            None => x,
        };
        self.v = Some(v);
        v
    }

    pub fn reset(&mut self) {
        self.v = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_which_way_to_move() {
        assert_eq!(describe([0.5, -1.0, 1.9], 2.0), "Centred");
        assert_eq!(describe([3.2, -2.6, 4.0], 2.0), "3 cm right, 3 cm low, 4 cm farther");
        assert_eq!(describe([-5.0, 0.0, -3.0], 2.0), "5 cm left, 3 cm nearer");
        assert_eq!(level([0.5, 1.0, -1.9], 2.0), 0);
        assert_eq!(level([0.5, 3.0, 0.0], 2.0), 1);
        assert_eq!(level([0.5, 0.0, -4.5], 2.0), 2);
    }

    #[test]
    fn corners_keep_inside_the_work_area() {
        let work = [0.0, 0.0, 1920.0, 1040.0];
        let s = [220.0, 260.0];
        assert_eq!(corner_pos(Corner::TopLeft, work, s, [0.0; 2]), [16.0, 16.0]);
        assert_eq!(corner_pos(Corner::BottomRight, work, s, [0.0; 2]), [1920.0 - 16.0 - 220.0, 1040.0 - 16.0 - 260.0]);
        assert_eq!(corner_pos(Corner::Custom, work, s, [5.0, 6.0]), [5.0, 6.0]);
    }

    #[test]
    fn smoother_settles() {
        let mut s = Smoother::default();
        assert_eq!(s.update([1.0, 2.0, 3.0], 0.03), [1.0, 2.0, 3.0]);
        let mut v = [0.0; 3];
        for _ in 0..40 {
            v = s.update([0.0; 3], 0.033);
        }
        assert!(v.iter().all(|x| x.abs() < 0.01));
    }
}
