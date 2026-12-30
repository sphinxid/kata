//! The commands behind the "More" menus: each must work wherever the cursor is, and undo cleanly.
use kata_layout::LayoutEngine;
use kata_model::{
    Block, DocPos, Document, InlineKind, LineNumberRestart, NumFmt, Selection, StyleRegistry,
};
use kata_primitives::{Color, NodeId, Twip};
use kata_ui::commands::CommandInfo;
use kata_ui::{
    AppController, COMMANDS, Modifiers, Prompt, RibbonCommand, RibbonTab, UiEvent, UiKey,
    WidgetAction, WordCommand,
};

fn content(doc: &Document) -> impl PartialEq + std::fmt::Debug + use<> {
    let reachable: Vec<_> = doc.sections.iter().flat_map(|s| &s.blocks).collect();
    let tables: Vec<_> = reachable
        .iter()
        .filter_map(|b| match b {
            Block::Table(id) => doc.tables.get(id).cloned(),
            Block::Paragraph(_) => None,
        })
        .collect();
    (
        (doc.sections.clone(), doc.paragraphs.clone(), tables),
        (doc.floats.clone(), doc.media.clone(), doc.bookmarks.clone()),
        (doc.footnotes.clone(), doc.endnotes.clone()),
        (doc.headers.clone(), doc.footers.clone()),
        (doc.comments.clone(), doc.numbering.clone()),
        (doc.styles.clone(), doc.settings.page_color),
    )
}

fn open(doc: Document) -> AppController {
    let mut ctrl = AppController::new(doc, LayoutEngine::deterministic());
    ctrl.use_system_clipboard = false;
    ctrl
}

fn blank() -> AppController {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.use_system_clipboard = false;
    ctrl
}

fn type_text(ctrl: &mut AppController, text: &str) {
    ctrl.handle_event(UiEvent::TextInput {
        text: text.into(),
        timestamp_ms: 1,
    });
}

fn press(ctrl: &mut AppController, key: UiKey, mods: &str) {
    ctrl.handle_event(UiEvent::KeyDown {
        key,
        mods: Modifiers {
            ctrl: mods.contains('c'),
            shift: mods.contains('s'),
            alt: mods.contains('a'),
            meta: false,
        },
        timestamp_ms: 1,
    });
}

fn act(ctrl: &mut AppController, action: WidgetAction) {
    ctrl.dispatch_widget_action(action, 0.0, 0.0);
}

fn run(ctrl: &mut AppController, command: WordCommand) {
    act(ctrl, WidgetAction::Word(command));
}

fn named(title: &str) -> WordCommand {
    let found = COMMANDS.iter().find(|c| c.title == title);
    found
        .unwrap_or_else(|| panic!("no command {title}"))
        .command
}

/// Runs a prompt command and types an answer.
fn answer(ctrl: &mut AppController, prompt: Prompt, text: &str) {
    run(ctrl, WordCommand::Ask(prompt));
    if ctrl.inline_modal.is_some() {
        ctrl.inline_modal_text = text.into();
        press(ctrl, UiKey::Enter, "");
    }
}

fn paras(ctrl: &AppController) -> Vec<NodeId> {
    ctrl.doc.all_editable_paragraph_ids()
}

fn texts(ctrl: &AppController) -> Vec<String> {
    let ids = paras(ctrl);
    let all = ids
        .iter()
        .map(|id| ctrl.doc.paragraph(*id).unwrap().plain_text());
    all.collect()
}

fn find(ctrl: &AppController, text: &str) -> NodeId {
    let ids = paras(ctrl);
    let found = ids
        .into_iter()
        .find(|id| ctrl.doc.paragraph(*id).unwrap().plain_text().contains(text));
    found.unwrap_or_else(|| panic!("no paragraph with {text}"))
}

fn select(ctrl: &mut AppController, from: (NodeId, usize), to: (NodeId, usize)) {
    ctrl.doc.selection = Selection {
        anchor: DocPos::body(from.0, from.1),
        head: DocPos::body(to.0, to.1),
    };
}

fn caret(ctrl: &mut AppController, para: NodeId, at: usize) {
    select(ctrl, (para, at), (para, at));
}

fn lines(ctrl: &mut AppController, text: &[&str]) {
    for (i, line) in text.iter().enumerate() {
        if i > 0 {
            press(ctrl, UiKey::Enter, "");
        }
        type_text(ctrl, line);
    }
}

fn tiny_png() -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(8, 4, image::Rgba([200, 30, 30, 255]))
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    out.into_inner()
}

/// A document with something of everything.
fn rich() -> Document {
    let mut c = blank();
    lines(
        &mut c,
        &[
            "Alpha beta gamma. Second sentence here.",
            "first item",
            "second item",
            "one,two",
            "three,four",
            "commented words",
            "linked words",
            "field: ",
            "picture: ",
            "notes",
            "tail",
        ],
    );
    let (a, b) = (find(&c, "first item"), find(&c, "second item"));
    select(&mut c, (a, 0), (b, 3));
    act(&mut c, WidgetAction::ToggleList(2));
    let p = find(&c, "commented");
    select(&mut c, (p, 0), (p, 9));
    c.handle_event(UiEvent::RibbonAction(RibbonCommand::AddComment {
        author: "A".into(),
        text: "Really?".into(),
    }));
    let p = find(&c, "linked");
    select(&mut c, (p, 0), (p, 6));
    act(
        &mut c,
        WidgetAction::OpenInlineModal(kata_ui::InlineModalKind::Hyperlink),
    );
    c.inline_modal_text = "https://example.org".into();
    press(&mut c, UiKey::Enter, "");
    let p = find(&c, "field: ");
    caret(&mut c, p, 7);
    run(&mut c, WordCommand::PageCount);
    let p = find(&c, "picture: ");
    caret(&mut c, p, 9);
    assert!(c.insert_picture_bytes(tiny_png(), "red"));
    let p = find(&c, "notes");
    caret(&mut c, p, 5);
    act(&mut c, WidgetAction::InsertFootnote);
    type_text(&mut c, "a footnote");
    let p = find(&c, "tail");
    caret(&mut c, p, 4);
    run(&mut c, WordCommand::Endnote);
    type_text(&mut c, "an endnote");
    act(&mut c, WidgetAction::InsertHeaderFooter { is_header: true });
    type_text(&mut c, "my header");
    act(&mut c, WidgetAction::HeaderFooterClose);
    let p = find(&c, "Alpha");
    caret(&mut c, p, 5);
    c.handle_event(UiEvent::RibbonAction(RibbonCommand::ToggleTrackChanges));
    type_text(&mut c, "NEW");
    c.handle_event(UiEvent::RibbonAction(RibbonCommand::ToggleTrackChanges));
    let p = find(&c, "notes");
    caret(&mut c, p, 0);
    act(&mut c, WidgetAction::InsertTable { rows: 3, cols: 2 });
    for word in ["pear", "2", "fig", "1", "apple", "3"] {
        type_text(&mut c, word);
        press(&mut c, UiKey::Tab, "");
    }
    c.doc
}

