//! Equations: typing them where they are, the cursor in their parts, galleries, conversions, and
//! that all of it is still there after saving.

use kata_layout::LayoutEngine;
use kata_model::{
    Document, FracKind, InlineKind, LinearFormat, MathAlign, MathChange, MathExpr, MathNode,
    Paragraph, ParagraphProps, Run, RunProps,
};
use kata_ooxml::{read_docx_bytes, write_docx_bytes};
use kata_render::UiDrawCmd;
use kata_ui::commands::COMMANDS;
use kata_ui::equation::Structures;
use kata_ui::gallery::Gallery;
use kata_ui::widgets::{WidgetAction, build_word_ui_frame};
use kata_ui::{
    AppController, Modifiers, RibbonCommand, RibbonTab, UiEvent, UiKey, WordCommand as C,
};

fn window(text: &str) -> AppController {
    let mut doc = Document::new_empty();
    let first = doc.first_paragraph_id();
    let p = Paragraph::with_text(first, text, ParagraphProps::default());
    doc.paragraphs.insert(first, p);
    let mut ctrl = AppController::new(doc, LayoutEngine::deterministic());
    ctrl.use_system_clipboard = false;
    ctrl.viewport_width = 1280;
    ctrl.viewport_height = 900;
    ctrl.relayout();
    ctrl
}

fn write(ctrl: &mut AppController, text: &str) {
    for c in text.chars() {
        ctrl.handle_event(UiEvent::TextInput {
            text: c.to_string(),
            timestamp_ms: 0,
        });
    }
    ctrl.doc.assert_invariants();
}

fn press(ctrl: &mut AppController, key: UiKey, mods: Modifiers) {
    ctrl.handle_event(UiEvent::KeyDown {
        key,
        mods,
        timestamp_ms: 0,
    });
    ctrl.doc.assert_invariants();
}

fn key(ctrl: &mut AppController, key: UiKey) {
    press(ctrl, key, Modifiers::default());
}

fn alt() -> Modifiers {
    Modifiers {
        alt: true,
        ..Modifiers::default()
    }
}

fn shift() -> Modifiers {
    Modifiers {
        shift: true,
        ..Modifiers::default()
    }
}

fn ctrl_key() -> Modifiers {
    Modifiers {
        ctrl: true,
        ..Modifiers::default()
    }
}

fn run(ctrl: &mut AppController, command: C) {
    ctrl.dispatch_widget_action(WidgetAction::Word(command), 0.0, 0.0);
    ctrl.doc.assert_invariants();
}

/// All equations of the document: as LaTeX, whether they have a line of their own, and where.
fn equations(doc: &Document) -> Vec<(String, bool, MathAlign)> {
    let runs = doc.paragraphs.values().flat_map(|p| &p.runs);
    let found = runs.filter_map(|r| match &r.content {
        InlineKind::Math {
            expr,
            display,
            align,
        } => Some((expr.to_linear(), *display, *align)),
        _ => None,
    });
    found.collect()
}

fn latex(ctrl: &AppController) -> String {
    let all = equations(&ctrl.doc);
    assert_eq!(all.len(), 1, "{all:?}");
    all[0].0.clone()
}

/// Starts an equation in an empty document.
fn started() -> AppController {
    let mut ctrl = window("");
    press(&mut ctrl, UiKey::Char('='), alt());
    assert!(ctrl.equation().is_some());
    ctrl
}

fn saved(doc: &Document) -> Document {
    read_docx_bytes(&write_docx_bytes(doc).unwrap()).unwrap()
}

#[test]
fn an_equation_is_typed_where_it_is() {
    let mut ctrl = started();
    assert_eq!(ctrl.shown_tab(), RibbonTab::Equation);
    write(&mut ctrl, "x=(a+b)/c ");
    assert_eq!(latex(&ctrl), r"x=\frac{a+b}{c}");
    assert!(equations(&ctrl.doc)[0].1, "alone in the paragraph");
    write(&mut ctrl, "+y^2 ");
    assert_eq!(latex(&ctrl), r"x=\frac{a+b}{c}+y^{2}");

    // Out of it at the end, and on with the text
    key(&mut ctrl, UiKey::Right);
    assert!(ctrl.equation().is_none());
    assert_eq!(ctrl.shown_tab(), RibbonTab::Home);
    write(&mut ctrl, "done");
    let text = ctrl.doc.paragraph(ctrl.doc.first_paragraph_id()).unwrap();
    assert!(text.plain_text().ends_with("done"));
    assert_eq!(latex(&ctrl), r"x=\frac{a+b}{c}+y^{2}");
}

