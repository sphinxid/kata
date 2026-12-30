#![deny(unsafe_code)]

pub mod picture;
pub mod picture_effects;

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::Arc;

use kata_layout::ImageCrop;
use kata_layout::soft::soft_mask;
use kata_layout::{
    DrawCommand, FontDatabase, FontId, PageDisplayList, Paint, PathOp, PathStroke, PictureTint,
    SoftShape,
};
use kata_primitives::Color;
use peniko::color::{AlphaColor, DynamicColor, Srgb};
use peniko::kurbo::{Affine, BezPath, Cap, Join, Rect, RoundedRect, RoundedRectRadii, Stroke};
use peniko::{
    Blob, ColorStop, FontData, Gradient, ImageAlphaType, ImageBrush, ImageData, ImageFormat,
    ImageSampler,
};
use thiserror::Error;
use vello_cpu::{ImageSource, Level, Pixmap, RenderContext, RenderSettings, Resources};

#[derive(Debug, Error)]
pub enum RenderError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("PNG encoding error: {0}")]
    PngEncode(#[from] png::EncodingError),
    #[error("PNG decoding error: {0}")]
    PngDecode(#[from] png::DecodingError),
    #[error("dimension mismatch: expected {expected:?}, got {actual:?}")]
    DimensionMismatch {
        expected: (u32, u32),
        actual: (u32, u32),
    },
    #[error("picture encoding error: {0}")]
    Encode(#[from] image::ImageError),
    #[error("GPU initialization error: {0}")]
    GpuInit(String),
}

/// Rendering backend selector supporting GPU primary (`GpuVello`) and automatic software fallback (`CpuVello`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RenderBackend {
    GpuVello,
    CpuVello,
}

impl RenderBackend {
    /// Selects preferred backend honoring `KATA_RENDERER=cpu|gpu` environment override.
    pub fn select_default() -> Self {
        match std::env::var("KATA_RENDERER").ok().as_deref() {
            Some("cpu" | "CPU") => Self::CpuVello,
            _ => Self::GpuVello,
        }
    }
}

/// Raw unpremultiplied RGBA8 image buffer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Visual pixel diff summary produced by golden image tests.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ImageDiffMetrics {
    pub total_pixels: usize,
    pub changed_pixels: usize,
    pub max_channel_delta: u8,
    pub mean_abs_error: f64,
    pub changed_ratio: f64,
}

/// A page and where it goes in the window.
#[derive(Copy, Clone, Debug)]
pub struct PagePlace<'a> {
    pub page: &'a PageDisplayList,
    pub x: f32,
    pub y: f32,
    pub dpi: f32,
    /// Left, top, width and height of what may be drawn on.
    pub clip: Option<[f32; 4]>,
}

/// Rich UI vector draw command rendered identically on `vello_cpu` and GPU `vello`.
#[derive(Clone, Debug)]
pub enum UiDrawCmd {
    FillRect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: Color,
    },
    StrokeRect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        width: f32,
        color: Color,
    },
    FillRoundedRect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        color: Color,
    },
    StrokeRoundedRect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        width: f32,
        color: Color,
    },
    FillPolygon {
        points: Vec<(f32, f32)>,
        color: Color,
    },
    StrokeLine {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        width: f32,
        color: Color,
    },
    Text {
        font_id: FontId,
        font_size_px: f32,
        x: f32,
        baseline_y: f32,
        color: Color,
        text: String,
    },
    PushClip {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    },
    PopClip,
    /// Parts of a page, such as the picture of a shape on a button.
    Drawing {
        x: f32,
        y: f32,
        /// Pixels for an inch.
        dpi: f32,
        commands: Vec<DrawCommand>,
    },
}

/// Pure-Rust `vello_cpu` software renderer.
/// - `CpuPageRenderer::new()` runs single-threaded for 100% deterministic CI golden PNGs.
/// - `CpuPageRenderer::new_desktop()` enables SIMD + multi-threaded tile rasterization and
///   reuses `RenderContext` & `Pixmap` buffers across frames for zero-allocation keystroke redraws.
pub struct CpuPageRenderer {
    resources: Resources,
    font_cache: BTreeMap<FontId, FontData>,
    num_threads: u16,
    cached_ctx: Option<(u16, u16, RenderContext)>,
    cached_pixmap: Option<(u16, u16, Pixmap)>,
    image_cache: BTreeMap<ImageKey, Option<(ImageSource, u32, u32)>>,
    soft_cache: HashMap<u64, Option<SoftImage>>,
}

