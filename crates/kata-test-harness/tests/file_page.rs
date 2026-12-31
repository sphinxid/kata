//! The File page and its dialogs, and those for spelling, grammar and similar words.

use std::path::Path;

use kata_model::{DocPos, Document, InlineKind, Numerals, Selection};
use kata_ui::widgets::{BackstageSection, WidgetAction, build_word_ui_frame};
use kata_ui::{
    AppController, FormAction, FormKind as F, LostRequest, LostWork, Modifiers, Prompt, UiEvent,
    UiKey, WordCommand as C,
};

fn blank(lines: &[&str]) -> AppController {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.use_system_clipboard = false;
    (ctrl.viewport_width, ctrl.viewport_height) = (1280, 800);
    for (n, line) in lines.iter().enumerate() {
        if n > 0 {
            key(&mut ctrl, UiKey::Enter, Modifiers::default());
        }
        type_text(&mut ctrl, line);
    }
    ctrl
}

/// One that remembers things in a folder.
fn at_home(lines: &[&str], home: &Path) -> AppController {
    let mut ctrl = blank(lines);
    ctrl.settings_path = Some(home.join("settings.json"));
    ctrl
}

fn type_text(ctrl: &mut AppController, text: &str) {
    ctrl.handle_event(UiEvent::TextInput {
        text: text.into(),
        timestamp_ms: 1,
    });
}

fn key(ctrl: &mut AppController, key: UiKey, mods: Modifiers) {
    ctrl.handle_event(UiEvent::KeyDown {
        key,
        mods,
        timestamp_ms: 1,
    });
}

fn act(ctrl: &mut AppController, action: WidgetAction) {
    ctrl.dispatch_widget_action(action, 0.0, 0.0);
}

fn run(ctrl: &mut AppController, command: C) {
    act(ctrl, WidgetAction::Word(command));
}

fn form(ctrl: &mut AppController, action: FormAction) {
    act(ctrl, WidgetAction::Form(Box::new(action)));
}

fn fill(ctrl: &mut AppController, key: &'static str, text: &str) {
    ctrl.form.as_mut().unwrap().focus_on(key);
    type_text(ctrl, text);
}

