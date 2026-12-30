//! Writes a document as HTML.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use kata_model::numbering::ListLabel;
use kata_model::{
    Alignment, Block, BorderStyle, CellVerticalAlign, ColorValue, Document, FloatContent,
    HyperlinkSpan, InlineKind, LineSpacing, NumFmt, Paragraph, ResolvedParagraphProps,
    ResolvedRunProps, RevisionKind, Run, RunProps, Table, TableAlign, UnderlineStyle, VMerge,
    VerticalAlign,
};
use kata_primitives::{Color, Emu, NodeId, Twip};

use super::OWN_CLASS;

pub(super) fn page(doc: &Document) -> String {
    let mut writer = Writer::new(doc, true);
    for section in &doc.sections {
        writer.blocks(&section.blocks);
    }
    writer.close_lists(0);
    writer.notes();
    let title = escape(&doc.settings.properties.title);
    let mut out = String::from("<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\"/>\n");
    let _ = writeln!(out, "<title>{title}</title>\n<style>");
    out.push_str(&writer.rules());
    out.push_str("</style>\n</head>\n<body>\n");
    out.push_str(&writer.out);
    out.push_str("</body>\n</html>\n");
    out
}

pub(super) fn fragment(doc: &Document) -> String {
    let mut writer = Writer::new(doc, false);
    for section in &doc.sections {
        writer.blocks(&section.blocks);
    }
    writer.close_lists(0);
    writer.out
}

struct Writer<'a> {
    doc: &'a Document,
    out: String,
    labels: BTreeMap<NodeId, ListLabel>,
    /// Open lists with an item that may still get a list in it.
    lists: Vec<(u32, &'static str)>,
    styles: BTreeSet<String>,
    footnotes: Vec<u32>,
    endnotes: Vec<u32>,
    /// There is a style sheet, so only differences from the styles are written.
    sheet: bool,
    /// Where the text of the current paragraph begins.
    begin: usize,
}

pub(super) fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn hex(color: Color) -> String {
    format!("#{}", color.to_hex_rgb().to_ascii_lowercase())
}

fn points(size: Twip) -> String {
    let points = size.to_pt_f32();
    if points.fract() == 0.0 {
        format!("{points:.0}pt")
    } else {
        format!("{points}pt")
    }
}

fn pixels(size: Emu) -> i32 {
    (size.to_twip().0 as f32 / 15.0).round() as i32
}

/// Number of a heading by its style.
pub(crate) fn heading_level(doc: &Document, p: &Paragraph) -> Option<u8> {
    let id = p.props.style_id.as_deref()?;
    let name = doc.styles.styles.get(id).map_or(id, |s| s.name.as_str());
    let name = name.to_ascii_lowercase();
    let level = name.strip_prefix("heading")?.trim().parse::<u8>().ok()?;
    (1..=9).contains(&level).then_some(level.min(6))
}

/// Runs that are still there when all tracked changes are taken on.
pub(crate) fn shown(run: &Run) -> bool {
    !run.revision
        .as_ref()
        .is_some_and(|r| r.layers().any(|r| r.kind == RevisionKind::Delete))
}

/// How many rows a cell reaches over.
pub(crate) fn rows_of(table: &Table, row: usize, cell: usize) -> usize {
    let col = table.columns_of(row, cell).start;
    let below = (row + 1..table.rows.len()).take_while(|&r| {
        table
            .cell_at(r, col)
            .is_some_and(|c| table.rows[r].cells[c].v_merge == VMerge::Continue)
    });
    1 + below.count()
}

impl<'a> Writer<'a> {
    fn new(doc: &'a Document, sheet: bool) -> Self {
        Self {
            doc,
            out: String::new(),
            labels: doc.list_labels(),
            lists: Vec::new(),
            styles: BTreeSet::new(),
            footnotes: Vec::new(),
            endnotes: Vec::new(),
            sheet,
            begin: 0,
        }
    }

