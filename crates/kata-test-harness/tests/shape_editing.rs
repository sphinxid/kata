//! Shapes, text boxes, `WordArt` and picture looks through real pointer and keyboard events.
use std::io::Cursor;

use kata_model::shape::{ArtisticEffect, Fill, Geometry, Recolor, TextAnchor, TextTurn};
use kata_model::{Document, FloatingObject, Shape, WrapMode};
use kata_primitives::{RectTwip, Twip};
use kata_ui::background_tool::BackgroundCommand;
use kata_ui::commands::{Prompt, WordCommand as C};
use kata_ui::gallery::Gallery;
use kata_ui::object_change::{Change, EffectChange, LineChange, Setting};
use kata_ui::shape_edit::{Align, Drawing, Order};
use kata_ui::widgets::{ActivePopover, WidgetAction, build_word_ui_frame};
use kata_ui::{AppController, Modifiers, ObjectRef, RibbonTab, UiEvent, UiKey};

const NONE: Modifiers = Modifiers {
    ctrl: false,
    shift: false,
    alt: false,
    meta: false,
};
const SHIFT: Modifiers = Modifiers {
    shift: true,
    ..NONE
};
const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };

fn app() -> AppController {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.handle_event(UiEvent::Resize {
        width: 1400,
        height: 1100,
    });
    type_text(&mut ctrl, "First paragraph of the page");
    ctrl
}

fn type_text(ctrl: &mut AppController, text: &str) {
    ctrl.handle_event(UiEvent::TextInput {
        text: text.into(),
        timestamp_ms: 1,
    });
}

fn press(ctrl: &mut AppController, key: UiKey, mods: Modifiers) {
    ctrl.handle_event(UiEvent::KeyDown {
        key,
        mods,
        timestamp_ms: 1,
    });
}

fn click(ctrl: &mut AppController, (x, y): (f32, f32), clicks: u8, mods: Modifiers) {
    ctrl.handle_event(UiEvent::PointerDown { x, y, clicks, mods });
    ctrl.handle_event(UiEvent::PointerUp { x, y });
    ctrl.handle_event(UiEvent::ModifiersChanged(NONE));
}

fn drag(ctrl: &mut AppController, from: (f32, f32), to: (f32, f32), mods: Modifiers) {
    ctrl.handle_event(UiEvent::PointerDown {
        x: from.0,
        y: from.1,
        clicks: 1,
        mods,
    });
    for i in 1..=5 {
        let t = i as f32 / 5.0;
        ctrl.handle_event(UiEvent::PointerMove {
            x: from.0 + (to.0 - from.0) * t,
            y: from.1 + (to.1 - from.1) * t,
        });
    }
    ctrl.handle_event(UiEvent::PointerUp { x: to.0, y: to.1 });
    ctrl.handle_event(UiEvent::ModifiersChanged(NONE));
}

fn act(ctrl: &mut AppController, action: WidgetAction) {
    ctrl.dispatch_widget_action(action, 0.0, 0.0);
}

fn run(ctrl: &mut AppController, command: C) {
    act(ctrl, WidgetAction::Word(command));
}

fn change(ctrl: &mut AppController, change: Change) {
    act(ctrl, WidgetAction::Change(Box::new(change)));
}

/// A place in the upper part of the page, in inches from its corner.
fn on_page(ctrl: &AppController, x: f32, y: f32) -> (f32, f32) {
    let frame = build_word_ui_frame(ctrl);
    let gap = AppController::PAGE_GAP_PX;
    let top = frame.canvas_rect.y + gap;
    (frame.page_left_px + x * 96.0, top + y * 96.0)
}

/// Draws with the mouse; places in inches from the corner of the page.
fn draw(ctrl: &mut AppController, what: Drawing, from: (f32, f32), to: (f32, f32)) -> u32 {
    draw_with(ctrl, what, from, to, NONE)
}

fn draw_with(
    ctrl: &mut AppController,
    what: Drawing,
    from: (f32, f32),
    to: (f32, f32),
    mods: Modifiers,
) -> u32 {
    run(ctrl, C::Draw(what));
    let (from, to) = (on_page(ctrl, from.0, from.1), on_page(ctrl, to.0, to.1));
    drag(ctrl, from, to, mods);
    ctrl.selected_float.expect("the new object is selected")
}

fn float(ctrl: &AppController, id: u32) -> &FloatingObject {
    &ctrl.doc.floats[&id]
}

fn shape(ctrl: &AppController, id: u32) -> &Shape {
    float(ctrl, id).shape().expect("a shape")
}

fn placed(ctrl: &AppController, id: u32) -> RectTwip {
    let mut all = ctrl.layout.pages.iter().flat_map(|p| &p.floats);
    all.find(|f| f.float_id == id).expect("on a page").rect
}

fn middle(ctrl: &AppController, id: u32) -> (f32, f32) {
    let f = ctrl.object_frame(ObjectRef::Float(id), (0.0, 0.0)).unwrap();
    (f.cx, f.cy)
}

fn text_of(ctrl: &AppController, id: u32) -> Vec<String> {
    let blocks = shape(ctrl, id).blocks.iter();
    let ids = blocks.filter_map(|b| match b {
        kata_model::Block::Paragraph(id) => Some(*id),
        kata_model::Block::Table(_) => None,
    });
    ids.map(|p| ctrl.doc.paragraph(p).unwrap().plain_text())
        .collect()
}

fn body(ctrl: &AppController) -> String {
    let first = ctrl.doc.first_paragraph_id();
    ctrl.doc.paragraph(first).unwrap().plain_text()
}

fn round_trip(doc: &Document) -> Document {
    let back = kata_ooxml::read_docx_bytes(&kata_ooxml::write_docx_bytes(doc).unwrap()).unwrap();
    back.assert_invariants();
    back
}

fn near(a: Twip, b: i32) {
    assert!((a.0 - b).abs() <= 25, "{} is not about {b}", a.0);
}