/// Selections to try every command with.
fn places(doc: &Document) -> Vec<(&'static str, Selection)> {
    let c = open(doc.clone());
    let at = |text: &str, from: usize, to: usize| {
        let p = find(&c, text);
        Selection {
            anchor: DocPos::body(p, from),
            head: DocPos::body(p, to),
        }
    };
    let note = |b: &Block| match b {
        Block::Paragraph(p) => Selection::caret(DocPos::body(*p, 2)),
        Block::Table(_) => panic!("paragraph expected"),
    };
    let (alpha, tail) = (find(&c, "Alpha"), find(&c, "tail"));
    let across = |a: (NodeId, usize), b: (NodeId, usize)| Selection {
        anchor: DocPos::body(a.0, a.1),
        head: DocPos::body(b.0, b.1),
    };
    vec![
        ("start", at("Alpha", 0, 0)),
        ("change", at("Alpha", 6, 6)),
        ("word", at("Alpha", 9, 13)),
        ("backwards", at("Alpha", 13, 2)),
        ("everything", across((alpha, 3), (tail, 2))),
        ("everything backwards", across((tail, 2), (alpha, 3))),
        ("list", at("second item", 4, 4)),
        (
            "lines",
            across((find(&c, "one,two"), 0), (find(&c, "three,four"), 5)),
        ),
        ("comment", at("commented", 3, 3)),
        ("link", at("linked", 3, 3)),
        ("field", at("field: ", 7, 7)),
        ("picture", at("picture: ", 9, 10)),
        ("cell", at("fig", 1, 1)),
        (
            "cells",
            across((find(&c, "pear"), 1), (find(&c, "apple"), 2)),
        ),
        (
            "into table",
            across((find(&c, "commented"), 2), (find(&c, "fig"), 1)),
        ),
        ("end", at("tail", 5, 5)),
        ("footnote", note(&doc.footnotes[&1].blocks[0])),
        ("endnote", note(&doc.endnotes[&1].blocks[0])),
        (
            "header",
            note(&doc.headers.values().next().unwrap().blocks[0]),
        ),
    ]
}

const ANSWERS: &[(Prompt, &str)] = &[
    (Prompt::StyleName, "My style"),
    (Prompt::PageNumberStart, "5"),
    (Prompt::PageColor, "#FFEEDD"),
    (Prompt::Columns, "2"),
    (Prompt::RowHeight, "1 in"),
    (Prompt::ColumnWidth, "2 cm"),
    (Prompt::AltText, "a red box"),
    (Prompt::Crop, "10, 0, 20, 5"),
    (Prompt::CommentReply, "Yes"),
    (Prompt::FieldCode, "PAGE"),
    (Prompt::Language, "de-DE"),
    (Prompt::CharacterSpacing, "1.5"),
];

fn check(name: &str, doc: &Document, sel: Selection, edit: impl FnOnce(&mut AppController)) {
    let mut c = open(doc.clone());
    c.doc.selection = sel;
    let before = content(&c.doc);
    let steps = c.doc.undo_stack.undo.len();
    edit(&mut c);
    c.doc
        .check_invariants()
        .unwrap_or_else(|e| panic!("{name}: {e}"));
    for pos in [c.doc.selection.anchor, c.doc.selection.head] {
        let p = c.doc.paragraph(pos.paragraph);
        let p = p.unwrap_or_else(|| panic!("{name}: the cursor is nowhere"));
        assert!(pos.byte_offset <= p.logical_len(), "{name}: cursor");
        assert!(
            p.plain_text().is_char_boundary(pos.byte_offset),
            "{name}: cursor"
        );
    }
    let after = content(&c.doc);
    // Fields may be refreshed in a second step.
    let new_steps = c.doc.undo_stack.undo.len() - steps;
    assert!(new_steps <= 2, "{name}: {new_steps} undo steps");
    assert!(new_steps > 0 || before == after, "{name}: cannot be undone");
    for _ in 0..new_steps {
        c.handle_event(UiEvent::RibbonAction(RibbonCommand::Undo));
    }
    assert!(content(&c.doc) == before, "{name}: undo");
    for _ in 0..new_steps {
        c.handle_event(UiEvent::RibbonAction(RibbonCommand::Redo));
    }
    assert!(content(&c.doc) == after, "{name}: redo");
}

fn check_commands(places: &[(&str, Selection)], doc: &Document, commands: &[CommandInfo]) {
    for (place, sel) in places {
        for info in commands {
            // Marking as final starts a new history, and showing a code is only a view.
            let own_way = matches!(
                info.command,
                WordCommand::Ask(_) | WordCommand::MarkFinal | WordCommand::FieldCodesHere
            );
            if !own_way {
                check(&format!("{} at {place}", info.title), doc, *sel, |c| {
                    run(c, info.command);
                });
            }
        }
    }
}

fn check_all(places: &[(&str, Selection)], doc: &Document) {
    // The commands do not depend on each other, so they are checked side by side.
    std::thread::scope(|scope| {
        for commands in COMMANDS.chunks(COMMANDS.len().div_ceil(4)) {
            scope.spawn(|| check_commands(places, doc, commands));
        }
    });
    for (place, sel) in places {
        for (prompt, text) in ANSWERS {
            check(&format!("{prompt:?} at {place}"), doc, *sel, |c| {
                answer(c, *prompt, text);
            });
        }
        for action in [
            WidgetAction::InsertFootnote,
            WidgetAction::InsertHeaderFooter { is_header: false },
            WidgetAction::InsertPageNumber,
            WidgetAction::ChangeCase(kata_ui::CaseTransform::Upper),
            WidgetAction::ToggleList(1),
            WidgetAction::SetColumns(2),
            WidgetAction::Ribbon(RibbonCommand::ClearDirectCharFormat),
            WidgetAction::Ribbon(RibbonCommand::ApplyStyle("Heading2".into())),
        ] {
            check(&format!("{action:?} at {place}"), doc, *sel, |c| {
                act(c, action.clone());
            });
        }
    }
}

