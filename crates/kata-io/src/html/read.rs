//! Builds a document from HTML.

use std::collections::{BTreeMap, HashMap};

use base64::Engine as _;
use base64::engine::general_purpose::GeneralPurpose;
use base64::engine::{DecodePaddingMode, GeneralPurposeConfig};
use kata_model::{
    Alignment, Block, BorderSpec, CellBorders, CellVerticalAlign, ColorValue, DocPos, Document,
    FontRef, HyperlinkSpan, ImageCrop, InlineKind, ListRef, MathAlign, MathExpr, NoteStory, NumFmt,
    NumInstance, ObjectTransform, Paragraph, ParagraphProps, Run, RunProps, Selection, StyleDef,
    StyleKind, Table, TableAutoFit, TableCell, TableRow, ToggleProp, UnderlineStyle, VMerge,
    VerticalAlign,
};
use kata_primitives::{Color, Emu, HalfPt, NodeId, Twip};

use super::css::{self, Css, Rules};
use super::tokens::{Tag, Token, Tokens, decode};

/// Elements deeper than this are read as if they were not there.
const DEEPEST: usize = 200;
const MOST_COLUMNS: usize = 63;
pub(crate) const MONO: &str = "Courier New";

/// Finds the bytes of a picture that lies next to the page.
pub(crate) type Loader<'a> = &'a dyn Fn(&str) -> Option<Vec<u8>>;

pub(super) fn read(html: &str, load: Loader<'_>, all_grids: bool) -> Document {
    let mut reader = Reader {
        doc: Document::new_empty(),
        load,
        all_grids,
        rules: Rules::default(),
        levels: Vec::new(),
        frames: vec![Frame::Text(Vec::new())],
        open: None,
        space: None,
        notes: HashMap::new(),
        texts: BTreeMap::new(),
        lists: HashMap::new(),
        marker: None,
        formula: String::new(),
        links: 0,
        pictures: HashMap::new(),
        skipped: 0,
    };
    for token in Tokens::new(html) {
        match token {
            Token::Text(text) => reader.text(text),
            Token::Open(tag) => reader.start(&tag),
            Token::Close(name) => reader.close(&name),
            Token::Comment(text) => reader.comment(text),
            Token::Rules(text) => {
                reader.rules.read(text);
                reader.restyle();
            }
        }
    }
    reader.finish()
}

type Link = Option<(u32, String)>;

/// A paragraph that is being read.
#[derive(Default)]
struct Text {
    props: ParagraphProps,
    runs: Vec<Run>,
    links: Vec<HyperlinkSpan>,
    len: usize,
}

#[allow(clippy::large_enum_variant)] // Nearly all of them are text.
enum Node {
    Text(Text),
    Grid(Grid),
}

#[derive(Default)]
struct Grid {
    rows: Vec<GridRow>,
    columns: Vec<Twip>,
    lines: bool,
    align: kata_model::TableAlign,
}

#[derive(Default)]
struct GridRow {
    cells: Vec<GridCell>,
    header: bool,
}

struct GridCell {
    nodes: Vec<Node>,
    columns: usize,
    rows: usize,
    width: Option<Twip>,
    shading: Option<ColorValue>,
    align: CellVerticalAlign,
}

/// What the blocks that are read go into.
enum Frame {
    Text(Vec<Node>),
    Cell(GridCell),
    Table(Grid),
}

/// What an open element says about the text in it.
#[derive(Clone, Default)]
struct Level {
    tag: String,
    run: RunProps,
    para: ParagraphProps,
    /// Font size in points.
    size: f32,
    pre: bool,
    hidden: bool,
    link: Link,
    /// The list, and how deep it is.
    list: Option<(u32, u8)>,
    /// An item whose first paragraph gets the sign or number.
    fresh_item: bool,
    /// A list paragraph of Word, with the name of its list and its level.
    word_list: Option<(String, u8)>,
    formula: Option<bool>,
    note: Option<u32>,
    frame: bool,
    header: bool,
    align: Option<Alignment>,
}

struct Reader<'a> {
    doc: Document,
    load: Loader<'a>,
    all_grids: bool,
    rules: Rules,
    levels: Vec<Level>,
    frames: Vec<Frame>,
    open: Option<Text>,
    /// A space that is written only if text follows.
    space: Option<(RunProps, Link)>,
    notes: HashMap<String, u32>,
    texts: BTreeMap<u32, Vec<Node>>,
    lists: HashMap<String, u32>,
    /// The number that Word writes in front of the text of a list paragraph.
    marker: Option<String>,
    formula: String,
    links: u32,
    pictures: HashMap<String, Option<String>>,
    skipped: usize,
}

fn is_block(tag: &str) -> bool {
    matches!(
        tag,
        "p" | "div"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "ul"
            | "ol"
            | "li"
            | "dl"
            | "dt"
            | "dd"
            | "pre"
            | "blockquote"
            | "table"
            | "caption"
            | "section"
            | "article"
            | "header"
            | "footer"
            | "main"
            | "nav"
            | "aside"
            | "figure"
            | "figcaption"
            | "address"
            | "center"
            | "form"
            | "fieldset"
            | "legend"
            | "details"
            | "summary"
            | "body"
            | "html"
    )
}

fn heading(tag: &str) -> Option<u8> {
    let level = tag.strip_prefix('h')?.parse().ok()?;
    (1..=6).contains(&level).then_some(level)
}

