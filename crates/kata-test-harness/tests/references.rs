//! Captions, cross-references, citations, notes, indexes and the other lists of long documents.

use kata_layout::LayoutEngine;
use kata_model::{
    Block, CitationStyle, DocPos, Document, InlineKind, NotePlace, NoteRestart, NumFmt, Paragraph,
    ParagraphProps, Selection,
};
use kata_primitives::NodeId;
use kata_ui::widgets::{WidgetAction, build_word_ui_frame};
use kata_ui::{
    AppController, FormAction, FormKind as F, Input, Modifiers, RibbonCommand, UiEvent, UiKey,
    WordCommand as C,
};

fn document(texts: &[&str]) -> AppController {
    let mut doc = Document::new_empty();
    let mut ids = Vec::new();
    for text in texts {
        let id = doc.alloc_node_id();
        let p = Paragraph::with_text(id, *text, ParagraphProps::default());
        doc.paragraphs.insert(id, p);
        ids.push(id);
    }
    doc.paragraphs.remove(&NodeId(1));
    doc.sections[0].blocks = ids.iter().map(|id| Block::Paragraph(*id)).collect();
    doc.selection = Selection::caret(DocPos::body(ids[0], 0));
    let mut ctrl = AppController::new(doc, kata_layout::LayoutEngine::deterministic());
    ctrl.use_system_clipboard = false;
    ctrl.viewport_width = 1280;
    ctrl.viewport_height = 800;
    ctrl.relayout();
    ctrl
}

fn open(ctrl: &mut AppController, kind: F) {
    ctrl.dispatch_widget_action(WidgetAction::OpenForm(kind), 0.0, 0.0);
    let is = ctrl.form.as_ref().map(|f| f.kind);
    assert_eq!(is, Some(kind), "{:?}", ctrl.status_message);
}

fn act(ctrl: &mut AppController, action: FormAction) {
    ctrl.dispatch_widget_action(WidgetAction::Form(Box::new(action)), 0.0, 0.0);
}

fn choose(ctrl: &mut AppController, key: &'static str, name: &str) {
    let form = ctrl.form.as_ref().unwrap();
    let options = match &form.part(key).expect(key).input {
        Input::Pick { options, .. } | Input::List { options, .. } => options.clone(),
        other => panic!("{key} is {other:?}"),
    };
    let at = options.iter().position(|o| o == name);
    let at = at.unwrap_or_else(|| panic!("{name} is not in {options:?}"));
    act(ctrl, FormAction::Choose(key, at));
}

/// Types into a field as a person would: click it, then write over what is selected.
fn fill(ctrl: &mut AppController, key: &'static str, text: &str) {
    ctrl.form.as_mut().unwrap().focus_on(key);
    ctrl.handle_event(UiEvent::TextInput {
        text: text.into(),
        timestamp_ms: 0,
    });
}

fn ok(ctrl: &mut AppController) {
    act(ctrl, FormAction::Ok);
    let error = ctrl.form.as_ref().and_then(|f| f.error.clone());
    assert!(error.is_none(), "{error:?}");
}

fn key(ctrl: &mut AppController, key: UiKey, mods: Modifiers) {
    ctrl.handle_event(UiEvent::KeyDown {
        key,
        mods,
        timestamp_ms: 0,
    });
}

fn run(ctrl: &mut AppController, command: C) {
    ctrl.dispatch_widget_action(WidgetAction::Word(command), 0.0, 0.0);
}

fn press(ctrl: &mut AppController, button: &'static str) {
    act(ctrl, FormAction::Press(button));
}

fn check(ctrl: &mut AppController, key: &'static str, on: bool) {
    if ctrl.form.as_ref().unwrap().is_on(key) != on {
        act(ctrl, FormAction::Toggle(key));
    }
}

fn type_text(ctrl: &mut AppController, text: &str) {
    ctrl.handle_event(UiEvent::TextInput {
        text: text.into(),
        timestamp_ms: 0,
    });
}

/// Lines with marks and fields as they show.
fn shown(ctrl: &AppController) -> Vec<String> {
    let text = |id: &NodeId| {
        let p = ctrl.doc.paragraph(*id).unwrap();
        p.visible_text().trim().to_string()
    };
    ctrl.doc.ordered_paragraph_ids().iter().map(text).collect()
}

