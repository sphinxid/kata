//! Bitmaps inside metafiles. They come without the head of a file, and some are drawn in ways in
//! which one of their colors shows what is below.

use super::{emf, u16_at, u32_at, wmf};

/// Which records have a bitmap: where its description and its pixels are in the file.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(super) struct Place {
    pub head: usize,
    pub head_len: usize,
    pub bits: usize,
    pub bits_len: usize,
}

/// How the pixels of a bitmap meet what is below.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Copy,
    /// White is clear.
    And,
    /// Black is clear.
    Or,
    /// The pixels know how clear they are.
    Alpha,
}

impl Mode {
    /// The mode for one of the codes of Windows; `None` if the bitmap does not matter.
    pub fn of(operation: u32) -> Option<Self> {
        match operation {
            0x0088_00C6 => Some(Self::And),
            0x00EE_0086 | 0x0066_0046 | 0x00BB_0226 => Some(Self::Or),
            // Only the brush, black, white or nothing at all
            0x00F0_0021 | 0x0000_0042 | 0x00FF_0062 | 0x00AA_0029 | 0x0055_0009 => None,
            _ => Some(Self::Copy),
        }
    }

    pub fn letter(self) -> char {
        match self {
            Self::Copy => 'c',
            Self::And => 'a',
            Self::Or => 'o',
            Self::Alpha => 't',
        }
    }
}

/// Bytes of the description of a bitmap with its colors.
pub(super) fn head_len(head: &[u8], indexed_by_palette: bool) -> Option<usize> {
    let size = u32_at(head, 0)? as usize;
    if size == 12 {
        let depth = u16_at(head, 10)?;
        let colors = if depth <= 8 { 1_usize << depth } else { 0 };
        return Some(12 + colors * if indexed_by_palette { 2 } else { 3 });
    }
    let depth = u16_at(head, 14)?;
    let used = u32_at(head, 32)? as usize;
    let colors = match depth {
        1 | 4 | 8 if used == 0 => 1 << depth,
        _ => used.min(256),
    };
    // Masks of the colors follow the short description.
    let masks = if size == 40 && u32_at(head, 16)? == 3 {
        12
    } else {
        0
    };
    Some(size + masks + colors * if indexed_by_palette { 2 } else { 4 })
}

/// Width and height in pixels.
pub(super) fn dimensions(head: &[u8]) -> Option<(f64, f64)> {
    if u32_at(head, 0)? == 12 {
        return Some((f64::from(u16_at(head, 4)?), f64::from(u16_at(head, 6)?)));
    }
    let side = |at| u32_at(head, at).map(|v| f64::from((v as i32).unsigned_abs()));
    Some((side(4)?, side(8)?))
}

/// The bitmap `n` of a metafile as a file that any program can read.
pub(super) fn read(bytes: &[u8], n: usize, mode: &str) -> Option<Vec<u8>> {
    let place = if emf::is_emf(bytes) {
        emf::bitmaps(bytes).nth(n)?
    } else {
        wmf::bitmaps(bytes).nth(n)?
    };
    let part = |from: usize, len: usize| bytes.get(from..from.checked_add(len)?);
    let head = part(place.head, place.head_len)?;
    let bits = part(place.bits, place.bits_len)
        .or_else(|| bytes.get(place.bits..))
        .unwrap_or(&[]);
    let packing = if u32_at(head, 0)? >= 40 {
        u32_at(head, 16)?
    } else {
        0
    };
    // A whole JPEG or PNG file in place of the pixels
    if matches!(packing, 4 | 5) {
        return Some(bits.to_vec());
    }
    let clear: Option<fn(&mut [u8; 4])> = match mode {
        "a" => Some(|p| {
            if p[..3] == [255; 3] {
                p[3] = 0;
            }
        }),
        "o" => Some(|p| {
            if p[..3] == [0; 3] {
                p[3] = 0;
            }
        }),
        _ => None,
    };
    if let Some(clear) = clear
        && let Some((mut pixels, w, h)) = pixels(head, bits)
    {
        pixels.as_chunks_mut::<4>().0.iter_mut().for_each(clear);
        return Some(with_clear_parts(&pixels, w, h));
    }
    if mode == "t"
        && u16_at(head, 14) == Some(32)
        && let Some((mut pixels, w, h)) = pixels(head, bits)
    {
        // The colors were already made darker where the picture is clear.
        let rows = h as usize;
        let stride = w as usize * 4;
        let up = u32_at(head, 8)? as i32 > 0;
        for (y, row) in pixels.chunks_exact_mut(stride.max(1)).enumerate() {
            let from = if up { rows - 1 - y } else { y } * stride;
            for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let alpha = bits.get(from + x * 4 + 3).copied().unwrap_or(255);
                for c in &mut pixel[..3] {
                    let full = u32::from(*c) * 255;
                    *c = full.checked_div(u32::from(alpha)).unwrap_or(0).min(255) as u8;
                }
                pixel[3] = alpha;
            }
        }
        return Some(with_clear_parts(&pixels, w, h));
    }
    let start = 14 + head.len();
    let mut out = Vec::with_capacity(start + bits.len());
    out.extend(b"BM");
    out.extend(((start + bits.len()) as u32).to_le_bytes());
    out.extend([0; 4]);
    out.extend((start as u32).to_le_bytes());
    out.extend_from_slice(head);
    out.extend_from_slice(bits);
    Some(out)
}

