use std::collections::BTreeMap;

use kata_model::numbering::ListLabel;
use kata_model::{
    Block, BookmarkSpan, DocPos, Document, FieldCode, InlineKind, NumFmt, Paragraph, RevisionKind,
};
use kata_primitives::NodeId;
use serde::{Deserialize, Serialize};

use crate::citations::{citation, cited_tags};
use crate::formula::{self, Cells, parse_number};

/// Entry extracted for an auto-updating Table of Contents (`TOC`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TocEntry {
    pub level: u8,
    pub text: String,
    pub para_id: NodeId,
    pub bookmark_name: Option<String>,
}

/// Scans all body sections and returns headings (`Heading1`..`Heading6`) in document order.
pub fn generate_toc_entries(doc: &Document) -> Vec<TocEntry> {
    let mut entries = Vec::new();
    for sec in &doc.sections {
        for blk in &sec.blocks {
            if let Block::Paragraph(pid) = blk
                && let Some(p) = doc.paragraph(*pid)
                && let Some(level) = heading_level_of(p)
            {
                let bookmark_name = doc
                    .bookmarks
                    .values()
                    .find(|b| b.start_para == *pid)
                    .map(|b| b.name.clone());
                entries.push(TocEntry {
                    level,
                    text: p.plain_text().trim().to_string(),
                    para_id: *pid,
                    bookmark_name,
                });
            }
        }
    }
    entries
}

fn heading_level_of(p: &Paragraph) -> Option<u8> {
    match p.props.style_id.as_deref()? {
        "Heading1" => Some(1),
        "Heading2" => Some(2),
        "Heading3" => Some(3),
        "Heading4" => Some(4),
        "Heading5" => Some(5),
        "Heading6" => Some(6),
        _ => None,
    }
}

/// What fields show that is not in the text itself.
pub trait FieldSource {
    /// Number of the page a place is on, counted from the first page of the document and as it is
    /// shown.
    fn page(&self, _place: DocPos) -> Option<(usize, String)> {
        None
    }

    /// Dates, names of files, the user and the like.
    fn outside(&self, _code: &FieldCode, _place: DocPos) -> Option<String> {
        None
    }
}

struct Nothing;

impl FieldSource for Nothing {}

/// Brings the fields of a document up to date as far as the text alone allows.
pub fn update_document_fields(doc: &mut Document) -> usize {
    update_fields(doc, &Nothing)
}

/// Text between two places of a paragraph as it is read, without marks and notes.
fn text_between(p: &Paragraph, from: usize, to: usize) -> String {
    let mut out = String::new();
    let mut at = 0;
    for run in &p.runs {
        let start = at;
        at += run.logical_len();
        let deleted = |r: &kata_model::RunRevision| r.kind == RevisionKind::Delete;
        if at <= from || start >= to || run.revision.as_ref().is_some_and(deleted) {
            continue;
        }
        match &run.content {
            InlineKind::Text(text) => {
                let range = from.saturating_sub(start)..(to - start).min(text.len());
                out.push_str(text.get(range).unwrap_or(text));
            }
            InlineKind::Field {
                code,
                cached_result,
                ..
            } => {
                let name = code.split_whitespace().next().unwrap_or("");
                if !kata_model::field::MARKS.contains(&name.to_ascii_uppercase().as_str()) {
                    out.push_str(cached_result);
                }
            }
            InlineKind::Tab | InlineKind::SoftBreak => out.push(' '),
            _ => {}
        }
    }
    out
}

struct State<'a> {
    source: &'a dyn FieldSource,
    /// Place of each paragraph in reading order.
    order: BTreeMap<NodeId, usize>,
    labels: BTreeMap<NodeId, ListLabel>,
    bookmarks: BTreeMap<String, BookmarkSpan>,
    counters: BTreeMap<String, u32>,
    /// Heading that a counter started again at.
    restarts: BTreeMap<String, NodeId>,
    variables: BTreeMap<String, String>,
    cited: Vec<String>,
    toc: String,
}

