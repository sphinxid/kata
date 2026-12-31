//! Formats in `.doc` files are lists of changes to what the style says. Here they become the
//! elements that a `.docx` file has for them.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use super::bytes::{i16_at, i32_at, u8_at, u16_at, u32_at};
use super::older::{OLD_LEVEL, OLD_NUMBER};

/// One change: what is changed, and the new value.
#[derive(Copy, Clone)]
pub(super) struct Change<'a> {
    pub what: u16,
    pub value: &'a [u8],
}

impl Change<'_> {
    pub fn byte(&self) -> u8 {
        self.value.first().copied().unwrap_or(0)
    }

    pub fn on(&self) -> bool {
        self.byte() != 0
    }

    pub fn number(&self) -> i32 {
        i16_at(self.value, 0).unwrap_or(0)
    }
}

pub(super) fn changes(list: &[u8]) -> impl Iterator<Item = Change<'_>> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let what = u16_at(list, at)?;
        at += 2;
        let (skip, size) = match what >> 13 {
            0 | 1 => (0, 1),
            2 | 4 | 5 => (0, 2),
            3 => (0, 4),
            7 => (0, 3),
            _ if what == 0xD608 => (2, usize::from(u16_at(list, at)?).saturating_sub(1)),
            _ => {
                let size = usize::from(u8_at(list, at)?);
                if what == 0xC615 && size == 255 {
                    let deleted = usize::from(u8_at(list, at + 1)?);
                    let added = usize::from(u8_at(list, at + 2 + deleted * 4)?);
                    (1, 2 + deleted * 4 + added * 3)
                } else {
                    (1, size)
                }
            }
        };
        let value = list.get(at + skip..(at + skip + size).min(list.len()))?;
        at += skip + size;
        Some(Change { what, value })
    })
}

pub(super) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\u{FFFE}' | '\u{FFFF}' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Elements with their attributes, without the prefix `w:`.
#[derive(Clone, Default)]
pub(super) struct Elements(BTreeMap<&'static str, BTreeMap<&'static str, String>>);

impl Elements {
    pub fn set(
        &mut self,
        element: &'static str,
        attribute: &'static str,
        value: impl std::fmt::Display,
    ) {
        let own = self.0.entry(element).or_default();
        own.insert(attribute, value.to_string());
    }

    pub fn flag(&mut self, element: &'static str, on: bool) {
        self.set(element, "val", if on { "1" } else { "0" });
    }

    pub fn remove(&mut self, element: &str) {
        self.0.remove(element);
    }

    fn unset(&mut self, element: &str, attribute: &str) {
        if let Some(own) = self.0.get_mut(element) {
            own.remove(attribute);
        }
    }

    pub fn get(&self, element: &str, attribute: &str) -> Option<&str> {
        Some(self.0.get(element)?.get(attribute)?.as_str())
    }

    pub fn xml(&self) -> String {
        let mut out = String::new();
        for (name, attributes) in &self.0 {
            let _ = write!(out, "<w:{name}");
            for (key, value) in attributes {
                let _ = write!(out, " w:{key}=\"{}\"", escape(value));
            }
            out.push_str("/>");
        }
        out
    }
}

const PALETTE: [&str; 17] = [
    "auto", "000000", "0000FF", "00FFFF", "00FF00", "FF00FF", "FF0000", "FFFF00", "FFFFFF",
    "000080", "008080", "008000", "800080", "800000", "808000", "808080", "C0C0C0",
];

pub(super) fn palette(n: u8) -> &'static str {
    PALETTE.get(usize::from(n)).unwrap_or(&"auto")
}

/// Red, green, blue and a mark for "automatic".
pub(super) fn color(b: &[u8], at: usize) -> String {
    match b.get(at..at + 4) {
        Some([r, g, b, 0]) => format!("{r:02X}{g:02X}{b:02X}"),
        _ => "auto".into(),
    }
}