impl Reader<'_> {
    fn top(&self) -> Level {
        self.levels.last().cloned().unwrap_or(Level {
            size: 12.0,
            ..Level::default()
        })
    }

    // ---------------------------------------------------------------------------------- styles

    /// Rules about headings and plain text change the styles and not each paragraph.
    fn restyle(&mut self) {
        for level in 1..=6 {
            if let Some(css) = self.rules.get(&format!("h{level}"), "").cloned() {
                let id = heading_style(&mut self.doc, level);
                change_style(&mut self.doc, &id, &css);
            }
        }
        for (tag, class) in [("body", ""), ("p", ""), ("p", "MsoNormal")] {
            if let Some(css) = self.rules.get(tag, class).cloned() {
                change_style(&mut self.doc, "Normal", &css);
            }
        }
    }

    /// The style that a class of Kata's own pages stands for.
    fn own_style(&mut self, tag: &Tag) -> Option<String> {
        let mut classes = tag.get("class")?.split_ascii_whitespace();
        let class = classes.find(|c| c.starts_with(super::OWN_CLASS))?;
        let id = &class[super::OWN_CLASS.len()..];
        if !self.doc.styles.styles.contains_key(id) {
            let name = tag.get("data-style").unwrap_or(id);
            let style = StyleDef {
                id: id.to_string(),
                name: name.to_string(),
                kind: StyleKind::Paragraph,
                based_on: Some("Normal".into()),
                ..StyleDef::default()
            };
            self.doc.styles.styles.insert(id.to_string(), style);
            if let Some(css) = self.rules.get(&tag.name, class).cloned() {
                change_style(&mut self.doc, id, &css);
            }
        }
        Some(id.to_string())
    }

    // -------------------------------------------------------------------------------- elements

    fn start(&mut self, tag: &Tag) {
        self.close_implied(&tag.name);
        let name = tag.name.as_str();
        if self.void(tag) {
            return;
        }
        if self.levels.len() >= DEEPEST {
            self.skipped += 1;
            return;
        }
        let mut level = self.top();
        level.tag = name.to_string();
        (level.frame, level.note, level.header) = (false, None, level.header);
        level.word_list = level.word_list.take().filter(|_| !is_block(name));
        level.fresh_item = false;
        let block = is_block(name);
        if block {
            self.end_text();
            // What a block has around it is not repeated around each of its parts.
            let para = &mut level.para;
            (para.space_before, para.space_after) = (None, None);
            (para.page_break_before, para.keep_next) = (None, None);
        }
        let classes = tag.get("class").unwrap_or("").to_string();
        let mut css = self.rules.of(name, &classes);
        if heading(name).is_some() || name == "body" || name == "p" {
            // These are in the styles already.
            css = self.rules.of("", &classes);
            for class in classes.split_ascii_whitespace() {
                if class != "MsoNormal" && !class.starts_with(super::OWN_CLASS) {
                    css.extend(&self.rules.get(name, class).cloned().unwrap_or_default());
                }
            }
        }
        css.extend(&Css::parse(tag.get("style").unwrap_or("")));
        if name == "body" {
            change_style(&mut self.doc, "Normal", &css);
            css = Css::default();
        }
        self.element(tag, &mut level);
        let in_link = level.link.is_some();
        css.apply_to_text(&mut level.run, &mut level.size, in_link);
        if css.hides() {
            level.hidden = true;
        }
        if let Some(keep) = css.keeps_spaces() {
            level.pre = keep;
        }
        if block {
            css.apply_to_paragraph(&mut level.para, level.size);
            if !matches!(name, "table" | "body" | "html") {
                level.para.borders = css.borders();
            }
            if let Some(back) = css.background().filter(|_| name != "table") {
                // A block is colored as a whole and not letter by letter.
                level.run.shading = None;
                level.para.shading = (back != Color::WHITE).then_some(ColorValue::Rgb(back));
            }
            let align = tag.get("align").map(str::to_ascii_lowercase);
            if let Some(align) = align.and_then(|a| css::alignment(&a))
                && name != "table"
            {
                level.para.alignment = Some(align);
            }
            if tag
                .get("dir")
                .is_some_and(|d| d.eq_ignore_ascii_case("rtl"))
            {
                level.para.bidi = Some(true);
            }
        }
        if let Some(list) = css.get("mso-list").filter(|l| *l != "none") {
            let mut words = list.split_ascii_whitespace();
            let id = words.next().unwrap_or("").to_string();
            let depth = words
                .next()
                .and_then(|w| w.strip_prefix("level")?.parse().ok());
            level.word_list = (block).then(|| (id, depth.unwrap_or(1_u8).clamp(1, 9) - 1));
            level.para.indent_left = None;
            level.para.first_line_indent = None;
        }
        match name {
            "table" => self.start_table(tag, &css, &mut level),
            "td" | "th" => self.start_cell(tag, &css, &mut level),
            _ => {}
        }
        self.levels.push(level);
        if tag.closed && !block {
            self.close(name);
        }
    }

    /// Elements that hold nothing.
    fn void(&mut self, tag: &Tag) -> bool {
        match tag.name.as_str() {
            "br" => {
                if tag.has_class("Apple-interchange-newline") || self.top().hidden {
                    return true;
                }
                let css = Css::parse(tag.get("style").unwrap_or(""));
                let new_page = css.is("page-break-before", "always");
                let run = self.top().run;
                self.space = None;
                self.push(if new_page {
                    Run {
                        content: InlineKind::PageBreak,
                        ..Run::soft_break(run)
                    }
                } else {
                    Run::soft_break(run)
                });
            }
            "hr" => {
                self.end_text();
                let line = CellBorders {
                    bottom: Some(BorderSpec::default()),
                    ..CellBorders::default()
                };
                self.open = Some(Text {
                    props: ParagraphProps {
                        borders: Some(line),
                        ..ParagraphProps::default()
                    },
                    ..Text::default()
                });
                self.end_text();
            }
            "img" => self.picture(tag),
            "input" => {
                if tag.get("type") == Some("checkbox") {
                    let sign = if tag.get("checked").is_some() {
                        "☑ "
                    } else {
                        "☐ "
                    };
                    let run = self.top().run;
                    self.push(Run::text(sign, run));
                }
            }
            "col" => {
                let width = self.width(tag, &Css::parse(tag.get("style").unwrap_or("")));
                let count = number(tag, "span").clamp(1, MOST_COLUMNS);
                if let Some(Frame::Table(grid)) = self.frames.last_mut()
                    && let Some(width) = width
                    && grid.columns.len() + count <= MOST_COLUMNS
                {
                    grid.columns.extend(std::iter::repeat_n(width, count));
                }
            }
            "meta" | "link" | "base" | "wbr" | "area" | "source" | "track" | "param" | "embed"
            | "o:p" => {}
            _ => return false,
        }
        true
    }

    fn element(&mut self, tag: &Tag, level: &mut Level) {
        let run = &mut level.run;
        match tag.name.as_str() {
            "b" | "strong" => run.bold = ToggleProp::ToggleOn,
            "i" | "em" | "cite" | "dfn" | "var" | "address" => run.italic = ToggleProp::ToggleOn,
            "u" | "ins" => run.underline = Some(UnderlineStyle::Single),
            "s" | "strike" | "del" => run.strike = ToggleProp::ToggleOn,
            "sup" => {
                run.vertical_align = Some(VerticalAlign::Superscript);
                if tag.has_class("footnote-definition-label") {
                    level.hidden = true;
                }
                if tag.has_class("footnote-reference") {
                    level.note = Some(0);
                }
            }
            "sub" => run.vertical_align = Some(VerticalAlign::Subscript),
            "mark" => run.highlight = Some(Color::rgb(255, 255, 0)),
            "small" | "big" => {
                level.size *= if tag.name == "small" { 1.0 / 1.2 } else { 1.2 };
                run.size = Some(css::half_points(level.size));
            }
            "code" | "kbd" | "samp" | "tt" => run.font = Some(FontRef::Direct(MONO.into())),
            "font" => {
                if let Some(c) = tag.get("color").and_then(css::color) {
                    run.color = Some(ColorValue::Rgb(c));
                }
                if let Some(face) = tag.get("face") {
                    let css = Css::parse(&format!("font-family:{face}"));
                    css.apply_to_text(run, &mut level.size, false);
                }
                let sizes = [7.5, 10.0, 12.0, 13.5, 18.0, 24.0, 36.0];
                let size = tag.get("size").and_then(|s| s.parse::<usize>().ok());
                if let Some(size) = size.and_then(|n| sizes.get(n.checked_sub(1)?)) {
                    level.size = *size;
                    run.size = Some(css::half_points(*size));
                }
            }
            "a" => self.start_link(tag, level),
            "span" if tag.has_class("math") => {
                level.formula = Some(tag.has_class("math-display"));
                self.formula.clear();
            }
            "center" => level.para.alignment = Some(Alignment::Center),
            "pre" => {
                level.pre = true;
                level.para = ParagraphProps {
                    style_id: Some(pre_style(&mut self.doc)),
                    ..std::mem::take(&mut level.para)
                };
            }
            "blockquote" => {
                level.para.style_id = Some(quote_style(&mut self.doc));
            }
            "dd" => level.para.indent_left = Some(Twip(720)),
            "ul" | "ol" => {
                let depth = level.list.map_or(0, |(_, d)| (d + 1).min(8));
                let list = self.new_list(tag, depth);
                level.list = Some((list, depth));
                level.para.indent_left = None;
                level.para.first_line_indent = None;
            }
            "li" => {
                level.fresh_item = true;
                if level.list.is_none() {
                    level.list = Some((1, 0));
                }
                if tag.get("value").is_some() {
                    let depth = level.list.map_or(0, |(_, d)| d);
                    let list = self.new_list_from(depth, number(tag, "value") as u32, None);
                    level.list = Some((list, depth));
                    // The items after it count on from there.
                    let mut above = self.levels.iter_mut().rev();
                    if let Some(l) = above.find(|l| matches!(l.tag.as_str(), "ol" | "ul")) {
                        l.list = Some((list, depth));
                    }
                }
                level.para.style_id = Some(list_style(&mut self.doc));
            }
            "div" if tag.has_class("footnote-definition") => {
                let id = self.note(tag.get("id").unwrap_or(""));
                level.note = Some(id);
                level.para = ParagraphProps::default();
                level.list = None;
                self.frames.push(Frame::Text(Vec::new()));
            }
            name => {
                if let Some(n) = heading(name) {
                    let id = heading_style(&mut self.doc, n);
                    level.para.style_id = Some(id);
                    level.run.bold = ToggleProp::Inherit;
                }
            }
        }
        if is_block(&tag.name)
            && let Some(id) = self.own_style(tag)
        {
            level.para.style_id = Some(id);
        }
    }

    fn start_link(&mut self, tag: &Tag, level: &mut Level) {
        let Some(target) = tag.get("href").map(str::trim) else {
            return;
        };
        let above = self.levels.last();
        if above.is_some_and(|l| l.tag == "sup")
            && let Some(name) = target.strip_prefix('#')
            && (name.starts_with("en-") || self.in_note_mark())
        {
            let id = self.note(name);
            let item = if name.starts_with("en-") {
                InlineKind::EndnoteRef(id)
            } else {
                InlineKind::FootnoteRef(id)
            };
            self.push(Run {
                content: item,
                ..Run::soft_break(RunProps::default())
            });
            level.hidden = true;
            return;
        }
        let scheme = target.split(':').next().unwrap_or("").to_ascii_lowercase();
        if target.is_empty() || matches!(scheme.as_str(), "javascript" | "vbscript" | "data") {
            return;
        }
        self.links += 1;
        level.link = Some((self.links, target.to_string()));
        level.run.char_style = Some("Hyperlink".into());
        level.run.color = None;
        level.run.underline = None;
    }

    fn in_note_mark(&self) -> bool {
        self.levels.last().is_some_and(|l| l.note == Some(0))
    }

    fn note(&mut self, name: &str) -> u32 {
        let next = self.notes.len() as u32 + 1;
        *self.notes.entry(name.to_string()).or_insert(next)
    }

    fn new_list(&mut self, tag: &Tag, depth: u8) -> u32 {
        if tag.name == "ul" {
            return 1;
        }
        let format = match tag.get("type") {
            Some("a") => Some(NumFmt::LowerLetter),
            Some("A") => Some(NumFmt::UpperLetter),
            Some("i") => Some(NumFmt::LowerRoman),
            Some("I") => Some(NumFmt::UpperRoman),
            Some("1") => Some(NumFmt::Decimal),
            _ => None,
        };
        let start = tag.get("start").and_then(|s| s.trim().parse().ok());
        self.new_list_from(depth, start.unwrap_or(1), format)
    }

    fn new_list_from(&mut self, depth: u8, start: u32, format: Option<NumFmt>) -> u32 {
        let lists = &mut self.doc.numbering;
        let mut kind = 2;
        if let Some(format) = format
            && let Some(mut new) = lists.abstract_nums.get(&2).cloned()
            && new.levels.get(&depth).is_some_and(|l| l.fmt != format)
        {
            let same = lists
                .abstract_nums
                .iter()
                .find(|(id, a)| **id > 3 && a.levels.get(&depth).is_some_and(|l| l.fmt == format));
            kind = if let Some((id, _)) = same {
                *id
            } else {
                new.id = lists.abstract_nums.keys().max().map_or(1, |m| m + 1);
                if let Some(level) = new.levels.get_mut(&depth) {
                    level.fmt = format;
                }
                let id = new.id;
                lists.abstract_nums.insert(id, new);
                id
            };
        }
        let id = lists.nums.keys().max().map_or(1, |m| m + 1);
        lists.nums.insert(
            id,
            NumInstance {
                id,
                abstract_num_id: kind,
                start_overrides: BTreeMap::from([(depth, start)]),
            },
        );
        id
    }

    // ---------------------------------------------------------------------------------- tables

    fn width(&self, tag: &Tag, css: &Css) -> Option<Twip> {
        let room = self.doc.sections[0].props.content_width();
        let value = css.get("width").or_else(|| tag.get("width"))?.trim();
        let width = if let Some(part) = value.strip_suffix('%') {
            let part: f32 = part.trim().parse().ok()?;
            Twip((room.0 as f32 * part.clamp(0.0, 100.0) / 100.0) as i32)
        } else if let Ok(pixels) = value.parse::<f32>() {
            Twip((pixels.clamp(0.0, 4000.0) * 15.0) as i32)
        } else {
            css::length(value, 12.0)?
        };
        (width.0 > 0).then_some(width)
    }

    fn start_table(&mut self, tag: &Tag, css: &Css, level: &mut Level) {
        level.frame = true;
        // Text in the table starts anew, except for how the letters look.
        level.para = ParagraphProps::default();
        level.list = None;
        level.run.shading = None;
        let line = tag.get("border").is_some_and(|b| b.trim() != "0");
        let align = match tag.get("align").map(str::to_ascii_lowercase).as_deref() {
            Some("center") => kata_model::TableAlign::Center,
            Some("right") => kata_model::TableAlign::Right,
            _ => kata_model::TableAlign::Left,
        };
        self.frames.push(Frame::Table(Grid {
            lines: self.all_grids || line || css.has_border(),
            align,
            ..Grid::default()
        }));
    }

    fn start_cell(&mut self, tag: &Tag, css: &Css, level: &mut Level) {
        let head = level.header || (tag.name == "th" && !matches!(level.tag.as_str(), "td"));
        let width = self.width(tag, css);
        if !matches!(self.frames.last(), Some(Frame::Table(_))) {
            // A cell without a table is only text.
            return;
        }
        level.frame = true;
        level.para = ParagraphProps {
            alignment: level.align,
            ..ParagraphProps::default()
        };
        css.apply_to_paragraph(&mut level.para, level.size);
        (level.para.indent_left, level.para.indent_right) = (None, None);
        (level.para.space_before, level.para.space_after) = (Some(Twip::ZERO), Some(Twip::ZERO));
        let align = tag.get("align").map(str::to_ascii_lowercase);
        if let Some(align) = align.and_then(|a| css::alignment(&a)) {
            level.para.alignment = Some(align);
        }
        if tag.name == "th" {
            if level.run.bold == ToggleProp::Inherit {
                level.run.bold = ToggleProp::ToggleOn;
            }
            level.para.alignment = level.para.alignment.or(Some(Alignment::Center));
        }
        if level.para.alignment == Some(Alignment::Left) {
            level.para.alignment = None;
        }
        level.run.shading = None;
        if let Some(Frame::Table(grid)) = self.frames.last_mut() {
            grid.lines |= css.has_border();
            if grid.rows.is_empty() {
                grid.rows.push(GridRow::default());
            }
            if head && let Some(row) = grid.rows.last_mut() {
                row.header |= level.header;
            }
        }
        let back = css.background().or_else(|| css::color(tag.get("bgcolor")?));
        let align = css.get("vertical-align").or_else(|| tag.get("valign"));
        self.frames.push(Frame::Cell(GridCell {
            nodes: Vec::new(),
            columns: number(tag, "colspan").clamp(1, MOST_COLUMNS),
            rows: number(tag, "rowspan").clamp(1, 10_000),
            width,
            shading: back.filter(|c| *c != Color::WHITE).map(ColorValue::Rgb),
            align: match align {
                Some("middle" | "center") => CellVerticalAlign::Center,
                Some("bottom") => CellVerticalAlign::Bottom,
                _ => CellVerticalAlign::Top,
            },
        }));
    }

    // --------------------------------------------------------------------------------- closing

    /// Elements that end where another one begins, even if the page does not say so.
    fn close_implied(&mut self, name: &str) {
        let (ends, within): (&[&str], &[&str]) = match name {
            "li" => (&["li"], &["ul", "ol", "table"]),
            "dt" | "dd" => (&["dt", "dd"], &["dl", "table"]),
            "td" | "th" => (&["td", "th"], &["table"]),
            "tr" => (&["tr"], &["table"]),
            "thead" | "tbody" | "tfoot" => (&["thead", "tbody", "tfoot", "caption"], &["table"]),
            _ if is_block(name) => (&["p"], &["td", "th", "table", "li", "div", "blockquote"]),
            _ => return,
        };
        let mut above = self.levels.iter().rev();
        let found =
            above.find(|l| ends.contains(&l.tag.as_str()) || within.contains(&l.tag.as_str()));
        if let Some(level) = found.filter(|l| ends.contains(&l.tag.as_str())) {
            let tag = level.tag.clone();
            self.close(&tag);
        }
        if name == "tr"
            && let Some(Frame::Table(grid)) = self.frames.last_mut()
        {
            let header = self.levels.last().is_some_and(|l| l.tag == "thead");
            grid.rows.push(GridRow {
                cells: Vec::new(),
                header,
            });
        }
    }

    fn close(&mut self, name: &str) {
        if self.skipped > 0 && self.levels.last().is_none_or(|l| l.tag != name) {
            self.skipped -= 1;
            return;
        }
        // An end tag in a cell does not close what is around the table.
        let barrier = |l: &Level| {
            (matches!(l.tag.as_str(), "td" | "th") && !matches!(name, "td" | "th" | "tr" | "table"))
                || (l.tag == "table" && name != "table")
        };
        let mut found = None;
        for (n, level) in self.levels.iter().enumerate().rev() {
            if level.tag == name {
                found = Some(n);
                break;
            }
            if barrier(level) {
                break;
            }
        }
        let Some(at) = found else {
            if name == "p" {
                // `</p>` alone is an empty paragraph.
                self.end_text();
            }
            return;
        };
        while self.levels.len() > at {
            self.leave();
        }
    }

    fn leave(&mut self) {
        let Some(level) = self.levels.last() else {
            return;
        };
        let block = is_block(&level.tag) || level.frame || level.note.is_some_and(|n| n > 0);
        if level.fresh_item && self.open.is_none() && level.tag == "li" {
            self.here();
        }
        if block {
            self.end_text();
        }
        let Some(level) = self.levels.pop() else {
            return;
        };
        if let Some(display) = level.formula
            && self.levels.last().is_none_or(|l| l.formula.is_none())
        {
            let formula = std::mem::take(&mut self.formula);
            let text = formula.trim();
            if !text.is_empty() {
                self.push(Run {
                    content: InlineKind::Math {
                        expr: MathExpr::parse_linear(text),
                        display,
                        align: MathAlign::default(),
                    },
                    ..Run::soft_break(RunProps::default())
                });
            }
        }
        if let Some(id) = level.note.filter(|n| *n > 0)
            && let Some(Frame::Text(nodes)) = self.frames.pop()
        {
            self.texts.insert(id, nodes);
        }
        if level.frame {
            match self.frames.pop() {
                Some(Frame::Cell(cell)) => {
                    if let Some(Frame::Table(grid)) = self.frames.last_mut()
                        && let Some(row) = grid.rows.last_mut()
                    {
                        row.cells.push(cell);
                    }
                }
                Some(Frame::Table(grid)) => self.node(Node::Grid(grid)),
                Some(frame) => self.frames.push(frame),
                None => {}
            }
        }
    }

    /// Puts a finished block into the innermost cell, or into the text.
    fn node(&mut self, node: Node) {
        for frame in self.frames.iter_mut().rev() {
            match frame {
                Frame::Text(nodes) => {
                    nodes.push(node);
                    return;
                }
                Frame::Cell(cell) => {
                    cell.nodes.push(node);
                    return;
                }
                Frame::Table(_) => {}
            }
        }
    }

    // ------------------------------------------------------------------------------------ text

    fn comment(&mut self, text: &str) {
        let text = text.trim().trim_start_matches('[').trim_end_matches(']');
        if text.starts_with("if !supportLists") {
            self.marker = Some(String::new());
        } else if text.starts_with("endif")
            && let Some(marker) = self.marker.take()
            && let Some((name, depth)) = self.levels.iter().rev().find_map(|l| l.word_list.clone())
        {
            let marker = marker.trim_matches(|c: char| c.is_whitespace() || c == '\u{a0}');
            let counted = marker.ends_with(['.', ')']) && marker.len() > 1
                || marker.bytes().all(|b| b.is_ascii_digit());
            let num_id = if !counted {
                1
            } else if let Some(id) = self.lists.get(&name) {
                *id
            } else {
                let digits: String = marker.chars().filter(char::is_ascii_digit).collect();
                let start = if depth == 0 {
                    digits.parse().ok()
                } else {
                    None
                };
                let id = self.new_list_from(0, start.unwrap_or(1), None);
                self.lists.insert(name, id);
                id
            };
            let style = list_style(&mut self.doc);
            let text = self.here();
            text.props.list_ref = Some(ListRef {
                num_id,
                ilvl: depth,
            });
            text.props.style_id = Some(style);
        }
    }

    fn text(&mut self, raw: &str) {
        let text = decode(raw);
        if let Some(marker) = &mut self.marker {
            marker.push_str(&text);
            return;
        }
        let Some(level) = self.levels.last() else {
            self.words(&text, &RunProps::default());
            return;
        };
        if level.hidden {
            return;
        }
        if level.formula.is_some() {
            self.formula.push_str(&text);
            return;
        }
        let run = level.run.clone();
        if !level.pre {
            self.words(&text, &run);
            return;
        }
        // Between the tags of a table or list nothing is meant to be seen.
        let inside = matches!(
            level.tag.as_str(),
            "table" | "tr" | "tbody" | "thead" | "ul" | "ol"
        );
        if inside && text.trim().is_empty() {
            return;
        }
        let mut text = text.replace("\r\n", "\n");
        if level.tag == "pre" && self.open.is_none() && text.starts_with('\n') {
            text.remove(0);
        }
        for (n, line) in text.split('\n').enumerate() {
            if n > 0 {
                self.push(Run::soft_break(run.clone()));
            }
            for (k, part) in line.split('\t').enumerate() {
                if k > 0 {
                    self.push(Run {
                        content: InlineKind::Tab,
                        ..Run::soft_break(run.clone())
                    });
                }
                if !part.is_empty() {
                    self.push(Run::text(part, run.clone()));
                }
            }
        }
    }

    /// Text in which several spaces and line ends count as one space.
    fn words(&mut self, text: &str, run: &RunProps) {
        let blank = |c: char| matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{c}');
        let mut out = String::with_capacity(text.len());
        for (n, word) in text.split(blank).enumerate() {
            if n > 0 {
                if out.is_empty() {
                    let link = self.link_here();
                    self.space.get_or_insert_with(|| (run.clone(), link));
                } else if !out.ends_with(' ') {
                    out.push(' ');
                }
            }
            if word.is_empty() {
                continue;
            }
            if out.is_empty()
                && let Some((space, link)) = self.space.take()
                && !self.at_line_start()
            {
                if space == *run && link == self.link_here() {
                    out.push(' ');
                } else {
                    self.add(Run::text(" ", space), link);
                }
            }
            out.push_str(word);
        }
        if out.ends_with(' ') {
            out.pop();
            self.space = Some((run.clone(), self.link_here()));
        }
        if !out.is_empty() {
            let space = self.space.take();
            self.push(Run::text(out, run.clone()));
            self.space = space;
        }
    }

    fn at_line_start(&self) -> bool {
        let last = self.open.as_ref().and_then(|t| t.runs.last());
        match last.map(|r| &r.content) {
            None | Some(InlineKind::SoftBreak | InlineKind::PageBreak) => true,
            Some(InlineKind::Text(text)) => text.ends_with(' '),
            _ => false,
        }
    }

    /// The paragraph that is being read.
    fn here(&mut self) -> &mut Text {
        if self.open.is_none() {
            let mut props = self
                .levels
                .last()
                .map(|l| l.para.clone())
                .unwrap_or_default();
            let end = |l: &Level| l.frame || l.note.is_some_and(|n| n > 0);
            let from = self.levels.iter().rposition(end).unwrap_or(0);
            let item = self.levels[from..].iter().rposition(|l| l.tag == "li");
            if let Some(item) = item.map(|n| n + from)
                && let Some((num_id, ilvl)) = self.levels[item].list
            {
                if std::mem::take(&mut self.levels[item].fresh_item) {
                    props.list_ref = Some(ListRef { num_id, ilvl });
                    (props.indent_left, props.first_line_indent) = (None, None);
                } else {
                    props.indent_left = Some(Twip(720 * (i32::from(ilvl) + 1)));
                }
            }
            self.space = None;
            self.open = Some(Text {
                props,
                ..Text::default()
            });
        }
        self.open.get_or_insert_default()
    }

    fn link_here(&self) -> Link {
        self.levels.last().and_then(|l| l.link.clone())
    }

    fn push(&mut self, run: Run) {
        let link = self.link_here();
        if let Some((space, link)) = self.space.take()
            && !self.at_line_start()
        {
            self.add(Run::text(" ", space), link);
        }
        self.add(run, link);
    }

    fn add(&mut self, run: Run, link: Link) {
        let text = self.here();
        let len = run.logical_len();
        if let Some((id, target)) = link {
            match text.links.iter_mut().find(|l| l.id == id) {
                Some(link) => link.end_offset = text.len + len,
                None => text.links.push(HyperlinkSpan {
                    id,
                    target,
                    tooltip: None,
                    start_offset: text.len,
                    end_offset: text.len + len,
                }),
            }
        }
        text.len += len;
        if let (Some(last), InlineKind::Text(more)) = (text.runs.last_mut(), &run.content)
            && last.props == run.props
            && let InlineKind::Text(before) = &mut last.content
        {
            before.push_str(more);
            return;
        }
        text.runs.push(run);
    }

    fn end_text(&mut self) {
        self.space = None;
        let Some(mut text) = self.open.take() else {
            return;
        };
        // A line end at the end of a paragraph shows nothing.
        if text
            .runs
            .last()
            .is_some_and(|r| r.content == InlineKind::SoftBreak)
        {
            text.runs.pop();
            text.len -= 1;
            text.links.retain_mut(|l| {
                l.end_offset = l.end_offset.min(text.len);
                l.start_offset < l.end_offset
            });
        }
        // This is how pages write an empty paragraph.
        if let [only] = text.runs.as_slice()
            && only.content == InlineKind::Text("\u{a0}".into())
        {
            text.runs.clear();
            text.links.clear();
        }
        self.node(Node::Text(text));
    }

    // -------------------------------------------------------------------------------- pictures

    fn picture(&mut self, tag: &Tag) {
        if self.top().hidden {
            return;
        }
        let source = tag.get("src").unwrap_or("").trim().to_string();
        let alt = tag.get("alt").unwrap_or("").to_string();
        let name = if let Some(name) = self.pictures.get(&source) {
            name.clone()
        } else {
            let bytes = match source.strip_prefix("data:") {
                Some(data) => data_of(data),
                None => (self.load)(&source),
            };
            let name = bytes.and_then(|b| self.keep_picture(b));
            self.pictures.insert(source, name.clone());
            name
        };
        let run = self.top().run;
        let Some(media_id) = name else {
            if !alt.trim().is_empty() {
                self.push(Run::text(format!("[{}]", alt.trim()), run));
            }
            return;
        };
        let natural = self.doc.media.get(&media_id).and_then(|b| size_of(b));
        let (w, h) = natural.unwrap_or((96, 96));
        let css = Css::parse(tag.get("style").unwrap_or(""));
        let side = |name: &str| {
            let value = css.get(name).or_else(|| tag.get(name))?.trim();
            let pixels = value.parse::<f32>().ok().map(|n| Twip((n * 15.0) as i32));
            let size = pixels.or_else(|| css::length(value, 12.0))?;
            (size.0 > 0).then_some(size.0 as f32)
        };
        let (w, h) = (w as f32 * 15.0, h as f32 * 15.0);
        let (mut w, mut h) = match (side("width"), side("height")) {
            (Some(a), Some(b)) => (a, b),
            (Some(a), None) => (a, a * h / w),
            (None, Some(b)) => (b * w / h, b),
            (None, None) => (w, h),
        };
        let props = &self.doc.sections[0].props;
        let room = (
            props.content_width().0 as f32,
            props.content_height().0 as f32,
        );
        let fit = (room.0 / w).min(room.1 / h).min(1.0);
        (w, h) = (w * fit, h * fit);
        self.push(Run {
            content: InlineKind::InlineImage {
                media_id,
                width: Emu::from_twip(Twip((w as i32).max(15))),
                height: Emu::from_twip(Twip((h as i32).max(15))),
                crop: ImageCrop::default(),
                alt,
                transform: ObjectTransform::default(),
                format: Box::default(),
            },
            ..Run::soft_break(RunProps::default())
        });
    }

    fn keep_picture(&mut self, bytes: Vec<u8>) -> Option<String> {
        use image::ImageFormat;
        let format = image::guess_format(&bytes).ok()?;
        let (w, h) = size_of(&bytes)?;
        if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 100_000_000 {
            return None;
        }
        let (bytes, kind) = match format {
            ImageFormat::Png => (bytes, "png"),
            ImageFormat::Jpeg => (bytes, "jpeg"),
            other => {
                let picture = image::load_from_memory_with_format(&bytes, other).ok()?;
                let mut png = std::io::Cursor::new(Vec::new());
                picture.write_to(&mut png, ImageFormat::Png).ok()?;
                (png.into_inner(), "png")
            }
        };
        let name = format!("image{}.{kind}", self.doc.media.len() + 1);
        self.doc.media.insert(name.clone(), bytes);
        Some(name)
    }

    // -------------------------------------------------------------------------------- building

    fn finish(mut self) -> Document {
        while !self.levels.is_empty() {
            self.leave();
        }
        self.end_text();
        let mut nodes = Vec::new();
        for frame in std::mem::take(&mut self.frames) {
            if let Frame::Text(more) = frame {
                nodes.extend(more);
            }
        }
        let known: Vec<u32> = self.texts.keys().copied().collect();
        self.doc.paragraphs.clear();
        let mut blocks = self.build(nodes, &known);
        if !matches!(blocks.last(), Some(Block::Paragraph(_))) {
            blocks.push(self.paragraph(Text::default(), &known));
        }
        self.doc.sections[0].blocks = blocks;
        let ends: Vec<u32> = self
            .notes
            .iter()
            .filter(|(name, _)| name.starts_with("en-"))
            .map(|(_, id)| *id)
            .collect();
        for (id, nodes) in std::mem::take(&mut self.texts) {
            let mut nodes = nodes;
            // Notes hold only paragraphs.
            nodes.retain(|n| matches!(n, Node::Text(_)));
            if nodes.is_empty() {
                nodes.push(Node::Text(Text::default()));
            }
            let note = NoteStory {
                id,
                blocks: self.build(nodes, &[]),
                mark: None,
            };
            let to = if ends.contains(&id) {
                &mut self.doc.endnotes
            } else {
                &mut self.doc.footnotes
            };
            to.insert(id, note);
        }
        let first = self.doc.all_editable_paragraph_ids()[0];
        self.doc.selection = Selection::caret(DocPos::body(first, 0));
        self.doc.mark_all_dirty();
        self.doc
    }

    fn build(&mut self, nodes: Vec<Node>, notes: &[u32]) -> Vec<Block> {
        let mut blocks = Vec::with_capacity(nodes.len());
        for node in nodes {
            match node {
                Node::Text(text) => blocks.push(self.paragraph(text, notes)),
                Node::Grid(grid) => {
                    if let Some(table) = self.table(grid, notes) {
                        // Tables that touch would be one.
                        if matches!(blocks.last(), Some(Block::Table(_))) {
                            blocks.push(self.paragraph(Text::default(), notes));
                        }
                        blocks.push(table);
                    }
                }
            }
        }
        blocks
    }

    fn paragraph(&mut self, text: Text, notes: &[u32]) -> Block {
        let id = self.doc.alloc_node_id();
        let mut p = Paragraph::new(id, text.props);
        p.hyperlinks = text.links;
        let lost = |r: &Run| match r.content {
            InlineKind::FootnoteRef(n) | InlineKind::EndnoteRef(n) => !notes.contains(&n),
            _ => false,
        };
        let mut at = 0;
        for run in text.runs {
            if lost(&run) {
                for link in &mut p.hyperlinks {
                    link.start_offset -= usize::from(link.start_offset > at);
                    link.end_offset -= usize::from(link.end_offset > at);
                }
                continue;
            }
            at += run.logical_len();
            p.runs.push(run);
        }
        p.normalize_runs();
        self.doc.paragraphs.insert(id, p);
        Block::Paragraph(id)
    }

    fn table(&mut self, grid: Grid, notes: &[u32]) -> Option<Block> {
        let Grid {
            mut rows,
            columns,
            lines,
            align,
        } = grid;
        rows.retain(|r| !r.cells.is_empty());
        if rows.is_empty() {
            return None;
        }
        // Where cells from above reach into a row: column -> rows left and how wide.
        let mut held: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
        let mut widths: Vec<Option<Twip>> = columns.into_iter().map(Some).collect();
        let mut made: Vec<(TableRow, usize)> = Vec::new();
        let heads = rows.iter().take_while(|r| r.header).count();
        for (n, row) in rows.into_iter().enumerate() {
            let mut cells = Vec::new();
            let mut col = 0;
            let mut wanted = row.cells.into_iter().peekable();
            while col < MOST_COLUMNS
                && (wanted.peek().is_some() || held.range(col..).next().is_some())
            {
                if let Some((left, span)) = held.get(&col).copied() {
                    let id = self.empty();
                    cells.push(TableCell {
                        grid_span: span as u16,
                        v_merge: VMerge::Continue,
                        ..TableCell::simple(id)
                    });
                    if left > 1 {
                        held.insert(col, (left - 1, span));
                    } else {
                        held.remove(&col);
                    }
                    col += span;
                    continue;
                }
                // A cell cannot reach over one that comes down from above.
                let next = held.range(col..).next().map_or(MOST_COLUMNS, |(c, _)| *c);
                let Some(cell) = wanted.next() else {
                    let id = self.empty();
                    cells.push(TableCell {
                        grid_span: (next - col) as u16,
                        ..TableCell::simple(id)
                    });
                    col = next;
                    continue;
                };
                let span = cell.columns.min(next - col);
                if widths.len() < col + span {
                    widths.resize(col + span, None);
                }
                if let Some(width) = cell.width.filter(|_| span == 1) {
                    let old = widths[col].unwrap_or(Twip::ZERO);
                    widths[col] = Some(old.max(width));
                }
                let mut blocks = self.build(cell.nodes, notes);
                if !matches!(blocks.last(), Some(Block::Paragraph(_))) {
                    blocks.push(Block::Paragraph(self.empty()));
                }
                let merged = cell.rows > 1;
                if merged {
                    held.insert(col, (cell.rows - 1, span));
                }
                cells.push(TableCell {
                    grid_span: span as u16,
                    v_merge: if merged {
                        VMerge::Restart
                    } else {
                        VMerge::None
                    },
                    shading: cell.shading,
                    v_align: cell.align,
                    blocks,
                    ..TableCell::default()
                });
                col += span;
            }
            let row = TableRow {
                is_header: n < heads,
                cells,
                ..TableRow::default()
            };
            made.push((row, col));
        }
        let count = made.iter().map(|(_, c)| *c).max().unwrap_or(1).max(1);
        widths.resize(count, None);
        let mut out = Vec::with_capacity(made.len());
        for (mut row, reached) in made {
            for _ in reached..count {
                let id = self.empty();
                row.cells.push(TableCell::simple(id));
            }
            out.push(row);
        }
        let known = widths.iter().any(Option::is_some);
        let grid_cols = share(&widths, self.doc.sections[0].props.content_width());
        for row in &mut out {
            let mut col = 0;
            for cell in &mut row.cells {
                let next = col + usize::from(cell.grid_span);
                cell.width = Some(grid_cols[col..next].iter().fold(Twip::ZERO, |a, b| a + *b));
                col = next;
            }
        }
        let table = Table {
            id: self.doc.alloc_node_id(),
            style_id: lines.then(|| "TableGrid".to_string()),
            auto_fit: if known {
                TableAutoFit::Fixed
            } else {
                TableAutoFit::Contents
            },
            align,
            first_row: heads > 0,
            first_col: false,
            band_rows: false,
            grid_cols,
            rows: out,
            ..Table::default()
        };
        let id = table.id;
        self.doc.tables.insert(id, table);
        Some(Block::Table(id))
    }

    fn empty(&mut self) -> NodeId {
        let id = self.doc.alloc_node_id();
        let p = Paragraph::new(id, ParagraphProps::default());
        self.doc.paragraphs.insert(id, p);
        id
    }
}

