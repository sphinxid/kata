//! The codes of fields, such as `SEQ Figure \* ARABIC` or `TOC \o "1-3" \h`.

use crate::numbering::{NumFmt, format_number};

/// A field code taken apart.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FieldCode {
    /// In capitals: `PAGE`, `REF`.
    pub name: String,
    /// What stands before the switches.
    pub args: Vec<String>,
    /// Switches with what follows them. The name is what stands behind the backslash.
    pub switches: Vec<(String, Option<String>)>,
}

/// Fields that only mark something and show nothing themselves.
pub const MARKS: [&str; 4] = ["XE", "TC", "TA", "RD"];

/// Fields that show something of an entry in a list of recipients, or go on in that list.
pub const MERGE_FIELDS: [&str; 12] = [
    "MERGEFIELD",
    "ADDRESSBLOCK",
    "GREETINGLINE",
    "MERGEREC",
    "MERGESEQ",
    "NEXT",
    "NEXTIF",
    "SKIPIF",
    "IF",
    "ASK",
    "FILLIN",
    "SET",
];

pub fn is_merge_field(code: &str) -> bool {
    let name = code.split_whitespace().next().unwrap_or("");
    MERGE_FIELDS.iter().any(|m| m.eq_ignore_ascii_case(name))
}

/// Fields inside of the code of another one stand between these two.
pub const NESTED_START: char = '\u{13}';
pub const NESTED_END: char = '\u{15}';

/// A part of a code that has other fields in it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Piece<'a> {
    Text(&'a str),
    Start,
    End,
}

pub fn pieces(code: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let mut from = 0;
    for (at, c) in code.char_indices() {
        let mark = match c {
            NESTED_START => Piece::Start,
            NESTED_END => Piece::End,
            _ => continue,
        };
        if from < at {
            out.push(Piece::Text(&code[from..at]));
        }
        out.push(mark);
        from = at + 1;
    }
    if from < code.len() {
        out.push(Piece::Text(&code[from..]));
    }
    out
}

/// Puts a field into the code of another one.
pub fn nested(code: &str) -> String {
    format!("{NESTED_START} {} {NESTED_END}", code.trim())
}

/// A code as people read it: `{ IF { MERGEFIELD City } = "Rome" ... }`.
pub fn shown_code(code: &str) -> String {
    code.trim()
        .replace(NESTED_START, "{")
        .replace(NESTED_END, "}")
}

/// Reads what [`shown_code`] shows. Braces that do not belong together stay what they are.
pub fn typed_code(text: &str) -> String {
    let mut out = String::new();
    let mut open: Vec<usize> = Vec::new();
    for c in text.trim().chars() {
        match c {
            '{' => open.push(out.len()),
            '}' => {
                if let Some(at) = open.pop() {
                    let name = out[at + 1..].trim_start();
                    if name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '=') {
                        out.replace_range(at..=at, &NESTED_START.to_string());
                        out.push(NESTED_END);
                        continue;
                    }
                }
            }
            _ => {}
        }
        out.push(c);
    }
    out
}

/// Replaces the fields inside of a code by what they show, the innermost first.
pub fn expand(code: &str, show: &mut dyn FnMut(&str) -> String) -> String {
    let mut code = code.to_string();
    while let Some(end) = code.find(NESTED_END) {
        let Some(start) = code[..end].rfind(NESTED_START) else {
            code.remove(end);
            continue;
        };
        let value = show(code[start + 1..end].trim());
        // Inside of a text in quotes the value is a part of it, otherwise a text of its own.
        let mut in_quotes = false;
        let mut escaped = false;
        for c in code[..start].chars() {
            in_quotes ^= c == '"' && !escaped;
            escaped = c == '\\' && !escaped;
        }
        let is_formula = in_formula(&code[..start]);
        let mut value = if is_formula { value } else { quoted(&value) };
        if in_quotes && !is_formula {
            value = value[1..value.len() - 1].to_string();
        }
        code.replace_range(start..=end, &value);
    }
    code.retain(|c| c != NESTED_START);
    code
}

