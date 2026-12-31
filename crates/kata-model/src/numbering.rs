use std::collections::{BTreeMap, BTreeSet};

use kata_primitives::Twip;
use serde::{Deserialize, Serialize};

use crate::style::RunProps;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NumFmt {
    #[default]
    Decimal,
    LowerLetter,
    UpperLetter,
    LowerRoman,
    UpperRoman,
    Bullet,
    None,
    /// 01, 02, 03
    DecimalZero,
    /// 1st, 2nd, 3rd
    Ordinal,
    /// One, Two, Three
    CardinalText,
    /// First, Second, Third
    OrdinalText,
}

impl NumFmt {
    pub const NAMES: [(Self, &str); 11] = [
        (Self::Decimal, "decimal"),
        (Self::LowerLetter, "lowerLetter"),
        (Self::UpperLetter, "upperLetter"),
        (Self::LowerRoman, "lowerRoman"),
        (Self::UpperRoman, "upperRoman"),
        (Self::Bullet, "bullet"),
        (Self::None, "none"),
        (Self::DecimalZero, "decimalZero"),
        (Self::Ordinal, "ordinal"),
        (Self::CardinalText, "cardinalText"),
        (Self::OrdinalText, "ordinalText"),
    ];

    /// The name of this format in Word files.
    pub fn word_name(self) -> &'static str {
        let known = Self::NAMES.iter().find(|(fmt, _)| *fmt == self);
        known.map_or("decimal", |(_, name)| name)
    }

    pub fn from_word_name(name: &str) -> Option<Self> {
        let known = Self::NAMES.iter().find(|(_, known)| *known == name);
        known.map(|(fmt, _)| *fmt)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NumLevel {
    pub ilvl: u8,
    pub start: u32,
    pub fmt: NumFmt,
    /// OOXML level text template, e.g. `"%1."`, `"%1.%2.%3."`, `"•"`.
    pub lvl_text: String,
    /// Level (1-based in OOXML, 0-based `Option<u8>` here) that resets this level's counter.
    /// `None` means default: resets whenever any higher level (`< ilvl`) increments.
    /// `Some(u8::MAX)` means never.
    pub lvl_restart: Option<u8>,
    pub indent_left: Twip,
    pub hanging: Twip,
    /// Font, size and colour of the number or bullet itself.
    #[serde(default)]
    pub props: RunProps,
    #[serde(default)]
    pub follow: NumFollow,
    #[serde(default)]
    pub align: NumAlign,
    /// Paragraphs with this style are on this level.
    #[serde(default)]
    pub style: Option<String>,
}

/// What comes after a number.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NumFollow {
    #[default]
    Tab,
    Space,
    Nothing,
}

/// Which side of a number is at its place.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NumAlign {
    #[default]
    Left,
    Center,
    Right,
}

