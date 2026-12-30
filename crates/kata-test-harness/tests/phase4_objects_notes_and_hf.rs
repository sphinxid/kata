use kata_io::export_pdf_bytes;
use kata_layout::{DrawCommand, LayoutEngine};
use kata_model::shape::{Fill, Shape};
use kata_model::{
    AnchorRelH, AnchorRelV, Block, DocOp, Document, FloatContent, FloatingObject,
    HeaderFooterStory, ImageCrop, InlineKind, LineSpacing, NoteStory, ObjectTransform, Paragraph,
    ParagraphProps, Run, RunProps, SectionProps, Transaction, WrapMode,
};
use kata_primitives::{Color, Emu, Twip};
use kata_render::CpuPageRenderer;
use kata_test_harness::DocBuilder;

fn make_test_png(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, width, height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().unwrap();
        let mut data = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..(width * height) {
            data.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
        writer.write_image_data(&data).unwrap();
    }
    out
}

/// TC-OBJ-001: Inline Image Height Expansion, Crop, `LineSpacing::Exact`, `vello_cpu` Render & PDF Embed
#[test]
fn tc_obj_001_inline_image_crop_and_render() {
    let png_bytes = make_test_png(40, 40, [0x20, 0x80, 0xE0]);
    let mut doc = Document::new_empty();
    doc.media.insert("img1.png".into(), png_bytes);
    let p0 = doc.first_paragraph_id();

    let img_run = Run {
        props: RunProps::default(),
        content: InlineKind::InlineImage {
            media_id: "img1.png".into(),
            width: Emu::from_inches(1.0),
            height: Emu::from_inches(1.0), // 1440 twips tall!
            crop: ImageCrop {
                left_permille: 200,
                top_permille: 200,
                right_permille: 0,
                bottom_permille: 0,
            },
            alt: "Blue Square".into(),
            transform: ObjectTransform::default(),
            format: Box::default(),
        },
        revision: None,
        passthrough: None,
    };

    doc.apply(Transaction::new(
        "insert inline image",
        vec![DocOp::ReplaceRuns {
            para: p0,
            runs: vec![Run::text("Before ", RunProps::default()), img_run],
        }],
    ))
    .unwrap();
    doc.assert_invariants();

    let mut engine = LayoutEngine::deterministic();
    let snap = engine.layout_full(&doc).unwrap();
    // Line box height MUST expand to >= 1440 twips to fit 1-inch inline image
    assert!(snap.pages[0].lines[0].line.height >= Twip(1440));
    assert!(
        snap.pages[0].display_list.commands.iter().any(
            |c| matches!(c, DrawCommand::DrawImage { media_id, .. } if media_id == "img1.png")
        )
    );

    // Render with `vello_cpu` media support -> must paint blue image pixels!
    let mut renderer = CpuPageRenderer::new();
    let rgba = renderer.render_page_with_media_to_rgba(
        &snap.pages[0].display_list,
        engine.fonts(),
        &doc.media,
        72.0,
    );
    let blue_pixels = rgba
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[2] > 180 && px[0] < 80)
        .count();
    assert!(
        blue_pixels > 500,
        "expected crisp rendered blue image pixels, found {blue_pixels}"
    );

    // Export to PDF with embedded PNG cleanly
    let pdf_bytes = export_pdf_bytes(&doc, &snap, engine.fonts()).unwrap();
    assert!(pdf_bytes.starts_with(b"%PDF-"));

    // With LineSpacing::Exact(14pt = 280 twip), line height stays strictly 280 twips!
    doc.apply(Transaction::new(
        "exact line spacing",
        vec![DocOp::SetParagraphProps {
            para: p0,
            props: ParagraphProps {
                line_spacing: Some(LineSpacing::Exact(Twip(280))),
                ..ParagraphProps::default()
            },
        }],
    ))
    .unwrap();
    let snap_exact = engine.layout_full(&doc).unwrap();
    assert_eq!(snap_exact.pages[0].lines[0].line.height, Twip(280));
}

