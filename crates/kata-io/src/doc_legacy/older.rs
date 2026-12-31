//! Turns files of Word 6 and Word 95 into the shape that files have since Word 97.
//!
//! They are built alike, but text takes one byte a letter, codes of formats and names of styles are
//! shorter, and everything is in one stream.

use std::ops::Range;

use encoding_rs::Encoding;

use super::bytes::{Places, u8_at, u16_at, u32_at};

/// The start of the main stream is made anew, everything after it stays as it is.
const HEAD: usize = 2048;

/// Formats for a range of bytes of the text. The codes are in `Older::codes`.
pub(super) struct Span {
    pub from: u32,
    pub to: u32,
    pub style: u16,
    pub codes: Range<usize>,
}

pub(super) struct Older {
    pub main: Vec<u8>,
    pub table: Vec<u8>,
    /// Pictures are among the text.
    pub data: Vec<u8>,
    pub characters: Vec<Span>,
    pub paragraphs: Vec<Span>,
    pub codes: Vec<u8>,
    /// How to read the letters, by the first byte of each stretch.
    pub scripts: Vec<(u32, &'static Encoding)>,
}

/// The encoding that belongs to the character set of a font.
fn of_charset(charset: u8) -> Option<&'static Encoding> {
    Some(match charset {
        77 => encoding_rs::MACINTOSH,
        161 => encoding_rs::WINDOWS_1253,
        162 => encoding_rs::WINDOWS_1254,
        177 => encoding_rs::WINDOWS_1255,
        178 => encoding_rs::WINDOWS_1256,
        186 => encoding_rs::WINDOWS_1257,
        204 => encoding_rs::WINDOWS_1251,
        222 => encoding_rs::WINDOWS_874,
        238 => encoding_rs::WINDOWS_1250,
        _ => return None,
    })
}

/// The encoding that belongs to a language of Windows.
fn of_language(language: u16) -> &'static Encoding {
    match language & 0x3FF {
        0x05 | 0x0E | 0x15 | 0x18 | 0x1A | 0x1B | 0x1C | 0x24 => encoding_rs::WINDOWS_1250,
        0x02 | 0x19 | 0x22 | 0x23 | 0x2F => encoding_rs::WINDOWS_1251,
        0x08 => encoding_rs::WINDOWS_1253,
        0x1F => encoding_rs::WINDOWS_1254,
        0x0D => encoding_rs::WINDOWS_1255,
        0x01 | 0x20 | 0x29 => encoding_rs::WINDOWS_1256,
        0x25..=0x27 => encoding_rs::WINDOWS_1257,
        0x1E => encoding_rs::WINDOWS_874,
        _ => encoding_rs::WINDOWS_1252,
    }
}

/// Bytes of the value of an old code. `None` stands for a value that tells its own length.
fn old_size(code: u8) -> Option<usize> {
    Some(match code {
        0 | 52 | 83 | 163 => 0,
        3 | 12 | 15 | 23 | 68 | 74 | 81 | 82 | 103 | 105 | 106 | 108 | 120 | 133 | 188 | 190
        | 191 => {
            return None;
        }
        20 | 70 | 192 | 194 | 196 | 200 => 4,
        2
        | 16..=19
        | 21
        | 22
        | 26..=28
        | 30..=36
        | 38..=43
        | 45..=49
        | 69
        | 72
        | 80
        | 93
        | 96
        | 97
        | 99
        | 101
        | 107
        | 109
        | 110
        | 121..=124
        | 140
        | 141
        | 144
        | 145
        | 148
        | 149
        | 154..=157
        | 160
        | 161
        | 164..=171
        | 182..=184
        | 189
        | 195
        | 197
        | 198 => 2,
        73 | 95 | 136 | 137 => 3,
        187 => 12,
        193 | 199 => 5,
        _ => 1,
    })
}