fn highlight(n: u8) -> &'static str {
    const NAMES: [&str; 17] = [
        "none",
        "black",
        "blue",
        "cyan",
        "green",
        "magenta",
        "red",
        "yellow",
        "white",
        "darkBlue",
        "darkCyan",
        "darkGreen",
        "darkMagenta",
        "darkRed",
        "darkYellow",
        "darkGray",
        "lightGray",
    ];
    NAMES.get(usize::from(n)).unwrap_or(&"none")
}

const LINES: [&str; 28] = [
    "none",
    "single",
    "thick",
    "double",
    "none",
    "single",
    "dotted",
    "dashed",
    "dotDash",
    "dotDotDash",
    "triple",
    "thinThickSmallGap",
    "thickThinSmallGap",
    "thinThickThinSmallGap",
    "thinThickMediumGap",
    "thickThinMediumGap",
    "thinThickThinMediumGap",
    "thinThickLargeGap",
    "thickThinLargeGap",
    "thinThickThinLargeGap",
    "wave",
    "doubleWave",
    "dashSmallGap",
    "dashDotStroked",
    "threeDEmboss",
    "threeDEngrave",
    "outset",
    "inset",
];

/// The attributes of a line around something: kind, width, distance and color.
fn line(kind: u8, width: u8, space: u16, color: &str) -> Option<String> {
    let name = LINES.get(usize::from(kind)).copied().unwrap_or("single");
    (name != "none").then(|| {
        format!("w:val=\"{name}\" w:sz=\"{width}\" w:space=\"{space}\" w:color=\"{color}\"")
    })
}

/// A line as in the first files. `None` if there is no line.
pub(super) fn old_line(b: &[u8]) -> Option<String> {
    let b = b.get(..4)?;
    if b == [0xFF; 4] {
        return None;
    }
    let space = u16::from(b[3] & 0x1F);
    line(b[1], b[0], space, palette(b[2]))
}

pub(super) fn new_line(b: &[u8]) -> Option<String> {
    let rest = b.get(4..8)?;
    if b[..4] == [0xFF; 4] && rest == [0xFF; 4] {
        return None;
    }
    let space = u16_at(rest, 2)? & 0x1F;
    line(rest[1], rest[0], space, &color(b, 0))
}

const TINTS: [&str; 26] = [
    "clear",
    "solid",
    "pct5",
    "pct10",
    "pct20",
    "pct25",
    "pct30",
    "pct40",
    "pct50",
    "pct60",
    "pct70",
    "pct75",
    "pct80",
    "pct90",
    "horzStripe",
    "vertStripe",
    "reverseDiagStripe",
    "diagStripe",
    "horzCross",
    "diagCross",
    "thinHorzStripe",
    "thinVertStripe",
    "thinReverseDiagStripe",
    "thinDiagStripe",
    "thinHorzCross",
    "thinDiagCross",
];

fn tint(n: u16) -> &'static str {
    match n {
        35 | 36 => "pct5",
        37 | 38 => "pct15",
        39..=42 => "pct20",
        43..=45 => "pct35",
        46..=48 => "pct45",
        49..=52 => "pct55",
        53..=55 => "pct65",
        56..=59 => "pct85",
        60..=62 => "pct95",
        n => TINTS.get(usize::from(n)).unwrap_or(&"clear"),
    }
}

/// Background as in the first files: pattern and two colors of the palette.
pub(super) fn old_shade(n: u16) -> Option<[String; 3]> {
    if n == 0 || n == 0xFFFF {
        return None;
    }
    let (fore, back) = ((n & 0x1F) as u8, (n >> 5 & 0x1F) as u8);
    Some([
        tint(n >> 10).into(),
        palette(fore).into(),
        palette(back).into(),
    ])
}

pub(super) fn new_shade(b: &[u8]) -> Option<[String; 3]> {
    let pattern = u16_at(b, 8)?;
    let (fore, back) = (color(b, 0), color(b, 4));
    if pattern == 0xFFFF || (pattern == 0 && back == "auto") {
        return None;
    }
    Some([tint(pattern).into(), fore, back])
}

