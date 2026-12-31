//! Files of other programs in a document and lines to sign on.

use std::io::Read;

use kata_model::graphic::EmbeddedObject;
use kata_model::{ColorValue, Document, FloatContent, Graphic, InlineKind, WrapMode};
use kata_ooxml::{read_docx_bytes, write_docx_bytes};
use kata_primitives::Color;
use kata_render::UiDrawCmd;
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

    // The button on the ribbon opens it again.
    word(&mut ctrl, WordCommand::Form(FormKind::Signature));
    let form = ctrl.form.as_mut().expect("the dialog");
    form.set_text("email", "jane@example.org");
    ok(&mut ctrl);
    let made = line(&ctrl.doc);
    assert_eq!(made.email, "jane@example.org");
    let bytes = write_docx_bytes(&ctrl.doc).expect("saved");
    assert_eq!(line(&read_docx_bytes(&bytes).expect("read")), made);
}

/// One of the certificates for tests, as the file that a user has.
fn certificate(folder: &std::path::Path, name: &str) -> std::path::PathBuf {
    use base64::Engine;
    let text = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/corpus/certificates")
        .join(format!("{name}.txt"));
    let text = std::fs::read_to_string(text).expect("a certificate");
    let text: String = text.split_whitespace().collect();
    let bytes = base64::engine::general_purpose::STANDARD.decode(text);
    let path = folder.join(format!("{name}.pfx"));
    std::fs::write(&path, bytes.expect("base64")).expect("written");
    path
}

fn screen(ctrl: &AppController) -> Vec<String> {
    let front = build_word_ui_frame(ctrl).front;
    let text = |c| match c {
        UiDrawCmd::Text { text, .. } => Some(text),
        _ => None,
    };
    front.into_iter().filter_map(text).collect()
}

fn error(ctrl: &AppController) -> String {
    let form = ctrl.form.as_ref().expect("the dialog");
    form.error.clone().unwrap_or_default()
}

fn reopened(path: &std::path::Path) -> AppController {
    let mut ctrl = blank();
    assert!(ctrl.open_file_path(path));
    ctrl
}

