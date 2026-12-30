//! Opening and saving through the File menu and the file dialog.

use std::path::{Path, PathBuf};

use kata_render::UiDrawCmd;
use kata_ui::widgets::{BackstageSection, build_word_ui_frame};
use kata_ui::{
    AppController, FieldId, FileBrowserState, ModalDialogKind, Modifiers, SortBy, StarterTemplate,
    UiEvent, UiKey, WidgetAction,
};
use tempfile::tempdir;

fn app() -> AppController {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.handle_event(UiEvent::Resize {
        width: 1280,
        height: 820,
    });
    ctrl
}

fn type_text(ctrl: &mut AppController, text: &str) {
    ctrl.handle_event(UiEvent::TextInput {
        text: text.into(),
        timestamp_ms: 0,
    });
}

fn act(ctrl: &mut AppController, action: WidgetAction) {
    ctrl.dispatch_widget_action(action, 0.0, 0.0);
}

fn shown(ctrl: &AppController) -> Vec<String> {
    let frame = build_word_ui_frame(ctrl);
    frame
        .front
        .into_iter()
        .filter_map(|c| match c {
            UiDrawCmd::Text { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}

fn press_with(ctrl: &mut AppController, key: UiKey, mods: Modifiers) {
    ctrl.handle_event(UiEvent::KeyDown {
        key,
        mods,
        timestamp_ms: 0,
    });
}

fn press(ctrl: &mut AppController, key: UiKey) {
    press_with(ctrl, key, Modifiers::default());
}

const CTRL: Modifiers = Modifiers {
    ctrl: true,
    shift: false,
    alt: false,
    meta: false,
};

/// Clicks what belongs to an action, as often as asked, like the mouse does.
fn click(ctrl: &mut AppController, clicks: u8, wanted: impl Fn(&WidgetAction) -> bool) {
    let frame = build_word_ui_frame(ctrl);
    let hit = frame.hits.iter().rev().find(|h| wanted(&h.action));
    let r = hit.expect("no such button").rect;
    let (x, y) = (r.x + r.w * 0.5, r.y + r.h * 0.5);
    for clicks in 1..=clicks {
        ctrl.handle_event(UiEvent::PointerDown {
            x,
            y,
            clicks,
            mods: Modifiers::default(),
        });
        ctrl.handle_event(UiEvent::PointerUp { x, y });
    }
}

fn browser(ctrl: &mut AppController) -> &mut FileBrowserState {
    ctrl.file_browser.as_mut().expect("the file dialog is open")
}

fn row(ctrl: &mut AppController, name: &str) -> usize {
    let entries = &browser(ctrl).entries;
    let n = entries.iter().position(|e| e.name == name);
    n.unwrap_or_else(|| panic!("{name} is not listed"))
}

fn open(ctrl: &mut AppController, file: &Path) {
    act(ctrl, WidgetAction::FileOpenDialog);
    browser(ctrl).navigate_to(file.parent().unwrap().to_path_buf());
    let n = row(ctrl, file.file_name().unwrap().to_str().unwrap());
    act(ctrl, WidgetAction::FileBrowserClickEntry(n));
    act(ctrl, WidgetAction::FileBrowserConfirm);
}

/// Goes to a folder in the open dialog, types a name over the suggested one and saves.
fn save_there(ctrl: &mut AppController, folder: &Path, name: &str) {
    browser(ctrl).navigate_to(folder.to_path_buf());
    press_with(ctrl, UiKey::Char('a'), CTRL);
    type_text(ctrl, name);
    press(ctrl, UiKey::Enter);
}

fn body(ctrl: &AppController) -> String {
    let ids = ctrl.doc.ordered_paragraph_ids();
    ids.iter()
        .filter_map(|id| ctrl.doc.paragraph(*id))
        .map(kata_model::Paragraph::plain_text)
        .collect::<Vec<_>>()
        .join("\n")
}

fn pdf(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/corpus/pdf")
        .join(name)
}

/// Whether the dialog has a text field that can be clicked.
fn fields(ctrl: &AppController) -> usize {
    let hits = build_word_ui_frame(ctrl).hits;
    let fields = hits
        .iter()
        .filter(|h| matches!(h.action, WidgetAction::ClickField { .. }));
    fields.count()
}

#[test]
fn the_file_menu_opens_dialogs_at_once() {
    let mut ctrl = app();
    let menu = |ctrl: &mut AppController| {
        act(ctrl, WidgetAction::OpenBackstage(BackstageSection::New));
    };
    menu(&mut ctrl);
    let labels = shown(&ctrl);
    for label in ["Open", "Save", "Save As", "Print", "Export to PDF"] {
        assert!(labels.iter().any(|l| l == label), "{label} is missing");
    }
    // One click leads to the list of files. The name is the only thing one can type.
    click(&mut ctrl, 1, |a| *a == WidgetAction::FileOpenDialog);
    assert!(ctrl.file_browser.is_some() && !ctrl.backstage_open);
    assert_eq!(fields(&ctrl), 1, "opening has the box for the name");
    assert_eq!(browser(&mut ctrl).file_name(), "");
    let labels = shown(&ctrl);
    assert!(
        !labels
            .iter()
            .any(|l| l.contains("Height") || l.contains("Width"))
    );
    press(&mut ctrl, UiKey::Escape);
    assert!(ctrl.file_browser.is_none());

    menu(&mut ctrl);
    click(&mut ctrl, 1, |a| *a == WidgetAction::FileSaveAsDialog);
    assert_eq!(fields(&ctrl), 1, "saving needs a name");
    assert_eq!(browser(&mut ctrl).file_name(), "Document1.docx");
    assert!(shown(&ctrl).iter().any(|l| l == "Word Document (*.docx)"));
    click(&mut ctrl, 1, |a| *a == WidgetAction::FileBrowserToggleTypes);
    let types = shown(&ctrl);
    assert!(types.iter().any(|l| l.contains("*.odt")));
    assert!(
        !types.iter().any(|l| l.contains("*.pdf")),
        "PDF has its own entry"
    );
    press(&mut ctrl, UiKey::Escape);
    press(&mut ctrl, UiKey::Escape);
    assert!(ctrl.file_browser.is_none());

    // The keyboard works as well: A for Save As, E for Export.
    menu(&mut ctrl);
    type_text(&mut ctrl, "e");
    assert_eq!(browser(&mut ctrl).file_name(), "Document1.pdf");
    press(&mut ctrl, UiKey::Escape);
    menu(&mut ctrl);
    press_with(&mut ctrl, UiKey::Char('o'), CTRL);
    assert!(ctrl.file_browser.is_some(), "Ctrl+O in the File menu");
}

#[test]
fn save_only_asks_for_a_name_the_first_time() {
    let dir = tempdir().unwrap();
    let mut ctrl = app();
    type_text(&mut ctrl, "One");
    press_with(&mut ctrl, UiKey::Char('s'), CTRL);
    save_there(&mut ctrl, dir.path(), "mine");
    let file = dir.path().join("mine.docx");
    assert!(file.is_file() && ctrl.file_browser.is_none() && !ctrl.dirty_since_save);

    type_text(&mut ctrl, " two");
    let before = std::fs::read(&file).unwrap();
    act(
        &mut ctrl,
        WidgetAction::OpenBackstage(BackstageSection::New),
    );
    click(&mut ctrl, 1, |a| *a == WidgetAction::FileSave);
    assert!(ctrl.file_browser.is_none() && ctrl.modal_dialog.is_none() && !ctrl.backstage_open);
    assert!(!ctrl.dirty_since_save);
    assert_ne!(std::fs::read(&file).unwrap(), before);

    // Save As always asks, starting with the present name and folder.
    press(&mut ctrl, UiKey::F12);
    assert_eq!(browser(&mut ctrl).file_name(), "mine.docx");
    assert_eq!(browser(&mut ctrl).current_dir, dir.path());
}

#[test]
fn the_name_field_shows_a_blinking_cursor() {
    let mut ctrl = app();
    act(&mut ctrl, WidgetAction::FileSaveAsDialog);
    let bars = |ctrl: &AppController| {
        let frame = build_word_ui_frame(ctrl);
        let thin = |c: &&UiDrawCmd| match c {
            UiDrawCmd::FillRoundedRect { w, h, .. } => *w < 2.0 && (17.0..19.0).contains(h),
            _ => false,
        };
        frame.front.iter().filter(thin).count()
    };
    assert_eq!(bars(&ctrl), 1);
    ctrl.handle_event(UiEvent::TickBlink);
    assert_eq!(bars(&ctrl), 0);
    ctrl.handle_event(UiEvent::TickBlink);
    assert_eq!(bars(&ctrl), 1);

    // The name is selected without the extension; typing replaces it.
    assert_eq!(browser(&mut ctrl).name.selected_text(), "Document1");
    type_text(&mut ctrl, "Brief");
    assert_eq!(browser(&mut ctrl).file_name(), "Brief.docx");
    press(&mut ctrl, UiKey::Home);
    type_text(&mut ctrl, "Mein ");
    press(&mut ctrl, UiKey::Delete);
    assert_eq!(browser(&mut ctrl).file_name(), "Mein rief.docx");
    let name = |a: &WidgetAction| {
        matches!(
            a,
            WidgetAction::ClickField {
                id: FieldId::FileName,
                ..
            }
        )
    };
    click(&mut ctrl, 3, name);
    press_with(&mut ctrl, UiKey::Char('x'), CTRL);
    assert_eq!(browser(&mut ctrl).file_name(), "");
    press(&mut ctrl, UiKey::Enter);
    assert!(shown(&ctrl).iter().any(|t| t.contains("enter a file name")));
    press_with(&mut ctrl, UiKey::Char('v'), CTRL);
    assert_eq!(browser(&mut ctrl).file_name(), "Mein rief.docx");
    // Nothing of this reached the document.
    assert_eq!(body(&ctrl), "");
}

#[test]
fn files_are_found_with_mouse_and_keyboard() {
    let dir = tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("Letters/2026")).unwrap();
    for (name, size) in [
        ("b 10.txt", 5),
        ("b 9.txt", 3000),
        ("a.png", 1),
        (".hidden.txt", 1),
    ] {
        std::fs::write(dir.path().join(name), "x".repeat(size)).unwrap();
    }
    std::fs::write(dir.path().join("Letters/2026/Anna.txt"), "Dear Anna").unwrap();
    let names = |ctrl: &mut AppController| -> Vec<String> {
        browser(ctrl)
            .entries
            .iter()
            .map(|e| e.name.clone())
            .collect()
    };

    let mut ctrl = app();
    act(&mut ctrl, WidgetAction::FileOpenDialog);
    browser(&mut ctrl).navigate_to(dir.path().to_path_buf());
    assert_eq!(names(&mut ctrl), ["Letters", "b 9.txt", "b 10.txt"]);
    act(&mut ctrl, WidgetAction::FileBrowserSort(SortBy::Size));
    assert_eq!(names(&mut ctrl), ["Letters", "b 10.txt", "b 9.txt"]);
    act(&mut ctrl, WidgetAction::FileBrowserSort(SortBy::Size));
    assert_eq!(names(&mut ctrl), ["Letters", "b 9.txt", "b 10.txt"]);
    act(&mut ctrl, WidgetAction::FileBrowserSort(SortBy::Name));

    // One click only selects, two open.
    let first = |a: &WidgetAction| *a == WidgetAction::FileBrowserClickEntry(0);
    click(&mut ctrl, 1, first);
    assert_eq!(browser(&mut ctrl).current_dir, dir.path());
    click(&mut ctrl, 2, first);
    assert!(browser(&mut ctrl).current_dir.ends_with("Letters"));
    // Back, forward and up.
    act(&mut ctrl, WidgetAction::FileBrowserBack);
    assert_eq!(browser(&mut ctrl).current_dir, dir.path());
    act(&mut ctrl, WidgetAction::FileBrowserForward);
    press(&mut ctrl, UiKey::Down);
    press(&mut ctrl, UiKey::Enter);
    assert!(browser(&mut ctrl).current_dir.ends_with("2026"));
    press(&mut ctrl, UiKey::Backspace);
    press(&mut ctrl, UiKey::Backspace);
    let n = browser(&mut ctrl).selected_entry;
    assert_eq!(n, Some(0), "the folder one came from is selected");

    // Letters find a file.
    type_text(&mut ctrl, "b 1");
    let n = row(&mut ctrl, "b 10.txt");
    assert_eq!(browser(&mut ctrl).selected_entry, Some(n));

    browser(&mut ctrl).navigate_to(dir.path().join("Letters/2026"));
    click(&mut ctrl, 2, first);
    assert!(ctrl.file_browser.is_none());
    assert_eq!(body(&ctrl), "Dear Anna");
    // The next dialog starts in the same folder.
    act(&mut ctrl, WidgetAction::FileOpenDialog);
    assert!(browser(&mut ctrl).current_dir.ends_with("2026"));
}

#[test]
fn folders_can_be_made_while_saving() {
    let dir = tempdir().unwrap();
    let mut ctrl = app();
    type_text(&mut ctrl, "Text");
    act(&mut ctrl, WidgetAction::FileSaveAsDialog);
    browser(&mut ctrl).navigate_to(dir.path().to_path_buf());
    act(&mut ctrl, WidgetAction::FileBrowserNewFolder);
    type_text(&mut ctrl, "a/b");
    press(&mut ctrl, UiKey::Enter);
    assert!(shown(&ctrl).iter().any(|t| t.contains("cannot contain")));
    press_with(&mut ctrl, UiKey::Char('a'), CTRL);
    type_text(&mut ctrl, "Drafts");
    press(&mut ctrl, UiKey::Enter);
    assert_eq!(browser(&mut ctrl).current_dir, dir.path().join("Drafts"));
    type_text(&mut ctrl, "first");
    press(&mut ctrl, UiKey::Enter);
    assert!(
        dir.path().join("Drafts/first.docx").is_file(),
        "{:?}",
        ctrl.status_message
    );
}

#[test]
fn opening_asks_about_unsaved_changes() {
    let dir = tempdir().unwrap();
    let other = dir.path().join("other.txt");
    std::fs::write(&other, "The other file").unwrap();

    let mut ctrl = app();
    type_text(&mut ctrl, "My work");
    open(&mut ctrl, &other);
    assert_eq!(ctrl.modal_dialog, Some(ModalDialogKind::SaveChanges));
    assert_eq!(body(&ctrl), "My work");

    act(&mut ctrl, WidgetAction::SaveChangesCancel);
    assert_eq!(body(&ctrl), "My work");
    assert!(ctrl.dirty_since_save && ctrl.pending_confirm.is_none());

    // Saving first needs a name, then the other file opens.
    open(&mut ctrl, &other);
    act(&mut ctrl, WidgetAction::SaveChangesConfirmSave);
    save_there(&mut ctrl, dir.path(), "mine v1.2");
    assert!(dir.path().join("mine v1.2.docx").is_file());
    assert_eq!(body(&ctrl), "The other file");

    // The New page asks as well.
    type_text(&mut ctrl, "Changed. ");
    act(
        &mut ctrl,
        WidgetAction::OpenBackstage(BackstageSection::New),
    );
    act(
        &mut ctrl,
        WidgetAction::BackstageNewTemplate(StarterTemplate::Blank),
    );
    assert_eq!(ctrl.modal_dialog, Some(ModalDialogKind::SaveChanges));
    act(&mut ctrl, WidgetAction::SaveChangesDiscard);
    assert_eq!(body(&ctrl), "");
}

#[test]
fn a_failed_save_keeps_the_document_open() {
    let dir = tempdir().unwrap();
    let mut ctrl = app();
    type_text(&mut ctrl, "Precious");
    ctrl.current_file = Some(dir.path().join("gone/away.docx"));
    assert!(!ctrl.request_close_window());
    act(&mut ctrl, WidgetAction::SaveChangesConfirmSave);
    assert!(!ctrl.should_exit, "closed although nothing was saved");
    assert!(ctrl.dirty_since_save);
    // The reason is hard to miss.
    assert_eq!(ctrl.modal_dialog, Some(ModalDialogKind::Problem));
    assert!(
        shown(&ctrl)
            .iter()
            .any(|t| t.starts_with("Could not save away.docx"))
    );
    press(&mut ctrl, UiKey::Enter);
    assert_eq!(ctrl.modal_dialog, None);

    // Giving up on Save As must not close the window later on.
    ctrl.current_file = None;
    assert!(!ctrl.request_close_window());
    act(&mut ctrl, WidgetAction::SaveChangesConfirmSave);
    act(&mut ctrl, WidgetAction::FileBrowserCancel);
    act(&mut ctrl, WidgetAction::FileSaveAsDialog);
    save_there(&mut ctrl, dir.path(), "a.docx");
    assert!(!ctrl.dirty_since_save && !ctrl.should_exit);

    // A damaged file leaves the dialog open, with the reason.
    std::fs::write(dir.path().join("bad.docx"), "not a document").unwrap();
    open(&mut ctrl, &dir.path().join("bad.docx"));
    assert!(browser(&mut ctrl).error_msg.is_some());
    assert_eq!(body(&ctrl), "Precious");
}

#[test]
fn existing_files_are_only_replaced_after_a_question() {
    let dir = tempdir().unwrap();
    let taken = dir.path().join("taken.txt");
    std::fs::write(&taken, "old").unwrap();
    let old = || std::fs::read_to_string(&taken).unwrap() == "old";

    let mut ctrl = app();
    type_text(&mut ctrl, "new");
    act(&mut ctrl, WidgetAction::FileSaveAsDialog);
    save_there(&mut ctrl, dir.path(), "taken.txt");
    assert!(
        shown(&ctrl)
            .iter()
            .any(|t| t.contains("Do you want to replace it?"))
    );
    // Pressing Enter once more is not enough.
    press(&mut ctrl, UiKey::Enter);
    assert!(old() && browser(&mut ctrl).question.is_none());
    press(&mut ctrl, UiKey::Enter);
    click(&mut ctrl, 1, |a| {
        *a == WidgetAction::FileBrowserReplace(true)
    });
    assert!(!old() && ctrl.file_browser.is_none());

    // Saving the same file again needs no question.
    type_text(&mut ctrl, "er");
    act(&mut ctrl, WidgetAction::FileSave);
    assert!(!ctrl.dirty_since_save && ctrl.file_browser.is_none());
}

#[test]
fn names_get_a_format_that_can_be_written() {
    let dir = tempdir().unwrap();
    let mut ctrl = app();
    type_text(&mut ctrl, "Text");
    act(&mut ctrl, WidgetAction::FileSaveAsDialog);
    save_there(&mut ctrl, dir.path(), "plain");
    assert!(dir.path().join("plain.docx").is_file());

    // A PDF is only a copy: the document itself still has unsaved changes.
    type_text(&mut ctrl, "Text");
    act(&mut ctrl, WidgetAction::FileExportPdfDialog);
    assert_eq!(browser(&mut ctrl).file_name(), "plain.pdf");
    save_there(&mut ctrl, dir.path(), "copy");
    let bytes = std::fs::read(dir.path().join("copy.pdf")).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    assert!(ctrl.dirty_since_save);
    assert_eq!(ctrl.current_file, Some(dir.path().join("plain.docx")));

    // These cannot be written, so the chosen type is used.
    for (typed, saved) in [("old.doc", "old.docx"), ("copy.pdf", "copy.docx")] {
        act(&mut ctrl, WidgetAction::FileSaveAsDialog);
        save_there(&mut ctrl, dir.path(), typed);
        assert!(!dir.path().join("old.doc").exists());
        assert!(dir.path().join(saved).is_file(), "{typed}");
    }
    act(&mut ctrl, WidgetAction::FileSaveAsDialog);
    save_there(&mut ctrl, dir.path(), "nowhere/x");
    assert!(shown(&ctrl).iter().any(|t| t == "There is no such folder."));
}

#[test]
fn a_pdf_opens_as_a_new_document() {
    let dir = tempdir().unwrap();
    let source = dir.path().join("report.pdf");
    std::fs::copy(pdf("two_columns.pdf"), &source).unwrap();
    let before = std::fs::read(&source).unwrap();

    let mut ctrl = app();
    open(&mut ctrl, &source);
    assert!(body(&ctrl).starts_with("Harbour News"));
    assert_eq!(ctrl.display_document_title(), "report.docx");
    assert!(!ctrl.dirty_since_save);
    // Saving never writes over the PDF.
    type_text(&mut ctrl, "The ");
    act(&mut ctrl, WidgetAction::FileSave);
    assert_eq!(browser(&mut ctrl).file_name(), "report.docx");
    act(&mut ctrl, WidgetAction::FileBrowserConfirm);
    assert!(dir.path().join("report.docx").is_file());
    assert_eq!(std::fs::read(&source).unwrap(), before);
}

#[test]
fn a_protected_pdf_asks_for_its_password() {
    let mut ctrl = app();
    assert!(!ctrl.open_file_path(&pdf("locked_new.pdf")));
    assert_eq!(ctrl.modal_dialog, Some(ModalDialogKind::FilePassword));

    let type_and_enter = |ctrl: &mut AppController, text: &str| {
        type_text(ctrl, text);
        assert!(!shown(ctrl).iter().any(|t| t.contains(text)), "visible");
        ctrl.handle_event(UiEvent::KeyDown {
            key: UiKey::Enter,
            mods: Modifiers::default(),
            timestamp_ms: 0,
        });
    };
    type_and_enter(&mut ctrl, "nope");
    assert_eq!(ctrl.modal_dialog, Some(ModalDialogKind::FilePassword));
    assert!(shown(&ctrl).iter().any(|t| t.contains("did not work")));
    type_and_enter(&mut ctrl, "kata");
    assert_eq!(ctrl.modal_dialog, None);
    assert_eq!(body(&ctrl), "The secret plan is written here.");
    assert!(ctrl.dialog_text_input.is_empty() && ctrl.locked_file.is_none());
}

#[test]
fn undo_counts_as_a_change() {
    let dir = tempdir().unwrap();
    let mut ctrl = app();
    type_text(&mut ctrl, "Word");
    assert!(ctrl.save_file_path(&dir.path().join("a.docx")));
    act(
        &mut ctrl,
        WidgetAction::Ribbon(kata_ui::RibbonCommand::Undo),
    );
    assert_eq!(body(&ctrl), "");
    assert!(ctrl.dirty_since_save);
}

#[test]
fn a_file_is_opened_by_typing_its_name() {
    let dir = tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("Letters")).unwrap();
    std::fs::write(dir.path().join("Letters/Anna.txt"), "Dear Anna").unwrap();
    std::fs::write(dir.path().join("Bob.txt"), "Dear Bob").unwrap();
    let dialog = || {
        let mut ctrl = app();
        press_with(&mut ctrl, UiKey::Char('o'), CTRL);
        browser(&mut ctrl).navigate_to(dir.path().to_path_buf());
        ctrl
    };
    // A click on a file fills in its name.
    let mut ctrl = dialog();
    let bob = row(&mut ctrl, "Bob.txt");
    click(&mut ctrl, 1, |a| {
        *a == WidgetAction::FileBrowserClickEntry(bob)
    });
    assert_eq!(browser(&mut ctrl).file_name(), "Bob.txt");
    assert!(shown(&ctrl).iter().any(|t| t == "File name:"));

    // A name without its end, one with a folder, and a whole path
    let whole = dir.path().join("Letters/Anna.txt").display().to_string();
    for (typed, wanted) in [
        ("Bob", "Dear Bob"),
        ("Letters/Anna.txt", "Dear Anna"),
        (whole.as_str(), "Dear Anna"),
    ] {
        let mut ctrl = dialog();
        let name = |a: &WidgetAction| {
            matches!(
                a,
                WidgetAction::ClickField {
                    id: FieldId::FileName,
                    ..
                }
            )
        };
        // The start of a path needs no click on the box.
        if !typed.starts_with('/') {
            click(&mut ctrl, 1, name);
        }
        type_text(&mut ctrl, typed);
        press(&mut ctrl, UiKey::Enter);
        assert_eq!(body(&ctrl), wanted, "{typed}");
    }

    // A folder is shown, and what is not there is said.
    let mut ctrl = dialog();
    type_text(&mut ctrl, "/");
    press_with(&mut ctrl, UiKey::Char('a'), CTRL);
    type_text(&mut ctrl, "Letters");
    press(&mut ctrl, UiKey::Enter);
    assert!(browser(&mut ctrl).current_dir.ends_with("Letters"));
    assert_eq!(browser(&mut ctrl).file_name(), "");
    type_text(&mut ctrl, "Carl.txt");
    press(&mut ctrl, UiKey::Enter);
    assert!(
        shown(&ctrl)
            .iter()
            .any(|t| t.contains("Could not find Carl.txt"))
    );
}
