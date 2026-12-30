//! Comparing two versions of a document, and bringing the changes of two people together.
//!
//! The result is always the original with tracked changes, so rejecting them all gives it back.

use std::collections::{BTreeMap, BTreeSet};

use kata_model::{
    Block, Comment, DocOp, DocPos, Document, FloatContent, FloatingObject, InlineKind,
    MarkupDisplayMode, NoteStory, Paragraph, ParagraphProps, RevisionKind, Run, RunRevision,
    Selection, Table, Transaction,
};
use kata_primitives::NodeId;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompareOptions {
    /// Also mark text that only looks different.
    pub formatting: bool,
    pub case: bool,
    pub spaces: bool,
    /// Compare letters and not whole words.
    pub letters: bool,
    /// When the changes were made, for the marks.
    pub date: String,
}

impl Default for CompareOptions {
    fn default() -> Self {
        Self {
            formatting: true,
            case: true,
            spaces: true,
            letters: false,
            date: String::new(),
        }
    }
}

/// Marks in `original` what is different in `revised`.
///
/// Guarantees:
/// - `Accept All` on the result gives the text of `revised`.
/// - `Reject All` on the result gives `original`.
pub fn compare_documents(original: &Document, revised: &Document, author: &str) -> Document {
    compare_with(original, revised, author, &CompareOptions::default())
}

pub fn compare_with(
    original: &Document,
    revised: &Document,
    author: &str,
    options: &CompareOptions,
) -> Document {
    let base = original.without_changes(true);
    let mut out = base.clone();
    merge(
        &mut out,
        &base,
        &revised.without_changes(true),
        author,
        options,
    );
    finished(out, original)
}

/// Brings the tracked changes of two copies of one document together. `first` and `second` are the
/// copies with the names of the people who changed them.
pub fn combine_documents(
    first: (&Document, &str),
    second: (&Document, &str),
    options: &CompareOptions,
) -> Document {
    let base = first.0.without_changes(false);
    let mut out = base.clone();
    for (copy, author) in [first, second] {
        merge(
            &mut out,
            &base,
            &copy.without_changes(true),
            author,
            options,
        );
    }
    finished(out, first.0)
}

fn finished(mut out: Document, like: &Document) -> Document {
    out.track_changes = like.track_changes;
    out.track_author.clone_from(&like.track_author);
    out.markup_mode = MarkupDisplayMode::AllMarkup;
    out.undo_stack = kata_model::UndoStack::default();
    out.selection = Selection::caret(DocPos::body(out.first_paragraph_id(), 0));
    out.list_people();
    out
}

/// Changes `out`, which is `base` with changes of others, in the way in which `revised` differs
/// from `base`.
fn merge(
    out: &mut Document,
    base: &Document,
    revised: &Document,
    author: &str,
    options: &CompareOptions,
) {
    out.protect(None);
    out.mark_final(false);
    out.track_changes = true;
    out.track_author = author.to_string();
    let mut merger = Merger {
        out,
        base,
        revised,
        options,
        ops: Vec::new(),
        pairs: Vec::new(),
        notes: BTreeMap::new(),
        media: BTreeMap::new(),
        styles: BTreeSet::new(),
    };
    merger.styles();
    merger.body();
    merger.other_stories();
    merger.objects();
    let (ops, pairs) = (merger.ops, merger.pairs);
    let mut tx = Transaction::new("Compare", ops);
    tx.date.clone_from(&options.date);
    if out.apply(tx).is_ok() {
        copy_comments(out, base, revised, author, &pairs);
    }
}

/// A word, a space or something else that is only ever replaced as a whole.
struct Token {
    key: String,
    start: usize,
    end: usize,
}

fn tokens(doc: &Document, p: &Paragraph, options: &CompareOptions) -> Vec<Token> {
    let text = p.plain_text();
    let mut cuts: BTreeSet<usize> = if options.letters {
        text.grapheme_indices(true).map(|(at, _)| at).collect()
    } else {
        text.split_word_bound_indices().map(|(at, _)| at).collect()
    };
    cuts.extend([0, p.logical_len()]);
    let mut whole = BTreeMap::new();
    let mut at = 0;
    for run in &p.runs {
        let start = at;
        at += run.logical_len();
        let key = match &run.content {
            InlineKind::Text(_) | InlineKind::Tab | InlineKind::SoftBreak => continue,
            InlineKind::InlineImage { format, .. } if format.graphic.is_some() => {
                format!("\u{1}drawn {:?}", format.graphic)
            }
            InlineKind::InlineImage { media_id, .. } => {
                let bytes = doc.media.get(media_id).map_or(&[][..], Vec::as_slice);
                format!("\u{1}picture {} {:?}", bytes.len(), bytes.get(..64))
            }
            InlineKind::FootnoteRef(id) => note_key(doc, doc.footnotes.get(id)),
            InlineKind::EndnoteRef(id) => note_key(doc, doc.endnotes.get(id)),
            InlineKind::Field { code, .. } => format!("\u{1}field {}", code.trim()),
            other => format!("\u{1}{other:?}"),
        };
        cuts.retain(|cut| *cut <= start || *cut >= at);
        cuts.extend([start, at]);
        whole.insert(start, key);
    }
    let cuts: Vec<usize> = cuts.into_iter().filter(|c| *c <= at).collect();
    let mut out: Vec<Token> = Vec::with_capacity(cuts.len());
    for pair in cuts.windows(2) {
        let (start, end) = (pair[0], pair[1]);
        let key = whole.remove(&start).unwrap_or_else(|| {
            let piece = text.get(start..end).unwrap_or("\u{1}");
            match (options.case, options.spaces) {
                (_, false) if piece.trim().is_empty() => " ".into(),
                (false, _) => piece.to_lowercase(),
                _ => piece.to_string(),
            }
        });
        // Several spaces are one when they do not matter.
        if !options.spaces
            && key == " "
            && let Some(last) = out.last_mut().filter(|t| t.key == " ")
        {
            last.end = end;
            continue;
        }
        out.push(Token { key, start, end });
    }
    out
}

