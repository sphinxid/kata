//! What is in the frame of a picture besides pixels: a chart, for example. It is moved, sized,
//! copied and wrapped like any picture and drawn by Kata itself.

mod arrange;
pub mod chart;
pub mod diagram;
pub mod embedded;
pub mod ink;
mod layouts;
mod pixels;
mod recipe;

use serde::{Deserialize, Serialize};

pub use chart::{
    Chart, ChartAxis, ChartBins, ChartColors, ChartColumn, ChartKind, ChartLabels, ChartMore,
    ChartPlace, ChartSeries, ChartType, LabelPlace, Stacking,
};
pub use diagram::{
    AddPlace, DIAGRAM_STYLES, Diagram, DiagramColors, DiagramNode, DiagramPicture, DiagramShape,
    DiagramText, DrawnDiagram, EMPTY_ENTRY, OwnDefinitions,
};

pub use layouts::{DiagramFlow, DiagramLayout};
pub use pixels::pixels;

pub use embedded::{Blob, EmbeddedObject, SIGNING_NOTE, SignatureLine, SignedLine};
pub use ink::{
    INK_UNIT, Ink, InkPen, InkPoint, InkStroke, PenTip, Recognized, USUAL_FORCE, recognize,
    simplified,
};

/// It is always kept in a box.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Graphic {
    Chart(Chart),
    Diagram(Diagram),
    /// A file of another program. The picture has what it looks like.
    Object(EmbeddedObject),
    /// A place to sign.
    Signature(SignatureLine),
    /// Written with a pen.
    Ink(Ink),
}

impl Graphic {
    pub fn chart(&self) -> Option<&Chart> {
        match self {
            Self::Chart(chart) => Some(chart),
            _ => None,
        }
    }

    pub fn diagram(&self) -> Option<&Diagram> {
        match self {
            Self::Diagram(diagram) => Some(diagram),
            _ => None,
        }
    }

    /// The names of the pictures in it.
    pub fn media(&self) -> impl Iterator<Item = &str> {
        self.diagram().into_iter().flat_map(Diagram::media)
    }

    /// Uses the picture `new` wherever `old` was used.
    pub fn rename_media(&mut self, old: &str, new: &str) {
        if let Self::Diagram(diagram) = self {
            diagram.rename_media(old, new);
        }
    }

    pub fn object(&self) -> Option<&EmbeddedObject> {
        match self {
            Self::Object(object) => Some(object),
            _ => None,
        }
    }

    pub fn ink(&self) -> Option<&Ink> {
        match self {
            Self::Ink(ink) => Some(ink),
            _ => None,
        }
    }

    /// Whether it can be turned and flipped.
    pub fn turns(&self) -> bool {
        matches!(self, Self::Ink(_))
    }

    /// Whether it is saved as an old kind of drawing, which cannot be part of a group.
    pub fn is_old(&self) -> bool {
        matches!(self, Self::Object(_) | Self::Signature(_))
    }

    /// Whether the picture that came with it is shown instead of a drawing of Kata.
    pub fn shows_picture(&self) -> bool {
        matches!(self, Self::Object(object) if object.has_picture)
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::Chart(_) => "Chart",
            Self::Diagram(_) => "Diagram",
            Self::Object(_) => "Object",
            Self::Signature(_) => "Signature Line",
            Self::Ink(_) => "Ink",
        }
    }
}
