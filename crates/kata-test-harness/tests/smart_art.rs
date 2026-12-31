//! Diagrams of shapes with text (`SmartArt`): inserting, writing, rearranging and keeping them.

use std::collections::BTreeMap;
use std::io::{Read, Write};

use kata_model::graphic::{AddPlace, Diagram, DiagramColors, DiagramLayout};
use kata_model::{Document, Graphic, InlineKind, WrapMode};
use kata_ooxml::{read_docx_bytes, write_docx_bytes};
use kata_ui::diagram_edit::DiagramCommand;
use kata_ui::gallery::Gallery;
use kata_ui::widgets::build_word_ui_frame;
use kata_ui::{
    ActivePopover, AppController, FormAction, FormKind, Modifiers, RibbonCommand, RibbonTab,
    UiEvent, UiKey, WidgetAction, WordCommand,
};

fn blank() -> AppController {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.use_system_clipboard = false;
    ctrl
}

fn act(ctrl: &mut AppController, action: WidgetAction) {
    ctrl.dispatch_widget_action(action, 0.0, 0.0);
}

fn form(ctrl: &mut AppController, action: FormAction) {
    act(ctrl, WidgetAction::Form(Box::new(action)));
}

fn word(ctrl: &mut AppController, command: WordCommand) {
    act(ctrl, WidgetAction::Word(command));
}

fn run(ctrl: &mut AppController, command: DiagramCommand) {
    word(ctrl, WordCommand::Diagram(command));
}

fn press(ctrl: &mut AppController, key: UiKey, mods: Modifiers) {
    ctrl.handle_event(UiEvent::KeyDown {
        key,
        mods,
        timestamp_ms: 0,
    });
}

fn write(ctrl: &mut AppController, text: &str) {
    ctrl.handle_event(UiEvent::TextInput {
        text: text.into(),
        timestamp_ms: 0,
    });
}

const PLAIN: Modifiers = Modifiers {
    ctrl: false,
    shift: false,
    alt: false,
    meta: false,
};
const SHIFT: Modifiers = Modifiers {
    shift: true,
    ..PLAIN
};

/// Goes through Insert > `SmartArt` and leaves the text as it is.
fn insert(ctrl: &mut AppController, layout: DiagramLayout) {
    let place = DiagramLayout::groups()
        .iter()
        .enumerate()
        .find_map(|(g, group)| {
            let n = group.1.iter().position(|e| *e == layout)?;
            Some((g, n))
        });
    let (group, n) = place.expect("it is in the list");
    word(ctrl, WordCommand::Form(FormKind::InsertDiagram));
    form(ctrl, FormAction::Choose("group", group));
    form(ctrl, FormAction::Choose("layout", n));
    form(ctrl, FormAction::Ok);
    let open = ctrl.form.as_ref().map(|f| f.kind);
    assert_eq!(open, Some(FormKind::DiagramText), "the text comes next");
    form(ctrl, FormAction::Cancel);
}

fn diagram(ctrl: &AppController) -> Diagram {
    ctrl.selected_diagram().cloned().expect("one is selected")
}

fn diagrams(doc: &Document) -> Vec<Diagram> {
    let inline = doc.paragraphs.values().flat_map(|p| &p.runs);
    let inline = inline.filter_map(|run| match &run.content {
        InlineKind::InlineImage { format, .. } => format.graphic.as_deref(),
        _ => None,
    });
    let floats = doc.floats.values().filter_map(|f| f.graphic());
    let all = inline.chain(floats).filter_map(Graphic::diagram).cloned();
    all.map(|d| Diagram { origin: None, ..d }).collect()
}

fn unzip(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a package");
    let mut out = BTreeMap::new();
    for n in 0..zip.len() {
        let mut part = zip.by_index(n).expect("a part");
        let mut data = Vec::new();
        part.read_to_end(&mut data).expect("readable");
        let name = part.name().expect("a name").into_owned();
        out.insert(name, data);
    }
    out
}

fn zipped(parts: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    for (name, data) in parts {
        zip.start_file(name, opts).expect("a part");
        zip.write_all(data).expect("written");
    }
    zip.finish().expect("a package").into_inner()
}

