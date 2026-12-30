//! Markdown in both directions, with tables, lists, notes and equations (`TC-IO-004`).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use kata_model::numbering::ListLabel;
use kata_model::{
    Alignment, Block, Document, HyperlinkSpan, InlineKind, NumFmt, Paragraph, Table,
    UnderlineStyle, VMerge, VerticalAlign,
};
use kata_primitives::NodeId;
use pulldown_cmark::{Options, Parser};

use crate::html::{Loader, import_from_markdown, picture_near};
use crate::html::{heading_level, place_of, shown};

/// Reads Markdown as GitHub writes it, with `$` around equations.
pub fn import_markdown(md: &str) -> Document {
    read(md, &|_| None)
}

/// Like [`import_markdown`], with the pictures that lie next to the file.
pub fn import_markdown_near(md: &str, file: &Path) -> Document {
    read(md, &|name| picture_near(file, name))
}

fn read(md: &str, load: Loader<'_>) -> Document {
    let options = Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_MATH;
    let mut html = String::new();
    pulldown_cmark::html::push_html(&mut html, Parser::new_ext(md, options));
    import_from_markdown(&html, load)
}

/// Writes a document as Markdown. What Markdown has no signs for, such as colors, is left out.
pub fn export_markdown(doc: &Document) -> String {
    let mut writer = Writer {
        doc,
        labels: doc.list_labels(),
        out: String::new(),
        lists: Vec::new(),
        notes: Vec::new(),
        after_item: false,
        in_heading: false,
    };
    for section in &doc.sections {
        writer.blocks(&section.blocks);
    }
    writer.write_notes();
    let mut out = writer.out;
    out.push('\n');
    out
}

struct Writer<'a> {
    doc: &'a Document,
    labels: BTreeMap<NodeId, ListLabel>,
    out: String,
    /// How far the text of each open level of a list is from the left, and which list it is.
    lists: Vec<(u32, usize)>,
    /// Footnotes and endnotes in the order in which they are mentioned.
    notes: Vec<(bool, u32)>,
    after_item: bool,
    /// The first row of a table is bold by itself.
    in_heading: bool,
}

/// How a piece of text is marked.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Marks {
    link: Option<usize>,
    code: bool,
    bold: bool,
    italic: bool,
    strike: bool,
    under: bool,
    high: Option<bool>,
}

impl Marks {
    fn plain(self) -> Self {
        Self {
            link: self.link,
            ..Self::default()
        }
    }
}

struct Piece {
    marks: Marks,
    text: String,
    /// Written as it is.
    raw: bool,
}

impl<'a> Writer<'a> {
    fn blocks(&mut self, blocks: &[Block]) {
        for block in blocks {
            match block {
                Block::Paragraph(id) => {
                    if let Some(p) = self.doc.paragraph(*id) {
                        self.paragraph(p);
                    }
                }
                Block::Table(id) => {
                    if let Some(table) = self.doc.tables.get(id) {
                        self.gap(false);
                        self.table(table);
                    }
                }
            }
        }
    }

    /// Begins a new block.
    fn gap(&mut self, item: bool) {
        if !self.out.is_empty() {
            let close = item && self.after_item;
            self.out.push_str(if close { "\n" } else { "\n\n" });
        }
        self.after_item = item;
        if !item {
            self.lists.clear();
        }
    }

    fn paragraph(&mut self, p: &'a Paragraph) {
        let style = p.props.style_id.as_deref().unwrap_or("");
        if style == "HTMLPreformatted" {
            self.code(p);
            return;
        }
        let heading = heading_level(self.doc, p).or((style == "Title").then_some(1));
        let text = self.inline(p, heading.is_none());
        if text.trim().is_empty() {
            // An empty paragraph is only room, which Markdown makes by itself.
            return;
        }
        let item = self.item(p);
        if item.is_none() {
            self.gap(false);
        }
        let mut text = text;
        let mut indent = String::new();
        if let Some(sign) = item {
            indent = " ".repeat(self.lists.last().map_or(0, |l| l.1));
            self.out.push_str(&sign);
            for (sign, mark) in [("☑ ", "[x] "), ("☐ ", "[ ] ")] {
                if let Some(rest) = text.strip_prefix(sign) {
                    text = format!("{mark}{rest}");
                }
            }
        } else if let Some(level) = heading {
            self.out.push_str(&"#".repeat(usize::from(level)));
            self.out.push(' ');
            text = text.replace("  \n", " ");
        } else if matches!(style, "Quote" | "IntenseQuote") {
            self.out.push_str("> ");
            indent = "> ".into();
        }
        self.out
            .push_str(&text.replace('\n', &format!("\n{indent}")));
    }

