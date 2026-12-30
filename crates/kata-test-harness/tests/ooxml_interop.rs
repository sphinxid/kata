use std::io::{Cursor, Write};

use kata_model::{
    Alignment, BookmarkSpan, ColorValue, DocOp, FontRef, LineSpacing, Orientation, ParagraphProps,
    Run, RunProps, SectionBreakType, SectionProps, TabAlignment, TabLeader, TabStop,
    ThemeColorSlot, ToggleProp, Transaction, UnderlineStyle,
};
use kata_ooxml::{
    OoxmlError, SecurityLimits, deobfuscate_odttf, read_docx_bytes, read_docx_bytes_with_limits,
    write_docx_bytes,
};
use kata_primitives::{Color, HalfPt, Line240, Twip};
use kata_test_harness::{DocBuilder, assert_ooxml_roundtrip, sha256_hex};
use zip::ZipArchive;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

/// TC-OOX-001: Full Feature Synthetic `.docx` Round-Trip (AST + bit-identical `LayoutSnapshot`)
#[test]
fn tc_oox_001_full_feature_synthetic_roundtrip() {
    let mut doc = DocBuilder::new()
        .paragraph(
            "Quarterly Engineering Report",
            ParagraphProps {
                style_id: Some("Heading1".into()),
                alignment: Some(Alignment::Center),
                ..ParagraphProps::default()
            },
        )
        .paragraph_runs(
            vec![
                Run::text("Revenue", RunProps::default()),
                Run::tab(RunProps::default()),
                Run::text(
                    "1,234.50",
                    RunProps {
                        bold: ToggleProp::ToggleOn,
                        color: Some(ColorValue::Rgb(Color::rgb(0x11, 0x44, 0x88))),
                        ..RunProps::default()
                    },
                ),
            ],
            ParagraphProps {
                tabs: vec![TabStop {
                    position: Twip::from_inches(4.5),
                    alignment: TabAlignment::Decimal,
                    leader: TabLeader::Dot,
                }],
                line_spacing: Some(LineSpacing::Auto(Line240::ONE_HALF)),
                ..ParagraphProps::default()
            },
        )
        .paragraph_runs(
            vec![
                Run::text("Visit ", RunProps::default()),
                Run::text(
                    "Kata Docs",
                    RunProps {
                        char_style: Some("Hyperlink".into()),
                        underline: Some(UnderlineStyle::Single),
                        ..RunProps::default()
                    },
                ),
                Run::page_break(RunProps::default()),
                Run::text("Page 2 content with ", RunProps::default()),
                Run::text(
                    "accent theme color",
                    RunProps {
                        font: Some(FontRef::Direct("Liberation Serif".into())),
                        size: Some(HalfPt(28)),
                        italic: ToggleProp::ToggleOn,
                        color: Some(ColorValue::Theme {
                            slot: ThemeColorSlot::Accent1,
                            tint: None,
                            shade: None,
                        }),
                        ..RunProps::default()
                    },
                ),
            ],
            ParagraphProps {
                alignment: Some(Alignment::Justify),
                space_before: Some(Twip(120)),
                space_after: Some(Twip(200)),
                ..ParagraphProps::default()
            },
        )
        .build();

    let p2 = doc.ordered_paragraph_ids()[2];
    let p_sec2 = doc.alloc_node_id();
    let landscape = SectionProps {
        orientation: Orientation::Landscape,
        page_width: Twip::LETTER_HEIGHT,
        page_height: Twip::LETTER_WIDTH,
        break_type: SectionBreakType::OddPage,
        ..SectionProps::default()
    };

    doc.apply(Transaction::new(
        "link bookmark and landscape section",
        vec![
            DocOp::SetHyperlink {
                para: p2,
                id: 1,
                start: 6,
                end: 15,
                target: "https://kata-editor.org".into(),
                tooltip: Some("Kata Homepage".into()),
            },
            DocOp::UpsertBookmark {
                bookmark: BookmarkSpan {
                    editors: None,
                    control: None,
                    id: 7,
                    name: "sec_summary".into(),
                    start_para: p2,
                    start_offset: 0,
                    end_para: p2,
                    end_offset: 5,
                },
            },
            DocOp::InsertSectionBreak {
                section_idx: 0,
                block_idx: 3,
                new_section_props: landscape,
                fallback_para_id: p_sec2,
            },
            DocOp::InsertText {
                para: p_sec2,
                offset: 0,
                text: "Landscape Appendix on Odd Page".into(),
                props: RunProps::default(),
            },
        ],
    ))
    .unwrap();

    let (reloaded, layout) = assert_ooxml_roundtrip(&doc);
    assert_eq!(reloaded.sections.len(), 2);
    assert_eq!(
        reloaded.sections[1].props.orientation,
        Orientation::Landscape
    );
    assert_eq!(reloaded.bookmarks.len(), 1);
    assert!(layout.pages.len() >= 3);
}

