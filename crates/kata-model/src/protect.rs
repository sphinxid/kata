//! What may be changed in a protected document.

use kata_primitives::NodeId;
use serde::{Deserialize, Serialize};

use crate::{
    Block, BookmarkSpan, DocOp, Document, DocumentSettings, ModelError, ParagraphProps, RunProps,
    UndoStack,
};

/// Changes that a protected document still allows.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Editing {
    #[default]
    Anything,
    Nothing,
    Comments,
    /// Everything, and all of it is recorded.
    TrackedChanges,
    /// Only what is filled in.
    Forms,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Protection {
    pub editing: Editing,
    /// Text only gets formats by styles that are not locked.
    pub styles_only: bool,
    /// Without this the rest is only prepared.
    pub enforced: bool,
    pub password: Option<PasswordHash>,
}

/// A password that cannot be read back.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PasswordHash {
    /// `SHA-512` and the like
    pub algorithm: String,
    /// Both in base 64
    pub hash: String,
    pub salt: String,
    pub spins: u32,
}

/// The name for all people in [`BookmarkSpan::editors`].
pub const EVERYONE: &str = "everyone";

impl Document {
    /// The protection, while it is on.
    pub fn protection(&self) -> Option<&Protection> {
        self.settings.protection.as_ref().filter(|p| p.enforced)
    }

    /// What may be changed outside of the parts that anybody may change.
    pub fn editing(&self) -> Editing {
        if self.settings.is_final || !self.signatures().is_empty() {
            Editing::Nothing
        } else {
            self.protection().map_or(Editing::Anything, |p| p.editing)
        }
    }

    /// Changes the protection and nothing else. What came before cannot be undone, as that would
    /// change a protected document.
    pub fn protect(&mut self, protection: Option<Protection>) {
        let settings = DocumentSettings {
            protection,
            ..self.settings.clone()
        };
        self.lock_settings(settings);
    }

    pub fn mark_final(&mut self, is_final: bool) {
        let settings = DocumentSettings {
            is_final,
            ..self.settings.clone()
        };
        self.lock_settings(settings);
    }

    fn lock_settings(&mut self, settings: DocumentSettings) {
        self.settings = settings;
        self.undo_stack = UndoStack::default();
        if self.editing() == Editing::TrackedChanges {
            self.track_changes = true;
        }
        self.revision = self.revision.next();
        let ops = [DocOp::SetSettings {
            settings: Box::new(self.settings.clone()),
        }];
        self.journal.record(&ops, self.selection);
    }

    /// Bookmarks, without the marks of parts that may be changed.
    pub fn named_bookmarks(&self) -> impl DoubleEndedIterator<Item = &BookmarkSpan> {
        self.bookmarks
            .values()
            .filter(|b| b.editors.is_none() && b.control.is_none())
    }

    /// Parts that everybody may change in a protected document, in the order of the text.
    pub fn open_parts(&self) -> Vec<&BookmarkSpan> {
        let mut parts: Vec<&BookmarkSpan> = self
            .bookmarks
            .values()
            .filter(|b| b.editors.as_deref() == Some(EVERYONE))
            .collect();
        if parts.len() > 1 {
            let order = self.all_editable_paragraph_ids();
            let place = |id| order.iter().position(|p| *p == id);
            parts.sort_by_key(|b| (place(b.start_para), b.start_offset));
        }
        parts
    }

    /// Whether everybody may change all of a range. The end of a paragraph belongs to it if
    /// `with_end` is set.
    pub fn is_open(&self, para: NodeId, start: usize, end: usize, with_end: bool) -> bool {
        let mut order = None;
        self.bookmarks.values().any(|b| {
            if b.editors.as_deref() != Some(EVERYONE) {
                return false;
            }
            let after_start = b.start_para != para || start >= b.start_offset;
            let before_end = b.end_para != para || (end <= b.end_offset && !with_end);
            if !after_start || !before_end {
                return false;
            }
            if b.start_para == b.end_para {
                return b.start_para == para;
            }
            let order = order.get_or_insert_with(|| self.all_editable_paragraph_ids());
            let place = |id| order.iter().position(|p| *p == id);
            match (place(b.start_para), place(para), place(b.end_para)) {
                (Some(first), Some(here), Some(last)) => (first..=last).contains(&here),
                _ => false,
            }
        })
    }