    /// What is in front of an item of a list, with a line of its own begun.
    fn item(&mut self, p: &Paragraph) -> Option<String> {
        let list = self.doc.resolve_paragraph_props(p.id)?.list_ref?;
        let numbering = &self.doc.numbering;
        let kind = numbering.nums.get(&list.num_id)?.abstract_num_id;
        let level = numbering.abstract_nums.get(&kind)?.levels.get(&list.ilvl)?;
        let bullet = matches!(level.fmt, NumFmt::Bullet | NumFmt::None);
        let own = self.labels.get(&p.id).and_then(|l| place_of(&l.own));
        let sign = if bullet {
            "- ".to_string()
        } else {
            format!("{}. ", own.unwrap_or(1))
        };
        let depth = usize::from(list.ilvl);
        self.gap(true);
        // Another list at the same depth has to be told apart from the one before.
        if let Some((other, _)) = self.lists.get(depth)
            && *other != list.num_id
            && self.lists.len() == depth + 1
        {
            self.out.push('\n');
        }
        self.lists.truncate(depth);
        while self.lists.len() < depth {
            let left = self.lists.last().map_or(0, |l| l.1);
            // Levels that have no item of their own cannot be written.
            self.lists.push((list.num_id, left));
        }
        let left = self.lists.last().map_or(0, |l| l.1);
        self.out.push_str(&" ".repeat(left));
        self.lists.push((list.num_id, left + sign.len()));
        Some(sign)
    }

    fn code(&mut self, p: &Paragraph) {
        self.gap(false);
        let mut text = String::new();
        for run in p.runs.iter().filter(|r| shown(r)) {
            match &run.content {
                InlineKind::Text(t) => text.push_str(t),
                InlineKind::Tab => text.push('\t'),
                InlineKind::SoftBreak => text.push('\n'),
                _ => {}
            }
        }
        let mut fence = "```".to_string();
        while text.contains(&fence) {
            fence.push('`');
        }
        let _ = write!(self.out, "{fence}\n{text}\n{fence}");
    }

    // ------------------------------------------------------------------------------------ text

