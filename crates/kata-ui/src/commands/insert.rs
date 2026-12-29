//! Things put into the document: breaks, headers, notes, fields, dates and other files.

use std::collections::BTreeMap;

use kata_model::{
    Block, ContentsLine, DocOp, DocPos, Document, HeaderFooterStory, InlineKind, NoteStory,
    Paragraph, ParagraphProps, RevisionKind, Run, RunProps, SectionBreakType, SectionProps,
    Selection, Table, Transaction,
};
use kata_primitives::{Color, NodeId, RectTwip};

use super::contents::List;
use crate::controller::{AppController, RibbonTab};

/// Names people type for a page colour.
const COLOR_NAMES: [(&str, Color); 9] = [
    ("white", Color::WHITE),
    ("cream", Color::rgb(0xFF, 0xF8, 0xE1)),
    ("yellow", Color::rgb(0xFF, 0xF9, 0xC4)),
    ("blue", Color::rgb(0xBB, 0xDE, 0xFB)),
    ("green", Color::rgb(0xC8, 0xE6, 0xC9)),
    ("pink", Color::rgb(0xF8, 0xBB, 0xD0)),
    ("grey", Color::rgb(0xE0, 0xE0, 0xE0)),
    ("gray", Color::rgb(0xE0, 0xE0, 0xE0)),
    ("black", Color::BLACK),
];

pub(crate) fn today() -> String {
    chrono::Local::now().format("%-d %B %Y").to_string()
}

fn is_toc(run: &Run) -> bool {
    matches!(&run.content, InlineKind::Field { code, .. }
        if code.trim_start().to_ascii_uppercase().starts_with("TOC") && !code.contains("\\c"))
}

