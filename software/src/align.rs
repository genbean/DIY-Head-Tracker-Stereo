//! Sub-pixel patch alignment (inverse-compositional Lucas-Kanade, translation only),
//! with brightness/contrast invariance via zero-mean, unit-variance normalisation.
//!
//! Used to measure points far more precisely than the neural landmarks: the landmark model
//! finds roughly where an eye corner is, and patch alignment pins it down to ~0.1 px against a
//! reference image.
//!
//! Coordinates are continuous, with pixel i spanning [i, i+1).

use crate::capture::GrayImage;
use crate::imgproc::sample;

/// A template cut from a reference image around a point.
#[derive(Clone)]
pub struct Patch {
    pub radius: i32,
    /// Reference position (continuous coordinates).
    pub x: f32,
    pub y: f32,
    /// Normalised template values and their gradients.
    t: Vec<f32>,
    gx: Vec<f32>,
    gy: Vec<f32>,
    /// Inverse of the 2x2 Gauss-Newton Hessian.
    hinv: [f32; 4],
    /// Template contrast (std dev, grey levels). Low = little texture, unreliable.
    pub contrast: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct AlignResult {
    pub x: f32,
    pub y: f32,
    /// Zero-mean normalised cross-correlation at the solution (1 = perfect match).
    pub zncc: f32,
    pub iterations: u32,
    pub converged: bool,
}

#[inline]
fn at(img: &GrayImage, x: f32, y: f32) -> f32 {
    sample(img, x - 0.5, y - 0.5)
}

fn normalise(v: &mut [f32]) -> f32 {
    let n = v.len() as f32;
    let mean = v.iter().sum::<f32>() / n;
    let var = v.iter().map(|a| (a - mean) * (a - mean)).sum::<f32>() / n;
    let sd = var.sqrt().max(1e-3);
    for a in v.iter_mut() {
        *a = (*a - mean) / sd;
    }
    sd
}

impl Patch {
    pub fn new(img: &GrayImage, x: f32, y: f32, radius: i32) -> Patch {
        let side = (2 * radius + 1) as usize;
        let mut t = Vec::with_capacity(side * side);
        for j in -radius..=radius {
            for i in -radius..=radius {
                t.push(at(img, x + i as f32, y + j as f32));
            }
        }
        let contrast = normalise(&mut t);
        // Central-difference gradients of the normalised template (sampled, so edges are fine).
        let mut gx = vec![0.0; t.len()];
        let mut gy = vec![0.0; t.len()];
        let mut k = 0;
        let mean_sd = |vals: &[f32]| {
            let _ = vals;
        };
        let _ = mean_sd;
        // recompute raw samples at +/- 0.5 px for gradients, then scale by the same normalisation
        let (mut sxx, mut sxy, mut syy) = (0.0f32, 0.0f32, 0.0f32);
        for j in -radius..=radius {
            for i in -radius..=radius {
                let (px, py) = (x + i as f32, y + j as f32);
                let dx = (at(img, px + 0.5, py) - at(img, px - 0.5, py)) / contrast;
                let dy = (at(img, px, py + 0.5) - at(img, px, py - 0.5)) / contrast;
                gx[k] = dx;
                gy[k] = dy;
                sxx += dx * dx;
                sxy += dx * dy;
                syy += dy * dy;
                k += 1;
            }
        }
        let det = (sxx * syy - sxy * sxy).max(1e-9);
        let hinv = [syy / det, -sxy / det, -sxy / det, sxx / det];
        Patch { radius, x, y, t, gx, gy, hinv, contrast }
    }

    /// Smallest eigenvalue of the structure tensor per pixel: a cornerness score (higher = better to track).
    pub fn cornerness(&self) -> f32 {
        let n = self.t.len() as f32;
        let (a, b, d) = (self.hinv[3], -self.hinv[1], self.hinv[0]);
        // hinv = H^-1 -> recover H eigenvalues: eig(H) = 1/eig(H^-1)
        let tr = a + d;
        let det = a * d - b * b;
        let disc = (tr * tr / 4.0 - det).max(0.0).sqrt();
        let max_inv = tr / 2.0 + disc;
        (1.0 / max_inv) / n
    }