const BOX: Drawing = Drawing::Shape("rect");

#[test]
fn a_shape_is_drawn_where_the_mouse_was_dragged() {
    let mut ctrl = app();
    let id = draw(&mut ctrl, Drawing::Shape("ellipse"), (2.0, 3.0), (4.0, 4.0));
    let r = placed(&ctrl, id);
    near(r.x, 2880);
    near(r.y, 4320);
    near(r.width, 2880);
    near(r.height, 1440);
    assert_eq!(ctrl.active_tab, RibbonTab::ShapeFormat);
    assert!(ctrl.drawing.is_none(), "one drag draws one shape");
    press(&mut ctrl, UiKey::Char('z'), CTRL);
    assert!(ctrl.doc.floats.is_empty(), "drawing is one step");

    // Backwards, with equal sides, by a plain click, and given up.
    let id = draw(&mut ctrl, BOX, (4.0, 4.0), (3.0, 3.5));
    near(placed(&ctrl, id).x, 3 * 1440);
    near(placed(&ctrl, id).y, 5040);
    let id = draw_with(&mut ctrl, BOX, (1.5, 5.0), (3.5, 5.7), SHIFT);
    let r = placed(&ctrl, id);
    assert_eq!(r.width, r.height);
    let id = draw(&mut ctrl, BOX, (5.0, 6.0), (5.0, 6.0));
    near(placed(&ctrl, id).width, 1440);
    let before = ctrl.doc.floats.len();
    run(&mut ctrl, C::Draw(BOX));
    press(&mut ctrl, UiKey::Escape, NONE);
    assert!(ctrl.drawing.is_none());
    let (a, b) = (on_page(&ctrl, 1.0, 8.0), on_page(&ctrl, 2.0, 8.5));
    drag(&mut ctrl, a, b, NONE);
    assert_eq!(ctrl.doc.floats.len(), before);
    ctrl.doc.assert_invariants();
}

#[test]
fn arrows_point_the_way_they_were_drawn() {
    let mut ctrl = app();
    let id = draw(&mut ctrl, Drawing::Shape("arrow"), (4.0, 5.0), (2.0, 3.0));
    let s = shape(&ctrl, id);
    assert!(s.transform.flip_h && s.transform.flip_v);
    let head = s.line.as_ref().unwrap().end.head;
    assert_ne!(head, kata_model::shape::ArrowHead::None);
    let back = round_trip(&ctrl.doc);
    let kept = back.floats.values().next().unwrap().shape().unwrap();
    assert_eq!((&kept.geometry, &kept.line), (&s.geometry, &s.line));
    assert_eq!(kept.transform, s.transform);
    let level = draw_with(
        &mut ctrl,
        Drawing::Shape("line"),
        (2.0, 6.0),
        (4.0, 6.2),
        SHIFT,
    );
    assert_eq!(float(&ctrl, level).height, Twip::ZERO);
}

#[test]
fn typing_writes_into_the_selected_shape() {
    let mut ctrl = app();
    let id = draw(&mut ctrl, BOX, (2.0, 3.0), (5.0, 5.0));
    type_text(&mut ctrl, "Inside");
    press(&mut ctrl, UiKey::Enter, NONE);
    type_text(&mut ctrl, "Second");
    assert_eq!(text_of(&ctrl, id), ["Inside", "Second"]);
    assert_eq!(body(&ctrl), "First paragraph of the page");
    assert_eq!(ctrl.selected_float, Some(id), "it stays selected");

    // A click on the text moves the cursor, elsewhere in the shape it does not write there.
    let line = |ctrl: &AppController| {
        let page = &ctrl.layout.pages[0];
        page.texts.iter().find(|t| t.float_id == id).unwrap().lines[0].clone()
    };
    let l = line(&ctrl);
    let text = &ctrl.layout.pages[0].texts[0];
    let (top, height) = l.text_span();
    let point = text.to_page(RectTwip::new(
        l.x + l.line.x_start + Twip(20),
        top + Twip(height.0 / 2),
        Twip(1),
        Twip(1),
    ));
    let at = on_page(&ctrl, point.x.0 as f32 / 1440.0, point.y.0 as f32 / 1440.0);
    click(&mut ctrl, at, 1, NONE);
    type_text(&mut ctrl, "X");
    assert_eq!(text_of(&ctrl, id)[0], "XInside");
    press(&mut ctrl, UiKey::Down, NONE);
    type_text(&mut ctrl, "Y");
    assert!(
        text_of(&ctrl, id)[1].contains('Y'),
        "Down goes to the next line"
    );

    // Escape goes to the shape, once more to the page. Delete then removes the shape only.
    press(&mut ctrl, UiKey::Escape, NONE);
    assert_eq!(ctrl.selected_float, Some(id));
    press(&mut ctrl, UiKey::Delete, NONE);
    assert!(ctrl.doc.floats.is_empty());
    assert_eq!(body(&ctrl), "First paragraph of the page");
    ctrl.doc.assert_invariants();
    press(&mut ctrl, UiKey::Char('z'), CTRL);
    assert_eq!(text_of(&ctrl, id).len(), 2);
    ctrl.doc.assert_invariants();
}

#[test]
fn text_boxes_take_text_where_they_are_clicked() {
    let mut ctrl = app();
    let what = Drawing::TextBox { vertical: false };
    let id = draw(&mut ctrl, what, (2.0, 3.0), (5.0, 5.0));
    type_text(&mut ctrl, "In the box");
    assert_eq!(text_of(&ctrl, id), ["In the box"]);
    let away = on_page(&ctrl, 1.5, 1.1);
    click(&mut ctrl, away, 1, NONE);
    assert_eq!(ctrl.selected_float, None);
    let inside = middle(&ctrl, id);
    click(&mut ctrl, inside, 1, NONE);
    type_text(&mut ctrl, "!");
    assert!(text_of(&ctrl, id)[0].contains('!'));
    // Select all stays in the box.
    press(&mut ctrl, UiKey::Char('a'), CTRL);
    type_text(&mut ctrl, "New");
    assert_eq!(text_of(&ctrl, id), ["New"]);
    assert_eq!(body(&ctrl), "First paragraph of the page");
    let turned = draw(
        &mut ctrl,
        Drawing::TextBox { vertical: true },
        (6.0, 3.0),
        (7.0, 5.0),
    );
    assert_eq!(shape(&ctrl, turned).text.turn, TextTurn::Right);
}

