//! Content controls on the page: what they look like, filling them in, and putting new ones into
//! the text.

use kata_layout::LayoutPage;
use kata_model::{
    Block, BookmarkSpan, Choice, ContentControl, ControlKind, ControlLevel, ControlLook, DocOp,
    DocPos, Document, Editing, Holder, ImageCrop, InlineKind, Moment, RunProps, Selection,
    Transaction,
};
use kata_primitives::{Color, Emu, NodeId, RectTwip, Twip};

use crate::controller::{AppController, Modifiers, UiKey};
use crate::file_panel::FilePanelMode;
use crate::paint::Paint;
use crate::popups::{PopupList, draw_scroll_mark};
use crate::theme::WordPalette;
use crate::widgets::{ActivePopover, UiRect, WidgetAction};

/// A control to put into the text.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum NewControl {
    RichText,
    Text,
    Picture,
    Blocks,
    CheckBox,
    ComboBox,
    DropDown,
    Date,
    Repeating,
    Group,
}

/// Commands of the Developer tab.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ControlCommand {
    Insert(NewControl),
    Ungroup,
    Design,
    Remove,
    /// The list or the calendar of the control at the cursor
    Open,
    Next,
    Previous,
    /// Another copy of the repeating section at the cursor
    AddItem,
    RemoveItem,
}

/// What is clicked on a control.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum ControlAction {
    /// Selects the control with everything in it.
    Take(u32),
    Open(u32),
    Toggle(u32),
    /// An entry of the open list
    Choose(usize),
    /// A day of the open calendar
    Day(Moment),
    /// Shows another month.
    Turn(i32),
    Repeat(u32),
}

/// The open list or calendar of a control.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ControlMenu {
    pub id: u32,
    /// Where it opens, below the control
    pub place: (f32, f32),
    /// The entry that Enter takes
    pub at: usize,
    /// The day that Enter takes
    pub day: Moment,
}

/// Rows of a list that show at once.
const ROWS: usize = 10;
const ROW: f32 = 24.0;
const DAY: f32 = 30.0;

fn insertion(op: &DocOp) -> Option<(NodeId, usize)> {
    match op {
        DocOp::InsertText { para, offset, .. } | DocOp::InsertInline { para, offset, .. } => {
            Some((*para, *offset))
        }
        _ => None,
    }
}

/// Whether what is in it is chosen and not typed.
fn is_chosen(kind: &ControlKind) -> bool {
    !kind.takes_text()
}

fn caret(place: DocPos) -> Selection {
    Selection::caret(DocPos::body(place.paragraph, place.byte_offset))
}

fn same_place(a: DocPos, b: DocPos) -> bool {
    (a.paragraph, a.byte_offset) == (b.paragraph, b.byte_offset)
}

fn control_of(doc: &Document, id: u32) -> Option<(&BookmarkSpan, &ContentControl)> {
    let mark = doc.bookmarks.get(&id)?;
    Some((mark, mark.control()?))
}

/// How far beside a control a click still goes into it.
const NEAR: Twip = Twip(45);

impl AppController {
    // ------------------------------------------------------------------- Where the cursor is

    fn has_controls(&self) -> bool {
        self.doc.controls().next().is_some()
    }

    /// The innermost control that the cursor or the selection is in.
    pub fn control_here(&self) -> Option<u32> {
        let sel = self.doc.selection;
        let known = |id: &u32| self.doc.control(*id).is_some();
        if let Some((id, at)) = self.chosen_control
            && at == sel
            && known(&id)
        {
            return Some(id);
        }
        if let Some((side, at)) = self.control_side
            && at == sel
        {
            return side.filter(known);
        }
        if !self.has_controls() {
            return None;
        }
        let around = self.doc.controls_at(sel.head);
        if sel.is_collapsed() {
            return around.first().copied();
        }
        let other = self.doc.controls_at(sel.anchor);
        around.into_iter().find(|id| other.contains(id))
    }

    /// The control that was selected with everything in it.
    pub fn chosen_control(&self) -> Option<u32> {
        let (id, at) = self.chosen_control?;
        (at == self.doc.selection && self.doc.control(id).is_some()).then_some(id)
    }

    /// The control around another one.
    fn control_around(&self, id: u32) -> Option<u32> {
        let mark = self.doc.bookmarks.get(&id)?;
        let all = self.doc.controls_at(mark.start());
        all.into_iter()
            .find(|outer| *outer != id && self.doc.controls_in(*outer).contains(&id))
    }

    /// Where the cursor shows: at the start of a hint, not within it.
    pub(crate) fn caret_shown(&self) -> DocPos {
        let head = self.doc.selection.head;
        let empty = self
            .control_here()
            .filter(|_| !self.design_mode && self.doc.selection.is_collapsed())
            .and_then(|id| control_of(&self.doc, id))
            .filter(|(_, c)| c.is_empty);
        empty.map_or(head, |(mark, _)| mark.start())
    }

    fn put_caret(&mut self, place: DocPos, side: Option<u32>) {
        self.pending_run_props = None;
        self.doc.selection = caret(place);
        self.control_side = Some((side, self.doc.selection));
        self.ensure_caret_visible();
    }

    /// Leaves a control at its end or its start.
    fn leave_control(&mut self, id: u32, forward: bool) {
        let Some(mark) = self.doc.bookmarks.get(&id) else {
            return;
        };
        let place = if forward { mark.end() } else { mark.start() };
        let side = self.control_around(id);
        self.put_caret(place, side);
    }

    /// Selects a control with everything in it, or the one around it if it is selected already.
    pub(crate) fn take_control(&mut self, id: u32) {
        let id = if self.chosen_control() == Some(id) {
            self.control_around(id).unwrap_or(id)
        } else {
            id
        };
        if let Some(mark) = self.doc.bookmarks.get(&id) {
            self.doc.selection = Selection {
                anchor: mark.start(),
                head: mark.end(),
            };
            self.chosen_control = Some((id, self.doc.selection));
            self.pending_run_props = None;
        }
    }

    /// Text at the cursor goes into the control that the cursor is in, and not into its neighbours.
    pub(crate) fn sort_into_controls(&self, tx: &mut Transaction) {
        if tx.filling || tx.beside || tx.within.is_some() || !self.has_controls() {
            return;
        }
        let ends = [self.doc.selection.head, self.doc.selection.anchor];
        let here = |op: &DocOp| {
            let at = insertion(op).or(match op {
                DocOp::UpsertBookmark { bookmark } if bookmark.is_blank() => {
                    Some((bookmark.start_para, bookmark.start_offset))
                }
                _ => None,
            });
            at.is_some_and(|at| ends.iter().any(|e| (e.paragraph, e.byte_offset) == at))
        };
        if tx.ops.iter().any(here) {
            tx.within = self.control_here();
            tx.beside = tx.within.is_none();
        }
    }

    /// After typing at the edge of a control the cursor stays on its side of it.
    pub(crate) fn keep_side(&mut self, side: Option<u32>) {
        let sel = self.doc.selection;
        if !sel.is_collapsed() || !self.has_controls() {
            return;
        }
        let edge =
            |m: &BookmarkSpan| same_place(m.start(), sel.head) || same_place(m.end(), sel.head);
        if !self.doc.controls().any(|(m, _)| edge(m)) {
            return;
        }
        let around = self.doc.controls_at(sel.head);
        // A new control takes the cursor in.
        if side.is_none_or(|id| around.contains(&id))
            && self.control_side.is_none_or(|s| s.1 != sel)
        {
            self.control_side = Some((side, sel));
        }
    }

    /// The end of a line is outside of a control that ends there.
    pub(crate) fn step_out_at(&mut self, line_end: bool) {
        let head = self.doc.selection.head;
        if !self.doc.selection.is_collapsed() || !self.has_controls() {
            return;
        }
        let around = self.doc.controls_at(head);
        let side = around.into_iter().find(|id| {
            let mark = &self.doc.bookmarks[id];
            let edge = if line_end { mark.end() } else { mark.start() };
            !same_place(edge, head) || mark.start_para != mark.end_para
        });
        self.control_side = Some((side, self.doc.selection));
    }

