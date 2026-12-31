//! Drawings, pictures and pages of PDF files stay what they are after opening.

use std::fmt::Write as _;

use kata_io::{PdfImport, import_pdf_bytes};
use kata_layout::{DrawCommand, LayoutEngine, LayoutSnapshot};
use kata_model::{Block, Document, InlineKind, Paragraph, WrapMode};
use lopdf::{Object, ObjectId, Stream, dictionary};

/// Pages of 612 by 792 points. Positions count from the top left. `Pic` is a picture of 2 by 2
/// dots of which the left half is let through by an upside down mask, `Fade` goes from red to
/// blue, and `Spot` is an ink that is green in full.
fn open(pages: &[&str]) -> PdfImport {
    let mut pdf = lopdf::Document::with_version("1.5");
    let parent = pdf.new_object_id();
    let font = dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" };
    let mask = pdf.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => 2, "Height" => 2,
            "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8, "Decode" => vec![1.into(), 0.into()],
        },
        vec![0, 255, 0, 255],
    ));
    let picture = pdf.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => 2, "Height" => 2,
            "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8, "SMask" => mask,
        },
        [200, 30, 30].repeat(4),
    ));
    let between = |from: Vec<Object>, to: Vec<Object>| {
        dictionary! {
            "FunctionType" => 2, "Domain" => vec![0.into(), 1.into()], "C0" => from, "C1" => to, "N" => 1,
        }
    };
    let fade = dictionary! {
        "ShadingType" => 2, "ColorSpace" => "DeviceRGB",
        "Coords" => vec![100.into(), 0.into(), 300.into(), 0.into()],
        "Function" => between(vec![1.into(), 0.into(), 0.into()], vec![0.into(), 0.into(), 1.into()]),
        "Extend" => vec![true.into(), true.into()],
    };
    let ink = between(
        vec![1.into(), 1.into(), 1.into()],
        vec![0.into(), Object::Real(0.6), 0.into()],
    );
    let spot: Object = vec![
        "Separation".into(),
        "Leaves".into(),
        "DeviceRGB".into(),
        ink.into(),
    ]
    .into();
    let resources = pdf.add_object(dictionary! {
        "Font" => dictionary! { "R" => font }, "XObject" => dictionary! { "Pic" => picture },
        "Shading" => dictionary! { "Fade" => fade }, "ColorSpace" => dictionary! { "Spot" => spot },
    });
    let kids: Vec<ObjectId> = pages
        .iter()
        .map(|content| {
            let content = format!("1 0 0 -1 0 792 cm\n{content}");
            let stream = pdf.add_object(Stream::new(dictionary! {}, content.into_bytes()));
            pdf.add_object(dictionary! {
                "Type" => "Page", "Parent" => parent, "Contents" => stream, "Resources" => resources,
                "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            })
        })
        .collect();
    let count = i64::try_from(kids.len()).unwrap();
    let kids: Vec<Object> = kids.into_iter().map(Object::from).collect();
    let list = dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count };
    pdf.objects.insert(parent, Object::Dictionary(list));
    let catalog = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => parent });
    pdf.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    pdf.save_to(&mut bytes).unwrap();
    let opened = import_pdf_bytes(&bytes, None).unwrap();
    opened.doc.assert_invariants();
    opened
}

fn say(size: f64, x: f64, y: f64, text: &str) -> String {
    format!("BT /R {size} Tf 1 0 0 -1 {x} {y} Tm ({text}) Tj ET\n")
}

/// A picture with its left bottom corner at `x`, `y`.
fn picture(x: f64, y: f64, w: f64, h: f64) -> String {
    format!("q {w} 0 0 {h} {x} {y} cm 1 0 0 -1 0 0 cm /Pic Do Q\n")
}

fn layout(doc: &Document) -> LayoutSnapshot {
    LayoutEngine::deterministic().layout_full(doc).unwrap()
}

fn commands(snapshot: &LayoutSnapshot, page: usize) -> Vec<DrawCommand> {
    snapshot.pages[page].display_list.commands.clone()
}

fn pictures(doc: &Document) -> Vec<(&str, u16)> {
    let runs = doc.paragraphs.values().flat_map(|p| &p.runs);
    runs.filter_map(|r| match &r.content {
        InlineKind::InlineImage { media_id, crop, .. } => {
            Some((media_id.as_str(), crop.right_permille))
        }
        _ => None,
    })
    .collect()
}

const ROUND: &str = "0.1 0.5 0.9 rg 150 300 m 150 250 250 250 250 300 c 250 350 150 350 150 300 c f \
    0 0 0 RG 250 300 m 300 260 l 340 320 l s 0.9 0.4 0 rg 350 300 m 380 260 l 410 330 l f 0 0 0 rg\n";

