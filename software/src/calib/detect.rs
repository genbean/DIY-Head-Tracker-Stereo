//! Checkerboard corner detection, written from scratch (no OpenCV).
//!
//! 1. Saddle-point response −det(Hessian) on a blurred image, with non-maximum suppression.
//! 2. A circle test around each candidate: exactly four alternating dark/bright arcs, and
//!    point symmetry (a checkerboard X-corner looks the same rotated 180°).
//! 3. Sub-pixel refinement by gradient orthogonality (the method of OpenCV's cornerSubPix).
//! 4. Grid growth from a seed corner, predicting each neighbour from its already-found
//!    neighbours, so perspective is handled.
//! 5. Ordering: long side first, the board's handedness, and the black top-left square.

use super::board::BoardSpec;
use crate::capture::GrayImage;
use std::collections::{HashMap, VecDeque};

/// Detected corners in board order (row-major, matching `BoardSpec::object_points`),
/// in continuous pixel coordinates.
pub type Corners = Vec<[f64; 2]>;

struct FImg {
    w: usize,
    h: usize,
    d: Vec<f32>,
}

impl FImg {
    #[inline]
    fn at(&self, x: usize, y: usize) -> f32 {
        self.d[y * self.w + x]
    }
    /// Bilinear sample at continuous coordinates (pixel centres at i + 0.5).
    fn sample(&self, x: f32, y: f32) -> f32 {
        let x = (x - 0.5).clamp(0.0, (self.w - 1) as f32);
        let y = (y - 0.5).clamp(0.0, (self.h - 1) as f32);
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let a = self.at(x0, y0) * (1.0 - fx) + self.at(x1, y0) * fx;
        let b = self.at(x0, y1) * (1.0 - fx) + self.at(x1, y1) * fx;
        a * (1.0 - fy) + b * fy
    }
}

fn blur(img: &GrayImage, sigma: f32) -> FImg {
    let (w, h) = (img.width as usize, img.height as usize);
    let r = (sigma * 3.0).ceil() as i32;
    let k: Vec<f32> = (-r..=r).map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp()).collect();
    let ks: f32 = k.iter().sum();
    let k: Vec<f32> = k.iter().map(|v| v / ks).collect();
    let mut tmp = vec![0f32; w * h];
    for y in 0..h {
        let row = &img.data[y * w..(y + 1) * w];
        for x in 0..w {
            let mut s = 0.0;
            for (t, kv) in k.iter().enumerate() {
                let xx = (x as i32 + t as i32 - r).clamp(0, w as i32 - 1) as usize;
                s += row[xx] as f32 * kv;
            }
            tmp[y * w + x] = s;
        }
    }
    let mut out = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut s = 0.0;
            for (t, kv) in k.iter().enumerate() {
                let yy = (y as i32 + t as i32 - r).clamp(0, h as i32 - 1) as usize;
                s += tmp[yy * w + x] * kv;
            }
            out[y * w + x] = s;
        }
    }
    FImg { w, h, d: out }
}

/// Saddle candidates (integer pixel positions).
fn saddle_candidates(b: &FImg) -> Vec<(usize, usize)> {
    let (w, h) = (b.w, b.h);
    let mut s = vec![0f32; w * h];
    let mut smax = 0f32;
    for y in 2..h - 2 {
        for x in 2..w - 2 {
            let c = b.at(x, y);
            let fxx = b.at(x + 1, y) - 2.0 * c + b.at(x - 1, y);
            let fyy = b.at(x, y + 1) - 2.0 * c + b.at(x, y - 1);
            let fxy = 0.25 * (b.at(x + 1, y + 1) - b.at(x - 1, y + 1) - b.at(x + 1, y - 1) + b.at(x - 1, y - 1));
            let v = fxy * fxy - fxx * fyy;
            s[y * w + x] = v;
            smax = smax.max(v);
        }
    }
    let thresh = (0.02 * smax).max(2.0);
    let nr = 3i32;
    let mut out = Vec::new();
    for y in 6..h - 6 {
        for x in 6..w - 6 {
            let v = s[y * w + x];
            if v < thresh {
                continue;
            }
            let mut is_max = true;
            'n: for dy in -nr..=nr {
                for dx in -nr..=nr {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let u = s[(y as i32 + dy) as usize * w + (x as i32 + dx) as usize];
                    if u > v || (u == v && (dy < 0 || (dy == 0 && dx < 0))) {
                        is_max = false;
                        break 'n;
                    }
                }
            }
            if is_max {
                out.push((x, y));
            }
        }
    }
    out
}

