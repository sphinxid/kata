use std::collections::{BTreeMap, BTreeSet};

use kata_primitives::{NodeId, RevisionId, StoryId, Twip};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::control::{Cleared, Side};
use crate::node::{
    Block, BookmarkSpan, CellMargins, DocPos, DocumentSettings, FloatingObject, HeaderFooterStory,
    HyperlinkSpan, InlineKind, NoteStory, OoxmlPassthroughStore, Paragraph, Run, Section,
    SectionProps, Selection, Table, TableCell, TableRow, VMerge,
};
use crate::numbering::NumberingRegistry;
use crate::ops::{AppliedTransaction, DocOp, EditJournal, Transaction, UndoStack};
use crate::references::{NoteNumbering, NoteRestart};
use crate::review::{
    ChangeView, Comment, MarkupDisplayMode, RevisionKind, RevisionMeta, RunRevision,
};
use crate::style::{
    CellText, ParagraphProps, ResolvedParagraphProps, ResolvedRunProps, RunProps, StyleRegistry,
    Theme,
};
use crate::table_style::{CellBorders, TableAutoFit, TableStyleDef};
use kata_primitives::{Files, SharedMap};

#[derive(Debug, Error)]
pub enum ModelError {
    #[error("paragraph not found: {0:?}")]
    ParagraphNotFound(NodeId),
    #[error("section index out of bounds: {0}")]
    SectionOutOfBounds(usize),
    #[error("block index out of bounds: {0}")]
    BlockOutOfBounds(usize),
    #[error("invalid byte offset {offset} (must be valid grapheme boundary <= {len})")]
    InvalidOffset { offset: usize, len: usize },
    #[error("invalid range {start}..{end}")]
    InvalidRange { start: usize, end: usize },
    #[error("cannot delete the last paragraph of a section (INV-12)")]
    CannotEmptySection,
    #[error("style cycle detected (INV-06)")]
    StyleCycle,
    #[error("duplicate node id: {0:?}")]
    DuplicateNodeId(NodeId),
    #[error("nothing to merge after paragraph {0:?}")]
    NoNextParagraph(NodeId),
    #[error("table not found: {0:?}")]
    TableNotFound(NodeId),
    #[error("invalid table operation: {0}")]
    InvalidTableOp(String),
    #[error("invariant violation: {0}")]
    InvariantViolation(String),
    #[error("{0}")]
    Protected(String),
}

/// Canonical Kata Document Object Model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Document {
    pub revision: RevisionId,
    pub settings: DocumentSettings,
    pub styles: StyleRegistry,
    pub table_styles: BTreeMap<String, TableStyleDef>,
    pub numbering: NumberingRegistry,
    pub theme: Theme,
    pub sections: Vec<Section>,
    pub paragraphs: SharedMap<Paragraph>,
    pub tables: SharedMap<Table>,
    pub floats: BTreeMap<u32, FloatingObject>,
    pub headers: BTreeMap<u32, HeaderFooterStory>,
    pub footers: BTreeMap<u32, HeaderFooterStory>,
    pub footnotes: BTreeMap<u32, NoteStory>,
    pub endnotes: BTreeMap<u32, NoteStory>,
    pub bookmarks: BTreeMap<u32, BookmarkSpan>,
    pub comments: BTreeMap<u32, Comment>,
    pub media: Files,
    pub passthrough: OoxmlPassthroughStore,
    pub track_changes: bool,
    pub track_author: String,
    pub markup_mode: MarkupDisplayMode,
    pub next_revision_id: u32,
    pub selection: Selection,
    pub undo_stack: UndoStack,
    #[serde(skip)]
    pub journal: EditJournal,
    pub(crate) next_node_id: u64,
    #[serde(skip)]
    dirty_paragraphs: BTreeSet<NodeId>,
    /// Formatting that paragraphs get from the style of the table they are in.
    /// Fields show what they are made of instead of their result.
    #[serde(skip)]
    pub show_field_codes: bool,
    /// What fields show for one person on a list, by paragraph and place in it.
    #[serde(skip)]
    pub merge_preview: BTreeMap<(NodeId, usize), String>,
    /// Fields of mail merge have a grey background.
    #[serde(skip)]
    pub highlight_merge: bool,
    /// The digits that numbers are shown with.
    #[serde(skip)]
    pub numerals: crate::Numerals,
    /// Leaves out what was drawn with a pen.
    #[serde(skip)]
    pub hide_ink: bool,
    /// Who signed the file, and the file itself. As long as it is signed it cannot be changed.
    #[serde(skip)]
    signatures: Vec<crate::DocSignature>,
    #[serde(skip)]
    signed_file: Option<std::sync::Arc<Vec<u8>>>,
    /// How changes are shown.
    #[serde(skip)]
    pub change_view: ChangeView,
    /// Labels of footnotes that count anew on each page, which only the layout knows.
    #[serde(skip)]
    pub page_notes: BTreeMap<u32, String>,
    /// Labels of all notes, by id and whether it is an endnote. Only a copy for the layout has them.
    #[serde(skip)]
    known_labels: Option<std::sync::Arc<BTreeMap<(u32, bool), String>>>,
    #[serde(skip)]
    cell_text: BTreeMap<NodeId, std::sync::Arc<CellText>>,
}

/// Everything that holds blocks of text.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Holder {
    Section(usize),
    Cell {
        table: NodeId,
        row: usize,
        cell: usize,
    },
    Header(u32),
    Footer(u32),
    Footnote(u32),
    Endnote(u32),
    Float(u32),
}

impl Document {
    pub fn signatures(&self) -> &[crate::DocSignature] {
        &self.signatures
    }

    pub fn signed_file(&self) -> Option<&[u8]> {
        self.signed_file.as_deref().map(Vec::as_slice)
    }

    /// Takes note of the signatures of its file. The lines that were signed on show it.
    pub fn note_signatures(&mut self, signatures: Vec<crate::DocSignature>, file: Vec<u8>) {
        self.signed_file = Some(std::sync::Arc::new(file));
        self.signatures = signatures;
        self.show_signatures();
    }

    /// Makes an ordinary document of a signed one, which can be changed again.
    pub fn remove_signatures(&mut self) {
        self.signatures.clear();
        self.signed_file = None;
        self.show_signatures();
    }

    fn show_signatures(&mut self) {
        let signatures = self.signatures.clone();
        let show = |format: &mut crate::PictureFormat| {
            if let Some(crate::Graphic::Signature(line)) = format.graphic.as_deref_mut() {
                let mut own = signatures.iter().rev();
                let own = own.find(|s| {
                    let id = s.line.as_deref().unwrap_or_default();
                    !id.is_empty() && id.eq_ignore_ascii_case(&line.id)
                });
                line.signed = own.map(|s| crate::graphic::SignedLine {
                    text: if s.text.is_empty() {
                        s.signer.clone()
                    } else {
                        s.text.clone()
                    },
                    time: s.time.clone(),
                    is_valid: s.state == crate::SignatureState::Valid,
                });
            }
        };
        let ids: Vec<NodeId> = self.paragraphs.keys().copied().collect();
        for id in ids {
            let is_line = |run: &crate::Run| {
                matches!(&run.content, crate::InlineKind::InlineImage { format, .. }
                    if matches!(format.graphic.as_deref(), Some(crate::Graphic::Signature(_))))
            };
            let has_line = self
                .paragraphs
                .get(&id)
                .is_some_and(|p| p.runs.iter().any(is_line));
            if let Some(paragraph) = self.paragraphs.get_mut(&id).filter(|_| has_line) {
                for run in &mut paragraph.runs {
                    if let crate::InlineKind::InlineImage { format, .. } = &mut run.content {
                        show(format);
                    }
                }
                self.mark_paragraph_dirty(id);
            }
        }
        for float in self.floats.values_mut() {
            if let crate::FloatContent::Image { format, .. } = &mut float.content {
                show(format);
            }
        }
    }
}

impl Default for Document {
    fn default() -> Self {
        Self::new_empty()
    }
}

impl Document {
    pub fn new_empty() -> Self {
        let first_id = NodeId(1);
        let first_para = Paragraph::new(first_id, ParagraphProps::default());
        let mut paragraphs = SharedMap::new();
        paragraphs.insert(first_id, first_para);

        let mut dirty_paragraphs = BTreeSet::new();
        dirty_paragraphs.insert(first_id);

        let mut table_styles = BTreeMap::new();
        let grid = TableStyleDef::table_grid();
        table_styles.insert(grid.id.clone(), grid);
        let accent = TableStyleDef::grid_table_accent1();
        table_styles.insert(accent.id.clone(), accent);

        Self {
            revision: RevisionId(1),
            settings: DocumentSettings::default(),
            styles: StyleRegistry::with_word_defaults(),
            table_styles,
            numbering: NumberingRegistry::with_word_defaults(),
            theme: Theme::office_default(),
            sections: vec![Section {
                props: SectionProps::default(),
                blocks: vec![Block::Paragraph(first_id)],
            }],
            paragraphs,
            tables: SharedMap::new(),
            floats: BTreeMap::new(),
            headers: BTreeMap::new(),
            footers: BTreeMap::new(),
            footnotes: BTreeMap::new(),
            endnotes: BTreeMap::new(),
            bookmarks: BTreeMap::new(),
            comments: BTreeMap::new(),
            media: SharedMap::new(),
            passthrough: OoxmlPassthroughStore::default(),
            track_changes: false,
            track_author: "Author".to_string(),
            markup_mode: MarkupDisplayMode::AllMarkup,
            next_revision_id: 1,
            selection: Selection::caret(DocPos::body(first_id, 0)),
            undo_stack: UndoStack::default(),
            journal: EditJournal::default(),
            next_node_id: 2,
            dirty_paragraphs,
            show_field_codes: false,
            merge_preview: BTreeMap::new(),
            highlight_merge: false,
            numerals: crate::Numerals::Arabic,
            hide_ink: false,
            signatures: Vec::new(),
            signed_file: None,
            change_view: ChangeView::default(),
            page_notes: BTreeMap::new(),
            known_labels: None,
            cell_text: BTreeMap::new(),
        }
    }

    pub fn alloc_node_id(&mut self) -> NodeId {
        let id = NodeId(self.next_node_id);
        self.next_node_id = self.next_node_id.saturating_add(1);
        id
    }

    pub fn alloc_revision_id(&mut self) -> u32 {
        let id = self.next_revision_id;
        self.next_revision_id = self.next_revision_id.saturating_add(1);
        id
    }

    pub fn reset_for_import(&mut self) {
        self.sections.clear();
        self.paragraphs.clear();
        self.tables.clear();
        self.floats.clear();
        self.headers.clear();
        self.footers.clear();
        self.footnotes.clear();
        self.endnotes.clear();
        self.bookmarks.clear();
        self.comments.clear();
        self.next_node_id = 1;
    }

    pub fn peek_next_node_id(&self) -> NodeId {
        NodeId(self.next_node_id)
    }

    pub fn first_paragraph_id(&self) -> NodeId {
        for sec in &self.sections {
            for blk in &sec.blocks {
                if let Block::Paragraph(id) = blk {
                    return *id;
                }
            }
        }
        *self
            .paragraphs
            .keys()
            .next()
            .expect("INV-12: >= 1 paragraph")
    }

    pub fn ordered_paragraph_ids(&self) -> Vec<NodeId> {
        let mut ids = Vec::new();
        for sec in &self.sections {
            for blk in &sec.blocks {
                if let Block::Paragraph(id) = blk {
                    ids.push(*id);
                }
            }
        }
        ids
    }

    /// Returns every editable paragraph ID in exact document order, including paragraphs inside
    /// table cells (row-major, recursively across nested tables).
    pub fn all_editable_paragraph_ids(&self) -> Vec<NodeId> {
        let mut ids = Vec::new();
        for sec in &self.sections {
            self.collect_paragraphs(&sec.blocks, &mut ids);
        }
        ids
    }

    /// Table, row and cell of a paragraph.
    pub fn cell_place(&self, para: NodeId) -> Option<(NodeId, usize, usize)> {
        match self.holder_of(Block::Paragraph(para)) {
            Some((Holder::Cell { table, row, cell }, _)) => Some((table, row, cell)),
            _ => None,
        }
    }

    /// Whether a paragraph has the style with this id, name, or number of a heading.
    pub fn has_style(&self, p: &Paragraph, wanted: &str) -> bool {
        let id = p.props.style_id.as_deref().unwrap_or("Normal");
        let name = self.styles.styles.get(id).map_or(id, |s| s.name.as_str());
        let level = wanted.parse::<u8>().ok().filter(|l| (1..=9).contains(l));
        match level {
            Some(level) => name.eq_ignore_ascii_case(&format!("heading {level}")),
            None => id.eq_ignore_ascii_case(wanted) || name.eq_ignore_ascii_case(wanted),
        }
    }

    /// All paragraphs in the order in which they are read, with those of notes and text boxes
    /// behind the text and those of headers and footers at the end.
    pub fn reading_order(&self) -> Vec<NodeId> {
        let mut ids = self.all_editable_paragraph_ids();
        for endnotes in [false, true] {
            let notes = if endnotes {
                &self.endnotes
            } else {
                &self.footnotes
            };
            for (_, _, id) in self.note_refs(endnotes) {
                let blocks = notes.get(&id).map_or(&[][..], |n| &n.blocks);
                self.collect_paragraphs(blocks, &mut ids);
            }
        }
        for id in self.floats.keys() {
            self.collect_paragraphs(self.blocks_of(Holder::Float(*id)), &mut ids);
        }
        for story in self.headers.values().chain(self.footers.values()) {
            self.collect_paragraphs(&story.blocks, &mut ids);
        }
        ids
    }

    pub fn collect_paragraphs(&self, blocks: &[Block], out: &mut Vec<NodeId>) {
        for block in blocks {
            match block {
                Block::Paragraph(id) => out.push(*id),
                Block::Table(id) => {
                    let rows = self.tables.get(id).into_iter().flat_map(|t| &t.rows);
                    for cell in rows.flat_map(|r| &r.cells) {
                        self.collect_paragraphs(&cell.blocks, out);
                    }
                }
            }
        }
    }

    /// Paragraphs of the text this one is in: the document itself, a header, a note or a text box.
    pub fn story_paragraph_ids(&self, para: NodeId) -> Vec<NodeId> {
        let holder = self.text_holder(para);
        let mut ids = Vec::new();
        match holder {
            Some((Holder::Section(_), _)) | None => return self.all_editable_paragraph_ids(),
            Some((holder, _)) => self.collect_paragraphs(self.blocks_of(holder), &mut ids),
        }
        ids
    }

    /// What the text of a paragraph belongs to; tables belong to what they are in.
    pub fn text_holder(&self, para: NodeId) -> Option<(Holder, usize)> {
        let mut holder = self.holder_of(Block::Paragraph(para));
        while let Some((Holder::Cell { table, .. }, _)) = holder {
            holder = self.holder_of(Block::Table(table));
        }
        holder
    }

