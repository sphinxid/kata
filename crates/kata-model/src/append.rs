//! Puts copies of a document behind each other, as merged letters are.

use std::collections::{BTreeMap, BTreeSet};

use kata_primitives::NodeId;

use crate::{
    Block, Document, HeaderFooterStory, InlineKind, NoteStory, Paragraph, SectionBreakType, Table,
};

/// Ids in the copy and what they are here.
#[derive(Default)]
struct Ids {
    blocks: BTreeMap<NodeId, NodeId>,
    footnotes: BTreeMap<u32, u32>,
    endnotes: BTreeMap<u32, u32>,
    lists: BTreeMap<u32, u32>,
}

impl Ids {
    fn block(&self, block: Block) -> Block {
        let new = |id: NodeId| self.blocks.get(&id).copied().unwrap_or(id);
        match block {
            Block::Paragraph(id) => Block::Paragraph(new(id)),
            Block::Table(id) => Block::Table(new(id)),
        }
    }

    fn all(&self, blocks: &[Block]) -> Vec<Block> {
        blocks.iter().map(|b| self.block(*b)).collect()
    }
}

/// Numbers for copies, all higher than those in use.
fn behind<V, W>(own: &BTreeMap<u32, V>, new: &BTreeMap<u32, W>) -> BTreeMap<u32, u32> {
    let first = own.keys().next_back().map_or(1, |id| id + 1);
    new.keys().copied().zip(first..).collect()
}

impl Document {
    /// Adds a changed copy of the document this one began with. Styles and pictures are the same
    /// in both. Without `in_sections` its text goes on where this one ends.
    pub fn append_copy(&mut self, copy: &Self, in_sections: bool) {
        let mut ids = Ids {
            footnotes: behind(&self.footnotes, &copy.footnotes),
            endnotes: behind(&self.endnotes, &copy.endnotes),
            ..Ids::default()
        };
        let (headers, footers) = (
            behind(&self.headers, &copy.headers),
            behind(&self.footers, &copy.footers),
        );
        for id in copy.paragraphs.keys().chain(copy.tables.keys()) {
            let new = self.alloc_node_id();
            ids.blocks.insert(*id, new);
        }
        if in_sections {
            self.lists_anew(copy, &mut ids);
        }
        for p in copy.paragraphs.values() {
            let p = Self::copied_paragraph(p, &ids);
            self.paragraphs.insert(p.id, p);
        }
        for table in copy.tables.values() {
            let mut table: Table = table.clone();
            table.id = ids.blocks[&table.id];
            for cell in table.rows.iter_mut().flat_map(|r| &mut r.cells) {
                cell.blocks = ids.all(&cell.blocks);
            }
            self.tables.insert(table.id, table);
        }
        let note = |n: &NoteStory, id: u32| NoteStory {
            id,
            blocks: ids.all(&n.blocks),
            mark: n.mark.clone(),
        };
        for (old, new) in &ids.footnotes {
            self.footnotes
                .insert(*new, note(&copy.footnotes[old], *new));
        }
        for (old, new) in &ids.endnotes {
            self.endnotes.insert(*new, note(&copy.endnotes[old], *new));
        }
        self.append_floats(copy, &ids);
        self.append_marks(copy, &ids);
        if !in_sections {
            let blocks = copy.sections.iter().flat_map(|s| ids.all(&s.blocks));
            let blocks: Vec<Block> = blocks.collect();
            if let Some(last) = self.sections.last_mut() {
                last.blocks.extend(blocks);
            }
            return;
        }
        let story = |s: &HeaderFooterStory, id: u32| HeaderFooterStory {
            id,
            blocks: ids.all(&s.blocks),
        };
        for (old, new) in &headers {
            self.headers.insert(*new, story(&copy.headers[old], *new));
        }
        for (old, new) in &footers {
            self.footers.insert(*new, story(&copy.footers[old], *new));
        }
        for (n, section) in copy.sections.iter().enumerate() {
            let mut section = section.clone();
            section.blocks = ids.all(&section.blocks);
            let props = &mut section.props;
            for id in [
                &mut props.header_default,
                &mut props.header_first,
                &mut props.header_even,
            ] {
                *id = id.and_then(|id| headers.get(&id).copied());
            }
            for id in [
                &mut props.footer_default,
                &mut props.footer_first,
                &mut props.footer_even,
            ] {
                *id = id.and_then(|id| footers.get(&id).copied());
            }
            if n == 0 {
                props.break_type = SectionBreakType::NextPage;
                // Each letter has pages of its own.
                props.page_number_start = Some(props.page_number_start.unwrap_or(1));
            }
            self.sections.push(section);
        }
    }