fn line(ctrl: &AppController, text: &str) -> NodeId {
    let mut all = ctrl.doc.ordered_paragraph_ids().into_iter();
    all.find(|id| {
        ctrl.doc
            .paragraph(*id)
            .unwrap()
            .visible_text()
            .contains(text)
    })
    .unwrap_or_else(|| panic!("{text} is not in {:?}", shown(ctrl)))
}

fn caret(ctrl: &mut AppController, text: &str, at: usize) {
    ctrl.doc.selection = Selection::caret(DocPos::body(line(ctrl, text), at));
}

fn mark(ctrl: &mut AppController, text: &str) {
    let id = line(ctrl, text);
    let start = ctrl
        .doc
        .paragraph(id)
        .unwrap()
        .plain_text()
        .find(text)
        .unwrap();
    ctrl.doc.selection = Selection {
        anchor: DocPos::body(id, start),
        head: DocPos::body(id, start + text.len()),
    };
}

fn style(ctrl: &mut AppController, text: &str, style: &str) {
    caret(ctrl, text, 0);
    ctrl.handle_event(UiEvent::RibbonAction(RibbonCommand::ApplyStyle(
        style.into(),
    )));
}

fn codes(doc: &Document) -> Vec<String> {
    let ids = doc.ordered_paragraph_ids();
    let runs = ids.iter().flat_map(|id| &doc.paragraph(*id).unwrap().runs);
    runs.filter_map(|r| match &r.content {
        InlineKind::Field { code, .. } => Some(code.clone()),
        _ => None,
    })
    .collect()
}

fn undo(ctrl: &mut AppController) {
    ctrl.handle_event(UiEvent::RibbonAction(RibbonCommand::Undo));
}

fn saved(ctrl: &AppController) -> AppController {
    let bytes = kata_ooxml::write_docx_bytes(&ctrl.doc).unwrap();
    let mut back = AppController::new(
        kata_ooxml::read_docx_bytes(&bytes).unwrap(),
        LayoutEngine::deterministic(),
    );
    back.use_system_clipboard = false;
    back.relayout();
    back
}

const ALL: [F; 17] = [
    F::Caption,
    F::NewLabel,
    F::CrossReference,
    F::Notes,
    F::ConvertNotes,
    F::Contents,
    F::Figures,
    F::Index,
    F::MarkIndex,
    F::MarkAuthority,
    F::Authorities,
    F::Source,
    F::ManageSources,
    F::Placeholder,
    F::Field,
    F::Properties,
    F::Organizer,
];

#[test]
fn every_dialog_fits_and_closes_without_a_change() {
    for size in [(1280, 800), (900, 600)] {
        for kind in ALL {
            let mut c = document(&["one two", "three"]);
            (c.viewport_width, c.viewport_height) = size;
            let before = c.doc.clone();
            open(&mut c, kind);
            let frame = build_word_ui_frame(&c);
            let mut found = 0;
            for hit in &frame.hits {
                let WidgetAction::Form(action) = &hit.action else {
                    continue;
                };
                if matches!(**action, FormAction::Ok | FormAction::Cancel) {
                    found += 1;
                    let (x, y) = (hit.rect.x + hit.rect.w, hit.rect.y + hit.rect.h);
                    assert!(
                        x < size.0 as f32 && y < size.1 as f32,
                        "{kind:?} at {size:?}: {:?}",
                        hit.rect
                    );
                }
            }
            assert!(found >= 1, "{kind:?} has no buttons");
            key(&mut c, UiKey::Escape, Modifiers::default());
            assert!(c.form.is_none(), "{kind:?}");
            assert_eq!(c.doc.paragraphs, before.paragraphs, "{kind:?}");
            assert_eq!(c.doc.settings, before.settings, "{kind:?}");
        }
    }
}

