//! Puts text from the clipboard or from another document into this one.

use std::collections::BTreeMap;

use kata_io::{ClipboardBundle, PasteMode};
use kata_model::{
    Block, ControlKind, ControlLevel, DocOp, DocPos, Document, FloatingObject, Holder, InlineKind,
    NoteStory, Paragraph, ParagraphProps, RevisionKind, Run, RunProps, Selection, Table,
    Transaction,
};
use kata_primitives::NodeId;

use crate::commands::cells::CopiedCells;
use crate::controller::AppController;

/// Where text is put in, piece by piece.
struct Place {
    /// The paragraph and position where the next piece goes.
    para: NodeId,
    offset: usize,
    /// `para` has a piece already.
    filled: bool,
    /// The text before the first piece stays as it is, and so does its paragraph.
    begun: bool,
    /// What `para` looks like once it has ended.
    look: Option<ParagraphProps>,
    /// What there is from the first paragraph on.
    made: Vec<Block>,
    /// Section and place of the first paragraph, if it is in the text itself.
    body: Option<(usize, usize)>,
    tables: Vec<Table>,
    paragraphs: Vec<Paragraph>,
    flow: Flow,
    /// The first paragraph of a table that comes in front of everything.
    first: Option<NodeId>,
}

/// What stands between the paragraphs that are put in.
#[derive(Copy, Clone, PartialEq, Eq)]
enum Flow {
    Paragraphs,
    /// A control inside of a paragraph has no room for others.
    Lines,
    Spaces,
}

impl AppController {
    pub(crate) fn paste_bundle(&mut self, bundle: &ClipboardBundle, mode: PasteMode) {
        let inside = self.control_here().and_then(|id| self.doc.control(id));
        if inside.is_some_and(|c| !c.kind.takes_blocks()) && !bundle.plain_text.is_empty() {
            let text = kata_io::import_plain_text(&bundle.plain_text);
            self.paste_document(&text, PasteMode::KeepTextOnly);
            return;
        }
        let mut plain = bundle.internal_runs.iter();
        let plain = plain
            .all(|r| matches!(r.content, InlineKind::Text(_)) && r.props == RunProps::default());
        match &bundle.blocks {
            Some(blocks) if mode != PasteMode::KeepTextOnly => {
                if let Some(copied) = only_table(blocks)
                    && self.cell_here()
                {
                    self.copied_cells = Some(copied);
                    self.paste_cells();
                    self.copied_cells = None;
                    return;
                }
                self.paste_document(blocks, mode);
            }
            None if !plain => {
                // A picture, or something copied by an older version.
                let sel = self.doc.selection;
                let (mut ops, para, offset) = self.delete_selection_ops(sel);
                let paste = bundle.to_paste_ops(&self.doc, para, offset, mode);
                if paste.is_empty() {
                    return;
                }
                let end = offset + ClipboardBundle::pasted_len(&paste);
                ops.extend(paste);
                let after = Selection::caret(DocPos::body(para, end));
                self.commit_tx(Transaction::new("Paste", ops).with_selections(sel, after));
            }
            _ if bundle.plain_text.is_empty() => {}
            _ => {
                let text = kata_io::import_plain_text(&bundle.plain_text);
                self.paste_document(&text, PasteMode::KeepTextOnly);
            }
        }
    }

    fn cell_here(&self) -> bool {
        self.find_containing_table(self.doc.selection.head.paragraph)
            .is_some()
    }

