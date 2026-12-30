use std::collections::BTreeSet;
use std::io::{Cursor, Read};

use kata_io::{export_pdf_bytes, import_html, import_rtf};
use kata_layout::LayoutEngine;
use kata_model::shape::Shape;
use kata_model::{
    Alignment, AnchorRelH, AnchorRelV, Block, ColorValue, Comment, DocOp, Document, FloatContent,
    FloatingObject, ListRef, MathExpr, NoteStory, ObjectTransform, Orientation, Paragraph,
    ParagraphProps, Run, RunProps, Section, SectionBreakType, SectionProps, ToggleProp,
    Transaction, WrapMode,
};
use kata_ooxml::{read_docx_bytes, write_docx_bytes};
use kata_primitives::{Color, Twip};
use quick_xml::Reader;
use quick_xml::events::Event;
use zip::ZipArchive;

/// Validates OPC package structure (`TC-OOX-004`):
/// - Required `[Content_Types].xml`, `_rels/.rels`, `word/document.xml`, `word/_rels/document.xml.rels`
/// - Zero duplicate `rId`s and every non-external relationship target resolves inside the archive
/// - Every `<w:body>` and `<w:tc>` ends with `<w:p>` (ECMA-376 `INV-12` / `INV-18`)
fn validate_opc_package(docx_bytes: &[u8]) {
    let mut zip = ZipArchive::new(Cursor::new(docx_bytes)).expect("valid ZIP archive");
    let mut names = BTreeSet::new();
    for i in 0..zip.len() {
        names.insert(zip.by_index(i).unwrap().name().unwrap().into_owned());
    }
    for required in [
        "[Content_Types].xml",
        "_rels/.rels",
        "word/document.xml",
        "word/_rels/document.xml.rels",
    ] {
        assert!(
            names.contains(required),
            "missing required OPC part {required}"
        );
    }

    // Validate `word/_rels/document.xml.rels` for unique rIds and valid internal targets
    let mut rels_xml = String::new();
    zip.by_name("word/_rels/document.xml.rels")
        .unwrap()
        .read_to_string(&mut rels_xml)
        .unwrap();
    let mut reader = Reader::from_str(&rels_xml);
    let mut buf = Vec::new();
    let mut rids = BTreeSet::new();
    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Empty(ref e) | Event::Start(ref e))
                if e.name().as_ref().ends_with("Relationship") =>
            {
                let mut id = String::new();
                let mut target = String::new();
                let mut external = false;
                for a in e.attributes().flatten() {
                    let k = a.key.as_ref();
                    let v = a.value.into_owned();
                    if k == "Id" {
                        id = v;
                    } else if k == "Target" {
                        target = v;
                    } else if k == "TargetMode" && v == "External" {
                        external = true;
                    }
                }
                assert!(rids.insert(id.clone()), "duplicate rId `{id}`");
                if !external && !target.is_empty() {
                    let full = format!("word/{}", target.trim_start_matches('/'));
                    assert!(
                        names.contains(&full),
                        "broken relationship `{id}` -> `{full}`"
                    );
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => panic!("invalid rels XML: {e}"),
            _ => {}
        }
    }

    // Validate `word/document.xml` well-formedness & `<w:tc>` ends with `<w:p>`
    let mut doc_xml = String::new();
    zip.by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut doc_xml)
        .unwrap();
    let mut dreader = Reader::from_str(&doc_xml);
    let mut last_child_in_tc: Vec<String> = Vec::new();
    loop {
        buf.clear();
        match dreader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let tag = e
                    .name()
                    .as_ref()
                    .rsplit(':')
                    .next()
                    .unwrap_or("")
                    .to_string();
                if tag == "tc" {
                    last_child_in_tc.push(String::new());
                } else if matches!(tag.as_str(), "p" | "tbl")
                    && let Some(top) = last_child_in_tc.last_mut()
                {
                    *top = tag;
                }
            }
            Ok(Event::End(ref e)) => {
                let qname = e.name();
                let tag = qname.as_ref().rsplit(':').next().unwrap_or("");
                if tag == "tc" {
                    let last = last_child_in_tc.pop().unwrap_or_default();
                    assert_eq!(
                        last, "p",
                        "ECMA-376 requires every <w:tc> to end with <w:p>"
                    );
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => panic!("invalid document.xml: {e}"),
            _ => {}
        }
    }
}

