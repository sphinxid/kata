//! Mail merge, envelopes and labels, as the user goes through the dialogs.

use kata_model::{Block, Comparison, DocPos, Document, MergeKind, Selection};
use kata_ooxml::{read_docx_bytes, write_docx_bytes};
use kata_ui::{
    AppController, FormAction, FormKind, MailCommand, MergeRule, ModalDialogKind, Modifiers, Step,
    UiEvent, UiKey, WidgetAction, WordCommand,
};

fn act(ctrl: &mut AppController, action: WidgetAction) {
    ctrl.dispatch_widget_action(action, 0.0, 0.0);
}

fn mail(ctrl: &mut AppController, command: MailCommand) {
    act(ctrl, WidgetAction::Word(WordCommand::Mail(command)));
}

fn open(ctrl: &mut AppController, kind: FormKind) {
    act(ctrl, WidgetAction::Word(WordCommand::Form(kind)));
    assert!(ctrl.form.is_some(), "{kind:?}: {:?}", ctrl.status_message);
}

fn form(ctrl: &mut AppController, action: FormAction) {
    act(ctrl, WidgetAction::Form(Box::new(action)));
}

fn ok(ctrl: &mut AppController) {
    form(ctrl, FormAction::Ok);
    let error = ctrl.form.as_ref().and_then(|f| f.error.clone());
    assert_eq!(error, None);
}

fn set(ctrl: &mut AppController, key: &'static str, text: &str) {
    ctrl.form.as_mut().unwrap().set_text(key, text);
}

fn pick(ctrl: &mut AppController, key: &'static str, entry: &str) {
    let part = ctrl.form.as_ref().unwrap().part(key).unwrap().input.clone();
    let (kata_ui::Input::Pick { options, .. } | kata_ui::Input::List { options, .. }) = part else {
        panic!("{key} is not a list");
    };
    let at = options.iter().position(|o| o == entry);
    let at = at.unwrap_or_else(|| panic!("{entry} is not in {options:?}"));
    form(ctrl, FormAction::Choose(key, at));
}

fn type_text(ctrl: &mut AppController, text: &str) {
    ctrl.handle_event(UiEvent::TextInput {
        text: text.into(),
        timestamp_ms: 0,
    });
}

fn press(ctrl: &mut AppController, key: UiKey) {
    ctrl.handle_event(UiEvent::KeyDown {
        key,
        mods: Modifiers::default(),
        timestamp_ms: 0,
    });
}

fn text(doc: &Document) -> String {
    let ids = doc.reading_order().into_iter();
    let lines = ids.filter_map(|id| Some(doc.paragraph(id)?.plain_text()));
    lines.collect::<Vec<_>>().join("\n")
}

const PEOPLE: &str = "Title,First Name,Last Name,Company,Address 1,City,State,Postal Code,Country,Amount\n\
    Ms.,Ada,Lovelace,Engines Ltd,12 Square,London,,W1,UK,120\n\
    Mr.,Alan,Turing,,Bletchley Park,Milton Keynes,,MK3,UK,80\n\
    Dr.,Grace,Hopper,Navy,1 Pier,New York,NY,10001,USA,300\n\
    Mr.,Alan,Turing,,Bletchley Park,Milton Keynes,,MK3,UK,80\n\
    ,,Nobody,,,,,,,\n";

/// A window without settings, with a list in a file.
fn with_list() -> (AppController, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("people.csv");
    std::fs::write(&path, PEOPLE).unwrap();
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.use_system_clipboard = false;
    mail(&mut ctrl, MailCommand::UseList);
    let browser = ctrl.file_browser.as_mut().unwrap();
    browser.navigate_to(dir.path().to_path_buf());
    let mut entries = browser.entries.iter();
    browser.selected_entry = entries.position(|e| e.name == "people.csv");
    act(&mut ctrl, WidgetAction::FileBrowserConfirm);
    assert!(ctrl.file_browser.is_none());
    assert_eq!(ctrl.mail.list.rows.len(), 5);
    (ctrl, dir)
}

/// Finishes the merge and returns the new document.
fn finish(ctrl: &mut AppController) -> Document {
    ctrl.dirty_since_save = false;
    open(ctrl, FormKind::FinishMerge { print: false });
    ok(ctrl);
    assert!(ctrl.form.is_none());
    ctrl.doc.assert_invariants();
    ctrl.doc.clone()
}

