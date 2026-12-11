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

#[cfg(test)]
mod tests {
    use super::*;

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