    /// A click right beside a control does not go into it.
    pub(crate) fn step_out_beside(&mut self, page: usize, x: Twip) {
        let head = self.doc.selection.head;
        let Some(id) = self.control_here() else {
            return;
        };
        let mark = &self.doc.bookmarks[&id];
        let one = mark.start_para == mark.end_para;
        let empty = self.doc.control(id).is_some_and(|c| c.is_empty);
        if !one || !(same_place(mark.end(), head) || same_place(mark.start(), head) || empty) {
            return;
        }
        let rects = self.control_rects(mark);
        let mut rects = rects.iter().filter(|r| r.0 == page);
        let inside = rects.any(|(_, r)| x >= r.x - NEAR && x <= r.x + r.width + NEAR);
        if !inside {
            let after = same_place(mark.end(), head) || empty;
            self.leave_control(id, after);
        }
    }

    // -------------------------------------------------------------------------------- Keys

    /// Keys that mean something else in and beside a control.
    pub(crate) fn press_in_control(&mut self, key: UiKey, mods: Modifiers) -> bool {
        if mods.primary() || !self.has_controls() {
            return false;
        }
        if self.selected_object().is_some() && self.text_object().is_none() {
            return false;
        }
        let here = self.control_here();
        let sel = self.doc.selection;
        let forms = self.doc.editing() == Editing::Forms;
        let chosen = self.chosen_control();
        let kind = here
            .and_then(|id| self.doc.control(id))
            .map(|c| c.kind.clone());
        match key {
            UiKey::Tab if forms || kind.as_ref().is_some_and(is_chosen) => {
                self.next_control(mods.shift);
                true
            }
            UiKey::Space => match (kind, here) {
                (Some(ControlKind::CheckBox { .. }), Some(id)) => {
                    self.toggle_control(id);
                    true
                }
                (Some(ControlKind::DropDown(_)), Some(id)) => {
                    self.open_control_menu(id);
                    true
                }
                _ => false,
            },
            UiKey::Left | UiKey::Right if mods.shift || mods.alt => false,
            UiKey::Left | UiKey::Right if chosen.is_some() => {
                self.leave_control(chosen.unwrap_or_default(), key == UiKey::Right);
                true
            }
            UiKey::Left | UiKey::Right if sel.is_collapsed() => {
                self.step_in_controls(here, key == UiKey::Right)
            }
            UiKey::Backspace | UiKey::Delete => {
                self.erase_in_control(here, chosen, key == UiKey::Delete)
            }
            UiKey::Enter if !mods.shift => self.enter_in_control(here),
            _ => false,
        }
    }

    /// The control that starts or ends at the cursor, and that the cursor is not in.
    fn control_ahead(&self, here: Option<u32>, forward: bool) -> Option<u32> {
        let head = self.doc.selection.head;
        let mut found = self.doc.controls_at(head);
        // The outer ones first
        found.reverse();
        found.into_iter().find(|id| {
            let mark = &self.doc.bookmarks[id];
            let edge = if forward { mark.start() } else { mark.end() };
            let is_around =
                here == Some(*id) || here.is_some_and(|h| self.doc.controls_in(*id).contains(&h));
            same_place(edge, head) && !is_around
        })
    }

    fn step_in_controls(&mut self, here: Option<u32>, forward: bool) -> bool {
        let head = self.doc.selection.head;
        if let Some((mark, control)) = here.and_then(|id| control_of(&self.doc, id)) {
            let edge = if forward { mark.end() } else { mark.start() };
            let closed = is_chosen(&control.kind) || control.is_empty && !self.design_mode;
            let inside = self.doc.controls_in(mark.id);
            if same_place(edge, head) || closed && inside.is_empty() {
                let id = mark.id;
                self.leave_control(id, forward);
                return true;
            }
        }
        if let Some(id) = self.control_ahead(here, forward) {
            let mark = &self.doc.bookmarks[&id];
            let empty = mark.control().is_some_and(|c| c.is_empty);
            let place = if forward || empty {
                mark.start()
            } else {
                mark.end()
            };
            self.put_caret(place, Some(id));
            return true;
        }
        self.move_caret_horizontal(if forward { 1 } else { -1 }, false);
        // It stops in front of the next control before it goes in.
        let head = self.doc.selection.head;
        if self.control_ahead(here, forward).is_some() {
            let around = self.doc.controls_at(head);
            let stays = here.filter(|id| around.contains(id));
            self.control_side = Some((stays, self.doc.selection));
        }
        true
    }

    fn erase_in_control(&mut self, here: Option<u32>, chosen: Option<u32>, forward: bool) -> bool {
        if let Some(id) = chosen {
            self.delete_control(id);
            return true;
        }
        if !self.doc.selection.is_collapsed() {
            return false;
        }
        let head = self.doc.selection.head;
        if let Some((mark, control)) = here.and_then(|id| control_of(&self.doc, id)) {
            let edge = if forward { mark.end() } else { mark.start() };
            let at_edge = same_place(edge, head);
            if control.is_empty && self.design_mode && !is_chosen(&control.kind) {
                self.erase_in_hint(mark.id, forward);
                return true;
            }
            if control.is_empty || is_chosen(&control.kind) {
                let id = mark.id;
                if control.is_empty && self.doc.editing() == Editing::Anything {
                    self.delete_control(id);
                } else {
                    self.take_control(id);
                }
                return true;
            }
            if at_edge {
                return true;
            }
        }
        if let Some(id) = self.control_ahead(here, forward) {
            self.take_control(id);
            return true;
        }
        false
    }

    fn enter_in_control(&mut self, here: Option<u32>) -> bool {
        let Some((mark, control)) = here.and_then(|id| control_of(&self.doc, id)) else {
            return false;
        };
        let (mark, control) = (mark.clone(), control.clone());
        let new_line = |c: &mut Self| {
            c.handle_event(crate::UiEvent::KeyDown {
                key: UiKey::Enter,
                mods: Modifiers {
                    shift: true,
                    ..Modifiers::default()
                },
                timestamp_ms: 0,
            });
        };
        match control.kind {
            ControlKind::Text { lines: true } => new_line(self),
            ControlKind::RichText
            | ControlKind::Blocks { .. }
            | ControlKind::Item
            | ControlKind::Repeating { .. } => {
                let sel = self.doc.selection;
                let (mut ops, para, offset) = self.delete_selection_ops(sel);
                let len = |id| {
                    let p = self.doc.paragraph(id);
                    p.map_or(0, kata_model::Paragraph::logical_len)
                };
                // Around part of a paragraph it can only have one.
                let whole = mark.start_offset == 0 && mark.end_offset == len(mark.end_para);
                if !whole {
                    new_line(self);
                    return true;
                }
                if para != mark.start_para && para != mark.end_para {
                    return false;
                }
                let new_id = self.doc.alloc_node_id();
                let removed: usize = ops
                    .iter()
                    .map(|op| match op {
                        DocOp::DeleteRange {
                            para: p,
                            start,
                            end,
                        } if *p == mark.end_para => end - start,
                        _ => 0,
                    })
                    .sum();
                let hint = if control.is_empty { mark.end_offset } else { 0 };
                let offset = if control.is_empty { 0 } else { offset };
                ops.push(DocOp::SplitParagraph {
                    para,
                    offset,
                    new_id,
                    apply_next_style: true,
                });
                // The text around the cursor stays in the controls that end or start there.
                for id in self.doc.controls_at(sel.head) {
                    let Some((m, c)) = control_of(&self.doc, id) else {
                        continue;
                    };
                    let around = id == mark.id || self.doc.controls_in(id).contains(&mark.id);
                    if !around || c.level == ControlLevel::Rows || c.level == ControlLevel::Cells {
                        continue;
                    }
                    let mut m = m.clone();
                    if m.end_para == para {
                        let end = m.end_offset.saturating_sub(removed + hint);
                        (m.end_para, m.end_offset) = (new_id, end.saturating_sub(offset));
                    }
                    if let Some(c) = &mut m.control {
                        c.level = ControlLevel::Blocks;
                        c.is_empty = false;
                    }
                    ops.push(DocOp::UpsertBookmark { bookmark: m });
                }
                let after = caret(DocPos::body(new_id, 0));
                let tx = Transaction::new("Split Paragraph", ops).with_selections(sel, after);
                self.commit_tx(tx.within(Some(mark.id)));
                self.control_side = Some((Some(mark.id), self.doc.selection));
            }
            _ => {}
        }
        true
    }