    /// The styles that were used.
    fn rules(&self) -> String {
        let mut out = String::new();
        let plain = Paragraph::new(NodeId(0), kata_model::ParagraphProps::default());
        let base = self.doc.styles.resolve_run_props(
            &plain.props,
            &RunProps::default(),
            None,
            &self.doc.theme,
        );
        let look = self
            .doc
            .styles
            .resolve_paragraph_props(&plain.props, None, &self.doc.theme);
        let _ = writeln!(
            out,
            "body {{ {} }}\np {{ {} }}\ntable {{ border-collapse: collapse }}\n\
             td, th {{ padding: 0 5.4pt; vertical-align: top; font-weight: normal }}\n\
             pre {{ white-space: pre-wrap }}",
            text_css(&base, None),
            paragraph_css(&look, None),
        );
        for id in &self.styles {
            let Some(style) = self.doc.styles.styles.get(id) else {
                continue;
            };
            let props = kata_model::ParagraphProps {
                style_id: Some(id.clone()),
                ..kata_model::ParagraphProps::default()
            };
            let run = self.doc.styles.resolve_run_props(
                &props,
                &RunProps::default(),
                None,
                &self.doc.theme,
            );
            let para = self
                .doc
                .styles
                .resolve_paragraph_props(&props, None, &self.doc.theme);
            let name = match style.name.to_ascii_lowercase().strip_prefix("heading ") {
                Some(n) if n.len() == 1 && ("1"..="6").contains(&n) => format!("h{n}"),
                _ => format!(".{OWN_CLASS}{id}"),
            };
            // Browsers make headings bold and pages do not.
            let weight = if run.bold { "bold" } else { "normal" };
            let _ = writeln!(
                out,
                "{name} {{ {}; font-weight: {weight}; {} }}",
                text_css(&run, Some(&base)).trim_end_matches("; "),
                paragraph_css(&para, None)
            );
        }
        out
    }

    // ----------------------------------------------------------------------------------- lists

    fn close_lists(&mut self, keep: usize) {
        while self.lists.len() > keep {
            if let Some((_, tag)) = self.lists.pop() {
                let _ = write!(self.out, "</li>\n</{tag}>\n");
            }
        }
    }

    /// Opens an item in the list it belongs to.
    fn item(&mut self, p: &Paragraph) -> bool {
        let Some(list) = self
            .doc
            .resolve_paragraph_props(p.id)
            .and_then(|r| r.list_ref)
        else {
            return false;
        };
        let numbering = &self.doc.numbering;
        let level = numbering
            .nums
            .get(&list.num_id)
            .and_then(|n| numbering.abstract_nums.get(&n.abstract_num_id))
            .and_then(|a| a.levels.get(&list.ilvl));
        let Some(format) = level.map(|l| l.fmt) else {
            return false;
        };
        let depth = usize::from(list.ilvl) + 1;
        self.close_lists(depth);
        if self.lists.len() == depth {
            if self.lists[depth - 1].0 == list.num_id {
                self.out.push_str("</li>\n");
            } else {
                self.close_lists(depth - 1);
            }
        }
        while self.lists.len() < depth {
            let own = self.lists.len() + 1 == depth;
            if matches!(format, NumFmt::Bullet | NumFmt::None) {
                self.out.push_str(if format == NumFmt::None {
                    "<ul style=\"list-style-type:none\">"
                } else {
                    "<ul>"
                });
                self.lists.push((list.num_id, "ul"));
            } else {
                let kind = match format {
                    NumFmt::LowerLetter => "a",
                    NumFmt::UpperLetter => "A",
                    NumFmt::LowerRoman => "i",
                    NumFmt::UpperRoman => "I",
                    _ => "1",
                };
                let _ = write!(self.out, "<ol type=\"{kind}\"");
                let number = self.labels.get(&p.id).and_then(|l| place_of(&l.own));
                if let Some(number) = number.filter(|n| own && *n != 1) {
                    let _ = write!(self.out, " start=\"{number}\"");
                }
                self.out.push('>');
                self.lists.push((list.num_id, "ol"));
            }
            if !own {
                self.out.push_str("<li>");
            }
        }
        self.out.push_str("<li>");
        true
    }

    // ---------------------------------------------------------------------------------- blocks

    fn blocks(&mut self, blocks: &[Block]) {
        for block in blocks {
            match block {
                Block::Paragraph(id) => {
                    if let Some(p) = self.doc.paragraph(*id) {
                        self.paragraph(p);
                    }
                }
                Block::Table(id) => {
                    self.close_lists(0);
                    if let Some(table) = self.doc.tables.get(id) {
                        self.table(table);
                    }
                }
            }
        }
    }

