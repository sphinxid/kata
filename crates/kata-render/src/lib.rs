#![deny(unsafe_code)]

pub mod background;
mod canvas;
mod gpu;
pub mod picture;
pub mod picture_effects;

use std::path::Path;

use canvas::{Brush, Canvas, Glyph, Painter, to_alpha_color};
use kata_layout::{DrawCommand, FontDatabase, FontId, PageDisplayList};
use kata_primitives::Color;
use peniko::kurbo::{Affine, BezPath, Rect, Stroke};
use peniko::{FontData, ImageBrush, ImageData, ImageSampler};
use thiserror::Error;
use vello_cpu::{ImageSource, Level, Pixmap, RenderContext, RenderSettings, Resources};

pub use canvas::Frame;
pub use gpu::GpuPageRenderer;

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
    #[error("{0}")]
    GpuInit(String),
    #[error("the card failed, {0}")]
    Gpu(String),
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
    painter: Painter<ImageSource>,
    num_threads: u16,
    cached_ctx: Option<(u16, u16, RenderContext)>,
    cached_pixmap: Option<(u16, u16, Pixmap)>,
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
            painter: Painter::new(),
            num_threads: 0,
            cached_ctx: None,
            cached_pixmap: None,
        }
    }

    /// High-throughput interactive desktop renderer with multi-threaded tile rasterization
    /// and persistent frame buffers.
    pub fn new_desktop() -> Self {
        let defaults = RenderSettings::default();
        Self {
            resources: Resources::new(),
            painter: Painter::new(),
            num_threads: defaults.num_threads,
            cached_ctx: None,
            cached_pixmap: None,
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

    /// Renders a `PageDisplayList` to an unpremultiplied RGBA8 image at `dpi` (e.g., `96.0` or `144.0`).
    pub fn render_page_to_rgba(
        &mut self,
        page: &PageDisplayList,
        fonts: &FontDatabase,
        dpi: f32,
    ) -> RgbaImage {
        self.render_page_with_media_to_rgba(page, fonts, &kata_primitives::Files::new(), dpi)
    }

    /// Renders a `PageDisplayList` including embedded PNG/JPEG/WebP media assets (`TC-OBJ-001`..`003`).
    pub fn render_page_with_media_to_rgba(
        &mut self,
        page: &PageDisplayList,
        fonts: &FontDatabase,
        media: &kata_primitives::Files,
        dpi: f32,
    ) -> RgbaImage {
        let px_w = (page.width.to_px_f32(dpi).ceil() as u32).clamp(1, u32::from(u16::MAX)) as u16;
        let px_h = (page.height.to_px_f32(dpi).ceil() as u32).clamp(1, u32::from(u16::MAX)) as u16;
        let mut ctx = self.take_or_create_ctx(px_w, px_h);

        let mut canvas = CpuCanvas {
            ctx: &mut ctx,
            resources: &mut self.resources,
        };
        self.painter
            .encode_commands(&mut canvas, &page.commands, fonts, media, 0.0, 0.0, dpi);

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
        let empty_media = kata_primitives::Files::new();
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
        media: &kata_primitives::Files,
    ) -> RgbaImage {
        let frame = Frame {
            width,
            height,
            scale: 1.0,
            bg,
            ui_behind,
            pages,
            page_overlays,
            ui_front,
            fonts,
            media,
        };
        self.render(&frame, pixmap_to_rgba)
    }

    /// Draws into the `0x00RRGGBB` pixels of a window.
    pub fn draw_into_xrgb(&mut self, frame: &Frame<'_>, dst_xrgb: &mut [u32]) {
        self.render(frame, |pixmap| {
            for (dst, px) in dst_xrgb.iter_mut().zip(pixmap.data().iter()) {
                // The background is opaque, so all pixels are.
                *dst = (u32::from(px.r) << 16) | (u32::from(px.g) << 8) | u32::from(px.b);
            }
        });
    }

    fn render<T>(&mut self, frame: &Frame<'_>, take: impl FnOnce(&Pixmap) -> T) -> T {
        let w = frame.width.clamp(1, u32::from(u16::MAX)) as u16;
        let h = frame.height.clamp(1, u32::from(u16::MAX)) as u16;
        let mut ctx = self.take_or_create_ctx(w, h);
        let mut canvas = CpuCanvas {
            ctx: &mut ctx,
            resources: &mut self.resources,
        };
        self.painter.encode_viewport(&mut canvas, frame);
        ctx.flush();
        let mut pixmap = self.take_or_create_pixmap(w, h);
        ctx.render(&mut pixmap, &mut self.resources);
        let out = take(&pixmap);
        self.cached_ctx = Some((w, h, ctx));
        self.cached_pixmap = Some((w, h, pixmap));
        out
    }
}

struct CpuCanvas<'a> {
    ctx: &'a mut RenderContext,
    resources: &'a mut Resources,
}

impl Canvas for CpuCanvas<'_> {
    type Image = ImageSource;

    fn image(data: ImageData) -> ImageSource {
        ImageSource::from_peniko_image_data(&data)
    }

    fn set_transform(&mut self, transform: Affine) {
        self.ctx.set_transform(transform);
    }

    fn set_paint(&mut self, brush: Brush<ImageSource>) {
        match brush {
            Brush::Color(color) => self.ctx.set_paint(to_alpha_color(color)),
            Brush::Gradient(gradient) => self.ctx.set_paint(gradient),
            Brush::Picture(image) => self.ctx.set_paint(ImageBrush {
                image,
                sampler: ImageSampler::default(),
            }),
        }
    }

    fn set_paint_transform(&mut self, transform: Affine) {
        self.ctx.set_paint_transform(transform);
    }

    fn reset_paint_transform(&mut self) {
        self.ctx.reset_paint_transform();
    }

    fn set_stroke(&mut self, stroke: Stroke) {
        self.ctx.set_stroke(stroke);
    }

    fn fill_rect(&mut self, rect: &Rect) {
        self.ctx.fill_rect(rect);
    }

    fn stroke_rect(&mut self, rect: &Rect) {
        self.ctx.stroke_rect(rect);
    }

    fn fill_path(&mut self, path: &BezPath) {
        self.ctx.fill_path(path);
    }

    fn stroke_path(&mut self, path: &BezPath) {
        self.ctx.stroke_path(path);
    }

    fn push_clip_rect(&mut self, rect: &Rect) {
        self.ctx.push_clip_rect(rect);
    }

    fn push_clip_path(&mut self, path: &BezPath) {
        self.ctx.push_clip_path(path);
    }

    fn pop_clip(&mut self) {
        self.ctx.pop_clip();
    }

    fn glyphs(&mut self, font: &FontData, size: f32, glyphs: &[Glyph]) {
        let glyphs = glyphs.iter().map(|g| vello_cpu::Glyph {
            id: g.id,
            x: g.x,
            y: g.y,
        });
        let run = self.ctx.glyph_run(self.resources, font);
        let _ = run.font_size(size).fill_glyphs(glyphs);
    }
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