    /// Find this patch in `img`, starting at (x0, y0).
    pub fn align(&self, img: &GrayImage, x0: f32, y0: f32, max_iter: u32) -> AlignResult {
        let r = self.radius;
        let mut x = x0;
        let mut y = y0;
        let mut buf = vec![0.0f32; self.t.len()];
        let mut it = 0;
        let mut converged = false;
        while it < max_iter {
            it += 1;
            let mut k = 0;
            for j in -r..=r {
                for i in -r..=r {
                    buf[k] = at(img, x + i as f32, y + j as f32);
                    k += 1;
                }
            }
            normalise(&mut buf);
            let (mut bx, mut by) = (0.0f32, 0.0f32);
            for k in 0..buf.len() {
                let e = buf[k] - self.t[k];
                bx += self.gx[k] * e;
                by += self.gy[k] * e;
            }
            let dx = self.hinv[0] * bx + self.hinv[1] * by;
            let dy = self.hinv[2] * bx + self.hinv[3] * by;
            // inverse compositional: the template moved by (dx,dy) -> move the image point the other way
            x -= dx;
            y -= dy;
            if dx * dx + dy * dy < 1e-6 {
                converged = true;
                break;
            }
            if (x - x0).abs() > 2.0 * r as f32 || (y - y0).abs() > 2.0 * r as f32 {
                break;
            }
        }
        // final ZNCC
        let mut k = 0;
        for j in -r..=r {
            for i in -r..=r {
                buf[k] = at(img, x + i as f32, y + j as f32);
                k += 1;
            }
        }
        normalise(&mut buf);
        let zncc = buf.iter().zip(&self.t).map(|(a, b)| a * b).sum::<f32>() / buf.len() as f32;
        AlignResult { x, y, zncc, iterations: it, converged }
    }
}

/// How the right lens's image sits relative to the left one, from textured points matched
/// across the whole frame (no calibration needed).
#[derive(Clone, Copy, Debug)]
pub struct LensOffset {
    /// Median disparity x_left − x_right, px. Positive when the halves are in the right order
    /// (a scene point always appears further left in the right lens).
    pub disparity: f32,
    /// Median vertical offset y_right − y_left, px: lens misalignment that calibration removes.
    pub dy: f32,
    /// Fraction of matches with positive disparity.
    pub positive: f32,
    pub matches: usize,
}

fn downsample(img: &GrayImage, k: u32) -> GrayImage {
    let (w, h) = (img.width / k, img.height / k);
    let mut out = GrayImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let mut s = 0u32;
            for j in 0..k {
                for i in 0..k {
                    s += img.get(x * k + i, y * k + j) as u32;
                }
            }
            out.data[(y * w + x) as usize] = (s / (k * k)) as u8;
        }
    }
    out
}

fn zncc_at(t: &[f32], img: &GrayImage, x: i32, y: i32, r: i32, buf: &mut Vec<f32>) -> f32 {
    buf.clear();
    for j in -r..=r {
        let row = ((y + j) as u32 * img.width) as usize;
        for i in -r..=r {
            buf.push(img.data[row + (x + i) as usize] as f32);
        }
    }
    normalise(buf);
    buf.iter().zip(t).map(|(a, b)| a * b).sum::<f32>() / buf.len() as f32
}