    fn paragraph(&mut self, p: &'a Paragraph) {
        let Some(look) = self.doc.resolve_paragraph_props(p.id) else {
            return;
        };
        let item = self.item(p);
        if !item {
            self.close_lists(0);
        }
        let line = look
            .borders
            .as_ref()
            .is_some_and(|b| b.bottom.is_some() && b.top.is_none());
        if line && p.runs.is_empty() && !item {
            self.out.push_str("<hr/>\n");
            return;
        }
        let style = look.style_id.clone();
        let heading = heading_level(self.doc, p);
        let mut attributes = String::new();
        if style != "Normal" && style != "ListParagraph" {
            self.styles.insert(style.clone());
            if heading.is_none() {
                let name = self.doc.styles.styles.get(&style).map_or("", |s| &s.name);
                let _ = write!(
                    attributes,
                    " class=\"{OWN_CLASS}{}\" data-style=\"{}\"",
                    escape(&style),
                    escape(name)
                );
            }
        }
        let of_style = kata_model::ParagraphProps {
            style_id: p.props.style_id.clone(),
            list_ref: p.props.list_ref,
            ..kata_model::ParagraphProps::default()
        };
        let base = self
            .doc
            .styles
            .resolve_paragraph_props(&of_style, None, &self.doc.theme);
        let mut look = look;
        if item {
            (look.indent_left, look.first_line_indent) = (base.indent_left, base.first_line_indent);
        }
        let css = paragraph_css(&look, Some(&base));
        if !css.is_empty() {
            let _ = write!(
                attributes,
                " style=\"{}\"",
                escape(css.trim_end_matches("; "))
            );
        }
        let tag = match (heading, style.as_str()) {
            (Some(n), _) => format!("h{n}"),
            (_, "Title") => "h1".into(),
            (_, "Quote" | "IntenseQuote") => "blockquote".into(),
            (_, "HTMLPreformatted") => "pre".into(),
            _ => "p".into(),
        };
        // Items of a list are plain unless they have something of their own.
        let bare = item && tag == "p" && attributes.is_empty();
        if !bare {
            let _ = write!(self.out, "<{tag}{attributes}>");
        }
        self.floats(p.id);
        self.begin = self.out.len();
        let before = self.begin;
        self.runs(p, tag == "pre");
        if self.out.len() == before {
            self.out.push_str("&nbsp;");
        }
        if !bare {
            let _ = write!(self.out, "</{tag}>");
        }
        if !item {
            self.out.push('\n');
        }
    }

    /// Pictures and text of objects that are attached to a paragraph.
    fn floats(&mut self, para: NodeId) {
        let floats = self
            .doc
            .floats
            .values()
            .filter(|f| f.anchor_para == para && !f.hidden);
        for float in floats {
            match &float.content {
                FloatContent::Image { media_id, alt, .. } => {
                    let size = (Emu::from_twip(float.width), Emu::from_twip(float.height));
                    if let Some(graphic) = float.graphic() {
                        self.graphic(graphic, size, alt);
                        continue;
                    }
                    self.picture(media_id, size, alt, float.transform().rotation);
                }
                FloatContent::Shape(shape) => {
                    for block in &shape.blocks {
                        if let Block::Paragraph(id) = block
                            && let Some(p) = self.doc.paragraph(*id)
                            && p.logical_len() > 0
                        {
                            self.runs(p, false);
                            self.out.push_str("<br/>");
                        }
                    }
                }
            }
        }
    }

    /// A chart, which has no pixels of its own.
    fn graphic(&mut self, graphic: &kata_model::Graphic, size: (Emu, Emu), alt: &str) {
        let _ = write!(
            self.out,
            "<img src=\"{}\" width=\"{}\" height=\"{}\" alt=\"{}\"/>",
            crate::svg::graphic_url(graphic, &self.doc.theme, size),
            pixels(size.0),
            pixels(size.1),
            escape(if alt.is_empty() { graphic.name() } else { alt })
        );
    }