/// A bitmap file of 32 bits a pixel that says how clear each is.
fn with_clear_parts(pixels: &[u8], w: u32, h: u32) -> Vec<u8> {
    const HEAD: u32 = 108;
    let mut out = b"BM".to_vec();
    out.extend((14 + HEAD + pixels.len() as u32).to_le_bytes());
    out.extend([0; 4]);
    out.extend((14 + HEAD).to_le_bytes());
    out.extend(HEAD.to_le_bytes());
    out.extend(w.to_le_bytes());
    out.extend((-(h as i32)).to_le_bytes());
    out.extend([1, 0, 32, 0]);
    out.extend(3_u32.to_le_bytes());
    out.extend([0; 20]);
    for mask in [0xFF_u32, 0xFF00, 0xFF_0000, 0xFF00_0000] {
        out.extend(mask.to_le_bytes());
    }
    out.extend(b"BGRs");
    out.resize(14 + HEAD as usize, 0);
    out.extend_from_slice(pixels);
    out
}

/// Pixels as red, green, blue and alpha from the top. Packed ones are not read.
pub(super) fn pixels(head: &[u8], bits: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    let short = u32_at(head, 0)? == 12;
    let (w, h) = dimensions(head)?;
    let (w, h) = (w as usize, h as usize);
    let depth = usize::from(u16_at(head, if short { 10 } else { 14 })?);
    let packing = if short { 0 } else { u32_at(head, 16)? };
    if w == 0 || h == 0 || w.checked_mul(h)? > 100_000_000 || !matches!(packing, 0 | 3) {
        return None;
    }
    let size = u32_at(head, 0)? as usize;
    let stride = (w * depth).div_ceil(32) * 4;
    // Enough rows to be worth it: the rest stays white.
    if bits.len() < stride {
        return None;
    }
    let up = short || u32_at(head, 8)? as i32 > 0;
    let entry = if short { 3 } else { 4 };
    let color = |n: usize| {
        let at = size + n * entry;
        head.get(at..at + 3).map_or([0; 3], |c| [c[2], c[1], c[0]])
    };
    let mask = |n: usize, usual: u32| {
        if packing == 3 {
            u32_at(head, 40 + n * 4).unwrap_or(usual)
        } else {
            usual
        }
    };
    let masks = if depth == 16 {
        [mask(0, 0x7C00), mask(1, 0x3E0), mask(2, 0x1F)]
    } else {
        [mask(0, 0xFF_0000), mask(1, 0xFF00), mask(2, 0xFF)]
    };
    let part = |value: u32, mask: u32| {
        let most = mask.checked_shr(mask.trailing_zeros()).unwrap_or(0);
        let own = (value & mask)
            .checked_shr(mask.trailing_zeros())
            .unwrap_or(0);
        (u64::from(own) * 255)
            .checked_div(u64::from(most))
            .unwrap_or(0) as u8
    };
    let mut out = vec![255; w * h * 4];
    for y in 0..h {
        let from = if up { h - 1 - y } else { y } * stride;
        let Some(row) = bits.get(from..from + stride) else {
            continue;
        };
        for x in 0..w {
            let rgb = match depth {
                1 | 4 | 8 => {
                    let per_byte = 8 / depth;
                    let shift = 8 - depth * (x % per_byte + 1);
                    let value = row[x / per_byte] >> shift;
                    color(usize::from(value) & ((1 << depth) - 1))
                }
                16 => {
                    let value = u32::from(u16_at(row, x * 2)?);
                    masks.map(|m| part(value, m))
                }
                24 => [row[x * 3 + 2], row[x * 3 + 1], row[x * 3]],
                32 => {
                    let value = u32_at(row, x * 4)?;
                    masks.map(|m| part(value, m))
                }
                _ => return None,
            };
            out[(y * w + x) * 4..][..3].copy_from_slice(&rgb);
        }
    }
    Some((out, w as u32, h as u32))
}