/// Whether the field that a place is in is a formula.
fn in_formula(before: &str) -> bool {
    let mut depth = 0;
    for (at, c) in before.char_indices().rev() {
        match c {
            NESTED_END => depth += 1,
            NESTED_START if depth == 0 => {
                return before[at + 1..].trim_start().starts_with('=');
            }
            NESTED_START => depth -= 1,
            _ => {}
        }
    }
    before.trim_start().starts_with('=')
}

enum Token {
    Word(String),
    Switch(String),
}

fn tokens(code: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut chars = code.chars().peekable();
    while let Some(&c) = chars.peek() {
        match c {
            c if c.is_whitespace() => {
                chars.next();
            }
            '"' | '“' | '”' => {
                chars.next();
                let mut text = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '"' | '”' => break,
                        '\\' if matches!(chars.peek(), Some('"' | '\\')) => {
                            text.extend(chars.next());
                        }
                        _ => text.push(c),
                    }
                }
                out.push(Token::Word(text));
            }
            '\\' => {
                chars.next();
                // Formats are called `\*`, `\#` and `\@`, all others have a letter.
                let name: String = chars.next().into_iter().collect();
                out.push(Token::Switch(name));
            }
            _ => {
                let mut text = String::new();
                while let Some(c) = chars.next_if(|c| !c.is_whitespace() && *c != '"') {
                    text.push(c);
                }
                out.push(Token::Word(text));
            }
        }
    }
    out
}

/// Puts a text in quotes for a field code.
pub fn quoted(text: &str) -> String {
    let text = text.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{text}\"")
}

impl FieldCode {
    pub fn parse(code: &str) -> Self {
        let code = code.trim();
        if code.starts_with('=') {
            return Self {
                name: "=".into(),
                ..Self::default()
            };
        }
        let mut out = Self::default();
        for token in tokens(code) {
            match token {
                Token::Word(word) if out.name.is_empty() => out.name = word.to_ascii_uppercase(),
                Token::Word(word) => match out.switches.last_mut() {
                    Some((_, value @ None)) => *value = Some(word),
                    Some(_) => {}
                    None => out.args.push(word),
                },
                Token::Switch(name) => out.switches.push((name, None)),
            }
        }
        out
    }

    pub fn has(&self, switch: &str) -> bool {
        self.switches.iter().any(|(name, _)| name == switch)
    }

    /// What follows a switch.
    pub fn value(&self, switch: &str) -> Option<&str> {
        let mut found = self.switches.iter().filter(|(name, _)| name == switch);
        found.find_map(|(_, value)| value.as_deref())
    }

