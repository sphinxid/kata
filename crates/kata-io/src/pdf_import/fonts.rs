//! Turns the character codes of a PDF font into text and widths.
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use lopdf::{Dictionary, Document as Pdf, Encoding, Object};
use skrifa::MetadataProvider;

use super::{MAX_STREAM, number};

/// How a font looks, as far as an editable document can express it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Face {
    pub family: String,
    pub bold: bool,
    pub italic: bool,
}

pub(super) struct PdfFont<'a> {
    pub face: Rc<Face>,
    encoding: Encoding<'a>,
    composite: bool,
    symbol: bool,
    widths: HashMap<u32, f64>,
    default_width: Option<f64>,
    /// Glyph index to character, from the embedded font program.
    embedded: HashMap<u32, char>,
    /// Character codes that only the embedded font program explains.
    built_in: HashMap<u32, String>,
    cache: RefCell<HashMap<u32, Option<Rc<str>>>>,
}

pub(super) struct Glyph {
    /// `None` when the PDF does not say which character this is.
    pub text: Option<Rc<str>>,
    /// In units of the font size.
    pub width: f64,
    pub is_space_code: bool,
}

impl<'a> PdfFont<'a> {
    pub fn load(pdf: &'a Pdf, dict: &'a Dictionary) -> Self {
        let composite = name(dict, b"Subtype") == Some(b"Type0");
        let descendant = dict
            .get_deref(b"DescendantFonts", pdf)
            .and_then(Object::as_array)
            .ok()
            .and_then(|fonts| fonts.first())
            .and_then(|font| pdf.dereference(font).ok())
            .and_then(|(_, font)| font.as_dict().ok());
        let program = descendant.unwrap_or(dict);
        let descriptor = program
            .get_deref(b"FontDescriptor", pdf)
            .and_then(Object::as_dict)
            .ok();
        let base_font = name(dict, b"BaseFont")
            .or_else(|| name(program, b"BaseFont"))
            .map(|n| String::from_utf8_lossy(n).into_owned())
            .unwrap_or_default();
        let face = Rc::new(describe(&base_font, descriptor, pdf));
        let symbol = ["Symbol", "Wingdings", "ZapfDingbats"]
            .iter()
            .any(|f| base_font.contains(f));

        let mut widths = HashMap::new();
        let mut default_width = None;
        if composite {
            default_width = Some(
                program
                    .get_deref(b"DW", pdf)
                    .ok()
                    .and_then(number)
                    .unwrap_or(1000.0)
                    / 1000.0,
            );
            if let Ok(list) = program.get_deref(b"W", pdf).and_then(Object::as_array) {
                read_cid_widths(pdf, list, &mut widths);
            }
        } else if let Ok(list) = dict.get_deref(b"Widths", pdf).and_then(Object::as_array) {
            // Type 3 fonts measure in their own glyph space.
            let scale = dict
                .get_deref(b"FontMatrix", pdf)
                .and_then(Object::as_array)
                .ok()
                .filter(|_| name(dict, b"Subtype") == Some(b"Type3"))
                .and_then(|m| m.first())
                .and_then(number)
                .map_or(0.001, f64::abs);
            let first = dict
                .get_deref(b"FirstChar", pdf)
                .ok()
                .and_then(number)
                .unwrap_or(0.0) as u32;
            for (i, w) in list.iter().take(256).enumerate() {
                if let Some(w) = pdf.dereference(w).ok().and_then(|(_, w)| number(w)) {
                    widths.insert(first + i as u32, w * scale);
                }
            }
            default_width = descriptor
                .and_then(|d| d.get_deref(b"MissingWidth", pdf).ok())
                .and_then(number)
                .map(|w| w * scale);
        }

        let encoding = dict
            .get_font_encoding_with_limit(pdf, MAX_STREAM)
            .unwrap_or(Encoding::SimpleEncoding(b"WinAnsiEncoding"));
        let embedded = if dict.has(b"ToUnicode") {
            HashMap::new()
        } else {
            descriptor.map_or_else(HashMap::new, |d| embedded_characters(pdf, d))
        };
        let explained = dict.has(b"ToUnicode") || dict.has(b"Encoding") || composite;
        let built_in = descriptor
            .filter(|_| !explained)
            .map_or_else(HashMap::new, |d| type1_encoding(pdf, d));
        Self {
            face,
            encoding,
            composite,
            symbol,
            widths,
            default_width,
            embedded,
            built_in,
            cache: RefCell::default(),
        }
    }

