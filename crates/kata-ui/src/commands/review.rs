//! Comments, tracked changes, comparing and spelling.

use kata_model::{Comment, DocOp, DocPos, RevisionKind, Selection, Transaction};
use kata_primitives::NodeId;

use crate::controller::AppController;

/// Neighbouring text that was changed in the same way by the same person.
struct Change {
    para: NodeId,
    start: usize,
    end: usize,
}

pub(crate) fn now() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

impl AppController {
    // --- Comments ---

    fn comment_threads(&self) -> Vec<(DocPos, u32)> {
        let ids = self.doc.all_editable_paragraph_ids();
        let mut out: Vec<_> = self
            .doc
            .comments
            .values()
            .filter(|c| c.parent_id.is_none())
            .map(|c| (DocPos::body(c.start_para, c.start_offset), c.id))
            .collect();
        out.sort_by_key(|(pos, id)| {
            let place = ids.iter().position(|p| *p == pos.paragraph);
            (place, pos.byte_offset, *id)
        });
        out
    }

    /// The comment on the text at the cursor.
    pub(crate) fn comment_here(&self) -> Option<u32> {
        let ids = self.doc.all_editable_paragraph_ids();
        let key = |para: NodeId, at: usize| (ids.iter().position(|id| *id == para), at);
        let sel = self.doc.selection;
        let ends = [sel.anchor, sel.head].map(|p| key(p.paragraph, p.byte_offset));
        let (lo, hi) = (ends[0].min(ends[1]), ends[0].max(ends[1]));
        self.comment_threads()
            .into_iter()
            .map(|(_, id)| id)
            .find(|id| {
                let c = &self.doc.comments[id];
                key(c.start_para, c.start_offset) <= hi && key(c.end_para, c.end_offset) >= lo
            })
    }

    pub(super) fn go_to_next_comment(&mut self, back: bool) {
        let threads = self.comment_threads();
        let places: Vec<DocPos> = threads.iter().map(|(pos, _)| *pos).collect();
        let found = self.go_to_next(&places, back, "The document has no comments");
        if let Some(comment) = found.and_then(|i| self.doc.comments.get(&threads[i].1)) {
            self.say(format!("{}: {}", comment.author, comment.text));
            self.show_comments_pane = true;
        }
    }

    pub(super) fn reply_to_comment(&mut self, text: &str) {
        let Some(parent) = self
            .comment_here()
            .and_then(|id| self.doc.comments.get(&id))
        else {
            return;
        };
        let next = self
            .doc
            .comments
            .keys()
            .next_back()
            .map_or(1, |last| last + 1);
        let comment = Comment {
            id: next,
            parent_id: Some(parent.id),
            author: self.doc.track_author.clone(),
            timestamp: now(),
            text: text.to_string(),
            resolved: false,
            ..parent.clone()
        };
        let op = DocOp::UpsertComment { comment };
        self.commit_tx(Transaction::new("Reply to Comment", vec![op]));
        self.show_comments_pane = true;
    }

    pub(super) fn resolve_comment_here(&mut self) {
        let Some(id) = self.comment_here() else {
            self.say("There is no comment at the cursor");
            return;
        };
        let resolved = !self.doc.comments[&id].resolved;
        let op = DocOp::SetCommentResolved { id, resolved };
        self.commit_tx(Transaction::new("Resolve Comment", vec![op]));
    }

    /// Removes comments together with the answers to them.
    pub(crate) fn remove_comments(&mut self, roots: &[u32]) {
        let mut ids = roots.to_vec();
        let mut i = 0;
        while let Some(&id) = ids.get(i) {
            let answers = self
                .doc
                .comments
                .values()
                .filter(|c| c.parent_id == Some(id));
            let new: Vec<u32> = answers.map(|c| c.id).filter(|a| !ids.contains(a)).collect();
            ids.extend(new);
            i += 1;
        }
        let ops = ids
            .into_iter()
            .map(|id| DocOp::RemoveComment { id })
            .collect();
        self.commit_tx(Transaction::new("Delete Comment", ops));
    }

    pub(super) fn delete_comment_here(&mut self) {
        match self.comment_here() {
            Some(id) => self.remove_comments(&[id]),
            None => self.say("There is no comment at the cursor"),
        }
    }

