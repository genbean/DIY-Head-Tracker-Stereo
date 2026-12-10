//! Renders synthetic stereo sequences through a known calibration, for testing the app
//! without the camera:
//!   board/  a checkerboard held still in 20 poses (for the calibration wizard)
//!   face/   a face turning with known yaw and pitch (for tracking): the photo given 3D relief
//!           from the landmark model's own depth estimate, rendered with a z-buffer
//!   truth.json (the calibration used), face_truth.csv (pose per frame)
//!
//! Usage: make_testdata [OUT_DIR]   (default testdata/synthetic)

use anyhow::{Context, Result};
use nalgebra::{Matrix3, Rotation3, Vector3};
use std::io::Write;
use std::path::{Path, PathBuf};
use stereo_headtracker::calib::{BoardSpec, StereoCalibration};
use stereo_headtracker::capture::GrayImage;
use stereo_headtracker::face::{regions, FaceTracker, Provider};
use stereo_headtracker::geom::{Intrinsics, Pose};
use stereo_headtracker::imgproc::load_gray;

const W: u32 = 1280;
const H: u32 = 800;
const SS: usize = 2;

fn truth() -> StereoCalibration {
    let mut c = StereoCalibration::nominal(W, H, 70.0, 64.0);
    c.left = Intrinsics { fx: 905.0, fy: 906.0, cx: 641.0, cy: 398.0, dist: [-0.09, 0.03, 0.0004, -0.0003, 0.0] };
    c.right = Intrinsics { fx: 910.0, fy: 911.0, cx: 636.0, cy: 404.0, dist: [-0.085, 0.025, -0.0002, 0.0005, 0.0] };
    c.rvec = [0.003, -0.008, 0.002];
    c.tvec = [-64.3, 0.35, 0.7];
    c.nominal = false;
    c.rms = 0.0;
    c.rms_left = 0.0;
    c.rms_right = 0.0;
    c
}

/// Unit-z rays (normalised coordinates) for SS×SS samples per pixel.
fn rays(k: &Intrinsics) -> Vec<[f32; 2]> {
    let mut v = Vec::with_capacity((W * H) as usize * SS * SS);
    for y in 0..H {
        for x in 0..W {
            for sy in 0..SS {
                for sx in 0..SS {
                    let u = x as f64 + (sx as f64 + 0.5) / SS as f64;
                    let w = y as f64 + (sy as f64 + 0.5) / SS as f64;
                    let (a, b) = k.undistort(u, w);
                    v.push([a as f32, b as f32]);
                }
            }
        }
    }
    v
}

/// Render a textured plane (plane frame -> camera `pose`); `tex(x_mm, y_mm)` gives the shade.
fn render(rays: &[[f32; 2]], pose: &Pose, tex: &(dyn Fn(f64, f64) -> Option<f64> + Sync), background: f64) -> GrayImage {
    let mut img = GrayImage::new(W, H);
    let inv = pose.inverse();
    let rows = img.data.chunks_mut(W as usize).enumerate().collect::<Vec<_>>();
    let threads = std::thread::available_parallelism().map_or(8, |n| n.get());
    let per = (rows.len() + threads - 1) / threads;
    let mut rows = rows;
    std::thread::scope(|s| {
        while !rows.is_empty() {
            let chunk: Vec<_> = rows.drain(..per.min(rows.len())).collect();
            s.spawn(move || {
                for (y, row) in chunk {
                    for (x, px) in row.iter_mut().enumerate() {
                        let mut acc = 0.0;
                        for k in 0..SS * SS {
                            let r = rays[(y * W as usize + x) * SS * SS + k];
                            let d = inv.r * Vector3::new(r[0] as f64, r[1] as f64, 1.0);
                            let o = inv.t;
                            let mut val = background;
                            if d.z.abs() > 1e-9 {
                                let t = -o.z / d.z;
                                if t > 0.0 {
                                    let p = o + d * t;
                                    if let Some(v) = tex(p.x, p.y) {
                                        val = v;
                                    }
                                }
                            }
                            acc += val;
                        }
                        *px = (acc / (SS * SS) as f64).round().clamp(0.0, 255.0) as u8;
                    }
                }
            });
        }
    });
    img
}