pub(super) fn shade_xml(shade: &[String; 3]) -> String {
    let [val, fore, back] = shade;
    format!("<w:shd w:val=\"{val}\" w:color=\"{fore}\" w:fill=\"{back}\"/>")
}

/// Properties that a character has or has not. A change can also mean "not as in the style".
const SWITCHES: [(u16, &str); 14] = [
    (0x0835, "b"),
    (0x0836, "i"),
    (0x0837, "strike"),
    (0x0838, "outline"),
    (0x0839, "shadow"),
    (0x083A, "smallCaps"),
    (0x083B, "caps"),
    (0x083C, "vanish"),
    (0x2A53, "dstrike"),
    (0x0854, "imprint"),
    (0x0858, "emboss"),
    (0x085A, "rtl"),
    (0x085C, "bCs"),
    (0x085D, "iCs"),
];

fn underline(n: u8) -> &'static str {
    match n {
        1 => "single",
        2 => "words",
        3 => "double",
        4 | 8 => "dotted",
        6 => "thick",
        7 => "dash",
        9 => "dotDash",
        10 => "dotDotDash",
        11 => "wave",
        20 => "dottedHeavy",
        23 => "dashedHeavy",
        25 => "dashDotHeavy",
        26 => "dashDotDotHeavy",
        27 => "wavyHeavy",
        39 => "dashLong",
        43 => "wavyDouble",
        55 => "dashLongHeavy",
        _ => "none",
    }
}

/// The language with this number in Windows.
fn language(id: u16) -> Option<&'static str> {
    Some(match id {
        0x0401 => "ar-SA",
        0x0402 => "bg-BG",
        0x0403 => "ca-ES",
        0x0404 => "zh-TW",
        0x0405 => "cs-CZ",
        0x0406 => "da-DK",
        0x0407 => "de-DE",
        0x0408 => "el-GR",
        0x0409 => "en-US",
        0x040A | 0x0C0A => "es-ES",
        0x040B => "fi-FI",
        0x040C => "fr-FR",
        0x040D => "he-IL",
        0x040E => "hu-HU",
        0x040F => "is-IS",
        0x0410 => "it-IT",
        0x0411 => "ja-JP",
        0x0412 => "ko-KR",
        0x0413 => "nl-NL",
        0x0414 => "nb-NO",
        0x0415 => "pl-PL",
        0x0416 => "pt-BR",
        0x0418 => "ro-RO",
        0x0419 => "ru-RU",
        0x041A => "hr-HR",
        0x041B => "sk-SK",
        0x041D => "sv-SE",
        0x041E => "th-TH",
        0x041F => "tr-TR",
        0x0421 => "id-ID",
        0x0422 => "uk-UA",
        0x0424 => "sl-SI",
        0x0425 => "et-EE",
        0x0426 => "lv-LV",
        0x0427 => "lt-LT",
        0x0429 => "fa-IR",
        0x042A => "vi-VN",
        0x0439 => "hi-IN",
        0x043E => "ms-MY",
        0x0804 => "zh-CN",
        0x0807 => "de-CH",
        0x0809 => "en-GB",
        0x080A => "es-MX",
        0x080C => "fr-BE",
        0x0810 => "it-CH",
        0x0813 => "nl-BE",
        0x0814 => "nn-NO",
        0x0816 => "pt-PT",
        0x0C07 => "de-AT",
        0x0C09 => "en-AU",
        0x0C0C => "fr-CA",
        0x1009 => "en-CA",
        0x100C => "fr-CH",
        0x1409 => "en-NZ",
        0x1809 => "en-IE",
        _ => return None,
    })
}