fn ok(ctrl: &mut AppController) {
    form(ctrl, FormAction::Ok);
    let error = ctrl.form.as_ref().and_then(|f| f.error.clone());
    assert_eq!(error, None);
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

fn shown(ctrl: &AppController) -> String {
    format!("{:?}", build_word_ui_frame(ctrl).front)
}

fn reopened(ctrl: &AppController) -> Document {
    let bytes = kata_ooxml::write_docx_bytes(&ctrl.doc).unwrap();
    kata_ooxml::read_docx_bytes(&bytes).unwrap()
}

#[test]
fn the_info_page_has_buttons_that_work() {
    let mut c = blank(&["Some text"]);
    act(&mut c, WidgetAction::OpenBackstage(BackstageSection::Info));
    let text = shown(&c);
    for label in [
        "Protect Document",
        "Restrict Editing...",
        "Inspect...",
        "Version History...",
        "Save as Template...",
        "Properties...",
    ] {
        assert!(text.contains(label), "{label}");
    }
    let frame = build_word_ui_frame(&c);
    let wanted = WidgetAction::Word(C::Form(F::Inspect));
    let hit = frame.hits.iter().find(|h| h.action == wanted).unwrap().rect;
    c.handle_event(UiEvent::PointerDown {
        x: hit.x + 5.0,
        y: hit.y + 5.0,
        clicks: 1,
        mods: Modifiers::default(),
    });
    assert!(!c.backstage_open, "the dialog shows above the document");
    assert_eq!(c.form.as_ref().map(|f| f.kind), Some(F::Inspect));
}

#[test]
fn the_inspector_removes_what_is_checked() {
    let mut c = blank(&["Plain secret text", "Second"]);
    c.doc.settings.properties.author = "Ann Example".into();
    c.doc.settings.properties.company = "Example".into();
    let parts = &mut c.doc.passthrough.untouched_parts;
    parts.insert("customXml/item1.xml".into(), b"<a/>".to_vec());
    select(&mut c, 0, 6, 13);
    run(&mut c, C::Form(F::Font(kata_ui::Target::Selection)));
    form(&mut c, FormAction::Toggle("hidden"));
    ok(&mut c);
    let comment = kata_ui::RibbonCommand::AddComment {
        author: "Ann".into(),
        text: "Why?".into(),
    };
    c.handle_event(UiEvent::RibbonAction(comment));
    c.handle_event(UiEvent::RibbonAction(
        kata_ui::RibbonCommand::ToggleTrackChanges,
    ));
    select(&mut c, 1, 0, 6);
    type_text(&mut c, "Third");

    run(&mut c, C::Form(F::Inspect));
    let labels: Vec<_> = c.form.as_ref().unwrap().parts.iter().collect();
    let label = |key| labels.iter().find(|p| p.key == key).unwrap().label.clone();
    assert!(label("comments").ends_with("1 found"));
    assert!(label("properties").ends_with("2 found"));
    assert!(label("margins").ends_with("none found"));
    form(&mut c, FormAction::Ok);
    assert!(
        c.form.as_ref().unwrap().error.is_some(),
        "nothing is checked"
    );
    for key in ["comments", "changes", "properties", "hidden", "custom"] {
        form(&mut c, FormAction::Toggle(key));
    }
    ok(&mut c);
    assert_eq!(texts(&c.doc), ["Plain text", "Third"]);
    assert!(c.doc.changes().is_empty() && c.doc.comments.is_empty());
    let back = reopened(&c);
    assert_eq!(back.settings.properties.author, "");
    let parts = back.passthrough.untouched_parts.keys();
    assert!(!parts.into_iter().any(|name| name.starts_with("customXml")));
    c.handle_event(UiEvent::RibbonAction(kata_ui::RibbonCommand::Undo));
    assert_eq!(texts(&c.doc)[0], "Plain secret text");
}

#[test]
fn every_save_keeps_a_version() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("letter.docx");
    let mut c = at_home(&["One"], home.path());
    for text in [" two", " three"] {
        assert!(c.save_file_path(&path));
        // Saving the same again is no new version.
        assert!(c.save_file_path(&path));
        type_text(&mut c, text);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    run(&mut c, C::Form(F::Versions));
    form(&mut c, FormAction::Choose("versions", 1));
    form(&mut c, FormAction::Ok);
    let refused = c.form.as_ref().unwrap().error.clone().unwrap();
    assert!(refused.contains("Save the document first"));
    form(&mut c, FormAction::Cancel);
    assert!(c.save_file_path(&path));

    run(&mut c, C::Form(F::Versions));
    form(&mut c, FormAction::Choose("versions", 2));
    form(&mut c, FormAction::Press("compare"));
    assert!(c.current_file.is_none(), "the comparison is a new document");
    assert_eq!(c.doc.changes().len(), 1);

    c.dirty_since_save = false;
    assert!(c.open_file_path(&path));
    run(&mut c, C::Form(F::Versions));
    form(&mut c, FormAction::Choose("versions", 2));
    ok(&mut c);
    assert_eq!(texts(&c.doc), ["One"]);
    assert_eq!(c.current_file.as_deref(), Some(&*path));
    assert!(c.dirty_since_save, "the file changes when it is saved");
    assert_eq!(
        texts(&kata_io::open_document_file(&path).unwrap()),
        ["One two three"]
    );

    c.dirty_since_save = false;
    run(&mut c, C::Form(F::Versions));
    form(&mut c, FormAction::Press("forget"));
    run(&mut c, C::Form(F::Versions));
    assert!(shown(&c).contains("There are none yet"));
    form(&mut c, FormAction::Toggle("keep"));
    form(&mut c, FormAction::Cancel);
    assert!(c.save_file_path(&path));
    run(&mut c, C::Form(F::Versions));
    assert!(shown(&c).contains("There are none yet"));
}

#[test]
fn versions_of_a_document_with_a_password_stay_encrypted() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("secret.docx");
    let mut c = at_home(&["Nobody may read this"], home.path());
    run(&mut c, C::Form(F::EncryptFile));
    fill(&mut c, "password", "one");
    fill(&mut c, "again", "one");
    ok(&mut c);
    assert!(c.save_file_path(&path));
    let folder = std::fs::read_dir(home.path().join("versions")).unwrap();
    let folder = folder.flatten().next().unwrap().path();
    let version = std::fs::read_dir(folder).unwrap().flatten().next().unwrap();
    assert!(kata_io::open_document_file(&version.path()).is_err());
    run(&mut c, C::Form(F::Versions));
    form(&mut c, FormAction::Press("open"));
    assert_eq!(texts(&c.doc), ["Nobody may read this"]);
    assert!(
        !c.save_file_path(&home.path().join("copy.txt")),
        "it keeps the password"
    );
}

