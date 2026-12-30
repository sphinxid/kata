//! Letters that change with their neighbours: joined and stacked ones of scripts such as Arabic,
//! Devanagari or Thai, accents, and the kerning and ligatures that a document asks for.

use std::sync::OnceLock;

use harfrust::{Buffer, Direction, Feature, ShapeOptions, ShaperFont, Tag, unicode};
use icu_segmenter::WordSegmenter;
use icu_segmenter::options::WordBreakInvariantOptions;
use kata_model::typography::{NumberForm, NumberSpacing, Typography};
use kata_primitives::{HalfPt, Twip};
use serde::{Deserialize, Serialize};
use skrifa::raw::TableProvider as _;
use unicode_bidi::BidiClass;
use unicode_segmentation::UnicodeSegmentation;

use crate::fonts::{FontDatabase, FontId};

/// A glyph of shaped text and where it is drawn, from the start of its run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShapedGlyph {
    pub glyph_id: u32,
    pub x_offset: Twip,
    pub y_offset: Twip,
    /// The characters that this glyph and the following ones without a text stand for.
    pub text: String,
}

/// Characters that are shown together and their glyphs from the left.
#[derive(Clone, Debug)]
pub(crate) struct Cluster {
    /// Number of the first character.
    pub start: usize,
    /// Number of characters.
    pub len: usize,
    pub width: Twip,
    pub glyphs: Vec<ShapedGlyph>,
}

/// How a character takes part in shaping.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Way {
    Left,
    Right,
    /// As the characters before.
    Same,
}

pub(crate) fn way(c: char) -> Way {
    if is_joiner(c) {
        return Way::Same;
    }
    match unicode_bidi::bidi_class(c) {
        BidiClass::R | BidiClass::AL => Way::Right,
        BidiClass::NSM | BidiClass::BN => Way::Same,
        _ => Way::Left,
    }
}

/// Characters that cannot be seen but change those next to them.
pub(crate) fn is_joiner(c: char) -> bool {
    matches!(
        c,
        '\u{034F}' | '\u{200C}' | '\u{200D}' | '\u{FE00}'..='\u{FE0F}'
    )
}

/// Characters that belong to the one before.
pub(crate) fn is_attached(c: char) -> bool {
    !c.is_ascii() && (is_joiner(c) || unicode_bidi::bidi_class(c) == BidiClass::NSM)
}

/// Whether text with this character cannot be shown letter by letter.
pub(crate) fn is_complex(c: char) -> bool {
    matches!(
        u32::from(c),
        0x0300..=0x036F
            | 0x0483..=0x0489
            | 0x0590..=0x109F
            | 0x1100..=0x11FF
            | 0x135D..=0x135F
            | 0x1700..=0x1CFF
            | 0x1DC0..=0x1DFF
            | 0x200C..=0x200D
            | 0x20D0..=0x20FF
            | 0x2CEF..=0x2CF1
            | 0x2DE0..=0x2DFF
            | 0x3099..=0x309A
            | 0xA66F..=0xA69F
            | 0xA800..=0xABFF
            | 0xFB1D..=0xFDFF
            | 0xFE00..=0xFE0F
            | 0xFE20..=0xFE2F
            | 0xFE70..=0xFEFE
            | 0x10A00..=0x11FFF
            | 0x1E800..=0x1E95F
            | 0x1F3FB..=0x1F3FF
    )
}

/// Letters of a script that has rules of its own, and not only accents on top of letters.
fn has_own_rules(c: char) -> bool {
    is_complex(c)
        && matches!(u32::from(c), 0x0590..=0x1CFF | 0xA800..=0xABFF | 0xFB1D..=0xFEFE | 0x10A00..=0x1E95F)
}

/// The script of a character, or nothing if it occurs in many.
pub(crate) fn script(c: char) -> Option<u32> {
    let tag = unicode::script(u32::from(c)).tag();
    let shared = [Tag::new(b"Zyyy"), Tag::new(b"Zinh"), Tag::new(b"Zzzz")];
    (!shared.contains(&tag)).then(|| u32::from_be_bytes(tag.to_be_bytes()))
}

