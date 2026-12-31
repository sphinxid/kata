//! Numbers and lists in the streams of a `.doc` file. A place outside of the file gives nothing.

pub(super) fn u8_at(b: &[u8], at: usize) -> Option<u8> {
    b.get(at).copied()
}

pub(super) fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    let s = b.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

pub(super) fn i16_at(b: &[u8], at: usize) -> Option<i32> {
    u16_at(b, at).map(|n| i32::from(n.cast_signed()))
}

pub(super) fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    let s = b.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

pub(super) fn i32_at(b: &[u8], at: usize) -> Option<i32> {
    u32_at(b, at).map(u32::cast_signed)
}

/// Text with two bytes for each character.
pub(super) fn wide(b: &[u8], at: usize, count: usize) -> Option<String> {
    let s = b.get(at..at.checked_add(count.checked_mul(2)?)?)?;
    let units: Vec<u16> = s
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    Some(String::from_utf16_lossy(&units))
}

/// Places in the text, each with a record of the same size.
pub(super) struct Places<'a> {
    pub at: Vec<usize>,
    records: &'a [u8],
    size: usize,
}

impl<'a> Places<'a> {
    pub fn read(b: &'a [u8], size: usize) -> Self {
        let count = b.len().saturating_sub(4) / (4 + size);
        let at = (0..=count)
            .filter_map(|n| u32_at(b, n * 4))
            .map(|n| n as usize)
            .collect();
        Self {
            at,
            records: b.get((count + 1) * 4..).unwrap_or(&[]),
            size,
        }
    }

    /// Number of records; there is one place more.
    pub fn len(&self) -> usize {
        self.at.len().saturating_sub(1)
    }

    pub fn record(&self, n: usize) -> &'a [u8] {
        let from = n * self.size;
        self.records.get(from..from + self.size).unwrap_or(&[])
    }
}

/// A list of names, with the bytes that belong to each.
pub(super) fn names(b: &[u8]) -> Vec<(String, &[u8])> {
    let wide_names = u16_at(b, 0) == Some(0xFFFF);
    let mut at = if wide_names { 2 } else { 0 };
    let count = usize::from(u16_at(b, at).unwrap_or(0));
    let extra = usize::from(u16_at(b, at + 2).unwrap_or(0));
    at += 4;
    let mut out = Vec::new();
    for _ in 0..count {
        let read = if wide_names {
            u16_at(b, at).and_then(|n| {
                let n = usize::from(n);
                Some((wide(b, at + 2, n)?, 2 + n * 2))
            })
        } else {
            u8_at(b, at).and_then(|n| {
                let n = usize::from(n);
                Some((super::decode_cp1252(b.get(at + 1..at + 1 + n)?), 1 + n))
            })
        };
        let Some((name, size)) = read else {
            break;
        };
        at += size;
        out.push((name, b.get(at..at + extra).unwrap_or(&[])));
        at += extra;
    }
    out
}