/// The new code for an old one whose value stays the same.
fn new_code(code: u8) -> Option<u16> {
    Some(match code {
        2 => 0x4600,
        5 => 0x2403,
        7 => 0x2405,
        8 => 0x2406,
        9 => 0x2407,
        13 => OLD_LEVEL,
        14 => 0x240C,
        15 => 0xC60D,
        16 => 0x840E,
        17 => 0x840F,
        18 => 0x4610,
        19 => 0x8411,
        20 => 0x6412,
        21 => 0xA413,
        22 => 0xA414,
        23 => 0xC615,
        24 => 0x2416,
        25 => 0x2417,
        26 => 0x8418,
        27 => 0x8419,
        28 => 0x841A,
        29 => 0x261B,
        37 => 0x2423,
        44 => 0x242A,
        45 => 0x442B,
        46 => 0x442C,
        47 => 0x442D,
        48 => 0x842E,
        49 => 0x842F,
        50 => 0x2430,
        51 => 0x2431,
        65 => 0x0800,
        66 => 0x0801,
        67 => 0x0802,
        69 => 0x4804,
        70 => 0x6805,
        71 => 0x0806,
        75 => 0x080A,
        80 => 0x4A30,
        85..=92 => 0x0835 + u16::from(code - 85),
        94 => 0x2A3E,
        96 => 0x8840,
        97 => 0x486D,
        98 => 0x2A42,
        99 => 0x4A43,
        101 => 0x4845,
        104 => 0x2A48,
        107 => 0x484B,
        117 => 0x0855,
        118 => 0x0856,
        136 => 0xF203,
        137 => 0xF204,
        138 => 0x3005,
        139 => 0x3006,
        140 => 0x5007,
        141 => 0x5008,
        142 => 0x3009,
        143 => 0x300A,
        144 => 0x500B,
        145 => 0x900C,
        147 => 0x300E,
        148 => 0xB00F,
        149 => 0xB010,
        150 => 0x3011,
        151 => 0x3012,
        152 => 0x3013,
        154 => 0x5015,
        155 => 0x9016,
        156 => 0xB017,
        157 => 0xB018,
        158 => 0x3019,
        159 => 0x301A,
        160 => 0x501B,
        161 => 0x501C,
        162 => 0x301D,
        164..=167 => 0xB01F + u16::from(code - 164),
        168 => 0x9023,
        169 => 0x9024,
        170 => 0xB025,
        171 => 0x5026,
        182 => 0x5400,
        183 => 0x9601,
        184 => 0x9602,
        185 => 0x3403,
        186 => 0x3404,
        189 => 0x9407,
        191 => 0xD609,
        192 => 0x740A,
        _ => return None,
    })
}

/// How a paragraph is numbered: one of the codes that Word has not used since. This one is only
/// written here.
pub(super) const OLD_LEVEL: u16 = 0x26FE;
/// The look of such a number.
pub(super) const OLD_NUMBER: u16 = 0xC63E;

/// A line around something takes twice the room now.
fn wider_line(value: u16) -> [u8; 4] {
    if value == 0xFFFF {
        return [0xFF; 4];
    }
    let (width, kind) = (value & 7, (value >> 3) & 3);
    let color = ((value >> 6) & 0x1F) as u8;
    let space = ((value >> 11) & 0x1F) as u8;
    let (width, kind) = match (width, kind) {
        (_, 0) => return [0; 4],
        // Dotted and very thin lines have a width of their own.
        (6, _) => (6, 6),
        (7, _) => (6, 7),
        // The width was in steps of three quarters of a point.
        (n, kind) => ((n as u8 * 6).max(2), kind as u8),
    };
    let shadow = if value & 0x20 == 0 { 0 } else { 0x20 };
    [width, kind, color, space | shadow]
}