    /// Goes to the next control that can be filled in.
    pub(crate) fn next_control(&mut self, back: bool) {
        let order = self.doc.all_editable_paragraph_ids();
        let place = |p: DocPos| {
            let at = order.iter().position(|id| *id == p.paragraph);
            (at.unwrap_or(usize::MAX), p.byte_offset)
        };
        let fills = |c: &ContentControl| {
            !c.fixed
                && !matches!(
                    c.kind,
                    ControlKind::Group | ControlKind::Item | ControlKind::Repeating { .. }
                )
        };
        let mut all: Vec<(usize, usize, u32)> = Vec::new();
        for (mark, _) in self.doc.controls().filter(|(_, c)| fills(c)) {
            let (at, offset) = place(mark.start());
            all.push((at, offset, mark.id));
        }
        all.sort_unstable();
        let here = self.control_here();
        let now = all.iter().position(|c| Some(c.2) == here);
        let head = place(self.doc.selection.head);
        let next = match (now, back) {
            (Some(n), false) => all.get(n + 1).or(all.first()),
            (Some(n), true) => n.checked_sub(1).map_or(all.last(), |n| all.get(n)),
            (None, false) => all.iter().find(|c| (c.0, c.1) >= head).or(all.first()),
            (None, true) => all.iter().rfind(|c| (c.0, c.1) < head).or(all.last()),
        };
        let Some(&(_, _, id)) = next else {
            self.say("There are no controls to fill in");
            return;
        };
        let mark = &self.doc.bookmarks[&id];
        let filled = mark
            .control()
            .is_some_and(|c| !c.is_empty && !is_chosen(&c.kind));
        let (start, end) = (mark.start(), mark.end());
        self.put_caret(start, Some(id));
        if filled {
            // Typing replaces what is there, as in a table.
            self.doc.selection = Selection {
                anchor: start,
                head: end,
            };
        }
    }

    // ------------------------------------------------------------------- Hints in design mode

    /// In design mode one changes the hints and does not fill them in.
    pub(crate) fn types_hint(&self) -> Option<u32> {
        let id = self.control_here().filter(|_| self.design_mode)?;
        let control = self.doc.control(id)?;
        let words = control.is_empty && !is_chosen(&control.kind);
        (words
            && !matches!(
                control.kind,
                ControlKind::Item | ControlKind::Repeating { .. }
            ))
        .then_some(id)
    }

    pub(crate) fn write_hint(&mut self, id: u32, typed: &str) {
        let Some((mark, control)) = control_of(&self.doc, id) else {
            return;
        };
        let at = |p: DocPos| p.byte_offset.clamp(mark.start_offset, mark.end_offset);
        let (a, b) = (at(self.doc.selection.anchor), at(self.doc.selection.head));
        let (from, to) = (a.min(b) - mark.start_offset, a.max(b) - mark.start_offset);
        let mut hint = control.hint.clone();
        if hint.get(from..to).is_none() {
            return;
        }
        hint.replace_range(from..to, typed);
        self.set_hint(id, hint, from + typed.len());
    }

    fn erase_in_hint(&mut self, id: u32, forward: bool) {
        let Some((mark, control)) = control_of(&self.doc, id) else {
            return;
        };
        let head = self.doc.selection.head.byte_offset;
        let at = head.clamp(mark.start_offset, mark.end_offset) - mark.start_offset;
        let hint = &control.hint;
        let gone = if forward {
            hint.get(at..)
                .and_then(|t| t.chars().next())
                .map(|c| at..at + c.len_utf8())
        } else {
            let before = hint.get(..at).and_then(|t| t.chars().next_back());
            before.map(|c| at - c.len_utf8()..at)
        };
        if let Some(gone) = gone {
            let mut hint = hint.clone();
            hint.replace_range(gone.clone(), "");
            self.set_hint(id, hint, gone.start);
        }
    }

    fn set_hint(&mut self, id: u32, hint: String, at: usize) {
        if hint.trim().is_empty() {
            self.say("A control needs some text that shows while it is empty");
            return;
        }
        let Some((mark, control)) = control_of(&self.doc, id) else {
            return;
        };
        let after = caret(DocPos::body(mark.start_para, mark.start_offset + at));
        let new = ContentControl {
            hint,
            ..control.clone()
        };
        let ops = Self::changed_hint_ops(mark, new);
        let tx = Transaction::new("Change Hint", ops)
            .filling()
            .within(Some(id));
        self.commit_tx(tx.with_selections(self.doc.selection, after));
        self.control_side = Some((Some(id), self.doc.selection));
    }

    /// Changes a control, and the hint in it if there is one.
    pub(crate) fn changed_hint_ops(mark: &BookmarkSpan, new: ContentControl) -> Vec<DocOp> {
        let shows = new.is_empty && new.kind != ControlKind::Picture;
        let old = mark.control().map(|c| c.hint.as_str());
        let same = old == Some(new.hint.as_str());
        let changed = BookmarkSpan {
            control: Some(Box::new(new)),
            ..mark.clone()
        };
        if !shows || same || mark.start_para != mark.end_para {
            return vec![DocOp::UpsertBookmark { bookmark: changed }];
        }
        // The new hint comes by itself into the empty control.
        vec![
            DocOp::UpsertBookmark { bookmark: changed },
            DocOp::DeleteRange {
                para: mark.start_para,
                start: mark.start_offset,
                end: mark.end_offset,
            },
        ]
    }

    // ------------------------------------------------------------------------------ Filling in

    pub(crate) fn control_action(&mut self, action: ControlAction) {
        match action {
            ControlAction::Take(id) => self.take_control(id),
            ControlAction::Open(id) => self.open_control_menu(id),
            ControlAction::Toggle(id) => self.toggle_control(id),
            ControlAction::Choose(n) => self.choose_entry(n),
            ControlAction::Day(day) => self.choose_day(day),
            ControlAction::Turn(months) => {
                if let Some(menu) = &mut self.control_menu {
                    menu.day = menu.day.plus_months(months);
                }
            }
            ControlAction::Repeat(id) => self.repeat_item(id),
        }
    }

    pub(crate) fn toggle_control(&mut self, id: u32) {
        let Some((_, control)) = control_of(&self.doc, id) else {
            return;
        };
        let mut control = control.clone();
        let ControlKind::CheckBox { on, yes, no } = &mut control.kind else {
            return;
        };
        *on = !*on;
        let letter = if *on { yes.letter } else { no.letter };
        self.fill(id, &letter.to_string(), control, "Check Box");
    }

    fn fill(&mut self, id: u32, text: &str, control: ContentControl, label: &str) {
        let ops = self.doc.fill_control(id, text, control);
        if ops.is_empty() {
            self.say("This control has more than one paragraph");
            return;
        }
        self.commit_filled(id, ops, label);
    }

    fn commit_filled(&mut self, id: u32, ops: Vec<DocOp>, label: &str) {
        let Some(start) = self.doc.bookmarks.get(&id).map(BookmarkSpan::start) else {
            return;
        };
        let tx = Transaction::new(label, ops).filling().within(Some(id));
        self.commit_tx(tx.with_selections(self.doc.selection, caret(start)));
        if let Some((mark, control)) = control_of(&self.doc, id) {
            // Behind what was chosen, so that one more step leads out of the control
            if !control.is_empty {
                self.doc.selection = caret(mark.end());
            }
            self.control_side = Some((Some(id), self.doc.selection));
        }
    }

    /// Takes out what was filled in, so that the hint shows again.
    fn empty_control(&mut self, id: u32) {
        let Some((mark, control)) = control_of(&self.doc, id) else {
            return;
        };
        if control.is_empty || mark.start_para != mark.end_para {
            return;
        }
        let ops = vec![DocOp::DeleteRange {
            para: mark.start_para,
            start: mark.start_offset,
            end: mark.end_offset,
        }];
        self.commit_filled(id, ops, "Clear Control");
    }

    /// Opens what a control offers: a list, a calendar or the pictures on the disk.
    pub(crate) fn open_control_menu(&mut self, id: u32) {
        let Some((mark, control)) = control_of(&self.doc, id) else {
            return;
        };
        if control.fixed {
            self.say("The content of this control is locked");
            return;
        }
        let mut at = 0;
        let mut day = crate::commands::this_moment();
        match &control.kind {
            ControlKind::Picture => {
                self.control_target = Some(id);
                self.open_builtin_file_browser(FilePanelMode::ControlPicture, "");
                return;
            }
            ControlKind::ComboBox(items) | ControlKind::DropDown(items) => {
                let text = self.control_text(id);
                at = items.iter().position(|i| i.name == text).unwrap_or(0);
            }
            ControlKind::Date { value, .. } => {
                if let Some(value) = Moment::read(value) {
                    day = value;
                }
            }
            ControlKind::Blocks { .. } => {}
            _ => return,
        }
        let day = Moment::day(day.year, day.month, day.day).unwrap_or(day);
        let rects = self.control_rects(mark);
        let start = mark.start();
        let Some((page, rect)) = rects.last().copied() else {
            return;
        };
        let dpi = self.effective_dpi();
        let pages = self.page_rects();
        let Some((_, [left, top, ..])) = pages.into_iter().find(|p| p.0 == page) else {
            return;
        };
        self.put_caret(start, Some(id));
        let x = left + rect.x.to_px_f32(dpi);
        let y = top + (rect.y + rect.height).to_px_f32(dpi) + 4.0;
        self.control_menu = Some(ControlMenu {
            id,
            place: (x, y),
            at,
            day,
        });
        self.menu_scroll = (at + 1).saturating_sub(ROWS);
        self.active_popover = Some(ActivePopover::Control);
    }

