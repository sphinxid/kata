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
        /// What is cut off at the left, top, right and bottom, in 100000ths of the picture.
        #[serde(default)]
        crop: [i32; 4],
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
    /// Turned in space, with depth or a bevelled edge.
    #[serde(default)]
    pub solid: Option<Box<Solid>>,
    /// Elements that are kept but not shown.
    #[serde(default)]
    pub other_xml: String,
}

/// How an object looks as a thing in space (`a:scene3d` and `a:sp3d`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Solid {
    /// The name that files have for the view, such as `isometricLeftDown`.
    pub camera: String,
    /// Turned about the upright axis, tipped, and turned on the page, in 60000ths of a degree.
    pub turn: [i32; 3],
    /// The angle that is seen, in degrees. 0 has no perspective.
    pub view: u16,
    pub bevel: Option<Bevel>,
    pub depth: Emu,
    /// Instead of the colour of the object.
    pub depth_tone: Option<Tone>,
    pub contour: Emu,
    pub contour_tone: Option<Tone>,
    /// Kept for other programs: the material, the lights and the bevel at the back.
    #[serde(default)]
    pub material: String,
    #[serde(default)]
    pub lights_xml: String,
    #[serde(default)]
    pub back_xml: String,
}

impl Default for Solid {
    fn default() -> Self {
        Self {
            camera: "orthographicFront".into(),
            turn: [0; 3],
            view: 0,
            bevel: None,
            depth: Emu(0),
            depth_tone: None,
            contour: Emu(0),
            contour_tone: None,
            material: String::new(),
            lights_xml: String::new(),
            back_xml: String::new(),
        }
    }
}

impl Solid {
    /// Name, name in files, the three angles in tenths of a degree, and what is seen in degrees.
    pub const VIEWS: [(&'static str, &'static str, [i32; 3], u16); 25] = [
        (
            "Isometric: Left Down",
            "isometricLeftDown",
            [450, 353, 0],
            0,
        ),
        ("Isometric: Right Up", "isometricRightUp", [3150, 353, 0], 0),
        ("Isometric: Top Up", "isometricTopUp", [3147, 3246, 602], 0),
        (
            "Isometric: Bottom Down",
            "isometricBottomDown",
            [3147, 354, 2998],
            0,
        ),
        (
            "Off Axis 1: Left",
            "isometricOffAxis1Left",
            [640, 180, 0],
            0,
        ),
        (
            "Off Axis 1: Right",
            "isometricOffAxis1Right",
            [3340, 180, 0],
            0,
        ),
        (
            "Off Axis 1: Top",
            "isometricOffAxis1Top",
            [3065, 3013, 576],
            0,
        ),
        (
            "Off Axis 2: Left",
            "isometricOffAxis2Left",
            [260, 180, 0],
            0,
        ),
        (
            "Off Axis 2: Right",
            "isometricOffAxis2Right",
            [2960, 180, 0],
            0,
        ),
        (
            "Off Axis 2: Top",
            "isometricOffAxis2Top",
            [535, 3013, 3024],
            0,
        ),
        ("Perspective: Front", "perspectiveFront", [0, 0, 0], 45),
        ("Perspective: Left", "perspectiveLeft", [200, 0, 0], 45),
        ("Perspective: Right", "perspectiveRight", [3400, 0, 0], 45),
        ("Perspective: Below", "perspectiveBelow", [0, 200, 0], 45),
        ("Perspective: Above", "perspectiveAbove", [0, 3400, 0], 45),
        (
            "Perspective: Relaxed Moderately",
            "perspectiveRelaxedModerately",
            [0, 3248, 0],
            45,
        ),
        (
            "Perspective: Relaxed",
            "perspectiveRelaxed",
            [0, 3096, 0],
            45,
        ),
        (
            "Perspective: Contrasting Left",
            "perspectiveContrastingLeftFacing",
            [439, 104, 3564],
            45,
        ),
        (
            "Perspective: Contrasting Right",
            "perspectiveContrastingRightFacing",
            [3161, 104, 36],
            45,
        ),
        (
            "Perspective: Heroic Extreme Left",
            "perspectiveHeroicExtremeLeftFacing",
            [345, 81, 3571],
            80,
        ),
        (
            "Perspective: Heroic Extreme Right",
            "perspectiveHeroicExtremeRightFacing",
            [3255, 81, 29],
            80,
        ),
        ("Oblique: Top Left", "obliqueTopLeft", [0, 0, 0], 0),
        ("Oblique: Top Right", "obliqueTopRight", [0, 0, 0], 0),
        ("Oblique: Bottom Left", "obliqueBottomLeft", [0, 0, 0], 0),
        ("Oblique: Bottom Right", "obliqueBottomRight", [0, 0, 0], 0),
    ];

    /// Uses one of the views by its name in files. Others are left as they are.
    pub fn look_from(&mut self, camera: &str) {
        self.camera = camera.into();
        (self.turn, self.view) = Self::view_of(camera);
    }

    /// The usual angles of a view.
    pub fn view_of(camera: &str) -> ([i32; 3], u16) {
        let known = Self::VIEWS.iter().find(|v| v.1 == camera);
        let usual = if camera.to_lowercase().contains("perspective") {
            45
        } else {
            0
        };
        known.map_or(([0; 3], usual), |v| (v.2.map(|t| t * 6_000), v.3))
    }

    /// Whether it looks the same as without all this.
    pub fn is_flat(&self) -> bool {
        self.turn == [0; 3] && self.depth.0 == 0 && self.contour.0 == 0 && self.bevel.is_none()
    }
}