/// A point in time as `.doc` files store it.
pub(super) fn date(n: u32) -> Option<String> {
    if n == 0 {
        return None;
    }
    let bits = |from: u32, count: u32| (n >> from) & ((1 << count) - 1);
    let (minute, hour) = (bits(0, 6), bits(6, 5));
    let (day, month, year) = (bits(11, 5), bits(16, 4), 1900 + bits(20, 9));
    let fits = minute < 60 && hour < 24 && (1..=31).contains(&day) && (1..=12).contains(&month);
    fits.then(|| format!("{year}-{month:02}-{day:02}T{hour:02}:{minute:02}:00Z"))
}

#[derive(Clone, Default)]
pub(super) struct Revision {
    pub author: u16,
    pub date: u32,
}

/// The format of some characters.
#[derive(Clone, Default)]
pub(super) struct Characters {
    pub elements: Elements,
    border: Option<String>,
    shade: Option<[String; 3]>,
    pub style: Option<u16>,
    /// The characters stand for something else, such as a picture.
    pub special: bool,
    pub picture: Option<u32>,
    /// The picture holds data of a form field.
    pub is_data: bool,
    pub symbol: Option<(u16, u16)>,
    pub inserted: Option<Revision>,
    pub deleted: Option<Revision>,
    /// Switches that are on, also those from the style.
    pub on: BTreeSet<&'static str>,
}

impl Characters {
    /// Starts with what the style has switched on.
    pub fn with(on: &BTreeSet<&'static str>) -> Self {
        Self {
            on: on.clone(),
            ..Self::default()
        }
    }

    pub fn apply(&mut self, c: &Change<'_>, fonts: &[String], from_style: &BTreeSet<&'static str>) {
        if let Some((_, name)) = SWITCHES.iter().find(|(what, _)| *what == c.what) {
            let in_style = from_style.contains(name);
            let on = match c.byte() {
                0x80 => in_style,
                0x81 => !in_style,
                n => n != 0,
            };
            if on {
                self.on.insert(name);
            } else {
                self.on.remove(name);
            }
            if on == in_style && c.byte() >= 0x80 {
                self.elements.remove(name);
            } else {
                self.elements.flag(name, on);
            }
            return;
        }
        let font = |n: u16| fonts.get(usize::from(n)).filter(|f| !f.is_empty());
        let e = &mut self.elements;
        let word = c.number();
        match c.what {
            0x0801 if c.on() => {
                self.inserted.get_or_insert_default();
            }
            0x0801 => self.inserted = None,
            0x0800 if c.on() => {
                self.deleted.get_or_insert_default();
            }
            0x0800 => self.deleted = None,
            0x4804 => self.inserted.get_or_insert_default().author = word as u16,
            0x6805 => {
                let at = u32_at(c.value, 0).unwrap_or(0);
                self.inserted.get_or_insert_default().date = at;
            }
            0x4863 => self.deleted.get_or_insert_default().author = word as u16,
            0x6864 => {
                let at = u32_at(c.value, 0).unwrap_or(0);
                self.deleted.get_or_insert_default().date = at;
            }
            0x0855 => self.special = c.on(),
            0x6A03 => {
                self.picture = u32_at(c.value, 0);
                self.special = true;
            }
            0x0806 => self.is_data = c.on(),
            0x6A09 => {
                self.symbol = u16_at(c.value, 0).zip(u16_at(c.value, 2));
                self.special = true;
            }
            0x4A30 => self.style = Some(word as u16),
            0x2A33 => {
                *self = Self {
                    special: self.special,
                    picture: self.picture,
                    ..Self::with(from_style)
                };
            }
            0x4A43 => e.set("sz", "val", word),
            0x4A61 => e.set("szCs", "val", word),
            0x4845 if word == 0 => e.remove("position"),
            0x4845 => e.set("position", "val", word),
            0x8840 => e.set("spacing", "val", word),
            0x4852 => e.set("w", "val", word),
            0x484B => e.set("kern", "val", word),
            0x2A48 => {
                let names = ["baseline", "superscript", "subscript"];
                let name = names.get(usize::from(c.byte())).unwrap_or(&"baseline");
                e.set("vertAlign", "val", name);
            }
            0x2A3E => e.set("u", "val", underline(c.byte())),
            0x6877 => {
                let color = color(c.value, 0);
                e.set("u", "color", color);
            }
            0x2A42 => e.set("color", "val", palette(c.byte())),
            0x6870 => e.set("color", "val", color(c.value, 0)),
            0x2A0C => e.set("highlight", "val", highlight(c.byte())),
            0x2A34 => {
                let names = ["none", "dot", "comma", "circle", "underDot"];
                let name = names.get(usize::from(c.byte())).unwrap_or(&"none");
                e.set("em", "val", name);
            }
            0x4A4F => {
                if let Some(name) = font(word as u16) {
                    e.set("rFonts", "ascii", name);
                }
            }
            0x4A50 => {
                if let Some(name) = font(word as u16) {
                    e.set("rFonts", "eastAsia", name);
                }
            }
            0x4A51 => {
                if let Some(name) = font(word as u16) {
                    e.set("rFonts", "hAnsi", name);
                }
            }
            0x4A5E => {
                if let Some(name) = font(word as u16) {
                    e.set("rFonts", "cs", name);
                }
            }
            0x486D | 0x4873 => {
                if let Some(name) = language(word as u16) {
                    e.set("lang", "val", name);
                }
            }
            0x486E | 0x4874 => {
                if let Some(name) = language(word as u16) {
                    e.set("lang", "eastAsia", name);
                }
            }
            0x485F => {
                if let Some(name) = language(word as u16) {
                    e.set("lang", "bidi", name);
                }
            }
            0x0875 => e.flag("noProof", c.on()),
            0x6865 => self.border = old_line(c.value),
            0xCA72 => self.border = new_line(c.value),
            0x4866 => self.shade = old_shade(word as u16),
            0xCA71 => self.shade = new_shade(c.value),
            _ => {}
        }
    }