impl Default for NumLevel {
    fn default() -> Self {
        Self {
            ilvl: 0,
            start: 1,
            fmt: NumFmt::Decimal,
            lvl_text: "%1.".into(),
            lvl_restart: None,
            indent_left: Twip(720),
            hanging: Twip(360),
            props: RunProps::default(),
            follow: NumFollow::Tab,
            align: NumAlign::Left,
            style: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AbstractNum {
    pub id: u32,
    pub levels: BTreeMap<u8, NumLevel>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NumInstance {
    pub id: u32,
    pub abstract_num_id: u32,
    /// Per-level custom start overrides (`w:startOverride`).
    pub start_overrides: BTreeMap<u8, u32>,
}

/// Reference attached to `ParagraphProps` (`w:numPr`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ListRef {
    pub num_id: u32,
    pub ilvl: u8,
}

/// Registry holding OOXML `numbering.xml` abstract & concrete list definitions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NumberingRegistry {
    pub abstract_nums: BTreeMap<u32, AbstractNum>,
    pub nums: BTreeMap<u32, NumInstance>,
}

impl Default for NumberingRegistry {
    fn default() -> Self {
        Self::with_word_defaults()
    }
}

impl NumberingRegistry {
    pub fn with_word_defaults() -> Self {
        let mut abstract_nums = BTreeMap::new();
        let mut nums = BTreeMap::new();

        // Abstract 1: Bulleted list
        let mut bullet_levels = BTreeMap::new();
        let bullets = ["•", "◦", "▪"];
        for lvl in 0..9_u8 {
            bullet_levels.insert(
                lvl,
                NumLevel {
                    ilvl: lvl,
                    start: 1,
                    fmt: NumFmt::Bullet,
                    lvl_text: bullets[(lvl as usize) % bullets.len()].to_string(),
                    lvl_restart: None,
                    indent_left: Twip(720 * (i32::from(lvl) + 1)),
                    hanging: Twip(360),
                    ..NumLevel::default()
                },
            );
        }
        abstract_nums.insert(
            1,
            AbstractNum {
                id: 1,
                levels: bullet_levels,
            },
        );
        nums.insert(
            1,
            NumInstance {
                id: 1,
                abstract_num_id: 1,
                start_overrides: BTreeMap::new(),
            },
        );

        // Abstract 2: Standard Decimal / Alpha / Roman list
        let mut dec_levels = BTreeMap::new();
        for lvl in 0..9_u8 {
            let (fmt, text) = match lvl % 3 {
                0 => (NumFmt::Decimal, format!("%{}.", lvl + 1)),
                1 => (NumFmt::LowerLetter, format!("%{}.", lvl + 1)),
                _ => (NumFmt::LowerRoman, format!("%{}.", lvl + 1)),
            };
            dec_levels.insert(
                lvl,
                NumLevel {
                    ilvl: lvl,
                    start: 1,
                    fmt,
                    lvl_text: text,
                    lvl_restart: None,
                    indent_left: Twip(720 * (i32::from(lvl) + 1)),
                    hanging: Twip(360),
                    ..NumLevel::default()
                },
            );
        }
        abstract_nums.insert(
            2,
            AbstractNum {
                id: 2,
                levels: dec_levels,
            },
        );
        nums.insert(
            2,
            NumInstance {
                id: 2,
                abstract_num_id: 2,
                start_overrides: BTreeMap::new(),
            },
        );

        // Abstract 3: Legal / Technical Multi-Level Outline (`1.`, `1.1.`, `1.1.1.`)
        let mut outline_levels = BTreeMap::new();
        for lvl in 0..9_u8 {
            let mut tmpl = String::new();
            for k in 1..=(lvl + 1) {
                tmpl.push('%');
                tmpl.push_str(&k.to_string());
                tmpl.push('.');
            }
            outline_levels.insert(
                lvl,
                NumLevel {
                    ilvl: lvl,
                    start: 1,
                    fmt: NumFmt::Decimal,
                    lvl_text: tmpl,
                    lvl_restart: None,
                    indent_left: Twip(720 * (i32::from(lvl) + 1)),
                    hanging: Twip(420),
                    ..NumLevel::default()
                },
            );
        }
        abstract_nums.insert(
            3,
            AbstractNum {
                id: 3,
                levels: outline_levels,
            },
        );
        nums.insert(
            3,
            NumInstance {
                id: 3,
                abstract_num_id: 3,
                start_overrides: BTreeMap::new(),
            },
        );

        Self {
            abstract_nums,
            nums,
        }
    }

    pub fn get_level(&self, list_ref: ListRef) -> Option<&NumLevel> {
        let inst = self.nums.get(&list_ref.num_id)?;
        let abs = self.abstract_nums.get(&inst.abstract_num_id)?;
        abs.levels.get(&list_ref.ilvl)
    }

    pub fn create_restarted_num(&mut self, base_num_id: u32, ilvl: u8, start_at: u32) -> u32 {
        let next_id = self.nums.keys().next_back().copied().unwrap_or(0) + 1;
        let abs_id = self.nums.get(&base_num_id).map_or(2, |n| n.abstract_num_id);
        let mut overrides = BTreeMap::new();
        overrides.insert(ilvl, start_at);
        self.nums.insert(
            next_id,
            NumInstance {
                id: next_id,
                abstract_num_id: abs_id,
                start_overrides: overrides,
            },
        );
        next_id
    }

    /// Adds a list of its own that starts as a copy of list `base`. Returns its id.
    pub fn add_list(&mut self, base: u32, mut edit: impl FnMut(&mut NumLevel)) -> u32 {
        let id = self.abstract_nums.keys().next_back().map_or(1, |n| n + 1);
        let source = self.nums.get(&base).map_or(base, |n| n.abstract_num_id);
        let mut levels = self
            .abstract_nums
            .get(&source)
            .map(|a| a.levels.clone())
            .unwrap_or_default();
        levels.values_mut().for_each(&mut edit);
        self.abstract_nums.insert(id, AbstractNum { id, levels });
        let num_id = self.nums.keys().next_back().map_or(1, |n| n + 1);
        let list = NumInstance {
            id: num_id,
            abstract_num_id: id,
            start_overrides: BTreeMap::new(),
        };
        self.nums.insert(num_id, list);
        num_id
    }
}

/// Evaluates multi-level list counters in document order (`TC-STY-006`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListCounterEvaluator {
    /// Counters of each level by the definition of the list: lists that share it go on with the
    /// numbers of each other.
    counters: BTreeMap<u32, [Option<u32>; 9]>,
    /// Levels of lists that have started with a number of their own.
    restarted: BTreeSet<(u32, u8)>,
}

impl ListCounterEvaluator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Advances the counter for `list_ref` and returns `(marker_text, indent_left, hanging)`.
    pub fn next_marker(
        &mut self,
        registry: &NumberingRegistry,
        list_ref: ListRef,
    ) -> Option<(String, Twip, Twip)> {
        let inst = registry.nums.get(&list_ref.num_id)?;
        let abs = registry.abstract_nums.get(&inst.abstract_num_id)?;
        let lvl_idx = (list_ref.ilvl as usize).min(8);
        let lvl_def = abs.levels.get(&(lvl_idx as u8))?;

        let state = self.counters.entry(inst.abstract_num_id);
        let state = state.or_insert([None; 9]);

        // The first item of a list with a start of its own begins there.
        for level in 0..=lvl_idx as u8 {
            if inst.start_overrides.contains_key(&level)
                && self.restarted.insert((list_ref.num_id, level))
            {
                state[usize::from(level)..].fill(None);
            }
        }

        // Ensure any uninitialized ancestor levels start at their default/override start
        for (anc, slot) in state.iter_mut().enumerate().take(lvl_idx) {
            if slot.is_none() {
                let start = inst
                    .start_overrides
                    .get(&(anc as u8))
                    .copied()
                    .or_else(|| abs.levels.get(&(anc as u8)).map(|l| l.start))
                    .unwrap_or(1);
                *slot = Some(start);
            }
        }

        // Advance current level
        let cur_start = inst
            .start_overrides
            .get(&(lvl_idx as u8))
            .copied()
            .unwrap_or(lvl_def.start);
        state[lvl_idx] = Some(match state[lvl_idx] {
            None => cur_start,
            Some(v) => v.saturating_add(1),
        });

        // Reset all deeper levels whose `lvl_restart` triggers on `lvl_idx`
        for (deeper, slot) in state.iter_mut().enumerate().skip(lvl_idx + 1) {
            let should_reset =
                abs.levels
                    .get(&(deeper as u8))
                    .is_none_or(|d| match d.lvl_restart {
                        None => true,
                        Some(restart_on) => restart_on != u8::MAX && (lvl_idx as u8) <= restart_on,
                    });
            if should_reset {
                *slot = None;
            }
        }

        let marker = format_lvl_text(&lvl_def.lvl_text, abs, state);
        Some((marker, lvl_def.indent_left, lvl_def.hanging))
    }
}