/// TC-OBJ-002, TC-OBJ-003 & TC-OBJ-004: Float Wrap Modes, Anchor Page Migration & Rich `TextBox`
#[test]
fn tc_obj_002_to_004_floats_wrapping_migration_and_textbox() {
    let mut doc = DocBuilder::new()
        .paragraph(
            "This paragraph demonstrates square text wrapping around a floating image anchored at the start of the paragraph. ".repeat(6),
            ParagraphProps::default(),
        )
        .build();
    doc.media.insert(
        "float.png".into(),
        make_test_png(32, 32, [0xE0, 0x40, 0x20]),
    );
    let p0 = doc.first_paragraph_id();

    let mut engine = LayoutEngine::deterministic();
    let baseline_lines = engine.layout_full(&doc).unwrap().pages[0].lines.len();

    // Square wrapping narrows lines beside the 3-inch float -> produces MORE wrapped lines!
    let float_sq = FloatingObject {
        id: 1,
        anchor_para: p0,
        x_offset: Twip::ZERO,
        y_offset: Twip::ZERO,
        width: Twip::from_inches(3.0),
        height: Twip::from_inches(1.5),
        wrap_mode: WrapMode::Square,
        rel_h: AnchorRelH::Margin,
        rel_v: AnchorRelV::Paragraph,
        content: FloatContent::Image {
            media_id: "float.png".into(),
            crop: ImageCrop::default(),
            alt: "Figure 1".into(),
            transform: ObjectTransform::default(),
            format: Box::default(),
        },
        ..FloatingObject::default()
    };
    doc.apply(Transaction::new(
        "add square float",
        vec![DocOp::UpsertFloat {
            float: float_sq.clone(),
            owned_paragraphs: Vec::new(),
            owned_tables: Vec::new(),
        }],
    ))
    .unwrap();
    let snap_sq = engine.layout_full(&doc).unwrap();
    assert!(
        snap_sq.pages[0].lines.len() > baseline_lines,
        "Square float must narrow lines and increase wrapped line count"
    );
    assert_eq!(snap_sq.pages[0].floats[0].page_index, 0);

    // TopAndBottom wrapping pushes paragraph text vertically below the float!
    let mut float_tb = float_sq.clone();
    float_tb.wrap_mode = WrapMode::TopAndBottom;
    doc.apply(Transaction::new(
        "top and bottom",
        vec![DocOp::UpsertFloat {
            float: float_tb,
            owned_paragraphs: Vec::new(),
            owned_tables: Vec::new(),
        }],
    ))
    .unwrap();
    let snap_tb = engine.layout_full(&doc).unwrap();
    assert!(
        snap_tb.pages[0].lines[0].text_span().0
            >= snap_tb.pages[0].body_rect.y + Twip::from_inches(1.5)
    );

    // BehindText renders DrawImage BEFORE body DrawGlyphRun (`TC-OBJ-002`)
    let mut float_behind = float_sq;
    float_behind.wrap_mode = WrapMode::BehindText;
    doc.apply(Transaction::new(
        "behind text",
        vec![DocOp::UpsertFloat {
            float: float_behind,
            owned_paragraphs: Vec::new(),
            owned_tables: Vec::new(),
        }],
    ))
    .unwrap();
    let snap_behind = engine.layout_full(&doc).unwrap();
    let img_idx = snap_behind.pages[0]
        .display_list
        .commands
        .iter()
        .position(|c| matches!(c, DrawCommand::DrawImage { .. }))
        .unwrap();
    let txt_idx = snap_behind.pages[0]
        .display_list
        .commands
        .iter()
        .position(|c| matches!(c, DrawCommand::DrawGlyphRun { .. }))
        .unwrap();
    assert!(
        img_idx < txt_idx,
        "BehindText float must paint before body glyphs"
    );

    // TC-OBJ-004: Add a rich Floating TextBox with inner paragraph
    let tb_para_id = doc.alloc_node_id();
    doc.apply(Transaction::new(
        "add textbox",
        vec![DocOp::UpsertFloat {
            float: FloatingObject {
                id: 2,
                anchor_para: p0,
                x_offset: Twip::from_inches(4.0),
                y_offset: Twip(200),
                width: Twip::from_inches(2.0),
                height: Twip::from_inches(1.0),
                wrap_mode: WrapMode::InFrontOfText,
                rel_h: AnchorRelH::Margin,
                rel_v: AnchorRelV::Paragraph,
                content: FloatContent::Shape(Box::new(Shape {
                    fill: Fill::color(Color::rgb(0xFF, 0xFB, 0xE6)),
                    ..Shape::text_box(vec![Block::Paragraph(tb_para_id)])
                })),
                ..FloatingObject::default()
            },
            owned_paragraphs: vec![Paragraph::with_text(
                tb_para_id,
                "Callout TextBox Content",
                ParagraphProps::default(),
            )],
            owned_tables: Vec::new(),
        }],
    ))
    .unwrap();
    doc.assert_invariants();
    let snap_box = engine.layout_full(&doc).unwrap();
    assert!(
        snap_box.pages[0].display_list.commands.iter().any(
            |c| matches!(c, DrawCommand::DrawGlyphRun { text, .. } if text.contains("Callout"))
        )
    );

    // TC-OBJ-003: Insert 45 paragraphs BEFORE p0 so p0 flows onto Page 2 -> floats migrate to Page 2!
    let mut insert_ops = Vec::new();
    for i in 0..45 {
        let pid = doc.alloc_node_id();
        insert_ops.push(DocOp::InsertParagraph {
            section_idx: 0,
            block_idx: i,
            paragraph: Paragraph::with_text(
                pid,
                format!("Filler line {i}"),
                ParagraphProps::default(),
            ),
        });
    }
    doc.apply(Transaction::new("push anchor to page 2", insert_ops))
        .unwrap();
    let snap_migrated = engine.layout_full(&doc).unwrap();
    assert!(snap_migrated.pages.len() >= 2);
    assert_eq!(snap_migrated.pages[0].floats.len(), 0);
    assert_eq!(snap_migrated.pages[1].floats.len(), 2);
    assert_eq!(snap_migrated.pages[1].floats[0].page_index, 1);
}

