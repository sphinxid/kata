//! Tracked changes: what an edit becomes while they are recorded, and settling them.

use std::collections::{BTreeMap, BTreeSet};

use kata_primitives::NodeId;

use crate::document::{Document, Holder, ModelError};
use crate::node::{Block, FloatingObject, Paragraph, Run, Table, TableRow, VMerge};
use crate::ops::{DocOp, Transaction};
use crate::review::{
    ChangeLook, ChangeShown, MarkupDisplayMode, ParagraphRevision, RevisionKind, RevisionMeta,
    RunRevision,
};
use crate::style::{ParagraphProps, RunProps};

/// The runs of a paragraph that overlap a range, with the part inside it.
fn pieces(p: &Paragraph, start: usize, end: usize) -> impl Iterator<Item = (usize, usize, &Run)> {
    let mut at = 0;
    p.runs.iter().filter_map(move |run| {
        let from = at;
        at += run.logical_len();
        let (lo, hi) = (from.max(start), at.min(end));
        (lo < hi).then_some((lo, hi, run))
    })
}

impl Paragraph {
    /// The change of the character behind `offset`.
    pub fn change_at(&self, offset: usize) -> Option<&RunRevision> {
        pieces(self, offset, offset + 1).find_map(|(_, _, run)| run.revision.as_ref())
    }

    /// Whether the character behind `offset` is only kept as a tracked deletion.
    pub fn is_deleted_at(&self, offset: usize) -> bool {
        let mut runs = pieces(self, offset, offset + 1);
        runs.any(|(_, _, run)| run.is_marked(RevisionKind::Delete))
    }
}

impl Run {
    pub fn is_marked(&self, kind: RevisionKind) -> bool {
        self.revision.as_ref().is_some_and(|r| r.kind == kind)
    }
}

/// A part of the document that a tracked change is about.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ChangePart {
    Text {
        para: NodeId,
        start: usize,
        end: usize,
    },
    /// The end of a paragraph
    Mark(NodeId),
    /// The format of a paragraph
    Format(NodeId),
    Row {
        table: NodeId,
        row: usize,
    },
    Object(u32),
}

/// A tracked change as a reader sees it: what one person did in one go at one place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub kind: RevisionKind,
    pub meta: RevisionMeta,
    pub parts: Vec<ChangePart>,
}

impl Change {
    /// The paragraph where the change is.
    pub fn place(&self, doc: &Document) -> Option<(NodeId, usize)> {
        match self.parts.first()? {
            ChangePart::Text { para, start, .. } => Some((*para, *start)),
            ChangePart::Mark(para) => Some((*para, doc.paragraph(*para)?.logical_len())),
            ChangePart::Format(para) => Some((*para, 0)),
            ChangePart::Row { table, row } => {
                let row = doc.tables.get(table)?.rows.get(*row)?;
                Some((first_paragraph(doc, &row.cells.first()?.blocks)?, 0))
            }
            ChangePart::Object(id) => Some((doc.floats.get(id)?.anchor_para, 0)),
        }
    }
}

fn first_paragraph(doc: &Document, blocks: &[Block]) -> Option<NodeId> {
    match blocks.first()? {
        Block::Paragraph(id) => Some(*id),
        Block::Table(id) => {
            let cell = doc.tables.get(id)?.rows.first()?.cells.first()?;
            first_paragraph(doc, &cell.blocks)
        }
    }
}

/// Whether accepting or rejecting a change takes away what it is about.
fn takes_away(kind: RevisionKind, accept: bool) -> bool {
    matches!(
        (kind, accept),
        (RevisionKind::Insert, false) | (RevisionKind::Delete, true)
    )
}

impl Document {
    fn next_revision_id(&self) -> u32 {
        let runs = self.paragraphs.values().flat_map(|p| &p.runs);
        let of_runs = runs.filter_map(|r| r.revision.as_ref());
        let marks = self.paragraphs.values().map(|p| &p.revision);
        let formats = marks.clone().filter_map(|r| r.before.as_ref());
        let rows = self.tables.values().flat_map(|t| &t.rows);
        let used = of_runs
            .chain(marks.filter_map(|r| r.mark.as_ref()))
            .chain(rows.filter_map(|r| r.revision.as_ref()))
            .chain(self.floats.values().filter_map(|f| f.revision.as_ref()))
            .flat_map(RunRevision::layers)
            .map(|r| r.meta.id)
            .chain(formats.map(|b| b.0.id));
        used.max().map_or(1, |last| last.saturating_add(1))
    }

    fn new_revision(&self, kind: RevisionKind, date: &str) -> RunRevision {
        RunRevision {
            kind,
            meta: RevisionMeta {
                id: self.next_revision_id(),
                author: self.track_author.clone(),
                timestamp: date.to_string(),
            },
            prev_props: None,
            under: None,
        }
    }

    fn is_own_new(&self, revision: Option<&RunRevision>) -> bool {
        revision
            .is_some_and(|r| r.kind == RevisionKind::Insert && r.meta.author == self.track_author)
    }

    /// Going on where the same person changed something in the same way extends that change.
    fn revision_at(
        &self,
        p: &Paragraph,
        kind: RevisionKind,
        (start, end): (usize, usize),
        date: &str,
    ) -> RunRevision {
        let near = pieces(p, start.saturating_sub(1), end + 1).find_map(|(_, _, run)| {
            let r = run.revision.as_ref()?;
            (r.kind == kind && r.meta.author == self.track_author).then(|| r.meta.clone())
        });
        RunRevision {
            kind,
            meta: near.unwrap_or_else(|| RevisionMeta {
                id: self.next_revision_id(),
                author: self.track_author.clone(),
                timestamp: date.to_string(),
            }),
            prev_props: None,
            under: None,
        }
    }

