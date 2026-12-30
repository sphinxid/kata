//! Rotation, mirroring and cropping of pictures, checked on rendered pixels, plus caret geometry
//! around pictures.
use kata_layout::{DrawCommand, LayoutEngine, LayoutSnapshot};
use kata_model::{
    DocOp, DocPos, Document, ImageCrop, InlineKind, ObjectTransform, Run, RunProps, Transaction,
};
use kata_primitives::{Emu, PointTwip, RectTwip, Twip};
use kata_render::{CpuPageRenderer, RgbaImage};

const DPI: f32 = 96.0;
const RED: [u8; 3] = [220, 0, 0];
const BLUE: [u8; 3] = [0, 0, 220];

/// 40x20 picture: red left half, blue right half.
fn two_tone_png() -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, 40, 20);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().unwrap();
    let data: Vec<u8> = (0..40 * 20)
        .flat_map(|i| if i % 40 < 20 { RED } else { BLUE })
        .collect();
    writer.write_image_data(&data).unwrap();
    writer.finish().unwrap();
    out
}

fn picture(transform: ObjectTransform, crop: ImageCrop) -> Run {
    Run {
        props: RunProps::default(),
        content: InlineKind::InlineImage {
            media_id: "two.png".into(),
            width: Emu::from_twip(Twip(2880)),
            height: Emu::from_twip(Twip(1440)),
            crop,
            alt: String::new(),
            transform,
            format: Box::default(),
        },
        revision: None,
        passthrough: None,
    }
}

fn doc_with(runs: Vec<Run>) -> Document {
    let mut doc = Document::new_empty();
    doc.media.insert("two.png".into(), two_tone_png());
    let para = doc.first_paragraph_id();
    doc.apply(Transaction::new(
        "runs",
        vec![DocOp::ReplaceRuns { para, runs }],
    ))
    .unwrap();
    doc
}

fn image_dest(snap: &LayoutSnapshot) -> RectTwip {
    snap.pages[0]
        .display_list
        .commands
        .iter()
        .find_map(|c| match c {
            DrawCommand::DrawImage { dest, .. } => Some(*dest),
            _ => None,
        })
        .unwrap()
}

/// Renders one picture and returns the page plus a sampler taking offsets (twips) from its centre.
fn render(transform: ObjectTransform, crop: ImageCrop) -> (RgbaImage, RectTwip) {
    let doc = doc_with(vec![picture(transform, crop)]);
    let mut engine = LayoutEngine::deterministic();
    let snap = engine.layout_full(&doc).unwrap();
    let img = CpuPageRenderer::new().render_page_with_media_to_rgba(
        &snap.pages[0].display_list,
        engine.fonts(),
        &doc.media,
        DPI,
    );
    (img, image_dest(&snap))
}

fn sample((img, dest): &(RgbaImage, RectTwip), dx: i32, dy: i32) -> [u8; 3] {
    let x = Twip(dest.x.0 + dest.width.0 / 2 + dx).to_px_f32(DPI) as u32;
    let y = Twip(dest.y.0 + dest.height.0 / 2 + dy).to_px_f32(DPI) as u32;
    let i = ((y * img.width + x) * 4) as usize;
    [img.pixels[i], img.pixels[i + 1], img.pixels[i + 2]]
}

fn turned(degrees: f64) -> ObjectTransform {
    ObjectTransform::default().with_degrees(degrees)
}

#[test]
fn quarter_turns_and_flips_move_the_right_pixels() {
    let none = ImageCrop::default();
    let upright = render(turned(0.0), none);
    assert_eq!(
        (sample(&upright, -900, 0), sample(&upright, 900, 0)),
        (RED, BLUE)
    );

    // Clockwise: the left edge ends up on top.
    let quarter = render(turned(90.0), none);
    assert_eq!(
        (sample(&quarter, 0, -900), sample(&quarter, 0, 900)),
        (RED, BLUE)
    );
    assert_eq!(sample(&quarter, 1000, 0), [255; 3], "picture is now narrow");

    let half = render(turned(180.0), none);
    assert_eq!((sample(&half, -900, 0), sample(&half, 900, 0)), (BLUE, RED));

    let flipped = ObjectTransform {
        flip_h: true,
        ..ObjectTransform::default()
    };
    let mirrored = render(flipped, none);
    assert_eq!(
        (sample(&mirrored, -900, 0), sample(&mirrored, 900, 0)),
        (BLUE, RED)
    );

    // Mirroring happens before turning, as in Word.
    let both = render(flipped.with_degrees(90.0), none);
    assert_eq!((sample(&both, 0, -900), sample(&both, 0, 900)), (BLUE, RED));
}