    /// What a block is in, and its place there.
    pub fn holder_of(&self, block: Block) -> Option<(Holder, usize)> {
        let at = |blocks: &[Block]| blocks.iter().position(|b| *b == block);
        for (n, section) in self.sections.iter().enumerate() {
            if let Some(i) = at(&section.blocks) {
                return Some((Holder::Section(n), i));
            }
        }
        for table in self.tables.values() {
            for (row, r) in table.rows.iter().enumerate() {
                for (cell, c) in r.cells.iter().enumerate() {
                    if let Some(i) = at(&c.blocks) {
                        let table = table.id;
                        return Some((Holder::Cell { table, row, cell }, i));
                    }
                }
            }
        }
        for (holder, stories) in [
            (Holder::Header as fn(u32) -> Holder, &self.headers),
            (Holder::Footer, &self.footers),
        ] {
            for story in stories.values() {
                if let Some(i) = at(&story.blocks) {
                    return Some((holder(story.id), i));
                }
            }
        }
        for (holder, notes) in [
            (Holder::Footnote as fn(u32) -> Holder, &self.footnotes),
            (Holder::Endnote, &self.endnotes),
        ] {
            for note in notes.values() {
                if let Some(i) = at(&note.blocks) {
                    return Some((holder(note.id), i));
                }
            }
        }
        let mut floats = self.floats.values();
        floats.find_map(|fl| Some((Holder::Float(fl.id), at(fl.blocks())?)))
    }

    pub fn blocks_of(&self, holder: Holder) -> &[Block] {
        let blocks = match holder {
            Holder::Section(n) => self.sections.get(n).map(|s| &s.blocks),
            Holder::Cell { table, row, cell } => self
                .tables
                .get(&table)
                .and_then(|t| Some(&t.rows.get(row)?.cells.get(cell)?.blocks)),
            Holder::Header(id) => self.headers.get(&id).map(|h| &h.blocks),
            Holder::Footer(id) => self.footers.get(&id).map(|h| &h.blocks),
            Holder::Footnote(id) => self.footnotes.get(&id).map(|n| &n.blocks),
            Holder::Endnote(id) => self.endnotes.get(&id).map(|n| &n.blocks),
            Holder::Float(id) => return self.floats.get(&id).map_or(&[], |f| f.blocks()),
        };
        blocks.map_or(&[], Vec::as_slice)
    }

    fn blocks_of_mut(&mut self, holder: Holder) -> Option<&mut Vec<Block>> {
        match holder {
            Holder::Section(n) => self.sections.get_mut(n).map(|s| &mut s.blocks),
            Holder::Cell { table, row, cell } => {
                let table = self.tables.get_mut(&table)?;
                Some(&mut table.rows.get_mut(row)?.cells.get_mut(cell)?.blocks)
            }
            Holder::Header(id) => self.headers.get_mut(&id).map(|h| &mut h.blocks),
            Holder::Footer(id) => self.footers.get_mut(&id).map(|h| &mut h.blocks),
            Holder::Footnote(id) => self.footnotes.get_mut(&id).map(|n| &mut n.blocks),
            Holder::Endnote(id) => self.endnotes.get_mut(&id).map(|n| &mut n.blocks),
            Holder::Float(id) => Some(&mut self.floats.get_mut(&id)?.shape_mut()?.blocks),
        }
    }

