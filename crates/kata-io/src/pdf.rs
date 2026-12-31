use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use kata_layout::metafile::{picture_bytes, picture_file};
use kata_layout::soft::soft_mask;
use kata_layout::{
    DrawCommand, FontDatabase, FontId, LayoutSnapshot, Paint, PathOp, PathStroke, PictureTint,
};
use kata_model::{Document, ImageCrop, ObjectTransform};
use kata_primitives::{Color, RectTwip, Twip};
use krilla::action::{Action, LinkAction};
use krilla::annotation::{Annotation, LinkAnnotation, Target};
use krilla::color::rgb;
use krilla::destination::XyzDestination;
use krilla::geom::{PathBuilder, Point, Rect};
use krilla::image::Image;
use krilla::num::NormalizedF32;
use krilla::outline::{Outline, OutlineNode};
use krilla::page::PageSettings;
use krilla::paint::{
    Fill, FillRule, LineCap, LinearGradient, RadialGradient, SpreadMethod, Stop, Stroke, StrokeDash,
};
use krilla::surface::Surface;
use krilla::text::{Font, GlyphId, KrillaGlyph, TextDirection};

use crate::IoError;

fn load_picture(doc: &Document, media_id: &str, tint: PictureTint, careful: bool) -> Option<Image> {
    let file = doc.media.get(picture_file(media_id))?;
    let bytes = picture_bytes(media_id, file)?;
    if careful && image::load_from_memory(&bytes).is_err() {
        return None;
    }
    load_image(&bytes, tint)
}

fn load_image(raw: &[u8], tint: PictureTint) -> Option<Image> {
    if !tint.is_none() {
        let mut rgba = image::load_from_memory(raw).ok()?.to_rgba8();
        let (w, h) = rgba.dimensions();
        tint.apply(&mut rgba, w, h);
        return Some(Image::from_rgba8(rgba.into_raw(), w, h));
    }
    let data = || raw.to_vec().into();
    // PNG and JPEG embed directly; anything else the screen renderer can show is re-encoded.
    Image::from_png(data(), true)
        .or_else(|_| Image::from_jpeg(data(), true))
        .ok()
        .or_else(|| {
            let rgba = image::load_from_memory(raw).ok()?.to_rgba8();
            let (w, h) = rgba.dimensions();
            Some(Image::from_rgba8(rgba.into_raw(), w, h))
        })
}

const EMU_PER_PT: f32 = 12_700.0;

fn points([x, y]: [i32; 2]) -> (f32, f32) {
    (x as f32 / EMU_PER_PT, y as f32 / EMU_PER_PT)
}

fn pdf_path(ops: &[PathOp]) -> Option<krilla::geom::Path> {
    let mut path = PathBuilder::new();
    for op in ops {
        match *op {
            PathOp::Move(p) => {
                let (x, y) = points(p);
                path.move_to(x, y);
            }
            PathOp::Line(p) => {
                let (x, y) = points(p);
                path.line_to(x, y);
            }
            PathOp::Cubic([a, b, c, d, x, y]) => {
                let ((a, b), (c, d), (x, y)) = (points([a, b]), points([c, d]), points([x, y]));
                path.cubic_to(a, b, c, d, x, y);
            }
            PathOp::Close => path.close(),
        }
    }
    path.finish()
}

fn alpha(color: Color) -> NormalizedF32 {
    NormalizedF32::new(f32::from(color.a) / 255.0).unwrap_or(NormalizedF32::ONE)
}

