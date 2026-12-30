//! Invoices and forms: lines, boxes and distances that carry meaning must look the same after a
//! PDF is opened.

use std::fmt::Write as _;

use kata_io::{export_pdf_bytes, import_pdf_bytes};
use kata_layout::{DrawCommand, LayoutEngine, LayoutSnapshot};
use kata_model::{
    Alignment, Block, BorderStyle, CellBorders, ColorValue, Document, Paragraph, ParagraphProps,
    Table, UnderlineStyle,
};
use kata_ooxml::{read_docx_bytes, write_docx_bytes};
use kata_primitives::{Color, Twip};
use lopdf::content::Content;
use lopdf::{Object, Stream, dictionary};

const BLUE: &str = "0.2 0.5 0.8 rg";
const GRAY: &str = "0.8 0.8 0.8 rg";
const BLACK: &str = "0 0 0 rg";

/// A page of 612 by 792 points. Positions in `content` count from the top left.
fn pdf(content: &str) -> Vec<u8> {
    let content = format!("1 0 0 -1 0 792 cm\n{content}");
    Content::decode(content.as_bytes()).expect("valid content");
    let mut pdf = lopdf::Document::with_version("1.5");
    let pages = pdf.new_object_id();
    let font = |name: &str| {
        dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => name, "Encoding" => "WinAnsiEncoding" }
    };
    let (regular, bold) = (font("Helvetica"), font("Helvetica-Bold"));
    // Paint of which 4 or 50 of 100 parts show, and none at all
    let looks = dictionary! {
        "Faint" => dictionary! { "ca" => 0.04 }, "Half" => dictionary! { "ca" => 0.5, "CA" => 0.5 },
        "None" => dictionary! { "ca" => 0 }, "Solid" => dictionary! { "ca" => 1, "CA" => 1 },
    };
    let resources = dictionary! {
        "Font" => dictionary! { "R" => regular, "B" => bold }, "ExtGState" => looks,
    };
    let stream = pdf.add_object(Stream::new(dictionary! {}, content.into_bytes()));
    let page = pdf.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages, "Contents" => stream, "Resources" => resources,
        "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
    });
    let list = dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 };
    pdf.objects.insert(pages, Object::Dictionary(list));
    let catalog = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    pdf.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    pdf.save_to(&mut bytes).unwrap();
    bytes
}

fn say(font: &str, size: f64, x: f64, y: f64, text: &str) -> String {
    format!("BT /{font} {size} Tf 1 0 0 -1 {x} {y} Tm ({text}) Tj ET\n")
}

fn fill(color: &str, x: f64, y: f64, w: f64, h: f64) -> String {
    format!("{color} {x} {y} {w} {h} re f {BLACK}\n")
}

fn open(content: &str) -> Document {
    let doc = import_pdf_bytes(&pdf(content), None).unwrap().doc;
    doc.assert_invariants();
    doc
}

fn layout(doc: &Document) -> LayoutSnapshot {
    LayoutEngine::deterministic().layout_full(doc).unwrap()
}

/// Left edge and baseline of the line that contains `text`, in points.
fn place(doc: &Document, text: &str) -> (f64, f64) {
    let snapshot = layout(doc);
    assert_eq!(snapshot.pages.len(), 1);
    let line = snapshot.pages[0]
        .editable_lines()
        .find(|l| l.line.plain_text().contains(text))
        .unwrap_or_else(|| panic!("{text:?} is missing"));
    let points = |v: Twip| f64::from(v.0) / 20.0;
    (
        points(line.x + line.line.x_start),
        points(line.y + line.line.baseline),
    )
}

#[track_caller]
fn assert_at(doc: &Document, text: &str, x: f64, y: f64) {
    let (a, b) = place(doc, text);
    assert!(
        (a - x).abs() < 2.0 && (b - y).abs() < 2.5,
        "{text:?} should be at {x} {y} but is at {a} {b}"
    );
}