    /// References to footnotes, or to endnotes, in reading order.
    pub fn note_refs(&self, endnotes: bool) -> impl Iterator<Item = (NodeId, usize, u32)> + '_ {
        self.all_editable_paragraph_ids()
            .into_iter()
            .filter_map(|id| self.paragraph(id))
            .flat_map(move |p| {
                let mut offset = 0;
                p.runs.iter().filter_map(move |run| {
                    let at = offset;
                    offset += run.logical_len();
                    match run.content {
                        InlineKind::FootnoteRef(id) if !endnotes => Some((p.id, at, id)),
                        InlineKind::EndnoteRef(id) if endnotes => Some((p.id, at, id)),
                        _ => None,
                    }
                })
            })
    }

    /// How notes of a section are numbered.
    pub fn note_numbering(&self, section: usize, endnote: bool) -> NoteNumbering {
        let props = self.sections.get(section).map(|s| &s.props);
        let (own, all) = if endnote {
            (props.and_then(|p| p.endnotes), self.settings.endnotes)
        } else {
            (props.and_then(|p| p.footnotes), self.settings.footnotes)
        };
        own.unwrap_or(all)
    }

    /// All notes in reading order: id, what they show, and the section they are in.
    pub fn note_labels(&self, endnotes: bool) -> Vec<(u32, String, usize)> {
        let notes = if endnotes {
            &self.endnotes
        } else {
            &self.footnotes
        };
        let mut out: Vec<(u32, String, usize)> = Vec::new();
        let mut seen = BTreeSet::new();
        let mut number = 0;
        for section in 0..self.sections.len() {
            let numbering = self.note_numbering(section, endnotes);
            let before = section.checked_sub(1);
            let before = before.map(|s| self.note_numbering(s, endnotes));
            let anew = numbering.restart == NoteRestart::Section
                || before.is_none_or(|b| b.start != numbering.start);
            if anew {
                number = numbering.start;
            }
            let mut ids = Vec::new();
            self.collect_paragraphs(&self.sections[section].blocks, &mut ids);
            let runs = ids.iter().filter_map(|id| self.paragraph(*id));
            for run in runs.flat_map(|p| &p.runs) {
                let id = match run.content {
                    InlineKind::FootnoteRef(id) if !endnotes => id,
                    InlineKind::EndnoteRef(id) if endnotes => id,
                    _ => continue,
                };
                if !seen.insert(id) {
                    continue;
                }
                let mark = notes.get(&id).and_then(|n| n.mark.clone());
                let on_page = self.page_notes.get(&id).filter(|_| !endnotes);
                let label = mark.or_else(|| {
                    let label = crate::numbering::format_number(number, numbering.format);
                    number += 1;
                    on_page.cloned().or(Some(label))
                });
                out.push((id, label.unwrap_or_default(), section));
            }
        }
        out
    }

    /// The number a note shows: notes count in reading order, whatever their ids are.
    pub fn note_label(&self, id: u32, endnote: bool) -> String {
        if let Some(labels) = &self.known_labels {
            let label = labels.get(&(id, endnote));
            return label.map_or_else(|| id.to_string(), Clone::clone);
        }
        let known = self.note_labels(endnote).into_iter().find(|n| n.0 == id);
        known.map_or_else(|| id.to_string(), |n| n.1)
    }

    /// A copy without the history, which would cost much with each change. It knows the labels of
    /// the notes, so that each does not count through the whole document.
    #[must_use]
    pub fn for_layout(&self) -> Self {
        let mut copy = Self {
            revision: self.revision,
            settings: self.settings.clone(),
            styles: self.styles.clone(),
            table_styles: self.table_styles.clone(),
            numbering: self.numbering.clone(),
            theme: self.theme.clone(),
            sections: self.sections.clone(),
            paragraphs: self.paragraphs.clone(),
            tables: self.tables.clone(),
            floats: self.floats.clone(),
            headers: self.headers.clone(),
            footers: self.footers.clone(),
            footnotes: self.footnotes.clone(),
            endnotes: self.endnotes.clone(),
            bookmarks: self.bookmarks.clone(),
            comments: self.comments.clone(),
            media: self.media.clone(),
            passthrough: crate::node::OoxmlPassthroughStore::default(),
            track_changes: self.track_changes,
            track_author: self.track_author.clone(),
            markup_mode: self.markup_mode,
            next_revision_id: self.next_revision_id,
            selection: self.selection,
            undo_stack: UndoStack::default(),
            journal: EditJournal::default(),
            next_node_id: self.next_node_id,
            dirty_paragraphs: self.dirty_paragraphs.clone(),
            show_field_codes: self.show_field_codes,
            merge_preview: self.merge_preview.clone(),
            highlight_merge: self.highlight_merge,
            numerals: self.numerals,
            hide_ink: self.hide_ink,
            signatures: self.signatures.clone(),
            signed_file: None,
            change_view: self.change_view.clone(),
            page_notes: self.page_notes.clone(),
            known_labels: None,
            cell_text: self.cell_text.clone(),
        };
        copy.count_notes();
        copy
    }

    /// Works the labels of the notes out again, after `page_notes` was changed in such a copy.
    pub fn count_notes(&mut self) {
        let mut labels = BTreeMap::new();
        for endnotes in [false, true] {
            let all = self.note_labels(endnotes);
            labels.extend(all.into_iter().map(|(id, l, _)| ((id, endnotes), l)));
        }
        self.known_labels = Some(std::sync::Arc::new(labels));
    }

    /// Locates `(section_idx, block_idx)` of top-level `Block::Table(table_id)`.
    pub fn find_table_location(&self, table_id: NodeId) -> Option<(usize, usize)> {
        for (si, sec) in self.sections.iter().enumerate() {
            for (bi, blk) in sec.blocks.iter().enumerate() {
                if *blk == Block::Table(table_id) {
                    return Some((si, bi));
                }
            }
        }
        None
    }

    pub fn paragraph(&self, id: NodeId) -> Option<&Paragraph> {
        self.paragraphs.get(&id)
    }

    pub fn resolve_paragraph_props(&self, id: NodeId) -> Option<ResolvedParagraphProps> {
        let p = self.paragraphs.get(&id)?;
        Some(
            self.styles
                .resolve_paragraph_props(&p.props, self.cell_text(id), &self.theme),
        )
    }

    pub fn resolve_run_props(
        &self,
        para_id: NodeId,
        run_props: &RunProps,
    ) -> Option<ResolvedRunProps> {
        let p = self.paragraphs.get(&para_id)?;
        Some(self.styles.resolve_run_props(
            &p.props,
            run_props,
            self.cell_text(para_id),
            &self.theme,
        ))
    }

    /// What the style of the table around a paragraph says about it.
    pub fn cell_text(&self, para: NodeId) -> Option<&CellText> {
        self.cell_text.get(&para).map(AsRef::as_ref)
    }

    /// Works out again what table styles say about the text in the cells. Needed after tables or
    /// their styles were changed other than by [`Self::apply`].
    pub fn refresh_cell_text(&mut self) {
        self.cell_text.clear();
        for table in self.tables.values() {
            let id = table.style_id.as_deref();
            let Some(style) = id.and_then(|id| self.table_styles.get(id)) else {
                continue;
            };
            let plain = |l: &crate::TableCondStyle| {
                l.rpr == RunProps::default() && l.ppr == ParagraphProps::default()
            };
            if style.conditionals.values().all(plain) {
                continue;
            }
            let size = (table.rows.len(), table.column_count());
            for (r, row) in table.rows.iter().enumerate() {
                let mut col = 0;
                for cell in &row.cells {
                    let flags = table.style_flags();
                    let next = col + usize::from(cell.grid_span.max(1));
                    let at = crate::table_style::style_column(col..next, size.1);
                    let look = style.resolve_cell(r, size.0, at, size.1, flags, &self.theme);
                    let text = std::sync::Arc::new(CellText {
                        ppr: look.ppr_override,
                        rpr: look.rpr_override,
                    });
                    for block in &cell.blocks {
                        if let Block::Paragraph(id) = block {
                            self.cell_text.insert(*id, text.clone());
                        }
                    }
                    col = next;
                }
            }
        }
    }

    pub fn dirty_paragraphs(&self) -> &BTreeSet<NodeId> {
        &self.dirty_paragraphs
    }

    pub fn clear_dirty_paragraphs(&mut self) {
        self.dirty_paragraphs.clear();
    }

    /// Forces relayout of one paragraph after its runs were previewed outside a transaction.
    pub fn mark_paragraph_dirty(&mut self, id: NodeId) {
        self.dirty_paragraphs.insert(id);
    }

    /// A copy to be laid out in another way, without what takes much room and does not show.
    pub fn copy_for_view(&mut self) -> Self {
        let undo = std::mem::take(&mut self.undo_stack);
        let media = std::mem::take(&mut self.media);
        let copy = self.clone();
        self.undo_stack = undo;
        self.media = media;
        copy
    }

    pub fn mark_all_dirty(&mut self) {
        self.dirty_paragraphs
            .extend(self.paragraphs.keys().copied());
    }

    /// Restores `backup`, which was taken without media and history. `inverse` holds the inverses
    /// of the operations applied so far, oldest first.
    fn roll_back(&mut self, backup: Self, inverse: &[DocOp]) {
        let mut media = std::mem::take(&mut self.media);
        for op in inverse.iter().rev() {
            match op {
                DocOp::AddMedia { media_id, bytes } => {
                    media.insert(media_id.clone(), bytes.clone());
                }
                DocOp::RemoveMedia { media_id } => {
                    media.remove(media_id);
                }
                _ => {}
            }
        }
        let undo_stack = std::mem::take(&mut self.undo_stack);
        let journal = std::mem::take(&mut self.journal);
        *self = backup;
        self.journal = journal;
        self.media = media;
        self.undo_stack = undo_stack;
    }

    /// Applies an atomic transaction. On ANY error in any op, rolls back the entire
    /// document state cleanly (`TC-DOM-006`).
    pub fn apply(&mut self, tx: Transaction) -> Result<AppliedTransaction, ModelError> {
        // Pictures and history can be many megabytes and an edit rarely touches them, so they are
        // kept out of the backup and rolled back separately.
        let media = std::mem::take(&mut self.media);
        let history = std::mem::take(&mut self.undo_stack);
        let backup = self.clone();
        self.media = media;
        self.undo_stack = history;
        let selection_before = tx.selection_before.unwrap_or(self.selection);
        let mut inverse_ops = Vec::with_capacity(tx.ops.len());

        let mut forward = Vec::with_capacity(tx.ops.len());
        let always_tracked = self.editing() == crate::Editing::TrackedChanges;
        let mut cleared = Cleared::default();
        let side = Side {
            beside: tx.beside,
            within: tx.within,
            filling: tx.filling,
        };
        // Decided before anything moves: an emptied control touches its neighbours.
        let apart = self.apart(side);
        for op in tx.ops {
            let edges = self.controls_beside(&op, side, &apart);
            let checked = self
                .check_protection(&op, tx.filling)
                .and_then(|()| self.check_controls(&op, tx.filling))
                .and_then(|()| self.check_beside(&op, &edges));
            if let Err(err) = checked {
                self.roll_back(backup, &inverse_ops);
                return Err(err);
            }
            let record = (tx.tracked || always_tracked) && self.track_changes;
            let mut steps = Vec::new();
            let ops = self.clear_hint(op, &edges, side, &mut cleared);
            let last = ops.len() - 1;
            for (n, op) in ops.into_iter().enumerate() {
                steps.push((op, record && n == last));
            }
            for (op, record) in steps {
                let tracked = record.then(|| self.tracked_ops(&op, &tx.date)).flatten();
                let mut steps = tracked.unwrap_or_else(|| vec![op]);
                while !steps.is_empty() {
                    let op = steps.remove(0);
                    let edges = self.controls_beside(&op, side, &apart);
                    match self.apply_single_op(&op) {
                        Ok(inv) => inverse_ops.push(inv),
                        Err(err) => {
                            self.roll_back(backup, &inverse_ops);
                            return Err(err);
                        }
                    }
                    if !edges.is_empty() {
                        steps.splice(0..0, self.beside(&op, &edges));
                    }
                    forward.push(op);
                }
            }
        }
        if let Some(name) = self.lost_control(&backup, &forward) {
            self.roll_back(backup, &inverse_ops);
            let why = format!("the control \u{201C}{name}\u{201D} cannot be deleted");
            return Err(ModelError::Protected(why));
        }
        let mut finish = self.used_up(&backup);
        if finish.is_empty() {
            finish = self.next_hint(&backup, side);
        }
        if finish.is_empty() && !tx.filling {
            finish = self.typed_dates(&backup);
        }
        while !finish.is_empty() {
            let op = finish.remove(0);
            match self.apply_single_op(&op) {
                Ok(inv) => inverse_ops.push(inv),
                Err(err) => {
                    self.roll_back(backup, &inverse_ops);
                    return Err(err);
                }
            }
            forward.push(op);
            if finish.is_empty() {
                finish = self.next_hint(&backup, side);
            }
        }

        if let Some(sel_after) = tx.selection_after {
            self.selection = Selection {
                anchor: cleared.moved(sel_after.anchor),
                head: cleared.moved(sel_after.head),
            };
        }
        self.clamp_selection();
        self.refresh_cell_text();

        // Check invariants before committing; roll back if violated.
        if let Err(inv_err) = self.check_invariants() {
            self.roll_back(backup, &inverse_ops);
            return Err(inv_err);
        }

        inverse_ops.reverse();
        let anchors = self.anchor_restoration(&backup, &inverse_ops);
        inverse_ops.extend(anchors);
        let applied = AppliedTransaction {
            label: tx.label,
            forward,
            inverse: inverse_ops,
            selection_before,
            selection_after: self.selection,
            coalesce_key: tx.coalesce_key,
            timestamp_ms: tx.timestamp_ms,
        };

        self.revision = self.revision.next();
        self.journal
            .record(&applied.forward, applied.selection_after);
        self.undo_stack.push(applied.clone());
        Ok(applied)
    }

    /// Undoes the last committed transaction, restoring exact pre-transaction DOM & selection (`INV-08`).
    pub fn undo(&mut self) -> Result<bool, ModelError> {
        if !self.signatures.is_empty() {
            return Ok(false);
        }
        let Some(tx) = self.undo_stack.undo.pop() else {
            return Ok(false);
        };
        for op in &tx.inverse {
            self.apply_single_op(op)?;
        }
        self.selection = tx.selection_before;
        self.refresh_cell_text();
        self.clamp_selection();
        self.revision = self.revision.next();
        self.journal.record(&tx.inverse, self.selection);
        self.undo_stack.redo.push(tx);
        #[cfg(debug_assertions)]
        self.check_invariants()?;
        Ok(true)
    }

    /// Redoes the last undone transaction (`INV-09`).
    pub fn redo(&mut self) -> Result<bool, ModelError> {
        if !self.signatures.is_empty() {
            return Ok(false);
        }
        let Some(tx) = self.undo_stack.redo.pop() else {
            return Ok(false);
        };
        for op in &tx.forward {
            self.apply_single_op(op)?;
        }
        self.selection = tx.selection_after;
        self.refresh_cell_text();
        self.clamp_selection();
        self.revision = self.revision.next();
        self.journal.record(&tx.forward, self.selection);
        self.undo_stack.undo.push(tx);
        #[cfg(debug_assertions)]
        self.check_invariants()?;
        Ok(true)
    }

    /// Applies an op without touching `UndoStack` (used by WAL replay & internal apply/undo/redo).
    pub fn replay_transaction_ops(
        &mut self,
        ops: &[DocOp],
        selection_after: Selection,
    ) -> Result<(), ModelError> {
        for op in ops {
            self.apply_single_op(op)?;
        }
        self.selection = selection_after;
        self.refresh_cell_text();
        self.clamp_selection();
        self.revision = self.revision.next();
        self.check_invariants()
    }

    /// Removes the paragraphs of a header, footer or note, including those in its tables.
    fn take_paragraphs(&mut self, blocks: &[Block]) -> Vec<Paragraph> {
        let mut taken = Vec::new();
        let mut pending = blocks.to_vec();
        while let Some(block) = pending.pop() {
            match block {
                Block::Paragraph(id) => taken.extend(self.paragraphs.remove(&id)),
                Block::Table(id) => pending.extend(
                    self.tables
                        .get(&id)
                        .into_iter()
                        .flat_map(|t| &t.rows)
                        .flat_map(|r| &r.cells)
                        .flat_map(|c| c.blocks.iter().copied()),
                ),
            }
        }
        taken
    }

    pub(crate) fn apply_single_op(&mut self, op: &DocOp) -> Result<DocOp, ModelError> {
        match op {
            DocOp::InsertText {
                para,
                offset,
                text,
                props,
            } => {
                let p = self
                    .paragraphs
                    .get_mut(para)
                    .ok_or(ModelError::ParagraphNotFound(*para))?;
                let len = p.logical_len();
                if *offset > len || !p.is_valid_grapheme_boundary(*offset) {
                    return Err(ModelError::InvalidOffset {
                        offset: *offset,
                        len,
                    });
                }
                let prev_runs = p.runs.clone();
                if !text.is_empty() {
                    insert_inline_at(p, *offset, InlineKind::Text(text.clone()), props.clone());
                    adjust_hyperlinks_on_insert(&mut p.hyperlinks, *offset, text.len());
                    p.normalize_runs();
                    self.adjust_bookmarks_on_insert(*para, *offset, text.len());
                    self.dirty_paragraphs.insert(*para);
                }
                Ok(DocOp::ReplaceRuns {
                    para: *para,
                    runs: prev_runs,
                })
            }
            DocOp::DeleteRange { para, start, end } => {
                let p = self
                    .paragraphs
                    .get_mut(para)
                    .ok_or(ModelError::ParagraphNotFound(*para))?;
                let len = p.logical_len();
                if start > end
                    || *end > len
                    || !p.is_valid_grapheme_boundary(*start)
                    || !p.is_valid_grapheme_boundary(*end)
                {
                    return Err(ModelError::InvalidRange {
                        start: *start,
                        end: *end,
                    });
                }
                let prev_runs = p.runs.clone();
                if start < end {
                    delete_range_in_runs(p, *start, *end);
                    adjust_hyperlinks_on_delete(&mut p.hyperlinks, *start, *end);
                    p.normalize_runs();
                    self.adjust_bookmarks_on_delete(*para, *start, *end);
                    self.dirty_paragraphs.insert(*para);
                }
                Ok(DocOp::ReplaceRuns {
                    para: *para,
                    runs: prev_runs,
                })
            }
            DocOp::ReplaceRuns { para, runs } => {
                let p = self
                    .paragraphs
                    .get_mut(para)
                    .ok_or(ModelError::ParagraphNotFound(*para))?;
                let prev = std::mem::replace(&mut p.runs, runs.clone());
                self.dirty_paragraphs.insert(*para);
                Ok(DocOp::ReplaceRuns {
                    para: *para,
                    runs: prev,
                })
            }
            DocOp::MarkRevision {
                para,
                start,
                end,
                revision,
            } => {
                let p = self
                    .paragraphs
                    .get_mut(para)
                    .ok_or(ModelError::ParagraphNotFound(*para))?;
                let len = p.logical_len();
                let on_boundaries = |at: &usize| *at <= len && p.is_valid_grapheme_boundary(*at);
                if start > end || !on_boundaries(start) || !on_boundaries(end) {
                    return Err(ModelError::InvalidRange {
                        start: *start,
                        end: *end,
                    });
                }
                let prev_runs = p.runs.clone();
                if start < end {
                    change_runs_in_range(p, *start, *end, |run| run.revision.clone_from(revision));
                    p.normalize_runs();
                    self.dirty_paragraphs.insert(*para);
                }
                Ok(DocOp::ReplaceRuns {
                    para: *para,
                    runs: prev_runs,
                })
            }
            DocOp::RestoreAnchors {
                bookmarks,
                drop_bookmarks,
                comments,
                drop_comments,
                hyperlinks,
                revisions,
                merged,
            } => {
                for id in drop_bookmarks {
                    self.bookmarks.remove(id);
                }
                for bookmark in bookmarks {
                    self.bookmarks.insert(bookmark.id, bookmark.clone());
                }
                for id in drop_comments {
                    self.comments.remove(id);
                }
                for comment in comments {
                    self.comments.insert(comment.id, comment.clone());
                }
                for (para, links) in hyperlinks {
                    if let Some(p) = self.paragraphs.get_mut(para) {
                        p.hyperlinks.clone_from(links);
                        self.dirty_paragraphs.insert(*para);
                    }
                }
                for (para, revision) in revisions {
                    if let Some(p) = self.paragraphs.get_mut(para) {
                        p.revision.clone_from(revision);
                        self.dirty_paragraphs.insert(*para);
                    }
                }
                for paragraph in merged {
                    if let Some(p) = self.paragraphs.get_mut(&paragraph.id) {
                        p.clone_from(paragraph);
                        self.dirty_paragraphs.insert(paragraph.id);
                    }
                }
                // Only ever part of an undo, which is not undone by its inverse.
                Ok(op.clone())
            }
            DocOp::MarkParagraph { para, revision } => {
                let p = self
                    .paragraphs
                    .get_mut(para)
                    .ok_or(ModelError::ParagraphNotFound(*para))?;
                let old = std::mem::replace(&mut p.revision, revision.clone());
                self.dirty_paragraphs.insert(*para);
                Ok(DocOp::MarkParagraph {
                    para: *para,
                    revision: old,
                })
            }
            DocOp::MarkRow {
                table_id,
                row,
                revision,
            } => {
                let table = self.tables.get_mut(table_id);
                let marked = table
                    .and_then(|t| t.rows.get_mut(*row))
                    .ok_or(ModelError::TableNotFound(*table_id))?;
                let old = std::mem::replace(&mut marked.revision, revision.clone());
                self.mark_all_dirty();
                Ok(DocOp::MarkRow {
                    table_id: *table_id,
                    row: *row,
                    revision: old,
                })
            }
            DocOp::InsertInline {
                para,
                offset,
                item,
                props,
            } => {
                let p = self
                    .paragraphs
                    .get_mut(para)
                    .ok_or(ModelError::ParagraphNotFound(*para))?;
                let len = p.logical_len();
                if *offset > len || !p.is_valid_grapheme_boundary(*offset) {
                    return Err(ModelError::InvalidOffset {
                        offset: *offset,
                        len,
                    });
                }
                let prev_runs = p.runs.clone();
                let added = item.logical_len();
                insert_inline_at(p, *offset, item.clone(), props.clone());
                adjust_hyperlinks_on_insert(&mut p.hyperlinks, *offset, added);
                p.normalize_runs();
                self.adjust_bookmarks_on_insert(*para, *offset, added);
                self.dirty_paragraphs.insert(*para);
                Ok(DocOp::ReplaceRuns {
                    para: *para,
                    runs: prev_runs,
                })
            }
            DocOp::FormatRange {
                para,
                start,
                end,
                delta,
            } => {
                let p = self
                    .paragraphs
                    .get_mut(para)
                    .ok_or(ModelError::ParagraphNotFound(*para))?;
                let len = p.logical_len();
                if start > end
                    || *end > len
                    || !p.is_valid_grapheme_boundary(*start)
                    || !p.is_valid_grapheme_boundary(*end)
                {
                    return Err(ModelError::InvalidRange {
                        start: *start,
                        end: *end,
                    });
                }
                let prev_runs = p.runs.clone();
                if start < end {
                    format_range_in_runs(p, *start, *end, |rpr| rpr.apply_delta(delta));
                    p.normalize_runs();
                    self.dirty_paragraphs.insert(*para);
                }
                Ok(DocOp::ReplaceRuns {
                    para: *para,
                    runs: prev_runs,
                })
            }
            DocOp::ClearDirectRunFormat { para, start, end } => {
                let p = self
                    .paragraphs
                    .get_mut(para)
                    .ok_or(ModelError::ParagraphNotFound(*para))?;
                let len = p.logical_len();
                if start > end
                    || *end > len
                    || !p.is_valid_grapheme_boundary(*start)
                    || !p.is_valid_grapheme_boundary(*end)
                {
                    return Err(ModelError::InvalidRange {
                        start: *start,
                        end: *end,
                    });
                }
                let prev_runs = p.runs.clone();
                if start < end {
                    format_range_in_runs(p, *start, *end, |rpr| {
                        *rpr = RunProps::default();
                    });
                    p.normalize_runs();
                    self.dirty_paragraphs.insert(*para);
                }
                Ok(DocOp::ReplaceRuns {
                    para: *para,
                    runs: prev_runs,
                })
            }
            DocOp::SplitParagraph {
                para,
                offset,
                new_id,
                apply_next_style,
            } => {
                if self.paragraphs.contains_key(new_id) {
                    return Err(ModelError::DuplicateNodeId(*new_id));
                }
                let (holder, blk_idx) = self
                    .holder_of(Block::Paragraph(*para))
                    .ok_or(ModelError::ParagraphNotFound(*para))?;
                let (right_runs, right_props, right_links, right_revision) = {
                    let p = self
                        .paragraphs
                        .get_mut(para)
                        .ok_or(ModelError::ParagraphNotFound(*para))?;
                    let len = p.logical_len();
                    if *offset > len || !p.is_valid_grapheme_boundary(*offset) {
                        return Err(ModelError::InvalidOffset {
                            offset: *offset,
                            len,
                        });
                    }
                    let at_end = *offset == len;
                    let right_runs = split_runs_at(p, *offset);
                    p.normalize_runs();

                    let mut right_props = p.props.clone();
                    if at_end && *apply_next_style {
                        let next_style = self.styles.next_style_for(p.props.style_id.as_deref());
                        right_props.style_id = next_style;
                    }

                    let mut right_links = Vec::new();
                    p.hyperlinks.retain_mut(|link| {
                        if link.start_offset >= *offset {
                            right_links.push(HyperlinkSpan {
                                id: link.id,
                                target: link.target.clone(),
                                tooltip: link.tooltip.clone(),
                                start_offset: link.start_offset - *offset,
                                end_offset: link.end_offset - *offset,
                            });
                            false
                        } else if link.end_offset > *offset {
                            let orig_end = link.end_offset;
                            link.end_offset = *offset;
                            right_links.push(HyperlinkSpan {
                                id: link.id,
                                target: link.target.clone(),
                                tooltip: link.tooltip.clone(),
                                start_offset: 0,
                                end_offset: orig_end - *offset,
                            });
                            true
                        } else {
                            true
                        }
                    });
                    // The old end of the paragraph is now that of the second part.
                    let right_revision = p.revision.clone();
                    p.revision.mark = None;
                    (right_runs, right_props, right_links, right_revision)
                };

                let mut right_props = right_props;
                // A list starts once.
                right_props.list_code = None;
                let mut new_para = Paragraph {
                    id: *new_id,
                    props: right_props,
                    runs: right_runs,
                    hyperlinks: right_links,
                    passthrough: None,
                    revision: right_revision,
                };
                new_para.normalize_runs();

                self.next_node_id = self.next_node_id.max(new_id.0.saturating_add(1));
                self.paragraphs.insert(*new_id, new_para);
                if let Some(blocks) = self.blocks_of_mut(holder) {
                    blocks.insert(blk_idx + 1, Block::Paragraph(*new_id));
                }

                // Shift bookmarks past split offset into `new_id`
                for bm in self.bookmarks.values_mut() {
                    // What may be changed grows with the paragraph.
                    let open = bm.editors.is_some();
                    if bm.start_para == *para
                        && (bm.start_offset > *offset || (bm.start_offset == *offset && !open))
                    {
                        bm.start_para = *new_id;
                        bm.start_offset -= *offset;
                    }
                    if bm.end_para == *para
                        && (bm.end_offset > *offset || (bm.end_offset == *offset && open))
                    {
                        bm.end_para = *new_id;
                        bm.end_offset -= *offset;
                    }
                }

                self.dirty_paragraphs.insert(*para);
                self.dirty_paragraphs.insert(*new_id);
                Ok(DocOp::MergeParagraphWithNext { para: *para })
            }
            DocOp::MergeParagraphWithNext { para } => {
                let (holder, blk_idx) = self
                    .holder_of(Block::Paragraph(*para))
                    .ok_or(ModelError::ParagraphNotFound(*para))?;
                let next_block = self
                    .blocks_of(holder)
                    .get(blk_idx + 1)
                    .copied()
                    .ok_or(ModelError::NoNextParagraph(*para))?;
                let Block::Paragraph(next_id) = next_block else {
                    return Err(ModelError::NoNextParagraph(*para));
                };

                let next_para = self
                    .paragraphs
                    .remove(&next_id)
                    .ok_or(ModelError::ParagraphNotFound(next_id))?;
                if let Some(blocks) = self.blocks_of_mut(holder) {
                    blocks.remove(blk_idx + 1);
                }

                let left_len = {
                    let left = self
                        .paragraphs
                        .get_mut(para)
                        .ok_or(ModelError::ParagraphNotFound(*para))?;
                    let left_len = left.logical_len();
                    left.revision.mark = next_para.revision.mark;
                    left.runs.extend(next_para.runs);
                    for link in next_para.hyperlinks {
                        left.hyperlinks.push(HyperlinkSpan {
                            id: link.id,
                            target: link.target,
                            tooltip: link.tooltip,
                            start_offset: link.start_offset + left_len,
                            end_offset: link.end_offset + left_len,
                        });
                    }
                    left.normalize_runs();
                    left_len
                };

                // Relocate bookmarks pointing to `next_id` back onto `para`
                for bm in self.bookmarks.values_mut() {
                    if bm.start_para == next_id {
                        bm.start_para = *para;
                        bm.start_offset += left_len;
                    }
                    if bm.end_para == next_id {
                        bm.end_para = *para;
                        bm.end_offset += left_len;
                    }
                }

                self.dirty_paragraphs.insert(*para);
                self.dirty_paragraphs.remove(&next_id);
                Ok(DocOp::SplitParagraph {
                    para: *para,
                    offset: left_len,
                    new_id: next_id,
                    apply_next_style: false,
                })
            }
            DocOp::InsertParagraph {
                section_idx,
                block_idx,
                paragraph,
            } => {
                let sec = self
                    .sections
                    .get_mut(*section_idx)
                    .ok_or(ModelError::SectionOutOfBounds(*section_idx))?;
                if *block_idx > sec.blocks.len() {
                    return Err(ModelError::BlockOutOfBounds(*block_idx));
                }
                if self.paragraphs.contains_key(&paragraph.id) {
                    return Err(ModelError::DuplicateNodeId(paragraph.id));
                }
                let id = paragraph.id;
                let mut p = paragraph.clone();
                p.normalize_runs();
                self.next_node_id = self.next_node_id.max(id.0.saturating_add(1));
                self.paragraphs.insert(id, p);
                sec.blocks.insert(*block_idx, Block::Paragraph(id));
                self.dirty_paragraphs.insert(id);
                Ok(DocOp::DeleteParagraph {
                    section_idx: *section_idx,
                    block_idx: *block_idx,
                })
            }
            DocOp::DeleteParagraph {
                section_idx,
                block_idx,
            } => {
                let sec = self
                    .sections
                    .get_mut(*section_idx)
                    .ok_or(ModelError::SectionOutOfBounds(*section_idx))?;
                if *block_idx >= sec.blocks.len() {
                    return Err(ModelError::BlockOutOfBounds(*block_idx));
                }
                if sec.blocks.len() <= 1 {
                    return Err(ModelError::CannotEmptySection);
                }
                let Block::Paragraph(id) = sec.blocks.remove(*block_idx) else {
                    return Err(ModelError::BlockOutOfBounds(*block_idx));
                };
                let removed = self
                    .paragraphs
                    .remove(&id)
                    .ok_or(ModelError::ParagraphNotFound(id))?;
                self.bookmarks
                    .retain(|_, bm| bm.start_para != id && bm.end_para != id);
                self.dirty_paragraphs.remove(&id);
                Ok(DocOp::InsertParagraph {
                    section_idx: *section_idx,
                    block_idx: *block_idx,
                    paragraph: removed,
                })
            }
            DocOp::MoveBlocks {
                section_idx,
                from,
                len,
                to,
            } => {
                let section = self
                    .sections
                    .get_mut(*section_idx)
                    .ok_or(ModelError::SectionOutOfBounds(*section_idx))?;
                let count = section.blocks.len();
                let fits = |start: usize| start.checked_add(*len).is_some_and(|end| end <= count);
                if !fits(*from) || !fits(*to) {
                    return Err(ModelError::BlockOutOfBounds((*from).max(*to)));
                }
                let moved: Vec<Block> = section.blocks.drain(*from..*from + *len).collect();
                section.blocks.splice(*to..*to, moved);
                // Numbers of lists and notes change along the way.
                self.mark_all_dirty();
                Ok(DocOp::MoveBlocks {
                    section_idx: *section_idx,
                    from: *to,
                    len: *len,
                    to: *from,
                })
            }
            DocOp::SetParagraphProps { para, props } => {
                let p = self
                    .paragraphs
                    .get_mut(para)
                    .ok_or(ModelError::ParagraphNotFound(*para))?;
                let prev = std::mem::replace(&mut p.props, props.clone());
                self.dirty_paragraphs.insert(*para);
                Ok(DocOp::SetParagraphProps {
                    para: *para,
                    props: prev,
                })
            }
            DocOp::ClearDirectParagraphFormat { para } => {
                let p = self
                    .paragraphs
                    .get_mut(para)
                    .ok_or(ModelError::ParagraphNotFound(*para))?;
                let prev = p.props.clone();
                p.props.clear_direct_keeping_style();
                self.dirty_paragraphs.insert(*para);
                Ok(DocOp::SetParagraphProps {
                    para: *para,
                    props: prev,
                })
            }
            DocOp::SetSectionProps { section_idx, props } => {
                let sec = self
                    .sections
                    .get_mut(*section_idx)
                    .ok_or(ModelError::SectionOutOfBounds(*section_idx))?;
                let prev = std::mem::replace(&mut sec.props, props.clone());
                self.mark_all_dirty();
                Ok(DocOp::SetSectionProps {
                    section_idx: *section_idx,
                    props: prev,
                })
            }
            DocOp::InsertSectionBreak {
                section_idx,
                block_idx,
                new_section_props,
                fallback_para_id,
            } => {
                if *section_idx >= self.sections.len() {
                    return Err(ModelError::SectionOutOfBounds(*section_idx));
                }
                let blk_len = self.sections[*section_idx].blocks.len();
                if *block_idx == 0 || *block_idx > blk_len {
                    return Err(ModelError::BlockOutOfBounds(*block_idx));
                }
                let mut right_blocks = self.sections[*section_idx].blocks.split_off(*block_idx);
                if right_blocks.is_empty() {
                    if self.paragraphs.contains_key(fallback_para_id) {
                        return Err(ModelError::DuplicateNodeId(*fallback_para_id));
                    }
                    self.next_node_id = self.next_node_id.max(fallback_para_id.0.saturating_add(1));
                    self.paragraphs.insert(
                        *fallback_para_id,
                        Paragraph::new(*fallback_para_id, ParagraphProps::default()),
                    );
                    right_blocks.push(Block::Paragraph(*fallback_para_id));
                }
                self.sections.insert(
                    section_idx + 1,
                    Section {
                        props: new_section_props.clone(),
                        blocks: right_blocks,
                    },
                );
                self.mark_all_dirty();
                Ok(DocOp::MergeSectionWithNext {
                    section_idx: *section_idx,
                })
            }
            DocOp::MergeSectionWithNext { section_idx } => {
                if section_idx + 1 >= self.sections.len() {
                    return Err(ModelError::SectionOutOfBounds(section_idx + 1));
                }
                let next_sec = self.sections.remove(section_idx + 1);
                let split_idx = self.sections[*section_idx].blocks.len();
                self.sections[*section_idx].blocks.extend(next_sec.blocks);
                self.mark_all_dirty();
                Ok(DocOp::InsertSectionBreak {
                    section_idx: *section_idx,
                    block_idx: split_idx,
                    new_section_props: next_sec.props,
                    fallback_para_id: self.peek_next_node_id(),
                })
            }
            DocOp::UpsertStyle { style } => {
                let prev = self
                    .styles
                    .styles
                    .insert(style.id.clone(), (**style).clone());
                if self.styles.has_cycle() {
                    match prev {
                        Some(old) => {
                            self.styles.styles.insert(old.id.clone(), old);
                        }
                        None => {
                            self.styles.styles.remove(&style.id);
                        }
                    }
                    return Err(ModelError::StyleCycle);
                }
                self.mark_all_dirty();
                match prev {
                    Some(old) => Ok(DocOp::UpsertStyle {
                        style: Box::new(old),
                    }),
                    None => Ok(DocOp::RemoveStyle {
                        style_id: style.id.clone(),
                    }),
                }
            }
            DocOp::RemoveStyle { style_id } => {
                let prev = self.styles.styles.remove(style_id);
                self.mark_all_dirty();
                match prev {
                    Some(old) => Ok(DocOp::UpsertStyle {
                        style: Box::new(old),
                    }),
                    None => Ok(DocOp::RemoveStyle {
                        style_id: style_id.clone(),
                    }),
                }
            }
            DocOp::SetTheme { theme } => {
                let prev = std::mem::replace(&mut self.theme, theme.clone());
                self.mark_all_dirty();
                Ok(DocOp::SetTheme { theme: prev })
            }
            DocOp::SetPageColor { color } => {
                let color = std::mem::replace(&mut self.settings.page_color, *color);
                self.mark_all_dirty();
                Ok(DocOp::SetPageColor { color })
            }
            DocOp::SetSettings { settings } => {
                let before = std::mem::replace(&mut self.settings, (**settings).clone());
                self.mark_all_dirty();
                Ok(DocOp::SetSettings {
                    settings: Box::new(before),
                })
            }
            DocOp::UpsertBookmark { bookmark } => {
                let prev = self.bookmarks.insert(bookmark.id, bookmark.clone());
                match prev {
                    Some(old) => Ok(DocOp::UpsertBookmark { bookmark: old }),
                    None => Ok(DocOp::RemoveBookmark { id: bookmark.id }),
                }
            }
            DocOp::RemoveBookmark { id } => {
                let prev = self.bookmarks.remove(id);
                match prev {
                    Some(old) => Ok(DocOp::UpsertBookmark { bookmark: old }),
                    None => Ok(DocOp::RemoveBookmark { id: *id }),
                }
            }
            DocOp::SetHyperlink {
                para,
                id,
                start,
                end,
                target,
                tooltip,
            } => {
                let p = self
                    .paragraphs
                    .get_mut(para)
                    .ok_or(ModelError::ParagraphNotFound(*para))?;
                let len = p.logical_len();
                if start > end || *end > len {
                    return Err(ModelError::InvalidRange {
                        start: *start,
                        end: *end,
                    });
                }
                p.hyperlinks.retain(|h| h.id != *id);
                p.hyperlinks.push(HyperlinkSpan {
                    id: *id,
                    target: target.clone(),
                    tooltip: tooltip.clone(),
                    start_offset: *start,
                    end_offset: *end,
                });
                self.dirty_paragraphs.insert(*para);
                Ok(DocOp::RemoveHyperlink {
                    para: *para,
                    id: *id,
                })
            }
            DocOp::RemoveHyperlink { para, id } => {
                let p = self
                    .paragraphs
                    .get_mut(para)
                    .ok_or(ModelError::ParagraphNotFound(*para))?;
                let prev = p
                    .hyperlinks
                    .iter()
                    .position(|h| h.id == *id)
                    .map(|idx| p.hyperlinks.remove(idx));
                self.dirty_paragraphs.insert(*para);
                match prev {
                    Some(h) => Ok(DocOp::SetHyperlink {
                        para: *para,
                        id: h.id,
                        start: h.start_offset,
                        end: h.end_offset,
                        target: h.target,
                        tooltip: h.tooltip,
                    }),
                    None => Ok(DocOp::RemoveHyperlink {
                        para: *para,
                        id: *id,
                    }),
                }
            }
            DocOp::InsertTable {
                section_idx,
                block_idx,
                table,
                owned_paragraphs,
                owned_nested_tables,
            } => {
                let sec = self
                    .sections
                    .get_mut(*section_idx)
                    .ok_or(ModelError::SectionOutOfBounds(*section_idx))?;
                if *block_idx > sec.blocks.len() {
                    return Err(ModelError::BlockOutOfBounds(*block_idx));
                }
                if self.tables.contains_key(&table.id) {
                    return Err(ModelError::DuplicateNodeId(table.id));
                }
                let tid = table.id;
                self.next_node_id = self.next_node_id.max(tid.0.saturating_add(1));
                for p in owned_paragraphs {
                    self.next_node_id = self.next_node_id.max(p.id.0.saturating_add(1));
                    let mut p = p.clone();
                    p.normalize_runs();
                    self.paragraphs.insert(p.id, p);
                }
                for nt in owned_nested_tables {
                    self.next_node_id = self.next_node_id.max(nt.id.0.saturating_add(1));
                    self.tables.insert(nt.id, nt.clone());
                }
                self.tables.insert(tid, table.clone());
                sec.blocks.insert(*block_idx, Block::Table(tid));
                self.mark_all_dirty();
                Ok(DocOp::DeleteTable {
                    section_idx: *section_idx,
                    block_idx: *block_idx,
                })
            }
            DocOp::DeleteTable {
                section_idx,
                block_idx,
            } => {
                let sec = self
                    .sections
                    .get_mut(*section_idx)
                    .ok_or(ModelError::SectionOutOfBounds(*section_idx))?;
                if *block_idx >= sec.blocks.len() {
                    return Err(ModelError::BlockOutOfBounds(*block_idx));
                }
                if sec.blocks.len() <= 1 {
                    return Err(ModelError::CannotEmptySection);
                }
                let Block::Table(tid) = sec.blocks.remove(*block_idx) else {
                    return Err(ModelError::BlockOutOfBounds(*block_idx));
                };
                let table = self
                    .tables
                    .remove(&tid)
                    .ok_or(ModelError::TableNotFound(tid))?;
                let mut owned_paragraphs = Vec::new();
                let mut owned_nested_tables = Vec::new();
                self.remove_table_descendants(
                    &table,
                    &mut owned_paragraphs,
                    &mut owned_nested_tables,
                );
                self.mark_all_dirty();
                Ok(DocOp::InsertTable {
                    section_idx: *section_idx,
                    block_idx: *block_idx,
                    table,
                    owned_paragraphs,
                    owned_nested_tables,
                })
            }
            DocOp::ReplaceTable {
                table_id,
                table,
                upsert_paragraphs,
                remove_paragraphs,
            } => {
                let prev_table = self
                    .tables
                    .get(table_id)
                    .cloned()
                    .ok_or(ModelError::TableNotFound(*table_id))?;
                let mut removed_back = Vec::new();
                for pid in remove_paragraphs {
                    if let Some(old_p) = self.paragraphs.remove(pid) {
                        removed_back.push(old_p);
                    }
                }
                let mut added_ids = Vec::new();
                for p in upsert_paragraphs {
                    self.next_node_id = self.next_node_id.max(p.id.0.saturating_add(1));
                    let mut p = p.clone();
                    p.normalize_runs();
                    if !self.paragraphs.contains_key(&p.id) {
                        added_ids.push(p.id);
                    }
                    self.paragraphs.insert(p.id, p);
                }
                self.tables.insert(*table_id, table.clone());
                self.mark_all_dirty();
                Ok(DocOp::ReplaceTable {
                    table_id: *table_id,
                    table: prev_table,
                    upsert_paragraphs: removed_back,
                    remove_paragraphs: added_ids,
                })
            }
            DocOp::StoreTables {
                tables,
                paragraphs,
                remove_tables,
                remove_paragraphs,
            } => {
                let old_tables = remove_tables.iter().filter_map(|t| self.tables.remove(t));
                let old_tables = old_tables.collect();
                let old_text = remove_paragraphs.iter();
                let old_text = old_text.filter_map(|p| self.paragraphs.remove(p)).collect();
                for table in tables {
                    self.next_node_id = self.next_node_id.max(table.id.0.saturating_add(1));
                    self.tables.insert(table.id, table.clone());
                }
                for p in paragraphs {
                    self.next_node_id = self.next_node_id.max(p.id.0.saturating_add(1));
                    let mut p = p.clone();
                    p.normalize_runs();
                    self.paragraphs.insert(p.id, p);
                }
                self.mark_all_dirty();
                Ok(DocOp::StoreTables {
                    tables: old_tables,
                    paragraphs: old_text,
                    remove_tables: tables.iter().map(|t| t.id).collect(),
                    remove_paragraphs: paragraphs.iter().map(|p| p.id).collect(),
                })
            }
            DocOp::UpsertFloat {
                float,
                owned_paragraphs,
                owned_tables,
            } => {
                for table in owned_tables {
                    self.next_node_id = self.next_node_id.max(table.id.0.saturating_add(1));
                    self.tables.insert(table.id, table.clone());
                }
                for p in owned_paragraphs {
                    self.next_node_id = self.next_node_id.max(p.id.0.saturating_add(1));
                    let mut p = p.clone();
                    p.normalize_runs();
                    self.paragraphs.insert(p.id, p);
                }
                let prev = self.floats.insert(float.id, float.clone());
                self.mark_all_dirty();
                match prev {
                    Some(old) => Ok(DocOp::UpsertFloat {
                        float: old,
                        owned_paragraphs: Vec::new(),
                        owned_tables: Vec::new(),
                    }),
                    None => Ok(DocOp::RemoveFloat { id: float.id }),
                }
            }
            DocOp::RemoveFloat { id } => {
                let prev = self.floats.remove(id);
                let mut removed_paras = Vec::new();
                let mut removed_tables = Vec::new();
                let mut pending = prev.as_ref().map_or(Vec::new(), |f| f.blocks().to_vec());
                while let Some(block) = pending.pop() {
                    match block {
                        Block::Paragraph(id) => removed_paras.extend(self.paragraphs.remove(&id)),
                        Block::Table(id) => {
                            if let Some(table) = self.tables.remove(&id) {
                                let cells = table.rows.iter().flat_map(|r| &r.cells);
                                pending.extend(cells.flat_map(|c| c.blocks.iter().copied()));
                                removed_tables.push(table);
                            }
                        }
                    }
                }
                self.mark_all_dirty();
                match prev {
                    Some(old) => Ok(DocOp::UpsertFloat {
                        float: old,
                        owned_paragraphs: removed_paras,
                        owned_tables: removed_tables,
                    }),
                    None => Ok(DocOp::RemoveFloat { id: *id }),
                }
            }
            DocOp::AddMedia { media_id, bytes } => {
                Ok(match self.media.insert(media_id.clone(), bytes.clone()) {
                    Some(old) => DocOp::AddMedia {
                        media_id: media_id.clone(),
                        bytes: std::sync::Arc::unwrap_or_clone(old),
                    },
                    None => DocOp::RemoveMedia {
                        media_id: media_id.clone(),
                    },
                })
            }
            DocOp::RemoveMedia { media_id } => Ok(match self.media.remove(media_id) {
                Some(bytes) => DocOp::AddMedia {
                    media_id: media_id.clone(),
                    bytes,
                },
                None => DocOp::RemoveMedia {
                    media_id: media_id.clone(),
                },
            }),
            DocOp::UpsertHeader {
                story,
                owned_paragraphs,
            } => {
                for p in owned_paragraphs {
                    self.next_node_id = self.next_node_id.max(p.id.0.saturating_add(1));
                    let mut p = p.clone();
                    p.normalize_runs();
                    self.paragraphs.insert(p.id, p);
                }
                let prev = self.headers.insert(story.id, story.clone());
                self.mark_all_dirty();
                match prev {
                    Some(old) => Ok(DocOp::UpsertHeader {
                        story: old,
                        owned_paragraphs: Vec::new(),
                    }),
                    None => Ok(DocOp::RemoveHeader { id: story.id }),
                }
            }
            DocOp::RemoveHeader { id } => {
                self.mark_all_dirty();
                Ok(match self.headers.remove(id) {
                    Some(story) => DocOp::UpsertHeader {
                        owned_paragraphs: self.take_paragraphs(&story.blocks),
                        story,
                    },
                    None => DocOp::RemoveHeader { id: *id },
                })
            }
            DocOp::UpsertFooter {
                story,
                owned_paragraphs,
            } => {
                for p in owned_paragraphs {
                    self.next_node_id = self.next_node_id.max(p.id.0.saturating_add(1));
                    let mut p = p.clone();
                    p.normalize_runs();
                    self.paragraphs.insert(p.id, p);
                }
                let prev = self.footers.insert(story.id, story.clone());
                self.mark_all_dirty();
                match prev {
                    Some(old) => Ok(DocOp::UpsertFooter {
                        story: old,
                        owned_paragraphs: Vec::new(),
                    }),
                    None => Ok(DocOp::RemoveFooter { id: story.id }),
                }
            }
            DocOp::RemoveFooter { id } => {
                self.mark_all_dirty();
                Ok(match self.footers.remove(id) {
                    Some(story) => DocOp::UpsertFooter {
                        owned_paragraphs: self.take_paragraphs(&story.blocks),
                        story,
                    },
                    None => DocOp::RemoveFooter { id: *id },
                })
            }
            DocOp::UpsertFootnote {
                note,
                owned_paragraphs,
            } => {
                for p in owned_paragraphs {
                    self.next_node_id = self.next_node_id.max(p.id.0.saturating_add(1));
                    let mut p = p.clone();
                    p.normalize_runs();
                    self.paragraphs.insert(p.id, p);
                }
                let prev = self.footnotes.insert(note.id, note.clone());
                self.mark_all_dirty();
                match prev {
                    Some(old) => Ok(DocOp::UpsertFootnote {
                        note: old,
                        owned_paragraphs: Vec::new(),
                    }),
                    None => Ok(DocOp::RemoveFootnote { id: note.id }),
                }
            }
            DocOp::RemoveFootnote { id } => {
                let prev = self.footnotes.remove(id);
                let mut removed_paras = Vec::new();
                if let Some(note) = &prev {
                    for blk in &note.blocks {
                        if let Block::Paragraph(pid) = blk
                            && let Some(p) = self.paragraphs.remove(pid)
                        {
                            removed_paras.push(p);
                        }
                    }
                }
                self.mark_all_dirty();
                match prev {
                    Some(old) => Ok(DocOp::UpsertFootnote {
                        note: old,
                        owned_paragraphs: removed_paras,
                    }),
                    None => Ok(DocOp::RemoveFootnote { id: *id }),
                }
            }
            DocOp::UpsertEndnote {
                note,
                owned_paragraphs,
            } => {
                for p in owned_paragraphs {
                    self.next_node_id = self.next_node_id.max(p.id.0.saturating_add(1));
                    let mut p = p.clone();
                    p.normalize_runs();
                    self.paragraphs.insert(p.id, p);
                }
                let prev = self.endnotes.insert(note.id, note.clone());
                self.mark_all_dirty();
                match prev {
                    Some(old) => Ok(DocOp::UpsertEndnote {
                        note: old,
                        owned_paragraphs: Vec::new(),
                    }),
                    None => Ok(DocOp::RemoveEndnote { id: note.id }),
                }
            }
            DocOp::RemoveEndnote { id } => {
                self.mark_all_dirty();
                Ok(match self.endnotes.remove(id) {
                    Some(note) => DocOp::UpsertEndnote {
                        owned_paragraphs: self.take_paragraphs(&note.blocks),
                        note,
                    },
                    None => DocOp::RemoveEndnote { id: *id },
                })
            }
            DocOp::UpsertComment { comment } => {
                let prev = self.comments.insert(comment.id, comment.clone());
                match prev {
                    Some(old) => Ok(DocOp::UpsertComment { comment: old }),
                    None => Ok(DocOp::RemoveComment { id: comment.id }),
                }
            }
            DocOp::RemoveComment { id } => {
                let prev = self.comments.remove(id);
                match prev {
                    Some(old) => Ok(DocOp::UpsertComment { comment: old }),
                    None => Ok(DocOp::RemoveComment { id: *id }),
                }
            }
            DocOp::SetCommentResolved { id, resolved } => {
                let prev = self.comments.get_mut(id).map(|c| {
                    let old = c.resolved;
                    c.resolved = *resolved;
                    old
                });
                Ok(DocOp::SetCommentResolved {
                    id: *id,
                    resolved: prev.unwrap_or(false),
                })
            }
            DocOp::SetNumberingRegistry { numbering } => {
                let prev = std::mem::replace(&mut self.numbering, numbering.clone());
                self.mark_all_dirty();
                Ok(DocOp::SetNumberingRegistry { numbering: prev })
            }
            DocOp::UpsertTableStyle { style } => {
                let prev = self.table_styles.insert(style.id.clone(), style.clone());
                self.mark_all_dirty();
                match prev {
                    Some(old) => Ok(DocOp::UpsertTableStyle { style: old }),
                    None => Ok(DocOp::RemoveTableStyle {
                        style_id: style.id.clone(),
                    }),
                }
            }
            DocOp::RemoveTableStyle { style_id } => {
                let prev = self.table_styles.remove(style_id);
                self.mark_all_dirty();
                match prev {
                    Some(old) => Ok(DocOp::UpsertTableStyle { style: old }),
                    None => Ok(DocOp::RemoveTableStyle {
                        style_id: style_id.clone(),
                    }),
                }
            }
            DocOp::SetTrackChanges { enabled, author } => {
                let prev_en = std::mem::replace(&mut self.track_changes, *enabled);
                let prev_au = std::mem::replace(&mut self.track_author, author.clone());
                Ok(DocOp::SetTrackChanges {
                    enabled: prev_en,
                    author: prev_au,
                })
            }
            DocOp::SetMarkupMode { mode } => {
                let prev = std::mem::replace(&mut self.markup_mode, *mode);
                self.mark_all_dirty();
                Ok(DocOp::SetMarkupMode { mode: prev })
            }
        }
    }

    fn remove_table_descendants(
        &mut self,
        table: &Table,
        out_paras: &mut Vec<Paragraph>,
        out_tables: &mut Vec<Table>,
    ) {
        for row in &table.rows {
            for cell in &row.cells {
                for blk in &cell.blocks {
                    match blk {
                        Block::Paragraph(pid) => {
                            if let Some(p) = self.paragraphs.remove(pid) {
                                out_paras.push(p);
                            }
                        }
                        Block::Table(ntid) => {
                            if let Some(nt) = self.tables.remove(ntid) {
                                self.remove_table_descendants(&nt, out_paras, out_tables);
                                out_tables.push(nt);
                            }
                        }
                    }
                }
            }
        }
    }

    pub fn find_paragraph_location(&self, id: NodeId) -> Option<(usize, usize)> {
        for (s_idx, sec) in self.sections.iter().enumerate() {
            for (b_idx, blk) in sec.blocks.iter().enumerate() {
                if *blk == Block::Paragraph(id) {
                    return Some((s_idx, b_idx));
                }
            }
        }
        None
    }

    fn adjust_bookmarks_on_insert(&mut self, para: NodeId, offset: usize, delta: usize) {
        for bm in self.bookmarks.values_mut() {
            if bm.start_para == para && bm.start_offset > offset {
                bm.start_offset += delta;
            }
            if bm.end_para == para && bm.end_offset >= offset {
                bm.end_offset += delta;
            }
        }
        for c in self.comments.values_mut() {
            if c.start_para == para && c.start_offset > offset {
                c.start_offset += delta;
            }
            if c.end_para == para && c.end_offset >= offset {
                c.end_offset += delta;
            }
        }
    }

    fn adjust_bookmarks_on_delete(&mut self, para: NodeId, start: usize, end: usize) {
        let removed = end - start;
        self.bookmarks.retain(|_, bm| {
            // If deletion spans the entire bookmark within the same paragraph, remove both start & end (TC-DOM-010)
            if bm.start_para == para
                && bm.end_para == para
                && bm.editors.is_none()
                && start <= bm.start_offset
                && end >= bm.end_offset
                // An empty control shows its hint again.
                && (bm.control.is_none() || start < bm.start_offset || end > bm.end_offset)
            {
                return false;
            }
            if bm.start_para == para {
                if bm.start_offset >= end {
                    bm.start_offset -= removed;
                } else if bm.start_offset > start {
                    bm.start_offset = start;
                }
            }
            if bm.end_para == para {
                if bm.end_offset >= end {
                    bm.end_offset -= removed;
                } else if bm.end_offset > start {
                    bm.end_offset = start;
                }
            }
            true
        });
        for c in self.comments.values_mut() {
            if c.start_para == para {
                if c.start_offset >= end {
                    c.start_offset -= removed;
                } else if c.start_offset > start {
                    c.start_offset = start;
                }
            }
            if c.end_para == para {
                if c.end_offset >= end {
                    c.end_offset -= removed;
                } else if c.end_offset > start {
                    c.end_offset = start;
                }
            }
        }
    }

    /// Puts the cursor in text that is there.
    pub fn clamp_selection(&mut self) {
        let fallback = self.first_paragraph_id();
        for pos in [&mut self.selection.anchor, &mut self.selection.head] {
            if pos.story != StoryId::Body {
                continue;
            }
            if let Some(p) = self.paragraphs.get(&pos.paragraph) {
                let len = p.logical_len();
                if pos.byte_offset > len {
                    pos.byte_offset = len;
                } else if !p.is_valid_grapheme_boundary(pos.byte_offset) {
                    pos.byte_offset = p.prev_grapheme_boundary(pos.byte_offset);
                }
            } else {
                pos.paragraph = fallback;
                pos.byte_offset = 0;
            }
        }
    }

    /// Audits structural invariants `INV-01`..`INV-12` and `INV-18`.
    pub fn check_invariants(&self) -> Result<(), ModelError> {
        // INV-12: >= 1 section, each section >= 1 block
        if self.sections.is_empty() {
            return Err(ModelError::InvariantViolation(
                "INV-12: document has zero sections".into(),
            ));
        }

        // INV-01 & INV-02: unique ownership & valid arena references
        let mut seen_paras = BTreeSet::new();
        let mut seen_tables = BTreeSet::new();
        for (s_idx, sec) in self.sections.iter().enumerate() {
            if sec.blocks.is_empty() {
                return Err(ModelError::InvariantViolation(format!(
                    "INV-12: section {s_idx} has zero blocks"
                )));
            }
            for blk in &sec.blocks {
                match blk {
                    Block::Paragraph(id) => {
                        if !self.paragraphs.contains_key(id) {
                            return Err(ModelError::InvariantViolation(format!(
                                "INV-01: dangling paragraph {id:?}"
                            )));
                        }
                        if !seen_paras.insert(*id) {
                            return Err(ModelError::InvariantViolation(format!(
                                "INV-02: paragraph {id:?} referenced more than once"
                            )));
                        }
                    }
                    Block::Table(id) => {
                        let Some(tbl) = self.tables.get(id) else {
                            return Err(ModelError::InvariantViolation(format!(
                                "INV-01: dangling table {id:?}"
                            )));
                        };
                        if !seen_tables.insert(*id) {
                            return Err(ModelError::InvariantViolation(format!(
                                "INV-02: table {id:?} referenced more than once"
                            )));
                        }
                        self.check_table_invariants(tbl, &mut seen_paras, &mut seen_tables)?;
                    }
                }
            }
        }

        // Also account for paragraphs owned by headers, footers, footnotes, endnotes, and text boxes
        for story in self.headers.values().chain(self.footers.values()) {
            self.collect_story_nodes(&story.blocks, &mut seen_paras, &mut seen_tables)?;
        }
        for note in self.footnotes.values().chain(self.endnotes.values()) {
            self.collect_story_nodes(&note.blocks, &mut seen_paras, &mut seen_tables)?;
        }
        for fl in self.floats.values() {
            if !self.paragraphs.contains_key(&fl.anchor_para) {
                return Err(ModelError::InvariantViolation(format!(
                    "INV-01: floating object {} references missing anchor_para {:?}",
                    fl.id, fl.anchor_para
                )));
            }
            for media_id in fl.media_ids() {
                if !self.media.contains_key(media_id) {
                    return Err(ModelError::InvariantViolation(format!(
                        "INV-18: float {} references dangling media `{media_id}`",
                        fl.id
                    )));
                }
            }
            self.collect_story_nodes(fl.blocks(), &mut seen_paras, &mut seen_tables)?;
        }

        if seen_paras.len() != self.paragraphs.len() {
            return Err(ModelError::InvariantViolation(
                "INV-01: orphaned paragraph exists outside document stories".into(),
            ));
        }

        // INV-03, INV-05, INV-18: runs valid, normalized, referenced media exists
        for p in self.paragraphs.values() {
            for (idx, run) in p.runs.iter().enumerate() {
                if let InlineKind::Text(s) = &run.content
                    && s.is_empty()
                    && run.passthrough.is_none()
                {
                    return Err(ModelError::InvariantViolation(format!(
                        "INV-05: empty text run in paragraph {:?}",
                        p.id
                    )));
                }
                if idx > 0 {
                    let prev = &p.runs[idx - 1];
                    if prev.props == run.props
                        && prev.revision == run.revision
                        && prev.passthrough.is_none()
                        && run.passthrough.is_none()
                        && matches!(prev.content, InlineKind::Text(_))
                        && matches!(run.content, InlineKind::Text(_))
                    {
                        return Err(ModelError::InvariantViolation(format!(
                            "INV-05: adjacent identical text runs not coalesced in {:?}",
                            p.id
                        )));
                    }
                }
                if let InlineKind::InlineImage {
                    media_id, format, ..
                } = &run.content
                    && let source = format.look.source.as_ref().map(|s| &s.media_id)
                    && let mut shown = std::iter::once(media_id).chain(source)
                    && let drawn = format.graphic.is_some()
                    && let Some(media_id) =
                        shown.find(|id| !(self.media.contains_key(*id) || drawn && id.is_empty()))
                {
                    return Err(ModelError::InvariantViolation(format!(
                        "INV-18: dangling media_id `{media_id}`"
                    )));
                }
            }
            let len = p.logical_len();
            for link in &p.hyperlinks {
                if link.start_offset > link.end_offset || link.end_offset > len {
                    return Err(ModelError::InvariantViolation(format!(
                        "INV-10: invalid hyperlink range in {:?}",
                        p.id
                    )));
                }
            }
        }

        // INV-04: selection positions valid grapheme boundaries
        for pos in [self.selection.anchor, self.selection.head] {
            if pos.story == StoryId::Body {
                let Some(p) = self.paragraphs.get(&pos.paragraph) else {
                    return Err(ModelError::InvariantViolation(format!(
                        "INV-04: selection points to missing paragraph {:?}",
                        pos.paragraph
                    )));
                };
                if !p.is_valid_grapheme_boundary(pos.byte_offset) {
                    return Err(ModelError::InvariantViolation(format!(
                        "INV-04: selection offset {} not on grapheme boundary in {:?}",
                        pos.byte_offset, pos.paragraph
                    )));
                }
            }
        }

        // INV-06: StyleRegistry acyclic
        if self.styles.has_cycle() {
            return Err(ModelError::InvariantViolation(
                "INV-06: cyclic basedOn style chain".into(),
            ));
        }

        // INV-10: Bookmark pairing & valid offsets
        for bm in self.bookmarks.values() {
            let Some(sp) = self.paragraphs.get(&bm.start_para) else {
                return Err(ModelError::InvariantViolation(format!(
                    "INV-10: bookmark {} start_para missing",
                    bm.id
                )));
            };
            let Some(ep) = self.paragraphs.get(&bm.end_para) else {
                return Err(ModelError::InvariantViolation(format!(
                    "INV-10: bookmark {} end_para missing",
                    bm.id
                )));
            };
            if bm.start_offset > sp.logical_len() || bm.end_offset > ep.logical_len() {
                return Err(ModelError::InvariantViolation(format!(
                    "INV-10: bookmark {} offset out of bounds",
                    bm.id
                )));
            }
            if bm.start_para == bm.end_para && bm.start_offset > bm.end_offset {
                return Err(ModelError::InvariantViolation(format!(
                    "INV-10: bookmark {} start > end",
                    bm.id
                )));
            }
        }

        // INV-10: Comment anchor bounds
        for c in self.comments.values() {
            let Some(sp) = self.paragraphs.get(&c.start_para) else {
                return Err(ModelError::InvariantViolation(format!(
                    "INV-10: comment {} start_para missing",
                    c.id
                )));
            };
            let Some(ep) = self.paragraphs.get(&c.end_para) else {
                return Err(ModelError::InvariantViolation(format!(
                    "INV-10: comment {} end_para missing",
                    c.id
                )));
            };
            if c.start_offset > sp.logical_len() || c.end_offset > ep.logical_len() {
                return Err(ModelError::InvariantViolation(format!(
                    "INV-10: comment {} offset out of bounds",
                    c.id
                )));
            }
        }

        Ok(())
    }

    fn collect_story_nodes(
        &self,
        blocks: &[Block],
        seen_paras: &mut BTreeSet<NodeId>,
        seen_tables: &mut BTreeSet<NodeId>,
    ) -> Result<(), ModelError> {
        for blk in blocks {
            match blk {
                Block::Paragraph(pid) => {
                    if !self.paragraphs.contains_key(pid) {
                        return Err(ModelError::InvariantViolation(format!(
                            "INV-01: dangling story paragraph {pid:?}"
                        )));
                    }
                    if !seen_paras.insert(*pid) {
                        return Err(ModelError::InvariantViolation(format!(
                            "INV-02: paragraph {pid:?} referenced more than once"
                        )));
                    }
                }
                Block::Table(tid) => {
                    let Some(tbl) = self.tables.get(tid) else {
                        return Err(ModelError::InvariantViolation(format!(
                            "INV-01: dangling story table {tid:?}"
                        )));
                    };
                    if !seen_tables.insert(*tid) {
                        return Err(ModelError::InvariantViolation(format!(
                            "INV-02: table {tid:?} referenced more than once"
                        )));
                    }
                    self.check_table_invariants(tbl, seen_paras, seen_tables)?;
                }
            }
        }
        Ok(())
    }

    fn check_table_invariants(
        &self,
        tbl: &Table,
        seen_paras: &mut BTreeSet<NodeId>,
        seen_tables: &mut BTreeSet<NodeId>,
    ) -> Result<(), ModelError> {
        let mut active_vmerge: BTreeSet<usize> = BTreeSet::new();
        for (r_idx, row) in tbl.rows.iter().enumerate() {
            let mut col_cursor = 0_usize;
            let mut next_active = BTreeSet::new();
            for cell in &row.cells {
                if cell.grid_span == 0 {
                    return Err(ModelError::InvariantViolation(format!(
                        "INV-07: zero grid_span in table {:?} row {r_idx}",
                        tbl.id
                    )));
                }
                if cell.blocks.is_empty() {
                    return Err(ModelError::InvariantViolation(format!(
                        "INV-12: empty table cell in table {:?} row {r_idx}",
                        tbl.id
                    )));
                }
                match cell.v_merge {
                    VMerge::Restart => {
                        next_active.insert(col_cursor);
                    }
                    VMerge::Continue => {
                        if !active_vmerge.contains(&col_cursor) {
                            return Err(ModelError::InvariantViolation(format!(
                                "INV-07: vMerge::Continue without Restart in table {:?} row {r_idx} col {col_cursor}",
                                tbl.id
                            )));
                        }
                        next_active.insert(col_cursor);
                    }
                    VMerge::None => {}
                }
                self.collect_story_nodes(&cell.blocks, seen_paras, seen_tables)?;
                col_cursor += usize::from(cell.grid_span);
            }
            if !tbl.grid_cols.is_empty() && col_cursor > tbl.grid_cols.len() {
                return Err(ModelError::InvariantViolation(format!(
                    "INV-07: row {r_idx} gridSpan {col_cursor} exceeds grid_cols {}",
                    tbl.grid_cols.len()
                )));
            }
            active_vmerge = next_active;
        }
        Ok(())
    }

    /// Creates and inserts a new `rows x cols` grid table into `section_idx` at `block_idx`.
    pub fn insert_table_grid(
        &mut self,
        section_idx: usize,
        block_idx: usize,
        rows: usize,
        cols: usize,
        col_widths: Vec<Twip>,
    ) -> Result<NodeId, ModelError> {
        if rows == 0 || cols == 0 {
            return Err(ModelError::InvalidTableOp(
                "table must have >= 1 row and >= 1 col".into(),
            ));
        }
        let tid = self.alloc_node_id();
        let grid_cols = if col_widths.len() == cols {
            col_widths
        } else {
            let content_w = self
                .sections
                .get(section_idx)
                .map_or(Twip(9360), |s| s.props.content_width());
            let w = Twip((content_w.0 / (cols as i32)).max(360));
            vec![w; cols]
        };
        let mut owned_paragraphs = Vec::with_capacity(rows * cols);
        let mut tbl_rows = Vec::with_capacity(rows);
        for _ in 0..rows {
            let mut cells = Vec::with_capacity(cols);
            for &cw in &grid_cols {
                let pid = self.alloc_node_id();
                owned_paragraphs.push(Paragraph::new(pid, ParagraphProps::default()));
                let mut cell = TableCell::simple(pid);
                cell.width = Some(cw);
                cells.push(cell);
            }
            tbl_rows.push(TableRow {
                is_header: false,
                cant_split: false,
                height: None,
                cells,
                ..TableRow::default()
            });
        }
        let table = Table {
            id: tid,
            style_id: Some("TableGrid".to_string()),
            auto_fit: TableAutoFit::Fixed,
            width_pct: None,
            indent: None,
            borders: CellBorders::default(),
            outer_borders: CellBorders::default(),
            cell_margins: CellMargins::default(),
            first_row: true,
            last_row: false,
            first_col: true,
            last_col: false,
            band_rows: true,
            band_cols: false,
            grid_cols,
            rows: tbl_rows,
            passthrough: None,
            ..Table::default()
        };
        self.apply(Transaction::new(
            "Insert Table",
            vec![DocOp::InsertTable {
                section_idx,
                block_idx,
                table,
                owned_paragraphs,
                owned_nested_tables: Vec::new(),
            }],
        ))?;
        Ok(tid)
    }

    /// Inserts a new row into `table_id` at `row_idx` (invertible via Undo — `TC-TBL-007`).
    pub fn table_insert_row(
        &mut self,
        table_id: NodeId,
        row_idx: usize,
    ) -> Result<Vec<NodeId>, ModelError> {
        let mut tbl = self
            .tables
            .get(&table_id)
            .cloned()
            .ok_or(ModelError::TableNotFound(table_id))?;
        let insert_at = row_idx.min(tbl.rows.len());
        let mut new_paras = Vec::new();
        tbl.insert_rows(insert_at, 1, insert_at.saturating_sub(1), |_| {
            let pid = self.alloc_node_id();
            new_paras.push(Paragraph::new(pid, ParagraphProps::default()));
            pid
        });
        let new_ids = new_paras.iter().map(|p| p.id).collect();
        self.apply(Transaction::new(
            "Insert Table Row",
            vec![DocOp::ReplaceTable {
                table_id,
                table: tbl,
                upsert_paragraphs: new_paras,
                remove_paragraphs: Vec::new(),
            }],
        ))?;
        Ok(new_ids)
    }

    /// Deletes grid column `col_idx` from `table_id`, cleanly shrinking any intersecting `gridSpan`
    /// cells without violating `INV-07` (`TC-TBL-007`).
    /// Deletes a row together with everything in it. The last row cannot be deleted.
    pub fn table_delete_row(&mut self, table_id: NodeId, row_idx: usize) -> Result<(), ModelError> {
        let mut tbl = self
            .tables
            .get(&table_id)
            .cloned()
            .ok_or(ModelError::TableNotFound(table_id))?;
        if tbl.rows.len() <= 1 || row_idx >= tbl.rows.len() {
            return Err(ModelError::InvalidTableOp("cannot delete row".into()));
        }
        let row = tbl.rows.remove(row_idx);
        // A vertically merged cell that began here now begins one row further down.
        if let Some(next) = tbl.rows.get_mut(row_idx) {
            let mut col = 0;
            for cell in &row.cells {
                if cell.v_merge == VMerge::Restart {
                    let mut at = 0;
                    for below in &mut next.cells {
                        if at == col && below.v_merge == VMerge::Continue {
                            below.v_merge = VMerge::Restart;
                        }
                        at += below.grid_span;
                    }
                }
                col += cell.grid_span;
            }
        }
        let mut remove_paragraphs = Vec::new();
        let mut pending: Vec<Block> = row.cells.into_iter().flat_map(|c| c.blocks).collect();
        while let Some(block) = pending.pop() {
            match block {
                Block::Paragraph(id) => remove_paragraphs.push(id),
                Block::Table(id) => pending.extend(
                    self.tables
                        .get(&id)
                        .into_iter()
                        .flat_map(|t| &t.rows)
                        .flat_map(|r| &r.cells)
                        .flat_map(|c| c.blocks.iter().copied()),
                ),
            }
        }
        let mut ops: Vec<DocOp> = self
            .floats
            .values()
            .filter(|fl| remove_paragraphs.contains(&fl.anchor_para))
            .map(|fl| DocOp::RemoveFloat { id: fl.id })
            .collect();
        ops.push(DocOp::ReplaceTable {
            table_id,
            table: tbl,
            upsert_paragraphs: Vec::new(),
            remove_paragraphs,
        });
        self.apply(Transaction::new("Delete Table Row", ops))?;
        Ok(())
    }

    /// Inserts a column so that it becomes grid column `at`. Cells merged across that position
    /// become wider, and the table keeps its total width.
    pub fn table_insert_col(&mut self, table_id: NodeId, at: usize) -> Result<(), ModelError> {
        let mut tbl = self
            .tables
            .get(&table_id)
            .cloned()
            .ok_or(ModelError::TableNotFound(table_id))?;
        let at = at.min(tbl.grid_cols.len());
        let mut upsert_paragraphs = Vec::new();
        tbl.insert_columns(at, 1, at.saturating_sub(1), |_| {
            let id = self.alloc_node_id();
            upsert_paragraphs.push(Paragraph::new(id, ParagraphProps::default()));
            id
        });
        self.apply(Transaction::new(
            "Insert Table Column",
            vec![DocOp::ReplaceTable {
                table_id,
                table: tbl,
                upsert_paragraphs,
                remove_paragraphs: Vec::new(),
            }],
        ))?;
        Ok(())
    }

    pub fn table_delete_col(&mut self, table_id: NodeId, col_idx: usize) -> Result<(), ModelError> {
        let mut tbl = self
            .tables
            .get(&table_id)
            .cloned()
            .ok_or(ModelError::TableNotFound(table_id))?;
        if tbl.grid_cols.len() <= 1 || col_idx >= tbl.grid_cols.len() {
            return Err(ModelError::InvalidTableOp("cannot delete column".into()));
        }
        tbl.grid_cols.remove(col_idx);
        let mut remove_paragraphs = Vec::new();
        for row in &mut tbl.rows {
            let mut cursor = 0_usize;
            let mut idx_to_remove = None;
            for (ci, cell) in row.cells.iter_mut().enumerate() {
                let span = usize::from(cell.grid_span);
                if col_idx >= cursor && col_idx < cursor + span {
                    if cell.grid_span > 1 {
                        cell.grid_span -= 1;
                    } else {
                        for blk in &cell.blocks {
                            if let Block::Paragraph(pid) = blk {
                                remove_paragraphs.push(*pid);
                            }
                        }
                        idx_to_remove = Some(ci);
                    }
                    break;
                }
                cursor += span;
            }
            if let Some(rm) = idx_to_remove {
                row.cells.remove(rm);
            }
        }
        self.apply(Transaction::new(
            "Delete Table Column",
            vec![DocOp::ReplaceTable {
                table_id,
                table: tbl,
                upsert_paragraphs: Vec::new(),
                remove_paragraphs,
            }],
        ))?;
        Ok(())
    }

    /// Merges rectangular range `(r0..=r1, c0..=c1)` in `table_id` using `gridSpan` & `vMerge` (`TC-TBL-001`).
    pub fn table_merge_cells(
        &mut self,
        table_id: NodeId,
        r0: usize,
        c0: usize,
        r1: usize,
        c1: usize,
    ) -> Result<(), ModelError> {
        let mut tbl = self
            .tables
            .get(&table_id)
            .cloned()
            .ok_or(ModelError::TableNotFound(table_id))?;
        if r0 > r1 || c0 > c1 || r1 >= tbl.rows.len() || c1 >= tbl.grid_cols.len() {
            return Err(ModelError::InvalidTableOp(
                "merge bounds out of range".into(),
            ));
        }
        let span = (c1 - c0 + 1) as u16;
        let mut remove_paragraphs = Vec::new();
        for r in r0..=r1 {
            let row = &mut tbl.rows[r];
            // Locate cell index matching grid col c0..=c1
            let mut cursor = 0_usize;
            let mut first_cell_idx = None;
            let mut absorbed_indices = Vec::new();
            for (ci, cell) in row.cells.iter().enumerate() {
                let s = usize::from(cell.grid_span);
                if cursor == c0 {
                    first_cell_idx = Some(ci);
                } else if cursor > c0 && cursor <= c1 {
                    absorbed_indices.push(ci);
                }
                cursor += s;
            }
            let Some(first_ci) = first_cell_idx else {
                return Err(ModelError::InvalidTableOp("unaligned merge start".into()));
            };
            for &abs_ci in absorbed_indices.iter().rev() {
                let removed_cell = row.cells.remove(abs_ci);
                for blk in removed_cell.blocks {
                    if let Block::Paragraph(pid) = blk {
                        remove_paragraphs.push(pid);
                    }
                }
            }
            row.cells[first_ci].grid_span = span;
            if r1 > r0 {
                row.cells[first_ci].v_merge = if r == r0 {
                    VMerge::Restart
                } else {
                    VMerge::Continue
                };
            }
        }
        self.apply(Transaction::new(
            "Merge Table Cells",
            vec![DocOp::ReplaceTable {
                table_id,
                table: tbl,
                upsert_paragraphs: Vec::new(),
                remove_paragraphs,
            }],
        ))?;
        Ok(())
    }

    /// Records a Track Changes insertion (`w:ins`) at `(para, offset)` (`TC-REV-001`).
    pub fn record_tracked_insert(
        &mut self,
        para: NodeId,
        offset: usize,
        text: &str,
        props: RunProps,
        timestamp: &str,
    ) -> Result<u32, ModelError> {
        let rev_id = self.alloc_revision_id();
        let meta = RevisionMeta {
            id: rev_id,
            author: self.track_author.clone(),
            timestamp: timestamp.to_string(),
        };
        let p = self
            .paragraphs
            .get(&para)
            .ok_or(ModelError::ParagraphNotFound(para))?;
        let mut runs = p.runs.clone();
        let new_run = Run {
            props,
            content: InlineKind::Text(text.to_string()),
            revision: Some(RunRevision {
                kind: RevisionKind::Insert,
                meta,
                prev_props: None,
                under: None,
            }),
            passthrough: None,
        };
        insert_run_at_vec(&mut runs, offset, new_run);
        self.apply(Transaction::new(
            "Tracked Insert",
            vec![DocOp::ReplaceRuns { para, runs }],
        ))?;
        Ok(rev_id)
    }

    /// Records a Track Changes deletion (`w:del`) across `start..end` (`TC-REV-001`).
    /// If the deleted text was an uncommitted insertion by the *same* author, removes it cleanly;
    /// if by a *different* author (e.g., Bob deleting Alice's insertion), marks it deleted by Bob!
    pub fn record_tracked_delete(
        &mut self,
        para: NodeId,
        start: usize,
        end: usize,
        timestamp: &str,
    ) -> Result<u32, ModelError> {
        let rev_id = self.alloc_revision_id();
        let author = self.track_author.clone();
        let meta = RevisionMeta {
            id: rev_id,
            author: author.clone(),
            timestamp: timestamp.to_string(),
        };
        let p = self
            .paragraphs
            .get(&para)
            .ok_or(ModelError::ParagraphNotFound(para))?;
        let mut out = Vec::new();
        let mut cursor = 0_usize;
        for run in &p.runs {
            let len = run.logical_len();
            let rs = cursor;
            let re = cursor + len;
            cursor = re;
            if re <= start || rs >= end {
                out.push(run.clone());
            } else if let InlineKind::Text(s) = &run.content {
                let ls = start.saturating_sub(rs);
                let le = (end - rs).min(s.len());
                if ls > 0 {
                    out.push(Run {
                        props: run.props.clone(),
                        content: InlineKind::Text(s[..ls].to_string()),
                        revision: run.revision.clone(),
                        passthrough: None,
                    });
                }
                let same_author_ins = run
                    .revision
                    .as_ref()
                    .is_some_and(|r| r.kind == RevisionKind::Insert && r.meta.author == author);
                if !same_author_ins {
                    out.push(Run {
                        props: run.props.clone(),
                        content: InlineKind::Text(s[ls..le].to_string()),
                        revision: Some(RunRevision {
                            kind: RevisionKind::Delete,
                            meta: meta.clone(),
                            prev_props: None,
                            under: None,
                        }),
                        passthrough: None,
                    });
                }
                if le < s.len() {
                    out.push(Run {
                        props: run.props.clone(),
                        content: InlineKind::Text(s[le..].to_string()),
                        revision: run.revision.clone(),
                        passthrough: None,
                    });
                }
            } else {
                out.push(run.clone());
            }
        }
        self.apply(Transaction::new(
            "Tracked Delete",
            vec![DocOp::ReplaceRuns { para, runs: out }],
        ))?;
        Ok(rev_id)
    }

    /// Records a Track Changes format change (`w:rPrChange`) across `start..end` (`TC-REV-001`).
    pub fn record_tracked_format(
        &mut self,
        para: NodeId,
        start: usize,
        end: usize,
        delta: &RunProps,
        timestamp: &str,
    ) -> Result<u32, ModelError> {
        let rev_id = self.alloc_revision_id();
        let meta = RevisionMeta {
            id: rev_id,
            author: self.track_author.clone(),
            timestamp: timestamp.to_string(),
        };
        let p = self
            .paragraphs
            .get(&para)
            .ok_or(ModelError::ParagraphNotFound(para))?;
        let mut out = Vec::new();
        let mut cursor = 0_usize;
        for run in &p.runs {
            let len = run.logical_len();
            let rs = cursor;
            let re = cursor + len;
            cursor = re;
            if re <= start || rs >= end {
                out.push(run.clone());
            } else if let InlineKind::Text(s) = &run.content {
                let ls = start.saturating_sub(rs);
                let le = (end - rs).min(s.len());
                if ls > 0 {
                    out.push(Run {
                        props: run.props.clone(),
                        content: InlineKind::Text(s[..ls].to_string()),
                        revision: run.revision.clone(),
                        passthrough: None,
                    });
                }
                let mut new_props = run.props.clone();
                new_props.apply_delta(delta);
                out.push(Run {
                    props: new_props,
                    content: InlineKind::Text(s[ls..le].to_string()),
                    revision: Some(RunRevision {
                        kind: RevisionKind::FormatChange,
                        meta: meta.clone(),
                        prev_props: Some(Box::new(run.props.clone())),
                        under: None,
                    }),
                    passthrough: None,
                });
                if le < s.len() {
                    out.push(Run {
                        props: run.props.clone(),
                        content: InlineKind::Text(s[le..].to_string()),
                        revision: run.revision.clone(),
                        passthrough: None,
                    });
                }
            } else {
                out.push(run.clone());
            }
        }
        self.apply(Transaction::new(
            "Tracked Format Change",
            vec![DocOp::ReplaceRuns { para, runs: out }],
        ))?;
        Ok(rev_id)
    }

    /// Panics with a clear diagnostic if any structural invariant fails.
    pub fn assert_invariants(&self) {
        if let Err(err) = self.check_invariants() {
            panic!("Document invariant failed: {err}");
        }
    }
}

