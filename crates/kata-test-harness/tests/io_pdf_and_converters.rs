use kata_app::{run_export_pdf, run_inspect_layout, run_validate_docx};
use kata_io::{
    ClipboardBundle, PasteMode, export_html, export_markdown, export_pdf_bytes, import_html,
    import_markdown,
};
use kata_layout::LayoutEngine;
use kata_model::{DocOp, ParagraphProps, Run, RunProps, ToggleProp, Transaction};
use kata_ooxml::write_docx_file;
use kata_test_harness::DocBuilder;
use tempfile::tempdir;

/// TC-IO-001 & TC-IO-002: Vector PDF Export Fidelity & Page Parity verified by `lopdf`
#[test]
fn tc_io_001_and_002_vector_pdf_fidelity() {
    let mut doc = DocBuilder::new()
        .paragraph(
            "Chapter 1: Architecture",
            ParagraphProps {
                style_id: Some("Heading1".into()),
                ..ParagraphProps::default()
            },
        )
        .paragraph_runs(
            vec![
                Run::text("Visit ", RunProps::default()),
                Run::text(
                    "Kata Project",
                    RunProps {
                        char_style: Some("Hyperlink".into()),
                        ..RunProps::default()
                    },
                ),
                Run::page_break(RunProps::default()),
                Run::text(
                    "Second page body text for verification.",
                    RunProps::default(),
                ),
            ],
            ParagraphProps::default(),
        )
        .build();

    let p1 = doc.ordered_paragraph_ids()[1];
    doc.apply(Transaction::new(
        "link",
        vec![DocOp::SetHyperlink {
            para: p1,
            id: 1,
            start: 6,
            end: 18,
            target: "https://kata-editor.org".into(),
            tooltip: None,
        }],
    ))
    .unwrap();

    let mut engine = LayoutEngine::deterministic();
    let layout = engine.layout_full(&doc).unwrap();
    assert_eq!(layout.pages.len(), 2);

    let pdf_bytes = export_pdf_bytes(&doc, &layout, engine.fonts()).unwrap();
    assert!(pdf_bytes.starts_with(b"%PDF-"));

    // Independently parse with `lopdf` to verify valid PDF structure, page count, MediaBox, outline & link
    let pdf = lopdf::Document::load_mem(&pdf_bytes).expect("lopdf must parse Kata PDF cleanly");
    assert_eq!(pdf.get_pages().len(), layout.pages.len());

    // Check Page 1 MediaBox matches Letter size (612 x 792 pt) within 0.01 pt
    let p1_obj_id = pdf.get_pages()[&1];
    let p1_dict = pdf.get_dictionary(p1_obj_id).unwrap();
    let media_box = p1_dict.get(b"MediaBox").unwrap().as_array().unwrap();
    let w_pt = media_box[2].as_float().unwrap();
    let h_pt = media_box[3].as_float().unwrap();
    assert!((w_pt - layout.pages[0].width.to_pt_f32()).abs() <= 0.01);
    assert!((h_pt - layout.pages[0].height.to_pt_f32()).abs() <= 0.01);

    // Check Outlines exist (from Heading1)
    let catalog = pdf.catalog().unwrap();
    assert!(
        catalog.get(b"Outlines").is_ok(),
        "PDF must contain Heading outline bookmarks"
    );

    // Check Annots exist on page 1 (from Hyperlink)
    assert!(
        p1_dict.get(b"Annots").is_ok(),
        "Page 1 must contain clickable link annotation"
    );
}

