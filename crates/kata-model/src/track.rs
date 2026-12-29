//! Tracked changes: what an edit becomes while they are recorded, and settling them.

use kata_primitives::NodeId;

use crate::document::{Document, ModelError};
use crate::node::{Paragraph, Run};
use crate::ops::{DocOp, Transaction};
use crate::review::{RevisionKind, RevisionMeta, RunRevision};
use crate::style::RunProps;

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

impl Document {
    fn next_revision_id(&self) -> u32 {
        let runs = self.paragraphs.values().flat_map(|p| &p.runs);
        let used = runs.filter_map(|r| r.revision.as_ref()).map(|r| r.meta.id);
        used.max().map_or(1, |last| last + 1)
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
                            _ => Some(mark(para, start, end, revision.clone())),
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
                        run.revision.is_none() && new != run.props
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
                        };
                        mark(*para, start, end, revision)
                    })
                    .collect();
                ops.push(op.clone());
                Some(ops)
            }
            _ => None,
        }
    }

    /// Accepts or rejects the changes that `pick` chooses by paragraph, start, end and change.
    /// Returns whether there were any.
    pub fn settle_revisions(
        &mut self,
        accept: bool,
        pick: impl Fn(NodeId, usize, usize, &RunRevision) -> bool,
    ) -> Result<bool, ModelError> {
        let mut ops = Vec::new();
        for (&para, p) in &self.paragraphs {
            let mut runs = p.runs.clone();
            let mut gone = Vec::new();
            let mut at = 0;
            for run in &mut runs {
                let start = at;
                at += run.logical_len();
                let Some(revision) = run.revision.take_if(|r| pick(para, start, at, r)) else {
                    continue;
                };
                match (revision.kind, accept) {
                    (RevisionKind::Insert, false) | (RevisionKind::Delete, true) => {
                        gone.push((start, at));
                    }
                    (RevisionKind::FormatChange, false) => {
                        if let Some(before) = revision.prev_props {
                            run.props = *before;
                        }
                    }
                    _ => {}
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
            ops.push(DocOp::ReplaceRuns {
                para,
                runs: settled.runs,
            });
            let ranges = gone.into_iter().rev();
            ops.extend(ranges.map(|(start, end)| DocOp::DeleteRange { para, start, end }));
        }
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

    /// Accepts a single revision, or all with `None`, as one step (`TC-REV-003`).
    pub fn accept_revisions(&mut self, target: Option<u32>) -> Result<(), ModelError> {
        self.settle_revisions(true, |_, _, _, r| target.is_none_or(|id| id == r.meta.id))
            .map(|_| ())
    }

    /// Rejects a single revision, or all with `None`, as one step (`TC-REV-003`).
    pub fn reject_revisions(&mut self, target: Option<u32>) -> Result<(), ModelError> {
        self.settle_revisions(false, |_, _, _, r| target.is_none_or(|id| id == r.meta.id))
            .map(|_| ())
    }

    /// Puts links, bookmarks and comments back to where they are in `before`, if they moved.
    pub(crate) fn anchor_restoration(&self, before: &Self) -> Option<DocOp> {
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
        let (bookmarks, drop_bookmarks) = changed(&before.bookmarks, &self.bookmarks);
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
            && merged.is_empty();
        (!nothing).then_some(DocOp::RestoreAnchors {
            bookmarks,
            drop_bookmarks,
            comments,
            drop_comments,
            hyperlinks,
            merged,
        })
    }
}
