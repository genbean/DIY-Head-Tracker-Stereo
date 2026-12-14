//! Blinks and narrowed eyes. When the eyelids close, the landmark model moves the whole upper
//! face mesh with them (eye corners and forehead points ~1 px), and a pose solved from it
//! jumps by about a degree of pitch: a big jolt once the response curves multiply it.
//! `EyeGuard` watches how open the eyes are (lid gap over eye width, in each lens) against the
//! user's usual opening and tells the tracker:
//! - `blink`: the eyes shut quickly from wide open and haven't been shut long: hold the pose;
//! - `narrowed`: the eyes are closing, closed or narrowed (also when looking down): solve
//!   without the points around the eyes.

use crate::face::LandmarkResult;

/// Rigid pose points that move with the eyelids, left out of the solve while the eyes are narrowed.
pub const EYE_POINTS: &[usize] = &[33, 133, 362, 263];

/// Upper / lower lid and corners of each eye (subject's right, then left).
const EYES: [[usize; 4]; 2] = [[159, 145, 33, 133], [386, 374, 362, 263]];

/// Eyes count as closing below this fraction of the usual opening.
const CLOSING: f32 = 0.75;
/// A closure counts as a blink only if the eyes were this open within `ONSET_S` before.
const WIDE: f32 = 0.9;
const ONSET_S: f64 = 0.12;
/// Eyes shut longer than this are not blinking (squinting, looking down): stop holding the pose.
pub const MAX_BLINK_S: f64 = 0.4;
/// Keep treating the eyes as closing this long after they open again (the lids and mesh settle).
const HOLD_S: f64 = 0.07;

