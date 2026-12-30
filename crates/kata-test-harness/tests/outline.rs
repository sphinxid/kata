//! The outline view: levels, folding, moving headings with their text, and typing in it.

use kata_layout::LayoutEngine;
use kata_model::{Block, DocPos, Document, Paragraph, ParagraphProps, Selection};
use kata_primitives::NodeId;
use kata_ui::outline::OutlineCommand as O;
use kata_ui::widgets::{WidgetAction, build_word_ui_frame};
use kata_ui::{
    AppController, Modifiers, RibbonCommand, RibbonTab, UiEvent, UiKey, ViewMode, WordCommand as C,
};

/// `level` 0 is text.
fn document(lines: &[(u8, &str)]) -> AppController {
    let mut doc = Document::new_empty();
    let mut blocks = Vec::new();
    for (level, text) in lines {
        let id = doc.alloc_node_id();
        let props = ParagraphProps {
            style_id: (*level > 0).then(|| format!("Heading{level}")),
            ..ParagraphProps::default()
        };
        doc.paragraphs
            .insert(id, Paragraph::with_text(id, *text, props));
        blocks.push(Block::Paragraph(id));
    }
    doc.paragraphs.remove(&NodeId(1));
    doc.sections[0].blocks = blocks;
    doc.selection = Selection::caret(DocPos::body(doc.first_paragraph_id(), 0));
    let mut c = AppController::new(doc, LayoutEngine::deterministic());
    c.use_system_clipboard = false;
    c.relayout();
    run(&mut c, C::View(ViewMode::Outline));
    c
}

fn sample() -> AppController {
    document(&[
        (1, "One"),
        (0, "text of one"),
        (2, "One a"),
        (0, "text of a"),
        (1, "Two"),
        (0, "text of two"),
        (1, "Three"),
    ])
}

fn run(c: &mut AppController, command: C) {
    c.dispatch_widget_action(WidgetAction::Word(command), 0.0, 0.0);
}

fn outline(c: &mut AppController, command: O) {
    run(c, C::Outline(command));
    c.doc.check_invariants().unwrap();
}

fn id(c: &AppController, text: &str) -> NodeId {
    let mut all = c.doc.ordered_paragraph_ids().into_iter();
    all.find(|id| c.doc.paragraph(*id).unwrap().plain_text() == text)
        .unwrap()
}

fn caret(c: &mut AppController, text: &str) {
    c.doc.selection = Selection::caret(DocPos::body(id(c, text), 0));
}

/// The lines on the screen.
fn shown(c: &AppController) -> Vec<String> {
    let lines = c.layout.pages.iter().flat_map(|p| &p.lines);
    lines
        .map(|l| {
            let text = c.doc.paragraph(l.line.para_id).unwrap().plain_text();
            text[l.line.byte_start..l.line.byte_end].trim().to_string()
        })
        .collect()
}

fn texts(c: &AppController) -> Vec<String> {
    let ids = c.doc.ordered_paragraph_ids();
    ids.iter()
        .map(|id| c.doc.paragraph(*id).unwrap().plain_text())
        .collect()
}

fn undo(c: &mut AppController) {
    c.handle_event(UiEvent::RibbonAction(RibbonCommand::Undo));
}

#[test]
fn levels_fold_and_open() {
    let mut c = sample();
    assert_eq!(c.shown_tab(), RibbonTab::Outlining);
    assert_eq!(c.layout.pages.len(), 1);
    outline(&mut c, O::Show(1));
    assert_eq!(shown(&c), ["One", "Two", "Three"]);
    outline(&mut c, O::Show(2));
    assert_eq!(shown(&c), ["One", "One a", "Two", "Three"]);
    // Opening shows one level more, folding hides the deepest one.
    caret(&mut c, "One");
    outline(&mut c, O::Expand);
    assert_eq!(
        shown(&c),
        ["One", "text of one", "One a", "text of a", "Two", "Three"]
    );
    outline(&mut c, O::Collapse);
    outline(&mut c, O::Collapse);
    assert_eq!(shown(&c), ["One", "Two", "Three"]);
    outline(&mut c, O::Show(0));
    assert_eq!(shown(&c).len(), 7);
    // Folding from a line that goes away leaves the cursor at its heading.
    caret(&mut c, "text of two");
    outline(&mut c, O::Collapse);
    assert!(!shown(&c).contains(&"text of two".to_string()));
    assert_eq!(c.doc.selection.head.paragraph, id(&c, "Two"));

    // Nothing of this changes the document, and the pages come back.
    assert!(!c.dirty_since_save);
    run(&mut c, C::View(ViewMode::PrintLayout));
    assert_eq!(shown(&c).len(), 7);
    assert_ne!(c.shown_tab(), RibbonTab::Outlining);
}