    /// Paragraphs that are copied whole bring their formatting; the text around the cursor keeps
    /// its own.
    fn paste_document(&mut self, source: &Document, mode: PasteMode) {
        let sel = self.doc.selection;
        let inside = self.control_here();
        let (mode, flow) = match inside.and_then(|id| self.doc.bookmarks.get(&id)) {
            Some(mark) => self.flow_in(mark, mode),
            None => (mode, Flow::Paragraphs),
        };
        let left = self.text_after(sel);
        let (mut ops, para, offset) = self.delete_selection_ops(sel);
        let around = self
            .doc
            .paragraph(para)
            .map(|p| p.run_props_at(offset))
            .unwrap_or_default();
        let holder = self.doc.holder_of(Block::Paragraph(para)).map(|h| h.0);
        let body = self.doc.find_paragraph_location(para);
        // Notes and objects can only belong to the text itself.
        let in_text = self.block_location(para).is_some();
        let mut copy = TextCopy::new(source, in_text);
        let mut place = Place {
            para,
            offset,
            filled: false,
            begun: offset > 0,
            look: None,
            made: vec![Block::Paragraph(para)],
            body,
            tables: Vec::new(),
            paragraphs: Vec::new(),
            flow,
            first: None,
        };
        let blocks = match holder {
            _ if flow != Flow::Paragraphs => without_tables(source),
            Some(Holder::Section(_) | Holder::Cell { .. }) => {
                let sections = source.sections.iter();
                sections.flat_map(|s| s.blocks.clone()).collect()
            }
            // Tables can go neither into headers nor into notes and text boxes.
            _ => without_tables(source),
        };
        let mut steps = Vec::new();
        for (n, block) in blocks.iter().enumerate() {
            match *block {
                Block::Paragraph(id) => {
                    let Some(text) = copy.paragraph(self, id) else {
                        continue;
                    };
                    let last = n + 1 == blocks.len();
                    let how = (mode, last && !left);
                    let begin = self.put_text(&mut steps, &mut place, text, &around, how);
                    copy.anchors.insert(id, place.para);
                    copy.begins.insert(id, begin);
                }
                Block::Table(id) => self.put_table(&mut steps, &mut place, &mut copy, id),
            }
        }
        ops.extend(copy.prepared(self));
        if let Some(Holder::Cell { table, row, cell }) = holder
            && !place.tables.is_empty()
        {
            // The cell with everything in it takes the place of the old one.
            let mut trial = self.doc.clone();
            let first = Transaction::new("", ops.clone());
            if trial.apply(first).is_ok()
                && let Some(mut new) = trial.tables.get(&table).cloned()
                && let Some(cell) = new.rows.get_mut(row).and_then(|r| r.cells.get_mut(cell))
                && let Some(at) = cell
                    .blocks
                    .iter()
                    .position(|b| *b == Block::Paragraph(para))
            {
                cell.blocks.splice(at..=at, place.made.iter().copied());
                steps.push(DocOp::StoreTables {
                    tables: std::mem::take(&mut place.tables),
                    paragraphs: std::mem::take(&mut place.paragraphs),
                    remove_tables: Vec::new(),
                    remove_paragraphs: Vec::new(),
                });
                steps.push(DocOp::ReplaceTable {
                    table_id: table,
                    table: new,
                    upsert_paragraphs: Vec::new(),
                    remove_paragraphs: Vec::new(),
                });
            }
        }
        ops.extend(steps);
        ops.extend(copy.floats(self));
        if mode != PasteMode::KeepTextOnly {
            ops.extend(copy.marks(self));
        }
        if ops.is_empty() {
            return;
        }
        if place.made.len() > 1
            && let Some(id) = inside
        {
            ops.extend(self.stretched(id, sel, &place));
        }
        let after = Selection::caret(DocPos::body(place.para, place.offset));
        let tx = Transaction::new("Paste", ops).with_selections(sel, after);
        if inside.is_some() {
            self.commit_tx(tx.within(inside));
            self.control_side = Some((inside, self.doc.selection));
        } else {
            self.commit_tx(tx);
        }
        if copy.skipped {
            self.say("Notes and floating objects cannot go here and were left out");
        }
    }

    /// How text goes into a control.
    fn flow_in(&self, mark: &kata_model::BookmarkSpan, mode: PasteMode) -> (PasteMode, Flow) {
        let len = self
            .doc
            .paragraph(mark.end_para)
            .map_or(0, Paragraph::logical_len);
        let whole = mark.start_offset == 0 && mark.end_offset == len;
        match mark.control().map(|c| &c.kind) {
            Some(ControlKind::Text { lines: true }) => (PasteMode::KeepTextOnly, Flow::Lines),
            Some(kind) if !kind.takes_blocks() => (PasteMode::KeepTextOnly, Flow::Spaces),
            Some(_) if !whole => (mode, Flow::Lines),
            _ => (mode, Flow::Paragraphs),
        }
    }

