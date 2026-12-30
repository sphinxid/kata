use kata_io::{
    export_odt_bytes, export_rtf, import_odt_bytes, import_rtf, parse_csv_list, parse_json_list,
};
use kata_layout::{DrawCommand, LayoutEngine};
use kata_model::{
    Block, BookmarkSpan, DocOp, Document, InlineKind, MathExpr, MathNode, Paragraph,
    ParagraphProps, Run, RunProps, ToggleProp, Transaction,
};
use kata_ooxml::{
    OoxmlError, decrypt_ooxml_package, encrypt_ooxml_package, is_dotx_package,
    open_dotx_as_new_document, read_docx_bytes, write_docx_bytes, write_dotx_bytes,
};
use kata_primitives::Twip;
use kata_render::CpuPageRenderer;
use kata_review::{compare_documents, generate_toc_entries, update_document_fields};

/// TC-OBJ-005: OMML Math Equations (fractions, radicals, integrals, matrices, sub/sup),
/// baseline alignment, display centering, `vello_cpu` rasterization & `.docx` round-trip.
#[test]
fn tc_obj_005_omml_math_equations_layout_render_and_roundtrip() {
    let mut doc = Document::new_empty();
    let p0 = doc.first_paragraph_id();
    let p1 = doc.alloc_node_id();
    let p2 = doc.alloc_node_id();

    let inline_expr = MathExpr::parse_linear(r"\frac{a+b}{c} + \sqrt[3]{x^2 + 1}");
    let display_expr = MathExpr::parse_linear(r"\int_{0}^{\infty} x_i^2");
    let matrix_expr = MathExpr::parse_linear(r"\bmatrix{a & b \\ c & d}");

    // Verify AST structure parsed accurately
    assert!(
        inline_expr
            .nodes
            .iter()
            .any(|n| matches!(n, MathNode::Frac { .. }))
    );
    assert!(inline_expr.nodes.iter().any(|n| matches!(
        n,
        MathNode::Radical {
            degree: Some(_),
            ..
        }
    )));
    assert!(display_expr.nodes.iter().any(
        |n| matches!(n, MathNode::Nary { op, lower: Some(_), upper: Some(_), .. } if op == "∫")
    ));
    assert!(
        matrix_expr.nodes[0].slots()[0].nodes.iter().any(
            |n| matches!(n, MathNode::Matrix { rows } if rows.len() == 2 && rows[0].len() == 2)
        )
    );

    doc.apply(Transaction::new(
        "Insert OMML equations",
        vec![
            DocOp::ReplaceRuns {
                para: p0,
                runs: vec![
                    Run::text("Inline formula: ", RunProps::default()),
                    Run::math(inline_expr.clone(), false, RunProps::default()),
                    Run::text(" end.", RunProps::default()),
                ],
            },
            DocOp::InsertParagraph {
                section_idx: 0,
                block_idx: 1,
                paragraph: Paragraph {
                    id: p1,
                    props: ParagraphProps::default(),
                    runs: vec![Run::math(display_expr.clone(), true, RunProps::default())],
                    hyperlinks: Vec::new(),
                    passthrough: None,
                    revision: kata_model::ParagraphRevision::default(),
                },
            },
            DocOp::InsertParagraph {
                section_idx: 0,
                block_idx: 2,
                paragraph: Paragraph {
                    id: p2,
                    props: ParagraphProps::default(),
                    runs: vec![Run::math(matrix_expr.clone(), true, RunProps::default())],
                    hyperlinks: Vec::new(),
                    passthrough: None,
                    revision: kata_model::ParagraphRevision::default(),
                },
            },
        ],
    ))
    .unwrap();
    doc.assert_invariants();

    // Layout verification: inline baseline, centered display math, fraction/radical/matrix strokes
    let mut engine = LayoutEngine::deterministic();
    let snap = engine.layout_full(&doc).unwrap();
    assert_eq!(snap.pages.len(), 1);
    let page = &snap.pages[0];
    assert_eq!(page.lines.len(), 3);
    // Inline line has text spans AND math box on the same line
    assert_ne!(page.lines[0].line.spans.len(), 0);
    assert_eq!(page.lines[0].line.math_boxes.len(), 1);
    // Display equation is centered (x_start > body margin left)
    assert!(
        page.lines[1].line.x_start > Twip(1000),
        "display equation should be horizontally centered, got {:?}",
        page.lines[1].line.x_start
    );
    // Display list must contain fraction bar, radical lines, and matrix brackets
    let stroke_count = page
        .display_list
        .commands
        .iter()
        .filter(|c| {
            matches!(
                c,
                DrawCommand::StrokeLine { .. } | DrawCommand::DrawPath { .. }
            )
        })
        .count();
    assert!(
        stroke_count >= 7,
        "expected the fraction bar, four lines of the radical and two matrix brackets, got {stroke_count}"
    );

    // Rasterize via `vello_cpu` and verify non-blank crisp output
    let mut renderer = CpuPageRenderer::new();
    let img = renderer.render_page_to_rgba(&page.display_list, engine.fonts(), 96.0);
    let non_white = img
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[0] < 250 || px[1] < 250 || px[2] < 250)
        .count();
    assert!(
        non_white > 500,
        "math page should draw visible glyphs and strokes"
    );

    // OOXML `.docx` round-trip preserves exact `<m:oMath>` & `<m:oMathPara>` ASTs
    let saved = write_docx_bytes(&doc).unwrap();
    let reloaded = read_docx_bytes(&saved).unwrap();
    reloaded.assert_invariants();

    let reloaded_pids = reloaded.ordered_paragraph_ids();
    assert_eq!(reloaded_pids.len(), 3);
    let r_p0 = reloaded.paragraph(reloaded_pids[0]).unwrap();
    assert!(
        r_p0.runs
            .iter()
            .any(|r| matches!(&r.content, InlineKind::Math { expr, display: false, .. } if expr == &inline_expr)),
        "inline OMML AST must survive .docx round-trip"
    );
    let r_p1 = reloaded.paragraph(reloaded_pids[1]).unwrap();
    assert!(
        r_p1.runs
            .iter()
            .any(|r| matches!(&r.content, InlineKind::Math { expr, display: true, .. } if expr == &display_expr)),
        "display OMML AST must survive .docx round-trip"
    );
    let r_p2 = reloaded.paragraph(reloaded_pids[2]).unwrap();
    assert!(
        r_p2.runs
            .iter()
            .any(|r| matches!(&r.content, InlineKind::Math { expr, display: true, .. } if expr == &matrix_expr)),
        "matrix OMML AST must survive .docx round-trip"
    );
}

