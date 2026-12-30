//! Drawing by hand: pens, the eraser, the lasso, shapes from ink and lines drawn point by point.

use std::io::Read;

use kata_model::graphic::{Ink, PenTip};
use kata_model::shape::Geometry;
use kata_model::{Document, FloatContent, Graphic, WrapMode};
use kata_ooxml::{read_docx_bytes, write_docx_bytes};
use kata_primitives::Color;
use kata_render::UiDrawCmd;
use kata_ui::ink_edit::{Eraser, InkCommand, InkTool};
use kata_ui::shape_edit::Drawing;
use kata_ui::widgets::build_word_ui_frame;
use kata_ui::{
    AppController, Modifiers, RibbonCommand, RibbonTab, UiEvent, UiKey, WidgetAction, WordCommand,
};

fn blank() -> AppController {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.use_system_clipboard = false;
    ctrl.handle_event(UiEvent::TextInput {
        text: "Some text to draw on".into(),
        timestamp_ms: 0,
    });
    ctrl
}

fn act(ctrl: &mut AppController, action: WidgetAction) {
    ctrl.dispatch_widget_action(action, 0.0, 0.0);
}

fn run(ctrl: &mut AppController, command: InkCommand) {
    act(ctrl, WidgetAction::Word(WordCommand::Ink(command)));
}

fn undo(ctrl: &mut AppController) {
    act(ctrl, WidgetAction::Ribbon(RibbonCommand::Undo));
}

fn press(ctrl: &mut AppController, key: UiKey) {
    ctrl.handle_event(UiEvent::KeyDown {
        key,
        mods: Modifiers::default(),
        timestamp_ms: 0,
    });
}

/// Places on the first page in pixels from its corner.
fn on_page(ctrl: &AppController, (x, y): (f32, f32)) -> (f32, f32) {
    let [left, top, ..] = ctrl.page_rects()[0].1;
    (left + x, top + y)
}

fn down(ctrl: &mut AppController, at: (f32, f32), clicks: u8) {
    let (x, y) = on_page(ctrl, at);
    ctrl.handle_event(UiEvent::PointerMove { x, y });
    ctrl.handle_event(UiEvent::PointerDown {
        x,
        y,
        clicks,
        mods: Modifiers::default(),
    });
}

fn up(ctrl: &mut AppController, at: (f32, f32)) {
    let (x, y) = on_page(ctrl, at);
    ctrl.handle_event(UiEvent::PointerUp { x, y });
}

/// Drags along straight lines between places on the page.
fn drag(ctrl: &mut AppController, way: &[(f32, f32)]) {
    down(ctrl, way[0], 1);
    for pair in way.windows(2) {
        for n in 1..=12 {
            let t = n as f32 / 12.0;
            let at = (
                pair[0].0 + (pair[1].0 - pair[0].0) * t,
                pair[0].1 + (pair[1].1 - pair[0].1) * t,
            );
            let (x, y) = on_page(ctrl, at);
            ctrl.handle_event(UiEvent::PointerMove { x, y });
        }
    }
    up(ctrl, way[way.len() - 1]);
}

fn click(ctrl: &mut AppController, at: (f32, f32)) {
    down(ctrl, at, 1);
    up(ctrl, at);
}

fn inks(doc: &Document) -> Vec<Ink> {
    let graphics = doc.floats.values().filter_map(|f| f.graphic());
    graphics.filter_map(Graphic::ink).cloned().collect()
}

fn part(bytes: &[u8], name: &str) -> Option<String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a package");
    let mut out = String::new();
    zip.by_name(name).ok()?.read_to_string(&mut out).ok()?;
    Some(out)
}

#[test]
fn a_pen_draws_where_the_pointer_goes() {
    let mut ctrl = blank();
    run(&mut ctrl, InkCommand::Pick(PenTip::Pen));
    drag(&mut ctrl, &[(200.0, 300.0), (300.0, 340.0), (260.0, 400.0)]);
    let ink = inks(&ctrl.doc);
    assert_eq!(ink.len(), 1);
    assert!(ink[0].point_count() > 15);
    // The frame on the page is around the way of the pointer.
    let placed = ctrl.layout.pages[0].floats[0].rect;
    let px = |v: kata_primitives::Twip| v.to_px_f32(96.0);
    assert!((px(placed.x) - 199.0).abs() < 2.0, "{placed:?}");
    assert!((px(placed.y) - 299.0).abs() < 2.0, "{placed:?}");
    assert!((px(placed.x + placed.width) - 301.0).abs() < 2.0);
    assert!((px(placed.y + placed.height) - 401.0).abs() < 2.0);
    // Each stroke is one step, and the pen stays.
    drag(&mut ctrl, &[(100.0, 300.0), (150.0, 300.0)]);
    assert_eq!(inks(&ctrl.doc).len(), 2);
    undo(&mut ctrl);
    assert_eq!(inks(&ctrl.doc).len(), 1);
    press(&mut ctrl, UiKey::Escape);
    assert_eq!(ctrl.ink.tool, None);
    drag(&mut ctrl, &[(100.0, 500.0), (150.0, 500.0)]);
    assert_eq!(inks(&ctrl.doc).len(), 1, "the pen is away");
}

