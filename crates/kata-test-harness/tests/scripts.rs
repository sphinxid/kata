//! Letters that depend on their neighbours, and fonts that come with a document.

use std::collections::BTreeMap;

use kata_io::export_pdf_bytes;
use kata_layout::{LayoutEngine, LayoutSnapshot, LineSpan};
use kata_model::typography::{self as names, setting};
use kata_model::{Document, FontRef, Paragraph, Run, RunProps};
use kata_ooxml::{read_docx_bytes, write_docx_bytes};
use kata_primitives::{HalfPt, Twip};
use kata_ui::object_change::Change;
use kata_ui::{
    AppController, FormAction, FormKind, Modifiers, UiEvent, UiKey, WidgetAction, WordCommand,
};

const DEVANAGARI: &[u8] = include_bytes!("fonts/NotoSansDevanagari-Test.ttf");
const THAI: &[u8] = include_bytes!("fonts/NotoSansThai-Test.ttf");
const ARABIC: &[u8] = include_bytes!("fonts/NotoSansArabic-Test.ttf");
const OWN: &[u8] = include_bytes!("fonts/KataTest.ttf");

fn engine() -> LayoutEngine {
    let mut engine = LayoutEngine::deterministic();
    for (name, bytes) in [
        ("Noto Sans Devanagari", DEVANAGARI),
        ("Noto Sans Thai", THAI),
        ("Noto Sans Arabic", ARABIC),
        ("Kata Test", OWN),
    ] {
        let fonts = engine.fonts_mut();
        fonts
            .register_font_bytes(name, false, false, bytes.to_vec())
            .unwrap();
    }
    engine
}

fn first(doc: &mut Document) -> &mut Paragraph {
    let id = doc.first_paragraph_id();
    doc.paragraphs.get_mut(&id).unwrap()
}

/// A paragraph in 50 point letters, so that a unit of a font of 1000 is a twip.
fn document(text: &str, font: Option<&str>, settings: &[(&str, &str)]) -> Document {
    let mut doc = Document::new_empty();
    first(&mut doc).runs = vec![Run::text(
        text,
        RunProps {
            font: font.map(|f| FontRef::Direct(f.into())),
            size: Some(HalfPt(100)),
            extras: extras(settings),
            ..RunProps::default()
        },
    )];
    doc
}

fn extras(settings: &[(&str, &str)]) -> BTreeMap<String, String> {
    let one = |(name, value): &(&str, &str)| ((*name).to_string(), setting(name, value));
    settings.iter().map(one).collect()
}

fn spans(layout: &LayoutSnapshot) -> Vec<LineSpan> {
    let lines = layout.pages.iter().flat_map(|p| &p.lines);
    lines.flat_map(|l| l.line.spans.clone()).collect()
}

/// Glyph and place from the left of each glyph on the first page.
fn glyphs(doc: &Document) -> Vec<(u32, i32)> {
    let layout = engine().layout_full(doc).unwrap();
    spans(&layout)
        .iter()
        .flat_map(|s| {
            let start = s.x.0;
            let shaped = s
                .shaped
                .iter()
                .map(move |g| (g.glyph_id, start + g.x_offset.0));
            let plain = s.glyphs.iter().filter(|_| s.shaped.is_empty());
            let plain = plain.map(move |g| (g.glyph_id, start + g.x_offset.0));
            shaped.chain(plain).collect::<Vec<_>>()
        })
        .collect()
}

// The numbers in these tests are what HarfBuzz gives for the same fonts.

#[test]
fn hindi_letters_are_reordered_and_joined() {
    let word = glyphs(&document("हिन्दी", None, &[]));
    assert_eq!(word, [(56, 0), (13, 259), (18, 790), (7, 1099), (3, 1630)]);
    // Three characters make one letter with the vowel in front.
    assert_eq!(glyphs(&document("क्षि", None, &[])), [(61, 0), (14, 259)]);
}

#[test]
fn thai_marks_stand_above_and_lines_end_between_words() {
    assert_eq!(
        glyphs(&document("ที่นี่", None, &[])),
        [
            (26, 0),
            (18, 606),
            (5, 606),
            (12, 609),
            (18, 1222),
            (5, 1222)
        ]
    );
    let text = "ภาษาไทยง่าย".repeat(8);
    let layout = engine().layout_full(&document(&text, None, &[])).unwrap();
    let lines: Vec<_> = layout.pages[0].lines.iter().map(|l| &l.line).collect();
    assert!(lines.len() > 2, "{} lines", lines.len());
    let words = ["ภาษา", "ไทย", "ง่าย"];
    for line in &lines[1..] {
        let rest = &text[line.byte_start..];
        assert!(words.iter().any(|w| rest.starts_with(w)), "{rest}");
    }
}

