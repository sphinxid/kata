//! Draws windows with the graphics card.
//!
//! The finished picture comes back from the card and goes into the window the same way as one from
//! the processor. So both can take turns at any time, and nothing is lost if the card fails.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use peniko::color::palette::css::BLACK;
use peniko::kurbo::{Affine, BezPath, Rect, Shape, Stroke};
use peniko::{Fill, FontData, ImageBrush, ImageData};
use vello::{AaConfig, AaSupport, RenderParams, Renderer, RendererOptions, Scene};

use crate::RenderError;
use crate::canvas::{Brush, Canvas, Frame, Glyph, Painter, to_alpha_color};

/// The first thing that went wrong on the card.
type Trouble = Arc<Mutex<Option<String>>>;

/// How long a picture may take before the card counts as stuck.
const PATIENCE: Duration = Duration::from_secs(5);

/// A picture that the card fills and the memory that it comes back in.
struct Target {
    size: (u32, u32),
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    back: wgpu::Buffer,
    /// Bytes from one row to the next: the card wants multiples of 256.
    row: u32,
}

pub struct GpuPageRenderer {
    name: String,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    painter: Painter<ImageData>,
    scene: Scene,
    target: Option<Target>,
    trouble: Trouble,
}

impl GpuPageRenderer {
    /// Looks for a graphics card and gets it ready, which takes a moment. Drivers that only pretend
    /// to be a card are slower than Kata itself; they are taken only if `also_software` is set, and never on Windows.
    pub fn new(also_software: bool) -> Result<Self, RenderError> {
        let failed = |e: &dyn std::fmt::Display| RenderError::GpuInit(e.to_string());
        // As in a finished program. Debug builds would also give each object a name, on which the
        // Vulkan loader crashes now and then. `WGPU_DEBUG=1` and `WGPU_VALIDATION=1` switch it on.
        let flags = wgpu::InstanceFlags::VALIDATION_INDIRECT_CALL;
        let setup = wgpu::InstanceDescriptor {
            flags,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        };
        let instance = wgpu::Instance::new(setup.with_env());
        let wanted = wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..wgpu::RequestAdapterOptions::default()
        };
        let adapter = block_on(instance.request_adapter(&wanted)).map_err(|e| failed(&e))?;
        let info = adapter.get_info();
        // The one of Windows, d3d10warp.dll, crashes when it draws a page, and the program with it.
        let also_software = also_software && !cfg!(windows);
        if info.device_type == wgpu::DeviceType::Cpu && !also_software {
            return Err(RenderError::GpuInit("no graphics card was found".into()));
        }
        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("Kata"),
            required_features: adapter.features() & wgpu::Features::CLEAR_TEXTURE,
            ..wgpu::DeviceDescriptor::default()
        }))
        .map_err(|e| failed(&e))?;
        let trouble = Trouble::default();
        let note = |to: &Trouble| {
            let to = Arc::clone(to);
            move |what: String| {
                if let Ok(mut to) = to.lock() {
                    to.get_or_insert(what);
                }
            }
        };
        // Without this an error of the driver would end the program.
        let on_error = note(&trouble);
        device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| on_error(e.to_string())));
        let on_loss = note(&trouble);
        device.set_device_lost_callback(move |_, why| on_loss(why));
        let options = RendererOptions {
            antialiasing_support: AaSupport::area_only(),
            ..RendererOptions::default()
        };
        let renderer = Renderer::new(&device, options).map_err(|e| failed(&e))?;
        let mut own = Self {
            name: info.name,
            device,
            queue,
            renderer,
            painter: Painter::new(),
            scene: Scene::new(),
            target: None,
            trouble,
        };
        own.check()?;
        Ok(own)
    }

    /// What the card is called.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Draws into the `0x00RRGGBB` pixels of a window. Says `false` if this picture is more than
    /// the card can take, so that something would be missing in it. After an error the card cannot
    /// be used any longer.
    pub fn draw_into_xrgb(
        &mut self,
        frame: &Frame<'_>,
        dst_xrgb: &mut [u32],
    ) -> Result<bool, RenderError> {
        let (width, height) = (frame.width.max(1), frame.height.max(1));
        let most = self.device.limits().max_texture_dimension_2d;
        if width > most || height > most {
            return Ok(false);
        }
        let mut scene = std::mem::take(&mut self.scene);
        scene.reset();
        let mut canvas = GpuCanvas::new(scene, f64::from(width), f64::from(height));
        self.painter.encode_viewport(&mut canvas, frame);
        let fits = canvas.load.fits();
        self.scene = canvas.scene;
        if !fits {
            return Ok(false);
        }
        self.draw(width, height, dst_xrgb)?;
        Ok(true)
    }

    /// Whether the card draws at all: a red square on black.
    fn check(&mut self) -> Result<(), RenderError> {
        let red = to_alpha_color(kata_primitives::Color::rgb(255, 0, 0));
        let square = Rect::new(0.0, 0.0, 8.0, 16.0);
        self.scene
            .fill(Fill::NonZero, Affine::IDENTITY, red, None, &square);
        let mut pixels = [1_u32; 256];
        self.draw(16, 16, &mut pixels)?;
        if pixels[17] == 0x00FF_0000 && pixels[30] == 0 {
            Ok(())
        } else {
            Err(RenderError::Gpu("it draws something else".into()))
        }
    }

    fn draw(&mut self, width: u32, height: u32, out: &mut [u32]) -> Result<(), RenderError> {
        if self
            .target
            .as_ref()
            .is_none_or(|t| t.size != (width, height))
        {
            self.target = Some(self.new_target(width, height));
        }
        let Some(target) = &self.target else {
            return Err(RenderError::Gpu("no memory".into()));
        };
        let params = RenderParams {
            base_color: BLACK,
            width,
            height,
            antialiasing_method: AaConfig::Area,
        };
        self.renderer
            .render_to_texture(
                &self.device,
                &self.queue,
                &self.scene,
                &target.view,
                &params,
            )
            .map_err(|e| RenderError::Gpu(e.to_string()))?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(
            target.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &target.back,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(target.row),
                    rows_per_image: None,
                },
            },
            target.texture.size(),
        );
        self.queue.submit([encoder.finish()]);
        let note = Arc::clone(&self.trouble);
        target.back.map_async(wgpu::MapMode::Read, .., move |done| {
            if let (Err(e), Ok(mut note)) = (done, note.lock()) {
                note.get_or_insert(e.to_string());
            }
        });
        let waited = self.device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(PATIENCE),
        });
        if let Some(what) = self.trouble.lock().ok().and_then(|t| t.clone()) {
            return Err(RenderError::Gpu(what));
        }
        waited.map_err(|e| RenderError::Gpu(e.to_string()))?;
        {
            let data = target.back.get_mapped_range(..);
            let data = data.map_err(|e| RenderError::Gpu(e.to_string()))?;
            let rows = data.chunks_exact(target.row as usize);
            for (row, out) in rows.zip(out.chunks_mut(width as usize)) {
                for (px, out) in row.as_chunks::<4>().0.iter().zip(out) {
                    *out = u32::from_be_bytes([0, px[0], px[1], px[2]]);
                }
            }
        }
        target.back.unmap();
        Ok(())
    }

    fn new_target(&self, width: u32, height: u32) -> Target {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("window"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let row = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let back = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("window"),
            size: u64::from(row) * u64::from(height),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Target {
            size: (width, height),
            view: texture.create_view(&wgpu::TextureViewDescriptor::default()),
            texture,
            back,
            row,
        }
    }
}