#[test]
fn ink_survives_saving() {
    let mut ctrl = blank();
    for tip in PenTip::ALL {
        run(&mut ctrl, InkCommand::Pick(tip));
        let y = 300.0 + 60.0 * f32::from(tip as u8);
        drag(&mut ctrl, &[(200.0, y), (260.0, y + 30.0), (320.0, y)]);
    }
    click(&mut ctrl, (420.0, 300.0));
    let bytes = write_docx_bytes(&ctrl.doc).expect("saved");
    let again = read_docx_bytes(&bytes).expect("read");
    let strokes = |doc: &Document| -> Vec<_> {
        let strokes = inks(doc).into_iter().flat_map(|i| i.strokes);
        strokes.collect()
    };
    assert_eq!(strokes(&again), strokes(&ctrl.doc));
    for (old, new) in ctrl.doc.floats.values().zip(again.floats.values()) {
        assert_eq!(old.wrap_mode, new.wrap_mode);
        assert_eq!(
            (old.x_offset, old.y_offset, old.width, old.height),
            (new.x_offset, new.y_offset, new.width, new.height)
        );
        let FloatContent::Image { media_id, .. } = &new.content else {
            panic!("ink");
        };
        assert!(again.media[media_id].starts_with(b"\x89PNG"), "for others");
    }
    // Ink that did not change keeps its part.
    let twice = write_docx_bytes(&again).expect("saved again");
    let first = part(&bytes, "word/ink/ink1.xml").expect("ink");
    assert_eq!(part(&twice, "word/ink/ink1.xml"), Some(first));
    // Ink that is gone is not left in the file.
    let mut less = again.clone();
    less.floats.clear();
    let bytes = write_docx_bytes(&less).expect("saved");
    assert_eq!(part(&bytes, "word/ink/ink1.xml"), None);
}

#[test]
fn the_eraser_takes_strokes_or_parts_of_them() {
    let mut ctrl = blank();
    run(&mut ctrl, InkCommand::Pick(PenTip::Pen));
    drag(&mut ctrl, &[(200.0, 300.0), (400.0, 300.0)]);
    drag(&mut ctrl, &[(200.0, 350.0), (400.0, 350.0)]);
    let before = ctrl.layout.pages[0].floats[0].rect;
    run(&mut ctrl, InkCommand::Eraser(Eraser::Medium));
    drag(&mut ctrl, &[(300.0, 280.0), (300.0, 320.0)]);
    let ink = inks(&ctrl.doc);
    assert_eq!(ink.len(), 2);
    assert_eq!(ink[0].strokes.len(), 2, "a gap in the middle");
    let after = ctrl.layout.pages[0].floats[0].rect;
    assert!((before.x.0 - after.x.0).abs() < 4 && (before.y.0 - after.y.0).abs() < 4);
    assert!(
        (before.width.0 - after.width.0).abs() < 4,
        "{before:?} {after:?}"
    );
    undo(&mut ctrl);
    assert_eq!(
        inks(&ctrl.doc)[0].strokes.len(),
        1,
        "one way of the eraser is one step"
    );

    run(&mut ctrl, InkCommand::Eraser(Eraser::Stroke));
    drag(&mut ctrl, &[(300.0, 280.0), (300.0, 370.0)]);
    assert_eq!(inks(&ctrl.doc), []);
    undo(&mut ctrl);
    assert_eq!(inks(&ctrl.doc).len(), 2);
}