#[test]
fn letters_with_address_and_greeting() {
    let (mut ctrl, _dir) = with_list();
    open(&mut ctrl, FormKind::AddressBlock);
    pick(&mut ctrl, "country", "Only if it is another than:");
    set(&mut ctrl, "own", "UK");
    ok(&mut ctrl);
    press(&mut ctrl, UiKey::Enter);
    open(&mut ctrl, FormKind::Greeting);
    ok(&mut ctrl);
    press(&mut ctrl, UiKey::Enter);
    type_text(&mut ctrl, "You owe ");
    act(&mut ctrl, WidgetAction::MailInsertField("Amount".into()));
    assert!(
        text(&ctrl.doc).ends_with("You owe «Amount»"),
        "{}",
        text(&ctrl.doc)
    );

    mail(&mut ctrl, MailCommand::Preview);
    let shown = |ctrl: &AppController| {
        let values = ctrl.doc.merge_preview.values().cloned();
        values.collect::<Vec<_>>()
    };
    assert_eq!(
        shown(&ctrl),
        [
            "Ms. Ada Lovelace\nEngines Ltd\n12 Square\nLondon W1",
            "Dear Ms. Lovelace,",
            "120"
        ]
    );
    mail(&mut ctrl, MailCommand::Go(Step::Last));
    assert_eq!(shown(&ctrl)[1], "Dear Nobody,");
    mail(&mut ctrl, MailCommand::Go(Step::Back));
    mail(&mut ctrl, MailCommand::Go(Step::Back));
    assert_eq!(
        shown(&ctrl)[0],
        "Dr. Grace Hopper\nNavy\n1 Pier\nNew York, NY 10001\nUSA"
    );
    // The document itself has not changed, and a saved copy has the fields and the settings.
    assert!(text(&ctrl.doc).contains("«AddressBlock»"));
    let back = read_docx_bytes(&write_docx_bytes(&ctrl.doc).unwrap()).unwrap();
    assert_eq!(text(&back), text(&ctrl.doc));
    assert_eq!(back.settings.merge, ctrl.doc.settings.merge);

    let merged = finish(&mut ctrl);
    assert_eq!(merged.sections.len(), 5);
    let all = text(&merged);
    assert!(all.contains("Mr. Alan Turing\nBletchley Park\nMilton Keynes MK3\nDear Mr. Turing,"));
    assert!(
        all.contains("USA") && !all.contains("UK") && !all.contains('«'),
        "{all}"
    );
    assert_eq!(merged.settings.merge, None);
}

#[test]
fn recipients_are_chosen_sorted_and_filtered() {
    let (mut ctrl, _dir) = with_list();
    mail(&mut ctrl, MailCommand::EditRecipients);
    // One box by hand
    form(&mut ctrl, FormAction::Tick("people", Some(4)));
    form(&mut ctrl, FormAction::Press("twice"));
    let doubles = ctrl.form.as_ref().unwrap().grid_of("people").unwrap();
    assert_eq!(doubles.rows.len(), 2);
    form(&mut ctrl, FormAction::Tick("people", Some(1)));
    ok(&mut ctrl);
    form(&mut ctrl, FormAction::Press("filter"));
    pick(&mut ctrl, "c0", "Amount");
    pick(&mut ctrl, "w0", Comparison::ALL[3].1);
    set(&mut ctrl, "v0", "100");
    pick(&mut ctrl, "o1", "Or");
    pick(&mut ctrl, "c1", "City");
    pick(&mut ctrl, "w1", "Contains");
    set(&mut ctrl, "v1", "keynes");
    ok(&mut ctrl);
    form(&mut ctrl, FormAction::Press("sort"));
    pick(&mut ctrl, "s0", "Amount");
    ok(&mut ctrl);
    // A click on the head of the column turns the order around.
    form(&mut ctrl, FormAction::Head("people", 9));
    let grid = ctrl.form.as_ref().unwrap().grid_of("people").unwrap();
    assert_eq!(grid.sorted, Some((9, true)));
    let names: Vec<&str> = grid.rows.iter().map(|r| r[2].as_str()).collect();
    assert_eq!(names, ["Hopper", "Lovelace", "Turing", "Turing"]);
    assert_eq!(grid.ticks.as_deref(), Some(&[true, true, true, false][..]));
    form(&mut ctrl, FormAction::Press("find"));
    set(&mut ctrl, "find", "square");
    ok(&mut ctrl);
    assert_eq!(
        ctrl.form.as_ref().unwrap().grid_of("people").unwrap().at.0,
        1
    );
    ok(&mut ctrl);
    assert_eq!(ctrl.recipients(), [2, 0, 1]);

    let back = read_docx_bytes(&write_docx_bytes(&ctrl.doc).unwrap()).unwrap();
    assert_eq!(back.settings.merge, ctrl.doc.settings.merge);
    act(&mut ctrl, WidgetAction::MailInsertField("Last Name".into()));
    assert_eq!(text(&finish(&mut ctrl)), "Hopper\nLovelace\nTuring");
}

