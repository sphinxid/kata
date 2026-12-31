//! Pages with vertical text.

use kata_layout::{DrawCommand, FontDatabase, LayoutConfig, LayoutEngine, LayoutSnapshot};
use kata_model::{DocPos, Document, PageTextDirection, Paragraph, ParagraphProps, Run, RunProps};
use kata_primitives::{PointTwip, RectTwip, Twip};
use kata_ui::{AppController, Modifiers, UiEvent, UiKey};

const SOME: &str = "Some words that are long enough for several lines of text on a page. ";

fn document(direction: PageTextDirection, paragraphs: usize) -> Document {
    let mut doc = Document::new_empty();
    let first = doc.first_paragraph_id();
    doc.paragraphs.get_mut(&first).unwrap().runs =
        vec![Run::text(SOME.repeat(5), RunProps::default())];
    for _ in 1..paragraphs {
        let id = doc.alloc_node_id();
        let mut paragraph = Paragraph::new(id, ParagraphProps::default());
        paragraph.runs = vec![Run::text(SOME.repeat(5), RunProps::default())];
        doc.paragraphs.insert(id, paragraph);
        doc.sections[0]
            .blocks
            .push(kata_model::Block::Paragraph(id));
    }
    doc.sections[0].props.text_direction = direction;
    doc
}

fn lay_out(doc: &Document) -> LayoutSnapshot {
    let fonts = FontDatabase::deterministic();
    let mut engine = LayoutEngine::new(std::sync::Arc::new(fonts), LayoutConfig::default());
    engine.layout_full(doc).unwrap()
}

fn caret(layout: &LayoutSnapshot, at: DocPos) -> RectTwip {
    layout.caret_rect(at).unwrap().1
}

#[test]
fn lines_go_from_right_to_left_and_letters_from_top_to_bottom() {
    let doc = document(PageTextDirection::Vertical, 1);
    let layout = lay_out(&doc);
    let id = doc.first_paragraph_id();
    let props = &doc.sections[0].props;
    let start = caret(&layout, DocPos::body(id, 0));
    let later = caret(&layout, DocPos::body(id, 20));
    let end = caret(&layout, DocPos::body(id, SOME.len() * 5));
    // The text starts in the upper right corner.
    let right = props.page_width - props.margin_right;
    assert!((right - start.right()).0.abs() < 200, "{start:?}");
    assert!((start.y - props.margin_top).0.abs() < 30, "{start:?}");
    assert!(start.width > start.height, "the caret lies: {start:?}");
    assert!(later.y > start.y + Twip(500) && later.x == start.x);
    assert!(end.x < start.x - Twip(200), "{end:?}");
    // Lines are as long as the page is high.
    let text = layout.pages[0].vertical_text().unwrap();
    assert_eq!(text.lines[0].line.width, props.content_height());

    let doc = document(PageTextDirection::Upwards, 1);
    let layout = lay_out(&doc);
    let id = doc.first_paragraph_id();
    let start = caret(&layout, DocPos::body(id, 0));
    let later = caret(&layout, DocPos::body(id, 20));
    let end = caret(&layout, DocPos::body(id, SOME.len() * 5));
    let bottom = props.page_height - props.margin_bottom;
    assert!((start.bottom() - bottom).0.abs() < 60, "{start:?}");
    assert!((start.x - props.margin_left).0.abs() < 200, "{start:?}");
    assert!(later.y < start.y - Twip(500) && end.x > start.x + Twip(200));
}

#[test]
fn every_place_is_found_again_under_the_mouse() {
    for direction in [PageTextDirection::Vertical, PageTextDirection::Upwards] {
        let doc = document(direction, 40);
        let layout = lay_out(&doc);
        assert!(layout.pages.len() > 1, "goes on on a second page");
        for id in doc.ordered_paragraph_ids() {
            for offset in [3, 50, 200] {
                let at = DocPos::body(id, offset);
                let (page, rect) = layout.caret_rect(at).unwrap();
                let sheet = &layout.pages[page];
                let paper = RectTwip::new(Twip(0), Twip(0), sheet.width, sheet.height);
                let middle = PointTwip {
                    x: rect.x + Twip(rect.width.0 / 2),
                    y: rect.y + Twip(rect.height.0 / 2),
                };
                assert!(paper.contains(middle), "{direction:?} {rect:?}");
                let found = layout.hit_test(page, middle).unwrap();
                assert_eq!((found.paragraph, found.byte_offset), (id, offset));
            }
            let marked = layout.range_rects(id, 0, 10);
            assert!(marked[0].1.height > marked[0].1.width);
        }
    }
}