fn insert_run_at_vec(runs: &mut Vec<Run>, offset: usize, new_run: Run) {
    let mut cursor = 0;
    for idx in 0..runs.len() {
        let len = runs[idx].logical_len();
        if offset == cursor {
            runs.insert(idx, new_run);
            return;
        }
        if offset < cursor + len {
            let local = offset - cursor;
            if let InlineKind::Text(ref mut s) = runs[idx].content {
                let tail = s.split_off(local);
                let orig_props = runs[idx].props.clone();
                let orig_rev = runs[idx].revision.clone();
                runs.insert(idx + 1, new_run);
                if !tail.is_empty() {
                    runs.insert(
                        idx + 2,
                        Run {
                            props: orig_props,
                            content: InlineKind::Text(tail),
                            revision: orig_rev,
                            passthrough: None,
                        },
                    );
                }
                return;
            }
        }
        cursor += len;
    }
    runs.push(new_run);
}

fn insert_inline_at(p: &mut Paragraph, offset: usize, item: InlineKind, props: RunProps) {
    insert_run_at_vec(
        &mut p.runs,
        offset,
        Run {
            props,
            content: item,
            revision: None,
            passthrough: None,
        },
    );
}

fn delete_range_in_runs(p: &mut Paragraph, start: usize, end: usize) {
    let mut cursor = 0;
    let mut out = Vec::with_capacity(p.runs.len());
    for run in p.runs.drain(..) {
        let len = run.logical_len();
        let run_start = cursor;
        let run_end = cursor + len;
        cursor = run_end;

        if run_end <= start || run_start >= end {
            out.push(run);
        } else if run_start >= start && run_end <= end {
            // Completely inside deleted range -> drop
        } else if let InlineKind::Text(s) = run.content {
            let local_start = start.saturating_sub(run_start);
            let local_end = (end - run_start).min(s.len());
            let mut remaining = String::with_capacity(s.len() - (local_end - local_start));
            remaining.push_str(&s[..local_start]);
            remaining.push_str(&s[local_end..]);
            if !remaining.is_empty() {
                out.push(Run {
                    props: run.props,
                    content: InlineKind::Text(remaining),
                    revision: run.revision,
                    passthrough: run.passthrough,
                });
            }
        }
    }
    p.runs = out;
}