#[test]
fn every_command_works_everywhere_in_the_text() {
    let doc = rich();
    check_all(&places(&doc)[..10], &doc);
}

#[test]
fn every_command_works_in_tables_notes_and_headers() {
    let doc = rich();
    check_all(&places(&doc)[10..], &doc);
}

#[test]
fn every_command_works_in_an_empty_document() {
    let doc = blank().doc;
    check_all(&[("empty", doc.selection)], &doc);
}

#[test]
fn shortcuts_are_unique_and_every_tab_with_commands_has_a_menu() {
    let mut seen = std::collections::BTreeSet::new();
    for c in COMMANDS.iter().filter(|c| !c.shortcut.is_empty()) {
        assert!(seen.insert(c.shortcut), "{} is used twice", c.shortcut);
    }
    let mut c = blank();
    act(&mut c, WidgetAction::SelectTab(RibbonTab::Home));
    act(
        &mut c,
        WidgetAction::TogglePopover(kata_ui::ActivePopover::More(RibbonTab::Home)),
    );
    let frame = kata_ui::widgets::build_word_ui_frame(&c);
    let small_caps = WidgetAction::Word(WordCommand::SmallCaps);
    let hit = frame.hits.iter().find(|h| h.action == small_caps).unwrap();
    let (x, y) = (hit.rect.x + 9.0, hit.rect.y + 9.0);
    type_text(&mut c, "abc");
    let p = find(&c, "abc");
    select(&mut c, (p, 0), (p, 3));
    c.handle_event(UiEvent::PointerDown {
        x,
        y,
        clicks: 1,
        mods: Modifiers::default(),
    });
    assert!(c.active_resolved_run_props().small_caps);
}

#[test]
fn moving_by_word_line_paragraph_and_page() {
    let mut c = blank();
    let long = "word ".repeat(60);
    lines(&mut c, &["one two, three", long.trim_end(), "last"]);
    let ids = paras(&c);
    let head = |c: &AppController| {
        let h = c.doc.selection.head;
        (
            ids.iter().position(|id| *id == h.paragraph).unwrap(),
            h.byte_offset,
        )
    };
    press(&mut c, UiKey::Home, "c");
    assert_eq!(head(&c), (0, 0));
    press(&mut c, UiKey::Right, "c");
    assert_eq!(head(&c), (0, 4));
    press(&mut c, UiKey::Right, "cs");
    assert_eq!((head(&c), c.doc.selection.anchor.byte_offset), ((0, 7), 4));
    // An arrow leaves the selection at its edge.
    press(&mut c, UiKey::Left, "");
    assert_eq!((head(&c), c.doc.selection.is_collapsed()), ((0, 4), true));
    press(&mut c, UiKey::Down, "c");
    assert_eq!(head(&c), (1, 0));
    press(&mut c, UiKey::End, "");
    let line_end = head(&c).1;
    assert!(line_end > 20 && line_end < long.len() - 10, "{line_end}");
    press(&mut c, UiKey::End, "");
    assert_eq!(head(&c), (1, line_end));
    press(&mut c, UiKey::Home, "");
    assert_eq!(head(&c), (1, 0));
    press(&mut c, UiKey::End, "c");
    assert_eq!(head(&c), (2, 4));
    press(&mut c, UiKey::Backspace, "c");
    assert_eq!(texts(&c)[2], "");
    press(&mut c, UiKey::Home, "c");
    press(&mut c, UiKey::Delete, "c");
    assert_eq!(texts(&c)[0], "two, three");
    for _ in 0..80 {
        press(&mut c, UiKey::End, "c");
        press(&mut c, UiKey::Enter, "");
    }
    press(&mut c, UiKey::Home, "c");
    press(&mut c, UiKey::PageDown, "");
    let first = c.doc.selection.head.paragraph;
    assert_ne!(first, ids[0]);
    press(&mut c, UiKey::PageUp, "");
    assert_eq!(c.doc.selection.head.paragraph, ids[0]);
}

#[test]
fn notes_can_be_written_right_away() {
    let mut c = blank();
    type_text(&mut c, "Text");
    act(&mut c, WidgetAction::InsertFootnote);
    type_text(&mut c, "My note");
    let Block::Paragraph(p) = c.doc.footnotes[&1].blocks[0] else {
        panic!("paragraph expected")
    };
    assert_eq!(c.doc.paragraph(p).unwrap().plain_text(), "My note");
    assert!(c.caret_place(c.doc.selection.head).is_some());
    run(&mut c, WordCommand::GoToNote);
    assert_eq!(
        c.doc.selection.head,
        DocPos::body(c.doc.first_paragraph_id(), 5)
    );
    type_text(&mut c, "!");
    run(&mut c, WordCommand::NextNote { back: true });
    run(&mut c, WordCommand::GoToNote);
    assert_eq!(c.doc.selection.head.paragraph, p);
    // Enter begins another paragraph of the note.
    press(&mut c, UiKey::End, "");
    press(&mut c, UiKey::Enter, "");
    type_text(&mut c, "more");
    assert_eq!(c.doc.paragraph(p).unwrap().plain_text(), "My note");
    let blocks = &c.doc.footnotes[&1].blocks;
    assert_eq!(blocks.len(), 2);
    let Block::Paragraph(second) = blocks[1] else {
        panic!("paragraph expected")
    };
    assert_eq!(c.doc.paragraph(second).unwrap().plain_text(), "more");
    // Notes and their text survive saving.
    let bytes = kata_ooxml::write_docx_bytes(&c.doc).unwrap();
    let back = kata_ooxml::read_docx_bytes(&bytes).unwrap();
    let Block::Paragraph(p) = back.footnotes.values().next().unwrap().blocks[1] else {
        panic!("paragraph expected")
    };
    assert_eq!(back.paragraph(p).unwrap().plain_text(), "more");
}

/// Double-clicks a point of the first page, given in inches from its corner.
fn double_click(c: &mut AppController, x: f32, y: f32) {
    let canvas = kata_ui::widgets::build_word_ui_frame(c).canvas_rect;
    let page = &c.layout.pages[0];
    let left = canvas.x + ((canvas.w - page.width.to_px_f32(96.0)) / 2.0).max(20.0);
    let top = canvas.y + AppController::PAGE_GAP_PX - c.scroll_y_px;
    c.handle_event(UiEvent::PointerDown {
        x: left + x * 96.0,
        y: top + y * 96.0,
        clicks: 2,
        mods: Modifiers::default(),
    });
    c.handle_event(UiEvent::PointerUp { x: 0.0, y: 0.0 });
}