#[test]
fn captions_count_and_follow_the_chapter() {
    let mut c = document(&["Start", "one", "Next", "two", "three"]);
    style(&mut c, "Start", "Heading1");
    style(&mut c, "Next", "Heading1");
    for (at, text) in [("two", ": B"), ("one", ": A"), ("three", ": C")] {
        caret(&mut c, at, 0);
        open(&mut c, F::Caption);
        type_text(&mut c, text);
        choose(&mut c, "position", "Below selected item");
        ok(&mut c);
    }
    let all = shown(&c);
    let captions = ["Figure 1: A", "Figure 2: B", "Figure 3: C"];
    assert_eq!([&all[2], &all[5], &all[7]], captions);
    undo(&mut c);
    assert_eq!(shown(&c).len(), 7, "one step for a caption");

    // The dialog shows the number that comes next, and own labels can be added there.
    caret(&mut c, "three", 0);
    open(&mut c, F::Caption);
    assert_eq!(c.form.as_ref().unwrap().text_of("caption"), "Figure 3");
    press(&mut c, "new_label");
    type_text(&mut c, "Map");
    ok(&mut c);
    let form = c.form.as_ref().unwrap();
    assert_eq!(form.kind, F::Caption);
    assert_eq!(form.text_of("caption"), "Map 1");
    choose(&mut c, "format", "A, B, C, ...");
    choose(&mut c, "position", "Above selected item");
    ok(&mut c);
    let all = shown(&c);
    assert_eq!(all[6..], ["Map A", "three"]);
    assert_eq!(c.settings.caption_labels, ["Map"]);

    // Numbers with chapters start again behind each heading.
    let mut c = document(&["Start", "one", "Next", "two"]);
    style(&mut c, "Start", "Heading1");
    style(&mut c, "Next", "Heading1");
    run(&mut c, C::ListDesign(4));
    for at in ["one", "two", "two"] {
        caret(&mut c, at, 0);
        open(&mut c, F::Caption);
        choose(&mut c, "position", "Below selected item");
        check(&mut c, "chapter", true);
        ok(&mut c);
    }
    let all = shown(&c);
    let numbers: Vec<&String> = all.iter().filter(|t| t.starts_with("Figure")).collect();
    assert_eq!(
        numbers,
        ["Figure 1-1", "Figure 2-1", "Figure 2-2"],
        "{all:?}"
    );
    // Only the style has the list, and still the numbers are there after saving.
    let mut back = saved(&c);
    assert_eq!(back.doc.list_labels().len(), 2);
    key(&mut back, UiKey::F(9), Modifiers::default());
    assert_eq!(shown(&back), all);
}

#[test]
fn cross_references_follow_what_they_refer_to() {
    let mut c = document(&["Start", "one", "Later", "see: "]);
    style(&mut c, "Later", "Heading1");
    caret(&mut c, "one", 0);
    open(&mut c, F::Caption);
    type_text(&mut c, ": Cats");
    choose(&mut c, "position", "Below selected item");
    ok(&mut c);
    let insert = |c: &mut AppController, kind: &str, show: &str, wanted: &str| {
        let id = line(c, "see: ");
        let end = c.doc.paragraph(id).unwrap().logical_len();
        c.doc.selection = Selection::caret(DocPos::body(id, end));
        open(c, F::CrossReference);
        choose(c, "kind", kind);
        choose(c, "show", show);
        ok(c);
        let text = c.doc.paragraph(id).unwrap().visible_text();
        assert!(text.ends_with(wanted), "{kind}, {show}: {text}");
        type_text(c, ", ");
    };
    insert(&mut c, "Heading", "Text", "Later");
    insert(&mut c, "Heading", "Page number", "1");
    insert(&mut c, "Heading", "Above/below", "above");
    insert(&mut c, "Figure", "Entire caption", "Figure 1: Cats");
    insert(&mut c, "Figure", "Only label and number", "Figure 1");
    insert(&mut c, "Figure", "Only caption text", "Cats");
    // The same target needs only one bookmark.
    let marks = c.doc.bookmarks.len();
    assert_eq!(marks, 4, "{:?}", c.doc.bookmarks);

    // A caption in front and other words change what they say.
    caret(&mut c, "Start", 0);
    open(&mut c, F::Caption);
    choose(&mut c, "position", "Below selected item");
    ok(&mut c);
    caret(&mut c, "Later", 5);
    type_text(&mut c, " on");
    key(&mut c, UiKey::F(9), Modifiers::default());
    let text = c.doc.paragraph(line(&c, "see: ")).unwrap().visible_text();
    assert_eq!(
        text,
        "see: Later on, 1, above, Figure 2: Cats, Figure 2, Cats, "
    );
    let mut back = saved(&c);
    key(&mut back, UiKey::F(9), Modifiers::default());
    let text = back
        .doc
        .paragraph(line(&back, "see: "))
        .unwrap()
        .visible_text();
    assert_eq!(
        text,
        "see: Later on, 1, above, Figure 2: Cats, Figure 2, Cats, "
    );
}

