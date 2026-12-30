//! Choosing colours: the menus, the "Colors" dialog, text background and what is saved.

use kata_model::style::ColorValue;
use kata_model::{DocPos, Document, InlineKind, Selection};
use kata_ooxml::{read_docx_bytes, write_docx_bytes};
use kata_primitives::{Color, Twip};
use kata_ui::colors::{ColorFor, Hsl};
use kata_ui::commands::WordCommand;
use kata_ui::controller::{AppController, UiEvent};
use kata_ui::form::FormAction;
use kata_ui::forms::{FormKind, Target};
use kata_ui::gallery::Gallery;
use kata_ui::object_change::Change;
use kata_ui::widgets::{ActivePopover, HitTarget, WidgetAction, build_word_ui_frame};

const ORANGE: Color = Color::rgb(0xF2, 0x7D, 0x0C);

fn blank(text: &str) -> AppController {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.use_system_clipboard = false;
    ctrl.handle_event(UiEvent::Resize {
        width: 1400,
        height: 1000,
    });
    ctrl.handle_event(UiEvent::TextInput {
        text: text.to_string(),
        timestamp_ms: 0,
    });
    ctrl
}

fn select(ctrl: &mut AppController, from: usize, to: usize) {
    let at = |byte_offset| DocPos {
        byte_offset,
        ..ctrl.doc.selection.head
    };
    let (anchor, head) = (at(from), at(to));
    ctrl.doc.selection = Selection { anchor, head };
}

fn act(ctrl: &mut AppController, action: WidgetAction) {
    ctrl.dispatch_widget_action(action, 300.0, 80.0);
}

fn form(ctrl: &mut AppController, action: FormAction) {
    act(ctrl, WidgetAction::Form(Box::new(action)));
}

fn open(ctrl: &mut AppController, gallery: Gallery) -> Vec<HitTarget> {
    ctrl.active_popover = None;
    let action = WidgetAction::TogglePopover(ActivePopover::Gallery(gallery));
    act(ctrl, action);
    build_word_ui_frame(ctrl).hits
}

fn type_hex(ctrl: &mut AppController, code: &str) {
    if let Some(f) = &mut ctrl.form {
        f.set_text("hex", "");
        f.focus = Some("hex");
    }
    ctrl.handle_event(UiEvent::TextInput {
        text: code.to_string(),
        timestamp_ms: 0,
    });
}

/// The colours a menu offers.
fn offered(hits: &[HitTarget], what: ColorFor) -> Vec<WidgetAction> {
    let is_color = |a: &WidgetAction| {
        matches!(a, WidgetAction::Change(c)
            if matches!(**c, Change::Color(w, Some(_)) if w == what))
    };
    let mut all: Vec<WidgetAction> = Vec::new();
    for hit in hits {
        if is_color(&hit.action) && !all.contains(&hit.action) {
            all.push(hit.action.clone());
        }
    }
    all
}

fn runs(doc: &Document) -> Vec<(String, kata_model::RunProps)> {
    let first = doc.paragraphs.values().flat_map(|p| &p.runs);
    let texts = first.filter_map(|r| match &r.content {
        InlineKind::Text(text) => Some((text.clone(), r.props.clone())),
        _ => None,
    });
    texts.collect()
}

fn saved(ctrl: &AppController) -> Document {
    read_docx_bytes(&write_docx_bytes(&ctrl.doc).expect("written")).expect("read")
}

#[test]
fn color_menus_have_the_theme_standard_colors_and_more() {
    let mut ctrl = blank("some words");
    select(&mut ctrl, 0, 4);
    for (gallery, what) in [
        (Gallery::FontColor, ColorFor::Text),
        (Gallery::Shading, ColorFor::Shading),
        (Gallery::UnderlineColor, ColorFor::Underline),
        (Gallery::PageColor, ColorFor::Page),
        (Gallery::Fill, ColorFor::Fill),
        (Gallery::Outline, ColorFor::Outline),
        (Gallery::TextFill, ColorFor::TextFill),
        (Gallery::TextOutline, ColorFor::TextOutline),
        (Gallery::CellShading, ColorFor::Cells),
        (Gallery::PenColor, ColorFor::TablePen),
    ] {
        let hits = open(&mut ctrl, gallery);
        let colors = offered(&hits, what);
        assert_eq!(
            colors.len(),
            70,
            "{gallery:?}: 60 of the theme and 10 others"
        );
        let more = WidgetAction::Word(WordCommand::Form(FormKind::Colors(what)));
        assert!(hits.iter().any(|h| h.action == more), "{gallery:?}: more");
        let none = WidgetAction::Change(Box::new(Change::Color(what, None)));
        assert!(hits.iter().any(|h| h.action == none), "{gallery:?}: none");
    }
}