/// Match textured points between the two lenses and report the median disparity and vertical
/// offset: tells whether the halves are swapped and how far apart the lenses look vertically.
/// Coarse block matching on a copy about 160 px wide (disparity up to ±¼ of the width, vertical
/// ±1/8 of the height), then sub-pixel patch alignment at full scale. About 20 ms for a
/// 1280x800 pair. None if too few points match.
pub fn lens_offset(left: &GrayImage, right: &GrayImage) -> Option<LensOffset> {
    const R: i32 = 4;
    let k = (left.width / 160).clamp(1, 8);
    let (l, r) = (downsample(left, k), downsample(right, k));
    let (w, h) = (l.width as i32, l.height as i32);
    let (max_dx, max_dy) = (w / 4, h / 8);
    let mut buf = Vec::new();
    let mut found = Vec::new();
    for y in (R + 2..h - R - 2).step_by(8) {
        for x in (R + 2..w - R - 2).step_by(8) {
            let mut t = Vec::new();
            for j in -R..=R {
                for i in -R..=R {
                    t.push(l.get((x + i) as u32, (y + j) as u32) as f32);
                }
            }
            if normalise(&mut t) < 6.0 {
                continue;
            }
            // best and runner-up (away from the best) ZNCC over the search window
            let mut scores = Vec::new();
            for dy in -max_dy..=max_dy {
                let yy = y + dy;
                if yy - R < 0 || yy + R >= h {
                    continue;
                }
                for dx in -max_dx..=max_dx {
                    let xx = x + dx;
                    if xx - R < 0 || xx + R >= w {
                        continue;
                    }
                    scores.push((zncc_at(&t, &r, xx, yy, R, &mut buf), dx, dy));
                }
            }
            let Some(&(best, bx, by)) = scores.iter().max_by(|a, b| a.0.total_cmp(&b.0)) else { continue };
            let second = scores
                .iter()
                .filter(|s| (s.1 - bx).abs() > 2 || (s.2 - by).abs() > 2)
                .map(|s| s.0)
                .fold(f32::MIN, f32::max);
            if best < 0.85 || best - second < 0.05 {
                continue;
            }
            // refine at full scale
            let s = k as f32;
            let (lx, ly) = ((x as f32 + 0.5) * s, (y as f32 + 0.5) * s);
            let p = Patch::new(left, lx, ly, 7);
            let a = p.align(right, lx + bx as f32 * s, ly + by as f32 * s, 30);
            if a.converged && a.zncc > 0.85 {
                found.push((lx - a.x, a.y - ly));
            }
        }
    }
    if found.len() < 8 {
        return None;
    }
    let median = |mut v: Vec<f32>| {
        v.sort_by(f32::total_cmp);
        v[v.len() / 2]
    };
    let positive = found.iter().filter(|f| f.0 > 0.0).count() as f32 / found.len() as f32;
    Some(LensOffset {
        disparity: median(found.iter().map(|f| f.0).collect()),
        dy: median(found.iter().map(|f| f.1).collect()),
        positive,
        matches: found.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lens_offset_finds_disparity_and_vertical_offset() {
        // right lens sees the scene 23 px further left and 9 px lower
        let a = noise(1280, 800, 0, 0);
        let b = noise(1280, 800, -23, 9);
        let o = lens_offset(&a, &b).expect("matches");
        assert!((o.disparity - 23.0).abs() < 0.3, "{o:?}");
        assert!((o.dy - 9.0).abs() < 0.3, "{o:?}");
        assert!(o.positive > 0.9, "{o:?}");
        // swapped halves: disparity flips sign
        let s = lens_offset(&b, &a).expect("matches");
        assert!((s.disparity + 23.0).abs() < 0.3 && s.positive < 0.1, "{s:?}");
    }

    /// Non-repeating smooth texture (bilinear value noise on an 8 px grid), content shifted by (ox, oy).
    fn noise(w: u32, h: u32, ox: i32, oy: i32) -> GrayImage {
        let hash = |i: i32, j: i32| {
            let mut v = (i as u32).wrapping_mul(0x9E37_79B1) ^ (j as u32).wrapping_mul(0x85EB_CA77);
            v ^= v >> 15;
            v = v.wrapping_mul(0x2C1B_3C6D);
            v ^= v >> 12;
            (v & 0xFF) as f32
        };
        let mut img = GrayImage::new(w, h);
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                let (fx, fy) = ((x - ox) as f32 / 8.0, (y - oy) as f32 / 8.0);
                let (i, j) = (fx.floor() as i32, fy.floor() as i32);
                let (u, v) = (fx - i as f32, fy - j as f32);
                let val = hash(i, j) * (1.0 - u) * (1.0 - v)
                    + hash(i + 1, j) * u * (1.0 - v)
                    + hash(i, j + 1) * (1.0 - u) * v
                    + hash(i + 1, j + 1) * u * v;
                img.data[(y as u32 * w + x as u32) as usize] = val.round() as u8;
            }
        }
        img
    }

    /// Smooth synthetic texture: sum of sinusoids, shifted by a known sub-pixel offset.
    fn texture(w: u32, h: u32, ox: f32, oy: f32) -> GrayImage {
        let mut img = GrayImage::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let (fx, fy) = (x as f32 + 0.5 - ox, y as f32 + 0.5 - oy);
                let v = 128.0
                    + 50.0 * (fx * 0.31).sin() * (fy * 0.23).cos()
                    + 30.0 * ((fx + fy) * 0.17).sin()
                    + 20.0 * (fx * 0.07 - fy * 0.11).cos();
                img.data[(y * w + x) as usize] = v.clamp(0.0, 255.0).round() as u8;
            }
        }
        img
    }

    #[test]
    fn recovers_subpixel_shift() {
        let a = texture(120, 120, 0.0, 0.0);
        let b = texture(120, 120, 1.37, -0.62);
        let p = Patch::new(&a, 60.0, 60.0, 8);
        let r = p.align(&b, 60.0, 60.0, 30);
        assert!(r.converged, "{r:?}");
        assert!((r.x - 61.37).abs() < 0.05, "x {}", r.x);
        assert!((r.y - 59.38).abs() < 0.05, "y {}", r.y);
        assert!(r.zncc > 0.98);
    }

    #[test]
    fn brightness_invariant() {
        let a = texture(120, 120, 0.0, 0.0);
        let mut b = texture(120, 120, 0.5, 0.25);
        for v in b.data.iter_mut() {
            *v = ((*v as f32) * 0.6 + 40.0) as u8;
        }
        let p = Patch::new(&a, 60.0, 60.0, 8);
        let r = p.align(&b, 60.0, 60.0, 30);
        assert!((r.x - 60.5).abs() < 0.06 && (r.y - 60.25).abs() < 0.06, "{r:?}");
    }
}
