//! The panes that list tracked changes and problems, and the bar above a protected document.

use kata_model::{Change, ChangePart, ChangeShown, Editing, RevisionKind, RunRevision};

use crate::commands::WordCommand;
use crate::controller::AppController;
use crate::forms::FormKind;
use crate::paint::Paint;
use crate::popups::{PopupList, draw_scroll_mark};
use crate::side_panes::{PaneAction, SidePane};
use crate::widgets::{UiRect, WidgetAction};

pub(crate) const TOP: f32 = 78.0;
pub(crate) const BOTTOM: f32 = 14.0;
pub(crate) const ROW: f32 = 74.0;
pub(crate) const BAR_H: f32 = 30.0;

/// What the pane for problems looks for.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CheckKind {
    Accessibility,
    Compatibility,
}

/// One entry of a pane.
struct Row {
    mark: Option<kata_primitives::Color>,
    heading: String,
    text: String,
    /// Accept and reject
    settles: bool,
}

fn act(action: PaneAction) -> WidgetAction {
    WidgetAction::Pane(Box::new(action))
}

pub(crate) fn as_revision(change: &Change) -> RunRevision {
    RunRevision::new(change.kind, change.meta.clone())
}

impl AppController {
    /// The changes that are not hidden, in the order of the text.
    pub(crate) fn shown_changes(&self) -> Vec<Change> {
        let mut changes = self.doc.changes();
        changes.retain(|c| self.doc.change_view.shows(c.kind, &c.meta.author));
        changes
    }

    /// The words of a change, for lists.
    fn change_text(&self, change: &Change) -> String {
        let mut out = String::new();
        for part in &change.parts {
            match *part {
                ChangePart::Text { para, start, end } => {
                    let text = self
                        .doc
                        .paragraph(para)
                        .map(kata_model::Paragraph::plain_text);
                    let text = text.as_deref().and_then(|t| t.get(start..end));
                    // Pictures and the like are no letters.
                    out.extend(text.unwrap_or("").chars().map(|c| match c {
                        '\u{FFFC}' => '\u{25A3}',
                        c if c.is_control() => ' ',
                        c => c,
                    }));
                }
                ChangePart::Mark(_) => out.push('\u{b6}'),
                ChangePart::Format(_) => out.push_str("Paragraph format"),
                ChangePart::Row { .. } => {
                    if !out.ends_with("Table row ") {
                        out.push_str("Table row ");
                    }
                }
                ChangePart::Object(id) => out.push_str(&self.object_name(id)),
            }
            if out.len() > 160 {
                break;
            }
        }
        out
    }

    fn pane_rows(&self, pane: SidePane) -> Vec<Row> {
        match pane {
            SidePane::Changes => {
                let changes = self.shown_changes();
                let row = |c: &Change| Row {
                    mark: Some(self.doc.change_view.color_of(&c.meta.author)),
                    heading: format!(
                        "{} \u{b7} {}",
                        c.meta.author,
                        match c.kind {
                            RevisionKind::Insert => "Inserted",
                            RevisionKind::Delete => "Deleted",
                            RevisionKind::FormatChange => "Formatted",
                        }
                    ),
                    text: self.change_text(c),
                    settles: true,
                };
                changes.iter().map(row).collect()
            }
            SidePane::Checks(CheckKind::Accessibility) => {
                let issues = crate::commands::accessibility_issues(&self.doc).into_iter();
                let row = |(n, i): (usize, crate::commands::Issue)| Row {
                    mark: None,
                    heading: format!("Problem {}", n + 1),
                    text: i.text,
                    settles: false,
                };
                issues.enumerate().map(row).collect()
            }
            SidePane::Checks(CheckKind::Compatibility) => {
                let issues = crate::commands::compatibility_issues(&self.doc).into_iter();
                let row = |(title, text): (&str, String)| Row {
                    mark: None,
                    heading: title.to_string(),
                    text,
                    settles: false,
                };
                issues.map(row).collect()
            }
            _ => Vec::new(),
        }
    }