/// Old codes as new ones.
fn translate(old: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(old.len() * 2);
    let mut at = 0;
    while let Some(code) = u8_at(old, at) {
        at += 1;
        let size = match old_size(code) {
            Some(size) => size,
            // Tables have a longer length, tabs one that can be too short to tell all.
            None if matches!(code, 188 | 190) => {
                usize::from(u16_at(old, at).unwrap_or(0)).max(1) + 1
            }
            None if code == 23 && u8_at(old, at) == Some(255) => {
                let deleted = usize::from(u8_at(old, at + 1).unwrap_or(0));
                let added = usize::from(u8_at(old, at + 2 + deleted * 4).unwrap_or(0));
                3 + deleted * 4 + added * 3
            }
            None => 1 + usize::from(u8_at(old, at).unwrap_or(0)),
        };
        let value = old.get(at..(at + size).min(old.len())).unwrap_or(&[]);
        at += size;
        let mut put = |new: u16, value: &[u8]| {
            out.extend(new.to_le_bytes());
            out.extend_from_slice(value);
        };
        let word = |n: usize| u16_at(value, n * 2).unwrap_or(0);
        match code {
            38..=43 => {
                let new = [0x6424, 0x6425, 0x6426, 0x6427, 0x6428, 0x6629];
                put(new[usize::from(code - 38)], &wider_line(word(0)));
            }
            12 => {
                // Text before and after the number is among the letters at the end.
                let mut new = vec![0; 84];
                let look = value.get(1..).unwrap_or(&[]);
                let short = look.len().min(20);
                new[..short].copy_from_slice(&look[..short]);
                for (n, letter) in look.iter().skip(20).take(32).enumerate() {
                    new[20 + n * 2] = *letter;
                }
                let mut whole = vec![84];
                whole.extend(new);
                put(OLD_NUMBER, &whole);
            }
            68 => {
                let place = u32_at(value, 1).unwrap_or(0);
                put(0x6A03, &place.to_le_bytes());
            }
            74 => {
                let font = u16_at(value, 1).unwrap_or(0).to_le_bytes();
                let sign = u8_at(value, 3).unwrap_or(0x20);
                put(0x6A09, &[font[0], font[1], sign, 0xF0]);
            }
            83 => put(0x2A33, &[0]),
            93 => {
                put(0x4A4F, value);
                put(0x4A50, value);
                put(0x4A51, value);
            }
            187 => {
                let mut whole = vec![24];
                whole.extend((0..6).flat_map(|n| wider_line(word(n))));
                put(0xD605, &whole);
            }
            190 => {
                let count = usize::from(u8_at(value, 2).unwrap_or(0));
                let edges = value.get(3..3 + (count + 1) * 2).unwrap_or(&[]);
                let cells = value.get(3 + (count + 1) * 2..).unwrap_or(&[]);
                let mut whole = vec![count as u8];
                whole.extend_from_slice(edges);
                for cell in cells.chunks(10).take(count) {
                    whole.extend(u16_at(cell, 0).unwrap_or(0).to_le_bytes());
                    whole.extend([0; 2]);
                    for side in 0..4 {
                        let line = u16_at(cell, 2 + side * 2).unwrap_or(0);
                        whole.extend(wider_line(line));
                    }
                }
                let mut long = (whole.len() as u16 + 1).to_le_bytes().to_vec();
                long.extend(whole);
                put(0xD608, &long);
            }
            193 => {
                let mut whole = vec![7];
                whole.extend_from_slice(value.get(..3).unwrap_or(&[0; 3]));
                whole.extend(wider_line(u16_at(value, 3).unwrap_or(0)));
                put(0xD620, &whole);
            }
            _ => {
                if let Some(new) = new_code(code)
                    && value.len() == size
                {
                    put(new, value);
                }
            }
        }
    }
    out
}