#[test]
fn notes_have_a_place_a_format_and_own_marks() {
    let mut c = document(&["alpha", "beta"]);
    for text in ["alpha", "beta"] {
        caret(&mut c, text, 4);
        c.dispatch_widget_action(WidgetAction::InsertFootnote, 0.0, 0.0);
        type_text(&mut c, "note");
    }
    caret(&mut c, "beta", 1);
    open(&mut c, F::Notes);
    choose(&mut c, "place", "Below text");
    choose(&mut c, "format", "i, ii, iii, ...");
    fill(&mut c, "start", "3");
    ok(&mut c);
    let notes = c.doc.settings.footnotes;
    assert_eq!(
        (notes.place, notes.format, notes.start, notes.restart),
        (
            NotePlace::Closer,
            NumFmt::LowerRoman,
            3,
            NoteRestart::Continuous
        )
    );
    let labels = |c: &AppController, ends| -> Vec<String> {
        c.doc.note_labels(ends).into_iter().map(|n| n.1).collect()
    };
    assert_eq!(labels(&c, false), ["iii", "iv"]);

    caret(&mut c, "beta", 0);
    open(&mut c, F::Notes);
    fill(&mut c, "mark", "*");
    press(&mut c, "insert");
    assert!(c.form.is_none());
    type_text(&mut c, "own");
    assert_eq!(labels(&c, false), ["iii", "*", "iv"]);
    let back = saved(&c);
    assert_eq!(labels(&back, false), ["iii", "*", "iv"]);
    assert_eq!(back.doc.settings.footnotes, notes);

    open(&mut c, F::ConvertNotes);
    ok(&mut c);
    assert_eq!(labels(&c, false).len(), 0);
    assert_eq!(labels(&c, true).len(), 3);
    let texts: Vec<String> = { c.doc.endnotes.values() }
        .map(|n| match n.blocks[0] {
            Block::Paragraph(id) => c.doc.paragraph(id).unwrap().plain_text(),
            Block::Table(_) => String::new(),
        })
        .collect();
    assert_eq!(texts, ["note", "note", "own"]);
    c.doc.check_invariants().unwrap();
}

#[test]
fn sources_are_cited_and_listed() {
    let mut c = document(&["Cats sleep", "Dogs bark", "end"]);
    caret(&mut c, "Cats", 10);
    open(&mut c, F::Source);
    fill(&mut c, "Author", "Smith, Ann; Jones, Bo");
    fill(&mut c, "Title", "On cats");
    fill(&mut c, "Year", "2020");
    fill(&mut c, "Publisher", "Paw Press");
    ok(&mut c);
    assert_eq!(shown(&c)[0], "Cats sleep (Smith & Jones, 2020)");
    caret(&mut c, "Dogs", 9);
    open(&mut c, F::Placeholder);
    ok(&mut c);
    assert_eq!(shown(&c)[1], "Dogs bark (Placeholder1)");

    // Pages in the citation
    let id = line(&c, "Cats");
    c.doc.selection = Selection::caret(DocPos::body(id, 14));
    open(&mut c, F::EditCitation);
    fill(&mut c, "pages", "12");
    check(&mut c, "year", true);
    ok(&mut c);
    let text = shown(&c)[0].clone();
    assert!(text.contains("Smith & Jones") && text.contains("12") && !text.contains("2020"));

    // The placeholder becomes a source in the manager.
    open(&mut c, F::ManageSources);
    choose(&mut c, "current", "? Placeholder1");
    press(&mut c, "edit");
    assert_eq!(c.form.as_ref().unwrap().kind, F::Source);
    fill(&mut c, "Author", "Brown, Cy");
    fill(&mut c, "Title", "On dogs");
    fill(&mut c, "Year", "1999");
    ok(&mut c);
    assert_eq!(c.form.as_ref().unwrap().kind, F::ManageSources);
    ok(&mut c);
    assert_eq!(shown(&c)[1], "Dogs bark (Brown, 1999)");

    caret(&mut c, "end", 0);
    run(&mut c, C::Bibliography(3));
    let all = shown(&c);
    let at = all
        .iter()
        .position(|t| t == "Works Cited")
        .expect("a title");
    assert!(
        all[at + 1].starts_with("Brown, C. (1999). On dogs"),
        "{all:?}"
    );
    assert!(
        all[at + 2].starts_with("Smith, A., & Jones, B. (2020). On cats"),
        "{all:?}"
    );

    // Another style changes both, and undo brings them back.
    let numbers = CitationStyle::ALL
        .iter()
        .position(|s| s.0 == CitationStyle::Ieee);
    run(&mut c, C::CitationStyle(numbers.unwrap() as u8));
    let ieee = shown(&c);
    assert_eq!(ieee[1], "Dogs bark [2]", "{ieee:?}");
    assert!(ieee[at + 1].starts_with("[1]"), "{ieee:?}");
    undo(&mut c);
    assert_eq!(shown(&c), all);

    let mut back = saved(&c);
    assert_eq!(back.doc.settings.sources, c.doc.settings.sources);
    assert_eq!(
        back.doc.settings.citation_style,
        c.doc.settings.citation_style
    );
    assert_eq!(shown(&back), all);
    key(&mut back, UiKey::F(9), Modifiers::default());
    assert_eq!(shown(&back), all);
    // The user's list has them for the next document.
    assert_eq!(c.settings.sources.len(), 2);
}

