//! Small image helpers: bilinear sampling, affine crops into NCHW tensors, drawing.

use crate::capture::GrayImage;

/// Bilinear sample with edge clamping. (x, y) in pixel coordinates, pixel centres at integers.
#[inline]
pub fn sample(img: &GrayImage, x: f32, y: f32) -> f32 {
    let w = img.width as i32;
    let h = img.height as i32;
    let x0 = x.floor();
    let y0 = y.floor();
    let fx = x - x0;
    let fy = y - y0;
    let (x0, y0) = (x0 as i32, y0 as i32);
    let px = |xx: i32, yy: i32| -> f32 {
        let xx = xx.clamp(0, w - 1);
        let yy = yy.clamp(0, h - 1);
        img.data[(yy * w + xx) as usize] as f32
    };
    let a = px(x0, y0) * (1.0 - fx) + px(x0 + 1, y0) * fx;
    let b = px(x0, y0 + 1) * (1.0 - fx) + px(x0 + 1, y0 + 1) * fx;
    a * (1.0 - fy) + b * fy
}

/// A rotated square crop: image point = centre + u' * size * ex + v' * size * ey,
/// where u', v' in [-0.5, 0.5] across the crop.
#[derive(Clone, Copy, Debug)]
pub struct RotatedRect {
    pub cx: f32,
    pub cy: f32,
    pub size: f32,
    /// Rotation of the crop's x axis in the image (radians, y down).
    pub angle: f32,
}

impl RotatedRect {
    /// Crop pixel (u, v) of an n×n crop -> image coordinates.
    #[inline]
    pub fn to_image(&self, u: f32, v: f32, n: f32) -> (f32, f32) {
        let (s, c) = self.angle.sin_cos();
        let a = (u / n - 0.5) * self.size;
        let b = (v / n - 0.5) * self.size;
        (self.cx + a * c - b * s, self.cy + a * s + b * c)
    }

    /// Image point -> crop pixel coordinates of an n×n crop.
    #[inline]
    pub fn to_crop(&self, x: f32, y: f32, n: f32) -> (f32, f32) {
        let (s, c) = self.angle.sin_cos();
        let dx = x - self.cx;
        let dy = y - self.cy;
        let a = dx * c + dy * s;
        let b = -dx * s + dy * c;
        ((a / self.size + 0.5) * n, (b / self.size + 0.5) * n)
    }
}

/// Write an n×n crop of a grey image into `out` (3 planes, NCHW order, replicated grey),
/// mapping 0..255 to value * scale + offset.
pub fn crop_to_nchw(img: &GrayImage, rect: &RotatedRect, n: usize, scale: f32, offset: f32, out: &mut [f32]) {
    let plane = n * n;
    assert!(out.len() >= 3 * plane);
    let nf = n as f32;
    let (s, c) = rect.angle.sin_cos();
    let step = rect.size / nf;
    for v in 0..n {
        // pixel centres: crop pixel v covers [v, v+1), centre v + 0.5
        let b = ((v as f32 + 0.5) / nf - 0.5) * rect.size;
        let a0 = (0.5 / nf - 0.5) * rect.size;
        let mut x = rect.cx + a0 * c - b * s - 0.5;
        let mut y = rect.cy + a0 * s + b * c - 0.5;
        for u in 0..n {
            let val = sample(img, x, y) * scale + offset;
            let i = v * n + u;
            out[i] = val;
            out[plane + i] = val;
            out[2 * plane + i] = val;
            x += step * c;
            y += step * s;
        }
    }
}

/// Stretch an n×n crop written by `crop_to_nchw` with values in 0..1 (3 identical planes) so
/// the middle of the crop, where the face is, spans the full range: its 2nd and 98th
/// percentiles go to 0.05 and 0.95. A face left dark by a bright room or a hood's shadow then
/// reaches the landmark model with normal contrast. Never darkens contrast (gain ≥ 1).
pub fn stretch_contrast(out: &mut [f32], n: usize) {
    let plane = n * n;
    let mut hist = [0u32; 256];
    let (a, b) = (n / 5, n - n / 5);
    for v in a..b {
        for u in a..b {
            hist[(out[v * n + u].clamp(0.0, 1.0) * 255.0) as usize] += 1;
        }
    }
    let total: u32 = hist.iter().sum();
    let pct = |p: f32| {
        let want = (p * total as f32) as u32;
        let mut acc = 0;
        for (i, &h) in hist.iter().enumerate() {
            acc += h;
            if acc > want {
                return i as f32 / 255.0;
            }
        }
        1.0
    };
    let (lo, hi) = (pct(0.02), pct(0.98));
    let gain = (0.9 / (hi - lo).max(1e-3)).max(1.0);
    let off = 0.05 - lo * gain;
    for x in &mut out[..plane] {
        *x = (*x * gain + off).clamp(0.0, 1.0);
    }
    let (first, rest) = out.split_at_mut(plane);
    rest[..plane].copy_from_slice(first);
    rest[plane..2 * plane].copy_from_slice(first);
}