/// The slot of a section that a page of it uses for its header or footer.
fn slot(props: &mut SectionProps, is_header: bool, kind: SlotKind) -> &mut Option<u32> {
    match (is_header, kind) {
        (true, SlotKind::Default) => &mut props.header_default,
        (true, SlotKind::First) => &mut props.header_first,
        (true, SlotKind::Even) => &mut props.header_even,
        (false, SlotKind::Default) => &mut props.footer_default,
        (false, SlotKind::First) => &mut props.footer_first,
        (false, SlotKind::Even) => &mut props.footer_even,
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum SlotKind {
    Default,
    First,
    Even,
}

const SLOTS: [SlotKind; 3] = [SlotKind::Default, SlotKind::First, SlotKind::Even];

impl AppController {
    // --- Sections ---

    /// The section the cursor is in; for a header, the one of the page it is shown on.
    pub fn current_section(&self) -> usize {
        if let Some(page) = self.margin_page.and_then(|i| self.layout.pages.get(i)) {
            return page.section_idx.min(self.doc.sections.len() - 1);
        }
        let para = self.doc.selection.head.paragraph;
        self.block_location(para).map_or(0, |(section, _)| section)
    }

    /// Where the paragraph, or the outermost table around it, is.
    pub(crate) fn block_location(&self, para: NodeId) -> Option<(usize, usize)> {
        let direct = self.doc.find_paragraph_location(para);
        if direct.is_some() {
            return direct;
        }
        let (mut table, ..) = self.find_containing_table(para)?;
        loop {
            if let Some(place) = self.doc.find_table_location(table) {
                return Some(place);
            }
            let outer = self.doc.tables.values().find(|t| {
                let mut cells = t.rows.iter().flat_map(|r| &r.cells);
                cells.any(|c| c.blocks.contains(&Block::Table(table)))
            })?;
            table = outer.id;
        }
    }

    pub(crate) fn edit_section(&mut self, label: &str, edit: impl FnOnce(&mut SectionProps)) {
        let section_idx = self.current_section();
        let mut props = self.doc.sections[section_idx].props.clone();
        edit(&mut props);
        if props != self.doc.sections[section_idx].props {
            let op = DocOp::SetSectionProps { section_idx, props };
            self.commit_tx(Transaction::new(label, vec![op]));
        }
    }

    /// For what Word sets for the whole document.
    pub(crate) fn edit_all_sections(&mut self, label: &str, edit: impl Fn(&mut SectionProps)) {
        let ops: Vec<DocOp> = self
            .doc
            .sections
            .iter()
            .enumerate()
            .filter_map(|(section_idx, section)| {
                let mut props = section.props.clone();
                edit(&mut props);
                (props != section.props).then_some(DocOp::SetSectionProps { section_idx, props })
            })
            .collect();
        if !ops.is_empty() {
            self.commit_tx(Transaction::new(label, ops));
        }
    }

    pub(super) fn insert_section_break(&mut self, kind: SectionBreakType) {
        let head = self.doc.selection.head;
        let Some((section_idx, block_idx)) = self.doc.find_paragraph_location(head.paragraph)
        else {
            self.say("A section break needs a place outside tables, notes and headers");
            return;
        };
        let mut new_section_props = self.doc.sections[section_idx].props.clone();
        new_section_props.break_type = kind;
        new_section_props.page_number_start = None;
        let mut ops = Vec::new();
        let mut after = head;
        let block_idx = if head.byte_offset == 0 && block_idx > 0 {
            block_idx
        } else {
            let new_id = self.doc.alloc_node_id();
            ops.push(DocOp::SplitParagraph {
                para: head.paragraph,
                offset: head.byte_offset,
                new_id,
                apply_next_style: false,
            });
            after = DocPos::body(new_id, 0);
            block_idx + 1
        };
        let fallback_para_id = self.doc.alloc_node_id();
        ops.push(DocOp::InsertSectionBreak {
            section_idx,
            block_idx,
            new_section_props,
            fallback_para_id,
        });
        let sel = self.doc.selection;
        let tx = Transaction::new("Section Break", ops);
        self.commit_tx(tx.with_selections(sel, Selection::caret(after)));
    }

    /// Joins this section with the next one, whose page settings then apply to both.
    pub(super) fn remove_section_break(&mut self) {
        let here = self.current_section();
        let last = self.doc.sections.len() - 1;
        if last == 0 {
            self.say("The document has no section break");
            return;
        }
        // In the last section, the break above it is meant.
        let section_idx = here.min(last - 1);
        let mut props = self.doc.sections[section_idx + 1].props.clone();
        props.break_type = self.doc.sections[section_idx].props.break_type;
        self.commit_tx(Transaction::new(
            "Remove Section Break",
            vec![
                DocOp::SetSectionProps { section_idx, props },
                DocOp::MergeSectionWithNext { section_idx },
            ],
        ));
    }

    pub(super) fn set_page_color(&mut self, color: Option<Color>) {
        if self.doc.settings.page_color != color {
            let op = DocOp::SetPageColor { color };
            self.commit_tx(Transaction::new("Page Colour", vec![op]));
        }
    }

    pub(super) fn answer_page_color(&mut self, text: &str) -> bool {
        let name = text.to_ascii_lowercase();
        if name == "none" {
            self.set_page_color(None);
            return true;
        }
        let named = COLOR_NAMES
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, c)| *c);
        let color = named.or_else(|| Color::from_hex(name.trim_start_matches('#')));
        if color.is_some() {
            self.set_page_color(color);
        }
        color.is_some()
    }

    // --- Text ---

    pub(super) fn insert_text(&mut self, text: &str) {
        self.insert_text_at_selection(text, 0, false);
    }

    /// Puts something that is not text at the cursor, in place of the selection.
    pub(crate) fn insert_inline(&mut self, label: &str, item: InlineKind) {
        let sel = self.doc.selection;
        let (mut ops, para, offset) = self.delete_selection_ops(sel);
        let props = self
            .doc
            .paragraph(para)
            .map(|p| p.run_props_at(offset))
            .unwrap_or_default();
        let after = DocPos::body(para, offset + item.logical_len());
        ops.push(DocOp::InsertInline {
            para,
            offset,
            item,
            props,
        });
        let tx = Transaction::new(label, ops);
        self.commit_tx(tx.with_selections(sel, Selection::caret(after)));
    }

    pub(crate) fn insert_date(&mut self) {
        self.insert_text(&today());
    }

    /// What follows the break is a paragraph of its own, as in Word, so that formatting one page
    /// leaves the other alone.
    pub(crate) fn insert_page_break(&mut self) {
        let sel = self.doc.selection;
        let (mut ops, para, offset) = self.delete_selection_ops(sel);
        let props = self.doc.paragraph(para).map(|p| p.run_props_at(offset));
        ops.push(DocOp::InsertInline {
            para,
            offset,
            item: InlineKind::PageBreak,
            props: props.unwrap_or_default(),
        });
        let mut next = DocPos::body(para, offset + 1);
        if self.block_location(para).is_some() {
            let new_id = self.doc.alloc_node_id();
            ops.push(DocOp::SplitParagraph {
                para,
                offset: offset + 1,
                new_id,
                apply_next_style: false,
            });
            next = DocPos::body(new_id, 0);
        }
        let tx = Transaction::new("Insert Page Break", ops);
        self.commit_tx(tx.with_selections(sel, Selection::caret(next)));
    }

    pub(super) fn insert_blank_page(&mut self) {
        self.insert_page_break();
        let sel = self.doc.selection;
        self.insert_page_break();
        // The cursor goes to the new page.
        self.doc.selection = sel;
        self.ensure_caret_visible();
    }

    pub(super) fn insert_cover_page(&mut self) {
        let mut paragraph = |text: &str, style: &str, space: i32| {
            let props = ParagraphProps {
                style_id: Some(style.into()),
                space_before: Some(kata_primitives::Twip(space)),
                alignment: Some(kata_model::Alignment::Center),
                ..ParagraphProps::default()
            };
            Paragraph::with_text(self.doc.alloc_node_id(), text, props)
        };
        let title = paragraph("Document title", "Title", 4000);
        let subtitle = paragraph("Subtitle", "Normal", 240);
        let mut date = paragraph(&today(), "Normal", 240);
        date.runs.push(Run {
            content: InlineKind::PageBreak,
            ..Run::text("", RunProps::default())
        });
        let sel = Selection {
            anchor: DocPos::body(title.id, 0),
            head: DocPos::body(title.id, title.logical_len()),
        };
        let ops = [title, subtitle, date]
            .into_iter()
            .enumerate()
            .map(|(block_idx, paragraph)| DocOp::InsertParagraph {
                section_idx: 0,
                block_idx,
                paragraph,
            })
            .collect();
        let tx = Transaction::new("Cover Page", ops);
        self.commit_tx(tx.with_selections(self.doc.selection, sel));
    }

    pub(super) fn remove_link(&mut self) {
        let sel = self.doc.selection;
        let head = sel.head;
        let (lo, hi) = if sel.anchor.paragraph == head.paragraph {
            let (a, b) = (sel.anchor.byte_offset, head.byte_offset);
            (a.min(b), a.max(b))
        } else {
            (head.byte_offset, head.byte_offset)
        };
        let Some(p) = self.doc.paragraph(head.paragraph) else {
            return;
        };
        let mut ops = Vec::new();
        for link in &p.hyperlinks {
            if link.start_offset <= hi && link.end_offset >= lo {
                ops.push(DocOp::RemoveHyperlink {
                    para: p.id,
                    id: link.id,
                });
                ops.push(DocOp::ClearDirectRunFormat {
                    para: p.id,
                    start: link.start_offset,
                    end: link.end_offset,
                });
            }
        }
        if ops.is_empty() {
            self.say("There is no link or field at the cursor");
        } else {
            self.commit_tx(Transaction::new("Remove Link", ops));
        }
    }

    // --- Headers and footers ---

    /// Where the caret is drawn. A header shows on many pages, but is edited on one.
    pub fn caret_place(&self, pos: DocPos) -> Option<(usize, RectTwip)> {
        let on_page = self
            .margin_page
            .filter(|_| self.is_margin_text(pos.paragraph));
        self.layout
            .caret_rect_on(pos, on_page)
            .or_else(|| self.layout.caret_rect(pos))
    }

    pub(crate) fn is_margin_text(&self, para: NodeId) -> bool {
        let stories = self.doc.headers.values().chain(self.doc.footers.values());
        stories
            .flat_map(|s| &s.blocks)
            .any(|b| *b == Block::Paragraph(para))
    }

    fn slot_on_page(&self, page: usize) -> SlotKind {
        let Some(shown) = self.layout.pages.get(page) else {
            return SlotKind::Default;
        };
        let props = &self.doc.sections[shown.section_idx].props;
        let opens_section = page
            .checked_sub(1)
            .and_then(|i| self.layout.pages.get(i))
            .is_none_or(|before| before.section_idx != shown.section_idx);
        if props.different_first_page && opens_section {
            SlotKind::First
        } else if props.different_odd_even && shown.page_number.is_multiple_of(2) {
            SlotKind::Even
        } else {
            SlotKind::Default
        }
    }

    /// Goes to the header or footer of the page the cursor is on, adding one if needed.
    pub(crate) fn edit_margin_text(&mut self, is_header: bool) {
        let head = self.doc.selection.head;
        let page = self.caret_place(head).map_or(0, |(page, _)| page);
        self.edit_margin_text_on(page, is_header);
    }

    pub(crate) fn edit_margin_text_on(&mut self, page: usize, is_header: bool) {
        let kind = self.slot_on_page(page);
        let section = self.layout.pages.get(page).map_or(0, |p| p.section_idx);
        let mut props = self.doc.sections[section].props.clone();
        let known = |doc: &Document, id: u32| {
            let stories = if is_header {
                &doc.headers
            } else {
                &doc.footers
            };
            stories.get(&id).and_then(|s| {
                s.blocks.iter().find_map(|b| match b {
                    Block::Paragraph(id) => Some(*id),
                    Block::Table(_) => None,
                })
            })
        };
        let existing = slot(&mut props, is_header, kind).and_then(|id| known(&self.doc, id));
        let para = existing.unwrap_or_else(|| self.add_margin_text(is_header, kind));
        self.editing_header_footer = true;
        self.margin_page = Some(page);
        self.active_tab = RibbonTab::HeaderFooter;
        self.pending_run_props = None;
        let end = self.doc.paragraph(para).map_or(0, Paragraph::logical_len);
        self.doc.selection = Selection::caret(DocPos::body(para, end));
        self.ensure_caret_visible();
    }

    /// The position in the header or footer of a page nearest to a point in its margin.
    pub(crate) fn margin_text_at(
        &self,
        page: usize,
        point: kata_primitives::PointTwip,
    ) -> Option<DocPos> {
        let middle = self.layout.pages.get(page)?.height.0 / 2;
        let pos = self.layout.hit_test_margins(page, point)?;
        let (_, caret) = self.layout.caret_rect_on(pos, Some(page))?;
        ((caret.y.0 < middle) == (point.y.0 < middle)).then_some(pos)
    }

    /// After a page got a different header: goes to the one it shows now.
    pub(crate) fn follow_margin_text(&mut self) {
        if let Some(page) = self.margin_page {
            let head = self.doc.selection.head.paragraph;
            let is_footer = self
                .doc
                .footers
                .values()
                .any(|f| f.blocks.contains(&Block::Paragraph(head)));
            self.edit_margin_text_on(page, !is_footer);
        }
    }

    /// Adds an empty header or footer to every section without one.
    fn add_margin_text(&mut self, is_header: bool, kind: SlotKind) -> NodeId {
        let para = self.doc.alloc_node_id();
        let ids = self.doc.headers.keys().chain(self.doc.footers.keys());
        let id = ids.max().map_or(1, |last| last + 1);
        let story = HeaderFooterStory {
            id,
            blocks: vec![Block::Paragraph(para)],
        };
        let owned_paragraphs = vec![Paragraph::new(para, ParagraphProps::default())];
        let mut ops = vec![if is_header {
            DocOp::UpsertHeader {
                story,
                owned_paragraphs,
            }
        } else {
            DocOp::UpsertFooter {
                story,
                owned_paragraphs,
            }
        }];
        for (section_idx, section) in self.doc.sections.iter().enumerate() {
            let mut props = section.props.clone();
            let place = slot(&mut props, is_header, kind);
            if place.is_none() {
                *place = Some(id);
                ops.push(DocOp::SetSectionProps { section_idx, props });
            }
        }
        let label = if is_header {
            "Add Header"
        } else {
            "Add Footer"
        };
        self.commit_tx(Transaction::new(label, ops));
        para
    }

    /// Back from a header, footer or note to the text.
    pub(crate) fn close_margin_text(&mut self) {
        self.editing_header_footer = false;
        let page = self.margin_page.take();
        if self.active_tab == RibbonTab::HeaderFooter {
            self.active_tab = RibbonTab::Home;
        }
        if self.is_margin_text(self.doc.selection.head.paragraph) {
            let line = page
                .and_then(|i| self.layout.pages.get(i))
                .and_then(|p| p.body_lines().next())
                .map(|l| DocPos::body(l.line.para_id, l.line.byte_start));
            let pos = line.unwrap_or(DocPos::body(self.doc.first_paragraph_id(), 0));
            self.doc.selection = Selection::caret(pos);
        }
    }

    pub(super) fn remove_margin_text(&mut self, is_header: bool) {
        let mut here = self.doc.sections[self.current_section()].props.clone();
        let ids: Vec<u32> = SLOTS
            .iter()
            .filter_map(|kind| *slot(&mut here, is_header, *kind))
            .collect();
        if ids.is_empty() {
            let name = if is_header { "header" } else { "footer" };
            self.say(format!("This section has no {name}"));
            return;
        }
        self.close_margin_text();
        let mut ops = Vec::new();
        for (section_idx, section) in self.doc.sections.iter().enumerate() {
            let mut props = section.props.clone();
            for kind in SLOTS {
                let place = slot(&mut props, is_header, kind);
                if place.is_some_and(|id| ids.contains(&id)) {
                    *place = None;
                }
            }
            if props != section.props {
                ops.push(DocOp::SetSectionProps { section_idx, props });
            }
        }
        for id in ids {
            ops.push(if is_header {
                DocOp::RemoveHeader { id }
            } else {
                DocOp::RemoveFooter { id }
            });
        }
        let label = if is_header {
            "Remove Header"
        } else {
            "Remove Footer"
        };
        self.commit_tx(Transaction::new(label, ops));
    }

    pub(super) fn toggle_link_to_previous(&mut self) {
        let section_idx = self.current_section();
        let Some(before) = section_idx.checked_sub(1) else {
            self.say("The first section has no section before it");
            return;
        };
        let mut previous = self.doc.sections[before].props.clone();
        let mut props = self.doc.sections[section_idx].props.clone();
        let old = props.clone();
        let mut ops = Vec::new();
        for is_header in [true, false] {
            for kind in SLOTS {
                *slot(&mut props, is_header, kind) = *slot(&mut previous, is_header, kind);
            }
        }
        let was_linked = props == old;
        if was_linked {
            // Copies of its own, which can then differ.
            let ids = self.doc.headers.keys().chain(self.doc.footers.keys());
            let mut next = ids.max().map_or(1, |last| last + 1);
            for is_header in [true, false] {
                for kind in SLOTS {
                    let place = slot(&mut props, is_header, kind);
                    let Some(id) = *place else { continue };
                    let stories = if is_header {
                        &self.doc.headers
                    } else {
                        &self.doc.footers
                    };
                    let Some(story) = stories.get(&id).cloned() else {
                        continue;
                    };
                    let mut blocks = Vec::new();
                    let mut owned_paragraphs = Vec::new();
                    for block in story.blocks {
                        if let Block::Paragraph(p) = block
                            && let Some(mut p) = self.doc.paragraph(p).cloned()
                        {
                            p.id = self.doc.alloc_node_id();
                            blocks.push(Block::Paragraph(p.id));
                            owned_paragraphs.push(p);
                        }
                    }
                    let story = HeaderFooterStory { id: next, blocks };
                    *place = Some(next);
                    next += 1;
                    ops.push(if is_header {
                        DocOp::UpsertHeader {
                            story,
                            owned_paragraphs,
                        }
                    } else {
                        DocOp::UpsertFooter {
                            story,
                            owned_paragraphs,
                        }
                    });
                }
            }
        }
        if props == old {
            self.say("There is no header or footer to separate yet");
            return;
        }
        let page = self.margin_page;
        self.close_margin_text();
        ops.push(DocOp::SetSectionProps { section_idx, props });
        self.commit_tx(Transaction::new("Link to Previous", ops));
        self.say(if was_linked {
            "This section now has a header and footer of its own"
        } else {
            "This section now uses the header and footer before it"
        });
        if let Some(page) = page {
            self.edit_margin_text_on(page, true);
        }
    }

    pub(super) fn go_to_next_header(&mut self, back: bool) {
        let head = self.doc.selection.head;
        let is_header = !self
            .doc
            .footers
            .values()
            .any(|f| f.blocks.contains(&Block::Paragraph(head.paragraph)));
        let here = self.current_section();
        let wanted = if back {
            here.checked_sub(1)
        } else {
            Some(here + 1)
        };
        let page = wanted.and_then(|s| self.layout.pages.iter().position(|p| p.section_idx == s));
        match page {
            Some(page) => self.edit_margin_text_on(page, is_header),
            None => self.say("There is no other section in that direction"),
        }
    }

    // --- Notes ---

    /// The note a paragraph belongs to: its id, and whether it is an endnote.
    fn note_of(&self, para: NodeId) -> Option<(u32, bool)> {
        let holds = |note: &&NoteStory| note.blocks.contains(&Block::Paragraph(para));
        let foot = self
            .doc
            .footnotes
            .values()
            .find(holds)
            .map(|n| (n.id, false));
        foot.or_else(|| self.doc.endnotes.values().find(holds).map(|n| (n.id, true)))
    }

    /// Adds a note at the cursor and goes to it, ready to type.
    pub(crate) fn insert_note(&mut self, endnote: bool) {
        let sel = self.doc.selection;
        if self.block_location(sel.head.paragraph).is_none() {
            self.say("Notes can be added to the text itself only");
            return;
        }
        let notes = if endnote {
            &self.doc.endnotes
        } else {
            &self.doc.footnotes
        };
        let id = notes.keys().next_back().map_or(1, |last| last + 1);
        let para = self.doc.alloc_node_id();
        let note = NoteStory {
            id,
            blocks: vec![Block::Paragraph(para)],
        };
        let owned_paragraphs = vec![Paragraph::new(para, ParagraphProps::default())];
        // The mark goes behind the selected words.
        let ids = self.doc.all_editable_paragraph_ids();
        let place = |p: DocPos| (ids.iter().position(|id| *id == p.paragraph), p.byte_offset);
        let at = if place(sel.anchor) > place(sel.head) {
            sel.anchor
        } else {
            sel.head
        };
        let (note, item) = if endnote {
            let op = DocOp::UpsertEndnote {
                note,
                owned_paragraphs,
            };
            (op, InlineKind::EndnoteRef(id))
        } else {
            let op = DocOp::UpsertFootnote {
                note,
                owned_paragraphs,
            };
            (op, InlineKind::FootnoteRef(id))
        };
        let mark = DocOp::InsertInline {
            para: at.paragraph,
            offset: at.byte_offset,
            item,
            props: RunProps::default(),
        };
        let label = if endnote {
            "Insert Endnote"
        } else {
            "Insert Footnote"
        };
        let after = Selection::caret(DocPos::body(para, 0));
        self.commit_tx(Transaction::new(label, vec![note, mark]).with_selections(sel, after));
        self.pending_run_props = None;
        self.say("Type the note. \"Go Between Note and Text\" leads back.");
    }

    pub(super) fn go_to_next_note(&mut self, back: bool) {
        let ids = self.doc.all_editable_paragraph_ids();
        let place = |para: NodeId| ids.iter().position(|id| *id == para);
        let mut notes: Vec<DocPos> = [false, true]
            .into_iter()
            .flat_map(|endnotes| self.doc.note_refs(endnotes))
            .map(|(para, at, _)| DocPos::body(para, at + 1))
            .collect();
        notes.sort_by_key(|p| (place(p.paragraph), p.byte_offset));
        self.go_to_next(&notes, back, "The document has no notes");
    }

    /// Goes to the next of some places, starting over at the end.
    pub(super) fn go_to_next(
        &mut self,
        places: &[DocPos],
        back: bool,
        none: &str,
    ) -> Option<usize> {
        let ids = self.doc.all_editable_paragraph_ids();
        let key = |p: DocPos| {
            let i = ids.iter().position(|id| *id == p.paragraph);
            (i, p.byte_offset)
        };
        let head = key(self.doc.selection.head);
        let found = if back {
            let before = places.iter().rposition(|p| key(*p) < head);
            before.or(places.len().checked_sub(1))
        } else {
            let after = places.iter().position(|p| key(*p) > head);
            after.or((!places.is_empty()).then_some(0))
        };
        match found {
            Some(i) => self.go_to(places[i]),
            None => self.say(none),
        }
        found
    }

    pub(crate) fn go_to(&mut self, pos: DocPos) {
        self.pending_run_props = None;
        self.doc.selection = Selection::caret(pos);
        self.ensure_caret_visible();
    }

    pub(super) fn go_between_note_and_text(&mut self) {
        let head = self.doc.selection.head;
        if let Some((id, endnote)) = self.note_of(head.paragraph) {
            let mark = self
                .doc
                .note_refs(endnote)
                .find(|(_, _, other)| *other == id);
            if let Some((para, at, _)) = mark {
                self.go_to(DocPos::body(para, at + 1));
            }
            return;
        }
        let mark = [false, true].into_iter().find_map(|endnote| {
            let mut refs = self.doc.note_refs(endnote);
            let (_, _, id) = refs.find(|(para, at, _)| {
                *para == head.paragraph && (*at..=at + 1).contains(&head.byte_offset)
            })?;
            Some((id, endnote))
        });
        let story = mark.and_then(|(id, endnote)| {
            if endnote {
                self.doc.endnotes.get(&id)
            } else {
                self.doc.footnotes.get(&id)
            }
        });
        match story.and_then(|s| s.blocks.first()) {
            Some(Block::Paragraph(para)) => {
                let para = *para;
                self.go_to(DocPos::body(para, 0));
            }
            _ => self.say("Put the cursor next to a note number first"),
        }
    }

    // --- Fields ---

    pub(super) fn fields(&self) -> Vec<(NodeId, usize, usize, String)> {
        let mut out = Vec::new();
        let mut ids = self.doc.all_editable_paragraph_ids();
        let head = self.doc.selection.head.paragraph;
        if !ids.contains(&head) {
            ids.push(head);
        }
        for p in ids.into_iter().filter_map(|id| self.doc.paragraph(id)) {
            let mut at = 0;
            for run in &p.runs {
                if let InlineKind::Field { code, .. } = &run.content {
                    out.push((p.id, at, at + run.logical_len(), code.clone()));
                }
                at += run.logical_len();
            }
        }
        out
    }

    /// Paragraph, start and code of the field at the cursor.
    pub(super) fn field_here(&self) -> Option<(NodeId, usize, String)> {
        let head = self.doc.selection.head;
        self.fields()
            .into_iter()
            .find_map(|(para, start, end, code)| {
                let here = para == head.paragraph && (start..=end).contains(&head.byte_offset);
                here.then_some((para, start, code))
            })
    }

    pub(super) fn go_to_next_field(&mut self, back: bool) {
        let places: Vec<DocPos> = self
            .fields()
            .into_iter()
            .map(|(para, start, ..)| DocPos::body(para, start))
            .collect();
        self.go_to_next(&places, back, "The document has no fields");
    }

    pub(super) fn insert_field(&mut self, code: &str) {
        let code = code.trim().trim_matches(['{', '}']).trim();
        let name = code
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_ascii_uppercase();
        let cached_result = match name.as_str() {
            "PAGE" | "NUMPAGES" | "SECTION" => "1".to_string(),
            "DATE" | "TIME" | "CREATEDATE" | "SAVEDATE" | "PRINTDATE" => today(),
            "AUTHOR" | "USERNAME" => self.doc.track_author.clone(),
            "FILENAME" => self.save_file_name(),
            _ => format!("{{{code}}}"),
        };
        let item = InlineKind::Field {
            code: code.to_string(),
            cached_result,
        };
        self.insert_inline("Insert Field", item);
        self.refresh_fields();
        let head = self.doc.selection.head;
        let end = self
            .fields()
            .into_iter()
            .find(|(para, start, ..)| *para == head.paragraph && *start < head.byte_offset)
            .map(|(_, _, end, _)| end);
        if let Some(end) = end.filter(|end| *end > head.byte_offset) {
            self.doc.selection = Selection::caret(DocPos::body(head.paragraph, end));
        }
    }

    pub(super) fn insert_cross_reference(&mut self, name: &str) -> bool {
        let known = self.doc.bookmarks.values().any(|b| b.name == name);
        if known {
            self.insert_field(&format!("REF {name} \\h"));
        }
        known
    }

    pub(super) fn change_field_code(&mut self, code: &str) {
        let Some((para, start, _)) = self.field_here() else {
            return;
        };
        let code = code.to_string();
        self.edit_runs("Edit Field", &[para], |_, at, run| {
            if at == start
                && let InlineKind::Field { code: old, .. } = &mut run.content
            {
                old.clone_from(&code);
            }
        });
        self.refresh_fields();
    }

    /// Changes the runs of some paragraphs as one step. `edit` gets paragraph, offset and run.
    pub(super) fn edit_runs(
        &mut self,
        label: &str,
        paras: &[NodeId],
        mut edit: impl FnMut(NodeId, usize, &mut Run),
    ) -> bool {
        let mut ops = Vec::new();
        for &para in paras {
            let Some(p) = self.doc.paragraph(para) else {
                continue;
            };
            let mut runs = p.runs.clone();
            let mut at = 0;
            for run in &mut runs {
                let len = run.logical_len();
                edit(para, at, run);
                at += len;
            }
            if runs != p.runs {
                ops.push(DocOp::ReplaceRuns { para, runs });
            }
        }
        let changed = !ops.is_empty();
        if changed {
            self.commit_tx(Transaction::new(label, ops));
        }
        changed
    }

    /// Fields in the selection, or the one at the cursor, stay as the text they show.
    pub(super) fn unlink_fields(&mut self) {
        let sel = self.doc.selection;
        let here = self.field_here();
        let paras = self.selected_paragraphs();
        let one_paragraph = sel.anchor.paragraph == sel.head.paragraph;
        let (a, b) = (sel.anchor.byte_offset, sel.head.byte_offset);
        let changed = self.edit_runs("Unlink Fields", &paras, |para, at, run| {
            let inside = if sel.is_collapsed() {
                here.as_ref()
                    .is_some_and(|(p, start, _)| *p == para && *start == at)
            } else {
                !one_paragraph || (at < a.max(b) && at + run.logical_len() > a.min(b))
            };
            if inside && let InlineKind::Field { cached_result, .. } = &run.content {
                run.content = InlineKind::Text(cached_result.clone());
            }
        });
        if !changed {
            // The same key turns links into text.
            self.remove_link();
        }
    }

    pub(super) fn insert_table_of_figures(&mut self) {
        // The label of the captions there are, "Figure" if there are none
        let label = self.fields().into_iter().find_map(|(.., code)| {
            let mut words = code.split_whitespace();
            let is_caption = words.next().is_some_and(|w| w.eq_ignore_ascii_case("SEQ"));
            let label = words.next().filter(|_| is_caption)?;
            Some(label.trim_matches('"').to_string())
        });
        let label = label.unwrap_or_else(|| "Figure".into());
        self.insert_list(&List::Captions { label }, None);
    }

    pub(super) fn remove_toc(&mut self) {
        let mut ops = Vec::new();
        for (section_idx, section) in self.doc.sections.iter().enumerate() {
            let mut left = section.blocks.len();
            for (block_idx, block) in section.blocks.iter().enumerate().rev() {
                let Block::Paragraph(para) = *block else {
                    continue;
                };
                let Some(p) = self.doc.paragraph(para) else {
                    continue;
                };
                let line = self.doc.contents_line(p);
                let is_line = matches!(line, Some(ContentsLine::Heading(_) | ContentsLine::Title));
                if !is_line && !p.runs.iter().any(is_toc) {
                    continue;
                }
                let alone = is_line || p.runs.iter().all(|r| is_toc(r) || r.logical_len() == 0);
                ops.push(if alone && left > 1 {
                    left -= 1;
                    DocOp::DeleteParagraph {
                        section_idx,
                        block_idx,
                    }
                } else {
                    let keep = |r: &&Run| !is_line && !is_toc(r);
                    let runs = p.runs.iter().filter(keep).cloned().collect();
                    DocOp::ReplaceRuns { para, runs }
                });
            }
        }
        if ops.is_empty() {
            self.say("The document has no table of contents");
            return;
        }
        let sel = self.doc.selection;
        self.commit_tx(Transaction::new("Remove Table of Contents", ops));
        self.keep_selection_valid(sel);
    }

    /// Restores a selection after an edit that may have removed the paragraph it was in.
    pub(crate) fn keep_selection_valid(&mut self, sel: Selection) {
        let exists = |p: DocPos| self.doc.paragraph(p.paragraph).is_some();
        self.doc.selection = if exists(sel.anchor) && exists(sel.head) {
            sel
        } else {
            Selection::caret(DocPos::body(self.doc.first_paragraph_id(), 0))
        };
        self.ensure_caret_visible();
    }

    // --- Other files ---

    /// Puts the text of another document after the paragraph at the cursor.
    pub(crate) fn insert_document_text(&mut self, other: &Document) {
        let head = self.doc.selection.head.paragraph;
        let Some((section_idx, block_idx)) = self.block_location(head) else {
            self.say("Text from a file needs a place in the text itself");
            return;
        };
        let mut copy = TextCopy {
            source: other,
            skipped: !other.floats.is_empty(),
            ..TextCopy::default_for(other)
        };
        let mut inserts = Vec::new();
        let mut end = None;
        for block in other.sections.iter().flat_map(|s| &s.blocks) {
            let block_idx = block_idx + 1 + inserts.len();
            match *block {
                Block::Paragraph(id) => {
                    let Some(paragraph) = copy.paragraph(self, id) else {
                        continue;
                    };
                    end = Some(DocPos::body(paragraph.id, paragraph.logical_len()));
                    inserts.push(DocOp::InsertParagraph {
                        section_idx,
                        block_idx,
                        paragraph,
                    });
                }
                Block::Table(id) => {
                    let mut owned_paragraphs = Vec::new();
                    let mut owned_nested_tables = Vec::new();
                    let table =
                        copy.table(self, id, &mut owned_paragraphs, &mut owned_nested_tables);
                    let Some(table) = table else { continue };
                    inserts.push(DocOp::InsertTable {
                        section_idx,
                        block_idx,
                        table,
                        owned_paragraphs,
                        owned_nested_tables,
                    });
                }
            }
        }
        let skipped = copy.skipped;
        let mut ops = copy.ops;
        if copy.numbering != self.doc.numbering && !copy.lists.is_empty() {
            ops.push(DocOp::SetNumberingRegistry {
                numbering: copy.numbering,
            });
        }
        ops.extend(inserts);
        let sel = self.doc.selection;
        let after = end.map_or(sel, Selection::caret);
        self.commit_tx(Transaction::new("Text from File", ops).with_selections(sel, after));
        self.say(if skipped {
            "Inserted the text. Notes and floating objects were left out."
        } else {
            "Inserted the text"
        });
    }

    // --- Printing and zoom ---

    pub(super) fn zoom_to_one_page(&mut self) {
        let Some(page) = self.layout.pages.first() else {
            return;
        };
        let room = self.viewport_height as f32 - Self::RIBBON_H - Self::STATUS_H;
        let height = page.height.to_px_f32(96.0) + 2.0 * Self::PAGE_GAP_PX;
        self.zoom_percent = (room / height * 100.0).floor().clamp(10.0, 500.0) as u16;
        self.ensure_caret_visible();
    }
}

