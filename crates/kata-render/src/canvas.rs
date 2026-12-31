//! Turns pages and the controls of the window into shapes, for whatever draws them.

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use kata_layout::metafile::{picture_bytes, picture_file};
use kata_layout::soft::soft_mask;
use kata_layout::{
    DrawCommand, FontDatabase, FontId, ImageCrop, Paint, PathOp, PathStroke, PictureTint, SoftShape,
};
use kata_primitives::{Color, Twip};
use peniko::color::{AlphaColor, DynamicColor, Srgb};
use peniko::kurbo::{Affine, BezPath, Cap, Join, Rect, RoundedRect, RoundedRectRadii, Stroke};
use peniko::{Blob, ColorStop, FontData, Gradient, ImageAlphaType, ImageData, ImageFormat};

use crate::{PagePlace, UiDrawCmd};

/// A letter shape and where its base line starts.
#[derive(Copy, Clone, Debug)]
pub(crate) struct Glyph {
    pub id: u32,
    pub x: f32,
    pub y: f32,
}

/// What shapes are filled with.
pub(crate) enum Brush<I> {
    Color(Color),
    Gradient(Gradient),
    Picture(I),
}

/// Something that can be drawn on.
pub(crate) trait Canvas {
    /// A picture as it is kept from one time to the next.
    type Image: Clone;

    fn image(data: ImageData) -> Self::Image;
    fn set_transform(&mut self, transform: Affine);
    fn set_paint(&mut self, brush: Brush<Self::Image>);
    fn set_paint_transform(&mut self, transform: Affine);
    fn reset_paint_transform(&mut self) {
        self.set_paint_transform(Affine::IDENTITY);
    }
    fn set_stroke(&mut self, stroke: Stroke);
    fn fill_rect(&mut self, rect: &Rect);
    fn stroke_rect(&mut self, rect: &Rect);
    fn fill_path(&mut self, path: &BezPath);
    fn stroke_path(&mut self, path: &BezPath);
    fn push_clip_rect(&mut self, rect: &Rect);
    fn push_clip_path(&mut self, path: &BezPath);
    fn pop_clip(&mut self);
    fn glyphs(&mut self, font: &FontData, size: f32, glyphs: &[Glyph]);
}

/// All that a window shows at one time.
#[derive(Copy, Clone)]
pub struct Frame<'a> {
    /// Size in pixels of the screen
    pub width: u32,
    pub height: u32,
    /// Pixels of the screen for one unit of all that is drawn: 1.25 if the system shows all at 125%
    pub scale: f64,
    pub bg: Color,
    pub ui_behind: &'a [UiDrawCmd],
    pub pages: &'a [PagePlace<'a>],
    pub page_overlays: &'a [UiDrawCmd],
    pub ui_front: &'a [UiDrawCmd],
    pub fonts: &'a FontDatabase,
    pub media: &'a kata_primitives::Files,
}

/// Makes all that is drawn on a canvas larger.
struct Scaled<'a, C: Canvas> {
    canvas: &'a mut C,
    scale: f64,
    /// Whether what follows is only made larger, and has one colour.
    upright: bool,
    plain: bool,
}

impl<'a, C: Canvas> Scaled<'a, C> {
    fn new(canvas: &'a mut C, scale: f64) -> Self {
        let mut scaled = Self {
            canvas,
            scale,
            upright: true,
            plain: true,
        };
        scaled.set_transform(Affine::IDENTITY);
        scaled
    }

    /// Moves the edges to whole pixels: thin lines would be blurred between two of them.
    fn sharp(&self, rect: &Rect) -> Rect {
        let edges = |from: f64, to: f64| {
            let first = (from * self.scale).round();
            let last = (to * self.scale).round().max(first + 1.0);
            (first / self.scale, last / self.scale)
        };
        let ((x0, x1), (y0, y1)) = (edges(rect.x0, rect.x1), edges(rect.y0, rect.y1));
        Rect::new(x0, y0, x1, y1)
    }
}