    pub(crate) fn review_pane_list(&self, pane: SidePane, height: f32) -> PopupList {
        PopupList {
            total: self.pane_rows(pane).len(),
            shown: (((height - TOP - BOTTOM) / ROW) as usize).max(1),
        }
    }

    pub(crate) fn go_to_pane_row(&mut self, n: usize) {
        match self.side_pane {
            Some(SidePane::Changes) => {
                if let Some(change) = self.shown_changes().get(n).cloned() {
                    self.go_to_change(&change, false);
                }
            }
            Some(SidePane::Checks(CheckKind::Accessibility)) => {
                let issues = crate::commands::accessibility_issues(&self.doc);
                if let Some(issue) = issues.get(n) {
                    self.go_to(issue.place);
                    self.say(issue.text.clone());
                }
            }
            _ => {}
        }
    }

    pub(crate) fn settle_pane_row(&mut self, n: usize, accept: bool) {
        if let Some(change) = self.shown_changes().get(n).cloned() {
            self.settle_changes(&[change], accept, false);
            let left = self.shown_changes().len();
            self.pane_scroll = self.pane_scroll.min(left.saturating_sub(1));
        }
    }

    /// What the bar above the document says, and the button on it.
    pub(crate) fn notice_bar(&self) -> Option<(&'static str, &'static str, WidgetAction)> {
        let word = |command| WidgetAction::Word(command);
        if let Some(text) = self.signature_notice() {
            let form = WordCommand::Form(FormKind::Signatures);
            return Some((text, "View Signatures...", word(form)));
        }
        if self.doc.settings.is_final {
            let text = "Marked as final: the author does not want this document to be changed.";
            return Some((text, "Edit Anyway", word(WordCommand::MarkFinal)));
        }
        if self.read_only_file {
            let text = "Opened as read-only, as the author asks for. Changes need a new file name.";
            return Some((text, "Edit Anyway", word(WordCommand::EditAnyway)));
        }
        let text = match self.doc.editing() {
            Editing::Anything => return None,
            Editing::TrackedChanges => "Protected: all changes are tracked.",
            Editing::Comments => "Protected: only comments may be added.",
            Editing::Forms => "Protected: only forms may be filled in.",
            Editing::Nothing => "Protected: this document may only be viewed.",
        };
        let form = WordCommand::Form(FormKind::RestrictEditing);
        Some((text, "Restrict Editing...", word(form)))
    }
}

pub(crate) fn draw_notice_bar(paint: &mut Paint<'_>, ctrl: &AppController, canvas: UiRect) {
    let Some((text, label, action)) = ctrl.notice_bar() else {
        return;
    };
    let pal = paint.pal;
    let r = UiRect::new(canvas.x, canvas.y, canvas.w, BAR_H);
    paint.fill(r, 0.0, pal.find_match_bg);
    paint.fill(r, 0.0, pal.panel_bg);
    paint.fill(UiRect::new(r.x, r.y, 5.0, r.h), 0.0, pal.accent);
    paint.line((r.x, r.y + r.h), (r.x + r.w, r.y + r.h), 1.0, pal.border);
    paint.hit(r, WidgetAction::Noop, "");
    let room = r.w - 190.0;
    let text = paint.fitted(text, room, 12.0, false);
    paint.write((r.x + 16.0, r.y + 19.5), 12.0, false, pal.text, &text);
    let button = UiRect::new(r.x + r.w - 156.0, r.y + 4.0, 144.0, 22.0);
    paint.button(button, label, false, Some(action));
}