/// Copies text from one document to another with ids, styles, lists and pictures that fit there.
struct TextCopy<'a> {
    source: &'a Document,
    ops: Vec<DocOp>,
    styles: Vec<String>,
    media: BTreeMap<String, String>,
    lists: BTreeMap<u32, u32>,
    numbering: kata_model::NumberingRegistry,
    skipped: bool,
}

impl<'a> TextCopy<'a> {
    fn default_for(source: &'a Document) -> Self {
        Self {
            source,
            ops: Vec::new(),
            styles: Vec::new(),
            media: BTreeMap::new(),
            lists: BTreeMap::new(),
            numbering: kata_model::NumberingRegistry::default(),
            skipped: false,
        }
    }

    fn style(&mut self, ctrl: &AppController, id: &str) {
        let known = ctrl.doc.styles.styles.contains_key(id);
        if known || self.styles.iter().any(|s| s == id) {
            return;
        }
        let Some(style) = self.source.styles.styles.get(id).cloned() else {
            return;
        };
        self.styles.push(id.to_string());
        if let Some(base) = &style.based_on {
            self.style(ctrl, base);
        }
        self.ops.push(DocOp::UpsertStyle { style });
    }

    fn list(&mut self, ctrl: &AppController, num_id: u32) -> Option<u32> {
        if let Some(known) = self.lists.get(&num_id) {
            return Some(*known);
        }
        let mut num = self.source.numbering.nums.get(&num_id)?.clone();
        let mut kind = self
            .source
            .numbering
            .abstract_nums
            .get(&num.abstract_num_id)?
            .clone();
        if self.lists.is_empty() {
            self.numbering = ctrl.doc.numbering.clone();
        }
        kind.id = self
            .numbering
            .abstract_nums
            .keys()
            .max()
            .map_or(1, |m| m + 1);
        num.id = self.numbering.nums.keys().max().map_or(1, |m| m + 1);
        num.abstract_num_id = kind.id;
        let id = num.id;
        self.numbering.abstract_nums.insert(kind.id, kind);
        self.numbering.nums.insert(id, num);
        self.lists.insert(num_id, id);
        Some(id)
    }

