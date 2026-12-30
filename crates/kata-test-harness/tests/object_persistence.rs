//! Regression suite: pictures and text boxes must survive a `.docx` save + reopen.
use kata_model::shape::Shape;
use kata_model::{
    AnchorRelH, AnchorRelV, Block, DocOp, Document, FloatContent, FloatingObject, ImageCrop,
    InlineKind, ObjectTransform, Paragraph, ParagraphProps, Run, RunProps, Transaction, WrapMode,
};
use kata_ooxml::{read_docx_bytes, write_docx_bytes};
use kata_primitives::{Emu, Twip};

fn make_png(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, width, height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().unwrap();
    writer
        .write_image_data(&vec![200_u8; (width * height * 4) as usize])
        .unwrap();
    writer.finish().unwrap();
    out
}

const CROP: ImageCrop = ImageCrop {
    left_permille: 100,
    top_permille: 50,
    right_permille: 0,
    bottom_permille: 250,
};

/// 33.5 degrees clockwise, mirrored horizontally.
const TURN: ObjectTransform = ObjectTransform {
    rotation: 2_010_000,
    flip_h: true,
    flip_v: false,
};

fn float(anchor: kata_primitives::NodeId, content: FloatContent) -> FloatingObject {
    FloatingObject {
        id: 1,
        anchor_para: anchor,
        x_offset: Twip(720),
        y_offset: Twip(360),
        width: Twip(2880),
        height: Twip(1440),
        wrap_mode: WrapMode::Square,
        rel_h: AnchorRelH::Margin,
        rel_v: AnchorRelV::Paragraph,
        content,
        ..FloatingObject::default()
    }
}

fn reopen(doc: &Document) -> Document {
    let back = read_docx_bytes(&write_docx_bytes(doc).unwrap()).unwrap();
    back.assert_invariants();
    back
}

#[test]
fn inline_image_survives_docx_round_trip() {
    let mut doc = Document::new_empty();
    doc.media.insert("photo.png".into(), make_png(8, 4));
    let para = doc.first_paragraph_id();
    let image = InlineKind::InlineImage {
        media_id: "photo.png".into(),
        width: Emu::from_twip(Twip(2880)),
        height: Emu::from_twip(Twip(1440)),
        crop: CROP,
        alt: "Tom & \"Jerry\" <photo>".into(),
        transform: TURN,
        format: Box::default(),
    };
    doc.apply(Transaction::new(
        "image",
        vec![DocOp::ReplaceRuns {
            para,
            runs: vec![
                Run::text("Before ", RunProps::default()),
                Run {
                    props: RunProps::default(),
                    content: image.clone(),
                    revision: None,
                    passthrough: None,
                },
                Run::text(" after", RunProps::default()),
            ],
        }],
    ))
    .unwrap();

    let back = reopen(&doc);
    let runs = &back.paragraph(back.first_paragraph_id()).unwrap().runs;
    assert_eq!(
        runs.iter().map(|r| &r.content).collect::<Vec<_>>(),
        vec![
            &InlineKind::Text("Before ".into()),
            &image,
            &InlineKind::Text(" after".into())
        ]
    );
    assert_eq!(back.media, doc.media);
}

#[test]
fn floating_image_survives_docx_round_trip() {
    let mut doc = Document::new_empty();
    doc.media.insert("photo.png".into(), make_png(8, 4));
    let fl = float(
        doc.first_paragraph_id(),
        FloatContent::Image {
            media_id: "photo.png".into(),
            crop: CROP,
            alt: "Floating".into(),
            transform: TURN,
            format: Box::default(),
        },
    );
    doc.apply(Transaction::new(
        "float",
        vec![DocOp::UpsertFloat {
            float: fl.clone(),
            owned_paragraphs: vec![],
            owned_tables: Vec::new(),
        }],
    ))
    .unwrap();

    let back = reopen(&doc);
    assert_eq!(back.floats.len(), 1, "floating image was dropped on save");
    let got = back.floats.values().next().unwrap();
    assert_eq!(got.anchor_para, back.first_paragraph_id());
    assert_eq!(
        (got.x_offset, got.y_offset, got.width, got.height),
        (fl.x_offset, fl.y_offset, fl.width, fl.height)
    );
    assert_eq!(got.wrap_mode, fl.wrap_mode);
    assert_eq!(got.content, fl.content);
}

#[test]
fn text_box_survives_docx_round_trip() {
    let mut doc = Document::new_empty();
    let inner = doc.alloc_node_id();
    let fl = float(
        doc.first_paragraph_id(),
        FloatContent::Shape(Box::new(Shape {
            transform: ObjectTransform::default().with_degrees(90.0),
            ..Shape::text_box(vec![Block::Paragraph(inner)])
        })),
    );
    doc.apply(Transaction::new(
        "text box",
        vec![DocOp::UpsertFloat {
            float: fl,
            owned_paragraphs: vec![Paragraph::with_text(
                inner,
                "Boxed text",
                ParagraphProps::default(),
            )],
            owned_tables: Vec::new(),
        }],
    ))
    .unwrap();

    let back = reopen(&doc);
    assert_eq!(back.floats.len(), 1, "text box was dropped on save");
    let shape = back
        .floats
        .values()
        .next()
        .unwrap()
        .shape()
        .expect("a text box");
    assert_eq!(shape.transform.degrees(), 90.0);
    assert!(shape.text_box);
    let Block::Paragraph(pid) = shape.blocks[0] else {
        panic!("text box lost its paragraph");
    };
    assert_eq!(back.paragraph(pid).unwrap().plain_text(), "Boxed text");
}
