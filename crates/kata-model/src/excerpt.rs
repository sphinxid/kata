//! Parts of a document as documents of their own, for copying and for building blocks.

use std::collections::{BTreeMap, BTreeSet};

use kata_primitives::NodeId;

use crate::{
    Block, DocPos, Document, Holder, HyperlinkSpan, InlineKind, Paragraph, ParagraphProps,
    RevisionKind, Run, Selection, Table, style::StyleRegistry,
};

/// A piece of a paragraph: from one position to another.
type Piece = (NodeId, usize, usize);

impl Document {
    /// What is between two places in the same text, with the styles, lists, pictures, notes and
    /// objects it needs. Tables between them come along as a whole.
    pub fn excerpt(&self, from: DocPos, to: DocPos) -> Option<Self> {
        let up = |para: NodeId| {
            let mut path = vec![(
                self.holder_of(Block::Paragraph(para))?,
                Block::Paragraph(para),
            )];
            while let Some(((Holder::Cell { table, .. }, _), _)) = path.last() {
                let table = Block::Table(*table);
                path.push((self.holder_of(table)?, table));
            }
            Some(path)
        };
        let (start, end) = (up(from.paragraph)?, up(to.paragraph)?);
        // Sections follow each other in one text.
        let same = |a: Holder, b: Holder| {
            a == b || matches!((a, b), (Holder::Section(_), Holder::Section(_)))
        };
        let (first, last) = start.iter().find_map(|a| {
            let b = end.iter().find(|b| same(a.0.0, b.0.0))?;
            Some((a.1, b.1))
        })?;
        let blocks: Vec<Block> = match self.holder_of(first)?.0 {
            Holder::Section(_) => self
                .sections
                .iter()
                .flat_map(|s| s.blocks.clone())
                .collect(),
            other => self.blocks_of(other).to_vec(),
        };
        let place = |block| blocks.iter().position(|b| *b == block);
        let (i, j) = (place(first)?, place(last)?);
        if i > j
            || (first == last
                && from.paragraph == to.paragraph
                && from.byte_offset > to.byte_offset)
        {
            return self.excerpt(to, from);
        }
        let mut taking = Taking::new(self);
        for block in &blocks[i..=j] {
            match block {
                Block::Paragraph(id) => {
                    let len = self.paragraph(*id).map_or(0, Paragraph::logical_len);
                    let lo = if *id == from.paragraph {
                        from.byte_offset
                    } else {
                        0
                    };
                    let hi = if *id == to.paragraph {
                        to.byte_offset
                    } else {
                        len
                    };
                    taking.take_piece((*id, lo.min(len), hi.min(len)));
                }
                Block::Table(id) => taking.take_table(*id),
            }
        }
        // The formatting of a paragraph belongs to its end, which was not selected.
        let len = self
            .paragraph(to.paragraph)
            .map_or(0, Paragraph::logical_len);
        let part = to.byte_offset < len || (first == last && from.byte_offset > 0);
        let whole = !part || matches!(last, Block::Table(_));
        if !whole && let Some(p) = taking.out.paragraphs.get_mut(&to.paragraph) {
            p.props = ParagraphProps::default();
        }
        Some(taking.finish())
    }

    /// Pieces from different places, each in a paragraph of its own.
    pub fn excerpt_of(&self, pieces: &[Piece]) -> Self {
        let mut taking = Taking::new(self);
        for piece in pieces {
            taking.take_piece(*piece);
        }
        taking.finish()
    }

    /// A table made of some cells of this document.
    pub fn excerpt_of_table(&self, table: Table) -> Self {
        let mut taking = Taking::new(self);
        let id = table.id;
        taking.keep_table(table);
        taking.blocks.push(Block::Table(id));
        taking.finish()
    }
}

struct Taking<'a> {
    from: &'a Document,
    out: Document,
    blocks: Vec<Block>,
    styles: BTreeSet<String>,
    lists: BTreeSet<u32>,
    media: BTreeSet<String>,
    whole: BTreeSet<NodeId>,
    /// Where the kept pieces of a paragraph were and where they are now.
    pieces: BTreeMap<NodeId, Vec<(usize, usize, usize)>>,
}