/// The number of a paragraph as others refer to it, without the full stop at its end.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListLabel {
    pub own: String,
    /// With the numbers of the levels above, if it does not show them itself: `2(a)`.
    pub full: String,
    pub level: u8,
    pub list: u32,
}

impl ListLabel {
    /// The number of the item this one is in.
    pub fn parent(&self) -> (u32, &str) {
        (self.list, self.full.strip_suffix(&self.own).unwrap_or(""))
    }
}

impl crate::Document {
    /// Numbers of all numbered paragraphs of the text.
    pub fn list_labels(&self) -> BTreeMap<kata_primitives::NodeId, ListLabel> {
        let mut counters = ListCounterEvaluator::new();
        let mut above: BTreeMap<u32, [String; 9]> = BTreeMap::new();
        let mut out = BTreeMap::new();
        if self.numbering.nums.is_empty() {
            return out;
        }
        for id in self.all_editable_paragraph_ids() {
            let list = self.resolve_paragraph_props(id).and_then(|p| p.list_ref);
            let Some(list) = list else { continue };
            let Some((text, ..)) = counters.next_marker(&self.numbering, list) else {
                continue;
            };
            let own = text.trim().trim_end_matches('.').to_string();
            if !own.chars().any(char::is_alphanumeric) {
                continue;
            }
            let level = usize::from(list.ilvl).min(8);
            let levels = above.entry(list.num_id).or_default();
            let before = level.checked_sub(1).map_or("", |l| levels[l].as_str());
            let full = if own.starts_with(before) {
                own.clone()
            } else {
                format!("{before}{own}")
            };
            levels[level].clone_from(&full);
            for deeper in &mut levels[level + 1..] {
                deeper.clone_from(&full);
            }
            let label = ListLabel {
                own,
                full,
                level: list.ilvl,
                list: list.num_id,
            };
            out.insert(id, label);
        }
        out
    }
}