#[test]
fn several_objects_move_align_and_group_together() {
    let mut ctrl = app();
    let a = draw(&mut ctrl, BOX, (1.5, 3.0), (2.5, 4.0));
    let b = draw(&mut ctrl, BOX, (4.0, 4.5), (5.0, 5.0));
    let c = draw(&mut ctrl, BOX, (6.0, 6.0), (7.0, 7.0));
    let at = middle(&ctrl, a);
    click(&mut ctrl, at, 1, NONE);
    let at = middle(&ctrl, b);
    click(&mut ctrl, at, 1, SHIFT);
    assert_eq!(ctrl.selected_floats().len(), 2);

    // One undo step for all of them
    let before = (placed(&ctrl, a), placed(&ctrl, b), placed(&ctrl, c));
    let from = middle(&ctrl, a);
    drag(&mut ctrl, from, (from.0 + 48.0, from.1 + 96.0), NONE);
    near(placed(&ctrl, a).x, before.0.x.0 + 720);
    near(placed(&ctrl, b).y, before.1.y.0 + 1440);
    assert_eq!(placed(&ctrl, c), before.2);
    press(&mut ctrl, UiKey::Char('z'), CTRL);
    assert_eq!((placed(&ctrl, a), placed(&ctrl, b)), (before.0, before.1));

    run(&mut ctrl, C::SelectAllObjects);
    assert_eq!(ctrl.selected_floats().len(), 3);
    run(&mut ctrl, C::AlignObjects(Align::Left));
    assert_eq!(placed(&ctrl, a).x, placed(&ctrl, c).x);
    run(&mut ctrl, C::AlignObjects(Align::DistributeVertically));
    let gap = |x: RectTwip, y: RectTwip| y.y.0 - x.bottom().0;
    let (ra, rb, rc) = (placed(&ctrl, a), placed(&ctrl, b), placed(&ctrl, c));
    assert!((gap(ra, rb) - gap(rb, rc)).abs() <= 2);

    // A group is selected by a click on any of its members and moves as a whole.
    run(&mut ctrl, C::GroupObjects);
    let group = float(&ctrl, a).group.expect("grouped");
    assert_eq!(ctrl.selected_object(), Some(ObjectRef::Group(group)));
    press(&mut ctrl, UiKey::Escape, NONE);
    let at = middle(&ctrl, b);
    click(&mut ctrl, at, 1, NONE);
    assert_eq!(ctrl.selected_object(), Some(ObjectRef::Group(group)));
    let before = placed(&ctrl, a);
    let from = middle(&ctrl, b);
    drag(&mut ctrl, from, (from.0 + 96.0, from.1), NONE);
    near(placed(&ctrl, a).x, before.x.0 + 1440);
    // The second click goes to the object in the group.
    let at = middle(&ctrl, b);
    click(&mut ctrl, at, 1, NONE);
    assert_eq!(ctrl.selected_object(), Some(ObjectRef::Float(b)));

    let back = round_trip(&ctrl.doc);
    assert_eq!(back.floats.len(), 3);
    let groups: Vec<_> = back.floats.values().map(|f| f.group).collect();
    assert!(groups[0].is_some() && groups.iter().all(|g| *g == groups[0]));
    let mut shown = app();
    shown.replace_document(back);
    let rects: Vec<_> = shown.layout.pages[0]
        .floats
        .iter()
        .map(|f| f.rect)
        .collect();
    for (new, old) in rects.iter().zip([a, b, c]) {
        near(new.x, placed(&ctrl, old).x.0);
        near(new.y, placed(&ctrl, old).y.0);
    }

    let at = middle(&ctrl, a);
    click(&mut ctrl, at, 1, NONE);
    run(&mut ctrl, C::UngroupObjects);
    ctrl.doc.assert_invariants();
}

#[test]
fn layers_change_one_step_at_a_time() {
    let mut ctrl = app();
    let a = draw(&mut ctrl, BOX, (2.0, 3.0), (4.0, 5.0));
    let b = draw(&mut ctrl, BOX, (2.5, 3.5), (4.5, 5.5));
    let c = draw(&mut ctrl, BOX, (3.0, 4.0), (5.0, 6.0));
    let order = |ctrl: &AppController| {
        let floats = ctrl.layout.pages[0].floats.iter();
        floats.map(|f| f.float_id).collect::<Vec<_>>()
    };
    assert_eq!(order(&ctrl), [a, b, c]);
    run(&mut ctrl, C::Arrange(Order::Backward));
    assert_eq!(order(&ctrl), [a, c, b]);
    run(&mut ctrl, C::Arrange(Order::ToBack));
    assert_eq!(order(&ctrl), [c, a, b]);
    run(&mut ctrl, C::Arrange(Order::Forward));
    assert_eq!(order(&ctrl), [a, c, b]);
    run(&mut ctrl, C::Arrange(Order::ToFront));
    assert_eq!(order(&ctrl), [a, b, c]);
    run(&mut ctrl, C::Arrange(Order::BehindText));
    assert_eq!(float(&ctrl, c).wrap_mode, WrapMode::BehindText);
    let back = round_trip(&ctrl.doc);
    assert!(
        back.floats
            .values()
            .any(|f| f.wrap_mode == WrapMode::BehindText)
    );
}