    fn picture(&mut self, ctrl: &AppController, id: &str) -> Option<String> {
        if let Some(known) = self.media.get(id) {
            return Some(known.clone());
        }
        let bytes = self.source.media.get(id)?.clone();
        let taken = |name: &String| {
            ctrl.doc.media.get(name).is_some_and(|b| *b != bytes)
                || self.media.values().any(|used| used == name)
        };
        let mut name = id.to_string();
        let mut n = 1;
        while taken(&name) {
            n += 1;
            name = format!("copy{n}-{id}");
        }
        if !ctrl.doc.media.contains_key(&name) {
            self.ops.push(DocOp::AddMedia {
                media_id: name.clone(),
                bytes,
            });
        }
        self.media.insert(id.to_string(), name.clone());
        Some(name)
    }

    fn paragraph(&mut self, ctrl: &mut AppController, id: NodeId) -> Option<Paragraph> {
        let mut p = self.source.paragraph(id)?.clone();
        p.id = ctrl.doc.alloc_node_id();
        p.passthrough = None;
        if let Some(style) = p.props.style_id.clone() {
            self.style(ctrl, &style);
        }
        if let Some(list) = &mut p.props.list_ref {
            match self.list(ctrl, list.num_id) {
                Some(num_id) => list.num_id = num_id,
                None => p.props.list_ref = None,
            }
        }
        let mut runs = Vec::with_capacity(p.runs.len());
        for mut run in std::mem::take(&mut p.runs) {
            let deleted = run
                .revision
                .take()
                .is_some_and(|r| r.kind == RevisionKind::Delete);
            run.passthrough = None;
            if let Some(style) = run.props.char_style.clone() {
                self.style(ctrl, &style);
            }
            match &mut run.content {
                InlineKind::FootnoteRef(_) | InlineKind::EndnoteRef(_) => {
                    self.skipped = true;
                    continue;
                }
                InlineKind::InlineImage { media_id, .. } => {
                    *media_id = self.picture(ctrl, media_id)?;
                }
                _ => {}
            }
            if !deleted {
                runs.push(run);
            }
        }
        p.runs = runs;
        // Links point at positions, which stay right only when nothing was left out.
        let len = p.logical_len();
        let same = self.source.paragraph(id).map(Paragraph::logical_len) == Some(len);
        if !same {
            p.hyperlinks.clear();
        }
        Some(p)
    }

    fn table(
        &mut self,
        ctrl: &mut AppController,
        id: NodeId,
        paragraphs: &mut Vec<Paragraph>,
        nested: &mut Vec<Table>,
    ) -> Option<Table> {
        let mut table = self.source.tables.get(&id)?.clone();
        table.id = ctrl.doc.alloc_node_id();
        table.passthrough = None;
        for cell in table.rows.iter_mut().flat_map(|r| &mut r.cells) {
            let mut blocks = Vec::with_capacity(cell.blocks.len());
            for block in std::mem::take(&mut cell.blocks) {
                match block {
                    Block::Paragraph(p) => {
                        let p = self.paragraph(ctrl, p);
                        let p = p.unwrap_or_else(|| {
                            Paragraph::new(ctrl.doc.alloc_node_id(), ParagraphProps::default())
                        });
                        blocks.push(Block::Paragraph(p.id));
                        paragraphs.push(p);
                    }
                    Block::Table(t) => {
                        if let Some(inner) = self.table(ctrl, t, paragraphs, nested) {
                            blocks.push(Block::Table(inner.id));
                            nested.push(inner);
                        }
                    }
                }
            }
            cell.blocks = blocks;
        }
        Some(table)
    }
}
