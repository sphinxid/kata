use std::collections::BTreeMap;

use kata_primitives::Twip;
use serde::{Deserialize, Serialize};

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
}

impl NumFmt {
    const NAMES: [(Self, &str); 7] = [
        (Self::Decimal, "decimal"),
        (Self::LowerLetter, "lowerLetter"),
        (Self::UpperLetter, "upperLetter"),
        (Self::LowerRoman, "lowerRoman"),
        (Self::UpperRoman, "upperRoman"),
        (Self::Bullet, "bullet"),
        (Self::None, "none"),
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

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NumLevel {
    pub ilvl: u8,
    pub start: u32,
    pub fmt: NumFmt,
    /// OOXML level text template, e.g. `"%1."`, `"%1.%2.%3."`, `"•"`.
    pub lvl_text: String,
    /// Level (1-based in OOXML, 0-based `Option<u8>` here) that resets this level's counter.
    /// `None` means default: resets whenever any higher level (`< ilvl`) increments.
    pub lvl_restart: Option<u8>,
    pub indent_left: Twip,
    pub hanging: Twip,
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
}

/// Evaluates multi-level list counters in document order (`TC-STY-006`).
#[derive(Default)]
pub struct ListCounterEvaluator {
    /// `(num_id) -> [counter per ilvl 0..9]`
    counters: BTreeMap<u32, [Option<u32>; 9]>,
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

        let state = self.counters.entry(list_ref.num_id).or_insert([None; 9]);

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
                        Some(restart_on) => (lvl_idx as u8) <= restart_on,
                    });
            if should_reset {
                *slot = None;
            }
        }

        let marker = format_lvl_text(&lvl_def.lvl_text, abs, state);
        Some((marker, lvl_def.indent_left, lvl_def.hanging))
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
    }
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