/// TC-LAY-010: Dynamic Header & Footer Expansion (Different First Page & Odd/Even)
#[test]
fn tc_lay_010_dynamic_header_and_footer_expansion() {
    let mut doc = DocBuilder::new()
        .paragraph_runs(
            vec![
                Run::text("Page 1 Body", RunProps::default()),
                Run::page_break(RunProps::default()),
                Run::text("Page 2 Body", RunProps::default()),
                Run::page_break(RunProps::default()),
                Run::text("Page 3 Body", RunProps::default()),
            ],
            ParagraphProps::default(),
        )
        .build();

    // First-page header: 1 line; Even-page header (Page 2): 8 tall lines -> MUST push body top down!
    let h1_p = doc.alloc_node_id();
    let mut h_even_paras = Vec::new();
    let mut h_even_blocks = Vec::new();
    for i in 0..8 {
        let pid = doc.alloc_node_id();
        h_even_blocks.push(Block::Paragraph(pid));
        h_even_paras.push(Paragraph::with_text(
            pid,
            format!("Tall Even Header Line {i}"),
            ParagraphProps::default(),
        ));
    }
    let f_def_p = doc.alloc_node_id();

    let sec_props = SectionProps {
        different_first_page: true,
        different_odd_even: true,
        header_first: Some(1),
        header_even: Some(2),
        header_default: Some(1),
        footer_default: Some(1),
        ..SectionProps::default()
    };

    doc.apply(Transaction::new(
        "setup headers & footers",
        vec![
            DocOp::UpsertHeader {
                story: HeaderFooterStory {
                    id: 1,
                    blocks: vec![Block::Paragraph(h1_p)],
                },
                owned_paragraphs: vec![Paragraph::with_text(
                    h1_p,
                    "Compact Header",
                    ParagraphProps::default(),
                )],
            },
            DocOp::UpsertHeader {
                story: HeaderFooterStory {
                    id: 2,
                    blocks: h_even_blocks,
                },
                owned_paragraphs: h_even_paras,
            },
            DocOp::UpsertFooter {
                story: HeaderFooterStory {
                    id: 1,
                    blocks: vec![Block::Paragraph(f_def_p)],
                },
                owned_paragraphs: vec![Paragraph {
                    id: f_def_p,
                    props: ParagraphProps::default(),
                    runs: vec![
                        Run::text("Page ", RunProps::default()),
                        Run {
                            props: RunProps::default(),
                            content: InlineKind::Field {
                                code: "PAGE".into(),
                                cached_result: "1".into(),
                                flags: kata_model::FieldFlags::default(),
                            },
                            revision: None,
                            passthrough: None,
                        },
                    ],
                    hyperlinks: Vec::new(),
                    passthrough: None,
                    revision: kata_model::ParagraphRevision::default(),
                }],
            },
            DocOp::SetSectionProps {
                section_idx: 0,
                props: sec_props,
            },
        ],
    ))
    .unwrap();
    doc.assert_invariants();

    let mut engine = LayoutEngine::deterministic();
    let snap = engine.layout_full(&doc).unwrap();
    assert_eq!(snap.pages.len(), 3);
    // Page 2 (even) has 8-line header so its body_rect.y MUST be pushed significantly lower than Page 1!
    assert!(
        snap.pages[1].body_rect.y > snap.pages[0].body_rect.y + Twip(800),
        "8-line even header must push Page 2 body_rect.y downward (p1={:?}, p2={:?})",
        snap.pages[0].body_rect.y,
        snap.pages[1].body_rect.y
    );
    // Page 3 (odd) reverts to compact default header
    assert_eq!(snap.pages[2].body_rect.y, snap.pages[0].body_rect.y);
}

