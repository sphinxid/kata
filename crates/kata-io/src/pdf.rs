use std::collections::BTreeMap;
use std::path::Path;

use kata_layout::{DrawCommand, FontDatabase, FontId, LayoutSnapshot};
use kata_model::{Document, ImageCrop, ObjectTransform};
use kata_primitives::RectTwip;
use krilla::action::{Action, LinkAction};
use krilla::annotation::{Annotation, LinkAnnotation, Target};
use krilla::color::rgb;
use krilla::destination::XyzDestination;
use krilla::geom::{PathBuilder, Point, Rect};
use krilla::image::Image;
use krilla::num::NormalizedF32;
use krilla::outline::{Outline, OutlineNode};
use krilla::page::PageSettings;
use krilla::paint::{Fill, FillRule, Stroke, StrokeDash};
use krilla::text::{Font, GlyphId, KrillaGlyph, TextDirection};

use crate::IoError;

fn load_image(raw: &[u8]) -> Option<Image> {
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
    let mut pdf_doc = krilla::Document::new();
    let mut font_cache: BTreeMap<FontId, Font> = BTreeMap::new();
    let mut image_cache: BTreeMap<String, Option<Image>> = BTreeMap::new();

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
        for pl in &page.lines {
            if let Some(para) = doc.paragraph(pl.line.para_id) {
                if seen_headings.insert(para.id)
                    && let Some(resolved_ppr) = doc.resolve_paragraph_props(para.id)
                    && resolved_ppr.outline_level.is_some()
                {
                    let title = para.plain_text();
                    if !title.trim().is_empty() {
                        let dest = XyzDestination::new(
                            page.page_index,
                            Point::from_xy(pl.x.to_pt_f32(), pl.y.to_pt_f32()),
                        );
                        outline.push_child(OutlineNode::new(title, dest));
                    }
                }

                for link in &para.hyperlinks {
                    if !link.target.starts_with('#')
                        && pl.line.byte_start < link.end_offset
                        && pl.line.byte_end > link.start_offset
                        && let Some(rect) = Rect::from_xywh(
                            (pl.x + pl.line.x_start).to_pt_f32(),
                            pl.y.to_pt_f32(),
                            pl.line.content_width.to_pt_f32().max(10.0),
                            pl.line.height.to_pt_f32().max(6.0),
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
                } => {
                    if text.is_empty() || color.a == 0 {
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
                    if let Some(placed) = placed_glyphs(text, glyphs, size) {
                        surface.draw_glyphs(start, &placed, krilla_font, text, size, false);
                    } else {
                        let direction = TextDirection::Auto;
                        surface.draw_text(start, krilla_font, size, text, false, direction);
                    }
                }
                DrawCommand::DrawImage {
                    media_id,
                    dest,
                    crop,
                    transform,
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
                        .entry(media_id.clone())
                        .or_insert_with(|| doc.media.get(media_id).and_then(|raw| load_image(raw)));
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

/// The glyphs where the screen shows them, so that lines are exactly as long in the PDF. `None` for
/// scripts whose letters change shape next to each other, which the PDF library takes care of.
fn placed_glyphs(
    text: &str,
    glyphs: &[kata_layout::PositionedGlyph],
    size: f32,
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
            let advance = glyph.advance.to_pt_f32() / size;
            let offset = glyph.x_offset.to_pt_f32() / size - pen;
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