/// A mask in its colour, its place on the page in EMU and its size in pixels.
type SoftImage = (ImageSource, [f64; 4], u32, u32);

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

impl Default for CpuPageRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl CpuPageRenderer {
    /// Deterministic single-threaded renderer for CI golden tests and headless export.
    pub fn new() -> Self {
        Self {
            resources: Resources::new(),
            font_cache: BTreeMap::new(),
            num_threads: 0,
            cached_ctx: None,
            cached_pixmap: None,
            image_cache: BTreeMap::new(),
            soft_cache: HashMap::new(),
        }
    }

    /// High-throughput interactive desktop renderer with multi-threaded tile rasterization
    /// and persistent frame buffers.
    pub fn new_desktop() -> Self {
        let defaults = RenderSettings::default();
        Self {
            resources: Resources::new(),
            font_cache: BTreeMap::new(),
            num_threads: defaults.num_threads,
            cached_ctx: None,
            cached_pixmap: None,
            image_cache: BTreeMap::new(),
            soft_cache: HashMap::new(),
        }
    }

    fn take_or_create_ctx(&mut self, w: u16, h: u16) -> RenderContext {
        if let Some((cw, ch, mut ctx)) = self.cached_ctx.take()
            && cw == w
            && ch == h
        {
            ctx.reset();
            return ctx;
        }
        RenderContext::new_with(
            w,
            h,
            RenderSettings {
                level: Level::try_detect().unwrap_or(Level::baseline()),
                num_threads: self.num_threads,
            },
        )
    }

    fn take_or_create_pixmap(&mut self, w: u16, h: u16) -> Pixmap {
        if let Some((pw, ph, pixmap)) = self.cached_pixmap.take()
            && pw == w
            && ph == h
        {
            return pixmap;
        }
        Pixmap::new(w, h)
    }

    /// Decodes and crops a picture once, then reuses the pixels for every following frame.
    fn get_image(
        &mut self,
        media_id: &str,
        raw: &[u8],
        crop: ImageCrop,
        tint: PictureTint,
    ) -> Option<(ImageSource, u32, u32)> {
        const MAX_CACHED: usize = 64;
        let key = ImageKey::new(media_id, raw, crop, tint);
        if let Some(hit) = self.image_cache.get(&key) {
            return hit.clone();
        }
        if self.image_cache.len() >= MAX_CACHED {
            self.image_cache.clear();
        }
        let decoded = decode_cropped(raw, crop, tint);
        self.image_cache.insert(key, decoded.clone());
        decoded
    }

    fn get_soft(&mut self, shape: &SoftShape) -> Option<SoftImage> {
        const MAX_CACHED: usize = 128;
        let mut hasher = DefaultHasher::new();
        shape.hash(&mut hasher);
        let key = hasher.finish();
        if let Some(hit) = self.soft_cache.get(&key) {
            return hit.clone();
        }
        if self.soft_cache.len() >= MAX_CACHED {
            self.soft_cache.clear();
        }
        let image = soft_mask(shape).map(|mask| {
            let image = image_source(mask.pixels(shape), mask.width, mask.height);
            (image, mask.frame, mask.width, mask.height)
        });
        self.soft_cache.insert(key, image.clone());
        image
    }

    fn get_font_data(&mut self, fonts: &FontDatabase, font_id: FontId) -> Option<FontData> {
        if let Some(fd) = self.font_cache.get(&font_id) {
            return Some(fd.clone());
        }
        let bytes: Arc<Vec<u8>> = fonts.font_bytes(font_id)?;
        let fd = FontData::new(Blob::new(bytes), fonts.font_index(font_id));
        self.font_cache.insert(font_id, fd.clone());
        Some(fd)
    }

    /// Renders a `PageDisplayList` to an unpremultiplied RGBA8 image at `dpi` (e.g., `96.0` or `144.0`).
    pub fn render_page_to_rgba(
        &mut self,
        page: &PageDisplayList,
        fonts: &FontDatabase,
        dpi: f32,
    ) -> RgbaImage {
        self.render_page_with_media_to_rgba(page, fonts, &BTreeMap::new(), dpi)
    }