#[test]
fn looks_change_as_one_step_and_are_saved() {
    let mut ctrl = app();
    let id = draw(
        &mut ctrl,
        Drawing::Shape("roundRect"),
        (2.0, 3.0),
        (5.0, 5.0),
    );
    type_text(&mut ctrl, "Look");
    press(&mut ctrl, UiKey::Escape, NONE);
    let old = shape(&ctrl, id).clone();
    change(&mut ctrl, Change::ShapeStyle(38));
    assert_ne!(shape(&ctrl, id).fill, old.fill);
    press(&mut ctrl, UiKey::Char('z'), CTRL);
    assert_eq!(shape(&ctrl, id), &old);

    for setting in Setting::LOOK {
        ctrl.set_setting(setting, 20.0);
        let shown = ctrl.setting(setting).unwrap();
        assert!((shown - 20.0).abs() < 0.11, "{}: {shown}", setting.name());
    }
    change(
        &mut ctrl,
        Change::Line(LineChange::Dash(kata_model::shape::Dash::DashDot)),
    );
    run(&mut ctrl, C::AnchorText(TextAnchor::Bottom));
    run(&mut ctrl, C::TurnText(TextTurn::Left));
    change(&mut ctrl, Change::Warp(Some("textWave1")));
    ctrl.set_setting(Setting::InsetLeft, 14.0);
    let kept = shape(&ctrl, id).clone();
    let back = round_trip(&ctrl.doc);
    let read = back.floats.values().next().unwrap().shape().unwrap();
    assert_eq!(read.fill, kept.fill);
    assert_eq!(read.line, kept.line);
    assert_eq!(read.effects, kept.effects);
    assert_eq!(read.text, kept.text);

    change(&mut ctrl, Change::Effect(EffectChange::Shadow(None)));
    assert!(shape(&ctrl, id).effects.shadow.is_none());
    change(&mut ctrl, Change::Geometry("star5"));
    assert_eq!(shape(&ctrl, id).geometry, Geometry::preset("star5"));
    change(&mut ctrl, Change::Line(LineChange::Color(None)));
    assert!(shape(&ctrl, id).line.is_none());
}

#[test]
fn a_yellow_handle_changes_the_form() {
    let mut ctrl = app();
    let id = draw(
        &mut ctrl,
        Drawing::Shape("rightArrow"),
        (2.0, 3.0),
        (5.0, 5.0),
    );
    let old = shape(&ctrl, id).geometry.clone();
    let frame = build_word_ui_frame(&ctrl);
    let hit = frame
        .hits
        .iter()
        .find(|h| matches!(h.action, WidgetAction::ShapeHandle { .. }));
    let r = hit.expect("a yellow handle").rect;
    let at = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    drag(&mut ctrl, at, (at.0 - 30.0, at.1 + 20.0), NONE);
    assert_ne!(shape(&ctrl, id).geometry, old);
    press(&mut ctrl, UiKey::Char('z'), CTRL);
    assert_eq!(shape(&ctrl, id).geometry, old);
}

#[test]
fn copied_shapes_bring_their_text() {
    let mut ctrl = app();
    let id = draw(&mut ctrl, BOX, (2.0, 3.0), (4.0, 4.0));
    type_text(&mut ctrl, "Copy me");
    press(&mut ctrl, UiKey::Escape, NONE);
    press(&mut ctrl, UiKey::Char('c'), CTRL);
    press(&mut ctrl, UiKey::Char('v'), CTRL);
    assert_eq!(ctrl.doc.floats.len(), 2);
    let new = ctrl.selected_float.unwrap();
    assert_ne!(new, id);
    assert_eq!(text_of(&ctrl, new), ["Copy me"]);
    ctrl.doc.assert_invariants();
    press(&mut ctrl, UiKey::Char('x'), CTRL);
    assert_eq!(ctrl.doc.floats.len(), 1);
    ctrl.doc.assert_invariants();
    press(&mut ctrl, UiKey::Char('x'), CTRL);
    assert_eq!(
        body(&ctrl),
        "First paragraph of the page",
        "nothing is selected now"
    );
    press(&mut ctrl, UiKey::Char('z'), CTRL);
    assert_eq!(ctrl.doc.floats.len(), 2);
}

#[test]
fn word_art_and_text_effects_are_saved() {
    let mut ctrl = app();
    change(&mut ctrl, Change::WordArt(4));
    let id = ctrl.selected_float.unwrap();
    type_text(&mut ctrl, "Party");
    assert_eq!(
        text_of(&ctrl, id),
        ["Party"],
        "typing replaces the sample text"
    );
    let runs = |doc: &Document| {
        let shape = doc.floats.values().next().unwrap().shape().unwrap();
        let kata_model::Block::Paragraph(p) = shape.blocks[0] else {
            panic!("a paragraph");
        };
        doc.paragraph(p).unwrap().runs[0].props.clone()
    };
    let art = runs(&ctrl.doc).effects.expect("keeps the look");
    assert!(matches!(art.fill, Some(Fill::Gradient(_))));
    let back = runs(&round_trip(&ctrl.doc)).effects.expect("saved");
    assert_eq!(back.effects, art.effects);
    assert!(matches!(back.fill, Some(Fill::Gradient(_))));

    // Effects also work on plain text of the page.
    press(&mut ctrl, UiKey::Escape, NONE);
    press(&mut ctrl, UiKey::Escape, NONE);
    assert_eq!(ctrl.selected_float, None);
    press(&mut ctrl, UiKey::Char('a'), CTRL);
    change(&mut ctrl, Change::TextStyle(10));
    let first = ctrl.doc.first_paragraph_id();
    let effects = |c: &AppController| {
        c.doc.paragraph(first).unwrap().runs[0]
            .props
            .effects
            .clone()
    };
    assert!(effects(&ctrl).is_some_and(|e| !e.is_none()));
    change(&mut ctrl, Change::ClearTextEffects);
    assert!(effects(&ctrl).is_none_or(|e| e.is_none()));
}

