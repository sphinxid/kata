//! End-to-end picture editing through real pointer and keyboard events.
use std::io::Cursor;
use std::path::Path;

use kata_model::{DocOp, DocPos, Document, InlineKind, Selection, WrapMode};
use kata_primitives::Twip;
use kata_render::{CpuPageRenderer, save_rgba_png};
use kata_ui::object_geometry::{ObjectState, ScreenFrame};
use kata_ui::widgets::{InlineModalKind, WidgetAction};
use kata_ui::{
    AppController, Modifiers, ObjectRef, ResizeHandle, RibbonCommand, RibbonTab, UiEvent, UiKey,
};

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
const ALT: Modifiers = Modifiers { alt: true, ..NONE };

/// Colourful asymmetric picture so rotation and mirroring are visible in screenshots.
fn photo(w: u32, h: u32, format: image::ImageFormat) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |x, y| {
        if x < w / 4 && y < h / 4 {
            image::Rgb([230, 60, 40])
        } else {
            image::Rgb([40, (90 + 120 * x / w) as u8, (120 + 110 * y / h) as u8])
        }
    });
    let mut out = Vec::new();
    img.write_to(&mut Cursor::new(&mut out), format).unwrap();
    out
}

fn png(w: u32, h: u32) -> Vec<u8> {
    photo(w, h, image::ImageFormat::Png)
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

/// "Before " + 288x192 px picture (3 x 2 in) + " after"
fn with_picture() -> (AppController, ObjectRef) {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.handle_event(UiEvent::Resize {
        width: 1280,
        height: 900,
    });
    type_text(&mut ctrl, "Before ");
    assert!(ctrl.insert_picture_bytes(png(288, 192), "photo.png"));
    type_text(&mut ctrl, " after");
    let para = ctrl.doc.first_paragraph_id();
    (ctrl, ObjectRef::Inline { para, offset: 7 })
}

fn state(ctrl: &AppController, object: ObjectRef) -> ObjectState {
    ctrl.object_state(object).expect("object exists")
}

fn frame(ctrl: &AppController, object: ObjectRef) -> ScreenFrame {
    ctrl.object_frame(object, (0.0, 0.0)).expect("on a page")
}

fn down(ctrl: &mut AppController, (x, y): (f32, f32), mods: Modifiers) {
    ctrl.handle_event(UiEvent::PointerDown {
        x,
        y,
        clicks: 1,
        mods,
    });
}

/// Presses, moves in several steps like a real mouse, and releases.
fn drag(ctrl: &mut AppController, from: (f32, f32), to: (f32, f32), mods: Modifiers) {
    down(ctrl, from, mods);
    for i in 1..=5 {
        let t = i as f32 / 5.0;
        ctrl.handle_event(UiEvent::PointerMove {
            x: from.0 + (to.0 - from.0) * t,
            y: from.1 + (to.1 - from.1) * t,
        });
    }
    ctrl.handle_event(UiEvent::PointerUp { x: to.0, y: to.1 });
}

fn select(ctrl: &mut AppController, object: ObjectRef) -> ScreenFrame {
    let f = frame(ctrl, object);
    drag(ctrl, (f.cx, f.cy), (f.cx, f.cy), NONE);
    assert_eq!(ctrl.selected_object(), Some(object));
    frame(ctrl, object)
}

fn handle_pos(f: &ScreenFrame, wanted: ResizeHandle) -> (f32, f32) {
    f.handles().find(|(h, _)| *h == wanted).unwrap().1
}

fn turn_handle(ctrl: &AppController, f: &ScreenFrame) -> (f32, f32) {
    let top = kata_ui::widgets::build_word_ui_frame(ctrl).canvas_rect.y;
    f.rotate_handle(top).0
}

fn undo(ctrl: &mut AppController) {
    press(ctrl, UiKey::Char('z'), CTRL);
}

fn screenshot(ctrl: &AppController, name: &str) {
    if let Ok(dir) = std::env::var("KATA_DUMP_UI_SCREENSHOTS") {
        let img = ctrl.render_frame_rgba(&mut CpuPageRenderer::new());
        save_rgba_png(&img, &Path::new(&dir).join(name)).unwrap();
    }
}

fn round_trip(doc: &Document) -> Document {
    let back = kata_ooxml::read_docx_bytes(&kata_ooxml::write_docx_bytes(doc).unwrap()).unwrap();
    back.assert_invariants();
    back
}

#[test]
fn corner_drag_resizes_in_proportion_as_one_undo_step() {
    let (mut ctrl, pic) = with_picture();
    let start = state(&ctrl, pic);
    assert_eq!((start.width, start.height), (Twip(4320), Twip(2880)));

    let f = select(&mut ctrl, pic);
    assert_eq!(ctrl.active_tab, RibbonTab::PictureFormat);
    screenshot(&ctrl, "pic_1_selected.png");
    let history = ctrl.doc.undo_stack.undo.len();
    let from = handle_pos(&f, ResizeHandle::SouthEast);
    drag(&mut ctrl, from, (from.0 + 96.0, from.1 + 64.0), NONE);

    let big = state(&ctrl, pic);
    assert_eq!((big.width, big.height), (Twip(5760), Twip(3840)));
    assert_eq!(ctrl.doc.undo_stack.undo.len(), history + 1);
    assert_eq!(ctrl.selected_object(), Some(pic), "stays selected");

    undo(&mut ctrl);
    assert_eq!(state(&ctrl, pic), start);
    press(&mut ctrl, UiKey::Char('y'), CTRL);
    assert_eq!(state(&ctrl, pic), big);
}

#[test]
fn side_drag_stretches_and_ctrl_grows_both_ways() {
    let (mut ctrl, pic) = with_picture();
    let f = select(&mut ctrl, pic);
    let from = handle_pos(&f, ResizeHandle::East);
    drag(&mut ctrl, from, (from.0 + 48.0, from.1 + 30.0), NONE);
    let wide = state(&ctrl, pic);
    assert_eq!((wide.width, wide.height), (Twip(5040), Twip(2880)));

    undo(&mut ctrl);
    drag(&mut ctrl, from, (from.0 + 48.0, from.1), CTRL);
    assert_eq!(state(&ctrl, pic).width, Twip(5760));
}

#[test]
fn rotation_handle_turns_snaps_and_survives_saving() {
    let (mut ctrl, pic) = with_picture();
    let f = select(&mut ctrl, pic);
    let top = turn_handle(&ctrl, &f);
    // A quarter turn, deliberately 4 degrees short: Shift snaps it to 90.
    let r = top.1 - f.cy;
    let goal = 86.0_f32.to_radians();
    let to = (f.cx - r * goal.sin(), f.cy + r * goal.cos());
    drag(&mut ctrl, top, to, SHIFT);
    assert_eq!(state(&ctrl, pic).transform.degrees(), 90.0);
    screenshot(&ctrl, "pic_2_rotated_90.png");

    undo(&mut ctrl);
    drag(&mut ctrl, top, to, NONE);
    let free = state(&ctrl, pic).transform.degrees();
    assert!((free - 86.0).abs() < 0.5, "free rotation gave {free}");

    // Resizing a turned picture follows its own axes.
    ctrl.set_selected_object_rotation(30.0);
    screenshot(&ctrl, "pic_3_rotated_30.png");
    let f = frame(&ctrl, pic);
    let from = handle_pos(&f, ResizeHandle::East);
    let (dx, dy) = (
        60.0 * 30_f32.to_radians().cos(),
        60.0 * 30_f32.to_radians().sin(),
    );
    drag(&mut ctrl, from, (from.0 + dx, from.1 + dy), NONE);
    let s = state(&ctrl, pic);
    assert!(
        (s.width.0 - 5220).abs() <= 2 && s.height == Twip(2880),
        "{s:?}"
    );

    if let Ok(dir) = std::env::var("KATA_DUMP_DOCX") {
        let bytes = kata_ooxml::write_docx_bytes(&ctrl.doc).unwrap();
        std::fs::write(format!("{dir}/rotated_picture.docx"), bytes).unwrap();
    }
    let back = round_trip(&ctrl.doc);
    let runs = |d: &Document| d.paragraph(d.first_paragraph_id()).unwrap().runs.clone();
    assert_eq!(runs(&back), runs(&ctrl.doc));
}

#[test]
fn clicks_and_cancelled_drags_change_nothing() {
    let (mut ctrl, pic) = with_picture();
    let start = state(&ctrl, pic);
    let history = ctrl.doc.undo_stack.undo.len();
    ctrl.dirty_since_save = false;

    let f = select(&mut ctrl, pic);
    let corner = handle_pos(&f, ResizeHandle::NorthWest);
    drag(&mut ctrl, corner, (corner.0 + 1.0, corner.1 + 1.0), NONE);

    down(&mut ctrl, corner, NONE);
    ctrl.handle_event(UiEvent::PointerMove { x: 5.0, y: 5.0 });
    assert_ne!(state(&ctrl, pic), start, "live preview");
    press(&mut ctrl, UiKey::Escape, NONE);
    ctrl.handle_event(UiEvent::PointerUp { x: 5.0, y: 5.0 });

    assert_eq!(state(&ctrl, pic), start);
    assert_eq!(ctrl.doc.undo_stack.undo.len(), history);
    assert!(!ctrl.dirty_since_save);
    press(&mut ctrl, UiKey::Escape, NONE);
    assert_eq!(ctrl.selected_object(), None);
    assert_eq!(ctrl.active_tab, RibbonTab::Home);
}

#[test]
fn keyboard_ribbon_and_typed_values() {
    let (mut ctrl, pic) = with_picture();
    select(&mut ctrl, pic);
    press(&mut ctrl, UiKey::Right, ALT);
    assert_eq!(state(&ctrl, pic).transform.degrees(), 15.0);

    let mut type_value = |kind, text: &str| {
        ctrl.dispatch_widget_action(WidgetAction::OpenInlineModal(kind), 0.0, 0.0);
        ctrl.inline_modal_text = text.into();
        ctrl.dispatch_widget_action(WidgetAction::SubmitInlineModal, 0.0, 0.0);
        ctrl.object_state(pic).unwrap()
    };
    assert_eq!(
        type_value(InlineModalKind::ObjectRotation, "-90")
            .transform
            .degrees(),
        270.0
    );
    let s = type_value(InlineModalKind::ObjectWidth, "1,5 in");
    assert_eq!((s.width, s.height), (Twip(2160), Twip(1440)));
    assert_eq!(type_value(InlineModalKind::ObjectHeight, "banana"), s);

    ctrl.dispatch_widget_action(WidgetAction::ObjectReset, 0.0, 0.0);
    let s = state(&ctrl, pic);
    assert_eq!(
        (s.width, s.height, s.transform.degrees()),
        (Twip(4320), Twip(2880), 0.0)
    );

    // Mirroring works along the page, also when the picture is turned.
    ctrl.set_selected_object_rotation(30.0);
    ctrl.dispatch_widget_action(WidgetAction::ObjectFlip { horizontal: true }, 0.0, 0.0);
    let t = state(&ctrl, pic).transform;
    assert_eq!((t.degrees(), t.flip_h, t.flip_v), (330.0, true, false));

    press(&mut ctrl, UiKey::Delete, NONE);
    let para = ctrl.doc.first_paragraph_id();
    assert_eq!(
        ctrl.doc.paragraph(para).unwrap().plain_text(),
        "Before  after"
    );
}

#[test]
fn floating_pictures_move_resize_rotate_and_go_back_inline() {
    let (mut ctrl, pic) = with_picture();
    select(&mut ctrl, pic);
    let before = frame(&ctrl, pic);
    ctrl.dispatch_widget_action(
        WidgetAction::ObjectSetWrap(Some(WrapMode::Square)),
        0.0,
        0.0,
    );
    let float = ctrl.selected_object().unwrap();
    assert!(matches!(float, ObjectRef::Float(_)));
    let f = frame(&ctrl, float);
    assert!(
        (f.cx - before.cx).abs() < 2.0 && (f.cy - before.cy).abs() < 2.0,
        "jumped"
    );

    let start = state(&ctrl, float);
    drag(&mut ctrl, (f.cx, f.cy), (f.cx + 96.0, f.cy + 48.0), NONE);
    let moved = state(&ctrl, float);
    assert_eq!((moved.x.0 - start.x.0, moved.y.0 - start.y.0), (1440, 720));

    // Dragging the top-left corner keeps the bottom-right corner in place.
    let f = frame(&ctrl, float);
    let from = handle_pos(&f, ResizeHandle::NorthWest);
    drag(&mut ctrl, from, (from.0 + 30.0, from.1 + 20.0), NONE);
    let small = state(&ctrl, float);
    assert!(small.width < moved.width);
    assert!((small.x.0 + small.width.0 - moved.x.0 - moved.width.0).abs() <= 1);
    assert!((small.y.0 + small.height.0 - moved.y.0 - moved.height.0).abs() <= 1);

    // It cannot be lost outside the page.
    let f = frame(&ctrl, float);
    drag(&mut ctrl, (f.cx, f.cy), (-5000.0, -5000.0), NONE);
    let [bx, by, ..] = frame(&ctrl, float).bounds();
    let page = frame(&ctrl, float).page;
    assert!(bx >= page[0] - 1.0 && by >= page[1] - 1.0);
    undo(&mut ctrl);

    ctrl.rotate_selected_object(20.0);
    screenshot(&ctrl, "pic_4_float_rotated.png");
    let back = round_trip(&ctrl.doc);
    let geometry = |d: &Document| {
        let fl = d.floats.values().next().unwrap();
        (
            fl.x_offset,
            fl.y_offset,
            fl.width,
            fl.height,
            fl.transform(),
        )
    };
    assert_eq!(geometry(&back), geometry(&ctrl.doc));

    ctrl.dispatch_widget_action(WidgetAction::ObjectSetWrap(None), 0.0, 0.0);
    assert!(ctrl.doc.floats.is_empty());
    assert!(matches!(
        ctrl.selected_object(),
        Some(ObjectRef::Inline { .. })
    ));
    assert_eq!(
        state(&ctrl, ctrl.selected_object().unwrap())
            .transform
            .degrees(),
        20.0
    );

    for _ in 0..20 {
        undo(&mut ctrl);
    }
    assert!(
        ctrl.doc.media.is_empty(),
        "undoing the insert removes the picture data"
    );
    ctrl.doc.assert_invariants();
}

#[test]
fn text_boxes_rotate_and_cut_never_eats_body_text() {
    let mut ctrl = AppController::new_blank_deterministic();
    type_text(&mut ctrl, "Body text stays");
    ctrl.dispatch_widget_action(WidgetAction::InsertTextBox, 0.0, 0.0);
    let tb = ctrl.selected_object().unwrap();
    let size = state(&ctrl, tb);
    ctrl.dispatch_widget_action(WidgetAction::ObjectRotateBy(90), 0.0, 0.0);
    let turned = state(&ctrl, tb);
    assert_eq!((turned.width, turned.height), (size.width, size.height));
    assert_eq!(turned.transform.degrees(), 90.0);
    screenshot(&ctrl, "pic_5_text_box.png");

    let text = |c: &AppController| {
        c.doc
            .paragraph(c.doc.first_paragraph_id())
            .unwrap()
            .plain_text()
    };
    // The cursor is in the new box; Escape goes from its text to the box.
    press(&mut ctrl, UiKey::Escape, NONE);
    press(&mut ctrl, UiKey::Char('x'), CTRL);
    assert_eq!(text(&ctrl), "Body text stays");
    press(&mut ctrl, UiKey::Backspace, NONE);
    assert_eq!(text(&ctrl), "Body text stays");
    assert!(ctrl.doc.floats.is_empty());
    undo(&mut ctrl);
    let shape = ctrl.doc.floats.values().next().unwrap().shape();
    assert_eq!(shape.expect("a text box").blocks.len(), 1);
    ctrl.doc.assert_invariants();
}

#[test]
fn cut_paste_and_drag_move_keep_the_picture() {
    let (mut ctrl, pic) = with_picture();
    select(&mut ctrl, pic);
    ctrl.rotate_selected_object(45.0);
    let original = state(&ctrl, pic);
    press(&mut ctrl, UiKey::Char('x'), CTRL);
    assert_eq!(ctrl.selected_object(), None);
    press(&mut ctrl, UiKey::End, NONE);
    press(&mut ctrl, UiKey::Char('v'), CTRL);
    let para = ctrl.doc.first_paragraph_id();
    let pasted = ObjectRef::Inline { para, offset: 13 };
    assert_eq!(state(&ctrl, pasted), original);

    // Into a document that has never seen the picture, then one using its name for another.
    let clip = ctrl.clipboard.clone();
    for existing in [None, Some(png(10, 10))] {
        let mut other = AppController::new_blank_deterministic();
        if let Some(bytes) = existing {
            other.doc.media.insert("image1.png".into(), bytes);
        }
        other.clipboard.clone_from(&clip);
        press(&mut other, UiKey::Char('v'), CTRL);
        let para = other.doc.first_paragraph_id();
        let InlineKind::InlineImage { media_id, .. } =
            &other.doc.paragraph(para).unwrap().runs[0].content
        else {
            panic!("picture expected");
        };
        assert_eq!(other.doc.media[media_id], png(288, 192));
        other.doc.assert_invariants();
    }

    // Dragging an inline picture moves it within the text.
    let f = select(&mut ctrl, pasted);
    let (_, start) = ctrl.layout.caret_rect(DocPos::body(para, 0)).unwrap();
    let dpi = ctrl.effective_dpi();
    let to = (
        f.page[0] + start.x.to_px_f32(dpi) + 1.0,
        f.page[1] + (start.y + start.height).to_px_f32(dpi) - 3.0,
    );
    drag(&mut ctrl, (f.cx, f.cy), to, NONE);
    let moved = ObjectRef::Inline { para, offset: 0 };
    assert_eq!(state(&ctrl, moved), original);
    assert_eq!(ctrl.selected_object(), Some(moved));
}

#[test]
fn inserting_uses_natural_size_fits_the_page_and_rejects_bad_files() {
    let mut ctrl = AppController::new_blank_deterministic();
    // 4000 px wide: shrunk to the 6.5 in text width, proportions intact.
    assert!(ctrl.insert_picture_bytes(png(4000, 1000), "wide"));
    let para = ctrl.doc.first_paragraph_id();
    let wide = state(&ctrl, ObjectRef::Inline { para, offset: 0 });
    assert_eq!((wide.width, wide.height), (Twip(9360), Twip(2340)));
    // Taller than the page.
    assert!(ctrl.insert_picture_bytes(png(100, 4000), "tall"));
    assert!(state(&ctrl, ObjectRef::Inline { para, offset: 1 }).height <= Twip(12_960));

    // Word cannot open WebP inside a document.
    assert!(ctrl.insert_picture_bytes(photo(20, 10, image::ImageFormat::WebP), "webp"));
    assert!(ctrl.doc.media["image3.png"].starts_with(b"\x89PNG"));

    let before = ctrl.doc.clone();
    let mut truncated = png(50, 50);
    truncated.truncate(60);
    for bad in [Vec::new(), b"not a picture".to_vec(), truncated] {
        assert!(!ctrl.insert_picture_bytes(bad, "bad"));
        assert!(
            ctrl.status_message
                .as_ref()
                .unwrap()
                .contains("Could not insert")
        );
    }
    assert_eq!(ctrl.doc.media, before.media);
    assert_eq!(ctrl.doc.paragraphs, before.paragraphs);

    // A name freed in the middle is reused without touching the other pictures.
    let first = ctrl.doc.media["image1.png"].clone();
    ctrl.doc.selection = Selection::caret(DocPos::body(para, 3));
    assert!(ctrl.insert_picture_bytes(png(9, 9), "next"));
    assert_eq!(ctrl.doc.media["image1.png"], first);
}

#[test]
fn sideways_phone_photo_is_inserted_upright() {
    // JPEG with a minimal EXIF block holding only orientation 6 (turn 90 degrees clockwise).
    let jpeg = photo(200, 100, image::ImageFormat::Jpeg);
    let mut exif =
        b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".to_vec();
    let mut tagged = vec![0xFF, 0xD8, 0xFF, 0xE1];
    tagged.extend(((exif.len() + 2) as u16).to_be_bytes());
    tagged.append(&mut exif);
    tagged.extend(&jpeg[2..]);

    let mut ctrl = AppController::new_blank_deterministic();
    assert!(ctrl.insert_picture_bytes(tagged, "phone"));
    let para = ctrl.doc.first_paragraph_id();
    let s = state(&ctrl, ObjectRef::Inline { para, offset: 0 });
    assert_eq!(s.transform.degrees(), 90.0);
    let (w, h) = s.transform.bounds(s.width, s.height);
    assert!(h > w, "portrait on the page");
}

#[test]
fn recovery_journal_restores_pictures() {
    let (mut ctrl, pic) = with_picture();
    select(&mut ctrl, pic);
    ctrl.rotate_selected_object(33.0);
    let mut recovered = Document::new_empty();
    for (ops, selection) in ctrl.drain_wal_records() {
        let json = serde_json::to_vec(&ops).unwrap();
        let ops: Vec<DocOp> = serde_json::from_slice(&json).unwrap();
        recovered.replay_transaction_ops(&ops, selection).unwrap();
    }
    assert_eq!(recovered.media, ctrl.doc.media);
    assert_eq!(recovered.paragraphs, ctrl.doc.paragraphs);
}

#[test]
fn failed_edit_leaves_media_and_history_alone() {
    let (mut ctrl, _) = with_picture();
    let before = ctrl.doc.clone();
    let failed = ctrl.doc.apply(kata_model::Transaction::new(
        "broken",
        vec![
            DocOp::AddMedia {
                media_id: "image1.png".into(),
                bytes: vec![1],
            },
            DocOp::RemoveMedia {
                media_id: "image1.png".into(),
            },
            DocOp::MergeParagraphWithNext {
                para: kata_primitives::NodeId(9999),
            },
        ],
    ));
    assert!(failed.is_err());
    assert_eq!(ctrl.doc.media, before.media);
    assert_eq!(ctrl.doc.undo_stack, before.undo_stack);
}

#[test]
fn pictures_work_inside_table_cells() {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.handle_event(UiEvent::RibbonAction(RibbonCommand::InsertTable {
        rows: 2,
        cols: 2,
    }));
    let cell = ctrl
        .layout
        .pages
        .iter()
        .flat_map(|p| p.table_lines.iter())
        .map(|l| l.line.para_id)
        .next()
        .unwrap();
    ctrl.doc.selection = Selection::caret(DocPos::body(cell, 0));
    assert!(ctrl.insert_picture_bytes(png(2000, 1000), "cell"));
    let pic = ObjectRef::Inline {
        para: cell,
        offset: 0,
    };
    assert!(state(&ctrl, pic).width < Twip(4800), "fits its column");

    let f = select(&mut ctrl, pic);
    let w = state(&ctrl, pic).width;
    let from = handle_pos(&f, ResizeHandle::SouthEast);
    drag(&mut ctrl, from, (from.0 - 40.0, from.1 - 20.0), NONE);
    assert!(state(&ctrl, pic).width < w);
    ctrl.rotate_selected_object(90.0);
    screenshot(&ctrl, "pic_6_table.png");
    let back = round_trip(&ctrl.doc);
    let pictures = back
        .paragraphs
        .values()
        .flat_map(|p| &p.runs)
        .filter(|r| matches!(r.content, InlineKind::InlineImage { .. }))
        .count();
    assert_eq!(pictures, 1);
}

#[test]
fn behind_text_pictures_do_not_block_typing() {
    let (mut ctrl, pic) = with_picture();
    select(&mut ctrl, pic);
    ctrl.dispatch_widget_action(
        WidgetAction::ObjectSetWrap(Some(WrapMode::BehindText)),
        0.0,
        0.0,
    );
    press(&mut ctrl, UiKey::Escape, NONE);
    let para = ctrl.doc.first_paragraph_id();
    let (_, r) = ctrl.layout.caret_rect(DocPos::body(para, 8)).unwrap();
    let id = *ctrl.doc.floats.keys().next().unwrap();
    let f = frame(&ctrl, ObjectRef::Float(id));
    let dpi = ctrl.effective_dpi();
    let on_text = (
        f.page[0] + r.x.to_px_f32(dpi) + 1.0,
        f.page[1] + r.y.to_px_f32(dpi) + 6.0,
    );
    assert!(
        f.contains(on_text.0, on_text.1),
        "test setup: text overlaps the picture"
    );
    drag(&mut ctrl, on_text, on_text, NONE);
    assert_eq!(ctrl.selected_object(), None);
    // Away from the text it can still be picked up.
    select(&mut ctrl, ObjectRef::Float(id));
}