impl<'a> Taking<'a> {
    fn new(from: &'a Document) -> Self {
        let mut out = Document::new_empty();
        out.paragraphs.clear();
        out.settings = from.settings.clone();
        out.theme = from.theme.clone();
        out.next_node_id = from.next_node_id;
        if let (Some(to), Some(section)) = (out.sections.first_mut(), from.sections.first()) {
            to.props.page_width = section.props.page_width;
            to.props.page_height = section.props.page_height;
            to.props.margin_left = section.props.margin_left;
            to.props.margin_right = section.props.margin_right;
        }
        Self {
            from,
            out,
            blocks: Vec::new(),
            styles: BTreeSet::new(),
            lists: BTreeSet::new(),
            media: BTreeSet::new(),
            whole: BTreeSet::new(),
            pieces: BTreeMap::new(),
        }
    }

    fn take_piece(&mut self, piece: Piece) {
        self.keep_paragraph(piece);
        self.blocks.push(Block::Paragraph(piece.0));
    }

    fn take_table(&mut self, id: NodeId) {
        if let Some(table) = self.from.tables.get(&id) {
            self.keep_table(table.clone());
            self.blocks.push(Block::Table(id));
        }
    }

    fn keep_table(&mut self, mut table: Table) {
        table.passthrough = None;
        if let Some(style) = table.style_id.as_ref()
            && let Some(def) = self.from.table_styles.get(style)
        {
            let def = def.clone();
            self.out.table_styles.insert(style.clone(), def);
        }
        for row in &mut table.rows {
            row.revision = None;
            for cell in &row.cells {
                self.keep_blocks(&cell.blocks);
            }
        }
        self.out.tables.insert(table.id, table);
    }

    fn keep_blocks(&mut self, blocks: &[Block]) {
        for block in blocks {
            match block {
                Block::Paragraph(id) => {
                    let len = self.from.paragraph(*id).map_or(0, Paragraph::logical_len);
                    self.keep_paragraph((*id, 0, len));
                }
                Block::Table(id) => {
                    if let Some(table) = self.from.tables.get(id) {
                        self.keep_table(table.clone());
                    }
                }
            }
        }
    }

    fn keep_paragraph(&mut self, (id, lo, hi): Piece) {
        let Some(p) = self.from.paragraph(id) else {
            return;
        };
        if lo == 0 && hi == p.logical_len() {
            self.whole.insert(id);
        }
        let mut new = Paragraph::new(id, p.props.clone());
        self.styles.extend(p.props.style_id.clone());
        self.lists
            .extend(p.props.list_ref.as_ref().map(|l| l.num_id));
        // Where every run that stays was and is now; links move along.
        let mut moved: Vec<(usize, usize, usize)> = Vec::new();
        let (mut at, mut len) = (0, 0);
        for run in &p.runs {
            let begin = at;
            at += run.logical_len();
            let deleted = run
                .revision
                .as_ref()
                .is_some_and(|r| r.layers().any(|r| r.kind == RevisionKind::Delete));
            if deleted || at <= lo || begin >= hi {
                continue;
            }
            let (mut from, mut to) = (begin, at);
            let content = match &run.content {
                InlineKind::Text(text) => {
                    let mut cut = (lo.saturating_sub(begin), (hi - begin).min(text.len()));
                    while !text.is_char_boundary(cut.0) {
                        cut.0 -= 1;
                    }
                    while !text.is_char_boundary(cut.1) {
                        cut.1 += 1;
                    }
                    (from, to) = (begin + cut.0, begin + cut.1);
                    InlineKind::Text(text[cut.0..cut.1].to_string())
                }
                other => {
                    self.keep_inline(other);
                    other.clone()
                }
            };
            self.styles.extend(run.props.char_style.clone());
            moved.push((from, to, len));
            len += to - from;
            new.runs.push(Run {
                props: run.props.clone(),
                content,
                revision: None,
                passthrough: None,
            });
        }
        for link in &p.hyperlinks {
            let inside = moved.iter().filter_map(|&(from, to, new)| {
                let (a, b) = (link.start_offset.max(from), link.end_offset.min(to));
                (a < b).then(|| (new + a - from, new + b - from))
            });
            let ends = inside.fold(None, |all: Option<(usize, usize)>, (a, b)| {
                Some(all.map_or((a, b), |(first, _)| (first, b)))
            });
            if let Some((start_offset, end_offset)) = ends {
                new.hyperlinks.push(HyperlinkSpan {
                    start_offset,
                    end_offset,
                    ..link.clone()
                });
            }
        }
        self.out.paragraphs.insert(id, new);
        self.pieces.insert(id, moved);
    }