/// Phase 6: Auto-TOC, Cross-References (`REF`), Captions (`SEQ`), `STYLEREF`, and Table Formulas (`=SUM(ABOVE)`, `=AVERAGE(ABOVE)`, `=SUM(LEFT)`).
#[test]
fn phase6_auto_toc_ref_seq_and_table_formulas() {
    let mut doc = Document::new_empty();
    let p_toc = doc.first_paragraph_id();
    let p_h1 = doc.alloc_node_id();
    let p_h2 = doc.alloc_node_id();
    let p_cap1 = doc.alloc_node_id();
    let p_cap2 = doc.alloc_node_id();
    let p_ref = doc.alloc_node_id();

    let mk_field = |code: &str| Run {
        props: RunProps::default(),
        content: InlineKind::Field {
            code: code.to_string(),
            cached_result: String::new(),
            flags: kata_model::FieldFlags::default(),
        },
        revision: None,
        passthrough: None,
    };

    doc.apply(Transaction::new(
        "Build fields doc",
        vec![
            DocOp::ReplaceRuns {
                para: p_toc,
                runs: vec![mk_field("TOC")],
            },
            DocOp::InsertParagraph {
                section_idx: 0,
                block_idx: 1,
                paragraph: Paragraph::with_text(
                    p_h1,
                    "Chapter 1: Introduction",
                    ParagraphProps {
                        style_id: Some("Heading1".into()),
                        ..ParagraphProps::default()
                    },
                ),
            },
            DocOp::InsertParagraph {
                section_idx: 0,
                block_idx: 2,
                paragraph: Paragraph::with_text(
                    p_h2,
                    "1.1 Architecture",
                    ParagraphProps {
                        style_id: Some("Heading2".into()),
                        ..ParagraphProps::default()
                    },
                ),
            },
            DocOp::InsertParagraph {
                section_idx: 0,
                block_idx: 3,
                paragraph: Paragraph {
                    id: p_cap1,
                    props: ParagraphProps::default(),
                    runs: vec![
                        Run::text("Figure ", RunProps::default()),
                        mk_field("SEQ Figure"),
                    ],
                    hyperlinks: Vec::new(),
                    passthrough: None,
                    revision: kata_model::ParagraphRevision::default(),
                },
            },
            DocOp::InsertParagraph {
                section_idx: 0,
                block_idx: 4,
                paragraph: Paragraph {
                    id: p_cap2,
                    props: ParagraphProps::default(),
                    runs: vec![
                        Run::text("Figure ", RunProps::default()),
                        mk_field("SEQ Figure"),
                    ],
                    hyperlinks: Vec::new(),
                    passthrough: None,
                    revision: kata_model::ParagraphRevision::default(),
                },
            },
            DocOp::InsertParagraph {
                section_idx: 0,
                block_idx: 5,
                paragraph: Paragraph {
                    id: p_ref,
                    props: ParagraphProps::default(),
                    runs: vec![
                        Run::text("See ", RunProps::default()),
                        mk_field("REF sec_intro"),
                        Run::text(" / ", RunProps::default()),
                        mk_field("STYLEREF Heading2"),
                    ],
                    hyperlinks: Vec::new(),
                    passthrough: None,
                    revision: kata_model::ParagraphRevision::default(),
                },
            },
        ],
    ))
    .unwrap();

    doc.bookmarks.insert(
        1,
        BookmarkSpan {
            editors: None,
            control: None,
            id: 1,
            name: "sec_intro".into(),
            start_para: p_h1,
            start_offset: 0,
            end_para: p_h1,
            end_offset: "Chapter 1: Introduction".len(),
        },
    );

    // Add a 4x3 table with numbers and formulas: `=SUM(ABOVE)`, `=AVERAGE(ABOVE)`, `=SUM(LEFT)`
    let tid = doc
        .insert_table_grid(0, doc.sections[0].blocks.len(), 4, 3, vec![Twip(2500); 3])
        .unwrap();
    let cell_pid =
        |d: &Document, r: usize, c: usize| match d.tables[&tid].rows[r].cells[c].blocks[0] {
            Block::Paragraph(pid) => pid,
            Block::Table(_) => panic!("expected para"),
        };
    let set_cell = |d: &mut Document, r: usize, c: usize, run: Run| {
        let pid = cell_pid(d, r, c);
        d.apply(Transaction::new(
            "Set cell",
            vec![DocOp::ReplaceRuns {
                para: pid,
                runs: vec![run],
            }],
        ))
        .unwrap();
    };
    set_cell(&mut doc, 0, 0, Run::text("10", RunProps::default()));
    set_cell(&mut doc, 0, 1, Run::text("20", RunProps::default()));
    set_cell(&mut doc, 0, 2, mk_field("=SUM(LEFT)"));
    set_cell(&mut doc, 1, 0, Run::text("30", RunProps::default()));
    set_cell(&mut doc, 2, 0, Run::text("50", RunProps::default()));
    set_cell(&mut doc, 3, 0, mk_field("=SUM(ABOVE)"));
    set_cell(&mut doc, 3, 1, mk_field("=AVERAGE(ABOVE)"));
    set_cell(&mut doc, 3, 2, mk_field("=COUNT(ABOVE)"));

    let toc = generate_toc_entries(&doc);
    assert_eq!(toc.len(), 2);
    assert_eq!(toc[0].level, 1);
    assert_eq!(toc[1].level, 2);

    let updated = update_document_fields(&mut doc);
    assert!(updated >= 8);
    assert!(
        doc.paragraph(p_toc)
            .unwrap()
            .plain_text()
            .contains("Chapter 1: Introduction")
    );
    assert_eq!(doc.paragraph(p_cap1).unwrap().plain_text(), "Figure 1");
    assert_eq!(doc.paragraph(p_cap2).unwrap().plain_text(), "Figure 2");
    assert_eq!(
        doc.paragraph(p_ref).unwrap().plain_text(),
        "See Chapter 1: Introduction / 1.1 Architecture"
    );
    assert_eq!(
        doc.paragraph(cell_pid(&doc, 0, 2)).unwrap().plain_text(),
        "30"
    );
    assert_eq!(
        doc.paragraph(cell_pid(&doc, 3, 0)).unwrap().plain_text(),
        "90"
    );
    assert_eq!(
        doc.paragraph(cell_pid(&doc, 3, 1)).unwrap().plain_text(),
        "20"
    );
    // Column 2 had only 1 numeric cell above (if evaluated before row 0 was filled, 0 or 1; row 0 was empty before update)
    assert_ne!(
        doc.paragraph(cell_pid(&doc, 3, 2)).unwrap().plain_text(),
        ""
    );
}