#[test]
fn templates_of_the_user() {
    let home = tempfile::tempdir().unwrap();
    let mut c = at_home(&["Dear"], home.path());
    c.handle_event(UiEvent::RibbonAction(kata_ui::RibbonCommand::ApplyStyle(
        "Heading1".into(),
    )));
    run(&mut c, C::SaveTemplate);
    let browser = c.file_browser.as_mut().unwrap();
    browser.set_file_name("Letter.dotx");
    act(&mut c, WidgetAction::FileBrowserConfirm);
    assert!(c.file_browser.is_none(), "{:?}", c.status_message);
    assert!(c.current_file.is_none(), "the document stays what it was");

    c.dirty_since_save = false;
    act(&mut c, WidgetAction::OpenBackstage(BackstageSection::New));
    let frame = build_word_ui_frame(&c);
    let mut hits = frame.hits.iter().map(|h| h.action.clone());
    let card = hits.find(|a| matches!(a, WidgetAction::UseTemplate(_)));
    let mut c = at_home(&["Other"], home.path());
    act(&mut c, card.clone().unwrap());
    // It asks about the changes first.
    assert_eq!(texts(&c.doc), ["Other"]);
    act(&mut c, WidgetAction::SaveChangesDiscard);
    assert_eq!(texts(&c.doc), ["Dear"]);
    assert!(c.current_file.is_none() && !c.backstage_open);

    // Styles can be taken from it too.
    let mut c = at_home(&["Other"], home.path());
    run(&mut c, C::Form(F::Template));
    form(&mut c, FormAction::Choose("own", 0));
    form(&mut c, FormAction::Toggle("page"));
    ok(&mut c);
}

#[test]
fn a_document_saves_itself_when_that_is_on() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("auto.docx");
    let mut c = at_home(&["One"], home.path());
    assert!(c.save_file_path(&path));
    type_text(&mut c, " two");
    let wait = |c: &mut AppController, wanted: &str| {
        c.handle_event(UiEvent::TickBlink);
        std::thread::sleep(std::time::Duration::from_millis(5300));
        c.handle_event(UiEvent::TickBlink);
        let saved = kata_io::open_document_file(&path).unwrap();
        assert_eq!(texts(&saved), [wanted]);
    };
    wait(&mut c, "One");
    run(&mut c, C::AutoSave);
    wait(&mut c, "One two");
    assert!(!c.dirty_since_save);
    let kept = std::fs::read_to_string(home.path().join("settings.json")).unwrap();
    assert!(kept.contains("\"auto_save\": true") || kept.contains("\"auto_save\":true"));
}

#[test]
fn lost_work_is_listed() {
    let mut c = blank(&[]);
    run(&mut c, C::Form(F::LostWork));
    assert!(shown(&c).contains("There is no unsaved work"));
    ok(&mut c);
    c.lost_work = vec![LostWork {
        folder: "/lost/1".into(),
        original: Some("/home/me/plan.docx".into()),
        changed: std::time::SystemTime::now(),
    }];
    run(&mut c, C::Form(F::LostWork));
    assert!(shown(&c).contains("plan.docx"));
    c.dirty_since_save = false;
    ok(&mut c);
    assert_eq!(c.lost_request, Some(LostRequest::Recover("/lost/1".into())));
    run(&mut c, C::Form(F::LostWork));
    form(&mut c, FormAction::Press("delete"));
    assert_eq!(c.lost_request, Some(LostRequest::Delete("/lost/1".into())));
}

