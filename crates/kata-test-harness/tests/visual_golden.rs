use std::time::Instant;

use kata_layout::LayoutEngine;
use kata_model::{
    Alignment, ColorValue, DocOp, LineSpacing, ParagraphProps, Run, RunProps, ToggleProp,
    Transaction, UnderlineStyle,
};
use kata_primitives::{Color, HalfPt, Line240};
use kata_render::{CpuPageRenderer, RenderBackend, diff_rgba_images, resolve_runtime_backend};
use kata_test_harness::{
    DocBuilder, TestApp, assert_golden_png, render_first_page_cpu, sha256_hex,
};
use kata_ui::{RibbonCommand, UiTheme};

/// TC-UI-007 & TC-UI-008: Headless `vello_cpu` Deterministic Rendering, Golden PNG Diff & Fallback
#[test]
fn tc_ui_007_and_008_visual_golden_and_cpu_determinism() {
    let doc = DocBuilder::new()
        .paragraph(
            "Kata Word Processor — Visual Golden Baseline",
            ParagraphProps {
                style_id: Some("Heading1".into()),
                alignment: Some(Alignment::Center),
                ..ParagraphProps::default()
            },
        )
        .paragraph_runs(
            vec![
                Run::text("Pure Rust typography with ", RunProps::default()),
                Run::text(
                    "bold",
                    RunProps {
                        bold: ToggleProp::ToggleOn,
                        ..RunProps::default()
                    },
                ),
                Run::text(", ", RunProps::default()),
                Run::text(
                    "italic",
                    RunProps {
                        italic: ToggleProp::ToggleOn,
                        ..RunProps::default()
                    },
                ),
                Run::text(", ", RunProps::default()),
                Run::text(
                    "underlined",
                    RunProps {
                        underline: Some(UnderlineStyle::Single),
                        color: Some(ColorValue::Rgb(Color::LINK_BLUE)),
                        ..RunProps::default()
                    },
                ),
                Run::text(", and ", RunProps::default()),
                Run::text(
                    "highlighted",
                    RunProps {
                        highlight: Some(Color::rgb(255, 255, 0)),
                        ..RunProps::default()
                    },
                ),
                Run::text(" text.", RunProps::default()),
            ],
            ParagraphProps {
                line_spacing: Some(LineSpacing::Auto(Line240::ONE_HALF)),
                ..ParagraphProps::default()
            },
        )
        .build();

    // Render twice via vello_cpu -> must be 100% SHA-256 bit-identical!
    let img1 = render_first_page_cpu(&doc, 72.0);
    let img2 = render_first_page_cpu(&doc, 72.0);
    assert_eq!(sha256_hex(&img1.pixels), sha256_hex(&img2.pixels));
    assert!(img1.width > 500 && img1.height > 700);

    // Verify page is non-blank (contains rendered glyph & highlight pixels, not pure white)
    let non_white = img1
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[0] < 250 || px[1] < 250 || px[2] < 250)
        .count();
    assert!(
        non_white > 500,
        "rendered page must contain crisp visible glyphs (found {non_white} pixels)"
    );

    // Verify golden PNG check
    assert_golden_png("phase3_page_baseline", &img1);

    // Verify full Ribbon + Canvas rendering in both Light and Dark themes
    let mut app = TestApp::from_doc(doc);
    let mut renderer = CpuPageRenderer::new();
    let light_frame = app.ctrl.render_frame_rgba(&mut renderer);
    app.ribbon(RibbonCommand::SetTheme(UiTheme::Dark));
    let dark_frame = app.ctrl.render_frame_rgba(&mut renderer);
    let (diff, _heatmap) = diff_rgba_images(&light_frame, &dark_frame).unwrap();
    assert!(
        diff.changed_pixels > 10_000,
        "Dark theme must visibly update chrome pixels"
    );

    // Verify fallback resolution never panics and honors explicit CpuVello
    assert_eq!(
        resolve_runtime_backend(RenderBackend::CpuVello),
        RenderBackend::CpuVello
    );
    let _ = resolve_runtime_backend(RenderBackend::GpuVello);
}

/// TC-PERF-001: Incremental Keystroke Layout Latency on a 100-Page Styled Document
#[test]
fn tc_perf_001_incremental_keystroke_100_pages() {
    let mut builder = DocBuilder::new();
    // ~3 paragraphs per page * 350 paragraphs => ~100 pages
    let body = "Kata is an open-source word processor written in pure Rust with deterministic integer Twip pagination and incremental layout checkpointing. ".repeat(5);
    for i in 0..350 {
        builder = builder.paragraph(format!("[{i}] {body}"), ParagraphProps::default());
    }
    let mut doc = builder.build();
    let mut engine = LayoutEngine::deterministic();
    let initial = engine.layout_incremental(&doc).unwrap();
    assert!(
        initial.pages.len() >= 40,
        "expected large multi-page doc, got {} pages",
        initial.pages.len()
    );
    doc.clear_dirty_paragraphs();

    // Edit a paragraph near the end and measure incremental relayout time
    let ids = doc.ordered_paragraph_ids();
    let target = ids[ids.len() - 5];
    doc.apply(Transaction::new(
        "type char",
        vec![DocOp::InsertText {
            para: target,
            offset: 0,
            text: "X".into(),
            props: RunProps {
                size: Some(HalfPt(22)),
                ..RunProps::default()
            },
        }],
    ))
    .unwrap();

    let mut elapsed = Vec::new();
    let mut inc = initial;
    // Other programs on the computer can only make a run slower, so the fastest one counts.
    for run in 0..5 {
        if run > 0 {
            doc.apply(Transaction::new(
                "type char",
                vec![DocOp::InsertText {
                    para: target,
                    offset: 0,
                    text: "X".into(),
                    props: RunProps {
                        size: Some(HalfPt(22)),
                        ..RunProps::default()
                    },
                }],
            ))
            .unwrap();
        }
        let t0 = Instant::now();
        inc = engine.layout_incremental(&doc).unwrap();
        elapsed.push(t0.elapsed());
        doc.clear_dirty_paragraphs();
    }
    let elapsed = elapsed.into_iter().min().unwrap();

    // Verify INV-14 bit-identical equivalence on the large doc too!
    let full = engine.layout_full(&doc).unwrap();
    assert_eq!(inc.pages, full.pages);
    assert!(
        inc.fuel_used < full.fuel_used,
        "incremental layout must reuse unchanged prefix pages (inc fuel {} vs full fuel {})",
        inc.fuel_used,
        full.fuel_used
    );
    // Even in unoptimized debug builds, incremental relayout near end of large doc should be very fast
    assert!(
        elapsed.as_millis() < 250,
        "incremental relayout took unexpectedly long in debug build: {elapsed:?}"
    );
}
