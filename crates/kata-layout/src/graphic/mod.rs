//! Draws what is in the frame of a picture besides pixels: charts, for example.

mod chart;
mod chart_kinds;
mod chart_solid;
mod diagram;
mod embedded;
mod ink;
pub(crate) mod sketch;

pub use ink::ink_commands;
use kata_model::{Graphic, Theme};
use kata_primitives::RectTwip;

use crate::display::DrawCommand;
use crate::fonts::FontDatabase;
pub use diagram::{diagram_entry_at, diagram_entry_frame};
use sketch::Sketch;

/// What a graphic looks like in this place.
pub fn graphic_commands(
    graphic: &Graphic,
    theme: &Theme,
    fonts: &FontDatabase,
    rect: RectTwip,
) -> Vec<DrawCommand> {
    let mut sketch = Sketch::new(theme, fonts);
    let frame = [rect.x, rect.y, rect.width, rect.height].map(|v| f64::from(v.0) / 20.0);
    match graphic {
        Graphic::Chart(chart) => chart::draw(&mut sketch, chart, frame),
        Graphic::Diagram(diagram) => diagram::draw(&mut sketch, diagram, frame),
        Graphic::Ink(ink) => sketch.out = ink::ink_commands(ink, rect, None),
        Graphic::Object(object) => embedded::draw(&mut sketch, object, frame),
        Graphic::Signature(line) => embedded::draw_signature(&mut sketch, line, frame),
    }
    sketch.out
}