#[test]
fn pages_become_pictures() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = blank(&["One"]);
    let save = |c: &mut AppController, name: &str| {
        run(c, C::ExportImages);
        let browser = c.file_browser.as_mut().unwrap();
        browser.navigate_to(dir.path().to_path_buf());
        browser.set_file_name(name);
        act(c, WidgetAction::FileBrowserConfirm);
    };
    save(&mut c, "page.png");
    let png = std::fs::read(dir.path().join("page.png")).unwrap();
    assert_eq!(&png[1..4], b"PNG");
    run(&mut c, C::BlankPage);
    save(&mut c, "all.jpg");
    for n in ["all-1.jpg", "all-2.jpg"] {
        assert_eq!(
            std::fs::read(dir.path().join(n)).unwrap()[..2],
            [0xFF, 0xD8]
        );
    }
    assert!(!dir.path().join("all.jpg").exists());
    // The next time it asks before the pictures are replaced.
    save(&mut c, "all.jpg");
    assert!(c.file_browser.as_ref().unwrap().question.is_some());
}

#[test]
fn spelling_and_grammar_go_through_the_document() {
    let home = tempfile::tempdir().unwrap();
    let mut c = at_home(
        &["Teh the the text", "Teh Katanese , and more", "Teh last"],
        home.path(),
    );
    select(&mut c, 0, 0, 3);
    c.handle_event(UiEvent::RibbonAction(kata_ui::RibbonCommand::ToggleBold));
    key(&mut c, UiKey::F(7), Modifiers::default());
    let word = |c: &AppController| {
        let sel = c.doc.selection;
        let p = c.doc.paragraph(sel.head.paragraph).unwrap().plain_text();
        p[sel.anchor.byte_offset..sel.head.byte_offset].to_string()
    };
    assert_eq!(word(&c), "Teh");
    assert_eq!(c.form.as_ref().unwrap().text_of("with"), "The");
    form(&mut c, FormAction::Ok);
    let first = c.doc.paragraph(c.doc.first_paragraph_id()).unwrap();
    assert!(first.plain_text().starts_with("The the the"));
    assert_ne!(first.runs[0].props.bold, kata_model::ToggleProp::default());
    assert_eq!(word(&c), "The the", "a repeated word");
    form(&mut c, FormAction::Press("ignore"));
    assert_eq!(word(&c), "Teh");
    fill(&mut c, "with", "The");
    form(&mut c, FormAction::Press("all"));
    assert_eq!(word(&c), "Katanese");
    form(&mut c, FormAction::Press("add"));
    assert_eq!(word(&c), " ", "before the comma");
    form(&mut c, FormAction::Ok);
    assert!(shown(&c).contains("The check is complete"));
    form(&mut c, FormAction::Ok);
    assert!(c.form.is_none());
    let after = texts(&c.doc);
    assert_eq!(after[1..], ["The Katanese, and more", "The last"]);
    // The next document knows the word.
    let settings = kata_ui::settings::UserSettings::load(&home.path().join("settings.json"));
    let mut c = blank(&["Katanese"]);
    c.use_settings(settings, None);
    assert_eq!(c.spell_issues, []);
}

#[test]
fn a_better_word() {
    let mut c = blank(&["An Important day"]);
    select(&mut c, 0, 5, 5);
    key(
        &mut c,
        UiKey::F(7),
        Modifiers {
            shift: true,
            ..Modifiers::default()
        },
    );
    assert_eq!(c.form.as_ref().unwrap().text_of("word"), "Important");
    form(&mut c, FormAction::Choose("words", 1));
    ok(&mut c);
    assert_eq!(texts(&c.doc), ["An Essential day"]);
    run(&mut c, C::Form(F::Thesaurus));
    fill(&mut c, "word", "xyzzy");
    form(&mut c, FormAction::Press("look"));
    assert!(c.form.as_ref().unwrap().error.is_some());
}

