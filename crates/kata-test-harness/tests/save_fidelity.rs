//! Everything a user can create in Kata must still be there after saving and reopening a `.docx`.
use kata_model::{
    Block, BorderSpec, BorderStyle, CellBorders, CellMargins, ColorValue, DocOp, Document,
    HeaderFooterStory, InlineKind, NoteStory, Paragraph, ParagraphProps, Run, RunProps,
    SectionProps, TableAutoFit, ThemeColorSlot, Transaction, Watermark,
};
use kata_ooxml::{read_docx_bytes, write_docx_bytes};
use kata_primitives::{Color, EighthPt, NodeId, Twip};
use kata_ui::{AppController, RibbonCommand, UiEvent};

fn reopen(doc: &Document) -> Document {
    let back = read_docx_bytes(&write_docx_bytes(doc).unwrap()).unwrap();
    back.assert_invariants();
    back
}

fn border(style: BorderStyle, width: u16) -> BorderSpec {
    BorderSpec {
        style,
        width: EighthPt(width),
        color: ColorValue::Rgb(Color::rgb(0xC0, 0x20, 0x40)),
        space_pt: 4,
    }
}

fn apply(doc: &mut Document, ops: Vec<DocOp>) {
    doc.apply(Transaction::new("setup", ops)).unwrap();
}