/// Brings all fields up to date and returns how many there are:
/// `TOC`, `REF`, `NOTEREF`, `PAGEREF`, `SEQ`, `STYLEREF`, `CITATION`, `IF`, `QUOTE`, `SET`,
/// `SYMBOL`, table formulas, and what `source` knows.
pub fn update_fields(doc: &mut Document, source: &dyn FieldSource) -> usize {
    let order = doc.reading_order();
    let shown = |code: &str| FieldCode::parse(code);
    let refers = |code: &FieldCode| matches!(code.name.as_str(), "REF" | "STYLEREF");
    let has_fields = |doc: &Document, id: &NodeId| {
        doc.paragraph(*id).is_some_and(|p| {
            p.runs
                .iter()
                .any(|r| matches!(r.content, InlineKind::Field { .. }))
        })
    };
    let with_fields: Vec<NodeId> = order
        .iter()
        .copied()
        .filter(|id| has_fields(doc, id))
        .collect();
    if with_fields.is_empty() {
        return 0;
    }
    let toc_line = |e: TocEntry| {
        let indent = "  ".repeat(usize::from(e.level.saturating_sub(1)));
        format!("{indent}{}", e.text)
    };
    let toc: Vec<String> = generate_toc_entries(doc)
        .into_iter()
        .map(toc_line)
        .collect();
    let mut state = State {
        source,
        order: order.iter().enumerate().map(|(i, id)| (*id, i)).collect(),
        labels: doc.list_labels(),
        bookmarks: BTreeMap::new(),
        counters: BTreeMap::new(),
        restarts: BTreeMap::new(),
        variables: BTreeMap::new(),
        cited: cited_tags(doc),
        toc: toc.join("\n"),
    };
    let mut count = 0;
    // Texts that others refer to come first: a caption with its number before the reference to it.
    for references in [false, true] {
        for id in &with_fields {
            let Some(p) = doc.paragraph(*id) else {
                continue;
            };
            let mut runs = p.runs.clone();
            let mut start = 0;
            let mut changed = false;
            for run in &mut runs {
                let at = start;
                start += run.logical_len();
                let InlineKind::Field {
                    code,
                    cached_result,
                    flags,
                } = &mut run.content
                else {
                    continue;
                };
                if flags.locked {
                    continue;
                }
                let parsed = shown(code);
                if refers(&parsed) != references {
                    continue;
                }
                let place = DocPos::body(*id, at);
                let (text, parsed) = if code.contains(kata_model::field::NESTED_START) {
                    let text = state.plain(doc, place, code);
                    let parsed = shown(&text);
                    (text, parsed)
                } else {
                    (code.clone(), parsed)
                };
                if let Some(new) = state.evaluate(doc, place, &text, &parsed) {
                    count += 1;
                    changed |= *cached_result != new;
                    *cached_result = new;
                }
            }
            if changed {
                replace_runs(doc, *id, runs);
            }
        }
        state.bookmarks = doc
            .bookmarks
            .values()
            .map(|b| (b.name.clone(), b.clone()))
            .collect();
    }
    count
}

/// Puts in runs whose fields have other results, and moves bookmarks and links along.
fn replace_runs(doc: &mut Document, id: NodeId, runs: Vec<kata_model::Run>) {
    put_runs(doc, id, runs.into_iter().map(|r| vec![r]).collect());
}

