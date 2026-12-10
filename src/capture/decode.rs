use super::{FourCC, GrayImage};
use zune_core::colorspace::ColorSpace;
use zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

#[derive(Debug)]
pub enum DecodeError {
    Unsupported(FourCC),
    Jpeg(String),
    Size { expected: usize, got: usize },
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DecodeError::Unsupported(c) => write!(f, "unsupported pixel format {c}"),
            DecodeError::Jpeg(e) => write!(f, "jpeg decode: {e}"),
            DecodeError::Size { expected, got } => write!(f, "buffer size {got}, expected {expected}"),
        }
    }
}
impl std::error::Error for DecodeError {}

/// Decode a raw camera buffer into 8-bit luma.
pub fn decode_to_gray(format: FourCC, width: u32, height: u32, buf: &[u8], out: &mut GrayImage) -> Result<(), DecodeError> {
    let n = (width * height) as usize;
    match format {
        FourCC::MJPG => {
            let opts = DecoderOptions::default()
                .jpeg_set_out_colorspace(ColorSpace::Luma)
                .set_strict_mode(false);
            let mut dec = JpegDecoder::new_with_options(buf, opts);
            let pixels = dec.decode().map_err(|e| DecodeError::Jpeg(format!("{e:?}")))?;
            let (w, h) = dec.dimensions().ok_or_else(|| DecodeError::Jpeg("no dimensions".into()))?;
            out.width = w as u32;
            out.height = h as u32;
            out.data = pixels;
            Ok(())
        }
        FourCC::YUY2 => {
            if buf.len() < n * 2 {
                return Err(DecodeError::Size { expected: n * 2, got: buf.len() });
            }
            out.width = width;
            out.height = height;
            out.data.clear();
            out.data.extend(buf[..n * 2].iter().step_by(2));
            Ok(())
        }
        FourCC::NV12 | FourCC::L8 | FourCC::Y800 | FourCC::GREY => {
            if buf.len() < n {
                return Err(DecodeError::Size { expected: n, got: buf.len() });
            }
            out.width = width;
            out.height = height;
            out.data.clear();
            out.data.extend_from_slice(&buf[..n]);
            Ok(())
        }
        other => Err(DecodeError::Unsupported(other)),
    }
}
