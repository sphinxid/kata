//! Protected documents, passwords, and the dialogs of the Review tab.

use kata_layout::LayoutEngine;
use kata_model::{DocOp, DocPos, Document, Editing, RevisionKind, Selection, Transaction};
use kata_ui::side_panes::{CheckKind, PaneAction, SidePane};
use kata_ui::widgets::{WidgetAction, build_word_ui_frame};
use kata_ui::{
    AppController, FormAction, FormKind as F, Modifiers, UiEvent, UiKey, WordCommand as C,
};

fn blank(lines: &[&str]) -> AppController {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.use_system_clipboard = false;
    (ctrl.viewport_width, ctrl.viewport_height) = (1280, 800);
    for (n, line) in lines.iter().enumerate() {
        if n > 0 {
            press(&mut ctrl, UiKey::Enter);
        }
        type_text(&mut ctrl, line);
    }
    ctrl
}

fn type_text(ctrl: &mut AppController, text: &str) {
    ctrl.handle_event(UiEvent::TextInput {
        text: text.into(),
        timestamp_ms: 1,
    });
}

fn press(ctrl: &mut AppController, key: UiKey) {
    ctrl.handle_event(UiEvent::KeyDown {
        key,
        mods: Modifiers::default(),
        timestamp_ms: 1,
    });
}

fn run(ctrl: &mut AppController, command: C) {
    ctrl.dispatch_widget_action(WidgetAction::Word(command), 0.0, 0.0);
}

fn form(ctrl: &mut AppController, action: FormAction) {
    ctrl.dispatch_widget_action(WidgetAction::Form(Box::new(action)), 0.0, 0.0);
}

fn fill(ctrl: &mut AppController, key: &'static str, text: &str) {
    ctrl.form.as_mut().unwrap().focus_on(key);
    type_text(ctrl, text);
}

fn texts(doc: &Document) -> Vec<String> {
    let ids = doc.all_editable_paragraph_ids().into_iter();
    ids.map(|id| doc.paragraph(id).unwrap().plain_text())
        .collect()
}

fn select(ctrl: &mut AppController, line: usize, from: usize, to: usize) {
    let id = ctrl.doc.all_editable_paragraph_ids()[line];
    ctrl.doc.selection = Selection {
        anchor: DocPos::body(id, from),
        head: DocPos::body(id, to),
    };
}

/// Protects the document with the dialogs, as a person would.
fn protect(ctrl: &mut AppController, kind: usize, open_selection: bool, password: &str) {
    run(ctrl, C::Form(F::RestrictEditing));
    if !ctrl.form.as_ref().unwrap().is_on("limit") {
        form(ctrl, FormAction::Toggle("limit"));
    }
    form(ctrl, FormAction::Choose("kind", kind));
    if open_selection {
        form(ctrl, FormAction::Toggle("open"));
    }
    form(ctrl, FormAction::Ok);
    assert_eq!(ctrl.form.as_ref().map(|f| f.kind), Some(F::EditingPassword));
    if !password.is_empty() {
        fill(ctrl, "password", password);
        fill(ctrl, "again", password);
    }
    form(ctrl, FormAction::Ok);
    assert!(
        ctrl.form.is_none(),
        "{:?}",
        ctrl.form.as_ref().unwrap().error
    );
}

#[test]
fn a_read_only_document_changes_only_in_its_open_parts() {
    let mut c = blank(&["Fixed text", "Fill in here please", "The end"]);
    select(&mut c, 1, 8, 12);
    protect(&mut c, 3, true, "secret");
    assert_eq!(c.doc.editing(), Editing::Nothing);
    for (line, at) in [(0, 3), (1, 2), (1, 15), (2, 0)] {
        select(&mut c, line, at, at);
        type_text(&mut c, "X");
        press(&mut c, UiKey::Backspace);
        press(&mut c, UiKey::Delete);
        press(&mut c, UiKey::Enter);
    }
    let before = ["Fixed text", "Fill in here please", "The end"];
    assert_eq!(texts(&c.doc), before);
    select(&mut c, 0, 0, 5);
    c.dispatch_widget_action(
        WidgetAction::Ribbon(kata_ui::RibbonCommand::ToggleBold),
        0.0,
        0.0,
    );
    assert_eq!(
        c.doc
            .paragraph(c.doc.first_paragraph_id())
            .unwrap()
            .runs
            .len(),
        1
    );

    // In the open part everything works, also at its ends and after all of it was removed.
    run(&mut c, C::NextOpenPart);
    let sel = c.doc.selection;
    assert_eq!((sel.anchor.byte_offset, sel.head.byte_offset), (8, 12));
    press(&mut c, UiKey::Backspace);
    type_text(&mut c, "there");
    press(&mut c, UiKey::Enter);
    type_text(&mut c, "too");
    let after = ["Fixed text", "Fill in there", "too please", "The end"];
    assert_eq!(texts(&c.doc), after);
    press(&mut c, UiKey::Backspace);
    c.handle_event(UiEvent::RibbonAction(kata_ui::RibbonCommand::Undo));
    assert_eq!(texts(&c.doc), after);

    // Undo ends where the protection began.
    for _ in 0..20 {
        c.handle_event(UiEvent::RibbonAction(kata_ui::RibbonCommand::Undo));
    }
    assert_eq!(texts(&c.doc), before);
    assert!(c.doc.protection().is_some());

    // All of this is still so after saving.
    let bytes = kata_ooxml::write_docx_bytes(&c.doc).unwrap();
    let doc = kata_ooxml::read_docx_bytes(&bytes).unwrap();
    assert_eq!(doc.settings.protection, c.doc.settings.protection);
    let mut c = AppController::new(doc, LayoutEngine::deterministic());
    assert_eq!(c.doc.open_parts().len(), 1);
    assert_eq!(c.doc.named_bookmarks().count(), 0);
    select(&mut c, 1, 12, 12);
    type_text(&mut c, "!");
    assert_eq!(texts(&c.doc)[1], "Fill in here! please");

    run(&mut c, C::StopProtection);
    fill(&mut c, "password", "wrong");
    form(&mut c, FormAction::Ok);
    assert!(c.form.as_ref().unwrap().error.is_some());
    fill(&mut c, "password", "secret");
    form(&mut c, FormAction::Ok);
    assert!(c.form.is_none() && c.doc.protection().is_none());
    select(&mut c, 0, 0, 0);
    type_text(&mut c, "Not ");
    assert_eq!(texts(&c.doc)[0], "Not Fixed text");
}