pub(crate) fn draw_review_pane(
    paint: &mut Paint<'_>,
    ctrl: &AppController,
    pane: UiRect,
    which: SidePane,
) {
    let pal = paint.pal;
    let muted = pal.text_muted;
    let rows = ctrl.pane_rows(which);
    let list = ctrl.review_pane_list(which, pane.h);
    let start = ctrl.pane_scroll.min(list.last_start());
    let left = pane.x + 10.0;
    let room = pane.w - 24.0;
    let summary = match (which, rows.len()) {
        (SidePane::Changes, 0) => "There are no tracked changes.".to_string(),
        (SidePane::Changes, n) => {
            let count = |kind| {
                let all = ctrl.shown_changes().into_iter();
                all.filter(|c| c.kind == kind).count()
            };
            format!(
                "{n} change{}: {} inserted, {} deleted, {} formatted",
                if n == 1 { "" } else { "s" },
                count(RevisionKind::Insert),
                count(RevisionKind::Delete),
                count(RevisionKind::FormatChange)
            )
        }
        (SidePane::Checks(CheckKind::Accessibility), 0) => {
            "No problems found. People with disabilities should be able to read this document."
                .to_string()
        }
        (SidePane::Checks(CheckKind::Accessibility), n) => {
            let are = if n == 1 { " is" } else { "s are" };
            format!("{n} place{are} hard to use for some people. Click one to go there.")
        }
        (_, 0) => "Nothing in this document is unknown to older versions of Word.".to_string(),
        (_, n) => format!("{n} features that older versions of Word do not know:"),
    };
    paint.write_lines((left + 4.0, pane.y + 48.0), room - 4.0, muted, &summary);
    let mut y = pane.y + TOP;
    for (n, row) in rows.iter().enumerate().skip(start).take(list.shown) {
        let r = UiRect::new(left, y, room, ROW - 6.0);
        let fill = if paint.over(r) {
            pal.hover_bg
        } else {
            pal.ribbon_card_bg
        };
        paint.fill(r, 4.0, fill);
        paint.outline(r, 4.0, 1.0, pal.divider);
        if let Some(color) = row.mark {
            paint.fill(UiRect::new(r.x, r.y, 4.0, r.h), 2.0, color);
        }
        let wide = r.w - if row.settles { 72.0 } else { 18.0 };
        let heading = paint.fitted(&row.heading, wide, 11.0, true);
        paint.write((r.x + 12.0, r.y + 18.0), 11.0, true, pal.text, &heading);
        for (k, line) in two_lines(paint, &row.text, r.w - 22.0).iter().enumerate() {
            let at = (r.x + 12.0, r.y + 36.0 + 16.0 * k as f32);
            paint.write(at, 11.5, false, pal.text, line);
        }
        paint.hit(r, act(PaneAction::GoToRow(n)), "Click to go there");
        if row.settles {
            for (k, (sign, tip, accept)) in [("\u{2713}", "Accept", true), ("x", "Reject", false)]
                .into_iter()
                .enumerate()
            {
                let b = UiRect::new(r.x + r.w - 54.0 + 26.0 * k as f32, r.y + 5.0, 22.0, 20.0);
                let action = act(PaneAction::SettleRow(n, accept));
                paint.icon_button(b, tip, Some(action));
                paint.write((b.x + 6.5, b.y + 14.5), 12.0, true, muted, sign);
            }
        }
        y += ROW;
    }
    let height = ROW * list.shown as f32;
    let track = UiRect::new(pane.x + pane.w - 9.0, pane.y + TOP, 6.0, height);
    draw_scroll_mark(paint.cmds, track, list, start, pal);
}

/// Breaks a text into at most two lines.
fn two_lines(paint: &Paint<'_>, text: &str, room: f32) -> Vec<String> {
    let mut first = String::new();
    let mut words = text.split_whitespace().peekable();
    while let Some(word) = words.peek() {
        let longer = if first.is_empty() {
            (*word).to_string()
        } else {
            format!("{first} {word}")
        };
        if !first.is_empty() && paint.width(&longer, 11.5, false) > room {
            break;
        }
        first = longer;
        words.next();
    }
    let rest: Vec<&str> = words.collect();
    let mut out = vec![paint.fitted(&first, room, 11.5, false)];
    if !rest.is_empty() {
        out.push(paint.fitted(&rest.join(" "), room, 11.5, false));
    }
    out
}

/// Whether a change is marked on the screen now.
pub(crate) fn is_marked(ctrl: &AppController, change: &Change) -> bool {
    ctrl.doc.change_shown(&as_revision(change)) == ChangeShown::Marked
}