    fn picture(&mut self, media_id: &str, (w, h): (Emu, Emu), alt: &str, rotation: i32) {
        let Some(bytes) = self.doc.media.get(media_id) else {
            return;
        };
        let kind = match bytes.as_slice() {
            [0x89, b'P', b'N', b'G', ..] => "png",
            [0xff, 0xd8, ..] => "jpeg",
            [b'G', b'I', b'F', ..] => "gif",
            [b'B', b'M', ..] => "bmp",
            _ => return,
        };
        let _ = write!(
            self.out,
            "<img src=\"data:image/{kind};base64,{}\" width=\"{}\" height=\"{}\" alt=\"{}\"",
            STANDARD.encode(bytes),
            pixels(w),
            pixels(h),
            escape(alt)
        );
        if rotation != 0 {
            let degrees = f64::from(rotation) / 60_000.0;
            let _ = write!(self.out, " style=\"transform:rotate({degrees}deg)\"");
        }
        self.out.push_str("/>");
    }

    // ------------------------------------------------------------------------------------ text

    fn runs(&mut self, p: &'a Paragraph, pre: bool) {
        let doc = self.doc;
        let plain = RunProps::default();
        let sheet = kata_model::ParagraphProps::default();
        let base = if self.sheet {
            doc.resolve_run_props(p.id, &plain)
        } else {
            // Without a style sheet everything that is not usual has to be said.
            let theme = &doc.theme;
            let mut base = doc.styles.resolve_run_props(&sheet, &plain, None, theme);
            base.font_family = String::new();
            base.size = kata_primitives::HalfPt(0);
            let bold = heading_level(doc, p).is_some();
            base.bold = bold;
            Some(base)
        };
        let Some(base) = base else {
            return;
        };
        let mut link: Option<&HyperlinkSpan> = None;
        let mut at = 0;
        for run in &p.runs {
            let start = at;
            at += run.logical_len();
            if !shown(run) {
                continue;
            }
            // A run may reach over the ends of links.
            let mut from = start;
            while from < at {
                let inside = |l: &&HyperlinkSpan| l.start_offset <= from && from < l.end_offset;
                let now = p.hyperlinks.iter().find(inside);
                let ends = p
                    .hyperlinks
                    .iter()
                    .flat_map(|l| [l.start_offset, l.end_offset]);
                let to = ends.filter(|e| *e > from).fold(at, usize::min);
                if now.map(|l| l.id) != link.map(|l| l.id) {
                    if link.is_some() {
                        self.out.push_str("</a>");
                    }
                    if let Some(l) = now {
                        let _ = write!(self.out, "<a href=\"{}\"", escape(&l.target));
                        if let Some(tip) = l.tooltip.as_ref().filter(|t| !t.is_empty()) {
                            let _ = write!(self.out, " title=\"{}\"", escape(tip));
                        }
                        self.out.push('>');
                    }
                    link = now;
                }
                let part = match &run.content {
                    InlineKind::Text(text) => text.get(from - start..to - start),
                    _ => None,
                };
                let whole = part.is_none();
                self.run(p, run, part, &base, (link.is_some(), pre));
                from = if whole { at } else { to };
            }
        }
        if link.is_some() {
            self.out.push_str("</a>");
        }
    }

