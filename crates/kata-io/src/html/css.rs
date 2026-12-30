//! The part of CSS that text formatting needs.

use std::collections::HashMap;

use kata_model::style::{LineSpacing, VerticalAlign};
use kata_model::{
    Alignment, BorderSpec, BorderStyle, CellBorders, ColorValue, FontRef, ParagraphProps, RunProps,
    ToggleProp, UnderlineStyle,
};
use kata_primitives::{Color, EighthPt, HalfPt, Line240, Twip};

/// Properties with their values, the later ones win.
#[derive(Clone, Debug, Default)]
pub(super) struct Css(Vec<(String, String)>);

impl Css {
    pub fn parse(text: &str) -> Self {
        let mut all = Vec::new();
        let mut from = 0;
        let mut quote = None;
        let mut depth = 0_i32;
        // A semicolon in quotes or in `url(data:...;base64)` ends nothing.
        for (i, c) in text.char_indices().chain([(text.len(), ';')]) {
            match (quote, c) {
                (Some(q), c) if c == q => quote = None,
                (Some(_), _) if i < text.len() => {}
                (None, '"' | '\'') => quote = Some(c),
                (None, '(') => depth += 1,
                (None, ')') => depth -= 1,
                (_, ';') if depth <= 0 || i == text.len() => {
                    if let Some((name, value)) = text[from..i].split_once(':') {
                        let value = value.trim().trim_end_matches("!important").trim();
                        all.push((name.trim().to_ascii_lowercase(), value.to_string()));
                    }
                    from = (i + 1).min(text.len());
                }
                _ => {}
            }
        }
        Self(all)
    }

