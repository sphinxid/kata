//! Comments, tracked changes, comparing and spelling.

use kata_model::{
    Change, ChangePart, ChangeView, Comment, DocOp, DocPos, Paragraph, Selection, Transaction,
};
use kata_primitives::NodeId;

use crate::controller::AppController;
use crate::object_geometry::ObjectRef;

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

    /// Where text from one place to another is on the pages.
    pub(crate) fn span_rects(
        &self,
        from: (NodeId, usize),
        to: (NodeId, usize),
    ) -> Vec<(usize, kata_primitives::RectTwip)> {
        if from.0 == to.0 {
            return self.layout.range_rects(from.0, from.1, to.1);
        }
        let sel = Selection {
            anchor: DocPos::body(from.0, from.1),
            head: DocPos::body(to.0, to.1),
        };
        self.layout.selection_rects(&self.doc, sel)
    }

    // --- Changes ---

    /// Selects a change, so that one sees what it is about.
    pub(crate) fn go_to_change(&mut self, change: &Change, back: bool) {
        let mut ends = change.parts.iter().filter_map(|part| match *part {
            ChangePart::Text { para, start, end } => Some((para, start, end)),
            ChangePart::Mark(para) => {
                let len = self.doc.paragraph(para)?.logical_len();
                Some((para, len, len))
            }
            ChangePart::Format(para) => Some((para, 0, self.doc.paragraph(para)?.logical_len())),
            ChangePart::Row { .. } | ChangePart::Object(_) => None,
        });
        let Some(first) = ends.next() else {
            if let Some((para, at)) = change.place(&self.doc) {
                self.go_to(DocPos::body(para, at));
            }
            if let Some(ChangePart::Object(id)) = change.parts.first() {
                self.select_object(ObjectRef::Float(*id));
            }
            return;
        };
        let last = ends.next_back().unwrap_or(first);
        let from = DocPos::body(first.0, first.1);
        let to = DocPos::body(last.0, last.2);
        self.go_to(if back { from } else { to });
        // The end that is compared with other changes has to be the cursor.
        let (anchor, head) = if back { (to, from) } else { (from, to) };
        self.doc.selection = Selection { anchor, head };
    }

    pub(super) fn go_to_next_change(&mut self, back: bool) {
        let changes = self.doc.changes();
        let places: Vec<DocPos> = changes
            .iter()
            .filter_map(|c| {
                let place = c.place(&self.doc)?;
                let end = match c.parts.last()? {
                    ChangePart::Text { para, end, .. } => (*para, *end),
                    ChangePart::Mark(para) | ChangePart::Format(para) => {
                        (*para, self.doc.paragraph(*para)?.logical_len())
                    }
                    _ => place,
                };
                let (para, at) = if back { place } else { end };
                Some(DocPos::body(para, at))
            })
            .collect();
        if let Some(i) = self.go_to_next(&places, back, "There are no tracked changes") {
            self.go_to_change(&changes[i], back);
        }
    }

    /// The changes in the selection, or the one at the cursor.
    fn changes_here(&self) -> Vec<Change> {
        let sel = self.doc.selection;
        let paras = self.selected_paragraphs();
        let one = sel.anchor.paragraph == sel.head.paragraph;
        let (a, b) = (sel.anchor.byte_offset, sel.head.byte_offset);
        let (lo, hi) = (a.min(b), a.max(b));
        let touches = |para: NodeId, start: usize, end: usize| {
            paras.contains(&para)
                && (!one
                    || if lo == hi {
                        (start..=end).contains(&lo)
                    } else {
                        start < hi && end > lo || start == end && (lo..=hi).contains(&start)
                    })
        };
        let place = self.doc.cell_place(sel.head.paragraph);
        let is_here = |part: &ChangePart| match *part {
            ChangePart::Text { para, start, end } => touches(para, start, end),
            ChangePart::Mark(para) => {
                let len = self.doc.paragraph(para).map_or(0, Paragraph::logical_len);
                touches(para, len, len)
            }
            ChangePart::Format(para) => paras.contains(&para),
            ChangePart::Row { table, row } => {
                place.is_some_and(|(t, r, _)| (t, r) == (table, row))
                    || paras.iter().any(|p| {
                        let place = self.doc.cell_place(*p);
                        !one && place.is_some_and(|(t, r, _)| (t, r) == (table, row))
                    })
            }
            ChangePart::Object(id) => self.selected_float == Some(id),
        };
        let mut found = self.doc.changes();
        found.retain(|c| c.parts.iter().any(is_here));
        // A cursor between two changes means the more exact one.
        if one && lo == hi && found.len() > 1 {
            let exact = |c: &Change| !matches!(c.parts[..], [ChangePart::Format(_)]);
            if found.iter().any(exact) {
                found.retain(exact);
            }
        }
        found
    }

    /// Accepts or rejects some changes.
    pub(crate) fn settle_changes(
        &mut self,
        changes: &[Change],
        accept: bool,
        through: bool,
    ) -> bool {
        let parts: Vec<ChangePart> = changes.iter().flat_map(|c| c.parts.clone()).collect();
        match self.doc.settle(accept, &parts, through) {
            Ok(true) => {
                self.edited();
                true
            }
            Ok(false) => false,
            Err(why) => {
                self.say(format!("This change is not possible here ({why})"));
                false
            }
        }
    }

    /// Accepts or rejects the changes in the selection, or the one at the cursor, and goes on.
    pub(super) fn resolve_change_here(&mut self, accept: bool, go_on: bool) {
        let picked = self.changes_here();
        let Some(place) = picked.first().and_then(|c| c.place(&self.doc)) else {
            self.go_to_next_change(false);
            return;
        };
        if !self.settle_changes(&picked, accept, false) {
            return;
        }
        if self.doc.paragraph(place.0).is_some() {
            self.go_to(DocPos::body(place.0, place.1));
        }
        if self.doc.changes().is_empty() {
            self.say("That was the last change");
        } else if go_on {
            self.go_to_next_change(false);
        }
    }

    /// Looks of tracked changes. They belong to the program and not to the document.
    pub(crate) fn show_changes_as(&mut self, view: ChangeView) {
        if view != self.doc.change_view {
            self.doc.change_view = view;
            self.doc.mark_all_dirty();
            self.relayout();
        }
    }

    /// Gives an opened document the user's name and looks of changes.
    pub(crate) fn use_change_view(&mut self) {
        self.doc.change_view = self.settings.change_view.clone();
        self.doc.numerals = self.settings.numerals;
        if !self.settings.user_name.is_empty() {
            self.doc.track_author.clone_from(&self.settings.user_name);
        }
        self.doc.list_people();
    }

    /// Accepts or rejects all changes that are shown, or all there are.
    pub(crate) fn settle_all_changes(&mut self, accept: bool, only_shown: bool) {
        let mut changes = self.doc.changes();
        if only_shown {
            changes.retain(|c| crate::review_panes::is_marked(self, c));
        }
        if changes.is_empty() {
            self.say("There are no tracked changes");
        } else if self.settle_changes(&changes, accept, !only_shown) {
            let word = if accept { "Accepted" } else { "Rejected" };
            self.say(format!("{word} {} change(s)", changes.len()));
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