/// The same with any number of runs in place of each old one.
pub(crate) fn put_runs(doc: &mut Document, id: NodeId, runs: Vec<Vec<kata_model::Run>>) {
    let Some(p) = doc.paragraphs.get_mut(&id) else {
        return;
    };
    let len = kata_model::Run::logical_len;
    let old: Vec<usize> = p.runs.iter().map(len).collect();
    let new: Vec<usize> = runs.iter().map(|r| r.iter().map(len).sum()).collect();
    let runs: Vec<kata_model::Run> = runs.into_iter().flatten().collect();
    let moved = |offset: usize| {
        let (mut a, mut b) = (0, 0);
        for (x, y) in old.iter().zip(&new) {
            if offset < a + x {
                return b + (offset - a).min(*y);
            }
            a += x;
            b += y;
        }
        b + (offset - a)
    };
    for link in &mut p.hyperlinks {
        link.start_offset = moved(link.start_offset);
        link.end_offset = moved(link.end_offset);
    }
    p.runs = runs;
    p.normalize_runs();
    for mark in doc.bookmarks.values_mut() {
        if mark.start_para == id {
            mark.start_offset = moved(mark.start_offset);
        }
        if mark.end_para == id {
            mark.end_offset = moved(mark.end_offset);
        }
    }
}