#[test]
fn arabic_letters_join_from_right_to_left() {
    let word = glyphs(&document("السلام", None, &[]));
    assert_eq!(
        word,
        [
            (28, 0),
            (5, 484),
            (25, 863),
            (12, 1083),
            (26, 1933),
            (2, 2193)
        ]
    );
    // The first letter is on the right, and the caret goes from there to the left.
    let layout = engine().layout_full(&document("السلام", None, &[])).unwrap();
    let own = spans(&layout);
    assert_eq!(own.len(), 1);
    assert!(own[0].is_rtl);
    let first = own[0].glyphs.iter().max_by_key(|g| g.x_offset).unwrap();
    assert_eq!(first.byte_start, 0);
    assert_eq!(own[0].width, Twip(2431));
}

#[test]
fn accents_stand_on_letters_and_not_beside_them() {
    // An `e` with an accent of its own is as wide as one without, and as the ready letter.
    let width = |text: &str| {
        let layout = engine().layout_full(&document(text, None, &[])).unwrap();
        spans(&layout).iter().map(|s| s.width.0).sum::<i32>()
    };
    assert_eq!(width("e\u{301}e"), width("ee"));
    assert_eq!(width("q\u{301}q"), width("qq"));
    let own = glyphs(&document("e\u{301}", None, &[]));
    assert_eq!(own, glyphs(&document("é", None, &[])));
}

#[test]
fn letters_move_closer_only_when_asked() {
    let serif = Some("Liberation Serif");
    let second = |settings: &[(&str, &str)]| glyphs(&document("AV", serif, settings))[1].1;
    let em = |units: f64| (units * 1000.0 / 2048.0).round() as i32;
    assert_eq!(second(&[]), em(1479.0));
    assert_eq!(second(&[(names::KERNING, "2")]), em(1215.0));
    // Only for text that is larger than this one
    assert_eq!(second(&[(names::KERNING, "120")]), em(1479.0));
}

#[test]
fn ligatures_and_other_forms_of_letters() {
    let own = |text: &str, settings: &[(&str, &str)]| -> Vec<u32> {
        let doc = document(text, Some("Kata Test"), settings);
        glyphs(&doc).into_iter().map(|g| g.0).collect()
    };
    let plain = own("fi", &[]);
    assert_eq!(plain.len(), 2);
    let standard = (names::LIGATURES, "standard");
    let joined = own("fi", &[standard]);
    assert_eq!(joined, own("\u{FB01}", &[]));
    assert_eq!(own("fi", &[(names::LIGATURES, "none")]), plain);
    assert_eq!(own("a", &[(names::STYLISTIC_SETS, "1")]), own("b", &[]));

    // The caret can stand in the middle of the ligature.
    let doc = document("fi", Some("Kata Test"), &[standard]);
    let layout = engine().layout_full(&doc).unwrap();
    let span = &spans(&layout)[0];
    assert_eq!(span.text, "fi");
    let [f, i] = &span.glyphs[..] else {
        panic!("two characters");
    };
    assert!((f.advance.0 - i.advance.0).abs() <= 1);
    assert_eq!(f.advance + i.advance, span.width);

    // Letters with room between them stay apart.
    let mut doc = document("fi", Some("Kata Test"), &[standard]);
    first(&mut doc).runs[0].props.spacing = Some(Twip(40));
    assert_eq!(glyphs(&doc).len(), 2);
}

#[test]
fn typography_survives_saving_and_styles_have_it_too() {
    let settings = [
        (names::KERNING, "2"),
        (names::LIGATURES, "standard"),
        (names::STYLISTIC_SETS, "1 3"),
    ];
    let doc = document("fia", Some("Kata Test"), &settings);
    let back = read_docx_bytes(&write_docx_bytes(&doc).unwrap()).unwrap();
    assert_eq!(glyphs(&back), glyphs(&doc));
    let id = back.first_paragraph_id();
    let props = &back.paragraph(id).unwrap().runs[0].props;
    assert_eq!(props.extras, extras(&settings));

    let mut doc = document("fi", Some("Kata Test"), &[]);
    let style = doc.styles.styles.get_mut("Normal").unwrap();
    style.rpr.extras = extras(&settings[1..2]);
    assert_eq!(glyphs(&doc).len(), 1);
}

#[test]
fn a_pdf_has_the_same_glyphs_and_the_right_text() {
    for text in ["हिन्दी", "ที่นี่", "नमस्ते"] {
        let doc = document(text, None, &[]);
        let mut engine = engine();
        let layout = engine.layout_full(&doc).unwrap();
        let pdf = export_pdf_bytes(&doc, &layout, engine.fonts()).unwrap();
        let back = kata_io::import_pdf_bytes(&pdf, None).unwrap().doc;
        let found: String = back
            .ordered_paragraph_ids()
            .iter()
            .map(|id| back.paragraph(*id).unwrap().plain_text())
            .collect();
        assert_eq!(found.trim(), text);
    }
}

