//! How paragraphs with Chinese, Japanese and Korean text break into lines.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::typography::setting_value;

/// Where letters of different sizes stand in a line.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LetterPlace {
    #[default]
    Baseline,
    Top,
    Center,
    Bottom,
}

/// The settings on the "Asian Typography" tab of the paragraph dialog.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct AsianRules {
    /// Some characters may not start or end a line.
    pub edges: bool,
    /// Words with letters are kept whole.
    pub whole_words: bool,
    /// Punctuation may stand in the margin.
    pub hanging: bool,
    /// An opening bracket at the start of a line takes half its room.
    pub narrow_start: bool,
    /// Some room between ideographs and letters, and between ideographs and numbers.
    pub room_at_letters: bool,
    pub room_at_numbers: bool,
    pub place: LetterPlace,
}

impl Default for AsianRules {
    fn default() -> Self {
        Self {
            edges: true,
            whole_words: true,
            hanging: true,
            narrow_start: false,
            room_at_letters: true,
            room_at_numbers: true,
            place: LetterPlace::Baseline,
        }
    }
}

impl AsianRules {
    /// Takes over what a style or a paragraph asks for.
    pub(crate) fn apply(&mut self, settings: &BTreeMap<String, String>) {
        for (name, attributes) in settings {
            let value = setting_value(attributes).unwrap_or("");
            let on = !matches!(value, "0" | "false" | "off");
            match name.rsplit(':').next().unwrap_or(name) {
                "kinsoku" => self.edges = on,
                "wordWrap" => self.whole_words = on,
                "overflowPunct" => self.hanging = on,
                "topLinePunct" => self.narrow_start = on,
                "autoSpaceDE" => self.room_at_letters = on,
                "autoSpaceDN" => self.room_at_numbers = on,
                "textAlignment" => {
                    self.place = match value {
                        "top" => LetterPlace::Top,
                        "center" => LetterPlace::Center,
                        "bottom" => LetterPlace::Bottom,
                        _ => LetterPlace::Baseline,
                    }
                }
                _ => {}
            }
        }
    }

    /// Whether a line may end between two characters, or `None` if that has nothing to do with
    /// these rules.
    pub fn may_break(&self, before: char, after: char) -> Option<bool> {
        if before.is_whitespace() || after.is_whitespace() {
            return None;
        }
        let (a, b) = (kind(before), kind(after));
        let asian = |k: Kind| k != Kind::Other;
        if !asian(a) && !asian(b) {
            let word = |c: char| c.is_alphanumeric();
            return (!self.whole_words && word(before) && word(after)).then_some(true);
        }
        if a == Kind::Hangul && b == Kind::Hangul {
            return Some(!self.whole_words);
        }
        if a == Kind::Hangul || b == Kind::Hangul {
            // Words can be of Hangul and letters or numbers.
            let other = if a == Kind::Hangul { after } else { before };
            if kind(other) == Kind::Other && other.is_alphanumeric() {
                return Some(!self.whole_words);
            }
        }
        if self.edges && (NOT_FIRST.contains(after) || NOT_LAST.contains(before)) {
            return Some(false);
        }
        Some(true)
    }

    /// Whether there is some room between two characters.
    pub fn has_room(&self, before: char, after: char) -> bool {
        let wants = |ideograph: char, other: char| {
            kind(ideograph) == Kind::Ideograph
                && kind(other) == Kind::Other
                && ((self.room_at_letters && other.is_alphabetic())
                    || (self.room_at_numbers && other.is_ascii_digit()))
        };
        wants(before, after) || wants(after, before)
    }

    /// Whether this character can stand in the margin.
    pub fn may_hang(&self, c: char) -> bool {
        self.hanging && "、。，．､｡".contains(c)
    }

    /// Whether this character is narrow at the start of a line.
    pub fn is_narrow_at_start(&self, c: char) -> bool {
        self.narrow_start && WIDE_OPENING.contains(c)
    }
}

const NOT_FIRST: &str = "!%),.:;?]}¢°·ˇˉ―‖’”…‰′″›℃∶、。〃々〉》」』】〕〗〞〟ぁぃぅぇぉっゃゅょゎゕゖ゛゜ゝゞァィゥェォッャュョヮヵヶ・ーヽヾ﹐﹑﹒﹔﹕﹖﹗﹚﹜﹞！＂％＇），．：；？］｀｜｝～￠｡｣､･ｧｨｩｪｫｬｭｮｯｰﾞﾟ";
const NOT_LAST: &str = "$([{£¥‘“‹〈《「『【〔〖〝﹙﹛﹝＄（．［｛｢￡￥";
const WIDE_OPENING: &str = "〈《「『【〔〖〝（［｛";

#[derive(Copy, Clone, PartialEq, Eq)]
enum Kind {
    /// Chinese characters and Japanese syllables
    Ideograph,
    Hangul,
    /// Wide punctuation and signs
    Sign,
    Other,
}

fn kind(c: char) -> Kind {
    match u32::from(c) {
        0x1100..=0x11FF | 0x3130..=0x318F | 0xA960..=0xA97F | 0xAC00..=0xD7FF => Kind::Hangul,
        0x3005..=0x3007
        | 0x3041..=0x3096
        | 0x309D..=0x309F
        | 0x30A1..=0x30FA
        | 0x30FC..=0x30FF
        | 0x3100..=0x312F
        | 0x31A0..=0x31FF
        | 0x2E80..=0x2FDF
        | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF
        | 0xF900..=0xFAFF
        | 0xFF66..=0xFF9D
        | 0x20000..=0x323AF => Kind::Ideograph,
        0x3000..=0x33FF | 0xFE30..=0xFE4F | 0xFF01..=0xFFEF => Kind::Sign,
        _ => Kind::Other,
    }
}

/// Whether a character is as wide as it is high, so that lines are filled up next to it.
pub fn is_wide(c: char) -> bool {
    matches!(kind(c), Kind::Ideograph | Kind::Sign)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_break_where_the_settings_allow_it() {
        let usual = AsianRules::default();
        assert_eq!(usual.may_break('漢', '字'), Some(true));
        assert_eq!(usual.may_break('字', '。'), Some(false));
        assert_eq!(usual.may_break('「', '字'), Some(false));
        assert_eq!(usual.may_break('한', '글'), Some(false));
        assert_eq!(usual.may_break('a', 'b'), None);
        assert!(usual.has_room('字', 'a') && usual.has_room('7', '字'));
        assert!(!usual.has_room('。', 'a') && !usual.has_room('a', '7'));

        let mut own = usual;
        let off = "w:val=\"0\"".to_string();
        let names = ["w:kinsoku", "w:wordWrap", "w:autoSpaceDN"];
        own.apply(&names.map(|n| (n.to_string(), off.clone())).into());
        own.apply(&[("w:topLinePunct".to_string(), String::new())].into());
        assert_eq!(own.may_break('字', '。'), Some(true));
        assert_eq!(own.may_break('한', '글'), Some(true));
        assert_eq!(own.may_break('a', 'b'), Some(true));
        assert!(!own.has_room('7', '字') && own.has_room('a', '字'));
        assert!(own.is_narrow_at_start('「') && !usual.is_narrow_at_start('「'));
    }
}
