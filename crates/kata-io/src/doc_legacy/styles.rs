//! Fonts, styles and lists of a `.doc` file.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use super::bytes::{i16_at, i32_at, u8_at, u16_at, u32_at, wide};
use super::file::{File, Table};
use super::format::{Characters, Paragraphs, changes, escape};

pub(super) fn fonts(file: &File<'_>) -> Vec<String> {
    let list = file.list(Table::Fonts);
    let count = usize::from(u16_at(list, 0).unwrap_or(0));
    let mut at = 4;
    let mut out = Vec::new();
    for _ in 0..count {
        let Some(size) = u8_at(list, at) else {
            break;
        };
        let entry = list.get(at + 1..at + 1 + usize::from(size)).unwrap_or(&[]);
        let name = wide(entry, 39, entry.len().saturating_sub(39) / 2).unwrap_or_default();
        out.push(name.split('\0').next().unwrap_or_default().to_string());
        at += 1 + usize::from(size);
    }
    out
}

/// A style, and the formats that text gets with it.
#[derive(Clone, Default)]
pub(super) struct Style {
    kind: u16,
    based_on: Option<u16>,
    next: u16,
    name: String,
    hidden: bool,
    paragraph: Paragraphs,
    characters: Characters,
}

pub(super) struct Styles {
    all: Vec<Option<Style>>,
    pub ids: Vec<Option<String>>,
    /// Fonts of text that says nothing about it.
    default_fonts: [Option<String>; 3],
}

const NO_STYLE: u16 = 0x0FFF;

/// Names of the styles of Word by their number. In the file they are in the language of the user.
const BUILT_IN: [(u16, &str); 71] = [
    (0, "Normal"),
    (28, "Normal Indent"),
    (29, "footnote text"),
    (30, "annotation text"),
    (31, "header"),
    (32, "footer"),
    (33, "index heading"),
    (34, "caption"),
    (35, "table of figures"),
    (36, "envelope address"),
    (37, "envelope return"),
    (38, "footnote reference"),
    (39, "annotation reference"),
    (40, "line number"),
    (41, "page number"),
    (42, "endnote reference"),
    (43, "endnote text"),
    (44, "table of authorities"),
    (45, "macro"),
    (46, "toa heading"),
    (47, "List"),
    (48, "List Bullet"),
    (49, "List Number"),
    (62, "Title"),
    (63, "Closing"),
    (64, "Signature"),
    (65, "Default Paragraph Font"),
    (66, "Body Text"),
    (67, "Body Text Indent"),
    (68, "List Continue"),
    (73, "Message Header"),
    (74, "Subtitle"),
    (75, "Salutation"),
    (76, "Date"),
    (77, "Body Text First Indent"),
    (78, "Body Text First Indent 2"),
    (79, "Note Heading"),
    (80, "Body Text 2"),
    (81, "Body Text 3"),
    (82, "Body Text Indent 2"),
    (83, "Body Text Indent 3"),
    (84, "Block Text"),
    (85, "Hyperlink"),
    (86, "FollowedHyperlink"),
    (87, "Strong"),
    (88, "Emphasis"),
    (89, "Document Map"),
    (90, "Plain Text"),
    (91, "E-mail Signature"),
    (92, "HTML Top of Form"),
    (93, "HTML Bottom of Form"),
    (94, "Normal (Web)"),
    (95, "HTML Acronym"),
    (96, "HTML Address"),
    (97, "HTML Cite"),
    (98, "HTML Code"),
    (99, "HTML Definition"),
    (100, "HTML Keyboard"),
    (101, "HTML Preformatted"),
    (102, "HTML Sample"),
    (103, "HTML Typewriter"),
    (104, "HTML Variable"),
    (105, "Normal Table"),
    (106, "annotation subject"),
    (107, "No List"),
    (153, "Balloon Text"),
    (154, "Table Grid"),
    (156, "Placeholder Text"),
    (157, "No Spacing"),
    (179, "List Paragraph"),
    (180, "Quote"),
];

/// The English name of a style that Word knows. All files of the newer kind have that one.
fn built_in_name(number: u16) -> Option<std::borrow::Cow<'static, str>> {
    let numbered = |name: &str, n: u16| Some(format!("{name} {n}").into());
    match number {
        1..=9 => numbered("heading", number),
        10..=18 => numbered("index", number - 9),
        19..=27 => numbered("toc", number - 18),
        50..=53 => numbered("List", number - 48),
        54..=57 => numbered("List Bullet", number - 52),
        58..=61 => numbered("List Number", number - 56),
        69..=72 => numbered("List Continue", number - 67),
        _ => {
            let found = BUILT_IN.iter().find(|(n, _)| *n == number)?;
            Some(found.1.into())
        }
    }
}