    /// The steps that record `op` as a change. `None`: it is carried out as it is.
    pub(crate) fn tracked_ops(&self, op: &DocOp, date: &str) -> Option<Vec<DocOp>> {
        let mark = |para, start, end, revision| DocOp::MarkRevision {
            para,
            start,
            end,
            revision: Some(revision),
        };
        match op {
            DocOp::InsertText { para, offset, .. } | DocOp::InsertInline { para, offset, .. } => {
                let len = match op {
                    DocOp::InsertText { text, .. } => text.len(),
                    DocOp::InsertInline { item, .. } => item.logical_len(),
                    _ => 0,
                };
                let p = self.paragraph(*para)?;
                let revision = self.revision_at(p, RevisionKind::Insert, (*offset, *offset), date);
                Some(vec![
                    op.clone(),
                    mark(*para, *offset, offset + len, revision),
                ])
            }
            DocOp::DeleteRange { para, start, end } => {
                let p = self.paragraph(*para)?;
                let revision = self.revision_at(p, RevisionKind::Delete, (*start, *end), date);
                let mut ops: Vec<DocOp> = pieces(p, *start, *end)
                    .filter_map(|(start, end, run)| {
                        let para = *para;
                        match &run.revision {
                            // One's own new text just goes away.
                            Some(r)
                                if r.kind == RevisionKind::Insert
                                    && r.meta.author == self.track_author =>
                            {
                                Some(DocOp::DeleteRange { para, start, end })
                            }
                            Some(r) if r.kind == RevisionKind::Delete => None,
                            before => {
                                let revision = revision.clone().over(before.as_ref());
                                Some(mark(para, start, end, revision))
                            }
                        }
                    })
                    .collect();
                // From the end, so that earlier positions stay right.
                ops.reverse();
                Some(ops)
            }
            DocOp::FormatRange {
                para, start, end, ..
            }
            | DocOp::ClearDirectRunFormat { para, start, end } => {
                let p = self.paragraph(*para)?;
                let id = self.next_revision_id();
                let mut ops: Vec<DocOp> = pieces(p, *start, *end)
                    .filter(|(_, _, run)| {
                        let mut new = RunProps::default();
                        if let DocOp::FormatRange { delta, .. } = op {
                            new.clone_from(&run.props);
                            new.apply_delta(delta);
                        }
                        // The format of new text is no change of its own.
                        let known = |r: &RunRevision| r.kind != RevisionKind::Delete;
                        let layers = run.revision.iter().flat_map(RunRevision::layers);
                        new != run.props && !layers.into_iter().any(known)
                    })
                    .map(|(start, end, run)| {
                        let revision = RunRevision {
                            kind: RevisionKind::FormatChange,
                            meta: RevisionMeta {
                                id,
                                author: self.track_author.clone(),
                                timestamp: date.to_string(),
                            },
                            prev_props: Some(Box::new(run.props.clone())),
                            under: None,
                        };
                        let revision = match &run.revision {
                            Some(deleted) => deleted.clone().over(Some(&revision)),
                            None => revision,
                        };
                        mark(*para, start, end, revision)
                    })
                    .collect();
                ops.push(op.clone());
                Some(ops)
            }
            DocOp::SplitParagraph { para, .. } => {
                let before = self.paragraph(*para)?.revision.before.clone();
                let mark = Some(self.new_revision(RevisionKind::Insert, date));
                Some(vec![
                    op.clone(),
                    DocOp::MarkParagraph {
                        para: *para,
                        revision: ParagraphRevision { mark, before },
                    },
                ])
            }
            DocOp::MergeParagraphWithNext { para } => {
                let p = self.paragraph(*para)?;
                if self.is_own_new(p.revision.mark.as_ref()) {
                    return None;
                }
                Some(self.mark_end_deleted(p, date).into_iter().collect())
            }
            DocOp::SetParagraphProps { para, .. } | DocOp::ClearDirectParagraphFormat { para } => {
                let p = self.paragraph(*para)?;
                let look = |props: &ParagraphProps| ParagraphProps {
                    rpr_mark: None,
                    list_code: None,
                    ..props.clone()
                };
                let old = look(&p.props);
                let new = match op {
                    DocOp::SetParagraphProps { props, .. } => look(props),
                    _ => ParagraphProps::default(),
                };
                if old == new {
                    return None;
                }
                let mut revision = p.revision.clone();
                match &revision.before {
                    // It is again as it was.
                    Some(before) if look(&before.1) == new => revision.before = None,
                    Some(_) => {}
                    None => {
                        let meta = self.new_revision(RevisionKind::FormatChange, date).meta;
                        revision.before = Some(Box::new((meta, p.props.clone())));
                    }
                }
                let para = *para;
                Some(vec![op.clone(), DocOp::MarkParagraph { para, revision }])
            }
            DocOp::InsertParagraph {
                section_idx,
                block_idx,
                paragraph,
            } => {
                let revision = self.new_revision(RevisionKind::Insert, date);
                let mut paragraph = paragraph.clone();
                mark_new(&mut paragraph, &revision);
                Some(vec![DocOp::InsertParagraph {
                    section_idx: *section_idx,
                    block_idx: *block_idx,
                    paragraph,
                }])
            }
            DocOp::DeleteParagraph {
                section_idx,
                block_idx,
            } => {
                let section = self.sections.get(*section_idx)?;
                let Block::Paragraph(id) = section.blocks.get(*block_idx)? else {
                    return None;
                };
                let p = self.paragraph(*id)?;
                let own = |r: &Run| self.is_own_new(r.revision.as_ref());
                if self.is_own_new(p.revision.mark.as_ref()) && p.runs.iter().all(own) {
                    return None;
                }
                Some(self.mark_text_deleted(p, date))
            }
            DocOp::InsertTable {
                section_idx,
                block_idx,
                table,
                owned_paragraphs,
                owned_nested_tables,
            } => {
                let revision = self.new_revision(RevisionKind::Insert, date);
                let mut table = table.clone();
                for row in &mut table.rows {
                    row.revision = Some(revision.clone());
                }
                let mut owned_paragraphs = owned_paragraphs.clone();
                for p in &mut owned_paragraphs {
                    mark_new(p, &revision);
                }
                Some(vec![DocOp::InsertTable {
                    section_idx: *section_idx,
                    block_idx: *block_idx,
                    table,
                    owned_paragraphs,
                    owned_nested_tables: owned_nested_tables.clone(),
                }])
            }
            DocOp::DeleteTable {
                section_idx,
                block_idx,
            } => {
                let section = self.sections.get(*section_idx)?;
                let Block::Table(id) = section.blocks.get(*block_idx)? else {
                    return None;
                };
                let table = self.tables.get(id)?;
                let mut rows = table.rows.iter();
                if rows.all(|r| self.is_own_new(r.revision.as_ref())) {
                    return None;
                }
                let revision = self.new_revision(RevisionKind::Delete, date);
                let rows = (0..table.rows.len()).map(|row| DocOp::MarkRow {
                    table_id: *id,
                    row,
                    revision: Some(revision.clone().over(table.rows[row].revision.as_ref())),
                });
                let mut ops: Vec<DocOp> = rows.collect();
                for id in table.rows.iter().flat_map(|r| self.paragraphs_of_row(r)) {
                    ops.extend(self.mark_text_deleted(self.paragraph(id)?, date));
                }
                Some(ops)
            }
            DocOp::ReplaceTable {
                table_id,
                table,
                upsert_paragraphs,
                remove_paragraphs,
            } => self.tracked_rows(
                self.tables.get(table_id)?,
                table,
                upsert_paragraphs,
                remove_paragraphs,
                date,
            ),
            DocOp::UpsertFloat {
                float,
                owned_paragraphs,
                owned_tables,
            } if !self.floats.contains_key(&float.id) => {
                let mut float = float.clone();
                float.revision = Some(self.new_revision(RevisionKind::Insert, date));
                Some(vec![DocOp::UpsertFloat {
                    float,
                    owned_paragraphs: owned_paragraphs.clone(),
                    owned_tables: owned_tables.clone(),
                }])
            }
            DocOp::RemoveFloat { id } => {
                let mut float = self.floats.get(id)?.clone();
                if self.is_own_new(float.revision.as_ref()) {
                    return None;
                }
                let revision = self.new_revision(RevisionKind::Delete, date);
                float.revision = Some(revision.over(float.revision.as_ref()));
                Some(vec![upsert(float)])
            }
            _ => None,
        }
    }