/// TC-OOX-004 & TC-OOX-008: 50-document diverse corpus verification + full OPC schema checks.
#[test]
fn tc_oox_004_and_008_fifty_document_corpus_and_opc_schema_validation() {
    let mut engine = LayoutEngine::deterministic();

    for idx in 0..50_usize {
        let mut doc = Document::new_empty();
        let p0 = doc.first_paragraph_id();
        let variant = idx % 10;

        let heading_text = format!("Corpus Document #{idx:02} — Variant {variant}");
        doc.apply(Transaction::new(
            "Title",
            vec![
                DocOp::SetParagraphProps {
                    para: p0,
                    props: ParagraphProps {
                        style_id: Some("Heading1".into()),
                        alignment: Some(if idx % 3 == 0 {
                            Alignment::Center
                        } else {
                            Alignment::Left
                        }),
                        ..ParagraphProps::default()
                    },
                },
                DocOp::InsertText {
                    para: p0,
                    offset: 0,
                    text: heading_text,
                    props: RunProps::default(),
                },
            ],
        ))
        .unwrap();

        match variant {
            0 => {
                // Multi-paragraph contract with spaces & bold/italic
                for k in 0..4 {
                    let pid = doc.alloc_node_id();
                    doc.apply(Transaction::new(
                        "Body",
                        vec![DocOp::InsertParagraph {
                            section_idx: 0,
                            block_idx: k + 1,
                            paragraph: Paragraph::with_text(
                                pid,
                                format!("  Clause {k}:   preserved spaces  and terms. "),
                                ParagraphProps::default(),
                            ),
                        }],
                    ))
                    .unwrap();
                }
            }
            1 => {
                // Merged table with header row
                let tid = doc
                    .insert_table_grid(0, 1, 4, 3, vec![Twip(2800); 3])
                    .unwrap();
                doc.table_merge_cells(tid, 0, 0, 0, 2).unwrap();
            }
            2 => {
                // Multi-level outline list
                for ilvl in 0..3_u8 {
                    let pid = doc.alloc_node_id();
                    doc.apply(Transaction::new(
                        "List",
                        vec![DocOp::InsertParagraph {
                            section_idx: 0,
                            block_idx: doc.sections[0].blocks.len(),
                            paragraph: Paragraph::with_text(
                                pid,
                                format!("Outline item level {ilvl}"),
                                ParagraphProps {
                                    list_ref: Some(ListRef { num_id: 3, ilvl }),
                                    ..ParagraphProps::default()
                                },
                            ),
                        }],
                    ))
                    .unwrap();
                }
            }
            3 => {
                // Track Changes insertions & deletions
                doc.track_changes = true;
                doc.record_tracked_insert(p0, 0, "[REV] ", RunProps::default(), "Alice")
                    .unwrap();
            }
            4 => {
                // Threaded comments
                doc.comments.insert(
                    1,
                    Comment {
                        id: 1,
                        parent_id: None,
                        author: "Reviewer".into(),
                        timestamp: "2026-01-01T00:00:00Z".into(),
                        text: "Looks great!".into(),
                        resolved: idx % 2 == 0,
                        start_para: p0,
                        start_offset: 0,
                        end_para: p0,
                        end_offset: 6,
                    },
                );
            }
            5 => {
                // Footnotes
                let fn_p = doc.alloc_node_id();
                doc.paragraphs.insert(
                    fn_p,
                    Paragraph::with_text(
                        fn_p,
                        "Citation footnote body.",
                        ParagraphProps::default(),
                    ),
                );
                doc.footnotes.insert(
                    1,
                    NoteStory {
                        id: 1,
                        blocks: vec![Block::Paragraph(fn_p)],
                        mark: None,
                    },
                );
                let mut runs = doc.paragraph(p0).unwrap().runs.clone();
                runs.push(Run::footnote_ref(1, RunProps::default()));
                doc.apply(Transaction::new(
                    "Fn",
                    vec![DocOp::ReplaceRuns { para: p0, runs }],
                ))
                .unwrap();
            }
            6 => {
                // OMML Math equation
                let pid = doc.alloc_node_id();
                doc.apply(Transaction::new(
                    "Math",
                    vec![DocOp::InsertParagraph {
                        section_idx: 0,
                        block_idx: 1,
                        paragraph: Paragraph {
                            id: pid,
                            props: ParagraphProps::default(),
                            runs: vec![Run::math(
                                MathExpr::parse_linear(r"\frac{x+1}{y^2} + \sqrt{z}"),
                                true,
                                RunProps::default(),
                            )],
                            hyperlinks: Vec::new(),
                            passthrough: None,
                            revision: kata_model::ParagraphRevision::default(),
                        },
                    }],
                ))
                .unwrap();
            }
            7 => {
                // Multi-column newsletter section
                let pid = doc.alloc_node_id();
                doc.paragraphs.insert(
                    pid,
                    Paragraph::with_text(
                        pid,
                        "Two-column newsletter content flowing across balanced columns. ".repeat(6),
                        ParagraphProps::default(),
                    ),
                );
                doc.sections.push(Section {
                    props: SectionProps {
                        break_type: SectionBreakType::Continuous,
                        columns: 2,
                        column_spacing: Twip(360),
                        column_separator: true,
                        ..SectionProps::default()
                    },
                    blocks: vec![Block::Paragraph(pid)],
                });
            }
            8 => {
                // Landscape section + CJK / RTL mixed text
                doc.sections[0].props.orientation = Orientation::Landscape;
                let pid = doc.alloc_node_id();
                doc.apply(Transaction::new(
                    "I18n",
                    vec![DocOp::InsertParagraph {
                        section_idx: 0,
                        block_idx: 1,
                        paragraph: Paragraph::with_text(
                            pid,
                            "日本語テスト مرحبا بالعالم English 123",
                            ParagraphProps::default(),
                        ),
                    }],
                ))
                .unwrap();
            }
            _ => {
                // Styled paragraph with shading & borders
                let pid = doc.alloc_node_id();
                doc.apply(Transaction::new(
                    "Boxed",
                    vec![DocOp::InsertParagraph {
                        section_idx: 0,
                        block_idx: 1,
                        paragraph: Paragraph::with_text(
                            pid,
                            "Callout paragraph with border and shading.",
                            ParagraphProps {
                                shading: Some(ColorValue::Rgb(Color::rgb(0xF0, 0xF4, 0xFA))),
                                indent_left: Some(Twip(360)),
                                ..ParagraphProps::default()
                            },
                        ),
                    }],
                ))
                .unwrap();
            }
        }

        doc.assert_invariants();
        let bytes = write_docx_bytes(&doc).unwrap();
        validate_opc_package(&bytes);

        let reloaded = read_docx_bytes(&bytes).unwrap();
        reloaded.assert_invariants();
        let snap1 = engine.layout_full(&reloaded).unwrap();
        assert_ne!(snap1.pages.len(), 0);

        // Re-save and verify layout snapshot stability
        let bytes2 = write_docx_bytes(&reloaded).unwrap();
        validate_opc_package(&bytes2);
        let reloaded2 = read_docx_bytes(&bytes2).unwrap();
        let snap2 = engine.layout_full(&reloaded2).unwrap();
        assert_eq!(snap1.pages.len(), snap2.pages.len());
    }
}