fn draws(ctrl: &AppController, wanted: &str) -> bool {
    ctrl.layout.pages.iter().any(|page| {
        page.display_list.commands.iter().any(|c| {
            matches!(c, kata_layout::DrawCommand::DrawGlyphRun { text, .. } if text.contains(wanted))
        })
    })
}

#[test]
fn every_layout_is_inserted_and_survives_a_file() {
    let mut ctrl = blank();
    let mut wanted = Vec::new();
    for layout in DiagramLayout::all() {
        let name = layout.name();
        insert(&mut ctrl, layout);
        assert_eq!(diagram(&ctrl).layout, layout, "{name}");
        wanted.push(diagram(&ctrl));
        press(&mut ctrl, UiKey::Escape, PLAIN);
        press(&mut ctrl, UiKey::Enter, PLAIN);
    }
    ctrl.doc.check_invariants().expect("a sound document");
    let bytes = write_docx_bytes(&ctrl.doc).expect("written");
    let again = read_docx_bytes(&bytes).expect("read");
    let found = diagrams(&again);
    assert_eq!(found.len(), wanted.len());
    for (found, wanted) in found.iter().zip(&wanted) {
        assert_eq!(found, wanted, "{}", wanted.layout.name());
    }
    // Saved again without changes, the parts are the same.
    let (one, two) = (
        unzip(&bytes),
        unzip(&write_docx_bytes(&again).expect("written")),
    );
    let of = |parts: &BTreeMap<String, Vec<u8>>| {
        let own = parts.iter().filter(|(name, _)| name.contains("diagrams/"));
        own.map(|(n, b)| (n.clone(), b.clone())).collect::<Vec<_>>()
    };
    assert_eq!(of(&one).len(), wanted.len() * 5);
    assert_eq!(of(&one), of(&two));
}

#[test]
fn text_is_written_line_by_line() {
    let mut ctrl = blank();
    word(&mut ctrl, WordCommand::Form(FormKind::InsertDiagram));
    form(&mut ctrl, FormAction::Choose("group", 3));
    form(&mut ctrl, FormAction::Ok);
    if let Some(f) = &mut ctrl.form {
        f.set_text("outline", "");
        f.focus_on("outline");
    }
    write(&mut ctrl, "Head");
    press(&mut ctrl, UiKey::Enter, PLAIN);
    press(&mut ctrl, UiKey::Tab, PLAIN);
    write(&mut ctrl, "Sales");
    press(&mut ctrl, UiKey::Enter, PLAIN);
    write(&mut ctrl, "Tools");
    press(&mut ctrl, UiKey::Enter, PLAIN);
    press(&mut ctrl, UiKey::Tab, SHIFT);
    write(&mut ctrl, "Other");
    press(&mut ctrl, UiKey::Enter, PLAIN);
    form(&mut ctrl, FormAction::Ok);
    let entries: Vec<(String, u8)> = diagram(&ctrl)
        .nodes
        .into_iter()
        .map(|n| (n.text, n.level))
        .collect();
    let entry = |text: &str, level| (text.to_string(), level);
    assert_eq!(
        entries,
        [
            entry("Head", 0),
            entry("Sales", 1),
            entry("Tools", 1),
            entry("Other", 0)
        ]
    );
    for text in ["Head", "Sales", "Tools", "Other"] {
        assert!(draws(&ctrl, text), "{text}");
    }
    act(&mut ctrl, WidgetAction::Ribbon(RibbonCommand::Undo));
    assert_eq!(diagrams(&ctrl.doc)[0].nodes.len(), 5, "as it was inserted");
}