fn format_lvl_text(template: &str, abs: &AbstractNum, state: &[Option<u32>; 9]) -> String {
    let mut out = String::with_capacity(template.len() + 8);
    let bytes = template.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 1 < bytes.len() && (b'1'..=b'9').contains(&bytes[i + 1]) {
            let target_lvl = (bytes[i + 1] - b'1') as usize;
            let val = state[target_lvl].unwrap_or(1);
            let fmt = abs
                .levels
                .get(&(target_lvl as u8))
                .map_or(NumFmt::Decimal, |l| l.fmt);
            out.push_str(&format_number(val, fmt));
            i += 2;
        } else {
            let ch = template[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

pub fn format_number(n: u32, fmt: NumFmt) -> String {
    match fmt {
        NumFmt::Decimal => n.to_string(),
        NumFmt::LowerLetter => to_alpha(n, false),
        NumFmt::UpperLetter => to_alpha(n, true),
        NumFmt::LowerRoman => to_roman(n).to_ascii_lowercase(),
        NumFmt::UpperRoman => to_roman(n),
        NumFmt::Bullet => "•".to_string(),
        NumFmt::None => String::new(),
        NumFmt::DecimalZero => format!("{n:02}"),
        NumFmt::Ordinal => {
            let ending = match (n % 10, n % 100) {
                (_, 11..=13) => "th",
                (1, _) => "st",
                (2, _) => "nd",
                (3, _) => "rd",
                _ => "th",
            };
            format!("{n}{ending}")
        }
        NumFmt::CardinalText => capital(&number_words(n)),
        NumFmt::OrdinalText => capital(&ordinal_words(n)),
    }
}

fn capital(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().map(|c| c.to_ascii_uppercase());
    first.into_iter().chain(letters).collect()
}

const ONES: [&str; 20] = [
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
];
const TENS: [&str; 10] = [
    "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];

/// The number in English words.
pub fn number_words(n: u32) -> String {
    let split = |unit: u32, name: &str| {
        let rest = n % unit;
        let head = format!("{} {name}", number_words(n / unit));
        if rest == 0 {
            head
        } else {
            format!("{head} {}", number_words(rest))
        }
    };
    match n {
        0..=19 => ONES[n as usize].to_string(),
        20..=99 if n.is_multiple_of(10) => TENS[(n / 10) as usize].to_string(),
        20..=99 => format!("{}-{}", TENS[(n / 10) as usize], ONES[(n % 10) as usize]),
        100..=999 => split(100, "hundred"),
        1_000..=999_999 => split(1_000, "thousand"),
        1_000_000..=999_999_999 => split(1_000_000, "million"),
        _ => split(1_000_000_000, "billion"),
    }
}

fn ordinal_words(n: u32) -> String {
    let words = number_words(n);
    let at = words.rfind([' ', '-']).map_or(0, |at| at + 1);
    let (head, last) = words.split_at(at);
    let last = match last {
        "one" => "first".to_string(),
        "two" => "second".to_string(),
        "three" => "third".to_string(),
        "five" => "fifth".to_string(),
        "eight" => "eighth".to_string(),
        "nine" => "ninth".to_string(),
        "twelve" => "twelfth".to_string(),
        _ => match last.strip_suffix('y') {
            Some(stem) => format!("{stem}ieth"),
            None => format!("{last}th"),
        },
    };
    format!("{head}{last}")
}

fn to_alpha(n: u32, upper: bool) -> String {
    if n == 0 {
        return String::new();
    }
    let idx = ((n - 1) % 26) as u8;
    let repeat = ((n - 1) / 26) as usize + 1;
    let ch = ((if upper { b'A' } else { b'a' }) + idx) as char;
    std::iter::repeat_n(ch, repeat).collect()
}

fn to_roman(mut n: u32) -> String {
    if n == 0 {
        return "0".to_string();
    }
    let table = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut out = String::new();
    for (val, sym) in table {
        while n >= val {
            out.push_str(sym);
            n -= val;
        }
    }
    out
}

/// The digits that numbers in the text are shown with, whatever they are in the file.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Numerals {
    /// 123
    #[default]
    Arabic,
    /// \u{0661}\u{0662}\u{0663}
    Hindi,
    /// As the letters before them
    Context,
}

impl Numerals {
    /// The digit to show. `in_arabic` says whether the letters before it are Arabic.
    pub fn show(self, c: char, in_arabic: bool) -> char {
        let hindi = self == Self::Hindi || (self == Self::Context && in_arabic);
        match c.to_digit(10).filter(|_| hindi) {
            Some(n) => char::from_u32(0x0660 + n).unwrap_or(c),
            None => c,
        }
    }
}