    pub fn xml(&self, styles: &[Option<String>]) -> String {
        let mut out = String::new();
        let style = self
            .style
            .and_then(|n| styles.get(usize::from(n))?.as_ref());
        // Style 10 is that of all other text.
        if let Some(id) = style.filter(|_| self.style != Some(10)) {
            let _ = write!(out, "<w:rStyle w:val=\"{}\"/>", escape(id));
        }
        out.push_str(&self.elements.xml());
        if let Some(border) = &self.border {
            let _ = write!(out, "<w:bdr {border}/>");
        }
        if let Some(shade) = &self.shade {
            out.push_str(&shade_xml(shade));
        }
        out
    }
}

/// The format of a paragraph.
#[derive(Clone, Default)]
pub(super) struct Paragraphs {
    pub elements: Elements,
    borders: BTreeMap<&'static str, Option<String>>,
    shade: Option<[String; 3]>,
    /// Kind, leader; `None` takes one of the style away.
    tabs: BTreeMap<i32, Option<(u8, u8)>>,
    pub list: Option<u16>,
    /// A number as Word had them before it had lists: its look, and whether it is on.
    pub old_number: Option<Vec<u8>>,
    pub old_level: u8,
    pub level: u8,
    /// How many tables the paragraph is in.
    pub depth: u32,
    pub ends_row: bool,
    pub ends_cell: bool,
}