    /// Renders a `PageDisplayList` including embedded PNG/JPEG/WebP media assets (`TC-OBJ-001`..`003`).
    pub fn render_page_with_media_to_rgba(
        &mut self,
        page: &PageDisplayList,
        fonts: &FontDatabase,
        media: &BTreeMap<String, Vec<u8>>,
        dpi: f32,
    ) -> RgbaImage {
        let px_w = (page.width.to_px_f32(dpi).ceil() as u32).clamp(1, u32::from(u16::MAX)) as u16;
        let px_h = (page.height.to_px_f32(dpi).ceil() as u32).clamp(1, u32::from(u16::MAX)) as u16;
        let mut ctx = self.take_or_create_ctx(px_w, px_h);

        self.encode_commands(&mut ctx, &page.commands, fonts, media, 0.0, 0.0, dpi);

        ctx.flush();
        let mut pixmap = self.take_or_create_pixmap(px_w, px_h);
        ctx.render(&mut pixmap, &mut self.resources);
        let out = pixmap_to_rgba(&pixmap);
        self.cached_ctx = Some((px_w, px_h, ctx));
        self.cached_pixmap = Some((px_w, px_h, pixmap));
        out
    }

    /// Renders a composite viewport (background, UI chrome, and visible pages) to RGBA8.
    #[allow(clippy::too_many_arguments)]
    pub fn render_viewport_to_rgba(
        &mut self,
        width: u32,
        height: u32,
        bg: Color,
        ui_behind: &[UiDrawCmd],
        pages: &[PagePlace<'_>],
        ui_front: &[UiDrawCmd],
        fonts: &FontDatabase,
    ) -> RgbaImage {
        let empty_media = BTreeMap::new();
        self.render_viewport_with_media_to_rgba(
            width,
            height,
            bg,
            ui_behind,
            pages,
            &[],
            ui_front,
            fonts,
            &empty_media,
        )
    }

    /// Renders a full desktop viewport with document media, clipped page overlays (selection/caret/squiggles),
    /// and elevated UI chrome + popovers.
    #[allow(clippy::too_many_arguments)]
    pub fn render_viewport_with_media_to_rgba(
        &mut self,
        width: u32,
        height: u32,
        bg: Color,
        ui_behind: &[UiDrawCmd],
        pages: &[PagePlace<'_>],
        page_overlays: &[UiDrawCmd],
        ui_front: &[UiDrawCmd],
        fonts: &FontDatabase,
        media: &BTreeMap<String, Vec<u8>>,
    ) -> RgbaImage {
        let w = width.clamp(1, u32::from(u16::MAX)) as u16;
        let h = height.clamp(1, u32::from(u16::MAX)) as u16;
        let mut ctx = self.take_or_create_ctx(w, h);
        self.encode_viewport(
            &mut ctx,
            w,
            h,
            bg,
            ui_behind,
            pages,
            page_overlays,
            ui_front,
            fonts,
            media,
        );
        ctx.flush();
        let mut pixmap = self.take_or_create_pixmap(w, h);
        ctx.render(&mut pixmap, &mut self.resources);
        let out = pixmap_to_rgba(&pixmap);
        self.cached_ctx = Some((w, h, ctx));
        self.cached_pixmap = Some((w, h, pixmap));
        out
    }

    /// Zero-allocation desktop fast-path: rasterizes directly into `softbuffer`'s `0x00RRGGBB` pixel buffer.
    #[allow(clippy::too_many_arguments)]
    pub fn render_viewport_with_media_into_xrgb(
        &mut self,
        width: u32,
        height: u32,
        bg: Color,
        ui_behind: &[UiDrawCmd],
        pages: &[PagePlace<'_>],
        page_overlays: &[UiDrawCmd],
        ui_front: &[UiDrawCmd],
        fonts: &FontDatabase,
        media: &BTreeMap<String, Vec<u8>>,
        dst_xrgb: &mut [u32],
    ) {
        let w = width.clamp(1, u32::from(u16::MAX)) as u16;
        let h = height.clamp(1, u32::from(u16::MAX)) as u16;
        let mut ctx = self.take_or_create_ctx(w, h);
        self.encode_viewport(
            &mut ctx,
            w,
            h,
            bg,
            ui_behind,
            pages,
            page_overlays,
            ui_front,
            fonts,
            media,
        );
        ctx.flush();
        let mut pixmap = self.take_or_create_pixmap(w, h);
        ctx.render(&mut pixmap, &mut self.resources);
        for (dst, px) in dst_xrgb.iter_mut().zip(pixmap.data().iter()) {
            // Background is always opaque (`bg.a == 255`), so final pixels are opaque (`a == 255`)
            *dst = (u32::from(px.r) << 16) | (u32::from(px.g) << 8) | u32::from(px.b);
        }
        self.cached_ctx = Some((w, h, ctx));
        self.cached_pixmap = Some((w, h, pixmap));
    }

    #[allow(clippy::too_many_arguments)]
    fn encode_viewport(
        &mut self,
        ctx: &mut RenderContext,
        w: u16,
        h: u16,
        bg: Color,
        ui_behind: &[UiDrawCmd],
        pages: &[PagePlace<'_>],
        page_overlays: &[UiDrawCmd],
        ui_front: &[UiDrawCmd],
        fonts: &FontDatabase,
        media: &BTreeMap<String, Vec<u8>>,
    ) {
        ctx.set_paint(to_alpha_color(bg));
        ctx.fill_rect(&Rect::new(0.0, 0.0, f64::from(w), f64::from(h)));

        self.encode_ui_cmds(ctx, ui_behind, fonts, media);
        for place in pages {
            if let Some([x, y, w, h]) = place.clip.map(|c| c.map(f64::from)) {
                ctx.push_clip_rect(&Rect::new(x, y, x + w, y + h));
            }
            let (x, y, dpi) = (place.x, place.y, place.dpi);
            self.encode_commands(ctx, &place.page.commands, fonts, media, x, y, dpi);
            if place.clip.is_some() {
                ctx.pop_clip();
            }
        }
        self.encode_ui_cmds(ctx, page_overlays, fonts, media);
        self.encode_ui_cmds(ctx, ui_front, fonts, media);
    }

    fn encode_ui_cmds(
        &mut self,
        ctx: &mut RenderContext,
        cmds: &[UiDrawCmd],
        fonts: &FontDatabase,
        media: &BTreeMap<String, Vec<u8>>,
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
                    ctx.set_paint(to_alpha_color(*color));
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
                    ctx.set_paint(to_alpha_color(*color));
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
                    ctx.set_paint(to_alpha_color(*color));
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
                    ctx.set_paint(to_alpha_color(*color));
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
                    ctx.set_paint(to_alpha_color(*color));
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
                    ctx.set_paint(to_alpha_color(*color));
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
                    let mut glyphs: Vec<vello_cpu::Glyph> = Vec::with_capacity(text.len());
                    ctx.set_transform(Affine::IDENTITY);
                    ctx.set_paint(to_alpha_color(*color));
                    for ch in text.chars() {
                        let (cfid, gid, adv_twip) =
                            fonts.measure_char_with_fallback(*font_id, false, false, half_pt, ch);
                        if cfid != run_fid && !glyphs.is_empty() {
                            if let Some(fd) = self.get_font_data(fonts, run_fid) {
                                let _ = ctx
                                    .glyph_run(&mut self.resources, &fd)
                                    .font_size(*font_size_px)
                                    .fill_glyphs(glyphs.iter().copied());
                            }
                            glyphs.clear();
                            run_fid = cfid;
                        } else if glyphs.is_empty() {
                            run_fid = cfid;
                        }
                        glyphs.push(vello_cpu::Glyph {
                            id: gid,
                            x: gx,
                            y: *baseline_y,
                        });
                        gx += adv_twip.to_px_f32(96.0);
                    }
                    if !glyphs.is_empty()
                        && let Some(fd) = self.get_font_data(fonts, run_fid)
                    {
                        let _ = ctx
                            .glyph_run(&mut self.resources, &fd)
                            .font_size(*font_size_px)
                            .fill_glyphs(glyphs.into_iter());
                    }
                }
                UiDrawCmd::PushClip { x, y, w, h } => {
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
    #[allow(clippy::too_many_arguments)]
    fn encode_commands(
        &mut self,
        ctx: &mut RenderContext,
        commands: &[DrawCommand],
        fonts: &FontDatabase,
        media: &BTreeMap<String, Vec<u8>>,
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
                        Paint::Solid(color) => ctx.set_paint(to_alpha_color(*color)),
                        Paint::Picture {
                            media_id,
                            frame,
                            tint,
                        } => {
                            let raw = media.get(media_id);
                            let image = raw.and_then(|raw| {
                                self.get_image(media_id, raw, ImageCrop::default(), *tint)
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
                            ctx.set_paint(ImageBrush {
                                image,
                                sampler: ImageSampler::default(),
                            });
                        }
                        gradient => match space.gradient(gradient) {
                            Some(gradient) => ctx.set_paint(gradient),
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
                    let Some((image, [x, y, w, h], pw, ph)) = self.get_soft(shape) else {
                        continue;
                    };
                    let (x, y) = (space.x + x * space.scale, space.y + y * space.scale);
                    let (w, h) = (w * space.scale, h * space.scale);
                    ctx.set_transform(base);
                    ctx.set_paint_transform(
                        Affine::translate((x, y))
                            * Affine::scale_non_uniform(w / f64::from(pw), h / f64::from(ph)),
                    );
                    ctx.set_paint(ImageBrush {
                        image,
                        sampler: ImageSampler::default(),
                    });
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
                    ctx.set_paint(to_alpha_color(*color));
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
                    ctx.set_paint(to_alpha_color(*color));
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
                    let vello_glyphs: Vec<vello_cpu::Glyph> = glyphs
                        .iter()
                        .map(|g| vello_cpu::Glyph {
                            id: g.glyph_id,
                            x: base_x + g.x_offset.to_px_f32(dpi),
                            y: base_y + g.y_offset.to_px_f32(dpi),
                        })
                        .collect();
                    ctx.set_transform(base);
                    ctx.set_paint(to_alpha_color(*color));
                    let _ = ctx
                        .glyph_run(&mut self.resources, &fd)
                        .font_size(font_size_px.max(1.0))
                        .fill_glyphs(vello_glyphs.into_iter());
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
                        .get(media_id)
                        .and_then(|raw| self.get_image(media_id, raw, *crop, *tint));
                    if let Some((source, cw, ch)) = decoded {
                        let brush = ImageBrush {
                            image: source,
                            sampler: ImageSampler::default(),
                        };
                        ctx.set_paint_transform(
                            Affine::translate((x0, y0))
                                * Affine::scale_non_uniform(dw / f64::from(cw), dh / f64::from(ch)),
                        );
                        ctx.set_paint(brush);
                        ctx.fill_rect(&frame);
                        ctx.reset_paint_transform();
                    } else {
                        // Deterministic placeholder box if media is missing or undecodable
                        ctx.set_paint(to_alpha_color(Color::rgb(0xDD, 0xE2, 0xEA)));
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

/// Probes whether a `wgpu` GPU adapter suitable for `vello` compute shaders is available;
/// returns `RenderBackend::CpuVello` automatically if unavailable (`TC-UI-008`).
fn decode_cropped(
    raw: &[u8],
    crop: ImageCrop,
    tint: PictureTint,
) -> Option<(ImageSource, u32, u32)> {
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
    Some((
        image_source(cropped.into_raw(), width, height),
        width,
        height,
    ))
}

fn image_source(pixels: Vec<u8>, width: u32, height: u32) -> ImageSource {
    let data = ImageData {
        data: Blob::new(Arc::new(pixels)),
        format: ImageFormat::Rgba8,
        alpha_type: ImageAlphaType::Alpha,
        width,
        height,
    };
    ImageSource::from_peniko_image_data(&data)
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

pub fn resolve_runtime_backend(preferred: RenderBackend) -> RenderBackend {
    if preferred == RenderBackend::CpuVello {
        return RenderBackend::CpuVello;
    }
    let instance = wgpu::Instance::default();
    let has_adapter = pollster_block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
        ..wgpu::RequestAdapterOptions::default()
    }))
    .is_ok();
    if has_adapter {
        RenderBackend::GpuVello
    } else {
        RenderBackend::CpuVello
    }
}

fn pollster_block_on<F: std::future::Future>(fut: F) -> F::Output {
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    let waker = Waker::noop();
    let mut cx = Context::from_waker(waker);
    let mut fut = pin!(fut);
    loop {
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(out) => return out,
            Poll::Pending => std::thread::yield_now(),
        }
    }
}

fn kurbo_shape_to_bez(shape: impl peniko::kurbo::Shape) -> BezPath {
    shape.to_path(0.1)
}

fn to_alpha_color(c: Color) -> AlphaColor<Srgb> {
    AlphaColor::from_rgba8(c.r, c.g, c.b, c.a)
}

fn pixmap_to_rgba(pixmap: &Pixmap) -> RgbaImage {
    let width = u32::from(pixmap.width());
    let height = u32::from(pixmap.height());
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for px in pixmap.data() {
        if px.a == 0 {
            pixels.extend_from_slice(&[0, 0, 0, 0]);
        } else if px.a == 255 {
            pixels.extend_from_slice(&[px.r, px.g, px.b, 255]);
        } else {
            let a = u16::from(px.a);
            let r = ((u16::from(px.r) * 255 + a / 2) / a).min(255) as u8;
            let g = ((u16::from(px.g) * 255 + a / 2) / a).min(255) as u8;
            let b = ((u16::from(px.b) * 255 + a / 2) / a).min(255) as u8;
            pixels.extend_from_slice(&[r, g, b, px.a]);
        }
    }
    RgbaImage {
        width,
        height,
        pixels,
    }
}

/// Writes a page as PNG, or as JPEG if the name ends so.
pub fn save_page_image(img: &RgbaImage, path: &Path) -> Result<(), RenderError> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if !matches!(ext.to_ascii_lowercase().as_str(), "jpg" | "jpeg") {
        return save_rgba_png(img, path);
    }
    let rgb: Vec<u8> = img
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| {
            // What is transparent shows paper.
            let over = |c: u8| 255 - (u32::from(255 - c) * u32::from(p[3]) / 255) as u8;
            [over(p[0]), over(p[1]), over(p[2])]
        })
        .collect();
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(file, 92);
    encoder.encode(&rgb, img.width, img.height, image::ExtendedColorType::Rgb8)?;
    Ok(())
}

pub fn save_rgba_png(img: &RgbaImage, path: &Path) -> Result<(), RenderError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let file = std::fs::File::create(path)?;
    let mut encoder = png::Encoder::new(file, img.width, img.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&img.pixels)?;
    Ok(())
}

/// The picture as the bytes of a PNG file.
pub fn png_bytes(img: &RgbaImage) -> Result<Vec<u8>, RenderError> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, img.width, img.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&img.pixels)?;
    writer.finish()?;
    Ok(out)
}

pub fn load_rgba_png(path: &Path) -> Result<RgbaImage, RenderError> {
    let file = std::fs::File::open(path)?;
    let decoder = png::Decoder::new(std::io::BufReader::new(file));
    let mut reader = decoder.read_info()?;
    let mut buf = vec![0; reader.output_buffer_size().unwrap_or(0)];
    let info = reader.next_frame(&mut buf)?;
    let bytes = &buf[..info.buffer_size()];
    let pixels = match info.color_type {
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for chunk in bytes.as_chunks::<3>().0 {
                out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
            out
        }
        _ => bytes.to_vec(),
    };
    Ok(RgbaImage {
        width: info.width,
        height: info.height,
        pixels,
    })
}

/// Compares two RGBA images and produces metrics plus a visual diff heatmap highlighting changed pixels.
pub fn diff_rgba_images(
    expected: &RgbaImage,
    actual: &RgbaImage,
) -> Result<(ImageDiffMetrics, RgbaImage), RenderError> {
    if expected.width != actual.width || expected.height != actual.height {
        return Err(RenderError::DimensionMismatch {
            expected: (expected.width, expected.height),
            actual: (actual.width, actual.height),
        });
    }
    let total_pixels = (expected.width as usize) * (expected.height as usize);
    let mut changed_pixels = 0_usize;
    let mut max_delta = 0_u8;
    let mut sum_abs = 0_u64;
    let mut heatmap = Vec::with_capacity(expected.pixels.len());

    for (e, a) in expected
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .zip(actual.pixels.as_chunks::<4>().0.iter())
    {
        let dr = e[0].abs_diff(a[0]);
        let dg = e[1].abs_diff(a[1]);
        let db = e[2].abs_diff(a[2]);
        let da = e[3].abs_diff(a[3]);
        let dmax = dr.max(dg).max(db).max(da);
        sum_abs += u64::from(dr) + u64::from(dg) + u64::from(db) + u64::from(da);
        if dmax > max_delta {
            max_delta = dmax;
        }
        if dmax > 0 {
            changed_pixels += 1;
            // Bright magenta heatmap pixel for immediate visual inspection
            heatmap.extend_from_slice(&[255, 0, 180, 255]);
        } else {
            // Dimmed grayscale copy of matching pixel for context
            let lum = (u16::from(e[0]) + u16::from(e[1]) + u16::from(e[2])) / 6;
            let g = (lum + 120).min(255) as u8;
            heatmap.extend_from_slice(&[g, g, g, 255]);
        }
    }

    let metrics = ImageDiffMetrics {
        total_pixels,
        changed_pixels,
        max_channel_delta: max_delta,
        mean_abs_error: if total_pixels == 0 {
            0.0
        } else {
            (sum_abs as f64) / ((total_pixels * 4) as f64 * 255.0)
        },
        changed_ratio: if total_pixels == 0 {
            0.0
        } else {
            (changed_pixels as f64) / (total_pixels as f64)
        },
    };
    Ok((
        metrics,
        RgbaImage {
            width: expected.width,
            height: expected.height,
            pixels: heatmap,
        },
    ))
}