impl State<'_> {
    /// A code with the results of the fields inside of it.
    fn plain(&mut self, doc: &Document, place: DocPos, code: &str) -> String {
        kata_model::field::expand(code, &mut |inner| {
            let parsed = FieldCode::parse(inner);
            let shown = self.evaluate(doc, place, inner, &parsed);
            shown.unwrap_or_else(|| match parsed.name.as_str() {
                "MERGEFIELD" => format!("\u{AB}{}\u{BB}", parsed.target().unwrap_or("")),
                _ => String::new(),
            })
        })
    }

    fn evaluate(
        &mut self,
        doc: &Document,
        place: DocPos,
        text: &str,
        code: &FieldCode,
    ) -> Option<String> {
        let target = || code.target().unwrap_or("");
        let value = match code.name.as_str() {
            "=" => {
                let (table, row, col) = doc.cell_place(place.paragraph)?;
                let grid = numbers(doc, table);
                let grid = &grid;
                formula::evaluate(text, &Cells { grid, row, col })?
            }
            "TOC" => self.toc.clone(),
            "SEQ" => return self.sequence(doc, place, code),
            "REF" => return self.reference(doc, place, code),
            "NOTEREF" => {
                let mark = self.bookmark(doc, target())?;
                let label = noted(doc, &mark)?;
                match self.side(&mark, place).filter(|_| code.has("p")) {
                    Some(side) => format!("{label} {side}"),
                    None => label,
                }
            }
            "PAGEREF" => {
                let mark = self.bookmark(doc, target())?;
                let there = DocPos::body(mark.start_para, mark.start_offset);
                let (page, label) = self.source.page(there)?;
                if code.has("p") {
                    match self.source.page(place) {
                        Some((own, _)) if own == page => {
                            self.side(&mark, place).unwrap_or("above").to_string()
                        }
                        _ => format!("on page {label}"),
                    }
                } else {
                    label
                }
            }
            "STYLEREF" => return self.styled(doc, place, code),
            "CITATION" => citation(doc, code, &self.cited),
            "QUOTE" => code.args.join(" "),
            "SET" => {
                let mut args = code.args.iter();
                let name = args.next()?.clone();
                let value = args.next().cloned().unwrap_or_default();
                self.variables.insert(name, value);
                String::new()
            }
            "IF" => {
                let yes = compare(code.args.get(..3)?);
                code.args
                    .get(if yes { 3 } else { 4 })
                    .cloned()
                    .unwrap_or_default()
            }
            "COMPARE" => u8::from(compare(code.args.get(..3)?)).to_string(),
            "SYMBOL" => symbol(target())?.to_string(),
            "DOCVARIABLE" | "MACROBUTTON" | "GOTOBUTTON" | "EQ" | "HYPERLINK" => return None,
            _ => {
                return self
                    .source
                    .outside(code, place)
                    .map(|text| code.with_case(text));
            }
        };
        Some(code.with_case(value))
    }

    fn bookmark(&self, doc: &Document, name: &str) -> Option<BookmarkSpan> {
        let known = self.bookmarks.get(name).cloned();
        known.or_else(|| doc.bookmarks.values().find(|b| b.name == name).cloned())
    }

    /// Whether what a bookmark marks is above or below a place.
    fn side(&self, mark: &BookmarkSpan, place: DocPos) -> Option<&'static str> {
        let there = (self.order.get(&mark.start_para)?, mark.start_offset);
        let here = (self.order.get(&place.paragraph)?, place.byte_offset);
        Some(if there < here { "above" } else { "below" })
    }

    fn sequence(&mut self, doc: &Document, place: DocPos, code: &FieldCode) -> Option<String> {
        let name = code.target()?.to_string();
        let number_of = |switch: &str| code.value(switch).and_then(|v| v.parse::<u32>().ok());
        if let Some(level) = number_of("s") {
            // Counts anew behind each heading of this level.
            let order = self.order.get(&place.paragraph)?;
            let headings = self.order.iter().filter(|(_, at)| *at <= order);
            let is_heading = |id: NodeId| {
                let level_of = doc.paragraph(id).and_then(|p| doc.heading_level(p));
                level_of.is_some_and(|l| u32::from(l) <= level)
            };
            let last = headings
                .filter(|(id, _)| is_heading(**id))
                .max_by_key(|(_, at)| **at);
            let last = last.map(|(id, _)| *id);
            if self.restarts.get(&name).copied() != last {
                self.counters.remove(&name);
                last.map(|id| self.restarts.insert(name.clone(), id));
            }
        }
        let counter = self.counters.entry(name).or_insert(0);
        if let Some(start) = number_of("r") {
            *counter = start;
        } else if !code.has("c") {
            *counter += 1;
        }
        if code.has("h") {
            return Some(String::new());
        }
        Some(code.number(*counter, NumFmt::Decimal))
    }

    fn reference(&self, doc: &Document, place: DocPos, code: &FieldCode) -> Option<String> {
        let name = code.target()?;
        let Some(mark) = self.bookmark(doc, name) else {
            let value = self.variables.get(name).cloned();
            let missing = || "Error! Reference source not found.".to_string();
            return Some(value.map_or_else(missing, |v| code.with_case(v)));
        };
        let side = self.side(&mark, place).filter(|_| code.has("p"));
        let number = self.labels.get(&mark.start_para);
        let own = |l: &ListLabel| l.own.clone();
        let label = if code.has("w") {
            Some(number.map(|l| l.full.clone()))
        } else if code.has("r") {
            // Only as much as is needed from here.
            let here = self.labels.get(&place.paragraph);
            let same = |l: &&ListLabel| here.is_some_and(|h| h.parent() == l.parent());
            Some(number.map(|l| {
                if same(&l) {
                    l.own.clone()
                } else {
                    l.full.clone()
                }
            }))
        } else if code.has("n") {
            Some(number.map(own))
        } else {
            None
        };
        let text = match label {
            // Word shows a zero for text without a number.
            Some(label) => label.unwrap_or_else(|| "0".into()),
            None if side.is_some() => return side.map(|s| code.with_case(s.into())),
            None => marked_text(doc, &mark),
        };
        Some(code.with_case(match side {
            Some(side) => format!("{text} {side}"),
            None => text,
        }))
    }

    /// The nearest text with a style: the last one before, otherwise the next one.
    fn styled(&self, doc: &Document, place: DocPos, code: &FieldCode) -> Option<String> {
        let wanted = code.target()?;
        let here = *self.order.get(&place.paragraph)?;
        let mut found: Option<(usize, NodeId)> = None;
        for (id, at) in &self.order {
            if *id == place.paragraph
                || !doc.paragraph(*id).is_some_and(|p| doc.has_style(p, wanted))
            {
                continue;
            }
            let distance = |at: usize| {
                if at < here {
                    (0, here - at)
                } else {
                    (1, at - here)
                }
            };
            if found.is_none_or(|(best, _)| distance(*at) < distance(best)) {
                found = Some((*at, *id));
            }
        }
        let Some((at, id)) = found else {
            return Some("Error! No text of specified style in document.".into());
        };
        let label = self.labels.get(&id);
        let text = if code.has("w") {
            label.map_or_else(|| "0".into(), |l| l.full.clone())
        } else if ["n", "r", "s"].iter().any(|s| code.has(s)) {
            label.map_or_else(|| "0".into(), |l| l.own.clone())
        } else if code.has("p") {
            if at < here { "above" } else { "below" }.to_string()
        } else {
            let p = doc.paragraph(id)?;
            text_between(p, 0, p.logical_len()).trim().to_string()
        };
        Some(code.with_case(text))
    }
}