impl<C: Canvas> Canvas for Scaled<'_, C> {
    type Image = C::Image;

    fn image(data: ImageData) -> C::Image {
        C::image(data)
    }

    fn set_transform(&mut self, transform: Affine) {
        self.upright = transform == Affine::IDENTITY;
        self.canvas
            .set_transform(Affine::scale(self.scale) * transform);
    }

    fn set_paint(&mut self, brush: Brush<C::Image>) {
        self.plain = matches!(brush, Brush::Color(_));
        self.canvas.set_paint(brush);
    }

    fn set_paint_transform(&mut self, transform: Affine) {
        self.canvas.set_paint_transform(transform);
    }

    fn reset_paint_transform(&mut self) {
        self.canvas.reset_paint_transform();
    }

    fn set_stroke(&mut self, stroke: Stroke) {
        self.canvas.set_stroke(stroke);
    }

    fn fill_rect(&mut self, rect: &Rect) {
        if self.upright && self.plain {
            self.canvas.fill_rect(&self.sharp(rect));
        } else {
            self.canvas.fill_rect(rect);
        }
    }

    fn stroke_rect(&mut self, rect: &Rect) {
        self.canvas.stroke_rect(rect);
    }

    fn fill_path(&mut self, path: &BezPath) {
        self.canvas.fill_path(path);
    }

    fn stroke_path(&mut self, path: &BezPath) {
        self.canvas.stroke_path(path);
    }

    fn push_clip_rect(&mut self, rect: &Rect) {
        self.canvas.push_clip_rect(rect);
    }

    fn push_clip_path(&mut self, path: &BezPath) {
        self.canvas.push_clip_path(path);
    }

    fn pop_clip(&mut self) {
        self.canvas.pop_clip();
    }

    fn glyphs(&mut self, font: &FontData, size: f32, glyphs: &[Glyph]) {
        self.canvas.glyphs(font, size, glyphs);
    }
}

/// Fonts and pictures that were needed already.
pub(crate) struct Painter<I> {
    fonts: BTreeMap<FontId, FontData>,
    pictures: BTreeMap<ImageKey, Option<(I, u32, u32)>>,
    soft: HashMap<u64, Option<SoftImage<I>>>,
}

/// A mask in its colour, its place on the page in EMU and its size in pixels.
type SoftImage<I> = (I, [f64; 4], u32, u32);

/// Identifies decoded pixels. The fingerprint guards against another document reusing a media name.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct ImageKey {
    media_id: String,
    fingerprint: u64,
    crop: [u16; 4],
}

impl ImageKey {
    fn new(media_id: &str, raw: &[u8], crop: ImageCrop, tint: PictureTint) -> Self {
        // Hashing whole photos every frame is too slow, so sample both ends and an even spread.
        const EDGE: usize = 4096;
        let mut h = DefaultHasher::new();
        raw.len().hash(&mut h);
        tint.hash(&mut h);
        raw[..raw.len().min(EDGE)].hash(&mut h);
        raw[raw.len().saturating_sub(EDGE)..].hash(&mut h);
        for byte in raw.iter().step_by((raw.len() / 1024).max(1)) {
            byte.hash(&mut h);
        }
        Self {
            media_id: media_id.to_string(),
            fingerprint: h.finish(),
            crop: [
                crop.left_permille,
                crop.top_permille,
                crop.right_permille,
                crop.bottom_permille,
            ],
        }
    }
}

impl<I: Clone> Painter<I> {
    pub fn new() -> Self {
        Self {
            fonts: BTreeMap::new(),
            pictures: BTreeMap::new(),
            soft: HashMap::new(),
        }
    }

    /// Decodes and crops a picture once, then reuses the pixels for every following frame.
    fn get_image<C: Canvas<Image = I>>(
        &mut self,
        media_id: &str,
        raw: &[u8],
        crop: ImageCrop,
        tint: PictureTint,
    ) -> Option<(I, u32, u32)> {
        const MOST_KEPT: usize = 64;
        let key = ImageKey::new(media_id, raw, crop, tint);
        if let Some(hit) = self.pictures.get(&key) {
            return hit.clone();
        }
        if self.pictures.len() >= MOST_KEPT {
            self.pictures.clear();
        }
        let decoded = picture_bytes(media_id, raw).and_then(|raw| decode_cropped(&raw, crop, tint));
        let decoded = decoded.map(|(data, w, h)| (C::image(data), w, h));
        self.pictures.insert(key, decoded.clone());
        decoded
    }

