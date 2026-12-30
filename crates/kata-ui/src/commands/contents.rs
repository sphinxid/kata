//! Table of contents, table of figures, index, table of authorities and bibliography: ordinary
//! paragraphs that are written anew from the text whenever fields are updated. The first one
//! carries the code that says how, as in Word.

use std::collections::BTreeMap;

use kata_model::numbering::ListLabel;
use kata_model::references::AUTHORITIES;
use kata_model::{
    Block, BookmarkSpan, ContentsLine, DocOp, DocPos, Document, FieldCode, HyperlinkSpan,
    InlineKind, Paragraph, ParagraphProps, Run, RunProps, SectionBreakType, StyleDef, StyleKind,
    TabAlignment, TabLeader, TabStop, ToggleProp, Transaction, VerticalAlign, format_number,
};
use kata_primitives::{HalfPt, NodeId, Twip};

use crate::controller::AppController;

/// A list and how it is made.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct List {
    pub code: String,
    field: FieldCode,
    /// Tab stops in front of the page numbers. `None`: the usual one.
    pub tabs: Option<Vec<TabStop>>,
}

impl List {
    pub fn new(code: impl Into<String>) -> Self {
        let code = code.into();
        Self {
            field: FieldCode::parse(&code),
            code,
            tabs: None,
        }
    }