/// Four alternating arcs, and point-symmetric, on a circle of radius r.
fn circle_test(b: &FImg, x: f32, y: f32, r: f32) -> bool {
    const N: usize = 32;
    let mut v = [0f32; N];
    for (k, vk) in v.iter_mut().enumerate() {
        let a = k as f32 * std::f32::consts::TAU / N as f32;
        *vk = b.sample(x + r * a.cos(), y + r * a.sin());
    }
    let (mn, mx) = v.iter().fold((f32::MAX, f32::MIN), |(a, b), &c| (a.min(c), b.max(c)));
    if mx - mn < 25.0 {
        return false;
    }
    let mid = 0.5 * (mn + mx);
    let bits: Vec<bool> = v.iter().map(|&c| c > mid).collect();
    let transitions = (0..N).filter(|&k| bits[k] != bits[(k + 1) % N]).count();
    if transitions != 4 {
        return false;
    }
    // every arc at least 3 samples long
    let start = (0..N).find(|&k| bits[k] != bits[(k + N - 1) % N]).unwrap();
    let mut len = 0;
    for t in 0..N {
        let k = (start + t) % N;
        if t > 0 && bits[k] != bits[(k + N - 1) % N] {
            if len < 3 {
                return false;
            }
            len = 0;
        }
        len += 1;
    }
    if len < 3 {
        return false;
    }
    let sym = (0..N).filter(|&k| bits[k] == bits[(k + N / 2) % N]).count();
    sym * 4 >= N * 3
}

/// Gradient-orthogonality refinement. Returns None if it wanders off.
fn refine(b: &FImg, x0: f64, y0: f64, radius: i32) -> Option<(f64, f64)> {
    let (mut qx, mut qy) = (x0, y0);
    let sw = radius as f64 * 0.6;
    for _ in 0..12 {
        let (cx, cy) = (qx.floor() as i32, qy.floor() as i32);
        let (mut a00, mut a01, mut a11, mut b0, mut b1) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                let (px, py) = (cx + dx, cy + dy);
                if px < 1 || py < 1 || px >= b.w as i32 - 1 || py >= b.h as i32 - 1 {
                    return None;
                }
                let (ux, uy) = (px as usize, py as usize);
                let gx = 0.5 * (b.at(ux + 1, uy) - b.at(ux - 1, uy)) as f64;
                let gy = 0.5 * (b.at(ux, uy + 1) - b.at(ux, uy - 1)) as f64;
                let (fx, fy) = (px as f64 + 0.5, py as f64 + 0.5);
                let wgt = (-((fx - qx).powi(2) + (fy - qy).powi(2)) / (2.0 * sw * sw)).exp();
                let (gxx, gxy, gyy) = (gx * gx * wgt, gx * gy * wgt, gy * gy * wgt);
                a00 += gxx;
                a01 += gxy;
                a11 += gyy;
                b0 += gxx * fx + gxy * fy;
                b1 += gxy * fx + gyy * fy;
            }
        }
        let det = a00 * a11 - a01 * a01;
        if det.abs() < 1e-9 {
            return None;
        }
        let nx = (a11 * b0 - a01 * b1) / det;
        let ny = (a00 * b1 - a01 * b0) / det;
        let step = ((nx - qx).powi(2) + (ny - qy).powi(2)).sqrt();
        qx = nx;
        qy = ny;
        if ((qx - x0).powi(2) + (qy - y0).powi(2)).sqrt() > radius as f64 {
            return None;
        }
        if step < 0.005 {
            break;
        }
    }
    Some((qx, qy))
}