fn read_style(b: &[u8], base: usize, fonts: &[String], known: &[Option<Style>]) -> Option<Style> {
    let kind = u16_at(b, 2)? & 0xF;
    let based_on = Some(u16_at(b, 2)? >> 4).filter(|n| *n != NO_STYLE);
    let parts = u16_at(b, 4)? & 0xF;
    let next = u16_at(b, 4)? >> 4;
    let hidden = u16_at(b, 8).is_some_and(|flags| flags & 2 != 0);
    let len = usize::from(u16_at(b, base)?);
    let name = wide(b, base + 2, len)?;
    let mut at = base + 2 + len * 2 + 2;
    let parent = based_on.and_then(|n| known.get(usize::from(n))?.as_ref());
    let on = parent.map(|p| p.characters.on.clone()).unwrap_or_default();
    let mut style = Style {
        kind,
        based_on,
        next,
        // Other names of the style come after a comma.
        name: match built_in_name(u16_at(b, 0)? & 0x0FFF) {
            Some(name) => name.into_owned(),
            None => name.split(',').next().unwrap_or_default().to_string(),
        },
        hidden,
        paragraph: Paragraphs::default(),
        characters: Characters::with(&on),
    };
    let mut lists = Vec::new();
    for _ in 0..parts {
        at += at % 2;
        let size = usize::from(u16_at(b, at).unwrap_or(0));
        lists.push(b.get(at + 2..at + 2 + size).unwrap_or(&[]));
        at += 2 + size;
    }
    let (paragraph, characters): (&[u8], &[u8]) = match (kind, lists.as_slice()) {
        (1, [p, c, ..]) => (p.get(2..).unwrap_or(&[]), c),
        (1, [p]) => (p.get(2..).unwrap_or(&[]), &[]),
        (2, [c, ..]) => (&[], c),
        _ => (&[], &[]),
    };
    for change in changes(paragraph) {
        style.paragraph.apply(&change);
    }
    for change in changes(characters) {
        style.characters.apply(&change, fonts, &on);
    }
    Some(style)
}

impl Styles {
    pub fn read(file: &File<'_>, fonts: &[String]) -> Self {
        let b = file.list(Table::Styles);
        let head = usize::from(u16_at(b, 0).unwrap_or(0));
        let count = usize::from(u16_at(b, 2).unwrap_or(0)).min(4096);
        let base = usize::from(u16_at(b, 4).unwrap_or(10));
        let default_font = |at: usize| {
            let n = usize::from(u16_at(b, at)?);
            fonts.get(n).filter(|f| !f.is_empty()).cloned()
        };
        let default_fonts = [default_font(14), default_font(16), default_font(18)];
        let mut entries = Vec::new();
        let mut at = head + 2;
        for _ in 0..count {
            let size = usize::from(u16_at(b, at).unwrap_or(0));
            entries.push(b.get(at + 2..at + 2 + size).unwrap_or(&[]));
            at += 2 + size;
        }
        // A style can be based on one that comes later.
        let mut all: Vec<Option<Style>> = vec![None; entries.len()];
        let mut done = BTreeSet::new();
        for _ in 0..12 {
            let before = done.len();
            for (n, entry) in entries.iter().enumerate() {
                let parent = u16_at(entry, 2).map_or(NO_STYLE, |w| w >> 4);
                let ready = parent == NO_STYLE || done.contains(&usize::from(parent));
                if !done.contains(&n) && ready {
                    all[n] = read_style(entry, base, fonts, &all);
                    done.insert(n);
                }
            }
            if done.len() == before {
                break;
            }
        }
        let mut used = BTreeSet::new();
        let ids = all
            .iter()
            .map(|style| {
                let style = style.as_ref()?;
                let mut id = String::new();
                for word in style.name.split(|c: char| !c.is_alphanumeric()) {
                    let mut letters = word.chars();
                    id.extend(letters.next().map(|c| c.to_uppercase().to_string()));
                    id.extend(letters);
                }
                while id.is_empty() || !used.insert(id.clone()) {
                    id.push('1');
                }
                Some(id)
            })
            .collect();
        Self {
            all,
            ids,
            default_fonts,
        }
    }

    fn get(&self, n: u16) -> Option<&Style> {
        self.all.get(usize::from(n))?.as_ref()
    }