#[test]
fn an_equation_in_text_stays_in_its_line() {
    let mut ctrl = window("Because of ");
    press(&mut ctrl, UiKey::End, ctrl_key());
    press(&mut ctrl, UiKey::Char('='), alt());
    write(&mut ctrl, "E=mc^2 ");
    assert_eq!(
        equations(&ctrl.doc),
        [("E=mc^{2}".to_string(), false, MathAlign::default())]
    );
    run(&mut ctrl, C::MathDisplay(true));
    assert!(equations(&ctrl.doc)[0].1);
    let p = ctrl.doc.paragraph(ctrl.doc.first_paragraph_id()).unwrap();
    assert!(p.runs.iter().any(|r| r.content == InlineKind::SoftBreak));
    // The cursor is still in it.
    write(&mut ctrl, "+1");
    assert_eq!(latex(&ctrl), "E=mc^{2}+1");
    run(&mut ctrl, C::MathDisplay(false));
    assert!(!equations(&ctrl.doc)[0].1);
}

#[test]
fn arrow_keys_go_through_the_parts() {
    let mut ctrl = started();
    run(&mut ctrl, C::Structure(Structures::Fractions, 0));
    assert_eq!(latex(&ctrl), r"\frac{}{}");
    write(&mut ctrl, "a");
    key(&mut ctrl, UiKey::Down);
    write(&mut ctrl, "b");
    assert_eq!(latex(&ctrl), r"\frac{a}{b}");
    key(&mut ctrl, UiKey::Up);
    write(&mut ctrl, "2");
    assert_eq!(latex(&ctrl), r"\frac{a2}{b}");
    // From the end of the numerator to the denominator, and out
    key(&mut ctrl, UiKey::Tab);
    write(&mut ctrl, "3");
    assert_eq!(latex(&ctrl), r"\frac{a2}{3b}");
    key(&mut ctrl, UiKey::Right);
    key(&mut ctrl, UiKey::Right);
    write(&mut ctrl, "z");
    assert_eq!(latex(&ctrl), r"\frac{a2}{3b}z");
    // Out in front of it, and back in with the arrow
    while ctrl.equation().is_some() {
        key(&mut ctrl, UiKey::Left);
    }
    assert_eq!(ctrl.doc.selection.head.byte_offset, 0);
    key(&mut ctrl, UiKey::Right);
    write(&mut ctrl, "y");
    assert_eq!(latex(&ctrl), r"y\frac{a2}{3b}z");
}

#[test]
fn deleting_undoing_and_an_empty_equation() {
    let mut ctrl = started();
    write(&mut ctrl, "ab");
    key(&mut ctrl, UiKey::Backspace);
    assert_eq!(latex(&ctrl), "a");
    run(&mut ctrl, C::Undo(1));
    assert_eq!(latex(&ctrl), "ab");
    key(&mut ctrl, UiKey::Backspace);
    key(&mut ctrl, UiKey::Backspace);
    assert_eq!(latex(&ctrl), "");
    assert!(ctrl.equation().is_some());
    // Once more takes away the equation itself.
    key(&mut ctrl, UiKey::Backspace);
    assert_eq!(equations(&ctrl.doc), []);
    assert!(ctrl.equation().is_none());
    write(&mut ctrl, "text");
    let p = ctrl.doc.paragraph(ctrl.doc.first_paragraph_id()).unwrap();
    assert_eq!(p.plain_text(), "text");
    while ctrl.doc.undo_stack.can_undo() {
        run(&mut ctrl, C::Undo(1));
        build_word_ui_frame(&ctrl);
    }
}

#[test]
fn a_click_goes_into_the_part_under_the_pointer() {
    let mut ctrl = started();
    write(&mut ctrl, "a/b ");
    key(&mut ctrl, UiKey::Escape);
    assert!(ctrl.equation().is_none());
    let (page, para, origin, places) = {
        let page = &ctrl.layout.pages[0];
        let (para, _, origin, math) = page.equations().next().unwrap();
        let inside = math.rows.iter().filter(|r| !r.path.is_empty());
        let places: Vec<_> = inside
            .map(|r| (*r.places.last().unwrap(), r.baseline))
            .collect();
        (0, para, origin, places)
    };
    assert_eq!(places.len(), 2);
    assert_eq!(para, ctrl.doc.first_paragraph_id());
    let rect = ctrl.page_rects()[page].1;
    let dpi = ctrl.effective_dpi();
    for ((x, y), letter) in places.into_iter().zip(["1", "2"]) {
        let (x, y) = (origin.x + x, origin.y + y);
        let (x, y) = (
            rect[0] + x.to_px_f32(dpi) + 0.5,
            rect[1] + y.to_px_f32(dpi) - 3.0,
        );
        ctrl.handle_event(UiEvent::PointerDown {
            x,
            y,
            clicks: 1,
            mods: Modifiers::default(),
        });
        ctrl.handle_event(UiEvent::PointerUp { x, y });
        assert!(ctrl.equation().is_some());
        write(&mut ctrl, letter);
        key(&mut ctrl, UiKey::Escape);
    }
    assert_eq!(latex(&ctrl), r"\frac{a1}{b2}");
}

