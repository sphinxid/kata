//! Puts the parts of a `.doc` file together as the parts of a `.docx` file.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::io::{Cursor, Write as _};

use super::bytes::{Places, i32_at, names, u16_at, u32_at, wide};
use super::file::{File, Para, Part, Run, Table};
use super::format::{Characters, Paragraphs, Revision, changes, date, escape};
use super::objects::{Around, Drawings, Picture, anchored, in_line};
use super::sections::{sections, settings_xml};
use super::styles::{Styles, fonts, lists, old_list_xml};
use super::tables::{Row, table_xml};
use crate::IoError;

const W: &str = "xmlns:w14=\"http://schemas.microsoft.com/office/word/2010/wordml\" \
    xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" \
xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"";
const RELATIONS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// What a mark in the text stands for, by its place.
#[derive(Clone)]
enum Mark {
    /// Number, and whether the text has a sign of its own.
    Footnote(u32, bool),
    Endnote(u32, bool),
    Comment(u32),
}

struct Reader<'a> {
    file: &'a File<'a>,
    fonts: Vec<String>,
    styles: Styles,
    authors: Vec<String>,
    drawings: Drawings<'a>,
    marks: BTreeMap<usize, Mark>,
    /// Starts and ends of bookmarks and comments, by their place.
    edges: BTreeMap<usize, String>,
    pictures: Vec<Picture>,
    ids: u32,
    in_header: bool,
    /// Lists made of numbers from before Word had lists: how they look, and the last of each.
    old_lists: Vec<(Vec<u8>, u16)>,
    old_list_now: Option<u16>,
    old_count: u16,
    numberings: String,
    /// Text boxes can hold others.
    depth: u8,
}

/// Which text a paragraph is in, for what is only allowed in some.
#[derive(Copy, Clone, PartialEq, Eq)]
enum Within {
    Body,
    Footnote,
    Endnote,
    Other,
}

struct Item<'a> {
    para: Para<'a>,
    look: Paragraphs,
}

impl Around for Reader<'_> {
    fn store(&mut self, picture: &Picture) -> String {
        let known = self.pictures.iter().position(|p| p.bytes == picture.bytes);
        let n = known.unwrap_or_else(|| {
            self.pictures.push(picture.clone());
            self.pictures.len() - 1
        });
        format!("rIdImage{n}")
    }

    fn box_text(&mut self, number: u32) -> Option<String> {
        if self.depth > 4 {
            return None;
        }
        let (table, part) = if self.in_header {
            (Table::HeaderBoxText, Part::HeaderBoxes)
        } else {
            (Table::BoxText, Part::Boxes)
        };
        let places = Places::read(self.file.list(table), 22);
        let n = (number as usize).checked_sub(1)?;
        let first = self.file.part(part).0;
        let (from, to) = (first + places.at.get(n)?, first + places.at.get(n + 1)?);
        self.depth += 1;
        let xml = self.story(from, to.min(self.file.part(part).1), Within::Other);
        self.depth -= 1;
        Some(xml)
    }

    fn next_id(&mut self) -> u32 {
        self.ids += 1;
        self.ids
    }
}

impl<'a> Reader<'a> {
    fn new(file: &'a File<'a>) -> Self {
        let fonts = fonts(file);
        let styles = Styles::read(file, &fonts);
        let authors = names(file.list(Table::ChangeAuthors));
        let mut reader = Self {
            file,
            fonts,
            styles,
            authors: authors.into_iter().map(|(n, _)| n).collect(),
            drawings: Drawings::read(file),
            marks: BTreeMap::new(),
            edges: BTreeMap::new(),
            pictures: Vec::new(),
            ids: 0,
            in_header: false,
            old_lists: Vec::new(),
            old_list_now: None,
            old_count: 0,
            numberings: String::new(),
            depth: 0,
        };
        reader.find_marks();
        reader
    }