#[test]
fn a_double_click_edits_the_header_and_another_goes_back() {
    let mut c = blank();
    type_text(&mut c, "Body");
    double_click(&mut c, 2.0, 0.4);
    assert!(c.editing_header_footer);
    assert_eq!(c.active_tab, RibbonTab::HeaderFooter);
    type_text(&mut c, "Head");
    let header = c.doc.headers.values().next().unwrap().blocks[0];
    let Block::Paragraph(p) = header else {
        panic!("paragraph expected")
    };
    assert_eq!(c.doc.paragraph(p).unwrap().plain_text(), "Head");
    double_click(&mut c, 2.0, 1.05);
    assert!(!c.editing_header_footer);
    assert_eq!(c.doc.selection.head.paragraph, c.doc.first_paragraph_id());
    assert_eq!(texts(&c), ["Body"]);
    // Opening it again finds the same header.
    double_click(&mut c, 2.0, 0.55);
    assert_eq!(c.doc.selection.head.paragraph, p);
    assert_eq!(c.doc.headers.len(), 1);
    press(&mut c, UiKey::Escape, "");
    assert!(!c.editing_header_footer);
}

#[test]
fn sections_have_page_settings_of_their_own() {
    let mut c = blank();
    lines(&mut c, &["one", "two"]);
    run(&mut c, named("Section Break: Next Page"));
    assert_eq!((c.doc.sections.len(), c.current_section()), (2, 1));
    act(&mut c, WidgetAction::ToggleOrientation);
    answer(&mut c, Prompt::PageNumberStart, "7");
    run(&mut c, WordCommand::PageNumberFormat(NumFmt::LowerRoman));
    let first = &c.doc.sections[0].props;
    assert!(first.page_width < first.page_height && first.page_number_start.is_none());
    let second = &c.doc.sections[1].props;
    assert!(second.page_width > second.page_height);
    assert_eq!(second.page_number_start, Some(7));
    // Headers start out shared and can be separated.
    run(&mut c, WordCommand::EditHeader);
    type_text(&mut c, "both");
    run(&mut c, WordCommand::LinkToPrevious);
    assert_eq!(c.doc.headers.len(), 2);
    let ids: Vec<_> = c
        .doc
        .sections
        .iter()
        .map(|s| s.props.header_default)
        .collect();
    assert_ne!(ids[0], ids[1]);
    run(&mut c, WordCommand::NextHeaderSection { back: true });
    assert_eq!(c.current_section(), 0);
    act(&mut c, WidgetAction::HeaderFooterClose);
    run(&mut c, WordCommand::RemoveSectionBreak);
    assert_eq!(c.doc.sections.len(), 1);
    let only = &c.doc.sections[0].props;
    assert!(
        only.page_width > only.page_height,
        "the later settings stay"
    );
}

#[test]
fn tables_become_text_and_back() {
    let mut c = blank();
    lines(&mut c, &["before", "b\t2", "a\t10", "c\t1", "after"]);
    let (from, to) = (find(&c, "b\t2"), find(&c, "c\t1"));
    select(&mut c, (from, 0), (to, 3));
    run(&mut c, WordCommand::TextToTable);
    let id = *c.doc.tables.keys().next().unwrap();
    assert_eq!(
        (
            c.doc.tables[&id].rows.len(),
            c.doc.tables[&id].grid_cols.len()
        ),
        (3, 2)
    );
    assert_eq!(
        texts(&c),
        ["before", "b", "2", "a", "10", "c", "1", "after"]
    );
    // The first row is a header; numbers sort by value.
    let p = find(&c, "10");
    caret(&mut c, p, 0);
    run(&mut c, WordCommand::SortTable { ascending: true });
    assert_eq!(texts(&c)[1..7], ["b", "2", "c", "1", "a", "10"]);
    answer(&mut c, Prompt::ColumnWidth, "2 in");
    assert_eq!(c.doc.tables[&id].grid_cols[1], Twip(2880));
    run(&mut c, WordCommand::DistributeColumns);
    let cols = &c.doc.tables[&id].grid_cols;
    assert_eq!(cols[0], cols[1]);
    run(&mut c, WordCommand::SplitTable);
    assert_eq!(c.doc.tables.len(), 2);
    press(&mut c, UiKey::Char('z'), "c");
    run(&mut c, WordCommand::TableToText);
    assert_eq!(texts(&c), ["before", "b\t2", "c\t1", "a\t10", "after"]);
}

#[test]
fn styles_can_be_made_changed_and_deleted() {
    let mut c = blank();
    lines(&mut c, &["styled", "plain"]);
    let p = find(&c, "styled");
    select(&mut c, (p, 0), (p, 6));
    act(
        &mut c,
        WidgetAction::SetFontSize(kata_primitives::HalfPt(50)),
    );
    answer(&mut c, Prompt::StyleName, "Big Text");
    assert_eq!(c.doc.styles.styles["BigText"].name, "Big Text");
    let other = find(&c, "plain");
    caret(&mut c, other, 1);
    c.handle_event(UiEvent::RibbonAction(RibbonCommand::ApplyStyle(
        "BigText".into(),
    )));
    assert_eq!(c.active_resolved_run_props().size.0, 50);
    select(&mut c, (other, 0), (other, 5));
    act(
        &mut c,
        WidgetAction::SetFontSize(kata_primitives::HalfPt(60)),
    );
    run(&mut c, WordCommand::UpdateStyle);
    caret(&mut c, p, 1);
    assert_eq!(c.active_resolved_run_props().size.0, 60);
    let bytes = kata_ooxml::write_docx_bytes(&c.doc).unwrap();
    let back = kata_ooxml::read_docx_bytes(&bytes).unwrap();
    assert_eq!(back.styles.styles["BigText"].name, "Big Text");
    run(&mut c, WordCommand::DeleteStyle);
    assert!(!c.doc.styles.styles.contains_key("BigText"));
    assert!(c.active_resolved_run_props().size.0 < 50);
    run(&mut c, WordCommand::DeleteStyle);
    assert_eq!(
        c.doc.styles.styles.len(),
        StyleRegistry::with_word_defaults().styles.len()
    );
}