    /// The step that marks the end of a paragraph as deleted, unless it already is.
    fn mark_end_deleted(&self, p: &Paragraph, date: &str) -> Option<DocOp> {
        let done = p.revision.is_marked(RevisionKind::Delete);
        (!done).then(|| DocOp::MarkParagraph {
            para: p.id,
            revision: ParagraphRevision {
                mark: Some(
                    self.new_revision(RevisionKind::Delete, date)
                        .over(p.revision.mark.as_ref()),
                ),
                before: p.revision.before.clone(),
            },
        })
    }

    fn mark_text_deleted(&self, p: &Paragraph, date: &str) -> Vec<DocOp> {
        let all = DocOp::DeleteRange {
            para: p.id,
            start: 0,
            end: p.logical_len(),
        };
        let mut ops = self.tracked_ops(&all, date).unwrap_or_default();
        ops.extend(self.mark_end_deleted(p, date));
        ops
    }

    fn paragraphs_of_row(&self, row: &TableRow) -> Vec<NodeId> {
        let mut ids = Vec::new();
        for cell in &row.cells {
            self.collect_paragraphs(&cell.blocks, &mut ids);
        }
        ids
    }

    /// Records rows that were added to a table or taken out. Other changes to the cells of a table
    /// are not recorded, as in Word.
    fn tracked_rows(
        &self,
        old: &Table,
        new: &Table,
        upsert: &[Paragraph],
        remove: &[NodeId],
        date: &str,
    ) -> Option<Vec<DocOp>> {
        let ids = |r: &TableRow| -> Vec<Block> {
            r.cells.iter().flat_map(|c| c.blocks.clone()).collect()
        };
        let old_ids: Vec<_> = old.rows.iter().map(ids).collect();
        let new_ids: Vec<_> = new.rows.iter().map(ids).collect();
        let shared = |a: &Vec<Block>, b: &Vec<Block>| a.iter().any(|x| b.contains(x));
        let known = |all: &[Vec<Block>], one: &Vec<Block>| all.iter().any(|o| shared(o, one));
        let added: Vec<bool> = new_ids.iter().map(|r| !known(&old_ids, r)).collect();
        let gone: Vec<bool> = old_ids.iter().map(|r| !known(&new_ids, r)).collect();
        let merged = |r: &TableRow| r.cells.iter().any(|c| c.v_merge != VMerge::None);
        let hard = old
            .rows
            .iter()
            .zip(&gone)
            .any(|(r, gone)| *gone && merged(r));
        if hard
            || old.grid_cols.len() != new.grid_cols.len()
            || !added.iter().chain(&gone).any(|x| *x)
        {
            return None;
        }
        let revision = self.new_revision(RevisionKind::Insert, date);
        let mut table = new.clone();
        let mut upsert = upsert.to_vec();
        for (row, _) in table.rows.iter_mut().zip(&added).filter(|(_, a)| **a) {
            row.revision = Some(revision.clone());
            let own = ids(row);
            for p in &mut upsert {
                if own.contains(&Block::Paragraph(p.id)) {
                    mark_new(p, &revision);
                }
            }
        }
        let mut marks = Vec::new();
        let mut kept = Vec::new();
        for (at, row) in old.rows.iter().enumerate().filter(|(at, _)| gone[*at]) {
            if self.is_own_new(row.revision.as_ref()) {
                continue;
            }
            // Back to where it was: behind the row that was before it.
            let mut before = old_ids[..at].iter().rev();
            let place = before
                .find_map(|id| table.rows.iter().position(|r| shared(&ids(r), id)))
                .map_or(0, |i| i + 1);
            let mut row = row.clone();
            let revision = self.new_revision(RevisionKind::Delete, date);
            row.revision = Some(revision.over(row.revision.as_ref()));
            for id in self.paragraphs_of_row(&row) {
                kept.push(id);
                marks.extend(self.mark_text_deleted(self.paragraph(id)?, date));
            }
            table.rows.insert(place, row);
        }
        let mut ops = vec![DocOp::ReplaceTable {
            table_id: old.id,
            table,
            upsert_paragraphs: upsert,
            remove_paragraphs: remove
                .iter()
                .filter(|p| !kept.contains(p))
                .copied()
                .collect(),
        }];
        ops.extend(marks);
        Some(ops)
    }