/// The paint and its opacity; `None` for pictures.
fn pdf_paint(paint: &Paint) -> Option<(krilla::paint::Paint, NormalizedF32)> {
    let list = |stops: &[(u16, Color)]| -> Vec<Stop> {
        let stop = |(at, color): &(u16, Color)| Stop {
            offset: NormalizedF32::new(f32::from(*at) / 1000.0).unwrap_or(NormalizedF32::ONE),
            color: rgb::Color::new(color.r, color.g, color.b).into(),
            opacity: alpha(*color),
        };
        stops.iter().map(stop).collect()
    };
    let transform = krilla::geom::Transform::identity();
    let paint = match paint {
        Paint::Solid(color) => {
            let paint = rgb::Color::new(color.r, color.g, color.b).into();
            return Some((paint, alpha(*color)));
        }
        Paint::Linear { from, to, stops } => {
            let ((x1, y1), (x2, y2)) = (points(*from), points(*to));
            LinearGradient {
                x1,
                y1,
                x2,
                y2,
                transform,
                spread_method: SpreadMethod::Pad,
                stops: list(stops),
                anti_alias: false,
            }
            .into()
        }
        Paint::Radial {
            center,
            radius,
            stops,
        } => {
            let (x, y) = points(*center);
            RadialGradient {
                fx: x,
                fy: y,
                fr: 0.0,
                cx: x,
                cy: y,
                cr: *radius as f32 / EMU_PER_PT,
                transform,
                spread_method: SpreadMethod::Pad,
                stops: list(stops),
                anti_alias: false,
            }
            .into()
        }
        Paint::Picture { .. } => return None,
    };
    Some((paint, NormalizedF32::ONE))
}

fn pdf_stroke(stroke: &PathStroke, paint: krilla::paint::Paint, opacity: NormalizedF32) -> Stroke {
    let width = (stroke.width as f32 / EMU_PER_PT).max(0.25);
    // Round ends reach into the gaps.
    let ends = if stroke.round { width } else { 0.0 };
    let dash = stroke.dash.iter().enumerate().map(|(n, part)| {
        let length = *part as f32 / EMU_PER_PT;
        if n % 2 == 0 {
            (length - ends).max(0.01)
        } else {
            length + ends
        }
    });
    Stroke {
        paint,
        width,
        opacity,
        line_cap: if stroke.round {
            LineCap::Round
        } else {
            LineCap::Butt
        },
        miter_limit: 8.0,
        dash: (!stroke.dash.is_empty()).then(|| StrokeDash {
            array: dash.collect(),
            offset: 0.0,
        }),
        ..Stroke::default()
    }
}

fn draw_picture_at(surface: &mut Surface<'_>, image: Image, [x, y, w, h]: [f32; 4]) {
    if let Some(size) = krilla::geom::Size::from_wh(w.max(0.01), h.max(0.01)) {
        surface.push_transform(&krilla::geom::Transform::from_translate(x, y));
        surface.draw_image(image, size);
        surface.pop();
    }
}

/// Maps a frame's own space (origin at its top-left corner) to page points.
fn pdf_transform(frame: RectTwip, transform: ObjectTransform) -> krilla::geom::Transform {
    let [a, b, c, d, e, f] = transform.matrix(
        f64::from(frame.x.to_pt_f32()),
        f64::from(frame.y.to_pt_f32()),
        f64::from(frame.width.to_pt_f32()),
        f64::from(frame.height.to_pt_f32()),
    );
    krilla::geom::Transform::from_row(a as f32, b as f32, c as f32, d as f32, e as f32, f as f32)
}

/// Exports a Kata `Document` + `LayoutSnapshot` to a pure-Rust vector PDF using `krilla`.
/// Guarantees screen == print == PDF layout parity (`TC-IO-001`, `TC-IO-002`).
pub fn export_pdf_bytes(
    doc: &Document,
    layout: &LayoutSnapshot,
    fonts: &FontDatabase,
) -> Result<Vec<u8>, IoError> {
    // Damaged pictures show up only at the end. The second time each is tried first.
    export(doc, layout, fonts, false).or_else(|_| export(doc, layout, fonts, true))
}