/// Formats of the text, which are on pages of 512 bytes. `list` names the pages.
fn spans(main: &[u8], list: &[u8], paragraphs: bool, codes: &mut Vec<u8>) -> Vec<Span> {
    let list = Places::read(list, 2);
    let mut out = Vec::new();
    for n in 0..list.len() {
        let page = usize::from(u16_at(list.record(n), 0).unwrap_or(0));
        let Some(page) = main.get(page * 512..page * 512 + 512) else {
            continue;
        };
        let count = usize::from(page[511]);
        for i in 0..count {
            let Some((from, to)) = u32_at(page, i * 4).zip(u32_at(page, i * 4 + 4)) else {
                break;
            };
            let each = if paragraphs { 7 } else { 1 };
            let at = u8_at(page, (count + 1) * 4 + i * each).unwrap_or(0);
            let at = usize::from(at) * 2;
            let size = usize::from(page.get(at).copied().unwrap_or(0));
            let size = if paragraphs { size * 2 } else { size };
            let all = Some(at).filter(|at| *at != 0);
            let all = all.and_then(|at| page.get(at + 1..(at + 1 + size).min(511)));
            let all = all.unwrap_or(&[]);
            let (style, old) = if paragraphs {
                (u16_at(all, 0).unwrap_or(0), all.get(2..).unwrap_or(&[]))
            } else {
                (0, all)
            };
            let start = codes.len();
            codes.extend(translate(old));
            out.push(Span {
                from: from + HEAD as u32,
                to: to + HEAD as u32,
                style,
                codes: start..codes.len(),
            });
        }
    }
    out.sort_by_key(|s| s.from);
    out
}

/// Names with one byte for their length, one after the other.
fn short_names(b: &[u8], script: &'static Encoding) -> Vec<String> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(size) = u8_at(b, at) {
        let end = at + 1 + usize::from(size);
        let Some(name) = b.get(at + 1..end) else {
            break;
        };
        out.push(script.decode_without_bom_handling(name).0.into_owned());
        at = end;
    }
    out
}

fn wide_name(name: &str) -> Vec<u8> {
    let units: Vec<u16> = name.encode_utf16().collect();
    let mut out = (units.len() as u16).to_le_bytes().to_vec();
    out.extend(units.iter().flat_map(|u| u.to_le_bytes()));
    out
}

/// Fonts, and the character set of each.
fn fonts(old: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let (mut out, mut sets) = (Vec::new(), Vec::new());
    let mut at = 2;
    while let Some(size) = u8_at(old, at).filter(|n| *n >= 5) {
        let end = at + 1 + usize::from(size);
        let Some(entry) = old.get(at + 1..end) else {
            break;
        };
        at = end;
        let set = entry[3];
        sets.push(set);
        let name = entry[5..].split(|b| *b == 0).next().unwrap_or(&[]);
        let script = of_charset(set).unwrap_or(encoding_rs::WINDOWS_1252);
        let name = script.decode_without_bom_handling(name).0;
        let mut new = entry[..5].to_vec();
        new.extend([0; 34]);
        new.extend(name.encode_utf16().take(100).flat_map(u16::to_le_bytes));
        new.extend([0; 2]);
        out.push(new.len().min(255) as u8);
        out.extend_from_slice(&new[..new.len().min(255)]);
    }
    let mut all = (sets.len() as u16).to_le_bytes().to_vec();
    all.extend([0; 2]);
    all.extend(out);
    (all, sets)
}

fn styles(old: &[u8], script: &'static Encoding) -> Vec<u8> {
    let head = usize::from(u16_at(old, 0).unwrap_or(0));
    let count = u16_at(old, 2).unwrap_or(0);
    let base = usize::from(u16_at(old, 4).unwrap_or(8));
    let font = u16_at(old, 14).unwrap_or(0).to_le_bytes();
    let mut out = 18_u16.to_le_bytes().to_vec();
    out.extend(count.to_le_bytes());
    out.extend(10_u16.to_le_bytes());
    out.extend([0; 8]);
    for _ in 0..3 {
        out.extend(font);
    }
    let mut at = head + 2;
    for _ in 0..count {
        let size = usize::from(u16_at(old, at).unwrap_or(0));
        let entry = old.get(at + 2..at + 2 + size).unwrap_or(&[]);
        at += 2 + size;
        let new = style(entry, base, script).unwrap_or_default();
        out.extend((new.len() as u16).to_le_bytes());
        out.extend(new);
    }
    out
}