    pub fn decode(&self, bytes: &[u8]) -> Vec<Glyph> {
        let step = if self.composite { 2 } else { 1 };
        bytes
            .chunks(step)
            .map(|code_bytes| {
                let code = code_bytes.iter().fold(0_u32, |c, b| c << 8 | u32::from(*b));
                let text = self
                    .cache
                    .borrow_mut()
                    .entry(code)
                    .or_insert_with(|| self.character(code, code_bytes))
                    .clone();
                let width = self.widths.get(&code).copied().or(self.default_width);
                let width = width.unwrap_or_else(|| {
                    let c = text.as_deref().and_then(|t| t.chars().next());
                    standard_width(&self.face.family, c.unwrap_or('x'))
                });
                Glyph {
                    is_space_code: !self.composite && code == 32,
                    text,
                    width,
                }
            })
            .collect()
    }

    fn character(&self, code: u32, bytes: &[u8]) -> Option<Rc<str>> {
        if self.symbol {
            let c = match code & 0xFF {
                0xB7 | 0x6C | 0x9F => '•',
                0xA7 | 0x6E => '▪',
                0x6F | 0xA1 | 0xA8 => '◦',
                0xD8 => '➢',
                0xFC => '✓',
                _ => '\0',
            };
            if c != '\0' && self.embedded.is_empty() {
                return Some(Rc::from(c.to_string()));
            }
        }
        if let Some(text) = self.built_in.get(&code) {
            return Some(Rc::from(text.as_str()));
        }
        let decoded = self.encoding.bytes_to_string(bytes).unwrap_or_default();
        let usable = !decoded.is_empty()
            && decoded
                .chars()
                .all(|c| c != '\u{FFFD}' && (!c.is_control() || c == '\t'));
        if usable && (!self.composite || self.embedded.is_empty()) {
            return Some(Rc::from(tidy(&decoded)));
        }
        self.embedded
            .get(&code)
            .map(|c| Rc::from(tidy(&c.to_string())))
            .or_else(|| usable.then(|| Rc::from(tidy(&decoded))))
    }
}

/// Replaces ligatures and private-use bullets by ordinary characters.
fn tidy(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            'ﬀ' => out.push_str("ff"),
            'ﬁ' => out.push_str("fi"),
            'ﬂ' => out.push_str("fl"),
            'ﬃ' => out.push_str("ffi"),
            'ﬄ' => out.push_str("ffl"),
            'ﬅ' | 'ﬆ' => out.push_str("st"),
            '\u{F0B7}' => out.push('•'),
            '\u{F0A7}' => out.push('▪'),
            '\u{F0D8}' => out.push('➢'),
            '\u{F0FC}' => out.push('✓'),
            '\t' => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

fn name<'d>(dict: &'d Dictionary, key: &[u8]) -> Option<&'d [u8]> {
    dict.get(key).and_then(Object::as_name).ok()
}

fn read_cid_widths(pdf: &Pdf, list: &[Object], widths: &mut HashMap<u32, f64>) {
    let resolve = |i: usize| {
        list.get(i)
            .and_then(|o| pdf.dereference(o).ok())
            .map(|(_, o)| o)
    };
    let mut i = 0;
    while let (Some(first), Some(next)) = (resolve(i).and_then(number), resolve(i + 1)) {
        let first = first.max(0.0) as u32;
        if let Ok(each) = next.as_array() {
            for (n, w) in each.iter().take(0x1_0000).enumerate() {
                if let Some(w) = number(w) {
                    widths.insert(first.saturating_add(n as u32), w / 1000.0);
                }
            }
            i += 2;
        } else {
            let (Some(last), Some(w)) = (number(next), resolve(i + 2).and_then(number)) else {
                return;
            };
            for cid in first..=(last.max(0.0) as u32).min(0xFFFF) {
                widths.insert(cid, w / 1000.0);
            }
            i += 3;
        }
    }
}

