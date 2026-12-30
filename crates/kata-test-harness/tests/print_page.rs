//! The Print page: which pages are printed and how, and what the preview shows.

use kata_io::{PrintPaper, Sides, export_pdf_bytes, import_pdf_bytes};
use kata_model::{DocPos, Document, Selection};
use kata_render::{CpuPageRenderer, UiDrawCmd};
use kata_ui::print_panel::parse_pages;
use kata_ui::widgets::{BackstageSection, build_word_ui_frame};
use kata_ui::{
    AppController, FieldId, FormAction, FormKind, InlineModalKind, ModalDialogKind, Modifiers,
    PrintAction, PrintList, PrintPages, PrintPanel, RibbonCommand, UiEvent, UiKey, WidgetAction,
    WordCommand,
};

fn act(ctrl: &mut AppController, action: WidgetAction) {
    ctrl.dispatch_widget_action(action, 0.0, 0.0);
}

fn set(ctrl: &mut AppController, action: PrintAction) {
    act(ctrl, WidgetAction::Print(action));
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

/// Pages that say `Page one`, `Page two` and so on.
fn document(pages: &[&str]) -> AppController {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.handle_event(UiEvent::Resize {
        width: 1280,
        height: 820,
    });
    for (n, page) in pages.iter().enumerate() {
        if n > 0 {
            ctrl.handle_event(UiEvent::RibbonAction(RibbonCommand::InsertPageBreak));
        }
        type_text(&mut ctrl, &format!("Page {page}"));
    }
    assert_eq!(ctrl.layout.pages.len(), pages.len());
    ctrl
}

fn open(ctrl: &mut AppController) {
    let mods = Modifiers {
        ctrl: true,
        ..Modifiers::default()
    };
    ctrl.handle_event(UiEvent::KeyDown {
        key: UiKey::Char('p'),
        mods,
        timestamp_ms: 0,
    });
    assert!(ctrl.backstage_open && ctrl.backstage_section == BackstageSection::Print);
}

fn panel(ctrl: &AppController) -> &PrintPanel {
    ctrl.print.as_ref().expect("the Print page is open")
}

fn text_of(doc: &Document) -> String {
    let ids = doc.all_editable_paragraph_ids();
    let paras = ids.iter().filter_map(|id| doc.paragraph(*id));
    let texts: Vec<_> = paras.map(kata_model::Paragraph::plain_text).collect();
    texts.join("\n").replace('\u{c}', "")
}

/// What would come out of the printer, one string for each page.
fn printed(ctrl: &AppController) -> Vec<String> {
    let panel = panel(ctrl);
    let (_, layout) = panel.job("Test".into()).unwrap();
    layout
        .pages
        .iter()
        .map(|page| {
            let mut one = layout.clone();
            one.pages = vec![page.clone()];
            let pdf = export_pdf_bytes(&panel.doc, &one, ctrl.fonts()).unwrap();
            text_of(&import_pdf_bytes(&pdf, None).unwrap().doc)
        })
        .collect()
}

fn shown(ctrl: &AppController) -> Vec<String> {
    let front = build_word_ui_frame(ctrl).front;
    let text = |c| match c {
        UiDrawCmd::Text { text, .. } => Some(text),
        _ => None,
    };
    front.into_iter().filter_map(text).collect()
}

const FIVE: [&str; 5] = ["one", "two", "three", "four", "five"];

#[test]
fn page_ranges_are_understood() {
    let pages = |text| parse_pages(text, 9);
    assert_eq!(pages("1-3, 5"), Ok(vec![0, 1, 2, 4]));
    assert_eq!(pages(" 8- ;2"), Ok(vec![7, 8, 1]));
    assert_eq!(pages("-2,"), Ok(vec![0, 1]));
    assert_eq!(pages("3\u{2013}1"), Ok(vec![2, 1, 0]));
    for wrong in ["", " , ", "0", "x", "2-x", "10", "5-12", "-", "1--3"] {
        assert!(pages(wrong).is_err(), "{wrong}");
    }
}

#[test]
fn the_chosen_pages_are_printed() {
    let mut ctrl = document(&FIVE);
    let start = ctrl.doc.first_paragraph_id();
    ctrl.doc.selection = Selection::caret(DocPos::body(start, 0));
    let before = ctrl.doc.clone();
    open(&mut ctrl);
    assert_eq!(printed(&ctrl).len(), 5);
    for (choice, wanted) in [
        (PrintPages::Current, vec!["Page one"]),
        (PrintPages::Odd, vec!["Page one", "Page three", "Page five"]),
        (PrintPages::Even, vec!["Page two", "Page four"]),
    ] {
        set(&mut ctrl, PrintAction::Pages(choice));
        assert_eq!(printed(&ctrl), wanted, "{choice:?}");
    }
    // Choosing own pages puts the cursor in the field for them.
    set(&mut ctrl, PrintAction::Pages(PrintPages::Custom));
    assert_eq!(panel(&ctrl).focus, Some(FieldId::PrintPages));
    assert!(panel(&ctrl).problem().is_some());
    type_text(&mut ctrl, "4, 1-2");
    assert_eq!(printed(&ctrl), ["Page four", "Page one", "Page two"]);
    assert!(shown(&ctrl).iter().any(|t| t == "1 of 3"));
    type_text(&mut ctrl, "0");
    let problem = "There are only 5 pages";
    assert!(shown(&ctrl).iter().any(|t| t == problem));
    press(&mut ctrl, UiKey::Escape);
    assert!(!ctrl.backstage_open && ctrl.print.is_none());
    assert!(ctrl.doc.sections == before.sections && ctrl.doc.paragraphs == before.paragraphs);
}

#[test]
fn only_the_selected_text_is_printed() {
    let mut ctrl = document(&FIVE);
    let ids = ctrl.doc.all_editable_paragraph_ids();
    let find = |ctrl: &AppController, word: &str| {
        let mut places = ids.iter().filter_map(|id| {
            let text = ctrl.doc.paragraph(*id)?.plain_text();
            Some(DocPos::body(*id, text.find(word)?))
        });
        places.next().unwrap()
    };
    open(&mut ctrl);
    assert!(!panel(&ctrl).has_selection());
    press(&mut ctrl, UiKey::Escape);
    // Selected backwards, from the middle of one page to the middle of another.
    ctrl.doc.selection = Selection {
        anchor: find(&ctrl, "four"),
        head: find(&ctrl, "two"),
    };
    open(&mut ctrl);
    set(&mut ctrl, PrintAction::Pages(PrintPages::Selection));
    assert_eq!(printed(&ctrl), ["two", "Page three", "Page"]);
    set(&mut ctrl, PrintAction::Pages(PrintPages::All));
    assert_eq!(printed(&ctrl).len(), 5);
}

#[test]
fn selected_rows_of_a_table_are_printed() {
    let mut ctrl = document(&["one"]);
    act(&mut ctrl, WidgetAction::InsertTable { rows: 3, cols: 2 });
    let table = ctrl.doc.tables.values().next().unwrap().clone();
    for (n, row) in table.rows.iter().enumerate() {
        for cell in &row.cells {
            let kata_model::Block::Paragraph(id) = cell.blocks[0] else {
                panic!()
            };
            ctrl.doc.selection = Selection::caret(DocPos::body(id, 0));
            type_text(&mut ctrl, &format!("row{n}"));
        }
    }
    let cell = |row: usize, cell: usize| match table.rows[row].cells[cell].blocks[0] {
        kata_model::Block::Paragraph(id) => id,
        kata_model::Block::Table(_) => panic!(),
    };
    ctrl.doc.selection = Selection {
        anchor: DocPos::body(cell(1, 0), 0),
        head: DocPos::body(cell(2, 1), 4),
    };
    open(&mut ctrl);
    set(&mut ctrl, PrintAction::Pages(PrintPages::Selection));
    let text = printed(&ctrl).join("\n");
    assert!(text.contains("row1") && text.contains("row2"), "{text}");
    assert!(!text.contains("row0") && !text.contains("Page"), "{text}");
}

#[test]
fn all_settings_are_passed_on() {
    let mut ctrl = document(&FIVE);
    open(&mut ctrl);
    let (options, _) = panel(&ctrl).job("Letter".into()).unwrap();
    assert_eq!((options.copies, options.sides), (1, Sides::One));
    assert_eq!(options.paper, PrintPaper::Printer);
    for action in [
        PrintAction::Copies(1),
        PrintAction::Copies(1),
        PrintAction::Collate(false),
        PrintAction::Sides(Sides::LongEdge),
        PrintAction::Color(false),
        PrintAction::PerSheet(2),
        PrintAction::DocumentPaper(true),
    ] {
        set(&mut ctrl, action);
    }
    let (options, _) = panel(&ctrl).job("Letter".into()).unwrap();
    assert_eq!(options.copies, 3);
    assert!(!options.collate && !options.color);
    assert_eq!(options.sides, Sides::LongEdge);
    assert_eq!(options.pages_per_sheet, 2);
    let letter = PrintPaper::Document {
        width: 612,
        height: 792,
    };
    assert_eq!(options.paper, letter);
    assert_eq!(panel(&ctrl).sheet_count(), 3);

    // Copies can be typed; nonsense is not printed.
    press(&mut ctrl, UiKey::Tab);
    type_text(&mut ctrl, "12");
    assert_eq!(panel(&ctrl).copy_count(), Some(12));
    for wrong in ["0", "x", "1000", "-1"] {
        press(&mut ctrl, UiKey::Tab);
        press(&mut ctrl, UiKey::Tab);
        type_text(&mut ctrl, wrong);
        assert!(panel(&ctrl).problem().is_some(), "{wrong}");
    }
}

#[test]
fn markup_is_printed_only_if_wanted() {
    let mut ctrl = document(&["one"]);
    open(&mut ctrl);
    assert!(!panel(&ctrl).has_markup() && !panel(&ctrl).markup);
    press(&mut ctrl, UiKey::Escape);

    let para = ctrl.doc.first_paragraph_id();
    ctrl.doc.selection = Selection {
        anchor: DocPos::body(para, 0),
        head: DocPos::body(para, 4),
    };
    act(
        &mut ctrl,
        WidgetAction::OpenInlineModal(InlineModalKind::NewComment),
    );
    type_text(&mut ctrl, "Is this right?");
    act(&mut ctrl, WidgetAction::SubmitInlineModal);
    ctrl.handle_event(UiEvent::RibbonAction(RibbonCommand::ToggleTrackChanges));
    ctrl.doc.selection = Selection {
        anchor: DocPos::body(para, 0),
        head: DocPos::body(para, 5),
    };
    press(&mut ctrl, UiKey::Delete);
    let before = ctrl.doc.clone();

    open(&mut ctrl);
    let pages = printed(&ctrl);
    assert_eq!(pages.len(), 2, "comments are listed on a page of their own");
    assert!(pages[0].contains("Page one"), "the deleted text shows");
    assert!(pages[1].contains("Comments") && pages[1].contains("Is this right?"));
    set(&mut ctrl, PrintAction::Markup(false));
    assert_eq!(printed(&ctrl), ["one"]);
    assert!(ctrl.doc.paragraphs == before.paragraphs && ctrl.doc.comments == before.comments);
    assert_eq!(ctrl.doc.markup_mode, before.markup_mode);
}

#[test]
fn merged_letters_can_be_printed() {
    let mut ctrl = document(&["one"]);
    act(
        &mut ctrl,
        WidgetAction::Word(WordCommand::Form(FormKind::FinishMerge { print: true })),
    );
    assert_eq!(ctrl.modal_dialog, Some(ModalDialogKind::Problem));
    act(&mut ctrl, WidgetAction::CloseModalDialog);
    act(&mut ctrl, WidgetAction::MailInsertField("Name".into()));
    ctrl.mail.list = kata_io::parse_csv_list("Name\nAda\nGrace");
    let before = ctrl.doc.clone();
    act(
        &mut ctrl,
        WidgetAction::Word(WordCommand::Form(FormKind::FinishMerge { print: true })),
    );
    act(&mut ctrl, WidgetAction::Form(Box::new(FormAction::Ok)));
    let pages = printed(&ctrl);
    assert_eq!(pages.len(), 2);
    assert!(
        pages[0].contains("Ada") && pages[1].contains("Grace"),
        "{pages:?}"
    );
    press(&mut ctrl, UiKey::Escape);
    assert_eq!(ctrl.doc.paragraphs, before.paragraphs);
}

#[test]
fn the_preview_shows_the_page() {
    let mut ctrl = document(&FIVE);
    open(&mut ctrl);
    let mut renderer = CpuPageRenderer::new();
    // Text in the four quarters of the area on the right, where the sheet is.
    let mut ink = |ctrl: &AppController| {
        let image = ctrl.render_frame_rgba(&mut renderer);
        let width = image.width as usize;
        let mut quarters = [0; 4];
        for (n, pixel) in image.pixels.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (n % width, n / width);
            if x > 560 && (30..740).contains(&y) && pixel[..3].iter().all(|c| *c < 190) {
                quarters[usize::from(x > 890) + 2 * usize::from(y > 390)] += 1;
            }
        }
        quarters
    };
    let one = ink(&ctrl);
    assert!(one[0] > 20 && one[1..] == [0; 3], "one page: {one:?}");
    set(&mut ctrl, PrintAction::PerSheet(4));
    let four = ink(&ctrl);
    assert!(
        four.iter().all(|n| *n > 5),
        "four pages on a sheet: {four:?}"
    );

    // Every list opens and every entry can be clicked, in a small window as well.
    for (width, height) in [(1280, 820), (900, 560), (320, 240)] {
        ctrl.handle_event(UiEvent::Resize { width, height });
        for list in [
            PrintList::Pages,
            PrintList::Sides,
            PrintList::Collate,
            PrintList::Color,
            PrintList::PerSheet,
            PrintList::Paper,
        ] {
            set(&mut ctrl, PrintAction::ToggleList(list));
            let hits = build_word_ui_frame(&ctrl).hits;
            let last = hits.last().unwrap().rect;
            assert!(
                width < 600 || last.y + last.h <= height as f32 + 1.0,
                "{list:?}"
            );
            set(&mut ctrl, PrintAction::ToggleList(list));
            assert_eq!(panel(&ctrl).open_list, None);
        }
    }
}