/// Whether a font without the accent `mark` has it together with the letter before.
pub(crate) fn composes(letter: char, mark: char) -> Option<char> {
    unicode::compose(u32::from(letter), u32::from(mark)).and_then(char::from_u32)
}

/// The features for text that has to follow no rules of a script: what Word shows without being
/// asked is less than what fonts offer.
fn features(typography: &Typography, size: HalfPt, spaced: bool, own_rules: bool) -> Vec<Feature> {
    let mut out = Vec::new();
    let mut set = |tag: &[u8; 4], on: bool| {
        out.push(Feature::new(Tag::new(tag), u32::from(on), ..));
    };
    if !own_rules || typography.kerns(size) {
        set(b"kern", typography.kerns(size));
    }
    // Letters that are kept apart do not become one.
    let joins = !spaced;
    if !own_rules || spaced {
        set(b"liga", typography.standard_ligatures && joins);
        set(b"clig", typography.contextual_ligatures && joins);
    }
    if !own_rules {
        set(b"calt", typography.contextual_alternates);
    }
    if typography.historical_ligatures && joins {
        set(b"hlig", true);
    }
    if typography.discretionary_ligatures && joins {
        set(b"dlig", true);
    }
    match typography.number_form {
        NumberForm::Default => {}
        NumberForm::Lining => set(b"lnum", true),
        NumberForm::OldStyle => set(b"onum", true),
    }
    match typography.number_spacing {
        NumberSpacing::Default => {}
        NumberSpacing::Proportional => set(b"pnum", true),
        NumberSpacing::Tabular => set(b"tnum", true),
    }
    for n in 1..=20_u8 {
        if typography.stylistic_sets >> (n - 1) & 1 == 1 {
            set(&[b's', b's', b'0' + n / 10, b'0' + n % 10], true);
        }
    }
    out
}

/// Text that is shaped in one go: one font, one direction, one script and no spaces.
pub(crate) struct Piece<'a> {
    pub font: FontId,
    pub size: HalfPt,
    /// Width of the letters in percent.
    pub scale: u16,
    pub text: &'a [char],
    pub right_to_left: bool,
    pub typography: &'a Typography,
    /// Whether there is extra room between the letters.
    pub spaced: bool,
    pub language: &'a str,
}

/// Whether the font itself knows how the letters of Arabic join.
pub(crate) fn joins_arabic(bytes: &[u8], index: u32) -> bool {
    skrifa::FontRef::from_index(bytes, index)
        .and_then(|font| font.gsub())
        .and_then(|gsub| gsub.feature_list())
        .is_ok_and(|list| {
            let mut records = list.feature_records().iter();
            records.any(|r| r.feature_tag() == Tag::new(b"init"))
        })
}