    fn control_text(&self, id: u32) -> String {
        let Some((mark, _)) = control_of(&self.doc, id) else {
            return String::new();
        };
        let text = self
            .doc
            .paragraph(mark.start_para)
            .map(kata_model::Paragraph::plain_text);
        let part = text.and_then(|t| t.get(mark.start_offset..mark.end_offset).map(String::from));
        part.unwrap_or_default()
    }

    /// The building blocks that a control offers, by their place in the collection.
    fn offered_blocks(&self, gallery: &str, category: &str) -> Vec<(usize, String)> {
        let fits = |wanted: &str, has: &str| {
            wanted.is_empty() || wanted == "(All categories)" || wanted.eq_ignore_ascii_case(has)
        };
        let blocks = self.settings.blocks.iter().enumerate();
        blocks
            .filter(|(_, b)| fits(gallery, &b.gallery) && fits(category, &b.category))
            .map(|(n, b)| (n, b.name.clone()))
            .collect()
    }

    /// The entries of the open list.
    fn control_entries(&self) -> Vec<String> {
        let control = self.control_menu.and_then(|m| self.doc.control(m.id));
        match control.map(|c| &c.kind) {
            Some(ControlKind::ComboBox(items) | ControlKind::DropDown(items)) => {
                items.iter().map(|i| i.name.clone()).collect()
            }
            Some(ControlKind::Blocks { gallery, category }) => {
                let blocks = self.offered_blocks(gallery, category);
                blocks.into_iter().map(|b| b.1).collect()
            }
            _ => Vec::new(),
        }
    }

    pub(crate) fn control_popup_list(&self) -> Option<PopupList> {
        let total = self.control_entries().len();
        (total > 0).then_some(PopupList { total, shown: ROWS })
    }

    fn choose_entry(&mut self, n: usize) {
        let Some(id) = self.control_menu.take().map(|m| m.id) else {
            return;
        };
        let Some((_, control)) = control_of(&self.doc, id) else {
            return;
        };
        let control = control.clone();
        match &control.kind {
            ControlKind::ComboBox(items) | ControlKind::DropDown(items) => {
                let Some(Choice { name, value }) = items.get(n).cloned() else {
                    return;
                };
                if value.is_empty() {
                    self.empty_control(id);
                } else {
                    self.fill(id, &name, control, "Choose Item");
                }
            }
            ControlKind::Blocks { gallery, category } => {
                if let Some((n, _)) = self.offered_blocks(gallery, category).get(n) {
                    self.fill_with_block(id, *n);
                }
            }
            _ => {}
        }
    }

    fn fill_with_block(&mut self, id: u32, n: usize) {
        let Some(mark) = self.doc.bookmarks.get(&id) else {
            return;
        };
        let empty = mark.control().is_some_and(|c| c.is_empty);
        let (start, end) = (mark.start(), mark.end());
        self.doc.selection = Selection {
            anchor: start,
            head: if empty { start } else { end },
        };
        self.control_side = Some((Some(id), self.doc.selection));
        self.insert_block(n);
    }

    fn choose_day(&mut self, day: Moment) {
        let Some(id) = self.control_menu.take().map(|m| m.id) else {
            return;
        };
        let Some((_, control)) = control_of(&self.doc, id) else {
            return;
        };
        let mut control = control.clone();
        if let ControlKind::Date { picture, value, .. } = &mut control.kind {
            *value = day.stamp();
            let text = day.show(picture);
            self.fill(id, &text, control, "Choose Date");
        }
    }

    /// Keys while the list or calendar of a control is open.
    pub(crate) fn press_in_control_menu(&mut self, key: UiKey) -> bool {
        if self.active_popover != Some(ActivePopover::Control) {
            return false;
        }
        let entries = self.control_entries().len();
        let Some(menu) = &mut self.control_menu else {
            return false;
        };
        let kind = self.doc.control(menu.id).map(|c| &c.kind);
        let calendar = matches!(kind, Some(ControlKind::Date { .. }));
        let step = match key {
            UiKey::Left if calendar => -1,
            UiKey::Right if calendar => 1,
            UiKey::Up if calendar => -7,
            UiKey::Down if calendar => 7,
            UiKey::Up => -1,
            UiKey::Down => 1,
            UiKey::PageUp | UiKey::PageDown if calendar => {
                let months = if key == UiKey::PageUp { -1 } else { 1 };
                menu.day = menu.day.plus_months(months);
                return true;
            }
            UiKey::Enter => {
                self.active_popover = None;
                if calendar {
                    let day = menu.day;
                    self.choose_day(day);
                } else {
                    let at = menu.at;
                    self.choose_entry(at);
                }
                return true;
            }
            _ => {
                self.active_popover = None;
                self.control_menu = None;
                return key == UiKey::Escape || key == UiKey::Tab;
            }
        };
        if calendar {
            for _ in 0..i32::abs(step) {
                menu.day = day_beside(menu.day, step > 0);
            }
        } else {
            menu.at = menu.at.saturating_add_signed(step as isize);
            menu.at = menu.at.min(entries.saturating_sub(1));
            let at = menu.at;
            let first = (at + 1).saturating_sub(ROWS);
            self.menu_scroll = self.popup_start().clamp(first, at);
        }
        true
    }

    /// Shows a picture from a file in a picture control.
    pub(crate) fn fill_with_picture_file(&mut self, bytes: Vec<u8>, name: &str) {
        let Some(id) = self.control_target.take() else {
            return;
        };
        let picture = match kata_render::picture::import_picture(bytes) {
            Ok(picture) => picture,
            Err(err) => {
                self.say(format!("Could not use {name}: {err}"));
                return;
            }
        };
        let Some((mark, control)) = control_of(&self.doc, id) else {
            return;
        };
        let mark = mark.clone();
        // It gets as large as the old one lets it.
        let runs = self
            .doc
            .paragraph(mark.start_para)
            .map(|p| p.runs.as_slice());
        let mut at = 0;
        let mut room = None;
        for run in runs.unwrap_or_default() {
            if let InlineKind::InlineImage { width, height, .. } = &run.content
                && (mark.start_offset..mark.end_offset).contains(&at)
            {
                room = Some((width.0 as f64, height.0 as f64));
            }
            at += run.logical_len();
        }
        let (w, h) = picture.transform.bounds(picture.width, picture.height);
        let (w, h) = (Emu::from_twip(w).0 as f64, Emu::from_twip(h).0 as f64);
        let scale = room.map_or(1.0, |r: (f64, f64)| {
            (r.0 / w.max(1.0)).min(r.1 / h.max(1.0))
        });
        let size = |twip: Twip| Emu((Emu::from_twip(twip).0 as f64 * scale) as i64);
        let media_id = self.unused_media_id(picture.extension);
        let (width, height) = (size(picture.width), size(picture.height));
        let new = ContentControl {
            is_empty: false,
            once: false,
            ..control.clone()
        };
        let marked = |end_offset, control: ContentControl| DocOp::UpsertBookmark {
            bookmark: BookmarkSpan {
                end_offset,
                control: Some(Box::new(control)),
                ..mark.clone()
            },
        };
        let (para, offset) = (mark.start_para, mark.start_offset);
        let mut ops = vec![marked(mark.end_offset, new.clone())];
        if !mark.is_blank() {
            ops.push(DocOp::DeleteRange {
                para,
                start: offset,
                end: mark.end_offset,
            });
        }
        ops.push(DocOp::AddMedia {
            media_id: media_id.clone(),
            bytes: picture.bytes,
        });
        ops.push(DocOp::InsertInline {
            para,
            offset,
            item: InlineKind::InlineImage {
                media_id,
                width,
                height,
                crop: ImageCrop::default(),
                alt: name.to_string(),
                transform: picture.transform,
                format: Box::default(),
            },
            props: RunProps::default(),
        });
        ops.push(marked(offset + 1, new));
        if control.once {
            ops.push(DocOp::RemoveBookmark { id });
        }
        self.commit_filled(id, ops, "Picture");
    }