    fn run(
        &mut self,
        p: &Paragraph,
        run: &Run,
        part: Option<&str>,
        base: &ResolvedRunProps,
        (in_link, pre): (bool, bool),
    ) {
        let Some(look) = self.doc.resolve_run_props(p.id, &run.props) else {
            return;
        };
        if look.vanish {
            return;
        }
        let text = match &run.content {
            InlineKind::Text(text) => part.unwrap_or(text),
            InlineKind::Field { cached_result, .. } => cached_result,
            InlineKind::SoftBreak => {
                self.out.push_str(if pre { "\n" } else { "<br/>" });
                return;
            }
            InlineKind::Tab => {
                self.out.push_str(if pre {
                    "\t"
                } else {
                    "<span style=\"white-space:pre\">&#9;</span>"
                });
                return;
            }
            InlineKind::PageBreak => {
                self.out
                    .push_str("<br style=\"page-break-before:always\"/>");
                return;
            }
            InlineKind::ColumnBreak => {
                self.out.push_str("<br/>");
                return;
            }
            InlineKind::InlineImage {
                media_id,
                width,
                height,
                alt,
                transform,
                format,
                ..
            } => {
                if let Some(graphic) = &format.graphic {
                    self.graphic(graphic, (*width, *height), alt);
                    return;
                }
                self.picture(media_id, (*width, *height), alt, transform.rotation);
                return;
            }
            InlineKind::FootnoteRef(id) | InlineKind::EndnoteRef(id) => {
                if self.sheet {
                    let end = matches!(run.content, InlineKind::EndnoteRef(_));
                    let (all, name) = if end {
                        (&mut self.endnotes, "en-")
                    } else {
                        (&mut self.footnotes, "fn-")
                    };
                    let n = all.iter().position(|n| n == id).unwrap_or_else(|| {
                        all.push(*id);
                        all.len() - 1
                    });
                    let _ = write!(
                        self.out,
                        "<sup class=\"footnote-reference\"><a href=\"#{name}{0}\">{0}</a></sup>",
                        n + 1
                    );
                }
                return;
            }
            InlineKind::Math { expr, display, .. } => {
                let kind = if *display { "display" } else { "inline" };
                let _ = write!(
                    self.out,
                    "<span class=\"math math-{kind}\">{}</span>",
                    escape(&expr.to_linear())
                );
                return;
            }
        };
        if text.is_empty() {
            return;
        }
        let mut close: Vec<&str> = Vec::new();
        let mut css = text_css(&look, Some(base));
        if in_link {
            // Links look like links wherever they are read.
            css = css
                .split_inclusive("; ")
                .filter(|part| !part.starts_with("color") && !part.starts_with("text-dec"))
                .collect();
        }
        let begins = self.out.len() == self.begin || self.out.ends_with(' ');
        let spaces = text.contains("  ") || text.starts_with(' ') && begins;
        if spaces && !pre {
            css.push_str("white-space: pre-wrap; ");
        }
        if !css.is_empty() {
            let css = escape(css.trim_end_matches("; "));
            let _ = write!(self.out, "<span style=\"{css}\">");
            close.push("</span>");
        }
        let mut tag = |on: bool, open: &str, end: &'static str| {
            if on {
                self.out.push_str(open);
                close.push(end);
            }
        };
        tag(look.bold && !base.bold, "<strong>", "</strong>");
        tag(look.italic && !base.italic, "<em>", "</em>");
        let line = look.underline != UnderlineStyle::None && look.underline != base.underline;
        let kind = match look.underline {
            UnderlineStyle::Double => "<u style=\"text-decoration-style:double\">",
            UnderlineStyle::Dotted | UnderlineStyle::DottedHeavy => {
                "<u style=\"text-decoration-style:dotted\">"
            }
            UnderlineStyle::Dashed | UnderlineStyle::DashedHeavy => {
                "<u style=\"text-decoration-style:dashed\">"
            }
            UnderlineStyle::Wave => "<u style=\"text-decoration-style:wavy\">",
            _ => "<u>",
        };
        tag(line && !in_link, kind, "</u>");
        tag(look.strike && !base.strike, "<s>", "</s>");
        let sup = look.vertical_align == VerticalAlign::Superscript;
        tag(sup, "<sup>", "</sup>");
        let sub = look.vertical_align == VerticalAlign::Subscript;
        tag(sub, "<sub>", "</sub>");
        self.out.push_str(&escape(text));
        for end in close.iter().rev() {
            self.out.push_str(end);
        }
    }

    fn notes(&mut self) {
        let doc = self.doc;
        // A note may have references to other notes in it, so the lists can grow.
        for (end, name) in [(false, "fn-"), (true, "en-")] {
            let mut n = 0;
            while let Some(id) = if end { &self.endnotes } else { &self.footnotes }.get(n) {
                let all = if end { &doc.endnotes } else { &doc.footnotes };
                let blocks = all.get(id).map_or(&[][..], |note| &note.blocks);
                n += 1;
                let _ = writeln!(
                    self.out,
                    "<div class=\"footnote-definition\" id=\"{name}{n}\">\
                     <sup class=\"footnote-definition-label\">{n}</sup>"
                );
                self.blocks(blocks);
                self.close_lists(0);
                self.out.push_str("</div>\n");
            }
        }
    }

    // ---------------------------------------------------------------------------------- tables

    fn table(&mut self, table: &'a Table) {
        let sum: i32 = table.grid_cols.iter().map(|w| w.0).sum();
        let lines = table
            .style_id
            .as_deref()
            .is_some_and(|s| s != "TableNormal")
            || table.borders.top.is_some()
            || table.outer_borders.top.is_some();
        let _ = writeln!(
            self.out,
            "<table{} style=\"border-collapse:collapse;width:{}\"{}>",
            if lines { " border=\"1\"" } else { "" },
            points(Twip(sum)),
            match table.align {
                TableAlign::Left => "",
                TableAlign::Center => " align=\"center\"",
                TableAlign::Right => " align=\"right\"",
            }
        );
        let heads = table.rows.iter().take_while(|r| r.is_header).count();
        for (r, row) in table.rows.iter().enumerate() {
            if heads > 0 && (r == 0 || r == heads) {
                self.out.push_str(if r == 0 {
                    "<thead>\n"
                } else {
                    "</thead>\n<tbody>\n"
                });
            }
            self.out.push_str("<tr>");
            for (c, cell) in row.cells.iter().enumerate() {
                if cell.v_merge == VMerge::Continue {
                    continue;
                }
                if cell.spacer {
                    self.out.push_str("<td style=\"border:none\"></td>");
                    continue;
                }
                let tag = if r < heads { "th" } else { "td" };
                let _ = write!(self.out, "<{tag}");
                if cell.grid_span > 1 {
                    let _ = write!(self.out, " colspan=\"{}\"", cell.grid_span);
                }
                if cell.v_merge == VMerge::Restart {
                    let rows = rows_of(table, r, c);
                    if rows > 1 {
                        let _ = write!(self.out, " rowspan=\"{rows}\"");
                    }
                }
                let columns = table.columns_of(r, c);
                let width = table.grid_cols.get(columns).unwrap_or(&[]);
                let width: i32 = width.iter().map(|w| w.0).sum();
                let _ = write!(self.out, " style=\"width:{}", points(Twip(width)));
                if let Some(color) = &cell.shading {
                    let color = color.resolve(&self.doc.theme, Color::WHITE);
                    let _ = write!(self.out, ";background:{}", hex(color));
                }
                match cell.v_align {
                    CellVerticalAlign::Top => {}
                    CellVerticalAlign::Center => self.out.push_str(";vertical-align:middle"),
                    CellVerticalAlign::Bottom => self.out.push_str(";vertical-align:bottom"),
                }
                self.out.push_str("\">");
                self.blocks(&cell.blocks);
                self.close_lists(0);
                let _ = write!(self.out, "</{tag}>");
            }
            self.out.push_str("</tr>\n");
        }
        if heads > 0 {
            let all = heads == table.rows.len();
            self.out
                .push_str(if all { "</thead>\n" } else { "</tbody>\n" });
        }
        self.out.push_str("</table>\n");
    }
}