#[test]
fn selecting_copying_and_formatting_in_an_equation() {
    let mut ctrl = started();
    write(&mut ctrl, "x^2 ");
    press(&mut ctrl, UiKey::Char('a'), ctrl_key());
    ctrl.handle_event(UiEvent::KeyDown {
        key: UiKey::Char('c'),
        mods: ctrl_key(),
        timestamp_ms: 0,
    });
    key(&mut ctrl, UiKey::End);
    write(&mut ctrl, "+");
    press(&mut ctrl, UiKey::Char('v'), ctrl_key());
    assert_eq!(latex(&ctrl), "x^{2}+x^{2}");
    // Bold for what is selected only
    press(&mut ctrl, UiKey::Left, shift());
    ctrl.handle_event(UiEvent::KeyDown {
        key: UiKey::Char('b'),
        mods: ctrl_key(),
        timestamp_ms: 0,
    });
    assert!(latex(&ctrl).contains(r"\boldsymbol") || latex(&ctrl).contains(r"\mathbf"));
    let again = saved(&ctrl.doc);
    assert_eq!(equations(&again), equations(&ctrl.doc));
    press(&mut ctrl, UiKey::Char('a'), ctrl_key());
    press(&mut ctrl, UiKey::Char('x'), ctrl_key());
    assert_eq!(latex(&ctrl), "");
    // LaTeX from elsewhere is understood.
    ctrl.clipboard = Some(kata_io::ClipboardBundle::from_plain_text(r"\frac{1}{2}"));
    press(&mut ctrl, UiKey::Char('v'), ctrl_key());
    assert_eq!(latex(&ctrl), r"\frac{1}{2}");
}

#[test]
fn every_structure_of_the_galleries_goes_in_and_is_saved() {
    for kind in Structures::ALL {
        let mut n = 0_u8;
        loop {
            let mut ctrl = started();
            write(&mut ctrl, "k");
            run(&mut ctrl, C::Structure(kind, n));
            if latex(&ctrl) == "k" {
                assert!(n > 5, "{kind:?} has only {n}");
                break;
            }
            let again = saved(&ctrl.doc);
            assert_eq!(equations(&again), equations(&ctrl.doc), "{kind:?} {n}");
            n += 1;
        }
    }
    for n in 0..9 {
        let mut ctrl = window("");
        run(&mut ctrl, C::ReadyEquation(n));
        assert!(latex(&ctrl).len() > 5);
        let again = saved(&ctrl.doc);
        assert_eq!(equations(&again), equations(&ctrl.doc), "equation {n}");
    }
}

#[test]
fn galleries_open_and_their_entries_work() {
    let galleries = COMMANDS.iter().filter_map(|c| match c.command {
        C::Gallery(g @ (Gallery::Equations | Gallery::MathSymbols | Gallery::Structure(_))) => {
            Some(g)
        }
        _ => None,
    });
    let galleries: Vec<_> = galleries.collect();
    assert_eq!(galleries.len(), 13);
    for gallery in galleries {
        let mut ctrl = started();
        run(&mut ctrl, C::Gallery(gallery));
        let frame = build_word_ui_frame(&ctrl);
        let mut entries = frame.hits.iter().filter(|h| {
            matches!(
                h.action,
                WidgetAction::Word(C::Structure(..) | C::MathSymbol(_) | C::ReadyEquation(_))
            )
        });
        let entry = entries.next().unwrap_or_else(|| panic!("{gallery:?}"));
        let (x, y) = (
            entry.rect.x + entry.rect.w / 2.0,
            entry.rect.y + entry.rect.h / 2.0,
        );
        ctrl.handle_event(UiEvent::PointerDown {
            x,
            y,
            clicks: 1,
            mods: Modifiers::default(),
        });
        ctrl.handle_event(UiEvent::PointerUp { x, y });
        assert!(ctrl.active_popover.is_none());
        assert_ne!(latex(&ctrl), "", "{gallery:?}");
        assert!(ctrl.equation().is_some());
    }
}