    /// All values of a switch that can be there more than once.
    pub fn values<'a>(&'a self, switch: &'a str) -> impl Iterator<Item = &'a str> + 'a {
        let found = self.switches.iter().filter(move |(name, _)| name == switch);
        found.filter_map(|(_, value)| value.as_deref())
    }

    /// The first argument, also if it stands behind a switch that takes none.
    pub fn target(&self) -> Option<&str> {
        let behind = || self.switches.iter().find_map(|(_, value)| value.as_deref());
        self.args.first().map(String::as_str).or_else(behind)
    }

    /// The format of a number after `\*`. Upper and lower case matter.
    pub fn number_format(&self) -> Option<NumFmt> {
        self.values("*").find_map(|format| match format {
            "Arabic" | "ARABIC" | "arabic" => Some(NumFmt::Decimal),
            "roman" => Some(NumFmt::LowerRoman),
            "ROMAN" | "Roman" => Some(NumFmt::UpperRoman),
            "alphabetic" => Some(NumFmt::LowerLetter),
            "ALPHABETIC" | "Alphabetic" => Some(NumFmt::UpperLetter),
            _ => match format.to_ascii_lowercase().as_str() {
                "ordinal" => Some(NumFmt::Ordinal),
                "cardtext" => Some(NumFmt::CardinalText),
                "ordtext" => Some(NumFmt::OrdinalText),
                _ => None,
            },
        })
    }

    pub fn number(&self, n: u32, usual: NumFmt) -> String {
        let text = format_number(n, self.number_format().unwrap_or(usual));
        self.with_case(text)
    }

    /// Applies `\* Upper` and its like.
    pub fn with_case(&self, text: String) -> String {
        let first_up = |word: &str| {
            let mut letters = word.chars();
            let first: String = letters
                .next()
                .into_iter()
                .flat_map(char::to_uppercase)
                .collect();
            first + letters.as_str()
        };
        let mut text = text;
        for format in self.values("*") {
            text = match format.to_ascii_lowercase().as_str() {
                "upper" => text.to_uppercase(),
                "lower" => text.to_lowercase(),
                "firstcap" => first_up(&text),
                "caps" => text.split(' ').map(first_up).collect::<Vec<_>>().join(" "),
                _ => text,
            };
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_taken_apart() {
        let toc = FieldCode::parse(r#" TOC \o "1-3" \h \z \t "Quote;Title,2" "#);
        assert_eq!(toc.name, "TOC");
        assert_eq!(toc.value("o"), Some("1-3"));
        assert!(toc.has("h") && toc.has("z") && !toc.has("u"));
        assert_eq!(toc.value("t"), Some("Quote;Title,2"));

        let index = FieldCode::parse(r#"INDEX \e ", " \c "2""#);
        assert_eq!(index.value("e"), Some(", "));
        let cite = FieldCode::parse(r"citation Smi20 \p 12 \m Doe19");
        assert_eq!(
            (cite.name.as_str(), cite.target()),
            ("CITATION", Some("Smi20"))
        );
        assert_eq!(FieldCode::parse(r"REF \h _Ref1").target(), Some("_Ref1"));
        let mark = format!("XE {}", quoted(r#"say "hi":C:\x"#));
        assert_eq!(FieldCode::parse(&mark).args, [r#"say "hi":C:\x"#]);
        assert_eq!(FieldCode::parse("").name, "");
        assert_eq!(FieldCode::parse("=A1*2").name, "=");
    }

    #[test]
    fn fields_inside_of_others() {
        let shown = r#"IF { MERGEFIELD City } = "Rome" "Ciao { MERGEFIELD Name }" "Hi { x""#;
        let code = typed_code(shown);
        assert_eq!(shown_code(&code), shown);
        let mut show = |inner: &str| match FieldCode::parse(inner).args[0].as_str() {
            "City" => "New York".to_string(),
            _ => r#"A "B""#.to_string(),
        };
        let plain = expand(&code, &mut show);
        let args = FieldCode::parse(&plain).args;
        assert_eq!(args, ["New York", "=", "Rome", r#"Ciao A "B""#, "Hi { x"]);
        let sum = typed_code("= { MERGEFIELD Net } * 1.1");
        assert_eq!(
            expand(&sum, &mut |_| "20".into()),
            "=  20 * 1.1".replace("=  ", "= ")
        );
        assert_eq!(pieces(&typed_code("{ PAGE } a")).len(), 4);
    }

    #[test]
    fn numbers_and_texts_get_their_format() {
        let number = |code: &str| FieldCode::parse(code).number(4, NumFmt::Decimal);
        assert_eq!(number(r"SEQ Figure \* ARABIC"), "4");
        assert_eq!(number(r"SEQ Figure \* roman"), "iv");
        assert_eq!(number(r"SEQ Figure \* ROMAN"), "IV");
        assert_eq!(number(r"SEQ Figure \* alphabetic \* MERGEFORMAT"), "d");
        assert_eq!(number(r"PAGE \* CardText \* Upper"), "FOUR");
        let caps = FieldCode::parse(r"REF x \* Caps").with_case("one two".into());
        assert_eq!(caps, "One Two");
    }
}