    fn copied_paragraph(p: &Paragraph, ids: &Ids) -> Paragraph {
        let mut p = p.clone();
        p.id = ids.blocks[&p.id];
        if let Some(list) = &mut p.props.list_ref {
            list.num_id = ids.lists.get(&list.num_id).copied().unwrap_or(list.num_id);
        }
        for run in &mut p.runs {
            match &mut run.content {
                InlineKind::FootnoteRef(id) => *id = ids.footnotes.get(id).copied().unwrap_or(*id),
                InlineKind::EndnoteRef(id) => *id = ids.endnotes.get(id).copied().unwrap_or(*id),
                _ => {}
            }
        }
        p
    }

    /// Numbered lists begin again in each letter.
    fn lists_anew(&mut self, copy: &Self, ids: &mut Ids) {
        let used = copy
            .paragraphs
            .values()
            .filter_map(|p| p.props.list_ref.as_ref());
        let used: BTreeSet<u32> = used.map(|l| l.num_id).collect();
        for old in used {
            let Some(mut num) = self.numbering.nums.get(&old).cloned() else {
                continue;
            };
            let kind = self.numbering.abstract_nums.get(&num.abstract_num_id);
            let Some(mut kind) = kind.cloned() else {
                continue;
            };
            let after = |last: Option<&u32>| last.map_or(1, |id| id + 1);
            kind.id = after(self.numbering.abstract_nums.keys().next_back());
            num.id = after(self.numbering.nums.keys().next_back());
            num.abstract_num_id = kind.id;
            ids.lists.insert(old, num.id);
            self.numbering.abstract_nums.insert(kind.id, kind);
            self.numbering.nums.insert(num.id, num);
        }
    }

    fn append_floats(&mut self, copy: &Self, ids: &Ids) {
        let numbers = behind(&self.floats, &copy.floats);
        let group = |f: &crate::FloatingObject| f.group.unwrap_or(0);
        let last_group = self.floats.values().map(group).max().unwrap_or(0);
        for (old, float) in &copy.floats {
            let mut float = float.clone();
            float.id = numbers[old];
            float.anchor_para = ids
                .blocks
                .get(&float.anchor_para)
                .copied()
                .unwrap_or(float.anchor_para);
            float.group = float.group.map(|g| last_group + g);
            if let Some(shape) = float.shape_mut() {
                shape.next = shape.next.and_then(|n| numbers.get(&n).copied());
                shape.blocks = ids.all(&shape.blocks);
            }
            self.floats.insert(float.id, float);
        }
    }

    fn append_marks(&mut self, copy: &Self, ids: &Ids) {
        let known = |id: &NodeId| ids.blocks.get(id).copied();
        for mark in copy.bookmarks.values() {
            let mut mark = mark.clone();
            // The first letter keeps the names; two bookmarks cannot have the same one.
            if mark.control.is_none() && mark.editors.is_none() {
                continue;
            }
            let (Some(start), Some(end)) = (known(&mark.start_para), known(&mark.end_para)) else {
                continue;
            };
            (mark.start_para, mark.end_para) = (start, end);
            mark.id = self.next_mark_id();
            if let Some(control) = &mut mark.control {
                control.number = None;
            }
            self.bookmarks.insert(mark.id, mark);
        }
    }
}