#[test]
fn conversions_keep_the_equation() {
    let mut ctrl = started();
    write(&mut ctrl, "a/b +\\sqrt(x) ");
    let before = latex(&ctrl);
    assert_eq!(before, r"\frac{a}{b}+\sqrt{x}");
    for format in [LinearFormat::Unicode, LinearFormat::Latex] {
        run(&mut ctrl, C::MathFormat(format));
        for all in [false, true] {
            run(&mut ctrl, C::MathConvert { linear: true, all });
            let InlineKind::Math { expr, .. } = &ctrl
                .doc
                .paragraph(ctrl.doc.first_paragraph_id())
                .unwrap()
                .runs[0]
                .content
            else {
                panic!()
            };
            assert!(expr.is_linear(), "{expr:?}");
            run(&mut ctrl, C::MathConvert { linear: false, all });
            assert_eq!(latex(&ctrl), before);
        }
    }
    // LaTeX as it is typed
    let mut ctrl = started();
    run(&mut ctrl, C::MathFormat(LinearFormat::Latex));
    write(&mut ctrl, r"\frac{1}{x} ");
    assert_eq!(latex(&ctrl), r"\frac{1}{x}");
}

#[test]
fn structures_are_changed_from_the_menu() {
    let mut ctrl = started();
    write(&mut ctrl, "a/b ");
    key(&mut ctrl, UiKey::Left);
    // Into the denominator
    run(
        &mut ctrl,
        C::MathStructure(MathChange::Fraction(FracKind::Linear)),
    );
    let p = ctrl.doc.paragraph(ctrl.doc.first_paragraph_id()).unwrap();
    let InlineKind::Math { expr, .. } = &p.runs[0].content else {
        panic!()
    };
    assert!(matches!(
        expr.nodes[0],
        MathNode::Frac {
            kind: FracKind::Linear,
            ..
        }
    ));
    let mut ctrl = started();
    run(&mut ctrl, C::Structure(Structures::Matrices, 4));
    run(
        &mut ctrl,
        C::MathStructure(MathChange::InsertRow { after: true }),
    );
    run(
        &mut ctrl,
        C::MathStructure(MathChange::InsertColumn { after: true }),
    );
    let text = latex(&ctrl);
    assert_eq!(text.matches(r"\\").count(), 2, "{text}");
    assert_eq!(text.matches('&').count(), 6, "{text}");
}

#[test]
fn numbers_and_places_are_saved() {
    let mut ctrl = started();
    write(&mut ctrl, "a+b=c#(7)");
    key(&mut ctrl, UiKey::Enter);
    let first = latex(&ctrl);
    let page = &ctrl.layout.pages[0];
    let (_, _, origin, math) = page.equations().next().unwrap();
    let edge = page.body_rect.x + page.body_rect.width;
    assert!((origin.x + math.width - edge).0.abs() < 40, "{first}");
    // The next one gets the next number.
    key(&mut ctrl, UiKey::Escape);
    key(&mut ctrl, UiKey::Enter);
    press(&mut ctrl, UiKey::Char('='), alt());
    write(&mut ctrl, "d");
    run(&mut ctrl, C::MathNumber);
    let all = equations(&ctrl.doc);
    assert_eq!(all.len(), 2);
    assert!(all.iter().any(|(text, ..)| text.contains('8')), "{all:?}");
    assert_eq!(equations(&saved(&ctrl.doc)), all);

    for align in [
        MathAlign::Left,
        MathAlign::Right,
        MathAlign::Center,
        MathAlign::CenterGroup,
    ] {
        let mut ctrl = started();
        write(&mut ctrl, "x=1");
        run(&mut ctrl, C::MathAlign(align));
        let again = saved(&ctrl.doc);
        assert_eq!(equations(&again)[0].2, align);
        let page = &ctrl.layout.pages[0];
        let (_, _, origin, math) = page.equations().next().unwrap();
        let body = page.body_rect;
        let (left, right) = (
            origin.x - body.x,
            body.x + body.width - origin.x - math.width,
        );
        match align {
            MathAlign::Left => assert!(left.0 < 20),
            MathAlign::Right => assert!(right.0 < 20),
            _ => assert!((left.0 - right.0).abs() < 40),
        }
    }
}