    /// All tracked changes in the order in which they are read.
    pub fn changes(&self) -> Vec<Change> {
        let mut order = self.reading_order();
        let known: BTreeSet<NodeId> = order.iter().copied().collect();
        order.extend(self.paragraphs.keys().filter(|id| !known.contains(id)));
        let mut rows: BTreeMap<NodeId, (NodeId, usize, &RunRevision)> = BTreeMap::new();
        for (id, table) in &self.tables {
            for (n, row) in table.rows.iter().enumerate() {
                if let Some(revision) = &row.revision {
                    let inside = self.paragraphs_of_row(row);
                    rows.extend(inside.into_iter().map(|p| (p, (*id, n, revision))));
                }
            }
        }
        let mut objects: BTreeMap<NodeId, Vec<(u32, &RunRevision)>> = BTreeMap::new();
        for float in self.floats.values() {
            if let Some(revision) = &float.revision {
                let there = objects.entry(float.anchor_para).or_default();
                there.push((float.id, revision));
            }
        }
        let mut list = ChangeList::default();
        let mut seen = BTreeSet::new();
        for id in order {
            let Some(p) = self.paragraph(id) else {
                continue;
            };
            // What was done to a row was done to the text in it.
            let row = rows.get(&id);
            if let Some((table, row, revision)) = row.filter(|r| seen.insert((r.0, r.1))) {
                let part = ChangePart::Row {
                    table: *table,
                    row: *row,
                };
                list.add(revision.kind, &revision.meta, part, true);
            }
            let with_row = |r: &RunRevision| {
                row.is_some_and(|(_, _, of)| of.kind == r.kind && of.meta.author == r.meta.author)
            };
            if let Some(before) = &p.revision.before {
                list.add(
                    RevisionKind::FormatChange,
                    &before.0,
                    ChangePart::Format(id),
                    false,
                );
                list.open = false;
            }
            for (object, revision) in objects.get(&id).into_iter().flatten() {
                list.add(
                    revision.kind,
                    &revision.meta,
                    ChangePart::Object(*object),
                    false,
                );
                list.open = false;
            }
            let mut at = 0;
            for run in &p.runs {
                let start = at;
                at += run.logical_len();
                match &run.revision {
                    Some(r) if !with_row(r) => {
                        let part = ChangePart::Text {
                            para: id,
                            start,
                            end: at,
                        };
                        list.add(r.kind, &r.meta, part, true);
                    }
                    Some(_) => {}
                    None => list.open = false,
                }
            }
            match &p.revision.mark {
                Some(r) if !with_row(r) => {
                    list.add(r.kind, &r.meta, ChangePart::Mark(id), true);
                }
                Some(_) => {}
                None => list.open = false,
            }
        }
        list.changes
    }