#[test]
fn a_document_is_signed_on_its_line() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut ctrl = blank();
    ctrl.settings_path = Some(folder.path().join("settings.json"));
    write(&mut ctrl, "The contract");
    word(&mut ctrl, WordCommand::Form(FormKind::Signature));
    write(&mut ctrl, "Jane Doe");
    ok(&mut ctrl);

    // Enter on the line asks for the name and the certificate.
    press(&mut ctrl, UiKey::Enter);
    assert_eq!(ctrl.form.as_ref().map(|f| f.kind), Some(FormKind::Sign));
    ok(&mut ctrl);
    assert!(
        error(&ctrl).contains("Save the document"),
        "{}",
        error(&ctrl)
    );
    press(&mut ctrl, UiKey::Escape);
    let path = folder.path().join("contract.docx");
    assert!(ctrl.save_file_path(&path));
    word(&mut ctrl, WordCommand::Form(FormKind::Sign));
    ok(&mut ctrl);
    assert!(error(&ctrl).contains("Type your name"), "{}", error(&ctrl));
    write(&mut ctrl, "J. Doe");
    ok(&mut ctrl);
    assert!(error(&ctrl).contains("certificate"), "{}", error(&ctrl));

    // Choose the file with the certificate.
    button(&mut ctrl, "file");
    let file = certificate(folder.path(), "new-pfx");
    choose(&mut ctrl, &file);
    let form = ctrl.form.as_ref().expect("still there");
    assert_eq!(form.chosen_text("with"), Some("new-pfx"));
    write(&mut ctrl, "wrong");
    ok(&mut ctrl);
    assert!(error(&ctrl).contains("password"), "{}", error(&ctrl));
    let form = ctrl.form.as_mut().expect("still there");
    form.set_text("password", "secret");
    ok(&mut ctrl);
    assert!(ctrl.form.is_none(), "{}", error(&ctrl));

    // The file is signed, and the line shows by whom.
    let mut again = reopened(&path);
    let [signature] = again.doc.signatures() else {
        panic!("one signature")
    };
    assert_eq!(signature.state, kata_model::SignatureState::Valid);
    assert_eq!(
        (signature.text.as_str(), signature.signer.as_str()),
        ("J. Doe", "Test Signer")
    );
    let signed_line = |doc: &Document| match graphics(doc).remove(0).0 {
        Graphic::Signature(line) => line.signed,
        other => panic!("{other:?}"),
    };
    for doc in [&ctrl.doc, &again.doc] {
        let signed = signed_line(doc).expect("signed");
        assert!(signed.is_valid);
        assert_eq!(signed.text, "J. Doe");
    }
    assert!(
        screen(&again)
            .iter()
            .any(|t| t.contains("This document is signed"))
    );

    // It cannot be changed, and saving it writes the very same file.
    let before = std::fs::read(&path).expect("a file");
    write(&mut again, "x");
    assert_eq!(again.doc.signatures().len(), 1);
    let copy = folder.path().join("copy.docx");
    assert!(again.save_file_path(&copy));
    assert_eq!(std::fs::read(&copy).expect("a file"), before);

    // After somebody changed the file, it says so.
    let xml = String::from_utf8(part(&before, "word/document.xml").expect("a document"));
    let xml = xml.expect("text").replace("The contract", "Another one");
    let forged = folder.path().join("forged.docx");
    std::fs::write(&forged, rezip(&before, "word/document.xml", xml.as_bytes())).expect("written");
    let forged = reopened(&forged);
    assert_eq!(
        forged.doc.signatures()[0].state,
        kata_model::SignatureState::Changed
    );
    assert!(!signed_line(&forged.doc).expect("signed").is_valid);
    assert!(
        screen(&forged)
            .iter()
            .any(|t| t.contains("invalid signatures"))
    );

    // Without the signatures it can be changed again.
    word(&mut again, WordCommand::Form(FormKind::Signatures));
    button(&mut again, "remove");
    assert!(again.doc.signatures().is_empty() && again.form.is_none());
    assert_eq!(signed_line(&again.doc), None);
    again.deselect_object();
    write(&mut again, "x");
    assert!(again.save_file_path(&copy));
    let bytes = std::fs::read(&copy).expect("a file");
    assert_eq!(part(&bytes, "_xmlsignatures/sig1.xml"), None);
    let types = String::from_utf8(part(&bytes, "[Content_Types].xml").expect("types"));
    assert!(!types.expect("text").contains("xmlsignatures"));
    let read = read_docx_bytes(&bytes).expect("read");
    assert_eq!(read.signatures().len(), 0);
}

#[test]
fn a_certificate_is_made_and_signs_without_a_line() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut ctrl = blank();
    ctrl.settings_path = Some(folder.path().join("settings.json"));
    write(&mut ctrl, "Letter");
    let path = folder.path().join("letter.docx");
    assert!(ctrl.save_file_path(&path));
    word(&mut ctrl, WordCommand::Form(FormKind::Sign));
    button(&mut ctrl, "make");
    let form = ctrl.form.as_mut().expect("the second dialog");
    assert_eq!(form.kind, FormKind::NewCertificate);
    form.set_text("name", "Zoë Müller/2");
    ok(&mut ctrl);
    let form = ctrl.form.as_ref().expect("back at the first");
    assert_eq!(form.kind, FormKind::Sign);
    assert_eq!(form.chosen_text("with"), Some("Zoë Müller_2"));
    write(&mut ctrl, " ");
    let form = ctrl.form.as_ref().expect("still the first");
    assert_eq!(form.kind, FormKind::Sign, "a space presses no button");
    let file = folder.path().join("certificates/Zoë Müller_2.pem");
    assert!(file.is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = file.metadata().expect("a file").permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "only the user can read it");
    }
    ok(&mut ctrl);
    assert!(ctrl.form.is_none(), "{}", error(&ctrl));
    let again = reopened(&path);
    let signature = &again.doc.signatures()[0];
    assert_eq!(signature.signer, "Zoë Müller/2");
    assert!(signature.self_made && signature.in_time && !signature.is_partial);

    // A second person signs the same file; both stay good.
    let other = certificate(folder.path(), "curve-p12");
    word(&mut ctrl, WordCommand::Form(FormKind::Signatures));
    button(&mut ctrl, "more");
    button(&mut ctrl, "file");
    choose(&mut ctrl, &other);
    ok(&mut ctrl);
    assert!(ctrl.form.is_none(), "{}", error(&ctrl));
    let again = reopened(&path);
    let all = again.doc.signatures();
    assert_eq!(all.len(), 2);
    assert!(
        all.iter()
            .all(|s| s.state == kata_model::SignatureState::Valid)
    );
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