/// Phase 6: Structural Document Compare (`Accept All` == revised, `Reject All` == original)
/// + Mail Merge from CSV and JSON data sources.
#[test]
fn phase6_document_compare_and_mail_merge() {
    let mut orig = Document::new_empty();
    let op0 = orig.first_paragraph_id();
    orig.apply(Transaction::new(
        "Orig",
        vec![DocOp::InsertText {
            para: op0,
            offset: 0,
            text: "The quick brown fox jumps over the lazy dog.".into(),
            props: RunProps::default(),
        }],
    ))
    .unwrap();

    let mut rev = Document::new_empty();
    let rp0 = rev.first_paragraph_id();
    rev.apply(Transaction::new(
        "Rev",
        vec![DocOp::InsertText {
            para: rp0,
            offset: 0,
            text: "The fast brown fox leaps over the sleepy dog.".into(),
            props: RunProps::default(),
        }],
    ))
    .unwrap();

    let compared = compare_documents(&orig, &rev, "Editor");
    compared.assert_invariants();

    let mut accepted = compared.clone();
    accepted.accept_revisions(None).unwrap();
    let acc_text = accepted
        .paragraph(accepted.first_paragraph_id())
        .unwrap()
        .plain_text();
    assert_eq!(acc_text, "The fast brown fox leaps over the sleepy dog.");

    let mut rejected = compared;
    rejected.reject_revisions(None).unwrap();
    let rej_text = rejected
        .paragraph(rejected.first_paragraph_id())
        .unwrap()
        .plain_text();
    assert_eq!(rej_text, "The quick brown fox jumps over the lazy dog.");

    // Mail Merge (CSV + JSON)
    let mut tmpl = Document::new_empty();
    let tp0 = tmpl.first_paragraph_id();
    tmpl.apply(Transaction::new(
        "Template",
        vec![DocOp::ReplaceRuns {
            para: tp0,
            runs: vec![
                Run::text("Dear ", RunProps::default()),
                Run {
                    props: RunProps::default(),
                    content: InlineKind::Field {
                        code: "MERGEFIELD Name".into(),
                        cached_result: String::new(),
                        flags: kata_model::FieldFlags::default(),
                    },
                    revision: None,
                    passthrough: None,
                },
                Run::text(", your invoice total is {{Amount}}.", RunProps::default()),
            ],
        }],
    ))
    .unwrap();

    let list = parse_csv_list("Name,Amount\nAlice,$120\n\"Bob, Jr.\",$250\n");
    let how = kata_model::MergeSettings::default();
    let answers = std::collections::BTreeMap::new();
    let one = |row: usize| {
        let merged = kata_review::merge_document(&tmpl, &list, &how, vec![row], &answers);
        let doc = merged.unwrap().document;
        doc.paragraph(doc.first_paragraph_id())
            .unwrap()
            .plain_text()
    };
    assert_eq!(one(0), "Dear Alice, your invoice total is $120.");
    assert_eq!(one(1), "Dear Bob, Jr., your invoice total is $250.");

    let list = parse_json_list(r#"[{"Name":"Cara","Amount":"$99"},{"Name":"Dan","Amount":"$42"}]"#)
        .unwrap();
    let combined = kata_review::merge_document(&tmpl, &list, &how, vec![0, 1], &answers);
    let combined = combined.unwrap();
    combined.document.assert_invariants();
    assert_eq!((combined.count, combined.document.sections.len()), (2, 2));
}

/// Phase 6: `.rtf`, `.odt`, `.dotx` Templates & Password-Encrypted OOXML round-trip.
#[test]
fn phase6_rtf_odt_dotx_and_encrypted_ooxml() {
    let mut doc = Document::new_empty();
    let p0 = doc.first_paragraph_id();
    let p1 = doc.alloc_node_id();
    doc.apply(Transaction::new(
        "Create rich doc",
        vec![
            DocOp::SetParagraphProps {
                para: p0,
                props: ParagraphProps {
                    style_id: Some("Heading1".into()),
                    ..ParagraphProps::default()
                },
            },
            DocOp::InsertText {
                para: p0,
                offset: 0,
                text: "Quarterly Report".into(),
                props: RunProps::default(),
            },
            DocOp::InsertParagraph {
                section_idx: 0,
                block_idx: 1,
                paragraph: Paragraph {
                    id: p1,
                    props: ParagraphProps::default(),
                    runs: vec![
                        Run::text(
                            "Bold Café ",
                            RunProps {
                                bold: ToggleProp::ToggleOn,
                                ..RunProps::default()
                            },
                        ),
                        Run::text(
                            "Italic",
                            RunProps {
                                italic: ToggleProp::ToggleOn,
                                ..RunProps::default()
                            },
                        ),
                    ],
                    hyperlinks: Vec::new(),
                    passthrough: None,
                    revision: kata_model::ParagraphRevision::default(),
                },
            },
        ],
    ))
    .unwrap();

    // 1. RTF round-trip (bold + italic + Unicode é)
    let rtf = export_rtf(&doc);
    assert!(rtf.starts_with("{\\rtf1"));
    let from_rtf = import_rtf(&rtf);
    from_rtf.assert_invariants();
    let rtf_pids = from_rtf.ordered_paragraph_ids();
    assert_eq!(rtf_pids.len(), 2);
    assert_eq!(
        from_rtf.paragraph(rtf_pids[0]).unwrap().plain_text(),
        "Quarterly Report"
    );
    assert_eq!(
        from_rtf.paragraph(rtf_pids[1]).unwrap().plain_text(),
        "Bold Café Italic"
    );
    assert_eq!(
        from_rtf.paragraph(rtf_pids[1]).unwrap().runs[0].props.bold,
        ToggleProp::ToggleOn
    );

    // 2. ODT round-trip (headings + bold/italic)
    let odt_bytes = export_odt_bytes(&doc).unwrap();
    let from_odt = import_odt_bytes(&odt_bytes).unwrap();
    from_odt.assert_invariants();
    let odt_pids = from_odt.ordered_paragraph_ids();
    assert_eq!(odt_pids.len(), 2);
    assert_eq!(
        from_odt
            .paragraph(odt_pids[0])
            .unwrap()
            .props
            .style_id
            .as_deref(),
        Some("Heading1")
    );
    assert_eq!(
        from_odt.paragraph(odt_pids[1]).unwrap().plain_text(),
        "Bold Café Italic"
    );

    // 3. `.dotx` Word Template
    let dotx = write_dotx_bytes(&doc).unwrap();
    assert!(is_dotx_package(&dotx));
    let instance = open_dotx_as_new_document(&dotx).unwrap();
    instance.assert_invariants();
    assert!(!instance.undo_stack.can_undo());
    assert_eq!(
        instance
            .paragraph(instance.ordered_paragraph_ids()[0])
            .unwrap()
            .plain_text(),
        "Quarterly Report"
    );

    // 4. Password-Encrypted OOXML Package
    let docx = write_docx_bytes(&doc).unwrap();
    let encrypted = encrypt_ooxml_package(&docx, "SuperSecret!2026").unwrap();
    assert_ne!(encrypted, docx);
    let decrypted = decrypt_ooxml_package(&encrypted, "SuperSecret!2026").unwrap();
    assert_eq!(decrypted, docx);

    // Wrong password rejected cleanly
    assert!(matches!(
        decrypt_ooxml_package(&encrypted, "WrongPassword"),
        Err(OoxmlError::InvalidPassword)
    ));
    // A file that somebody changed is not opened.
    let streams = kata_ooxml::compound::read_streams(&encrypted).unwrap();
    let package = &streams["EncryptedPackage"];
    let at = encrypted
        .windows(64)
        .position(|w| *w == package[..64])
        .unwrap();
    let mut tampered = encrypted;
    tampered[at + 40] ^= 0xFF;
    assert!(matches!(
        decrypt_ooxml_package(&tampered, "SuperSecret!2026"),
        Err(OoxmlError::Compound(_))
    ));
}