#[test]
fn a_drawing_becomes_a_picture_with_its_labels() {
    let page =
        say(11.0, 72.0, 100.0, "Above the drawing") + ROUND + &say(9.0, 190.0, 303.0, "Label");
    let opened = open(&[&page]);
    assert!(opened.notices.is_empty(), "{:?}", opened.notices);
    let found = pictures(&opened.doc);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0.rsplit('.').next(), Some("emf"));
    let drawn = commands(&layout(&opened.doc), 0);
    let curves = |c: &&DrawCommand| matches!(c, DrawCommand::DrawPath { .. });
    assert!(drawn.iter().filter(curves).count() >= 3);
    let label = |c: &DrawCommand| matches!(c, DrawCommand::DrawGlyphRun { text, .. } if text.contains("Label"));
    assert!(drawn.iter().any(label));
}

#[test]
fn text_over_a_drawing_stays_text() {
    let long = "This line of plain text runs right over the round shape that is below it";
    let mut page = String::from(
        "0.8 0.9 1 rg 60 100 m 300 60 500 90 550 200 c 400 260 200 280 60 200 c f 0 0 0 rg\n",
    );
    for n in 0..6 {
        page += &say(11.0, 72.0, 120.0 + 14.0 * f64::from(n), long);
    }
    let doc = open(&[&page]).doc;
    let words: String = doc.paragraphs.values().map(Paragraph::plain_text).collect();
    assert_eq!(words.matches("round shape").count(), 6);
    let behind = doc
        .floats
        .values()
        .filter(|f| f.wrap_mode == WrapMode::BehindText);
    assert_eq!(behind.count(), 1);
}

#[test]
fn masks_that_are_upside_down_are_read_the_right_way() {
    let page = say(11.0, 72.0, 100.0, "A picture") + &picture(72.0, 220.0, 100.0, 100.0);
    let doc = open(&[&page]).doc;
    let (media, _) = pictures(&doc)[0];
    let dots = image::load_from_memory(&doc.media[media])
        .unwrap()
        .to_rgba8();
    assert_eq!(dots.get_pixel(0, 0).0, [200, 30, 30, 255]);
    assert_eq!(dots.get_pixel(1, 0).0[3], 0);
}

#[test]
fn a_picture_that_is_cut_off_stays_cut_off() {
    let page = say(11.0, 72.0, 100.0, "Half a picture")
        + "q 72 120 50 100 re W n\n"
        + &picture(72.0, 220.0, 100.0, 100.0)
        + "Q\n";
    let doc = open(&[&page]).doc;
    assert_eq!(pictures(&doc)[0].1, 500);
}

#[test]
fn colours_that_change_and_spot_colours_are_kept() {
    let page = say(11.0, 72.0, 100.0, "Colours")
        + "q 100 200 200 60 re W n /Fade sh Q\n\
           /Spot cs 1 scn 350 230 m 380 180 430 180 450 230 c 430 280 380 280 350 230 c f\n";
    let doc = open(&[&page]).doc;
    let drawn = commands(&layout(&doc), 0);
    let colours: Vec<kata_primitives::Color> = drawn
        .iter()
        .filter_map(|c| match c {
            DrawCommand::DrawPath {
                paint: kata_layout::Paint::Solid(color),
                ..
            }
            | DrawCommand::FillRect { color, .. } => Some(*color),
            _ => None,
        })
        .collect();
    let has = |red: u8, green: u8, blue: u8| {
        let near = |a: u8, b: u8| a.abs_diff(b) < 25;
        colours
            .iter()
            .any(|c| near(c.r, red) && near(c.g, green) && near(c.b, blue))
    };
    assert!(
        has(255, 0, 0) && has(127, 0, 127) && has(0, 0, 255),
        "{colours:?}"
    );
    assert!(has(0, 153, 0), "{colours:?}");
}

#[test]
fn turned_text_is_drawn_where_it_was() {
    let page = say(11.0, 72.0, 100.0, "Level text")
        + "BT /R 10 Tf 0 -1 -1 0 580 400 Tm (Along the edge) Tj ET\n";
    let doc = open(&[&page]).doc;
    let float = doc.floats.values().next().expect("a picture");
    assert_eq!(float.wrap_mode, WrapMode::BehindText);
    let words: String = doc.paragraphs.values().map(Paragraph::plain_text).collect();
    assert_eq!(words.trim(), "Level text");
    let drawn = commands(&layout(&doc), 0);
    assert!(
        drawn
            .iter()
            .any(|c| matches!(c, DrawCommand::DrawGlyphRun { text, .. } if text.contains("Along")))
    );
}