    pub fn extend(&mut self, other: &Self) {
        self.0.extend(other.0.iter().cloned());
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        let mut all = self.0.iter().rev();
        all.find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    fn lower(&self, name: &str) -> Option<String> {
        self.get(name).map(str::to_ascii_lowercase)
    }

    pub fn is(&self, name: &str, value: &str) -> bool {
        self.get(name)
            .is_some_and(|v| v.eq_ignore_ascii_case(value))
    }

    pub fn hides(&self) -> bool {
        self.is("display", "none") || self.is("mso-hide", "all")
    }

    /// Whether spaces and line ends stay as they are.
    pub fn keeps_spaces(&self) -> Option<bool> {
        let value = self.lower("white-space")?;
        match value.as_str() {
            "pre" | "pre-wrap" | "break-spaces" => Some(true),
            "normal" | "nowrap" => Some(false),
            _ => None,
        }
    }

    /// Whether a line is asked for around a table or cell.
    pub fn has_border(&self) -> bool {
        self.0.iter().any(|(name, value)| {
            let line = name.starts_with("border")
                && !name.contains("collapse")
                && !name.contains("spacing")
                && !name.contains("radius")
                && !name.contains("color")
                && !name.contains("image");
            let v = value.to_ascii_lowercase();
            let none = ["none", "hidden", "initial", "inherit", "unset", "medium"];
            let zero = v.split_ascii_whitespace().any(|w| {
                let number = w.trim_end_matches(|c: char| c.is_ascii_alphabetic());
                number.parse::<f32>().is_ok_and(|n| n <= 0.0)
            });
            line && !zero && !v.is_empty() && !none.iter().any(|n| v.contains(n))
        })
    }

    /// Lines around a paragraph.
    pub fn borders(&self) -> Option<CellBorders> {
        let side = |name: &str| {
            let value = self
                .lower(&format!("border-{name}"))
                .or_else(|| self.lower("border"))?;
            let one = Self(vec![("border".into(), value.clone())]);
            if !one.has_border() {
                return None;
            }
            let mut line = BorderSpec::default();
            for word in value.split_ascii_whitespace() {
                if let Some(width) = length(word, 12.0) {
                    line.width = EighthPt((width.0 * 8 / 20).clamp(2, 96) as u16);
                } else if let Some(c) = color(word).filter(|c| *c != Color::BLACK) {
                    line.color = ColorValue::Rgb(c);
                } else {
                    line.style = match word {
                        "double" => BorderStyle::Double,
                        "dotted" => BorderStyle::Dotted,
                        "dashed" => BorderStyle::Dashed,
                        _ => line.style,
                    };
                }
            }
            Some(line)
        };
        let all = CellBorders {
            top: side("top"),
            bottom: side("bottom"),
            left: side("left"),
            right: side("right"),
        };
        (all != CellBorders::default()).then_some(all)
    }

    pub fn background(&self) -> Option<Color> {
        let value = self
            .lower("background-color")
            .or_else(|| self.lower("background"))?;
        color(&value).filter(|c| c.a > 0)
    }

    /// `size` is the size of the text around in points.
    pub fn apply_to_text(&self, run: &mut RunProps, size: &mut f32, in_link: bool) {
        if let Some(value) = self.lower("font-weight") {
            let heavy = matches!(value.as_str(), "bold" | "bolder")
                || value.parse::<u16>().is_ok_and(|n| n >= 600);
            let light = matches!(value.as_str(), "normal" | "lighter")
                || value.parse::<u16>().is_ok_and(|n| n < 600);
            if heavy {
                run.bold = ToggleProp::ToggleOn;
            } else if light {
                run.bold = ToggleProp::ForceOff;
            }
        }
        if let Some(value) = self.lower("font-style") {
            run.italic = match value.as_str() {
                "italic" | "oblique" => ToggleProp::ToggleOn,
                "normal" => ToggleProp::ForceOff,
                _ => run.italic,
            };
        }
        let lines = self.lower("text-decoration-line");
        if let Some(value) = lines.or_else(|| self.lower("text-decoration")) {
            let words: Vec<&str> = value.split_ascii_whitespace().collect();
            if words.contains(&"underline") && !in_link {
                let kind = self.lower("text-decoration-style").unwrap_or_default();
                run.underline = Some(match kind.as_str() {
                    "double" => UnderlineStyle::Double,
                    "dotted" => UnderlineStyle::Dotted,
                    "dashed" => UnderlineStyle::Dashed,
                    "wavy" => UnderlineStyle::Wave,
                    _ => UnderlineStyle::Single,
                });
            }
            if words.contains(&"line-through") {
                run.strike = ToggleProp::ToggleOn;
            }
            if words.contains(&"none") {
                run.underline = in_link.then_some(UnderlineStyle::None).or(run.underline);
            }
        }
        if let Some(value) = self.lower("color")
            && !in_link
        {
            // Black is what text has anyway, and stays readable on a dark page.
            run.color = match color(&value) {
                Some(Color {
                    r: 0, g: 0, b: 0, ..
                }) => None,
                Some(c) => Some(ColorValue::Rgb(Color::rgb(c.r, c.g, c.b))),
                None => run.color.take(),
            };
        }
        if let Some(back) = self.background() {
            run.shading = (back != Color::WHITE).then_some(ColorValue::Rgb(back));
        }
        if let Some(name) = self.get("font-family").and_then(font_name) {
            run.font = Some(FontRef::Direct(name));
        }
        if let Some(points) = self.lower("font-size").and_then(|v| font_size(&v, *size)) {
            *size = points;
            run.size = Some(half_points(points));
        }
        match self.lower("vertical-align").as_deref() {
            Some("super") => run.vertical_align = Some(VerticalAlign::Superscript),
            Some("sub") => run.vertical_align = Some(VerticalAlign::Subscript),
            Some("baseline") => run.vertical_align = None,
            _ => {}
        }
        if self.is("font-variant", "small-caps") {
            run.small_caps = ToggleProp::ToggleOn;
        }
        if self.is("text-transform", "uppercase") {
            run.all_caps = ToggleProp::ToggleOn;
        }
        if let Some(room) = self.lower("letter-spacing").and_then(|v| length(&v, *size)) {
            run.spacing = Some(room).filter(|r| *r != Twip::ZERO);
        }
    }

    pub fn apply_to_paragraph(&self, p: &mut ParagraphProps, size: f32) {
        if let Some(value) = self.lower("text-align") {
            p.alignment = alignment(&value).or(p.alignment);
        }
        let get = |name: &str| self.lower(name).and_then(|v| length(&v, size));
        // `margin: top right bottom left`, with the later ones left out if they are the same.
        let sides = self.lower("margin").map(|v| {
            let all: Vec<Option<Twip>> = v
                .split_ascii_whitespace()
                .map(|v| length(v, size))
                .collect();
            let at = |n: usize, or: usize| all.get(n).or(all.get(or)).copied().flatten();
            let right = at(1, 0);
            [
                at(0, 0),
                right,
                at(2, 0),
                all.get(3).copied().flatten().or(right),
            ]
        });
        let side = |name: &str, n: usize| get(name).or_else(|| sides.and_then(|s| s[n]));
        let limit = |t: Twip| Twip(t.0.clamp(-7200, 14_400));
        if let Some(v) = side("margin-top", 0) {
            p.space_before = Some(limit(v).max_zero());
        }
        if let Some(v) = side("margin-bottom", 2) {
            p.space_after = Some(limit(v).max_zero());
        }
        if let Some(v) = side("margin-left", 3).filter(|v| *v != Twip::ZERO) {
            p.indent_left = Some(limit(v));
        }
        if let Some(v) = side("margin-right", 1).filter(|v| *v != Twip::ZERO) {
            p.indent_right = Some(limit(v));
        }
        if let Some(v) = get("text-indent").filter(|v| *v != Twip::ZERO) {
            p.first_line_indent = Some(limit(v));
        }
        if let Some(value) = self.lower("line-height") {
            let factor = value.strip_suffix('%').map_or_else(
                || value.parse::<f32>().ok(),
                |n| n.trim().parse::<f32>().ok().map(|n| n / 100.0),
            );
            if let Some(factor) = factor.filter(|f| (0.5..=10.0).contains(f)) {
                // 1.2 is about what a font takes for a line by itself.
                let lines = if self.get("mso-line-height-rule").is_some() || value.ends_with('%') {
                    factor
                } else {
                    factor / 1.2
                };
                let lines = Line240((lines * 240.0).round() as i32);
                p.line_spacing = Some(LineSpacing::Auto(lines));
            } else if let Some(v) = length(&value, size).filter(|v| v.0 > 0) {
                p.line_spacing = Some(if self.is("mso-line-height-rule", "exactly") {
                    LineSpacing::Exact(v)
                } else {
                    LineSpacing::AtLeast(v)
                });
            }
        }
        let new_page = |name: &str| {
            self.lower(name)
                .is_some_and(|v| matches!(v.as_str(), "always" | "page"))
        };
        if new_page("page-break-before") || new_page("break-before") {
            p.page_break_before = Some(true);
        }
        if self.is("page-break-after", "avoid") {
            p.keep_next = Some(true);
        }
        if self.is("direction", "rtl") {
            p.bidi = Some(true);
        }
    }
}

pub(super) fn alignment(value: &str) -> Option<Alignment> {
    match value {
        "left" | "start" | "-webkit-left" => Some(Alignment::Left),
        "center" | "-webkit-center" | "middle" => Some(Alignment::Center),
        "right" | "end" | "-webkit-right" => Some(Alignment::Right),
        "justify" => Some(Alignment::Justify),
        _ => None,
    }
}

pub(super) fn half_points(points: f32) -> HalfPt {
    HalfPt((points.clamp(1.0, 1638.0) * 2.0).round() as u16)
}

fn font_size(value: &str, around: f32) -> Option<f32> {
    // Sizes of a page that is meant to be read at 16 pixels, which are 12 points.
    let points = match value {
        "xx-small" => 7.0,
        "x-small" => 7.5,
        "small" => 10.0,
        "medium" => 12.0,
        "large" => 13.5,
        "x-large" => 18.0,
        "xx-large" => 24.0,
        "smaller" => around / 1.2,
        "larger" => around * 1.2,
        _ => match value.strip_suffix('%') {
            Some(n) => around * n.trim().parse::<f32>().ok()? / 100.0,
            None => length(value, around)?.to_pt_f32(),
        },
    };
    (points.is_finite() && points > 0.0).then_some(points)
}

/// The first name of a list of fonts.
fn font_name(list: &str) -> Option<String> {
    let first = list.split(',').next()?.trim().trim_matches(['"', '\'']);
    let name = match first.to_ascii_lowercase().as_str() {
        "" | "inherit" | "initial" | "unset" | "system-ui" | "-apple-system" | "ui-sans-serif"
        | "blinkmacsystemfont" => {
            return None;
        }
        "sans-serif" => "Arial",
        "serif" => "Times New Roman",
        "monospace" | "ui-monospace" => "Courier New",
        _ => first,
    };
    // Names that a page brings its own font for say nothing here.
    (!name.starts_with("var(") && name.len() < 80).then(|| name.to_string())
}

/// A length, with `em` meaning `size` points.
pub(super) fn length(value: &str, size: f32) -> Option<Twip> {
    let value = value.trim();
    let digits = value
        .bytes()
        .position(|b| !(b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'+')))
        .unwrap_or(value.len());
    let number: f32 = value[..digits].parse().ok()?;
    let points = match value[digits..].trim() {
        "" if number != 0.0 => return None,
        "pt" | "" => number,
        "px" => number * 0.75,
        "in" => number * 72.0,
        "cm" => number * 72.0 / 2.54,
        "mm" => number * 72.0 / 25.4,
        "pc" | "rem" => number * 12.0,
        "em" => number * size,
        "ex" | "ch" => number * size / 2.0,
        _ => return None,
    };
    points
        .is_finite()
        .then(|| Twip((points.clamp(-2000.0, 2000.0) * 20.0).round() as i32))
}

