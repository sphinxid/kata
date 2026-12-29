//! Table of contents, table of figures and index: ordinary paragraphs that are written anew from
//! the headings, captions and marked words whenever fields are updated.

use std::collections::BTreeMap;

use kata_model::{
    Block, BookmarkSpan, ContentsLine, DocOp, DocPos, Document, HyperlinkSpan, InlineKind,
    Paragraph, ParagraphProps, Run, RunProps, StyleDef, StyleKind, TabAlignment, TabLeader,
    TabStop, ToggleProp, Transaction, format_number,
};
use kata_primitives::{HalfPt, NodeId, Twip};

use crate::controller::AppController;

/// Levels a new table of contents shows, as in Word.
const LEVELS: u8 = 3;
const NOTHING_FOUND: &str = "No table of contents entries found.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum List {
    Headings { levels: u8 },
    Captions { label: String },
    Index,
}

/// One line of a list before it has page numbers.
struct Line {
    style: String,
    text: String,
    /// Paragraphs whose pages are shown. The list links to the only one.
    places: Vec<NodeId>,
}

/// The word of an index mark such as `XE "word"`.
fn index_word(code: &str) -> Option<&str> {
    let rest = code.trim().strip_prefix("XE")?.trim_start();
    let word = rest.strip_prefix('"')?.split('"').next()?;
    Some(word.trim()).filter(|w| !w.is_empty())
}

/// Whether the paragraph is a caption with this label, such as "Figure".
fn has_label(p: &Paragraph, label: &str) -> bool {
    p.runs.iter().any(|r| {
        matches!(&r.content, InlineKind::Field { code, .. } if {
            let mut words = code.split_whitespace();
            words.next().is_some_and(|w| w.eq_ignore_ascii_case("SEQ"))
                && words.next().is_some_and(|w| w.trim_matches('"').eq_ignore_ascii_case(label))
        })
    })
}