fn add_noise(img: &mut GrayImage, sigma: f64, seed: &mut u64) {
    for v in img.data.iter_mut() {
        let mut n = 0.0;
        for _ in 0..4 {
            *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            n += (*seed >> 11) as f64 / (1u64 << 53) as f64;
        }
        *v = (*v as f64 + (n - 2.0) * 1.732 * sigma).round().clamp(0.0, 255.0) as u8;
    }
}

fn save_pair(dir: &Path, i: usize, l: &GrayImage, r: &GrayImage) -> Result<()> {
    l.save_png(&dir.join(format!("left_{i:04}.png")))?;
    r.save_png(&dir.join(format!("right_{i:04}.png")))?;
    Ok(())
}

fn board_sequence(out: &Path, cal: &StereoCalibration, rl: &[[f32; 2]], rr: &[[f32; 2]]) -> Result<()> {
    let dir = out.join("board");
    std::fs::create_dir_all(&dir)?;
    let spec = BoardSpec::default();
    let (bw, bh) = ((spec.cols - 1) as f64 * spec.square_mm, (spec.rows - 1) as f64 * spec.square_mm);
    let tex = |x: f64, y: f64| -> Option<f64> {
        let m = spec.square_mm * 1.8;
        (x > -m && y > -m && x < bw + m && y < bh + m).then(|| 35.0 + 0.8 * spec.shade_at(x, y))
    };
    let rel = cal.right_from_left();
    let mut seed = 3u64;
    let mut frame = 0;
    // a grid of positions with varied tilts, like a user would sweep the board
    let spots = [(-0.6, -0.5), (0.0, -0.5), (0.6, -0.5), (-0.6, 0.0), (0.0, 0.0), (0.6, 0.0), (-0.6, 0.5), (0.0, 0.5), (0.6, 0.5)];
    let tilts = [(0.0, 0.0), (0.45, 0.0), (-0.45, 0.0), (0.0, 0.45), (0.0, -0.45), (0.3, 0.3), (-0.3, 0.35), (0.35, -0.3)];
    for p in 0..20 {
        let (sx, sy) = spots[p % spots.len()];
        let (tx, ty) = tilts[p % tilts.len()];
        let z = 500.0 + 300.0 * ((p * 7) % 5) as f64 / 4.0;
        let r = Rotation3::from_scaled_axis(Vector3::new(tx, ty, 0.25 * ((p % 3) as f64 - 1.0)));
        let centre = Vector3::new(32.0 + sx * 0.36 * z, sy * 0.26 * z, z);
        let pose = Pose { r, t: centre - r * Vector3::new(bw / 2.0, bh / 2.0, 0.0) };
        let mut l = render(rl, &pose, &tex, 70.0);
        let mut r_img = render(rr, &rel.compose(&pose), &tex, 70.0);
        add_noise(&mut l, 1.5, &mut seed);
        add_noise(&mut r_img, 1.5, &mut seed);
        for _ in 0..18 {
            save_pair(&dir, frame, &l, &r_img)?;
            frame += 1;
        }
        // board out of view between poses
        let blank = GrayImage { width: W, height: H, data: vec![70; (W * H) as usize] };
        for _ in 0..3 {
            save_pair(&dir, frame, &blank, &blank)?;
            frame += 1;
        }
        print!("\rboard pose {}/20", p + 1);
        std::io::stdout().flush().ok();
    }
    println!();
    Ok(())
}

/// Head-frame rotation (yaw about up, pitch about right) -> camera-frame rotation.
fn head_to_cam(yaw_deg: f64, pitch_deg: f64) -> Rotation3<f64> {
    let s = Matrix3::from_diagonal(&Vector3::new(-1.0, -1.0, 1.0));
    let rh = Rotation3::from_axis_angle(&Vector3::y_axis(), yaw_deg.to_radians())
        * Rotation3::from_axis_angle(&Vector3::x_axis(), pitch_deg.to_radians());
    Rotation3::from_matrix_unchecked(s * rh.matrix() * s)
}