#[test]
fn a_click_on_the_sign_selects_and_folds() {
    let mut c = sample();
    let click = |c: &mut AppController, text: &str| {
        let wanted = C::Outline(O::Pick(id(c, text)));
        let frame = build_word_ui_frame(c);
        let hit = frame
            .hits
            .iter()
            .find(|h| h.action == WidgetAction::Word(wanted));
        let r = hit.expect("a sign").rect;
        let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        c.handle_event(UiEvent::PointerDown {
            x,
            y,
            mods: Modifiers::default(),
            clicks: 1,
        });
        c.handle_event(UiEvent::PointerUp { x, y });
    };
    click(&mut c, "One");
    assert_eq!(c.doc.selection.anchor.paragraph, id(&c, "text of a"));
    click(&mut c, "One");
    assert_eq!(shown(&c), ["One", "Two", "text of two", "Three"]);
    click(&mut c, "One");
    assert_eq!(shown(&c).len(), 7);
}

#[test]
fn headings_move_with_their_text() {
    let mut c = sample();
    caret(&mut c, "Two");
    outline(&mut c, O::Show(1));
    outline(&mut c, O::Move { up: true });
    let moved = [
        "Two",
        "text of two",
        "One",
        "text of one",
        "One a",
        "text of a",
        "Three",
    ];
    assert_eq!(texts(&c), moved);
    outline(&mut c, O::Move { up: true });
    assert_eq!(texts(&c), moved, "it is the first one");
    outline(&mut c, O::Move { up: false });
    outline(&mut c, O::Move { up: false });
    assert_eq!(texts(&c)[4..], ["Three", "Two", "text of two"]);
    outline(&mut c, O::Move { up: false });
    assert_eq!(texts(&c)[4..], ["Three", "Two", "text of two"]);
    undo(&mut c);
    undo(&mut c);
    assert_eq!(texts(&c), moved);
    undo(&mut c);
    assert_eq!(texts(&c)[..2], ["One", "text of one"]);
}

#[test]
fn levels_change_with_what_is_folded() {
    let mut c = sample();
    let level =
        |c: &AppController, text: &str| c.doc.heading_level(c.doc.paragraph(id(c, text)).unwrap());
    outline(&mut c, O::Show(1));
    caret(&mut c, "One");
    let tab = |c: &mut AppController, shift| {
        let mods = Modifiers {
            shift,
            ..Modifiers::default()
        };
        c.handle_event(UiEvent::KeyDown {
            key: UiKey::Tab,
            mods,
            timestamp_ms: 0,
        });
    };
    tab(&mut c, false);
    assert_eq!((level(&c, "One"), level(&c, "One a")), (Some(2), Some(3)));
    assert_eq!(level(&c, "text of one"), None);
    tab(&mut c, true);
    assert_eq!((level(&c, "One"), level(&c, "One a")), (Some(1), Some(2)));
    undo(&mut c);
    undo(&mut c);
    outline(&mut c, O::Show(0));
    caret(&mut c, "text of two");
    outline(&mut c, O::Shift(1));
    assert_eq!(level(&c, "text of two"), Some(2));
    outline(&mut c, O::Level(0));
    assert_eq!(level(&c, "text of two"), None);
    outline(&mut c, O::Level(8));
    assert_eq!(level(&c, "text of two"), Some(8));
}

#[test]
fn typing_and_finding_work_in_the_outline() {
    let mut c = document(&[(1, "Top"), (0, &"many words ".repeat(60)), (0, "end")]);
    outline(&mut c, O::FirstLineOnly);
    assert_eq!(shown(&c).len(), 3);
    let whole = c.doc.ordered_paragraph_ids()[1];
    c.doc.selection = Selection::caret(DocPos::body(whole, 5));
    c.handle_event(UiEvent::TextInput {
        text: "new ".into(),
        timestamp_ms: 0,
    });
    assert!(
        c.doc
            .paragraph(whole)
            .unwrap()
            .plain_text()
            .starts_with("many new words")
    );
    assert!(c.layout.caret_rect(c.doc.selection.head).is_some());
    outline(&mut c, O::TextFormatting);
    outline(&mut c, O::Show(1));
    assert_eq!(shown(&c), ["Top"]);
    // The cursor in a folded place opens it.
    caret(&mut c, "end");
    c.ensure_caret_visible();
    assert!(shown(&c).contains(&"end".to_string()));
    // Printing and saving have the whole document on its pages.
    let pdf = std::env::temp_dir().join(format!("kata-outline-{}.pdf", std::process::id()));
    assert!(c.export_pdf_path(&pdf));
    let _ = std::fs::remove_file(&pdf);
    // A header has no place in the outline.
    run(&mut c, C::EditHeader);
    assert_eq!(c.view_mode, ViewMode::PrintLayout);
}
