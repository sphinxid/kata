//! How large a picture is, read from the start of its file.

fn u16_big(bytes: &[u8], at: usize) -> Option<u32> {
    let part = bytes.get(at..at + 2)?;
    Some(u32::from(u16::from_be_bytes([part[0], part[1]])))
}

fn u32_big(bytes: &[u8], at: usize) -> Option<u32> {
    let part = bytes.get(at..at + 4)?;
    Some(u32::from_be_bytes(part.try_into().ok()?))
}

/// Goes through the parts of a JPEG file to the one that tells its size.
fn jpeg(bytes: &[u8]) -> Option<[u32; 2]> {
    let mut at = 2;
    loop {
        if *bytes.get(at)? != 0xFF {
            return None;
        }
        let kind = *bytes.get(at + 1)?;
        match kind {
            // Filling bytes and parts without a length
            0xFF => at += 1,
            0x01 | 0xD0..=0xD8 => at += 2,
            0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => {
                return Some([u16_big(bytes, at + 7)?, u16_big(bytes, at + 5)?]);
            }
            _ => at += 2 + u16_big(bytes, at + 2)?.max(2) as usize,
        }
    }
}

/// Across and down in pixels, or `None` for a file that is no picture known here.
pub fn pixels(bytes: &[u8]) -> Option<[u32; 2]> {
    let little = |at: usize, len: usize| {
        let part = bytes.get(at..at + len)?;
        Some(part.iter().rev().fold(0, |sum, b| sum << 8 | u32::from(*b)))
    };
    let size = match bytes {
        [0x89, b'P', b'N', b'G', ..] => [u32_big(bytes, 16)?, u32_big(bytes, 20)?],
        [0xFF, 0xD8, ..] => jpeg(bytes)?,
        [b'G', b'I', b'F', ..] => [little(6, 2)?, little(8, 2)?],
        [b'B', b'M', ..] => {
            // A height below zero means that the first line is the top one.
            let height = little(22, 4)? as i32;
            [little(18, 4)?, height.unsigned_abs()]
        }
        _ => return None,
    };
    size.iter().all(|v| *v > 0).then_some(size)
}

#[cfg(test)]
mod tests {
    use super::pixels;

    #[test]
    fn the_size_of_a_picture_is_read_from_its_start() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        png.extend([0, 0, 1, 0, 0, 0, 0, 200]);
        assert_eq!(pixels(&png), Some([256, 200]));
        let jpeg = [
            0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 9, 9, 0xFF, 0xC2, 0, 17, 8, 0, 100, 1, 44, 3,
        ];
        assert_eq!(pixels(&jpeg), Some([300, 100]));
        assert_eq!(pixels(b"GIF89a\x20\x00\x10\x00"), Some([32, 16]));
        let mut bitmap = b"BM".to_vec();
        bitmap.extend([0; 16]);
        bitmap.extend([7, 0, 0, 0, 0xFB, 0xFF, 0xFF, 0xFF]);
        assert_eq!(pixels(&bitmap), Some([7, 5]));
        for part in 0..jpeg.len() - 1 {
            assert_eq!(pixels(&jpeg[..part]), None, "{part}");
        }
        assert_eq!(pixels(b"something else"), None);
    }
}