/// Clicks the middle of a shape of the selected diagram.
fn click_entry(ctrl: &mut AppController, n: usize, clicks: u8) {
    let object = ctrl.selected_object().expect("selected");
    let frame = ctrl.object_frame(object, (0.0, 0.0)).expect("on the page");
    let emu = |px: f32| (px * 9_525.0) as i64;
    let shapes = diagram(ctrl).shapes(&ctrl.doc.theme, [emu(frame.w), emu(frame.h)]);
    let shape = shapes.iter().find(|s| s.node == Some(n)).expect("shown");
    let [x, y, w, h] = shape.frame.map(|v| v as f32 / 9_525.0);
    let x = frame.cx - frame.w / 2.0 + x + w / 2.0;
    let y = frame.cy - frame.h / 2.0 + y + h / 2.0;
    ctrl.handle_event(UiEvent::PointerDown {
        x,
        y,
        clicks,
        mods: PLAIN,
    });
    ctrl.handle_event(UiEvent::PointerUp { x, y });
}

#[test]
fn a_clicked_shape_is_moved_and_changed() {
    let mut ctrl = blank();
    insert(&mut ctrl, DiagramLayout::PROCESS);
    assert_eq!(ctrl.ribbon_state().active_tab, RibbonTab::SmartArtDesign);
    run(&mut ctrl, DiagramCommand::Promote);
    assert!(ctrl.status_message.is_some(), "no shape was chosen");
    let texts = |ctrl: &AppController| diagram(ctrl).outline();
    word(&mut ctrl, WordCommand::Form(FormKind::DiagramText));
    if let Some(f) = &mut ctrl.form {
        f.set_text("outline", "One\nTwo\nThree");
    }
    form(&mut ctrl, FormAction::Ok);

    click_entry(&mut ctrl, 1, 1);
    assert_eq!(ctrl.chosen_entry(), Some(1));
    run(&mut ctrl, DiagramCommand::Down);
    assert_eq!(texts(&ctrl), "One\nThree\nTwo");
    assert_eq!(ctrl.chosen_entry(), Some(2), "the choice goes along");
    run(&mut ctrl, DiagramCommand::Demote);
    assert_eq!(texts(&ctrl), "One\nThree\n    Two");
    run(&mut ctrl, DiagramCommand::Promote);
    run(&mut ctrl, DiagramCommand::Add(AddPlace::Before));
    assert_eq!(texts(&ctrl), "One\nThree\n\nTwo");
    press(&mut ctrl, UiKey::Delete, PLAIN);
    assert_eq!(texts(&ctrl), "One\nThree\nTwo");
    assert_eq!(diagrams(&ctrl.doc).len(), 1, "only the shape went");
    press(&mut ctrl, UiKey::Delete, PLAIN);
    assert!(diagrams(&ctrl.doc).is_empty(), "now all of it");
    act(&mut ctrl, WidgetAction::Ribbon(RibbonCommand::Undo));
    assert_eq!(diagrams(&ctrl.doc).len(), 1);
}

#[test]
fn a_double_click_opens_the_text_of_that_shape() {
    let mut ctrl = blank();
    insert(&mut ctrl, DiagramLayout::PROCESS);
    click_entry(&mut ctrl, 2, 1);
    click_entry(&mut ctrl, 2, 2);
    assert_eq!(
        ctrl.form.as_ref().map(|f| f.kind),
        Some(FormKind::DiagramText)
    );
    write(&mut ctrl, "Last");
    form(&mut ctrl, FormAction::Ok);
    assert_eq!(diagram(&ctrl).nodes[2].text, "Last");
}

#[test]
fn the_look_changes_and_is_reset() {
    let mut ctrl = blank();
    insert(&mut ctrl, DiagramLayout::CYCLE);
    let first = diagram(&ctrl);
    run(
        &mut ctrl,
        DiagramCommand::Colors(DiagramColors::Colorful(0)),
    );
    run(&mut ctrl, DiagramCommand::Style(4));
    run(&mut ctrl, DiagramCommand::TurnAround);
    run(&mut ctrl, DiagramCommand::Layout(DiagramLayout::PYRAMID));
    let now = diagram(&ctrl);
    assert_eq!((now.colors, now.style), (DiagramColors::Colorful(0), 4));
    assert!(now.reversed);
    let bytes = write_docx_bytes(&ctrl.doc).expect("written");
    assert_eq!(diagrams(&read_docx_bytes(&bytes).expect("read")), [now]);
    run(&mut ctrl, DiagramCommand::Reset);
    let now = diagram(&ctrl);
    assert_eq!(
        (now.colors, now.style, now.reversed),
        (first.colors, 0, false)
    );
    assert_eq!(now.layout, DiagramLayout::PYRAMID);
    for gallery in [
        Gallery::DiagramAdd,
        Gallery::DiagramLayouts,
        Gallery::DiagramColors,
        Gallery::DiagramStyles,
    ] {
        ctrl.active_popover = Some(ActivePopover::Gallery(gallery));
        let hits = build_word_ui_frame(&ctrl).hits;
        let of = |a: &WidgetAction| matches!(a, WidgetAction::Word(WordCommand::Diagram(_)));
        assert!(
            hits.iter().filter(|h| of(&h.action)).count() >= 4,
            "{gallery:?}"
        );
    }
}