    /// Switches of a style that are on, such as bold.
    pub fn on(&self, n: u16) -> BTreeSet<&'static str> {
        self.get(n)
            .map(|s| s.characters.on.clone())
            .unwrap_or_default()
    }

    pub fn xml(&self) -> String {
        let mut out = String::from("<w:docDefaults><w:rPrDefault><w:rPr><w:sz w:val=\"20\"/>");
        let [ascii, asian, other] = &self.default_fonts;
        out.push_str("<w:rFonts");
        for (key, font) in [("ascii", ascii), ("eastAsia", asian), ("hAnsi", other)] {
            let font = font.as_deref().unwrap_or("Times New Roman");
            let _ = write!(out, " w:{key}=\"{}\"", escape(font));
        }
        out.push_str(
            "/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:widowControl w:val=\"1\"/>\
             <w:spacing w:before=\"0\" w:after=\"0\" w:line=\"240\" w:lineRule=\"auto\"/></w:pPr>\
             </w:pPrDefault></w:docDefaults>",
        );
        for (n, style) in self.all.iter().enumerate() {
            let (Some(style), Some(Some(id))) = (style, self.ids.get(n)) else {
                continue;
            };
            let kind = match style.kind {
                1 => "paragraph",
                2 => "character",
                _ => continue,
            };
            let default = if n == 0 || n == 10 {
                " w:default=\"1\""
            } else {
                ""
            };
            let _ = write!(
                out,
                "<w:style w:type=\"{kind}\"{default} w:styleId=\"{}\"><w:name w:val=\"{}\"/>",
                escape(id),
                escape(&style.name)
            );
            let id_of = |n: u16| self.ids.get(usize::from(n))?.as_deref();
            if let Some(parent) = style.based_on.and_then(id_of) {
                let _ = write!(out, "<w:basedOn w:val=\"{}\"/>", escape(parent));
            }
            if let Some(next) = id_of(style.next).filter(|_| style.kind == 1) {
                let _ = write!(out, "<w:next w:val=\"{}\"/>", escape(next));
            }
            out.push_str(if style.hidden {
                "<w:semiHidden/>"
            } else {
                "<w:qFormat/>"
            });
            if style.kind == 1 {
                let _ = write!(out, "<w:pPr>{}</w:pPr>", style.paragraph.xml());
            }
            let _ = write!(
                out,
                "<w:rPr>{}</w:rPr></w:style>",
                style.characters.xml(&[])
            );
        }
        out
    }
}

// ------------------------------------------------------------------------------------------ lists

const NUMBERS: [(u8, &str); 14] = [
    (0, "decimal"),
    (1, "upperRoman"),
    (2, "lowerRoman"),
    (3, "upperLetter"),
    (4, "lowerLetter"),
    (5, "ordinal"),
    (6, "cardinalText"),
    (7, "ordinalText"),
    (22, "decimalZero"),
    (23, "bullet"),
    (45, "hebrew1"),
    (46, "arabicAlpha"),
    (57, "numberInDash"),
    (255, "none"),
];

pub(super) fn number_format(n: u8) -> &'static str {
    let found = NUMBERS.iter().find(|(code, _)| *code == n);
    found.map_or("decimal", |(_, name)| name)
}

/// One level of a list, and its size in the file.
fn level(b: &[u8], n: usize, fonts: &[String]) -> Option<(String, usize)> {
    let start = i32_at(b, 0)?;
    let format = u8_at(b, 4)?;
    let flags = u8_at(b, 5)?;
    let follow = u8_at(b, 15)?;
    let (characters, paragraph) = (usize::from(u8_at(b, 24)?), usize::from(u8_at(b, 25)?));
    let restart = u8_at(b, 26)?;
    let mut at = 28;
    let mut p = Paragraphs::default();
    for change in changes(b.get(at..at + paragraph)?) {
        p.apply(&change);
    }
    at += paragraph;
    let nothing = BTreeSet::new();
    let mut c = Characters::default();
    for change in changes(b.get(at..at + characters)?) {
        c.apply(&change, fonts, &nothing);
    }
    at += characters;
    let len = usize::from(u16_at(b, at)?);
    let mut text = String::new();
    for i in 0..len {
        match u16_at(b, at + 2 + i * 2)? {
            n @ 0..=8 => {
                let _ = write!(text, "%{}", n + 1);
            }
            c => text.push(char::from_u32(u32::from(c)).unwrap_or('\u{2022}')),
        }
    }
    let mut out = format!("<w:lvl w:ilvl=\"{n}\"><w:start w:val=\"{start}\"/>");
    let _ = write!(out, "<w:numFmt w:val=\"{}\"/>", number_format(format));
    if flags & 8 != 0 {
        let _ = write!(out, "<w:lvlRestart w:val=\"{restart}\"/>");
    }
    let suffix = ["tab", "space", "nothing"];
    let suffix = suffix.get(usize::from(follow)).unwrap_or(&"tab");
    let align = ["left", "center", "right"];
    let align = align.get(usize::from(flags & 3)).unwrap_or(&"left");
    let _ = write!(
        out,
        "<w:suff w:val=\"{suffix}\"/><w:lvlText w:val=\"{}\"/><w:lvlJc w:val=\"{align}\"/>\
         <w:pPr>{}</w:pPr><w:rPr>{}</w:rPr></w:lvl>",
        escape(&text),
        p.xml(),
        c.xml(&[])
    );
    Some((out, at + 2 + len * 2))
}