const COLORS: &[(&str, u32)] = &[
    ("black", 0x00_0000),
    ("silver", 0xc0_c0c0),
    ("gray", 0x80_8080),
    ("grey", 0x80_8080),
    ("white", 0xff_ffff),
    ("maroon", 0x80_0000),
    ("red", 0xff_0000),
    ("purple", 0x80_0080),
    ("fuchsia", 0xff_00ff),
    ("magenta", 0xff_00ff),
    ("green", 0x00_8000),
    ("lime", 0x00_ff00),
    ("olive", 0x80_8000),
    ("yellow", 0xff_ff00),
    ("navy", 0x00_0080),
    ("blue", 0x00_00ff),
    ("teal", 0x00_8080),
    ("aqua", 0x00_ffff),
    ("cyan", 0x00_ffff),
    ("orange", 0xff_a500),
    ("brown", 0xa5_2a2a),
    ("pink", 0xff_c0cb),
    ("gold", 0xff_d700),
    ("violet", 0xee_82ee),
    ("indigo", 0x4b_0082),
    ("crimson", 0xdc_143c),
    ("tomato", 0xff_6347),
    ("coral", 0xff_7f50),
    ("salmon", 0xfa_8072),
    ("khaki", 0xf0_e68c),
    ("beige", 0xf5_f5dc),
    ("lightgray", 0xd3_d3d3),
    ("lightgrey", 0xd3_d3d3),
    ("lightblue", 0xad_d8e6),
    ("lightgreen", 0x90_ee90),
    ("lightyellow", 0xff_ffe0),
    ("whitesmoke", 0xf5_f5f5),
    ("darkgray", 0xa9_a9a9),
    ("darkgrey", 0xa9_a9a9),
    ("dimgray", 0x69_6969),
    ("dimgrey", 0x69_6969),
    ("darkred", 0x8b_0000),
    ("darkgreen", 0x00_6400),
    ("darkblue", 0x00_008b),
    ("darkorange", 0xff_8c00),
    ("royalblue", 0x41_69e1),
    ("steelblue", 0x46_82b4),
    ("skyblue", 0x87_ceeb),
    ("turquoise", 0x40_e0d0),
    ("windowtext", 0x00_0000),
];