#[test]
fn the_end_of_a_stroke_can_be_erased_without_moving_the_rest() {
    let mut ctrl = blank();
    run(&mut ctrl, InkCommand::Pick(PenTip::Pen));
    drag(&mut ctrl, &[(200.0, 300.0), (400.0, 300.0)]);
    run(&mut ctrl, InkCommand::Eraser(Eraser::Medium));
    click(&mut ctrl, (200.0, 300.0));
    let rect = ctrl.layout.pages[0].floats[0].rect;
    let right = (rect.x + rect.width).to_px_f32(96.0);
    assert!((right - 401.0).abs() < 2.0, "{right}");
    assert!(rect.x.to_px_f32(96.0) > 206.0, "{rect:?}");
}

/// Reported from a try-out: what was left after erasing got corners.
#[test]
fn what_is_left_keeps_its_bends() {
    let mut ctrl = blank();
    run(&mut ctrl, InkCommand::Pick(PenTip::Pen));
    let way: Vec<(f32, f32)> = (0..=20)
        .map(|n| n as f32 / 20.0)
        .map(|t| (200.0 + 300.0 * t, 350.0 + 60.0 * (t * 9.0).sin()))
        .collect();
    drag(&mut ctrl, &way);
    let before = inks(&ctrl.doc)[0].strokes[0].points.clone();
    run(&mut ctrl, InkCommand::Eraser(Eraser::Small));
    click(&mut ctrl, way[10]);
    let ink = inks(&ctrl.doc);
    let left = &ink[0].strokes;
    assert_eq!(left.len(), 2);
    // All points but the new ends are those that were drawn, moved with the frame at most.
    let shift = (
        left[0].points[0].x - before[0].x,
        left[0].points[0].y - before[0].y,
    );
    for stroke in left {
        for p in &stroke.points[1..stroke.points.len() - 1] {
            let old = (p.x - shift.0, p.y - shift.1);
            assert!(before.iter().any(|b| (b.x, b.y) == old), "{p:?}");
        }
    }
    let kept: usize = left.iter().map(|s| s.points.len()).sum();
    assert!(kept + 12 >= before.len(), "{kept} of {}", before.len());
}

#[test]
fn no_hints_get_in_the_way_of_a_pen() {
    let mut ctrl = blank();
    run(&mut ctrl, InkCommand::Pick(PenTip::Pen));
    drag(&mut ctrl, &[(200.0, 300.0), (400.0, 300.0)]);
    let (x, y) = on_page(&ctrl, (300.0, 300.0));
    ctrl.handle_event(UiEvent::PointerMove { x, y });
    let hint = |ctrl: &AppController| {
        let frame = build_word_ui_frame(ctrl);
        let mut all = frame.front.iter().chain(&frame.behind);
        all.any(|c| matches!(c, UiDrawCmd::Text { text, .. } if text.contains("Click to select")))
    };
    assert!(!hint(&ctrl));
    run(&mut ctrl, InkCommand::Select);
    assert!(hint(&ctrl), "without a pen it helps");
}

/// At the usual size of the window nothing may lie beyond the right end of the ribbon.
#[test]
fn every_tab_fits_the_window() {
    let mut ctrl = blank();
    let tabs = [
        RibbonTab::Home,
        RibbonTab::Insert,
        RibbonTab::Draw,
        RibbonTab::Design,
        RibbonTab::Layout,
        RibbonTab::References,
        RibbonTab::Mailings,
        RibbonTab::Review,
        RibbonTab::View,
    ];
    let mut beyond = Vec::new();
    for tab in tabs {
        ctrl.active_tab = tab;
        for hit in build_word_ui_frame(&ctrl).hits {
            let r = hit.rect;
            if r.y > 60.0 && r.y + r.h < 165.0 && r.x + r.w > ctrl.viewport_width as f32 - 10.0 {
                beyond.push(format!("{tab:?}: {} at {}", hit.tooltip, r.x));
            }
        }
    }
    assert_eq!(beyond, Vec::<String>::new());
}

#[test]
fn the_lasso_selects_what_is_inside() {
    let mut ctrl = blank();
    run(&mut ctrl, InkCommand::Pick(PenTip::Pen));
    drag(&mut ctrl, &[(200.0, 300.0), (240.0, 330.0)]);
    drag(&mut ctrl, &[(250.0, 300.0), (290.0, 330.0)]);
    drag(&mut ctrl, &[(500.0, 300.0), (540.0, 330.0)]);
    run(&mut ctrl, InkCommand::Use(InkTool::Lasso));
    let around = [
        (180.0, 280.0),
        (320.0, 280.0),
        (320.0, 350.0),
        (180.0, 350.0),
        (180.0, 285.0),
    ];
    drag(&mut ctrl, &around);
    assert_eq!(ctrl.ink.tool, None, "now they can be moved");
    press(&mut ctrl, UiKey::Delete);
    assert_eq!(inks(&ctrl.doc).len(), 1);
    // A frame does the same for objects.
    run(&mut ctrl, InkCommand::Use(InkTool::Frame));
    drag(&mut ctrl, &[(480.0, 280.0), (560.0, 350.0)]);
    press(&mut ctrl, UiKey::Delete);
    assert_eq!(inks(&ctrl.doc), []);
}