fn text_of(doc: &Document, blocks: &[Block]) -> String {
    blocks
        .iter()
        .filter_map(|b| match b {
            Block::Paragraph(id) => doc.paragraph(*id).map(Paragraph::plain_text),
            Block::Table(_) => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn story(doc: &mut Document, text: &str) -> (NodeId, Paragraph) {
    let id = doc.alloc_node_id();
    let mut p = Paragraph::with_text(id, text, ParagraphProps::default());
    p.runs[0].props.bold = kata_model::ToggleProp::ToggleOn;
    (id, p)
}

fn set_section(doc: &mut Document, edit: impl FnOnce(&mut SectionProps)) {
    let mut props = doc.sections[0].props.clone();
    edit(&mut props);
    apply(
        doc,
        vec![DocOp::SetSectionProps {
            section_idx: 0,
            props,
        }],
    );
}

#[test]
fn headers_and_footers() {
    let mut doc = Document::new_empty();
    let (h, hp) = story(&mut doc, "Company header");
    let (f, fp) = story(&mut doc, "Page footer");
    apply(
        &mut doc,
        vec![
            DocOp::UpsertHeader {
                story: HeaderFooterStory {
                    id: 1,
                    blocks: vec![Block::Paragraph(h)],
                },
                owned_paragraphs: vec![hp],
            },
            DocOp::UpsertFooter {
                story: HeaderFooterStory {
                    id: 1,
                    blocks: vec![Block::Paragraph(f)],
                },
                owned_paragraphs: vec![fp],
            },
        ],
    );
    set_section(&mut doc, |p| {
        p.header_default = Some(1);
        p.footer_first = Some(1);
        p.different_first_page = true;
        p.different_odd_even = true;
    });
    let back = reopen(&doc);
    let props = &back.sections[0].props;
    let header = &back.headers[&props.header_default.expect("header reference lost")];
    let footer = &back.footers[&props.footer_first.expect("footer reference lost")];
    assert_eq!(text_of(&back, &header.blocks), "Company header");
    assert_eq!(text_of(&back, &footer.blocks), "Page footer");
    assert!(props.different_first_page && props.different_odd_even);
}

#[test]
fn endnotes() {
    let mut doc = Document::new_empty();
    let (id, p) = story(&mut doc, "See appendix");
    let para = doc.first_paragraph_id();
    let mut marker = Run::text("x", RunProps::default());
    marker.content = InlineKind::EndnoteRef(1);
    apply(
        &mut doc,
        vec![
            DocOp::UpsertEndnote {
                note: NoteStory {
                    id: 1,
                    blocks: vec![Block::Paragraph(id)],
                    mark: None,
                },
                owned_paragraphs: vec![p],
            },
            DocOp::ReplaceRuns {
                para,
                runs: vec![marker],
            },
        ],
    );
    let back = reopen(&doc);
    assert_eq!(
        text_of(&back, &back.endnotes.get(&1).expect("endnote lost").blocks),
        "See appendix"
    );
    let runs = &back.paragraph(back.first_paragraph_id()).unwrap().runs;
    assert_eq!(runs[0].content, InlineKind::EndnoteRef(1));
}

#[test]
fn live_fields_stay_fields() {
    let mut doc = Document::new_empty();
    let para = doc.first_paragraph_id();
    let mut field = Run::text("x", RunProps::default());
    field.content = InlineKind::Field {
        code: "PAGE".into(),
        cached_result: "1".into(),
        flags: kata_model::FieldFlags::default(),
    };
    let expected = field.content.clone();
    apply(
        &mut doc,
        vec![DocOp::ReplaceRuns {
            para,
            runs: vec![field],
        }],
    );
    let back = reopen(&doc);
    assert_eq!(
        back.paragraph(back.first_paragraph_id()).unwrap().runs[0].content,
        expected
    );
}

#[test]
fn page_borders_watermark_and_column_line() {
    let mut doc = Document::new_empty();
    set_section(&mut doc, |p| {
        p.page_borders = CellBorders::all(border(BorderStyle::Double, 12));
        p.columns = 2;
        p.column_separator = true;
        p.watermark = Some(Watermark {
            text: "DRAFT".into(),
            color: Color::rgb(0xC0, 0xC0, 0xC0),
            font_family: "Calibri".into(),
            diagonal: true,
            ..Watermark::default()
        });
    });
    let before = doc.sections[0].props.clone();
    let after = reopen(&doc).sections[0].props.clone();
    assert_eq!(after.page_borders, before.page_borders, "page borders");
    assert_eq!(
        after.column_separator, before.column_separator,
        "column line"
    );
    assert_eq!(after.watermark, before.watermark, "watermark");
}

#[test]
fn paragraph_borders_and_theme_shading() {
    let mut doc = Document::new_empty();
    let para = doc.first_paragraph_id();
    let props = ParagraphProps {
        borders: Some(CellBorders::all(border(BorderStyle::Dashed, 8))),
        shading: Some(ColorValue::Theme {
            slot: ThemeColorSlot::Accent1,
            tint: None,
            shade: None,
        }),
        ..ParagraphProps::default()
    };
    apply(
        &mut doc,
        vec![DocOp::SetParagraphProps {
            para,
            props: props.clone(),
        }],
    );
    let back = reopen(&doc);
    let got = &back.paragraph(back.first_paragraph_id()).unwrap().props;
    assert_eq!(got.borders, props.borders, "borders");
    assert_eq!(got.shading, props.shading, "shading");
}

#[test]
fn table_formatting() {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.handle_event(UiEvent::RibbonAction(RibbonCommand::InsertTable {
        rows: 2,
        cols: 2,
    }));
    let id = *ctrl.doc.tables.keys().next().unwrap();
    let mut doc = ctrl.doc;
    let mut table = doc.tables[&id].clone();
    table.borders = CellBorders::all(border(BorderStyle::Single, 6));
    table.cell_margins = CellMargins::new(Twip(0), Twip(200));
    table.auto_fit = TableAutoFit::Fixed;
    table.band_rows = false;
    table.last_row = true;
    table.rows[0].height = Some(Twip(900));
    table.rows[0].cells[0].borders.bottom = Some(border(BorderStyle::Thick, 24));
    table.rows[1].cells[1].margins = CellMargins {
        left: Some(Twip(50)),
        ..CellMargins::default()
    };
    apply(
        &mut doc,
        vec![DocOp::ReplaceTable {
            table_id: id,
            table: table.clone(),
            upsert_paragraphs: vec![],
            remove_paragraphs: vec![],
        }],
    );
    let back = reopen(&doc);
    let got = back.tables.values().next().unwrap();
    assert_eq!(got.borders, table.borders, "table borders");
    assert_eq!(got.rows[0].height, table.rows[0].height, "row height");
    assert_eq!(
        got.rows[0].cells[0].borders, table.rows[0].cells[0].borders,
        "cell borders"
    );
    assert_eq!(
        got.rows[1].cells[1].margins, table.rows[1].cells[1].margins,
        "cell padding"
    );
    assert_eq!(got.cell_margins, table.cell_margins, "table padding");
    assert_eq!(
        (got.band_rows, got.last_row),
        (false, true),
        "style options"
    );
}

#[test]
fn footnote_formatting() {
    let mut doc = Document::new_empty();
    let (id, p) = story(&mut doc, "Bold note");
    let para = doc.first_paragraph_id();
    apply(
        &mut doc,
        vec![
            DocOp::UpsertFootnote {
                note: NoteStory {
                    id: 1,
                    blocks: vec![Block::Paragraph(id)],
                    mark: None,
                },
                owned_paragraphs: vec![p],
            },
            DocOp::ReplaceRuns {
                para,
                runs: vec![Run::footnote_ref(1, RunProps::default())],
            },
        ],
    );
    let back = reopen(&doc);
    let Block::Paragraph(pid) = back.footnotes[&1].blocks[0] else {
        panic!("paragraph expected");
    };
    let run = &back.paragraph(pid).unwrap().runs[0];
    assert_eq!(run.content.as_text(), Some("Bold note"));
    assert_eq!(run.props.bold, kata_model::ToggleProp::ToggleOn);
}

#[test]
fn hyperlink_addresses_are_not_escaped_twice() {
    let mut doc = Document::new_empty();
    let para = doc.first_paragraph_id();
    let target = "https://example.com/?a=1&b=2";
    apply(
        &mut doc,
        vec![
            DocOp::ReplaceRuns {
                para,
                runs: vec![Run::text("link", RunProps::default())],
            },
            DocOp::SetHyperlink {
                para,
                id: 1,
                start: 0,
                end: 4,
                target: target.into(),
                tooltip: Some("R&D".into()),
            },
        ],
    );
    let back = reopen(&reopen(&doc));
    let link = &back
        .paragraph(back.first_paragraph_id())
        .unwrap()
        .hyperlinks[0];
    assert_eq!(
        (link.target.as_str(), link.tooltip.as_deref()),
        (target, Some("R&D"))
    );
}

// ------------------------------------------------------------ files made by other programs

fn corpus(name: &str) -> Vec<u8> {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/corpus/docx/");
    std::fs::read(format!("{root}{name}")).unwrap()
}

/// Lets other programs check what Kata saved.
fn dump(doc: &Document, name: &str) {
    if let Ok(dir) = std::env::var("KATA_DUMP_DOCX") {
        std::fs::write(format!("{dir}/{name}"), write_docx_bytes(doc).unwrap()).unwrap();
    }
}

/// Minimal package around the given body, for constructs that need exact XML.
fn package(body: &str, extra: &[(&str, &str)], rels: &str) -> Vec<u8> {
    use std::io::Write;
    let ns = concat!(
        r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" "#,
        r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#
    );
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    let mut add = |name: &str, content: &str| {
        zip.start_file(name, opts).unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    };
    add(
        "word/document.xml",
        &format!("<w:document {ns}><w:body>{body}</w:body></w:document>"),
    );
    add(
        "word/_rels/document.xml.rels",
        &format!(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rels}</Relationships>"#
        ),
    );
    for (name, content) in extra {
        add(name, &content.replace("NS", ns));
    }
    zip.finish().unwrap().into_inner()
}

fn body_texts(doc: &Document) -> Vec<String> {
    let blocks: Vec<Block> = doc.sections.iter().flat_map(|s| s.blocks.clone()).collect();
    blocks
        .iter()
        .filter(|b| matches!(b, Block::Paragraph(_)))
        .map(|b| text_of(doc, std::slice::from_ref(b)))
        .collect()
}

#[test]
fn word_document_survives_opening_and_saving() {
    let first = read_docx_bytes(&corpus("headers_fields_tables.docx")).unwrap();
    dump(&first, "word_resaved.docx");
    let second = reopen(&first);
    for doc in [&first, &second] {
        assert_eq!(doc.sections.len(), 2);
        for section in &doc.sections {
            let sp = &section.props;
            let header = |id: Option<u32>| text_of(doc, &doc.headers[&id.unwrap()].blocks);
            assert_eq!(header(sp.header_default), "Default header");
            assert_eq!(header(sp.header_first), "First header");
            assert_eq!(header(sp.header_even), "Even header");
            assert!(sp.different_first_page && sp.different_odd_even);
            let Block::Paragraph(id) = doc.footers[&sp.footer_default.unwrap()].blocks[0] else {
                panic!("paragraph expected");
            };
            let codes: Vec<&str> = doc
                .paragraph(id)
                .unwrap()
                .runs
                .iter()
                .filter_map(|r| match &r.content {
                    InlineKind::Field { code, .. } => Some(code.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(codes, ["PAGE", "NUMPAGES"]);
        }
        let texts = body_texts(doc);
        assert_eq!(
            texts[0], "Dear Alice, welcome",
            "content control text stays in place"
        );
        assert_eq!(texts[2], "non\u{2011}breaking");
        let link = doc
            .paragraphs
            .values()
            .find(|p| p.plain_text() == "Visit our site today")
            .unwrap();
        assert_eq!(link.hyperlinks[0].target, "https://example.com/a");
        assert_eq!(
            (
                link.hyperlinks[0].start_offset,
                link.hyperlinks[0].end_offset
            ),
            (6, 14)
        );
        let mut styles: Vec<_> = doc.tables.values().map(|t| t.style_id.as_deref()).collect();
        styles.sort_unstable();
        assert_eq!(styles, [None, Some("LightGrid-Accent1")]);
    }
    assert_eq!(first.table_styles, second.table_styles);
    let strip = |doc: &Document| {
        let mut t: Vec<_> = doc.tables.values().cloned().collect();
        for table in &mut t {
            table.id = NodeId(0);
            table
                .rows
                .iter_mut()
                .flat_map(|r| &mut r.cells)
                .for_each(|c| c.blocks.clear());
        }
        t
    };
    assert_eq!(strip(&first), strip(&second));
}

#[test]
fn text_formatting_before_a_tracked_change_is_not_applied() {
    let body = concat!(
        r#"<w:p><w:pPr><w:jc w:val="center"/><w:pPrChange w:id="1" w:author="A"><w:pPr>"#,
        r#"<w:jc w:val="right"/></w:pPr></w:pPrChange></w:pPr><w:r><w:rPr><w:b/>"#,
        r#"<w:rPrChange w:id="2" w:author="A"><w:rPr><w:b w:val="0"/><w:i/></w:rPr></w:rPrChange>"#,
        r#"</w:rPr><w:t>Bold</w:t></w:r></w:p>"#
    );
    let doc = read_docx_bytes(&package(body, &[], "")).unwrap();
    let p = doc.paragraph(doc.first_paragraph_id()).unwrap();
    assert_eq!(p.props.alignment, Some(kata_model::Alignment::Center));
    assert_eq!(p.runs[0].props.bold, kata_model::ToggleProp::ToggleOn);
    assert_eq!(p.runs[0].props.italic, kata_model::ToggleProp::Inherit);
}

#[test]
fn notes_from_word_keep_formatting_and_separators_are_not_notes() {
    let notes = concat!(
        r#"<w:TAGs NS><w:TAG w:type="separator" w:id="0"><w:p><w:r><w:separator/></w:r></w:p></w:TAG>"#,
        r#"<w:TAG w:type="continuationSeparator" w:id="1"><w:p/></w:TAG>"#,
        r#"<w:TAG w:id="2"><w:p><w:r><w:TAGRef/></w:r><w:r><w:t xml:space="preserve"> See </w:t></w:r>"#,
        r#"<w:r><w:rPr><w:i/></w:rPr><w:t>this &amp; that</w:t></w:r></w:p></w:TAG></w:TAGs>"#
    );
    let body = concat!(
        r#"<w:p><w:r><w:t>A</w:t></w:r><w:r><w:footnoteReference w:id="2"/></w:r>"#,
        r#"<w:r><w:endnoteReference w:id="2"/></w:r></w:p>"#
    );
    let bytes = package(
        body,
        &[
            ("word/footnotes.xml", &notes.replace("TAG", "footnote")),
            ("word/endnotes.xml", &notes.replace("TAG", "endnote")),
        ],
        "",
    );
    let first = read_docx_bytes(&bytes).unwrap();
    for doc in [&first, &reopen(&first)] {
        for notes in [&doc.footnotes, &doc.endnotes] {
            assert_eq!(notes.keys().copied().collect::<Vec<_>>(), [2]);
            let Block::Paragraph(id) = notes[&2].blocks[0] else {
                panic!("paragraph expected");
            };
            let runs = &doc.paragraph(id).unwrap().runs;
            assert_eq!(runs.last().unwrap().content.as_text(), Some("this & that"));
            assert_eq!(
                runs.last().unwrap().props.italic,
                kata_model::ToggleProp::ToggleOn
            );
        }
        let markers = &doc.paragraph(doc.first_paragraph_id()).unwrap().runs;
        assert_eq!(markers[1].content, InlineKind::FootnoteRef(2));
        assert_eq!(markers[2].content, InlineKind::EndnoteRef(2));
    }
}

#[test]
fn section_break_after_a_table_is_kept() {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.handle_event(UiEvent::RibbonAction(RibbonCommand::InsertTable {
        rows: 1,
        cols: 1,
    }));
    let mut doc = ctrl.doc;
    let table = *doc.tables.keys().next().unwrap();
    let mut first = doc.sections[0].clone();
    let rest = first.blocks.split_off(
        first
            .blocks
            .iter()
            .position(|b| *b == Block::Table(table))
            .unwrap()
            + 1,
    );
    assert_ne!(rest, []);
    first.props.columns = 3;
    doc.sections[0].blocks = rest;
    doc.sections.insert(0, first);
    let back = reopen(&doc);
    assert_eq!(back.sections.len(), 2);
    assert_eq!(back.sections[0].props.columns, 3);
    assert_eq!(back.sections[1].props.columns, 1);
}

#[test]
fn table_outline_can_differ_from_inner_lines() {
    let body = concat!(
        r#"<w:tbl><w:tblPr><w:tblW w:w="5000" w:type="pct"/><w:jc w:val="center"/><w:tblBorders>"#,
        r#"<w:top w:val="double" w:sz="12" w:space="0" w:color="FF0000"/>"#,
        r#"<w:insideH w:val="dotted" w:sz="4" w:space="0" w:color="auto"/></w:tblBorders>"#,
        r#"<w:tblCellMar><w:left w:w="200" w:type="dxa"/><w:right w:w="200" w:type="dxa"/></w:tblCellMar>"#,
        r#"</w:tblPr><w:tblGrid><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/></w:tblGrid>"#,
        r#"<w:tr><w:tc><w:tcPr><w:tcW w:w="2500" w:type="pct"/><w:noWrap/></w:tcPr><w:p/></w:tc>"#,
        r#"<w:tc><w:p/></w:tc></w:tr><w:tr><w:tc><w:p/></w:tc><w:tc><w:p/></w:tc></w:tr></w:tbl><w:p/>"#
    );
    let first = read_docx_bytes(&package(body, &[], "")).unwrap();
    let second = reopen(&first);
    for doc in [&first, &second] {
        let t = doc.tables.values().next().unwrap();
        assert_eq!(
            t.outer_borders.top.as_ref().unwrap().style,
            BorderStyle::Double
        );
        assert_eq!(t.borders.top.as_ref().unwrap().style, BorderStyle::Dotted);
        assert_eq!(t.cell_margins.left, Some(Twip(200)));
        assert_eq!(t.cell_margins.top, None);
        assert_eq!(t.grid_cols, [Twip(3000), Twip(3000)]);
    }
    let raw = write_docx_bytes(&second).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(raw)).unwrap();
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("word/document.xml").unwrap(), &mut xml)
        .unwrap();
    for kept in [
        r#"<w:tblW w:w="5000" w:type="pct"/>"#,
        r#"<w:jc w:val="center"/>"#,
        "<w:noWrap/>",
        r#"<w:tblCellMar><w:left w:w="200" w:type="dxa"/><w:right"#,
    ] {
        assert!(xml.contains(kept), "{kept} missing");
    }
}

#[test]
fn pictures_and_links_inside_headers() {
    let mut doc = Document::new_empty();
    let id = doc.alloc_node_id();
    let mut p = Paragraph::with_text(id, "logo ", ParagraphProps::default());
    let mut pixels = Vec::new();
    image::RgbImage::new(4, 4)
        .write_to(
            &mut std::io::Cursor::new(&mut pixels),
            image::ImageFormat::Png,
        )
        .unwrap();
    let mut picture = p.runs[0].clone();
    picture.content = InlineKind::InlineImage {
        media_id: "logo.png".into(),
        width: kata_primitives::Emu(457_200),
        height: kata_primitives::Emu(457_200),
        crop: kata_model::ImageCrop::default(),
        alt: "Logo".into(),
        transform: kata_model::ObjectTransform::default().with_degrees(90.0),
        format: Box::default(),
    };
    p.runs.push(picture.clone());
    p.hyperlinks.push(kata_model::HyperlinkSpan {
        id: 1,
        target: "https://example.com/x".into(),
        tooltip: None,
        start_offset: 0,
        end_offset: 5,
    });
    apply(
        &mut doc,
        vec![
            DocOp::AddMedia {
                media_id: "logo.png".into(),
                bytes: pixels,
            },
            DocOp::UpsertHeader {
                story: HeaderFooterStory {
                    id: 1,
                    blocks: vec![Block::Paragraph(id)],
                },
                owned_paragraphs: vec![p],
            },
        ],
    );
    set_section(&mut doc, |sp| {
        sp.header_default = Some(1);
        sp.watermark = Some(Watermark {
            text: "A & B".into(),
            color: Color::rgb(0xD0, 0xD0, 0xD0),
            font_family: "Arial".into(),
            diagonal: true,
            ..Watermark::default()
        });
    });
    dump(&doc, "header_picture.docx");
    let back = reopen(&reopen(&doc));
    let sp = &back.sections[0].props;
    assert_eq!(sp.watermark, doc.sections[0].props.watermark);
    let Block::Paragraph(id) = back.headers[&sp.header_default.unwrap()].blocks[0] else {
        panic!("paragraph expected");
    };
    let p = back.paragraph(id).unwrap();
    assert_eq!(p.runs[1].content, picture.content);
    assert_eq!(p.hyperlinks[0].target, "https://example.com/x");
    assert!(p.passthrough.is_none(), "watermark is not stored twice");
}

#[test]
fn links_bookmarks_and_comments_stay_at_their_place_inside_plain_text() {
    let mut doc = Document::new_empty();
    let para = doc.first_paragraph_id();
    let text = "Zoë reads the manual today";
    apply(
        &mut doc,
        vec![
            DocOp::ReplaceRuns {
                para,
                runs: vec![Run::text(text, RunProps::default())],
            },
            DocOp::SetHyperlink {
                para,
                id: 1,
                start: 5,
                end: 10,
                target: "https://example.com".into(),
                tooltip: None,
            },
        ],
    );
    doc.comments.insert(
        3,
        kata_model::Comment {
            id: 3,
            parent_id: None,
            author: "Ann".into(),
            timestamp: "2026-01-01T00:00:00Z".into(),
            text: "Which one?".into(),
            resolved: false,
            start_para: para,
            start_offset: 15,
            end_para: para,
            end_offset: 21,
        },
    );
    dump(&doc, "comment_mid_text.docx");
    let back = reopen(&doc);
    let p = back.paragraph(back.first_paragraph_id()).unwrap();
    assert_eq!(p.plain_text(), text);
    assert_eq!(
        (p.hyperlinks[0].start_offset, p.hyperlinks[0].end_offset),
        (5, 10)
    );
    let c = &back.comments[&3];
    assert_eq!(
        (c.start_offset, c.end_offset, c.text.as_str()),
        (15, 21, "Which one?")
    );
}