/// TC-LAY-011 & TC-LAY-012: Footnote Oscillation Trap & Multi-Page 40-Line Footnote Splitting
#[test]
fn tc_lay_011_and_012_footnotes_oscillation_and_splitting() {
    // 1. Footnote oscillation trap: compact page with ref on the exact last fitting line!
    let mut doc = Document::new_empty();
    let p0 = doc.first_paragraph_id();
    let fn1_p = doc.alloc_node_id();
    let filler_props = ParagraphProps {
        space_after: Some(Twip::ZERO),
        line_spacing: Some(LineSpacing::Exact(Twip(280))),
        ..ParagraphProps::default()
    };

    let mut ops = vec![
        DocOp::SetSectionProps {
            section_idx: 0,
            props: SectionProps {
                page_width: Twip::from_inches(6.0),
                page_height: Twip(3000), // body height = 1560 twips (~5 lines)
                margin_top: Twip(720),
                margin_bottom: Twip(720),
                ..SectionProps::default()
            },
        },
        DocOp::SetParagraphProps {
            para: p0,
            props: filler_props.clone(),
        },
        DocOp::InsertText {
            para: p0,
            offset: 0,
            text: "Line 0".into(),
            props: RunProps::default(),
        },
        DocOp::UpsertFootnote {
            note: NoteStory {
                id: 1,
                blocks: vec![Block::Paragraph(fn1_p)],
                mark: None,
            },
            owned_paragraphs: vec![Paragraph::with_text(
                fn1_p,
                "Three-line footnote text that would collide with the last line on page 1.",
                ParagraphProps::default(),
            )],
        },
    ];
    for i in 1..4 {
        let pid = doc.alloc_node_id();
        ops.push(DocOp::InsertParagraph {
            section_idx: 0,
            block_idx: i,
            paragraph: Paragraph::with_text(pid, format!("Line {i}"), filler_props.clone()),
        });
    }
    let trap_p = doc.alloc_node_id();
    ops.push(DocOp::InsertParagraph {
        section_idx: 0,
        block_idx: 4,
        paragraph: Paragraph {
            id: trap_p,
            props: filler_props,
            runs: vec![
                Run::text("Last line with footnote ref", RunProps::default()),
                Run::footnote_ref(1, RunProps::default()),
            ],
            hyperlinks: Vec::new(),
            passthrough: None,
            revision: kata_model::ParagraphRevision::default(),
        },
    });

    doc.apply(Transaction::new("oscillation trap", ops))
        .unwrap();
    let mut engine = LayoutEngine::deterministic();
    let snap = engine.layout_full(&doc).unwrap();
    // Must terminate cleanly without looping (`INV-13`) and place ref line + footnote cleanly on Page 2!
    assert_eq!(snap.pages.len(), 2);
    assert!(snap.pages[1].footnote_rect.is_some());

    // 2. TC-LAY-012: 40-line long footnote splits cleanly across Page 1 & Page 2 with continuation!
    let mut long_doc = Document::new_empty();
    let lp0 = long_doc.first_paragraph_id();
    let mut fn_blocks = Vec::new();
    let mut fn_paras = Vec::new();
    for i in 0..40 {
        let pid = long_doc.alloc_node_id();
        fn_blocks.push(Block::Paragraph(pid));
        fn_paras.push(Paragraph::with_text(
            pid,
            format!("Long footnote line #{i} explaining detailed legal citation."),
            ParagraphProps::default(),
        ));
    }
    long_doc
        .apply(Transaction::new(
            "40-line footnote",
            vec![
                DocOp::SetSectionProps {
                    section_idx: 0,
                    props: SectionProps {
                        page_height: Twip(6400),
                        margin_top: Twip(720),
                        margin_bottom: Twip(720),
                        ..SectionProps::default()
                    },
                },
                DocOp::ReplaceRuns {
                    para: lp0,
                    runs: vec![
                        Run::text("Body text referencing huge footnote", RunProps::default()),
                        Run::footnote_ref(1, RunProps::default()),
                    ],
                },
                DocOp::UpsertFootnote {
                    note: NoteStory {
                        id: 1,
                        blocks: fn_blocks,
                        mark: None,
                    },
                    owned_paragraphs: fn_paras,
                },
            ],
        ))
        .unwrap();
    let long_snap = engine.layout_full(&long_doc).unwrap();
    assert!(long_snap.pages.len() >= 2);
    assert!(long_snap.pages[0].footnote_rect.is_some());
    assert!(!long_snap.pages[0].has_footnote_continuation);
    assert!(long_snap.pages[1].footnote_rect.is_some());
    assert!(long_snap.pages[1].has_footnote_continuation);
}