fn note_key(doc: &Document, note: Option<&NoteStory>) -> String {
    let blocks = note.map_or(&[][..], |n| &n.blocks);
    format!("\u{1}note {}", text_of(doc, blocks))
}

fn text_of(doc: &Document, blocks: &[Block]) -> String {
    let mut out = String::new();
    for block in blocks {
        match block {
            Block::Paragraph(id) => {
                if let Some(p) = doc.paragraph(*id) {
                    out.push_str(&p.plain_text());
                }
                out.push('\n');
            }
            Block::Table(id) => {
                for row in doc.tables.get(id).iter().flat_map(|t| &t.rows) {
                    for cell in &row.cells {
                        out.push_str(&text_of(doc, &cell.blocks));
                        out.push('\t');
                    }
                }
            }
        }
    }
    out
}

/// Equal entries of two lists that are in the same order, as pairs of places.
fn matches(a: &[&str], b: &[&str]) -> Vec<(usize, usize)> {
    const LARGE: usize = 4_000_000;
    let same = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let mut out: Vec<(usize, usize)> = (0..same).map(|i| (i, i)).collect();
    let (a_rest, b_rest) = (&a[same..], &b[same..]);
    let tail = a_rest.iter().rev().zip(b_rest.iter().rev());
    let tail = tail.take_while(|(x, y)| x == y).count();
    let (n, m) = (a_rest.len() - tail, b_rest.len() - tail);
    if n > 0 && m > 0 {
        let (x, y) = (&a_rest[..n], &b_rest[..m]);
        let inner = if n * m <= LARGE {
            longest(x, y)
        } else {
            by_unique(x, y)
        };
        out.extend(inner.into_iter().map(|(i, j)| (i + same, j + same)));
    }
    out.extend((0..tail).map(|k| (same + n + k, same + m + k)));
    out
}