/// TC-OOX-002 & TC-OOX-003: Lossless Tier-3 OPC Passthrough & Tier-2 Unknown Node XML Preservation
#[test]
fn tc_oox_002_and_003_lossless_passthrough_and_unknown_xml() {
    let smartart_bytes = b"<dgm:dataModel xmlns:dgm=\"http://schemas.openxmlformats.org/drawingml/2006/diagram\"><dgm:ptLst/></dgm:dataModel>".to_vec();
    let chart_bytes =
        b"<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"/>"
            .to_vec();
    let custom_xml_bytes =
        b"<customMetadata version=\"42\"><owner>Legal</owner></customMetadata>".to_vec();
    let vba_bytes = vec![
        0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0xDE, 0xAD, 0xBE, 0xEF,
    ];

    let doc_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
            xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"
            xmlns:w16cid="http://schemas.microsoft.com/office/word/2016/wordml/cid">
  <w:body>
    <w:p><w:r><w:t>Editable Paragraph One</w:t></w:r></w:p>
    <w:p>
      <w:r><w:t>Untouched Paragraph Two</w:t></w:r>
      <w16cid:paraId w16cid:val="ABCDEF01"/>
      <mc:AlternateContent><mc:Choice Requires="wps">FutureShape</mc:Choice></mc:AlternateContent>
    </w:p>
    <w:sectPr><w:pgSz w:w="12240" w:h="15840"/></w:sectPr>
  </w:body>
</w:document>"#;

    let rels_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId99" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="charts/chart1.xml"/>
  <Relationship Id="rId100" Type="http://schemas.microsoft.com/office/2006/relationships/vbaProject" Target="vbaProject.bin"/>
</Relationships>"#;

    // Craft synthetic corporate Word .docm/.docx package
    let mut cursor = Cursor::new(Vec::new());
    {
        let opts = SimpleFileOptions::default();
        let mut z = ZipWriter::new(&mut cursor);
        z.start_file("[Content_Types].xml", opts).unwrap();
        z.write_all(br#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/word/charts/chart1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/></Types>"#).unwrap();
        z.start_file("word/document.xml", opts).unwrap();
        z.write_all(doc_xml.as_bytes()).unwrap();
        z.start_file("word/_rels/document.xml.rels", opts).unwrap();
        z.write_all(rels_xml.as_bytes()).unwrap();
        z.start_file("word/diagrams/data1.xml", opts).unwrap();
        z.write_all(&smartart_bytes).unwrap();
        z.start_file("word/charts/chart1.xml", opts).unwrap();
        z.write_all(&chart_bytes).unwrap();
        z.start_file("customXml/item1.xml", opts).unwrap();
        z.write_all(&custom_xml_bytes).unwrap();
        z.start_file("word/vbaProject.bin", opts).unwrap();
        z.write_all(&vba_bytes).unwrap();
        z.finish().unwrap();
    }

    let mut doc = read_docx_bytes(&cursor.into_inner()).unwrap();
    let ids = doc.ordered_paragraph_ids();
    assert_eq!(
        doc.paragraph(ids[0]).unwrap().plain_text(),
        "Editable Paragraph One"
    );

    // Edit Paragraph 1 while leaving Paragraph 2 & unsupported OPC parts untouched
    doc.apply(Transaction::new(
        "edit p1",
        vec![DocOp::InsertText {
            para: ids[0],
            offset: 22,
            text: " — Edited by Kata".into(),
            props: RunProps::default(),
        }],
    ))
    .unwrap();

    let saved = write_docx_bytes(&doc).unwrap();
    let mut archive = ZipArchive::new(Cursor::new(&saved)).unwrap();

    // Verify 100% SHA-256 byte-for-byte preservation of all 4 untouched OPC parts (TC-OOX-002)
    let read_entry = |arc: &mut ZipArchive<Cursor<&Vec<u8>>>, name: &str| -> Vec<u8> {
        let mut f = arc.by_name(name).expect(name);
        let mut buf = Vec::new();
        std::io::Read::read_to_end(&mut f, &mut buf).unwrap();
        buf
    };
    assert_eq!(
        sha256_hex(&read_entry(&mut archive, "word/diagrams/data1.xml")),
        sha256_hex(&smartart_bytes)
    );
    assert_eq!(
        sha256_hex(&read_entry(&mut archive, "word/charts/chart1.xml")),
        sha256_hex(&chart_bytes)
    );
    assert_eq!(
        sha256_hex(&read_entry(&mut archive, "customXml/item1.xml")),
        sha256_hex(&custom_xml_bytes)
    );
    assert_eq!(
        sha256_hex(&read_entry(&mut archive, "word/vbaProject.bin")),
        sha256_hex(&vba_bytes)
    );

    // Verify stable rId99 / rId100 preserved without collision
    let saved_rels =
        String::from_utf8(read_entry(&mut archive, "word/_rels/document.xml.rels")).unwrap();
    assert!(saved_rels.contains("Id=\"rId99\""));
    assert!(saved_rels.contains("Id=\"rId100\""));

    // Verify Tier-2 unknown XML children preserved verbatim in word/document.xml (TC-OOX-003)
    let saved_doc_xml = String::from_utf8(read_entry(&mut archive, "word/document.xml")).unwrap();
    assert!(saved_doc_xml.contains("Editable Paragraph One — Edited by Kata"));
    assert!(saved_doc_xml.contains("w16cid:paraId"));
    assert!(saved_doc_xml.contains("mc:AlternateContent"));
}

/// TC-OOX-005 & TC-OOX-006: Strict Namespace + `xml:space="preserve"` Whitespace Survival
#[test]
fn tc_oox_005_and_006_strict_namespace_and_whitespace_preserve() {
    let strict_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://purl.oclc.org/ooxml/wordprocessingml/main">
  <w:body>
    <w:p>
      <w:r><w:t xml:space="preserve">  hello   world  </w:t></w:r>
    </w:p>
  </w:body>
</w:document>"#;

    let mut cursor = Cursor::new(Vec::new());
    {
        let mut z = ZipWriter::new(&mut cursor);
        z.start_file("word/document.xml", SimpleFileOptions::default())
            .unwrap();
        z.write_all(strict_xml.as_bytes()).unwrap();
        z.finish().unwrap();
    }

    let doc = read_docx_bytes(&cursor.into_inner()).unwrap();
    let p0 = doc.first_paragraph_id();
    assert_eq!(doc.paragraph(p0).unwrap().plain_text(), "  hello   world  ");

    let (reloaded, _) = assert_ooxml_roundtrip(&doc);
    let rp0 = reloaded.first_paragraph_id();
    assert_eq!(
        reloaded.paragraph(rp0).unwrap().plain_text(),
        "  hello   world  "
    );
}

/// TC-OOX-007: Embedded Font (`.odttf`) GUID XOR De-obfuscation
#[test]
fn tc_oox_007_odttf_deobfuscation() {
    let original: Vec<u8> = (0_u8..64).collect();
    let guid = "{12345678-9ABC-DEF0-1234-56789ABCDEF0}";
    // XOR is self-inverse!
    let obfuscated = deobfuscate_odttf(&original, guid).unwrap();
    assert_ne!(&obfuscated[..32], &original[..32]);
    assert_eq!(&obfuscated[32..], &original[32..]);
    let restored = deobfuscate_odttf(&obfuscated, guid).unwrap();
    assert_eq!(restored, original);
    assert!(deobfuscate_odttf(&original, "not-a-guid").is_err());
}

/// TC-FUZZ-001 & TC-FUZZ-002: ZIP Bomb Compression Ratio Guard & Deeply Nested XML Defense
#[test]
fn tc_fuzz_001_and_002_zip_bomb_and_deep_xml_defense() {
    // 1. High-ratio ZIP bomb (2 MB of zeros compresses to ~2 KB -> ~1000x ratio!)
    let zeros = vec![b' '; 2 * 1024 * 1024];
    let mut cursor = Cursor::new(Vec::new());
    {
        let opts =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let mut z = ZipWriter::new(&mut cursor);
        z.start_file("word/document.xml", opts).unwrap();
        z.write_all(&zeros).unwrap();
        z.finish().unwrap();
    }
    let bomb_err = read_docx_bytes(&cursor.into_inner());
    assert!(
        matches!(bomb_err, Err(OoxmlError::ResourceLimitExceeded(_))),
        "expected ResourceLimitExceeded for ZIP bomb, got: {bomb_err:?}"
    );

    // 2. Deeply nested XML (400 nested elements > max_xml_depth=256)
    let mut deep_xml = String::from(
        "<?xml version=\"1.0\"?><w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body><w:p>",
    );
    for _ in 0..400 {
        deep_xml.push_str("<w:x>");
    }
    for _ in 0..400 {
        deep_xml.push_str("</w:x>");
    }
    deep_xml.push_str("</w:p></w:body></w:document>");

    let mut c2 = Cursor::new(Vec::new());
    {
        let mut z = ZipWriter::new(&mut c2);
        z.start_file("word/document.xml", SimpleFileOptions::default())
            .unwrap();
        z.write_all(deep_xml.as_bytes()).unwrap();
        z.finish().unwrap();
    }
    let depth_err = read_docx_bytes_with_limits(&c2.into_inner(), SecurityLimits::default());
    assert!(
        matches!(depth_err, Err(OoxmlError::ResourceLimitExceeded(_))),
        "expected ResourceLimitExceeded for deep XML, got: {depth_err:?}"
    );
}