    // ------------------------------------------------------------------- New ones and old ones

    pub(crate) fn run_control_command(&mut self, command: ControlCommand) {
        let here = self.control_here();
        match command {
            ControlCommand::Insert(new) => self.insert_control(new),
            ControlCommand::Design => {
                self.design_mode = !self.design_mode;
                let state = if self.design_mode { "on" } else { "off" };
                self.say(format!("Design Mode is {state}"));
            }
            ControlCommand::Next => self.next_control(false),
            ControlCommand::Previous => self.next_control(true),
            ControlCommand::Open => match here {
                Some(id) => self.open_control_menu(id),
                None => self.say("There is no list or date control at the cursor"),
            },
            ControlCommand::Ungroup => {
                let around = self.doc.controls_at(self.doc.selection.head);
                let is_group = |id: &u32| {
                    self.doc
                        .control(*id)
                        .is_some_and(|c| c.kind == ControlKind::Group)
                };
                match around.into_iter().find(is_group) {
                    Some(id) => self.unwrap_control(id),
                    None => self.say("There is no group around the cursor"),
                }
            }
            ControlCommand::Remove => match here {
                Some(id) => self.unwrap_control(id),
                None => self.say("There is no content control at the cursor"),
            },
            ControlCommand::AddItem | ControlCommand::RemoveItem => {
                let around = self.doc.controls_at(self.doc.selection.head);
                let is_item = |id: &u32| {
                    self.doc
                        .control(*id)
                        .is_some_and(|c| c.kind == ControlKind::Item)
                };
                match around.into_iter().find(is_item) {
                    Some(id) if command == ControlCommand::AddItem => self.repeat_item(id),
                    Some(id) => self.remove_item(id),
                    None => self.say("There is no repeating section at the cursor"),
                }
            }
        }
    }

    pub(crate) fn insert_control(&mut self, new: NewControl) {
        let choices = || {
            vec![Choice {
                name: "Choose an item.".into(),
                value: String::new(),
            }]
        };
        let kind = match new {
            NewControl::RichText => ControlKind::RichText,
            NewControl::Text => ControlKind::Text { lines: false },
            NewControl::Picture => ControlKind::Picture,
            NewControl::Blocks => ControlKind::Blocks {
                gallery: "Quick Parts".into(),
                category: String::new(),
            },
            NewControl::CheckBox => ControlKind::check_box(),
            NewControl::ComboBox => ControlKind::ComboBox(choices()),
            NewControl::DropDown => ControlKind::DropDown(choices()),
            NewControl::Date => ControlKind::date(),
            NewControl::Repeating => ControlKind::Repeating {
                name: String::new(),
                fixed_count: false,
            },
            NewControl::Group => ControlKind::Group,
        };
        let sel = self.doc.selection;
        let control = ContentControl::new(kind);
        let id = self.doc.next_mark_id();
        let mark = |id, from: DocPos, to: DocPos, control: ContentControl| DocOp::UpsertBookmark {
            bookmark: BookmarkSpan {
                id,
                name: String::new(),
                start_para: from.paragraph,
                start_offset: from.byte_offset,
                end_para: to.paragraph,
                end_offset: to.byte_offset,
                editors: None,
                control: Some(Box::new(control)),
            },
        };
        let len = |id| {
            self.doc
                .paragraph(id)
                .map_or(0, kata_model::Paragraph::logical_len)
        };
        let picture = self.selected_inline_picture();
        let one_paragraph = sel.anchor.paragraph == sel.head.paragraph;
        let blocks = matches!(new, NewControl::Repeating | NewControl::Group)
            || new == NewControl::RichText && !one_paragraph;
        let label = format!("Insert {} Control", control.kind.name());
        if blocks {
            let parts = self
                .doc
                .whole_parts(sel.anchor.paragraph, sel.head.paragraph);
            let Some((first, last, level)) = parts else {
                self.say("Select paragraphs or rows that follow each other");
                return;
            };
            let (from, to) = (DocPos::body(first, 0), DocPos::body(last, len(last)));
            let control = ContentControl { level, ..control };
            let mut ops = vec![mark(id, from, to, control.clone())];
            if new == NewControl::Repeating {
                let item = ContentControl {
                    level,
                    ..ContentControl::new(ControlKind::Item)
                };
                ops.push(mark(id + 1, from, to, item));
            }
            self.commit_tx(Transaction::new(label, ops).with_selections(sel, sel));
            return;
        }
        let here = self.control_here();
        if let Some(outer) = here.and_then(|id| self.doc.control(id))
            && !outer.kind.takes_blocks()
        {
            self.say(format!(
                "A {} control cannot have another control in it",
                outer.kind.name()
            ));
            return;
        }
        // Text can go in as it is; the others start empty.
        let keeps = matches!(
            new,
            NewControl::RichText | NewControl::Text | NewControl::ComboBox | NewControl::Date
        );
        if new == NewControl::Picture
            && let Some((para, offset)) = picture
        {
            let (from, to) = (DocPos::body(para, offset), DocPos::body(para, offset + 1));
            self.commit_tx(Transaction::new(label, vec![mark(id, from, to, control)]));
            return;
        }
        if keeps && !sel.is_collapsed() {
            if !one_paragraph {
                self.say(format!(
                    "A {} control can only be around text of one paragraph",
                    control.kind.name()
                ));
                return;
            }
            let para = sel.head.paragraph;
            let (a, b) = (sel.anchor.byte_offset, sel.head.byte_offset);
            let (from, to) = (DocPos::body(para, a.min(b)), DocPos::body(para, a.max(b)));
            if new != NewControl::RichText && !self.only_words(para, a.min(b), a.max(b)) {
                self.say("Only text without pictures and fields fits into this control");
                return;
            }
            self.commit_tx(Transaction::new(label, vec![mark(id, from, to, control)]));
            return;
        }
        let ids = self.doc.story_paragraph_ids(sel.head.paragraph);
        let place = |p: DocPos| (ids.iter().position(|id| *id == p.paragraph), p.byte_offset);
        let at = if place(sel.anchor) > place(sel.head) {
            sel.anchor
        } else {
            sel.head
        };
        if !sel.is_collapsed() {
            self.doc.selection = caret(at);
        }
        let check = new == NewControl::CheckBox;
        let ops = vec![mark(id, at, at, control)];
        self.commit_tx(Transaction::new(label, ops).with_selections(sel, caret(at)));
        let Some(mark) = self.doc.bookmarks.get(&id) else {
            return;
        };
        let (start, end) = (mark.start(), mark.end());
        if check {
            self.put_caret(end, here);
        } else {
            self.put_caret(start, Some(id));
        }
    }

    fn selected_inline_picture(&self) -> Option<(NodeId, usize)> {
        match self.selected_object()? {
            crate::ObjectRef::Inline { para, offset } => Some((para, offset)),
            _ => None,
        }
    }

    fn only_words(&self, para: NodeId, start: usize, end: usize) -> bool {
        let mut at = 0;
        let runs = self.doc.paragraph(para).map(|p| p.runs.as_slice());
        runs.unwrap_or_default().iter().all(|run| {
            let from = at;
            at += run.logical_len();
            at <= start
                || from >= end
                || matches!(
                    run.content,
                    InlineKind::Text(_) | InlineKind::Tab | InlineKind::SoftBreak
                )
        })
    }

    /// Takes a control away and leaves what is in it. A hint goes too.
    fn unwrap_control(&mut self, id: u32) {
        let id = self.section_of(id).unwrap_or(id);
        let Some((mark, control)) = control_of(&self.doc, id) else {
            return;
        };
        if control.keep {
            self.say("This control cannot be deleted; its properties allow it again");
            return;
        }
        let mut ops = vec![DocOp::RemoveBookmark { id }];
        if matches!(control.kind, ControlKind::Repeating { .. }) {
            let items = self.items_of(id).into_iter();
            ops.extend(items.map(|id| DocOp::RemoveBookmark { id }));
        }
        let empty = self.emptied(id);
        if empty && mark.start_para == mark.end_para {
            ops.push(DocOp::DeleteRange {
                para: mark.start_para,
                start: mark.start_offset,
                end: mark.end_offset,
            });
        }
        let sel = self.doc.selection;
        let after = if empty { caret(mark.start()) } else { sel };
        let tx = Transaction::new("Remove Content Control", ops).filling();
        self.commit_tx(tx.with_selections(sel, after));
    }

