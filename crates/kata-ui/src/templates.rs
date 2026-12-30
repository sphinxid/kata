use kata_model::{
    Alignment, Block, ColorValue, DocOp, Document, ListRef, MathExpr, Paragraph, ParagraphProps,
    Run, RunProps, ToggleProp, Transaction,
};
use kata_primitives::{Color, HalfPt, Twip};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum StarterTemplate {
    Blank,
    BusinessReport,
    ModernResume,
    AcademicPaper,
}

/// Builds a rich, Microsoft Word–style starter template ready for immediate editing.
pub fn build_template_document(kind: StarterTemplate) -> Document {
    match kind {
        StarterTemplate::Blank => Document::new_empty(),
        StarterTemplate::BusinessReport => build_business_report(),
        StarterTemplate::ModernResume => build_modern_resume(),
        StarterTemplate::AcademicPaper => build_academic_paper(),
    }
}

fn build_business_report() -> Document {
    let mut doc = Document::new_empty();
    let p0 = doc.first_paragraph_id();
    let p1 = doc.alloc_node_id();
    let p2 = doc.alloc_node_id();
    let p3 = doc.alloc_node_id();
    let p4 = doc.alloc_node_id();

    let _ = doc.apply(Transaction::new(
        "Business Report Template",
        vec![
            DocOp::SetParagraphProps {
                para: p0,
                props: ParagraphProps {
                    style_id: Some("Title".into()),
                    ..ParagraphProps::default()
                },
            },
            DocOp::InsertText {
                para: p0,
                offset: 0,
                text: "Q4 2026 Executive Business Report".into(),
                props: RunProps {
                    color: Some(ColorValue::Rgb(Color::rgb(0x18, 0x5A, 0xBD))),
                    ..RunProps::default()
                },
            },
            DocOp::InsertParagraph {
                section_idx: 0,
                block_idx: 1,
                paragraph: Paragraph::with_text(
                    p1,
                    "Prepared by Strategy & Operations — Confidential",
                    ParagraphProps {
                        space_after: Some(Twip(240)),
                        ..ParagraphProps::default()
                    },
                ),
            },
            DocOp::InsertParagraph {
                section_idx: 0,
                block_idx: 2,
                paragraph: Paragraph::with_text(
                    p2,
                    "1. Executive Summary",
                    ParagraphProps {
                        style_id: Some("Heading1".into()),
                        ..ParagraphProps::default()
                    },
                ),
            },
            DocOp::InsertParagraph {
                section_idx: 0,
                block_idx: 3,
                paragraph: Paragraph::with_text(
                    p3,
                    "Revenue grew 28% year-over-year while infrastructure latency dropped below 12 ms across all regional deployments. The table below summarizes key quarterly metrics.",
                    ParagraphProps::default(),
                ),
            },
            DocOp::InsertParagraph {
                section_idx: 0,
                block_idx: 4,
                paragraph: Paragraph::with_text(
                    p4,
                    "2. Financial Highlights",
                    ParagraphProps {
                        style_id: Some("Heading1".into()),
                        ..ParagraphProps::default()
                    },
                ),
            },
        ],
    ));

    if let Ok(tid) = doc.insert_table_grid(0, 5, 4, 3, vec![Twip(3600), Twip(2700), Twip(2700)]) {
        let data = [
            ["Metric", "Q3 2026", "Q4 2026"],
            ["Annual Recurring Revenue", "$4.2M", "$5.4M"],
            ["Active Enterprise Seats", "18,400", "24,950"],
            ["Net Dollar Retention", "118%", "124%"],
        ];
        if let Some(tbl) = doc.tables.get_mut(&tid)
            && let Some(r0) = tbl.rows.first_mut()
        {
            r0.is_header = true;
            for cell in &mut r0.cells {
                cell.shading = Some(ColorValue::Rgb(Color::rgb(0xE8, 0xF1, 0xFC)));
            }
        }
        let cell_pids: Vec<(usize, usize, kata_primitives::NodeId)> = doc
            .tables
            .get(&tid)
            .map(|t| {
                let mut v = Vec::new();
                for (ri, row) in t.rows.iter().enumerate() {
                    for (ci, cell) in row.cells.iter().enumerate() {
                        if let Some(Block::Paragraph(pid)) = cell.blocks.first() {
                            v.push((ri, ci, *pid));
                        }
                    }
                }
                v
            })
            .unwrap_or_default();

        let mut cell_ops = Vec::new();
        for (ri, ci, pid) in cell_pids {
            let props = if ri == 0 {
                RunProps {
                    bold: ToggleProp::ToggleOn,
                    color: Some(ColorValue::Rgb(Color::rgb(0x18, 0x5A, 0xBD))),
                    ..RunProps::default()
                }
            } else {
                RunProps::default()
            };
            cell_ops.push(DocOp::InsertText {
                para: pid,
                offset: 0,
                text: data[ri][ci].to_string(),
                props,
            });
        }
        let _ = doc.apply(Transaction::new("Fill table", cell_ops));
    }

    doc.undo_stack = kata_model::UndoStack::default();
    doc
}