    /// Accepts or rejects these parts of changes as one step. With `through`, this also goes for
    /// the changes that were made there before. Returns whether there were any.
    pub fn settle(
        &mut self,
        accept: bool,
        parts: &[ChangePart],
        through: bool,
    ) -> Result<bool, ModelError> {
        if parts.is_empty() {
            return Ok(false);
        }
        if self.editing() == crate::Editing::TrackedChanges {
            let why = "changes can only be made, not accepted or rejected";
            return Err(ModelError::Protected(why.into()));
        }
        let media = std::mem::take(&mut self.media);
        let history = std::mem::take(&mut self.undo_stack);
        let work = self.clone();
        self.media = media;
        self.undo_stack = history;
        let mut settling = Settling {
            work,
            ops: Vec::new(),
            accept,
            through,
        };
        settling.rows(parts)?;
        settling.text(parts)?;
        settling.formats(parts)?;
        settling.marks(parts)?;
        settling.objects(parts)?;
        let ops = settling.ops;
        let label = if accept {
            "Accept Revisions"
        } else {
            "Reject Revisions"
        };
        let any = !ops.is_empty();
        if any {
            self.apply(Transaction::new(label, ops).untracked())?;
        }
        Ok(any)
    }

    fn settle_all(&mut self, accept: bool, id: Option<u32>) -> Result<(), ModelError> {
        let changes = self.changes().into_iter();
        let wanted = changes.filter(|c| id.is_none_or(|id| id == c.meta.id));
        let parts: Vec<ChangePart> = wanted.flat_map(|c| c.parts).collect();
        self.settle(accept, &parts, id.is_none()).map(|_| ())
    }

    pub fn change_shown(&self, r: &RunRevision) -> ChangeShown {
        self.shown(r.kind, &r.meta.author)
    }

    fn shown(&self, kind: RevisionKind, author: &str) -> ChangeShown {
        match self.markup_mode {
            MarkupDisplayMode::Original => ChangeShown::Before,
            MarkupDisplayMode::AllMarkup if self.change_view.shows(kind, author) => {
                ChangeShown::Marked
            }
            _ => ChangeShown::After,
        }
    }

    /// Whether the view leaves out what a change is about.
    pub fn hides(&self, r: &RunRevision) -> bool {
        match self.change_shown(r) {
            ChangeShown::Marked => {
                let look = self.change_view.look(r.kind, &r.meta.author).0;
                r.kind == RevisionKind::Delete && look == ChangeLook::Hidden
            }
            ChangeShown::After => r.kind == RevisionKind::Delete,
            ChangeShown::Before => r.layers().any(|r| r.kind == RevisionKind::Insert),
        }
    }

    /// Finds out who changed something, so that each person gets a color.
    pub fn list_people(&mut self) {
        let runs = self.paragraphs.values().flat_map(|p| {
            let runs = p.runs.iter().filter_map(|r| r.revision.as_ref());
            let runs = runs.chain(&p.revision.mark).map(|r| &r.meta);
            runs.chain(p.revision.before.iter().map(|b| &b.0))
        });
        let rows = self.tables.values().flat_map(|t| &t.rows);
        let rows = rows.filter_map(|r| r.revision.as_ref());
        let objects = self.floats.values().filter_map(|f| f.revision.as_ref());
        let mut people = self.change_view.people.clone();
        for meta in runs.chain(rows.chain(objects).map(|r| &r.meta)) {
            if !people.contains(&meta.author) {
                people.push(meta.author.clone());
            }
        }
        for comment in self.comments.values() {
            if !people.contains(&comment.author) {
                people.push(comment.author.clone());
            }
        }
        self.change_view.people = people;
    }

    /// The copy that is laid out if whole paragraphs, rows or objects are left out, or have the
    /// format from before a change.
    pub fn as_shown(&self) -> Option<Self> {
        let hidden = |r: &Option<RunRevision>| r.as_ref().is_some_and(|r| self.hides(r));
        let old = self.markup_mode == MarkupDisplayMode::Original;
        let gone: BTreeSet<NodeId> = self
            .paragraphs
            .values()
            .filter(|p| hidden(&p.revision.mark) && p.runs.iter().all(|r| hidden(&r.revision)))
            .map(|p| p.id)
            .collect();
        let mut rows = self.tables.values().flat_map(|t| &t.rows);
        let mut paragraphs = self.paragraphs.values();
        let any = !gone.is_empty()
            || rows.any(|r| hidden(&r.revision))
            || self.floats.values().any(|f| hidden(&f.revision))
            || old && paragraphs.any(|p| p.revision.before.is_some());
        if !any {
            return None;
        }
        let mut doc = self.for_layout();
        let mut empty = BTreeSet::new();
        for table in doc.tables.values_mut() {
            table.rows.retain(|r| !hidden(&r.revision));
            if table.rows.is_empty() {
                empty.insert(table.id);
            }
        }
        doc.tables.retain(|id, _| !empty.contains(id));
        let keep = |blocks: &mut Vec<Block>| {
            let first = blocks.first().copied();
            blocks.retain(|b| match b {
                Block::Paragraph(id) => !gone.contains(id),
                Block::Table(id) => !empty.contains(id),
            });
            // Something has to be there.
            if blocks.is_empty() {
                blocks.extend(first.filter(|b| matches!(b, Block::Paragraph(_))));
            }
        };
        doc.sections.iter_mut().for_each(|s| keep(&mut s.blocks));
        for row in doc.tables.values_mut().flat_map(|t| &mut t.rows) {
            row.cells.iter_mut().for_each(|c| keep(&mut c.blocks));
        }
        for float in doc.floats.values_mut() {
            float.hidden |= hidden(&float.revision);
        }
        if old {
            for p in doc.paragraphs.values_mut() {
                if let Some(before) = p.revision.before.take() {
                    p.props = before.1;
                }
            }
        }
        Some(doc)
    }