#[test]
fn an_index_has_entries_below_entries_and_columns() {
    let mut c = document(&["apple tree", "pear tree and apple", "end"]);
    mark(&mut c, "apple");
    open(&mut c, F::MarkIndex);
    assert_eq!(c.form.as_ref().unwrap().text_of("main"), "apple");
    fill(&mut c, "main", "fruit");
    fill(&mut c, "sub", "apple");
    check(&mut c, "bold", true);
    ok(&mut c);
    mark(&mut c, "pear");
    open(&mut c, F::MarkIndex);
    choose(&mut c, "what", "Cross-reference");
    fill(&mut c, "see", "See fruit");
    ok(&mut c);
    mark(&mut c, "tree");
    open(&mut c, F::MarkIndex);
    press(&mut c, "all");
    assert!(c.form.is_none());
    let marks = codes(&c.doc);
    assert_eq!(
        marks.iter().filter(|m| **m == "XE \"tree\"").count(),
        2,
        "{marks:?}"
    );

    caret(&mut c, "end", 0);
    open(&mut c, F::Index);
    check(&mut c, "letters", true);
    ok(&mut c);
    let all = shown(&c);
    let at = all.iter().position(|t| t == "F").expect("a letter");
    assert_eq!(
        all[at..at + 7],
        [
            "F",
            "fruit",
            "apple, 1",
            "P",
            "pear. See fruit",
            "T",
            "tree, 1"
        ]
    );
    let index = c.doc.sections.iter().find(|s| s.props.columns == 2);
    assert!(index.is_some(), "two columns");
    let back = saved(&c);
    assert_eq!(shown(&back), all);
    c.doc.check_invariants().unwrap();
}

#[test]
fn a_table_of_authorities_lists_cases() {
    let mut c = document(&["In Baldwin v. Alberti it was", "Baldwin once more", "end"]);
    caret(&mut c, "In Baldwin", 0);
    open(&mut c, F::MarkAuthority);
    press(&mut c, "next");
    assert_ne!(c.doc.selection.anchor, c.doc.selection.head);
    key(&mut c, UiKey::Escape, Modifiers::default());
    mark(&mut c, "Baldwin v. Alberti");
    open(&mut c, F::MarkAuthority);
    fill(&mut c, "long", "Baldwin v. Alberti, 58 Wn. 2d 243 (1961)");
    fill(&mut c, "short", "Baldwin");
    press(&mut c, "all");
    caret(&mut c, "end", 0);
    open(&mut c, F::Authorities);
    ok(&mut c);
    let all = shown(&c);
    let at = all.iter().position(|t| t == "Cases").expect("the category");
    assert_eq!(all[at + 1], "Baldwin v. Alberti, 58 Wn. 2d 243 (1961) 1");
    assert_eq!(shown(&saved(&c)), all);
}