#[test]
fn shapes_drawn_on_a_canvas_belong_to_it() {
    let mut ctrl = app();
    let canvas = draw(&mut ctrl, Drawing::Canvas, (1.0, 3.0), (7.0, 6.0));
    let group = float(&ctrl, canvas).group.expect("a canvas is a group");
    let id = draw(&mut ctrl, BOX, (2.0, 4.0), (3.0, 5.0));
    assert_eq!(float(&ctrl, id).group, Some(group));
    near(placed(&ctrl, id).x, 2880);
    near(placed(&ctrl, id).y, 4 * 1440);
    let back = round_trip(&ctrl.doc);
    let canvases = back.floats.values().filter(|f| f.shape().unwrap().canvas);
    assert_eq!(canvases.count(), 1);
    // An empty canvas can still be drawn on after reopening.
    let mut ctrl = app();
    draw(&mut ctrl, Drawing::Canvas, (1.0, 3.0), (7.0, 6.0));
    let back = round_trip(&ctrl.doc);
    assert!(back.floats.values().next().unwrap().group.is_some());
}

fn photo() -> Vec<u8> {
    let image = image::RgbImage::from_fn(400, 300, |x, y| {
        if (150..250).contains(&x) && (100..200).contains(&y) {
            image::Rgb([200, (x % 256) as u8, 40])
        } else {
            image::Rgb([245, 245, 245])
        }
    });
    let mut out = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

fn with_picture() -> (AppController, ObjectRef) {
    let mut ctrl = app();
    assert!(ctrl.insert_picture_bytes(photo(), "photo.png"));
    let picture = ctrl.selected_object().or_else(|| {
        let para = ctrl.doc.first_paragraph_id();
        Some(ObjectRef::Inline { para, offset: 27 })
    });
    let picture = picture.unwrap();
    ctrl.select_object(picture);
    (ctrl, picture)
}

fn picture(
    ctrl: &AppController,
) -> (
    String,
    kata_model::ImageCrop,
    kata_model::shape::PictureFormat,
) {
    let first = ctrl.doc.first_paragraph_id();
    let runs = &ctrl.doc.paragraph(first).unwrap().runs;
    let found = runs.iter().find_map(|r| match &r.content {
        kata_model::InlineKind::InlineImage {
            media_id,
            crop,
            format,
            ..
        } => Some((media_id.clone(), *crop, (**format).clone())),
        _ => None,
    });
    found.expect("a picture in the text")
}

#[test]
fn picture_looks_change_and_can_be_reset() {
    let (mut ctrl, object) = with_picture();
    let original = picture(&ctrl);
    change(
        &mut ctrl,
        Change::Light {
            brightness: 200,
            contrast: -200,
        },
    );
    change(&mut ctrl, Change::Recolor(Recolor::Grayscale));
    change(&mut ctrl, Change::Opacity(650));
    change(&mut ctrl, Change::PictureStyle(3));
    change(&mut ctrl, Change::Geometry("ellipse"));
    change(&mut ctrl, Change::Saturation(2000));
    change(&mut ctrl, Change::Artistic(Some(ArtisticEffect::Blur)));
    let (media, _, format) = picture(&ctrl);
    assert_ne!(media, original.0);
    let source = format.look.source.clone().expect("remembers the original");
    assert_eq!(
        (source.media_id.as_str(), source.saturation),
        (original.0.as_str(), 2000)
    );
    assert_eq!(format.geometry, Geometry::preset("ellipse"));

    let mut ctrl2 = app();
    ctrl2.doc = round_trip(&ctrl.doc);
    let (_, _, read) = picture(&ctrl2);
    assert_eq!(
        read.look.source.map(|s| (s.saturation, s.effect)),
        Some((2000, source.effect))
    );
    assert_eq!(
        (read.geometry, read.effects),
        (format.geometry, format.effects)
    );
    assert_eq!(
        (read.look.opacity, read.look.recolor),
        (650, Recolor::Grayscale)
    );

    ctrl.select_object(object);
    run(&mut ctrl, C::ResetPictureLook);
    assert_eq!(picture(&ctrl), original);
    press(&mut ctrl, UiKey::Char('z'), CTRL);
    assert_eq!(picture(&ctrl).2.look.opacity, 650);
}

#[test]
fn removing_the_background_keeps_the_middle() {
    let (mut ctrl, _) = with_picture();
    let original = picture(&ctrl).0;
    run(&mut ctrl, C::RemoveBackground);
    assert_eq!(picture(&ctrl).0, original, "not before it is kept");
    assert!(has_button(&ctrl, "Mark Areas to Remove"));
    run(&mut ctrl, C::Background(BackgroundCommand::Keep));
    let bytes = &ctrl.doc.media[&picture(&ctrl).0];
    let image = image::load_from_memory(bytes).unwrap().to_rgba8();
    assert_eq!(image.get_pixel(3, 3)[3], 0, "the white around it is gone");
    assert_eq!(image.get_pixel(200, 150)[3], 255);
    run(&mut ctrl, C::RemoveBackground);
    run(&mut ctrl, C::Background(BackgroundCommand::Discard));
    assert_eq!(picture(&ctrl).0, original, "all of it is back");
}

fn has_button(ctrl: &AppController, label: &str) -> bool {
    let frame = build_word_ui_frame(ctrl);
    let text = |c: &kata_render::UiDrawCmd| match c {
        kata_render::UiDrawCmd::Text { text, .. } => Some(text.clone()),
        _ => None,
    };
    let all: Vec<String> = frame.front.iter().filter_map(text).collect();
    label.split(' ').all(|w| all.iter().any(|t| t.contains(w)))
}

#[test]
fn lines_say_what_belongs_to_the_background() {
    let (mut ctrl, object) = with_picture();
    let steps = ctrl.doc.undo_stack.undo.len();
    run(&mut ctrl, C::RemoveBackground);
    run(&mut ctrl, C::Background(BackgroundCommand::MarkRemove));
    let f = ctrl.object_frame(object, (0.0, 0.0)).unwrap();
    // The middle belongs to the subject until a line says otherwise.
    let from = (f.cx - f.w * 0.1, f.cy);
    drag(&mut ctrl, from, (f.cx + f.w * 0.1, f.cy), NONE);
    run(&mut ctrl, C::Background(BackgroundCommand::MarkKeep));
    let from = (f.cx - f.w * 0.48, f.cy - f.h * 0.48);
    drag(&mut ctrl, from, (f.cx - f.w * 0.4, f.cy - f.h * 0.48), NONE);
    drag(&mut ctrl, from, (f.cx - f.w * 0.4, f.cy - f.h * 0.40), NONE);
    assert_eq!(ctrl.background.as_ref().map(|t| t.marks.len()), Some(3));
    press(&mut ctrl, UiKey::Char('z'), CTRL);
    assert_eq!(ctrl.background.as_ref().map(|t| t.marks.len()), Some(2));
    assert_eq!(ctrl.doc.undo_stack.undo.len(), steps);

    press(&mut ctrl, UiKey::Enter, NONE);
    assert!(ctrl.background.is_none());
    assert_eq!(ctrl.doc.undo_stack.undo.len(), steps + 1);
    let (media, _, format) = picture(&ctrl);
    let image = image::load_from_memory(&ctrl.doc.media[&media]).unwrap();
    let image = image.to_rgba8();
    let (w, h) = image.dimensions();
    assert_eq!(image.get_pixel(w / 2, h / 2)[3], 0, "the middle is gone");
    assert_eq!(image.get_pixel(w / 20, h / 50)[3], 255, "the corner stays");
    let marks = format.look.source.map(|s| s.marks).unwrap_or_default();
    assert_eq!(marks.len(), 2);

    // The lines are in the file, and can be changed later.
    let mut again = app();
    again.doc = round_trip(&ctrl.doc);
    assert_eq!(picture(&again).2.look.source.map(|s| s.marks), Some(marks));
    ctrl.select_object(object);
    run(&mut ctrl, C::RemoveBackground);
    assert_eq!(ctrl.background.as_ref().map(|t| t.marks.len()), Some(2));
    press(&mut ctrl, UiKey::Escape, NONE);
    assert_eq!(picture(&ctrl).0, media, "Escape changes nothing");
}

#[test]
fn a_click_next_to_the_picture_keeps_the_background_changes() {
    let (mut ctrl, object) = with_picture();
    let original = picture(&ctrl).0;
    run(&mut ctrl, C::RemoveBackground);
    let f = ctrl.object_frame(object, (0.0, 0.0)).unwrap();
    let at = (f.cx, f.cy + f.h * 0.5 + 60.0);
    drag(&mut ctrl, at, at, NONE);
    assert!(ctrl.background.is_none());
    ctrl.select_object(object);
    assert_ne!(picture(&ctrl).0, original);
}

#[test]
fn cropping_by_dragging_keeps_the_scale() {
    let (mut ctrl, object) = with_picture();
    let before = ctrl.object_state(object).unwrap();
    run(&mut ctrl, C::CropTool);
    let frame = build_word_ui_frame(&ctrl);
    let hits = frame
        .hits
        .iter()
        .filter(|h| matches!(h.action, WidgetAction::ObjectCrop { .. }));
    // The mark in the middle of the right edge
    let edge = hits
        .max_by(|a, b| a.rect.x.total_cmp(&b.rect.x))
        .expect("crop marks")
        .rect;
    let f = ctrl.object_frame(object, (0.0, 0.0)).unwrap();
    let from = (edge.x + edge.w / 2.0, f.cy);
    drag(&mut ctrl, from, (from.0 - f.w / 4.0, from.1), NONE);
    let after = ctrl.object_state(object).unwrap();
    let crop = picture(&ctrl).1;
    assert!(
        (i32::from(crop.right_permille) - 250).abs() < 12,
        "{crop:?}"
    );
    assert!((after.width.0 - before.width.0 * 3 / 4).abs() < 40);
    assert_eq!(after.height, before.height);
    press(&mut ctrl, UiKey::Enter, NONE);
    assert!(!ctrl.cropping);

    // Compressing throws away what cannot be seen.
    change(
        &mut ctrl,
        Change::Compress {
            ppi: 96,
            all: false,
        },
    );
    let (media, crop, _) = picture(&ctrl);
    assert_eq!(crop, kata_model::ImageCrop::default());
    let image = image::load_from_memory(&ctrl.doc.media[&media]).unwrap();
    assert!((image.width() as i32 - 300).abs() < 6, "{}", image.width());
}

#[test]
fn linked_text_boxes_share_their_text() {
    let mut ctrl = app();
    let what = Drawing::TextBox { vertical: false };
    let a = draw(&mut ctrl, what, (1.5, 3.0), (3.5, 3.6));
    for word in 0..60 {
        type_text(&mut ctrl, &format!("word{word} "));
    }
    let b = draw(&mut ctrl, what, (4.0, 3.0), (6.0, 6.0));
    ctrl.select_object(ObjectRef::Float(a));
    run(&mut ctrl, C::LinkTextBox);
    assert_eq!(shape(&ctrl, a).next, Some(b));
    let lines = |ctrl: &AppController, id| {
        let texts = ctrl.layout.pages[0].texts.iter();
        texts
            .filter(|t| t.float_id == id)
            .map(|t| t.lines.len())
            .sum::<usize>()
    };
    assert!(
        lines(&ctrl, b) > 2,
        "the rest of the text is in the second box"
    );
    let back = round_trip(&ctrl.doc);
    assert_eq!(
        back.floats
            .values()
            .filter(|f| f.shape().unwrap().next.is_some())
            .count(),
        1
    );
    run(&mut ctrl, C::BreakLink);
    assert_eq!(shape(&ctrl, a).next, None);
}

#[test]
fn the_selection_pane_lists_hides_and_renames() {
    let mut ctrl = app();
    let a = draw(&mut ctrl, BOX, (2.0, 3.0), (3.0, 4.0));
    let b = draw(&mut ctrl, Drawing::Shape("star5"), (4.0, 3.0), (5.0, 4.0));
    run(&mut ctrl, C::SelectionPane);
    let frame = build_word_ui_frame(&ctrl);
    let listed: Vec<_> = frame
        .hits
        .iter()
        .filter_map(|h| match h.action {
            WidgetAction::PaneSelect(id) => Some(id),
            _ => None,
        })
        .collect();
    assert_eq!(listed, [b, a], "the topmost first");
    act(&mut ctrl, WidgetAction::PaneSelect(a));
    assert_eq!(ctrl.selected_float, Some(a));
    ctrl.answer_word_prompt(Prompt::ObjectName, "Frame");
    assert_eq!(ctrl.object_name(a), "Frame");
    act(&mut ctrl, WidgetAction::PaneToggle(a));
    let shown = |c: &AppController| c.layout.pages[0].floats.iter().any(|f| f.float_id == a);
    assert!(!shown(&ctrl));
    let back = round_trip(&ctrl.doc);
    assert!(back.floats.values().any(|f| f.hidden && f.name == "Frame"));
    run(&mut ctrl, C::HideAll(false));
    assert!(shown(&ctrl));
}

#[test]
fn every_gallery_opens_draws_and_scrolls_to_its_end() {
    use Gallery as G;
    let shapes = [
        G::Shapes,
        G::Screenshot,
        G::ChangeShape,
        G::Icons,
        G::WordArt,
        G::ShapeStyles,
        G::Fill,
        G::Outline,
        G::Effects,
        G::TextFill,
        G::TextOutline,
        G::TextEffects,
        G::Transform,
        G::Position,
        G::Wrap,
        G::Arrange,
        G::Turn,
        G::TextDirection,
        G::AlignText,
        G::Align,
    ];
    let pictures = [
        G::PictureStyles,
        G::CropToShape,
        G::Corrections,
        G::PictureColor,
        G::Artistic,
        G::Transparency,
        G::Compress,
        G::Outline,
        G::Effects,
    ];
    let mut with_shape = app();
    draw(&mut with_shape, BOX, (2.0, 3.0), (4.0, 4.0));
    let (with_photo, _) = with_picture();
    for (mut ctrl, galleries) in [
        (Box::new(with_shape), &shapes[..]),
        (Box::new(with_photo), &pictures[..]),
    ] {
        ctrl.handle_event(UiEvent::Resize {
            width: 1200,
            height: 700,
        });
        for gallery in galleries {
            run(&mut ctrl, C::Gallery(*gallery));
            assert_eq!(ctrl.active_popover, Some(ActivePopover::Gallery(*gallery)));
            let entries = |ctrl: &AppController| {
                let frame = build_word_ui_frame(ctrl);
                let menu = frame
                    .hits
                    .iter()
                    .rposition(|h| matches!(h.action, WidgetAction::Noop) && h.rect.w > 150.0);
                let hits = frame.hits[menu.unwrap() + 1..].to_vec();
                for h in &hits {
                    assert!(
                        h.rect.y + h.rect.h <= 700.0,
                        "{gallery:?} leaves the window"
                    );
                }
                hits.into_iter().map(|h| h.action).collect::<Vec<_>>()
            };
            let first = entries(&ctrl);
            assert!(first.len() > 1, "{gallery:?}");
            let list = ctrl.popup_list().expect("can be scrolled");
            if list.total > list.shown {
                ctrl.handle_event(UiEvent::Scroll { delta_y: -9000.0 });
                assert_ne!(entries(&ctrl), first, "{gallery:?} does not scroll");
            }
            press(&mut ctrl, UiKey::Escape, NONE);
            assert_eq!(ctrl.active_popover, None);
        }
    }
}

#[test]
fn every_shape_and_icon_can_be_inserted_and_saved() {
    let mut ctrl = app();
    for name in kata_layout::geometry::preset_names() {
        ctrl.drawing = Some(Drawing::Shape(name));
        let (from, to) = (on_page(&ctrl, 2.0, 3.0), on_page(&ctrl, 4.0, 4.0));
        drag(&mut ctrl, from, to, NONE);
        press(&mut ctrl, UiKey::Escape, NONE);
    }
    change(&mut ctrl, Change::Icon("Star"));
    let back = round_trip(&ctrl.doc);
    assert_eq!(back.floats.len(), ctrl.doc.floats.len());
    let custom = back.floats.values().last().unwrap().shape().unwrap();
    assert!(matches!(custom.geometry, Geometry::Custom(_)));
    for (a, b) in ctrl.doc.floats.values().zip(back.floats.values()).take(150) {
        assert_eq!(a.shape().unwrap().geometry, b.shape().unwrap().geometry);
    }
}

#[test]
fn a_position_on_the_page_wraps_text_around() {
    let mut ctrl = app();
    let id = draw(&mut ctrl, BOX, (2.0, 3.0), (3.0, 4.0));
    change(&mut ctrl, Change::Position { column: 2, row: 2 });
    let (r, page) = (placed(&ctrl, id), ctrl.layout.pages[0].body_rect);
    near(r.right(), page.right().0);
    near(r.bottom(), page.bottom().0);
    assert_eq!(float(&ctrl, id).wrap_mode, WrapMode::Square);
    let (mut ctrl, _) = with_picture();
    change(&mut ctrl, Change::Position { column: 1, row: 0 });
    let id = ctrl.selected_float.expect("floats now");
    near(placed(&ctrl, id).y, ctrl.layout.pages[0].body_rect.y.0);
}

#[test]
fn new_word_art_keeps_its_own_colors() {
    let mut ctrl = app();
    draw(&mut ctrl, BOX, (2.0, 3.0), (4.0, 4.0));
    // The white text of this style is for the next letters typed here only.
    change(&mut ctrl, Change::ShapeStyle(8));
    press(&mut ctrl, UiKey::Escape, NONE);
    press(&mut ctrl, UiKey::Escape, NONE);
    change(&mut ctrl, Change::WordArt(4));
    let runs = |c: &AppController| {
        let para = c.doc.selection.head.paragraph;
        c.doc.paragraph(para).unwrap().runs[0].props.clone()
    };
    let before = runs(&ctrl);
    type_text(&mut ctrl, "Gold");
    assert_eq!(runs(&ctrl), before);
}

fn form(ctrl: &mut AppController, action: kata_ui::form::FormAction) {
    ctrl.dispatch_widget_action(WidgetAction::Form(Box::new(action)), 0.0, 0.0);
}

/// A rectangle that is selected.
fn with_shape() -> (AppController, u32) {
    let mut ctrl = app();
    let id = draw(&mut ctrl, BOX, (2.0, 3.0), (4.0, 4.5));
    (ctrl, id)
}

#[test]
fn gradient_stops_can_be_added_moved_and_removed() {
    use kata_ui::form::FormAction as F;
    use kata_ui::forms::FormKind;
    let (mut ctrl, id) = with_shape();
    let before = shape(&ctrl, id).fill.clone();
    run(&mut ctrl, C::Form(FormKind::GradientFill));
    form(&mut ctrl, F::Press("add"));
    let color = kata_model::ColorValue::Rgb(kata_primitives::Color::rgb(250, 10, 10));
    form(&mut ctrl, F::Color("color", Some(color.clone())));
    form(&mut ctrl, F::Step("position", 1));
    form(&mut ctrl, F::Ok);
    let Fill::Gradient(gradient) = shape(&ctrl, id).fill.clone() else {
        panic!("a gradient");
    };
    let places: Vec<u16> = gradient.stops.iter().map(|s| s.at).collect();
    assert_eq!(places, [0, 550, 1000]);
    assert_eq!(gradient.stops[1].tone.color, color);

    let again = round_trip(&ctrl.doc);
    let kept = again.floats.values().find_map(|f| f.shape()).unwrap();
    assert_eq!(kept.fill, Fill::Gradient(gradient));

    run(&mut ctrl, C::Form(FormKind::GradientFill));
    form(&mut ctrl, F::Choose("stops", 1));
    form(&mut ctrl, F::Press("remove"));
    form(&mut ctrl, F::Press("remove"));
    form(&mut ctrl, F::Choose("kind", 1));
    form(&mut ctrl, F::Ok);
    let Fill::Gradient(gradient) = shape(&ctrl, id).fill.clone() else {
        panic!("a gradient");
    };
    assert_eq!(gradient.stops.len(), 2, "two have to stay");
    assert_eq!(gradient.kind, kata_model::shape::GradientKind::Radial);
    press(&mut ctrl, UiKey::Char('z'), CTRL);
    press(&mut ctrl, UiKey::Char('z'), CTRL);
    assert_eq!(shape(&ctrl, id).fill.clone(), before);
}

#[test]
fn shapes_and_pictures_turn_in_space() {
    use kata_layout::DrawCommand;
    use kata_ui::form::FormAction as F;
    use kata_ui::forms::FormKind;
    let commands = |ctrl: &AppController| ctrl.layout.pages[0].display_list.commands.clone();
    let is_matrix = |c: &DrawCommand| matches!(c, DrawCommand::PushMatrix(_));
    let (mut ctrl, id) = with_shape();
    type_text(&mut ctrl, "On the box");
    press(&mut ctrl, UiKey::Escape, NONE);
    change(
        &mut ctrl,
        Change::Effect(EffectChange::Rotation(Some("isometricLeftDown"))),
    );
    assert_eq!(commands(&ctrl).iter().filter(|c| is_matrix(c)).count(), 1);
    change(
        &mut ctrl,
        Change::Effect(EffectChange::Bevel(Some(
            kata_model::shape::BevelKind::Circle,
        ))),
    );
    run(&mut ctrl, C::Form(FormKind::ThreeD));
    form(&mut ctrl, F::Step("depth", 10));
    form(&mut ctrl, F::Step("turn_x", 1));
    assert_eq!(ctrl.form.as_ref().unwrap().chosen("view"), Some(0));
    form(&mut ctrl, F::Ok);
    let solid = shape(&ctrl, id).effects.solid.clone().expect("in space");
    assert_eq!(solid.turn[0], 50 * 60_000);
    assert!(solid.depth.0 > 0 && solid.bevel.is_some());
    let again = round_trip(&ctrl.doc);
    let kept = again.floats.values().find_map(|f| f.shape()).unwrap();
    assert_eq!(kept.effects.solid.as_ref(), Some(&solid));

    change(&mut ctrl, Change::Effect(EffectChange::Solid(None)));
    assert!(!commands(&ctrl).iter().any(is_matrix));

    let (mut ctrl, _) = with_picture();
    change(
        &mut ctrl,
        Change::Effect(EffectChange::Rotation(Some("perspectiveRelaxed"))),
    );
    let all = commands(&ctrl);
    let pushed = all.iter().filter(|c| is_matrix(c)).count();
    let popped = all.iter().filter(|c| **c == DrawCommand::PopTransform);
    assert!(pushed > 20 && popped.count() == pushed);
    let again = round_trip(&ctrl.doc);
    let mut ctrl = app();
    ctrl.doc = again;
    let camera = picture(&ctrl).2.effects.solid.map(|s| s.camera);
    assert_eq!(camera.as_deref(), Some("perspectiveRelaxed"));
}
