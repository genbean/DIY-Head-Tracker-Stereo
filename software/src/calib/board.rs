//! The printed checkerboard: geometry, printable PDF/PNG, and a renderer for synthetic tests.
//!
//! Board frame: X to the right along the printed board, Y down, Z into the paper.
//! Inner corner (i, j) sits at (i * square, j * square, 0).
//!
//! The default board has 10 × 7 squares (9 × 6 inner corners). With one even and one odd
//! side, the top-left square is black and the bottom-right one is white, so the detector
//! can tell the board from its 180° rotation and the corner order is the same in every view.

use crate::capture::GrayImage;
use crate::geom::{Intrinsics, Pose};
use nalgebra::Vector3;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoardSpec {
    /// Inner corners along the long side.
    pub cols: usize,
    /// Inner corners along the short side.
    pub rows: usize,
    /// Square size in millimetres, as measured on the print.
    pub square_mm: f64,
}

impl Default for BoardSpec {
    fn default() -> Self {
        BoardSpec { cols: 9, rows: 6, square_mm: 25.0 }
    }
}

/// A length in inches as typed from a ruler: "9.4375", "9 7/16", "9-7/16", "7/16", with or
/// without a trailing `in` or `"`.
pub fn parse_inches(s: &str) -> Option<f64> {
    let s = s.trim().trim_end_matches(['"', '″']).trim_end_matches("in").trim();
    let frac = |f: &str| -> Option<f64> {
        let (a, b) = f.split_once('/')?;
        let (a, b): (f64, f64) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
        (b > 0.0).then(|| a / b)
    };
    if let Ok(v) = s.parse::<f64>() {
        return Some(v);
    }
    if let Some(v) = frac(s) {
        return Some(v);
    }
    let (whole, f) = s.split_once([' ', '-'])?;
    Some(whole.trim().parse::<f64>().ok()? + frac(f)?)
}

impl BoardSpec {
    pub fn corner_count(&self) -> usize {
        self.cols * self.rows
    }

    /// Board-frame position of each inner corner, row-major (j outer, i inner).
    pub fn object_points(&self) -> Vec<Vector3<f64>> {
        let mut v = Vec::with_capacity(self.corner_count());
        for j in 0..self.rows {
            for i in 0..self.cols {
                v.push(Vector3::new(i as f64 * self.square_mm, j as f64 * self.square_mm, 0.0));
            }
        }
        v
    }

    /// Is the square whose top-left corner is board point (x, y) (in squares, the outer
    /// top-left board corner at (-1, -1)) black?
    fn black(&self, sx: i64, sy: i64) -> bool {
        (sx + sy).rem_euclid(2) == 0
    }

    /// Board colour (0 = black, 255 = white) at board coordinates in mm.
    /// The squares cover [-square, cols*square] × [-square, rows*square]; outside is white.
    pub fn shade_at(&self, x: f64, y: f64) -> f64 {
        let s = self.square_mm;
        let sx = (x / s + 1.0).floor() as i64;
        let sy = (y / s + 1.0).floor() as i64;
        if sx < 0 || sy < 0 || sx > self.cols as i64 || sy > self.rows as i64 {
            return 255.0;
        }
        if self.black(sx, sy) {
            0.0
        } else {
            255.0
        }
    }

    /// Squares along the long side and the short side of the printed board.
    pub fn squares_across(&self) -> (usize, usize) {
        (self.cols + 1, self.rows + 1)
    }

    /// Square size from the two sides measured across all their squares (mm), weighting each by
    /// its length: a ruler's reading error counts once per side, not once per square.
    /// A side given as 0 (not measured) is left out.
    pub fn square_from_spans(&self, long_mm: f64, short_mm: f64) -> Option<f64> {
        let (nl, ns) = self.squares_across();
        let (mut len, mut n) = (0.0, 0usize);
        if long_mm > 0.0 {
            len += long_mm;
            n += nl;
        }
        if short_mm > 0.0 {
            len += short_mm;
            n += ns;
        }
        (n > 0).then(|| len / n as f64)
    }

    /// Size of the squared area (mm).
    pub fn extent_mm(&self) -> (f64, f64) {
        ((self.cols + 1) as f64 * self.square_mm, (self.rows + 1) as f64 * self.square_mm)
    }