pub(super) fn color(value: &str) -> Option<Color> {
    let value = value.trim().to_ascii_lowercase();
    if let Some(inside) = value
        .strip_prefix("rgba(")
        .or_else(|| value.strip_prefix("rgb("))
    {
        let parts: Vec<&str> = inside
            .trim_end_matches(|c| c != ')')
            .trim_end_matches(')')
            .split([',', ' ', '/'])
            .filter(|p| !p.is_empty())
            .collect();
        let part = |n: usize| {
            let text: &str = parts.get(n)?;
            let number = match text.strip_suffix('%') {
                Some(p) => p.parse::<f32>().ok()? * 2.55,
                None => text.parse::<f32>().ok()?,
            };
            Some(number.clamp(0.0, 255.0).round() as u8)
        };
        let clear = parts.get(3).is_some_and(|a| {
            let number = a.trim_end_matches('%').parse::<f32>();
            number.is_ok_and(|n| n <= 0.0)
        });
        let alpha = if clear { 0 } else { 255 };
        return Some(Color::rgba(part(0)?, part(1)?, part(2)?, alpha));
    }
    // `background: #eee url(...)` begins with the color.
    let first = value.split_ascii_whitespace().next()?;
    if let Some(hex) = first.strip_prefix('#') {
        if !hex.is_ascii() {
            return None;
        }
        return match hex.len() {
            3 | 4 => {
                let double: String = hex.chars().take(3).flat_map(|c| [c, c]).collect();
                Color::from_hex(&double)
            }
            6 => Color::from_hex(hex),
            8 => Color::from_hex(&hex[..6]),
            _ => None,
        };
    }
    let (_, rgb) = COLORS.iter().find(|(name, _)| *name == first)?;
    let [_, r, g, b] = rgb.to_be_bytes();
    Some(Color::rgb(r, g, b))
}