/// Reads lines like `dup 12 /fi put` from the readable part of a Type 1 font. The fonts of TeX
/// place their ligatures where no standard encoding has them.
fn type1_encoding(pdf: &Pdf, descriptor: &Dictionary) -> HashMap<u32, String> {
    let program = descriptor
        .get_deref(b"FontFile", pdf)
        .and_then(Object::as_stream)
        .ok()
        .and_then(|s| s.get_plain_content_with_limit(MAX_STREAM).ok())
        .unwrap_or_default();
    let end = program
        .windows(5)
        .position(|w| w == b"eexec")
        .unwrap_or(program.len());
    let text = String::from_utf8_lossy(&program[..end]);
    let words: Vec<&str> = text.split_ascii_whitespace().collect();
    let names: Vec<(u8, &str)> = words
        .windows(4)
        .filter(|w| w[0] == "dup" && w[3] == "put")
        .filter_map(|w| Some((w[1].parse().ok()?, w[2].strip_prefix('/')?)))
        .collect();
    // An ordinary font dictionary with these names, so that lopdf looks them up.
    let mut differences = Vec::new();
    for (code, name) in &names {
        differences.push(Object::Integer(i64::from(*code)));
        differences.push(Object::Name(name.as_bytes().to_vec()));
    }
    let mut encoding = Dictionary::new();
    encoding.set("Type", Object::Name(b"Encoding".to_vec()));
    encoding.set("Differences", differences);
    let mut font = Dictionary::new();
    font.set("Type", Object::Name(b"Font".to_vec()));
    font.set("Subtype", Object::Name(b"Type1".to_vec()));
    font.set("Encoding", encoding);
    let Ok(known) = font.get_font_encoding_with_limit(pdf, MAX_STREAM) else {
        return HashMap::new();
    };
    names
        .into_iter()
        .filter_map(|(code, name)| {
            let text = match special_glyph(name) {
                Some(text) => text.to_string(),
                None => tidy(&known.bytes_to_string(&[code]).ok()?),
            };
            let usable = !text.is_empty() && !text.contains(['\u{FFFD}', '\0']);
            usable.then_some((u32::from(code), text))
        })
        .collect()
}

/// Names from the fonts of TeX that are missing in the usual list.
fn special_glyph(name: &str) -> Option<&'static str> {
    Some(match name {
        "ff" => "ff",
        "fi" => "fi",
        "fl" => "fl",
        "ffi" => "ffi",
        "ffl" => "ffl",
        "dotlessj" => "j",
        "visiblespace" => "␣",
        "epsilon1" => "ϵ",
        "theta1" => "ϑ",
        "phi1" => "ϕ",
        "rho1" => "ϱ",
        "sigma1" => "ς",
        "omega1" => "ϖ",
        "lscript" => "ℓ",
        "star" => "⋆",
        "mapsto" => "↦",
        "openbullet" => "◦",
        "asteriskmath" => "∗",
        "triangleright" => "▷",
        "check" => "✓",
        _ => return None,
    })
}

fn embedded_characters(pdf: &Pdf, descriptor: &Dictionary) -> HashMap<u32, char> {
    let program = [b"FontFile2".as_slice(), b"FontFile3"]
        .iter()
        .find_map(|key| {
            descriptor
                .get_deref(key, pdf)
                .and_then(Object::as_stream)
                .ok()
        })
        .and_then(|s| s.get_plain_content_with_limit(MAX_STREAM).ok());
    let mut map = HashMap::new();
    if let Some(program) = program
        && let Ok(font) = skrifa::FontRef::new(&program)
    {
        for (c, glyph) in font.charmap().mappings().take(0x2_0000) {
            if let Some(c) = char::from_u32(c).filter(|c| !c.is_control()) {
                map.entry(glyph.to_u32()).or_insert(c);
            }
        }
    }
    map
}