    fn pieces(&mut self, p: &Paragraph) -> Vec<Piece> {
        let mut out: Vec<Piece> = Vec::new();
        let plain = kata_model::RunProps::default();
        let Some(base) = self.doc.resolve_run_props(p.id, &plain) else {
            return out;
        };
        let mut at = 0;
        for run in &p.runs {
            let start = at;
            at += run.logical_len();
            if !shown(run) {
                continue;
            }
            let Some(look) = self.doc.resolve_run_props(p.id, &run.props) else {
                continue;
            };
            if look.vanish {
                continue;
            }
            let link_at = |at: usize| {
                let inside = |l: &HyperlinkSpan| l.start_offset <= at && at < l.end_offset;
                p.hyperlinks.iter().position(inside)
            };
            let marks = |link: Option<usize>| Marks {
                link,
                code: look.font_family == crate::html::MONO && base.font_family != look.font_family,
                bold: look.bold && !base.bold && !self.in_heading,
                italic: look.italic && !base.italic,
                strike: look.strike,
                under: look.underline != UnderlineStyle::None && link.is_none(),
                high: match look.vertical_align {
                    VerticalAlign::Baseline => None,
                    VerticalAlign::Superscript => Some(true),
                    VerticalAlign::Subscript => Some(false),
                },
            };
            let here = marks(link_at(start));
            let mut raw = |text: String| {
                out.push(Piece {
                    marks: here.plain(),
                    text,
                    raw: true,
                });
            };
            match &run.content {
                InlineKind::Text(text) => {
                    let ends = p
                        .hyperlinks
                        .iter()
                        .flat_map(|l| [l.start_offset, l.end_offset]);
                    let mut cuts: Vec<usize> = ends.filter(|e| *e > start && *e < at).collect();
                    cuts.extend([start, at]);
                    cuts.sort_unstable();
                    cuts.dedup();
                    for pair in cuts.windows(2) {
                        if let Some(part) = text.get(pair[0] - start..pair[1] - start) {
                            out.push(Piece {
                                marks: marks(link_at(pair[0])),
                                text: part.to_string(),
                                raw: false,
                            });
                        }
                    }
                }
                InlineKind::Field { cached_result, .. } => out.push(Piece {
                    marks: here,
                    text: cached_result.clone(),
                    raw: false,
                }),
                InlineKind::SoftBreak | InlineKind::ColumnBreak => raw("  \n".into()),
                InlineKind::Tab => raw("\t".into()),
                InlineKind::PageBreak => raw(String::new()),
                InlineKind::InlineImage {
                    width,
                    height,
                    alt,
                    format,
                    ..
                } if format.graphic.is_some() => {
                    let size = (*width, *height);
                    let graphic = format.graphic.as_deref();
                    let url = graphic.map(|g| crate::svg::graphic_url(g, &self.doc.theme, size));
                    let alt = alt.replace(['[', ']', '\n'], " ");
                    raw(format!("![{alt}]({})", url.unwrap_or_default()));
                }
                InlineKind::InlineImage { media_id, alt, .. } => {
                    raw(self.picture(media_id, alt));
                }
                InlineKind::FootnoteRef(id) | InlineKind::EndnoteRef(id) => {
                    let key = (matches!(run.content, InlineKind::EndnoteRef(_)), *id);
                    let n = self.notes.iter().position(|n| *n == key);
                    let n = n.unwrap_or_else(|| {
                        self.notes.push(key);
                        self.notes.len() - 1
                    });
                    raw(format!("[^{}]", n + 1));
                }
                InlineKind::Math { expr, display, .. } => {
                    let sign = if *display { "$$" } else { "$" };
                    raw(format!("{sign}{}{sign}", expr.to_linear()));
                }
            }
        }
        out
    }

    fn picture(&self, media_id: &str, alt: &str) -> String {
        let bytes = self.doc.media.get(media_id).map_or(&[][..], Vec::as_slice);
        let kind = match bytes {
            [0x89, b'P', b'N', b'G', ..] => "png",
            [0xff, 0xd8, ..] => "jpeg",
            _ => return String::new(),
        };
        let alt = alt.replace(['[', ']', '\n'], " ");
        format!(
            "![{alt}](data:image/{kind};base64,{})",
            STANDARD.encode(bytes)
        )
    }