/// How much there is to draw, about. The library has room of a fixed size for each of these and
/// leaves out without a word what does not fit.
#[derive(Default)]
struct Load {
    /// Straight pieces of all outlines, cut at the edges of the tiles
    pieces: f64,
    /// Tiles of 16 by 16 pixels that shapes lie on
    tiles: f64,
    /// Squares of 256 by 256 pixels that shapes lie on
    squares: f64,
    /// Pixels of all pictures
    pictures: HashMap<u64, (u32, u32)>,
    depth: usize,
    deepest: usize,
}

impl Load {
    fn fits(&self) -> bool {
        // The library puts all pictures side by side on one of 8192 by 8192.
        let side = |s: &(u32, u32)| s.0.max(s.1) <= 4096;
        let area: f64 = self
            .pictures
            .values()
            .map(|(w, h)| f64::from(*w) * f64::from(*h))
            .sum();
        // The room is 2097152 for pieces and tiles, 262144 for squares, and there are four levels
        // of clips before a further room is needed.
        self.pieces < 1_400_000.0
            && self.tiles < 1_400_000.0
            && self.squares < 180_000.0
            && self.deepest <= 4
            && self.pictures.values().all(side)
            && area < 32_000_000.0
    }
}

struct GpuCanvas {
    scene: Scene,
    window: Rect,
    transform: Affine,
    brush: Brush<ImageData>,
    brush_transform: Affine,
    stroke: Stroke,
    load: Load,
}

impl GpuCanvas {
    fn new(scene: Scene, width: f64, height: f64) -> Self {
        Self {
            scene,
            window: Rect::new(0.0, 0.0, width, height),
            transform: Affine::IDENTITY,
            brush: Brush::Color(kata_primitives::Color::BLACK),
            brush_transform: Affine::IDENTITY,
            stroke: Stroke::default(),
            load: Load::default(),
        }
    }

