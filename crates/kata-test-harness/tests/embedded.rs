//! Files of other programs in a document and lines to sign on.

use std::io::Read;

use kata_model::graphic::EmbeddedObject;
use kata_model::{Document, FloatContent, Graphic, InlineKind, WrapMode};
use kata_ooxml::{read_docx_bytes, write_docx_bytes};
use kata_ui::embed_edit::ObjectCommand;
use kata_ui::widgets::build_word_ui_frame;
use kata_ui::{
    AppController, FormAction, FormKind, Modifiers, RibbonCommand, UiEvent, UiKey, WidgetAction,
    WordCommand,
};

fn blank() -> AppController {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.use_system_clipboard = false;
    ctrl
}

fn act(ctrl: &mut AppController, action: WidgetAction) {
    ctrl.dispatch_widget_action(action, 0.0, 0.0);
}

fn ok(ctrl: &mut AppController) {
    act(ctrl, WidgetAction::Form(Box::new(FormAction::Ok)));
}

fn word(ctrl: &mut AppController, command: WordCommand) {
    act(ctrl, WidgetAction::Word(command));
}

fn run(ctrl: &mut AppController, command: ObjectCommand) {
    word(ctrl, WordCommand::Object(command));
}

fn press(ctrl: &mut AppController, key: UiKey) {
    ctrl.handle_event(UiEvent::KeyDown {
        key,
        mods: Modifiers::default(),
        timestamp_ms: 0,
    });
}

fn write(ctrl: &mut AppController, text: &str) {
    ctrl.handle_event(UiEvent::TextInput {
        text: text.into(),
        timestamp_ms: 0,
    });
}

/// A folder that goes away with the test.
struct Folder(std::path::PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("kata-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).expect("a folder");
        Self(path)
    }

    fn file(&self, name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).expect("a file");
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Chooses a file in the open file dialog.
fn choose(ctrl: &mut AppController, path: &std::path::Path) {
    let browser = ctrl.file_browser.as_mut().expect("a file dialog");
    browser.set_file_name(&path.display().to_string());
    act(ctrl, WidgetAction::FileBrowserConfirm);
}

fn graphics(doc: &Document) -> Vec<(Graphic, String)> {
    let mut out = Vec::new();
    for p in doc.paragraphs.values() {
        for run in &p.runs {
            if let InlineKind::InlineImage {
                format, media_id, ..
            } = &run.content
                && let Some(graphic) = &format.graphic
            {
                out.push((graphic.as_ref().clone(), media_id.clone()));
            }
        }
    }
    for float in doc.floats.values() {
        if let FloatContent::Image {
            format, media_id, ..
        } = &float.content
            && let Some(graphic) = &format.graphic
        {
            out.push((graphic.as_ref().clone(), media_id.clone()));
        }
    }
    out
}

fn object(doc: &Document) -> EmbeddedObject {
    let found = graphics(doc);
    assert_eq!(found.len(), 1, "one object");
    found[0].0.object().expect("an embedded file").clone()
}

fn part(bytes: &[u8], name: &str) -> Option<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a package");
    let mut out = Vec::new();
    zip.by_name(name).ok()?.read_to_end(&mut out).ok()?;
    Some(out)
}

fn sheet(ctrl: &mut AppController) {
    word(ctrl, WordCommand::Form(FormKind::InsertSheet));
    let form = ctrl.form.as_mut().expect("the sheet");
    let grid = form.grid_mut("data").expect("cells");
    for (row, cells) in [["Item", "Price"], ["Apples", "1.5"], ["Pears", "20"]]
        .iter()
        .enumerate()
    {
        for (col, text) in cells.iter().enumerate() {
            grid.rows[row][col] = (*text).into();
        }
    }
    ok(ctrl);
}