/// A 3D face from the photo: depth from the landmark model's own z estimate, interpolated over
/// the photo (inverse-distance weighting), flattening out behind the face away from it.
struct Face3d {
    w: usize,
    h: usize,
    shade: Vec<f32>,
    /// (x, y, z) mm per texel, face centre at the origin, z away from the camera
    pts: Vec<[f32; 3]>,
}

fn face_model(photo_path: &Path) -> Result<Face3d> {
    let photo = load_gray(photo_path, None)?;
    let mut ft = FaceTracker::new(&stereo_headtracker::settings::model_dir(), Provider::Cpu, 1)?;
    let lm = ft.process(&[&photo])?.remove(0).context("no face in the photo")?;
    let iod = lm.iod() as f64;
    let mm = 63.0 / iod;
    let rig: Vec<[f32; 3]> = regions::RIGID.iter().map(|&i| lm.points[i]).collect();
    let n = rig.len() as f32;
    let (cx, cy, cz) = rig.iter().fold((0.0, 0.0, 0.0), |a, p| (a.0 + p[0] / n, a.1 + p[1] / n, a.2 + p[2] / n));
    let face: Vec<[f32; 3]> = lm.points[..468].to_vec();
    let zback = face.iter().map(|p| p[2]).fold(f32::MIN, f32::max);
    println!("photo IOD {iod:.1} px -> {mm:.3} mm/px; nose relief {:.1} mm", (zback - lm.points[1][2]) as f64 * mm);
    let (w, h) = (photo.width as usize, photo.height as usize);
    let mut pts = vec![[0f32; 3]; w * h];
    let rows: Vec<(usize, &mut [[f32; 3]])> = pts.chunks_mut(w).enumerate().collect();
    let threads = std::thread::available_parallelism().map_or(8, |n| n.get());
    let mut rows = rows;
    let per = (rows.len() + threads - 1) / threads;
    std::thread::scope(|s| {
        while !rows.is_empty() {
            let chunk: Vec<_> = rows.drain(..per.min(rows.len())).collect();
            let face = &face;
            s.spawn(move || {
                for (v, row) in chunk {
                    for (u, out) in row.iter_mut().enumerate() {
                        let (x, y) = (u as f32 + 0.5, v as f32 + 0.5);
                        let (mut sw, mut sz, mut dmin) = (0.0f32, 0.0f32, f32::MAX);
                        for p in face {
                            let d2 = (p[0] - x).powi(2) + (p[1] - y).powi(2);
                            dmin = dmin.min(d2);
                            let wgt = 1.0 / (d2 + 4.0).powi(2);
                            sw += wgt;
                            sz += wgt * p[2];
                        }
                        let z_in = sz / sw;
                        // blend to a flat background 10-60 px outside the landmarks
                        let t = ((dmin.sqrt() - 10.0) / 50.0).clamp(0.0, 1.0);
                        let t = t * t * (3.0 - 2.0 * t);
                        let z = z_in * (1.0 - t) + (zback + 10.0) * t;
                        *out = [(x - cx) * mm as f32, (y - cy) * mm as f32, (z - cz) * mm as f32];
                    }
                }
            });
        }
    });
    let shade = photo.data.iter().map(|&v| 0.85 * v as f32).collect();
    Ok(Face3d { w, h, shade, pts })
}