    /// The text of a paragraph; `lines` keeps line ends.
    fn inline(&mut self, p: &Paragraph, lines: bool) -> String {
        let mut joined: Vec<Piece> = Vec::new();
        for piece in self.pieces(p) {
            match joined.last_mut() {
                Some(last) if last.marks == piece.marks && last.raw == piece.raw => {
                    last.text.push_str(&piece.text);
                }
                _ => joined.push(piece),
            }
        }
        let mut out = String::new();
        let mut open: Vec<Mark> = Vec::new();
        for piece in &joined {
            let wanted = marks_of(piece.marks);
            // Signs have to touch the words they are about, so spaces go outside.
            let text = piece.text.as_str();
            let (lead, body, trail) = if piece.raw || piece.marks.code {
                ("", text, "")
            } else {
                let body = text.trim_matches(' ');
                if body.is_empty() {
                    (text, "", "")
                } else {
                    let start = text.len() - text.trim_start_matches(' ').len();
                    (&text[..start], body, &text[start + body.len()..])
                }
            };
            let keep = open.iter().zip(&wanted).take_while(|(a, b)| a == b).count();
            let mut spaces = String::new();
            if open.len() > keep {
                // Spaces before the end of a mark move behind it.
                while out.ends_with(' ') && !out.ends_with("  \n") {
                    out.pop();
                    spaces.push(' ');
                }
            }
            while open.len() > keep {
                if let Some(mark) = open.pop() {
                    out.push_str(&end_of(p, mark));
                }
            }
            out.push_str(&spaces);
            out.push_str(lead);
            if body.is_empty() && !piece.raw {
                continue;
            }
            for mark in &wanted[keep..] {
                out.push_str(start_of(*mark));
                open.push(*mark);
            }
            if piece.raw {
                out.push_str(body);
            } else if piece.marks.code {
                out.push_str(&code_span(body));
            } else {
                out.push_str(&escape(body));
            }
            out.push_str(trail);
        }
        let mut spaces = 0;
        while !open.is_empty() && out.ends_with(' ') {
            out.pop();
            spaces += 1;
        }
        while let Some(mark) = open.pop() {
            out.push_str(&end_of(p, mark));
        }
        out.push_str(&" ".repeat(spaces));
        let out = out.trim_matches([' ', '\n']);
        let mut done = String::with_capacity(out.len());
        for (n, line) in out.split('\n').enumerate() {
            if n > 0 {
                done.push_str(if lines { "\n" } else { " " });
            }
            done.push_str(&line_start(line));
        }
        done
    }

    fn write_notes(&mut self) {
        let mut n = 0;
        while let Some((end, id)) = self.notes.get(n).copied() {
            n += 1;
            let doc = self.doc;
            let all = if end { &doc.endnotes } else { &doc.footnotes };
            let blocks = all.get(&id).map_or(&[][..], |note| &note.blocks);
            self.lists.clear();
            self.after_item = false;
            let mut before = std::mem::take(&mut self.out);
            self.blocks(blocks);
            let text = std::mem::take(&mut self.out);
            let _ = write!(before, "\n\n[^{n}]: {}", text.replace('\n', "\n    "));
            self.out = before;
        }
    }

    // ---------------------------------------------------------------------------------- tables

    fn table(&mut self, table: &Table) {
        let columns = table.column_count();
        let mut lines: Vec<Vec<String>> = Vec::new();
        for (n, row) in table.rows.iter().enumerate() {
            self.in_heading = n == 0;
            let mut line = Vec::with_capacity(columns);
            for cell in &row.cells {
                let text = if cell.v_merge == VMerge::Continue {
                    String::new()
                } else {
                    self.cell(&cell.blocks)
                };
                line.push(text);
                let more = usize::from(cell.grid_span).saturating_sub(1);
                line.extend(std::iter::repeat_n(String::new(), more));
            }
            line.resize(columns, String::new());
            lines.push(line);
        }
        self.in_heading = false;
        let rules: Vec<&str> = (0..columns)
            .map(|c| {
                // The first cell that is not part of the heading says how a column is aligned.
                let row = usize::from(table.rows.len() > 1);
                let cell = table.cell_at(row, c).map(|n| &table.rows[row].cells[n]);
                let para = cell.and_then(|cell| match cell.blocks.first()? {
                    Block::Paragraph(id) => self.doc.resolve_paragraph_props(*id),
                    Block::Table(_) => None,
                });
                match para.map(|p| p.alignment) {
                    Some(Alignment::Center) => ":---:",
                    Some(Alignment::Right) => "---:",
                    _ => "---",
                }
            })
            .collect();
        for (n, line) in lines.iter().enumerate() {
            if n > 0 {
                self.out.push('\n');
            }
            let _ = write!(self.out, "| {} |", line.join(" | "));
            if n == 0 {
                let _ = write!(self.out, "\n| {} |", rules.join(" | "));
            }
        }
    }