/// Paragraphs of the text in reading order, with those in tables.
fn body_paragraphs(doc: &Document) -> Vec<NodeId> {
    fn walk(doc: &Document, blocks: &[Block], out: &mut Vec<NodeId>) {
        for block in blocks {
            match block {
                Block::Paragraph(id) => out.push(*id),
                Block::Table(id) => {
                    let table = doc.tables.get(id);
                    let cells = table.iter().flat_map(|t| &t.rows).flat_map(|r| &r.cells);
                    for cell in cells {
                        walk(doc, &cell.blocks, out);
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    for section in &doc.sections {
        walk(doc, &section.blocks, &mut out);
    }
    out
}

fn lines_of(doc: &Document, list: &List) -> Vec<Line> {
    let mut out = Vec::new();
    let mut words: BTreeMap<String, (String, Vec<NodeId>)> = BTreeMap::new();
    for para in body_paragraphs(doc) {
        let Some(p) = doc.paragraph(para) else {
            continue;
        };
        if doc.contents_line(p).is_some() {
            continue;
        }
        let text = || {
            let text = p.visible_text();
            text.split_whitespace().collect::<Vec<_>>().join(" ")
        };
        let style = match list {
            List::Headings { levels } => {
                let level = doc.heading_level(p).filter(|l| l <= levels);
                level.map(|l| format!("TOC{l}"))
            }
            List::Captions { label } => has_label(p, label).then(|| "TableofFigures".into()),
            List::Index => {
                for run in &p.runs {
                    if let InlineKind::Field { code, .. } = &run.content
                        && let Some(word) = index_word(code)
                    {
                        let entry = words.entry(word.to_lowercase());
                        let entry = entry.or_insert_with(|| (word.to_string(), Vec::new()));
                        entry.1.push(para);
                    }
                }
                None
            }
        };
        if let Some(style) = style.filter(|_| !text().is_empty()) {
            out.push(Line {
                style,
                text: text(),
                places: vec![para],
            });
        }
    }
    out.extend(words.into_values().map(|(text, places)| Line {
        style: "Index1".into(),
        text,
        places,
    }));
    out
}

/// The styles Word uses for these lists.
fn style(id: &str) -> StyleDef {
    let level = id.strip_prefix("TOC").and_then(|l| l.parse::<i32>().ok());
    let name = match (id, level) {
        ("TOCHeading", _) => "TOC Heading".to_string(),
        ("TableofFigures", _) => "table of figures".to_string(),
        (_, Some(level)) => format!("toc {level}"),
        _ => "index 1".to_string(),
    };
    let is_title = id == "TOCHeading";
    let indent = level.map(|l| Twip(220 * (l - 1))).filter(|i| i.0 > 0);
    StyleDef {
        id: id.to_string(),
        name,
        kind: StyleKind::Paragraph,
        based_on: Some("Normal".into()),
        next: Some("Normal".into()),
        linked_style: None,
        is_default: false,
        ppr: ParagraphProps {
            space_before: is_title.then_some(Twip(240)),
            space_after: Some(Twip(if level.is_some() || is_title { 100 } else { 0 })),
            keep_next: is_title.then_some(true),
            indent_left: indent,
            ..ParagraphProps::default()
        },
        rpr: if is_title {
            RunProps {
                size: Some(HalfPt(32)),
                bold: ToggleProp::ToggleOn,
                ..RunProps::default()
            }
        } else {
            RunProps::default()
        },
    }
}

/// Where the text of a paragraph starts, behind page breaks and the like.
fn text_start(p: &Paragraph) -> usize {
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
struct Group {
    section_idx: usize,
    from: usize,
    paras: Vec<NodeId>,
    list: List,
}

fn groups(doc: &Document) -> Vec<Group> {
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
            if open.is_none_or(|before| !before.same_list(kind)) {
                let first_word = p.visible_text();
                let first_word = first_word.split_whitespace().next().unwrap_or("Figure");
                out.push(Group {
                    section_idx,
                    from: at,
                    paras: Vec::new(),
                    list: match kind {
                        ContentsLine::Caption => List::Captions {
                            label: first_word.to_string(),
                        },
                        ContentsLine::Index => List::Index,
                        _ => List::Headings { levels: LEVELS },
                    },
                });
            }
            open = Some(kind);
            if let Some(group) = out.last_mut() {
                group.paras.push(p.id);
                if let (List::Headings { levels }, ContentsLine::Heading(level)) =
                    (&mut group.list, kind)
                {
                    *levels = level.max(*levels);
                }
            }
        }
    }
    out
}

impl AppController {
    /// The number shown on the page where a paragraph starts.
    pub(super) fn page_label(&self, para: NodeId) -> String {
        let start = self.doc.paragraph(para).map_or(0, text_start);
        let place = self.layout.caret_rect_on(DocPos::body(para, start), None);
        let page = place.and_then(|(index, _)| self.layout.pages.get(index));
        page.map_or_else(
            || "1".to_string(),
            |page| {
                let section = self.doc.sections.get(page.section_idx);
                let format = section.map(|s| s.props.page_number_format);
                format_number(page.page_number, format.unwrap_or_default())
            },
        )
    }

    /// Lines of a list as paragraphs, with the operations for the bookmarks they lead to.
    fn build_list(
        &mut self,
        doc: &Document,
        list: &List,
        section_idx: usize,
        bookmarks: &mut BTreeMap<NodeId, BookmarkSpan>,
    ) -> Vec<Paragraph> {
        let width = doc
            .sections
            .get(section_idx)
            .map(|s| s.props.content_width());
        let mut lines = lines_of(doc, list);
        let nothing = lines.is_empty();
        if nothing {
            lines.push(Line {
                style: match list {
                    List::Headings { .. } => "TOC1",
                    List::Captions { .. } => "TableofFigures",
                    List::Index => "Index1",
                }
                .into(),
                text: NOTHING_FOUND.into(),
                places: Vec::new(),
            });
        }
        let mut out = Vec::new();
        for line in lines {
            let mut runs = vec![Run::text(&line.text, RunProps::default())];
            let mut target = None;
            for (i, place) in line.places.iter().enumerate() {
                if !bookmarks.contains_key(place) {
                    let known = doc
                        .bookmarks
                        .values()
                        .find(|b| b.start_para == *place && b.name.starts_with("_Toc"));
                    let taken = doc.bookmarks.keys().next_back().copied().unwrap_or(0);
                    let next = u32::try_from(bookmarks.len()).unwrap_or(0) + taken + 1;
                    let heading = doc.paragraph(*place);
                    let start = heading.map_or(0, text_start);
                    let len = heading.map_or(0, Paragraph::logical_len);
                    let new = || BookmarkSpan {
                        id: next,
                        name: format!("_Toc{:09}", place.0),
                        start_para: *place,
                        start_offset: start,
                        end_para: *place,
                        end_offset: len,
                    };
                    bookmarks.insert(*place, known.cloned().unwrap_or_else(new));
                }
                let name = bookmarks[place].name.clone();
                runs.push(match (list, i) {
                    (List::Index, _) => Run::text(", ", RunProps::default()),
                    _ => Run {
                        content: InlineKind::Tab,
                        ..Run::text("", RunProps::default())
                    },
                });
                runs.push(Run {
                    content: InlineKind::Field {
                        code: format!("PAGEREF {name} \\h"),
                        cached_result: self.page_label(*place),
                    },
                    ..Run::text("", RunProps::default())
                });
                target = Some(name);
            }
            let is_linked = !matches!(list, List::Index);
            let mut paragraph = Paragraph {
                id: self.doc.alloc_node_id(),
                props: ParagraphProps {
                    style_id: Some(line.style),
                    tabs: width
                        .filter(|_| is_linked)
                        .map(|position| TabStop {
                            position,
                            alignment: TabAlignment::Right,
                            leader: TabLeader::Dot,
                        })
                        .into_iter()
                        .collect(),
                    ..ParagraphProps::default()
                },
                runs,
                hyperlinks: Vec::new(),
                passthrough: None,
            };
            if let Some(name) = target.filter(|_| is_linked) {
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

    /// Operations for new styles and bookmarks that the paragraphs need.
    fn support_ops(&self, used: &[Paragraph], marks: BTreeMap<NodeId, BookmarkSpan>) -> Vec<DocOp> {
        let mut ops = Vec::new();
        let mut styles: Vec<&str> = used
            .iter()
            .filter_map(|p| p.props.style_id.as_deref())
            .collect();
        styles.sort_unstable();
        styles.dedup();
        for id in styles {
            if !self.doc.styles.styles.contains_key(id) {
                ops.push(DocOp::UpsertStyle { style: style(id) });
            }
        }
        for bookmark in marks.into_values() {
            if !self.doc.bookmarks.contains_key(&bookmark.id) {
                ops.push(DocOp::UpsertBookmark { bookmark });
            }
        }
        ops
    }

    /// Commits edits that move text to other pages, so that the page numbers in them are right.
    pub(crate) fn commit_with_pages(&mut self, label: &str, mut ops: Vec<DocOp>) {
        // One more round than needed for a list that itself takes up pages
        for _ in 0..3 {
            self.commit_tx(Transaction::new(label, ops.clone()).untracked());
            let mut changed = false;
            for op in &mut ops {
                let (DocOp::InsertParagraph {
                    paragraph: Paragraph { runs, .. },
                    ..
                }
                | DocOp::ReplaceRuns { runs, .. }) = op
                else {
                    continue;
                };
                for run in runs {
                    let InlineKind::Field {
                        code,
                        cached_result,
                    } = &mut run.content
                    else {
                        continue;
                    };
                    let mut words = code.split_whitespace();
                    let is_page = words
                        .next()
                        .is_some_and(|w| w.eq_ignore_ascii_case("PAGEREF"));
                    let name = words.next().filter(|_| is_page);
                    let mark = name.and_then(|n| self.doc.bookmarks.values().find(|b| b.name == n));
                    if let Some(mark) = mark {
                        let page = self.page_label(mark.start_para);
                        changed |= *cached_result != page;
                        *cached_result = page;
                    }
                }
            }
            if !changed || !matches!(self.doc.undo(), Ok(true)) {
                return;
            }
            self.relayout();
        }
        self.commit_tx(Transaction::new(label, ops).untracked());
    }

    /// Puts a list in front of the paragraph at the cursor.
    pub(super) fn insert_list(&mut self, list: &List, title: Option<&str>) {
        let head = self.doc.selection.head;
        let (section_idx, block_idx) = self.block_location(head.paragraph).unwrap_or((0, 0));
        let doc = self.doc.clone();
        let mut bookmarks = BTreeMap::new();
        let mut paragraphs = self.build_list(&doc, list, section_idx, &mut bookmarks);
        if let Some(title) = title {
            paragraphs.insert(
                0,
                Paragraph {
                    id: self.doc.alloc_node_id(),
                    props: ParagraphProps {
                        style_id: Some("TOCHeading".into()),
                        ..ParagraphProps::default()
                    },
                    runs: vec![Run::text(title, RunProps::default())],
                    hyperlinks: Vec::new(),
                    passthrough: None,
                },
            );
        }
        let mut ops = self.support_ops(&paragraphs, bookmarks);
        let inserts = paragraphs.into_iter().enumerate();
        ops.extend(inserts.map(|(i, paragraph)| DocOp::InsertParagraph {
            section_idx,
            block_idx: block_idx + i,
            paragraph,
        }));
        self.commit_with_pages("Insert Table", ops);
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
        let shown = |p: &Paragraph| (p.props.style_id.clone(), p.visible_text());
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

    /// Hides the selected text as an entry for the index behind it.
    pub(super) fn mark_index_entry(&mut self) {
        if self.doc.selection.is_collapsed() {
            self.select_around(super::text::Unit::Word);
        }
        let sel = self.doc.selection;
        let ids = self.doc.all_editable_paragraph_ids();
        let key = |p: DocPos| {
            let i = ids.iter().position(|id| *id == p.paragraph);
            (i, p.byte_offset)
        };
        let (start, end) = if key(sel.anchor) <= key(sel.head) {
            (sel.anchor, sel.head)
        } else {
            (sel.head, sel.anchor)
        };
        let word = self.doc.paragraph(start.paragraph).map(|p| {
            let to = if end.paragraph == start.paragraph {
                end.byte_offset
            } else {
                p.logical_len()
            };
            p.plain_text()
                .get(start.byte_offset..to)
                .unwrap_or("")
                .replace('"', "")
        });
        let Some(word) = word.map(|w| w.trim().to_string()).filter(|w| !w.is_empty()) else {
            self.say("Select the words for the index first");
            return;
        };
        self.doc.selection = kata_model::Selection::caret(end);
        self.insert_inline(
            "Mark Index Entry",
            InlineKind::Field {
                code: format!("XE \"{word}\""),
                cached_result: String::new(),
            },
        );
        self.say(format!("\"{word}\" will be in the index"));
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
            let mark = self.doc.bookmarks.values().find(|b| b.name == name);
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
        let program = if cfg!(target_os = "macos") {
            "open"
        } else if cfg!(windows) {
            "explorer"
        } else {
            "xdg-open"
        };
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