fn export(
    doc: &Document,
    layout: &LayoutSnapshot,
    fonts: &FontDatabase,
    careful: bool,
) -> Result<Vec<u8>, IoError> {
    let mut pdf_doc = krilla::Document::new();
    let mut font_cache: BTreeMap<FontId, Font> = BTreeMap::new();
    let mut image_cache: HashMap<(String, PictureTint), Option<Image>> = HashMap::new();

    // Collect heading outline entries across laid-out pages
    let mut outline = Outline::new();
    let mut seen_headings = std::collections::BTreeSet::new();

    for page in &layout.pages {
        let w_pt = page.width.to_pt_f32().max(72.0);
        let h_pt = page.height.to_pt_f32().max(72.0);
        let settings = PageSettings::from_wh(w_pt, h_pt)
            .ok_or_else(|| IoError::Pdf(format!("invalid page dimensions {w_pt}x{h_pt}")))?;
        let mut pdf_page = pdf_doc.start_page_with(settings);

        // Register clickable hyperlink annotations & heading bookmarks for lines on this page
        let vertical = page.vertical_text();
        let own = page
            .lines
            .iter()
            .chain(vertical.into_iter().flat_map(|t| &t.lines));
        for pl in own {
            let on_page = |x, y, w, h| {
                let rect = RectTwip::new(x, y, w, h);
                vertical.map_or(rect, |t| t.to_page(rect))
            };
            if let Some(para) = doc.paragraph(pl.line.para_id) {
                if seen_headings.insert(para.id)
                    && let Some(resolved_ppr) = doc.resolve_paragraph_props(para.id)
                    && resolved_ppr.outline_level.is_some()
                {
                    let title = para.plain_text();
                    if !title.trim().is_empty() {
                        let at = on_page(pl.x, pl.y, pl.line.width, pl.line.height);
                        let dest = XyzDestination::new(
                            page.page_index,
                            Point::from_xy(at.x.to_pt_f32(), at.y.to_pt_f32()),
                        );
                        outline.push_child(OutlineNode::new(title, dest));
                    }
                }

                let left = pl.x + pl.line.x_start;
                let room = on_page(left, pl.y, pl.line.content_width, pl.line.height);
                for link in &para.hyperlinks {
                    if !link.target.starts_with('#')
                        && pl.line.byte_start < link.end_offset
                        && pl.line.byte_end > link.start_offset
                        && let Some(rect) = Rect::from_xywh(
                            room.x.to_pt_f32(),
                            room.y.to_pt_f32(),
                            room.width.to_pt_f32().max(10.0),
                            room.height.to_pt_f32().max(6.0),
                        )
                    {
                        let ann = Annotation::new_link(
                            LinkAnnotation::new(
                                rect,
                                Target::Action(Action::Link(LinkAction::new(link.target.clone()))),
                            ),
                            link.tooltip.clone(),
                        );
                        pdf_page.add_annotation(ann);
                    }
                }
            }
        }

        let mut surface = pdf_page.surface();
        let mut clip_depth = 0_usize;

        for cmd in &page.display_list.commands {
            match cmd {
                DrawCommand::DrawPath {
                    path,
                    paint,
                    stroke,
                } => {
                    let Some(path) = pdf_path(path) else {
                        continue;
                    };
                    if let Paint::Picture {
                        media_id,
                        frame,
                        tint,
                    } = paint
                    {
                        let image = image_cache
                            .entry((media_id.clone(), *tint))
                            .or_insert_with(|| load_picture(doc, media_id, *tint, careful));
                        if let Some(image) = image.clone() {
                            surface.push_clip_path(&path, &FillRule::NonZero);
                            let frame = [frame.x, frame.y, frame.width, frame.height];
                            draw_picture_at(
                                &mut surface,
                                image,
                                frame.map(kata_primitives::Twip::to_pt_f32),
                            );
                            surface.pop();
                        }
                    } else if let Some((paint, opacity)) = pdf_paint(paint) {
                        if let Some(stroke) = stroke {
                            surface.set_fill(None);
                            surface.set_stroke(Some(pdf_stroke(stroke, paint, opacity)));
                        } else {
                            surface.set_stroke(None);
                            surface.set_fill(Some(Fill {
                                paint,
                                opacity,
                                rule: FillRule::NonZero,
                            }));
                        }
                        surface.draw_path(&path);
                    }
                }
                DrawCommand::DrawSoft(shape) => {
                    if let Some(mask) = soft_mask(shape) {
                        let image = Image::from_rgba8(mask.pixels(shape), mask.width, mask.height);
                        let frame = mask.frame.map(|v| v as f32 / EMU_PER_PT);
                        draw_picture_at(&mut surface, image, frame);
                    }
                }
                DrawCommand::PushClipPath(path) => {
                    // Behind an empty path nothing shows.
                    let nothing = || {
                        let mut empty = PathBuilder::new();
                        empty.push_rect(Rect::from_xywh(-2.0, -2.0, 1.0, 1.0)?);
                        empty.finish()
                    };
                    if let Some(path) = pdf_path(path).or_else(nothing) {
                        surface.push_clip_path(&path, &FillRule::NonZero);
                        clip_depth += 1;
                    }
                }
                DrawCommand::FillRect { rect, color } => {
                    if color.a == 0 {
                        continue;
                    }
                    let mut pb = PathBuilder::new();
                    let x = rect.x.to_pt_f32();
                    let y = rect.y.to_pt_f32();
                    let w = rect.width.to_pt_f32();
                    let h = rect.height.to_pt_f32();
                    if w <= 0.0 || h <= 0.0 {
                        continue;
                    }
                    if let Some(r) = Rect::from_xywh(x, y, w, h) {
                        pb.push_rect(r);
                        if let Some(path) = pb.finish() {
                            surface.set_stroke(None);
                            surface.set_fill(Some(Fill {
                                paint: rgb::Color::new(color.r, color.g, color.b).into(),
                                opacity: NormalizedF32::new(f32::from(color.a) / 255.0)
                                    .unwrap_or(NormalizedF32::ONE),
                                rule: FillRule::NonZero,
                            }));
                            surface.draw_path(&path);
                        }
                    }
                }
                DrawCommand::StrokeLine {
                    x0,
                    y0,
                    x1,
                    y1,
                    width,
                    dashed,
                    dotted,
                    color,
                } => {
                    if color.a == 0 {
                        continue;
                    }
                    let mut pb = PathBuilder::new();
                    pb.move_to(x0.to_pt_f32(), y0.to_pt_f32());
                    pb.line_to(x1.to_pt_f32(), y1.to_pt_f32());
                    if let Some(path) = pb.finish() {
                        let dash = if *dashed {
                            Some(StrokeDash {
                                array: vec![3.0, 2.0],
                                offset: 0.0,
                            })
                        } else if *dotted {
                            Some(StrokeDash {
                                array: vec![1.0, 1.5],
                                offset: 0.0,
                            })
                        } else {
                            None
                        };
                        surface.set_fill(None);
                        surface.set_stroke(Some(Stroke {
                            paint: rgb::Color::new(color.r, color.g, color.b).into(),
                            width: width.to_pt_f32().max(0.25),
                            opacity: NormalizedF32::new(f32::from(color.a) / 255.0)
                                .unwrap_or(NormalizedF32::ONE),
                            dash,
                            ..Stroke::default()
                        }));
                        surface.draw_path(&path);
                    }
                }
                DrawCommand::DrawGlyphRun {
                    font_id,
                    font_size,
                    origin_x,
                    baseline_y,
                    color,
                    text,
                    glyphs,
                    shaped,
                    scale,
                } => {
                    // Text that cannot be seen is there to be found and copied.
                    if text.is_empty() {
                        continue;
                    }
                    let krilla_font = if let Some(f) = font_cache.get(font_id) {
                        f.clone()
                    } else if let Some(bytes) = fonts.font_bytes(*font_id) {
                        let Some(f) = Font::new(bytes.into(), fonts.font_index(*font_id)) else {
                            continue;
                        };
                        font_cache.insert(*font_id, f.clone());
                        f
                    } else {
                        continue;
                    };
                    surface.set_stroke(None);
                    surface.set_fill(Some(Fill {
                        paint: rgb::Color::new(color.r, color.g, color.b).into(),
                        opacity: NormalizedF32::new(f32::from(color.a) / 255.0)
                            .unwrap_or(NormalizedF32::ONE),
                        rule: FillRule::NonZero,
                    }));
                    let start = Point::from_xy(origin_x.to_pt_f32(), baseline_y.to_pt_f32());
                    let size = font_size.to_pt_f32().max(1.0);
                    let wide = f32::from((*scale).max(1)) / 100.0;
                    let stretched = *scale != 100;
                    if stretched {
                        surface.push_transform(&krilla::geom::Transform::from_row(
                            wide,
                            0.0,
                            0.0,
                            1.0,
                            start.x * (1.0 - wide),
                            0.0,
                        ));
                    }
                    // The places of the letters are counted in stretched letters.
                    let across = size * wide;
                    if !shaped.is_empty() {
                        let (text, placed) = shaped_glyphs(shaped, size, across);
                        surface.draw_glyphs(start, &placed, krilla_font, &text, size, false);
                    } else if let Some(placed) = placed_glyphs(text, glyphs, size, across) {
                        surface.draw_glyphs(start, &placed, krilla_font, text, size, false);
                    } else {
                        let direction = TextDirection::Auto;
                        surface.draw_text(start, krilla_font, size, text, false, direction);
                    }
                    if stretched {
                        surface.pop();
                    }
                }
                DrawCommand::DrawImage {
                    media_id,
                    dest,
                    crop,
                    transform,
                    tint,
                } => {
                    let w = dest.width.to_pt_f32().max(1.0);
                    let h = dest.height.to_pt_f32().max(1.0);
                    // The visible part of a cropped picture fills the frame, so the full picture
                    // is drawn larger and clipped to it.
                    let side = |permille: u16| f32::from(permille.min(999)) / 1000.0;
                    let (left, top) = (side(crop.left_permille), side(crop.top_permille));
                    let full_w = w / (1.0 - left - side(crop.right_permille)).max(0.001);
                    let full_h = h / (1.0 - top - side(crop.bottom_permille)).max(0.001);
                    let image = image_cache
                        .entry((media_id.clone(), *tint))
                        .or_insert_with(|| load_picture(doc, media_id, *tint, careful));
                    if let (Some(image), Some(size), Some(frame)) = (
                        image.clone(),
                        krilla::geom::Size::from_wh(full_w, full_h),
                        Rect::from_xywh(0.0, 0.0, w, h),
                    ) {
                        surface.push_transform(&pdf_transform(*dest, *transform));
                        let cropped = *crop != ImageCrop::default();
                        let mut clip = PathBuilder::new();
                        clip.push_rect(frame);
                        let clip = clip.finish().filter(|_| cropped);
                        if let Some(path) = &clip {
                            surface.push_clip_path(path, &FillRule::NonZero);
                        }
                        surface.push_transform(&krilla::geom::Transform::from_translate(
                            -left * full_w,
                            -top * full_h,
                        ));
                        surface.draw_image(image, size);
                        surface.pop();
                        if clip.is_some() {
                            surface.pop();
                        }
                        surface.pop();
                    }
                }
                DrawCommand::PushTransform { frame, transform } => {
                    let origin = krilla::geom::Transform::from_translate(
                        -frame.x.to_pt_f32(),
                        -frame.y.to_pt_f32(),
                    );
                    surface.push_transform(&pdf_transform(*frame, *transform));
                    surface.push_transform(&origin);
                }
                DrawCommand::PushMatrix(matrix) => {
                    let [a, b, c, d, e, f] = matrix.map(|v| v as f32);
                    let points = kata_primitives::Emu::PER_PT as f32;
                    let own = krilla::geom::Transform::from_row(
                        a / 1e6,
                        b / 1e6,
                        c / 1e6,
                        d / 1e6,
                        e / points,
                        f / points,
                    );
                    surface.push_transform(&own);
                    surface.push_transform(&krilla::geom::Transform::identity());
                }
                DrawCommand::PopTransform => {
                    surface.pop();
                    surface.pop();
                }
                DrawCommand::PushClip(rect) => {
                    let mut pb = PathBuilder::new();
                    if let Some(r) = Rect::from_xywh(
                        rect.x.to_pt_f32(),
                        rect.y.to_pt_f32(),
                        rect.width.to_pt_f32().max(1.0),
                        rect.height.to_pt_f32().max(1.0),
                    ) {
                        pb.push_rect(r);
                        if let Some(path) = pb.finish() {
                            surface.push_clip_path(&path, &FillRule::NonZero);
                            clip_depth += 1;
                        }
                    }
                }
                DrawCommand::PopClip => {
                    if clip_depth > 0 {
                        surface.pop();
                        clip_depth -= 1;
                    }
                }
            }
        }

        while clip_depth > 0 {
            surface.pop();
            clip_depth -= 1;
        }
        surface.finish();
        pdf_page.finish();
    }

    if !seen_headings.is_empty() {
        pdf_doc.set_outline(outline);
    }

    pdf_doc.finish().map_err(|e| IoError::Pdf(format!("{e:?}")))
}