/// The glyphs of a piece of text in the order of its characters. `None` if the font cannot do it.
pub(crate) fn shape(fonts: &FontDatabase, piece: &Piece<'_>) -> Option<Vec<Cluster>> {
    let loaded = fonts.get(piece.font)?;
    let font = loaded.for_shaping()?;
    let mut buffer = Buffer::new();
    for (n, c) in piece.text.iter().enumerate() {
        buffer.push(u32::from(*c), n as u32);
    }
    buffer.set_direction(if piece.right_to_left {
        Direction::RightToLeft
    } else {
        Direction::LeftToRight
    });
    buffer.set_language(piece.language.parse().ok());
    buffer.guess_segment_properties();
    let own_rules = piece.text.iter().any(|c| has_own_rules(*c));
    let features = features(piece.typography, piece.size, piece.spaced, own_rules);
    let options = ShapeOptions::new().features(&features);
    harfrust::shape(&ShaperFont::new(font), &mut buffer, options).ok()?;

    let em = f64::from(loaded.metrics.units_per_em.max(1));
    let unit = f64::from(piece.size.to_twip().0) / em;
    let wide = unit * f64::from(piece.scale) / 100.0;
    let twips = |units: i32, unit: f64| Twip((f64::from(units) * unit).round() as i32);
    let mut out: Vec<Cluster> = Vec::new();
    let mut pen = 0;
    let glyphs = buffer.glyph_infos().iter().zip(buffer.glyph_positions());
    for (info, place) in glyphs {
        let start = info.cluster as usize;
        if out.last().is_none_or(|last| last.start != start) {
            pen = 0;
            out.push(Cluster {
                start,
                len: 0,
                width: Twip::ZERO,
                glyphs: Vec::new(),
            });
        }
        let cluster = out.last_mut()?;
        cluster.glyphs.push(ShapedGlyph {
            glyph_id: info.glyph_id,
            x_offset: twips(pen + place.x_offset, wide),
            y_offset: twips(-place.y_offset, unit),
            text: String::new(),
        });
        pen += place.x_advance;
        cluster.width = twips(pen, wide).max_zero();
    }
    out.sort_by_key(|c| c.start);
    let mut end = piece.text.len();
    for cluster in out.iter_mut().rev() {
        cluster.len = end.checked_sub(cluster.start).filter(|len| *len > 0)?;
        cluster.glyphs[0].text = piece.text[cluster.start..end].iter().collect();
        end = cluster.start;
    }
    (end == 0).then_some(out)
}

/// The numbers of the characters that begin a letter as a reader sees it.
pub(crate) fn letter_starts(text: &[char]) -> Vec<usize> {
    let text: String = text.iter().collect();
    let mut at = 0;
    text.graphemes(true)
        .map(|letter| {
            let start = at;
            at += letter.chars().count();
            start
        })
        .collect()
}

/// Places between words in scripts that write them without spaces, such as Thai and Khmer.
pub(crate) fn unspaced_word_breaks(text: &str) -> Vec<usize> {
    static WORDS: OnceLock<icu_segmenter::WordSegmenterBorrowed<'static>> = OnceLock::new();
    let unspaced = |c: char| {
        matches!(
            u32::from(c),
            0x0E01..=0x0EFF | 0x1000..=0x109F | 0x1780..=0x17DD | 0xA9E0..=0xA9FF | 0xAA60..=0xAA7F
        )
    };
    let mut out = Vec::new();
    if text.is_ascii() || !text.contains(unspaced) {
        return out;
    }
    let words =
        WORDS.get_or_init(|| WordSegmenter::new_dictionary(WordBreakInvariantOptions::default()));
    let mut at = 0;
    while let Some(found) = text[at..].find(unspaced) {
        let start = at + found;
        let rest = &text[start..];
        let len = rest.find(|c| !unspaced(c)).unwrap_or(rest.len());
        let breaks = words.segment_str(&rest[..len]);
        out.extend(breaks.filter(|b| *b > 0 && *b < len).map(|b| start + b));
        at = start + len;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_without_spaces_are_found() {
        // "The Thai language is easy"
        let text = "ภาษาไทยง่าย";
        let breaks = unspaced_word_breaks(text);
        let words: Vec<&str> = [0]
            .iter()
            .chain(&breaks)
            .zip(breaks.iter().chain(&[text.len()]))
            .map(|(a, b)| &text[*a..*b])
            .collect();
        assert_eq!(words, ["ภาษา", "ไทย", "ง่าย"]);
        assert_eq!(unspaced_word_breaks("Two words"), [0_usize; 0]);
        assert_eq!(unspaced_word_breaks("שלום עולם"), [0_usize; 0]);
    }

    #[test]
    fn scripts_and_directions() {
        assert_ne!(script('a'), script('ก'));
        assert_eq!(script('('), None);
        assert_eq!(way('ש'), Way::Right);
        assert_eq!(way('\u{0651}'), Way::Same);
        assert_eq!(way('4'), Way::Left);
        assert!(!is_complex('é') && !is_complex('漢') && is_complex('ค'));
        assert_eq!(composes('e', '\u{301}'), Some('é'));
    }
}