/// Simple RGB canvas for debug overlays.
pub struct Canvas {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

impl Canvas {
    pub fn from_gray(img: &GrayImage) -> Canvas {
        let mut rgb = Vec::with_capacity(img.data.len() * 3);
        for &v in &img.data {
            rgb.extend_from_slice(&[v, v, v]);
        }
        Canvas { width: img.width, height: img.height, rgb }
    }

    #[inline]
    pub fn put(&mut self, x: i32, y: i32, c: [u8; 3]) {
        if x >= 0 && y >= 0 && (x as u32) < self.width && (y as u32) < self.height {
            let i = (y as usize * self.width as usize + x as usize) * 3;
            self.rgb[i..i + 3].copy_from_slice(&c);
        }
    }

    pub fn dot(&mut self, x: f32, y: f32, r: i32, c: [u8; 3]) {
        let (cx, cy) = (x.round() as i32, y.round() as i32);
        for dy in -r..=r {
            for dx in -r..=r {
                if dx * dx + dy * dy <= r * r {
                    self.put(cx + dx, cy + dy, c);
                }
            }
        }
    }

    pub fn rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, c: [u8; 3]) {
        let (x0, y0, x1, y1) = (x0.round() as i32, y0.round() as i32, x1.round() as i32, y1.round() as i32);
        for x in x0..=x1 {
            self.put(x, y0, c);
            self.put(x, y1, c);
        }
        for y in y0..=y1 {
            self.put(x0, y, c);
            self.put(x1, y, c);
        }
    }

    pub fn save_png(&self, path: &std::path::Path) -> anyhow::Result<()> {
        image::save_buffer(path, &self.rgb, self.width, self.height, image::ExtendedColorType::Rgb8)?;
        Ok(())
    }
}

/// Load any image file as 8-bit grey. `channel`: None = luminance, Some(0/1/2) = R/G/B only.
pub fn load_gray(path: &std::path::Path, channel: Option<usize>) -> anyhow::Result<GrayImage> {
    let img = image::open(path)?.to_rgb8();
    let (w, h) = img.dimensions();
    let data = img
        .pixels()
        .map(|p| match channel {
            Some(c) => p.0[c],
            None => (0.299 * p.0[0] as f32 + 0.587 * p.0[1] as f32 + 0.114 * p.0[2] as f32).round() as u8,
        })
        .collect();
    Ok(GrayImage { width: w, height: h, data })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stretch_brings_a_dark_face_to_full_range_and_keeps_planes_equal() {
        let n = 50;
        // a dark, low-contrast crop: 0.10..0.30
        let mut out = vec![0.0f32; 3 * n * n];
        for i in 0..n * n {
            let v = 0.10 + 0.20 * (i % n) as f32 / (n - 1) as f32;
            out[i] = v;
            out[n * n + i] = v;
            out[2 * n * n + i] = v;
        }
        stretch_contrast(&mut out, n);
        let p = &out[..n * n];
        let (lo, hi) = (p.iter().copied().fold(1.0, f32::min), p.iter().copied().fold(0.0, f32::max));
        assert!(lo < 0.1 && hi > 0.9, "{lo} {hi}");
        assert_eq!(&out[..n * n], &out[n * n..2 * n * n]);
        assert_eq!(&out[..n * n], &out[2 * n * n..]);
        // a crop that already spans the range is left about as it was
        let mut full: Vec<f32> = (0..3 * n * n).map(|i| ((i % (n * n)) * 7 % 50) as f32 / 49.0).collect();
        let before = full.clone();
        stretch_contrast(&mut full, n);
        assert!(full.iter().zip(&before).all(|(a, b)| (a - b).abs() < 0.1));
    }
}