#[test]
fn only_some_records_are_merged() {
    let (mut ctrl, _dir) = with_list();
    act(
        &mut ctrl,
        WidgetAction::MailInsertField("First Name".into()),
    );
    open(&mut ctrl, FormKind::GoToRecipient);
    set(&mut ctrl, "at", "3");
    ok(&mut ctrl);
    assert_eq!((ctrl.mail.at, ctrl.mail.preview), (2, true));
    open(&mut ctrl, FormKind::FindRecipient);
    set(&mut ctrl, "find", "turing");
    ok(&mut ctrl);
    assert_eq!(ctrl.mail.at, 3);
    let before = ctrl.doc.clone();
    ctrl.dirty_since_save = true;
    open(&mut ctrl, FormKind::FinishMerge { print: false });
    pick(&mut ctrl, "which", "From ... to ...");
    set(&mut ctrl, "from", "3");
    set(&mut ctrl, "to", "2");
    form(&mut ctrl, FormAction::Ok);
    assert!(ctrl.form.as_ref().unwrap().error.is_some());
    set(&mut ctrl, "from", "2");
    set(&mut ctrl, "to", "3");
    form(&mut ctrl, FormAction::Ok);
    // Work that was not saved is not lost.
    assert!(
        ctrl.form
            .as_ref()
            .unwrap()
            .error
            .as_ref()
            .unwrap()
            .contains("Save")
    );
    assert_eq!(ctrl.doc.paragraphs, before.paragraphs);
    ctrl.dirty_since_save = false;
    ok(&mut ctrl);
    assert_eq!(text(&ctrl.doc), "Alan\nGrace");
    assert!(ctrl.dirty_since_save);
}

#[test]
fn rules_decide() {
    let (mut ctrl, _dir) = with_list();
    mail(&mut ctrl, MailCommand::Start(Some(MergeKind::Directory)));
    open(&mut ctrl, FormKind::MergeRule(MergeRule::SkipIf));
    pick(&mut ctrl, "column", "Company");
    pick(&mut ctrl, "comparison", "Is blank");
    ok(&mut ctrl);
    act(&mut ctrl, WidgetAction::MailInsertField("Last Name".into()));
    type_text(&mut ctrl, " ");
    open(&mut ctrl, FormKind::MergeRule(MergeRule::If));
    pick(&mut ctrl, "column", "Amount");
    pick(&mut ctrl, "comparison", "Greater than");
    set(&mut ctrl, "value", "200");
    set(&mut ctrl, "then", "is \"rich\"");
    set(&mut ctrl, "else", "is not");
    ok(&mut ctrl);
    type_text(&mut ctrl, " ");
    mail(&mut ctrl, MailCommand::Insert("MERGESEQ"));
    type_text(&mut ctrl, " ");
    open(&mut ctrl, FormKind::MergeRule(MergeRule::FillIn));
    form(&mut ctrl, FormAction::Ok);
    assert!(
        ctrl.form.as_ref().unwrap().error.is_some(),
        "it needs a question"
    );
    set(&mut ctrl, "prompt", "Which day?");
    set(&mut ctrl, "usual", "Monday");
    ok(&mut ctrl);
    let back = read_docx_bytes(&write_docx_bytes(&ctrl.doc).unwrap()).unwrap();
    assert_eq!(text(&back), text(&ctrl.doc));
    assert_eq!(back.paragraphs.values().next().unwrap().runs.len(), {
        ctrl.doc.paragraphs.values().next().unwrap().runs.len()
    });
    ctrl.dirty_since_save = false;
    open(&mut ctrl, FormKind::FinishMerge { print: false });
    assert_eq!(ctrl.form.as_ref().unwrap().text_of("q0"), "Monday");
    set(&mut ctrl, "q0", "Friday");
    ok(&mut ctrl);
    assert_eq!(
        text(&ctrl.doc),
        "Lovelace is not 1 Friday\nHopper is \"rich\" 2 Friday"
    );
}