pub fn export_pdf_file(
    doc: &Document,
    layout: &LayoutSnapshot,
    fonts: &FontDatabase,
    path: &Path,
) -> Result<(), IoError> {
    let bytes = export_pdf_bytes(doc, layout, fonts)?;
    std::fs::write(path, bytes)?;
    Ok(())
}

/// Glyphs of letters that depend on their neighbours, and the text that they stand for.
fn shaped_glyphs(
    shaped: &[kata_layout::ShapedGlyph],
    size: f32,
    across: f32,
) -> (String, Vec<KrillaGlyph>) {
    let mut text = String::new();
    let mut range = 0..0;
    let next = shaped.iter().skip(1).map(|g| g.x_offset);
    let placed = shaped
        .iter()
        .zip(next.chain([Twip::ZERO]))
        .map(|(glyph, next)| {
            if !glyph.text.is_empty() {
                range = text.len()..text.len() + glyph.text.len();
                text.push_str(&glyph.text);
            }
            KrillaGlyph {
                glyph_id: GlyphId::new(glyph.glyph_id),
                text_range: range.clone(),
                x_advance: (next - glyph.x_offset).to_pt_f32() / across,
                x_offset: 0.0,
                y_offset: -glyph.y_offset.to_pt_f32() / size,
                y_advance: 0.0,
                location: None,
            }
        })
        .collect();
    (text, placed)
}

/// The glyphs where the screen shows them, so that lines are exactly as long in the PDF. `None` for
/// scripts whose letters change shape next to each other, which the PDF library takes care of.
fn placed_glyphs(
    text: &str,
    glyphs: &[kata_layout::PositionedGlyph],
    size: f32,
    across: f32,
) -> Option<Vec<KrillaGlyph>> {
    let joining = |c: char| matches!(c as u32, 0x0300..=0x036F | 0x0590..=0x109F | 0x1780..=0x17FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFE);
    if text.chars().count() != glyphs.len() || text.chars().any(joining) {
        return None;
    }
    let mut pen = 0.0;
    let placed = text
        .char_indices()
        .zip(glyphs)
        .map(|((at, c), glyph)| {
            let advance = glyph.advance.to_pt_f32() / across;
            let offset = glyph.x_offset.to_pt_f32() / across - pen;
            pen += advance;
            KrillaGlyph {
                glyph_id: GlyphId::new(glyph.glyph_id),
                text_range: at..at + c.len_utf8(),
                x_advance: advance,
                x_offset: offset,
                y_offset: -glyph.y_offset.to_pt_f32() / size,
                y_advance: 0.0,
                location: None,
            }
        })
        .collect();
    Some(placed)
}