#[test]
fn text_gets_a_color_of_the_menu() {
    let mut ctrl = blank("some words");
    select(&mut ctrl, 0, 4);
    let hits = open(&mut ctrl, Gallery::FontColor);
    // The fifth colour of the first row is the first accent.
    let action = offered(&hits, ColorFor::Text)[4].clone();
    act(&mut ctrl, action);
    assert!(ctrl.active_popover.is_none(), "the menu closes");
    let all = runs(&ctrl.doc);
    assert_eq!(all[0].0, "some");
    assert!(matches!(all[0].1.color, Some(ColorValue::Theme { .. })));
    assert!(all[1].1.color.is_none(), "only what is selected");
    // The button keeps the colour for the next words.
    let kept = ctrl.settings.colors.text.clone();
    assert_eq!(kept, all[0].1.color);
}

#[test]
fn any_color_from_the_dialog() {
    let mut ctrl = blank("some words");
    select(&mut ctrl, 5, 10);
    let kind = FormKind::Colors(ColorFor::Text);
    ctrl.run_word_command(WordCommand::Form(kind));
    let field =
        |ctrl: &AppController, key| ctrl.form.as_ref().expect("open").text_of(key).to_string();
    type_hex(&mut ctrl, "#F27D0C");
    let rgb = ["one", "two", "three"].map(|k| field(&ctrl, k));
    assert_eq!(rgb, ["242", "125", "12"]);
    // Hue, saturation and light instead of red, green and blue
    form(&mut ctrl, FormAction::Choose("model", 1));
    assert_ne!(field(&ctrl, "one"), "242");
    assert_eq!(field(&ctrl, "hex"), "#F27D0C", "the colour stays");
    form(&mut ctrl, FormAction::Ok);
    assert!(ctrl.form.is_none());
    let all = runs(&ctrl.doc);
    let (text, props) = all.last().expect("two runs");
    assert_eq!(text, "words");
    assert_eq!(props.color, Some(ColorValue::Rgb(ORANGE)));
    assert_eq!(ctrl.settings.colors.recent, [ORANGE]);
    // Menus offer it from now on.
    let hits = open(&mut ctrl, Gallery::Shading);
    assert_eq!(offered(&hits, ColorFor::Shading).len(), 71);
    // The file has it too.
    let back = runs(&saved(&ctrl));
    let there = back.iter().find(|r| r.0 == "words").expect("saved");
    assert_eq!(there.1.color, Some(ColorValue::Rgb(ORANGE)));
}

#[test]
fn colors_by_clicking_and_dragging() {
    let mut ctrl = blank("some words");
    select(&mut ctrl, 0, 4);
    ctrl.run_word_command(WordCommand::Form(FormKind::Colors(ColorFor::Text)));
    let cells = build_word_ui_frame(&ctrl).hits;
    let cells = cells.iter().filter_map(|h| match &h.action {
        WidgetAction::Form(f) => match **f {
            FormAction::Paint(color) => Some((h.rect, color)),
            _ => None,
        },
        _ => None,
    });
    let cells: Vec<_> = cells.collect();
    assert!(
        cells.len() > 130,
        "a large field of colours: {}",
        cells.len()
    );
    let (r, color) = cells[20];
    let at = (r.x + r.w * 0.5, r.y + r.h * 0.5);
    ctrl.handle_event(UiEvent::PointerMove { x: at.0, y: at.1 });
    form(&mut ctrl, FormAction::Paint(color));
    let hex = |ctrl: &AppController| ctrl.form.as_ref().expect("open").text_of("hex").to_string();
    let first = hex(&ctrl);
    assert_eq!(Color::from_hex(&first), Some(color));

    form(&mut ctrl, FormAction::Tab(1));
    let hits = build_word_ui_frame(&ctrl).hits;
    let square = FormAction::Spectrum { light: false };
    let square = WidgetAction::Form(Box::new(square));
    let r = hits
        .iter()
        .find(|h| h.action == square)
        .expect("all colours")
        .rect;
    // The upper left corner is pure red, half way down it is paler.
    let mouse = |ctrl: &mut AppController, x: f32, y: f32| {
        ctrl.handle_event(UiEvent::PointerMove { x, y });
    };
    mouse(&mut ctrl, r.x + 1.0, r.y + 1.0);
    act_at(&mut ctrl, square, r.x + 1.0, r.y + 1.0);
    mouse(&mut ctrl, r.x, r.y);
    let red = Hsl::of(Color::from_hex(&hex(&ctrl)).expect("a colour"));
    assert!(red.hue < 0.01 && red.sat > 0.98, "{red:?}");
    mouse(&mut ctrl, r.x + r.w * 0.5, r.y + r.h * 0.5);
    let teal = Hsl::of(Color::from_hex(&hex(&ctrl)).expect("a colour"));
    assert!((teal.hue - 0.5).abs() < 0.02, "{teal:?}");
    assert!((teal.sat - 0.5).abs() < 0.02, "{teal:?}");
    // Far outside stays at the edge.
    mouse(&mut ctrl, r.x + r.w * 0.5, r.y + r.h + 300.0);
    let grey = Color::from_hex(&hex(&ctrl)).expect("a colour");
    assert!(grey.r.abs_diff(grey.g) < 2 && grey.g.abs_diff(grey.b) < 2);
}