#[test]
fn single_changes_and_comments() {
    let mut c = open(rich());
    let p = find(&c, "Alpha");
    press(&mut c, UiKey::Home, "c");
    run(&mut c, WordCommand::NextChange { back: false });
    let sel = c.doc.selection;
    assert_eq!((sel.anchor.byte_offset, sel.head.byte_offset), (5, 8));
    run(
        &mut c,
        WordCommand::ResolveChange {
            accept: false,
            go_on: true,
        },
    );
    let text = c.doc.paragraph(p).unwrap().plain_text();
    assert!(text.starts_with("Alpha beta"), "{text}");
    run(&mut c, WordCommand::NextComment { back: false });
    answer(&mut c, Prompt::CommentReply, "Yes");
    assert_eq!(c.doc.comments.len(), 2);
    run(&mut c, WordCommand::ResolveComment);
    run(
        &mut c,
        WordCommand::DeleteAllComments {
            only_resolved: true,
        },
    );
    assert!(c.doc.comments.is_empty(), "answers go with their comment");
}

#[test]
fn repeating_the_last_action() {
    let mut c = blank();
    lines(&mut c, &["one", "two"]);
    let ids = paras(&c);
    select(&mut c, (ids[0], 0), (ids[0], 3));
    press(&mut c, UiKey::Char('b'), "c");
    select(&mut c, (ids[1], 0), (ids[1], 3));
    press(&mut c, UiKey::F(4), "");
    assert!(c.active_resolved_run_props().bold);
}

#[test]
fn paragraph_commands_reach_every_selected_paragraph() {
    let mut c = blank();
    lines(&mut c, &["a", "b", "c"]);
    let ids = paras(&c);
    select(&mut c, (ids[2], 0), (ids[0], 0));
    press(&mut c, UiKey::Char('e'), "c");
    let centred = |c: &AppController, i: usize| {
        c.doc.paragraph(ids[i]).unwrap().props.alignment == Some(kata_model::Alignment::Center)
    };
    // The last paragraph is only touched at its start.
    assert!(centred(&c, 0) && centred(&c, 1) && !centred(&c, 2));
    press(&mut c, UiKey::Up, "as");
    assert_eq!(texts(&c), ["a", "b", "c"], "already on top");
    press(&mut c, UiKey::Down, "as");
    assert_eq!(texts(&c), ["c", "a", "b"]);
}

#[test]
fn changing_case_keeps_formatting_and_pictures() {
    let mut c = blank();
    type_text(&mut c, "straße one. two");
    let p = c.doc.first_paragraph_id();
    select(&mut c, (p, 8), (p, 11));
    press(&mut c, UiKey::Char('b'), "c");
    caret(&mut c, p, 11);
    assert!(c.insert_picture_bytes(tiny_png(), "red"));
    let end = c.doc.paragraph(p).unwrap().logical_len();
    select(&mut c, (p, 0), (p, end));
    act(
        &mut c,
        WidgetAction::ChangeCase(kata_ui::CaseTransform::Upper),
    );
    let para = c.doc.paragraph(p).unwrap();
    assert_eq!(para.plain_text(), "STRASSE ONE . TWO");
    let has_picture = |r: &kata_model::Run| matches!(r.content, InlineKind::InlineImage { .. });
    assert!(para.runs.iter().any(has_picture));
    let one = para
        .runs
        .iter()
        .find(|r| r.content.as_text() == Some("ONE"));
    assert!(one.is_some_and(|r| r.props.bold == kata_model::ToggleProp::ToggleOn));
}

#[test]
fn page_look_survives_saving() {
    let mut c = blank();
    lines(&mut c, &["one", "two"]);
    answer(&mut c, Prompt::PageColor, "cream");
    run(
        &mut c,
        WordCommand::LineNumbers(Some(LineNumberRestart::Page)),
    );
    run(&mut c, WordCommand::LineBetweenColumns);
    let p = c.doc.first_paragraph_id();
    select(&mut c, (p, 0), (p, 3));
    run(&mut c, WordCommand::SmallCaps);
    answer(&mut c, Prompt::CharacterSpacing, "1.5");
    let bytes = kata_ooxml::write_docx_bytes(&c.doc).unwrap();
    let mut back = open(kata_ooxml::read_docx_bytes(&bytes).unwrap());
    assert_eq!(
        back.doc.settings.page_color,
        Some(Color::rgb(0xFF, 0xF8, 0xE1))
    );
    let props = &back.doc.sections[0].props;
    let numbers = props.line_numbers.unwrap();
    assert_eq!(
        (numbers.every, numbers.restart),
        (1, LineNumberRestart::Page)
    );
    assert!(props.column_separator);
    let p = back.doc.first_paragraph_id();
    caret(&mut back, p, 2);
    let run = back.active_resolved_run_props();
    assert!(run.small_caps);
    assert_eq!(run.spacing, Twip(30));
}

/// Picks a file in the dialog that is open.
fn choose_file(ctrl: &mut AppController, path: &std::path::Path) {
    let browser = ctrl.file_browser.as_mut().unwrap();
    browser.navigate_to(path.parent().unwrap().to_path_buf());
    let n = browser.entries.iter().position(|e| e.path == path).unwrap();
    act(ctrl, WidgetAction::FileBrowserClickEntry(n));
    press(ctrl, UiKey::Enter, "");
}

#[test]
fn text_from_another_file_brings_its_styles_lists_and_pictures() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("other.docx");
    std::fs::write(&path, kata_ooxml::write_docx_bytes(&rich()).unwrap()).unwrap();
    let mut c = blank();
    lines(&mut c, &["mine", "end"]);
    act(&mut c, WidgetAction::ToggleList(2));
    let p = find(&c, "mine");
    caret(&mut c, p, 0);
    run(&mut c, WordCommand::TextFromFile);
    choose_file(&mut c, &path);
    assert!(c.file_browser.is_none(), "{:?}", c.file_browser);
    c.doc.check_invariants().unwrap();
    let all = texts(&c);
    assert_eq!(all.first().map(String::as_str), Some("mine"));
    assert_eq!(all.last().map(String::as_str), Some("end"));
    assert!(all.iter().any(|t| t.contains("Second sentence")));
    assert_eq!((c.doc.tables.len(), c.doc.media.len()), (1, 1));
    let list = |text: &str| {
        c.doc
            .paragraph(find(&c, text))
            .unwrap()
            .props
            .list_ref
            .unwrap()
    };
    assert_ne!(
        list("first item").num_id,
        list("end").num_id,
        "lists count separately"
    );
    press(&mut c, UiKey::Char('z'), "c");
    assert_eq!(texts(&c), ["mine", "end"]);
}

