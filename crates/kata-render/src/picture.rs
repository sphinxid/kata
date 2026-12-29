//! Preparing picture files for insertion: format checks, physical size and camera orientation.

use std::io::Cursor;

use image::metadata::Orientation;
use image::{ImageDecoder, ImageFormat, ImageReader};
use kata_layout::ObjectTransform;
use kata_primitives::Twip;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PictureError {
    #[error("this picture format is not supported")]
    Unsupported,
    #[error("the picture file is damaged or too large: {0}")]
    Damaged(String),
}

/// A picture ready to be stored in a document.
#[derive(Clone, Debug)]
pub struct ImportedPicture {
    pub bytes: Vec<u8>,
    pub extension: &'static str,
    /// Physical size before `transform` is applied.
    pub width: Twip,
    pub height: Twip,
    /// Correction for photos stored sideways with an EXIF orientation tag.
    pub transform: ObjectTransform,
}

/// Validates `bytes` and works out how the picture should appear at 100%.
///
/// Formats Word cannot open inside a `.docx` are converted to PNG.
pub fn import_picture(bytes: Vec<u8>) -> Result<ImportedPicture, PictureError> {
    let reader = ImageReader::new(Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(|e| PictureError::Damaged(e.to_string()))?;
    let format = reader.format().ok_or(PictureError::Unsupported)?;
    let extension = match format {
        ImageFormat::Png | ImageFormat::WebP => "png",
        ImageFormat::Jpeg => "jpeg",
        ImageFormat::Gif => "gif",
        ImageFormat::Bmp => "bmp",
        _ => return Err(PictureError::Unsupported),
    };
    let mut decoder = reader
        .into_decoder()
        .map_err(|e| PictureError::Damaged(e.to_string()))?;
    let transform = decoder
        .orientation()
        .map_or_else(|_| ObjectTransform::default(), orientation_transform);
    let (px_w, px_h) = decoder.dimensions();
    drop(decoder);

    // Decode once up front so a truncated file is reported now instead of showing a grey box later.
    let decoded =
        image::load_from_memory(&bytes).map_err(|e| PictureError::Damaged(e.to_string()))?;
    let (dpi_x, dpi_y) = density(&bytes, format).unwrap_or((DEFAULT_DPI, DEFAULT_DPI));
    let bytes = if format == ImageFormat::WebP {
        let mut png = Vec::new();
        decoded
            .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
            .map_err(|e| PictureError::Damaged(e.to_string()))?;
        png
    } else {
        bytes
    };
    let side = |px: u32, dpi: f64| Twip::from_inches(f64::from(px) / dpi).max(Twip(1));
    Ok(ImportedPicture {
        bytes,
        extension,
        width: side(px_w, dpi_x),
        height: side(px_h, dpi_y),
        transform,
    })
}

const DEFAULT_DPI: f64 = 96.0;

/// The transform mirrors first and turns second, so tags that turn first need the opposite turn.
fn orientation_transform(orientation: Orientation) -> ObjectTransform {
    let (degrees, flip_h, flip_v) = match orientation {
        Orientation::NoTransforms => (0.0, false, false),
        Orientation::Rotate90 => (90.0, false, false),
        Orientation::Rotate180 => (180.0, false, false),
        Orientation::Rotate270 => (270.0, false, false),
        Orientation::FlipHorizontal => (0.0, true, false),
        Orientation::FlipVertical => (0.0, false, true),
        Orientation::Rotate90FlipH => (270.0, true, false),
        Orientation::Rotate270FlipH => (90.0, true, false),
    };
    ObjectTransform {
        flip_h,
        flip_v,
        ..ObjectTransform::default()
    }
    .with_degrees(degrees)
}

/// Resolution stored in the file, if it is present and plausible.
fn density(bytes: &[u8], format: ImageFormat) -> Option<(f64, f64)> {
    let (x, y) = match format {
        ImageFormat::Png => {
            let reader = png::Decoder::new(Cursor::new(bytes)).read_info().ok()?;
            let dims = reader.info().pixel_dims?;
            if dims.unit != png::Unit::Meter {
                return None;
            }
            (f64::from(dims.xppu) * 0.0254, f64::from(dims.yppu) * 0.0254)
        }
        ImageFormat::Jpeg => jfif_density(bytes)?,
        _ => return None,
    };
    let plausible = |dpi: f64| (30.0..=2400.0).contains(&dpi);
    (plausible(x) && plausible(y)).then_some((x, y))
}

/// Reads the density from a JFIF `APP0` segment, which must directly follow the start marker.
fn jfif_density(bytes: &[u8]) -> Option<(f64, f64)> {
    let header = bytes.get(..18)?;
    if header[..4] != [0xFF, 0xD8, 0xFF, 0xE0] || &header[6..11] != b"JFIF\0" {
        return None;
    }
    let scale = match header[13] {
        1 => 1.0,
        2 => 2.54,
        _ => return None,
    };
    let read = |i: usize| f64::from(u16::from_be_bytes([header[i], header[i + 1]])) * scale;
    Some((read(14), read(16)))
}