/// All refined X-corner candidates in the image (useful for drawing while searching).
pub fn find_xcorners(img: &GrayImage) -> Vec<[f64; 2]> {
    if img.width < 32 || img.height < 32 {
        return Vec::new();
    }
    xcorners(&blur(img, 1.2))
}

fn xcorners(b: &FImg) -> Vec<[f64; 2]> {
    let mut pts: Vec<[f64; 2]> = Vec::new();
    for (x, y) in saddle_candidates(b) {
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        if !(circle_test(b, fx, fy, 4.0) || circle_test(b, fx, fy, 6.5)) {
            continue;
        }
        let Some((rx, ry)) = refine(b, fx as f64, fy as f64, 4) else { continue };
        if pts.iter().any(|p| (p[0] - rx).powi(2) + (p[1] - ry).powi(2) < 4.0) {
            continue;
        }
        pts.push([rx, ry]);
    }
    pts
}

fn d2(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
}

fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn add(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] + b[0], a[1] + b[1]]
}

/// Is the point an X-corner at the scale of a grid with this square size (px)? The detector's
/// own test looks only 4–6.5 px around each point. Up close, the letters of the caption printed
/// under the board pass that test, and they sit where the next row of corners would be. A real
/// corner still looks like an X a third of a square away; a letter doesn't.
fn corner_at_scale(b: &FImg, p: [f64; 2], square_px: f64) -> bool {
    let r = (0.3 * square_px).clamp(4.0, 40.0) as f32;
    r <= 6.5 || circle_test(b, p[0] as f32, p[1] as f32, r)
}

/// Grow a grid from `seed`. Returns cell -> candidate index.
fn grow(b: &FImg, pts: &[[f64; 2]], seed: usize) -> Option<HashMap<(i32, i32), usize>> {
    let mut near: Vec<(f64, usize)> =
        pts.iter().enumerate().filter(|&(k, _)| k != seed).map(|(k, p)| (d2(*p, pts[seed]), k)).collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let &(du2, n1) = near.first()?;
    let u = sub(pts[n1], pts[seed]);
    let un = du2.sqrt();
    if !corner_at_scale(b, pts[seed], un) || !corner_at_scale(b, pts[n1], un) {
        return None;
    }
    let n2 = near.iter().take(8).skip(1).find(|&&(dv2, k)| {
        let v = sub(pts[k], pts[seed]);
        let vn = dv2.sqrt();
        let cos = (u[0] * v[0] + u[1] * v[1]) / (un * vn);
        cos.abs() < 0.5 && vn < 2.0 * un && vn > 0.5 * un && corner_at_scale(b, pts[k], vn)
    })?;
    let v = sub(pts[n2.1], pts[seed]);

    let mut cell: HashMap<(i32, i32), usize> = HashMap::new();
    let mut used = vec![false; pts.len()];
    cell.insert((0, 0), seed);
    cell.insert((1, 0), n1);
    cell.insert((0, 1), n2.1);
    used[seed] = true;
    used[n1] = true;
    used[n2.1] = true;
    let mut queue: VecDeque<(i32, i32)> = VecDeque::from([(0, 0), (1, 0), (0, 1)]);
    let dirs = [(1, 0), (-1, 0), (0, 1), (0, -1)];
    while let Some((i, j)) = queue.pop_front() {
        let p = pts[cell[&(i, j)]];
        for &(di, dj) in &dirs {
            let t = (i + di, j + dj);
            if cell.contains_key(&t) {
                continue;
            }
            let step = if let Some(&k) = cell.get(&(i - di, j - dj)) {
                Some(sub(p, pts[k]))
            } else {
                // a parallel pair in a neighbouring row/column
                let (oi, oj) = (dj.abs(), di.abs());
                [1, -1].iter().find_map(|&s| {
                    let a = cell.get(&(i + s * oi, j + s * oj))?;
                    let b = cell.get(&(i + s * oi + di, j + s * oj + dj))?;
                    Some(sub(pts[*b], pts[*a]))
                })
            };
            let step = step.unwrap_or(match (di, dj) {
                (1, 0) => u,
                (-1, 0) => [-u[0], -u[1]],
                (0, 1) => v,
                _ => [-v[0], -v[1]],
            });
            let pred = add(p, step);
            let s2 = step[0] * step[0] + step[1] * step[1];
            let r2 = 0.16 * s2;
            let best = pts
                .iter()
                .enumerate()
                .filter(|&(k, q)| !used[k] && d2(*q, pred) < r2)
                .min_by(|a, b| d2(*a.1, pred).total_cmp(&d2(*b.1, pred)))
                .filter(|(_, q)| corner_at_scale(b, **q, s2.sqrt()));
            if let Some((k, _)) = best {
                used[k] = true;
                cell.insert(t, k);
                queue.push_back(t);
            }
        }
    }
    Some(cell)
}