    pub(super) fn delete_comments(&mut self, only_resolved: bool) {
        let ids: Vec<u32> = self
            .doc
            .comments
            .values()
            .filter(|c| c.parent_id.is_none() && (c.resolved || !only_resolved))
            .map(|c| c.id)
            .collect();
        if ids.is_empty() {
            self.say("There are no such comments");
        } else {
            self.remove_comments(&ids);
        }
    }

    // --- Changes ---

    fn changes(&self) -> Vec<Change> {
        let mut out: Vec<Change> = Vec::new();
        for p in self.doc.all_editable_paragraph_ids() {
            let Some(p) = self.doc.paragraph(p) else {
                continue;
            };
            let mut at = 0;
            let mut before: Option<(RevisionKind, &str)> = None;
            for run in &p.runs {
                let end = at + run.logical_len();
                let kind = run
                    .revision
                    .as_ref()
                    .map(|r| (r.kind, r.meta.author.as_str()));
                match out.last_mut() {
                    Some(last) if kind.is_some() && kind == before => last.end = end,
                    _ if kind.is_some() => out.push(Change {
                        para: p.id,
                        start: at,
                        end,
                    }),
                    _ => {}
                }
                before = kind;
                at = end;
            }
        }
        out
    }

    pub(super) fn go_to_next_change(&mut self, back: bool) {
        let changes = self.changes();
        let places: Vec<DocPos> = changes
            .iter()
            .map(|c| DocPos::body(c.para, if back { c.start } else { c.end }))
            .collect();
        if let Some(i) = self.go_to_next(&places, back, "There are no tracked changes") {
            let change = &changes[i];
            // The end that `go_to_next` compares with has to be the cursor.
            let (from, to) = if back {
                (change.end, change.start)
            } else {
                (change.start, change.end)
            };
            self.doc.selection = Selection {
                anchor: DocPos::body(change.para, from),
                head: DocPos::body(change.para, to),
            };
        }
    }

    /// Accepts or rejects the changes in the selection, or the one at the cursor, and goes on.
    pub(super) fn resolve_change_here(&mut self, accept: bool) {
        let sel = self.doc.selection;
        let paras = self.selected_paragraphs();
        let one = sel.anchor.paragraph == sel.head.paragraph;
        let (a, b) = (sel.anchor.byte_offset, sel.head.byte_offset);
        let (lo, hi) = (a.min(b), a.max(b));
        let picked: Vec<Change> = self
            .changes()
            .into_iter()
            .filter(|c| paras.contains(&c.para))
            .filter(|c| {
                !one || if lo == hi {
                    (c.start..=c.end).contains(&lo)
                } else {
                    c.start < hi && c.end > lo
                }
            })
            .collect();
        if picked.is_empty() {
            self.go_to_next_change(false);
            return;
        }
        let inside = |para: NodeId, start: usize, end: usize| {
            let holds = |c: &Change| c.para == para && start >= c.start && end <= c.end;
            picked.iter().any(holds)
        };
        let settled = self
            .doc
            .settle_revisions(accept, |para, start, end, _| inside(para, start, end));
        if settled.is_ok_and(|any| any) {
            self.edited();
        }
        self.go_to(DocPos::body(picked[0].para, picked[0].start));
        if self.changes().is_empty() {
            self.say("That was the last change");
        } else {
            self.go_to_next_change(false);
        }
    }

    // --- Spelling ---

    pub(super) fn go_to_next_spelling_error(&mut self) {
        self.spellcheck_enabled = true;
        self.refresh_spellcheck();
        let issues = self.spell_issues.clone();
        let places: Vec<DocPos> = issues
            .iter()
            .map(|i| DocPos::body(i.paragraph, i.end))
            .collect();
        if let Some(i) = self.go_to_next(&places, false, "No spelling errors found") {
            let issue = &issues[i];
            self.doc.selection.anchor = DocPos::body(issue.paragraph, issue.start);
            let better = self.spell_checker.suggest(&issue.word, &issue.lang, 3);
            self.say(if better.is_empty() {
                format!("\"{}\" is not in the dictionary", issue.word)
            } else {
                format!("\"{}\": did you mean {}?", issue.word, better.join(", "))
            });
        }
    }
}