#[test]
fn words_symbols_and_latex() {
    let mut ctrl = started();
    run(&mut ctrl, C::MathWords);
    write(&mut ctrl, "if");
    run(&mut ctrl, C::MathWords);
    write(&mut ctrl, "x");
    assert_eq!(latex(&ctrl), r"\text{if}x");
    ctrl.dispatch_widget_action(WidgetAction::InsertSymbol("\u{221e}".into()), 0.0, 0.0);
    assert!(latex(&ctrl).contains(r"\infty"));
    assert!(ctrl.equation().is_some());

    // The line of LaTeX changes this equation and makes no second one.
    let kind = kata_ui::widgets::InlineModalKind::Equation;
    ctrl.dispatch_widget_action(WidgetAction::OpenInlineModal(kind), 0.0, 0.0);
    assert!(ctrl.inline_modal_text.contains(r"\infty"));
    ctrl.inline_modal_text = r"\sqrt{2}".into();
    ctrl.dispatch_widget_action(WidgetAction::SubmitInlineModal, 0.0, 0.0);
    assert_eq!(latex(&ctrl), r"\sqrt{2}");
}

#[test]
fn selected_text_becomes_an_equation() {
    let mut ctrl = window("a/b");
    ctrl.dispatch_widget_action(WidgetAction::Ribbon(RibbonCommand::SelectAll), 0.0, 0.0);
    run(&mut ctrl, C::NewEquation);
    assert_eq!(latex(&ctrl), r"\frac{a}{b}");
}

#[test]
fn empty_parts_are_shown_but_not_printed() {
    let ctrl = started();
    let words = |ctrl: &AppController| {
        let frame = build_word_ui_frame(ctrl);
        frame
            .page_overlays
            .iter()
            .any(|c| matches!(c, UiDrawCmd::Text { text, .. } if text == "Type equation here."))
    };
    assert!(words(&ctrl));
    let page = &ctrl.layout.pages[0].display_list;
    assert!(
        !page
            .commands
            .iter()
            .any(|c| matches!(c, kata_layout::DrawCommand::DrawGlyphRun { .. }))
    );
}

#[test]
fn an_equation_in_a_document_with_tracked_changes_is_saved() {
    let mut ctrl = window("Text ");
    ctrl.dispatch_widget_action(
        WidgetAction::Ribbon(RibbonCommand::ToggleTrackChanges),
        0.0,
        0.0,
    );
    press(&mut ctrl, UiKey::End, ctrl_key());
    press(&mut ctrl, UiKey::Char('='), alt());
    write(&mut ctrl, "a/b ");
    let again = saved(&ctrl.doc);
    assert_eq!(equations(&again), equations(&ctrl.doc));
    let is_new = |doc: &Document| {
        let mut runs = doc.paragraphs.values().flat_map(|p| &p.runs);
        runs.any(|r| matches!(r.content, InlineKind::Math { .. }) && r.revision.is_some())
    };
    assert!(is_new(&ctrl.doc));
    assert!(is_new(&again));
}

#[test]
fn many_random_keys_never_break_an_equation() {
    let keys = [
        UiKey::Left,
        UiKey::Right,
        UiKey::Up,
        UiKey::Down,
        UiKey::Home,
        UiKey::End,
        UiKey::Tab,
        UiKey::Backspace,
        UiKey::Delete,
        UiKey::Enter,
        UiKey::Escape,
    ];
    let letters = "ab12/^_()[]{}|+-= \\&#@\u{221a}\u{2211}";
    let letters: Vec<char> = letters.chars().collect();
    let mut seed = 7_u32;
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as usize % n
    };
    for _ in 0..12 {
        let mut ctrl = started();
        for _ in 0..70 {
            match next(10) {
                0..=5 => write(&mut ctrl, &letters[next(letters.len())].to_string()),
                6 => {
                    let kind = Structures::ALL[next(11)];
                    run(&mut ctrl, C::Structure(kind, next(9) as u8));
                }
                7 => run(&mut ctrl, C::Undo(1)),
                _ => {
                    let mods = if next(4) == 0 {
                        shift()
                    } else {
                        Modifiers::default()
                    };
                    press(&mut ctrl, keys[next(keys.len())], mods);
                }
            }
        }
        build_word_ui_frame(&ctrl);
        saved(&ctrl.doc);
    }
}

#[test]
fn a_run_made_by_hand_can_be_edited_too() {
    let mut ctrl = window("");
    let para = ctrl.doc.first_paragraph_id();
    let runs = vec![Run::math(
        MathExpr::parse_linear(r"\sqrt{x}"),
        true,
        RunProps::default(),
    )];
    ctrl.doc.paragraphs.get_mut(&para).unwrap().runs = runs;
    ctrl.relayout();
    key(&mut ctrl, UiKey::Right);
    key(&mut ctrl, UiKey::Right);
    write(&mut ctrl, "2");
    assert_eq!(latex(&ctrl), r"\sqrt{2x}");
}