#[test]
fn a_list_is_typed_in() {
    let dir = tempfile::tempdir().unwrap();
    let mut ctrl = AppController::new_blank_deterministic();
    open(&mut ctrl, FormKind::NewList);
    form(&mut ctrl, FormAction::Press("columns"));
    pick(&mut ctrl, "columns", "First Name");
    set(&mut ctrl, "name", "Pet");
    form(&mut ctrl, FormAction::Press("add"));
    pick(&mut ctrl, "columns", "Title");
    form(&mut ctrl, FormAction::Press("delete"));
    ok(&mut ctrl);
    form(&mut ctrl, FormAction::Cell("people", 0, 0));
    for (n, value) in ["Ann", "Rex", "Lee"].into_iter().enumerate() {
        if n > 0 {
            press(&mut ctrl, UiKey::Tab);
        }
        type_text(&mut ctrl, value);
    }
    form(&mut ctrl, FormAction::Press("add"));
    type_text(&mut ctrl, "Bo, Jr.");
    // Giving up on the file name does not lose the list.
    form(&mut ctrl, FormAction::Ok);
    assert!(ctrl.file_browser.is_some());
    press(&mut ctrl, UiKey::Escape);
    assert!(ctrl.form.is_some() && ctrl.file_browser.is_none());
    form(&mut ctrl, FormAction::Ok);
    let browser = ctrl.file_browser.as_mut().unwrap();
    browser.navigate_to(dir.path().to_path_buf());
    browser.name = kata_ui::TextField::new("friends");
    act(&mut ctrl, WidgetAction::FileBrowserConfirm);
    assert!(ctrl.form.is_none(), "{:?}", ctrl.status_message);
    let saved = std::fs::read_to_string(dir.path().join("friends.csv")).unwrap();
    assert!(saved.starts_with("First Name,Pet,Last Name,"), "{saved}");
    assert!(saved.contains("\nAnn,Rex,Lee,") && saved.contains("\n\"Bo, Jr.\",,"));

    // Changing it later writes the same file.
    mail(&mut ctrl, MailCommand::EditRecipients);
    form(&mut ctrl, FormAction::Tick("people", Some(1)));
    form(&mut ctrl, FormAction::Press("edit"));
    form(&mut ctrl, FormAction::Cell("people", 0, 1));
    type_text(&mut ctrl, "Tom");
    ok(&mut ctrl);
    let grid = ctrl.form.as_ref().unwrap().grid_of("people").unwrap();
    assert_eq!(grid.rows[0][1], "Tom");
    ok(&mut ctrl);
    let saved = std::fs::read_to_string(dir.path().join("friends.csv")).unwrap();
    assert!(saved.contains("Ann,Tom,Lee"));
    assert_eq!(ctrl.recipients(), [0]);
}