/// The edge of an object that is cut or rounded.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Bevel {
    pub kind: BevelKind,
    pub width: Emu,
    pub height: Emu,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BevelKind {
    #[default]
    Circle,
    RelaxedInset,
    Cross,
    CoolSlant,
    Angle,
    SoftRound,
    Convex,
    Slope,
    Divot,
    Riblet,
    HardEdge,
    ArtDeco,
}

impl BevelKind {
    /// Name, name in files, and the usual width and height in points.
    pub const ALL: [(Self, &'static str, &'static str, [f64; 2]); 12] = [
        (Self::Circle, "Round", "circle", [6.0, 6.0]),
        (
            Self::RelaxedInset,
            "Relaxed Inset",
            "relaxedInset",
            [15.0, 3.0],
        ),
        (Self::Cross, "Cross", "cross", [11.0, 6.0]),
        (Self::CoolSlant, "Cool Slant", "coolSlant", [13.0, 9.0]),
        (Self::Angle, "Angle", "angle", [6.0, 6.0]),
        (Self::SoftRound, "Soft Round", "softRound", [10.0, 6.0]),
        (Self::Convex, "Convex", "convex", [15.0, 5.0]),
        (Self::Slope, "Slope", "slope", [11.0, 3.0]),
        (Self::Divot, "Divot", "divot", [11.0, 11.0]),
        (Self::Riblet, "Riblet", "riblet", [22.0, 11.0]),
        (Self::HardEdge, "Hard Edge", "hardEdge", [12.0, 12.0]),
        (Self::ArtDeco, "Art Deco", "artDeco", [14.0, 9.0]),
    ];

    /// How high the edge is after a part `t` of its width, from the outside.
    pub fn height(self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        let round = |t: f64| (1.0 - (1.0 - t) * (1.0 - t)).max(0.0).sqrt();
        match self {
            Self::Circle | Self::SoftRound => round(t),
            Self::Convex => (t * std::f64::consts::FRAC_PI_2).sin(),
            Self::Angle => t,
            Self::Slope => t * t * (3.0 - 2.0 * t),
            // Up quickly, then level, and up again
            Self::CoolSlant => (t * 3.0).min(0.6 + t * 0.4),
            Self::HardEdge => (t * 4.0).min(0.85 + t * 0.15),
            Self::RelaxedInset if t < 0.5 => round(t * 2.0),
            Self::RelaxedInset => 1.0 - (t - 0.5) * 0.7,
            Self::Cross if t < 0.5 => t,
            Self::Cross => 0.5 + round(t * 2.0 - 1.0) * 0.5,
            Self::Divot if t < 0.35 => round(t / 0.35),
            Self::Divot => 1.0 - ((t - 0.35) / 0.65 * std::f64::consts::PI).sin() * 0.6,
            Self::Riblet => (t * std::f64::consts::PI * 2.5).sin().abs(),
            Self::ArtDeco => ((t * 3.0).floor() + round((t * 3.0).fract())).min(3.0) / 3.0,
        }
    }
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
    /// Lines that correct what counts as background, in the order they were drawn.
    #[serde(default)]
    pub marks: Vec<BackgroundMark>,
}

/// A line drawn over what belongs to the background, or over what does not.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BackgroundMark {
    pub keep: bool,
    /// Places in the original, in ten-thousandths of its width and height.
    pub points: Vec<[u16; 2]>,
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
            marks: Vec::new(),
        }
    }

    /// Whether the picture it was made from can be shown instead.
    pub fn is_unchanged(&self) -> bool {
        *self == Self::new(self.media_id.clone())
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
/// Files have the number of an effect: new ones come last.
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
    Marker,
    PencilGrayscale,
    PaintBrush,
    GlowDiffused,
    Cement,
    Texturizer,
    CrisscrossEtching,
    PastelsSmooth,
    PlasticWrap,
}

impl ArtisticEffect {
    pub const ALL: [(Self, &'static str); 22] = [
        (Self::Marker, "Marker"),
        (Self::PencilGrayscale, "Pencil Grayscale"),
        (Self::PencilSketch, "Pencil Sketch"),
        (Self::LineDrawing, "Line Drawing"),
        (Self::Chalkboard, "Chalk Sketch"),
        (Self::PaintStrokes, "Paint Strokes"),
        (Self::PaintBrush, "Paint Brush"),
        (Self::GlowDiffused, "Glow Diffused"),
        (Self::Blur, "Blur"),
        (Self::LightScreen, "Light Screen"),
        (Self::Watercolor, "Watercolor Sponge"),
        (Self::FilmGrain, "Film Grain"),
        (Self::Mosaic, "Mosaic Bubbles"),
        (Self::Glass, "Glass"),
        (Self::Cement, "Cement"),
        (Self::Texturizer, "Texturizer"),
        (Self::CrisscrossEtching, "Crisscross Etching"),
        (Self::PastelsSmooth, "Pastels Smooth"),
        (Self::PlasticWrap, "Plastic Wrap"),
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
    /// Pictures it needs besides the one that is shown.
    pub fn other_media(&self) -> impl Iterator<Item = &str> {
        let source = self.look.source.iter().map(|s| s.media_id.as_str());
        source.chain(self.graphic.iter().flat_map(|g| g.media()))
    }

    /// Uses the picture `new` wherever `old` was used.
    pub fn rename_media(&mut self, old: &str, new: &str) {
        if let Some(source) = &mut self.look.source
            && source.media_id == old
        {
            source.media_id = new.to_string();
        }
        if let Some(graphic) = &mut self.graphic {
            graphic.rename_media(old, new);
        }
    }

    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }
}