#[test]
fn a_click_beside_the_line_is_for_the_text() {
    let mut ctrl = blank();
    run(&mut ctrl, InkCommand::Pick(PenTip::Pen));
    drag(&mut ctrl, &[(200.0, 300.0), (400.0, 500.0)]);
    press(&mut ctrl, UiKey::Escape);
    click(&mut ctrl, (380.0, 320.0));
    assert_eq!(ctrl.selected_object(), None, "only the frame is there");
    click(&mut ctrl, (300.0, 400.0));
    assert!(ctrl.selected_object().is_some(), "the line is there");
}

#[test]
fn drawn_shapes_become_real_ones() {
    let mut ctrl = blank();
    let square = [
        (200.0, 300.0),
        (300.0, 302.0),
        (301.0, 400.0),
        (199.0, 401.0),
        (201.0, 304.0),
    ];
    run(&mut ctrl, InkCommand::ToShape);
    drag(&mut ctrl, &square);
    assert_eq!(inks(&ctrl.doc), []);
    let float = ctrl.doc.floats.values().next().expect("a shape");
    let shape = float.shape().expect("a shape");
    assert!(shape.geometry.is_rect(), "{:?}", shape.geometry);
    assert_eq!((float.width, shape.fill.is_none()), (float.height, true));
    undo(&mut ctrl);
    // Ink that is there already can be turned as well.
    run(&mut ctrl, InkCommand::ToShape);
    drag(&mut ctrl, &square);
    assert_eq!(inks(&ctrl.doc).len(), 1);
    run(&mut ctrl, InkCommand::Select);
    click(&mut ctrl, (250.0, 301.0));
    run(&mut ctrl, InkCommand::ToShape);
    assert_eq!(inks(&ctrl.doc), []);
    assert_eq!(ctrl.doc.floats.len(), 1);
}

#[test]
fn ink_can_be_hidden_and_shown_again() {
    let mut ctrl = blank();
    run(&mut ctrl, InkCommand::Pick(PenTip::Pen));
    drag(&mut ctrl, &[(200.0, 300.0), (400.0, 300.0)]);
    let count = |ctrl: &AppController| ctrl.layout.pages[0].display_list.commands.len();
    let with = count(&ctrl);
    run(&mut ctrl, InkCommand::Hide);
    assert!(count(&ctrl) < with);
    assert_eq!(inks(&ctrl.doc).len(), 1, "it is still there");
    run(&mut ctrl, InkCommand::Hide);
    assert_eq!(count(&ctrl), with);

    run(&mut ctrl, InkCommand::Replay);
    assert!(ctrl.replays_ink());
    assert!(count(&ctrl) < with, "drawn anew bit by bit");
    ctrl.advance_replay(700.0);
    assert!(ctrl.replays_ink());
    ctrl.advance_replay(1_000.0);
    assert!(!ctrl.replays_ink());
    assert_eq!(count(&ctrl), with);
}

#[test]
fn pens_can_be_changed_added_and_removed() {
    let mut ctrl = blank();
    let usual = ctrl.pens().len();
    run(&mut ctrl, InkCommand::Add(PenTip::Highlighter));
    assert_eq!(ctrl.pens().len(), usual + 1);
    let green = Color::rgb(0x66, 0xCC, 0);
    run(&mut ctrl, InkCommand::Color(green));
    run(&mut ctrl, InkCommand::Width(76_200));
    drag(&mut ctrl, &[(150.0, 105.0), (300.0, 105.0)]);
    let pen = inks(&ctrl.doc)[0].strokes[0].pen;
    assert_eq!((pen.color, pen.width), (green, 76_200));
    let float = ctrl.doc.floats.values().next().expect("a mark");
    assert_eq!(float.wrap_mode, WrapMode::BehindText, "text stays readable");
    run(&mut ctrl, InkCommand::Remove);
    assert_eq!(ctrl.pens().len(), usual);
    // The buttons are there.
    ctrl.active_tab = RibbonTab::Draw;
    let hits = build_word_ui_frame(&ctrl).hits;
    let button = |command| WidgetAction::Word(WordCommand::Ink(command));
    for command in [
        InkCommand::Use(InkTool::Pen(usual - 1)),
        InkCommand::Use(InkTool::Lasso),
        InkCommand::Use(InkTool::Eraser),
        InkCommand::Replay,
    ] {
        assert!(
            hits.iter().any(|h| h.action == button(command)),
            "{command:?}"
        );
    }
}