#[test]
fn every_page_starts_where_it_did() {
    let first = say(11.0, 72.0, 90.0, "Only one line.");
    let third = say(11.0, 72.0, 300.0, "Far down on the page.");
    let background = "0.8 0.9 1 rg 60 100 m 300 60 500 90 550 200 c 400 360 200 380 60 200 c f\n";
    let last = background.to_string()
        + &say(11.0, 72.0, 90.0, "With a shape.")
        + &say(11.0, 72.0, 160.0, "On it.");
    let doc = open(&[&first, "", &third, &last]).doc;
    let snapshot = layout(&doc);
    assert_eq!(snapshot.pages.len(), 4);
    let line = |page: usize| {
        let mut lines = snapshot.pages[page].body_lines();
        let line = lines.find(|l| !l.line.plain_text().is_empty()).unwrap();
        (
            line.line.plain_text(),
            f64::from((line.y + line.line.baseline).0) / 20.0,
        )
    };
    let (text, y) = line(2);
    assert_eq!(text, "Far down on the page.");
    assert!((y - 300.0).abs() < 2.5, "{y}");
    assert_eq!(line(3).0, "With a shape.");
    assert_eq!(snapshot.pages[3].floats.len(), 1);
    assert!(
        snapshot.pages[1]
            .body_lines()
            .all(|l| l.line.plain_text().is_empty())
    );
}

#[test]
fn pictures_in_cells_stay_in_their_cells() {
    let mut page = String::from("0 0 0 RG 1 w\n");
    for x in [72, 222, 372] {
        let _ = writeln!(page, "{x} 100 m {x} 300 l S");
    }
    for y in [100, 200, 300] {
        let _ = writeln!(page, "72 {y} m 372 {y} l S");
    }
    page += &picture(90.0, 190.0, 80.0, 80.0);
    page += &say(11.0, 240.0, 150.0, "Beside it");
    page += &say(11.0, 90.0, 250.0, "Below");
    page += &picture(240.0, 290.0, 80.0, 80.0);
    let doc = open(&[&page]).doc;
    let table = doc.tables.values().next().expect("a table");
    let has_picture = |row: usize, cell: usize| {
        table.rows[row].cells[cell].blocks.iter().any(|b| match b {
            Block::Paragraph(id) => {
                let mut runs = doc.paragraphs[id].runs.iter();
                runs.any(|r| matches!(r.content, InlineKind::InlineImage { .. }))
            }
            Block::Table(_) => false,
        })
    };
    assert!(has_picture(0, 0) && has_picture(1, 1));
    assert!(!has_picture(0, 1) && !has_picture(1, 0));
    assert_eq!(layout(&doc).pages.len(), 1);
}

#[test]
fn text_in_columns_becomes_a_table() {
    let rows = [
        ("Pencils", "12", "3.50"),
        ("Paper", "4", "20.00"),
        ("Ink", "100", "7.25"),
        ("Rubber", "9", "1.10"),
    ];
    let mut page = say(
        11.0,
        72.0,
        80.0,
        "What we need for the office, and what it costs:",
    );
    for (n, (what, count, price)) in rows.into_iter().enumerate() {
        let y = 110.0 + 18.0 * n as f64;
        // The numbers stand a little higher, as in many files.
        page += &say(11.0, 72.0, y, what);
        page += &say(11.0, 250.0, y - 1.8, count);
        page += &say(11.0, 400.0, y - 1.8, price);
    }
    let doc = open(&[&page]).doc;
    let table = doc.tables.values().next().expect("a table");
    assert_eq!((table.rows.len(), table.rows[0].cells.len()), (4, 3));
    let text = |row: usize, cell: usize| match table.rows[row].cells[cell].blocks[0] {
        Block::Paragraph(id) => doc.paragraphs[&id].plain_text(),
        Block::Table(_) => String::new(),
    };
    assert_eq!(
        [text(1, 0), text(1, 1), text(1, 2)],
        ["Paper", "4", "20.00"]
    );
}

#[test]
fn a_logo_on_every_page_goes_into_the_header() {
    let page = |n: u32| {
        picture(450.0, 90.0, 60.0, 40.0)
            + &say(
                11.0,
                72.0,
                140.0,
                &format!("Text of page number {n} which goes on for a while."),
            )
            + &say(
                11.0,
                72.0,
                156.0,
                "And one more line below it, so that there is something to read.",
            )
    };
    let doc = open(&[&page(1), &page(2), &page(3)]).doc;
    assert_eq!(pictures(&doc), []);
    let snapshot = layout(&doc);
    assert_eq!(snapshot.pages.len(), 3);
    for page in 0..3 {
        let drawn = commands(&snapshot, page);
        let shown = drawn
            .iter()
            .filter(|c| matches!(c, DrawCommand::DrawImage { .. }));
        assert_eq!(shown.count(), 1, "page {page}");
    }
}