    fn weigh(&mut self, shape: &impl Shape, wide: f64) {
        let grown = shape.bounding_box().inflate(wide, wide);
        let seen = self.transform.transform_rect_bbox(grown);
        let seen = seen.intersect(self.window);
        let (w, h) = (seen.width().max(0.0), seen.height().max(0.0));
        self.load.tiles += (w / 16.0 + 2.0) * (h / 16.0 + 2.0);
        self.load.squares += (w / 256.0 + 2.0) * (h / 256.0 + 2.0);
        let segments = shape.path_elements(0.5).count() as f64;
        let sides = if wide > 0.0 { 4.0 } else { 2.0 };
        self.load.pieces += segments * 4.0 + (w + h) / 16.0 * sides;
        // Each dash is an outline of its own.
        let dashes: f64 = self.stroke.dash_pattern.iter().sum();
        if wide > 0.0 && dashes > 0.0 {
            let count = shape.perimeter(1.0) / dashes * self.stroke.dash_pattern.len() as f64;
            self.load.pieces += count * 8.0;
        }
    }

    fn fill(&mut self, shape: &impl Shape) {
        self.weigh(shape, 0.0);
        let (transform, own) = (self.transform, Some(self.brush_transform));
        let scene = &mut self.scene;
        match &self.brush {
            Brush::Color(color) => {
                let color = to_alpha_color(*color);
                scene.fill(Fill::NonZero, transform, color, None, shape);
            }
            Brush::Gradient(gradient) => {
                scene.fill(Fill::NonZero, transform, gradient, own, shape);
            }
            Brush::Picture(image) => {
                let image = ImageBrush::new(image.clone());
                scene.fill(Fill::NonZero, transform, &image, own, shape);
            }
        }
    }

    fn outline(&mut self, shape: &impl Shape) {
        self.weigh(shape, self.stroke.width);
        let (transform, own) = (self.transform, Some(self.brush_transform));
        let (scene, stroke) = (&mut self.scene, &self.stroke);
        match &self.brush {
            Brush::Color(color) => {
                scene.stroke(stroke, transform, to_alpha_color(*color), None, shape);
            }
            Brush::Gradient(gradient) => scene.stroke(stroke, transform, gradient, own, shape),
            Brush::Picture(image) => {
                let image = ImageBrush::new(image.clone());
                scene.stroke(stroke, transform, &image, own, shape);
            }
        }
    }

    fn clip(&mut self, shape: &impl Shape) {
        self.weigh(shape, 0.0);
        self.load.depth += 1;
        self.load.deepest = self.load.deepest.max(self.load.depth);
        self.scene
            .push_clip_layer(Fill::NonZero, self.transform, shape);
    }
}

impl Canvas for GpuCanvas {
    type Image = ImageData;

    fn image(data: ImageData) -> ImageData {
        data
    }

    fn set_transform(&mut self, transform: Affine) {
        self.transform = transform;
    }

    fn set_paint(&mut self, brush: Brush<ImageData>) {
        if let Brush::Picture(image) = &brush {
            let size = (image.width, image.height);
            self.load.pictures.insert(image.data.id(), size);
        }
        self.brush = brush;
    }

    fn set_paint_transform(&mut self, transform: Affine) {
        self.brush_transform = transform;
    }

    fn set_stroke(&mut self, stroke: Stroke) {
        self.stroke = stroke;
    }

    fn fill_rect(&mut self, rect: &Rect) {
        self.fill(rect);
    }

    fn stroke_rect(&mut self, rect: &Rect) {
        self.outline(rect);
    }

    fn fill_path(&mut self, path: &BezPath) {
        self.fill(path);
    }

    fn stroke_path(&mut self, path: &BezPath) {
        self.outline(path);
    }

    fn push_clip_rect(&mut self, rect: &Rect) {
        self.clip(rect);
    }

    fn push_clip_path(&mut self, path: &BezPath) {
        self.clip(path);
    }

    fn pop_clip(&mut self) {
        self.load.depth = self.load.depth.saturating_sub(1);
        self.scene.pop_layer();
    }

    fn glyphs(&mut self, font: &FontData, size: f32, glyphs: &[Glyph]) {
        let count = glyphs.len() as f64;
        let larger = self.transform.determinant().abs().sqrt();
        let across = f64::from(size) * larger / 16.0 + 2.0;
        self.load.tiles += count * across * across;
        self.load.pieces += count * (60.0 + across * 4.0);
        self.load.squares += count * 1.5;
        let Brush::Color(color) = self.brush else {
            return;
        };
        let glyphs = glyphs.iter().map(|g| vello::Glyph {
            id: g.id,
            x: g.x,
            y: g.y,
        });
        self.scene
            .draw_glyphs(font)
            .font_size(size)
            .hint(true)
            .transform(self.transform)
            .brush(to_alpha_color(color))
            .draw(Fill::NonZero, glyphs);
    }
}

fn block_on<F: Future>(future: F) -> F::Output {
    use std::task::{Context, Poll, Waker};

    let mut context = Context::from_waker(Waker::noop());
    let mut future = std::pin::pin!(future);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(out) => return out,
            Poll::Pending => std::thread::yield_now(),
        }
    }
}