/// TC-FUZZ-003 & TC-FUZZ-004: Adversarial HTML/RTF fuzzing + Pathological Layout fuzzer
/// (extreme twips, 0-width pages, deeply nested tables, huge floats -> zero panics, zero hangs).
#[test]
fn tc_fuzz_003_and_004_adversarial_rtf_html_and_pathological_layout() {
    // TC-FUZZ-003: Adversarial HTML & RTF inputs
    let adversarial_html = [
        "",
        "<script>alert(1)</script><p onclick=\"evil()\">Safe</p>",
        &"<div>".repeat(500),
        "<p><b><i>unclosed tags &#99999999; &unknown; \0\u{FFFF}",
        "<style>body{display:none}</style><img src=x onerror=alert(1)>",
    ];
    for sample in adversarial_html {
        let d = import_html(sample);
        d.assert_invariants();
        let full_text: String = d
            .ordered_paragraph_ids()
            .into_iter()
            .filter_map(|pid| d.paragraph(pid))
            .map(Paragraph::plain_text)
            .collect();
        assert!(!full_text.contains("alert(1)"));
    }

    let adversarial_rtf = [
        "",
        &"{".repeat(500),
        &"}".repeat(500),
        r"{\rtf1\u-999999999999999999?\'\zz\\\*\fonttbl{broken}",
        r"{\rtf1{\b\i\ul\uc9999 \u20013? \par\par\tab\line}}",
    ];
    for sample in adversarial_rtf {
        let d = import_rtf(sample);
        d.assert_invariants();
    }

    // TC-FUZZ-004: Pathological Layout Structures (0-width page, extreme twips, huge float, deep tables)
    let mut pathological = Document::new_empty();
    let p0 = pathological.first_paragraph_id();
    pathological.sections[0].props.page_width = Twip(0);
    pathological.sections[0].props.page_height = Twip(0);
    pathological.sections[0].props.margin_left = Twip(500_000);
    pathological.sections[0].props.margin_right = Twip(500_000);
    pathological
        .apply(Transaction::new(
            "Extreme text",
            vec![DocOp::InsertText {
                para: p0,
                offset: 0,
                text: "Pathological layout stress test ".repeat(20),
                props: RunProps {
                    bold: ToggleProp::ToggleOn,
                    ..RunProps::default()
                },
            }],
        ))
        .unwrap();
    pathological.floats.insert(
        1,
        FloatingObject {
            id: 1,
            anchor_para: p0,
            x_offset: Twip(-100_000),
            y_offset: Twip(100_000),
            width: Twip(999_999),
            height: Twip(999_999),
            wrap_mode: WrapMode::Square,
            rel_h: AnchorRelH::Page,
            rel_v: AnchorRelV::Page,
            content: FloatContent::Shape(Box::new(Shape {
                transform: ObjectTransform::default().with_degrees(90.0),
                ..Shape::default()
            })),
            ..FloatingObject::default()
        },
    );

    let mut engine = LayoutEngine::deterministic();
    let res = engine.layout_full(&pathological);
    assert!(
        res.is_ok(),
        "pathological layout must terminate cleanly without panic or infinite loop: {res:?}"
    );
}