    /// Write a vector PDF of the board, centred on a landscape page of the given size (mm).
    pub fn write_pdf(&self, path: &Path, page_w_mm: f64, page_h_mm: f64, page_name: &str) -> anyhow::Result<()> {
        let pt = 72.0 / 25.4;
        let (bw, bh) = self.extent_mm();
        anyhow::ensure!(bw + 10.0 <= page_w_mm && bh + 20.0 <= page_h_mm, "board does not fit the page");
        let x0 = (page_w_mm - bw) / 2.0;
        let y0 = (page_h_mm - bh) / 2.0 + 4.0; // from the bottom of the page; leave room for text above
        let mut content = String::new();
        content.push_str("0 g\n");
        for sy in 0..=self.rows {
            for sx in 0..=self.cols {
                if self.black(sx as i64, sy as i64) {
                    // PDF y grows upward; board row 0 is at the top.
                    let x = (x0 + sx as f64 * self.square_mm) * pt;
                    let y = (y0 + bh - (sy + 1) as f64 * self.square_mm) * pt;
                    let s = self.square_mm * pt;
                    content.push_str(&format!("{x:.3} {y:.3} {s:.3} {s:.3} re\n"));
                }
            }
        }
        content.push_str("f\n");
        let line1 = format!(
            "Stereo Head Tracker calibration board: {} x {} inner corners, {} mm squares ({page_name}).",
            self.cols, self.rows, self.square_mm
        );
        let line2 = format!(
            "Print at Actual size / 100% (not Fit or Shrink). Check: {} squares across = {:.0} mm ({:.2} in). If not, enter what you measure in the app.",
            self.cols + 1,
            bw,
            bw / 25.4
        );
        let ty = (y0 + bh + 9.0) * pt;
        content.push_str(&format!(
            "BT /F1 10 Tf {:.3} {:.3} Td ({}) Tj ET\nBT /F1 9 Tf {:.3} {:.3} Td ({}) Tj ET\n",
            x0 * pt,
            ty + 4.0,
            line1,
            x0 * pt,
            ty - 9.0,
            line2
        ));

        let objs = [
            // PrintScaling /None: viewers that honour it (Acrobat and Reader) open the print dialog at Actual size
            "<< /Type /Catalog /Pages 2 0 R /ViewerPreferences << /PrintScaling /None >> >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.3} {:.3}] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>",
                page_w_mm * pt,
                page_h_mm * pt
            ),
            format!("<< /Length {} >>\nstream\n{}endstream", content.len(), content),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        ];
        let mut out: Vec<u8> = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (k, o) in objs.iter().enumerate() {
            offsets.push(out.len());
            write!(out, "{} 0 obj\n{}\nendobj\n", k + 1, o)?;
        }
        let xref = out.len();
        write!(out, "xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1)?;
        for off in offsets {
            write!(out, "{off:010} 00000 n \n")?;
        }
        write!(out, "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1)?;
        std::fs::write(path, out)?;
        Ok(())
    }

    /// Write a PNG of the board at `dpi` with a white margin.
    pub fn write_png(&self, path: &Path, dpi: f64, margin_mm: f64) -> anyhow::Result<()> {
        let pxmm = dpi / 25.4;
        let (bw, bh) = self.extent_mm();
        let w = ((bw + 2.0 * margin_mm) * pxmm).round() as u32;
        let h = ((bh + 2.0 * margin_mm) * pxmm).round() as u32;
        let mut img = GrayImage::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let bx = (x as f64 + 0.5) / pxmm - margin_mm - self.square_mm;
                let by = (y as f64 + 0.5) / pxmm - margin_mm - self.square_mm;
                img.data[(y * w + x) as usize] = self.shade_at(bx, by) as u8;
            }
        }
        img.save_png(path)
    }

    /// Render the board as a camera would see it (for tests): 4×4 supersampling, then a
    /// background shade where the board is not visible.
    pub fn render(&self, cam: &Intrinsics, pose: &Pose, width: u32, height: u32, background: f64) -> GrayImage {
        let mut img = GrayImage::new(width, height);
        let inv = pose.inverse();
        let ss = 4;
        let (bw, bh) = self.extent_mm();
        let margin = self.square_mm * 0.8;
        for y in 0..height {
            for x in 0..width {
                let mut acc = 0.0;
                for sy in 0..ss {
                    for sx in 0..ss {
                        let u = x as f64 + (sx as f64 + 0.5) / ss as f64;
                        let v = y as f64 + (sy as f64 + 0.5) / ss as f64;
                        let (nx, ny) = cam.undistort(u, v);
                        // Ray in camera frame -> board frame; intersect z = 0.
                        let o = inv.t;
                        let d = inv.r * Vector3::new(nx, ny, 1.0);
                        let mut val = background;
                        if d.z.abs() > 1e-9 {
                            let s = -o.z / d.z;
                            if s > 0.0 {
                                let p = o + d * s;
                                let (bx, by) = (p.x + self.square_mm, p.y + self.square_mm);
                                if bx > -margin && by > -margin && bx < bw + margin && by < bh + margin {
                                    val = 40.0 + 0.75 * self.shade_at(p.x, p.y);
                                }
                            }
                        }
                        acc += val;
                    }
                }
                img.data[(y * width + x) as usize] = (acc / (ss * ss) as f64).round().clamp(0.0, 255.0) as u8;
            }
        }
        img
    }
}