/// Lid gap over eye width, both eyes averaged, weighted by the square of each eye's width in
/// the image: facing the camera both count equally; with the head turned, the eye facing the
/// camera counts and the far one (foreshortened, half hidden by the nose, its lids guessed)
/// hardly does, so a turn isn't taken for a blink.
pub fn eye_opening(lm: &LandmarkResult) -> f32 {
    let d = |a: usize, b: usize| ((lm.points[a][0] - lm.points[b][0]).powi(2) + (lm.points[a][1] - lm.points[b][1]).powi(2)).sqrt();
    let (mut s, mut w) = (0.0, 0.0);
    for e in &EYES {
        let width = d(e[2], e[3]).max(1.0);
        s += width * d(e[0], e[1]);
        w += width * width;
    }
    s / w
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EyeState {
    /// Leave the eye points out of the pose.
    pub narrowed: bool,
    /// A blink: hold the pose.
    pub blink: bool,
}

#[derive(Clone, Debug, Default)]
pub struct EyeGuard {
    /// The user's usual opening (follows it up quickly, down only very slowly).
    open: Option<f32>,
    t: f64,
    /// (time, opening) over the last `ONSET_S`.
    recent: Vec<(f64, f32)>,
    /// How long the eyes have been closing this time (0 while open).
    closed_for: f64,
    /// Time left treating the eyes as closing after they opened.
    hold: f64,
    /// This closure is (still) a blink.
    blinking: bool,
    state: EyeState,
}

impl EyeGuard {
    pub fn reset(&mut self) {
        *self = EyeGuard::default();
    }

    /// Feed one frame's landmarks (either lens may be missing) and the time since the last frame.
    pub fn update(&mut self, views: &[Option<&LandmarkResult>], dt: f64) -> EyeState {
        self.t += dt;
        let Some(r) = views.iter().flatten().map(|l| eye_opening(l)).min_by(f32::total_cmp) else {
            return self.state;
        };
        let open = *self.open.get_or_insert(r);
        let closing = r < CLOSING * open;
        let was_wide = self.recent.iter().any(|&(_, q)| q >= WIDE * open);
        let t = self.t;
        self.recent.retain(|&(s, _)| t - s <= ONSET_S);
        self.recent.push((t, r));
        // a blink must not drag the baseline down; a long squint may, slowly
        let rate = if r > open { 0.1 } else if closing { 0.0005 } else { 0.01 };
        self.open = Some(open + rate * (r - open));
        if closing {
            if self.closed_for == 0.0 && self.hold <= 0.0 {
                self.blinking = was_wide;
            }
            self.closed_for += dt;
            if self.closed_for > MAX_BLINK_S {
                self.blinking = false;
            }
            self.hold = HOLD_S;
        } else {
            self.closed_for = 0.0;
            self.hold -= dt;
        }
        let narrowed = closing || self.hold > 0.0;
        if !narrowed {
            self.blinking = false;
        }
        self.state = EyeState { narrowed, blink: narrowed && self.blinking };
        self.state
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::face::NUM_LANDMARKS;
    use crate::imgproc::RotatedRect;

    const DT: f64 = 1.0 / 120.0;

    /// Landmarks with both eyes 30 px wide and `gap` px open.
    fn face(gap: f32) -> LandmarkResult {
        let mut points = vec![[0.0f32; 3]; NUM_LANDMARKS];
        for (e, x0) in EYES.iter().zip([100.0f32, 200.0]) {
            points[e[2]] = [x0, 100.0, 0.0];
            points[e[3]] = [x0 + 30.0, 100.0, 0.0];
            points[e[0]] = [x0 + 15.0, 100.0 - gap / 2.0, 0.0];
            points[e[1]] = [x0 + 15.0, 100.0 + gap / 2.0, 0.0];
        }
        LandmarkResult { presence: 1.0, points, roi: RotatedRect { cx: 0.0, cy: 0.0, size: 1.0, angle: 0.0 } }
    }

    fn feed(g: &mut EyeGuard, gap: f32, frames: usize) -> EyeState {
        let f = face(gap);
        (0..frames).map(|_| g.update(&[Some(&f), Some(&f)], DT)).last().unwrap_or_default()
    }

    #[test]
    fn opening_is_gap_over_width() {
        assert!((eye_opening(&face(9.0)) - 0.3).abs() < 1e-6);
    }

    #[test]
    fn a_turned_head_is_judged_by_the_eye_facing_the_camera() {
        // head turned: the far eye is foreshortened to 10 px with its lids guessed nearly shut
        let mut f = face(9.0);
        let [up, down, inner, outer] = EYES[1];
        f.points[inner] = [200.0, 100.0, 0.0];
        f.points[outer] = [210.0, 100.0, 0.0];
        f.points[up] = [205.0, 99.5, 0.0];
        f.points[down] = [205.0, 100.5, 0.0];
        let r = eye_opening(&f);
        assert!(r > CLOSING * 0.3, "{r}: not a blink");
    }

    #[test]
    fn blink_holds_then_lets_go_soon_after() {
        let mut g = EyeGuard::default();
        assert_eq!(feed(&mut g, 9.0, 100), EyeState::default());
        // a blink in one lens is enough
        let (open, shut) = (face(9.0), face(2.0));
        for _ in 0..15 {
            assert_eq!(g.update(&[Some(&open), Some(&shut)], DT), EyeState { narrowed: true, blink: true });
        }
        let settle = (HOLD_S / DT).ceil() as usize;
        for _ in 0..settle - 1 {
            assert!(feed(&mut g, 9.0, 1).blink, "held while the lids settle");
        }
        assert_eq!(feed(&mut g, 9.0, 2), EyeState::default());
    }

    #[test]
    fn long_closure_is_not_a_blink() {
        let mut g = EyeGuard::default();
        feed(&mut g, 9.0, 100);
        let n = (MAX_BLINK_S / DT) as usize;
        assert!(feed(&mut g, 2.0, n - 1).blink);
        let s = feed(&mut g, 2.0, 5);
        assert!(s.narrowed && !s.blink, "eyes shut for long: stop holding, keep the eye points out");
    }

    #[test]
    fn slow_narrowing_drops_eye_points_without_holding() {
        // looking down: the lids lower over half a second
        let mut g = EyeGuard::default();
        feed(&mut g, 9.0, 100);
        let mut last = EyeState::default();
        for k in 0..60 {
            last = feed(&mut g, 9.0 - 4.0 * k as f32 / 59.0, 1);
            assert!(!last.blink, "frame {k}: not a blink");
        }
        assert!(last.narrowed);
    }

    #[test]
    fn blinks_do_not_lower_the_usual_opening() {
        let mut g = EyeGuard::default();
        feed(&mut g, 9.0, 50);
        for _ in 0..20 {
            feed(&mut g, 2.0, 15);
            feed(&mut g, 9.0, 30);
        }
        assert!(feed(&mut g, 2.0, 1).blink, "still sees the 21st blink");
    }

    #[test]
    fn starting_mid_blink_learns_the_real_opening() {
        let mut g = EyeGuard::default();
        feed(&mut g, 2.0, 1);
        feed(&mut g, 9.0, 60);
        assert!(feed(&mut g, 2.0, 1).blink);
    }
}