    /// The document as it is once all changes are accepted, or before any was made.
    pub fn without_changes(&self, accept: bool) -> Self {
        let mut doc = self.clone();
        doc.undo_stack = crate::ops::UndoStack::default();
        // A document that cannot be settled is shown as it is.
        let _ = doc.settle_all(accept, None);
        doc
    }

    /// Accepts a single revision, or all with `None`, as one step (`TC-REV-003`).
    pub fn accept_revisions(&mut self, target: Option<u32>) -> Result<(), ModelError> {
        self.settle_all(true, target)
    }

    /// Rejects a single revision, or all with `None`, as one step (`TC-REV-003`).
    pub fn reject_revisions(&mut self, target: Option<u32>) -> Result<(), ModelError> {
        self.settle_all(false, target)
    }

    /// Puts links, bookmarks and comments back to where they are in `before`, if they moved.
    pub(crate) fn anchor_restoration(&self, before: &Self, steps: &[DocOp]) -> Option<DocOp> {
        fn changed<T: Clone + PartialEq>(
            old: &std::collections::BTreeMap<u32, T>,
            new: &std::collections::BTreeMap<u32, T>,
        ) -> (Vec<T>, Vec<u32>) {
            let moved = old.iter().filter(|(id, v)| new.get(id) != Some(v));
            let added = new.keys().filter(|id| !old.contains_key(id));
            (
                moved.map(|(_, v)| v.clone()).collect(),
                added.copied().collect(),
            )
        }
        let (mut bookmarks, drop_bookmarks) = changed(&before.bookmarks, &self.bookmarks);
        // Taking back the steps moves a mark that ended up where it had been.
        for step in steps {
            if let DocOp::UpsertBookmark { bookmark } = step
                && let Some(old) = before.bookmarks.get(&bookmark.id)
                && bookmarks.iter().all(|b| b.id != old.id)
            {
                bookmarks.push(old.clone());
            }
        }
        let (comments, drop_comments) = changed(&before.comments, &self.comments);
        let hyperlinks: Vec<_> = before
            .paragraphs
            .iter()
            .filter(|(id, p)| {
                let now = self.paragraphs.get(id).map(|p| &p.hyperlinks);
                now.is_some_and(|links| *links != p.hyperlinks)
            })
            .map(|(id, p)| (*id, p.hyperlinks.clone()))
            .collect();
        let revisions: Vec<_> = before
            .paragraphs
            .iter()
            .filter(|(id, p)| {
                let now = self.paragraphs.get(id).map(|p| &p.revision);
                now.is_some_and(|r| *r != p.revision)
            })
            .map(|(id, p)| (*id, p.revision.clone()))
            .collect();
        let gone = |id| !self.paragraphs.contains_key(id);
        let merged: Vec<_> = before
            .paragraphs
            .iter()
            .filter(|(id, _)| gone(id))
            .map(|(_, p)| p.clone())
            .collect();
        let nothing = bookmarks.is_empty()
            && drop_bookmarks.is_empty()
            && comments.is_empty()
            && drop_comments.is_empty()
            && hyperlinks.is_empty()
            && revisions.is_empty()
            && merged.is_empty();
        (!nothing).then_some(DocOp::RestoreAnchors {
            bookmarks,
            drop_bookmarks,
            comments,
            drop_comments,
            hyperlinks,
            revisions,
            merged,
        })
    }
}

fn upsert(float: FloatingObject) -> DocOp {
    DocOp::UpsertFloat {
        float,
        owned_paragraphs: Vec::new(),
        owned_tables: Vec::new(),
    }
}

/// Marks a whole paragraph as inserted.
fn mark_new(p: &mut Paragraph, revision: &RunRevision) {
    for run in &mut p.runs {
        run.revision = Some(revision.clone());
    }
    p.revision = ParagraphRevision {
        mark: Some(revision.clone()),
        before: None,
    };
}

/// Changes in reading order, with neighbours by the same person joined.
#[derive(Default)]
struct ChangeList {
    changes: Vec<Change>,
    /// The next part may belong to the last change.
    open: bool,
}

impl ChangeList {
    fn add(&mut self, kind: RevisionKind, meta: &RevisionMeta, part: ChangePart, join: bool) {
        let last = self.changes.last_mut();
        let same = |c: &&mut Change| c.kind == kind && c.meta.author == meta.author;
        if let Some(last) = last.filter(|c| self.open && join && same(c)) {
            match (last.parts.last_mut(), part) {
                (
                    Some(ChangePart::Text { para, end, .. }),
                    ChangePart::Text {
                        para: now,
                        start,
                        end: new_end,
                    },
                ) if *para == now && *end == start => *end = new_end,
                (Some(old), part) if *old == part => {}
                _ => last.parts.push(part),
            }
        } else {
            self.changes.push(Change {
                kind,
                meta: meta.clone(),
                parts: vec![part],
            });
        }
        self.open = join;
    }
}

/// Works out the steps that settle changes, on a copy where each step is already carried out.
struct Settling {
    work: Document,
    ops: Vec<DocOp>,
    accept: bool,
    through: bool,
}

/// What is left of a change that is settled.
// It lives only for a moment.
#[allow(clippy::large_enum_variant)]
enum Outcome {
    Gone,
    /// It stays, with an earlier change if there is one, and maybe with its format from before.
    Stays(Option<RunRevision>, Option<RunProps>),
}