/// A file with a diagram of a layout that Kata does not have and a drawing of its own.
fn foreign() -> BTreeMap<String, Vec<u8>> {
    let mut ctrl = blank();
    insert(&mut ctrl, DiagramLayout::PROCESS);
    let mut parts = unzip(&write_docx_bytes(&ctrl.doc).expect("written"));
    for (path, from, to) in [
        (
            "word/diagrams/layout1.xml",
            "layout/process1",
            "layout/unheardOf",
        ),
        (
            "word/diagrams/data1.xml",
            "layout/process1",
            "layout/unheardOf",
        ),
        ("word/diagrams/drawing1.xml", "roundRect", "gear6"),
    ] {
        let text = String::from_utf8(parts[path].clone()).expect("text");
        assert!(text.contains(from), "{path}");
        parts.insert(path.into(), text.replace(from, to).into_bytes());
    }
    parts
}

#[test]
fn a_foreign_diagram_keeps_its_drawing_and_layout() {
    let parts = foreign();
    let doc = read_docx_bytes(&zipped(&parts)).expect("read");
    let read = diagrams(&doc).remove(0);
    assert!(read.drawn.is_some(), "it is shown as it was drawn");
    let same = unzip(&write_docx_bytes(&doc).expect("written"));
    for (path, bytes) in parts.iter().filter(|(path, _)| path.contains("diagrams/")) {
        assert_eq!(&same[path], bytes, "{path}");
    }

    let mut doc = doc;
    let mut changed = read;
    changed.set_outline("New\nText");
    assert!(changed.drawn.is_none());
    for p in doc.paragraphs.values_mut() {
        for run in &mut p.runs {
            if let InlineKind::InlineImage { format, .. } = &mut run.content {
                format.graphic = Some(Box::new(Graphic::Diagram(changed.clone())));
            }
        }
    }
    let new = unzip(&write_docx_bytes(&doc).expect("written"));
    let own: Vec<&String> = new.keys().filter(|p| p.contains("diagrams/")).collect();
    assert_eq!(own.len(), 5, "the old parts are gone: {own:?}");
    let layout = own.iter().find(|p| p.contains("layout")).expect("a layout");
    assert_eq!(new[*layout], parts["word/diagrams/layout1.xml"]);
}

#[test]
fn it_floats_shrinks_and_lives_in_a_header() {
    let mut ctrl = blank();
    insert(&mut ctrl, DiagramLayout::ORG_CHART);
    act(&mut ctrl, WidgetAction::ObjectScale(50));
    act(
        &mut ctrl,
        WidgetAction::ObjectSetWrap(Some(WrapMode::Square)),
    );
    assert!(ctrl.selected_diagram().is_some());
    act(&mut ctrl, WidgetAction::ObjectRotateBy(90));
    let bytes = write_docx_bytes(&ctrl.doc).expect("written");
    let again = read_docx_bytes(&bytes).expect("read");
    assert_eq!(again.floats.len(), 1);
    assert_eq!(diagrams(&again), diagrams(&ctrl.doc));

    let mut ctrl = blank();
    act(
        &mut ctrl,
        WidgetAction::InsertHeaderFooter { is_header: true },
    );
    insert(&mut ctrl, DiagramLayout::CHEVRONS);
    let bytes = write_docx_bytes(&ctrl.doc).expect("written");
    let again = read_docx_bytes(&bytes).expect("read");
    assert_eq!(diagrams(&again).len(), 1);
    let twice = write_docx_bytes(&again).expect("written");
    let parts = unzip(&twice);
    let own = parts.keys().filter(|p| p.contains("diagrams/"));
    assert_eq!(own.count(), 5, "its drawing is still there");
    let last = diagrams(&read_docx_bytes(&twice).expect("read"));
    assert_eq!(last, diagrams(&again));
}