fn act_at(ctrl: &mut AppController, action: WidgetAction, x: f32, y: f32) {
    ctrl.dispatch_widget_action(action, x, y);
}

#[test]
fn a_wrong_code_is_explained() {
    let mut ctrl = blank("some words");
    ctrl.run_word_command(WordCommand::Form(FormKind::Colors(ColorFor::Text)));
    type_hex(&mut ctrl, "orange?");
    form(&mut ctrl, FormAction::Ok);
    let open = ctrl.form.as_ref().expect("stays open");
    assert!(open.error.as_ref().is_some_and(|e| e.contains("Hex")));
}

/// Words in a paragraph get a background of their own, a whole paragraph is shaded.
#[test]
fn text_background_for_words_and_paragraphs() {
    let color = |c| {
        let tone = kata_model::shape::Tone::solid(ColorValue::Rgb(c));
        WidgetAction::Change(Box::new(Change::Color(ColorFor::Shading, Some(tone))))
    };
    let none = WidgetAction::Change(Box::new(Change::Color(ColorFor::Shading, None)));
    let mut ctrl = blank("some words");
    select(&mut ctrl, 0, 4);
    act(&mut ctrl, color(ORANGE));
    let all = runs(&ctrl.doc);
    assert_eq!(all[0].1.shading, Some(ColorValue::Rgb(ORANGE)));
    assert!(all[1].1.shading.is_none());
    let para = ctrl.doc.selection.head.paragraph;
    let shaded = |ctrl: &AppController| ctrl.doc.paragraph(para).unwrap().props.shading.clone();
    assert!(shaded(&ctrl).is_none());
    let back = runs(&saved(&ctrl));
    assert_eq!(back[0].1.shading, Some(ColorValue::Rgb(ORANGE)));
    // Away again
    select(&mut ctrl, 0, 4);
    act(&mut ctrl, none.clone());
    assert!(ctrl.active_resolved_run_props().shading.is_none());

    // Only the cursor: the paragraph
    select(&mut ctrl, 2, 2);
    act(&mut ctrl, color(ORANGE));
    assert_eq!(shaded(&ctrl), Some(ColorValue::Rgb(ORANGE)));
    act(&mut ctrl, none);
    assert!(shaded(&ctrl).is_none());
}

/// All fifteen colours of the highlighter are exactly those a Word file can have.
#[test]
fn highlight_colors_survive_the_file() {
    let mut ctrl = blank("some words");
    select(&mut ctrl, 0, 4);
    let hits = open(&mut ctrl, Gallery::HighlightColor);
    let mut colors = Vec::new();
    for hit in &hits {
        if let WidgetAction::Change(change) = &hit.action
            && let Change::Highlight(Some(color)) = **change
        {
            // The button itself has the first one as well.
            if !colors.contains(&color) {
                colors.push(color);
            }
        }
    }
    assert_eq!(colors.len(), 15);
    for color in colors {
        act(
            &mut ctrl,
            WidgetAction::Change(Box::new(Change::Highlight(Some(color)))),
        );
        let back = runs(&saved(&ctrl));
        assert_eq!(back[0].1.highlight, Some(color));
    }
    let none = WidgetAction::Change(Box::new(Change::Highlight(None)));
    assert!(hits.iter().any(|h| h.action == none));
    act(&mut ctrl, none);
    let now = ctrl.active_resolved_run_props().highlight;
    assert_eq!(now, None, "No Color takes it away");
}