    /// The controls around the cursor, with the paragraphs that were put into them.
    fn stretched(&self, inside: u32, sel: Selection, place: &Place) -> Vec<DocOp> {
        let mut ops = Vec::new();
        let old = place.made.iter().find_map(|b| match b {
            Block::Paragraph(id) if self.doc.paragraph(*id).is_some() => Some(*id),
            _ => None,
        });
        for id in self.doc.controls_at(sel.head) {
            let Some(mut mark) = self.doc.bookmarks.get(&id).cloned() else {
                continue;
            };
            let around = id == inside || self.doc.controls_in(id).contains(&inside);
            let empty = mark.control().is_some_and(|c| c.is_empty);
            let Some(control) = mark
                .control
                .as_mut()
                .filter(|c| around && matches!(c.level, ControlLevel::Text | ControlLevel::Blocks))
            else {
                continue;
            };
            control.level = ControlLevel::Blocks;
            control.is_empty = false;
            // What stood behind the cursor stands behind what was put in.
            let ends = [sel.anchor, sel.head]
                .into_iter()
                .filter(|p| p.paragraph == mark.end_para)
                .map(|p| p.byte_offset)
                .max();
            if let Some(end) = ends {
                let rest = if empty {
                    0
                } else {
                    mark.end_offset.saturating_sub(end)
                };
                (mark.end_para, mark.end_offset) = (place.para, place.offset + rest);
            }
            if let Some(first) = place.first.filter(|_| old == Some(mark.start_para)) {
                (mark.start_para, mark.start_offset) = (first, 0);
            }
            ops.push(DocOp::UpsertBookmark { bookmark: mark });
        }
        ops
    }

    /// Whether there is text behind the selection in its last paragraph.
    fn text_after(&self, sel: Selection) -> bool {
        let ids = self.doc.story_paragraph_ids(sel.head.paragraph);
        let place = |p: DocPos| (ids.iter().position(|id| *id == p.paragraph), p.byte_offset);
        let last = if place(sel.anchor) > place(sel.head) {
            sel.anchor
        } else {
            sel.head
        };
        let len = self
            .doc
            .paragraph(last.paragraph)
            .map(Paragraph::logical_len);
        len.is_some_and(|len| last.byte_offset < len)
    }

    fn split_here(&mut self, steps: &mut Vec<DocOp>, place: &mut Place, props: &RunProps) {
        let (para, offset, props) = (place.para, place.offset, props.clone());
        if place.flow != Flow::Paragraphs {
            steps.push(if place.flow == Flow::Lines {
                DocOp::InsertInline {
                    para,
                    offset,
                    item: InlineKind::SoftBreak,
                    props,
                }
            } else {
                DocOp::InsertText {
                    para,
                    offset,
                    text: " ".into(),
                    props,
                }
            });
            place.offset += 1;
            return;
        }
        let new_id = self.doc.alloc_node_id();
        steps.push(DocOp::SplitParagraph {
            para: place.para,
            offset: place.offset,
            new_id,
            apply_next_style: false,
        });
        // Only now, so that what follows keeps the formatting it had.
        if let Some(props) = place.look.take() {
            steps.push(DocOp::SetParagraphProps {
                para: place.para,
                props,
            });
        }
        place.made.push(Block::Paragraph(new_id));
        (place.para, place.offset) = (new_id, 0);
        (place.filled, place.begun) = (false, false);
    }

    fn put_text(
        &mut self,
        steps: &mut Vec<DocOp>,
        place: &mut Place,
        text: Paragraph,
        around: &RunProps,
        (mode, ends_empty): (PasteMode, bool),
    ) -> usize {
        if place.filled {
            self.split_here(steps, place, around);
        }
        place.filled = true;
        let begin = place.offset;
        for run in text.runs {
            let props = mode.props(&run.props, around);
            let len = run.logical_len();
            let (para, offset) = (place.para, place.offset);
            match run.content {
                InlineKind::Text(text) if text.is_empty() => {}
                InlineKind::Text(text) => {
                    for (n, part) in text.split('\t').enumerate() {
                        if n > 0 {
                            steps.push(DocOp::InsertInline {
                                para,
                                offset: place.offset,
                                item: InlineKind::Tab,
                                props: props.clone(),
                            });
                            place.offset += 1;
                        }
                        if !part.is_empty() {
                            steps.push(DocOp::InsertText {
                                para,
                                offset: place.offset,
                                text: part.to_string(),
                                props: props.clone(),
                            });
                            place.offset += part.len();
                        }
                    }
                }
                item => {
                    steps.push(DocOp::InsertInline {
                        para,
                        offset,
                        item,
                        props,
                    });
                    place.offset += len;
                }
            }
        }
        if mode != PasteMode::KeepTextOnly {
            let known = self.doc.paragraph(place.para).map(|p| &p.hyperlinks);
            let used = known.into_iter().flatten().map(|l| l.id).max().unwrap_or(0);
            for (id, link) in (used + 1..).zip(text.hyperlinks) {
                steps.push(DocOp::SetHyperlink {
                    para: place.para,
                    id,
                    start: begin + link.start_offset,
                    end: begin + link.end_offset,
                    target: link.target,
                    tooltip: link.tooltip,
                });
            }
        }
        // The formatting of a paragraph belongs to its end. That of the last one is only taken
        // over if nothing follows it here.
        let mut props = text.props;
        if mode == PasteMode::MergeFormatting {
            props = ParagraphProps {
                list_ref: props.list_ref,
                ..ParagraphProps::default()
            };
        }
        if place.begun || mode == PasteMode::KeepTextOnly {
            return begin;
        }
        if !ends_empty {
            place.look = Some(props);
        } else if props != ParagraphProps::default() {
            steps.push(DocOp::SetParagraphProps {
                para: place.para,
                props,
            });
        }
        begin
    }