#[test]
fn long_text_and_many_shapes_stay_inside() {
    let theme = kata_model::Theme::default();
    let size = [2_000_000, 1_000_000];
    for layout in DiagramLayout::all() {
        let name = layout.name();
        for count in [1, 2, 3, 7, 40] {
            let mut diagram = Diagram::sample(layout);
            let lines: Vec<String> = (0..count)
                .map(|n| format!("{}Incomprehensibilities {n}", " ".repeat(4 * (n % 4))))
                .collect();
            diagram.set_outline(&lines.join("\n"));
            let shapes = diagram.shapes(&theme, size);
            assert!(!shapes.is_empty(), "{name} {count}");
            for shape in shapes {
                let [x, y, w, h] = shape.frame;
                assert!(w >= 0 && h >= 0, "{name} {count}: {:?}", shape.frame);
                // The upright rectangle around it, should it be turned.
                let turn = (f64::from(shape.turn) / 60_000.0).to_radians();
                let (sin, cos) = (turn.sin().abs(), turn.cos().abs());
                let (across, down) = (w as f64, h as f64);
                let wide = (across * cos + down * sin) as i64;
                let high = (across * sin + down * cos) as i64;
                let (x, y) = (x + (w - wide) / 2, y + (h - high) / 2);
                let (w, h) = (wide, high);
                let near = 20_000;
                assert!(
                    x >= -near && y >= -near,
                    "{name} {count}: {:?}",
                    shape.frame
                );
                let inside = x + w <= size[0] + near && y + h <= size[1] + near;
                assert!(inside, "{name} {count}: {:?}", shape.frame);
            }
        }
    }
    let mut empty = Diagram::sample(DiagramLayout::CYCLE);
    empty.nodes.clear();
    assert_eq!(empty.shapes(&theme, size), []);
    assert_eq!(empty.add(None, AddPlace::After), 0);
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let image = image::RgbImage::from_fn(w, h, |x, y| image::Rgb([x as u8, y as u8, 90]));
    let mut out = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut out, image::ImageFormat::Png)
        .expect("written");
    out.into_inner()
}

fn draws_pictures(ctrl: &AppController) -> usize {
    let pages = ctrl.layout.pages.iter();
    let commands = pages.flat_map(|page| &page.display_list.commands);
    let picture = |c: &&kata_layout::DrawCommand| {
        matches!(
            c,
            kata_layout::DrawCommand::DrawPath {
                paint: kata_layout::Paint::Picture { .. },
                ..
            }
        )
    };
    commands.filter(picture).count()
}

#[test]
fn a_picture_becomes_a_graphic_and_back() {
    let mut ctrl = blank();
    assert!(ctrl.insert_picture_bytes(png(200, 100), "photo.png"));
    let caret = ctrl.doc.selection.head;
    ctrl.select_object(kata_ui::ObjectRef::Inline {
        para: caret.paragraph,
        offset: caret.byte_offset - 1,
    });
    ctrl.active_popover = Some(ActivePopover::Gallery(Gallery::PictureLayouts));
    let hits = build_word_ui_frame(&ctrl).hits;
    let first = hits.iter().find_map(|h| match h.action {
        WidgetAction::Word(WordCommand::Diagram(DiagramCommand::FromPictures(l))) => Some(l),
        _ => None,
    });
    let layout = first.expect("the gallery shows layouts");
    assert!(layout.has_pictures());
    run(&mut ctrl, DiagramCommand::FromPictures(layout));
    let made = diagram(&ctrl);
    assert_eq!((made.layout, made.nodes.len()), (layout, 1));
    let picture = made.nodes[0].picture.clone().expect("it is in it");
    assert_eq!(picture.size, [200, 100]);
    assert_eq!(draws_pictures(&ctrl), 1);
    ctrl.doc.check_invariants().expect("a sound document");

    let bytes = write_docx_bytes(&ctrl.doc).expect("written");
    let again = read_docx_bytes(&bytes).expect("read");
    assert_eq!(diagrams(&again), [made]);
    let parts = unzip(&bytes);
    let rels = parts
        .iter()
        .filter(|(name, _)| name.contains("diagrams/_rels/"));
    assert_eq!(rels.count(), 2, "for the entries and for the drawing");

    act(&mut ctrl, WidgetAction::Ribbon(RibbonCommand::Undo));
    assert!(diagrams(&ctrl.doc).is_empty(), "a picture again");
}

