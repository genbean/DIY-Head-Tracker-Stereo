//! Camera capture: Media Foundation source reader, MJPG/YUY2/GRAY decode, stereo split.

mod decode;
mod mf;

pub use decode::{decode_to_gray, DecodeError};
pub use mf::{list_devices, system_time_100ns, Camera, CameraControl, ControlRange, DeviceInfo, RawFrame};

use std::fmt;

/// An 8-bit single-channel image, row-major, tightly packed.
#[derive(Clone, Default)]
pub struct GrayImage {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

impl GrayImage {
    pub fn new(width: u32, height: u32) -> Self {
        Self { width, height, data: vec![0; (width * height) as usize] }
    }

    #[inline]
    pub fn get(&self, x: u32, y: u32) -> u8 {
        self.data[(y * self.width + x) as usize]
    }

    /// Copy a column range [x0, x0+w) into a new image.
    pub fn crop_cols(&self, x0: u32, w: u32) -> GrayImage {
        let mut out = GrayImage::new(w, self.height);
        for y in 0..self.height as usize {
            let src = y * self.width as usize + x0 as usize;
            let dst = y * w as usize;
            out.data[dst..dst + w as usize].copy_from_slice(&self.data[src..src + w as usize]);
        }
        out
    }

    pub fn save_png(&self, path: &std::path::Path) -> anyhow::Result<()> {
        image::save_buffer(path, &self.data, self.width, self.height, image::ExtendedColorType::L8)?;
        Ok(())
    }

    pub fn mean(&self) -> f32 {
        if self.data.is_empty() {
            return 0.0;
        }
        self.data.iter().map(|&v| v as u64).sum::<u64>() as f32 / self.data.len() as f32
    }
}

/// How the two sensors are delivered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StereoLayout {
    /// One frame, left half = left lens, right half = right lens.
    SideBySide,
    /// One frame, top half / bottom half.
    TopBottom,
    /// Not stereo (single sensor) – used for one-lens tests.
    Mono,
}

/// Split a decoded frame into (left, right).
pub fn split_stereo(img: &GrayImage, layout: StereoLayout, swap: bool) -> (GrayImage, GrayImage) {
    let (a, b) = match layout {
        StereoLayout::SideBySide => {
            let half = img.width / 2;
            (img.crop_cols(0, half), img.crop_cols(half, half))
        }
        StereoLayout::TopBottom => {
            let half = img.height / 2;
            let n = (img.width * half) as usize;
            (
                GrayImage { width: img.width, height: half, data: img.data[..n].to_vec() },
                GrayImage { width: img.width, height: half, data: img.data[n..2 * n].to_vec() },
            )
        }
        StereoLayout::Mono => (img.clone(), img.clone()),
    };
    if swap {
        (b, a)
    } else {
        (a, b)
    }
}

/// Four-character pixel format code as it appears in the MF subtype GUID.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct FourCC(pub u32);

impl FourCC {
    pub const MJPG: FourCC = FourCC(u32::from_le_bytes(*b"MJPG"));
    pub const YUY2: FourCC = FourCC(u32::from_le_bytes(*b"YUY2"));
    pub const NV12: FourCC = FourCC(u32::from_le_bytes(*b"NV12"));
    pub const L8: FourCC = FourCC(0x50); // MFVideoFormat_L8 = D3DFMT_L8 (80)
    pub const Y800: FourCC = FourCC(u32::from_le_bytes(*b"Y800"));
    pub const GREY: FourCC = FourCC(u32::from_le_bytes(*b"GREY"));
    pub const H264: FourCC = FourCC(u32::from_le_bytes(*b"H264"));
}

impl fmt::Display for FourCC {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let b = self.0.to_le_bytes();
        if b.iter().all(|c| c.is_ascii_graphic()) {
            write!(f, "{}", String::from_utf8_lossy(&b))
        } else {
            write!(f, "0x{:08X}", self.0)
        }
    }
}

impl fmt::Debug for FourCC {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// One native mode offered by the camera.
#[derive(Clone, Debug)]
pub struct VideoMode {
    /// Index in the source reader's native media type list.
    pub index: u32,
    pub format: FourCC,
    pub width: u32,
    pub height: u32,
    pub fps_num: u32,
    pub fps_den: u32,
}

impl VideoMode {
    pub fn fps(&self) -> f64 {
        if self.fps_den == 0 {
            0.0
        } else {
            self.fps_num as f64 / self.fps_den as f64
        }
    }
}

impl fmt::Display for VideoMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}x{} @ {:.2} fps", self.format, self.width, self.height, self.fps())
    }
}