    /// Whether there is only a hint in a control, its own or that of the one item in it.
    fn emptied(&self, id: u32) -> bool {
        let empty = |id: u32| self.doc.control(id).is_some_and(|c| c.is_empty);
        empty(id) || matches!(self.items_of(id).as_slice(), [one] if empty(*one))
    }

    /// Deletes a control with everything in it.
    pub(crate) fn delete_control(&mut self, id: u32) {
        let Some((mark, control)) = control_of(&self.doc, id) else {
            return;
        };
        if control.kind == ControlKind::Item {
            self.remove_item(id);
            return;
        }
        if control.keep {
            self.say("This control cannot be deleted; its properties allow it again");
            return;
        }
        if control.fixed {
            self.say("The content of this control is locked");
            return;
        }
        let all = Selection {
            anchor: mark.start(),
            head: mark.end(),
        };
        let mut ids = self.doc.controls_in(id);
        if ids
            .iter()
            .any(|id| self.doc.control(*id).is_some_and(|c| c.keep))
        {
            self.say("There is a control in it that cannot be deleted");
            return;
        }
        ids.push(id);
        let mut ops: Vec<DocOp> = ids
            .into_iter()
            .map(|id| DocOp::RemoveBookmark { id })
            .collect();
        let (gone, para, offset) = self.delete_selection_ops(all);
        ops.extend(gone);
        let after = caret(DocPos::body(para, offset));
        let tx = Transaction::new("Delete Content Control", ops);
        self.commit_tx(tx.with_selections(self.doc.selection, after));
    }

    /// The selection for the clipboard. A control comes along if it is selected itself, and not if
    /// only the text in it is.
    pub(crate) fn copied_selection(&self) -> Option<kata_io::ClipboardBundle> {
        let sel = self.doc.selection;
        let same = |m: &BookmarkSpan| {
            let ends = (m.start(), m.end());
            let is = |a, b| same_place(ends.0, a) && same_place(ends.1, b);
            is(sel.anchor, sel.head) || is(sel.head, sel.anchor)
        };
        let marks = self.doc.controls().filter(|(m, _)| same(m));
        let left: Vec<u32> = marks.map(|(m, _)| m.id).collect();
        if left.is_empty() || sel.is_collapsed() || self.chosen_control().is_some() {
            return kata_io::ClipboardBundle::from_selection(&self.doc, sel);
        }
        let mut excerpt = self.doc.excerpt(sel.anchor, sel.head)?;
        excerpt.bookmarks.retain(|id, _| !left.contains(id));
        Some(kata_io::ClipboardBundle::from_excerpt(excerpt))
    }

    /// The formats of what is typed here. A check box has a font of its own that does not go on
    /// behind it.
    pub(crate) fn typing_props(&self, para: NodeId, offset: usize) -> RunProps {
        let Some(p) = self.doc.paragraph(para) else {
            return RunProps::default();
        };
        let mut props = p.run_props_at(offset);
        let here = DocPos::body(para, offset);
        let ends = |(m, c): &(&BookmarkSpan, &ContentControl)| {
            same_place(m.end(), here) && matches!(c.kind, ControlKind::CheckBox { .. })
        };
        if let Some((mark, _)) = self.doc.controls().find(ends)
            && mark.start_para == para
        {
            if mark.start_offset > 0 {
                return self.typing_props(para, mark.start_offset);
            }
            props.font = None;
        }
        props
    }

    // ----------------------------------------------------------------------- Repeating sections

    /// The repeating section that an item belongs to.
    pub(crate) fn section_of(&self, item: u32) -> Option<u32> {
        if self.doc.control(item)?.kind != ControlKind::Item {
            return None;
        }
        let mark = self.doc.bookmarks.get(&item)?;
        let all = self.doc.controls_at(mark.start());
        all.into_iter().find(|id| {
            let kind = self.doc.control(*id).map(|c| &c.kind);
            matches!(kind, Some(ControlKind::Repeating { .. }))
                && self.doc.controls_in(*id).contains(&item)
        })
    }

    /// The items of a repeating section, without those of sections inside of it.
    fn items_of(&self, section: u32) -> Vec<u32> {
        let inside = self.doc.controls_in(section).into_iter();
        inside
            .filter(|id| self.section_of(*id) == Some(section))
            .collect()
    }

    fn section_is_fixed(&self, section: Option<u32>) -> bool {
        let control = section.and_then(|id| self.doc.control(id));
        control.is_some_and(|c| {
            c.fixed
                || matches!(
                    c.kind,
                    ControlKind::Repeating {
                        fixed_count: true,
                        ..
                    }
                )
        })
    }

    /// Puts another copy of an item behind it, with its controls empty.
    pub(crate) fn repeat_item(&mut self, item: u32) {
        let section = self.section_of(item);
        if self.section_is_fixed(section) {
            self.say("The number of parts in this section cannot be changed");
            return;
        }
        let Some((ops, first)) = self.copy_item(item, section) else {
            self.say("This part of the document cannot be repeated");
            return;
        };
        let after = caret(DocPos::body(first, 0));
        let tx = Transaction::new("Add Item", ops).filling();
        self.commit_tx(tx.with_selections(self.doc.selection, after));
        // To the first control in it
        let inside = self.control_here().map(|id| self.doc.controls_in(id));
        if let Some(id) = inside.and_then(|ids| ids.first().copied())
            && let Some(mark) = self.doc.bookmarks.get(&id)
        {
            let start = mark.start();
            self.put_caret(start, Some(id));
        }
    }

    fn remove_item(&mut self, item: u32) {
        let section = self.section_of(item);
        let count = section.map_or(1, |s| self.items_of(s).len());
        if self.section_is_fixed(section) || count < 2 {
            self.say(if count < 2 {
                "A repeating section keeps at least one part"
            } else {
                "The number of parts in this section cannot be changed"
            });
            return;
        }
        let Some((mark, control)) = control_of(&self.doc, item) else {
            return;
        };
        let mut ids = self.doc.controls_in(item);
        ids.push(item);
        let mut ops: Vec<DocOp> = ids
            .into_iter()
            .map(|id| DocOp::RemoveBookmark { id })
            .collect();
        // The section must not end or start with something that goes away.
        let items = self.items_of(section.unwrap_or_default());
        let at = items.iter().position(|id| *id == item).unwrap_or(0);
        let next = items
            .get(at + 1)
            .or(at.checked_sub(1).and_then(|n| items.get(n)));
        let next = next.and_then(|id| self.doc.bookmarks.get(id));
        if let Some((next, outer)) = next.zip(section.and_then(|s| self.doc.bookmarks.get(&s))) {
            let mut outer = outer.clone();
            if at == 0 {
                (outer.start_para, outer.start_offset) = (next.start_para, next.start_offset);
            }
            if at + 1 == items.len() {
                (outer.end_para, outer.end_offset) = (next.end_para, next.end_offset);
            }
            ops.push(DocOp::UpsertBookmark { bookmark: outer });
        }
        let after = next.map_or(self.doc.selection, |m| caret(m.start()));
        let Some(gone) = self.remove_parts(mark, control.level) else {
            self.say("This part cannot be removed here");
            return;
        };
        ops.extend(gone);
        let tx = Transaction::new("Delete Item", ops).filling();
        self.commit_tx(tx.with_selections(self.doc.selection, after));
    }

