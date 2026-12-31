//! The Info page of the File menu, and the user's templates on its New page.

use kata_model::Editing;

use crate::commands::WordCommand as C;
use crate::controller::AppController;
use crate::forms::FormKind as F;
use crate::paint::Paint;
use crate::side_panes::{CheckKind, SidePane};
use crate::theme::IconKind;
use crate::widgets::{UiRect, WidgetAction};

const SECTION_W: f32 = 560.0;

/// Buttons of a section, and what they do
type Buttons = Vec<(&'static str, C)>;

pub(crate) fn draw(p: &mut Paint<'_>, ctrl: &AppController, x: f32, vw: f32) {
    let file = ctrl.current_file.as_ref();
    let name = file
        .or(ctrl.suggested_file.as_ref())
        .and_then(|f| f.file_name())
        .map_or_else(|| "New Document".into(), |n| n.to_string_lossy());
    let title = p.fitted(&name, vw - x - 20.0, 24.0, true);
    p.write((x, 62.0), 24.0, true, p.pal.text, &title);
    let place = file.map_or_else(
        || "Not saved yet".to_string(),
        |f| f.parent().unwrap_or(f).display().to_string(),
    );
    let place = p.fitted(&place, vw - x - 20.0, 12.0, false);
    p.write((x, 84.0), 12.0, false, p.pal.text_muted, &place);

    let doc = &ctrl.doc;
    let mut state = Vec::new();
    if doc.settings.is_final {
        state.push("It is marked as final.");
    }
    if ctrl.file_password.is_some() {
        state.push("A password is needed to open it.");
    }
    if doc.settings.read_only_recommended {
        state.push("It opens read-only.");
    }
    match doc.editing() {
        Editing::Anything if doc.protection().is_some() => {
            state.push("Only certain styles can be used.");
        }
        Editing::Anything => {}
        _ if !doc.signatures().is_empty() => state.push("It is signed."),
        _ => state.push("Editing is restricted."),
    }
    let protection = if state.is_empty() {
        "Choose who can open this document and what others may change.".to_string()
    } else {
        state.join(" ")
    };
    let versions = ctrl.versions().len();
    let manage = match (file.is_some(), versions) {
        (false, _) => "Older versions are kept once the document is saved.".to_string(),
        (true, 0) => "There are no older versions of this document yet.".to_string(),
        (true, n) => format!("{n} version(s) of this document are kept on this computer."),
    };
    let lost = ctrl.lost_work.len();
    let manage = if lost > 0 {
        format!("{manage} {lost} document(s) were not saved after a crash.")
    } else {
        manage
    };
    let sections: [(&str, String, Buttons); 4] = [
        (
            "Protect Document",
            protection,
            vec![
                ("Mark as Final", C::MarkFinal),
                ("Encrypt...", C::Form(F::EncryptFile)),
                ("Restrict Editing...", C::Form(F::RestrictEditing)),
                ("Open Read-Only", C::ReadOnlyAdvice),
                (
                    if doc.signatures().is_empty() { "Sign..." } else { "Signatures..." },
                    C::Form(F::Signatures),
                ),
            ],
        ),
        (
            "Check for Issues",
            "Before you share the document: look for hidden or personal content, for what makes it \
             hard to read for some people, and for what other programs cannot show."
                .into(),
            vec![
                ("Inspect...", C::Form(F::Inspect)),
                (
                    "Accessibility",
                    C::Pane(SidePane::Checks(CheckKind::Accessibility)),
                ),
                (
                    "Compatibility",
                    C::Pane(SidePane::Checks(CheckKind::Compatibility)),
                ),
            ],
        ),
        (
            "Manage Document",
            manage,
            vec![
                ("Version History...", C::Form(F::Versions)),
                ("Recover Unsaved...", C::Form(F::LostWork)),
                (
                    if ctrl.settings.auto_save {
                        "AutoSave: On"
                    } else {
                        "AutoSave: Off"
                    },
                    C::AutoSave,
                ),
            ],
        ),
        (
            "Templates",
            "Keep this document as a starting point for new ones, or take over the styles of another."
                .into(),
            vec![
                ("Save as Template...", C::SaveTemplate),
                ("Document Template...", C::Form(F::Template)),
            ],
        ),
    ];
    let mut y = 124.0;
    for (title, about, buttons) in sections {
        p.write((x, y), 15.0, true, p.pal.text, title);
        let used = p.write_lines((x, y + 20.0), SECTION_W, p.pal.text_muted, &about);
        let top = used - 4.0;
        let rows = buttons.len().div_ceil(4);
        for (n, (label, action)) in buttons.into_iter().enumerate() {
            let (row, column) = ((n / 4) as f32, (n % 4) as f32);
            let r = UiRect::new(x + column * 142.0, top + row * 36.0, 134.0, 30.0);
            p.button(r, label, false, Some(WidgetAction::Word(action)));
        }
        y = top + 30.0 + rows as f32 * 36.0;
    }
    let beside = x + SECTION_W + 50.0;
    if beside + 260.0 < vw {
        draw_properties(p, ctrl, (beside, 124.0), vw - beside - 20.0);
    } else {
        draw_properties(p, ctrl, (x, y), vw - x - 20.0);
    }
}

fn draw_properties(p: &mut Paint<'_>, ctrl: &AppController, (x, y): (f32, f32), room: f32) {
    p.write((x, y), 15.0, true, p.pal.text, "Properties");
    let settings = &ctrl.doc.settings.properties;
    let size = ctrl.current_file.as_ref();
    let size = size.and_then(|f| f.metadata().ok()).map_or_else(
        || "Not saved yet".to_string(),
        |m| format!("{} KB", m.len().div_ceil(1024)),
    );
    let count = |n: usize| n.to_string();
    // As it was written, without the seconds
    let time = |t: &str| t.get(..16).unwrap_or(t).replace('T', " ");
    let rows = [
        ("Size", size),
        ("Pages", count(ctrl.print_pages().pages.len())),
        ("Words", count(ctrl.stats.words)),
        ("Characters", count(ctrl.stats.chars_with_spaces)),
        ("Paragraphs", count(ctrl.doc.paragraphs.len())),
        ("Tables", count(ctrl.doc.tables.len())),
        ("Comments", count(ctrl.doc.comments.len())),
        ("Title", settings.title.clone()),
        ("Author", settings.author.clone()),
        ("Keywords", settings.keywords.clone()),
        ("Created", time(&settings.created)),
        ("Last changed", time(&settings.modified)),
        ("Last changed by", settings.last_modified_by.clone()),
    ];
    let mut line = y + 26.0;
    for (name, value) in rows {
        let value = if value.is_empty() {
            "\u{2013}".to_string()
        } else {
            value
        };
        p.write((x, line), 12.0, false, p.pal.text_muted, name);
        let value = p.fitted(&value, room - 130.0, 12.0, false);
        p.write((x + 130.0, line), 12.0, false, p.pal.text, &value);
        line += 22.0;
    }
    let r = UiRect::new(x, line - 4.0, 134.0, 30.0);
    let properties = WidgetAction::Word(C::Form(F::Properties));
    p.button(r, "Properties...", false, Some(properties));
}

/// The templates that the user made, below the ones of Kata.
pub(crate) fn draw_own_templates(
    p: &mut Paint<'_>,
    ctrl: &AppController,
    x: f32,
    (vw, vh): (f32, f32),
) {
    const W: f32 = 184.0;
    const STEP: (f32, f32) = (204.0, 48.0);
    let mut y = 396.0;
    p.write((x, y), 15.0, true, p.pal.text, "Your Templates");
    let files = ctrl.own_templates();
    if files.is_empty() {
        let about = "Info > Save as Template keeps the open document as one.";
        p.write((x, y + 22.0), 12.0, false, p.pal.text_muted, about);
        return;
    }
    y += 16.0;
    let mut left = x;
    for path in files {
        if left + W > vw - 16.0 {
            (left, y) = (x, y + STEP.1);
        }
        if y + STEP.1 > vh {
            break;
        }
        let r = UiRect::new(left, y, W, 40.0);
        let color = if p.over(r) {
            p.pal.accent
        } else {
            p.pal.border
        };
        p.fill(r, 6.0, p.pal.ribbon_card_bg);
        p.outline(r, 6.0, 1.0, color);
        p.icon(
            IconKind::NewDoc,
            (r.x + 20.0, r.y + 20.0),
            16.0,
            p.pal.accent,
        );
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let name = p.fitted(&name, W - 48.0, 12.5, false);
        p.write((r.x + 38.0, r.y + 24.5), 12.5, false, p.pal.text, &name);
        p.hit(
            r,
            WidgetAction::UseTemplate(path),
            "New document from this template",
        );
        left += STEP.0;
    }
}