    fn get_soft<C: Canvas<Image = I>>(&mut self, shape: &SoftShape) -> Option<SoftImage<I>> {
        const MOST_KEPT: usize = 128;
        let mut hasher = DefaultHasher::new();
        shape.hash(&mut hasher);
        let key = hasher.finish();
        if let Some(hit) = self.soft.get(&key) {
            return hit.clone();
        }
        if self.soft.len() >= MOST_KEPT {
            self.soft.clear();
        }
        let image = soft_mask(shape).map(|mask| {
            let data = image_data(mask.pixels(shape), mask.width, mask.height);
            (C::image(data), mask.frame, mask.width, mask.height)
        });
        self.soft.insert(key, image.clone());
        image
    }

    fn get_font_data(&mut self, fonts: &FontDatabase, font_id: FontId) -> Option<FontData> {
        if let Some(fd) = self.fonts.get(&font_id) {
            return Some(fd.clone());
        }
        let bytes: Arc<Vec<u8>> = fonts.font_bytes(font_id)?;
        let fd = FontData::new(Blob::new(bytes), fonts.font_index(font_id));
        self.fonts.insert(font_id, fd.clone());
        Some(fd)
    }

    pub fn encode_viewport<C: Canvas<Image = I>>(&mut self, ctx: &mut C, frame: &Frame<'_>) {
        ctx.set_paint(Brush::Color(frame.bg));
        let (w, h) = (f64::from(frame.width), f64::from(frame.height));
        ctx.fill_rect(&Rect::new(0.0, 0.0, w, h));
        if (frame.scale - 1.0).abs() < 1e-6 {
            self.encode_frame(ctx, frame);
        } else {
            self.encode_frame(&mut Scaled::new(ctx, frame.scale), frame);
        }
    }

    fn encode_frame<C: Canvas<Image = I>>(&mut self, ctx: &mut C, frame: &Frame<'_>) {
        let (fonts, media) = (frame.fonts, frame.media);
        self.encode_ui_cmds(ctx, frame.ui_behind, fonts, media);
        for place in frame.pages {
            if let Some([x, y, w, h]) = place.clip.map(|c| c.map(f64::from)) {
                ctx.set_transform(Affine::IDENTITY);
                ctx.push_clip_rect(&Rect::new(x, y, x + w, y + h));
            }
            let (x, y, dpi) = (place.x, place.y, place.dpi);
            self.encode_commands(ctx, &place.page.commands, fonts, media, x, y, dpi);
            if place.clip.is_some() {
                ctx.pop_clip();
            }
        }
        self.encode_ui_cmds(ctx, frame.page_overlays, fonts, media);
        self.encode_ui_cmds(ctx, frame.ui_front, fonts, media);
    }