#[test]
fn every_picture_layout_shows_all_its_pictures() {
    let theme = kata_model::Theme::default();
    for layout in DiagramLayout::for_pictures() {
        for count in 1..=4_usize {
            let node = |n: usize| kata_model::graphic::DiagramNode {
                picture: Some(kata_model::graphic::DiagramPicture {
                    media_id: format!("{n}.png"),
                    size: [400, 300],
                }),
                ..Default::default()
            };
            let made = Diagram::of_pictures(*layout, (0..count).map(node).collect());
            assert!(made.nodes.len() <= count + 1);
            for n in (0..made.nodes.len()).filter(|n| made.nodes[*n].picture.is_some()) {
                let name = layout.name();
                assert!(made.shows_picture_of(n, &theme), "{name} {n} of {count}");
            }
        }
    }
}

#[test]
fn a_shape_gets_a_picture_of_its_own() {
    let mut ctrl = blank();
    let layout = DiagramLayout::from_uri("urn:microsoft.com/office/officeart/2005/8/layout/pList1");
    insert(&mut ctrl, layout.expect("known"));
    click_entry(&mut ctrl, 1, 1);
    let dir = tempfile::tempdir().expect("a folder");
    std::fs::write(dir.path().join("own.png"), png(60, 90)).expect("written");
    run(&mut ctrl, DiagramCommand::Picture);
    assert!(ctrl.file_browser.is_some(), "asks for the file");
    let folder = dir.path().to_path_buf();
    act(&mut ctrl, WidgetAction::FileBrowserNavigate(folder));
    act(&mut ctrl, WidgetAction::FileBrowserClickEntry(0));
    act(&mut ctrl, WidgetAction::FileBrowserConfirm);
    assert!(ctrl.file_browser.is_none());
    let sizes = |ctrl: &AppController| {
        let nodes = diagram(ctrl).nodes.into_iter();
        nodes.map(|n| n.picture.map(|p| p.size)).collect::<Vec<_>>()
    };
    assert_eq!(sizes(&ctrl), [None, Some([60, 90]), None, None]);
    assert_eq!(draws_pictures(&ctrl), 1);

    // It stays with its words when lines come before it.
    word(&mut ctrl, WordCommand::Form(FormKind::DiagramText));
    if let Some(f) = &mut ctrl.form {
        f.set_text("outline", "\nMine\n\n");
    }
    form(&mut ctrl, FormAction::Ok);
    word(&mut ctrl, WordCommand::Form(FormKind::DiagramText));
    if let Some(f) = &mut ctrl.form {
        f.set_text("outline", "New\nOther\nMine\nLast");
    }
    form(&mut ctrl, FormAction::Ok);
    assert_eq!(sizes(&ctrl), [None, None, Some([60, 90]), None]);

    // A copy in another document has the picture as well.
    let copied = kata_io::ClipboardBundle::from_selection(&ctrl.doc, ctrl.doc.selection);
    let copied = copied.expect("something is selected");
    assert!(copied.media.keys().count() > 0);

    click_entry(&mut ctrl, 2, 1);
    run(&mut ctrl, DiagramCommand::NoPicture);
    assert_eq!(draws_pictures(&ctrl), 0);
}