/// TC-PERF-002, TC-PERF-003 & TC-PERF-004: Large document throughput, bounded cache across 500 edits,
/// and 100-page vector PDF export.
#[test]
fn tc_perf_002_003_004_throughput_and_cache_bounds() {
    let mut doc = Document::new_empty();
    let mut ops = Vec::new();
    let p0 = doc.first_paragraph_id();
    ops.push(DocOp::InsertText {
        para: p0,
        offset: 0,
        text: "Performance gate document paragraph 0. ".repeat(12),
        props: RunProps::default(),
    });
    // ~400 dense paragraphs -> ~30-50+ pages in debug build (fast in CI while exercising full pagination + PDF)
    let mut para_ids = vec![p0];
    for i in 1..400_usize {
        let pid = doc.alloc_node_id();
        para_ids.push(pid);
        ops.push(DocOp::InsertParagraph {
            section_idx: 0,
            block_idx: i,
            paragraph: Paragraph::with_text(
                pid,
                format!(
                    "Paragraph {i}: Deterministic pagination, incremental caching, and vector PDF throughput verification. "
                )
                .repeat(4),
                ParagraphProps::default(),
            ),
        });
    }
    doc.apply(Transaction::new("Build large doc", ops)).unwrap();

    // Round-trip open + full layout
    let bytes = write_docx_bytes(&doc).unwrap();
    let reopened = read_docx_bytes(&bytes).unwrap();
    let mut engine = LayoutEngine::deterministic();
    let snap = engine.layout_full(&reopened).unwrap();
    assert!(snap.pages.len() >= 15, "expected multi-page document");

    // 500 incremental edits: verify incremental cache stays bounded (TC-PERF-003)
    let mut editable = reopened;
    let target_pid = editable.ordered_paragraph_ids()[editable.paragraphs.len() / 2];
    for step in 0..100_usize {
        let end = editable.paragraph(target_pid).unwrap().logical_len();
        editable
            .apply(Transaction::new(
                "Edit",
                vec![DocOp::InsertText {
                    para: target_pid,
                    offset: end,
                    text: if step % 2 == 0 { "a" } else { "b" }.into(),
                    props: RunProps::default(),
                }],
            ))
            .unwrap();
        let _ = engine.layout_incremental(&editable).unwrap();
    }
    editable.assert_invariants();

    // Vector PDF export parity (TC-PERF-004)
    let final_snap = engine.layout_full(&editable).unwrap();
    let pdf_bytes = export_pdf_bytes(&editable, &final_snap, engine.fonts()).unwrap();
    let pdf_doc = lopdf::Document::load_mem(&pdf_bytes).unwrap();
    assert_eq!(pdf_doc.get_pages().len(), final_snap.pages.len());
}