    fn put_table(
        &mut self,
        steps: &mut Vec<DocOp>,
        place: &mut Place,
        copy: &mut TextCopy<'_>,
        id: NodeId,
    ) {
        let mut paragraphs = Vec::new();
        let mut nested = Vec::new();
        let Some(table) = copy.table(self, id, &mut paragraphs, &mut nested) else {
            return;
        };
        if place.filled || place.offset > 0 {
            self.split_here(steps, place, &RunProps::default());
        }
        let at = place.made.len() - 1;
        if at == 0 {
            place.first = first_in(&table, &nested);
        }
        place.made.insert(at, Block::Table(table.id));
        if let Some((section_idx, first)) = place.body {
            steps.push(DocOp::InsertTable {
                section_idx,
                block_idx: first + at,
                table,
                owned_paragraphs: paragraphs,
                owned_nested_tables: nested,
            });
        } else {
            place.tables.push(table);
            place.tables.extend(nested);
            place.paragraphs.extend(paragraphs);
        }
    }

    /// Puts the text of another document after the paragraph at the cursor.
    pub(crate) fn insert_document_text(&mut self, other: &Document) {
        let head = self.doc.selection.head.paragraph;
        let Some((section_idx, first)) = self.block_location(head) else {
            self.say("Text from a file needs a place in the text itself");
            return;
        };
        let mut copy = TextCopy::new(other, true);
        copy.same_lists = false;
        let mut inserts = Vec::new();
        let mut end = None;
        for block in other.sections.iter().flat_map(|s| &s.blocks) {
            let block_idx = first + 1 + inserts.len();
            match *block {
                Block::Paragraph(id) => {
                    let Some(paragraph) = copy.paragraph(self, id) else {
                        continue;
                    };
                    copy.anchors.insert(id, paragraph.id);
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
        let mut ops = copy.prepared(self);
        ops.extend(inserts);
        ops.extend(copy.floats(self));
        ops.extend(copy.marks(self));
        let sel = self.doc.selection;
        let after = end.map_or(sel, Selection::caret);
        self.commit_tx(Transaction::new("Text from File", ops).with_selections(sel, after));
        self.say("Inserted the text");
    }
}

impl AppController {
    /// Changes that put a copy of an item of a repeating section behind it, and the first
    /// paragraph of the copy.
    pub(crate) fn copy_item(
        &mut self,
        item: u32,
        section: Option<u32>,
    ) -> Option<(Vec<DocOp>, NodeId)> {
        let source = self.doc.clone();
        let mark = source.bookmarks.get(&item)?.clone();
        let level = mark.control()?.level;
        let mut copy = TextCopy::new(&source, true);
        let (mut paragraphs, mut tables) = (Vec::new(), Vec::new());
        let mut steps = Vec::new();
        let made: Vec<Block>;
        if level == ControlLevel::Rows {
            let (table_id, ..) = self.find_containing_table(mark.start_para)?;
            let mut table = source.tables.get(&table_id)?.clone();
            let (first, last) = source.rows_marked(&table, &mark)?;
            let mut rows = table.rows[first..=last].to_vec();
            for cell in rows.iter_mut().flat_map(|r| &mut r.cells) {
                let blocks = std::mem::take(&mut cell.blocks);
                cell.blocks = copy.blocks(self, blocks, &mut paragraphs, &mut tables);
            }
            for row in &mut rows {
                row.revision = None;
            }
            let cells = rows.iter().flat_map(|r| &r.cells);
            made = cells.flat_map(|c| c.blocks.clone()).collect();
            let behind = last + 1;
            table.rows.splice(behind..behind, rows);
            steps.push(DocOp::StoreTables {
                tables,
                paragraphs,
                remove_tables: Vec::new(),
                remove_paragraphs: Vec::new(),
            });
            steps.push(DocOp::ReplaceTable {
                table_id,
                table,
                upsert_paragraphs: Vec::new(),
                remove_paragraphs: Vec::new(),
            });
        } else {
            let (holder, first, last) = self.blocks_of_mark(&mark)?;
            let old = source.blocks_of(holder).get(first..=last)?.to_vec();
            made = copy.blocks(self, old, &mut paragraphs, &mut tables);
            match holder {
                Holder::Section(section_idx) => {
                    // Tables inside of others go with the outer one.
                    let mut nested = tables;
                    let mut inner = paragraphs;
                    for (n, block) in made.iter().enumerate() {
                        let block_idx = last + 1 + n;
                        match block {
                            Block::Paragraph(id) => {
                                let at = inner.iter().position(|p| p.id == *id)?;
                                steps.push(DocOp::InsertParagraph {
                                    section_idx,
                                    block_idx,
                                    paragraph: inner.remove(at),
                                });
                            }
                            Block::Table(id) => {
                                let at = nested.iter().position(|t| t.id == *id)?;
                                let table = nested.remove(at);
                                let mut ids = Vec::new();
                                let mut tables = Vec::new();
                                parts_of(&table, &nested, &mut ids, &mut tables);
                                let (own, rest) =
                                    inner.into_iter().partition(|p| ids.contains(&p.id));
                                inner = rest;
                                let (own_tables, rest) =
                                    nested.into_iter().partition(|t| tables.contains(&t.id));
                                nested = rest;
                                steps.push(DocOp::InsertTable {
                                    section_idx,
                                    block_idx,
                                    table,
                                    owned_paragraphs: own,
                                    owned_nested_tables: own_tables,
                                });
                            }
                        }
                    }
                }
                Holder::Cell { table, row, cell } => {
                    let mut new = source.tables.get(&table)?.clone();
                    let blocks = &mut new.rows.get_mut(row)?.cells.get_mut(cell)?.blocks;
                    let behind = last + 1;
                    blocks.splice(behind..behind, made.iter().copied());
                    steps.push(DocOp::StoreTables {
                        tables,
                        paragraphs,
                        remove_tables: Vec::new(),
                        remove_paragraphs: Vec::new(),
                    });
                    steps.push(DocOp::ReplaceTable {
                        table_id: table,
                        table: new,
                        upsert_paragraphs: Vec::new(),
                        remove_paragraphs: Vec::new(),
                    });
                }
                _ => return None,
            }
        }
        let mut ops = copy.prepared(self);
        ops.extend(steps);
        ops.extend(copy.floats(self));
        // Controls of the copy, which are empty again
        let inside = source.controls_in(item);
        let wanted = |b: &&kata_model::BookmarkSpan| b.id == item || inside.contains(&b.id);
        let first_id = self.doc.next_mark_id();
        let mut emptied = Vec::new();
        for (n, old) in source.bookmarks.values().filter(wanted).enumerate() {
            let place = |id: NodeId| copy.anchors.get(&id).copied();
            let mut new = old.clone();
            new.id = first_id + n as u32;
            (new.start_para, new.end_para) = (place(old.start_para)?, place(old.end_para)?);
            let control = new.control.as_mut()?;
            control.number = None;
            let fills = !matches!(
                control.kind,
                ControlKind::Item | ControlKind::Group | ControlKind::Repeating { .. }
            );
            if fills
                && !control.is_empty
                && !control.fixed
                && old.start_para == old.end_para
                && !old.is_blank()
                && source.controls_in(old.id).is_empty()
            {
                emptied.push((new.start_para, new.start_offset, new.end_offset));
            }
            ops.push(DocOp::UpsertBookmark { bookmark: new });
        }
        emptied.sort_unstable_by_key(|e| std::cmp::Reverse(e.1));
        for (para, start, end) in emptied {
            ops.push(DocOp::DeleteRange { para, start, end });
        }
        // The section grows if this was its last item.
        let last = *copy.anchors.get(&mark.end_para)?;
        if let Some(mut outer) = section.and_then(|s| source.bookmarks.get(&s).cloned())
            && outer.end_para == mark.end_para
        {
            outer.end_para = last;
            outer.end_offset = mark.end_offset;
            let at = ops
                .iter()
                .position(|op| matches!(op, DocOp::UpsertBookmark { .. }));
            ops.insert(
                at.unwrap_or(ops.len()),
                DocOp::UpsertBookmark { bookmark: outer },
            );
        }
        let first = *copy.anchors.get(&mark.start_para)?;
        made.first()?;
        Some((ops, first))
    }
}

fn first_in(table: &Table, all: &[Table]) -> Option<NodeId> {
    match *table.rows.first()?.cells.first()?.blocks.first()? {
        Block::Paragraph(id) => Some(id),
        Block::Table(id) => first_in(all.iter().find(|t| t.id == id)?, all),
    }
}

/// Paragraphs and tables inside of a table.
fn parts_of(table: &Table, all: &[Table], ids: &mut Vec<NodeId>, tables: &mut Vec<NodeId>) {
    let cells = table.rows.iter().flat_map(|r| &r.cells);
    for block in cells.flat_map(|c| &c.blocks) {
        match block {
            Block::Paragraph(id) => ids.push(*id),
            Block::Table(id) => {
                tables.push(*id);
                if let Some(inner) = all.iter().find(|t| t.id == *id) {
                    parts_of(inner, all, ids, tables);
                }
            }
        }
    }
}

/// The table, if there is nothing else.
fn only_table(doc: &Document) -> Option<CopiedCells> {
    let [Block::Table(id), Block::Paragraph(after)] = doc.sections.first()?.blocks.as_slice()
    else {
        return None;
    };
    if doc.paragraph(*after).is_some_and(|p| !p.runs.is_empty()) {
        return None;
    }
    let table = doc.tables.get(id)?.clone();
    let cells = table.rows.iter().flat_map(|r| &r.cells);
    let mut paragraphs = Vec::new();
    for block in cells.flat_map(|c| &c.blocks) {
        match block {
            Block::Paragraph(id) => paragraphs.extend(doc.paragraph(*id).cloned()),
            Block::Table(_) => return None,
        }
    }
    let plain = paragraphs.iter().flat_map(|p| &p.runs).all(|r| {
        !matches!(
            r.content,
            InlineKind::InlineImage { .. } | InlineKind::FootnoteRef(_) | InlineKind::EndnoteRef(_)
        )
    });
    let listed = paragraphs.iter().any(|p| p.props.list_ref.is_some());
    (plain && !listed).then_some(CopiedCells { table, paragraphs })
}

/// All paragraphs, with those in tables one after the other.
fn without_tables(doc: &Document) -> Vec<Block> {
    let ids = doc.all_editable_paragraph_ids();
    ids.into_iter().map(Block::Paragraph).collect()
}

/// Copies text from one document to another with ids, styles, lists and pictures that fit there.
struct TextCopy<'a> {
    source: &'a Document,
    ops: Vec<DocOp>,
    styles: Vec<String>,
    media: BTreeMap<String, String>,
    lists: BTreeMap<u32, u32>,
    numbering: kata_model::NumberingRegistry,
    /// Lists that both have are the same list and count on.
    same_lists: bool,
    /// Notes and objects can come along.
    in_text: bool,
    /// Where the paragraphs that objects are attached to are now.
    anchors: BTreeMap<NodeId, NodeId>,
    /// Where text of a paragraph begins in its new one, and what was left out of it: place and
    /// length.
    begins: BTreeMap<NodeId, usize>,
    left_out: BTreeMap<NodeId, Vec<(usize, usize)>>,
    footnotes: u32,
    endnotes: u32,
    skipped: bool,
}

impl<'a> TextCopy<'a> {
    fn new(source: &'a Document, in_text: bool) -> Self {
        Self {
            source,
            ops: Vec::new(),
            styles: Vec::new(),
            media: BTreeMap::new(),
            lists: BTreeMap::new(),
            numbering: kata_model::NumberingRegistry::default(),
            same_lists: true,
            in_text,
            anchors: BTreeMap::new(),
            begins: BTreeMap::new(),
            left_out: BTreeMap::new(),
            footnotes: 0,
            endnotes: 0,
            skipped: false,
        }
    }

    /// What has to be there before the text.
    fn prepared(&mut self, ctrl: &AppController) -> Vec<DocOp> {
        let mut ops = std::mem::take(&mut self.ops);
        if self.numbering != ctrl.doc.numbering && !self.lists.is_empty() {
            ops.push(DocOp::SetNumberingRegistry {
                numbering: self.numbering.clone(),
            });
        }
        ops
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
        self.ops.push(DocOp::UpsertStyle {
            style: Box::new(style),
        });
    }

    fn list(&mut self, ctrl: &AppController, num_id: u32) -> Option<u32> {
        if let Some(known) = self.lists.get(&num_id) {
            return Some(*known);
        }
        let lists = &self.source.numbering;
        let mut num = lists.nums.get(&num_id)?.clone();
        let mut kind = lists.abstract_nums.get(&num.abstract_num_id)?.clone();
        // A list that is in this document already goes on.
        let own = &ctrl.doc.numbering;
        if self.same_lists
            && own.nums.get(&num_id) == Some(&num)
            && own.abstract_nums.get(&num.abstract_num_id) == Some(&kind)
        {
            return Some(num_id);
        }
        if self.lists.is_empty() {
            self.numbering = own.clone();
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

    /// Copies a note and gives the id of the copy.
    fn note(&mut self, ctrl: &mut AppController, id: u32, end: bool) -> Option<u32> {
        let (from, there, count) = if end {
            (
                &self.source.endnotes,
                &ctrl.doc.endnotes,
                &mut self.endnotes,
            )
        } else {
            (
                &self.source.footnotes,
                &ctrl.doc.footnotes,
                &mut self.footnotes,
            )
        };
        let note = from.get(&id)?;
        *count += 1;
        let id = there.keys().next_back().map_or(0, |last| *last) + *count;
        let mut owned_paragraphs = Vec::new();
        for block in &note.blocks {
            if let Block::Paragraph(p) = block {
                owned_paragraphs.extend(self.paragraph(ctrl, *p));
            }
        }
        let note = NoteStory {
            id,
            blocks: owned_paragraphs
                .iter()
                .map(|p| Block::Paragraph(p.id))
                .collect(),
            mark: note.mark.clone(),
        };
        if note.blocks.is_empty() {
            return None;
        }
        self.ops.push(if end {
            DocOp::UpsertEndnote {
                note,
                owned_paragraphs,
            }
        } else {
            DocOp::UpsertFootnote {
                note,
                owned_paragraphs,
            }
        });
        Some(id)
    }

    fn inline(&mut self, ctrl: &mut AppController, item: &mut InlineKind) -> Option<()> {
        match item {
            InlineKind::FootnoteRef(_) | InlineKind::EndnoteRef(_) if !self.in_text => {
                self.skipped = true;
                return None;
            }
            InlineKind::FootnoteRef(id) => *id = self.note(ctrl, *id, false)?,
            InlineKind::EndnoteRef(id) => *id = self.note(ctrl, *id, true)?,
            InlineKind::InlineImage {
                media_id, format, ..
            } => {
                if !media_id.is_empty() {
                    *media_id = self.picture(ctrl, media_id)?;
                }
                let others: Vec<String> = format.other_media().map(str::to_string).collect();
                for old in others {
                    let new = self.picture(ctrl, &old)?;
                    format.rename_media(&old, &new);
                }
            }
            _ => {}
        }
        Some(())
    }

    fn paragraph(&mut self, ctrl: &mut AppController, id: NodeId) -> Option<Paragraph> {
        let mut p = self.source.paragraph(id)?.clone();
        p.id = ctrl.doc.alloc_node_id();
        p.passthrough = None;
        p.revision = kata_model::ParagraphRevision::default();
        if let Some(style) = p.props.style_id.clone() {
            self.style(ctrl, &style);
        }
        if let Some(list) = &mut p.props.list_ref {
            match self.list(ctrl, list.num_id) {
                Some(num_id) => list.num_id = num_id,
                None => p.props.list_ref = None,
            }
        }
        let mut runs: Vec<Run> = Vec::with_capacity(p.runs.len());
        let mut at = 0;
        for mut run in std::mem::take(&mut p.runs) {
            let len = run.logical_len();
            let deleted = run
                .revision
                .take()
                .is_some_and(|r| r.kind == RevisionKind::Delete);
            run.passthrough = None;
            if let Some(style) = run.props.char_style.clone() {
                self.style(ctrl, &style);
            }
            if !deleted && self.inline(ctrl, &mut run.content).is_some() {
                at += len;
                runs.push(run);
                continue;
            }
            self.left_out.entry(id).or_default().push((at, len));
            // Links move along with the text behind what is left out.
            for link in &mut p.hyperlinks {
                link.start_offset -= link.start_offset.saturating_sub(at).min(len);
                link.end_offset -= link.end_offset.saturating_sub(at).min(len);
            }
        }
        p.hyperlinks.retain(|l| l.start_offset < l.end_offset);
        p.runs = runs;
        Some(p)
    }

    fn blocks(
        &mut self,
        ctrl: &mut AppController,
        blocks: Vec<Block>,
        paragraphs: &mut Vec<Paragraph>,
        tables: &mut Vec<Table>,
    ) -> Vec<Block> {
        let mut new = Vec::with_capacity(blocks.len());
        for block in blocks {
            match block {
                Block::Paragraph(id) => {
                    let p = self.paragraph(ctrl, id);
                    let p = p.unwrap_or_else(|| {
                        Paragraph::new(ctrl.doc.alloc_node_id(), ParagraphProps::default())
                    });
                    self.anchors.insert(id, p.id);
                    new.push(Block::Paragraph(p.id));
                    paragraphs.push(p);
                }
                Block::Table(t) => {
                    if let Some(inner) = self.table(ctrl, t, paragraphs, tables) {
                        new.push(Block::Table(inner.id));
                        tables.push(inner);
                    }
                }
            }
        }
        new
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
        if let Some(style) = &table.style_id
            && !ctrl.doc.table_styles.contains_key(style)
            && let Some(style) = self.source.table_styles.get(style)
        {
            let style = style.clone();
            self.ops.push(DocOp::UpsertTableStyle { style });
        }
        for cell in table.rows.iter_mut().flat_map(|r| &mut r.cells) {
            let blocks = std::mem::take(&mut cell.blocks);
            cell.blocks = self.blocks(ctrl, blocks, paragraphs, nested);
        }
        Some(table)
    }

    /// Bookmarks and controls of the text that was copied. A name can only be there once.
    fn marks(&self, ctrl: &AppController) -> Vec<DocOp> {
        let here = ctrl.control_here().and_then(|id| ctrl.doc.control(id));
        let takes_controls = here.is_none_or(|c| c.kind.takes_blocks());
        let place = |id: NodeId, offset: usize| {
            let left_out = self.left_out.get(&id).map_or(&[][..], Vec::as_slice);
            let gone: usize = left_out
                .iter()
                .map(|(at, len)| offset.saturating_sub(*at).min(*len))
                .sum();
            let begin = self.begins.get(&id).copied().unwrap_or(0);
            Some((*self.anchors.get(&id)?, begin + offset - gone))
        };
        let taken = |name: &str| ctrl.doc.bookmarks.values().any(|b| b.name == name);
        let mut ops = Vec::new();
        let first = ctrl.doc.next_mark_id();
        for old in self.source.bookmarks.values() {
            let fits = match &old.control {
                Some(_) => takes_controls,
                None => old.editors.is_none() && !taken(&old.name),
            };
            let ends = (
                place(old.start_para, old.start_offset),
                place(old.end_para, old.end_offset),
            );
            let (true, (Some(start), Some(end))) = (fits, ends) else {
                continue;
            };
            let mut mark = old.clone();
            mark.id = first + ops.len() as u32;
            (mark.start_para, mark.start_offset) = start;
            (mark.end_para, mark.end_offset) = end;
            if let Some(control) = &mut mark.control {
                control.number = None;
            }
            ops.push(DocOp::UpsertBookmark { bookmark: mark });
        }
        ops
    }

    /// Objects attached to the text that was copied.
    fn floats(&mut self, ctrl: &mut AppController) -> Vec<DocOp> {
        let source = self.source;
        let mut ops = Vec::new();
        let fitting = |f: &&FloatingObject| self.anchors.contains_key(&f.anchor_para);
        let floats: Vec<&FloatingObject> = source.floats.values().filter(fitting).collect();
        if floats.is_empty() {
            return ops;
        }
        if !self.in_text {
            self.skipped = true;
            return ops;
        }
        let first = ctrl.next_float_id();
        let ids: BTreeMap<u32, u32> = floats.iter().map(|f| f.id).zip(first..).collect();
        let (first_group, top) = (ctrl.next_group(), ctrl.top_layer());
        let mut groups: BTreeMap<u32, u32> = BTreeMap::new();
        for (n, old) in floats.into_iter().enumerate() {
            let mut float = old.clone();
            float.id = ids[&old.id];
            float.anchor_para = self.anchors[&old.anchor_para];
            float.z = top + n as i64;
            float.revision = None;
            float.group = float.group.map(|g| {
                let next = first_group + groups.len() as u32;
                *groups.entry(g).or_insert(next)
            });
            let mut names: Vec<String> = float.media_ids().map(ToString::to_string).collect();
            names.dedup();
            for name in names {
                if let Some(new) = self.picture(ctrl, &name).filter(|new| *new != name) {
                    float.rename_media(&name, &new);
                }
            }
            let (mut owned_paragraphs, mut owned_tables) = (Vec::new(), Vec::new());
            if let Some(shape) = float.shape_mut() {
                shape.next = shape.next.and_then(|n| ids.get(&n).copied());
                let blocks = std::mem::take(&mut shape.blocks);
                shape.blocks = self.blocks(ctrl, blocks, &mut owned_paragraphs, &mut owned_tables);
            }
            ops.append(&mut self.ops);
            ops.push(DocOp::UpsertFloat {
                float,
                owned_paragraphs,
                owned_tables,
            });
        }
        ops
    }
}