/// Level lines as they are drawn: left, right, height on the page; in points.
fn lines(doc: &Document) -> Vec<(f64, f64, f64)> {
    let points = |v: Twip| f64::from(v.0) / 20.0;
    let mut out = Vec::new();
    for command in &layout(doc).pages[0].display_list.commands {
        match command {
            DrawCommand::StrokeLine { x0, y0, x1, y1, .. } if y0 == y1 => {
                out.push((points(*x0), points(*x1), points(*y0)));
            }
            DrawCommand::FillRect { rect, .. } if rect.height < Twip(60) => {
                let y = rect.y.0 + rect.height.0 / 2;
                out.push((points(rect.x), points(rect.right()), points(Twip(y))));
            }
            _ => {}
        }
    }
    out
}

#[track_caller]
fn assert_line(doc: &Document, x0: f64, x1: f64, y: f64) {
    let all = lines(doc);
    let near = |a: f64, b: f64| (a - b).abs() < 1.5;
    assert!(
        all.iter()
            .any(|l| near(l.0, x0) && (l.1 - x1).abs() < 1.0 && near(l.2, y)),
        "no line from {x0} to {x1} at {y}: {all:?}"
    );
}

fn only_table(doc: &Document) -> &Table {
    assert_eq!(doc.tables.len(), 1);
    doc.tables.values().next().unwrap()
}

fn paragraph<'a>(doc: &'a Document, text: &str) -> &'a Paragraph {
    doc.paragraphs
        .values()
        .find(|p| p.plain_text().contains(text))
        .unwrap_or_else(|| panic!("{text:?} is missing"))
}

fn invoice() -> String {
    let mut c = String::new();
    // Letters placed one by one, further apart than usual.
    c += "BT /B 12 Tf 1.5 Tc 1 0 0 -1 50 60 Tm (EXAMPLE BILL) Tj 0 Tc ET\n";
    c += &say("R", 10.0, 50.0, 78.0, "Somewhere Street 5");
    c += &say("R", 10.0, 482.0, 78.0, "Number 12345");
    c += &fill(GRAY, 50.0, 100.0, 492.0, 1.5);
    c += &say("B", 11.0, 50.0, 135.0, "Imaginary Customer");

    // A table with white cells and lines only below each row, cell by cell.
    for (x, w) in [(50.0, 200.0), (250.0, 92.0), (342.0, 200.0)] {
        c += &fill("1 1 1 rg", x, 170.0, w, 30.0);
        c += &fill(GRAY, x, 199.5, w, 1.0);
        c += &fill(GRAY, x, 249.5, w, 1.0);
    }
    c += &say("B", 9.0, 60.0, 188.0, "ITEM");
    c += &say("B", 9.0, 280.0, 188.0, "COUNT");
    c += &say("B", 9.0, 501.0, 188.0, "PRICE");
    c += &say("B", 10.0, 60.0, 222.0, "First thing");
    c += &say("R", 8.0, 60.0, 234.0, "with a remark below it");
    c += &say("R", 10.0, 293.0, 228.0, "7");
    c += &say("R", 10.0, 501.4, 228.0, "678.90");

    // Totals on the right, with a line above the second one.
    c += &say("R", 10.0, 342.0, 280.0, "Subtotal:");
    c += &say("R", 10.0, 511.4, 280.0, "123.45");
    c += &fill(BLACK, 342.0, 295.0, 200.0, 1.5);
    c += &say("B", 12.0, 342.0, 314.0, "Total due:");
    c += &say("B", 12.0, 505.3, 314.0, "123.45");

    // A blue box of which only the left edge is let through.
    let _ = writeln!(c, "q 50 350 4 90 re W n {BLUE} 50 350 492 90 re f Q");
    c += &say("B", 10.0, 70.0, 372.0, "How to pay:");
    c += &say("R", 10.0, 70.0, 392.0, "Please do not pay this bill.");
    c += &say("R", 10.0, 70.0, 406.0, "It is only an example.");
    c += &say("R", 10.0, 70.0, 420.0, "Nobody has to pay anything.");

    c += &say("R", 10.0, 50.0, 560.0, "Thank you.");
    c += &fill(GRAY, 412.0, 545.0, 130.0, 0.75);
    c += &say("B", 10.0, 446.0, 560.0, "Some Person");
    c
}