#[test]
fn contents_can_be_chosen_and_changed() {
    let mut c = document(&["top", "One", "Two", "Quoted", "text"]);
    style(&mut c, "One", "Heading1");
    style(&mut c, "Two", "Heading2");
    caret(&mut c, "Quoted", 0);
    run(&mut c, C::ContentsLevel(3));
    caret(&mut c, "top", 0);
    open(&mut c, F::Contents);
    fill(&mut c, "levels", "2");
    choose(&mut c, "leader", "------");
    ok(&mut c);
    assert_eq!(shown(&c)[..3], ["One 1", "Two 1", "top"]);
    // The dialog knows the table that the cursor is in.
    let first = c.doc.ordered_paragraph_ids()[0];
    c.doc.selection = Selection::caret(DocPos::body(first, 0));
    open(&mut c, F::Contents);
    let form = c.form.as_ref().unwrap();
    assert_eq!(form.text_of("levels"), "2");
    assert_eq!(form.chosen_text("leader"), Some("------"));
    fill(&mut c, "levels", "3");
    check(&mut c, "pages", false);
    ok(&mut c);
    assert_eq!(shown(&c)[..4], ["One", "Two", "Quoted", "top"]);
    let back = saved(&c);
    assert_eq!(shown(&back), shown(&c));
    let mut back = back;
    key(&mut back, UiKey::F(9), Modifiers::default());
    assert_eq!(shown(&back), shown(&c));
}

#[test]
fn fields_and_document_properties() {
    let mut c = document(&["name: "]);
    open(&mut c, F::Properties);
    fill(&mut c, "title", "My Report");
    fill(&mut c, "company", "Acme");
    ok(&mut c);
    let title = c.doc.settings.properties.shown();
    let title = title.iter().position(|p| p.0 == "Title").unwrap();
    caret(&mut c, "name", 6);
    run(&mut c, C::InsertProperty(title as u8));
    assert_eq!(shown(&c), ["name: My Report"]);
    type_text(&mut c, " ");
    open(&mut c, F::Field);
    fill(&mut c, "code", "DOCPROPERTY Company \\* Upper");
    ok(&mut c);
    assert_eq!(shown(&c), ["name: My Report ACME"]);

    // Alt+F9 shows the codes without a change to the document.
    let alt = Modifiers {
        alt: true,
        ..Modifiers::default()
    };
    let before = c.doc.paragraphs.clone();
    key(&mut c, UiKey::F(9), alt);
    let page = |c: &AppController| format!("{:?}", c.layout.pages[0].display_list.commands).len();
    let with_codes = page(&c);
    key(&mut c, UiKey::F(9), alt);
    assert!(with_codes > page(&c));
    assert_eq!(c.doc.paragraphs, before);

    open(&mut c, F::Properties);
    fill(&mut c, "title", "Other");
    ok(&mut c);
    assert_eq!(shown(&c), ["name: Other ACME"]);
    let back = saved(&c);
    assert_eq!(back.doc.settings.properties, c.doc.settings.properties);
}

#[test]
fn quick_parts_come_back_by_name() {
    let mut c = document(&["Kind regards, Kim", "x "]);
    mark(&mut c, "Kind regards, Kim");
    open(&mut c, F::SaveBlock);
    fill(&mut c, "name", "bye");
    choose(&mut c, "gallery", "AutoText");
    ok(&mut c);
    caret(&mut c, "x ", 2);
    type_text(&mut c, "bye");
    key(&mut c, UiKey::F(3), Modifiers::default());
    assert_eq!(shown(&c)[1], "x Kind regards, Kim");
    open(&mut c, F::Organizer);
    choose(&mut c, "blocks", "bye (AutoText)");
    press(&mut c, "edit");
    fill(&mut c, "name", "end");
    ok(&mut c);
    assert_eq!(c.settings.blocks[0].name, "end");
    press(&mut c, "delete");
    assert_eq!(
        c.settings.blocks,
        [] as [kata_ui::settings::BuildingBlock; 0]
    );
}