#[test]
fn comparing_shows_the_changes_and_keeps_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.docx");
    let mut old = blank();
    type_text(&mut old, "The quick fox");
    std::fs::write(&path, kata_ooxml::write_docx_bytes(&old.doc).unwrap()).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let mut c = blank();
    type_text(&mut c, "The slow fox");
    c.dirty_since_save = false;
    run(&mut c, named("Compare Documents..."));
    let press_in_form = |c: &mut AppController, action| {
        act(c, WidgetAction::Form(Box::new(action)));
    };
    press_in_form(&mut c, kata_ui::FormAction::Press("browse1"));
    choose_file(&mut c, &path);
    press_in_form(&mut c, kata_ui::FormAction::Ok);
    let p = c.doc.first_paragraph_id();
    let runs = &c.doc.paragraph(p).unwrap().runs;
    assert!(runs.iter().any(|r| r.revision.is_some()), "{runs:?}");
    assert!(c.dirty_since_save && c.current_file.is_none());
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
}

fn runs(ctrl: &AppController, para: NodeId) -> Vec<(String, Option<kata_model::RevisionKind>)> {
    let p = ctrl.doc.paragraph(para).unwrap();
    let text = |r: &kata_model::Run| r.content.as_text().unwrap_or("?").to_string();
    p.runs
        .iter()
        .map(|r| (text(r), r.revision.as_ref().map(|v| v.kind)))
        .collect()
}

#[test]
fn track_changes_records_what_is_typed_deleted_and_formatted() {
    use kata_model::RevisionKind::{Delete, FormatChange, Insert};
    let mut c = blank();
    type_text(&mut c, "one two three");
    let p = c.doc.first_paragraph_id();
    c.handle_event(UiEvent::RibbonAction(RibbonCommand::ToggleTrackChanges));
    caret(&mut c, p, 4);
    type_text(&mut c, "a");
    type_text(&mut c, "b");
    // One's own new text just goes away.
    press(&mut c, UiKey::Backspace, "");
    let part = |t: &str, k| (t.to_string(), k);
    assert_eq!(
        runs(&c, p),
        [
            part("one ", None),
            part("a", Some(Insert)),
            part("two three", None)
        ]
    );
    // Deleting walks over text that is only marked.
    press(&mut c, UiKey::Delete, "");
    press(&mut c, UiKey::Delete, "");
    caret(&mut c, p, 4);
    press(&mut c, UiKey::Backspace, "");
    press(&mut c, UiKey::Backspace, "");
    assert_eq!(
        runs(&c, p),
        [
            part("on", None),
            part("e ", Some(Delete)),
            part("a", Some(Insert)),
            part("tw", Some(Delete)),
            part("o three", None)
        ]
    );
    select(&mut c, (p, 9), (p, 14));
    press(&mut c, UiKey::Char('b'), "c");
    assert_eq!(
        runs(&c, p).last().unwrap(),
        &part("three", Some(FormatChange))
    );
    // Everything survives saving, with date and author.
    let bytes = kata_ooxml::write_docx_bytes(&c.doc).unwrap();
    let back = open(kata_ooxml::read_docx_bytes(&bytes).unwrap());
    let q = back.doc.first_paragraph_id();
    assert_eq!(
        back.doc.paragraph(q).unwrap().runs,
        c.doc.paragraph(p).unwrap().runs
    );
    let date = &c.doc.paragraph(p).unwrap().runs[1]
        .revision
        .as_ref()
        .unwrap()
        .meta
        .timestamp;
    assert!(date.starts_with("20") && date.ends_with('Z'), "{date}");

    let mut rejected = open(c.doc.clone());
    rejected.handle_event(UiEvent::RibbonAction(RibbonCommand::RejectAllChanges));
    let para = rejected.doc.paragraph(p).unwrap();
    assert_eq!(
        (para.plain_text().as_str(), para.runs.len()),
        ("one two three", 1)
    );
    c.handle_event(UiEvent::RibbonAction(RibbonCommand::AcceptAllChanges));
    assert_eq!(c.doc.paragraph(p).unwrap().plain_text(), "onao three");
}

#[test]
fn tracked_deletion_of_several_paragraphs_keeps_them() {
    let mut c = blank();
    lines(&mut c, &["one", "two", "three"]);
    c.handle_event(UiEvent::RibbonAction(RibbonCommand::ToggleTrackChanges));
    press(&mut c, UiKey::Char('a'), "c");
    press(&mut c, UiKey::Delete, "");
    assert_eq!(texts(&c), ["one", "two", "three"]);
    c.handle_event(UiEvent::RibbonAction(RibbonCommand::RejectAllChanges));
    assert_eq!(texts(&c), ["one", "two", "three"]);
}

#[test]
fn undo_puts_links_bookmarks_and_comments_back() {
    let doc = rich();
    for (text, at) in [
        ("linked", 0),
        ("linked", 2),
        ("commented", 0),
        ("commented", 4),
    ] {
        for key in [None, Some(UiKey::Delete)] {
            let sel = {
                let c = open(doc.clone());
                Selection::caret(DocPos::body(find(&c, text), at))
            };
            check(&format!("{key:?} in {text}"), &doc, sel, |c| match key {
                Some(key) => press(c, key, ""),
                None => type_text(c, "xyz"),
            });
        }
    }
}

#[test]
fn answers_to_comments_survive_saving() {
    let mut c = open(rich());
    run(&mut c, WordCommand::NextComment { back: false });
    answer(&mut c, Prompt::CommentReply, "Yes & <no>\nsecond line");
    run(&mut c, WordCommand::ResolveComment);
    let bytes = kata_ooxml::write_docx_bytes(&c.doc).unwrap();
    let back = kata_ooxml::read_docx_bytes(&bytes).unwrap();
    let thread = |d: &Document| {
        let all = d.comments.values();
        let all = all.map(|c| (c.text.clone(), c.parent_id, c.resolved, c.start_offset));
        all.collect::<Vec<_>>()
    };
    assert_eq!(thread(&back), thread(&c.doc));
}

#[test]
fn undoing_a_merge_brings_the_heading_back() {
    let mut c = blank();
    lines(&mut c, &["text", "heading"]);
    c.handle_event(UiEvent::RibbonAction(RibbonCommand::ApplyStyle(
        "Heading1".into(),
    )));
    let p = find(&c, "heading");
    caret(&mut c, p, 0);
    press(&mut c, UiKey::Backspace, "");
    assert_eq!(texts(&c), ["textheading"]);
    press(&mut c, UiKey::Char('z'), "c");
    let style = &c.doc.paragraph(p).unwrap().props.style_id;
    assert_eq!(style.as_deref(), Some("Heading1"));
}

