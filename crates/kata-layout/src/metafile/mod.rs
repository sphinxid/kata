//! Draws the vector pictures of Windows: metafiles (WMF) and enhanced metafiles (EMF).
//!
//! Such a file is a list of calls to the graphics library of Windows. `player` follows them and
//! turns them into the lines, areas and words of a page, so that the picture is sharp in any size.

mod bitmap;
mod emf;
mod player;
mod wmf;

use kata_model::{ImageCrop, ObjectTransform};
use kata_primitives::{RectTwip, Twip};

use crate::display::DrawCommand;
use crate::fonts::FontDatabase;
use player::Player;

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    let bytes = b.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn i16_at(b: &[u8], at: usize) -> Option<f64> {
    u16_at(b, at).map(|v| f64::from(v as i16))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    let bytes = b.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn i32_at(b: &[u8], at: usize) -> Option<f64> {
    u32_at(b, at).map(|v| f64::from(v as i32))
}

fn f32_at(b: &[u8], at: usize) -> Option<f64> {
    let value = f64::from(f32::from_bits(u32_at(b, at)?));
    value.is_finite().then_some(value)
}

/// Whether these are the bytes of a vector picture of Windows.
pub fn is_metafile(bytes: &[u8]) -> bool {
    emf::is_emf(bytes) || wmf::is_wmf(bytes)
}

/// Whether the file is an enhanced one.
pub fn is_enhanced(bytes: &[u8]) -> bool {
    emf::is_emf(bytes)
}

/// Width and height of the picture, if the file tells them.
pub fn metafile_size(bytes: &[u8]) -> Option<(Twip, Twip)> {
    let (w, h) = if emf::is_emf(bytes) {
        emf::size(bytes)?
    } else {
        wmf::size(bytes)?
    };
    let side = |points: f64| Twip((points * 20.0).round().clamp(1.0, 1e6) as i32);
    Some((side(w), side(h)))
}

/// `drawing.emf#2c` is the third bitmap in that file: the file, the place and the mode.
fn parts(media_id: &str) -> Option<(&str, usize, &str)> {
    let (file, which) = media_id.rsplit_once('#')?;
    let (place, mode) = which.split_at(which.find(|c: char| !c.is_ascii_digit())?);
    let known = matches!(mode, "c" | "a" | "o" | "t");
    Some((file, place.parse().ok().filter(|_| known)?, mode))
}

/// The name of the file in which a drawn picture is.
pub fn picture_file(media_id: &str) -> &str {
    parts(media_id).map_or(media_id, |(file, ..)| file)
}

/// The bytes of a drawn picture, from those of its file.
pub fn picture_bytes<'a>(media_id: &str, file: &'a [u8]) -> Option<std::borrow::Cow<'a, [u8]>> {
    match parts(media_id) {
        Some((_, place, mode)) if is_metafile(file) => {
            bitmap::read(file, place, mode).map(Into::into)
        }
        _ => Some(file.into()),
    }
}

/// Draws a metafile in the frame `rect`.
pub(crate) fn metafile_commands(
    bytes: &[u8],
    media_id: &str,
    fonts: &FontDatabase,
    rect: RectTwip,
    crop: ImageCrop,
    transform: ObjectTransform,
) -> Vec<DrawCommand> {
    let share = |permille: u16| f64::from(permille.min(990)) / 1000.0;
    let [x, y, w, h] = [rect.x, rect.y, rect.width, rect.height].map(|v| f64::from(v.0) / 20.0);
    let (left, top) = (share(crop.left_permille), share(crop.top_permille));
    let whole = (
        w / (1.0 - left - share(crop.right_permille)).max(0.01),
        h / (1.0 - top - share(crop.bottom_permille)).max(0.01),
    );
    let frame = [x - left * whole.0, y - top * whole.1, whole.0, whole.1];
    let mut player = Player::new(fonts, media_id, frame);
    if emf::is_emf(bytes) {
        emf::play(bytes, &mut player);
    } else {
        wmf::play(bytes, &mut player);
    }
    let mut out = Vec::new();
    let turns = !transform.is_identity();
    if turns {
        out.push(DrawCommand::PushTransform {
            frame: rect,
            transform,
        });
    }
    out.push(DrawCommand::PushClip(rect));
    out.extend(player.finish());
    out.push(DrawCommand::PopClip);
    if turns {
        out.push(DrawCommand::PopTransform);
    }
    out
}

#[cfg(test)]
mod tests;
