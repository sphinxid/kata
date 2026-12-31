//! The pane that leads through a mail merge step by step.

use kata_model::MergeKind;

use crate::commands::WordCommand as C;
use crate::controller::AppController;
use crate::forms::FormKind;
use crate::mailing::{MailCommand as M, Step, mail};
use crate::paint::Paint;
use crate::side_panes::{PaneAction, act};
use crate::widgets::{BackstageSection, UiRect, WidgetAction};

const STEPS: [&str; 6] = [
    "Select document type",
    "Select starting document",
    "Select recipients",
    "Write your document",
    "Preview your document",
    "Complete the merge",
];

enum Line {
    Head(&'static str),
    Note(String),
    /// One of several choices
    Choice(&'static str, bool, C),
    Link(&'static str, WidgetAction),
    /// The arrows for going from one recipient to the next
    Records(String),
}

impl AppController {
    fn merge_kind(&self) -> Option<MergeKind> {
        self.doc.settings.merge.as_ref().map(|m| m.kind)
    }

    pub(crate) fn go_to_merge_step(&mut self, step: usize) {
        let step = step.min(STEPS.len() - 1);
        self.mail.step = step;
        // The preview belongs to the last two steps.
        let shows = step >= 4 && self.load_recipients().is_ok() && !self.recipients().is_empty();
        if shows && !self.mail.preview {
            self.go_to_recipient(self.mail.at);
        } else if !shows && self.mail.preview {
            self.mail.preview = false;
            self.relayout();
        }
    }

    /// Leaves out the recipient that the preview shows.
    pub(crate) fn exclude_recipient(&mut self) {
        let Some(row) = self.recipients().get(self.mail.at).copied() else {
            self.say("Nobody on the list takes part");
            return;
        };
        self.edit_merge("Exclude Recipient", |how| how.left_out.push(row));
        self.mail.at = self.mail.at.min(self.recipients().len().saturating_sub(1));
        self.relayout();
        self.say("This recipient is left out. Edit Recipient List brings them back");
    }

    fn merge_lines(&self) -> Vec<Line> {
        let kind = self.merge_kind();
        let form = |kind| WidgetAction::Word(C::Form(kind));
        let post = |command| WidgetAction::Word(mail(command));
        match self.mail.step {
            0 => {
                let choice =
                    |name, of| Line::Choice(name, kind == Some(of), mail(M::Start(Some(of))));
                let about = match kind {
                    None => {
                        "Choose what you want to make. Each recipient on a list gets their own."
                    }
                    Some(MergeKind::Letters) => "Letters: each person gets a letter of their own.",
                    Some(MergeKind::Email) => {
                        "E-mail messages: each person gets a message of their own."
                    }
                    Some(MergeKind::Envelopes) => {
                        "Envelopes: prints an address on an envelope for each person."
                    }
                    Some(MergeKind::Labels) => "Labels: prints addresses on sheets of labels.",
                    Some(MergeKind::Directory) => {
                        "Directory: one document with a list of all people."
                    }
                };
                vec![
                    Line::Head("What do you want to make?"),
                    choice("Letters", MergeKind::Letters),
                    choice("E-mail messages", MergeKind::Email),
                    choice("Envelopes", MergeKind::Envelopes),
                    choice("Labels", MergeKind::Labels),
                    choice("Directory", MergeKind::Directory),
                    Line::Note(about.into()),
                ]
            }
            1 => {
                let mut out = vec![
                    Line::Head("The document to start from"),
                    Line::Note(
                        "The open document is used. Write on in it, or take another one:".into(),
                    ),
                    Line::Link("Open another document...", WidgetAction::FileOpenDialog),
                    Line::Link(
                        "Start from a template...",
                        WidgetAction::OpenBackstage(BackstageSection::New),
                    ),
                ];
                match kind {
                    Some(MergeKind::Labels) => {
                        out.push(Line::Link("Label options...", form(FormKind::LabelOptions)));
                    }
                    Some(MergeKind::Envelopes) => {
                        let options = form(FormKind::EnvelopeOptions);
                        out.push(Line::Link("Envelope options...", options));
                    }
                    _ => {}
                }
                out
            }
            2 => {
                let how = self.merge_settings();
                let now = if how.source.is_empty() {
                    "No list is chosen yet.".to_string()
                } else {
                    let name = crate::files::short_name(std::path::Path::new(&how.source));
                    let count = self.recipients().len();
                    format!("Now: {name}, {count} recipient(s) take part.")
                };
                vec![
                    Line::Head("The people to write to"),
                    Line::Note(now),
                    Line::Link("Use an existing list...", post(M::UseList)),
                    Line::Link("Outlook contacts...", form(FormKind::Contacts)),
                    Line::Link("Type a new list...", form(FormKind::NewList)),
                    Line::Link("Edit recipient list...", post(M::EditRecipients)),
                ]
            }
            3 => {
                let mut out = vec![
                    Line::Head("Write your document"),
                    Line::Note(
                        "Write the text that is the same for all. Put the cursor where something of the recipient goes and choose:"
                            .into(),
                    ),
                    Line::Link("Address block...", form(FormKind::AddressBlock)),
                    Line::Link("Greeting line...", form(FormKind::Greeting)),
                    Line::Link("More items...", form(FormKind::MergeField)),
                    Line::Link("Match fields...", form(FormKind::MatchFields)),
                ];
                if kind == Some(MergeKind::Labels) {
                    out.push(Line::Note(
                        "Set up the first label, then make all like it:".into(),
                    ));
                    out.push(Line::Link("Update all labels", post(M::UpdateLabels)));
                }
                out
            }
            4 => {
                let count = self.recipients().len();
                let place = if count == 0 {
                    "No recipients".to_string()
                } else {
                    format!("{} of {count}", self.mail.at + 1)
                };
                vec![
                    Line::Head("Preview for each recipient"),
                    Line::Records(place),
                    Line::Link("Find a recipient...", form(FormKind::FindRecipient)),
                    Line::Link("Edit recipient list...", post(M::EditRecipients)),
                    Line::Link("Exclude this recipient", post(M::Exclude)),
                    Line::Link("Check for errors", form(FormKind::CheckMerge)),
                ]
            }
            _ => {
                let finish = |print| form(FormKind::FinishMerge { print });
                let mut out = vec![Line::Head("Complete the merge")];
                if kind == Some(MergeKind::Email) {
                    out.push(Line::Note("Kata is ready to make your messages.".into()));
                    out.push(Line::Link(
                        "Send e-mail messages...",
                        form(FormKind::MergeEmail),
                    ));
                } else {
                    out.push(Line::Note("Kata is ready to make your documents.".into()));
                    out.push(Line::Link("Print...", finish(true)));
                }
                out.push(Line::Link("Edit individual documents...", finish(false)));
                out
            }
        }
    }
}

pub(crate) fn draw_merge_steps(paint: &mut Paint<'_>, ctrl: &AppController, pane: UiRect) {
    let pal = paint.pal;
    let (left, room) = (pane.x + 14.0, pane.w - 28.0);
    let mut y = pane.y + 52.0;
    for line in ctrl.merge_lines() {
        match line {
            Line::Head(text) => {
                paint.write((left, y), 12.5, true, pal.text, text);
                y += 20.0;
            }
            Line::Note(text) => y = paint.write_lines((left, y), room, pal.text_muted, &text) + 6.0,
            Line::Choice(name, on, command) => {
                let row = UiRect::new(left - 4.0, y - 12.0, room + 8.0, 28.0);
                if on {
                    paint.fill(row, 4.0, pal.active_bg);
                } else if paint.over(row) {
                    paint.fill(row, 4.0, pal.hover_bg);
                }
                let circle = UiRect::new(left + 2.0, y - 5.0, 14.0, 14.0);
                paint.outline(circle, 7.0, 1.25, if on { pal.accent } else { pal.border });
                if on {
                    paint.fill(UiRect::new(left + 5.5, y - 1.5, 7.0, 7.0), 3.5, pal.accent);
                }
                paint.write((left + 24.0, y + 6.0), 12.0, on, pal.text, name);
                paint.hit(row, WidgetAction::Word(command), "");
                y += 30.0;
            }
            Line::Link(name, action) => {
                let row = UiRect::new(left, y - 10.0, room, 26.0);
                paint.button(row, name, false, Some(action));
                y += 32.0;
            }
            Line::Records(place) => {
                let row = UiRect::new(left, y - 10.0, room, 26.0);
                let arrow = |x| UiRect::new(x, row.y, 34.0, row.h);
                for (at, name, step) in [
                    (row.x, "<", Step::Back),
                    (row.x + row.w - 34.0, ">", Step::Next),
                ] {
                    let action = WidgetAction::Word(mail(M::Go(step)));
                    paint.button(arrow(at), name, false, Some(action));
                }
                let wide = paint.width(&place, 12.0, true);
                let at = (row.x + (row.w - wide) / 2.0, row.y + 17.5);
                paint.write(at, 12.0, true, pal.text, &place);
                y += 34.0;
            }
        }
    }

    // The way through the steps stays at the bottom.
    let step = ctrl.mail.step;
    let mut y = (pane.y + pane.h - 104.0).max(y + 4.0);
    paint.line((left, y - 12.0), (left + room, y - 12.0), 1.0, pal.divider);
    let place = format!("Step {} of {}: {}", step + 1, STEPS.len(), STEPS[step]);
    let place = paint.fitted(&place, room, 11.5, true);
    paint.write((left, y + 6.0), 11.5, true, pal.text, &place);
    y += 18.0;
    let go = |to| Some(act(PaneAction::MergeStep(to)));
    if let Some(next) = STEPS.get(step + 1) {
        let row = UiRect::new(left, y, room, 26.0);
        paint.button(row, &format!("Next: {next}"), true, go(step + 1));
        y += 32.0;
    }
    if step > 0 {
        let row = UiRect::new(left, y, room, 26.0);
        let name = format!("Previous: {}", STEPS[step - 1]);
        paint.button(row, &name, false, go(step - 1));
    }
}