/// The longest common part.
fn longest(a: &[&str], b: &[&str]) -> Vec<(usize, usize)> {
    let width = b.len() + 1;
    let mut best = vec![0_u32; (a.len() + 1) * width];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            best[i * width + j] = if a[i] == b[j] {
                best[(i + 1) * width + j + 1] + 1
            } else {
                best[(i + 1) * width + j].max(best[i * width + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::new();
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            out.push((i, j));
            i += 1;
            j += 1;
        } else if best[(i + 1) * width + j] >= best[i * width + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

/// For very long lists: what is there once on both sides holds the rest in place.
fn by_unique(a: &[&str], b: &[&str]) -> Vec<(usize, usize)> {
    fn once<'a>(list: &[&'a str]) -> BTreeMap<&'a str, usize> {
        let mut seen: BTreeMap<&str, (usize, bool)> = BTreeMap::new();
        for (i, key) in list.iter().enumerate() {
            seen.entry(key)
                .and_modify(|e| e.1 = false)
                .or_insert((i, true));
        }
        let single = seen.into_iter().filter(|(_, (_, single))| *single);
        single.map(|(key, (i, _))| (key, i)).collect()
    }
    let (left, right) = (once(a), once(b));
    let shared = left.iter().filter_map(|(k, i)| Some((*i, *right.get(k)?)));
    let mut shared: Vec<(usize, usize)> = shared.collect();
    shared.sort_unstable();
    // The longest run of these pairs that rises on both sides
    let mut ends: Vec<usize> = Vec::new();
    let mut before: Vec<Option<usize>> = vec![None; shared.len()];
    for k in 0..shared.len() {
        let place = ends.partition_point(|e| shared[*e].1 < shared[k].1);
        before[k] = place.checked_sub(1).map(|p| ends[p]);
        if place == ends.len() {
            ends.push(k);
        } else {
            ends[place] = k;
        }
    }
    let mut anchors = Vec::new();
    let mut next = ends.last().copied();
    while let Some(k) = next {
        anchors.push(shared[k]);
        next = before[k];
    }
    anchors.reverse();
    if anchors.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    for (x, y) in anchors.into_iter().chain([(a.len(), b.len())]) {
        let inner = matches(&a[i..x], &b[j..y]);
        out.extend(inner.into_iter().map(|(p, q)| (p + i, q + j)));
        if x < a.len() && y < b.len() {
            out.push((x, y));
        }
        (i, j) = (x + 1, y + 1);
        if i > a.len() || j > b.len() {
            break;
        }
    }
    out
}

/// Texts that are at least this much alike are versions of each other.
const ENOUGH: u32 = 350;

/// How much two texts have in common, from 0 to 1000.
fn likeness(a: &str, b: &str) -> u32 {
    if a.trim().is_empty() || b.trim().is_empty() {
        // A paragraph can lose all of its text, if there is no better explanation.
        return if a.trim() == b.trim() { 1000 } else { ENOUGH };
    }
    let count = |text: &str| {
        let mut words: BTreeMap<String, i32> = BTreeMap::new();
        for word in text.unicode_words() {
            *words.entry(word.to_lowercase()).or_default() += 1;
        }
        words
    };
    let (left, right) = (count(a), count(b));
    let total: i32 = left.values().chain(right.values()).sum();
    let shared = left
        .iter()
        .filter_map(|(w, n)| Some((*n).min(*right.get(w)?)));
    let shared: i32 = shared.sum();
    if total == 0 {
        return u32::from(a == b) * 1000;
    }
    (shared * 2000 / total) as u32
}

/// Pairs what belongs together: equal texts first, then those between them that are alike.
/// `may_pair` tells which kinds fit each other.
fn pair_up(
    a: &[String],
    b: &[String],
    may_pair: impl Fn(usize, usize) -> bool,
) -> Vec<(usize, usize)> {
    fn refs(list: &[String]) -> Vec<&str> {
        list.iter().map(String::as_str).collect()
    }
    let mut anchors = matches(&refs(a), &refs(b));
    // An empty line holds nothing in place.
    anchors.retain(|(i, j)| may_pair(*i, *j));
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    for (x, y) in anchors.into_iter().chain([(a.len(), b.len())]) {
        let (n, m) = (x - i, y - j);
        if n > 0 && m > 0 {
            if n * m <= 40_000 {
                out.extend(
                    alike(&a[i..x], &b[j..y], |p, q| may_pair(p + i, q + j))
                        .into_iter()
                        .map(|(p, q)| (p + i, q + j)),
                );
            } else {
                let both = (0..n.min(m)).map(|k| (k + i, k + j));
                out.extend(both.filter(|(p, q)| may_pair(*p, *q)));
            }
        }
        if x < a.len() && y < b.len() {
            out.push((x, y));
        }
        (i, j) = ((x + 1).min(a.len()), (y + 1).min(b.len()));
    }
    out
}

fn alike(
    a: &[String],
    b: &[String],
    may_pair: impl Fn(usize, usize) -> bool,
) -> Vec<(usize, usize)> {
    let width = b.len() + 1;
    let mut score = vec![0_u32; a.len() * b.len()];
    for (i, x) in a.iter().enumerate() {
        for (j, y) in b.iter().enumerate() {
            if may_pair(i, j) {
                score[i * b.len() + j] = likeness(x, y);
            }
        }
    }
    let of = |i: usize, j: usize| score[i * b.len() + j];
    let mut best = vec![0_u32; (a.len() + 1) * width];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            let skip = best[(i + 1) * width + j].max(best[i * width + j + 1]);
            let pair = best[(i + 1) * width + j + 1] + of(i, j);
            best[i * width + j] = if of(i, j) >= ENOUGH {
                skip.max(pair)
            } else {
                skip
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::new();
    while i < a.len() && j < b.len() {
        let here = best[i * width + j];
        if of(i, j) >= ENOUGH && here == best[(i + 1) * width + j + 1] + of(i, j) {
            out.push((i, j));
            i += 1;
            j += 1;
        } else if here == best[(i + 1) * width + j] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

/// Whether text is part of the base, that is not inserted by anybody.
fn is_base(run: &Run) -> bool {
    let inserted = |r: &RunRevision| r.layers().any(|r| r.kind == RevisionKind::Insert);
    !run.revision.as_ref().is_some_and(inserted)
}

/// Where the text of the base is in a paragraph that others changed: start there, start here and
/// length of each piece.
struct Places(Vec<(usize, usize, usize)>);

impl Places {
    fn new(p: &Paragraph, seen: impl Fn(&Run) -> bool) -> Self {
        let mut out: Vec<(usize, usize, usize)> = Vec::new();
        let (mut there, mut here) = (0, 0);
        for run in &p.runs {
            let len = run.logical_len();
            if seen(run) {
                match out.last_mut() {
                    Some((_, start, l)) if *start + *l == here => *l += len,
                    _ => out.push((there, here, len)),
                }
                there += len;
            }
            here += len;
        }
        Self(out)
    }

    /// The pieces of a range, the last first.
    fn ranges(&self, start: usize, end: usize) -> Vec<(usize, usize)> {
        let pieces = self.0.iter().rev();
        pieces
            .filter_map(|(there, here, len)| {
                let (lo, hi) = (start.max(*there), end.min(there + len));
                (lo < hi).then(|| (here + lo - there, here + hi - there))
            })
            .collect()
    }

    /// Where something new goes: right before the text behind it.
    fn place(&self, at: usize, end: usize) -> usize {
        let mut pieces = self.0.iter();
        pieces
            .find(|(there, _, len)| (*there..there + len).contains(&at))
            .map_or(end, |(there, here, _)| here + at - there)
    }
}

struct Merger<'a> {
    out: &'a mut Document,
    base: &'a Document,
    revised: &'a Document,
    options: &'a CompareOptions,
    ops: Vec<DocOp>,
    /// Paragraphs of the base and what became of them
    pairs: Vec<(NodeId, NodeId)>,
    notes: BTreeMap<(bool, u32), u32>,
    media: BTreeMap<String, String>,
    styles: BTreeSet<String>,
}

impl Merger<'_> {
    /// Styles that only the other document has.
    fn styles(&mut self) {
        for (id, style) in &self.revised.styles.styles {
            if !self.out.styles.styles.contains_key(id) && self.styles.insert(id.clone()) {
                self.ops.push(DocOp::UpsertStyle {
                    style: Box::new(style.clone()),
                });
            }
        }
        for (id, style) in &self.revised.table_styles {
            if !self.out.table_styles.contains_key(id) {
                self.ops.push(DocOp::UpsertTableStyle {
                    style: style.clone(),
                });
            }
        }
    }

    fn body(&mut self) {
        let flat = |doc: &Document| -> Vec<Block> {
            doc.sections.iter().flat_map(|s| s.blocks.clone()).collect()
        };
        let (old, new) = (flat(self.base), flat(self.revised));
        let text = |doc: &Document, blocks: &[Block]| -> Vec<String> {
            let texts = blocks.iter().map(|b| text_of(doc, &[*b]));
            texts.collect()
        };
        let (a, b) = (text(self.base, &old), text(self.revised, &new));
        let pairs = pair_up(&a, &b, |i, j| match (old[i], new[j]) {
            (Block::Paragraph(_), Block::Paragraph(_)) => true,
            (Block::Table(x), Block::Table(y)) => {
                let columns = |doc: &Document, id| doc.tables.get(&id).map(|t| t.grid_cols.len());
                columns(self.base, x) == columns(self.revised, y)
            }
            _ => false,
        });
        // From the end, so that what comes before stays where it is.
        let (mut i, mut j) = (old.len(), new.len());
        for (x, y) in pairs
            .into_iter()
            .rev()
            .map(Some)
            .chain([None])
            .map(|p| match p {
                Some((x, y)) => (x + 1, y + 1),
                None => (0, 0),
            })
        {
            for k in (y..j).rev() {
                self.insert_block(new[k], old.get(i).copied(), old.last().copied());
            }
            for k in (x..i).rev() {
                self.delete_block(old[k]);
            }
            if x > 0 {
                match (old[x - 1], new[y - 1]) {
                    (Block::Paragraph(p), Block::Paragraph(q)) => self.paragraph(p, q),
                    (Block::Table(p), Block::Table(q)) => self.table(p, q),
                    _ => {}
                }
            }
            (i, j) = (x.saturating_sub(1), y.saturating_sub(1));
        }
    }

    fn place_of(&self, block: Block) -> Option<(usize, usize)> {
        let sections = self.out.sections.iter().enumerate();
        let mut found =
            sections.filter_map(|(n, s)| Some((n, s.blocks.iter().position(|b| *b == block)?)));
        found.next()
    }

    /// Puts a block before another one, or at the end behind `last`.
    fn insert_block(&mut self, block: Block, before: Option<Block>, last: Option<Block>) {
        let place = before.and_then(|b| self.place_of(b));
        let place = place.or_else(|| last.and_then(|b| self.place_of(b)).map(|(s, i)| (s, i + 1)));
        let Some((section_idx, mut block_idx)) = place else {
            return;
        };
        if before.is_none() {
            block_idx = self.out.sections[section_idx].blocks.len();
        }
        // Somebody else may have added the same.
        let text = text_of(self.revised, &[block]);
        let blocks = &self.out.sections[section_idx].blocks[..block_idx];
        let added = blocks.iter().rev().take_while(|b| self.is_new(**b));
        if added
            .into_iter()
            .any(|b| text_of(self.out, &[*b]) == text && !text.trim().is_empty())
        {
            return;
        }
        match block {
            Block::Paragraph(id) => {
                let Some(p) = self.revised.paragraph(id) else {
                    return;
                };
                let paragraph = self.copy(p);
                self.ops.push(DocOp::InsertParagraph {
                    section_idx,
                    block_idx,
                    paragraph,
                });
            }
            Block::Table(id) => {
                let mut owned_paragraphs = Vec::new();
                let mut owned_nested_tables = Vec::new();
                let Some(table) =
                    self.copy_table(id, &mut owned_paragraphs, &mut owned_nested_tables)
                else {
                    return;
                };
                self.ops.push(DocOp::InsertTable {
                    section_idx,
                    block_idx,
                    table,
                    owned_paragraphs,
                    owned_nested_tables,
                });
            }
        }
    }

    fn is_new(&self, block: Block) -> bool {
        match block {
            Block::Paragraph(id) => {
                let p = self.out.paragraph(id);
                p.is_some_and(|p| p.revision.is_marked(RevisionKind::Insert))
                    && self.base.paragraph(id).is_none()
            }
            Block::Table(id) => !self.base.tables.contains_key(&id),
        }
    }

    fn delete_block(&mut self, block: Block) {
        let Some((section_idx, block_idx)) = self.place_of(block) else {
            return;
        };
        self.ops.push(match block {
            Block::Paragraph(_) => DocOp::DeleteParagraph {
                section_idx,
                block_idx,
            },
            Block::Table(_) => DocOp::DeleteTable {
                section_idx,
                block_idx,
            },
        });
    }

    fn table(&mut self, old: NodeId, new: NodeId) {
        let (Some(a), Some(b)) = (self.base.tables.get(&old), self.revised.tables.get(&new)) else {
            return;
        };
        let rows = |doc: &Document, t: &Table| -> Vec<String> {
            let row = |r: &kata_model::TableRow| {
                let cells = r.cells.iter().map(|c| text_of(doc, &c.blocks));
                cells.collect::<Vec<_>>().join("\t")
            };
            t.rows.iter().map(row).collect()
        };
        let (x, y) = (rows(self.base, a), rows(self.revised, b));
        let mut pairs = pair_up(&x, &y, |i, j| {
            a.rows[i].cells.len() == b.rows[j].cells.len()
        });
        // The same number of rows with other text: these are the same rows.
        if a.rows.len() == b.rows.len() && pairs.len() < a.rows.len() {
            let fits = |i: &usize| a.rows[*i].cells.len() == b.rows[*i].cells.len();
            if (0..a.rows.len()).all(|i| fits(&i)) {
                pairs = (0..a.rows.len()).map(|i| (i, i)).collect();
            }
        }
        for (i, j) in &pairs {
            for (c, d) in a.rows[*i].cells.iter().zip(&b.rows[*j].cells) {
                self.blocks_in_place(&c.blocks, &d.blocks);
            }
        }
        if pairs.len() == a.rows.len() && pairs.len() == b.rows.len() {
            return;
        }
        // Rows that are new or gone; the text of the others is changed by the steps above.
        let Some(now) = self.out.tables.get(&old).cloned() else {
            return;
        };
        let first_id =
            |r: &kata_model::TableRow| r.cells.first().and_then(|c| c.blocks.first()).copied();
        let place = |row: usize, table: &Table| {
            let wanted = first_id(&a.rows[row]);
            table.rows.iter().position(|r| first_id(r) == wanted)
        };
        let mut table = now;
        let (mut upsert, mut nested, mut remove) = (Vec::new(), Vec::new(), Vec::new());
        for i in (0..a.rows.len()).rev() {
            if !pairs.iter().any(|(p, _)| *p == i)
                && let Some(at) = place(i, &table)
            {
                remove.extend(table.remove_rows(at..at + 1));
            }
        }
        for j in (0..b.rows.len()).filter(|j| !pairs.iter().any(|(_, q)| q == j)) {
            let mut row = b.rows[j].clone();
            for cell in &mut row.cells {
                cell.blocks = self.copy_blocks(&cell.blocks.clone(), &mut upsert, &mut nested);
            }
            let before = pairs.iter().rev().find(|(_, q)| *q < j);
            let at = before
                .and_then(|(p, _)| place(*p, &table))
                .map_or(0, |at| at + 1);
            // Behind the new rows that are already there.
            let is_new = |r: &kata_model::TableRow| match first_id(r) {
                Some(Block::Paragraph(id)) => self.base.paragraph(id).is_none(),
                _ => false,
            };
            let skip = table.rows[at..].iter().take_while(|r| is_new(r)).count();
            table.rows.insert(at + skip, row);
        }
        if !nested.is_empty() {
            self.ops.push(DocOp::StoreTables {
                tables: nested,
                paragraphs: Vec::new(),
                remove_tables: Vec::new(),
                remove_paragraphs: Vec::new(),
            });
        }
        self.ops.push(DocOp::ReplaceTable {
            table_id: old,
            table,
            upsert_paragraphs: upsert,
            remove_paragraphs: remove,
        });
    }

    /// Changes the text of a cell, header or note, where paragraphs are only split and joined.
    fn blocks_in_place(&mut self, old: &[Block], new: &[Block]) {
        let paragraphs = |blocks: &[Block]| -> Vec<NodeId> {
            let ids = blocks.iter().filter_map(|b| match b {
                Block::Paragraph(id) => Some(*id),
                Block::Table(_) => None,
            });
            ids.collect()
        };
        let (a, b) = (paragraphs(old), paragraphs(new));
        let tables = old.iter().zip(new).filter_map(|(x, y)| match (x, y) {
            (Block::Table(x), Block::Table(y)) => Some((*x, *y)),
            _ => None,
        });
        for (x, y) in tables.collect::<Vec<_>>() {
            let columns = |doc: &Document, id| doc.tables.get(&id).map(|t| t.grid_cols.len());
            if columns(self.base, x) == columns(self.revised, y) {
                self.table(x, y);
            }
        }
        let Some(last) = a.len().min(b.len()).checked_sub(1) else {
            return;
        };
        // Paragraphs that are left over, from the end
        for pair in a[last..].windows(2).rev() {
            let len = self
                .out
                .paragraph(pair[1])
                .map_or(0, Paragraph::logical_len);
            if len > 0 {
                self.ops.push(DocOp::DeleteRange {
                    para: pair[1],
                    start: 0,
                    end: len,
                });
            }
            self.ops
                .push(DocOp::MergeParagraphWithNext { para: pair[0] });
        }
        let new_ones: Vec<Paragraph> = b[last + 1..]
            .iter()
            .filter_map(|id| Some(self.copy(self.revised.paragraph(*id)?)))
            .collect();
        let end = self
            .out
            .paragraph(a[last])
            .map_or(0, Paragraph::logical_len);
        for p in new_ones.into_iter().rev() {
            self.ops.push(DocOp::SplitParagraph {
                para: a[last],
                offset: end,
                new_id: p.id,
                apply_next_style: false,
            });
            self.insert_runs(p.id, 0, &p.runs);
        }
        for (x, y) in a.iter().zip(&b).rev() {
            self.paragraph(*x, *y);
        }
    }

    fn insert_runs(&mut self, para: NodeId, offset: usize, runs: &[Run]) {
        let mut at = offset;
        for run in runs {
            let props = run.props.clone();
            self.ops.push(match &run.content {
                InlineKind::Text(text) => DocOp::InsertText {
                    para,
                    offset: at,
                    text: text.clone(),
                    props,
                },
                item => DocOp::InsertInline {
                    para,
                    offset: at,
                    item: item.clone(),
                    props,
                },
            });
            at += run.logical_len();
        }
    }

    fn paragraph(&mut self, old: NodeId, new: NodeId) {
        let (Some(a), Some(b)) = (self.base.paragraph(old), self.revised.paragraph(new)) else {
            return;
        };
        let Some(now) = self.out.paragraph(old).cloned() else {
            return;
        };
        self.pairs.push((old, new));
        let places = Places::new(&now, is_base);
        let end = now.logical_len();
        let (x, y) = (
            tokens(self.base, a, self.options),
            tokens(self.revised, b, self.options),
        );
        let keys = |list: &[Token]| -> Vec<String> { list.iter().map(|t| t.key.clone()).collect() };
        let (x_keys, y_keys) = (keys(&x), keys(&y));
        let left: Vec<&str> = x_keys.iter().map(String::as_str).collect();
        let right: Vec<&str> = y_keys.iter().map(String::as_str).collect();
        let pairs = matches(&left, &right);
        let mut formats = Vec::new();
        let (mut i, mut j) = (x.len(), y.len());
        for pair in pairs.into_iter().rev().map(Some).chain([None]) {
            let (p, q) = pair.map_or((0, 0), |(p, q)| (p + 1, q + 1));
            if q < j {
                let runs = self.runs_between(b, y[q].start, y[j - 1].end);
                let at = x.get(i).map_or(a.logical_len(), |t| t.start);
                let at = places.place(at, end);
                if !already_there(&now, at, &runs) {
                    self.insert_runs(old, at, &runs);
                }
            }
            if p < i {
                for (start, end) in places.ranges(x[p].start, x[i - 1].end) {
                    self.ops.push(DocOp::DeleteRange {
                        para: old,
                        start,
                        end,
                    });
                }
            }
            if let Some((p, q)) = pair {
                formats.push((x[p].start, x[p].end, y[q].start, y[q].end));
                (i, j) = (p, q);
            }
        }
        if self.options.formatting {
            self.formats(a, b, formats);
            self.paragraph_format(a, b, &now);
        }
    }

    /// Marks text that is the same but looks different. This has to come before the steps that
    /// change the text, as it uses the places from before.
    fn formats(&mut self, a: &Paragraph, b: &Paragraph, tokens: Vec<(usize, usize, usize, usize)>) {
        let Some(now) = self.out.paragraph(a.id) else {
            return;
        };
        let places = Places::new(now, is_base);
        let mut ops = Vec::new();
        for (start, end, other, other_end) in tokens {
            if end - start != other_end - other {
                continue;
            }
            // A word can be made of several runs.
            let inner = |p: &Paragraph, from: usize| -> BTreeSet<usize> {
                let ends = p.runs.iter().scan(0, |at, r| {
                    *at += r.logical_len();
                    Some(*at)
                });
                let inside = ends.filter(|e| (from..from + end - start).contains(e));
                inside.map(|e| e - from).collect()
            };
            let mut cuts = inner(a, start);
            cuts.extend(inner(b, other));
            cuts.extend([0, end - start]);
            let cuts: Vec<usize> = cuts.into_iter().collect();
            for piece in cuts.windows(2) {
                let new = run_at(b, other + piece[0]).map(|r| &r.props);
                let old = run_at(a, start + piece[0]).map(|r| &r.props);
                let (Some(new), Some(old)) = (new, old) else {
                    continue;
                };
                if new == old {
                    continue;
                }
                for (start, end) in places.ranges(start + piece[0], start + piece[1]) {
                    ops.push(DocOp::ClearDirectRunFormat {
                        para: a.id,
                        start,
                        end,
                    });
                    ops.push(DocOp::FormatRange {
                        para: a.id,
                        start,
                        end,
                        delta: new.clone(),
                    });
                }
            }
        }
        let own = self.ops.iter().position(|op| {
            matches!(op, DocOp::InsertText { para, .. } | DocOp::InsertInline { para, .. }
                | DocOp::DeleteRange { para, .. } if *para == a.id)
        });
        let at = own.unwrap_or(self.ops.len());
        self.ops.splice(at..at, ops);
    }

    fn paragraph_format(&mut self, a: &Paragraph, b: &Paragraph, now: &Paragraph) {
        // The numbers of lists differ from file to file.
        let look = |p: &Paragraph| ParagraphProps {
            list_ref: None,
            list_code: None,
            rpr_mark: None,
            ..p.props.clone()
        };
        let listed = |p: &Paragraph| p.props.list_ref.map(|l| l.ilvl);
        if look(a) == look(b) && listed(a) == listed(b) {
            return;
        }
        let known = |l: &kata_model::ListRef| self.out.numbering.nums.contains_key(&l.num_id);
        let props = ParagraphProps {
            list_ref: if listed(a) == listed(b) {
                now.props.list_ref
            } else {
                b.props.list_ref.filter(known)
            },
            list_code: now.props.list_code.clone(),
            rpr_mark: now.props.rpr_mark.clone(),
            ..b.props.clone()
        };
        self.ops
            .push(DocOp::SetParagraphProps { para: a.id, props });
    }

    /// Copies of the runs of a paragraph of the other document between two places.
    fn runs_between(&mut self, p: &Paragraph, start: usize, end: usize) -> Vec<Run> {
        let mut at = 0;
        let mut out = Vec::new();
        for run in &p.runs {
            let from = at;
            at += run.logical_len();
            let (lo, hi) = (start.max(from), end.min(at));
            if lo >= hi {
                continue;
            }
            let mut piece = run.clone();
            if let InlineKind::Text(text) = &run.content {
                piece.content = InlineKind::Text(text[lo - from..hi - from].to_string());
            }
            out.push(self.fitting(piece));
        }
        out
    }

    /// A run of the other document with notes and pictures that exist in this one.
    fn fitting(&mut self, mut run: Run) -> Run {
        run.revision = None;
        run.passthrough = None;
        match &mut run.content {
            InlineKind::InlineImage { media_id, .. } if !media_id.is_empty() => {
                *media_id = self.picture(media_id);
            }
            InlineKind::FootnoteRef(id) => *id = self.note(*id, false),
            InlineKind::EndnoteRef(id) => *id = self.note(*id, true),
            _ => {}
        }
        run
    }

    fn picture(&mut self, id: &str) -> String {
        if let Some(known) = self.media.get(id) {
            return known.clone();
        }
        let bytes = self.revised.media.get(id).cloned().unwrap_or_default();
        let mut name = id.to_string();
        let mut n = 1;
        while self.out.media.get(&name).is_some_and(|b| *b != bytes)
            || self.media.values().any(|used| *used == name)
        {
            n += 1;
            name = format!("copy{n}-{id}");
        }
        if !self.out.media.contains_key(&name) {
            self.ops.push(DocOp::AddMedia {
                media_id: name.clone(),
                bytes,
            });
        }
        self.media.insert(id.to_string(), name.clone());
        name
    }

    fn note(&mut self, id: u32, endnote: bool) -> u32 {
        if let Some(known) = self.notes.get(&(endnote, id)) {
            return *known;
        }
        let of = |doc: &Document| -> Option<u32> {
            let notes = if endnote {
                &doc.endnotes
            } else {
                &doc.footnotes
            };
            notes.keys().next_back().copied()
        };
        let used = self
            .notes
            .iter()
            .filter(|(k, _)| k.0 == endnote)
            .map(|(_, v)| *v);
        let new_id = used.chain(of(self.out)).max().unwrap_or(0) + 1;
        self.notes.insert((endnote, id), new_id);
        let source = if endnote {
            self.revised.endnotes.get(&id)
        } else {
            self.revised.footnotes.get(&id)
        };
        let mut owned_paragraphs = Vec::new();
        let mut nested = Vec::new();
        let blocks = source.map(|n| n.blocks.clone()).unwrap_or_default();
        let mut blocks = self.copy_blocks(&blocks, &mut owned_paragraphs, &mut nested);
        blocks.retain(|b| matches!(b, Block::Paragraph(_)));
        if blocks.is_empty() {
            let empty = Paragraph::new(self.out.alloc_node_id(), ParagraphProps::default());
            blocks.push(Block::Paragraph(empty.id));
            owned_paragraphs.push(empty);
        }
        let note = NoteStory {
            id: new_id,
            blocks,
            mark: source.and_then(|n| n.mark.clone()),
        };
        self.ops.push(if endnote {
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
        new_id
    }

    fn copy(&mut self, p: &Paragraph) -> Paragraph {
        let mut copy = p.clone();
        copy.id = self.out.alloc_node_id();
        copy.passthrough = None;
        let known = |l: &kata_model::ListRef| self.out.numbering.nums.contains_key(&l.num_id);
        copy.props.list_ref = copy.props.list_ref.filter(known);
        copy.revision = kata_model::ParagraphRevision::default();
        copy.runs = p.runs.iter().map(|r| self.fitting(r.clone())).collect();
        copy
    }

    fn copy_blocks(
        &mut self,
        blocks: &[Block],
        paragraphs: &mut Vec<Paragraph>,
        nested: &mut Vec<Table>,
    ) -> Vec<Block> {
        let mut out = Vec::with_capacity(blocks.len());
        for block in blocks {
            match *block {
                Block::Paragraph(id) => {
                    if let Some(p) = self.revised.paragraph(id) {
                        let p = self.copy(p);
                        out.push(Block::Paragraph(p.id));
                        paragraphs.push(p);
                    }
                }
                Block::Table(id) => {
                    if let Some(table) = self.copy_table(id, paragraphs, nested) {
                        out.push(Block::Table(table.id));
                        nested.push(table);
                    }
                }
            }
        }
        out
    }

    fn copy_table(
        &mut self,
        id: NodeId,
        paragraphs: &mut Vec<Paragraph>,
        nested: &mut Vec<Table>,
    ) -> Option<Table> {
        let mut table = self.revised.tables.get(&id)?.clone();
        table.id = self.out.alloc_node_id();
        table.passthrough = None;
        for cell in table.rows.iter_mut().flat_map(|r| &mut r.cells) {
            cell.blocks = self.copy_blocks(&cell.blocks.clone(), paragraphs, nested);
        }
        Some(table)
    }

    /// Headers, footers and notes that both documents have.
    fn other_stories(&mut self) {
        let mut all: Vec<(Vec<Block>, Vec<Block>)> = Vec::new();
        for (a, b) in [
            (&self.base.headers, &self.revised.headers),
            (&self.base.footers, &self.revised.footers),
        ] {
            for (id, story) in a {
                if let Some(other) = b.get(id) {
                    all.push((story.blocks.clone(), other.blocks.clone()));
                }
            }
        }
        // Notes belong together by the text they are attached to.
        for endnotes in [false, true] {
            let refs = |doc: &Document| -> Vec<u32> {
                doc.note_refs(endnotes).map(|(_, _, id)| id).collect()
            };
            let (a, b) = (refs(self.base), refs(self.revised));
            if a.len() != b.len() {
                continue;
            }
            for (x, y) in a.into_iter().zip(b) {
                let of = |doc: &Document, id: u32| {
                    let notes = if endnotes {
                        &doc.endnotes
                    } else {
                        &doc.footnotes
                    };
                    notes.get(&id).map(|n| n.blocks.clone())
                };
                if self.notes.contains_key(&(endnotes, y)) {
                    continue;
                }
                if let (Some(x), Some(y)) = (of(self.base, x), of(self.revised, y)) {
                    all.push((x, y));
                }
            }
        }
        for (a, b) in all {
            self.blocks_in_place(&a, &b);
        }
    }

    /// Pictures, shapes and text boxes that text flows around.
    fn objects(&mut self) {
        let same = |a: &FloatingObject, b: &FloatingObject| {
            (a.width, a.height) == (b.width, b.height)
                && match (&a.content, &b.content) {
                    (
                        FloatContent::Image { media_id: x, .. },
                        FloatContent::Image { media_id: y, .. },
                    ) => self.base.media.get(x) == self.revised.media.get(y),
                    (FloatContent::Shape(x), FloatContent::Shape(y)) => x.geometry == y.geometry,
                    _ => false,
                }
        };
        let mut left: Vec<&FloatingObject> = self.revised.floats.values().collect();
        let mut gone = Vec::new();
        let mut texts = Vec::new();
        for float in self.base.floats.values() {
            if let Some(at) = left.iter().position(|other| same(float, other)) {
                let other = left.remove(at);
                texts.push((float.blocks().to_vec(), other.blocks().to_vec()));
            } else {
                gone.push(float.id);
            }
        }
        let added: Vec<FloatingObject> = left.into_iter().cloned().collect();
        for (a, b) in texts {
            self.blocks_in_place(&a, &b);
        }
        self.ops
            .extend(gone.into_iter().map(|id| DocOp::RemoveFloat { id }));
        let mut next_id = self.out.floats.keys().next_back().map_or(1, |id| id + 1);
        for mut float in added {
            let pair = self.pairs.iter().find(|(_, new)| *new == float.anchor_para);
            let Some((anchor, _)) = pair else {
                continue;
            };
            float.anchor_para = *anchor;
            float.id = next_id;
            next_id += 1;
            float.group = None;
            float.revision = None;
            let mut owned_paragraphs = Vec::new();
            let mut owned_tables = Vec::new();
            match &mut float.content {
                FloatContent::Image { media_id, .. } => *media_id = self.picture(media_id),
                FloatContent::Shape(shape) => {
                    shape.next = None;
                    shape.blocks = self.copy_blocks(
                        &shape.blocks.clone(),
                        &mut owned_paragraphs,
                        &mut owned_tables,
                    );
                }
            }
            self.ops.push(DocOp::UpsertFloat {
                float,
                owned_paragraphs,
                owned_tables,
            });
        }
    }
}

fn run_at(p: &Paragraph, offset: usize) -> Option<&Run> {
    let mut at = 0;
    p.runs.iter().find(|r| {
        at += r.logical_len();
        offset < at
    })
}

/// Whether somebody else already inserted the same text before a place.
fn already_there(p: &Paragraph, at: usize, runs: &[Run]) -> bool {
    let len: usize = runs.iter().map(Run::logical_len).sum();
    let Some(start) = at.checked_sub(len).filter(|_| len > 0) else {
        return false;
    };
    let mut place = 0;
    for run in &p.runs {
        let from = place;
        place += run.logical_len();
        if from < at && place > start && is_base(run) {
            return false;
        }
    }
    let new: String = {
        let mut joined = Paragraph::new(NodeId(0), ParagraphProps::default());
        joined.runs = runs.to_vec();
        joined.plain_text()
    };
    p.plain_text().get(start..at) == Some(new.as_str())
}

/// Takes over comments that only the other document has.
fn copy_comments(
    out: &mut Document,
    base: &Document,
    revised: &Document,
    author: &str,
    pairs: &[(NodeId, NodeId)],
) {
    let known = |doc: &Document, c: &Comment| {
        let mut all = doc.comments.values();
        all.any(|o| o.text == c.text && o.author == c.author && o.timestamp == c.timestamp)
    };
    let mut ids = BTreeMap::new();
    let mut next = out.comments.keys().next_back().map_or(1, |id| id + 1);
    let mut ops = Vec::new();
    for comment in revised.comments.values() {
        if known(base, comment) || known(out, comment) {
            continue;
        }
        let place = |para: NodeId, offset: usize| {
            let (here, _) = pairs.iter().find(|(_, new)| *new == para)?;
            let p = out.paragraph(*here)?;
            // The text as the author of the other document sees it
            let places = Places::new(p, |run| {
                run.revision
                    .iter()
                    .flat_map(RunRevision::layers)
                    .all(|r| match r.kind {
                        RevisionKind::Insert => r.meta.author == author,
                        RevisionKind::Delete => r.meta.author != author,
                        RevisionKind::FormatChange => true,
                    })
            });
            Some((*here, places.place(offset, p.logical_len())))
        };
        let start = place(comment.start_para, comment.start_offset);
        let end = place(comment.end_para, comment.end_offset);
        let (Some(start), Some(end)) = (start, end) else {
            continue;
        };
        ids.insert(comment.id, next);
        let mut copy = comment.clone();
        copy.id = next;
        copy.parent_id = comment.parent_id.and_then(|p| ids.get(&p).copied());
        (copy.start_para, copy.start_offset) = start;
        (copy.end_para, copy.end_offset) = end;
        next += 1;
        ops.push(DocOp::UpsertComment { comment: copy });
    }
    if !ops.is_empty() {
        let _ = out.apply(Transaction::new("Comments", ops).untracked());
    }
}