#[test]
fn a_spreadsheet_is_inserted_changed_and_kept() {
    let mut ctrl = blank();
    sheet(&mut ctrl);
    assert!(ctrl.form.is_none(), "the dialog is done");
    let made = object(&ctrl.doc);
    assert_eq!(made.program, "Excel.Sheet.12");
    assert_eq!(made.cells.len(), 3);
    assert_eq!(made.cells[1], ["Apples", "1.5"]);
    assert!(ctrl.selected_embedded().is_some(), "it is selected");

    // A double click opens it as a grid.
    run(&mut ctrl, ObjectCommand::Open);
    let form = ctrl.form.as_mut().expect("the sheet again");
    assert_eq!(form.kind, FormKind::SheetObject);
    form.grid_mut("data").expect("cells").rows[2][1] = "25".into();
    ok(&mut ctrl);
    assert_eq!(object(&ctrl.doc).cells[2][1], "25");
    act(&mut ctrl, WidgetAction::Ribbon(RibbonCommand::Undo));
    assert_eq!(object(&ctrl.doc).cells[2][1], "20");
    act(&mut ctrl, WidgetAction::Ribbon(RibbonCommand::Redo));

    let bytes = write_docx_bytes(&ctrl.doc).expect("saved");
    let xml = String::from_utf8(part(&bytes, "word/document.xml").expect("a document"));
    let xml = xml.expect("text");
    assert!(xml.contains(r#"ProgID="Excel.Sheet.12""#), "{xml}");
    let again = read_docx_bytes(&bytes).expect("read");
    let read = object(&again);
    assert_eq!(read.cells, object(&ctrl.doc).cells);
    assert_eq!(read.data, object(&ctrl.doc).data);
    assert!(read.has_picture);
    let media = &graphics(&again)[0].1;
    assert!(again.media[media].starts_with(b"\x89PNG"), "others see it");
    // Saving once more changes nothing.
    let twice = write_docx_bytes(&again).expect("saved again");
    assert_eq!(object(&read_docx_bytes(&twice).expect("read")), read);
}

#[test]
fn an_empty_sheet_is_refused() {
    let mut ctrl = blank();
    word(&mut ctrl, WordCommand::Form(FormKind::InsertSheet));
    ok(&mut ctrl);
    assert!(ctrl.form.is_some(), "the dialog stays open");
    assert_eq!(graphics(&ctrl.doc), []);
}

#[test]
fn any_file_can_be_put_in_and_taken_out_again() {
    let folder = Folder::new("embed");
    let data: Vec<u8> = (0..20_000_u32).flat_map(u32::to_le_bytes).collect();
    let path = folder.file("Plan — final.dat", &data);
    let mut ctrl = blank();
    run(&mut ctrl, ObjectCommand::FromFile);
    choose(&mut ctrl, &path);
    assert!(ctrl.file_browser.is_none());
    let bytes = write_docx_bytes(&ctrl.doc).expect("saved");
    ctrl.doc = read_docx_bytes(&bytes).expect("read");
    let read = object(&ctrl.doc);
    assert_eq!(read.file_name, "Plan — final.dat");
    assert_eq!(read.data.bytes(), data);
    assert!(read.as_icon);

    let para = *ctrl.doc.paragraphs.keys().next().expect("a paragraph");
    ctrl.doc.selection = kata_model::Selection {
        anchor: kata_model::DocPos::body(para, 0),
        head: kata_model::DocPos::body(para, 1),
    };
    run(&mut ctrl, ObjectCommand::Open);
    assert!(
        ctrl.form.is_none(),
        "files of unknown kinds are not started"
    );
    run(&mut ctrl, ObjectCommand::SaveAs);
    let out = folder.0.join("copy.dat");
    choose(&mut ctrl, &out);
    assert_eq!(std::fs::read(&out).expect("the copy"), data);
}

#[test]
fn what_another_program_saves_comes_back() {
    let folder = Folder::new("lend");
    let path = folder.file("notes.txt", b"before");
    let mut ctrl = blank();
    run(&mut ctrl, ObjectCommand::FromFile);
    choose(&mut ctrl, &path);
    run(&mut ctrl, ObjectCommand::Open);
    assert_eq!(
        ctrl.form.as_ref().map(|f| f.kind),
        Some(FormKind::OpenObject)
    );
    ok(&mut ctrl);
    let said = ctrl.status_message.clone().expect("where the file is");
    let lent = std::path::PathBuf::from(said.strip_prefix("Object: ").expect("a path"));
    assert_eq!(std::fs::read(&lent).expect("the file"), b"before");
    assert!(!ctrl.take_back_objects(), "nothing changed yet");

    std::fs::write(&lent, b"after").expect("written");
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    let file = std::fs::File::options().append(true).open(&lent);
    file.expect("open").set_modified(later).expect("a time");
    ctrl.handle_event(UiEvent::TickBlink);
    assert_eq!(object(&ctrl.doc).data.bytes(), b"after");
    act(&mut ctrl, WidgetAction::Ribbon(RibbonCommand::Undo));
    assert_eq!(object(&ctrl.doc).data.bytes(), b"before");
    drop(ctrl);
    assert!(!lent.exists(), "nothing is left behind");
}

#[test]
fn a_sheet_can_be_a_symbol() {
    let mut ctrl = blank();
    sheet(&mut ctrl);
    run(&mut ctrl, ObjectCommand::Icon);
    assert!(object(&ctrl.doc).as_icon);
    let bytes = write_docx_bytes(&ctrl.doc).expect("saved");
    let read = object(&read_docx_bytes(&bytes).expect("read"));
    assert!(read.as_icon);
    assert_eq!(read.cells.len(), 3, "what is in it stays");
    run(&mut ctrl, ObjectCommand::Icon);
    assert!(!object(&ctrl.doc).as_icon);
}

#[test]
fn a_signature_line_says_who_signs() {
    let mut ctrl = blank();
    word(&mut ctrl, WordCommand::Form(FormKind::Signature));
    write(&mut ctrl, "Jane Doe & Co");
    press(&mut ctrl, UiKey::Tab);
    write(&mut ctrl, "Manager");
    ok(&mut ctrl);
    let line = |doc: &Document| match graphics(doc).remove(0).0 {
        Graphic::Signature(line) => line,
        other => panic!("{other:?}"),
    };
    let made = line(&ctrl.doc);
    assert_eq!(
        (made.signer.as_str(), made.title.as_str()),
        ("Jane Doe & Co", "Manager")
    );
    assert_eq!(made.id.len(), 38, "{}", made.id);

    // Enter opens it again.
    press(&mut ctrl, UiKey::Enter);
    assert_eq!(
        ctrl.form.as_ref().map(|f| f.kind),
        Some(FormKind::Signature)
    );
    let form = ctrl.form.as_mut().expect("the dialog");
    form.set_text("email", "jane@example.org");
    ok(&mut ctrl);
    let made = line(&ctrl.doc);
    assert_eq!(made.email, "jane@example.org");
    let bytes = write_docx_bytes(&ctrl.doc).expect("saved");
    assert_eq!(line(&read_docx_bytes(&bytes).expect("read")), made);
}

#[test]
fn objects_float_like_pictures() {
    let mut ctrl = blank();
    sheet(&mut ctrl);
    act(
        &mut ctrl,
        WidgetAction::ObjectSetWrap(Some(WrapMode::Square)),
    );
    assert_eq!(ctrl.doc.floats.len(), 1);
    let bytes = write_docx_bytes(&ctrl.doc).expect("saved");
    let again = read_docx_bytes(&bytes).expect("read");
    let (old, new) = (
        ctrl.doc.floats.values().next().expect("made"),
        again.floats.values().next().expect("read"),
    );
    assert_eq!(new.wrap_mode, WrapMode::Square);
    let near = |a: kata_primitives::Twip, b: kata_primitives::Twip| (a.0 - b.0).abs() <= 1;
    assert!(near(old.x_offset, new.x_offset) && near(old.y_offset, new.y_offset));
    assert!(near(old.width, new.width) && near(old.height, new.height));
}

#[test]
fn objects_of_other_kinds_stay_as_they_are() {
    let mut ctrl = blank();
    sheet(&mut ctrl);
    let bytes = write_docx_bytes(&ctrl.doc).expect("saved");
    let xml = String::from_utf8(part(&bytes, "word/document.xml").expect("a document"));
    // A link to a file is nothing Kata can open, so it is only kept.
    let linked = xml
        .expect("text")
        .replace(r#"Type="Embed""#, r#"Type="Link""#);
    let changed = rezip(&bytes, "word/document.xml", linked.as_bytes());
    let doc = read_docx_bytes(&changed).expect("read");
    assert_eq!(graphics(&doc), []);
    let again = write_docx_bytes(&doc).expect("saved");
    let xml = String::from_utf8(part(&again, "word/document.xml").expect("a document"));
    assert!(xml.expect("text").contains(r#"Type="Link""#));
}

fn rezip(bytes: &[u8], name: &str, content: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a package");
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for n in 0..zip.len() {
        let mut file = zip.by_index(n).expect("a part");
        let part = file.name().expect("a name").into_owned();
        let mut data = Vec::new();
        file.read_to_end(&mut data).expect("bytes");
        let data = if part == name { content } else { &data };
        out.start_file(part, zip::write::SimpleFileOptions::default())
            .expect("a part");
        out.write_all(data).expect("written");
    }
    out.finish().expect("a package").into_inner()
}

#[test]
fn the_ribbon_offers_what_fits_the_object() {
    let mut ctrl = blank();
    sheet(&mut ctrl);
    let hits = build_word_ui_frame(&ctrl).hits;
    let offers = |command| {
        let action = WidgetAction::Word(WordCommand::Object(command));
        hits.iter().any(|h| h.action == action)
    };
    assert!(offers(ObjectCommand::Open) && offers(ObjectCommand::SaveAs));
}