fn format_range_in_runs(
    p: &mut Paragraph,
    start: usize,
    end: usize,
    mut mutate: impl FnMut(&mut RunProps),
) {
    change_runs_in_range(p, start, end, |run| mutate(&mut run.props));
}

/// Changes the runs in a range, splitting those that reach out of it.
fn change_runs_in_range(
    p: &mut Paragraph,
    start: usize,
    end: usize,
    mut mutate: impl FnMut(&mut Run),
) {
    let mut cursor = 0;
    let mut out = Vec::with_capacity(p.runs.len() + 2);
    for mut run in p.runs.drain(..) {
        let run_start = cursor;
        let run_end = cursor + run.logical_len();
        cursor = run_end;

        if run_end <= start || run_start >= end {
            out.push(run);
            continue;
        }
        let whole = run_start >= start && run_end <= end;
        let InlineKind::Text(s) = &run.content else {
            mutate(&mut run);
            out.push(run);
            continue;
        };
        if whole {
            mutate(&mut run);
            out.push(run);
            continue;
        }
        let from = start.saturating_sub(run_start);
        let to = (end - run_start).min(s.len());
        for (lo, hi) in [(0, from), (from, to), (to, s.len())] {
            if lo < hi {
                let mut piece = Run {
                    revision: run.revision.clone(),
                    ..Run::text(&s[lo..hi], run.props.clone())
                };
                if lo == from {
                    mutate(&mut piece);
                }
                out.push(piece);
            }
        }
    }
    p.runs = out;
}