/// How far detection got, for finding out why a board is missed (`board_lab`).
#[derive(Clone, Debug, Default)]
pub struct Diagnosis {
    /// X-corner candidates found in the image.
    pub points: usize,
    /// The largest grid grown from any of the seeds tried, and its size in corners.
    pub best_cells: usize,
    pub best_dims: (usize, usize),
}

pub fn diagnose(img: &GrayImage) -> (Diagnosis, Vec<[f64; 2]>) {
    let mut d = Diagnosis::default();
    let b = blur(img, 1.2);
    let pts = xcorners(&b);
    d.points = pts.len();
    for &seed in seeds(&pts).iter() {
        let Some(cell) = grow(&b, &pts, seed) else { continue };
        if cell.len() > d.best_cells {
            let (i0, i1, j0, j1) = bounds(&cell);
            d.best_cells = cell.len();
            d.best_dims = ((i1 - i0 + 1) as usize, (j1 - j0 + 1) as usize);
        }
    }
    (d, pts)
}

/// Seeds to grow from: the 15 candidates nearest the median position.
fn seeds(pts: &[[f64; 2]]) -> Vec<usize> {
    if pts.len() < 3 {
        return Vec::new();
    }
    let mut xs: Vec<f64> = pts.iter().map(|p| p[0]).collect();
    let mut ys: Vec<f64> = pts.iter().map(|p| p[1]).collect();
    xs.sort_by(f64::total_cmp);
    ys.sort_by(f64::total_cmp);
    let med = [xs[xs.len() / 2], ys[ys.len() / 2]];
    let mut order: Vec<usize> = (0..pts.len()).collect();
    order.sort_by(|&a, &b| d2(pts[a], med).total_cmp(&d2(pts[b], med)));
    order.truncate(15);
    order
}

fn bounds(cell: &HashMap<(i32, i32), usize>) -> (i32, i32, i32, i32) {
    cell.keys().fold((i32::MAX, i32::MIN, i32::MAX, i32::MIN), |(i0, i1, j0, j1), &(i, j)| {
        (i0.min(i), i1.max(i), j0.min(j), j1.max(j))
    })
}