    fn block_is_open(&self, section: usize, block: usize) -> bool {
        let blocks = self.sections.get(section).map(|s| &s.blocks);
        match blocks.and_then(|b| b.get(block)) {
            Some(Block::Paragraph(id)) => self.paragraph_is_open(*id),
            Some(Block::Table(id)) => self.table_is_open(*id),
            None => false,
        }
    }

    fn paragraph_is_open(&self, id: NodeId) -> bool {
        let len = self.paragraph(id).map_or(0, crate::Paragraph::logical_len);
        self.is_open(id, 0, len, true)
    }

    fn table_is_open(&self, id: NodeId) -> bool {
        let cells = self.tables.get(&id).into_iter().flat_map(|t| &t.rows);
        let mut blocks = cells.flat_map(|r| &r.cells).flat_map(|c| &c.blocks);
        blocks.all(|b| match b {
            Block::Paragraph(id) => self.paragraph_is_open(*id),
            Block::Table(id) => self.table_is_open(*id),
        })
    }

    /// Whether a change happens in a part that everybody may change.
    pub(crate) fn in_open_part(&self, op: &DocOp) -> bool {
        let anchor = |id: u32| self.floats.get(&id).map(|f| f.anchor_para);
        let whole = |id: NodeId| {
            let len = self.paragraph(id).map_or(0, crate::Paragraph::logical_len);
            self.is_open(id, 0, len, false)
        };
        match op {
            DocOp::InsertText { para, offset, .. }
            | DocOp::InsertInline { para, offset, .. }
            | DocOp::SplitParagraph { para, offset, .. } => {
                self.is_open(*para, *offset, *offset, false)
            }
            DocOp::DeleteRange { para, start, end }
            | DocOp::FormatRange {
                para, start, end, ..
            }
            | DocOp::ClearDirectRunFormat { para, start, end }
            | DocOp::MarkRevision {
                para, start, end, ..
            }
            | DocOp::SetHyperlink {
                para, start, end, ..
            } => self.is_open(*para, *start, *end, false),
            DocOp::RemoveHyperlink { para, id } => {
                let link = self.paragraph(*para);
                let link = link.and_then(|p| p.hyperlinks.iter().find(|h| h.id == *id));
                link.is_some_and(|h| self.is_open(*para, h.start_offset, h.end_offset, false))
            }
            DocOp::MergeParagraphWithNext { para } => {
                let len = self
                    .paragraph(*para)
                    .map_or(0, crate::Paragraph::logical_len);
                self.is_open(*para, len, len, true)
            }
            DocOp::ReplaceRuns { para, .. }
            | DocOp::SetParagraphProps { para, .. }
            | DocOp::ClearDirectParagraphFormat { para }
            | DocOp::MarkParagraph { para, .. } => whole(*para),
            DocOp::InsertParagraph {
                section_idx,
                block_idx,
                ..
            }
            | DocOp::InsertTable {
                section_idx,
                block_idx,
                ..
            } => block_idx
                .checked_sub(1)
                .is_some_and(|before| self.block_is_open(*section_idx, before)),
            DocOp::DeleteParagraph {
                section_idx,
                block_idx,
            }
            | DocOp::DeleteTable {
                section_idx,
                block_idx,
            } => self.block_is_open(*section_idx, *block_idx),
            DocOp::ReplaceTable { table_id, .. } | DocOp::MarkRow { table_id, .. } => {
                self.table_is_open(*table_id)
            }
            DocOp::UpsertFloat { float, .. } => {
                let now = anchor(float.id).is_none_or(whole);
                now && whole(float.anchor_para)
            }
            DocOp::RemoveFloat { id } => anchor(*id).is_some_and(whole),
            // Pictures do not show by themselves.
            DocOp::AddMedia { .. } => true,
            _ => false,
        }
    }