#[test]
fn protection_for_comments_and_tracked_changes() {
    let mut c = blank(&["Some text"]);
    select(&mut c, 0, 0, 4);
    protect(&mut c, 1, false, "");
    let comment = kata_ui::RibbonCommand::AddComment {
        author: "Ann".into(),
        text: "Why?".into(),
    };
    c.handle_event(UiEvent::RibbonAction(comment));
    assert_eq!(c.doc.comments.len(), 1);
    type_text(&mut c, "X");
    assert_eq!(texts(&c.doc), ["Some text"]);
    // Without a password it stops at once.
    run(&mut c, C::StopProtection);
    assert!(c.doc.protection().is_none());

    protect(&mut c, 0, false, "");
    c.handle_event(UiEvent::RibbonAction(
        kata_ui::RibbonCommand::ToggleTrackChanges,
    ));
    assert!(c.doc.track_changes, "this cannot be turned off now");
    select(&mut c, 0, 9, 9);
    type_text(&mut c, " more");
    let changes = c.doc.changes();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].kind, RevisionKind::Insert);
    run(
        &mut c,
        C::SettleAll {
            accept: true,
            only_shown: false,
        },
    );
    assert_eq!(c.doc.changes().len(), 1, "accepting is for the author");
    // Not even steps that say that they are not to be recorded get through unseen.
    let first = c.doc.first_paragraph_id();
    let op = DocOp::DeleteRange {
        para: first,
        start: 0,
        end: 4,
    };
    c.doc
        .apply(Transaction::new("x", vec![op]).untracked())
        .unwrap();
    assert_eq!(c.doc.changes().len(), 2);
}

#[test]
fn only_allowed_styles() {
    let mut c = blank(&["Some text"]);
    run(&mut c, C::Form(F::RestrictEditing));
    form(&mut c, FormAction::Toggle("styles"));
    form(&mut c, FormAction::Press("allowed"));
    form(&mut c, FormAction::Press("none"));
    form(&mut c, FormAction::Ok);
    form(&mut c, FormAction::Ok);
    form(&mut c, FormAction::Ok);
    assert!(c.doc.protection().is_some_and(|p| p.styles_only));
    select(&mut c, 0, 0, 4);
    c.handle_event(UiEvent::RibbonAction(kata_ui::RibbonCommand::ToggleBold));
    c.dispatch_widget_action(
        WidgetAction::Pane(Box::new(PaneAction::ApplyStyle("Heading1".into()))),
        0.0,
        0.0,
    );
    let p = c.doc.paragraph(c.doc.first_paragraph_id()).unwrap();
    assert_eq!((p.runs.len(), p.props.style_id.as_deref()), (1, None));
    type_text(&mut c, "Any");
    assert_eq!(texts(&c.doc), ["Any text"]);
}

