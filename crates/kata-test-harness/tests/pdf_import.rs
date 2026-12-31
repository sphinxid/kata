//! PDF files open as documents that can be edited.

use std::path::PathBuf;

use kata_io::{IoError, PdfImport, export_pdf_bytes, import_pdf_bytes, open_with_notices};
use kata_layout::{LayoutEngine, LayoutSnapshot};
use kata_model::{
    Alignment, Block, DocOp, Document, InlineKind, Paragraph, ParagraphProps, RunProps, ToggleProp,
    Transaction, VMerge,
};

fn sample(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/corpus/pdf")
        .join(name)
}

fn open(name: &str) -> PdfImport {
    open_with_notices(&sample(name), None).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn paragraphs(doc: &Document) -> Vec<&Paragraph> {
    doc.sections
        .iter()
        .flat_map(|s| &s.blocks)
        .filter_map(|b| match b {
            Block::Paragraph(id) => doc.paragraph(*id),
            Block::Table(_) => None,
        })
        .collect()
}

fn text(doc: &Document) -> String {
    let lines: Vec<String> = paragraphs(doc).iter().map(|p| p.plain_text()).collect();
    lines.join("\n")
}

fn layout(doc: &Document) -> LayoutSnapshot {
    LayoutEngine::deterministic()
        .layout_full(doc)
        .expect("layout")
}

#[test]
fn a_document_survives_export_and_import() {
    let mut doc = Document::new_empty();
    let first = doc.first_paragraph_id();
    let bold = RunProps {
        bold: ToggleProp::ToggleOn,
        ..RunProps::default()
    };
    let long = "Every word of this paragraph should come back in the same order. ".repeat(6);
    let mut ops = vec![DocOp::InsertText {
        para: first,
        offset: 0,
        text: "Important notice".into(),
        props: bold,
    }];
    for (i, (words, alignment)) in [
        (long.trim(), Alignment::Left),
        ("In the middle", Alignment::Center),
    ]
    .into_iter()
    .enumerate()
    {
        ops.push(DocOp::InsertParagraph {
            section_idx: 0,
            block_idx: i + 1,
            paragraph: Paragraph::with_text(
                doc.alloc_node_id(),
                words,
                ParagraphProps {
                    alignment: Some(alignment),
                    ..ParagraphProps::default()
                },
            ),
        });
    }
    doc.apply(Transaction::new("fill", ops)).unwrap();
    let engine = LayoutEngine::deterministic();
    let bytes = export_pdf_bytes(&doc, &layout(&doc), engine.fonts()).unwrap();

    let opened = import_pdf_bytes(&bytes, None).unwrap();
    assert!(opened.converted);
    let found = paragraphs(&opened.doc);
    assert_eq!(found.len(), 3, "{}", text(&opened.doc));
    assert_eq!(found[0].plain_text(), "Important notice");
    assert_eq!(found[0].runs[0].props.bold, ToggleProp::ToggleOn);
    assert_eq!(found[1].plain_text(), long.trim());
    assert_eq!(found[2].props.alignment, Some(Alignment::Center));
    assert_eq!(layout(&opened.doc).pages.len(), 1);
}

#[test]
fn newspaper_columns_become_columns() {
    let opened = open("two_columns.pdf");
    let doc = &opened.doc;
    let counts: Vec<u16> = doc.sections.iter().map(|s| s.props.columns).collect();
    assert_eq!(counts[..2], [1, 2], "{counts:?}");
    // The text goes down the first column before the second one starts.
    let all = text(doc);
    let places: Vec<usize> = (0..8)
        .map(|n| all.find(&format!("P{n}. ")).expect("paragraph"))
        .collect();
    assert!(places.is_sorted(), "{places:?}");
    let pages = layout(doc).pages;
    assert_eq!(pages.len(), 2);
    let left = pages[0].body_rect.x;
    let middle = left + kata_primitives::Twip(pages[0].body_rect.width.0 / 2);
    let beside = pages[0].lines.iter().filter(|l| l.x > middle).count();
    assert!(beside > 20, "only {beside} lines in the second column");
}

#[test]
fn merged_cells_stay_merged() {
    let opened = open("merged_cells.pdf");
    let table = opened.doc.tables.values().next().expect("table");
    assert_eq!(table.rows.len(), 4);
    assert_eq!(table.rows[0].cells.len(), 1);
    assert_eq!(table.rows[0].cells[0].grid_span, 3);
    assert_eq!(table.rows[1].cells[0].v_merge, VMerge::Restart);
    assert_eq!(table.rows[2].cells[0].v_merge, VMerge::Continue);
    let text = text(&opened.doc);
    assert!(text.starts_with("Prices by region"), "{text}");
    assert!(text.ends_with("After the table."), "{text}");
}

#[test]
fn turned_pages_are_read_upright() {
    let opened = open("rotated.pdf");
    let props = &opened.doc.sections[0].props;
    assert!(props.page_width > props.page_height);
    assert_eq!(
        text(&opened.doc),
        "Sideways page title\nSecond line, after turning the page."
    );
}

#[test]
fn scans_come_in_as_pictures() {
    let opened = open("scanned.pdf");
    let doc = &opened.doc;
    assert_eq!(doc.media.len(), 1);
    let shown = paragraphs(doc)
        .iter()
        .flat_map(|p| &p.runs)
        .any(|r| matches!(r.content, InlineKind::InlineImage { .. }));
    assert!(shown || !doc.floats.is_empty());
    let bytes = doc.media.values().next().unwrap();
    let picture = image::load_from_memory(bytes).unwrap().to_luma8();
    assert_eq!(picture.dimensions(), (850, 1100));
    // Black letters on white paper, not the other way round.
    let dark = picture.pixels().filter(|p| p.0[0] < 128).count();
    assert!((1_000..50_000).contains(&dark), "{dark} dark pixels");
    assert!(opened.notices.iter().any(|n| n.contains("scanned")));
}

#[test]
fn protected_files_need_their_password() {
    for name in ["locked_old.pdf", "locked_new.pdf"] {
        let path = sample(name);
        for wrong in [None, Some("nope")] {
            let refused = open_with_notices(&path, wrong);
            assert!(matches!(refused, Err(IoError::PasswordNeeded)), "{name}");
        }
        let opened = open_with_notices(&path, Some("kata")).unwrap();
        assert_eq!(text(&opened.doc), "The secret plan is written here.");
    }
    // Only changing it is forbidden, which needs no password for reading.
    assert_eq!(
        text(&open("restricted.pdf").doc),
        "The secret plan is written here."
    );
}

#[test]
fn damaged_files_never_crash() {
    for name in ["two_columns.pdf", "merged_cells.pdf", "scanned.pdf"] {
        let bytes = std::fs::read(sample(name)).unwrap();
        for part in 1..12 {
            let _ = import_pdf_bytes(&bytes[..bytes.len() * part / 12], None);
            let mut broken = bytes.clone();
            for at in (part * 37..broken.len()).step_by(701) {
                broken[at] ^= 0x5A;
            }
            let _ = import_pdf_bytes(&broken, None);
        }
    }
    assert!(import_pdf_bytes(b"%PDF-1.7", None).is_err());
}

/// Paragraphs with several lines and tables whose rows have one line, on many pages.
fn long_report(parts: usize) -> Document {
    let words =
        "The quick brown fox jumps over the lazy dog while the committee reads the report. ";
    let mut doc = Document::new_empty();
    let ops = (0..parts * 10).map(|n| {
        let id = doc.alloc_node_id();
        let text = format!("Paragraph {n}: {}", words.repeat(1 + n % 5));
        DocOp::InsertParagraph {
            section_idx: 0,
            block_idx: n,
            paragraph: Paragraph::with_text(id, text.trim(), ParagraphProps::default()),
        }
    });
    let ops: Vec<DocOp> = ops.collect();
    doc.apply(Transaction::new("Build", ops)).unwrap();
    for n in (0..parts).rev() {
        let table = doc
            .insert_table_grid(0, n * 10 + 5, 12, 5, Vec::new())
            .unwrap();
        let cells = doc.tables[&table].rows.iter().flat_map(|r| &r.cells);
        let first = cells.filter_map(|c| match c.blocks.first() {
            Some(Block::Paragraph(id)) => Some(*id),
            _ => None,
        });
        for (i, id) in first.collect::<Vec<_>>().into_iter().enumerate() {
            let new = Paragraph::with_text(id, format!("Cell {i}"), ParagraphProps::default());
            doc.paragraphs.insert(id, new);
        }
    }
    doc
}

fn there_and_back(doc: &Document) -> (LayoutSnapshot, Document) {
    let engine = LayoutEngine::deterministic();
    let before = layout(doc);
    let pdf = export_pdf_bytes(doc, &before, engine.fonts()).expect("PDF");
    (before, import_pdf_bytes(&pdf, None).expect("opens").doc)
}

#[test]
fn rows_with_one_line_keep_their_height() {
    let (before, doc) = there_and_back(&long_report(1));
    let height = |l: &LayoutSnapshot| -> i32 {
        let tables = l.pages.iter().flat_map(|p| &p.tables);
        tables.map(|t| t.height.0).sum()
    };
    let (before, after) = (height(&before), height(&layout(&doc)));
    assert!((before - after).abs() < 60, "{before} became {after}");
}

#[test]
fn a_long_document_keeps_its_pages() {
    let (before, doc) = there_and_back(&long_report(40));
    assert!(before.pages.len() > 40);
    assert_eq!(layout(&doc).pages.len(), before.pages.len());
}