    pub fn headings(levels: u8) -> Self {
        Self::new(format!(r#"TOC \o "1-{levels}" \h \z \u"#))
    }

    pub fn captions(label: &str) -> Self {
        Self::new(format!(
            r"TOC \h \z \c {}",
            kata_model::field::quoted(label)
        ))
    }

    fn of(line: ContentsLine) -> Self {
        match line {
            ContentsLine::Index => Self::new(r#"INDEX \e ", " \c "1""#),
            ContentsLine::Authority => Self::new(r#"TOA \h \c "1" \p"#),
            ContentsLine::Source => Self::new("BIBLIOGRAPHY"),
            ContentsLine::Caption => Self::captions("Figure"),
            _ => Self::headings(3),
        }
    }

    fn is(&self, name: &str) -> bool {
        self.field.name == name
    }

    /// Whether the lines lead to what they name.
    fn is_linked(&self) -> bool {
        self.is("TOC")
    }

    fn nothing(&self) -> &'static str {
        match self.field.name.as_str() {
            "INDEX" => "No index entries found.",
            "TOA" => "No table of authorities entries found.",
            "BIBLIOGRAPHY" => "There are no sources in the current document.",
            _ if self.field.has("c") || self.field.has("a") => "No table of figures entries found.",
            _ => "No table of contents entries found.",
        }
    }

    fn usual_style(&self) -> &'static str {
        match self.field.name.as_str() {
            "INDEX" => "Index1",
            "TOA" => "TableofAuthorities",
            "BIBLIOGRAPHY" => "Bibliography",
            _ if self.field.has("c") || self.field.has("a") => "TableofFigures",
            _ => "TOC1",
        }
    }
}

/// A page that a line names.
#[derive(Clone, Debug)]
struct PageRef {
    from: DocPos,
    /// The last page of a longer text.
    to: Option<DocPos>,
    bold: bool,
    italic: bool,
}

impl PageRef {
    fn at(from: DocPos) -> Self {
        Self {
            from,
            to: None,
            bold: false,
            italic: false,
        }
    }
}

/// One line of a list before it has page numbers.
#[derive(Clone, Debug, Default)]
struct Line {
    style: String,
    runs: Vec<Run>,
    pages: Vec<PageRef>,
    /// Stands in place of page numbers: "See ...".
    instead: Option<Run>,
    /// Where the line leads to.
    target: Option<DocPos>,
    /// Tab stops of its own in front of the usual ones.
    tabs: Vec<TabStop>,
}

fn plain(text: impl Into<String>) -> Run {
    Run::text(text.into(), RunProps::default())
}

fn tab() -> Run {
    Run {
        content: InlineKind::Tab,
        ..plain("")
    }
}

fn italic(text: impl Into<String>, on: bool) -> Run {
    let mut run = plain(text);
    if on {
        run.props.italic = ToggleProp::ToggleOn;
    }
    run
}

/// A mark in the text: its code and where it is.
pub(crate) struct Mark {
    pub place: DocPos,
    pub code: FieldCode,
}

/// All marks with this name, in reading order.
pub(crate) fn marks(doc: &Document, name: &str) -> Vec<Mark> {
    let mut out = Vec::new();
    for id in doc.reading_order() {
        let Some(p) = doc.paragraph(id) else {
            continue;
        };
        let mut at = 0;
        for run in &p.runs {
            if let InlineKind::Field { code, .. } = &run.content {
                let code = FieldCode::parse(code);
                if code.name == name {
                    out.push(Mark {
                        place: DocPos::body(id, at),
                        code,
                    });
                }
            }
            at += run.logical_len();
        }
    }
    out
}

/// Whether the paragraph is a caption with this label, such as "Figure".
pub(crate) fn has_label(p: &Paragraph, label: &str) -> bool {
    p.runs.iter().any(|r| {
        matches!(&r.content, InlineKind::Field { code, .. } if {
            let code = FieldCode::parse(code);
            code.name == "SEQ" && code.target().is_some_and(|t| t.eq_ignore_ascii_case(label))
        })
    })
}

/// Where the number of a caption ends.
pub(crate) fn caption_number_end(p: &Paragraph) -> usize {
    let mut at = 0;
    let mut end = 0;
    for run in &p.runs {
        at += run.logical_len();
        let is_number = matches!(&run.content, InlineKind::Field { code, .. }
            if FieldCode::parse(code).name == "SEQ");
        if is_number {
            end = at;
        }
    }
    end
}

/// The text of a caption without its label and number.
pub(crate) fn caption_text(p: &Paragraph) -> &str {
    let end = caption_number_end(p);
    let mut at = 0;
    for run in &p.runs {
        if at >= end
            && let InlineKind::Text(text) = &run.content
        {
            return text.trim_start_matches([':', '.', ' ', '-', '–', '—']);
        }
        at += run.logical_len();
    }
    ""
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `2-4`
fn range(text: &str) -> Option<(u8, u8)> {
    let (from, to) = text.split_once('-').unwrap_or((text, text));
    let level = |t: &str| t.trim().parse::<u8>().ok().filter(|l| (1..=9).contains(l));
    Some((level(from)?, level(to)?))
}

fn heading_lines(doc: &Document, field: &FieldCode) -> Vec<Line> {
    let levels = field.value("o").and_then(range).unwrap_or((1, 9));
    let by_level = field.has("o") || field.has("u");
    let outline = field.has("u");
    // "Quote,2;Title,1", also with the other sign between them
    let parts = field.value("t").unwrap_or("");
    let parts: Vec<&str> = parts.split([';', ',']).map(str::trim).collect();
    let own: Vec<(&str, u8)> = parts
        .chunks(2)
        .filter_map(|c| Some((*c.first()?, c.get(1)?.parse().ok()?)))
        .collect();
    let entries = field.has("f") || field.has("l");
    let wanted_kind = field.value("f").unwrap_or("C");
    let inside = field.value("b").and_then(|name| {
        let mark = doc.named_bookmarks().find(|b| b.name == name)?;
        let ids = doc.all_editable_paragraph_ids();
        let at = |id: NodeId| ids.iter().position(|i| *i == id);
        Some(ids[at(mark.start_para)?..=at(mark.end_para)?].to_vec())
    });
    let labels = doc.list_labels();
    let mut out = Vec::new();
    for id in doc.all_editable_paragraph_ids() {
        let Some(p) = doc.paragraph(id) else {
            continue;
        };
        if doc.contents_line(p).is_some() || inside.as_ref().is_some_and(|i| !i.contains(&id)) {
            continue;
        }
        let known = own.iter().find(|(style, _)| doc.has_style(p, style));
        let level = known.map(|(_, level)| *level).or_else(|| {
            let level = doc.heading_level(p).filter(|_| by_level)?;
            let is_heading = || doc.has_style(p, &level.to_string());
            let fits = (levels.0..=levels.1).contains(&level);
            (fits && (outline || is_heading())).then_some(level)
        });
        let text = one_line(&p.visible_text());
        if let Some(level) = level.filter(|_| !text.is_empty()) {
            let mut runs = Vec::new();
            let mut tabs = Vec::new();
            if let Some(ListLabel { own, .. }) = labels.get(&id) {
                runs.extend([plain(own.clone()), tab()]);
                let room = if level == 1 { 440 } else { 660 };
                tabs.push(TabStop {
                    position: Twip(220 * (i32::from(level) - 1) + room),
                    alignment: TabAlignment::Left,
                    leader: TabLeader::None,
                });
            }
            runs.push(plain(text));
            let place = DocPos::body(id, text_start(p));
            out.push(Line {
                style: format!("TOC{level}"),
                runs,
                pages: vec![PageRef::at(place)],
                target: Some(place),
                tabs,
                ..Line::default()
            });
        }
        if !entries {
            continue;
        }
        let mut at = 0;
        for run in &p.runs {
            if let InlineKind::Field { code, .. } = &run.content {
                let entry = FieldCode::parse(code);
                let kind = entry.value("f").unwrap_or("C");
                let level = entry.value("l").and_then(|l| l.parse().ok()).unwrap_or(1);
                let shown = field.value("l").and_then(range).unwrap_or((1, 9));
                if entry.name == "TC"
                    && kind.eq_ignore_ascii_case(wanted_kind)
                    && (shown.0..=shown.1).contains(&level)
                    && let Some(text) = entry.args.first()
                {
                    let place = DocPos::body(id, at);
                    out.push(Line {
                        style: format!("TOC{level}"),
                        runs: vec![plain(text.clone())],
                        pages: vec![PageRef::at(place)],
                        target: Some(place),
                        ..Line::default()
                    });
                }
            }
            at += run.logical_len();
        }
    }
    let (from, to) = match field.value("n").and_then(range) {
        Some(range) => range,
        None if field.has("n") => (1, 9),
        None => (0, 0),
    };
    for line in &mut out {
        let level = line.style.trim_start_matches("TOC").parse::<u8>();
        if level.is_ok_and(|l| (from..=to).contains(&l)) {
            line.pages.clear();
        }
    }
    out
}

fn caption_lines(doc: &Document, field: &FieldCode) -> Vec<Line> {
    let bare = field.has("a");
    let label = field.value("c").or(field.value("a")).unwrap_or("Figure");
    let mut out = Vec::new();
    for id in doc.all_editable_paragraph_ids() {
        let found = doc.paragraph(id).filter(|p| has_label(p, label));
        let Some(p) = found.filter(|p| doc.contents_line(p).is_none()) else {
            continue;
        };
        let text = if bare {
            one_line(caption_text(p))
        } else {
            one_line(&p.visible_text())
        };
        if text.is_empty() {
            continue;
        }
        let place = DocPos::body(id, text_start(p));
        out.push(Line {
            style: "TableofFigures".into(),
            runs: vec![plain(text)],
            pages: if field.has("n") {
                Vec::new()
            } else {
                vec![PageRef::at(place)]
            },
            target: Some(place),
            ..Line::default()
        });
    }
    out
}

#[derive(Default)]
struct IndexEntry {
    text: String,
    pages: Vec<PageRef>,
    see: Option<String>,
    below: BTreeMap<String, IndexEntry>,
}

fn add_entry_lines(entry: &IndexEntry, level: usize, field: &FieldCode, out: &mut Vec<Line>) {
    let run_in = field.has("r");
    out.push(Line {
        style: format!("Index{level}"),
        runs: vec![plain(entry.text.clone())],
        pages: entry.pages.clone(),
        instead: entry.see.as_ref().map(|see| italic(see.clone(), true)),
        ..Line::default()
    });
    for (n, below) in entry.below.values().enumerate() {
        let from = out.len();
        add_entry_lines(below, level + 1, field, out);
        if run_in {
            // Marked here and put together when the page numbers are known.
            for line in &mut out[from..] {
                line.style = if n == 0 { "+:" } else { "+;" }.into();
            }
        }
    }
}

fn index_lines(doc: &Document, field: &FieldCode) -> Vec<Line> {
    let mut top = IndexEntry::default();
    for mark in marks(doc, "XE") {
        if !mark
            .code
            .value("f")
            .unwrap_or("")
            .eq_ignore_ascii_case(field.value("f").unwrap_or(""))
        {
            continue;
        }
        let Some(text) = mark.code.args.first() else {
            continue;
        };
        // `\\:` is a colon that starts no new level.
        let text = text.replace("\\:", "\u{1}");
        let parts: Vec<String> = text
            .split(':')
            .map(|part| part.trim().replace('\u{1}', ":"))
            .collect();
        let mut entry = &mut top;
        for part in parts.iter().filter(|p| !p.is_empty()).take(9) {
            entry = entry.below.entry(part.to_lowercase()).or_default();
            if entry.text.is_empty() {
                entry.text.clone_from(part);
            }
        }
        if let Some(see) = mark.code.value("t") {
            entry.see = Some(see.to_string());
            continue;
        }
        let area = mark.code.value("r");
        let area = area.and_then(|name| doc.named_bookmarks().find(|b| b.name == name));
        entry.pages.push(PageRef {
            from: area.map_or(mark.place, |b| DocPos::body(b.start_para, b.start_offset)),
            to: area.map(|b| DocPos::body(b.end_para, b.end_offset)),
            bold: mark.code.has("b"),
            italic: mark.code.has("i"),
        });
    }

    let mut out = Vec::new();
    let mut letter = String::new();
    for entry in top.below.values() {
        if let Some(heading) = field.value("h") {
            let first = entry.text.chars().next().unwrap_or(' ');
            let first: String = if first.is_alphabetic() {
                first.to_uppercase().collect()
            } else {
                "#".into()
            };
            if first != letter {
                letter.clone_from(&first);
                // The letter A stands for all of them, anything else is shown as it is.
                let text = if heading.contains(['A', 'a']) {
                    heading.replace(['A', 'a'], &first)
                } else {
                    heading.to_string()
                };
                out.push(Line {
                    style: "IndexHeading".into(),
                    runs: vec![plain(text)],
                    ..Line::default()
                });
            }
        }
        add_entry_lines(entry, 1, field, &mut out);
    }
    out
}

fn authority_lines(doc: &Document, field: &FieldCode) -> Vec<Line> {
    let wanted = field.value("c").and_then(|c| c.parse::<usize>().ok());
    let wanted = wanted.unwrap_or(1);
    let marks = marks(doc, "TA");
    // A short form stands for the long one that was marked with it.
    let mut long_of: BTreeMap<String, (String, usize)> = BTreeMap::new();
    for mark in &marks {
        if let Some(long) = mark.code.value("l") {
            let category = mark
                .code
                .value("c")
                .and_then(|c| c.parse().ok())
                .unwrap_or(1);
            let short = mark.code.value("s").unwrap_or(long);
            long_of.insert(short.to_lowercase(), (long.to_string(), category));
        }
    }
    let mut entries: BTreeMap<String, (String, Vec<PageRef>)> = BTreeMap::new();
    for mark in &marks {
        let name = mark.code.value("s").or(mark.code.value("l")).unwrap_or("");
        let Some((long, category)) = long_of.get(&name.to_lowercase()) else {
            continue;
        };
        if *category != wanted {
            continue;
        }
        let entry = entries.entry(long.to_lowercase());
        let entry = entry.or_insert_with(|| (long.clone(), Vec::new()));
        entry.1.push(PageRef {
            bold: mark.code.has("b"),
            italic: mark.code.has("i"),
            ..PageRef::at(mark.place)
        });
    }
    if entries.is_empty() {
        return Vec::new();
    }
    let title = wanted.checked_sub(1).and_then(|n| AUTHORITIES.get(n));
    let title = title.filter(|_| field.has("h")).map(|title| Line {
        style: "TOAHeading".into(),
        runs: vec![plain(*title)],
        ..Line::default()
    });
    let lines = entries.into_values().map(|(text, pages)| Line {
        style: "TableofAuthorities".into(),
        runs: vec![plain(text)],
        pages,
        ..Line::default()
    });
    title.into_iter().chain(lines).collect()
}

fn source_lines(doc: &Document) -> Vec<Line> {
    use kata_review::citations::{cited_tags, entry, listed};
    let style = doc.settings.citation_style;
    let sources = listed(doc, &cited_tags(doc));
    let lines = sources.iter().enumerate().map(|(n, source)| {
        let pieces = entry(source, style).into_iter();
        let mut runs: Vec<Run> = pieces.map(|(text, on)| italic(text, on)).collect();
        if style.is_numbered() {
            let number = match style {
                kata_model::CitationStyle::Ieee => format!("[{}]", n + 1),
                _ => format!("{}.", n + 1),
            };
            runs.splice(0..0, [plain(number), tab()]);
        }
        Line {
            style: "Bibliography".into(),
            runs,
            ..Line::default()
        }
    });
    lines.collect()
}

fn lines_of(doc: &Document, list: &List) -> Vec<Line> {
    let field = &list.field;
    match field.name.as_str() {
        "INDEX" => index_lines(doc, field),
        "TOA" => authority_lines(doc, field),
        "BIBLIOGRAPHY" => source_lines(doc),
        _ if field.has("c") || field.has("a") => caption_lines(doc, field),
        _ => heading_lines(doc, field),
    }
}

/// The styles Word uses for these lists and for captions.
pub(crate) fn style(id: &str) -> StyleDef {
    let number = |prefix: &str| id.strip_prefix(prefix).and_then(|l| l.parse::<i32>().ok());
    let (toc, index) = (number("TOC"), number("Index"));
    let name = match (id, toc, index) {
        (_, Some(level), _) => format!("toc {level}"),
        (_, _, Some(level)) => format!("index {level}"),
        ("TOCHeading", ..) => "TOC Heading".to_string(),
        ("TableofFigures", ..) => "table of figures".to_string(),
        ("IndexHeading", ..) => "index heading".to_string(),
        ("TableofAuthorities", ..) => "table of authorities".to_string(),
        ("TOAHeading", ..) => "toa heading".to_string(),
        ("Caption", ..) => "caption".to_string(),
        ("FootnoteReference", ..) => "footnote reference".to_string(),
        ("EndnoteReference", ..) => "endnote reference".to_string(),
        _ => id.to_string(),
    };
    let is_title = id == "TOCHeading";
    let is_heading = is_title || matches!(id, "TOAHeading" | "IndexHeading");
    let hanging = index.is_some() || id == "TableofAuthorities" || id == "Bibliography";
    let indent = match (toc, index) {
        (Some(level), _) => 220 * (level - 1),
        (_, Some(level)) => 220 * level,
        _ if id == "TableofAuthorities" => 220,
        _ if id == "Bibliography" => 480,
        _ => 0,
    };
    let after = match id {
        "Caption" => 200,
        "Bibliography" => 160,
        _ if toc.is_some() || is_heading => 100,
        _ => 0,
    };
    let mut rpr = RunProps::default();
    match id {
        "TOCHeading" => rpr.size = Some(HalfPt(32)),
        "TOAHeading" => rpr.size = Some(HalfPt(24)),
        "Caption" => {
            rpr.size = Some(HalfPt(18));
            rpr.italic = ToggleProp::ToggleOn;
            rpr.color = Some(kata_model::ColorValue::Theme {
                slot: kata_model::ThemeColorSlot::Dark2,
                tint: None,
                shade: None,
            });
        }
        "FootnoteReference" | "EndnoteReference" => {
            rpr.vertical_align = Some(VerticalAlign::Superscript);
        }
        _ => {}
    }
    if is_heading {
        rpr.bold = ToggleProp::ToggleOn;
    }
    let is_character = id.ends_with("Reference");
    StyleDef {
        id: id.to_string(),
        name,
        kind: if is_character {
            StyleKind::Character
        } else {
            StyleKind::Paragraph
        },
        based_on: (!is_character).then(|| "Normal".into()),
        next: (!is_character).then(|| "Normal".into()),
        linked_style: None,
        is_default: false,
        ppr: if is_character {
            ParagraphProps::default()
        } else {
            ParagraphProps {
                space_before: is_heading.then_some(Twip(if is_title { 240 } else { 120 })),
                space_after: Some(Twip(after)),
                keep_next: is_heading.then_some(true),
                indent_left: Some(Twip(indent)).filter(|i| i.0 > 0),
                first_line_indent: hanging.then_some(Twip(if id == "Bibliography" {
                    -480
                } else {
                    -220
                })),
                ..ParagraphProps::default()
            }
        },
        rpr,
        ..StyleDef::default()
    }
}

/// Where the text of a paragraph starts, behind page breaks and the like.
pub(crate) fn text_start(p: &Paragraph) -> usize {
    let is_break = |r: &&Run| match &r.content {
        InlineKind::PageBreak | InlineKind::ColumnBreak | InlineKind::SoftBreak => true,
        InlineKind::Text(text) => text.trim().is_empty(),
        _ => false,
    };
    let at = p
        .runs
        .iter()
        .take_while(is_break)
        .map(Run::logical_len)
        .sum();
    if at < p.logical_len() { at } else { 0 }
}

/// Consecutive paragraphs of one list in a section.
pub(crate) struct Group {
    pub section_idx: usize,
    pub from: usize,
    pub paras: Vec<NodeId>,
    pub list: List,
}

pub(crate) fn groups(doc: &Document) -> Vec<Group> {
    let mut out: Vec<Group> = Vec::new();
    for (section_idx, section) in doc.sections.iter().enumerate() {
        let mut open: Option<ContentsLine> = None;
        for (at, block) in section.blocks.iter().enumerate() {
            let found = match block {
                Block::Paragraph(id) => doc.paragraph(*id),
                Block::Table(_) => None,
            };
            let kind = found.and_then(|p| doc.contents_line(p));
            let kind = kind.filter(|k| *k != ContentsLine::Title);
            let (Some(p), Some(kind)) = (found, kind) else {
                open = None;
                continue;
            };
            let code = p.props.list_code.as_deref();
            if code.is_some() || open.is_none_or(|before| !before.same_list(kind)) {
                let mut list = code.map_or_else(|| List::of(kind), List::new);
                if code.is_none() && kind == ContentsLine::Caption {
                    let first = p.visible_text();
                    let label = first.split_whitespace().next().unwrap_or("Figure");
                    list = List::captions(label);
                }
                out.push(Group {
                    section_idx,
                    from: at,
                    paras: Vec::new(),
                    list,
                });
            }
            open = Some(kind);
            if let Some(group) = out.last_mut() {
                group.paras.push(p.id);
                let right: Vec<TabStop> = p.props.tabs.clone();
                let last = right.last().filter(|t| t.alignment == TabAlignment::Right);
                if let (Some(last), None) = (last, &group.list.tabs) {
                    group.list.tabs = Some(vec![*last]);
                }
                if let (None, ContentsLine::Heading(level @ 4..)) = (code, kind) {
                    let tabs = group.list.tabs.take();
                    if group.list.is("TOC")
                        && doc
                            .paragraph(group.paras[0])
                            .is_some_and(|p| p.props.list_code.is_none())
                    {
                        let known = group
                            .list
                            .field
                            .value("o")
                            .and_then(range)
                            .map_or(3, |r| r.1);
                        group.list = List::headings(level.max(known));
                    }
                    group.list.tabs = tabs;
                }
            }
        }
    }
    out
}

/// Pages that were asked for while a list was made, and what they were taken to be.
#[derive(Debug, Default)]
pub(crate) struct PageProbe(BTreeMap<(NodeId, usize), Option<(usize, String)>>);

impl AppController {
    /// Page of a place, counted from the first, and the number it shows.
    pub(crate) fn page_of(&self, place: DocPos) -> Option<(usize, String)> {
        let key = (place.paragraph, place.byte_offset);
        let mut probe = self.page_probe.borrow_mut();
        let known = probe.0.entry(key);
        known.or_insert_with(|| self.page_now(place)).clone()
    }

    fn page_now(&self, place: DocPos) -> Option<(usize, String)> {
        let layout = self.print_layout.as_ref().unwrap_or(&self.layout);
        let (index, _) = layout.caret_rect_on(place, None)?;
        let page = layout.pages.get(index)?;
        let section = self.doc.sections.get(page.section_idx);
        let format = section.map(|s| s.props.page_number_format);
        Some((
            index,
            format_number(page.page_number, format.unwrap_or_default()),
        ))
    }

    fn page_label(&self, place: DocPos) -> String {
        self.page_of(place).map_or_else(|| "1".into(), |p| p.1)
    }

    /// The runs behind the text of an entry of an index or a table of authorities.
    fn page_runs(&self, line: &Line, field: &FieldCode) -> Vec<Run> {
        let before = field
            .value("e")
            .unwrap_or(if field.name == "TOA" { "\t" } else { ", " });
        let before = before.replace("\\t", "\t");
        let between = field.value("l").unwrap_or(", ");
        let to = field.value("g").unwrap_or("–");
        let mut out = Vec::new();
        let start = |out: &mut Vec<Run>| {
            for (n, part) in before.split('\t').enumerate() {
                if n > 0 {
                    out.push(tab());
                }
                if !part.is_empty() {
                    out.push(plain(part));
                }
            }
        };
        if let Some(see) = &line.instead {
            let sign = field.value("k").unwrap_or(". ");
            out.extend([plain(sign), see.clone()]);
            if line.pages.is_empty() {
                return out;
            }
        }
        // Each page is named once.
        let mut shown: Vec<(String, bool, bool)> = Vec::new();
        for page in &line.pages {
            let mut text = self.page_label(page.from);
            if let Some(end) = page.to {
                let last = self.page_label(end);
                if last != text {
                    text = format!("{text}{to}{last}");
                }
            }
            match shown.iter_mut().find(|(t, ..)| *t == text) {
                Some((_, bold, italic)) => {
                    *bold |= page.bold;
                    *italic |= page.italic;
                }
                None => shown.push((text, page.bold, page.italic)),
            }
        }
        if shown.is_empty() {
            return out;
        }
        start(&mut out);
        if field.name == "TOA" && field.has("p") && shown.len() >= 5 {
            out.push(italic("passim", true));
            return out;
        }
        for (n, (text, bold, slanted)) in shown.into_iter().enumerate() {
            if n > 0 {
                out.push(plain(between));
            }
            let mut run = italic(text, slanted);
            if bold {
                run.props.bold = ToggleProp::ToggleOn;
            }
            out.push(run);
        }
        out
    }

    /// Lines of a list as paragraphs, with the bookmarks they lead to.
    fn build_list(
        &mut self,
        doc: &Document,
        list: &List,
        section_idx: usize,
        bookmarks: &mut BTreeMap<(NodeId, usize), BookmarkSpan>,
    ) -> Vec<Paragraph> {
        let props = doc.sections.get(section_idx).map(|s| &s.props);
        let width = props.map_or(Twip(9026), |p| {
            let columns = i32::from(p.columns.max(1));
            let gaps = p.column_spacing.0 * (columns - 1);
            Twip((p.content_width().0 - gaps) / columns)
        });
        let field = &list.field;
        let mut lines = lines_of(doc, list);
        if lines.is_empty() {
            lines.push(Line {
                style: list.usual_style().into(),
                runs: vec![plain(list.nothing())],
                ..Line::default()
            });
        }
        let is_linked = list.is_linked();
        let right = |leader| TabStop {
            position: width,
            alignment: TabAlignment::Right,
            leader,
        };
        let at_right = field
            .value("e")
            .is_some_and(|e| e.contains("\\t") || e.contains('\t'));
        let usual = if is_linked || list.is("TOA") {
            vec![right(TabLeader::Dot)]
        } else if at_right {
            vec![right(TabLeader::None)]
        } else {
            Vec::new()
        };
        let numbered = list.is("BIBLIOGRAPHY") && doc.settings.citation_style.is_numbered();
        let mut out: Vec<Paragraph> = Vec::new();
        for line in lines {
            let mut runs = line.runs.clone();
            let mut link = None;
            if is_linked {
                if let Some(place) = line.target {
                    let name = Self::list_mark(doc, place, bookmarks);
                    if let Some(page) = line.pages.first() {
                        match field.value("p") {
                            Some(sign) if !sign.contains("\\t") => runs.push(plain(sign)),
                            _ => runs.push(tab()),
                        }
                        runs.push(Run {
                            content: InlineKind::Field {
                                code: format!("PAGEREF {name} \\h"),
                                cached_result: self.page_label(page.from),
                                flags: kata_model::FieldFlags::default(),
                            },
                            ..plain("")
                        });
                    }
                    link = Some(name);
                }
            } else {
                runs.extend(self.page_runs(&line, field));
            }
            if let Some(sign) = line.style.strip_prefix('+') {
                // An entry below another one, in the same paragraph
                if let Some(above) = out.last_mut() {
                    above.runs.push(plain(format!("{sign} ")));
                    above.runs.extend(runs);
                }
                continue;
            }
            let has_pages = !line.pages.is_empty();
            let mut tabs = line.tabs;
            if has_pages {
                tabs.extend(list.tabs.clone().unwrap_or_else(|| usual.clone()));
            }
            let mut paragraph = Paragraph {
                id: self.doc.alloc_node_id(),
                props: ParagraphProps {
                    style_id: Some(line.style),
                    tabs,
                    indent_left: numbered.then_some(Twip(480)),
                    first_line_indent: numbered.then_some(Twip(-480)),
                    list_code: out.is_empty().then(|| list.code.as_str().into()),
                    ..ParagraphProps::default()
                },
                runs,
                hyperlinks: Vec::new(),
                passthrough: None,
                revision: kata_model::ParagraphRevision::default(),
            };
            if let Some(name) = link {
                paragraph.hyperlinks.push(HyperlinkSpan {
                    id: 1,
                    target: format!("#{name}"),
                    tooltip: None,
                    start_offset: 0,
                    end_offset: paragraph.logical_len(),
                });
            }
            out.push(paragraph);
        }
        out
    }

    /// Name of the bookmark that lines of lists lead to.
    fn list_mark(
        doc: &Document,
        place: DocPos,
        bookmarks: &mut BTreeMap<(NodeId, usize), BookmarkSpan>,
    ) -> String {
        let key = (place.paragraph, place.byte_offset);
        if !bookmarks.contains_key(&key) {
            let known = doc
                .bookmarks
                .values()
                .find(|b| (b.start_para, b.start_offset) == key && b.name.starts_with("_Toc"));
            let taken = doc.bookmarks.keys().next_back().copied().unwrap_or(0);
            let next = u32::try_from(bookmarks.len()).unwrap_or(0) + taken + 1;
            let len = doc
                .paragraph(place.paragraph)
                .map_or(0, Paragraph::logical_len);
            let name = if doc
                .paragraph(place.paragraph)
                .is_some_and(|p| text_start(p) == place.byte_offset)
            {
                format!("_Toc{:09}", place.paragraph.0)
            } else {
                format!("_Toc{:09}_{}", place.paragraph.0, place.byte_offset)
            };
            let new = || BookmarkSpan {
                editors: None,
                control: None,
                id: next,
                name,
                start_para: place.paragraph,
                start_offset: place.byte_offset,
                end_para: place.paragraph,
                end_offset: len,
            };
            bookmarks.insert(key, known.cloned().unwrap_or_else(new));
        }
        bookmarks[&key].name.clone()
    }

    /// Operations that add styles the document does not have yet.
    pub(crate) fn missing_styles<'a>(&self, ids: impl IntoIterator<Item = &'a str>) -> Vec<DocOp> {
        let mut ids: Vec<&str> = ids.into_iter().collect();
        ids.sort_unstable();
        ids.dedup();
        ids.retain(|id| !self.doc.styles.styles.contains_key(*id));
        ids.into_iter()
            .map(|id| DocOp::UpsertStyle {
                style: Box::new(style(id)),
            })
            .collect()
    }

    /// Operations for new styles and bookmarks that the paragraphs need.
    fn support_ops(
        &self,
        used: &[Paragraph],
        marks: BTreeMap<(NodeId, usize), BookmarkSpan>,
    ) -> Vec<DocOp> {
        let mut ops = self.missing_styles(used.iter().filter_map(|p| p.props.style_id.as_deref()));
        for bookmark in marks.into_values() {
            if !self.doc.bookmarks.contains_key(&bookmark.id) {
                ops.push(DocOp::UpsertBookmark { bookmark });
            }
        }
        ops
    }

    /// Commits edits that name pages and may themselves move text to other pages: they are made
    /// again until the numbers in them are right.
    pub(crate) fn commit_with_pages(
        &mut self,
        label: &str,
        mut build: impl FnMut(&mut Self) -> Vec<DocOp>,
    ) {
        self.page_probe.borrow_mut().0.clear();
        for round in 0..4 {
            let ops = build(self);
            if ops.is_empty() {
                break;
            }
            let before = self.edits_made;
            self.commit_tx(Transaction::new(label, ops).untracked());
            if self.edits_made == before || round == 3 {
                break;
            }
            let used = std::mem::take(&mut self.page_probe.borrow_mut().0);
            let now: BTreeMap<_, _> = used
                .keys()
                .map(|(para, at)| ((*para, *at), self.page_now(DocPos::body(*para, *at))))
                .collect();
            if now == used || !matches!(self.doc.undo(), Ok(true)) {
                break;
            }
            self.relayout();
            self.page_probe.borrow_mut().0 = now;
        }
        self.page_probe.borrow_mut().0.clear();
    }

    /// Puts a list in front of the paragraph at the cursor, in columns if there is more than one.
    pub(crate) fn insert_list(&mut self, list: &List, title: Option<&str>, columns: u16) {
        self.insert_lists(std::slice::from_ref(list), title, columns);
    }

    pub(crate) fn insert_lists(&mut self, lists: &[List], title: Option<&str>, columns: u16) {
        let head = self.doc.selection.head;
        let Some((section_idx, block_idx)) = self.block_location(head.paragraph) else {
            self.say("Lists can be added to the text itself only");
            return;
        };
        let columns = columns.max(1);
        self.commit_with_pages("Insert Table", |ctrl| {
            let mut doc = ctrl.doc.clone();
            if columns > 1 {
                let props = &mut doc.sections[section_idx].props;
                props.columns = columns;
            }
            let mut bookmarks = BTreeMap::new();
            let mut paragraphs = Vec::new();
            for list in lists {
                paragraphs.extend(ctrl.build_list(&doc, list, section_idx, &mut bookmarks));
            }
            if let Some(title) = title {
                let heading = Paragraph {
                    id: ctrl.doc.alloc_node_id(),
                    props: ParagraphProps {
                        style_id: Some("TOCHeading".into()),
                        ..ParagraphProps::default()
                    },
                    runs: vec![plain(title)],
                    hyperlinks: Vec::new(),
                    passthrough: None,
                    revision: kata_model::ParagraphRevision::default(),
                };
                paragraphs.insert(0, heading);
            }
            let mut ops = ctrl.support_ops(&paragraphs, bookmarks);
            let count = paragraphs.len();
            let inserts = paragraphs.into_iter().enumerate();
            ops.extend(inserts.map(|(i, paragraph)| DocOp::InsertParagraph {
                section_idx,
                block_idx: block_idx + i,
                paragraph,
            }));
            if columns > 1 {
                let mut after = ctrl.doc.sections[section_idx].props.clone();
                after.break_type = SectionBreakType::Continuous;
                after.page_number_start = None;
                let mut inside = after.clone();
                inside.columns = columns;
                inside.column_spacing = Twip(720);
                for (at, new_section_props) in [(block_idx + count, after), (block_idx, inside)] {
                    let fallback_para_id = ctrl.doc.alloc_node_id();
                    ops.push(DocOp::InsertSectionBreak {
                        section_idx,
                        block_idx: at,
                        new_section_props,
                        fallback_para_id,
                    });
                }
            }
            ops
        });
        self.ensure_caret_visible();
    }

    /// Operations that bring all lists up to date with `doc`, which has newer fields, and how
    /// many lists there are.
    pub(crate) fn contents_ops(&mut self, doc: &Document) -> (usize, Vec<DocOp>) {
        let found = groups(doc);
        let count = found.len();
        let mut bookmarks = BTreeMap::new();
        let mut all = Vec::new();
        let mut moves = Vec::new();
        let shown = |p: &Paragraph| {
            let slanted = p.runs.iter().map(|r| r.props.italic).collect::<Vec<_>>();
            let slanted = slanted.contains(&ToggleProp::ToggleOn);
            let code = p.props.list_code.clone();
            (p.props.style_id.clone(), p.visible_text(), slanted, code)
        };
        // From the end, so that the places of the others stay right
        for group in found.into_iter().rev() {
            let new = self.build_list(doc, &group.list, group.section_idx, &mut bookmarks);
            let old = group.paras.iter().filter_map(|id| doc.paragraph(*id));
            if old.map(shown).eq(new.iter().map(shown)) {
                continue;
            }
            let count = new.len();
            for (i, paragraph) in new.iter().enumerate() {
                moves.push(DocOp::InsertParagraph {
                    section_idx: group.section_idx,
                    block_idx: group.from + i,
                    paragraph: paragraph.clone(),
                });
            }
            for _ in &group.paras {
                moves.push(DocOp::DeleteParagraph {
                    section_idx: group.section_idx,
                    block_idx: group.from + count,
                });
            }
            all.extend(new);
        }
        if moves.is_empty() {
            return (count, moves);
        }
        let mut ops = self.support_ops(&all, bookmarks);
        ops.extend(moves);
        (count, ops)
    }

    /// Takes a list out, given a paragraph of it, and what was made for it.
    pub(crate) fn remove_list(&mut self, para: NodeId) {
        let Some(group) = groups(&self.doc)
            .into_iter()
            .find(|g| g.paras.contains(&para))
        else {
            return;
        };
        let mut ops: Vec<DocOp> = Vec::new();
        if self.doc.sections[group.section_idx].blocks.len() == group.paras.len() {
            let paragraph = Paragraph::new(self.doc.alloc_node_id(), ParagraphProps::default());
            ops.push(DocOp::InsertParagraph {
                section_idx: group.section_idx,
                block_idx: group.from + group.paras.len(),
                paragraph,
            });
        }
        ops.extend(group.paras.iter().map(|_| DocOp::DeleteParagraph {
            section_idx: group.section_idx,
            block_idx: group.from,
        }));
        let sel = self.doc.selection;
        self.commit_tx(Transaction::new("Remove List", ops).untracked());
        self.keep_selection_valid(sel);
    }

    /// Target of the link at a place in the text.
    pub(crate) fn link_at(&self, pos: DocPos) -> Option<String> {
        let p = self.doc.paragraph(pos.paragraph)?;
        let mut links = p.hyperlinks.iter();
        let link = links.find(|h| (h.start_offset..=h.end_offset).contains(&pos.byte_offset))?;
        Some(link.target.clone())
    }

    /// Goes to a bookmark or opens an address in the browser or mail program.
    pub(crate) fn open_link(&mut self, target: &str) {
        if let Some(name) = target.strip_prefix('#') {
            let mark = self.doc.named_bookmarks().find(|b| b.name == name);
            let Some(place) = mark.map(|b| DocPos::body(b.start_para, b.start_offset)) else {
                self.say("The place this link leads to no longer exists");
                return;
            };
            self.doc.selection = kata_model::Selection::caret(place);
            self.ensure_caret_visible();
            return;
        }
        // Files and other programs are not started from a document.
        let lower = target.to_ascii_lowercase();
        let is_web = ["http://", "https://", "mailto:"]
            .iter()
            .any(|s| lower.starts_with(s));
        if !is_web || target.chars().any(char::is_control) {
            self.say(format!("Kata only opens web and mail links: {target}"));
            return;
        }
        let program = system_opener();
        if !self.may_start_programs {
            self.say(format!("Link: {target}"));
            return;
        }
        let started = std::process::Command::new(program).arg(target).spawn();
        self.say(match started {
            Ok(mut child) => {
                std::thread::spawn(move || child.wait());
                format!("Opened {target}")
            }
            Err(e) => format!("Could not open {target}: {e}"),
        });
    }
}

/// The program that opens things with what is meant for them.
pub(crate) fn system_opener() -> &'static str {
    if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    }
}