/// A file with a font in it, as Word writes it.
fn with_font(text: &str, family: &str, bytes: &[u8]) -> Vec<u8> {
    let key = "{12345678-9ABC-DEF0-1234-56789ABCDEF0}";
    let mut doc = document(text, Some(family), &[]);
    let mut part = |name: &str, bytes: Vec<u8>| {
        doc.passthrough.untouched_parts.insert(name.into(), bytes);
    };
    let table = format!(
        r#"<?xml version="1.0"?><w:fonts xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:font w:name="{family}"><w:embedRegular r:id="rId1" w:fontKey="{key}"/><w:embedBold r:id="rId9" w:fontKey="{key}"/></w:font></w:fonts>"#
    );
    part("word/fontTable.xml", table.into_bytes());
    let rels = r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/font" Target="fonts/font1.odttf"/></Relationships>"#;
    part("word/_rels/fontTable.xml.rels", rels.into());
    let hidden = kata_ooxml::deobfuscate_odttf(bytes, key).unwrap();
    part("word/fonts/font1.odttf", hidden);
    write_docx_bytes(&doc).unwrap()
}

#[test]
fn fonts_in_a_file_are_used_for_it_only() {
    let file = with_font("ab", "Only Here", OWN);
    let doc = read_docx_bytes(&file).unwrap();
    let ctrl = AppController::new(doc.clone(), LayoutEngine::deterministic());
    let family = |ctrl: &AppController, n: usize| {
        let span = &spans(&ctrl.layout)[n];
        let font = ctrl.layout_engine.fonts().get(span.font_id).unwrap();
        font.family.clone()
    };
    assert_eq!(family(&ctrl, 0), "Only Here");
    let names = ctrl.layout_engine.fonts().loaded_families();
    assert!(names.iter().any(|n| n == "Only Here"));

    // A letter that is not in the file comes from another font, and does not become a box.
    let ctrl = AppController::new(
        read_docx_bytes(&with_font("aZ", "Only Here", OWN)).unwrap(),
        LayoutEngine::deterministic(),
    );
    assert_eq!(family(&ctrl, 0), "Only Here");
    assert!(family(&ctrl, 1).starts_with("Liberation"));
    assert!(spans(&ctrl.layout)[1].glyphs[0].glyph_id > 0);

    // The next document does not get it.
    let mut ctrl = ctrl;
    ctrl.replace_document(document("ab", Some("Only Here"), &[]));
    ctrl.relayout();
    assert!(family(&ctrl, 0).starts_with("Liberation"));

    // It stays in the file, and a damaged one does no harm.
    let again = read_docx_bytes(&write_docx_bytes(&doc).unwrap()).unwrap();
    assert_eq!(kata_ooxml::embedded_fonts(&again).len(), 1);
    let broken = read_docx_bytes(&with_font("ab", "Only Here", &OWN[..200])).unwrap();
    let ctrl = AppController::new(broken, LayoutEngine::deterministic());
    assert!(family(&ctrl, 0).starts_with("Liberation"));
}

#[test]
fn the_font_dialog_and_the_effects_menu_set_letter_forms() {
    let mut ctrl = AppController::new(document("fi", Some("Kata Test"), &[]), engine());
    let count = |ctrl: &AppController| -> usize {
        let shown = |s: &LineSpan| match s.shaped.len() {
            0 => s.glyphs.len(),
            n => n,
        };
        spans(&ctrl.layout).iter().map(shown).sum()
    };
    assert_eq!(count(&ctrl), 2);
    ctrl.handle_event(UiEvent::KeyDown {
        key: UiKey::Char('a'),
        mods: Modifiers {
            ctrl: true,
            ..Modifiers::default()
        },
        timestamp_ms: 0,
    });
    let act = |ctrl: &mut AppController, action| ctrl.dispatch_widget_action(action, 0.0, 0.0);
    let font = FormKind::Font(kata_ui::forms::Target::Selection);
    let open = |ctrl: &mut AppController| act(ctrl, WidgetAction::Word(WordCommand::Form(font)));
    open(&mut ctrl);
    let form = ctrl.form.as_mut().unwrap();
    assert_eq!(form.chosen("ligatures"), Some(0));
    assert!(!form.is_on("kern"));
    form.choose("ligatures", 1);
    form.set_number("kern_from", 200.0);
    act(&mut ctrl, WidgetAction::Form(Box::new(FormAction::Ok)));
    assert_eq!(count(&ctrl), 1, "one glyph for both letters");

    // The dialog shows what was chosen.
    open(&mut ctrl);
    let form = ctrl.form.as_ref().unwrap();
    assert_eq!(form.chosen("ligatures"), Some(1));
    assert!(form.is_on("kern"));
    assert_eq!(form.number_of("kern_from"), Some(200.0));
    ctrl.close_form();

    let none = Change::LetterForm(names::LIGATURES, "none");
    act(&mut ctrl, WidgetAction::Change(Box::new(none)));
    assert_eq!(count(&ctrl), 2);
}