fn style(old: &[u8], base: usize, script: &'static Encoding) -> Option<Vec<u8>> {
    let mut out = old.get(..8)?.to_vec();
    out.extend([0; 2]);
    let size = usize::from(u8_at(old, base)?);
    let name = old.get(base + 1..base + 1 + size)?;
    out.extend(wide_name(&script.decode_without_bom_handling(name).0));
    out.extend([0; 2]);
    let mut at = base + 1 + size + 1;
    let is_paragraph = u16_at(old, 2)? & 0xF == 1;
    let parts = u16_at(old, 4)? & 0xF;
    for part in 0..parts {
        at += at % 2;
        let size = usize::from(u16_at(old, at).unwrap_or(0));
        let codes = old.get(at + 2..at + 2 + size).unwrap_or(&[]);
        at += 2 + size;
        let mut new = Vec::new();
        let codes = if is_paragraph && part == 0 {
            new.extend_from_slice(codes.get(..2).unwrap_or(&[0; 2]));
            codes.get(2..).unwrap_or(&[])
        } else {
            codes
        };
        new.extend(translate(codes));
        if out.len() % 2 == 1 {
            out.push(0);
        }
        out.extend((new.len() as u16).to_le_bytes());
        out.extend(new);
    }
    Some(out)
}

/// Sections, whose formats go to the end of the main stream. Also returns which headers and footers
/// each has.
fn sections(old: &[u8], file: &[u8], main: &mut Vec<u8>) -> (Vec<u8>, Vec<u8>) {
    let list = Places::read(old, 12);
    let (mut out, mut margins) = (Vec::new(), Vec::new());
    for at in &list.at {
        out.extend((*at as u32).to_le_bytes());
    }
    for n in 0..list.len() {
        let at = u32_at(list.record(n), 2).unwrap_or(u32::MAX) as usize;
        let size = usize::from(u16_at(file, at).unwrap_or(0));
        let codes = file.get(at.saturating_add(2)..at.saturating_add(2 + size));
        let codes = codes.unwrap_or(&[]);
        margins.push(margin_bits(codes));
        let new = translate(codes);
        let mut record = [0; 12];
        record[2..6].copy_from_slice(&(main.len() as u32).to_le_bytes());
        out.extend(record);
        main.extend((new.len() as u16).to_le_bytes());
        main.extend(new);
    }
    (out, margins)
}

/// Which headers and footers a section has: one bit for each.
fn margin_bits(codes: &[u8]) -> u8 {
    let mut at = 0;
    while let Some(code) = u8_at(codes, at) {
        if code == 153 {
            return u8_at(codes, at + 1).unwrap_or(0);
        }
        let size = old_size(code);
        at += 1 + size.unwrap_or_else(|| 1 + usize::from(u8_at(codes, at + 1).unwrap_or(0)));
    }
    0
}

/// Places of the headers and footers. Only those that exist were in the list; now it has a place for
/// each of them.
fn margins(old: &[u8], separators: u8, sections: &[u8]) -> Vec<u8> {
    let places: Vec<u32> = (0..old.len() / 4)
        .filter_map(|n| u32_at(old, n * 4))
        .collect();
    let Some(first) = places.first() else {
        return Vec::new();
    };
    let mut n = 0;
    let mut last = *first;
    let mut out = last.to_le_bytes().to_vec();
    for bits in std::iter::once(&separators).chain(sections) {
        for bit in 0..6 {
            if bits & (1 << bit) != 0 {
                n += 1;
                last = places.get(n).copied().unwrap_or(last);
            }
            out.extend(last.to_le_bytes());
        }
    }
    out.extend(last.to_le_bytes());
    out
}