fn build_modern_resume() -> Document {
    let mut doc = Document::new_empty();
    let p0 = doc.first_paragraph_id();
    let p1 = doc.alloc_node_id();
    let p2 = doc.alloc_node_id();
    let p3 = doc.alloc_node_id();
    let p4 = doc.alloc_node_id();
    let p5 = doc.alloc_node_id();

    let _ = doc.apply(Transaction::new(
        "Resume Template",
        vec![
            DocOp::SetParagraphProps {
                para: p0,
                props: ParagraphProps {
                    alignment: Some(Alignment::Center),
                    space_after: Some(Twip(60)),
                    ..ParagraphProps::default()
                },
            },
            DocOp::InsertText {
                para: p0,
                offset: 0,
                text: "ALEXANDER CHEN".into(),
                props: RunProps {
                    bold: ToggleProp::ToggleOn,
                    size: Some(HalfPt(44)),
                    color: Some(ColorValue::Rgb(Color::rgb(0x18, 0x5A, 0xBD))),
                    ..RunProps::default()
                },
            },
            DocOp::InsertParagraph {
                section_idx: 0,
                block_idx: 1,
                paragraph: Paragraph::with_text(
                    p1,
                    "Principal Systems Engineer  •  San Francisco, CA  •  alex@example.com",
                    ParagraphProps {
                        alignment: Some(Alignment::Center),
                        space_after: Some(Twip(240)),
                        ..ParagraphProps::default()
                    },
                ),
            },
            DocOp::InsertParagraph {
                section_idx: 0,
                block_idx: 2,
                paragraph: Paragraph::with_text(
                    p2,
                    "Experience",
                    ParagraphProps {
                        style_id: Some("Heading1".into()),
                        ..ParagraphProps::default()
                    },
                ),
            },
            DocOp::InsertParagraph {
                section_idx: 0,
                block_idx: 3,
                paragraph: Paragraph::with_text(
                    p3,
                    "Architected a deterministic pure-Rust document layout and rendering engine handling 500-page documents at 120 fps.",
                    ParagraphProps {
                        list_ref: Some(ListRef { num_id: 1, ilvl: 0 }),
                        ..ParagraphProps::default()
                    },
                ),
            },
            DocOp::InsertParagraph {
                section_idx: 0,
                block_idx: 4,
                paragraph: Paragraph::with_text(
                    p4,
                    "Delivered lossless ECMA-376 OOXML interoperability with zero data loss across 100+ enterprise templates.",
                    ParagraphProps {
                        list_ref: Some(ListRef { num_id: 1, ilvl: 0 }),
                        ..ParagraphProps::default()
                    },
                ),
            },
            DocOp::InsertParagraph {
                section_idx: 0,
                block_idx: 5,
                paragraph: Paragraph::with_text(
                    p5,
                    "Education — B.S. Computer Science, University of California",
                    ParagraphProps {
                        style_id: Some("Heading2".into()),
                        ..ParagraphProps::default()
                    },
                ),
            },
        ],
    ));

    doc.undo_stack = kata_model::UndoStack::default();
    doc
}

fn build_academic_paper() -> Document {
    let mut doc = Document::new_empty();
    let p0 = doc.first_paragraph_id();
    let p1 = doc.alloc_node_id();
    let p2 = doc.alloc_node_id();
    let p3 = doc.alloc_node_id();

    let eq = MathExpr::parse_linear(r"\int_{0}^{\infty} e^{-x^2} dx = \frac{\sqrt{\pi}}{2}");

    let _ = doc.apply(Transaction::new(
        "Academic Paper Template",
        vec![
            DocOp::SetParagraphProps {
                para: p0,
                props: ParagraphProps {
                    style_id: Some("Title".into()),
                    alignment: Some(Alignment::Center),
                    ..ParagraphProps::default()
                },
            },
            DocOp::InsertText {
                para: p0,
                offset: 0,
                text: "Deterministic Pagination in Pure Rust".into(),
                props: RunProps::default(),
            },
            DocOp::InsertParagraph {
                section_idx: 0,
                block_idx: 1,
                paragraph: Paragraph::with_text(
                    p1,
                    "1. Mathematical Formulation",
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
                    p2,
                    "Consider the classical Gaussian integral rendered natively with Kata's OMML equation layout engine:",
                    ParagraphProps::default(),
                ),
            },
            DocOp::InsertParagraph {
                section_idx: 0,
                block_idx: 3,
                paragraph: Paragraph {
                    id: p3,
                    props: ParagraphProps::default(),
                    runs: vec![Run::math(eq, true, RunProps::default())],
                    hyperlinks: Vec::new(),
                    passthrough: None,
                    revision: kata_model::ParagraphRevision::default(),
                },
            },
        ],
    ));

    doc.undo_stack = kata_model::UndoStack::default();
    doc
}
