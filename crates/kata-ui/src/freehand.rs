//! Curves, freeforms and scribbles: shapes whose outline is drawn point by point.

use kata_layout::DrawCommand;
use kata_layout::objects::shape_commands;
use kata_model::WrapMode;
use kata_model::graphic::simplified;
use kata_model::shape::{Fill, Shape};
use kata_primitives::{RectTwip, Twip};

use crate::controller::{AppController, DragMode};
use crate::ink_edit::{frame_around, outline_geometry};
use crate::shape_edit::{Drawing, new_shape};

#[derive(Clone, Debug)]
pub struct HandOutline {
    what: Drawing,
    page: usize,
    /// In twips on the page.
    points: Vec<(f64, f64)>,
    /// The pointer moves with the button held down.
    dragged: bool,
}

impl HandOutline {
    fn is_closed(&self, reach: f64) -> bool {
        let (Some(a), Some(b)) = (self.points.first(), self.points.last()) else {
            return false;
        };
        self.points.len() > 3 && (a.0 - b.0).hypot(a.1 - b.1) <= reach
    }
}

pub(crate) fn is_outline(what: Drawing) -> bool {
    matches!(what, Drawing::Curve | Drawing::Freeform | Drawing::Scribble)
}

/// The shape for an outline and its frame on the page.
pub(crate) fn outline_shape(
    what: Drawing,
    points: &[(f64, f64)],
    closed: bool,
) -> (Shape, RectTwip) {
    let mut points = match what {
        Drawing::Curve => points.to_vec(),
        Drawing::Scribble => simplified(points, 20.0),
        _ => simplified(points, 8.0),
    };
    if closed && points.len() > 3 {
        points.pop();
    }
    let mut shape = new_shape("rect");
    if !closed {
        shape.fill = Fill::None;
    }
    shape.geometry = outline_geometry(&points, what != Drawing::Freeform, closed);
    let rect = frame_around(&points);
    let least = |v: Twip| v.max(Twip(1));
    let rect = RectTwip::new(rect.x, rect.y, least(rect.width), least(rect.height));
    (shape, rect)
}

impl AppController {
    /// How close the end has to come to the start to close an outline.
    fn closing_reach(&self) -> f64 {
        f64::from(Twip::from_px_f32(9.0, self.effective_dpi()).0)
    }

    fn outline_point(&self, page: usize, x: f32, y: f32) -> Option<(f64, f64)> {
        let rects = self.page_rects();
        let (_, [px, py, ..]) = rects.into_iter().find(|(i, _)| *i == page)?;
        let dpi = self.effective_dpi();
        let twip = |px: f32| f64::from(Twip::from_px_f32(px, dpi).0);
        Some((twip(x - px), twip(y - py)))
    }

    pub(crate) fn press_outline(&mut self, what: Drawing, x: f32, y: f32, clicks: u8) {
        self.drag_mode = DragMode::Outline;
        if let Some(page) = self.by_hand.as_ref().map(|o| o.page) {
            if clicks > 1 {
                self.finish_outline();
                return;
            }
            let reach = self.closing_reach();
            let point = self.outline_point(page, x, y);
            if let Some(outline) = &mut self.by_hand {
                outline.points.extend(point);
                outline.dragged = false;
                if outline.is_closed(reach) {
                    self.finish_outline();
                }
            }
            return;
        }
        if let Some((page, at)) = self.page_point(x, y) {
            self.by_hand = Some(HandOutline {
                what,
                page,
                points: vec![(f64::from(at.x.0), f64::from(at.y.0))],
                dragged: false,
            });
        }
    }

    pub(crate) fn drag_outline(&mut self, x: f32, y: f32) {
        let Some(page) = self.by_hand.as_ref().map(|o| o.page) else {
            return;
        };
        let point = self.outline_point(page, x, y);
        let least = f64::from(Twip::from_px_f32(2.0, self.effective_dpi()).0);
        if let Some(outline) = &mut self.by_hand
            && let Some(point) = point
            // Points of a curve are clicked.
            && outline.what != Drawing::Curve
        {
            let last = outline.points.last().copied().unwrap_or(point);
            if (last.0 - point.0).hypot(last.1 - point.1) >= least {
                outline.points.push(point);
                outline.dragged = true;
            }
        }
    }

    pub(crate) fn release_outline(&mut self) {
        self.drag_mode = DragMode::None;
        let reach = self.closing_reach();
        let done = self
            .by_hand
            .as_ref()
            .is_some_and(|o| o.what == Drawing::Scribble || o.dragged && o.is_closed(reach));
        if done {
            self.finish_outline();
        }
    }

    /// Makes a shape of what was drawn. One point is nothing yet.
    pub(crate) fn finish_outline(&mut self) {
        self.drag_mode = DragMode::None;
        self.drawing = None;
        self.status_message = None;
        let Some(mut outline) = self.by_hand.take() else {
            return;
        };
        outline.points.dedup();
        if outline.points.len() < 2 {
            return;
        }
        let closed = outline.is_closed(self.closing_reach());
        let (shape, rect) = outline_shape(outline.what, &outline.points, closed);
        let Some((anchor, top)) = self.anchor_near(outline.page, rect.y) else {
            return;
        };
        let origin = self.layout.pages[outline.page].body_rect.x;
        let place = RectTwip::new(rect.x - origin, rect.y - top, rect.width, rect.height);
        let front = WrapMode::InFrontOfText;
        self.add_shape("Insert Shape", shape, Vec::new(), anchor, place, front);
    }

    /// The outline so far, with a line to the pointer. `corner` is that of the page in the window.
    pub(crate) fn outline_overlay(&self, page: usize, corner: (f32, f32)) -> Vec<DrawCommand> {
        let Some(outline) = self.by_hand.as_ref().filter(|o| o.page == page) else {
            return Vec::new();
        };
        let mut points = outline.points.clone();
        if outline.what != Drawing::Scribble {
            let dpi = self.effective_dpi();
            let twip = |px: f32| f64::from(Twip::from_px_f32(px, dpi).0);
            let (x, y) = (self.hover_pos.0 - corner.0, self.hover_pos.1 - corner.1);
            points.push((twip(x), twip(y)));
        }
        points.dedup();
        if points.len() < 2 {
            return Vec::new();
        }
        let (shape, rect) = outline_shape(outline.what, &points, false);
        shape_commands(&self.doc, &shape, rect)
    }
}
