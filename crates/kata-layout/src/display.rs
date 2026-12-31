use crate::shaping::ShapedGlyph;
use kata_model::{ImageCrop, ObjectTransform};
use kata_primitives::{Color, HalfPt, RectTwip, Twip};
use serde::{Deserialize, Serialize};

use crate::fonts::FontId;
use crate::tint::PictureTint;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PositionedGlyph {
    pub glyph_id: u32,
    pub x_offset: Twip,
    pub y_offset: Twip,
    pub advance: Twip,
    pub byte_start: usize,
    pub byte_end: usize,
}

/// A step of an outline on the page, in EMU.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PathOp {
    Move([i32; 2]),
    Line([i32; 2]),
    Cubic([i32; 6]),
    Close,
}

/// Stops are at thousandths of the way.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Paint {
    Solid(Color),
    Linear {
        from: [i32; 2],
        to: [i32; 2],
        stops: Vec<(u16, Color)>,
    },
    Radial {
        center: [i32; 2],
        radius: i32,
        stops: Vec<(u16, Color)>,
    },
    /// A picture stretched over a frame.
    Picture {
        media_id: String,
        frame: RectTwip,
        tint: PictureTint,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PathStroke {
    /// In EMU.
    pub width: i32,
    /// Lengths of dashes and gaps in EMU.
    pub dash: Vec<i32>,
    /// Round dashes.
    pub round: bool,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SoftKind {
    /// Half faded at the outline.
    Shadow,
    /// Fades away outside.
    Glow,
    /// What is outside throws its shadow in here.
    Inner,
    /// Fades away towards the outline.
    Edge,
}

/// A shape without sharp edges.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SoftShape {
    pub path: Vec<PathOp>,
    /// Width of the line if only that is there; `0` for a filled shape.
    pub line: i32,
    pub kind: SoftKind,
    /// How far it fades, in EMU.
    pub blur: i32,
    pub color: Color,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DrawCommand {
    DrawPath {
        path: Vec<PathOp>,
        paint: Paint,
        /// Draws the outline instead of filling it.
        stroke: Option<PathStroke>,
    },
    DrawSoft(SoftShape),
    /// Ended by `PopClip`.
    PushClipPath(Vec<PathOp>),
    FillRect {
        rect: RectTwip,
        color: Color,
    },
    StrokeLine {
        x0: Twip,
        y0: Twip,
        x1: Twip,
        y1: Twip,
        width: Twip,
        dashed: bool,
        dotted: bool,
        color: Color,
    },
    DrawGlyphRun {
        font_id: FontId,
        font_size: HalfPt,
        origin_x: Twip,
        baseline_y: Twip,
        color: Color,
        text: String,
        /// Width of the letters in percent.
        #[serde(default = "whole")]
        scale: u16,
        glyphs: Vec<PositionedGlyph>,
        /// What is drawn instead of `glyphs` if letters depend on their neighbours. `glyphs` then
        /// only tell the room of the characters.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        shaped: Vec<ShapedGlyph>,
    },
    DrawImage {
        media_id: String,
        /// Unrotated frame; `transform` turns and mirrors it about its centre.
        dest: RectTwip,
        crop: ImageCrop,
        #[serde(default)]
        transform: ObjectTransform,
        #[serde(default)]
        tint: PictureTint,
    },
    /// Turns everything up to the matching `PopTransform` about the centre of `frame`.
    PushTransform {
        frame: RectTwip,
        transform: ObjectTransform,
    },
    /// Moves, turns, scales or slants everything up to the matching `PopTransform`. The first four
    /// numbers are millionths, the last two EMU: `x' = a x + c y + e` and `y' = b x + d y + f`.
    PushMatrix([i64; 6]),
    PopTransform,
    PushClip(RectTwip),
    PopClip,
}

fn whole() -> u16 {
    100
}

/// Platform-independent vector display list for one paginated page.
/// Consumed identically by GPU `vello`, software `vello_cpu`, PDF `krilla`, and OS print.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageDisplayList {
    pub page_index: usize,
    pub width: Twip,
    pub height: Twip,
    pub commands: Vec<DrawCommand>,
}
