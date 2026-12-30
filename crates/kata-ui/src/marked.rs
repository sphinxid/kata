//! Several pieces of text selected at once: blocks with Alt+drag, more pieces with Ctrl+drag,
//! and everything that a search found.

use std::borrow::Cow;

use kata_model::{DocOp, DocPos, Selection, Transaction};
use kata_primitives::{NodeId, PointTwip, Twip};

use crate::controller::AppController;

/// Paragraph, start and end.
pub type TextRange = (NodeId, usize, usize);

/// Pieces of text that belong to the selection. They count as long as the selection itself is
/// where it was when they were made.
#[derive(Clone, Debug, Default)]
pub struct Marked {
    pub ranges: Vec<TextRange>,
    at: Option<Selection>,
}

/// Where a block selection began.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct BlockStart {
    pub page: usize,
    pub at: PointTwip,
}

impl AppController {
    /// All selected pieces if there are several, otherwise nothing.
    pub fn marked_ranges(&self) -> Cow<'_, [TextRange]> {
        if self.has_marks() {
            Cow::Borrowed(&self.marked.ranges)
        } else {
            // Cells are selected as a rectangle, not from one text to the next.
            self.text_of_cells().unwrap_or(Cow::Borrowed(&[]))
        }
    }

    /// Whether pieces in different places were selected by hand.
    pub(crate) fn has_marks(&self) -> bool {
        self.marked.at == Some(self.doc.selection)
    }

    /// Selects pieces of text in different places.
    pub fn select_ranges(&mut self, ranges: Vec<TextRange>) {
        let mut ranges: Vec<TextRange> = ranges.into_iter().filter(|r| r.1 < r.2).collect();
        let order = self.doc.all_editable_paragraph_ids();
        let place = |id: NodeId| order.iter().position(|o| *o == id);
        ranges.sort_by_key(|r| (place(r.0), r.1));
        ranges.dedup();
        // Overlapping pieces would be deleted or copied twice.
        let mut joined: Vec<TextRange> = Vec::new();
        for range in ranges {
            match joined.last_mut() {
                Some(last) if last.0 == range.0 && last.2 >= range.1 => {
                    last.2 = last.2.max(range.2);
                }
                _ => joined.push(range),
            }
        }
        let Some(&(para, start, end)) = joined.last() else {
            return;
        };
        self.pending_run_props = None;
        self.doc.selection = Selection {
            anchor: DocPos::body(para, start),
            head: DocPos::body(para, end),
        };
        self.marked = Marked {
            at: (joined.len() > 1).then_some(self.doc.selection),
            ranges: joined,
        };
        self.ensure_caret_visible();
    }

    /// Selects the part of each line that lies between two corners.
    pub(crate) fn select_block(&mut self, start: BlockStart, to: PointTwip) {
        let Some(page) = self.layout.pages.get(start.page) else {
            return;
        };
        let (left, right) = (start.at.x.min(to.x), start.at.x.max(to.x));
        let (top, bottom) = (start.at.y.min(to.y), start.at.y.max(to.y));
        let mut ranges = Vec::new();
        for line in &page.lines {
            let middle = line.y + Twip(line.line.height.0 / 2);
            let touched = line.y <= bottom && line.y + line.line.height >= top;
            if !touched {
                continue;
            }
            let place = |x: Twip| {
                let pos = self
                    .layout
                    .hit_test(start.page, PointTwip { x, y: middle })
                    .filter(|p| p.paragraph == line.line.para_id)?;
                Some(
                    pos.byte_offset
                        .clamp(line.line.byte_start, line.line.byte_end),
                )
            };
            if let (Some(a), Some(b)) = (place(left), place(right)) {
                ranges.push((line.line.para_id, a.min(b), a.max(b)));
            }
        }
        self.select_ranges(ranges);
    }

    /// Goes on with a drag that adds to what was selected before it.
    pub(crate) fn add_to_marked(&mut self) {
        if self.mark_base.is_empty() || self.doc.selection.is_collapsed() {
            return;
        }
        let current = self.doc.selection;
        self.marked = Marked::default();
        let mut ranges = self.mark_base.clone();
        ranges.extend(self.selected_ranges());
        self.select_ranges(ranges);
        // The drag goes on from its own start.
        self.doc.selection = current;
        self.marked.at = Some(current);
    }

    /// Deletes all pieces and says where the first one was.
    pub(crate) fn delete_marked_ops(&self) -> Option<(Vec<DocOp>, NodeId, usize)> {
        let ranges = self.marked_ranges();
        let &(para, start, _) = ranges.first()?;
        let delete = |&(para, start, end): &TextRange| DocOp::DeleteRange { para, start, end };
        let some = ranges.iter().rev().filter(|r| r.1 < r.2);
        Some((some.map(delete).collect(), para, start))
    }

    /// Runs an operation on every selected piece of text as one step.
    pub(crate) fn edit_ranges(&mut self, label: &str, op: impl Fn(TextRange) -> DocOp) {
        let ranges = self.selected_ranges().into_iter();
        let ops: Vec<DocOp> = ranges.filter(|r| r.1 < r.2).map(op).collect();
        if !ops.is_empty() {
            let sel = self.doc.selection;
            self.commit_tx(Transaction::new(label, ops).with_selections(sel, sel));
        }
    }
}