#[test]
fn free_rotation_and_crop_render_where_layout_says() {
    let tilted = render(turned(45.0), ImageCrop::default());
    assert_eq!(
        (sample(&tilted, -600, -600), sample(&tilted, 600, 600)),
        (RED, BLUE)
    );
    assert_eq!(sample(&tilted, 900, -900), [255; 3]);

    let right_half = ImageCrop {
        left_permille: 500,
        ..ImageCrop::default()
    };
    let cropped = render(turned(0.0), right_half);
    assert_eq!(
        (sample(&cropped, -900, 0), sample(&cropped, 900, 0)),
        (BLUE, BLUE)
    );
}

#[test]
fn line_reserves_the_rotated_bounds() {
    let height = |deg: f64| {
        let doc = doc_with(vec![picture(turned(deg), ImageCrop::default())]);
        let snap = LayoutEngine::deterministic().layout_full(&doc).unwrap();
        snap.pages[0].lines[0].line.height
    };
    assert!(height(0.0) >= Twip(1440) && height(0.0) < Twip(2000));
    assert!(height(90.0) >= Twip(2880));
    // 45 degrees: (2880 + 1440) / sqrt(2) = 3055
    assert!(height(45.0) >= Twip(3054));
}

#[test]
fn rotation_normalizes_and_ignores_garbage() {
    let t = turned(-90.0);
    assert_eq!(t, turned(270.0));
    assert_eq!(turned(720.0), turned(0.0));
    assert_eq!(t.with_degrees(f64::NAN), t);
    assert_eq!(t.with_degrees(f64::INFINITY), t);
    assert_eq!(t.bounds(Twip(2881), Twip(1441)), (Twip(1441), Twip(2881)));
}

#[test]
fn caret_and_clicks_resolve_around_pictures() {
    let doc = doc_with(vec![
        Run::text("ab", RunProps::default()),
        picture(turned(0.0), ImageCrop::default()),
        picture(turned(90.0), ImageCrop::default()),
        Run::text("cd", RunProps::default()),
    ]);
    let para = doc.first_paragraph_id();
    let snap = LayoutEngine::deterministic().layout_full(&doc).unwrap();
    let x = |offset| snap.caret_rect(DocPos::body(para, offset)).unwrap().1.x.0;
    assert_eq!(x(3) - x(2), 2880, "caret steps over the first picture");
    assert_eq!(x(4) - x(3), 1440, "caret steps over the turned picture");
    assert!(x(5) > x(4));

    let y = snap.pages[0].lines[0].y + Twip(700);
    let click = |x: i32| {
        snap.hit_test(0, PointTwip { x: Twip(x), y })
            .unwrap()
            .byte_offset
    };
    assert_eq!(click(x(2) + 100), 2);
    assert_eq!(click(x(3) - 100), 3);
    assert_eq!(click(x(4) - 100), 4);

    // A paragraph holding nothing but a picture still accepts a caret after it.
    let only = doc_with(vec![picture(turned(0.0), ImageCrop::default())]);
    let para = only.first_paragraph_id();
    let snap = LayoutEngine::deterministic().layout_full(&only).unwrap();
    let end = snap.caret_rect(DocPos::body(para, 1)).unwrap().1;
    let hit = snap
        .hit_test(
            0,
            PointTwip {
                x: end.x + Twip(500),
                y: end.y + Twip(100),
            },
        )
        .unwrap();
    assert_eq!(hit.byte_offset, 1);
}