    /// Changes that take away the blocks or rows that a mark is around.
    fn remove_parts(&self, mark: &BookmarkSpan, level: ControlLevel) -> Option<Vec<DocOp>> {
        let doc = &self.doc;
        let owned = |blocks: &[Block]| {
            let mut ids = Vec::new();
            doc.collect_paragraphs(blocks, &mut ids);
            ids
        };
        if level == ControlLevel::Rows {
            let (table, ..) = self.find_containing_table(mark.start_para)?;
            let mut new = doc.tables.get(&table)?.clone();
            let (first, last) = doc.rows_marked(&new, mark)?;
            let gone: Vec<Block> = new
                .rows
                .drain(first..=last)
                .flat_map(|r| r.cells)
                .flat_map(|c| c.blocks)
                .collect();
            if new.rows.is_empty() {
                return None;
            }
            return Some(vec![DocOp::ReplaceTable {
                table_id: table,
                table: new,
                upsert_paragraphs: Vec::new(),
                remove_paragraphs: owned(&gone),
            }]);
        }
        let (holder, first, last) = self.blocks_of_mark(mark)?;
        match holder {
            Holder::Section(section_idx) => {
                let blocks = doc.blocks_of(holder);
                Some(
                    (first..=last)
                        .rev()
                        .map(|block_idx| match blocks[block_idx] {
                            Block::Paragraph(_) => DocOp::DeleteParagraph {
                                section_idx,
                                block_idx,
                            },
                            Block::Table(_) => DocOp::DeleteTable {
                                section_idx,
                                block_idx,
                            },
                        })
                        .collect(),
                )
            }
            Holder::Cell { table, row, cell } => {
                let mut new = doc.tables.get(&table)?.clone();
                let blocks = &mut new.rows.get_mut(row)?.cells.get_mut(cell)?.blocks;
                let gone: Vec<Block> = blocks.drain(first..=last).collect();
                Some(vec![DocOp::ReplaceTable {
                    table_id: table,
                    table: new,
                    upsert_paragraphs: Vec::new(),
                    remove_paragraphs: owned(&gone),
                }])
            }
            _ => None,
        }
    }

    /// Where the blocks are that a mark is around.
    pub(crate) fn blocks_of_mark(&self, mark: &BookmarkSpan) -> Option<(Holder, usize, usize)> {
        let mut block = Block::Paragraph(mark.start_para);
        loop {
            let (holder, _) = self.doc.holder_of(block)?;
            let blocks = self.doc.blocks_of(holder);
            if let Some((first, last)) = self.doc.blocks_marked(blocks, mark) {
                return Some((holder, first, last));
            }
            let Holder::Cell { table, .. } = holder else {
                return None;
            };
            block = Block::Table(table);
        }
    }

    // ------------------------------------------------------------------------------ On the page

    /// Where a control is on the pages.
    pub(crate) fn control_rects(&self, mark: &BookmarkSpan) -> Vec<(usize, RectTwip)> {
        let (from, to) = (
            (mark.start_para, mark.start_offset),
            (mark.end_para, mark.end_offset),
        );
        let mut rects = if mark.is_blank() {
            Vec::new()
        } else {
            self.span_rects(from, to)
        };
        if rects.is_empty() {
            let place = self.caret_place(mark.start());
            rects.extend(place.map(|(page, r)| {
                (
                    page,
                    RectTwip {
                        width: Twip(120),
                        ..r
                    },
                )
            }));
        }
        let level = mark.control().map(|c| c.level).unwrap_or_default();
        if level == ControlLevel::Text && mark.start_para == mark.end_para {
            return rects;
        }
        // One frame on each page
        let mut out: Vec<(usize, RectTwip)> = Vec::new();
        for (page, rect) in rects {
            match out.last_mut() {
                Some((last, all)) if *last == page => *all = all.union(rect),
                _ => out.push((page, rect)),
            }
        }
        out
    }

    /// The controls that show, with their places. Those in headers show while one edits them.
    pub(crate) fn shown_controls(&self) -> Vec<(u32, Vec<(usize, RectTwip)>)> {
        if !self.has_controls() || self.doc.settings.is_final {
            return Vec::new();
        }
        let margin = self.editing_header_footer;
        self.doc
            .controls()
            .filter(|(m, _)| self.is_margin_text(m.start_para) == margin)
            .map(|(m, _)| (m.id, self.control_rects(m)))
            .collect()
    }

    pub(crate) fn draw_controls(
        &self,
        paint: &mut Paint<'_>,
        shown: &[(u32, Vec<(usize, RectTwip)>)],
        page: &LayoutPage,
        (px, py): (f32, f32),
    ) {
        if shown.is_empty() {
            return;
        }
        let dpi = self.effective_dpi();
        let here = self.control_here();
        let pal = paint.pal;
        for (id, rects) in shown {
            let Some((mark, control)) = control_of(&self.doc, *id) else {
                continue;
            };
            let to_px = |r: &RectTwip| {
                UiRect::new(
                    px + r.x.to_px_f32(dpi) - 2.0,
                    py + r.y.to_px_f32(dpi) - 1.0,
                    r.width.to_px_f32(dpi) + 4.0,
                    r.height.to_px_f32(dpi) + 2.0,
                )
            };
            let on_page: Vec<UiRect> = rects
                .iter()
                .filter(|r| r.0 == page.page_index)
                .map(|r| to_px(&r.1))
                .collect();
            let (Some(first), Some(last)) = (on_page.first(), on_page.last()) else {
                continue;
            };
            let innermost = here == Some(*id);
            let active = innermost || here.is_some_and(|h| self.doc.controls_in(*id).contains(&h));
            let color = control.color.unwrap_or(pal.accent);
            let hidden = control.look == ControlLook::Hidden && !self.design_mode;
            let faint = Color::rgba(color.r, color.g, color.b, 34);
            let over = on_page.iter().any(|r| paint.over(*r));
            for r in &on_page {
                if hidden {
                    break;
                }
                if innermost && control.is_empty || over && !active {
                    paint.fill(*r, 2.0, faint);
                }
                if active && (control.look == ControlLook::Box || innermost) {
                    paint.outline(*r, 3.0, 1.0, color);
                }
            }
            if self.design_mode || control.look == ControlLook::Tags {
                draw_tag(paint, *first, control, color, true);
                draw_tag(paint, *last, control, color, false);
            }
            // What is in it can be chosen by a click.
            let starts_here = rects.first().is_some_and(|r| r.0 == page.page_index);
            let ends_here = rects.last().is_some_and(|r| r.0 == page.page_index);
            match control.kind {
                ControlKind::CheckBox { .. } if !self.design_mode && !control.fixed => {
                    let action = WidgetAction::Control(ControlAction::Toggle(*id));
                    paint.hit(*first, action, "Click to check or clear the box");
                }
                ControlKind::Picture if control.is_empty && !self.design_mode => {
                    let action = WidgetAction::Control(ControlAction::Open(*id));
                    paint.hit(*first, action, "Click to choose a picture");
                }
                _ => {}
            }
            if innermost && starts_here && !hidden {
                draw_handle(paint, *first, mark, control, color);
            }
            let offers = matches!(
                control.kind,
                ControlKind::ComboBox(_)
                    | ControlKind::DropDown(_)
                    | ControlKind::Date { .. }
                    | ControlKind::Blocks { .. }
                    | ControlKind::Picture
            );
            if innermost && ends_here && offers && !control.fixed {
                let button = UiRect::new(last.x + last.w, last.y, 17.0, last.h.min(26.0));
                paint.fill(button, 2.0, pal.ribbon_card_bg);
                if paint.over(button) {
                    paint.fill(button, 2.0, pal.hover_bg);
                }
                paint.outline(button, 2.0, 1.0, color);
                let center = (button.x + 8.5, button.y + button.h * 0.5);
                paint.arrow(center, (0.0, 1.0), 4.5, pal.text);
                let action = WidgetAction::Control(ControlAction::Open(*id));
                paint.hit(button, action, "Choose what goes here (Alt+Down)");
            }
            if active
                && ends_here
                && control.kind == ControlKind::Item
                && !self.section_is_fixed(self.section_of(*id))
            {
                let button = UiRect::new(last.x + last.w + 3.0, last.y + last.h - 17.0, 17.0, 17.0);
                paint.fill(button, 3.0, pal.ribbon_card_bg);
                if paint.over(button) {
                    paint.fill(button, 3.0, pal.hover_bg);
                }
                paint.outline(button, 3.0, 1.0, color);
                let (x, y) = (button.x + 8.5, button.y + 8.5);
                paint.line((x - 4.0, y), (x + 4.0, y), 1.5, pal.text);
                paint.line((x, y - 4.0), (x, y + 4.0), 1.5, pal.text);
                let action = WidgetAction::Control(ControlAction::Repeat(*id));
                paint.hit(button, action, "Add another part like this one below it");
            }
        }
    }