#[test]
fn words_with_apostrophes_and_bold_letters_are_one_word() {
    let mut c = blank();
    type_text(&mut c, "the documentt don\u{2019}t");
    let p = c.doc.first_paragraph_id();
    select(&mut c, (p, 4), (p, 7));
    press(&mut c, UiKey::Char('b'), "c");
    let mut checker = kata_review::SpellChecker::with_builtin_dictionaries();
    checker.add_custom_word("don\u{2019}t");
    let found: Vec<_> = checker.check_document(&c.doc);
    let words: Vec<_> = found
        .iter()
        .map(|i| (i.word.as_str(), i.start, i.end))
        .collect();
    assert_eq!(words, [("documentt", 4, 13)]);
}

/// Only checks something where such a dictionary is installed.
#[test]
fn an_installed_dictionary_knows_ordinary_words() {
    if !std::path::Path::new("/usr/share/hunspell/en_US.dic").exists() {
        return;
    }
    let mut checker = kata_review::SpellChecker::with_builtin_dictionaries();
    checker.use_installed_dictionaries();
    let good = "I haven't walked through these particularly unforgettable neighbourhoods' \
        cities, although photographers' tripods were carried happily by Paris-based colleagues";
    for word in good
        .split([' ', '-'])
        .filter(|w| !w.contains("neighbourhoods"))
    {
        let word = word.trim_matches(['\'', ',']);
        assert!(checker.is_valid_word(word, "en-US"), "{word}");
    }
    for word in ["recieve", "teh", "wich", "definately"] {
        assert!(!checker.is_valid_word(word, "en-US"), "{word}");
    }
    assert_eq!(checker.suggest("recieve", "en-US", 3)[0], "receive");
    assert_eq!(checker.suggest("teh", "en-US", 1), ["the"]);
    // A language without a dictionary is not checked.
    assert!(checker.is_valid_word("zzxxyy", "tlh-XX"));
}

fn style_para(c: &mut AppController, text: &str, style: &str) -> NodeId {
    let p = find(c, text);
    caret(c, p, 0);
    c.handle_event(UiEvent::RibbonAction(RibbonCommand::ApplyStyle(
        style.into(),
    )));
    p
}

fn shown(c: &AppController) -> Vec<String> {
    let all = c.doc.ordered_paragraph_ids();
    all.into_iter()
        .map(|id| c.doc.paragraph(id).unwrap().visible_text())
        .collect()
}

#[test]
fn table_of_contents_has_pages_links_and_updates() {
    let mut c = blank();
    lines(
        &mut c,
        &["start", "First", "text", "Second", "more", "Deeper"],
    );
    for (text, style) in [
        ("First", "Heading1"),
        ("Second", "Heading1"),
        ("Deeper", "Heading2"),
    ] {
        let p = style_para(&mut c, text, style);
        if text != "First" {
            c.doc.selection = Selection::caret(DocPos::body(p, 0));
            c.handle_event(UiEvent::RibbonAction(RibbonCommand::InsertPageBreak));
        }
    }
    let start = find(&c, "start");
    caret(&mut c, start, 0);
    let before = shown(&c);
    run(&mut c, WordCommand::TableOfContents);
    let wanted = ["Contents", "First 1", "Second 2", "Deeper 3", "start"];
    assert_eq!(shown(&c)[..5], wanted);
    // One step to undo, and one to redo
    press(&mut c, UiKey::Char('z'), "c");
    assert_eq!(shown(&c), before);
    press(&mut c, UiKey::Char('y'), "c");
    assert_eq!(shown(&c)[..5], wanted);

    // The lines lead to the headings.
    let line = c.doc.ordered_paragraph_ids()[2];
    caret(&mut c, line, 2);
    run(&mut c, WordCommand::OpenLink);
    let there = c.doc.selection.head.paragraph;
    assert!(
        c.doc
            .paragraph(there)
            .unwrap()
            .visible_text()
            .ends_with("Second")
    );

    // Changed headings appear after an update; nothing changes in a second one.
    let first = c.doc.ordered_paragraph_ids()[5];
    caret(&mut c, first, 5);
    type_text(&mut c, " part");
    press(&mut c, UiKey::F(9), "");
    assert_eq!(
        shown(&c)[..5],
        ["Contents", "First part 1", "Second 2", "Deeper 3", "start"]
    );
    let revision = c.doc.clone();
    press(&mut c, UiKey::F(9), "");
    assert_eq!(c.doc.paragraphs, revision.paragraphs);

    // Word finds a field around the lines, and Kata finds the lines again.
    let bytes = kata_ooxml::write_docx_bytes(&c.doc).unwrap();
    let xml = document_xml(&bytes);
    assert_eq!(
        xml.matches(r"TOC \o &quot;1-3&quot; \h \z \u").count()
            + xml.matches(r#"TOC \o "1-3" \h \z \u"#).count(),
        1
    );
    let count = |kind: &str| xml.matches(&format!("fldCharType=\"{kind}\"")).count();
    assert_eq!((count("begin"), count("separate"), count("end")), (4, 4, 4));
    let mut back = open(kata_ooxml::read_docx_bytes(&bytes).unwrap());
    assert_eq!(shown(&back), shown(&c));
    run(&mut back, WordCommand::RemoveToc);
    assert_eq!(shown(&back)[0], "start");
}

fn document_xml(docx: &[u8]) -> String {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(docx)).unwrap();
    let mut file = zip.by_name("word/document.xml").unwrap();
    let mut out = String::new();
    std::io::Read::read_to_string(&mut file, &mut out).unwrap();
    out
}