    /// Whether a change formats text by hand, or changes a style.
    fn formats_by_hand(&self, op: &DocOp) -> bool {
        let locked = |id: &Option<String>| {
            let style = id.as_ref().and_then(|id| self.styles.styles.get(id));
            // The style for characters goes with the one for paragraphs.
            let linked = style.and_then(|s| s.linked_style.as_ref());
            let linked = linked.and_then(|id| self.styles.styles.get(id));
            style.into_iter().chain(linked).any(|s| s.locked)
        };
        match op {
            DocOp::FormatRange { delta, .. } => {
                let by_style = RunProps {
                    char_style: delta.char_style.clone(),
                    ..RunProps::default()
                };
                *delta != by_style || locked(&delta.char_style)
            }
            DocOp::SetParagraphProps { para, props } => {
                let Some(now) = self.paragraph(*para).map(|p| &p.props) else {
                    return false;
                };
                let by_style = |from: &ParagraphProps| ParagraphProps {
                    style_id: props.style_id.clone(),
                    ..from.clone()
                };
                let kept =
                    *props == by_style(now) || *props == by_style(&ParagraphProps::default());
                !kept || (props.style_id != now.style_id && locked(&props.style_id))
            }
            DocOp::UpsertStyle { .. }
            | DocOp::RemoveStyle { .. }
            | DocOp::UpsertTableStyle { .. }
            | DocOp::RemoveTableStyle { .. }
            | DocOp::SetTheme { .. } => true,
            _ => false,
        }
    }

    /// Refuses changes that the protection does not allow.
    pub(crate) fn check_protection(&self, op: &DocOp, filling: bool) -> Result<(), ModelError> {
        let refuse = |why: &str| Err(ModelError::Protected(why.into()));
        if let DocOp::SetSettings { settings } = op {
            let same = settings.protection == self.settings.protection
                && settings.is_final == self.settings.is_final;
            if !same && (self.protection().is_some() || self.settings.is_final) {
                return refuse("the document is protected");
            }
        }
        // What is shown is not part of the document.
        if matches!(op, DocOp::SetMarkupMode { .. }) {
            return Ok(());
        }
        if !self.signatures().is_empty() {
            return refuse("the document is signed");
        }
        let editing = self.editing();
        if self.protection().is_some_and(|p| p.styles_only) && self.formats_by_hand(op) {
            return refuse("only styles may be used in this document");
        }
        let allowed = match editing {
            Editing::Anything => true,
            Editing::TrackedChanges => !matches!(
                op,
                DocOp::SetTrackChanges { enabled: false, .. }
                    | DocOp::MarkRevision { .. }
                    | DocOp::MarkParagraph { .. }
                    | DocOp::MarkRow { .. }
            ),
            Editing::Comments => {
                matches!(
                    op,
                    DocOp::UpsertComment { .. }
                        | DocOp::RemoveComment { .. }
                        | DocOp::SetCommentResolved { .. }
                ) || self.in_open_part(op)
            }
            Editing::Forms => filling || self.in_open_part(op) || self.fills_form(op),
            Editing::Nothing => !self.settings.is_final && self.in_open_part(op),
        };
        if allowed {
            return Ok(());
        }
        refuse(match editing {
            _ if self.settings.is_final => "the document is marked as final",
            Editing::TrackedChanges => "changes can only be made, not accepted or rejected",
            Editing::Comments => "only comments may be added to this document",
            Editing::Forms => "only forms may be filled in in this document",
            _ => "the document is protected against changes",
        })
    }
}

/// A signature of the file that a document was read from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocSignature {
    /// Whom the certificate belongs to, and who vouches for that
    pub signer: String,
    pub issuer: String,
    pub self_made: bool,
    /// Whether the certificate was meant for the time of the signature
    pub in_time: bool,
    /// The line that was signed on, and what was typed there
    pub line: Option<String>,
    pub text: String,
    pub comments: String,
    /// As `2026-12-31T10:00:00Z`
    pub time: String,
    pub state: SignatureState,
    /// Something in the file is not signed.
    pub is_partial: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignatureState {
    Valid,
    /// The document was changed afterwards.
    Changed,
    Broken(String),
}