/// TC-IO-003 & TC-FUZZ-003: Clipboard 3 Paste Modes + Malicious HTML Sanitization
#[test]
fn tc_io_003_and_fuzz_003_clipboard_and_html_sanitization() {
    let malicious_html = "<html><head><style>body{color:red}</style></head><body>\
        <script>alert('xss')</script><p>Hello <b>Bold</b> &amp; <i>Italic</i></p></body></html>";
    let imported = import_html(malicious_html);
    let plain = imported
        .paragraph(imported.first_paragraph_id())
        .unwrap()
        .plain_text();
    assert!(!plain.contains("alert"), "script body must be stripped");
    assert!(!plain.contains("color:red"), "style body must be stripped");
    assert_eq!(plain, "Hello Bold & Italic");

    let html_out = export_html(&imported);
    assert!(html_out.contains("<strong>Bold</strong>"));
    assert!(html_out.contains("<em>Italic</em>"));

    // Test KeepSource vs KeepTextOnly paste modes
    let bundle = ClipboardBundle::from_external_html("<p><b>StrongWord</b></p>");
    let mut doc = DocBuilder::new()
        .paragraph("Base ", ParagraphProps::default())
        .build();
    let p0 = doc.first_paragraph_id();

    let ops_keep_src = bundle.to_paste_ops(&doc, p0, 5, PasteMode::KeepSource);
    doc.apply(Transaction::new("paste src", ops_keep_src))
        .unwrap();
    assert_eq!(doc.paragraph(p0).unwrap().runs.len(), 2);
    assert_eq!(
        doc.paragraph(p0).unwrap().runs[1].props.bold,
        ToggleProp::ToggleOn
    );

    doc.undo().unwrap();
    let ops_plain = bundle.to_paste_ops(&doc, p0, 5, PasteMode::KeepTextOnly);
    doc.apply(Transaction::new("paste plain", ops_plain))
        .unwrap();
    assert_eq!(doc.paragraph(p0).unwrap().runs.len(), 1);
    assert_eq!(doc.paragraph(p0).unwrap().plain_text(), "Base StrongWord");

    // Fuzz malformed HTML payloads — must never panic
    for bad in [
        "<<<<<<<<<",
        "<script>unclosed",
        "<p><b><i></p></b></i>",
        "&&&&&#xZZZZ;",
        "\0\x01\x02<div>🦀</div>",
    ] {
        let d = import_html(bad);
        d.assert_invariants();
    }
}

/// TC-IO-004: Markdown Import / Export semantic mapping
#[test]
fn tc_io_004_markdown_roundtrip() {
    let md = "# Main Title\n\nHello **bold** and *italic* world.";
    let doc = import_markdown(md);
    doc.assert_invariants();
    let ids = doc.ordered_paragraph_ids();
    assert_eq!(ids.len(), 2);
    assert_eq!(
        doc.paragraph(ids[0]).unwrap().props.style_id.as_deref(),
        Some("Heading1")
    );
    assert_eq!(doc.paragraph(ids[0]).unwrap().plain_text(), "Main Title");

    let exported = export_markdown(&doc);
    assert!(exported.contains("# Main Title"));
    assert!(exported.contains("**bold**"));
    assert!(exported.contains("*italic*"));
}

/// TC-IO-005: Headless CLI functions (`export`, `inspect-layout`, `validate --roundtrip-check`)
#[test]
fn tc_io_005_headless_cli_contract() {
    let dir = tempdir().unwrap();
    let docx_path = dir.path().join("sample.docx");
    let pdf_path = dir.path().join("sample.pdf");

    let doc = DocBuilder::new()
        .paragraph(
            "CLI Test Heading",
            ParagraphProps {
                style_id: Some("Heading1".into()),
                ..ParagraphProps::default()
            },
        )
        .paragraph(
            "Body paragraph for CLI contract verification.",
            ParagraphProps::default(),
        )
        .build();
    write_docx_file(&doc, &docx_path).unwrap();

    run_validate_docx(&docx_path, true).expect("roundtrip validation must pass");
    let layout_json = run_inspect_layout(&docx_path).expect("inspect layout");
    assert!(layout_json.contains("CLI Test Heading"));

    run_export_pdf(&docx_path, &pdf_path).expect("export pdf");
    assert!(pdf_path.exists());
    let pdf_bytes = std::fs::read(&pdf_path).unwrap();
    assert!(pdf_bytes.starts_with(b"%PDF-"));
}