/// A grid that grew past the board (into print or a pattern beside it) still holds the whole
/// board: keep the one complete cols × rows block in it. None if there is no such block, or
/// more than one (then it can't tell which is the board).
fn board_window(cell: HashMap<(i32, i32), usize>, spec: &BoardSpec) -> Option<HashMap<(i32, i32), usize>> {
    let need = spec.corner_count();
    if cell.len() <= need {
        return (cell.len() == need).then_some(cell);
    }
    let (i0, i1, j0, j1) = bounds(&cell);
    let mut shapes = vec![(spec.cols as i32, spec.rows as i32)];
    if spec.cols != spec.rows {
        shapes.push((spec.rows as i32, spec.cols as i32));
    }
    let mut found: Option<(i32, i32, i32, i32)> = None;
    for (w, h) in shapes {
        for a in i0..=i1 - w + 1 {
            for b in j0..=j1 - h + 1 {
                if (a..a + w).all(|i| (b..b + h).all(|j| cell.contains_key(&(i, j)))) {
                    if found.is_some() {
                        return None;
                    }
                    found = Some((a, b, w, h));
                }
            }
        }
    }
    let (a, b, w, h) = found?;
    Some(cell.into_iter().filter(|&((i, j), _)| i >= a && i < a + w && j >= b && j < b + h).collect())
}

/// Find the board. Returns the corners in board order, or None.
pub fn detect(img: &GrayImage, spec: &BoardSpec) -> Option<Corners> {
    if img.width < 32 || img.height < 32 {
        return None;
    }
    let b = blur(img, 1.2);
    let pts = xcorners(&b);
    detect_in(img, &b, &pts, spec)
}

pub fn detect_from_points(img: &GrayImage, pts: &[[f64; 2]], spec: &BoardSpec) -> Option<Corners> {
    if img.width < 32 || img.height < 32 {
        return None;
    }
    detect_in(img, &blur(img, 1.2), pts, spec)
}

fn detect_in(img: &GrayImage, b: &FImg, pts: &[[f64; 2]], spec: &BoardSpec) -> Option<Corners> {
    let need = spec.corner_count();
    if pts.len() < need {
        return None;
    }
    for seed in seeds(pts) {
        let Some(cell) = grow(b, pts, seed) else { continue };
        let Some(cell) = board_window(cell, spec) else { continue };
        let (i0, i1, j0, j1) = bounds(&cell);
        let (ni, nj) = ((i1 - i0 + 1) as usize, (j1 - j0 + 1) as usize);
        let transpose = if (ni, nj) == (spec.cols, spec.rows) {
            false
        } else if (ni, nj) == (spec.rows, spec.cols) {
            true
        } else {
            continue;
        };
        // grid[j][i] in board orientation (i along cols)
        let get = |i: usize, j: usize| -> [f64; 2] {
            let (a, b) = if transpose { (j as i32, i as i32) } else { (i as i32, j as i32) };
            pts[cell[&(a + i0, b + j0)]]
        };
        let mut g: Vec<Vec<[f64; 2]>> =
            (0..spec.rows).map(|j| (0..spec.cols).map(|i| get(i, j)).collect()).collect();
        // handedness: i x j must point the same way as the printed board (x right, y down)
        let u = sub(g[0][1], g[0][0]);
        let v = sub(g[1][0], g[0][0]);
        if u[0] * v[1] - u[1] * v[0] < 0.0 {
            g.reverse();
        }
        // the square outside corner (0,0) must be black
        let (c00, c10, c01) = (g[0][0], g[0][1], g[1][0]);
        let u = sub(c10, c00);
        let v = sub(c01, c00);
        let sq_black = [c00[0] - 0.5 * (u[0] + v[0]), c00[1] - 0.5 * (u[1] + v[1])];
        let sq_white = [c00[0] + 0.5 * (u[0] - v[0]), c00[1] + 0.5 * (u[1] - v[1])];
        let shade = |p: [f64; 2]| crate::imgproc::sample(img, p[0] as f32 - 0.5, p[1] as f32 - 0.5);
        if shade(sq_black) > shade(sq_white) {
            g.reverse();
            for row in g.iter_mut() {
                row.reverse();
            }
        }
        return Some(g.into_iter().flatten().collect());
    }
    None
}