impl Settling {
    fn outcome(&self, revision: RunRevision) -> Outcome {
        let mut next = Some(revision);
        let mut props = None;
        while let Some(revision) = next {
            if takes_away(revision.kind, self.accept) {
                return Outcome::Gone;
            }
            if revision.kind == RevisionKind::FormatChange && !self.accept {
                props = revision.prev_props.map(|p| *p);
            }
            next = revision.under.map(|r| *r);
            if !self.through {
                break;
            }
        }
        Outcome::Stays(next, props)
    }

    fn step(&mut self, op: DocOp) -> Result<(), ModelError> {
        self.work.apply_single_op(&op)?;
        self.ops.push(op);
        Ok(())
    }

    fn set_mark(&mut self, para: NodeId, mark: Option<RunRevision>) -> Result<(), ModelError> {
        let Some(p) = self.work.paragraph(para) else {
            return Ok(());
        };
        let before = p.revision.before.clone();
        let revision = ParagraphRevision { mark, before };
        self.step(DocOp::MarkParagraph { para, revision })
    }

    fn rows(&mut self, parts: &[ChangePart]) -> Result<(), ModelError> {
        let mut chosen: BTreeMap<NodeId, BTreeSet<usize>> = BTreeMap::new();
        for part in parts {
            if let ChangePart::Row { table, row } = part {
                chosen.entry(*table).or_default().insert(*row);
            }
        }
        for (id, rows) in chosen {
            // It may have been inside a row that is gone by now.
            let Some(table) = self.work.tables.get(&id).cloned() else {
                continue;
            };
            let mut new = table.clone();
            let mut gone = Vec::new();
            for at in rows.into_iter().rev() {
                let Some(row) = table.rows.get(at) else {
                    continue;
                };
                let Some(revision) = &row.revision else {
                    continue;
                };
                let Outcome::Stays(rest, _) = self.outcome(revision.clone()) else {
                    gone.extend(new.remove_rows(at..at + 1));
                    continue;
                };
                new.rows[at].revision = rest;
                for para in self.work.paragraphs_of_row(row) {
                    self.free_text(para, revision)?;
                }
            }
            if new.rows.is_empty() {
                self.remove_table(id)?;
            } else {
                self.step(DocOp::ReplaceTable {
                    table_id: id,
                    table: new,
                    upsert_paragraphs: Vec::new(),
                    remove_paragraphs: gone,
                })?;
            }
        }
        Ok(())
    }

    /// The text of a row is settled with the row.
    fn free_text(&mut self, para: NodeId, of: &RunRevision) -> Result<(), ModelError> {
        let Some(p) = self.work.paragraph(para) else {
            return Ok(());
        };
        let same = |r: &RunRevision| r.kind == of.kind && r.meta.author == of.meta.author;
        let mut runs = p.runs.clone();
        for run in &mut runs {
            if let Some(revision) = run.revision.take_if(|r| same(r))
                && let Outcome::Stays(rest, _) = self.outcome(revision)
            {
                run.revision = rest;
            }
        }
        let mark = p.revision.mark.clone().filter(same);
        if runs != p.runs {
            let mut joined = Paragraph::new(para, ParagraphProps::default());
            joined.runs = runs;
            joined.normalize_runs();
            self.step(DocOp::ReplaceRuns {
                para,
                runs: joined.runs,
            })?;
        }
        if let Some(Outcome::Stays(rest, _)) = mark.map(|m| self.outcome(m)) {
            self.set_mark(para, rest)?;
        }
        Ok(())
    }

    fn remove_table(&mut self, id: NodeId) -> Result<(), ModelError> {
        let Some((holder, at)) = self.work.holder_of(Block::Table(id)) else {
            return Ok(());
        };
        let alone = self.work.blocks_of(holder).len() < 2;
        match holder {
            Holder::Section(section_idx) => {
                if alone {
                    let empty = self.work.alloc_node_id();
                    self.step(DocOp::InsertParagraph {
                        section_idx,
                        block_idx: at + 1,
                        paragraph: Paragraph::new(empty, ParagraphProps::default()),
                    })?;
                }
                self.step(DocOp::DeleteTable {
                    section_idx,
                    block_idx: at,
                })
            }
            Holder::Cell { table, row, cell } => {
                let Some(mut outer) = self.work.tables.get(&table).cloned() else {
                    return Ok(());
                };
                let blocks = &mut outer.rows[row].cells[cell].blocks;
                blocks.remove(at);
                let mut paragraphs = Vec::new();
                if blocks.is_empty() {
                    let empty = self.work.alloc_node_id();
                    blocks.push(Block::Paragraph(empty));
                    paragraphs.push(Paragraph::new(empty, ParagraphProps::default()));
                }
                let mut inside = Vec::new();
                self.work
                    .collect_paragraphs(&[Block::Table(id)], &mut inside);
                self.step(DocOp::ReplaceTable {
                    table_id: table,
                    table: outer,
                    upsert_paragraphs: paragraphs,
                    remove_paragraphs: Vec::new(),
                })?;
                self.step(DocOp::StoreTables {
                    tables: Vec::new(),
                    paragraphs: Vec::new(),
                    remove_tables: vec![id],
                    remove_paragraphs: inside,
                })
            }
            // Headers and notes keep the table without its marks.
            _ => {
                let rows = self.work.tables.get(&id).map_or(0, |t| t.rows.len());
                for row in 0..rows {
                    self.step(DocOp::MarkRow {
                        table_id: id,
                        row,
                        revision: None,
                    })?;
                }
                Ok(())
            }
        }
    }

