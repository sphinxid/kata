//! Files of Word 97 to 2003 open with their looks, not only with their text.

use std::path::PathBuf;

use kata_io::{IoError, export_pdf_bytes, open_with_notices};
use kata_layout::{DrawCommand, LayoutEngine};
use kata_model::{Alignment, Block, ColorValue, Document, InlineKind, Paragraph, Run, ToggleProp};
use kata_primitives::Color;

fn sample(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/corpus/doc")
        .join(name)
}

fn open(name: &str, password: Option<&str>) -> Result<Document, IoError> {
    open_with_notices(&sample(name), password).map(|opened| opened.doc)
}

fn in_order(doc: &Document) -> Vec<&Paragraph> {
    let ids = doc.all_editable_paragraph_ids();
    ids.into_iter().filter_map(|id| doc.paragraph(id)).collect()
}

fn with_text<'a>(doc: &'a Document, words: &str) -> &'a Paragraph {
    let all = in_order(doc);
    let found = all.iter().find(|p| p.plain_text().contains(words));
    found.unwrap_or_else(|| panic!("no paragraph with {words:?}"))
}

fn run<'a>(paragraph: &'a Paragraph, words: &str) -> &'a Run {
    let is_it = |r: &&Run| matches!(&r.content, InlineKind::Text(t) if t.contains(words));
    paragraph.runs.iter().find(is_it).expect(words)
}

#[test]
fn letters_and_paragraphs_keep_their_looks() {
    let doc = open("old.doc", None).unwrap();
    let paragraph = with_text(&doc, "Bold and red");
    assert_eq!(paragraph.props.alignment, Some(Alignment::Center));
    let red = &run(paragraph, "Bold and red").props;
    assert_eq!(red.bold, ToggleProp::ToggleOn);
    assert_eq!(red.color, Some(ColorValue::Rgb(Color::rgb(255, 0, 0))));
    assert_eq!(red.size.map(|s| s.0), Some(36));
    let slanted = &run(paragraph, "slanted").props;
    assert_eq!(slanted.italic, ToggleProp::ToggleOn);
    assert!(format!("{:?}", slanted.font).contains("Courier"));
    assert_eq!(
        with_text(&doc, "A heading").props.style_id.as_deref(),
        Some("Heading1")
    );
    let grey = with_text(&doc, "Behind this").props.shading.clone();
    let Some(ColorValue::Rgb(grey)) = grey else {
        panic!("no background");
    };
    assert!((195..=215).contains(&grey.r), "{grey:?}");
    assert!(
        with_text(&doc, "Second page")
            .plain_text()
            .contains("ünïcödé and 漢字")
    );
}

#[test]
fn lists_tables_and_pictures_are_there() {
    let doc = open("old.doc", None).unwrap();
    let (one, two) = (with_text(&doc, "One"), with_text(&doc, "Two"));
    assert!(one.props.list_ref.is_some());
    assert_eq!(one.props.list_ref, two.props.list_ref);
    assert_ne!(
        one.props.list_ref,
        with_text(&doc, "A point").props.list_ref
    );

    let mut blocks = doc.sections[0].blocks.iter();
    let table = blocks.find_map(|b| match b {
        Block::Table(id) => doc.tables.get(id),
        Block::Paragraph(_) => None,
    });
    let table = table.expect("the table");
    assert_eq!(table.rows.len(), 2);
    assert_eq!(table.rows[0].cells.len(), 2);
    assert_eq!(table.rows[0].cells[0].grid_span, 2);
    assert_eq!(table.rows[1].cells.len(), 3);

    let pictures = in_order(&doc)
        .iter()
        .flat_map(|p| &p.runs)
        .filter(|r| matches!(r.content, InlineKind::InlineImage { .. }))
        .count();
    assert_eq!(pictures, 1);
}

#[test]
fn a_table_in_the_header_shows_on_each_page() {
    let doc = open("old.doc", None).unwrap();
    let mut engine = LayoutEngine::deterministic();
    let laid = engine.layout_full(&doc).unwrap();
    assert_eq!(laid.pages.len(), 2);
    for page in &laid.pages {
        let words: String = page
            .display_list
            .commands
            .iter()
            .filter_map(|c| match c {
                DrawCommand::DrawGlyphRun { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        for part in [
            "Left of the header",
            "Right of the header",
            "Made for tests",
        ] {
            assert!(words.contains(part), "{part} is missing in {words}");
        }
    }
    assert!(
        export_pdf_bytes(&doc, &laid, engine.fonts())
            .unwrap()
            .starts_with(b"%PDF")
    );
}

#[test]
fn protected_files_ask_for_their_password() {
    for wrong in [None, Some("wrong")] {
        let result = open("locked.doc", wrong);
        assert!(matches!(result, Err(IoError::PasswordNeeded)));
    }
    let doc = open("locked.doc", Some("kata")).unwrap();
    assert_eq!(
        in_order(&doc).len(),
        in_order(&open("old.doc", None).unwrap()).len()
    );
}

#[test]
fn damaged_files_never_stop_the_program() {
    let whole = std::fs::read(sample("old.doc")).unwrap();
    for step in 0..60 {
        let mut bytes = whole.clone();
        for n in 0..8 {
            let at = 512 + (step * 7919 + n * 104_729) % (bytes.len() - 512);
            bytes[at] = bytes[at].wrapping_add(1 + (step as u8) * 3);
        }
        let _ = kata_io::import_legacy_doc_bytes(&bytes);
        let _ = kata_io::import_legacy_doc_bytes(&whole[..whole.len() * step / 60]);
    }
}