#[test]
fn a_long_table_of_contents_moves_the_pages_it_shows() {
    let mut c = blank();
    let names: Vec<String> = (0..70).map(|i| format!("Chapter {i}")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    lines(&mut c, &refs);
    press(&mut c, UiKey::Char('a'), "c");
    c.handle_event(UiEvent::RibbonAction(RibbonCommand::ApplyStyle(
        "Heading1".into(),
    )));
    let first = c.doc.first_paragraph_id();
    caret(&mut c, first, 0);
    run(&mut c, WordCommand::TableOfContents);
    for id in c.doc.ordered_paragraph_ids().into_iter().skip(71) {
        let page = c.layout.caret_rect(DocPos::body(id, 0)).unwrap().0 + 1;
        let name = c.doc.paragraph(id).unwrap().visible_text();
        assert!(
            shown(&c).contains(&format!("{name} {page}")),
            "{name} is on page {page}"
        );
    }
}

#[test]
fn figures_and_index() {
    let mut c = blank();
    lines(&mut c, &["apple and pear", "pear again", "end"]);
    let first = c.doc.first_paragraph_id();
    caret(&mut c, first, 0);
    c.dispatch_widget_action(WidgetAction::InsertCaption, 0.0, 0.0);
    type_text(&mut c, ": Caption description");
    press(&mut c, UiKey::Enter, "");
    for (text, at) in [("apple and pear", 11), ("pear again", 1)] {
        let p = find(&c, text);
        caret(&mut c, p, at);
        run(&mut c, WordCommand::MarkIndexEntry);
    }
    let end = find(&c, "end");
    caret(&mut c, end, 0);
    run(&mut c, WordCommand::InsertIndex);
    run(&mut c, WordCommand::TableOfFigures);
    let all = shown(&c);
    assert!(
        all.contains(&"pear, 1, 1".to_string()) || all.contains(&"pear, 1".to_string()),
        "{all:?}"
    );
    assert!(
        all.contains(&"Figure 1: Caption description 1".to_string()),
        "{all:?}"
    );
    let bytes = kata_ooxml::write_docx_bytes(&c.doc).unwrap();
    let back = open(kata_ooxml::read_docx_bytes(&bytes).unwrap());
    assert_eq!(shown(&back), all);
}

#[test]
fn small_tools() {
    let mut c = blank();
    type_text(&mut c, "costs 20AC");
    press(&mut c, UiKey::Char('x'), "a");
    assert_eq!(texts(&c), ["costs \u{20ac}"]);
    press(&mut c, UiKey::Char('x'), "a");
    assert_eq!(texts(&c), ["costs 20AC"]);

    let mut c = blank();
    lines(&mut c, &["one", "two", "three"]);
    let (one, two, three) = (find(&c, "one"), find(&c, "two"), find(&c, "three"));
    caret(&mut c, one, 3);
    type_text(&mut c, "!");
    caret(&mut c, two, 0);
    press(&mut c, UiKey::F(5), "s");
    assert_eq!(c.doc.selection.head.paragraph, one);

    // The spike collects pieces and puts them in together.
    for p in [one, three] {
        let len = c.doc.paragraph(p).unwrap().logical_len();
        select(&mut c, (p, 0), (p, len));
        press(&mut c, UiKey::F(3), "c");
    }
    caret(&mut c, two, 3);
    press(&mut c, UiKey::F(3), "cs");
    assert_eq!(c.doc.paragraph(two).unwrap().plain_text(), "twoone!three");

    let mut c = blank();
    c.handle_event(UiEvent::RibbonAction(RibbonCommand::InsertTable {
        rows: 2,
        cols: 3,
    }));
    let table = *c.doc.tables.keys().next().unwrap();
    let cell = |c: &AppController, row: usize, col: usize| match c.doc.tables[&table].rows[row]
        .cells[col]
        .blocks[0]
    {
        Block::Paragraph(p) => p,
        Block::Table(_) => unreachable!(),
    };
    for (col, text) in [(0, "$1,200.50"), (1, "2")] {
        let p = cell(&c, 0, col);
        caret(&mut c, p, 0);
        type_text(&mut c, text);
    }
    let p = cell(&c, 0, 2);
    caret(&mut c, p, 0);
    answer(&mut c, Prompt::Formula, "A1*B1 \\# \"#,##0.00\"");
    let p = cell(&c, 0, 2);
    assert_eq!(c.doc.paragraph(p).unwrap().visible_text(), "2,401.00");
    run(&mut c, WordCommand::CheckAccessibility);
    assert!(
        c.status_message
            .as_deref()
            .unwrap()
            .contains("no header row")
    );
}

#[test]
fn links_open_only_web_addresses() {
    let mut c = open(rich());
    let p = find(&c, "linked");
    let set = |c: &mut AppController, target: &str| {
        c.doc.paragraphs.get_mut(&p).unwrap().hyperlinks[0].target = target.into();
        caret(c, p, 2);
        run(c, WordCommand::OpenLink);
        c.status_message.clone().unwrap()
    };
    assert_eq!(
        set(&mut c, "https://example.com"),
        "Link: https://example.com"
    );
    for bad in ["file:///etc/passwd", "javascript:alert(1)", "/bin/sh", "-x"] {
        assert!(set(&mut c, bad).starts_with("Kata only opens"), "{bad}");
    }
    assert!(set(&mut c, "#gone").contains("no longer exists"));
}

#[test]
fn text_after_a_page_break_is_a_paragraph_of_its_own() {
    let mut c = blank();
    type_text(&mut c, "beforeafter");
    let p = c.doc.first_paragraph_id();
    caret(&mut c, p, 6);
    c.handle_event(UiEvent::RibbonAction(RibbonCommand::InsertPageBreak));
    assert_eq!(shown(&c), ["before", "after"]);
    let next = c.doc.selection.head;
    assert_eq!((next.paragraph, next.byte_offset), (find(&c, "after"), 0));
    c.handle_event(UiEvent::RibbonAction(RibbonCommand::ApplyStyle(
        "Quote".into(),
    )));
    assert_eq!(c.doc.paragraph(p).unwrap().props.style_id, None);
    c.handle_event(UiEvent::RibbonAction(RibbonCommand::ApplyStyle(
        "Normal".into(),
    )));
    // It starts at the top of the page, without an empty line above.
    let (page, rect) = c.layout.caret_rect(next).unwrap();
    assert_eq!((page, c.layout.pages.len()), (1, 2));
    assert_eq!(rect.y, c.layout.pages[1].body_rect.y);
    press(&mut c, UiKey::Char('z'), "c");
    press(&mut c, UiKey::Char('z'), "c");
    press(&mut c, UiKey::Char('z'), "c");
    assert_eq!(shown(&c), ["beforeafter"]);
}

/// Typing the name of a command and Enter runs that one and not one with a longer name.
#[test]
fn the_search_puts_the_best_command_first() {
    for command in COMMANDS {
        let found = kata_ui::overlays::filtered_palette_commands(command.title);
        assert_eq!(found[0].title, command.title);
    }
    let first = |query: &str| kata_ui::overlays::filtered_palette_commands(query)[0].title;
    assert_eq!(first("next record"), "Next Record");
    assert_eq!(first("line greeting"), "Greeting Line...");
}