#[test]
fn lists_come_from_workbooks_and_documents() {
    use kata_ooxml::sheet::{Cell, Sheet, write_workbook};
    let dir = tempfile::tempdir().unwrap();
    let book = write_workbook(&Sheet {
        name: "Staff".into(),
        rows: vec![
            vec![Cell::Text("Name".into()), Cell::Text("Age".into())],
            vec![Cell::Text("Ann".into()), Cell::Number(41.0)],
        ],
    });
    let path = dir.path().join("staff.xlsx");
    std::fs::write(&path, book.unwrap()).unwrap();
    let lists = kata_io::read_recipient_lists(&path).unwrap();
    assert_eq!((lists.len(), lists[0].name.as_str()), (1, "Staff"));
    assert_eq!(lists[0].list.rows, [["Ann", "41"]]);

    let mut ctrl = AppController::new_blank_deterministic();
    open(&mut ctrl, FormKind::InsertTable);
    set(&mut ctrl, "columns", "2");
    set(&mut ctrl, "rows", "2");
    ok(&mut ctrl);
    for value in ["Name", "Age", "Bo", "7"] {
        type_text(&mut ctrl, value);
        press(&mut ctrl, UiKey::Tab);
    }
    let path = dir.path().join("staff.docx");
    std::fs::write(&path, write_docx_bytes(&ctrl.doc).unwrap()).unwrap();
    let lists = kata_io::read_recipient_lists(&path).unwrap();
    assert_eq!(lists[0].list.rows, [["Bo", "7"]]);
    let path = dir.path().join("broken.xlsx");
    std::fs::write(&path, "no zip").unwrap();
    assert!(kata_io::read_recipient_lists(&path).is_err());
}

#[test]
fn labels_for_everybody() {
    let (mut ctrl, dir) = with_list();
    mail(&mut ctrl, MailCommand::Start(Some(MergeKind::Labels)));
    pick(&mut ctrl, "product", "5160 Address Labels");
    ok(&mut ctrl);
    assert_eq!(ctrl.doc.tables.len(), 1);
    assert_eq!(ctrl.layout.pages.len(), 1, "a sheet is one page");
    // The list belongs to the document that was open; the empty one became the labels.
    assert_eq!(
        ctrl.doc.settings.merge.as_ref().unwrap().kind,
        MergeKind::Labels
    );
    assert_ne!(ctrl.doc.settings.merge.as_ref().unwrap().source, "");
    open(&mut ctrl, FormKind::AddressBlock);
    ok(&mut ctrl);
    mail(&mut ctrl, MailCommand::UpdateLabels);
    let all = text(&ctrl.doc);
    assert_eq!(all.matches("«AddressBlock»").count(), 30);
    assert_eq!(all.matches("«Next Record»").count(), 29);
    let merged = finish(&mut ctrl);
    let all = text(&merged);
    assert_eq!(all.matches("Alan Turing").count(), 2);
    assert!(all.contains("Nobody") && !all.contains('«'), "{all}");
    assert_eq!(ctrl.layout.pages.len(), 1);
    drop(dir);
}

#[test]
fn envelopes_and_label_sheets() {
    let mut ctrl = AppController::new_blank_deterministic();
    for line in ["Ann Lee", "12 Main St", "Springfield, IL 62701"] {
        type_text(&mut ctrl, line);
        press(&mut ctrl, UiKey::Enter);
    }
    press(&mut ctrl, UiKey::Enter);
    type_text(&mut ctrl, "Dear Ann,");
    let before = ctrl.doc.clone();
    open(&mut ctrl, FormKind::Envelope);
    let address = ctrl.form.as_ref().unwrap().text_of("delivery").to_string();
    assert_eq!(address, "Ann Lee\n12 Main St\nSpringfield, IL 62701");
    set(&mut ctrl, "sender", "Bo\n1 Side St");
    ok(&mut ctrl);
    assert_eq!(ctrl.settings.address, "Bo\n1 Side St");
    assert_eq!(ctrl.doc.sections.len(), 2);
    let page = &ctrl.doc.sections[0].props;
    assert_eq!((page.page_width.0, page.page_height.0), (13_680, 5940));
    assert!(text(&ctrl.doc).starts_with("Bo\n1 Side St\nAnn Lee\n12 Main St"));
    assert_eq!(ctrl.layout.pages.len(), 2);
    // A second time changes the envelope and does not add another one.
    open(&mut ctrl, FormKind::Envelope);
    set(&mut ctrl, "delivery", "Cy\n3 End St");
    ok(&mut ctrl);
    assert_eq!(ctrl.doc.sections.len(), 2);
    assert!(text(&ctrl.doc).starts_with("Bo\n1 Side St\nCy\n3 End St\nAnn Lee"));
    let back = read_docx_bytes(&write_docx_bytes(&ctrl.doc).unwrap()).unwrap();
    assert_eq!(back.sections[0].props.page_width.0, 13_680);
    ctrl.doc.assert_invariants();
    for _ in 0..2 {
        act(
            &mut ctrl,
            WidgetAction::Ribbon(kata_ui::RibbonCommand::Undo),
        );
    }
    assert_eq!(text(&ctrl.doc), text(&before));

    ctrl.dirty_since_save = false;
    open(&mut ctrl, FormKind::Labels);
    pick(&mut ctrl, "which", "Single label");
    set(&mut ctrl, "row", "2");
    set(&mut ctrl, "column", "3");
    form(&mut ctrl, FormAction::Press("options"));
    pick(&mut ctrl, "vendor", "Avery A4/A5");
    pick(&mut ctrl, "product", "L7160 Address Labels");
    ok(&mut ctrl);
    ok(&mut ctrl);
    let table = ctrl.doc.tables.values().next().unwrap();
    assert_eq!((table.rows.len(), table.grid_cols.len()), (7, 5));
    let Block::Paragraph(id) = table.rows[1].cells[4].blocks[0] else {
        panic!("no text");
    };
    assert!(
        ctrl.doc
            .paragraph(id)
            .unwrap()
            .plain_text()
            .starts_with("Ann Lee")
    );
    assert_eq!(text(&ctrl.doc).matches("Ann Lee").count(), 1);
    assert_eq!(ctrl.layout.pages.len(), 1);
}