    fn encode_ui_cmds<C: Canvas<Image = I>>(
        &mut self,
        ctx: &mut C,
        cmds: &[UiDrawCmd],
        fonts: &FontDatabase,
        media: &kata_primitives::Files,
    ) {
        let mut clip_depth = 0_usize;
        for cmd in cmds {
            match cmd {
                UiDrawCmd::Drawing {
                    x,
                    y,
                    dpi,
                    commands,
                } => self.encode_commands(ctx, commands, fonts, media, *x, *y, *dpi),
                UiDrawCmd::FillRect { x, y, w, h, color } => {
                    if color.a == 0 || *w <= 0.0 || *h <= 0.0 {
                        continue;
                    }
                    ctx.set_transform(Affine::IDENTITY);
                    ctx.set_paint(Brush::Color(*color));
                    ctx.fill_rect(&Rect::new(
                        f64::from(*x),
                        f64::from(*y),
                        f64::from(*x + *w),
                        f64::from(*y + *h),
                    ));
                }
                UiDrawCmd::StrokeRect {
                    x,
                    y,
                    w,
                    h,
                    width,
                    color,
                } => {
                    if color.a == 0 || *w <= 0.0 || *h <= 0.0 {
                        continue;
                    }
                    ctx.set_transform(Affine::IDENTITY);
                    ctx.set_paint(Brush::Color(*color));
                    ctx.set_stroke(Stroke::new(f64::from(*width).max(0.5)));
                    ctx.stroke_rect(&Rect::new(
                        f64::from(*x),
                        f64::from(*y),
                        f64::from(*x + *w),
                        f64::from(*y + *h),
                    ));
                }
                UiDrawCmd::FillRoundedRect {
                    x,
                    y,
                    w,
                    h,
                    radius,
                    color,
                } => {
                    if color.a == 0 || *w <= 0.0 || *h <= 0.0 {
                        continue;
                    }
                    let r = f64::from((*radius).min(*w * 0.5).min(*h * 0.5).max(0.0));
                    let rr = RoundedRect::from_rect(
                        Rect::new(
                            f64::from(*x),
                            f64::from(*y),
                            f64::from(*x + *w),
                            f64::from(*y + *h),
                        ),
                        RoundedRectRadii::from_single_radius(r),
                    );
                    ctx.set_transform(Affine::IDENTITY);
                    ctx.set_paint(Brush::Color(*color));
                    ctx.fill_path(&kurbo_shape_to_bez(rr));
                }
                UiDrawCmd::StrokeRoundedRect {
                    x,
                    y,
                    w,
                    h,
                    radius,
                    width,
                    color,
                } => {
                    if color.a == 0 || *w <= 0.0 || *h <= 0.0 {
                        continue;
                    }
                    let r = f64::from((*radius).min(*w * 0.5).min(*h * 0.5).max(0.0));
                    let rr = RoundedRect::from_rect(
                        Rect::new(
                            f64::from(*x),
                            f64::from(*y),
                            f64::from(*x + *w),
                            f64::from(*y + *h),
                        ),
                        RoundedRectRadii::from_single_radius(r),
                    );
                    ctx.set_transform(Affine::IDENTITY);
                    ctx.set_paint(Brush::Color(*color));
                    ctx.set_stroke(Stroke::new(f64::from(*width).max(0.5)));
                    ctx.stroke_path(&kurbo_shape_to_bez(rr));
                }
                UiDrawCmd::FillPolygon { points, color } => {
                    if color.a == 0 || points.len() < 3 {
                        continue;
                    }
                    let mut path = BezPath::new();
                    path.move_to((f64::from(points[0].0), f64::from(points[0].1)));
                    for &(px, py) in &points[1..] {
                        path.line_to((f64::from(px), f64::from(py)));
                    }
                    path.close_path();
                    ctx.set_transform(Affine::IDENTITY);
                    ctx.set_paint(Brush::Color(*color));
                    ctx.fill_path(&path);
                }
                UiDrawCmd::StrokeLine {
                    x0,
                    y0,
                    x1,
                    y1,
                    width,
                    color,
                } => {
                    if color.a == 0 {
                        continue;
                    }
                    ctx.set_transform(Affine::IDENTITY);
                    ctx.set_paint(Brush::Color(*color));
                    ctx.set_stroke(Stroke::new(f64::from(*width).max(0.5)));
                    let mut path = BezPath::new();
                    path.move_to((f64::from(*x0), f64::from(*y0)));
                    path.line_to((f64::from(*x1), f64::from(*y1)));
                    ctx.stroke_path(&path);
                }
                UiDrawCmd::Text {
                    font_id,
                    font_size_px,
                    x,
                    baseline_y,
                    color,
                    text,
                } => {
                    if text.is_empty() || color.a == 0 {
                        continue;
                    }
                    let half_pt =
                        kata_primitives::HalfPt((*font_size_px * 1.5).round().max(2.0) as u16);
                    let mut gx = *x;
                    let mut run_fid = *font_id;
                    let mut glyphs: Vec<Glyph> = Vec::with_capacity(text.len());
                    ctx.set_transform(Affine::IDENTITY);
                    ctx.set_paint(Brush::Color(*color));
                    for ch in text.chars() {
                        let (cfid, gid, adv_twip) =
                            fonts.measure_char_with_fallback(*font_id, false, false, half_pt, ch);
                        if cfid != run_fid && !glyphs.is_empty() {
                            if let Some(fd) = self.get_font_data(fonts, run_fid) {
                                ctx.glyphs(&fd, *font_size_px, &glyphs);
                            }
                            glyphs.clear();
                            run_fid = cfid;
                        } else if glyphs.is_empty() {
                            run_fid = cfid;
                        }
                        glyphs.push(Glyph {
                            id: gid,
                            x: gx,
                            y: *baseline_y,
                        });
                        gx += adv_twip.to_px_f32(96.0);
                    }
                    if !glyphs.is_empty()
                        && let Some(fd) = self.get_font_data(fonts, run_fid)
                    {
                        ctx.glyphs(&fd, *font_size_px, &glyphs);
                    }
                }
                UiDrawCmd::PushClip { x, y, w, h } => {
                    ctx.set_transform(Affine::IDENTITY);
                    ctx.push_clip_rect(&Rect::new(
                        f64::from(*x),
                        f64::from(*y),
                        f64::from(*x + (*w).max(0.0)),
                        f64::from(*y + (*h).max(0.0)),
                    ));
                    clip_depth += 1;
                }
                UiDrawCmd::PopClip => {
                    if clip_depth > 0 {
                        ctx.pop_clip();
                        clip_depth -= 1;
                    }
                }
            }
        }
        while clip_depth > 0 {
            ctx.pop_clip();
            clip_depth -= 1;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn encode_commands<C: Canvas<Image = I>>(
        &mut self,
        ctx: &mut C,
        commands: &[DrawCommand],
        fonts: &FontDatabase,
        media: &kata_primitives::Files,
        offset_x_px: f32,
        offset_y_px: f32,
        dpi: f32,
    ) {
        let mut clip_depth = 0_usize;
        let mut transforms: Vec<Affine> = Vec::new();
        let mut base = Affine::IDENTITY;
        let space = EmuSpace {
            x: f64::from(offset_x_px),
            y: f64::from(offset_y_px),
            scale: f64::from(dpi) / 914_400.0,
        };
        for cmd in commands {
            match cmd {
                DrawCommand::DrawPath {
                    path,
                    paint,
                    stroke,
                } => {
                    ctx.set_transform(base);
                    match paint {
                        Paint::Solid(color) => ctx.set_paint(Brush::Color(*color)),
                        Paint::Picture {
                            media_id,
                            frame,
                            tint,
                        } => {
                            let raw = media.get(media_id);
                            let image = raw.and_then(|raw| {
                                self.get_image::<C>(media_id, raw, ImageCrop::default(), *tint)
                            });
                            let Some((image, w, h)) = image else {
                                continue;
                            };
                            let x = f64::from(offset_x_px + frame.x.to_px_f32(dpi));
                            let y = f64::from(offset_y_px + frame.y.to_px_f32(dpi));
                            let sx = f64::from(frame.width.to_px_f32(dpi)) / f64::from(w);
                            let sy = f64::from(frame.height.to_px_f32(dpi)) / f64::from(h);
                            ctx.set_paint_transform(
                                Affine::translate((x, y)) * Affine::scale_non_uniform(sx, sy),
                            );
                            ctx.set_paint(Brush::Picture(image));
                        }
                        gradient => match space.gradient(gradient) {
                            Some(gradient) => ctx.set_paint(Brush::Gradient(gradient)),
                            None => continue,
                        },
                    }
                    let path = space.path(path);
                    if let Some(stroke) = stroke {
                        ctx.set_stroke(space.stroke(stroke));
                        ctx.stroke_path(&path);
                    } else {
                        ctx.fill_path(&path);
                    }
                    ctx.reset_paint_transform();
                }
                DrawCommand::DrawSoft(shape) => {
                    let Some((image, [x, y, w, h], pw, ph)) = self.get_soft::<C>(shape) else {
                        continue;
                    };
                    let (x, y) = (space.x + x * space.scale, space.y + y * space.scale);
                    let (w, h) = (w * space.scale, h * space.scale);
                    ctx.set_transform(base);
                    ctx.set_paint_transform(
                        Affine::translate((x, y))
                            * Affine::scale_non_uniform(w / f64::from(pw), h / f64::from(ph)),
                    );
                    ctx.set_paint(Brush::Picture(image));
                    ctx.fill_rect(&Rect::new(x, y, x + w, y + h));
                    ctx.reset_paint_transform();
                }
                DrawCommand::PushClipPath(path) => {
                    ctx.set_transform(base);
                    ctx.push_clip_path(&space.path(path));
                    clip_depth += 1;
                }
                DrawCommand::FillRect { rect, color } => {
                    if color.a == 0 {
                        continue;
                    }
                    let x0 = f64::from(offset_x_px + rect.x.to_px_f32(dpi));
                    let y0 = f64::from(offset_y_px + rect.y.to_px_f32(dpi));
                    let x1 = x0 + f64::from(rect.width.to_px_f32(dpi));
                    let y1 = y0 + f64::from(rect.height.to_px_f32(dpi));
                    ctx.set_transform(base);
                    ctx.set_paint(Brush::Color(*color));
                    ctx.fill_rect(&Rect::new(x0, y0, x1, y1));
                }
                DrawCommand::StrokeLine {
                    x0,
                    y0,
                    x1,
                    y1,
                    width,
                    color,
                    ..
                } => {
                    if color.a == 0 {
                        continue;
                    }
                    ctx.set_transform(base);
                    ctx.set_paint(Brush::Color(*color));
                    ctx.set_stroke(Stroke::new(f64::from(width.to_px_f32(dpi)).max(0.75)));
                    let mut path = BezPath::new();
                    path.move_to((
                        f64::from(offset_x_px + x0.to_px_f32(dpi)),
                        f64::from(offset_y_px + y0.to_px_f32(dpi)),
                    ));
                    path.line_to((
                        f64::from(offset_x_px + x1.to_px_f32(dpi)),
                        f64::from(offset_y_px + y1.to_px_f32(dpi)),
                    ));
                    ctx.stroke_path(&path);
                }
                DrawCommand::DrawGlyphRun {
                    font_id,
                    font_size,
                    origin_x,
                    baseline_y,
                    color,
                    glyphs,
                    shaped,
                    scale,
                    ..
                } => {
                    if glyphs.is_empty() || color.a == 0 {
                        continue;
                    }
                    let Some(fd) = self.get_font_data(fonts, *font_id) else {
                        continue;
                    };
                    let font_size_px = font_size.to_pt_f32() * dpi / 72.0;
                    let base_x = offset_x_px + origin_x.to_px_f32(dpi);
                    let base_y = offset_y_px + baseline_y.to_px_f32(dpi);
                    // Wide and narrow letters are drawn as usual and then stretched.
                    let wide = f32::from((*scale).max(1)) / 100.0;
                    let place = |id: u32, x: Twip, y: Twip| Glyph {
                        id,
                        x: base_x + x.to_px_f32(dpi) / wide,
                        y: base_y + y.to_px_f32(dpi),
                    };
                    let placed: Vec<Glyph> = if shaped.is_empty() {
                        let glyphs = glyphs.iter();
                        glyphs
                            .map(|g| place(g.glyph_id, g.x_offset, g.y_offset))
                            .collect()
                    } else {
                        let glyphs = shaped.iter();
                        glyphs
                            .map(|g| place(g.glyph_id, g.x_offset, g.y_offset))
                            .collect()
                    };
                    let stretched = if *scale == 100 {
                        base
                    } else {
                        let start = f64::from(base_x);
                        base * Affine::translate((start, 0.0))
                            * Affine::scale_non_uniform(f64::from(wide), 1.0)
                            * Affine::translate((-start, 0.0))
                    };
                    ctx.set_transform(stretched);
                    ctx.set_paint(Brush::Color(*color));
                    ctx.glyphs(&fd, font_size_px.max(1.0), &placed);
                    ctx.set_transform(base);
                }
                DrawCommand::DrawImage {
                    media_id,
                    dest,
                    crop,
                    transform,
                    tint,
                } => {
                    let x0 = f64::from(offset_x_px + dest.x.to_px_f32(dpi));
                    let y0 = f64::from(offset_y_px + dest.y.to_px_f32(dpi));
                    let dw = f64::from(dest.width.to_px_f32(dpi)).max(1.0);
                    let dh = f64::from(dest.height.to_px_f32(dpi)).max(1.0);
                    let placed = if transform.is_identity() {
                        base
                    } else {
                        // Map the frame at (x0, y0) through its own rotation about the centre.
                        base * Affine::new(transform.matrix(x0, y0, dw, dh))
                            * Affine::translate((-x0, -y0))
                    };
                    let frame = Rect::new(x0, y0, x0 + dw, y0 + dh);
                    ctx.set_transform(placed);
                    let decoded = media
                        .get(picture_file(media_id))
                        .and_then(|raw| self.get_image::<C>(media_id, raw, *crop, *tint));
                    if let Some((source, cw, ch)) = decoded {
                        ctx.set_paint_transform(
                            Affine::translate((x0, y0))
                                * Affine::scale_non_uniform(dw / f64::from(cw), dh / f64::from(ch)),
                        );
                        ctx.set_paint(Brush::Picture(source));
                        ctx.fill_rect(&frame);
                        ctx.reset_paint_transform();
                    } else {
                        // Deterministic placeholder box if media is missing or undecodable
                        ctx.set_paint(Brush::Color(Color::rgb(0xDD, 0xE2, 0xEA)));
                        ctx.fill_rect(&frame);
                    }
                    ctx.set_transform(base);
                }
                DrawCommand::PushTransform { frame, transform } => {
                    let x = f64::from(offset_x_px + frame.x.to_px_f32(dpi));
                    let y = f64::from(offset_y_px + frame.y.to_px_f32(dpi));
                    let w = f64::from(frame.width.to_px_f32(dpi));
                    let h = f64::from(frame.height.to_px_f32(dpi));
                    transforms.push(base);
                    base = base
                        * Affine::new(transform.matrix(x, y, w, h))
                        * Affine::translate((-x, -y));
                    ctx.set_transform(base);
                }
                DrawCommand::PushMatrix(matrix) => {
                    let to = (f64::from(offset_x_px), f64::from(offset_y_px));
                    let scale = f64::from(dpi) / 914_400.0;
                    let [a, b, c, d, e, f] = matrix.map(|v| v as f64);
                    let own = [a / 1e6, b / 1e6, c / 1e6, d / 1e6, e * scale, f * scale];
                    transforms.push(base);
                    base = base
                        * Affine::translate(to)
                        * Affine::new(own)
                        * Affine::translate((-to.0, -to.1));
                    ctx.set_transform(base);
                }
                DrawCommand::PopTransform => {
                    base = transforms.pop().unwrap_or(Affine::IDENTITY);
                    ctx.set_transform(base);
                }
                DrawCommand::PushClip(rect) => {
                    let x0 = f64::from(offset_x_px + rect.x.to_px_f32(dpi));
                    let y0 = f64::from(offset_y_px + rect.y.to_px_f32(dpi));
                    let x1 = x0 + f64::from(rect.width.to_px_f32(dpi));
                    let y1 = y0 + f64::from(rect.height.to_px_f32(dpi));
                    ctx.set_transform(base);
                    ctx.push_clip_rect(&Rect::new(x0, y0, x1, y1));
                    clip_depth += 1;
                }
                DrawCommand::PopClip => {
                    if clip_depth > 0 {
                        ctx.pop_clip();
                        clip_depth -= 1;
                    }
                }
            }
        }
        while clip_depth > 0 {
            ctx.pop_clip();
            clip_depth -= 1;
        }
    }
}

fn decode_cropped(raw: &[u8], crop: ImageCrop, tint: PictureTint) -> Option<(ImageData, u32, u32)> {
    let rgba = image::load_from_memory(raw).ok()?.to_rgba8();
    let (iw, ih) = rgba.dimensions();
    let inset = |permille: u16, side: u32| (u64::from(permille) * u64::from(side) / 1000) as u32;
    let cx0 = inset(crop.left_permille, iw).min(iw.saturating_sub(1));
    let cy0 = inset(crop.top_permille, ih).min(ih.saturating_sub(1));
    let cx1 = iw
        .saturating_sub(inset(crop.right_permille, iw))
        .max(cx0 + 1);
    let cy1 = ih
        .saturating_sub(inset(crop.bottom_permille, ih))
        .max(cy0 + 1);
    let mut cropped = if crop == ImageCrop::default() {
        rgba
    } else {
        image::imageops::crop_imm(&rgba, cx0, cy0, cx1 - cx0, cy1 - cy0).to_image()
    };
    let (width, height) = cropped.dimensions();
    tint.apply(&mut cropped, width, height);
    Some((image_data(cropped.into_raw(), width, height), width, height))
}

fn image_data(pixels: Vec<u8>, width: u32, height: u32) -> ImageData {
    ImageData {
        data: Blob::new(Arc::new(pixels)),
        format: ImageFormat::Rgba8,
        alpha_type: ImageAlphaType::Alpha,
        width,
        height,
    }
}

/// Places things given in EMU on a page of which only a part may be shown.
#[derive(Copy, Clone)]
struct EmuSpace {
    x: f64,
    y: f64,
    scale: f64,
}

impl EmuSpace {
    fn point(self, [x, y]: [i32; 2]) -> (f64, f64) {
        (
            self.x + f64::from(x) * self.scale,
            self.y + f64::from(y) * self.scale,
        )
    }

    fn path(self, ops: &[PathOp]) -> BezPath {
        let mut path = BezPath::new();
        let mut started = false;
        for op in ops {
            match *op {
                PathOp::Move(p) => path.move_to(self.point(p)),
                _ if !started => path.move_to((self.x, self.y)),
                PathOp::Line(p) => path.line_to(self.point(p)),
                PathOp::Cubic([a, b, c, d, x, y]) => {
                    path.curve_to(self.point([a, b]), self.point([c, d]), self.point([x, y]));
                }
                PathOp::Close => path.close_path(),
            }
            started = true;
        }
        path
    }

    fn stroke(self, stroke: &PathStroke) -> Stroke {
        let width = (f64::from(stroke.width) * self.scale).max(0.75);
        let cap = if stroke.round { Cap::Round } else { Cap::Butt };
        let line = Stroke::new(width).with_caps(cap).with_join(Join::Miter);
        if stroke.dash.is_empty() {
            return line;
        }
        // Round ends reach into the gaps.
        let ends = if stroke.round { width } else { 0.0 };
        let dashes = stroke.dash.iter().enumerate().map(|(n, part)| {
            let length = f64::from(*part) * self.scale;
            if n % 2 == 0 {
                (length - ends).max(0.01)
            } else {
                length + ends
            }
        });
        line.with_dashes(0.0, dashes)
    }

    fn gradient(self, paint: &Paint) -> Option<Gradient> {
        let (gradient, stops) = match paint {
            Paint::Linear { from, to, stops } => (
                Gradient::new_linear(self.point(*from), self.point(*to)),
                stops,
            ),
            Paint::Radial {
                center,
                radius,
                stops,
            } => {
                let radius = (f64::from(*radius) * self.scale) as f32;
                (Gradient::new_radial(self.point(*center), radius), stops)
            }
            Paint::Solid(_) | Paint::Picture { .. } => return None,
        };
        let stops: Vec<ColorStop> = stops
            .iter()
            .map(|(at, color)| ColorStop {
                offset: f32::from(*at) / 1000.0,
                color: DynamicColor::from_alpha_color(to_alpha_color(*color)),
            })
            .collect();
        Some(gradient.with_stops(stops.as_slice()))
    }
}

fn kurbo_shape_to_bez(shape: impl peniko::kurbo::Shape) -> BezPath {
    shape.to_path(0.1)
}

pub(crate) fn to_alpha_color(c: Color) -> AlphaColor<Srgb> {
    AlphaColor::from_rgba8(c.r, c.g, c.b, c.a)
}