    fn find_marks(&mut self) {
        let list = Places::read(self.file.list(Table::FootnoteRefs), 2);
        for n in 0..list.len() {
            let own = u16_at(list.record(n), 0) == Some(0);
            let mark = Mark::Footnote(n as u32 + 1, own);
            self.marks.insert(list.at[n], mark);
        }
        let list = Places::read(self.file.list(Table::EndnoteRefs), 2);
        for n in 0..list.len() {
            let own = u16_at(list.record(n), 0) == Some(0);
            self.marks
                .insert(list.at[n], Mark::Endnote(n as u32 + 1, own));
        }
        let list = Places::read(self.file.list(Table::CommentRefs), 30);
        for n in 0..list.len() {
            self.marks.insert(list.at[n], Mark::Comment(n as u32));
        }
        self.find_ranges(
            Table::BookmarkNames,
            Table::BookmarkStarts,
            Table::BookmarkEnds,
        );
        self.find_ranges(
            Table::CommentMarkNames,
            Table::CommentMarkStarts,
            Table::CommentMarkEnds,
        );
    }

    fn find_ranges(&mut self, named: Table, starts: Table, ends: Table) {
        let entries = names(self.file.list(named));
        let starts = Places::read(self.file.list(starts), 4);
        let ends = Places::read(self.file.list(ends), 0);
        let for_comments = matches!(named, Table::CommentMarkNames);
        let comments = Places::read(self.file.list(Table::CommentRefs), 30);
        for (n, (name, extra)) in entries.iter().enumerate().take(starts.len()) {
            let end = usize::from(u16_at(starts.record(n), 0).unwrap_or(0));
            let (Some(from), Some(to)) = (starts.at.get(n), ends.at.get(end)) else {
                continue;
            };
            let (open, close) = if for_comments {
                let tag = i32_at(extra, 2);
                let mut all = 0..comments.len();
                let Some(id) = all.find(|n| i32_at(comments.record(*n), 26) == tag) else {
                    continue;
                };
                (
                    format!("<w:commentRangeStart w:id=\"{id}\"/>"),
                    format!("<w:commentRangeEnd w:id=\"{id}\"/>"),
                )
            } else {
                let name = escape(name);
                (
                    format!("<w:bookmarkStart w:id=\"{n}\" w:name=\"{name}\"/>"),
                    format!("<w:bookmarkEnd w:id=\"{n}\"/>"),
                )
            };
            self.edges.entry(*from).or_default().push_str(&open);
            // An empty one must not end before it starts.
            self.edges.entry(*to).or_default().push_str(&close);
        }
    }

    fn look(para: &Para<'_>) -> Paragraphs {
        let mut look = Paragraphs::default();
        for change in changes(para.changes) {
            look.apply(&change);
        }
        for change in &para.later {
            look.apply(change);
        }
        look
    }

    /// The text between two places as paragraphs and tables.
    fn story(&mut self, from: usize, to: usize, within: Within) -> String {
        let (breaks, setups) = if within == Within::Body {
            sections(self.file)
        } else {
            (Vec::new(), Vec::new())
        };
        let items: Vec<Item<'_>> = self
            .file
            .paras(from, to, &breaks)
            .into_iter()
            .map(|para| Item {
                look: Self::look(&para),
                para,
            })
            .collect();
        let mut out = self.blocks(&items, 0, within, &breaks, &setups);
        if out.is_empty() {
            out.push_str("<w:p/>");
        }
        if within == Within::Body {
            let last = setups.len().saturating_sub(1);
            let setup = setups.last().map(|s| self.section_xml(last, s));
            out.push_str(&setup.unwrap_or_default());
        }
        out
    }

    /// The setup of a section with its headers and footers.
    fn section_xml(&self, n: usize, setup: &str) -> String {
        let mut out = String::from("<w:sectPr>");
        let kinds = [
            ("header", "even"),
            ("header", "default"),
            ("footer", "even"),
            ("footer", "default"),
            ("header", "first"),
            ("footer", "first"),
        ];
        for (i, (element, kind)) in kinds.into_iter().enumerate() {
            if self.margin_text(n, i).is_some() {
                let _ = write!(
                    out,
                    "<w:{element}Reference w:type=\"{kind}\" r:id=\"rIdMargin{}\"/>",
                    n * 6 + i
                );
            }
        }
        out.push_str(setup);
        out.push_str("</w:sectPr>");
        out
    }

