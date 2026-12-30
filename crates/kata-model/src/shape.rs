//! Shapes, and what they share with pictures: outlines, fills and effects.
//!
//! The terms follow `DrawingML`, so that a file keeps everything it says about them. Lengths are in
//! [`Emu`], shares in thousandths and angles in the units of [`ObjectTransform`].

use kata_primitives::{Color, Emu};
use serde::{Deserialize, Serialize};

use crate::node::{Block, ObjectTransform};
use crate::style::{ColorValue, Theme, ThemeColorSlot};

/// All of something that is counted in thousandths.
pub const WHOLE: u16 = 1000;

/// A colour that can be see-through.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Tone {
    pub color: ColorValue,
    /// `0` cannot be seen, [`WHOLE`] hides what is behind.
    pub opacity: u16,
}

impl Tone {
    pub fn solid(color: ColorValue) -> Self {
        Self {
            color,
            opacity: WHOLE,
        }
    }

    pub fn theme(slot: ThemeColorSlot) -> Self {
        Self::solid(ColorValue::Theme {
            slot,
            tint: None,
            shade: None,
        })
    }

    pub fn resolve(&self, theme: &Theme) -> Color {
        let color = self.color.resolve(theme, Color::BLACK);
        let opacity = u32::from(self.opacity.min(WHOLE));
        Color {
            a: (u32::from(color.a) * opacity / u32::from(WHOLE)) as u8,
            ..color
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct GradientStop {
    /// Place along the gradient, `0..=1000`.
    pub at: u16,
    pub tone: Tone,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Gradient {
    pub stops: Vec<GradientStop>,
    pub kind: GradientKind,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GradientKind {
    /// Direction the colours change in, clockwise from the right.
    Linear { angle: i32 },
    /// From the middle outwards.
    Radial,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Fill {
    #[default]
    None,
    Solid(Tone),
    Gradient(Gradient),
    Picture {
        media_id: String,
        opacity: u16,
    },
    /// A fill Kata shows as one colour, such as a pattern. The original XML is saved again.
    Other {
        xml: String,
        shown: Tone,
    },
}

impl Fill {
    pub fn color(color: Color) -> Self {
        Self::Solid(Tone::solid(ColorValue::Rgb(color)))
    }

    pub fn is_none(&self) -> bool {
        *self == Self::None
    }

    /// The colour that stands for the fill in a button or list.
    pub fn main_tone(&self) -> Option<&Tone> {
        match self {
            Self::Solid(tone) | Self::Other { shown: tone, .. } => Some(tone),
            Self::Gradient(g) => g.stops.first().map(|s| &s.tone),
            Self::None | Self::Picture { .. } => None,
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Dash {
    #[default]
    Solid,
    RoundDot,
    SquareDot,
    Dash,
    DashDot,
    LongDash,
    LongDashDot,
    LongDashDotDot,
}

impl Dash {
    pub const ALL: [Self; 8] = [
        Self::Solid,
        Self::RoundDot,
        Self::SquareDot,
        Self::Dash,
        Self::DashDot,
        Self::LongDash,
        Self::LongDashDot,
        Self::LongDashDotDot,
    ];

    /// Lengths of dashes and gaps, counted in line widths.
    pub fn pattern(self) -> &'static [f32] {
        match self {
            Self::Solid => &[],
            Self::RoundDot => &[1.0, 1.0],
            Self::SquareDot => &[1.0, 2.0],
            Self::Dash => &[4.0, 3.0],
            Self::DashDot => &[4.0, 3.0, 1.0, 3.0],
            Self::LongDash => &[8.0, 3.0],
            Self::LongDashDot => &[8.0, 3.0, 1.0, 3.0],
            Self::LongDashDotDot => &[8.0, 3.0, 1.0, 3.0, 1.0, 3.0],
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Solid => "Solid",
            Self::RoundDot => "Round Dot",
            Self::SquareDot => "Square Dot",
            Self::Dash => "Dash",
            Self::DashDot => "Dash Dot",
            Self::LongDash => "Long Dash",
            Self::LongDashDot => "Long Dash Dot",
            Self::LongDashDotDot => "Long Dash Dot Dot",
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ArrowHead {
    #[default]
    None,
    Triangle,
    Stealth,
    Diamond,
    Oval,
    Open,
}

impl ArrowHead {
    pub const ALL: [Self; 6] = [
        Self::None,
        Self::Triangle,
        Self::Stealth,
        Self::Diamond,
        Self::Oval,
        Self::Open,
    ];
}

/// The end of a line. Sizes are 0 (small), 1 (medium) or 2 (large).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LineEnd {
    pub head: ArrowHead,
    pub width: u8,
    pub length: u8,
}

impl Default for LineEnd {
    fn default() -> Self {
        Self {
            head: ArrowHead::None,
            width: 1,
            length: 1,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Line {
    pub tone: Tone,
    pub width: Emu,
    #[serde(default)]
    pub dash: Dash,
    #[serde(default)]
    pub start: LineEnd,
    #[serde(default)]
    pub end: LineEnd,
}

impl Line {
    pub fn new(tone: Tone, points: f64) -> Self {
        Self {
            tone,
            width: Emu((points * Emu::PER_PT as f64).round() as i64),
            dash: Dash::Solid,
            start: LineEnd::default(),
            end: LineEnd::default(),
        }
    }

    pub fn points(&self) -> f64 {
        self.width.0 as f64 / Emu::PER_PT as f64
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Shadow {
    pub tone: Tone,
    pub blur: Emu,
    pub distance: Emu,
    /// Where it falls, clockwise from the right.
    pub angle: i32,
    /// Size in thousandths of the object.
    pub scale: u16,
    pub inner: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Glow {
    pub tone: Tone,
    pub radius: Emu,
}

/// A mirror image below the object.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Reflection {
    /// How much of it can be seen where it starts.
    pub opacity: u16,
    /// Share of the height after which it has faded away.
    pub size: u16,
    pub distance: Emu,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Effects {
    pub shadow: Option<Shadow>,
    pub glow: Option<Glow>,
    pub reflection: Option<Reflection>,
    pub soft_edge: Option<Emu>,
    /// Elements that are kept but not shown, such as bevels and other 3-D settings.
    #[serde(default)]
    pub other_xml: String,
}

impl Effects {
    pub fn is_none(&self) -> bool {
        *self == Self::default()
    }
}

/// What makes text into `WordArt`: a fill other than one colour, an outline and effects.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TextEffects {
    /// Instead of the colour of the text.
    pub fill: Option<Fill>,
    pub line: Option<Line>,
    pub effects: Effects,
}

impl TextEffects {
    pub fn is_none(&self) -> bool {
        *self == Self::default()
    }
}

/// The outline of a shape.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Geometry {
    /// One of the shapes every program knows, with its adjustments (`a:prstGeom`).
    Preset {
        name: String,
        adjust: Vec<(String, i64)>,
    },
    Custom(Box<CustomGeometry>),
}

impl Geometry {
    pub fn preset(name: &str) -> Self {
        Self::Preset {
            name: name.to_string(),
            adjust: Vec::new(),
        }
    }

    pub fn is_rect(&self) -> bool {
        matches!(self, Self::Preset { name, .. } if name == "rect")
    }

    /// Lines have no inside: they are drawn from one corner to the other.
    pub fn is_line(&self) -> bool {
        matches!(self, Self::Preset { name, .. }
            if name == "line" || name.contains("Connector"))
    }
}

impl Default for Geometry {
    fn default() -> Self {
        Self::preset("rect")
    }
}

/// An outline of one's own (`a:custGeom`). Values are numbers or names of guides.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CustomGeometry {
    /// Name and formula, those that can be adjusted first.
    pub guides: Vec<(String, String)>,
    pub paths: Vec<CustomPath>,
    /// Left, top, right and bottom of the text.
    pub text_rect: Option<[String; 4]>,
    /// What the file said, saved again unchanged.
    pub xml: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CustomPath {
    /// Size of the grid the points are on; `0` for that of the shape.
    pub width: i64,
    pub height: i64,
    pub filled: bool,
    pub stroked: bool,
    pub steps: Vec<PathStep>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PathStep {
    Move([String; 2]),
    Line([String; 2]),
    Quad([String; 4]),
    Cubic([String; 6]),
    /// Radii, start angle and swing.
    Arc([String; 4]),
    Close,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TextAnchor {
    #[default]
    Top,
    Middle,
    Bottom,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TextTurn {
    #[default]
    None,
    /// Turned clockwise: lines run from top to bottom.
    Right,
    /// Lines run from bottom to top.
    Left,
}

/// How text sits in a shape (`wps:bodyPr`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TextBody {
    /// Room at the left, top, right and bottom.
    pub insets: [Emu; 4],
    pub anchor: TextAnchor,
    pub turn: TextTurn,
    /// A curve the text follows, by its name in the file (`a:prstTxWarp`).
    pub warp: Option<String>,
    /// The shape grows with its text.
    pub grows: bool,
}

impl Default for TextBody {
    fn default() -> Self {
        // A tenth of an inch at the sides, half of that above and below.
        Self {
            insets: [Emu(91_440), Emu(45_720), Emu(91_440), Emu(45_720)],
            anchor: TextAnchor::Top,
            turn: TextTurn::None,
            warp: None,
            grows: false,
        }
    }
}

/// A drawn shape or a text box.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shape {
    pub geometry: Geometry,
    pub transform: ObjectTransform,
    pub fill: Fill,
    pub line: Option<Line>,
    pub effects: Effects,
    /// Paragraphs and tables in the shape; none if it holds no text.
    pub blocks: Vec<Block>,
    pub text: TextBody,
    /// Made for text: it is called a text box, and typing goes into it.
    pub text_box: bool,
    /// The background of a drawing canvas, which the rest of its group is on.
    #[serde(default)]
    pub canvas: bool,
    /// The text box in which text goes on that has no room here.
    #[serde(default)]
    pub next: Option<u32>,
    pub alt: String,
}

impl Shape {
    pub fn text_box(blocks: Vec<Block>) -> Self {
        Self {
            blocks,
            text_box: true,
            ..Self::default()
        }
    }
}

/// Changes to the colours of a picture. The stored picture stays as it is.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PictureLook {
    /// `-1000..=1000`, where 0 changes nothing.
    pub brightness: i16,
    pub contrast: i16,
    pub recolor: Recolor,
    pub opacity: u16,
    /// The picture this one was made from by a change that cannot be undone on it: an effect,
    /// another saturation or a removed background.
    pub source: Option<PictureSource>,
}

impl Default for PictureLook {
    fn default() -> Self {
        Self {
            brightness: 0,
            contrast: 0,
            recolor: Recolor::None,
            opacity: WHOLE,
            source: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Recolor {
    #[default]
    None,
    Grayscale,
    /// Black and white, split at this brightness (`0..=1000`).
    BlackWhite(u16),
    /// Dark parts take the first colour, light parts the second.
    Duotone(ColorValue, ColorValue),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PictureSource {
    pub media_id: String,
    /// `0..=4000`, where 1000 changes nothing.
    pub saturation: u16,
    /// Kelvin; 6500 changes nothing.
    pub warmth: u16,
    /// `-1000` is soft, `1000` sharp.
    pub sharpness: i16,
    pub effect: Option<ArtisticEffect>,
    pub no_background: bool,
}

impl PictureSource {
    pub fn new(media_id: String) -> Self {
        Self {
            media_id,
            saturation: WHOLE,
            warmth: 6500,
            sharpness: 0,
            effect: None,
            no_background: false,
        }
    }

    /// Whether the picture it was made from can be shown instead.
    pub fn is_unchanged(&self) -> bool {
        *self == Self::new(self.media_id.clone())
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ArtisticEffect {
    PencilSketch,
    LineDrawing,
    Chalkboard,
    PaintStrokes,
    Watercolor,
    Blur,
    LightScreen,
    Mosaic,
    FilmGrain,
    Glass,
    Cutout,
    Photocopy,
    GlowEdges,
}

impl ArtisticEffect {
    pub const ALL: [(Self, &'static str); 13] = [
        (Self::PencilSketch, "Pencil Sketch"),
        (Self::LineDrawing, "Line Drawing"),
        (Self::Chalkboard, "Chalk Sketch"),
        (Self::PaintStrokes, "Paint Strokes"),
        (Self::Watercolor, "Watercolor Sponge"),
        (Self::Blur, "Blur"),
        (Self::LightScreen, "Light Screen"),
        (Self::Mosaic, "Mosaic Bubbles"),
        (Self::FilmGrain, "Film Grain"),
        (Self::Glass, "Glass"),
        (Self::Cutout, "Cutout"),
        (Self::Photocopy, "Photocopy"),
        (Self::GlowEdges, "Glow Edges"),
    ];
}

/// How a picture is shown, besides its size and place.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PictureFormat {
    pub geometry: Geometry,
    pub line: Option<Line>,
    pub effects: Effects,
    pub look: PictureLook,
    /// Drawn in the frame instead of the picture.
    #[serde(default)]
    pub graphic: Option<Box<crate::graphic::Graphic>>,
}

impl PictureFormat {
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }
}