/// The contents of `numbering.xml`.
/// A list for paragraphs with a number from before Word had lists.
pub(super) fn old_list_xml(b: &[u8], n: u16, fonts: &[String]) -> String {
    let id = 0x0800 + u32::from(n);
    let byte = |at| u8_at(b, at).unwrap_or(0);
    let letters = wide(b, 20, 32).unwrap_or_default();
    let (before, after) = (usize::from(byte(1)), usize::from(byte(2)));
    let part =
        |from: usize, len: usize| -> String { letters.chars().skip(from).take(len).collect() };
    let kind = byte(0);
    let font = fonts.get(usize::from(u16_at(b, 6).unwrap_or(0)));
    let is_bullet = matches!(kind, 23 | 0xFF) || kind == 5 && before + after > 0;
    let (format, text) = if matches!(kind, 23 | 0xFF) {
        ("bullet", part(0, before.max(1)))
    } else {
        let end = part(before, after.saturating_sub(before));
        (number_format(kind), format!("{}%1{end}", part(0, before)))
    };
    let room = i16_at(b, 12).unwrap_or(0).max(0);
    let look = match font.filter(|_| is_bullet) {
        Some(font) => format!(
            "<w:rPr><w:rFonts w:ascii=\"{0}\" w:hAnsi=\"{0}\"/></w:rPr>",
            escape(font)
        ),
        None => String::new(),
    };
    let start = u16_at(b, 10).unwrap_or(1);
    format!(
        "<w:abstractNum w:abstractNumId=\"{id}\"><w:lvl w:ilvl=\"0\"><w:start w:val=\"{start}\"/>\
         <w:numFmt w:val=\"{format}\"/><w:lvlText w:val=\"{}\"/><w:lvlJc w:val=\"left\"/>\
         <w:pPr><w:ind w:left=\"{room}\" w:hanging=\"{room}\"/></w:pPr>{look}</w:lvl>\
         </w:abstractNum><w:num w:numId=\"{id}\"><w:abstractNumId w:val=\"{id}\"/></w:num>",
        escape(&text)
    )
}

pub(super) fn lists(file: &File<'_>, fonts: &[String]) -> String {
    let mut out = String::new();
    let b = file.after(Table::Lists);
    let count = usize::from(u16_at(b, 0).unwrap_or(0));
    if file.list(Table::Lists).is_empty() || file.list(Table::ListUses).is_empty() {
        return out;
    }
    let mut at = 2 + count * 28;
    let mut known = BTreeMap::new();
    for n in 0..count {
        let Some(id) = i32_at(b, 2 + n * 28) else {
            break;
        };
        let simple = u8_at(b, 2 + n * 28 + 26).is_some_and(|f| f & 1 != 0);
        let mut levels = String::new();
        for i in 0..if simple { 1 } else { 9 } {
            let Some((xml, size)) = b.get(at..).and_then(|b| level(b, i, fonts)) else {
                break;
            };
            levels.push_str(&xml);
            at += size;
        }
        let _ = write!(
            out,
            "<w:abstractNum w:abstractNumId=\"{n}\">{levels}</w:abstractNum>"
        );
        known.insert(id, n);
    }
    let b = file.list(Table::ListUses);
    let count = u32_at(b, 0).unwrap_or(0) as usize;
    let mut at = 4 + count * 16;
    for n in 0..count.min(0x07FE) {
        let Some(id) = i32_at(b, 4 + n * 16) else {
            break;
        };
        let changed = u8_at(b, 4 + n * 16 + 12).unwrap_or(0);
        at += 4;
        let mut overrides = String::new();
        for _ in 0..changed {
            let (start, flags) = (i32_at(b, at).unwrap_or(1), u8_at(b, at + 4).unwrap_or(0));
            at += 8;
            let i = usize::from(flags & 0xF);
            let _ = write!(overrides, "<w:lvlOverride w:ilvl=\"{i}\">");
            if flags & 0x10 != 0 {
                let _ = write!(overrides, "<w:startOverride w:val=\"{start}\"/>");
            }
            if flags & 0x20 != 0
                && let Some((xml, size)) = b.get(at..).and_then(|b| level(b, i, fonts))
            {
                overrides.push_str(&xml);
                at += size;
            }
            overrides.push_str("</w:lvlOverride>");
        }
        if let Some(list) = known.get(&id) {
            let _ = write!(
                out,
                "<w:num w:numId=\"{}\"><w:abstractNumId w:val=\"{list}\"/>{overrides}</w:num>",
                n + 1
            );
        }
    }
    out
}