fn split_runs_at(p: &mut Paragraph, offset: usize) -> Vec<Run> {
    let mut cursor = 0;
    let mut left = Vec::new();
    let mut right = Vec::new();
    for run in p.runs.drain(..) {
        let len = run.logical_len();
        let run_start = cursor;
        let run_end = cursor + len;
        cursor = run_end;

        if run_end <= offset {
            left.push(run);
        } else if run_start >= offset {
            right.push(run);
        } else if let InlineKind::Text(s) = run.content {
            let local = offset - run_start;
            let part = |text: &str| Run {
                revision: run.revision.clone(),
                ..Run::text(text, run.props.clone())
            };
            left.push(part(&s[..local]));
            right.push(part(&s[local..]));
        } else {
            right.push(run);
        }
    }
    p.runs = left;
    right
}

fn adjust_hyperlinks_on_insert(links: &mut [HyperlinkSpan], offset: usize, delta: usize) {
    for link in links {
        if link.start_offset >= offset {
            link.start_offset += delta;
        }
        if link.end_offset >= offset {
            link.end_offset += delta;
        }
    }
}

fn adjust_hyperlinks_on_delete(links: &mut Vec<HyperlinkSpan>, start: usize, end: usize) {
    let removed = end - start;
    links.retain_mut(|link| {
        if start <= link.start_offset && end >= link.end_offset {
            return false;
        }
        if link.start_offset >= end {
            link.start_offset -= removed;
        } else if link.start_offset > start {
            link.start_offset = start;
        }
        if link.end_offset >= end {
            link.end_offset -= removed;
        } else if link.end_offset > start {
            link.end_offset = start;
        }
        link.start_offset < link.end_offset
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::{ColorValue, StyleDef, StyleKind, ToggleProp};
    use kata_primitives::Color;
    use proptest::prelude::*;

    /// TC-DOM-002: Grapheme Cluster Boundary Editing
    #[test]
    fn tc_dom_002_grapheme_cluster_boundary_editing() {
        let mut doc = Document::new_empty();
        let p0 = doc.first_paragraph_id();
        let text = "A👨‍👩‍👧‍👦🇮🇩e\u{0301}\u{0323}Z";
        doc.apply(Transaction::new(
            "insert unicode",
            vec![DocOp::InsertText {
                para: p0,
                offset: 0,
                text: text.to_string(),
                props: RunProps::default(),
            }],
        ))
        .unwrap();

        let p = doc.paragraph(p0).unwrap();
        // Attempting to split inside ZWJ family emoji must fail cleanly
        let bad_offset = 1 + "👨".len();
        assert!(!p.is_valid_grapheme_boundary(bad_offset));
        let err = doc.apply(Transaction::new(
            "bad slice",
            vec![DocOp::DeleteRange {
                para: p0,
                start: 1,
                end: bad_offset,
            }],
        ));
        assert!(err.is_err());

        // Step forward by grapheme cluster across the whole string
        let p = doc.paragraph(p0).unwrap();
        let mut boundaries = vec![0];
        let mut cur = 0;
        while cur < p.logical_len() {
            cur = p.next_grapheme_boundary(cur);
            boundaries.push(cur);
        }
        // 5 grapheme clusters: "A", family ZWJ, flag ID, e+combining, "Z"
        assert_eq!(boundaries.len(), 6);

        // Delete the entire family emoji cluster cleanly
        doc.apply(Transaction::new(
            "delete zwj emoji",
            vec![DocOp::DeleteRange {
                para: p0,
                start: boundaries[1],
                end: boundaries[2],
            }],
        ))
        .unwrap();
        assert_eq!(
            doc.paragraph(p0).unwrap().plain_text(),
            "A🇮🇩e\u{0301}\u{0323}Z"
        );
        doc.assert_invariants();
    }

    /// TC-DOM-003 & TC-DOM-004: Paragraph Split & Merge Fidelity + Heading nextStyle rule
    #[test]
    fn tc_dom_003_and_004_split_merge_and_next_style() {
        let mut doc = Document::new_empty();
        let p0 = doc.first_paragraph_id();
        let h1_props = ParagraphProps {
            style_id: Some("Heading1".to_string()),
            ..ParagraphProps::default()
        };
        doc.apply(Transaction::new(
            "heading text",
            vec![
                DocOp::SetParagraphProps {
                    para: p0,
                    props: h1_props,
                },
                DocOp::InsertText {
                    para: p0,
                    offset: 0,
                    text: "Chapter One".to_string(),
                    props: RunProps::default(),
                },
            ],
        ))
        .unwrap();

        // Mid-paragraph split keeps Heading1 on both halves
        let mid_id = doc.alloc_node_id();
        doc.apply(Transaction::new(
            "split mid",
            vec![DocOp::SplitParagraph {
                para: p0,
                offset: 7,
                new_id: mid_id,
                apply_next_style: true,
            }],
        ))
        .unwrap();
        assert_eq!(doc.paragraph(p0).unwrap().plain_text(), "Chapter");
        assert_eq!(doc.paragraph(mid_id).unwrap().plain_text(), " One");
        assert_eq!(
            doc.paragraph(mid_id).unwrap().props.style_id.as_deref(),
            Some("Heading1")
        );

        // Undo restores single paragraph
        doc.undo().unwrap();
        assert_eq!(doc.paragraph(p0).unwrap().plain_text(), "Chapter One");
        assert_eq!(doc.paragraphs.len(), 1);

        // End-of-paragraph Enter applies w:next ("Normal")
        let end_id = doc.alloc_node_id();
        doc.apply(Transaction::new(
            "enter at end",
            vec![DocOp::SplitParagraph {
                para: p0,
                offset: 11,
                new_id: end_id,
                apply_next_style: true,
            }],
        ))
        .unwrap();
        assert_eq!(
            doc.paragraph(end_id).unwrap().props.style_id.as_deref(),
            Some("Normal")
        );
        doc.assert_invariants();
    }

    /// TC-DOM-005: Run Coalescing & Normalization
    #[test]
    fn tc_dom_005_run_coalescing() {
        let mut doc = Document::new_empty();
        let p0 = doc.first_paragraph_id();
        doc.apply(Transaction::new(
            "insert",
            vec![DocOp::InsertText {
                para: p0,
                offset: 0,
                text: "Hello World".to_string(),
                props: RunProps::default(),
            }],
        ))
        .unwrap();
        doc.apply(Transaction::new(
            "bold mid",
            vec![DocOp::FormatRange {
                para: p0,
                start: 2,
                end: 6,
                delta: RunProps {
                    bold: ToggleProp::ToggleOn,
                    ..RunProps::default()
                },
            }],
        ))
        .unwrap();
        assert_eq!(doc.paragraph(p0).unwrap().runs.len(), 3);

        doc.apply(Transaction::new(
            "clear mid",
            vec![DocOp::ClearDirectRunFormat {
                para: p0,
                start: 2,
                end: 6,
            }],
        ))
        .unwrap();
        assert_eq!(doc.paragraph(p0).unwrap().runs.len(), 1);
        assert_eq!(doc.paragraph(p0).unwrap().plain_text(), "Hello World");
        doc.assert_invariants();
    }

    /// TC-DOM-006: Compound Transaction Atomicity (Rollback on failure)
    #[test]
    fn tc_dom_006_compound_transaction_rollback() {
        let mut doc = Document::new_empty();
        let p0 = doc.first_paragraph_id();
        let before = doc.clone();

        let res = doc.apply(Transaction::new(
            "failing batch",
            vec![
                DocOp::InsertText {
                    para: p0,
                    offset: 0,
                    text: "Should be rolled back".to_string(),
                    props: RunProps::default(),
                },
                // Deliberately invalid offset triggers error
                DocOp::DeleteRange {
                    para: p0,
                    start: 5,
                    end: 999,
                },
            ],
        ));
        assert!(res.is_err());
        assert_eq!(doc, before);
    }

    /// TC-DOM-010: Bookmark Deletion Edge Cases
    #[test]
    fn tc_dom_010_bookmark_deletion_edge_cases() {
        let mut doc = Document::new_empty();
        let p0 = doc.first_paragraph_id();
        doc.apply(Transaction::new(
            "setup",
            vec![
                DocOp::InsertText {
                    para: p0,
                    offset: 0,
                    text: "0123456789".to_string(),
                    props: RunProps::default(),
                },
                DocOp::UpsertBookmark {
                    bookmark: BookmarkSpan {
                        editors: None,
                        control: None,
                        id: 1,
                        name: "bm1".to_string(),
                        start_para: p0,
                        start_offset: 3,
                        end_para: p0,
                        end_offset: 7,
                    },
                },
            ],
        ))
        .unwrap();

        // Delete inside bookmark [4..6] -> shrinks to [3..5]
        doc.apply(Transaction::new(
            "del inside",
            vec![DocOp::DeleteRange {
                para: p0,
                start: 4,
                end: 6,
            }],
        ))
        .unwrap();
        assert_eq!(doc.bookmarks[&1].start_offset, 3);
        assert_eq!(doc.bookmarks[&1].end_offset, 5);

        // Delete spanning entire bookmark [2..6] -> removes cleanly
        doc.apply(Transaction::new(
            "del spanning",
            vec![DocOp::DeleteRange {
                para: p0,
                start: 2,
                end: 6,
            }],
        ))
        .unwrap();
        assert!(!doc.bookmarks.contains_key(&1));
        doc.assert_invariants();
    }

    /// TC-STY-001, TC-STY-002, TC-STY-003, TC-STY-004:
    /// Cascade, Toggle XOR Truth Table, Cyclic Style Protection, Live Theme Switching
    #[test]
    fn tc_sty_001_to_004_cascade_xor_cycles_and_theme() {
        let mut doc = Document::new_empty();
        let p0 = doc.first_paragraph_id();

        // Heading1 sets bold=ToggleOn. Applying Strong (bold=ToggleOn) must XOR to false!
        let h1_ppr = ParagraphProps {
            style_id: Some("Heading1".to_string()),
            ..ParagraphProps::default()
        };
        let strong_rpr = RunProps {
            char_style: Some("Strong".to_string()),
            ..RunProps::default()
        };
        let resolved_xor = doc
            .styles
            .resolve_run_props(&h1_ppr, &strong_rpr, None, &doc.theme);
        assert!(
            !resolved_xor.bold,
            "Heading1(bold) XOR Strong(bold) must be false"
        );

        // ForceOff always yields false
        let force_off_rpr = RunProps {
            bold: ToggleProp::ForceOff,
            ..RunProps::default()
        };
        let resolved_off = doc
            .styles
            .resolve_run_props(&h1_ppr, &force_off_rpr, None, &doc.theme);
        assert!(!resolved_off.bold);

        // Direct ToggleOn sets true
        let direct_on_rpr = RunProps {
            char_style: Some("Strong".to_string()),
            bold: ToggleProp::ToggleOn,
            ..RunProps::default()
        };
        let resolved_direct =
            doc.styles
                .resolve_run_props(&h1_ppr, &direct_on_rpr, None, &doc.theme);
        assert!(resolved_direct.bold);

        // TC-STY-003: Cyclic style rejection (INV-06)
        doc.apply(Transaction::new(
            "style A",
            vec![DocOp::UpsertStyle {
                style: Box::new(StyleDef {
                    id: "StyleA".to_string(),
                    name: "Style A".to_string(),
                    kind: StyleKind::Paragraph,
                    based_on: Some("Normal".to_string()),
                    next: None,
                    linked_style: None,
                    is_default: false,
                    ppr: ParagraphProps::default(),
                    rpr: RunProps::default(),
                    ..StyleDef::default()
                }),
            }],
        ))
        .unwrap();
        let cyclic_err = doc.apply(Transaction::new(
            "cyclic A->A",
            vec![DocOp::UpsertStyle {
                style: Box::new(StyleDef {
                    id: "StyleA".to_string(),
                    name: "Style A".to_string(),
                    kind: StyleKind::Paragraph,
                    based_on: Some("StyleA".to_string()),
                    next: None,
                    linked_style: None,
                    is_default: false,
                    ppr: ParagraphProps::default(),
                    rpr: RunProps::default(),
                    ..StyleDef::default()
                }),
            }],
        ));
        assert!(cyclic_err.is_err());

        // TC-STY-004: Live Theme Switching updates theme-bound color without touching direct RGB
        let mut custom_theme = Theme::office_default();
        custom_theme.colors.accent1 = Color::rgb(0xCC, 0x00, 0x00);
        doc.apply(Transaction::new(
            "switch theme",
            vec![DocOp::SetTheme {
                theme: custom_theme,
            }],
        ))
        .unwrap();
        let resolved_h1 =
            doc.styles
                .resolve_run_props(&h1_ppr, &RunProps::default(), None, &doc.theme);
        assert_eq!(resolved_h1.color, Color::rgb(0xCC, 0x00, 0x00));

        let direct_rgb = RunProps {
            color: Some(ColorValue::Rgb(Color::rgb(0x11, 0x22, 0x33))),
            ..RunProps::default()
        };
        let resolved_rgb = doc
            .styles
            .resolve_run_props(&h1_ppr, &direct_rgb, None, &doc.theme);
        assert_eq!(resolved_rgb.color, Color::rgb(0x11, 0x22, 0x33));
        assert!(doc.paragraph(p0).is_some());
    }

    /// TC-DOM-009: Property-Based Random Edit + Undo/Redo Invariant Fuzzing
    #[derive(Debug, Clone)]
    enum RandomStep {
        Insert(String),
        Delete(usize, usize),
        Bold(usize, usize),
        Split(usize),
        Undo,
        Redo,
    }

    fn step_strategy() -> impl Strategy<Value = RandomStep> {
        prop_oneof![
            "[a-zA-Z0-9 ]{1,8}".prop_map(RandomStep::Insert),
            (0_usize..20, 0_usize..20).prop_map(|(a, b)| RandomStep::Delete(a, b)),
            (0_usize..20, 0_usize..20).prop_map(|(a, b)| RandomStep::Bold(a, b)),
            (0_usize..20).prop_map(RandomStep::Split),
            Just(RandomStep::Undo),
            Just(RandomStep::Redo),
        ]
    }

    proptest! {
        #[test]
        fn tc_dom_009_proptest_edit_and_undo_invariants(steps in prop::collection::vec(step_strategy(), 1..40)) {
            let mut doc = Document::new_empty();
            for step in steps {
                let p_id = doc.first_paragraph_id();
                let len = doc.paragraph(p_id).unwrap().logical_len();
                let before = doc.clone();

                match step {
                    RandomStep::Insert(s) => {
                        let tx = Transaction::new("ins", vec![DocOp::InsertText {
                            para: p_id,
                            offset: len,
                            text: s,
                            props: RunProps::default(),
                        }]);
                        doc.apply(tx).unwrap();
                        doc.assert_invariants();
                        // Verify INV-08 & INV-09 exactness on every applied step
                        let after = doc.clone();
                        doc.undo().unwrap();
                        prop_assert_eq!(&doc.paragraphs, &before.paragraphs);
                        prop_assert_eq!(&doc.sections, &before.sections);
                        doc.redo().unwrap();
                        prop_assert_eq!(&doc.paragraphs, &after.paragraphs);
                    }
                    RandomStep::Delete(a, b) if len > 0 => {
                        let start = a.min(len);
                        let end = b.min(len);
                        let (lo, hi) = if start <= end { (start, end) } else { (end, start) };
                        let p = doc.paragraph(p_id).unwrap();
                        if p.is_valid_grapheme_boundary(lo) && p.is_valid_grapheme_boundary(hi) {
                            let tx = Transaction::new("del", vec![DocOp::DeleteRange {
                                para: p_id,
                                start: lo,
                                end: hi,
                            }]);
                            doc.apply(tx).unwrap();
                            doc.assert_invariants();
                        }
                    }
                    RandomStep::Bold(a, b) if len > 0 => {
                        let start = a.min(len);
                        let end = b.min(len);
                        let (lo, hi) = if start <= end { (start, end) } else { (end, start) };
                        let p = doc.paragraph(p_id).unwrap();
                        if p.is_valid_grapheme_boundary(lo) && p.is_valid_grapheme_boundary(hi) {
                            let tx = Transaction::new("bold", vec![DocOp::FormatRange {
                                para: p_id,
                                start: lo,
                                end: hi,
                                delta: RunProps {
                                    bold: ToggleProp::ToggleOn,
                                    ..RunProps::default()
                                },
                            }]);
                            doc.apply(tx).unwrap();
                            doc.assert_invariants();
                        }
                    }
                    RandomStep::Split(off) => {
                        let pos = off.min(len);
                        if doc.paragraph(p_id).unwrap().is_valid_grapheme_boundary(pos) {
                            let new_id = doc.alloc_node_id();
                            let tx = Transaction::new("split", vec![DocOp::SplitParagraph {
                                para: p_id,
                                offset: pos,
                                new_id,
                                apply_next_style: false,
                            }]);
                            doc.apply(tx).unwrap();
                            doc.assert_invariants();
                        }
                    }
                    RandomStep::Undo => {
                        doc.undo().unwrap();
                        doc.assert_invariants();
                    }
                    RandomStep::Redo => {
                        doc.redo().unwrap();
                        doc.assert_invariants();
                    }
                    _ => {}
                }
            }
        }
    }
}