#[test]
fn ink_can_be_turned_and_erased_where_it_is_shown() {
    let mut ctrl = blank();
    run(&mut ctrl, InkCommand::Pick(PenTip::Pen));
    drag(&mut ctrl, &[(200.0, 300.0), (400.0, 300.0)]);
    run(&mut ctrl, InkCommand::Select);
    click(&mut ctrl, (300.0, 300.0));
    ctrl.rotate_selected_object(90.0);
    let bytes = write_docx_bytes(&ctrl.doc).expect("saved");
    let again = read_docx_bytes(&bytes).expect("read");
    let turned = |doc: &Document| {
        let float = doc.floats.values().next().expect("ink").clone();
        (float.transform(), float.x_offset, float.y_offset)
    };
    assert_eq!(turned(&ctrl.doc), turned(&again));
    // It is upright now, from 200 to 400 around its middle.
    run(&mut ctrl, InkCommand::Eraser(Eraser::Stroke));
    click(&mut ctrl, (220.0, 300.0));
    assert_eq!(inks(&ctrl.doc).len(), 1, "nothing is here any more");
    click(&mut ctrl, (300.0, 220.0));
    assert_eq!(inks(&ctrl.doc), []);
}

#[test]
fn outlines_are_drawn_point_by_point() {
    let draw = |ctrl: &mut AppController, what| {
        act(ctrl, WidgetAction::Word(WordCommand::Draw(what)));
    };
    let shape_of = |ctrl: &AppController| {
        let float = ctrl.doc.floats.values().next_back().expect("a shape");
        let shape = float.shape().expect("a shape").clone();
        let Geometry::Custom(custom) = shape.geometry.clone() else {
            panic!("an outline of its own");
        };
        (float.clone(), shape, custom.paths[0].steps.len())
    };
    // Corners that end where they began make a closed shape.
    let mut ctrl = blank();
    draw(&mut ctrl, Drawing::Freeform);
    for at in [(200.0, 300.0), (300.0, 300.0), (300.0, 380.0)] {
        click(&mut ctrl, at);
    }
    assert_eq!(ctrl.doc.floats.len(), 0, "not finished yet");
    click(&mut ctrl, (202.0, 301.0));
    let (float, shape, steps) = shape_of(&ctrl);
    assert!(!shape.fill.is_none());
    assert_eq!(steps, 4, "a start, two sides and the way back");
    assert!((float.width.to_px_f32(96.0) - 100.0).abs() < 2.0);

    // A curve ends with a double click.
    draw(&mut ctrl, Drawing::Curve);
    for at in [(200.0, 500.0), (260.0, 450.0), (320.0, 520.0)] {
        click(&mut ctrl, at);
    }
    down(&mut ctrl, (320.0, 520.0), 2);
    up(&mut ctrl, (320.0, 520.0));
    let (_, shape, steps) = shape_of(&ctrl);
    assert!(shape.fill.is_none());
    assert_eq!(steps, 3);

    // A scribble when the button is let go, and it is kept in the file.
    draw(&mut ctrl, Drawing::Scribble);
    drag(&mut ctrl, &[(400.0, 500.0), (450.0, 540.0), (500.0, 480.0)]);
    assert_eq!(ctrl.doc.floats.len(), 3);
    assert_eq!(ctrl.drawing, None);
    let bytes = write_docx_bytes(&ctrl.doc).expect("saved");
    let again = read_docx_bytes(&bytes).expect("read");
    for (old, new) in ctrl.doc.floats.values().zip(again.floats.values()) {
        let steps = |g: &Geometry| match g {
            Geometry::Custom(c) => c.paths[0].steps.clone(),
            Geometry::Preset { .. } => Vec::new(),
        };
        let geometry = |f: &kata_model::FloatingObject| f.shape().map(|s| steps(&s.geometry));
        assert_eq!(geometry(old), geometry(new));
    }
    // Esc without a second point leaves nothing.
    draw(&mut ctrl, Drawing::Curve);
    click(&mut ctrl, (200.0, 600.0));
    press(&mut ctrl, UiKey::Escape);
    assert_eq!(ctrl.doc.floats.len(), 3);
}