/// The text a bookmark marks. Several paragraphs become one line.
pub fn marked_text(doc: &Document, mark: &BookmarkSpan) -> String {
    let ids = doc.story_paragraph_ids(mark.start_para);
    let from = ids.iter().position(|id| *id == mark.start_para);
    let to = ids.iter().position(|id| *id == mark.end_para);
    let (Some(from), Some(to)) = (from, to) else {
        return String::new();
    };
    let mut texts = Vec::new();
    for id in ids.get(from..=to).unwrap_or_default() {
        let Some(p) = doc.paragraph(*id) else {
            continue;
        };
        let start = if *id == mark.start_para {
            mark.start_offset
        } else {
            0
        };
        let whole = mark.start_para == mark.end_para && mark.start_offset == mark.end_offset;
        let end = if *id == mark.end_para && !whole {
            mark.end_offset
        } else {
            p.logical_len()
        };
        texts.push(text_between(p, start, end));
    }
    texts.join(" ").trim().to_string()
}

/// Number of the note whose mark is in a bookmark.
fn noted(doc: &Document, mark: &BookmarkSpan) -> Option<String> {
    let p = doc.paragraph(mark.start_para)?;
    let mut at = 0;
    let mut found = None;
    for run in &p.runs {
        let start = at;
        at += run.logical_len();
        if start < mark.start_offset || found.is_some() {
            continue;
        }
        found = match run.content {
            InlineKind::FootnoteRef(id) => Some(doc.note_label(id, false)),
            InlineKind::EndnoteRef(id) => Some(doc.note_label(id, true)),
            _ => None,
        };
    }
    found
}

pub(crate) fn compare(args: &[String]) -> bool {
    let [a, sign, b] = args else { return false };
    let numbers = parse_number(a).zip(parse_number(b));
    let order = match numbers {
        Some((a, b)) => a.partial_cmp(&b),
        None => Some(a.cmp(b)),
    };
    let wild = |text: &str, pattern: &str| match pattern.split_once('*') {
        Some((before, after)) => text.starts_with(before) && text.ends_with(after),
        None => text == pattern,
    };
    match (sign.as_str(), order) {
        ("=", _) if numbers.is_none() => wild(a, b),
        ("<>", _) if numbers.is_none() => !wild(a, b),
        ("=", Some(o)) => o.is_eq(),
        ("<>", Some(o)) => o.is_ne(),
        ("<", Some(o)) => o.is_lt(),
        ("<=", Some(o)) => o.is_le(),
        (">", Some(o)) => o.is_gt(),
        (">=", Some(o)) => o.is_ge(),
        _ => false,
    }
}

fn symbol(code: &str) -> Option<char> {
    let hex = code.strip_prefix("0x").or_else(|| code.strip_prefix("0X"));
    let number = match hex {
        Some(hex) => u32::from_str_radix(hex, 16).ok(),
        None => code.parse().ok(),
    };
    number.and_then(char::from_u32).filter(|c| !c.is_control())
}

/// The first number in each cell of a table.
fn numbers(doc: &Document, table: NodeId) -> Vec<Vec<Option<f64>>> {
    let rows = doc.tables.get(&table).into_iter().flat_map(|t| &t.rows);
    let number = |cell: &kata_model::TableCell| {
        cell.blocks.iter().find_map(|block| match block {
            Block::Paragraph(id) => parse_number(&doc.paragraph(*id)?.visible_text()),
            Block::Table(_) => None,
        })
    };
    rows.map(|r| r.cells.iter().map(number).collect()).collect()
}