    fn text(&mut self, parts: &[ChangePart]) -> Result<(), ModelError> {
        let mut chosen: BTreeMap<NodeId, Vec<(usize, usize)>> = BTreeMap::new();
        for part in parts {
            if let ChangePart::Text { para, start, end } = part {
                chosen.entry(*para).or_default().push((*start, *end));
            }
        }
        for (para, ranges) in chosen {
            let Some(p) = self.work.paragraph(para) else {
                continue;
            };
            let mut runs = p.runs.clone();
            let mut gone = Vec::new();
            let mut at = 0;
            for run in &mut runs {
                let start = at;
                at += run.logical_len();
                let mut inside = ranges
                    .iter()
                    .filter(|(from, to)| *from <= start && at <= *to);
                if inside.next().is_none() {
                    continue;
                }
                let Some(revision) = run.revision.take() else {
                    continue;
                };
                match self.outcome(revision) {
                    Outcome::Gone => gone.push((start, at)),
                    Outcome::Stays(rest, props) => {
                        run.revision = rest;
                        if let Some(props) = props {
                            run.props = props;
                        }
                    }
                }
            }
            if runs == p.runs {
                continue;
            }
            // Removing text by its range also moves the links and bookmarks behind it.
            let fits = |at: usize| p.is_valid_grapheme_boundary(at);
            if !gone.iter().all(|(start, end)| fits(*start) && fits(*end)) {
                let mut at = 0;
                runs.retain(|run| {
                    let start = at;
                    at += run.logical_len();
                    !gone.contains(&(start, at)) || start == at
                });
                gone.clear();
            }
            let mut settled = Paragraph::new(para, p.props.clone());
            settled.runs = runs;
            settled.normalize_runs();
            self.step(DocOp::ReplaceRuns {
                para,
                runs: settled.runs,
            })?;
            for (start, end) in gone.into_iter().rev() {
                self.step(DocOp::DeleteRange { para, start, end })?;
            }
        }
        Ok(())
    }

    fn formats(&mut self, parts: &[ChangePart]) -> Result<(), ModelError> {
        for part in parts {
            let ChangePart::Format(para) = *part else {
                continue;
            };
            let Some(p) = self.work.paragraph(para) else {
                continue;
            };
            let Some(before) = p.revision.before.clone() else {
                continue;
            };
            let mark = p.revision.mark.clone();
            if !self.accept {
                self.step(DocOp::SetParagraphProps {
                    para,
                    props: before.1,
                })?;
            }
            let revision = ParagraphRevision { mark, before: None };
            self.step(DocOp::MarkParagraph { para, revision })?;
        }
        Ok(())
    }

    fn marks(&mut self, parts: &[ChangePart]) -> Result<(), ModelError> {
        // From the end, so that what follows a paragraph is settled before it is joined.
        for part in parts.iter().rev() {
            let ChangePart::Mark(para) = *part else {
                continue;
            };
            let Some(p) = self.work.paragraph(para) else {
                continue;
            };
            let Some(mark) = p.revision.mark.clone() else {
                continue;
            };
            match self.outcome(mark) {
                Outcome::Stays(rest, _) => self.set_mark(para, rest)?,
                Outcome::Gone => {
                    self.set_mark(para, None)?;
                    self.join_next(para)?;
                }
            }
        }
        Ok(())
    }

    /// Takes the end of a paragraph away. An empty one goes completely, so that the next one keeps
    /// its format.
    fn join_next(&mut self, para: NodeId) -> Result<(), ModelError> {
        let empty = self
            .work
            .paragraph(para)
            .is_none_or(|p| p.logical_len() == 0);
        let Some((holder, at)) = self.work.holder_of(Block::Paragraph(para)) else {
            return Ok(());
        };
        let blocks = self.work.blocks_of(holder);
        let next = blocks.get(at + 1).copied();
        let before = at.checked_sub(1).and_then(|i| blocks.get(i)).copied();
        if let Some(Block::Paragraph(next)) = next {
            let next = self
                .work
                .paragraph(next)
                .map(|p| (p.props.clone(), p.revision.clone()));
            self.step(DocOp::MergeParagraphWithNext { para })?;
            if let Some((props, revision)) = next.filter(|_| empty) {
                self.step(DocOp::SetParagraphProps { para, props })?;
                self.step(DocOp::MarkParagraph { para, revision })?;
            }
        } else if empty {
            match (holder, before) {
                (Holder::Section(section_idx), Some(_)) => {
                    self.step(DocOp::DeleteParagraph {
                        section_idx,
                        block_idx: at,
                    })?;
                }
                (_, Some(Block::Paragraph(previous))) => {
                    let revision = self.work.paragraph(previous).map(|p| p.revision.clone());
                    self.step(DocOp::MergeParagraphWithNext { para: previous })?;
                    self.step(DocOp::MarkParagraph {
                        para: previous,
                        revision: revision.unwrap_or_default(),
                    })?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn objects(&mut self, parts: &[ChangePart]) -> Result<(), ModelError> {
        for part in parts {
            let ChangePart::Object(id) = *part else {
                continue;
            };
            let Some(mut float) = self.work.floats.get(&id).cloned() else {
                continue;
            };
            let Some(revision) = float.revision.take() else {
                continue;
            };
            let op = match self.outcome(revision) {
                Outcome::Gone => DocOp::RemoveFloat { id },
                Outcome::Stays(rest, _) => {
                    float.revision = rest;
                    upsert(float)
                }
            };
            self.step(op)?;
        }
        Ok(())
    }
}