/// Splat the textured surface into a camera image with a z-buffer (3x3 samples per texel).
fn render_face(face: &Face3d, k: &Intrinsics, pose: &Pose, background: f32) -> GrayImage {
    let (iw, ih) = (W as usize, H as usize);
    let mut zbuf = vec![f32::MAX; iw * ih];
    let mut proj = Vec::with_capacity(face.w * face.h * 9);
    let at = |u: usize, v: usize| face.pts[v.min(face.h - 1) * face.w + u.min(face.w - 1)];
    for v in 0..face.h {
        for u in 0..face.w {
            let p0 = at(u, v);
            let (px, py) = (at(u + 1, v), at(u, v + 1));
            for sy in 0..3 {
                for sx in 0..3 {
                    let (a, b) = ((sx as f32 - 1.0) / 3.0, (sy as f32 - 1.0) / 3.0);
                    let q = Vector3::new(
                        (p0[0] + a * (px[0] - p0[0]) + b * (py[0] - p0[0])) as f64,
                        (p0[1] + a * (px[1] - p0[1]) + b * (py[1] - p0[1])) as f64,
                        (p0[2] + a * (px[2] - p0[2]) + b * (py[2] - p0[2])) as f64,
                    );
                    let c = pose.apply(&q);
                    let Some((x, y)) = k.project(&c) else { continue };
                    if x < 0.0 || y < 0.0 || x >= iw as f64 || y >= ih as f64 {
                        continue;
                    }
                    let i = y as usize * iw + x as usize;
                    let z = c.z as f32;
                    if z < zbuf[i] {
                        zbuf[i] = z;
                    }
                    proj.push((i as u32, z, face.shade[v * face.w + u]));
                }
            }
        }
    }
    let mut acc = vec![0f32; iw * ih];
    let mut cnt = vec![0u16; iw * ih];
    for &(i, z, s) in &proj {
        let i = i as usize;
        if z < zbuf[i] + 3.0 {
            acc[i] += s;
            cnt[i] += 1;
        }
    }
    let data = acc
        .iter()
        .zip(&cnt)
        .map(|(&a, &c)| if c > 0 { (a / c as f32).round().clamp(0.0, 255.0) as u8 } else { background as u8 })
        .collect();
    GrayImage { width: W, height: H, data }
}

fn face_sequence(out: &Path, cal: &StereoCalibration, photo_path: &Path) -> Result<()> {
    let dir = out.join("face");
    std::fs::create_dir_all(&dir)?;
    let face = face_model(photo_path)?;
    let face_at = Vector3::new(32.0, 30.0, 650.0);
    let pivot = face_at + Vector3::new(0.0, 0.0, 95.0);
    let rel = cal.right_from_left();
    let fps = 30.0;
    let frames = 180usize;
    let motion = |i: usize| {
        let t = i as f64 / fps;
        let m = (t - 1.5).max(0.0);
        (t, 15.0 * (std::f64::consts::TAU * m / 4.5).sin(), 6.0 * (std::f64::consts::TAU * 2.0 * m / 4.5).sin())
    };
    let mut csv = String::from("frame,t,yaw_deg,pitch_deg\n");
    for i in 0..frames {
        let (t, yaw, pitch) = motion(i);
        csv += &format!("{i},{t:.4},{yaw:.4},{pitch:.4}\n");
    }
    std::fs::write(out.join("face_truth.csv"), csv)?;
    let threads = std::thread::available_parallelism().map_or(8, |n| n.get()).min(12);
    let done = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for th in 0..threads {
            let (face, dir, done) = (&face, &dir, &done);
            s.spawn(move || {
                for i in (th..frames).step_by(threads) {
                    let (_, yaw, pitch) = motion(i);
                    let rc = head_to_cam(yaw, pitch);
                    let pose = Pose { r: rc, t: pivot + rc * (face_at - pivot) };
                    let mut l = render_face(face, &cal.left, &pose, 25.0);
                    let mut r = render_face(face, &cal.right, &rel.compose(&pose), 25.0);
                    let mut seed = 17 + i as u64 * 7919;
                    add_noise(&mut l, 2.0, &mut seed);
                    add_noise(&mut r, 2.0, &mut seed);
                    save_pair(dir, i, &l, &r).expect("save");
                    let d = done.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                    print!("\rface frame {d}/{frames}");
                    std::io::stdout().flush().ok();
                }
            });
        }
    });
    println!();
    Ok(())
}

fn main() -> Result<()> {
    let out = std::env::args().nth(1).filter(|a| !a.starts_with("--")).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("testdata/synthetic"));
    std::fs::create_dir_all(&out)?;
    let cal = truth();
    cal.save(&out.join("truth.json"))?;
    println!("precomputing rays...");
    let rl = rays(&cal.left);
    let rr = rays(&cal.right);
    if !std::env::args().any(|a| a == "--face-only") {
        board_sequence(&out, &cal, &rl, &rr)?;
    }
    face_sequence(&out, &cal, Path::new("testdata/downloads/portrait.jpg"))?;
    println!("wrote {}", out.display());
    Ok(())
}
