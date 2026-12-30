//! What a document asks of the letters of a font: kerning, ligatures and other forms of numbers.
//! Files keep these as settings of their own (`w14:ligatures` and so on), and so does the model:
//! see [`RunProps::extras`](crate::RunProps).

use std::collections::BTreeMap;

use kata_primitives::HalfPt;
use serde::{Deserialize, Serialize};

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NumberForm {
    #[default]
    Default,
    /// As high as capital letters.
    Lining,
    OldStyle,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NumberSpacing {
    #[default]
    Default,
    Proportional,
    /// All numbers are equally wide.
    Tabular,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct Typography {
    /// The smallest text whose letters move closer together where they fit.
    pub kerning: Option<HalfPt>,
    pub standard_ligatures: bool,
    pub contextual_ligatures: bool,
    pub historical_ligatures: bool,
    pub discretionary_ligatures: bool,
    pub number_form: NumberForm,
    pub number_spacing: NumberSpacing,
    pub contextual_alternates: bool,
    /// Bit 0 is the first set of the font.
    pub stylistic_sets: u32,
}

/// The names of the settings in a file.
pub const KERNING: &str = "w:kern";
pub const LIGATURES: &str = "w14:ligatures";
pub const NUMBER_FORM: &str = "w14:numForm";
pub const NUMBER_SPACING: &str = "w14:numSpacing";
pub const CONTEXTUAL_ALTERNATES: &str = "w14:cntxtAlts";
/// Here with the numbers of the sets, such as `1 5`; in a file each has an element of its own.
pub const STYLISTIC_SETS: &str = "w14:stylisticSets";

/// The choices of Word for ligatures: name in a file and text.
pub const LIGATURE_CHOICES: [(&str, &str); 6] = [
    ("none", "None"),
    ("standard", "Standard Only"),
    ("standardContextual", "Standard and Contextual"),
    ("historicalDiscretional", "Historical and Discretionary"),
    ("all", "All"),
    ("contextual", "Contextual Only"),
];
pub const NUMBER_FORM_CHOICES: [(&str, &str); 3] = [
    ("default", "Default"),
    ("lining", "Lining"),
    ("oldStyle", "Old-style"),
];
pub const NUMBER_SPACING_CHOICES: [(&str, &str); 3] = [
    ("default", "Default"),
    ("proportional", "Proportional"),
    ("tabular", "Tabular"),
];

/// The value in the attributes of a setting: `w14:val="all"`.
pub fn setting_value(attributes: &str) -> Option<&str> {
    let (_, rest) = attributes.split_once("val=")?;
    let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    rest[1..].split(quote).next()
}

/// The attributes of a setting with this name for a value.
pub fn setting(name: &str, value: &str) -> String {
    let space = name.split(':').next().unwrap_or("w");
    format!("{space}:val=\"{value}\"")
}

/// Which of the `choices` for a setting is in effect.
pub fn chosen(typography: &Typography, name: &str, choices: &[(&str, &str)]) -> Option<usize> {
    choices.iter().position(|(value, _)| {
        let mut own = *typography;
        own.apply(&BTreeMap::from([(name.to_string(), setting(name, value))]));
        own == *typography
    })
}

impl Typography {
    /// Takes over what a style or a run asks for.
    pub fn apply(&mut self, settings: &BTreeMap<String, String>) {
        for (name, attributes) in settings {
            let value = setting_value(attributes).unwrap_or("");
            // The names of namespaces can differ from file to file.
            match name.rsplit(':').next().unwrap_or(name) {
                "kern" => {
                    let size = value.parse().ok().filter(|size| *size > 0);
                    self.kerning = size.map(HalfPt);
                }
                "ligatures" => {
                    let value = value.to_ascii_lowercase();
                    let has = |part: &str| value == "all" || value.contains(part);
                    self.standard_ligatures = has("standard");
                    self.contextual_ligatures = has("contextual");
                    self.historical_ligatures = has("historical");
                    self.discretionary_ligatures = has("discretional");
                }
                "numForm" => {
                    self.number_form = match value {
                        "lining" => NumberForm::Lining,
                        "oldStyle" => NumberForm::OldStyle,
                        _ => NumberForm::Default,
                    }
                }
                "numSpacing" => {
                    self.number_spacing = match value {
                        "proportional" => NumberSpacing::Proportional,
                        "tabular" => NumberSpacing::Tabular,
                        _ => NumberSpacing::Default,
                    }
                }
                "cntxtAlts" => {
                    self.contextual_alternates = !matches!(value, "0" | "false" | "off");
                }
                "stylisticSets" => {
                    self.stylistic_sets = value
                        .split_whitespace()
                        .filter_map(|n| n.parse::<u32>().ok())
                        .filter(|n| (1..=20).contains(n))
                        .fold(0, |sets, n| sets | 1 << (n - 1));
                }
                _ => {}
            }
        }
    }

    /// The settings that lead to this.
    #[must_use]
    pub fn settings(&self) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        let mut keep = |name: &str, value: &str| {
            out.insert(name.to_string(), setting(name, value));
        };
        if let Some(size) = self.kerning {
            keep(KERNING, &size.0.to_string());
        }
        let parts = [
            (self.standard_ligatures, "Standard"),
            (self.contextual_ligatures, "Contextual"),
            (self.historical_ligatures, "Historical"),
            (self.discretionary_ligatures, "Discretional"),
        ];
        let kinds: String = parts.iter().filter(|p| p.0).map(|p| p.1).collect();
        if !kinds.is_empty() {
            keep(
                LIGATURES,
                &format!("{}{}", kinds[..1].to_lowercase(), &kinds[1..]),
            );
        }
        for (name, choices) in [
            (NUMBER_FORM, NUMBER_FORM_CHOICES),
            (NUMBER_SPACING, NUMBER_SPACING_CHOICES),
        ] {
            if let Some(at) = chosen(self, name, &choices).filter(|at| *at > 0) {
                keep(name, choices[at].0);
            }
        }
        if self.contextual_alternates {
            keep(CONTEXTUAL_ALTERNATES, "1");
        }
        let sets = (1..=20).filter(|n| self.stylistic_sets >> (n - 1) & 1 == 1);
        let sets: Vec<String> = sets.map(|n: u32| n.to_string()).collect();
        if !sets.is_empty() {
            keep(STYLISTIC_SETS, &sets.join(" "));
        }
        out
    }

    pub fn kerns(&self, size: HalfPt) -> bool {
        self.kerning.is_some_and(|smallest| size >= smallest)
    }

    /// Whether text of this size looks different from letters set one after the other.
    pub fn is_active(&self, size: HalfPt) -> bool {
        let others = Self {
            kerning: None,
            ..*self
        };
        self.kerns(size) || others != Self::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_of_files_are_understood() {
        let settings = |list: &[(&str, &str)]| -> BTreeMap<String, String> {
            list.iter()
                .map(|(name, value)| ((*name).to_string(), setting(name, value)))
                .collect()
        };
        let mut t = Typography::default();
        assert!(!t.is_active(HalfPt(24)));
        // The normal template of Word
        t.apply(&settings(&[
            (KERNING, "2"),
            (LIGATURES, "standardContextual"),
        ]));
        assert!(t.kerns(HalfPt(24)) && t.standard_ligatures && t.contextual_ligatures);
        assert!(!t.historical_ligatures && !t.discretionary_ligatures);
        t.apply(&settings(&[
            (KERNING, "28"),
            (LIGATURES, "none"),
            (NUMBER_FORM, "oldStyle"),
            (NUMBER_SPACING, "tabular"),
            (STYLISTIC_SETS, "1 5 99"),
        ]));
        assert!(!t.kerns(HalfPt(24)) && t.kerns(HalfPt(28)));
        assert!(!t.standard_ligatures && t.is_active(HalfPt(24)));
        assert_eq!(t.number_form, NumberForm::OldStyle);
        assert_eq!(t.number_spacing, NumberSpacing::Tabular);
        assert_eq!(t.stylistic_sets, 0b1_0001);
        t.apply(&settings(&[(LIGATURES, "all")]));
        assert!(t.historical_ligatures && t.discretionary_ligatures);
        let mut again = Typography::default();
        again.apply(&t.settings());
        assert_eq!(again, t);
        assert_eq!(chosen(&t, LIGATURES, &LIGATURE_CHOICES), Some(4));
    }
}