fn describe(base_font: &str, descriptor: Option<&Dictionary>, pdf: &Pdf) -> Face {
    // "ABCDEF+Name" marks a subset.
    let full = base_font
        .split_once('+')
        .filter(|(tag, _)| tag.len() == 6)
        .map_or(base_font, |(_, rest)| rest);
    let lower = full.to_ascii_lowercase();
    let value = |key: &[u8]| {
        descriptor
            .and_then(|d| d.get_deref(key, pdf).ok())
            .and_then(number)
    };
    let flags = value(b"Flags").unwrap_or(0.0) as u32;
    let bold = ["bold", "black", "heavy", "-medi"]
        .iter()
        .any(|w| lower.contains(w))
        || value(b"FontWeight").is_some_and(|w| w >= 600.0)
        || flags & (1 << 18) != 0;
    let italic = [
        "italic",
        "oblique",
        "-reguital",
        "-mediital",
        "-reguobli",
        "-boldobli",
    ]
    .iter()
    .any(|w| lower.contains(w))
        || flags & (1 << 6) != 0;

    let family = descriptor
        .and_then(|d| {
            d.get_deref(b"FontFamily", pdf)
                .and_then(Object::as_str)
                .ok()
        })
        .map(|s| String::from_utf8_lossy(s).trim().to_string())
        .filter(|s| !s.is_empty() && s.is_ascii());
    let family = family.unwrap_or_else(|| {
        let stem = full.split(['-', ',']).next().unwrap_or_default();
        let stem = stem.trim_end_matches("MT").trim_end_matches("PS");
        match stem {
            "Helvetica" | "ArialNarrow" | "Arial" | "HelveticaNeue" => "Arial".into(),
            "Times" | "TimesNewRoman" => "Times New Roman".into(),
            "Courier" | "CourierNew" => "Courier New".into(),
            s if s.starts_with("NimbusRom") || s.starts_with("LMRoman") => "Times New Roman".into(),
            s if s.starts_with("NimbusSan") || s.starts_with("LMSans") => "Arial".into(),
            s if s.starts_with("NimbusMon") || s.starts_with("LMMono") => "Courier New".into(),
            "" => match () {
                () if flags & 1 != 0 => "Courier New".into(),
                () if flags & 2 != 0 => "Times New Roman".into(),
                () => "Arial".into(),
            },
            s if s.starts_with("DejaVu") => s
                .replace("DejaVu", "DejaVu ")
                .replace("SansMono", "Sans Mono"),
            // The fonts of TeX.
            s if s.starts_with("CMTT") => "Courier New".into(),
            s if s.starts_with("CMSS") => "Arial".into(),
            s if s.starts_with("CM") && s.ends_with(|c: char| c.is_ascii_digit()) => {
                "Times New Roman".into()
            }
            s => split_words(s),
        }
    });
    Face {
        family,
        bold: bold || lower.starts_with("cmbx"),
        italic: italic
            || ["cmti", "cmsl", "cmmi", "cmitt", "cmbxti"]
                .iter()
                .any(|f| lower.starts_with(f)),
    }
}

/// "`LiberationSerif`" → "Liberation Serif".
fn split_words(name: &str) -> String {
    let mut out = String::new();
    let mut previous = ' ';
    for c in name.chars() {
        if c.is_ascii_uppercase() && previous.is_ascii_lowercase() {
            out.push(' ');
        }
        out.push(c);
        previous = c;
    }
    out
}

/// Widths of the standard fonts, which PDFs may use without describing them.
fn standard_width(family: &str, c: char) -> f64 {
    const SANS: [u16; 95] = [
        278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556,
        556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722,
        722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722,
        667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556,
        556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500,
        500, 334, 260, 334, 584,
    ];
    const SERIF: [u16; 95] = [
        250, 333, 408, 500, 500, 833, 778, 180, 333, 333, 500, 564, 250, 333, 250, 278, 500, 500,
        500, 500, 500, 500, 500, 500, 500, 500, 278, 278, 564, 564, 564, 444, 921, 722, 667, 667,
        722, 611, 556, 722, 722, 333, 389, 722, 611, 889, 722, 722, 556, 722, 667, 556, 611, 722,
        722, 944, 722, 722, 611, 333, 278, 333, 469, 500, 333, 444, 500, 444, 500, 444, 333, 500,
        500, 278, 278, 500, 278, 778, 500, 500, 500, 500, 333, 389, 278, 500, 500, 722, 500, 500,
        444, 480, 200, 480, 541,
    ];
    let index = (c as usize).wrapping_sub(32);
    let table = match family {
        "Courier New" => return 0.6,
        "Times New Roman" => &SERIF,
        _ => &SANS,
    };
    table.get(index).map_or(0.55, |w| f64::from(*w) / 1000.0)
}