/// The rules of a page that are about one kind of element or one class.
#[derive(Default)]
pub(super) struct Rules(HashMap<String, Css>);

impl Rules {
    pub fn read(&mut self, text: &str) {
        let mut text = text;
        let mut clean = String::with_capacity(text.len());
        while let Some(at) = text.find("/*") {
            clean.push_str(&text[..at]);
            text = text[at..]
                .find("*/")
                .map_or("", |end| &text[at + end + 2..]);
        }
        clean.push_str(text);
        let mut rest = clean.as_str();
        while let Some(open) = rest.find('{') {
            let names = rest[..open].trim();
            let names = names.trim_start_matches("<!--").trim();
            let mut depth = 0;
            let close = rest[open..].bytes().position(|b| {
                depth += i32::from(b == b'{') - i32::from(b == b'}');
                depth == 0
            });
            let end = close.map_or(rest.len(), |c| open + c);
            let body = &rest[open + 1..end];
            rest = rest.get(end + 1..).unwrap_or("");
            // `@media print { ... }` and other rules with rules in them are not for us.
            if names.starts_with('@') {
                continue;
            }
            let css = Css::parse(body);
            for name in names.split(',') {
                let name = name.trim();
                let simple = !name.is_empty()
                    && !name.contains([' ', '>', ':', '#', '[', '+', '~', '*', '\n']);
                if simple {
                    let (tag, class) = name.split_once('.').unwrap_or((name, ""));
                    let key = key(&tag.to_ascii_lowercase(), class);
                    self.0.entry(key).or_default().extend(&css);
                }
            }
        }
    }

    pub fn get(&self, tag: &str, class: &str) -> Option<&Css> {
        self.0.get(&key(tag, class))
    }

    /// Everything that applies to an element, the most special last.
    pub fn of(&self, tag: &str, classes: &str) -> Css {
        let mut all = Css::default();
        let classes = classes.split_ascii_whitespace();
        let mut found = vec![self.get(tag, "")];
        found.extend(classes.clone().map(|c| self.get("", c)));
        found.extend(classes.map(|c| self.get(tag, c)));
        for css in found.into_iter().flatten() {
            all.extend(css);
        }
        all
    }
}

fn key(tag: &str, class: &str) -> String {
    if class.is_empty() {
        tag.to_string()
    } else {
        format!("{tag}.{class}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_read() {
        assert_eq!(color("#F80"), Some(Color::rgb(255, 136, 0)));
        assert_eq!(color("rgb(1, 2, 3)"), Some(Color::rgb(1, 2, 3)));
        assert_eq!(color("rgba(0,0,0,0)").unwrap().a, 0);
        assert_eq!(color("#ääää"), None);
        assert_eq!(color("RED"), Some(Color::rgb(255, 0, 0)));
        assert_eq!(length("1in", 11.0), Some(Twip(1440)));
        assert_eq!(length("16px", 11.0), Some(Twip(240)));
        assert_eq!(length("2em", 10.0), Some(Twip(400)));
        assert_eq!(length("auto", 10.0), None);
        assert_eq!(font_name("\"Open Sans\", Arial"), Some("Open Sans".into()));
    }

    #[test]
    fn rules_apply_by_name_and_class() {
        let mut rules = Rules::default();
        rules.read(
            "<!-- /* Fonts */ @font-face {font-family:X;} p.MsoNormal, li.MsoNormal \
             {margin:0cm; font-size:11.0pt;} .big{font-size:20pt} p{color:red} \
             @media print { p { color: blue } } a:hover {color:green} -->",
        );
        let css = rules.of("p", "big MsoNormal");
        assert_eq!(css.get("font-size"), Some("11.0pt"));
        assert_eq!(css.get("color"), Some("red"));
        assert_eq!(rules.of("a", "").get("color"), None);
        let css = Css::parse("background:url('data:image/png;base64,xx;y');color:blue");
        assert_eq!(css.get("color"), Some("blue"));
    }

    #[test]
    fn borders_are_seen() {
        assert!(Css::parse("border:solid windowtext 1.0pt").has_border());
        assert!(!Css::parse("border:none").has_border());
        assert!(!Css::parse("border: 0px solid black").has_border());
        assert!(!Css::parse("border-collapse:collapse;border-spacing:2px").has_border());
    }
}