impl Paragraphs {
    pub fn apply(&mut self, c: &Change<'_>) {
        let e = &mut self.elements;
        let word = c.number();
        match c.what {
            0x2403 | 0x2461 => {
                let names = ["left", "center", "right", "both", "distribute"];
                let name = names.get(usize::from(c.byte())).unwrap_or(&"both");
                e.set("jc", "val", name);
            }
            0x2405 => e.flag("keepLines", c.on()),
            0x2406 => e.flag("keepNext", c.on()),
            0x2407 => e.flag("pageBreakBefore", c.on()),
            0x2431 => e.flag("widowControl", c.on()),
            0x240C => e.flag("suppressLineNumbers", c.on()),
            0x242A => e.flag("suppressAutoHyphens", c.on()),
            0x246D => e.flag("contextualSpacing", c.on()),
            0x2441 => e.flag("bidi", c.on()),
            0x2433 => e.flag("kinsoku", c.on()),
            0x2435 => e.flag("overflowPunct", c.on()),
            0x2437 => e.flag("autoSpaceDE", c.on()),
            0x2438 => e.flag("autoSpaceDN", c.on()),
            0x2448 => e.flag("adjustRightInd", c.on()),
            0x2447 => e.flag("snapToGrid", c.on()),
            0x2640 if c.byte() < 9 => e.set("outlineLvl", "val", c.byte()),
            0x2640 => e.remove("outlineLvl"),
            0x840F | 0x845E => e.set("ind", "left", word),
            0x840E | 0x845D => e.set("ind", "right", word),
            0x8411 | 0x8460 => {
                e.unset("ind", "hanging");
                e.unset("ind", "firstLine");
                let name = if word < 0 { "hanging" } else { "firstLine" };
                e.set("ind", name, word.abs());
            }
            0xA413 => e.set("spacing", "before", word),
            0xA414 => e.set("spacing", "after", word),
            0x245B if c.on() => e.set("spacing", "before", 280),
            0x245C if c.on() => e.set("spacing", "after", 280),
            0x6412 => {
                let rule = match (i16_at(c.value, 2), word) {
                    (Some(1), _) => "auto",
                    (_, n) if n < 0 => "exact",
                    _ => "atLeast",
                };
                if word != 0 {
                    e.set("spacing", "line", word.abs());
                    e.set("spacing", "lineRule", rule);
                }
            }
            0xC60D | 0xC615 => self.change_tabs(c),
            0x6424 => self.border("top", old_line(c.value)),
            0x6425 => self.border("left", old_line(c.value)),
            0x6426 => self.border("bottom", old_line(c.value)),
            0x6427 => self.border("right", old_line(c.value)),
            0x6428 => self.border("between", old_line(c.value)),
            0xC64E => self.border("top", new_line(c.value)),
            0xC64F => self.border("left", new_line(c.value)),
            0xC650 => self.border("bottom", new_line(c.value)),
            0xC651 => self.border("right", new_line(c.value)),
            0xC652 => self.border("between", new_line(c.value)),
            0x442D => self.shade = old_shade(word as u16),
            0xC64D => self.shade = new_shade(c.value),
            OLD_NUMBER => self.old_number = Some(c.value.to_vec()),
            OLD_LEVEL => self.old_level = c.byte(),
            0x460B => self.list = Some(word as u16),
            0x260A => self.level = c.byte().min(8),
            0x2416 if c.on() => self.depth = self.depth.max(1),
            0x2416 => self.depth = 0,
            0x6649 => self.depth = u32_at(c.value, 0).unwrap_or(0),
            0x664A => {
                let depth = i64::from(self.depth) + i64::from(i32_at(c.value, 0).unwrap_or(0));
                self.depth = u32::try_from(depth).unwrap_or(0);
            }
            0x2417 | 0x244C => self.ends_row = c.on(),
            0x244B => self.ends_cell = c.on(),
            0x442C => {
                let (kind, lines) = (c.byte() & 7, c.byte() >> 3);
                if kind == 1 || kind == 2 {
                    let name = if kind == 1 { "drop" } else { "margin" };
                    e.set("framePr", "dropCap", name);
                    e.set("framePr", "lines", lines);
                    e.set("framePr", "wrap", "around");
                }
            }
            0x842F => e.set("framePr", "hSpace", word),
            0x842E => e.set("framePr", "vSpace", word),
            0x841A => e.set("framePr", "w", word),
            0x2423 => {
                let names = ["auto", "notBeside", "around", "none", "tight", "through"];
                let name = names.get(usize::from(c.byte())).unwrap_or(&"auto");
                e.set("framePr", "wrap", name);
            }
            0x261B => {
                let across = ["text", "margin", "page"].get(usize::from(c.byte() >> 6));
                let down = ["margin", "page", "text"].get(usize::from(c.byte() >> 4 & 3));
                e.set("framePr", "hAnchor", across.unwrap_or(&"text"));
                e.set("framePr", "vAnchor", down.unwrap_or(&"text"));
            }
            // Some numbers stand for words.
            0x8418 => match word {
                -4 => e.set("framePr", "xAlign", "center"),
                -8 => e.set("framePr", "xAlign", "right"),
                -12 => e.set("framePr", "xAlign", "inside"),
                -16 => e.set("framePr", "xAlign", "outside"),
                n => e.set("framePr", "x", n),
            },
            0x8419 => match word {
                -4 => e.set("framePr", "yAlign", "top"),
                -8 => e.set("framePr", "yAlign", "center"),
                -12 => e.set("framePr", "yAlign", "bottom"),
                n => e.set("framePr", "y", n),
            },
            _ => {}
        }
    }