#[test]
fn the_thesaurus_finds_a_word_while_it_is_typed() {
    let mut c = blank(&[""]);
    run(&mut c, C::Form(F::Thesaurus));
    let error = |c: &AppController| c.form.as_ref().unwrap().error.clone();
    assert!(error(&c).is_some_and(|e| e.starts_with("Type a word")));
    fill(&mut c, "word", "computer");
    let first = |c: &AppController| {
        c.form
            .as_ref()
            .unwrap()
            .chosen_text("words")
            .map(str::to_owned)
    };
    assert!(first(&c).is_some(), "{:?}", error(&c));
    assert_eq!(error(&c), None);
    // Enter after typing does not put another word into the text.
    key(&mut c, UiKey::Enter, Modifiers::default());
    assert!(c.form.is_some());
    assert_eq!(texts(&c.doc), [""]);
    form(&mut c, FormAction::Choose("words", 0));
    let word = first(&c).unwrap();
    ok(&mut c);
    assert_eq!(texts(&c.doc), [word]);
}

#[test]
fn the_thesaurus_says_that_it_uses_english() {
    let mut c = blank(&["computer"]);
    select(&mut c, 0, 0, 8);
    c.answer_word_prompt(Prompt::Language, "id-ID");
    run(&mut c, C::Form(F::Thesaurus));
    let form = c.form.as_ref().unwrap();
    assert!(form.chosen_text("words").is_some());
    assert!(form.error.as_ref().is_some_and(|e| e.contains("id-ID")));
}

#[test]
fn a_locked_field_keeps_its_result() {
    let mut c = blank(&["Page "]);
    run(&mut c, C::Form(F::Field));
    fill(&mut c, "code", "NUMPAGES");
    ok(&mut c);
    let id = c.doc.first_paragraph_id();
    select(&mut c, 0, 5, 5);
    run(&mut c, C::LockFields(true));
    let result = |doc: &Document| match &doc.paragraph(id).unwrap().runs[1].content {
        InlineKind::Field {
            cached_result,
            flags,
            ..
        } => (cached_result.clone(), flags.locked),
        other => panic!("{other:?}"),
    };
    assert_eq!(result(&c.doc), ("1".into(), true));
    select(&mut c, 0, 6, 6);
    run(&mut c, C::BlankPage);
    key(&mut c, UiKey::F(9), Modifiers::default());
    assert_eq!(result(&c.doc).0, "1");
    let back = reopened(&c);
    let first = back.paragraph(back.first_paragraph_id()).unwrap();
    assert_eq!(first.runs, c.doc.paragraph(id).unwrap().runs);
    select(&mut c, 0, 5, 5);
    run(&mut c, C::LockFields(false));
    key(&mut c, UiKey::F(9), Modifiers::default());
    assert_ne!(result(&c.doc).0, "1");

    // One field can show its code.
    select(&mut c, 0, 5, 5);
    let line = |c: &AppController| {
        let page = &c.layout.pages[0].display_list;
        format!("{:?}", page.commands).matches("glyph_id").count()
    };
    let before = line(&c);
    c.dirty_since_save = false;
    run(&mut c, C::FieldCodesHere);
    assert!(line(&c) > before);
    assert!(!c.dirty_since_save, "that is only a view");
    run(&mut c, C::FieldCodesHere);
    assert_eq!(line(&c), before);
}

#[test]
fn numbers_can_show_with_other_digits() {
    assert_eq!(Numerals::Hindi.show('3', false), '\u{0663}');
    assert_eq!(Numerals::Context.show('3', false), '3');
    assert_eq!(Numerals::Context.show('3', true), '\u{0663}');
    let mut c = blank(&["Year 2026"]);
    let before = format!("{:?}", c.layout.pages[0].display_list.commands);
    run(&mut c, C::Numerals(Numerals::Hindi));
    let after = format!("{:?}", c.layout.pages[0].display_list.commands);
    assert_ne!(before, after);
    assert_eq!(texts(&c.doc), ["Year 2026"], "the text itself stays");
    run(&mut c, C::Numerals(Numerals::Arabic));
    assert_eq!(
        before,
        format!("{:?}", c.layout.pages[0].display_list.commands)
    );
}