fn long_names(names: &[String]) -> Vec<u8> {
    let mut out = vec![0xFF, 0xFF];
    out.extend((names.len() as u16).to_le_bytes());
    out.extend([0; 2]);
    out.extend(names.iter().flat_map(|n| wide_name(n)));
    out
}

/// Comments, whose records tell the initials of their authors.
fn comments(old: &[u8], script: &'static Encoding) -> Vec<u8> {
    let list = Places::read(old, 20);
    let mut out = Vec::new();
    for at in &list.at {
        out.extend((*at as u32).to_le_bytes());
    }
    for n in 0..list.len() {
        let record = list.record(n);
        let size = usize::from(u8_at(record, 0).unwrap_or(0)).min(9);
        let initials = record.get(1..1 + size).unwrap_or(&[]);
        let mut new = wide_name(&script.decode_without_bom_handling(initials).0);
        new.resize(20, 0);
        new.extend_from_slice(record.get(10..12).unwrap_or(&[0; 2]));
        new.extend([0; 4]);
        new.extend_from_slice(record.get(16..20).unwrap_or(&[0xFF; 4]));
        out.extend(new);
    }
    out
}

/// Places in the old and new start of the file for lists that stay the same.
const SAME: [(usize, usize); 10] = [
    // Footnotes and endnotes
    (0x68, 2),
    (0x70, 3),
    (0x1D2, 46),
    (0x1DA, 47),
    // The text of comments
    (0x80, 5),
    // Fields
    (0xD8, 16),
    // Bookmarks
    (0x108, 22),
    (0x110, 23),
    // Settings
    (0x150, 31),
    (0xE0, 17),
];

/// `None` if this is no such file.
pub(super) fn translated(file: &[u8]) -> Option<Older> {
    let version = u16_at(file, 2)?;
    if u16_at(file, 0)? != 0xA5DC || !(0x65..=0x6F).contains(&version) {
        return None;
    }
    let list = |at: usize| -> &[u8] {
        let place = u32_at(file, at).zip(u32_at(file, at + 4));
        let (from, size) = place.map_or((0, 0), |(a, b)| (a as usize, b as usize));
        file.get(from..from.saturating_add(size)).unwrap_or(&[])
    };
    let script = of_language(u16_at(file, 6)?);
    let mut main = vec![0; HEAD];
    main.extend_from_slice(file);
    let mut table = Vec::new();
    let mut lists: Vec<(usize, Vec<u8>)> = Vec::new();
    for (old, new) in SAME {
        lists.push((new, list(old).to_vec()));
    }
    let mut codes = Vec::new();
    let mut characters = spans(file, list(0xB8), false, &mut codes);
    let mut paragraphs = spans(file, list(0xC0), true, &mut codes);
    // A list that was cut off goes on with the pages after its last one.
    let missing = |at: usize, first: usize, count: usize, paragraphs: bool, codes: &mut Vec<u8>| {
        let known = Places::read(list(at), 2).len();
        let first = usize::from(u16_at(file, first).unwrap_or(0));
        let count = usize::from(u16_at(file, count).unwrap_or(0));
        let mut pages: Vec<u8> = vec![0; (count.saturating_sub(known) + 1) * 4];
        for page in known..count {
            pages.extend(((first + page) as u16).to_le_bytes());
        }
        if count > known && first > 0 {
            spans(file, &pages, paragraphs, codes)
        } else {
            Vec::new()
        }
    };
    characters.extend(missing(0xB8, 0x18A, 0x18E, false, &mut codes));
    paragraphs.extend(missing(0xC0, 0x18C, 0x190, true, &mut codes));
    characters.sort_by_key(|s| s.from);
    paragraphs.sort_by_key(|s| s.from);

    lists.push((1, styles(list(0x60), script)));
    let (names, sets) = fonts(list(0xD0));
    lists.push((15, names));
    let (places, kinds) = sections(list(0x88), file, &mut main);
    lists.push((6, places));
    let separators = u8_at(list(0x150), 1).unwrap_or(0);
    lists.push((11, margins(list(0xB0), separators, &kinds)));
    lists.push((4, comments(list(0x78), script)));
    let authors = short_names(list(0x178), script);
    let authors = authors.iter().flat_map(|n| wide_name(n)).collect();
    lists.push((36, authors));
    let marks = short_names(list(0x100).get(2..).unwrap_or(&[]), script);
    lists.push((21, long_names(&marks)));
    lists.push((33, pieces(file, list(0x160))?));

    let mut put = |at: usize, value: &[u8]| main[at..at + value.len()].copy_from_slice(value);
    put(0, &0xA5EC_u16.to_le_bytes());
    put(2, &0x00C1_u16.to_le_bytes());
    put(6, file.get(6..8)?);
    put(0x0A, file.get(0x0A..0x0C)?);
    put(0x4C, file.get(0x34..0x54)?);
    put(0x98, &93_u16.to_le_bytes());
    for (n, bytes) in lists {
        put(0x9A + n * 8, &(table.len() as u32).to_le_bytes());
        put(0x9E + n * 8, &(bytes.len() as u32).to_le_bytes());
        table.extend(bytes);
    }

    let mut scripts = Vec::new();
    for span in &characters {
        let list = &codes[span.codes.clone()];
        let font = super::format::changes(list)
            .filter(|c| c.what == 0x4A4F)
            .last();
        let set = font.and_then(|c| sets.get(c.number() as usize));
        let own = set.and_then(|s| of_charset(*s)).unwrap_or(script);
        scripts.push((span.from, own));
    }
    if scripts.first().is_none_or(|(at, _)| *at > 0) {
        scripts.insert(0, (0, script));
    }
    Some(Older {
        main,
        table,
        data: file.to_vec(),
        characters,
        paragraphs,
        codes,
        scripts,
    })
}