/// Which number `3.`, `c)` or `(C)` is.
pub(crate) fn place_of(label: &str) -> Option<u32> {
    let last = label.trim_end_matches(|c: char| !c.is_ascii_alphanumeric());
    let from = last
        .rfind(|c: char| !c.is_ascii_alphanumeric())
        .map_or(0, |i| i + 1);
    let last = &last[from..];
    if let Ok(number) = last.parse() {
        return Some(number);
    }
    let mut letters = last.bytes();
    match (letters.next(), letters.next()) {
        // One letter; `i`, `v` and `x` are more often Roman, and then the count starts anew.
        (Some(b), None) if b.is_ascii_alphabetic() && !b"ivxIVX".contains(&b) => {
            Some(u32::from(b.to_ascii_lowercase() - b'a') + 1)
        }
        _ => None,
    }
}

/// How text looks, as far as it is not as in `base`.
fn text_css(look: &ResolvedRunProps, base: Option<&ResolvedRunProps>) -> String {
    let mut out = String::new();
    let new = |same: fn(&ResolvedRunProps, &ResolvedRunProps) -> bool| {
        base.is_none_or(|b| !same(look, b))
    };
    if new(|a, b| a.font_family == b.font_family) {
        let _ = write!(
            out,
            "font-family: '{}'; ",
            look.font_family.replace('\'', "")
        );
    }
    if new(|a, b| a.size == b.size) {
        let _ = write!(out, "font-size: {}pt; ", look.size.to_pt_f32());
    }
    if new(|a, b| a.color == b.color) && (base.is_some() || look.color != Color::BLACK) {
        let _ = write!(out, "color: {}; ", hex(look.color));
    }
    let Some(base) = base else {
        return out;
    };
    if base.bold && !look.bold {
        out.push_str("font-weight: normal; ");
    }
    if base.italic && !look.italic {
        out.push_str("font-style: normal; ");
    }
    if base.underline != UnderlineStyle::None && look.underline == UnderlineStyle::None {
        out.push_str("text-decoration: none; ");
    }
    let back = |r: &ResolvedRunProps| r.highlight.or(r.shading);
    if let Some(color) = back(look).filter(|c| back(base) != Some(*c)) {
        let _ = write!(out, "background-color: {}; ", hex(color));
    }
    if look.small_caps && !base.small_caps {
        out.push_str("font-variant: small-caps; ");
    }
    if look.all_caps && !base.all_caps {
        out.push_str("text-transform: uppercase; ");
    }
    if look.spacing != base.spacing {
        let _ = write!(out, "letter-spacing: {}; ", points(look.spacing));
    }
    out
}