#[test]
fn an_invoice_looks_the_same_after_opening() {
    let check = |doc: &Document| {
        assert_at(doc, "EXAMPLE BILL", 50.0, 60.0);
        assert_at(doc, "Somewhere Street", 50.0, 78.0);
        assert_line(doc, 50.0, 542.0, 100.75);
        assert_at(doc, "Imaginary Customer", 50.0, 135.0);
        assert_at(doc, "ITEM", 60.0, 188.0);
        assert_at(doc, "First thing", 60.0, 222.0);
        assert_at(doc, "with a remark", 60.0, 234.0);
        assert_at(doc, "678.90", 501.4, 228.0);
        for (x0, x1) in [(50.0, 250.0), (250.0, 342.0), (342.0, 542.0)] {
            assert_line(doc, x0, x1, 200.0);
            assert_line(doc, x0, x1, 250.0);
        }
        assert_at(doc, "Subtotal:", 342.0, 280.0);
        assert_line(doc, 342.0, 542.0, 295.75);
        assert_at(doc, "Total due:", 342.0, 314.0);
        assert_at(doc, "How to pay:", 70.0, 372.0);
        assert_at(doc, "Nobody has to pay", 70.0, 420.0);
        assert_line(doc, 412.0, 542.0, 545.4);
        assert_at(doc, "Thank you.", 50.0, 560.0);
    };
    let doc = open(&invoice());
    check(&doc);
    // Saved as a Word file, and exported and opened again and again, nothing moves either.
    let saved = read_docx_bytes(&write_docx_bytes(&doc).unwrap()).unwrap();
    check(&saved);
    let engine = LayoutEngine::deterministic();
    let mut again = doc;
    for _ in 0..4 {
        let bytes = export_pdf_bytes(&again, &layout(&again), engine.fonts()).unwrap();
        again = import_pdf_bytes(&bytes, None).unwrap().doc;
        check(&again);
    }
}

#[test]
fn a_box_cut_down_to_a_bar_does_not_cover_the_text() {
    let doc = open(&invoice());
    let id = doc
        .tables
        .values()
        .find(|t| t.rows.len() == 1)
        .expect("the text beside the bar")
        .id;
    let cell = &doc.tables[&id].rows[0].cells[0];
    let bar = cell.borders.left.as_ref().expect("bar");
    assert_eq!(bar.width.0, 32);
    assert!(matches!(bar.color, ColorValue::Rgb(c) if c.b > 190 && c.r < 60));
    assert!(cell.borders.top.is_none() && cell.borders.bottom.is_none());
    assert_eq!(cell.shading, None);
    assert_eq!(cell.blocks.len(), 4);
    for p in doc.paragraphs.values() {
        assert_eq!(p.props.shading, None);
        assert!(p.runs.iter().all(|r| r.props.highlight.is_none()));
    }
}

#[test]
fn a_box_cut_away_entirely_is_not_there() {
    let text = say("R", 11.0, 60.0, 80.0, "Nothing is behind this text.");
    let hidden = format!("q 300 300 20 20 re W n {BLUE} 50 60 300 40 re f Q {BLACK}\n");
    let doc = open(&(hidden + &text));
    assert_eq!(paragraph(&doc, "Nothing").props.shading, None);
    // Without the clipping it is.
    let doc = open(&(fill(BLUE, 50.0, 60.0, 300.0, 40.0) + &text));
    assert!(paragraph(&doc, "Nothing").props.shading.is_some());
}

