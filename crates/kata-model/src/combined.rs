//! Characters drawn over each other: small readings above a word and characters in a circle.
//! They are kept as `EQ` fields, the form that Word also understands.

/// Escapes what has a meaning of its own in the codes.
fn escape(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if matches!(c, '\\' | ',' | '(' | ')') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The arguments of the outermost brackets after `start`, with escapes taken away. An argument
/// that itself is a code stays as it is.
fn arguments(code: &str) -> Option<Vec<String>> {
    let mut out = vec![String::new()];
    let mut level = 0_u32;
    let mut chars = code.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                let next = chars.peek().copied();
                let is_escape = matches!(next, Some('\\' | ',' | '(' | ')'));
                if is_escape && level == 1 {
                    out.last_mut()?.extend(chars.next());
                } else if level > 0 {
                    out.last_mut()?.push(c);
                    if is_escape {
                        out.last_mut()?.extend(chars.next());
                    }
                }
            }
            '(' => {
                level += 1;
                if level > 1 {
                    out.last_mut()?.push(c);
                }
            }
            ')' => {
                level = level.checked_sub(1)?;
                if level == 0 {
                    return Some(out);
                }
                out.last_mut()?.push(c);
            }
            ',' if level == 1 => out.push(String::new()),
            _ if level > 0 => out.last_mut()?.push(c),
            _ => {}
        }
    }
    None
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum ReadingAlign {
    Center,
    #[default]
    DistributeSpace,
    DistributeLetter,
    Left,
    Right,
}

impl ReadingAlign {
    /// Name in the file, number in the code, and what the user reads.
    pub const ALL: [(Self, &'static str, u8, &'static str); 5] = [
        (Self::Center, "center", 0, "Centered"),
        (
            Self::DistributeLetter,
            "distributeLetter",
            1,
            "0-1-0 (letters)",
        ),
        (
            Self::DistributeSpace,
            "distributeSpace",
            2,
            "1-2-1 (spaces)",
        ),
        (Self::Left, "left", 3, "Left"),
        (Self::Right, "right", 4, "Right"),
    ];
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    pub base: String,
    pub text: String,
    /// Size of the reading in half points.
    pub size: u16,
    /// How far its baseline is above that of the word, in half points.
    pub raise: u16,
    pub align: ReadingAlign,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Combined {
    Reading(Reading),
    Enclosed { shape: char, text: String },
}

/// Shapes around characters, as in Word.
pub const ENCLOSURES: [char; 4] = ['\u{25CB}', '\u{25A1}', '\u{25B3}', '\u{25C7}'];

impl Combined {
    pub fn parse(code: &str) -> Option<Self> {
        let rest = code.trim();
        let rest = rest
            .get(..2)
            .filter(|n| n.eq_ignore_ascii_case("eq"))
            .map(|_| &rest[2..])?;
        let start = rest.find("\\o").or_else(|| rest.find("\\O"))?;
        let args = arguments(&rest[start..])?;
        let [first, second] = args.as_slice() else {
            return None;
        };
        let raised = first
            .trim_start()
            .strip_prefix("\\s\\up")
            .or_else(|| first.trim_start().strip_prefix("\\s \\up"));
        if let Some(raised) = raised {
            let number = |mark: &str| {
                let at = rest[..start].find(mark)? + mark.len();
                let digits: String = rest[at..]
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect();
                digits.parse::<u16>().ok()
            };
            let points: String = raised
                .trim_start()
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            let align = number("jc").and_then(|n| {
                let all = ReadingAlign::ALL.iter();
                all.clone().find(|a| u16::from(a.2) == n).map(|a| a.0)
            });
            return Some(Self::Reading(Reading {
                base: second.clone(),
                text: arguments(raised)?.join(","),
                size: number("hps").unwrap_or(10),
                raise: points.parse::<u16>().unwrap_or(10).saturating_mul(2),
                align: align.unwrap_or_default(),
            }));
        }
        let mut chars = first.trim().chars();
        let shape = chars.next().filter(|_| chars.next().is_none())?;
        // Word also uses the large and the full-width forms.
        let shape = match shape {
            '\u{25CB}' | '\u{25EF}' | '\u{3007}' => ENCLOSURES[0],
            '\u{25A1}' | '\u{25FB}' | '\u{2610}' => ENCLOSURES[1],
            '\u{25B3}' => ENCLOSURES[2],
            '\u{25C7}' => ENCLOSURES[3],
            _ => return None,
        };
        Some(Self::Enclosed {
            shape,
            text: second.trim().to_string(),
        })
    }

    pub fn code(&self) -> String {
        match self {
            Self::Reading(r) => {
                let align = ReadingAlign::ALL.iter().find(|a| a.0 == r.align);
                format!(
                    "EQ \\* jc{} \\* hps{} \\o\\ad(\\s\\up {}({}),{})",
                    align.map_or(2, |a| a.2),
                    r.size,
                    r.raise / 2,
                    escape(&r.text),
                    escape(&r.base)
                )
            }
            Self::Enclosed { shape, text } => format!("EQ \\o\\ac({shape},{})", escape(text)),
        }
    }

    /// What reads as text: the word without its reading.
    pub fn text(&self) -> &str {
        match self {
            Self::Reading(r) => &r.base,
            Self::Enclosed { text, .. } => text,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_survive_being_written_and_read() {
        for combined in [
            Combined::Reading(Reading {
                base: "東京(都)".into(),
                text: "とう, きょう".into(),
                size: 11,
                raise: 18,
                align: ReadingAlign::Center,
            }),
            Combined::Enclosed {
                shape: '\u{25A1}',
                text: "1,2".into(),
            },
        ] {
            assert_eq!(Combined::parse(&combined.code()), Some(combined));
        }
        // The way that Word writes them
        let word = r#"eq \* jc2 \* "Font:MS Mincho" \* hps10 \o\ad(\s\up 9(kan),漢)"#;
        let Some(Combined::Reading(r)) = Combined::parse(word) else {
            panic!("not a reading");
        };
        assert_eq!(
            (r.base.as_str(), r.text.as_str(), r.size),
            ("漢", "kan", 10)
        );
        for other in ["EQ \\f(1,2)", "PAGE", "EQ \\o(a,b,c)", "EQ \\o(", "E"] {
            assert_eq!(Combined::parse(other), None, "{other}");
        }
    }
}