    /// Everything in a cell in one line.
    fn cell(&mut self, blocks: &[Block]) -> String {
        let mut parts = Vec::new();
        for block in blocks {
            match block {
                Block::Paragraph(id) => {
                    let Some(p) = self.doc.paragraph(*id) else {
                        continue;
                    };
                    let mut text = self.inline(p, true);
                    if let Some(label) = self.labels.get(id).filter(|_| !text.is_empty()) {
                        text = format!("{} {text}", label.own);
                    }
                    parts.push(text);
                }
                Block::Table(id) => {
                    let rows = self.doc.tables.get(id).map_or(&[][..], |t| &t.rows);
                    for row in rows {
                        let cells = row.cells.iter().map(|c| self.cell(&c.blocks));
                        parts.push(cells.collect::<Vec<_>>().join(", "));
                    }
                }
            }
        }
        while parts.last().is_some_and(String::is_empty) {
            parts.pop();
        }
        let text = parts.join("<br>");
        text.replace("  \n", "<br>")
            .replace('\n', " ")
            .replace('|', "\\|")
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    Link(usize),
    Bold,
    Italic,
    Strike,
    Under,
    High,
    Low,
}

fn marks_of(marks: Marks) -> Vec<Mark> {
    let mut out = Vec::new();
    out.extend(marks.link.map(Mark::Link));
    let all = [
        (marks.under, Mark::Under),
        (marks.bold, Mark::Bold),
        (marks.italic, Mark::Italic),
        (marks.strike, Mark::Strike),
        (marks.high == Some(true), Mark::High),
        (marks.high == Some(false), Mark::Low),
    ];
    out.extend(all.into_iter().filter(|(on, _)| *on).map(|(_, m)| m));
    out
}

fn start_of(mark: Mark) -> &'static str {
    match mark {
        Mark::Link(_) => "[",
        Mark::Bold => "**",
        Mark::Italic => "*",
        Mark::Strike => "~~",
        Mark::Under => "<u>",
        Mark::High => "<sup>",
        Mark::Low => "<sub>",
    }
}

fn end_of(p: &Paragraph, mark: Mark) -> String {
    match mark {
        Mark::Link(n) => {
            let target = p.hyperlinks.get(n).map_or("", |l| l.target.as_str());
            let target = target
                .replace('\n', "")
                .replace('<', "%3C")
                .replace('>', "%3E");
            if target.contains([' ', '(', ')']) {
                format!("](<{target}>)")
            } else {
                format!("]({target})")
            }
        }
        Mark::Bold => "**".into(),
        Mark::Italic => "*".into(),
        Mark::Strike => "~~".into(),
        Mark::Under => "</u>".into(),
        Mark::High => "</sup>".into(),
        Mark::Low => "</sub>".into(),
    }
}

fn code_span(text: &str) -> String {
    let mut fence = "`".to_string();
    while text.contains(&fence) {
        fence.push('`');
    }
    let room = if text.starts_with('`') || text.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{fence}{room}{text}{room}{fence}")
}

/// Signs that mean something in Markdown get a backslash.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut before = ' ';
    let mut signs = text.chars().peekable();
    while let Some(c) = signs.next() {
        let next = signs.peek().copied().unwrap_or(' ');
        let needed = match c {
            '\\' | '`' | '*' | '[' | ']' | '$' => true,
            // `snake_case` stays as it is.
            '_' => !(before.is_alphanumeric() && next.is_alphanumeric()),
            '~' => next == '~' || before == '~',
            '<' => next.is_ascii_alphabetic() || matches!(next, '/' | '!' | '?'),
            '&' => next.is_ascii_alphabetic() || next == '#',
            _ => false,
        };
        if needed {
            out.push('\\');
        }
        out.push(c);
        before = c;
    }
    out
}

/// A line that begins like a heading, quote or list but is none.
fn line_start(line: &str) -> String {
    let first = line.chars().next().unwrap_or(' ');
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    let after = line.get(1..).and_then(|r| r.chars().next()).unwrap_or(' ');
    if digits > 0 && line[digits..].starts_with(['.', ')']) {
        let rest = &line[digits..];
        if rest[1..].is_empty() || rest[1..].starts_with(' ') {
            return format!("{}\\{rest}", &line[..digits]);
        }
    }
    let sign = match first {
        '#' | '>' => true,
        '-' | '+' | '=' => after == ' ' || after == first,
        _ => false,
    };
    if sign {
        format!("\\{line}")
    } else {
        line.to_string()
    }
}