#[test]
fn a_final_document_and_one_to_be_read_only() {
    let mut c = blank(&["Done"]);
    run(&mut c, C::MarkFinal);
    type_text(&mut c, "X");
    assert_eq!(texts(&c.doc), ["Done"]);
    let bytes = kata_ooxml::write_docx_bytes(&c.doc).unwrap();
    let doc = kata_ooxml::read_docx_bytes(&bytes).unwrap();
    assert!(doc.settings.is_final);
    run(&mut c, C::MarkFinal);
    type_text(&mut c, "X");
    assert_eq!(texts(&c.doc), ["DoneX"]);
    let bytes = kata_ooxml::write_docx_bytes(&c.doc).unwrap();
    assert!(
        !kata_ooxml::read_docx_bytes(&bytes)
            .unwrap()
            .settings
            .is_final
    );

    run(&mut c, C::ReadOnlyAdvice);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("advice.docx");
    assert!(c.save_file_path(&path));
    assert!(c.open_file_path(&path));
    let before = std::fs::read(&path).unwrap();
    type_text(&mut c, "Y");
    c.dispatch_widget_action(WidgetAction::FileSave, 0.0, 0.0);
    assert!(c.file_browser.is_some(), "it asks for another name");
    assert_eq!(std::fs::read(&path).unwrap(), before);
    c.file_browser = None;
    run(&mut c, C::EditAnyway);
    c.dispatch_widget_action(WidgetAction::FileSave, 0.0, 0.0);
    assert!(c.file_browser.is_none());
    assert_ne!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn a_file_with_a_password() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("secret.docx");
    let mut c = blank(&["Nobody may read this"]);
    run(&mut c, C::Form(F::EncryptFile));
    fill(&mut c, "password", "one");
    fill(&mut c, "again", "two");
    form(&mut c, FormAction::Ok);
    assert!(c.form.as_ref().unwrap().error.is_some());
    // Nothing of the password shows.
    let frame = build_word_ui_frame(&c);
    assert!(!format!("{:?}", frame.front).contains("\"two\""));
    fill(&mut c, "again", "one");
    form(&mut c, FormAction::Ok);
    assert!(c.save_file_path(&path));
    // A format without passwords is refused.
    assert!(!c.save_file_path(&dir.path().join("secret.txt")));
    assert!(!dir.path().join("secret.txt").exists());

    let mut c = blank(&[]);
    assert!(!c.open_file_path(&path));
    assert!(c.locked_file.is_some());
    c.dialog_text_input = "one".into();
    c.dispatch_widget_action(WidgetAction::UnlockFile, 0.0, 0.0);
    assert_eq!(texts(&c.doc), ["Nobody may read this"]);
    // It keeps its password, until that is removed.
    type_text(&mut c, "!");
    assert!(c.save_file_path(&path));
    assert!(kata_io::open_document_file(&path).is_err());
    run(&mut c, C::Form(F::EncryptFile));
    form(&mut c, FormAction::Ok);
    assert!(c.save_file_path(&path));
    assert_eq!(
        texts(&kata_io::open_document_file(&path).unwrap()),
        ["!Nobody may read this"]
    );
}

#[test]
fn the_reviewing_pane_lists_and_settles_changes() {
    let mut c = blank(&["One two three"]);
    c.handle_event(UiEvent::RibbonAction(
        kata_ui::RibbonCommand::ToggleTrackChanges,
    ));
    select(&mut c, 0, 13, 13);
    type_text(&mut c, " four");
    select(&mut c, 0, 0, 4);
    press(&mut c, UiKey::Delete);
    run(&mut c, C::Pane(SidePane::Changes));
    let shown = |c: &AppController| {
        let frame = build_word_ui_frame(c);
        format!("{:?}", frame.front)
    };
    let text = shown(&c);
    assert!(text.contains("2 changes: 1 inserted"));
    let pane = |action| WidgetAction::Pane(Box::new(action));
    c.dispatch_widget_action(pane(PaneAction::GoToRow(1)), 0.0, 0.0);
    let sel = c.doc.selection;
    assert_eq!((sel.anchor.byte_offset, sel.head.byte_offset), (13, 18));
    c.dispatch_widget_action(pane(PaneAction::SettleRow(0, true)), 0.0, 0.0);
    assert_eq!(texts(&c.doc), ["two three four"]);
    c.dispatch_widget_action(pane(PaneAction::SettleRow(0, false)), 0.0, 0.0);
    assert_eq!(texts(&c.doc), ["two three"]);
    assert!(shown(&c).contains("There are no tracked changes."));
    run(&mut c, C::Pane(SidePane::Checks(CheckKind::Accessibility)));
    assert!(shown(&c).contains("No problems found"));
}

#[test]
fn hidden_marks_are_not_settled_with_the_shown_ones() {
    use kata_ui::commands::MarkupPart;
    let mut c = blank(&["One two"]);
    c.handle_event(UiEvent::RibbonAction(
        kata_ui::RibbonCommand::ToggleTrackChanges,
    ));
    type_text(&mut c, " three");
    select(&mut c, 0, 0, 3);
    c.handle_event(UiEvent::RibbonAction(kata_ui::RibbonCommand::ToggleBold));
    assert_eq!(c.doc.changes().len(), 2);
    run(&mut c, C::ShowMarkup(MarkupPart::Formatting));
    run(
        &mut c,
        C::SettleAll {
            accept: false,
            only_shown: true,
        },
    );
    let kinds: Vec<_> = c.doc.changes().iter().map(|c| c.kind).collect();
    assert_eq!(kinds, [RevisionKind::FormatChange]);
    assert_eq!(texts(&c.doc), ["One two"]);
}
