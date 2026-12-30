use kata_primitives::{Color, NodeId};
use serde::{Deserialize, Serialize};

use crate::node::{
    BookmarkSpan, DocumentSettings, FloatingObject, HeaderFooterStory, HyperlinkSpan, InlineKind,
    NoteStory, Paragraph, Run, SectionProps, Selection, Table,
};
use crate::numbering::NumberingRegistry;
use crate::review::{Comment, MarkupDisplayMode, ParagraphRevision, RunRevision};
use crate::style::{ParagraphProps, RunProps, StyleDef, Theme};
use crate::table_style::TableStyleDef;

/// Keeps pictures compact in the JSON recovery journal.
mod base64_bytes {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&STANDARD.encode(bytes))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        let text = String::deserialize(d)?;
        STANDARD.decode(text).map_err(D::Error::custom)
    }
}

/// Coalescing key allowing rapid sequential typing to group into a single logical Undo step.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CoalesceKey {
    Typing {
        para: NodeId,
    },
    Backspace {
        para: NodeId,
    },
    RulerDrag {
        para: NodeId,
    },
    /// One way of the eraser.
    Erase {
        way: u64,
    },
}

/// Atomic, strictly invertible document mutations.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DocOp {
    InsertText {
        para: NodeId,
        offset: usize,
        text: String,
        props: RunProps,
    },
    DeleteRange {
        para: NodeId,
        start: usize,
        end: usize,
    },
    /// Internal exact-restoration op used by Undo when deleting across runs/inlines.
    ReplaceRuns {
        para: NodeId,
        runs: Vec<Run>,
    },
    /// Marks text as a tracked change, or removes the mark.
    MarkRevision {
        para: NodeId,
        start: usize,
        end: usize,
        revision: Option<RunRevision>,
    },
    /// Used by Undo: where links, bookmarks and comments were before text moved.
    RestoreAnchors {
        bookmarks: Vec<BookmarkSpan>,
        drop_bookmarks: Vec<u32>,
        comments: Vec<Comment>,
        drop_comments: Vec<u32>,
        hyperlinks: Vec<(NodeId, Vec<HyperlinkSpan>)>,
        #[serde(default)]
        revisions: Vec<(NodeId, ParagraphRevision)>,
        /// Paragraphs that were merged into another one, as they were.
        merged: Vec<Paragraph>,
    },
    /// Sets the tracked changes of a paragraph as a whole.
    MarkParagraph {
        para: NodeId,
        revision: ParagraphRevision,
    },
    /// Sets the tracked change of a table row.
    MarkRow {
        table_id: NodeId,
        row: usize,
        revision: Option<RunRevision>,
    },
    InsertInline {
        para: NodeId,
        offset: usize,
        item: InlineKind,
        props: RunProps,
    },
    FormatRange {
        para: NodeId,
        start: usize,
        end: usize,
        delta: RunProps,
    },
    ClearDirectRunFormat {
        para: NodeId,
        start: usize,
        end: usize,
    },
    SplitParagraph {
        para: NodeId,
        offset: usize,
        new_id: NodeId,
        /// When `true` and `offset == para.logical_len()`, applies Word's `w:next` style rule.
        apply_next_style: bool,
    },
    MergeParagraphWithNext {
        para: NodeId,
    },
    InsertParagraph {
        section_idx: usize,
        block_idx: usize,
        paragraph: Paragraph,
    },
    DeleteParagraph {
        section_idx: usize,
        block_idx: usize,
    },
    /// Moves blocks within a section; the first of them is at `to` afterwards.
    MoveBlocks {
        section_idx: usize,
        from: usize,
        len: usize,
        to: usize,
    },
    SetParagraphProps {
        para: NodeId,
        props: ParagraphProps,
    },
    ClearDirectParagraphFormat {
        para: NodeId,
    },
    SetSectionProps {
        section_idx: usize,
        props: SectionProps,
    },
    InsertSectionBreak {
        section_idx: usize,
        block_idx: usize,
        new_section_props: SectionProps,
        fallback_para_id: NodeId,
    },
    MergeSectionWithNext {
        section_idx: usize,
    },
    UpsertStyle {
        style: Box<StyleDef>,
    },
    RemoveStyle {
        style_id: String,
    },
    SetTheme {
        theme: Theme,
    },
    SetPageColor {
        color: Option<Color>,
    },
    SetSettings {
        settings: Box<DocumentSettings>,
    },
    UpsertBookmark {
        bookmark: BookmarkSpan,
    },
    RemoveBookmark {
        id: u32,
    },
    SetHyperlink {
        para: NodeId,
        id: u32,
        start: usize,
        end: usize,
        target: String,
        tooltip: Option<String>,
    },
    RemoveHyperlink {
        para: NodeId,
        id: u32,
    },
    /// Inserts a complete table (and its owned child paragraphs & nested tables) into a section.
    InsertTable {
        section_idx: usize,
        block_idx: usize,
        table: Table,
        owned_paragraphs: Vec<Paragraph>,
        owned_nested_tables: Vec<Table>,
    },
    DeleteTable {
        section_idx: usize,
        block_idx: usize,
    },
    /// Replaces a table in-place along with any newly created/removed child paragraphs (used for
    /// invertible row/col insert/delete & cell merge/split).
    ReplaceTable {
        table_id: NodeId,
        table: Table,
        upsert_paragraphs: Vec<Paragraph>,
        remove_paragraphs: Vec<NodeId>,
    },
    /// Puts tables into the document that lie in cells of others, or takes them out, with their
    /// text. The table around them changes in the same step.
    StoreTables {
        tables: Vec<Table>,
        paragraphs: Vec<Paragraph>,
        remove_tables: Vec<NodeId>,
        remove_paragraphs: Vec<NodeId>,
    },
    UpsertFloat {
        float: FloatingObject,
        owned_paragraphs: Vec<Paragraph>,
        #[serde(default)]
        owned_tables: Vec<Table>,
    },
    RemoveFloat {
        id: u32,
    },
    /// Stores picture bytes. Part of the transaction so redo and crash recovery can restore them.
    AddMedia {
        media_id: String,
        #[serde(with = "base64_bytes")]
        bytes: Vec<u8>,
    },
    RemoveMedia {
        media_id: String,
    },
    UpsertHeader {
        story: HeaderFooterStory,
        owned_paragraphs: Vec<Paragraph>,
    },
    UpsertFooter {
        story: HeaderFooterStory,
        owned_paragraphs: Vec<Paragraph>,
    },
    UpsertFootnote {
        note: NoteStory,
        owned_paragraphs: Vec<Paragraph>,
    },
    RemoveFootnote {
        id: u32,
    },
    RemoveEndnote {
        id: u32,
    },
    RemoveHeader {
        id: u32,
    },
    RemoveFooter {
        id: u32,
    },
    UpsertEndnote {
        note: NoteStory,
        owned_paragraphs: Vec<Paragraph>,
    },
    UpsertComment {
        comment: Comment,
    },
    RemoveComment {
        id: u32,
    },
    SetCommentResolved {
        id: u32,
        resolved: bool,
    },
    SetNumberingRegistry {
        numbering: NumberingRegistry,
    },
    RemoveTableStyle {
        style_id: String,
    },
    UpsertTableStyle {
        style: TableStyleDef,
    },
    SetTrackChanges {
        enabled: bool,
        author: String,
    },
    SetMarkupMode {
        mode: MarkupDisplayMode,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transaction {
    pub label: String,
    pub ops: Vec<DocOp>,
    pub selection_before: Option<Selection>,
    pub selection_after: Option<Selection>,
    pub coalesce_key: Option<CoalesceKey>,
    pub timestamp_ms: u64,
    /// Whether Track Changes records it.
    pub tracked: bool,
    /// Whether it is something that a content control puts into itself.
    #[serde(default)]
    pub filling: bool,
    /// Whether text goes beside a content control that starts or ends at its place.
    #[serde(default)]
    pub beside: bool,
    /// The control that text at an edge goes into, when several of them meet there.
    #[serde(default)]
    pub within: Option<u32>,
    /// When it happened, for Track Changes.
    pub date: String,
}

impl Transaction {
    pub fn new(label: impl Into<String>, ops: Vec<DocOp>) -> Self {
        Self {
            label: label.into(),
            ops,
            selection_before: None,
            selection_after: None,
            coalesce_key: None,
            timestamp_ms: 0,
            tracked: true,
            filling: false,
            beside: false,
            within: None,
            date: String::new(),
        }
    }

    /// For steps that are not an edit of the text by its author.
    pub fn untracked(mut self) -> Self {
        self.tracked = false;
        self
    }

    pub fn with_selections(mut self, before: Selection, after: Selection) -> Self {
        self.selection_before = Some(before);
        self.selection_after = Some(after);
        self
    }

    pub fn with_coalesce(mut self, key: CoalesceKey, timestamp_ms: u64) -> Self {
        self.coalesce_key = Some(key);
        self.timestamp_ms = timestamp_ms;
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedTransaction {
    pub label: String,
    pub forward: Vec<DocOp>,
    pub inverse: Vec<DocOp>,
    pub selection_before: Selection,
    pub selection_after: Selection,
    pub coalesce_key: Option<CoalesceKey>,
    pub timestamp_ms: u64,
}

/// Every change made to a document since the last [`EditJournal::drain`], including undo and redo,
/// in a form that can be replayed on an older copy. Off until the first drain.
#[derive(Debug, Default)]
pub struct EditJournal {
    on: bool,
    entries: Vec<(Vec<DocOp>, Selection)>,
}

impl EditJournal {
    pub fn record(&mut self, ops: &[DocOp], selection_after: Selection) {
        if self.on {
            self.entries.push((ops.to_vec(), selection_after));
        }
    }

    pub fn drain(&mut self) -> Vec<(Vec<DocOp>, Selection)> {
        self.on = true;
        std::mem::take(&mut self.entries)
    }
}

/// A copy of a document starts a history of its own.
impl Clone for EditJournal {
    fn clone(&self) -> Self {
        Self::default()
    }
}

/// The journal is bookkeeping and not part of a document's value.
impl PartialEq for EditJournal {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for EditJournal {}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoStack {
    pub undo: Vec<AppliedTransaction>,
    pub redo: Vec<AppliedTransaction>,
}

impl UndoStack {
    pub const COALESCE_WINDOW_MS: u64 = 500;

    pub fn push(&mut self, tx: AppliedTransaction) {
        self.redo.clear();
        if let (Some(key), Some(last)) = (tx.coalesce_key, self.undo.last_mut())
            && last.coalesce_key == Some(key)
            && tx.timestamp_ms.saturating_sub(last.timestamp_ms) <= Self::COALESCE_WINDOW_MS
        {
            last.forward.extend(tx.forward);
            // Prepend new inverse ops so undo reverses in LIFO order
            let mut combined_inv = tx.inverse;
            combined_inv.append(&mut last.inverse);
            last.inverse = combined_inv;
            last.selection_after = tx.selection_after;
            last.timestamp_ms = tx.timestamp_ms;
            return;
        }
        self.undo.push(tx);
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}