/// Column widths that fit into `room`; those that are not known share what is left.
fn share(widths: &[Option<Twip>], room: Twip) -> Vec<Twip> {
    let known: i32 = widths.iter().flatten().map(|w| w.0).sum();
    let open = widths.iter().filter(|w| w.is_none()).count() as i32;
    let rest = if open > 0 {
        (room.0 - known).max(0) / open
    } else {
        0
    };
    let all: Vec<i32> = widths
        .iter()
        .map(|w| w.map_or(rest, |w| w.0).max(360))
        .collect();
    let sum: i32 = all.iter().sum();
    let fit = (room.0 as f32 / sum as f32).min(1.0);
    all.iter().map(|w| Twip((*w as f32 * fit) as i32)).collect()
}

fn number(tag: &Tag, name: &str) -> usize {
    let value = tag.get(name).and_then(|v| v.trim().parse().ok());
    value.unwrap_or(1)
}

fn size_of(bytes: &[u8]) -> Option<(u32, u32)> {
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes));
    reader.with_guessed_format().ok()?.into_dimensions().ok()
}

/// The bytes of `image/png;base64,iVBOR...`.
fn data_of(data: &str) -> Option<Vec<u8>> {
    const LENIENT: GeneralPurpose = GeneralPurpose::new(
        &base64::alphabet::STANDARD,
        GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
    );
    let (kind, text) = data.split_once(',')?;
    if !kind.ends_with(";base64") {
        return None;
    }
    let text: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    LENIENT.decode(text).ok()
}