#[test]
fn letters_keep_their_distance() {
    let doc = open(&invoice());
    let spacing = |text: &str| paragraph(&doc, text).runs[0].props.spacing;
    assert_eq!(spacing("EXAMPLE BILL"), Some(Twip(30)));
    assert_eq!(spacing("Imaginary"), None);
    // So far apart that every letter could be a word, but there is a space elsewhere.
    let far = "BT /B 12 Tf 4 Tc 1 0 0 -1 50 60 Tm (WIDE HEADING) Tj ET\n";
    let doc = open(far);
    assert_eq!(
        paragraph(&doc, "WIDE HEADING").runs[0].props.spacing,
        Some(Twip(80))
    );
    // A row of numbers is no spaced word.
    let numbers: String = (0..8)
        .map(|n| say("R", 10.0, 50.0 + 9.0 * f64::from(n), 60.0, &n.to_string()))
        .collect();
    let doc = open(&numbers);
    paragraph(&doc, "0 1 2 3 4 5 6 7");
}

#[test]
fn a_table_needs_no_side_lines() {
    let doc = open(&invoice());
    let table = doc.tables.values().find(|t| t.rows.len() == 2).unwrap();
    let widths: Vec<i32> = table.grid_cols.iter().map(|w| w.0).collect();
    assert_eq!(widths, [4000, 1840, 4000]);
    for row in &table.rows {
        assert_eq!(row.cells.len(), 3);
        for cell in &row.cells {
            assert!(cell.borders.left.is_none() && cell.borders.right.is_none());
            assert!(cell.borders.bottom.is_some());
        }
    }
    assert!(table.rows[0].cells[0].borders.top.is_none());
    assert_eq!(table.rows[1].cells[0].blocks.len(), 2);
    let Block::Paragraph(id) = table.rows[1].cells[2].blocks[0] else {
        panic!("text expected")
    };
    let price = doc.paragraph(id).unwrap();
    assert_eq!(price.props.alignment, Some(Alignment::Right));
}

#[test]
fn two_tables_with_the_same_columns_stay_two() {
    let table = |top: f64, name: &str| {
        let mut c = String::new();
        for row in 0..3 {
            let y = top + 24.0 * f64::from(row);
            c += &fill(GRAY, 50.0, y + 24.0, 200.0, 1.0);
            c += &fill(GRAY, 250.0, y + 24.0, 200.0, 1.0);
            c += &say("R", 10.0, 56.0, y + 16.0, &format!("{name}{row}"));
            c += &say("R", 10.0, 256.0, y + 16.0, "value");
        }
        c
    };
    let between = say("B", 11.0, 50.0, 230.0, "Another table follows here");
    let doc = open(&(table(80.0, "a") + &between + &table(260.0, "b")));
    let rows: Vec<usize> = doc.tables.values().map(|t| t.rows.len()).collect();
    assert_eq!(rows, [3, 3]);
    assert_at(&doc, "a0", 56.0, 96.0);
    assert_at(&doc, "Another table", 50.0, 230.0);
    assert_at(&doc, "b2", 56.0, 324.0);
}

#[test]
fn a_line_under_a_whole_row_is_no_underline() {
    let mut c = say("R", 11.0, 50.0, 100.0, "Name:");
    c += &fill(BLACK, 50.0, 102.0, 400.0, 0.75);
    c += &say("R", 11.0, 50.0, 140.0, "Really underlined");
    c += &fill(BLACK, 50.0, 142.0, 85.0, 0.75);
    c += &say(
        "R",
        11.0,
        50.0,
        180.0,
        "Text that shows how wide the page is, up to the margin at the right.",
    );
    let doc = open(&c);
    let underline = |text: &str| paragraph(&doc, text).runs[0].props.underline;
    assert_eq!(underline("Name:"), None);
    assert_eq!(underline("Really underlined"), Some(UnderlineStyle::Single));
    assert_line(&doc, 50.0, 450.0, 102.4);
}