    /// Where the text of a header or footer of a section is.
    fn margin_text(&self, section: usize, kind: usize) -> Option<(usize, usize)> {
        let places = Places::read(self.file.list(Table::Headers), 0);
        let (first, last) = self.file.part(Part::Headers);
        let n = 6 + section * 6 + kind;
        let (from, to) = (first + places.at.get(n)?, first + places.at.get(n + 1)?);
        (to > from && to <= last).then_some((from, to))
    }

    fn blocks(
        &mut self,
        items: &[Item<'a>],
        level: u32,
        within: Within,
        breaks: &[usize],
        setups: &[String],
    ) -> String {
        let mut out = String::new();
        let mut n = 0;
        while n < items.len() {
            if items[n].look.depth > level && level < 16 {
                let rest = items[n..].iter();
                let count = rest.take_while(|i| i.look.depth > level).count();
                out.push_str(&self.table(&items[n..n + count], level + 1, within));
                n += count;
                continue;
            }
            let ends = breaks.iter().position(|b| *b == items[n].para.end);
            let ends = ends.filter(|s| s + 1 < setups.len());
            let setup = ends.map(|s| self.section_xml(s, &setups[s]));
            out.push_str(&self.paragraph(&items[n], within, setup.as_deref()));
            n += 1;
        }
        out
    }

    fn table(&mut self, items: &[Item<'a>], level: u32, within: Within) -> String {
        let mut rows: Vec<(Row, Vec<String>)> = Vec::new();
        let mut cells = Vec::new();
        let mut start = 0;
        for (n, item) in items.iter().enumerate() {
            let own = item.look.depth == level;
            let mark = self.file.text.get(item.para.end - 1).copied();
            let ends_row = own && item.look.ends_row;
            let ends_cell =
                own && !ends_row && (item.look.ends_cell || (level == 1 && mark == Some(7)));
            if ends_row {
                let all = changes(item.para.changes);
                let row = Row::read(all.chain(item.para.later.iter().copied()));
                rows.push((row, std::mem::take(&mut cells)));
                start = n + 1;
            } else if ends_cell {
                cells.push(self.blocks(&items[start..=n], level, within, &[], &[]));
                start = n + 1;
            }
        }
        if start < items.len() {
            cells.push(self.blocks(&items[start..], level, within, &[], &[]));
        }
        if !cells.is_empty() {
            rows.push((Row::default(), cells));
        }
        // Tables that follow each other with another indent stay one, as the rows say.
        table_xml(&rows)
    }

    fn characters(
        &self,
        style: u16,
        list: &[u8],
        later: &[super::format::Change<'_>],
    ) -> Characters {
        let mut on = self.styles.on(style);
        // A style for characters comes before the rest.
        let own = changes(list).find(|c| c.what == 0x4A30);
        if let Some(own) = own {
            on.extend(self.styles.on(own.number() as u16));
        }
        let mut out = Characters::with(&on);
        for change in changes(list) {
            out.apply(&change, &self.fonts, &on);
        }
        for change in later {
            out.apply(change, &self.fonts, &on);
        }
        out
    }

    fn revision(&self, tag: &str, revision: &Revision, id: u32) -> String {
        let author = self.authors.get(usize::from(revision.author));
        let author = author.map_or("Unknown", String::as_str);
        let mut out = format!("<w:{tag} w:id=\"{id}\" w:author=\"{}\"", escape(author));
        if let Some(date) = date(revision.date) {
            let _ = write!(out, " w:date=\"{date}\"");
        }
        out.push('>');
        out
    }

    /// The list for a number from before Word had lists. It goes on as long as each paragraph has
    /// such a number.
    fn old_number(&mut self, look: &Paragraphs) -> String {
        const FIRST: u16 = 0x0800;
        let level = look.old_level;
        let numbers = look.old_number.as_ref();
        let Some(b) = numbers.filter(|_| look.list.is_none() && matches!(level, 1..=11)) else {
            self.old_list_now = None;
            return String::new();
        };
        let known = self.old_lists.iter().position(|(other, _)| other == b);
        let n = known.unwrap_or_else(|| {
            self.old_lists.push((b.clone(), 0));
            self.old_lists.len() - 1
        });
        let goes_on = self
            .old_list_now
            .filter(|_| self.old_lists[n].1 == self.old_list_now.unwrap_or(0));
        let list = goes_on.unwrap_or_else(|| {
            self.numberings
                .push_str(&old_list_xml(b, self.old_count, &self.fonts));
            self.old_count += 1;
            FIRST + self.old_count - 1
        });
        self.old_lists[n].1 = list;
        self.old_list_now = Some(list);
        format!("<w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"{list}\"/></w:numPr>")
    }

    fn paragraph(&mut self, item: &Item<'_>, within: Within, setup: Option<&str>) -> String {
        let para = &item.para;
        let mut out = String::from("<w:p><w:pPr>");
        let id = self.styles.ids.get(usize::from(para.style));
        if let Some(id) = id.and_then(Option::as_ref).filter(|_| para.style != 0) {
            let _ = write!(out, "<w:pStyle w:val=\"{}\"/>", escape(id));
        }
        out.push_str(&self.old_number(&item.look));
        out.push_str(&item.look.xml());
        let runs = self.file.runs(para.start, para.end);
        if let Some(last) = runs.last() {
            let look = self.characters(para.style, last.changes, &last.later);
            out.push_str("<w:rPr>");
            for (tag, revision) in [("ins", &look.inserted), ("del", &look.deleted)] {
                if let Some(revision) = revision {
                    let id = self.next_id();
                    out.push_str(&self.revision(tag, revision, id));
                    let _ = write!(out, "</w:{tag}>");
                }
            }
            out.push_str(&look.xml(&self.styles.ids));
            out.push_str("</w:rPr>");
        }
        out.push_str(setup.unwrap_or_default());
        out.push_str("</w:pPr>");
        let forms = self.form_fields(para.start, para.end, &runs, para.style);
        // For each open field: whether its result has begun.
        let mut fields: Vec<bool> = Vec::new();
        for run in runs {
            let look = self.characters(para.style, run.changes, &run.later);
            let format = look.xml(&self.styles.ids);
            let mut at = run.start;
            while at < run.end {
                if let Some(edges) = self.edges.get(&at) {
                    out.push_str(edges);
                }
                if let Some((from, to, xml)) = forms.iter().find(|f| (f.0..f.1).contains(&at)) {
                    if at == *from {
                        out.push_str(xml);
                    }
                    at = run.end.min(*to);
                    continue;
                }
                let next = self.edges.range(at + 1..run.end).next();
                let end = next.map_or(run.end, |(n, _)| *n);
                let form = forms.iter().map(|f| f.0).find(|n| (at..end).contains(n));
                let end = form.unwrap_or(end);
                let last = para.end - 1;
                let is_mark =
                    |n: usize| n == last && matches!(self.file.text[n], 0x0D | 0x07 | 0x0C);
                let content = self.contents(at, end, &look, &mut fields, within, &is_mark);
                if !content.is_empty() {
                    let mut around = String::new();
                    let mut close = String::new();
                    for (tag, revision) in [("ins", &look.inserted), ("del", &look.deleted)] {
                        if let Some(revision) = revision {
                            let id = self.next_id();
                            around.push_str(&self.revision(tag, revision, id));
                            close = format!("</w:{tag}>{close}");
                        }
                    }
                    let _ = write!(
                        out,
                        "{around}<w:r><w:rPr>{format}</w:rPr>{content}</w:r>{close}"
                    );
                }
                at = end;
            }
        }
        for open in fields {
            // A field that goes on in the next paragraph is not known to all readers.
            if open {
                out.push_str("<w:r><w:fldChar w:fldCharType=\"end\"/></w:r>");
            }
        }
        out.push_str("</w:p>");
        out
    }

    /// Boxes to check and lists to choose from: where they are, and the controls they become.
    fn form_fields(
        &self,
        from: usize,
        to: usize,
        runs: &[Run<'_>],
        style: u16,
    ) -> Vec<(usize, usize, String)> {
        let text = &self.file.text;
        let mut out = Vec::new();
        for start in (from..to).filter(|n| text[*n] == 0x13) {
            let Some(end) = (start + 1..to).find(|n| matches!(text[*n], 0x13 | 0x15)) else {
                break;
            };
            let code = String::from_utf16_lossy(&text[start + 1..end]);
            let code = code.trim_start();
            if text[end] != 0x15
                || !(code.starts_with("FORMCHECKBOX") || code.starts_with("FORMDROPDOWN"))
            {
                continue;
            }
            let look = |at: usize| {
                let run = runs.iter().find(|r| (r.start..r.end).contains(&at))?;
                Some(self.characters(style, run.changes, &run.later))
            };
            let mut signs = (start..end).filter(|n| text[*n] == 0x01);
            let data = signs.find_map(|n| look(n).filter(|l| l.is_data)?.picture);
            let format = look(start).map(|l| l.xml(&self.styles.ids));
            let control = data.and_then(|at| {
                form_control(
                    self.file.data.get(at as usize..)?,
                    &format.unwrap_or_default(),
                )
            });
            if let Some(control) = control {
                out.push((start, end + 1, control));
            }
        }
        out
    }

    /// What stands in a run: text, breaks, marks, pictures.
    fn contents(
        &mut self,
        from: usize,
        to: usize,
        look: &Characters,
        fields: &mut Vec<bool>,
        within: Within,
        is_end: &dyn Fn(usize) -> bool,
    ) -> String {
        let mut out = String::new();
        let mut text: Vec<u16> = Vec::new();
        let deleted = look.deleted.is_some();
        let flush = |text: &mut Vec<u16>, out: &mut String, fields: &[bool]| {
            if text.is_empty() {
                return;
            }
            let tag = match (fields.last(), deleted) {
                (Some(false), false) => "instrText",
                (Some(false), true) => "delInstrText",
                (_, true) => "delText",
                _ => "t",
            };
            let words = escape(&String::from_utf16_lossy(text));
            let _ = write!(out, "<w:{tag} xml:space=\"preserve\">{words}</w:{tag}>");
            text.clear();
        };
        for at in from..to {
            let c = self.file.text[at];
            if is_end(at) {
                continue;
            }
            if let Some(Mark::Footnote(id, true) | Mark::Endnote(id, true)) = self.marks.get(&at) {
                let id = *id;
                let tag = match self.marks[&at] {
                    Mark::Footnote(..) => "footnote",
                    _ => "endnote",
                };
                flush(&mut text, &mut out, fields);
                let _ = write!(
                    out,
                    "<w:{tag}Reference w:id=\"{id}\" w:customMarkFollows=\"1\"/>"
                );
            }
            let special: Option<String> = match c {
                0x01 if look.special && !look.is_data => {
                    let file = self.file;
                    look.picture.and_then(|n| in_line(file, n, self))
                }
                0x08 if look.special => self.object(at),
                0x02 if look.special => Some(match (self.marks.get(&at), within) {
                    (Some(Mark::Footnote(id, _)), _) => {
                        format!("<w:footnoteReference w:id=\"{id}\"/>")
                    }
                    (Some(Mark::Endnote(id, _)), _) => {
                        format!("<w:endnoteReference w:id=\"{id}\"/>")
                    }
                    (_, Within::Endnote) => "<w:endnoteRef/>".into(),
                    _ => "<w:footnoteRef/>".into(),
                }),
                0x05 if look.special => match self.marks.get(&at) {
                    Some(Mark::Comment(id)) => Some(format!("<w:commentReference w:id=\"{id}\"/>")),
                    _ => Some(String::new()),
                },
                0x00..=0x06 | 0x08 => Some(String::new()),
                0x07 => None,
                0x09 => Some("<w:tab/>".into()),
                0x0A | 0x0B | 0x0D => Some("<w:br/>".into()),
                0x0C => Some("<w:br w:type=\"page\"/>".into()),
                0x0E => Some("<w:br w:type=\"column\"/>".into()),
                0x13 => {
                    flush(&mut text, &mut out, fields);
                    fields.push(false);
                    Some("<w:fldChar w:fldCharType=\"begin\"/>".into())
                }
                0x14 => {
                    flush(&mut text, &mut out, fields);
                    if let Some(last) = fields.last_mut() {
                        *last = true;
                    }
                    Some("<w:fldChar w:fldCharType=\"separate\"/>".into())
                }
                0x15 => {
                    flush(&mut text, &mut out, fields);
                    fields.pop();
                    Some("<w:fldChar w:fldCharType=\"end\"/>".into())
                }
                0x1E => Some("<w:noBreakHyphen/>".into()),
                0x1F => Some("<w:softHyphen/>".into()),
                _ if look.symbol.is_some() && look.special => look.symbol.map(|(font, letter)| {
                    let font = self.fonts.get(usize::from(font));
                    format!(
                        "<w:sym w:font=\"{}\" w:char=\"{letter:04X}\"/>",
                        escape(font.map_or("Symbol", String::as_str))
                    )
                }),
                _ => None,
            };
            match special {
                Some(element) => {
                    flush(&mut text, &mut out, fields);
                    out.push_str(&element);
                }
                None if c >= 0x20 => text.push(c),
                None => {}
            }
        }
        flush(&mut text, &mut out, fields);
        out
    }

    fn object(&mut self, at: usize) -> Option<String> {
        let (table, part) = if self.in_header {
            (Table::HeaderObjects, Part::Headers)
        } else {
            (Table::Objects, Part::Body)
        };
        let at = at.checked_sub(self.file.part(part).0)?;
        let list = Places::read(self.file.list(table), 26);
        let drawings = std::mem::take(&mut self.drawings);
        let found = anchored(&drawings, &list, at, self.in_header, self);
        self.drawings = drawings;
        found
    }

    /// Notes or comments, each in an element of its own.
    fn notes(&mut self, table: Table, part: Part, tag: &str, within: Within) -> String {
        let places = Places::read(self.file.list(table), 0);
        let (first, last) = self.file.part(part);
        let mut out = String::new();
        let comments = Places::read(self.file.list(Table::CommentRefs), 30);
        let owners = self.owners();
        let dates = self.file.list(Table::CommentDates);
        for n in 0..places.len().saturating_sub(1) {
            let (from, to) = (first + places.at[n], first + places.at[n + 1]);
            if to > last || from >= to {
                continue;
            }
            let content = self.story(from, to, within);
            let id = if part == Part::Comments { n } else { n + 1 };
            let _ = write!(out, "<w:{tag} w:id=\"{id}\"");
            if part == Part::Comments {
                let b = comments.record(n);
                let owner = usize::from(u16_at(b, 20).unwrap_or(0));
                let owner = owners.get(owner).map_or("Unknown", String::as_str);
                let len = usize::from(u16_at(b, 0).unwrap_or(0)).min(9);
                let short = wide(b, 2, len).unwrap_or_default();
                let _ = write!(
                    out,
                    " w:author=\"{}\" w:initials=\"{}\"",
                    escape(owner),
                    escape(&short)
                );
                let known = dates.len() == 18 * comments.len();
                let at = known.then(|| date(u32_at(dates, n * 18)?)).flatten();
                if let Some(at) = at {
                    let _ = write!(out, " w:date=\"{at}\"");
                }
            }
            let _ = write!(out, ">{content}</w:{tag}>");
        }
        out
    }

    /// People who wrote comments.
    fn owners(&self) -> Vec<String> {
        let b = self.file.list(Table::CommentAuthors);
        let mut out = Vec::new();
        let mut at = 0;
        while let Some(len) = u16_at(b, at) {
            let len = usize::from(len);
            out.push(wide(b, at + 2, len).unwrap_or_default());
            at += 2 + len * 2;
        }
        out
    }
}

/// The control for a field of a form.
fn form_control(b: &[u8], format: &str) -> Option<String> {
    let mut at = usize::from(u16_at(b, 4)?) + 4;
    let about = u16_at(b, at)?;
    let is_list = about & 3 == 2;
    at += 6;
    let mut words = || {
        let len = usize::from(u16_at(b, at)?);
        let words = wide(b, at + 2, len)?;
        at += 4 + len * 2;
        Some((words, at))
    };
    let (name, after) = words()?;
    let usual = u16_at(b, after)?;
    let chosen = match about >> 2 & 0x1F {
        25 => usual,
        n => n,
    };
    let name = escape(&name);
    let start = format!("<w:sdt><w:sdtPr><w:alias w:val=\"{name}\"/><w:tag w:val=\"{name}\"/>");
    if !is_list {
        let sign = if chosen == 1 { '\u{2612}' } else { '\u{2610}' };
        return Some(format!(
            "{start}<w14:checkbox><w14:checked w14:val=\"{chosen}\"/>\
             <w14:checkedState w14:val=\"2612\" w14:font=\"MS Gothic\"/>\
             <w14:uncheckedState w14:val=\"2610\" w14:font=\"MS Gothic\"/></w14:checkbox>\
             </w:sdtPr><w:sdtContent><w:r><w:rPr>{format}</w:rPr><w:t>{sign}</w:t></w:r>\
             </w:sdtContent></w:sdt>"
        ));
    }
    // Format, help, words of the bar at the bottom and two macros
    let mut at = after + 2;
    for _ in 0..5 {
        at += 4 + usize::from(u16_at(b, at)?) * 2;
    }
    let count = usize::from(u16_at(b, at + 2)?).min(1000);
    at += 6;
    let mut items = Vec::new();
    for _ in 0..count {
        let len = usize::from(u16_at(b, at)?);
        items.push(escape(&wide(b, at + 2, len)?));
        at += 2 + len * 2;
    }
    let mut list = String::new();
    for i in &items {
        let _ = write!(list, "<w:listItem w:displayText=\"{i}\" w:value=\"{i}\"/>");
    }
    let shown = items.get(usize::from(chosen)).map_or("", String::as_str);
    Some(format!(
        "{start}<w:dropDownList>{list}</w:dropDownList></w:sdtPr><w:sdtContent><w:r>\
         <w:rPr>{format}</w:rPr><w:t xml:space=\"preserve\">{shown}</w:t></w:r></w:sdtContent></w:sdt>"
    ))
}

/// The package of a `.docx` file with everything that the `.doc` file says.
pub(super) fn package(file: &File<'_>) -> Result<Vec<u8>, IoError> {
    let mut reader = Reader::new(file);
    let mut parts: BTreeMap<String, String> = BTreeMap::new();
    let mut relations = String::new();
    let mut types = String::new();
    let mut add = |name: &str, kind: &str, id: &str, xml: String| {
        let _ = write!(
            relations,
            "<Relationship Id=\"{id}\" Type=\"{RELATIONS}/{kind}\" Target=\"{name}\"/>"
        );
        let about = if kind == "header" || kind == "footer" {
            kind
        } else {
            name.trim_end_matches(".xml")
        };
        let _ = write!(
            types,
            "<Override PartName=\"/word/{name}\" ContentType=\"application/vnd.openxmlformats-\
             officedocument.wordprocessingml.{about}+xml\"/>"
        );
        parts.insert(format!("word/{name}"), xml);
    };
    let (from, to) = file.part(Part::Body);
    let body = reader.story(from, to, Within::Body);
    let styles = format!("<w:styles {W}>{}</w:styles>", reader.styles.xml());
    add("styles.xml", "styles", "rIdStyles", styles);
    let numbering = reader.numberings.clone() + &lists(file, &reader.fonts);
    if !numbering.is_empty() {
        let xml = format!("<w:numbering {W}>{numbering}</w:numbering>");
        add("numbering.xml", "numbering", "rIdNumbering", xml);
    }
    let settings = format!("<w:settings {W}>{}</w:settings>", settings_xml(file));
    add("settings.xml", "settings", "rIdSettings", settings);
    let notes = [
        (
            Table::FootnoteText,
            Part::Footnotes,
            "footnote",
            Within::Footnote,
        ),
        (
            Table::EndnoteText,
            Part::Endnotes,
            "endnote",
            Within::Endnote,
        ),
        (Table::CommentText, Part::Comments, "comment", Within::Other),
    ];
    for (table, part, tag, within) in notes {
        let xml = reader.notes(table, part, tag, within);
        if !xml.is_empty() {
            let name = format!("{tag}s");
            let xml = format!("<w:{name} {W}>{xml}</w:{name}>");
            let id = format!("rId{name}");
            add(&format!("{name}.xml"), &name, &id, xml);
        }
    }
    reader.in_header = true;
    let count = sections(file).1.len();
    for n in 0..count * 6 {
        let Some((from, to)) = reader.margin_text(n / 6, n % 6) else {
            continue;
        };
        let kind = if matches!(n % 6, 0 | 1 | 4) {
            "header"
        } else {
            "footer"
        };
        // The last paragraph mark only ends the story.
        let to = if to - from > 1 { to - 1 } else { to };
        let short = if kind == "header" { "hdr" } else { "ftr" };
        let xml = reader.story(from, to, Within::Other);
        let xml = format!("<w:{short} {W}>{xml}</w:{short}>");
        add(
            &format!("{kind}{n}.xml"),
            kind,
            &format!("rIdMargin{n}"),
            xml,
        );
    }
    let body = format!("<w:document {W}><w:body>{body}</w:body></w:document>");
    parts.insert("word/document.xml".into(), body);
    let mut pictures = String::new();
    let mut endings = BTreeSet::new();
    for (n, picture) in reader.pictures.iter().enumerate() {
        endings.insert(picture.ending);
        let _ = write!(
            pictures,
            "<Relationship Id=\"rIdImage{n}\" Type=\"{RELATIONS}/image\" \
             Target=\"media/image{n}.{}\"/>",
            picture.ending
        );
    }
    let list = |inside: &str| {
        format!(
            "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
             {inside}</Relationships>"
        )
    };
    let with_pictures: Vec<String> = parts
        .keys()
        .filter(|name| !name.ends_with("document.xml"))
        .filter_map(|name| name.strip_prefix("word/"))
        .map(|name| format!("word/_rels/{name}.rels"))
        .collect();
    if !reader.pictures.is_empty() {
        for name in with_pictures {
            parts.insert(name, list(&pictures));
        }
    }
    relations.push_str(&pictures);
    parts.insert("word/_rels/document.xml.rels".into(), list(&relations));
    parts.insert(
        "_rels/.rels".into(),
        list(&format!(
            "<Relationship Id=\"rId1\" Type=\"{RELATIONS}/officeDocument\" \
             Target=\"word/document.xml\"/>"
        )),
    );
    for ending in endings {
        let _ = write!(
            types,
            "<Default Extension=\"{ending}\" ContentType=\"image/{ending}\"/>"
        );
    }
    parts.insert(
        "[Content_Types].xml".into(),
        format!(
            "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
             <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.\
             relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/>\
             <Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.\
             openxmlformats-officedocument.wordprocessingml.document.main+xml\"/>{types}</Types>"
        ),
    );
    write_zip(&parts, &reader.pictures).map_err(|why| IoError::Format(why.to_string()))
}

fn write_zip(
    parts: &BTreeMap<String, String>,
    pictures: &[Picture],
) -> zip::result::ZipResult<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, xml) in parts {
        zip.start_file(name.as_str(), options)?;
        zip.write_all(b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>")?;
        zip.write_all(xml.as_bytes())?;
    }
    for (n, picture) in pictures.iter().enumerate() {
        zip.start_file(format!("word/media/image{n}.{}", picture.ending), options)?;
        zip.write_all(&picture.bytes)?;
    }
    Ok(zip.finish()?.into_inner())
}
