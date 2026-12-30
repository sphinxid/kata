//! Enter, Backspace and Delete make and join paragraphs in every part of a document.
use kata_model::{Block, DocPos, Document, Holder, Selection};
use kata_ui::widgets::WidgetAction;
use kata_ui::{AppController, Modifiers, RibbonCommand, UiEvent, UiKey};

const NONE: Modifiers = Modifiers {
    ctrl: false,
    shift: false,
    alt: false,
    meta: false,
};

fn press(ctrl: &mut AppController, key: UiKey, mods: Modifiers) {
    ctrl.handle_event(UiEvent::KeyDown {
        key,
        mods,
        timestamp_ms: 1,
    });
}

fn type_text(ctrl: &mut AppController, text: &str) {
    ctrl.handle_event(UiEvent::TextInput {
        text: text.into(),
        timestamp_ms: 1,
    });
}

fn texts(doc: &Document, holder: Holder) -> Vec<String> {
    let blocks = doc.blocks_of(holder).iter();
    let ids = blocks.filter_map(|b| match b {
        Block::Paragraph(id) => Some(*id),
        Block::Table(_) => None,
    });
    ids.map(|id| doc.paragraph(id).unwrap().plain_text())
        .collect()
}

/// The cursor is in an empty paragraph of `holder` when this begins.
fn check(ctrl: &mut AppController, what: &str) {
    let here = ctrl.doc.selection.head.paragraph;
    let holder = ctrl.doc.holder_of(Block::Paragraph(here)).expect(what).0;
    let body = texts(&ctrl.doc, Holder::Section(0)).len();
    type_text(ctrl, "onetwo");
    let mid = DocPos::body(ctrl.doc.selection.head.paragraph, 3);
    ctrl.doc.selection = Selection::caret(mid);
    press(ctrl, UiKey::Enter, NONE);
    assert_eq!(texts(&ctrl.doc, holder), ["one", "two"], "{what}: Enter");
    ctrl.doc.assert_invariants();
    let back = kata_ooxml::write_docx_bytes(&ctrl.doc).unwrap();
    let back = kata_ooxml::read_docx_bytes(&back).unwrap();
    back.assert_invariants();
    let kept = back
        .paragraphs
        .values()
        .filter(|p| ["one", "two"].contains(&p.plain_text().as_str()));
    assert_eq!(kept.count(), 2, "{what}: saved");

    press(ctrl, UiKey::Backspace, NONE);
    assert_eq!(texts(&ctrl.doc, holder), ["onetwo"], "{what}: Backspace");
    press(ctrl, UiKey::Char('z'), Modifiers { ctrl: true, ..NONE });
    assert_eq!(texts(&ctrl.doc, holder), ["one", "two"], "{what}: Undo");
    let first = ctrl
        .doc
        .story_paragraph_ids(ctrl.doc.selection.head.paragraph);
    let first = first
        .into_iter()
        .find(|p| ctrl.doc.paragraph(*p).unwrap().plain_text() == "one");
    ctrl.doc.selection = Selection::caret(DocPos::body(first.unwrap(), 3));
    press(ctrl, UiKey::Delete, NONE);
    assert_eq!(texts(&ctrl.doc, holder), ["onetwo"], "{what}: Delete");
    assert_eq!(
        texts(&ctrl.doc, Holder::Section(0)).len(),
        body,
        "{what}: the page stays"
    );
    // At the start there is nothing to join with.
    let start = DocPos::body(ctrl.doc.selection.head.paragraph, 0);
    ctrl.doc.selection = Selection::caret(start);
    press(ctrl, UiKey::Backspace, NONE);
    assert_eq!(
        texts(&ctrl.doc, holder),
        ["onetwo"],
        "{what}: Backspace at the start"
    );
    ctrl.doc.assert_invariants();
}

#[test]
fn in_table_cells() {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.dispatch_widget_action(
        WidgetAction::Ribbon(RibbonCommand::InsertTable { rows: 2, cols: 2 }),
        0.0,
        0.0,
    );
    let table = ctrl.doc.tables.values().next().unwrap();
    let Block::Paragraph(cell) = table.rows[0].cells[1].blocks[0] else {
        panic!("a paragraph");
    };
    ctrl.doc.selection = Selection::caret(DocPos::body(cell, 0));
    check(&mut ctrl, "cell");
}

#[test]
fn in_headers() {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.run_word_command(kata_ui::commands::WordCommand::EditHeader);
    press(
        &mut ctrl,
        UiKey::Char('a'),
        Modifiers { ctrl: true, ..NONE },
    );
    press(&mut ctrl, UiKey::Delete, NONE);
    check(&mut ctrl, "header");
}

#[test]
fn in_notes() {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.dispatch_widget_action(WidgetAction::InsertFootnote, 0.0, 0.0);
    let note = ctrl.doc.footnotes.values().next().unwrap();
    let Block::Paragraph(para) = note.blocks[0] else {
        panic!("a paragraph");
    };
    let end = ctrl.doc.paragraph(para).unwrap().logical_len();
    ctrl.doc.selection = Selection {
        anchor: DocPos::body(para, 0),
        head: DocPos::body(para, end),
    };
    press(&mut ctrl, UiKey::Delete, NONE);
    check(&mut ctrl, "footnote");
}

#[test]
fn in_text_boxes() {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.dispatch_widget_action(WidgetAction::InsertTextBox, 0.0, 0.0);
    check(&mut ctrl, "text box");
}