#[test]
fn a_frame_painted_as_a_box_with_a_hole_stays_empty() {
    let frame = format!("{BLUE} 50 60 300 40 re 52 62 296 36 re f* {BLACK}\n");
    let doc = open(&(frame + &say("R", 11.0, 60.0, 84.0, "Inside the frame")));
    let table = only_table(&doc);
    assert_eq!(table.rows[0].cells[0].shading, None);
    assert_ne!(table.borders, CellBorders::default());
    assert_at(&doc, "Inside the frame", 60.0, 84.0);
}

#[test]
fn a_line_near_no_text_moves_with_the_paragraph_it_was_near() {
    let doc = open(&invoice());
    let line = doc.floats.values().next().expect("signature line");
    assert_eq!(doc.floats.len(), 1);
    let shape = line.shape().expect("a drawn line");
    assert!(!shape.fill.is_none() && shape.line.is_none());
    let anchor = doc.paragraph(line.anchor_para).unwrap();
    assert!(anchor.plain_text().contains("Some Person"));
    // Word and LibreOffice measure from different places if there is space above the paragraph.
    assert_eq!(anchor.props.space_before, Some(Twip(0)));
}

#[test]
fn tables_away_from_the_margin_stay_there() {
    let mut c = say(
        "R",
        11.0,
        50.0,
        60.0,
        "The prices are on the right side of the page.",
    );
    for row in 0..3 {
        let _ = writeln!(c, "300 {} m 500 {0} l S", 100 + 20 * row);
    }
    for x in [300, 400, 500] {
        let _ = writeln!(c, "{x} 100 m {x} 140 l S");
    }
    for (i, word) in ["one", "two", "three", "four"].iter().enumerate() {
        let (x, y) = (
            306.0 + 100.0 * (i % 2) as f64,
            114.0 + 20.0 * (i / 2) as f64,
        );
        c += &say("R", 10.0, x, y, word);
    }
    let doc = open(&c);
    assert_eq!(only_table(&doc).indent, Some(Twip(5000)));
    assert_at(&doc, "one", 306.0, 114.0);
    let saved = read_docx_bytes(&write_docx_bytes(&doc).unwrap()).unwrap();
    assert_eq!(only_table(&saved).indent, Some(Twip(5000)));
    // Before Word 2013 the indent was measured to the text.
    let mut old = saved;
    old.passthrough.settings_extra_xml = vec![
        r#"<w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="14"/>"#.into(),
    ];
    assert_eq!(only_table(&old).edge_indent(&old), Twip(5000 - 108));
}

#[test]
fn text_keeps_away_from_the_line_below_it() {
    let height = |space: u16| {
        let mut doc = Document::new_empty();
        let id = doc.first_paragraph_id();
        let line = kata_model::BorderSpec {
            style: BorderStyle::Single,
            width: kata_primitives::EighthPt(8),
            color: ColorValue::Rgb(Color::BLACK),
            space_pt: space,
        };
        let props = ParagraphProps {
            indent_left: Some(Twip(1440)),
            borders: Some(CellBorders {
                bottom: Some(line),
                ..CellBorders::default()
            }),
            ..ParagraphProps::default()
        };
        doc.paragraphs.get_mut(&id).unwrap().props = props;
        let page = layout(&doc).pages.remove(0);
        let caret = layout(&doc).caret_rect(kata_model::DocPos::body(id, 0));
        let right = page.body_rect.right();
        let drawn = page.display_list.commands.iter().any(|c| {
            matches!(c, DrawCommand::StrokeLine { x0, x1, y1, .. }
                if *x0 == page.body_rect.x + Twip(1440) && *x1 == right
                    && *y1 == page.lines[0].y + page.lines[0].line.height)
        });
        assert!(drawn, "the line goes from the indent to the margin");
        (page.lines[0].line.height, caret.unwrap().1.height)
    };
    let (near, far) = (height(0), height(20));
    assert_eq!(far.0, near.0 + Twip(400));
    // The cursor is as high as the text.
    assert_eq!(far.1, near.1);
}

