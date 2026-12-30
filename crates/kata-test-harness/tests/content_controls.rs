//! Content controls: putting them in, filling them in, moving through them and keeping them.

use kata_model::{
    BookmarkSpan, Choice, ContentControl, ControlKind, ControlLevel, ControlLook, DocPos, Document,
    Editing, InlineKind, Protection, Selection,
};
use kata_ooxml::{read_docx_bytes, write_docx_bytes};
use kata_ui::widgets::build_word_ui_frame;
use kata_ui::{
    ActivePopover, AppController, ControlAction, ControlCommand, FormAction, FormKind, Modifiers,
    NewControl, RibbonCommand, UiEvent, UiKey, WidgetAction, WordCommand,
};

fn blank() -> AppController {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.use_system_clipboard = false;
    ctrl
}

fn act(ctrl: &mut AppController, action: WidgetAction) {
    ctrl.dispatch_widget_action(action, 0.0, 0.0);
}

fn run(ctrl: &mut AppController, command: ControlCommand) {
    act(ctrl, WidgetAction::Word(WordCommand::Control(command)));
}

fn insert(ctrl: &mut AppController, new: NewControl) -> u32 {
    run(ctrl, ControlCommand::Insert(new));
    let id = ctrl.doc.controls().map(|(m, _)| m.id).max();
    id.unwrap_or_else(|| panic!("{new:?}: {:?}", ctrl.status_message))
}