/// "More Colors..." in a dialog gives the colour to its field.
#[test]
fn more_colors_for_a_field_of_a_dialog() {
    let mut ctrl = blank("some words");
    select(&mut ctrl, 0, 4);
    let font = FormKind::Font(Target::Selection);
    ctrl.run_word_command(WordCommand::Form(font));
    form(&mut ctrl, FormAction::Open("color"));
    let more = WidgetAction::Form(Box::new(FormAction::MoreColors("color")));
    let hits = build_word_ui_frame(&ctrl).hits;
    assert!(hits.iter().any(|h| h.action == more));
    act(&mut ctrl, more);
    let kind = |ctrl: &AppController| ctrl.form.as_ref().map(|f| f.kind);
    assert_eq!(
        kind(&ctrl),
        Some(FormKind::Colors(ColorFor::Field("color")))
    );
    type_hex(&mut ctrl, "F27D0C");
    form(&mut ctrl, FormAction::Ok);
    assert_eq!(kind(&ctrl), Some(font), "back in the dialog");
    form(&mut ctrl, FormAction::Ok);
    assert_eq!(runs(&ctrl.doc)[0].1.color, Some(ColorValue::Rgb(ORANGE)));
}

#[test]
fn hue_and_back() {
    for color in [
        ORANGE,
        Color::BLACK,
        Color::WHITE,
        Color::rgb(1, 2, 3),
        Color::rgb(0x44, 0x72, 0xC4),
        Color::rgb(0x80, 0x80, 0x80),
        Color::rgb(0xFF, 0, 0xFE),
    ] {
        assert_eq!(Hsl::of(color).color(), color);
    }
}

/// Text nobody gave a colour is white on a dark background, in print too.
#[test]
fn automatic_text_is_readable_on_dark_backgrounds() {
    let shade = |ctrl: &mut AppController, what, color| {
        let tone = kata_model::shape::Tone::solid(ColorValue::Rgb(color));
        let change = Change::Color(what, Some(tone));
        act(ctrl, WidgetAction::Change(Box::new(change)));
    };
    // The colours of the letters on the page
    let shown = |ctrl: &AppController| {
        let lines = ctrl.layout.pages.iter().flat_map(|p| &p.lines);
        let spans = lines.flat_map(|l| l.line.spans.clone());
        let all = spans.map(|s| (s.text, s.props.color));
        all.collect::<Vec<_>>()
    };
    let word = |text: &str, color| (text.to_string(), color);
    let dark = Color::rgb(0x20, 0x20, 0x40);
    let mut ctrl = blank("some words");
    select(&mut ctrl, 0, 4);
    shade(&mut ctrl, ColorFor::Shading, dark);
    let now = shown(&ctrl);
    assert_eq!(now[0], word("some", Color::WHITE));
    assert_eq!(now[1], word(" words", Color::BLACK));
    // Something light behind it, or a colour of its own
    shade(&mut ctrl, ColorFor::Shading, ORANGE);
    assert_eq!(shown(&ctrl)[0], word("some", Color::BLACK));
    shade(&mut ctrl, ColorFor::Shading, dark);
    shade(&mut ctrl, ColorFor::Text, Color::BLACK);
    assert_eq!(shown(&ctrl)[0], word("some", Color::BLACK));
    // The whole paragraph, with orange words in it
    let mut ctrl = blank("some words");
    shade(&mut ctrl, ColorFor::Shading, dark);
    assert_eq!(shown(&ctrl)[0], word("some words", Color::WHITE));
    select(&mut ctrl, 0, 4);
    shade(&mut ctrl, ColorFor::Shading, ORANGE);
    let now = shown(&ctrl);
    assert_eq!(now[0], word("some", Color::BLACK));
    assert_eq!(now[1], word(" words", Color::WHITE));
}

#[test]
fn automatic_text_is_readable_in_dark_cells() {
    let mut ctrl = blank("");
    act(&mut ctrl, WidgetAction::InsertTable { rows: 2, cols: 2 });
    ctrl.handle_event(UiEvent::TextInput {
        text: "cell".into(),
        timestamp_ms: 0,
    });
    let color = |ctrl: &AppController| {
        let page = build_word_ui_frame(ctrl).hits.len();
        assert!(page > 0);
        let table = ctrl.doc.tables.values().next().expect("a table");
        let fonts = ctrl.fonts();
        let laid = kata_layout::TableLayouter::layout_table(&ctrl.doc, table, fonts, Twip(9000), 0);
        laid.rows[0].cells[0].lines[0].line.spans[0].props.color
    };
    assert_eq!(color(&ctrl), Color::BLACK);
    let tone = kata_model::shape::Tone::solid(ColorValue::Rgb(Color::BLACK));
    let change = Change::Color(ColorFor::Cells, Some(tone));
    act(&mut ctrl, WidgetAction::Change(Box::new(change)));
    assert_eq!(color(&ctrl), Color::WHITE);
}