    fn border(&mut self, side: &'static str, line: Option<String>) {
        self.borders.insert(side, line);
    }

    fn change_tabs(&mut self, c: &Change<'_>) {
        let b = c.value;
        let deleted = usize::from(u8_at(b, 0).unwrap_or(0));
        for n in 0..deleted {
            if let Some(at) = i16_at(b, 1 + n * 2) {
                self.tabs.insert(at, None);
            }
        }
        // Here the distance within which tabs are deleted comes after the places.
        let close = if c.what == 0xC615 { 2 } else { 0 };
        let start = 1 + deleted * (2 + close);
        let added = usize::from(u8_at(b, start).unwrap_or(0));
        for n in 0..added {
            let at = i16_at(b, start + 1 + n * 2);
            let kind = u8_at(b, start + 1 + added * 2 + n);
            if let Some((at, kind)) = at.zip(kind) {
                self.tabs.insert(at, Some((kind & 7, kind >> 3 & 7)));
            }
        }
    }

    pub fn xml(&self) -> String {
        let mut out = String::new();
        if let Some(list) = self.list.filter(|n| *n < 0x0800) {
            let _ = write!(
                out,
                "<w:numPr><w:ilvl w:val=\"{}\"/><w:numId w:val=\"{list}\"/></w:numPr>",
                self.level
            );
        }
        let mut elements = self.elements.clone();
        let frame = ["dropCap", "x", "y", "xAlign", "yAlign", "w"];
        if frame.iter().all(|a| elements.get("framePr", a).is_none()) {
            elements.remove("framePr");
        }
        out.push_str(&elements.xml());
        if self.borders.values().any(Option::is_some) {
            out.push_str("<w:pBdr>");
            for (side, line) in &self.borders {
                if let Some(line) = line {
                    let _ = write!(out, "<w:{side} {line}/>");
                }
            }
            out.push_str("</w:pBdr>");
        }
        if let Some(shade) = &self.shade {
            out.push_str(&shade_xml(shade));
        }
        if !self.tabs.is_empty() {
            out.push_str("<w:tabs>");
            for (at, tab) in &self.tabs {
                let (kind, leader) = match tab {
                    None => ("clear", "none"),
                    Some((kind, leader)) => (
                        *["left", "center", "right", "decimal", "bar"]
                            .get(usize::from(*kind))
                            .unwrap_or(&"left"),
                        *["none", "dot", "hyphen", "underscore", "heavy", "middleDot"]
                            .get(usize::from(*leader))
                            .unwrap_or(&"none"),
                    ),
                };
                let _ = write!(
                    out,
                    "<w:tab w:val=\"{kind}\" w:leader=\"{leader}\" w:pos=\"{at}\"/>"
                );
            }
            out.push_str("</w:tabs>");
        }
        out
    }
}