/// Where the text is. Most files have it in one piece, those that were saved quickly in several.
fn pieces(file: &[u8], old: &[u8]) -> Option<Vec<u8>> {
    let narrow = |at: u32| ((at + HEAD as u32) * 2) | 0x4000_0000;
    let mut out = Vec::new();
    let mut list = Vec::new();
    let mut at = 0;
    if u16_at(file, 0x0A)? & 4 != 0 {
        while u8_at(old, at) == Some(1) {
            let size = usize::from(u16_at(old, at + 1)?);
            let new = translate(old.get(at + 3..at + 3 + size)?);
            out.push(1);
            out.extend((new.len() as u16).to_le_bytes());
            out.extend(new);
            at += 3 + size;
        }
        let size = u32_at(old, at + 1)? as usize;
        let old = Places::read(old.get(at + 5..(at + 5).checked_add(size)?)?, 8);
        for place in &old.at {
            list.extend((*place as u32).to_le_bytes());
        }
        for n in 0..old.len() {
            let record = old.record(n);
            let place = u32_at(record, 2)?;
            // Short changes are codes, and those are others now.
            let change = u16_at(record, 6).filter(|c| c & 1 == 1).unwrap_or(0);
            list.extend([0; 2]);
            list.extend(narrow(place).to_le_bytes());
            list.extend(change.to_le_bytes());
        }
    } else {
        let first = u32_at(file, 0x18)?;
        let end = u32_at(file, 0x1C)?.min(file.len() as u32);
        list.extend(0_u32.to_le_bytes());
        list.extend(end.checked_sub(first)?.to_le_bytes());
        list.extend([0; 2]);
        list.extend(narrow(first).to_le_bytes());
        list.extend([0; 2]);
    }
    out.push(2);
    out.extend((list.len() as u32).to_le_bytes());
    out.extend(list);
    Some(out)
}