fn paragraph_css(look: &ResolvedParagraphProps, base: Option<&ResolvedParagraphProps>) -> String {
    let mut out = String::new();
    let new = |same: fn(&ResolvedParagraphProps, &ResolvedParagraphProps) -> bool| {
        base.is_none_or(|b| !same(look, b))
    };
    if new(|a, b| a.alignment == b.alignment) {
        let name = match look.alignment {
            Alignment::Left => "left",
            Alignment::Center => "center",
            Alignment::Right => "right",
            Alignment::Justify | Alignment::Distributed => "justify",
        };
        if base.is_some() || look.alignment != Alignment::Left {
            let _ = write!(out, "text-align: {name}; ");
        }
    }
    if new(|a, b| a.space_before == b.space_before) {
        let _ = write!(out, "margin-top: {}; ", points(look.space_before));
    }
    if new(|a, b| a.space_after == b.space_after) {
        let _ = write!(out, "margin-bottom: {}; ", points(look.space_after));
    }
    let zero = |t: Twip| base.is_none() && t == Twip::ZERO;
    if new(|a, b| a.indent_left == b.indent_left) && !zero(look.indent_left) {
        let _ = write!(out, "margin-left: {}; ", points(look.indent_left));
    }
    if new(|a, b| a.indent_right == b.indent_right) && !zero(look.indent_right) {
        let _ = write!(out, "margin-right: {}; ", points(look.indent_right));
    }
    if new(|a, b| a.first_line_indent == b.first_line_indent) && !zero(look.first_line_indent) {
        let _ = write!(out, "text-indent: {}; ", points(look.first_line_indent));
    }
    if new(|a, b| a.line_spacing == b.line_spacing) {
        match look.line_spacing {
            LineSpacing::Auto(lines) => {
                // In browsers a single line is about 1.2 times the size of the font.
                let factor = lines.0 as f32 / 240.0 * 1.2;
                let _ = write!(out, "line-height: {factor:.3}; ");
            }
            LineSpacing::AtLeast(room) => {
                let _ = write!(out, "line-height: {}; ", points(room));
            }
            LineSpacing::Exact(room) => {
                let _ = write!(
                    out,
                    "line-height: {}; mso-line-height-rule: exactly; ",
                    points(room)
                );
            }
        }
    }
    if let Some(color) = look
        .shading
        .filter(|c| base.is_none_or(|b| b.shading != Some(*c)))
    {
        let _ = write!(out, "background-color: {}; ", hex(color));
    }
    if let Some(borders) = look.borders.as_ref().filter(|_| base.is_some()) {
        let sides = [
            ("top", &borders.top),
            ("bottom", &borders.bottom),
            ("left", &borders.left),
            ("right", &borders.right),
        ];
        for (name, line) in sides {
            if let Some(line) = line.as_ref().filter(|l| l.style != BorderStyle::None) {
                let kind = match line.style {
                    BorderStyle::Double => "double",
                    BorderStyle::Dotted => "dotted",
                    BorderStyle::Dashed => "dashed",
                    _ => "solid",
                };
                let color = match &line.color {
                    ColorValue::Rgb(c) => hex(*c),
                    _ => "#000000".into(),
                };
                let width = line.width.to_pt_f32();
                let _ = write!(out, "border-{name}: {width}pt {kind} {color}; ");
            }
        }
    }
    if look.page_break_before && base.is_none_or(|b| !b.page_break_before) {
        out.push_str("page-break-before: always; ");
    }
    if look.bidi && base.is_none_or(|b| !b.bidi) {
        out.push_str("direction: rtl; ");
    }
    out
}