#[test]
fn problems_are_told() {
    let mut ctrl = AppController::new_blank_deterministic();
    act(
        &mut ctrl,
        WidgetAction::Word(WordCommand::Form(FormKind::CheckMerge)),
    );
    assert!(ctrl.form.is_none());
    assert_eq!(ctrl.modal_dialog, Some(ModalDialogKind::Problem));

    let (mut ctrl, dir) = with_list();
    act(&mut ctrl, WidgetAction::MailInsertField("Shoe Size".into()));
    open(&mut ctrl, FormKind::CheckMerge);
    let problems = ctrl.form.as_ref().unwrap().part("problems").unwrap();
    assert!(format!("{:?}", problems.input).contains("Shoe Size"));
    press(&mut ctrl, UiKey::Escape);
    // A list that is gone is said, and nothing breaks.
    let saved = write_docx_bytes(&ctrl.doc).unwrap();
    drop(dir);
    let doc = read_docx_bytes(&saved).unwrap();
    ctrl.replace_document(doc);
    ctrl.relayout();
    mail(&mut ctrl, MailCommand::Preview);
    assert_eq!(ctrl.modal_dialog, Some(ModalDialogKind::Problem));
    assert!(!ctrl.mail.preview);
}

#[test]
fn an_existing_field_is_changed() {
    let (mut ctrl, _dir) = with_list();
    open(&mut ctrl, FormKind::Greeting);
    ok(&mut ctrl);
    let id = ctrl.doc.first_paragraph_id();
    ctrl.doc.selection = Selection::caret(DocPos::body(id, 3));
    open(&mut ctrl, FormKind::Greeting);
    pick(&mut ctrl, "before", "To");
    ok(&mut ctrl);
    assert_eq!(text(&ctrl.doc), "«GreetingLine»");
    mail(&mut ctrl, MailCommand::Preview);
    let shown: Vec<_> = ctrl.doc.merge_preview.values().collect();
    assert_eq!(shown, ["To Ms. Lovelace,"]);
}

#[test]
fn another_window_takes_a_document_over() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("handover").join("1-2");
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("Letters.docx");
    let mut first = AppController::new_blank_deterministic();
    type_text(&mut first, "Hello");
    std::fs::write(&path, write_docx_bytes(&first.doc).unwrap()).unwrap();
    let mut second = AppController::new_blank_deterministic();
    assert!(second.open_untitled(&path));
    assert_eq!(text(&second.doc), "Hello");
    assert!(second.current_file.is_none() && second.dirty_since_save);
    assert!(!folder.exists());
    // A file from elsewhere stays.
    let own = dir.path().join("own.docx");
    std::fs::write(&own, write_docx_bytes(&first.doc).unwrap()).unwrap();
    assert!(second.open_untitled(&own));
    assert!(own.exists());
}