// ------------------------------------------------------------------------------------------ styles

fn change_style(doc: &mut Document, id: &str, css: &Css) {
    if let Some(style) = doc.styles.styles.get_mut(id) {
        let mut size = style.rpr.size.map_or(12.0, HalfPt::to_pt_f32);
        css.apply_to_text(&mut style.rpr, &mut size, false);
        style.rpr.shading = None;
        css.apply_to_paragraph(&mut style.ppr, size);
        // The margins of a page are not those of its paragraphs.
        if id == "Normal" {
            (style.ppr.indent_left, style.ppr.indent_right) = (None, None);
        }
    }
}

fn add_style(doc: &mut Document, style: StyleDef) -> String {
    let id = style.id.clone();
    doc.styles.styles.entry(id.clone()).or_insert(style);
    id
}

fn style(id: &str, name: &str) -> StyleDef {
    StyleDef {
        id: id.into(),
        name: name.into(),
        kind: StyleKind::Paragraph,
        based_on: Some("Normal".into()),
        ..StyleDef::default()
    }
}

fn heading_style(doc: &mut Document, level: u8) -> String {
    let id = format!("Heading{level}");
    if !doc.styles.styles.contains_key(&id) {
        let mut new = style(&id, &format!("heading {level}"));
        if let Some(three) = doc.styles.styles.get("Heading3") {
            new.ppr = three.ppr.clone();
            new.rpr = three.rpr.clone();
        }
        new.next = Some("Normal".into());
        new.ppr.outline_level = Some(level - 1);
        new.rpr.size = Some(HalfPt(22));
        new.rpr.italic = if level.is_multiple_of(2) {
            ToggleProp::ToggleOn
        } else {
            ToggleProp::Inherit
        };
        add_style(doc, new);
    }
    id
}

fn list_style(doc: &mut Document) -> String {
    let mut new = style("ListParagraph", "List Paragraph");
    new.ppr.contextual_spacing = Some(true);
    add_style(doc, new)
}

fn quote_style(doc: &mut Document) -> String {
    let mut new = style("Quote", "Quote");
    new.next = Some("Normal".into());
    new.ppr.indent_left = Some(Twip(720));
    new.ppr.indent_right = Some(Twip(720));
    // Not italic as in Word, so that stressed words in a quote can still be told apart.
    new.rpr.color = Some(ColorValue::Rgb(Color::rgb(0x40, 0x40, 0x40)));
    add_style(doc, new)
}

fn pre_style(doc: &mut Document) -> String {
    let mut new = style("HTMLPreformatted", "HTML Preformatted");
    new.rpr.font = Some(FontRef::Direct(MONO.into()));
    new.rpr.size = Some(HalfPt(20));
    add_style(doc, new)
}