#[cfg(test)]
mod tests {
    use kata_model::{Alignment, Block, InlineKind, ToggleProp};

    use super::super::{file, story};
    use super::*;

    /// A file of Word 6: a bold word, plain text, and a centered paragraph with a number.
    fn small_file() -> Vec<u8> {
        const TEXT: &[u8] = b"Bold and plain\rA number \x93here\x94\r";
        let mut b = vec![0_u8; 0x0C00];
        let mut put = |at: usize, value: &[u8]| b[at..at + value.len()].copy_from_slice(value);
        put(0, &0xA5DC_u16.to_le_bytes());
        put(2, &0x65_u16.to_le_bytes());
        put(6, &0x0409_u16.to_le_bytes());
        let end = 0x300 + TEXT.len() as u32;
        put(0x18, &0x300_u32.to_le_bytes());
        put(0x1C, &end.to_le_bytes());
        put(0x34, &(TEXT.len() as u32).to_le_bytes());
        put(0x300, TEXT);

        // Characters: page 3. Paragraphs: page 4. Each list names the page of its formats.
        for (at, page) in [(0xB8, 3_u16), (0xC0, 4)] {
            let list = 0x500 + usize::from(page) * 16;
            put(at, &(list as u32).to_le_bytes());
            put(at + 4, &10_u32.to_le_bytes());
            put(list, &0x300_u32.to_le_bytes());
            put(list + 4, &end.to_le_bytes());
            put(list + 8, &page.to_le_bytes());
        }
        let places = |all: [u32; 3]| all.map(u32::to_le_bytes).concat();
        put(0x600, &places([0x300, 0x304, end]));
        put(0x600 + 12, &[0x80, 0]);
        put(0x600 + 0x100, &[2, 85, 1]);
        put(0x600 + 511, &[2]);
        put(0x800, &places([0x300, 0x30F, end]));
        put(0x800 + 12, &[0x80]);
        put(0x800 + 12 + 7, &[0x90]);
        put(0x800 + 0x100, &[1, 0, 0]);
        // Centered (5), level 10 (13), and how the number looks (12)
        let mut look = vec![0_u8; 52];
        (look[2], look[10], look[20]) = (1, 3, b'.');
        let mut own = vec![0, 0, 5, 1, 13, 10, 12, 52];
        own.extend(look);
        put(0x800 + 0x120, &[(own.len() / 2) as u8]);
        put(0x800 + 0x121, &own);
        put(0x800 + 511, &[2]);
        b
    }

    #[test]
    fn files_of_word_6_keep_their_formats() {
        let older = translated(&small_file()).expect("a file of Word 6");
        let package = story::package(&file::File::of_older(&older).unwrap()).unwrap();
        let doc = kata_ooxml::read_docx_bytes(&package).unwrap();
        let ids = doc.sections[0].blocks.iter().map(|b| match b {
            Block::Paragraph(id) => doc.paragraph(*id).unwrap(),
            Block::Table(_) => panic!("no table was made"),
        });
        let all: Vec<_> = ids.collect();
        assert_eq!(all[0].plain_text(), "Bold and plain");
        assert_eq!(all[1].plain_text(), "A number \u{201C}here\u{201D}");
        assert_eq!(all[0].runs[0].content, InlineKind::Text("Bold".into()));
        assert_eq!(all[0].runs[0].props.bold, ToggleProp::ToggleOn);
        assert_eq!(all[1].props.alignment, Some(Alignment::Center));
        assert!(all[1].props.list_ref.is_some(), "the number is lost");
    }

    #[test]
    fn cut_off_files_are_no_reason_to_stop() {
        let whole = small_file();
        for len in (0..whole.len()).step_by(7) {
            if let Some(older) = translated(&whole[..len])
                && let Some(file) = file::File::of_older(&older)
            {
                let _ = story::package(&file);
            }
        }
    }
}