fn type_cell(ctrl: &mut AppController, row: usize, col: usize, text: &str) {
    act(ctrl, cell(row, col));
    write(ctrl, text);
    press(ctrl, UiKey::Enter);
}

fn cell(row: usize, col: usize) -> WidgetAction {
    WidgetAction::Form(Box::new(FormAction::Cell("data", row, col)))
}

fn button(ctrl: &mut AppController, key: &'static str) {
    act(ctrl, WidgetAction::Form(Box::new(FormAction::Press(key))));
}

fn shift(ctrl: &mut AppController, key: UiKey) {
    let mods = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    ctrl.handle_event(UiEvent::KeyDown {
        key,
        mods,
        timestamp_ms: 0,
    });
}

fn control(ctrl: &mut AppController, letter: char) {
    let mods = Modifiers {
        ctrl: true,
        ..Modifiers::default()
    };
    ctrl.handle_event(UiEvent::KeyDown {
        key: UiKey::Char(letter),
        mods,
        timestamp_ms: 0,
    });
}

fn formula(ctrl: &AppController) -> String {
    let form = ctrl.form.as_ref().expect("the sheet");
    form.text_of("formula").to_string()
}

#[test]
fn formulas_and_looks_are_made_in_the_dialog() {
    let mut ctrl = blank();
    word(&mut ctrl, WordCommand::Form(FormKind::InsertSheet));
    for (row, texts) in [
        ["Item", "Price", "Count", "Total"],
        ["Apples", "$1.50", "10", "=B2*C2"],
        ["Pears", "$2.25", "4", ""],
        ["Plums", "$0.80", "25", ""],
    ]
    .iter()
    .enumerate()
    {
        for (col, text) in texts.iter().enumerate() {
            type_cell(&mut ctrl, row, col, text);
        }
    }
    // The formula goes down over the marked cells.
    act(&mut ctrl, cell(1, 3));
    shift(&mut ctrl, UiKey::Down);
    shift(&mut ctrl, UiKey::Down);
    control(&mut ctrl, 'd');
    act(&mut ctrl, cell(3, 3));
    assert_eq!(formula(&ctrl), "=B4*C4");
    act(&mut ctrl, cell(4, 3));
    button(&mut ctrl, "sum");
    assert_eq!(formula(&ctrl), "=SUM(D2:D4)");
    // Looks
    act(&mut ctrl, cell(0, 0));
    for _ in 0..3 {
        shift(&mut ctrl, UiKey::Right);
    }
    control(&mut ctrl, 'b');
    let pick = |key, n| WidgetAction::Form(Box::new(FormAction::Choose(key, n)));
    act(&mut ctrl, pick("side", 2));
    act(&mut ctrl, pick("edges", 1));
    let blue = ColorValue::Rgb(Color::rgb(0xDD, 0xEB, 0xF7));
    act(
        &mut ctrl,
        WidgetAction::Form(Box::new(FormAction::Color("fill", Some(blue)))),
    );
    act(&mut ctrl, cell(4, 3));
    button(&mut ctrl, "less");
    ok(&mut ctrl);
    assert!(ctrl.form.is_none(), "{:?}", ctrl.form.map(|f| f.error));
    let made = object(&ctrl.doc);
    assert_eq!(made.cells[1], ["Apples", "$1.50", "10", "$15.00"]);
    assert_eq!(made.cells[4], ["", "", "", "$44.0"]);
    let look = |r: usize, c: usize| &made.view.looks[usize::from(made.view.places[r][c])];
    assert!(look(0, 2).bold && look(0, 2).fill.is_some() && look(0, 2).edges[3].is_some());
    assert!(!look(1, 2).bold);

    // All of it is in the document, and can be changed again.
    let bytes = write_docx_bytes(&ctrl.doc).expect("saved");
    let read = object(&read_docx_bytes(&bytes).expect("read"));
    assert_eq!((&read.cells, &read.view), (&made.cells, &made.view));
    run(&mut ctrl, ObjectCommand::Open);
    act(&mut ctrl, cell(4, 3));
    assert_eq!(formula(&ctrl), "=SUM(D2:D4)");
    type_cell(&mut ctrl, 1, 2, "20");
    // A row in the middle belongs to the sum too.
    act(&mut ctrl, cell(2, 0));
    button(&mut ctrl, "add_row");
    act(&mut ctrl, cell(5, 3));
    assert_eq!(formula(&ctrl), "=SUM(D2:D5)");
    control(&mut ctrl, 'z');
    assert_eq!(formula(&ctrl), "");
    ok(&mut ctrl);
    let again = object(&ctrl.doc);
    assert_eq!(again.cells.len(), 5);
    assert_eq!(again.cells[4][3], "$59.0");
}