    /// Bookmarks and controls that are in the excerpt with both ends.
    fn keep_marks(&mut self) {
        let moved = |id: &NodeId, at: usize, is_end: bool| {
            let pieces = self.pieces.get(id)?;
            if pieces.is_empty() {
                return self.whole.contains(id).then_some(0);
            }
            let mut around = pieces
                .iter()
                .filter(|(from, to, _)| (*from..=*to).contains(&at));
            let place = |(from, _, new): &(usize, usize, usize)| new + at - from;
            if is_end {
                around.next().map(place)
            } else {
                around.next_back().map(place)
            }
        };
        let mut marks = Vec::new();
        for mark in self.from.bookmarks.values().filter(|m| m.editors.is_none()) {
            let start = moved(&mark.start_para, mark.start_offset, false);
            let end = moved(&mark.end_para, mark.end_offset, true);
            if let (Some(start_offset), Some(end_offset)) = (start, end)
                && (mark.start_para != mark.end_para || start_offset <= end_offset)
            {
                marks.push(crate::BookmarkSpan {
                    start_offset,
                    end_offset,
                    ..mark.clone()
                });
            }
        }
        self.out.bookmarks = marks.into_iter().map(|m| (m.id, m)).collect();
    }

    fn keep_inline(&mut self, item: &InlineKind) {
        match item {
            InlineKind::InlineImage {
                media_id, format, ..
            } => {
                self.media
                    .extend(Some(media_id.clone()).filter(|id| !id.is_empty()));
                let source = format.look.source.as_ref();
                self.media.extend(source.map(|s| s.media_id.clone()));
            }
            InlineKind::FootnoteRef(id) => {
                if let Some(note) = self.from.footnotes.get(id) {
                    self.keep_blocks(&note.blocks);
                    self.out.footnotes.insert(*id, note.clone());
                }
            }
            InlineKind::EndnoteRef(id) => {
                if let Some(note) = self.from.endnotes.get(id) {
                    self.keep_blocks(&note.blocks);
                    self.out.endnotes.insert(*id, note.clone());
                }
            }
            _ => {}
        }
    }

    fn finish(mut self) -> Document {
        self.keep_marks();
        // Objects go with the paragraph they are attached to.
        let floats: Vec<_> = self
            .from
            .floats
            .values()
            .filter(|f| self.whole.contains(&f.anchor_para))
            .cloned()
            .collect();
        for mut float in floats {
            float.revision = None;
            self.keep_blocks(float.blocks());
            self.media.extend(float.media_ids().map(str::to_string));
            self.out.floats.insert(float.id, float);
        }
        if !matches!(self.blocks.last(), Some(Block::Paragraph(_))) {
            let id = self.out.alloc_node_id();
            let below = Paragraph::new(id, ParagraphProps::default());
            self.out.paragraphs.insert(id, below);
            self.blocks.push(Block::Paragraph(id));
        }
        self.out.sections[0].blocks = self.blocks;
        for name in &self.media {
            if let Some(bytes) = self.from.media.get(name) {
                self.out.media.insert(name.clone(), bytes.clone());
            }
        }
        self.out.styles = needed_styles(&self.from.styles, self.styles);
        let nums = &self.from.numbering;
        self.out.numbering.nums = pick(&nums.nums, |id| self.lists.contains(id));
        let kinds: BTreeSet<u32> = self
            .out
            .numbering
            .nums
            .values()
            .map(|n| n.abstract_num_id)
            .collect();
        self.out.numbering.abstract_nums = pick(&nums.abstract_nums, |id| kinds.contains(id));
        let first = self.out.all_editable_paragraph_ids()[0];
        self.out.selection = Selection::caret(DocPos::body(first, 0));
        self.out
    }
}

fn pick<K: Ord + Copy, V: Clone>(
    all: &BTreeMap<K, V>,
    keep: impl Fn(&K) -> bool,
) -> BTreeMap<K, V> {
    let kept = all.iter().filter(|(k, _)| keep(k));
    kept.map(|(k, v)| (*k, v.clone())).collect()
}

/// The styles that are used, those they are based on, and the ones every document has.
fn needed_styles(all: &StyleRegistry, used: BTreeSet<String>) -> StyleRegistry {
    let always = all.styles.values().filter(|s| s.is_default);
    let mut open: Vec<String> = always.map(|s| s.id.clone()).chain(used).collect();
    open.push("Normal".into());
    let mut out = StyleRegistry {
        doc_default_ppr: all.doc_default_ppr.clone(),
        doc_default_rpr: all.doc_default_rpr.clone(),
        styles: BTreeMap::new(),
    };
    while let Some(id) = open.pop() {
        if out.styles.contains_key(&id) {
            continue;
        }
        if let Some(style) = all.styles.get(&id) {
            open.extend(style.based_on.clone());
            open.extend(style.linked_style.clone());
            out.styles.insert(id, style.clone());
        }
    }
    out
}