/// Browsers paint the grey behind code as black that is almost clear.
#[test]
fn paint_that_lets_the_page_show_through_is_light() {
    let page = [
        "/Faint gs",
        &fill(BLACK, 60.0, 90.0, 400.0, 16.0),
        "/Solid gs",
        &say("R", 12.0, 72.0, 102.0, "Code on light grey"),
        "/None gs",
        &fill(BLACK, 60.0, 190.0, 400.0, 16.0),
        "/Solid gs",
        &say("R", 12.0, 72.0, 202.0, "Nothing behind this"),
        &fill(BLACK, 60.0, 290.0, 400.0, 16.0),
        "/Half gs 1 1 1 rg",
        &say("R", 12.0, 72.0, 302.0, "Grey letters on black"),
        "/Solid gs 0 0 0 rg",
        &say("R", 12.0, 72.0, 402.0, "Plain end"),
    ];
    let doc = open(&page.join("\n"));
    let behind = |text: &str| {
        let para = paragraph(&doc, text);
        let run = para.runs.iter().find_map(|r| r.props.shading.clone());
        para.props.shading.clone().or(run)
    };
    let gray = |n| Some(ColorValue::Rgb(Color::rgb(n, n, n)));
    assert_eq!(behind("Code on"), gray(245));
    assert_eq!(behind("Nothing behind"), None);
    assert_eq!(behind("Grey letters"), gray(0));
    let letters = &paragraph(&doc, "Grey letters").runs[0].props;
    assert_eq!(letters.color, gray(128));
}

/// Browsers draw the bullets of lists as shapes instead of letters.
#[test]
fn drawn_bullets_make_a_list() {
    let circle = |x: f64, y: f64, r: f64| {
        let k = r * 0.5523;
        let (l, t, right, b) = (x - r, y - r, x + r, y + r);
        format!(
            "{l} {y} m {l} {} {} {t} {x} {t} c {} {t} {right} {} {right} {y} c \
             {right} {} {} {b} {x} {b} c {} {b} {l} {} {l} {y} c h",
            y - k,
            x - k,
            x + k,
            y - k,
            y + k,
            x + k,
            x - k,
            y + k,
        )
    };
    let mut page = say("R", 12.0, 72.0, 80.0, "Before the list");
    for (n, text) in ["Apples", "Pears", "Plums"].iter().enumerate() {
        let y = 110.0 + 18.0 * n as f64;
        let _ = writeln!(page, "{} f", circle(82.0, y - 4.0, 2.2));
        page += &say("R", 12.0, 96.0, y, text);
    }
    let _ = writeln!(page, "0.7 w {} S", circle(106.0, 160.0, 2.2));
    page += &say("R", 12.0, 120.0, 164.0, "Small ones");
    page += &fill(BLACK, 128.0, 176.0, 4.2, 4.2);
    page += &say("R", 12.0, 144.0, 182.0, "Red ones");
    page += &say("R", 12.0, 72.0, 220.0, "After the list");
    let import = import_pdf_bytes(&pdf(&page), None).unwrap();
    assert!(import.notices.is_empty(), "{:?}", import.notices);
    let level = |text: &str| {
        let list = &paragraph(&import.doc, text).props.list_ref;
        list.as_ref().map(|l| l.ilvl)
    };
    for text in ["Apples", "Pears", "Plums"] {
        assert_eq!(level(text), Some(0), "{text}");
        assert_at(&import.doc, text, 96.0, place(&import.doc, text).1);
    }
    assert_eq!(level("Small ones"), Some(1));
    assert_eq!(level("Red ones"), Some(2));
    assert_eq!(level("Before the list"), None);
    assert_eq!(level("After the list"), None);
}