#[test]
fn cells_are_copied_with_formulas_and_pointed_at() {
    let mut ctrl = blank();
    word(&mut ctrl, WordCommand::Form(FormKind::InsertSheet));
    for (row, text) in ["1", "2", "3"].iter().enumerate() {
        type_cell(&mut ctrl, row, 0, text);
    }
    // A click on a cell while a formula is typed puts its name in.
    act(&mut ctrl, cell(0, 1));
    write(&mut ctrl, "=");
    act(&mut ctrl, cell(0, 0));
    write(&mut ctrl, "*10");
    assert_eq!(formula(&ctrl), "=A1*10");
    press(&mut ctrl, UiKey::Enter);
    act(&mut ctrl, cell(0, 1));
    control(&mut ctrl, 'c');
    act(&mut ctrl, cell(1, 1));
    shift(&mut ctrl, UiKey::Down);
    control(&mut ctrl, 'v');
    act(&mut ctrl, cell(2, 1));
    assert_eq!(formula(&ctrl), "=A3*10");
    // The mouse marks cells, and Delete empties them.
    act(&mut ctrl, cell(0, 0));
    let place = |ctrl: &AppController, wanted: &WidgetAction| {
        let hits = build_word_ui_frame(ctrl).hits;
        let r = hits
            .iter()
            .find(|h| h.action == *wanted)
            .expect("a cell")
            .rect;
        (r.x + r.w / 2.0, r.y + r.h / 2.0)
    };
    let (from, to) = (place(&ctrl, &cell(0, 0)), place(&ctrl, &cell(1, 1)));
    ctrl.handle_event(UiEvent::PointerDown {
        x: from.0,
        y: from.1,
        clicks: 1,
        mods: Modifiers::default(),
    });
    ctrl.handle_event(UiEvent::PointerMove { x: to.0, y: to.1 });
    ctrl.handle_event(UiEvent::PointerUp { x: to.0, y: to.1 });
    assert_eq!(
        ctrl.form.as_ref().unwrap().part("formula").unwrap().label,
        "Cell A1:B2:"
    );
    press(&mut ctrl, UiKey::Delete);
    type_cell(&mut ctrl, 3, 0, "=SUM(A1:B3)");
    ok(&mut ctrl);
    assert_eq!(
        object(&ctrl.doc).cells,
        [["", ""], ["", ""], ["3", "30"], ["33", ""]]
    );
}

#[test]
fn a_formula_that_cannot_be_read_is_not_taken() {
    let mut ctrl = blank();
    word(&mut ctrl, WordCommand::Form(FormKind::InsertSheet));
    act(&mut ctrl, cell(0, 0));
    write(&mut ctrl, "=1+*2");
    ok(&mut ctrl);
    let form = ctrl.form.as_ref().expect("it stays open");
    assert!(form.error.as_ref().is_some_and(|e| e.contains("A1")));
    type_cell(&mut ctrl, 0, 0, "=A1+1");
    let form = ctrl.form.as_ref().expect("it stays open");
    let error = form.error.clone().unwrap_or_default();
    assert!(error.contains("own result"), "{error}");
}

#[test]
fn sheets_have_tabs_and_names_in_formulas() {
    let mut ctrl = blank();
    word(&mut ctrl, WordCommand::Form(FormKind::InsertSheet));
    type_cell(&mut ctrl, 0, 0, "7");
    button(&mut ctrl, "add_sheet");
    type_cell(&mut ctrl, 0, 0, "=Sheet1!A1*6");
    ok(&mut ctrl);
    assert_eq!(object(&ctrl.doc).cells, [["42"]]);
    run(&mut ctrl, ObjectCommand::Open);
    let pick = WidgetAction::Form(Box::new(FormAction::Choose("sheet", 0)));
    act(&mut ctrl, pick);
    assert_eq!(formula(&ctrl), "7");
    ok(&mut ctrl);
    assert_eq!(object(&ctrl.doc).cells, [["7"]], "the chosen sheet shows");
}