    pub(crate) fn draw_control_menu(&self, paint: &mut Paint<'_>) {
        let Some(menu) = self.control_menu else {
            return;
        };
        let Some(control) = self.doc.control(menu.id) else {
            return;
        };
        let view = (self.viewport_width as f32, self.viewport_height as f32);
        let shell = |paint: &mut Paint<'_>, w: f32, h: f32| {
            let x = menu.place.0.min(view.0 - w - 8.0).max(4.0);
            // Above the control if there is no room below it
            let y = if menu.place.1 + h > view.1 - 30.0 {
                (menu.place.1 - h - 36.0).max(4.0)
            } else {
                menu.place.1
            };
            let r = UiRect::new(x, y, w, h);
            let shadow = UiRect::new(x + 2.0, y + 4.0, w, h);
            paint.fill(shadow, 6.0, paint.pal.ribbon_card_shadow);
            paint.fill(r, 6.0, paint.pal.ribbon_card_bg);
            paint.outline(r, 6.0, 1.0, paint.pal.border);
            paint.hit(r, WidgetAction::Noop, "");
            r
        };
        if matches!(control.kind, ControlKind::Date { .. }) {
            let r = shell(paint, DAY * 7.0 + 20.0, DAY * 7.0 + 74.0);
            draw_calendar(paint, r, menu.day);
            return;
        }
        let entries = self.control_entries();
        if entries.is_empty() {
            let r = shell(paint, 300.0, 40.0);
            let text = "Quick Parts has nothing for this control yet";
            let muted = paint.pal.text_muted;
            let inner = UiRect::new(r.x + 12.0, r.y, r.w - 24.0, r.h);
            paint.write_in(inner, false, muted, text);
            return;
        }
        let widest = entries.iter().map(|e| paint.width(e, 12.0, false));
        let w = widest.fold(140.0_f32, f32::max).min(420.0) + 34.0;
        let shown = entries.len().min(ROWS);
        let r = shell(paint, w, shown as f32 * ROW + 8.0);
        let start = self.popup_start();
        for (n, name) in entries.iter().enumerate().skip(start).take(shown) {
            let y = r.y + 4.0 + (n - start) as f32 * ROW;
            let row = UiRect::new(r.x + 4.0, y, r.w - 14.0, ROW);
            if paint.over(row) || n == menu.at {
                let color = if paint.over(row) {
                    paint.pal.hover_bg
                } else {
                    paint.pal.active_bg
                };
                paint.fill(row, 4.0, color);
            }
            let inner = UiRect::new(row.x + 8.0, row.y, row.w - 12.0, row.h);
            let color = paint.pal.text;
            paint.write_in(inner, false, color, name);
            let action = WidgetAction::Control(ControlAction::Choose(n));
            paint.hit(row, action, "");
        }
        if entries.len() > shown {
            let list = PopupList {
                total: entries.len(),
                shown,
            };
            let track = UiRect::new(r.x + r.w - 9.0, r.y + 4.0, 6.0, r.h - 8.0);
            let pal: WordPalette = paint.pal;
            draw_scroll_mark(paint.cmds, track, list, start, pal);
        }
    }
}

/// The day before or after another one.
fn day_beside(day: Moment, next: bool) -> Moment {
    let days = kata_model::days_in_month(day.year, day.month);
    if next && day.day < days {
        Moment {
            day: day.day + 1,
            ..day
        }
    } else if next {
        Moment {
            day: 1,
            ..Moment { day: 1, ..day }.plus_months(1)
        }
    } else if day.day > 1 {
        Moment {
            day: day.day - 1,
            ..day
        }
    } else {
        let before = day.plus_months(-1);
        Moment {
            day: kata_model::days_in_month(before.year, before.month),
            ..before
        }
    }
}

fn draw_calendar(paint: &mut Paint<'_>, r: UiRect, chosen: Moment) {
    let pal = paint.pal;
    let title = chosen.show("MMMM yyyy");
    let wide = paint.width(&title, 12.5, true);
    paint.write(
        (r.x + (r.w - wide) * 0.5, r.y + 24.0),
        12.5,
        true,
        pal.text,
        &title,
    );
    for (step, x) in [(-1, r.x + 10.0), (1, r.x + r.w - 36.0)] {
        let button = UiRect::new(x, r.y + 7.0, 26.0, 26.0);
        let action = WidgetAction::Control(ControlAction::Turn(step));
        let tip = if step < 0 {
            "Previous month"
        } else {
            "Next month"
        };
        let color = paint.icon_button(button, tip, Some(action));
        let center = (button.x + 13.0, button.y + 13.0);
        paint.arrow(center, (step as f32, 0.0), 5.0, color);
    }
    let left = r.x + 10.0;
    for (n, name) in ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"]
        .iter()
        .enumerate()
    {
        let wide = paint.width(name, 11.0, false);
        let x = left + n as f32 * DAY + (DAY - wide) * 0.5;
        paint.write((x, r.y + 52.0), 11.0, false, pal.text_muted, name);
    }
    let today = crate::commands::this_moment();
    let first = Moment { day: 1, ..chosen };
    let mut day = first;
    for _ in 0..first.weekday() {
        day = day_beside(day, false);
    }
    for n in 0..42 {
        let (x, y) = (
            left + (n % 7) as f32 * DAY,
            r.y + 60.0 + (n / 7) as f32 * DAY,
        );
        let cell = UiRect::new(x + 1.0, y + 1.0, DAY - 2.0, DAY - 2.0);
        let is_today = (day.year, day.month, day.day) == (today.year, today.month, today.day);
        let color = if day == chosen {
            paint.fill(cell, 4.0, pal.accent);
            Color::WHITE
        } else {
            if paint.over(cell) {
                paint.fill(cell, 4.0, pal.hover_bg);
            }
            if day.month == chosen.month {
                pal.text
            } else {
                pal.text_muted
            }
        };
        if is_today {
            paint.outline(cell, 4.0, 1.0, pal.accent);
        }
        let number = day.day.to_string();
        let wide = paint.width(&number, 12.0, false);
        paint.write(
            (x + (DAY - wide) * 0.5, y + 19.5),
            12.0,
            false,
            color,
            &number,
        );
        paint.hit(cell, WidgetAction::Control(ControlAction::Day(day)), "");
        day = day_beside(day, true);
    }
    let button = UiRect::new(r.x + r.w * 0.5 - 45.0, r.y + r.h - 32.0, 90.0, 25.0);
    let now = Moment::day(today.year, today.month, today.day).unwrap_or(today);
    let action = WidgetAction::Control(ControlAction::Day(now));
    paint.button(button, "Today", false, Some(action));
}

/// The name of a control above its start. A click selects it.
fn draw_handle(
    paint: &mut Paint<'_>,
    first: UiRect,
    mark: &BookmarkSpan,
    control: &ContentControl,
    color: Color,
) {
    let pal = paint.pal;
    let title = paint.fitted(&control.title, 220.0, 11.0, false);
    let wide = if title.is_empty() {
        24.0
    } else {
        paint.width(&title, 11.0, false) + 14.0
    };
    let r = if title.is_empty() {
        // Above the line, where it covers nothing of the text in front
        UiRect::new(first.x, first.y - 11.0, wide, 11.0)
    } else {
        UiRect::new(first.x, first.y - 17.0, wide, 17.0)
    };
    paint.fill(r, 2.0, pal.ribbon_card_bg);
    if paint.over(r) {
        paint.fill(r, 2.0, pal.hover_bg);
    }
    paint.outline(r, 2.0, 1.0, color);
    if title.is_empty() {
        for n in 0..6 {
            let x = r.x + 6.5 + (n % 3) as f32 * 4.0;
            let y = r.y + 2.8 + (n / 3) as f32 * 3.6;
            paint.fill(UiRect::new(x, y, 1.8, 1.8), 0.0, pal.text_muted);
        }
    } else {
        paint.write((r.x + 7.0, r.y + 12.5), 11.0, false, pal.text, &title);
    }
    let action = WidgetAction::Control(ControlAction::Take(mark.id));
    paint.hit(r, action, "Select this control with everything in it");
}

/// A flag with the name of the control at its start or its end.
fn draw_tag(paint: &mut Paint<'_>, r: UiRect, control: &ContentControl, color: Color, start: bool) {
    let name = if control.tag.is_empty() {
        control.caption()
    } else {
        &control.tag
    };
    let name = paint.fitted(name, 90.0, 9.0, false);
    let wide = paint.width(&name, 9.0, false) + 8.0;
    let x = if start { r.x } else { r.x + r.w };
    paint.line((x, r.y - 9.0), (x, r.y + r.h), 1.6, color);
    let flag = if start {
        UiRect::new(x, r.y - 11.0, wide, 11.0)
    } else {
        UiRect::new(x - wide, r.y + r.h, wide, 11.0)
    };
    paint.fill(flag, 2.0, color);
    paint.write(
        (flag.x + 4.0, flag.y + 8.5),
        9.0,
        false,
        Color::WHITE,
        &name,
    );
}