/// How each run of text on the first page is turned.
fn turns(direction: PageTextDirection) -> Vec<(String, i32)> {
    let mut doc = document(direction, 1);
    let id = doc.first_paragraph_id();
    doc.paragraphs.get_mut(&id).unwrap().runs = vec![Run::text("漢字ab。ー", RunProps::default())];
    let layout = lay_out(&doc);
    let mut turns = vec![0];
    let mut seen = Vec::new();
    for command in &layout.pages[0].display_list.commands {
        match command {
            DrawCommand::PushTransform { transform, .. } => {
                turns.push(turns.last().unwrap() + transform.rotation / 60_000);
            }
            DrawCommand::PopTransform => {
                turns.pop();
            }
            DrawCommand::DrawGlyphRun { text, .. } => {
                seen.push((text.clone(), turns.last().unwrap() % 360));
            }
            _ => {}
        }
    }
    seen
}

#[test]
fn asian_characters_stand_upright_and_latin_ones_lie() {
    let of = |direction, c: char| {
        let all = turns(direction);
        let found = all.iter().find(|(text, _)| text.contains(c));
        found.map(|(_, turn)| *turn).unwrap()
    };
    let all = |direction| ['漢', '字', '。', 'a', 'ー'].map(|c| of(direction, c));
    assert_eq!(all(PageTextDirection::Horizontal), [0; 5]);
    assert_eq!(all(PageTextDirection::Vertical), [0, 0, 0, 90, 90]);
    assert_eq!(all(PageTextDirection::Turned), [90; 5]);
    assert_eq!(all(PageTextDirection::Upwards), [270; 5]);
    let asian = all(PageTextDirection::AsianTurned);
    assert_eq!(asian, [270, 270, 270, 0, 0]);
}

#[test]
fn every_direction_is_kept_in_files() {
    use PageTextDirection as D;
    for direction in [
        D::Horizontal,
        D::Vertical,
        D::Upwards,
        D::Turned,
        D::AsianTurned,
    ] {
        let doc = document(direction, 1);
        let bytes = kata_ooxml::write_docx_bytes(&doc).unwrap();
        let back = kata_ooxml::read_docx_bytes(&bytes).unwrap();
        assert_eq!(back.sections[0].props.text_direction, direction);
    }
}

fn press(ctrl: &mut AppController, key: UiKey) {
    ctrl.handle_event(UiEvent::KeyDown {
        key,
        mods: Modifiers::default(),
        timestamp_ms: 0,
    });
}

#[test]
fn arrow_keys_follow_the_text_and_typing_works() {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.handle_event(UiEvent::ImeCommit {
        text: SOME.repeat(5),
        timestamp_ms: 0,
    });
    let id = ctrl.doc.first_paragraph_id();
    ctrl.doc.selection = kata_model::Selection::caret(DocPos::body(id, 0));
    ctrl.doc.sections[0].props.text_direction = PageTextDirection::Vertical;
    ctrl.relayout();

    press(&mut ctrl, UiKey::Down);
    press(&mut ctrl, UiKey::Down);
    assert_eq!(ctrl.doc.selection.head.byte_offset, 2);
    let before = caret(&ctrl.layout, ctrl.doc.selection.head);
    press(&mut ctrl, UiKey::Left);
    let next = caret(&ctrl.layout, ctrl.doc.selection.head);
    assert!(next.x < before.x && (next.y - before.y).0.abs() < 200);
    press(&mut ctrl, UiKey::Right);
    assert_eq!(ctrl.doc.selection.head.byte_offset, 2);
    press(&mut ctrl, UiKey::Up);
    assert_eq!(ctrl.doc.selection.head.byte_offset, 1);
    press(&mut ctrl, UiKey::Char('x'));
    let text = ctrl.doc.paragraph(id).unwrap().plain_text();
    assert!(text.starts_with("Sxome words"), "{text}");

    // The PDF shows the page as well, and other views show the text as usual.
    let pdf = kata_io::export_pdf_bytes(&ctrl.doc, &ctrl.layout, &FontDatabase::deterministic());
    assert!(pdf.unwrap().starts_with(b"%PDF"));
    ctrl.set_view(kata_ui::ViewMode::WebLayout);
    assert!(
        ctrl.layout
            .pages
            .iter()
            .all(|p| p.vertical_text().is_none())
    );
}