fn write(ctrl: &mut AppController, text: &str) {
    ctrl.handle_event(UiEvent::TextInput {
        text: text.into(),
        timestamp_ms: 0,
    });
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

fn text(doc: &Document) -> String {
    let ids = doc.all_editable_paragraph_ids().into_iter();
    let lines = ids.filter_map(|id| Some(doc.paragraph(id)?.plain_text()));
    lines.collect::<Vec<_>>().join("\n")
}

fn within(doc: &Document, id: u32) -> String {
    let m = &doc.bookmarks[&id];
    let ids = doc.marked_paragraphs(m);
    let mut out = Vec::new();
    for p in ids {
        let text = doc.paragraph(p).unwrap().plain_text();
        let from = if p == m.start_para { m.start_offset } else { 0 };
        let to = if p == m.end_para {
            m.end_offset
        } else {
            text.len()
        };
        out.push(text[from..to].to_string());
    }
    out.join("\n")
}

fn control(ctrl: &AppController, id: u32) -> &ContentControl {
    ctrl.doc.control(id).unwrap()
}

fn undo(ctrl: &mut AppController) {
    act(ctrl, WidgetAction::Ribbon(RibbonCommand::Undo));
}

/// Clicks on what offers this on the screen.
fn click(ctrl: &mut AppController, wanted: impl Fn(&WidgetAction) -> bool) {
    let frame = build_word_ui_frame(ctrl);
    let hit = frame.hits.iter().rev().find(|h| wanted(&h.action));
    let rect = hit.expect("it is not on the screen").rect;
    let (x, y) = (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5);
    ctrl.handle_event(UiEvent::PointerDown {
        x,
        y,
        clicks: 1,
        mods: Modifiers::default(),
    });
    ctrl.handle_event(UiEvent::PointerUp { x, y });
}

/// What another program would get, read again.
fn reopened(doc: &Document) -> Document {
    let back = read_docx_bytes(&write_docx_bytes(doc).unwrap()).unwrap();
    back.assert_invariants();
    back
}

/// Kinds and texts, in the order of the text.
fn all(doc: &Document) -> Vec<(ControlKind, ControlLevel, String, bool)> {
    let order = doc.all_editable_paragraph_ids();
    let mut marks: Vec<(&BookmarkSpan, &ContentControl)> = doc.controls().collect();
    marks.sort_by_key(|(m, _)| {
        let at = order.iter().position(|p| *p == m.start_para);
        (
            at,
            m.start_offset,
            std::cmp::Reverse(m.control().unwrap().level),
            m.id,
        )
    });
    let one = |(m, c): (&BookmarkSpan, &ContentControl)| {
        (c.kind.clone(), c.level, within(doc, m.id), c.is_empty)
    };
    marks.into_iter().map(one).collect()
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    let picture = image::RgbaImage::from_pixel(w, h, image::Rgba([200, 30, 30, 255]));
    picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

const HINT: &str = "Click or tap here to enter text.";

#[test]
fn a_hint_goes_and_comes_back() {
    let mut c = blank();
    write(&mut c, "Name: ");
    let id = insert(&mut c, NewControl::Text);
    assert_eq!(within(&c.doc, id), HINT);
    write(&mut c, "A");
    write(&mut c, "da");
    assert_eq!(text(&c.doc), "Name: Ada");
    assert_eq!(within(&c.doc, id), "Ada");
    assert!(!control(&c, id).is_empty);
    for _ in 0..3 {
        press(&mut c, UiKey::Backspace);
    }
    assert_eq!(text(&c.doc), format!("Name: {HINT}"));
    // One more takes away the control itself.
    press(&mut c, UiKey::Backspace);
    assert_eq!(text(&c.doc), "Name: ");
    assert_eq!(c.doc.controls().count(), 0);
    undo(&mut c);
    assert_eq!(within(&c.doc, id), HINT);
    while c.doc.undo().unwrap() {}
    assert_eq!(text(&c.doc), "");
    while c.doc.redo().unwrap() {}
    assert_eq!(text(&c.doc), "Name: ");
}

#[test]
fn the_cursor_goes_in_and_out() {
    let mut c = blank();
    write(&mut c, "a");
    let id = insert(&mut c, NewControl::Text);
    write(&mut c, "bc");
    press(&mut c, UiKey::Right);
    assert_eq!(c.control_here(), None);
    write(&mut c, "d");
    assert_eq!(
        (text(&c.doc).as_str(), within(&c.doc, id).as_str()),
        ("abcd", "bc")
    );
    // Back: beside it, then inside
    press(&mut c, UiKey::Left);
    assert_eq!(c.control_here(), None);
    press(&mut c, UiKey::Left);
    assert_eq!(c.control_here(), Some(id));
    write(&mut c, "x");
    assert_eq!(within(&c.doc, id), "bcx");
    for _ in 0..3 {
        press(&mut c, UiKey::Left);
    }
    assert_eq!(c.control_here(), Some(id));
    press(&mut c, UiKey::Left);
    assert_eq!(c.control_here(), None);
    write(&mut c, "y");
    write(&mut c, "z");
    assert_eq!(text(&c.doc), "ayzbcxd");
    assert_eq!(within(&c.doc, id), "bcx");
    // End and Home leave a control that ends or starts there.
    let mut c = blank();
    let id = insert(&mut c, NewControl::Text);
    write(&mut c, "one");
    press(&mut c, UiKey::End);
    write(&mut c, "!");
    press(&mut c, UiKey::Home);
    write(&mut c, "?");
    assert_eq!(
        (text(&c.doc).as_str(), within(&c.doc, id).as_str()),
        ("?one!", "one")
    );
}

#[test]
fn controls_side_by_side() {
    let mut c = blank();
    let mut ids = Vec::new();
    for _ in 0..3 {
        ids.push(insert(&mut c, NewControl::CheckBox));
    }
    assert_eq!(text(&c.doc), "\u{2610}\u{2610}\u{2610}");
    for id in &ids {
        assert_eq!(within(&c.doc, *id), "\u{2610}");
    }
    act(&mut c, WidgetAction::Control(ControlAction::Toggle(ids[1])));
    assert_eq!(text(&c.doc), "\u{2610}\u{2612}\u{2610}");
    assert_eq!(within(&c.doc, ids[2]), "\u{2610}");
    press(&mut c, UiKey::End);
    let a = insert(&mut c, NewControl::Text);
    press(&mut c, UiKey::Right);
    let b = insert(&mut c, NewControl::Text);
    write(&mut c, "second");
    assert_eq!(
        (within(&c.doc, a).as_str(), within(&c.doc, b).as_str()),
        (HINT, "second")
    );
    press(&mut c, UiKey::Home);
    for _ in 0..3 {
        // Beside, in, beside
        press(&mut c, UiKey::Right);
        press(&mut c, UiKey::Right);
    }
    press(&mut c, UiKey::Right);
    assert_eq!(c.control_here(), Some(a));
    write(&mut c, "first");
    assert_eq!(
        (within(&c.doc, a).as_str(), within(&c.doc, b).as_str()),
        ("first", "second")
    );
    assert_eq!(all(&reopened(&c.doc)), all(&c.doc));
}

#[test]
fn erasing_beside_a_control_takes_it_first() {
    let mut c = blank();
    let id = insert(&mut c, NewControl::Text);
    write(&mut c, "abc");
    press(&mut c, UiKey::Right);
    write(&mut c, "d");
    press(&mut c, UiKey::Backspace);
    press(&mut c, UiKey::Backspace);
    assert_eq!(c.chosen_control(), Some(id));
    assert_eq!(text(&c.doc), "abc");
    press(&mut c, UiKey::Backspace);
    assert_eq!((text(&c.doc).as_str(), c.doc.controls().count()), ("", 0));
    undo(&mut c);
    // One that has to stay stays.
    act(
        &mut c,
        WidgetAction::Word(WordCommand::Form(FormKind::Control)),
    );
    act(
        &mut c,
        WidgetAction::Form(Box::new(FormAction::Toggle("keep"))),
    );
    act(&mut c, WidgetAction::Form(Box::new(FormAction::Ok)));
    assert!(control(&c, id).keep);
    act(&mut c, WidgetAction::Control(ControlAction::Take(id)));
    press(&mut c, UiKey::Delete);
    assert_eq!(text(&c.doc), "abc");
    act(&mut c, WidgetAction::Ribbon(RibbonCommand::SelectAll));
    press(&mut c, UiKey::Delete);
    assert!(c.doc.control(id).is_some());
}

#[test]
fn enter_in_a_control() {
    let mut c = blank();
    let id = insert(&mut c, NewControl::Text);
    write(&mut c, "one");
    press(&mut c, UiKey::Enter);
    assert_eq!(text(&c.doc), "one");
    // Rich text grows by paragraphs when it is the whole paragraph.
    press(&mut c, UiKey::Right);
    press(&mut c, UiKey::Enter);
    assert_eq!(within(&c.doc, id), "one");
    let rich = insert(&mut c, NewControl::RichText);
    write(&mut c, "two");
    press(&mut c, UiKey::Enter);
    write(&mut c, "three");
    assert_eq!(within(&c.doc, rich), "two\nthree");
    assert_eq!(control(&c, rich).level, ControlLevel::Blocks);
    press(&mut c, UiKey::Right);
    press(&mut c, UiKey::Enter);
    write(&mut c, "outside ");
    assert_eq!(within(&c.doc, rich), "two\nthree");
    // In the middle of a paragraph it takes a line, not a paragraph.
    let inline = insert(&mut c, NewControl::RichText);
    press(&mut c, UiKey::Enter);
    write(&mut c, "x");
    assert_eq!(within(&c.doc, inline), "\nx");
    c.doc.assert_invariants();
    assert_eq!(all(&reopened(&c.doc)), all(&c.doc));
    while c.doc.undo().unwrap() {}
    assert_eq!(text(&c.doc), "");
}

fn with_list(new: NewControl) -> (AppController, u32) {
    let mut c = blank();
    let id = insert(&mut c, new);
    act(
        &mut c,
        WidgetAction::Word(WordCommand::Form(FormKind::Control)),
    );
    for (name, value) in [("Red", "r"), ("Green", ""), ("Blue", "b")] {
        act(
            &mut c,
            WidgetAction::Form(Box::new(FormAction::Press("add"))),
        );
        write(&mut c, name);
        press(&mut c, UiKey::Tab);
        write(&mut c, value);
    }
    act(&mut c, WidgetAction::Form(Box::new(FormAction::Ok)));
    assert!(c.form.is_none(), "{:?}", c.form.as_ref().unwrap().error);
    (c, id)
}

#[test]
fn an_entry_of_a_list_is_chosen() {
    let (mut c, id) = with_list(NewControl::DropDown);
    let choice = |name: &str, value: &str| Choice {
        name: name.into(),
        value: value.into(),
    };
    let items = vec![
        choice("Choose an item.", ""),
        choice("Red", "r"),
        choice("Green", "Green"),
        choice("Blue", "b"),
    ];
    assert_eq!(control(&c, id).kind, ControlKind::DropDown(items));
    write(&mut c, "x");
    assert_eq!(
        within(&c.doc, id),
        "Choose an item.",
        "nothing can be typed in"
    );
    click(&mut c, |a| {
        matches!(a, WidgetAction::Control(ControlAction::Open(_)))
    });
    assert_eq!(c.active_popover, Some(ActivePopover::Control));
    click(&mut c, |a| {
        *a == WidgetAction::Control(ControlAction::Choose(2))
    });
    assert_eq!(
        (within(&c.doc, id).as_str(), c.active_popover),
        ("Green", None)
    );
    // By the keyboard
    let alt = Modifiers {
        alt: true,
        ..Modifiers::default()
    };
    press_with(&mut c, UiKey::Down, alt);
    press(&mut c, UiKey::Down);
    press(&mut c, UiKey::Enter);
    assert_eq!(within(&c.doc, id), "Blue");
    assert_eq!(all(&reopened(&c.doc)), all(&c.doc));
    press_with(&mut c, UiKey::Down, alt);
    act(&mut c, WidgetAction::Control(ControlAction::Choose(0)));
    assert!(control(&c, id).is_empty);
    undo(&mut c);
    assert_eq!(within(&c.doc, id), "Blue");

    let (mut c, id) = with_list(NewControl::ComboBox);
    write(&mut c, "Mauve");
    assert_eq!(within(&c.doc, id), "Mauve");
    press_with(&mut c, UiKey::Down, alt);
    press(&mut c, UiKey::Escape);
    assert_eq!(c.active_popover, None);
}

/// Fills in a form from the keyboard: Right leads out of a control, and Enter goes on.
#[test]
fn a_form_is_made_by_keyboard() {
    let mut c = blank();
    for (label, new) in [
        ("Color: ", NewControl::DropDown),
        ("Date: ", NewControl::Date),
        ("Agreed ", NewControl::CheckBox),
    ] {
        write(&mut c, label);
        insert(&mut c, new);
        if new == NewControl::Date {
            let alt = Modifiers {
                alt: true,
                ..Modifiers::default()
            };
            press_with(&mut c, UiKey::Down, alt);
            press(&mut c, UiKey::Enter);
        }
        if new != NewControl::CheckBox {
            assert!(c.control_here().is_some());
            press(&mut c, UiKey::Right);
        }
        assert_eq!(c.control_here(), None, "{new:?}");
        press(&mut c, UiKey::Enter);
    }
    write(&mut c, "End");
    let lines = text(&c.doc);
    let lines: Vec<&str> = lines.lines().collect();
    assert_eq!(lines[0], "Color: Choose an item.");
    assert!(lines[1].starts_with("Date: ") && lines[1].contains("/20"));
    assert_eq!(lines[2..], ["Agreed \u{2610}", "End"]);
    assert_eq!(c.doc.controls().count(), 3);
    // A paragraph in front of one, too
    let start = c.doc.first_paragraph_id();
    c.doc.selection = Selection::caret(DocPos::body(start, 0));
    for _ in 0.."Color: ".len() {
        press(&mut c, UiKey::Right);
    }
    press(&mut c, UiKey::Enter);
    let lines = text(&c.doc);
    let lines: Vec<&str> = lines.lines().collect();
    assert_eq!(lines[..2], ["Color: ", "Choose an item."]);
    assert_eq!(all(&c.doc)[0].2, "Choose an item.");
    assert_eq!(all(&reopened(&c.doc)), all(&c.doc));
}

#[test]
fn a_long_list_scrolls() {
    let mut c = blank();
    let id = insert(&mut c, NewControl::DropDown);
    let mut mark = c.doc.bookmarks[&id].clone();
    let items = (1..=40).map(|n| Choice {
        name: format!("Entry {n}"),
        value: n.to_string(),
    });
    mark.control.as_mut().unwrap().kind = ControlKind::DropDown(items.collect());
    let op = kata_model::DocOp::UpsertBookmark { bookmark: mark };
    c.doc
        .apply(kata_model::Transaction::new("", vec![op]))
        .unwrap();
    act(&mut c, WidgetAction::Control(ControlAction::Open(id)));
    c.handle_event(UiEvent::Scroll { delta_y: -4000.0 });
    assert_eq!(c.scroll_y_px, 0.0, "the page stays where it is");
    click(&mut c, |a| {
        *a == WidgetAction::Control(ControlAction::Choose(39))
    });
    assert_eq!(within(&c.doc, id), "Entry 40");
}

#[test]
fn a_day_is_chosen() {
    let mut c = blank();
    let id = insert(&mut c, NewControl::Date);
    write(&mut c, "3/5/2024");
    click(&mut c, |a| {
        matches!(a, WidgetAction::Control(ControlAction::Open(_)))
    });
    act(&mut c, WidgetAction::Control(ControlAction::Turn(-1)));
    assert_eq!(c.active_popover, Some(ActivePopover::Control));
    let day = |m: u32, d: u32| kata_model::Moment::day(2024, m, d).unwrap();
    click(&mut c, |a| {
        *a == WidgetAction::Control(ControlAction::Day(day(2, 29)))
    });
    assert_eq!(within(&c.doc, id), "2/29/2024");
    act(&mut c, WidgetAction::Control(ControlAction::Open(id)));
    press(&mut c, UiKey::Right);
    press(&mut c, UiKey::Enter);
    assert_eq!(within(&c.doc, id), "3/1/2024");
    let ControlKind::Date { value, .. } = &control(&c, id).kind else {
        panic!("not a date");
    };
    assert_eq!(value, "2024-03-01T00:00:00Z");
    // Another way to show it changes what is there.
    act(
        &mut c,
        WidgetAction::Word(WordCommand::Form(FormKind::Control)),
    );
    act(
        &mut c,
        WidgetAction::Form(Box::new(FormAction::Choose("picture", 3))),
    );
    act(&mut c, WidgetAction::Form(Box::new(FormAction::Ok)));
    assert_eq!(within(&c.doc, id), "1 March 2024");
    assert_eq!(all(&reopened(&c.doc)), all(&c.doc));
}

#[test]
fn a_box_is_checked() {
    let mut c = blank();
    let id = insert(&mut c, NewControl::CheckBox);
    click(&mut c, |a| {
        *a == WidgetAction::Control(ControlAction::Toggle(id))
    });
    assert_eq!(within(&c.doc, id), "\u{2612}");
    press(&mut c, UiKey::Space);
    assert_eq!(within(&c.doc, id), "\u{2610}");
    act(
        &mut c,
        WidgetAction::Word(WordCommand::Form(FormKind::Control)),
    );
    c.form.as_mut().unwrap().set_text("no", "\u{25CB}");
    c.form.as_mut().unwrap().set_text("yes", "\u{25CF}");
    act(&mut c, WidgetAction::Form(Box::new(FormAction::Ok)));
    assert_eq!(within(&c.doc, id), "\u{25CB}");
    press(&mut c, UiKey::Space);
    assert_eq!(within(&c.doc, id), "\u{25CF}");
    let back = reopened(&c.doc);
    assert_eq!(all(&back), all(&c.doc));
    // The text around it keeps its font.
    press(&mut c, UiKey::Right);
    write(&mut c, " yes");
    let p = c.doc.paragraph(c.doc.first_paragraph_id()).unwrap();
    assert_eq!(p.runs.len(), 2);
    assert_eq!(p.runs[1].props.font, None);
}

#[test]
fn a_picture_is_put_in() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dot.png");
    std::fs::write(&path, png(40, 20)).unwrap();
    let mut c = blank();
    let id = insert(&mut c, NewControl::Picture);
    assert!(control(&c, id).is_empty);
    let back = reopened(&c.doc);
    assert!(back.controls().next().unwrap().1.is_empty);
    click(&mut c, |a| {
        *a == WidgetAction::Control(ControlAction::Open(id))
    });
    let browser = c.file_browser.as_mut().unwrap();
    browser.navigate_to(dir.path().to_path_buf());
    let mut entries = browser.entries.iter();
    browser.selected_entry = entries.position(|e| e.name == "dot.png");
    act(&mut c, WidgetAction::FileBrowserConfirm);
    assert!(!control(&c, id).is_empty);
    let p = c.doc.paragraph(c.doc.first_paragraph_id()).unwrap();
    let InlineKind::InlineImage { width, height, .. } = &p.runs[0].content else {
        panic!("no picture");
    };
    assert_eq!(
        (width.0, height.0),
        (1_524_000, 762_000),
        "it fits into the old one"
    );
    assert_eq!(all(&reopened(&c.doc)), all(&c.doc));
}

#[test]
fn a_building_block_is_chosen() {
    let mut c = blank();
    write(&mut c, "Kind regards");
    press(&mut c, UiKey::Enter);
    write(&mut c, "Ada");
    act(&mut c, WidgetAction::Ribbon(RibbonCommand::SelectAll));
    act(
        &mut c,
        WidgetAction::Word(WordCommand::Form(FormKind::SaveBlock)),
    );
    c.form.as_mut().unwrap().set_text("name", "Regards");
    act(&mut c, WidgetAction::Form(Box::new(FormAction::Ok)));
    let blocks = c.settings.blocks.clone();
    let mut c = blank();
    c.settings.blocks = blocks;
    let id = insert(&mut c, NewControl::Blocks);
    act(&mut c, WidgetAction::Control(ControlAction::Open(id)));
    act(&mut c, WidgetAction::Control(ControlAction::Choose(0)));
    assert_eq!(text(&c.doc), "Kind regards\nAda");
    assert_eq!(within(&c.doc, id), "Kind regards\nAda");
    c.doc.assert_invariants();
    assert_eq!(all(&reopened(&c.doc)), all(&c.doc));
    undo(&mut c);
    assert!(control(&c, id).is_empty);
}

#[test]
fn paragraphs_repeat() {
    let mut c = blank();
    write(&mut c, "Guest: ");
    let section = insert(&mut c, NewControl::Repeating) - 1;
    press(&mut c, UiKey::End);
    // The section is around the paragraph, so this goes into it.
    let start = c.doc.first_paragraph_id();
    c.doc.selection = Selection::caret(DocPos::body(start, 7));
    let name = insert(&mut c, NewControl::Text);
    write(&mut c, "Ada");
    assert_eq!(within(&c.doc, section), "Guest: Ada");
    click(&mut c, |a| {
        matches!(a, WidgetAction::Control(ControlAction::Repeat(_)))
    });
    assert_eq!(text(&c.doc), format!("Guest: Ada\nGuest: {HINT}"));
    write(&mut c, "Grace");
    assert_eq!(within(&c.doc, section), "Guest: Ada\nGuest: Grace");
    assert_eq!(within(&c.doc, name), "Ada");
    run(&mut c, ControlCommand::AddItem);
    assert_eq!(text(&c.doc).lines().count(), 3);
    assert_eq!(all(&reopened(&c.doc)), all(&c.doc));
    run(&mut c, ControlCommand::RemoveItem);
    assert_eq!(within(&c.doc, section), "Guest: Ada\nGuest: Grace");
    c.doc.selection = Selection::caret(DocPos::body(start, 2));
    run(&mut c, ControlCommand::RemoveItem);
    assert_eq!(
        (text(&c.doc).as_str(), within(&c.doc, section).as_str()),
        ("Guest: Grace", "Guest: Grace")
    );
    run(&mut c, ControlCommand::RemoveItem);
    assert_eq!(text(&c.doc), "Guest: Grace", "one always stays");
    while c.doc.undo().unwrap() {}
    assert_eq!(text(&c.doc), "");
    while c.doc.redo().unwrap() {}
    assert_eq!(text(&c.doc), "Guest: Grace");
    assert_eq!(within(&c.doc, section), "Guest: Grace");
}

#[test]
fn rows_repeat() {
    let mut c = blank();
    act(&mut c, WidgetAction::InsertTable { rows: 2, cols: 2 });
    for value in ["Item", "Price"] {
        write(&mut c, value);
        press(&mut c, UiKey::Tab);
    }
    let first = c.doc.selection.head;
    insert(&mut c, NewControl::Text);
    press(&mut c, UiKey::Tab);
    let last = c.doc.selection.head;
    insert(&mut c, NewControl::Text);
    c.doc.selection = Selection {
        anchor: first,
        head: last,
    };
    let section = insert(&mut c, NewControl::Repeating) - 1;
    assert_eq!(control(&c, section).level, ControlLevel::Rows);
    c.doc.selection = Selection::caret(first);
    write(&mut c, "Tea");
    run(&mut c, ControlCommand::AddItem);
    let table = c.doc.tables.values().next().unwrap();
    assert_eq!(table.rows.len(), 3);
    write(&mut c, "Milk");
    assert_eq!(
        within(&c.doc, section),
        format!("Tea\n{HINT}\nMilk\n{HINT}")
    );
    c.doc.assert_invariants();
    assert_eq!(all(&reopened(&c.doc)), all(&c.doc));
    run(&mut c, ControlCommand::RemoveItem);
    assert_eq!(c.doc.tables.values().next().unwrap().rows.len(), 2);
    undo(&mut c);
    assert_eq!(
        within(&c.doc, section),
        format!("Tea\n{HINT}\nMilk\n{HINT}")
    );
}

#[test]
fn a_group_protects_what_is_around() {
    let mut c = blank();
    write(&mut c, "Name: ");
    let id = insert(&mut c, NewControl::Text);
    let group = insert(&mut c, NewControl::Group);
    assert_ne!(id, group);
    press(&mut c, UiKey::Home);
    write(&mut c, "x");
    assert_eq!(text(&c.doc), format!("Name: {HINT}"));
    run(&mut c, ControlCommand::Next);
    write(&mut c, "Ada");
    assert_eq!(text(&c.doc), "Name: Ada");
    assert_eq!(all(&reopened(&c.doc)), all(&c.doc));
    run(&mut c, ControlCommand::Ungroup);
    press(&mut c, UiKey::Home);
    write(&mut c, "x");
    assert_eq!(text(&c.doc), "xName: Ada");
}

#[test]
fn a_protected_form_is_filled_in_with_tab() {
    let mut c = blank();
    write(&mut c, "Name ");
    let name = insert(&mut c, NewControl::Text);
    press(&mut c, UiKey::Right);
    write(&mut c, " ok ");
    let check = insert(&mut c, NewControl::CheckBox);
    write(&mut c, " day ");
    let day = insert(&mut c, NewControl::Date);
    c.doc.protect(Some(Protection {
        editing: Editing::Forms,
        enforced: true,
        ..Protection::default()
    }));
    c.doc.selection = Selection::caret(DocPos::body(c.doc.first_paragraph_id(), 0));
    write(&mut c, "x");
    press(&mut c, UiKey::Tab);
    assert_eq!(c.control_here(), Some(name));
    write(&mut c, "Ada");
    press(&mut c, UiKey::Tab);
    press(&mut c, UiKey::Space);
    press(&mut c, UiKey::Tab);
    assert_eq!(c.control_here(), Some(day));
    write(&mut c, "1/2/2026");
    assert_eq!(text(&c.doc), "Name Ada ok \u{2612} day 1/2/2026");
    let back = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    press_with(&mut c, UiKey::Tab, back);
    assert_eq!(c.control_here(), Some(check));
    // Neither goes away.
    act(&mut c, WidgetAction::Control(ControlAction::Take(name)));
    press(&mut c, UiKey::Delete);
    assert!(c.doc.control(name).is_some());
}

#[test]
fn hints_change_in_design_mode() {
    let mut c = blank();
    let id = insert(&mut c, NewControl::Text);
    run(&mut c, ControlCommand::Design);
    write(&mut c, "Name! ");
    assert_eq!(control(&c, id).hint, format!("Name! {HINT}"));
    assert_eq!(within(&c.doc, id), format!("Name! {HINT}"));
    for _ in 0..2 {
        press(&mut c, UiKey::Backspace);
    }
    assert_eq!(within(&c.doc, id), format!("Name{HINT}"));
    assert!(control(&c, id).is_empty);
    run(&mut c, ControlCommand::Design);
    write(&mut c, "Ada");
    assert_eq!(text(&c.doc), "Ada");
    assert_eq!(control(&c, id).hint, format!("Name{HINT}"));
    let back = reopened(&c.doc);
    assert_eq!(
        back.controls().next().unwrap().1.hint,
        format!("Name{HINT}")
    );
}

#[test]
fn properties_are_kept() {
    let mut c = blank();
    let id = insert(&mut c, NewControl::RichText);
    act(
        &mut c,
        WidgetAction::Word(WordCommand::Form(FormKind::Control)),
    );
    let form = c.form.as_mut().unwrap();
    form.set_text("title", "Author");
    form.set_text("tag", "author");
    form.set_text("hint", "Who wrote it?");
    act(
        &mut c,
        WidgetAction::Form(Box::new(FormAction::Choose("look", 1))),
    );
    act(
        &mut c,
        WidgetAction::Form(Box::new(FormAction::Toggle("once"))),
    );
    act(&mut c, WidgetAction::Form(Box::new(FormAction::Ok)));
    let now = control(&c, id);
    assert_eq!((now.title.as_str(), now.tag.as_str()), ("Author", "author"));
    assert_eq!((now.look, now.once), (ControlLook::Tags, true));
    assert_eq!(text(&c.doc), "Who wrote it?");
    let back = reopened(&c.doc);
    let kept = back.controls().next().unwrap().1;
    assert_eq!(
        (&kept.title, &kept.hint, kept.look, kept.once),
        (&now.title, &now.hint, now.look, true)
    );
    // It goes away with the first change.
    write(&mut c, "A");
    write(&mut c, "da");
    assert_eq!(
        (text(&c.doc).as_str(), c.doc.controls().count()),
        ("Ada", 0)
    );
}

#[test]
fn locked_text_stays() {
    let mut c = blank();
    let id = insert(&mut c, NewControl::Text);
    write(&mut c, "Fixed");
    act(
        &mut c,
        WidgetAction::Word(WordCommand::Form(FormKind::Control)),
    );
    act(
        &mut c,
        WidgetAction::Form(Box::new(FormAction::Toggle("fixed"))),
    );
    act(&mut c, WidgetAction::Form(Box::new(FormAction::Ok)));
    press(&mut c, UiKey::Backspace);
    press(&mut c, UiKey::Left);
    write(&mut c, "x");
    assert_eq!(within(&c.doc, id), "Fixed");
}

#[test]
fn copying_text_and_controls() {
    let mut c = blank();
    write(&mut c, "a ");
    let id = insert(&mut c, NewControl::Text);
    write(&mut c, "word");
    let m = c.doc.bookmarks[&id].clone();
    // Only the text
    c.doc.selection = Selection {
        anchor: m.start(),
        head: m.end(),
    };
    act(&mut c, WidgetAction::Ribbon(RibbonCommand::Copy));
    press(&mut c, UiKey::End);
    act(
        &mut c,
        WidgetAction::Ribbon(RibbonCommand::Paste(kata_io::PasteMode::KeepSource)),
    );
    assert_eq!(
        (text(&c.doc).as_str(), c.doc.controls().count()),
        ("a wordword", 1)
    );
    // The whole control
    act(&mut c, WidgetAction::Control(ControlAction::Take(id)));
    act(&mut c, WidgetAction::Ribbon(RibbonCommand::Copy));
    press(&mut c, UiKey::End);
    write(&mut c, " ");
    act(
        &mut c,
        WidgetAction::Ribbon(RibbonCommand::Paste(kata_io::PasteMode::KeepSource)),
    );
    assert_eq!(
        (text(&c.doc).as_str(), c.doc.controls().count()),
        ("a wordword word", 2)
    );
    let new = c.doc.controls().map(|(m, _)| m.id).max().unwrap();
    assert_eq!(within(&c.doc, new), "word");
    // Cut takes it away.
    act(&mut c, WidgetAction::Control(ControlAction::Take(new)));
    act(&mut c, WidgetAction::Ribbon(RibbonCommand::Cut));
    assert_eq!(
        (text(&c.doc).as_str(), c.doc.controls().count()),
        ("a wordword ", 1)
    );
    act(
        &mut c,
        WidgetAction::Ribbon(RibbonCommand::Paste(kata_io::PasteMode::KeepSource)),
    );
    assert_eq!(c.doc.controls().count(), 2);
    assert_eq!(all(&reopened(&c.doc)), all(&c.doc));
    // Not into a control that has room for text only
    act(&mut c, WidgetAction::Control(ControlAction::Take(id)));
    act(&mut c, WidgetAction::Ribbon(RibbonCommand::Copy));
    press(&mut c, UiKey::Left);
    press(&mut c, UiKey::Right);
    act(
        &mut c,
        WidgetAction::Ribbon(RibbonCommand::Paste(kata_io::PasteMode::KeepSource)),
    );
    assert_eq!(c.doc.controls().count(), 2);
    assert_eq!(within(&c.doc, id), "wordword");
}

#[test]
fn paragraphs_pasted_into_controls() {
    let mut source = blank();
    write(&mut source, "one");
    press(&mut source, UiKey::Enter);
    write(&mut source, "two");
    act(&mut source, WidgetAction::Ribbon(RibbonCommand::SelectAll));
    act(&mut source, WidgetAction::Ribbon(RibbonCommand::Copy));
    let paste = WidgetAction::Ribbon(RibbonCommand::Paste(kata_io::PasteMode::KeepSource));
    for (new, before, wanted) in [
        (NewControl::Text, "", "one two"),
        (NewControl::ComboBox, "x ", "one two"),
        (NewControl::RichText, "x ", "one\ntwo"),
        (NewControl::RichText, "", "one\ntwo"),
    ] {
        let mut c = blank();
        c.clipboard = source.clipboard.clone();
        write(&mut c, before);
        let id = insert(&mut c, new);
        act(&mut c, paste.clone());
        assert_eq!(within(&c.doc, id), wanted, "{new:?}");
        write(&mut c, "!");
        assert_eq!(within(&c.doc, id), format!("{wanted}!"), "{new:?}");
        let blocks = before.is_empty() && new == NewControl::RichText;
        assert_eq!(control(&c, id).level == ControlLevel::Blocks, blocks);
        let lines = c.doc.all_editable_paragraph_ids().len();
        assert_eq!(lines, if blocks { 2 } else { 1 });
        c.doc.assert_invariants();
        assert_eq!(all(&reopened(&c.doc)), all(&c.doc));
        while c.doc.undo().unwrap() {}
        assert_eq!(text(&c.doc), "");
    }
    // A table in front, and text of the control behind it
    let mut source = blank();
    act(&mut source, WidgetAction::InsertTable { rows: 1, cols: 2 });
    write(&mut source, "cell");
    act(&mut source, WidgetAction::Word(WordCommand::SelectTable));
    act(&mut source, WidgetAction::Ribbon(RibbonCommand::Copy));
    let mut c = blank();
    c.clipboard = source.clipboard.clone();
    let id = insert(&mut c, NewControl::RichText);
    write(&mut c, "rest");
    for _ in 0..4 {
        press(&mut c, UiKey::Left);
    }
    assert_eq!(c.control_here(), Some(id));
    act(&mut c, paste);
    assert_eq!(within(&c.doc, id), "cell\n\nrest");
    assert_eq!(all(&reopened(&c.doc)), all(&c.doc));
}

#[test]
fn a_control_around_the_selection() {
    let mut c = blank();
    write(&mut c, "one two three");
    let para = c.doc.first_paragraph_id();
    c.doc.selection = Selection {
        anchor: DocPos::body(para, 7),
        head: DocPos::body(para, 4),
    };
    let id = insert(&mut c, NewControl::Text);
    assert_eq!(
        (within(&c.doc, id).as_str(), text(&c.doc).as_str()),
        ("two", "one two three")
    );
    run(&mut c, ControlCommand::Remove);
    assert_eq!(
        (c.doc.controls().count(), text(&c.doc).as_str()),
        (0, "one two three")
    );
    press(&mut c, UiKey::End);
    press(&mut c, UiKey::Enter);
    write(&mut c, "four");
    act(&mut c, WidgetAction::Ribbon(RibbonCommand::SelectAll));
    let id = insert(&mut c, NewControl::RichText);
    assert_eq!(within(&c.doc, id), "one two three\nfour");
    assert_eq!(all(&reopened(&c.doc)), all(&c.doc));
}

#[test]
fn clicks_beside_and_inside() {
    let mut c = blank();
    let id = insert(&mut c, NewControl::Text);
    write(&mut c, "word");
    press(&mut c, UiKey::Right);
    // Where the control ends on the screen
    act(&mut c, WidgetAction::Control(ControlAction::Take(id)));
    let frame = build_word_ui_frame(&c);
    let handle = frame.hits.iter().rev();
    let mut handle = handle.filter(|h| h.action == WidgetAction::Control(ControlAction::Take(id)));
    let r = handle.next().unwrap().rect;
    let mut click_at = |x: f32| {
        let y = r.y + r.h * 0.5;
        let mods = Modifiers::default();
        c.handle_event(UiEvent::PointerDown {
            x,
            y,
            clicks: 1,
            mods,
        });
        c.handle_event(UiEvent::PointerUp { x, y });
        c.control_here()
    };
    assert_eq!(click_at(r.x + r.w + 8.0), Some(id));
    assert_eq!(click_at(r.x + r.w + 200.0), None);
}
