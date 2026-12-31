//! Pure geometry behind selecting, moving, resizing and rotating pictures and text boxes.
//!
//! Everything here is computed from the state at the start of a drag, never accumulated from one
//! pointer event to the next, so a drag cannot drift and returning to the start restores it exactly.

use kata_model::ObjectTransform;
use kata_primitives::{NodeId, RectTwip, Twip};

/// Identifies a picture or text box in the document.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ObjectRef {
    Float(u32),
    /// Inline picture occupying logical offset `offset` of `para`.
    Inline {
        para: NodeId,
        offset: usize,
    },
    /// Objects that are grouped.
    Group(u32),
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ResizeHandle {
    NorthWest,
    North,
    NorthEast,
    West,
    East,
    SouthWest,
    South,
    SouthEast,
}

impl ResizeHandle {
    pub const ALL: [Self; 8] = [
        Self::NorthWest,
        Self::North,
        Self::NorthEast,
        Self::West,
        Self::East,
        Self::SouthWest,
        Self::South,
        Self::SouthEast,
    ];

    /// Direction from the centre in the object's own (unrotated) space.
    pub fn direction(self) -> (f64, f64) {
        match self {
            Self::NorthWest => (-1.0, -1.0),
            Self::North => (0.0, -1.0),
            Self::NorthEast => (1.0, -1.0),
            Self::West => (-1.0, 0.0),
            Self::East => (1.0, 0.0),
            Self::SouthWest => (-1.0, 1.0),
            Self::South => (0.0, 1.0),
            Self::SouthEast => (1.0, 1.0),
        }
    }

    pub fn is_corner(self) -> bool {
        let (x, y) = self.direction();
        x != 0.0 && y != 0.0
    }

    /// Screen direction the handle pulls in, in eighths of a turn (`0` = right, `2` = down),
    /// folded to `0..4` because opposite directions share a cursor.
    pub fn cursor_octant(self, degrees: f64) -> u8 {
        let (x, y) = self.direction();
        let angle = y.atan2(x).to_degrees() + degrees;
        ((angle / 45.0).round() as i64).rem_euclid(4) as u8
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DragKind {
    Move,
    Resize(ResizeHandle),
    Rotate,
    /// Moves an edge of the visible part of a picture.
    Crop(ResizeHandle),
}

/// The editable geometry of an object. `x`/`y` are the float offsets and stay zero for inline ones.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ObjectState {
    pub x: Twip,
    pub y: Twip,
    pub width: Twip,
    pub height: Twip,
    pub transform: ObjectTransform,
}

/// Smallest and largest side reachable by editing (0.05 in and Word's 22 in).
pub const MIN_SIDE: i32 = 72;
pub const MAX_SIDE: i32 = 22 * Twip::PER_INCH;

fn clamp_side(v: f64) -> f64 {
    v.clamp(f64::from(MIN_SIDE), f64::from(MAX_SIDE))
}

impl ObjectState {
    /// Scales both sides by `factor`, keeping the proportions even at the size limits.
    #[must_use]
    pub fn scaled(self, factor: f64) -> Self {
        let (w, h) = (f64::from(self.width.0), f64::from(self.height.0));
        let longest = w.max(h).max(1.0);
        let factor = factor.clamp(f64::from(MIN_SIDE) / longest, f64::from(MAX_SIDE) / longest);
        Self {
            width: Twip(((w * factor).round() as i32).max(1)),
            height: Twip(((h * factor).round() as i32).max(1)),
            ..self
        }
    }

    /// Result of dragging `handle` by (`dx`, `dy`) twips on the page.
    ///
    /// The opposite side stays where it is, or the centre when `from_center` is set.
    #[must_use]
    pub fn resized(
        self,
        handle: ResizeHandle,
        dx: f64,
        dy: f64,
        keep_ratio: bool,
        from_center: bool,
    ) -> Self {
        let (sin, cos) = self.transform.degrees().to_radians().sin_cos();
        let (local_x, local_y) = (dx * cos + dy * sin, -dx * sin + dy * cos);
        let (hx, hy) = handle.direction();
        let reach = if from_center { 2.0 } else { 1.0 };
        let (w0, h0) = (f64::from(self.width.0), f64::from(self.height.0));

        let mut next = if keep_ratio && handle.is_corner() {
            let along = hx * local_x * w0 + hy * local_y * h0;
            self.scaled(1.0 + reach * along / (w0 * w0 + h0 * h0).max(1.0))
        } else {
            let side = |start: f64, dir: f64, delta: f64| {
                if dir == 0.0 {
                    start
                } else {
                    clamp_side(start + dir * delta * reach)
                }
            };
            Self {
                width: Twip(side(w0, hx, local_x).round() as i32),
                height: Twip(side(h0, hy, local_y).round() as i32),
                ..self
            }
        };

        let (dw, dh) = (f64::from(next.width.0) - w0, f64::from(next.height.0) - h0);
        let (cx, cy) = if from_center {
            (0.0, 0.0)
        } else {
            let (sx, sy) = (hx * dw * 0.5, hy * dh * 0.5);
            (sx * cos - sy * sin, sx * sin + sy * cos)
        };
        next.x = Twip((f64::from(self.x.0) + cx - dw * 0.5).round() as i32);
        next.y = Twip((f64::from(self.y.0) + cy - dh * 0.5).round() as i32);
        next
    }

    /// Turns by `delta` degrees, landing on multiples of 15 when `snap` is set.
    #[must_use]
    pub fn rotated(self, delta: f64, snap: bool) -> Self {
        let mut degrees = self.transform.degrees() + delta;
        if snap {
            degrees = (degrees / 15.0).round() * 15.0;
        }
        Self {
            transform: self.transform.with_degrees(degrees),
            ..self
        }
    }
}

/// The frame around objects, as seen on the page.
pub fn bounds_of(states: impl IntoIterator<Item = ObjectState>) -> Option<ObjectState> {
    let frame = |s: ObjectState| {
        let rect = RectTwip::new(s.x, s.y, s.width, s.height);
        s.transform.bounding_rect(rect)
    };
    let all = states.into_iter().map(frame).reduce(RectTwip::union)?;
    Some(ObjectState {
        x: all.x,
        y: all.y,
        width: all.width,
        height: all.height,
        transform: ObjectTransform::default(),
    })
}

/// Where a member of a group is after the whole group went from one frame to another.
#[must_use]
pub fn follow_group(member: ObjectState, from: ObjectState, to: ObjectState) -> ObjectState {
    if from == to {
        return member;
    }
    let middle = |s: ObjectState| {
        let half = |at: Twip, side: Twip| f64::from(at.0) + f64::from(side.0) / 2.0;
        (half(s.x, s.width), half(s.y, s.height))
    };
    let ratio = |a: Twip, b: Twip| f64::from(a.0) / f64::from(b.0.max(1));
    let (sx, sy) = (ratio(to.width, from.width), ratio(to.height, from.height));
    let ((fx, fy), (tx, ty), (mx, my)) = (middle(from), middle(to), middle(member));
    let (mut dx, mut dy) = ((mx - fx) * sx, (my - fy) * sy);
    let mut transform = member.transform;
    if to.transform.flip_h {
        dx = -dx;
        transform.flip_h = !transform.flip_h;
        transform = transform.with_rotation(-i64::from(transform.rotation));
    }
    if to.transform.flip_v {
        dy = -dy;
        transform.flip_v = !transform.flip_v;
        transform = transform.with_rotation(-i64::from(transform.rotation));
    }
    let degrees = to.transform.degrees();
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (cx, cy) = (tx + dx * cos - dy * sin, ty + dx * sin + dy * cos);
    // Something lying on its side gets wider when the group gets higher.
    let on_side = (member.transform.degrees().rem_euclid(180.0) - 90.0).abs() < 45.0;
    let (sw, sh) = if on_side { (sy, sx) } else { (sx, sy) };
    let side = |v: Twip, scale: f64| f64::from(v.0) * scale;
    let (w, h) = (side(member.width, sw), side(member.height, sh));
    ObjectState {
        x: Twip((cx - w / 2.0).round() as i32),
        y: Twip((cy - h / 2.0).round() as i32),
        width: Twip((w.round() as i32).max(1)),
        height: Twip((h.round() as i32).max(1)),
        transform: transform.with_degrees(transform.degrees() + degrees),
    }
}

/// An object's frame in window pixels.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ScreenFrame {
    pub object: ObjectRef,
    pub cx: f32,
    pub cy: f32,
    pub w: f32,
    pub h: f32,
    pub degrees: f64,
    /// `x`, `y`, `w`, `h` of the page the object is on.
    pub page: [f32; 4],
}

impl ScreenFrame {
    /// Distance between the picture edge and its rotation handle.
    pub const ROTATE_ARM: f32 = 26.0;

    pub fn new(
        object: ObjectRef,
        rect: RectTwip,
        transform: ObjectTransform,
        page: [f32; 4],
        dpi: f32,
    ) -> Self {
        let (w, h) = (rect.width.to_px_f32(dpi), rect.height.to_px_f32(dpi));
        Self {
            object,
            cx: page[0] + rect.x.to_px_f32(dpi) + w * 0.5,
            cy: page[1] + rect.y.to_px_f32(dpi) + h * 0.5,
            w,
            h,
            degrees: transform.degrees(),
            page,
        }
    }

    /// Maps an offset from the centre in the object's own space to window pixels.
    pub fn to_window(&self, u: f32, v: f32) -> (f32, f32) {
        let (sin, cos) = (self.degrees as f32).to_radians().sin_cos();
        (self.cx + u * cos - v * sin, self.cy + u * sin + v * cos)
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        let (sin, cos) = (self.degrees as f32).to_radians().sin_cos();
        let (dx, dy) = (x - self.cx, y - self.cy);
        // Slivers stay clickable.
        let (hw, hh) = (self.w.max(8.0) * 0.5, self.h.max(8.0) * 0.5);
        (dx * cos + dy * sin).abs() <= hw && (-dx * sin + dy * cos).abs() <= hh
    }

    pub fn corners(&self) -> [(f32, f32); 4] {
        let (hw, hh) = (self.w * 0.5, self.h * 0.5);
        [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)].map(|(u, v)| self.to_window(u, v))
    }

    /// Axis-aligned bounds: `x`, `y`, `w`, `h`.
    pub fn bounds(&self) -> [f32; 4] {
        let pts = self.corners();
        let min = |f: fn(&(f32, f32)) -> f32| pts.iter().map(f).fold(f32::MAX, f32::min);
        let max = |f: fn(&(f32, f32)) -> f32| pts.iter().map(f).fold(f32::MIN, f32::max);
        let (x0, y0) = (min(|p| p.0), min(|p| p.1));
        [x0, y0, max(|p| p.0) - x0, max(|p| p.1) - y0]
    }

    /// Handles to offer. Side handles would cover a small picture entirely, so they are dropped.
    pub fn handles(&self) -> impl Iterator<Item = (ResizeHandle, (f32, f32))> + '_ {
        ResizeHandle::ALL.into_iter().filter_map(|handle| {
            let (hx, hy) = handle.direction();
            let hidden = (hx == 0.0 && self.w < 30.0) || (hy == 0.0 && self.h < 30.0);
            let pos = self.to_window(hx as f32 * self.w * 0.5, hy as f32 * self.h * 0.5);
            (!hidden).then_some((handle, pos))
        })
    }

    /// Rotation handle and the edge point its arm starts from. Uses the far side of the picture
    /// when the usual spot would be hidden above `visible_top`.
    pub fn rotate_handle(&self, visible_top: f32) -> ((f32, f32), (f32, f32)) {
        let at = |side: f32| {
            let edge = self.h * 0.5;
            (
                self.to_window(0.0, side * (edge + Self::ROTATE_ARM)),
                self.to_window(0.0, side * edge),
            )
        };
        let above = at(-1.0);
        if above.0.1 < visible_top + 8.0 {
            at(1.0)
        } else {
            above
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ObjectDrag {
    pub kind: DragKind,
    pub start: (f32, f32),
    pub frame: ScreenFrame,
    pub origin: ObjectState,
    /// Set once the pointer has really moved, so that a plain click never edits.
    pub active: bool,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DragModifiers {
    pub shift: bool,
    pub ctrl: bool,
}

impl ObjectDrag {
    const THRESHOLD_PX: f32 = 3.0;

    pub fn passes_threshold(&self, x: f32, y: f32) -> bool {
        let (dx, dy) = (x - self.start.0, y - self.start.1);
        self.active || dx.hypot(dy) >= Self::THRESHOLD_PX
    }

    /// State for the pointer at (`x`, `y`). `keep_ratio` is the object's own aspect lock.
    pub fn state_at(
        &self,
        x: f32,
        y: f32,
        mods: DragModifiers,
        keep_ratio: bool,
        dpi: f32,
    ) -> ObjectState {
        let (dx, dy) = (x - self.start.0, y - self.start.1);
        let twips = |px: f32| f64::from(px) * f64::from(Twip::PER_INCH) / f64::from(dpi.max(1.0));
        match self.kind {
            DragKind::Move => {
                let [bx, by, bw, bh] = self.frame.bounds();
                let [px, py, pw, ph] = self.frame.page;
                // Shift keeps the move on one axis, as in Word.
                let (dx, dy) = match (mods.shift, dx.abs() >= dy.abs()) {
                    (false, _) => (dx, dy),
                    (true, true) => (dx, 0.0),
                    (true, false) => (0.0, dy),
                };
                // `min` before `max`: an object larger than the page stays at the page origin.
                let dx = dx.min(px + pw - bx - bw).max(px - bx);
                let dy = dy.min(py + ph - by - bh).max(py - by);
                ObjectState {
                    x: Twip(self.origin.x.0 + twips(dx).round() as i32),
                    y: Twip(self.origin.y.0 + twips(dy).round() as i32),
                    ..self.origin
                }
            }
            DragKind::Crop(handle) => {
                self.origin
                    .resized(handle, twips(dx), twips(dy), false, false)
            }
            DragKind::Resize(handle) => self.origin.resized(
                handle,
                twips(dx),
                twips(dy),
                keep_ratio || mods.shift,
                mods.ctrl,
            ),
            DragKind::Rotate => {
                let angle = |px: f32, py: f32| {
                    f64::from(py - self.frame.cy)
                        .atan2(f64::from(px - self.frame.cx))
                        .to_degrees()
                };
                self.origin
                    .rotated(angle(x, y) - angle(self.start.0, self.start.1), mods.shift)
            }
        }
    }
}

/// Parses a length such as `3.5`, `3,5 in`, `9cm`, `90 mm`, `72pt` or `200px` (inches by default).
pub fn parse_length(text: &str) -> Option<Twip> {
    let value = read_length(text).filter(|v| *v > 0.0)?;
    Some(Twip(clamp_side(value).round() as i32))
}

/// Reads a length in twips such as `0 pt` or `2.5 cm`; a number alone means inches.
pub(crate) fn read_length(text: &str) -> Option<f64> {
    let text = text.trim().to_lowercase().replace(',', ".");
    let split = text
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+')))
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let per_unit = match unit.trim() {
        "" | "\"" | "in" | "inch" | "inches" => 1440.0,
        "cm" => 1440.0 / 2.54,
        "mm" => 1440.0 / 25.4,
        "pt" => 20.0,
        "px" => 15.0,
        _ => return None,
    };
    let value = number.trim().parse::<f64>().ok()? * per_unit;
    value.is_finite().then_some(value)
}

/// Parses an angle such as `45`, `-90` or `12,5°`.
pub fn parse_degrees(text: &str) -> Option<f64> {
    text.trim()
        .trim_end_matches('°')
        .trim_end()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}

pub fn format_inches(v: Twip) -> String {
    format!("{:.2}\"", f64::from(v.0) / f64::from(Twip::PER_INCH))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(w: i32, h: i32, degrees: f64) -> ObjectState {
        ObjectState {
            x: Twip(1000),
            y: Twip(2000),
            width: Twip(w),
            height: Twip(h),
            transform: ObjectTransform::default().with_degrees(degrees),
        }
    }

    /// Page position of the point at (`hx`, `hy`) on the frame, in twips.
    fn point(s: ObjectState, hx: f64, hy: f64) -> (f64, f64) {
        let (sin, cos) = s.transform.degrees().to_radians().sin_cos();
        let (hw, hh) = (f64::from(s.width.0) / 2.0, f64::from(s.height.0) / 2.0);
        let (u, v) = (hx * hw, hy * hh);
        (
            f64::from(s.x.0) + hw + u * cos - v * sin,
            f64::from(s.y.0) + hh + u * sin + v * cos,
        )
    }

    #[test]
    fn opposite_side_stays_put_at_any_angle() {
        for degrees in [0.0, 30.0, 90.0, 135.0, 270.0, 333.0] {
            for handle in ResizeHandle::ALL {
                for keep_ratio in [false, true] {
                    let start = state(2880, 1440, degrees);
                    let end = start.resized(handle, 311.0, -207.0, keep_ratio, false);
                    let (hx, hy) = handle.direction();
                    let (a, b) = (point(start, -hx, -hy), point(end, -hx, -hy));
                    assert!(
                        (a.0 - b.0).abs() <= 1.5 && (a.1 - b.1).abs() <= 1.5,
                        "{handle:?} at {degrees}: {a:?} -> {b:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn free_resize_follows_the_pointer_on_a_turned_object() {
        // Turned 90 degrees clockwise, the right-hand handle points down the page.
        let end = state(2880, 1440, 90.0).resized(ResizeHandle::East, 0.0, 500.0, false, false);
        assert_eq!((end.width, end.height), (Twip(3380), Twip(1440)));
    }

    #[test]
    fn corners_keep_proportions_even_at_the_limits() {
        for (dx, dy) in [(700.0, 100.0), (-99_999.0, -99_999.0), (1e6, 1e6)] {
            let end = state(2880, 1440, 20.0).resized(ResizeHandle::SouthEast, dx, dy, true, false);
            let ratio = f64::from(end.width.0) / f64::from(end.height.0);
            assert!((ratio - 2.0).abs() < 0.03, "ratio {ratio}");
            assert!(end.width.0 >= MIN_SIDE && end.width.0 <= MAX_SIDE);
        }
        // Extreme strips must neither panic nor collapse to nothing.
        let strip = state(20_000, 2, 0.0).scaled(0.0);
        assert!(strip.height.0 >= 1);
    }

    #[test]
    fn centre_resize_keeps_the_centre() {
        let start = state(2880, 1440, 40.0);
        let end = start.resized(ResizeHandle::NorthEast, 300.0, -120.0, false, true);
        let (a, b) = (point(start, 0.0, 0.0), point(end, 0.0, 0.0));
        assert!((a.0 - b.0).abs() <= 1.0 && (a.1 - b.1).abs() <= 1.0);
    }

    #[test]
    fn rotation_snaps_and_wraps() {
        assert_eq!(
            state(10, 10, 350.0)
                .rotated(20.0, false)
                .transform
                .degrees(),
            10.0
        );
        assert_eq!(
            state(10, 10, 0.0).rotated(-38.0, true).transform.degrees(),
            315.0
        );
    }

    #[test]
    fn typed_values() {
        assert_eq!(parse_length("2"), Some(Twip(2880)));
        assert_eq!(parse_length(" 2,5 in "), Some(Twip(3600)));
        assert_eq!(parse_length("2.54cm"), Some(Twip(1440)));
        assert_eq!(parse_length("72 pt"), Some(Twip(1440)));
        assert_eq!(parse_length("9999"), Some(Twip(MAX_SIDE)));
        for bad in ["", "0", "-3", "abc", "3 miles", "1e999", "."] {
            assert_eq!(parse_length(bad), None, "{bad}");
        }
        assert_eq!(parse_degrees("-90°"), Some(-90.0));
        assert_eq!(parse_degrees("12,5"), Some(12.5));
        assert_eq!(parse_degrees("inf"), None);
    }

    #[test]
    fn hit_area_follows_rotation() {
        let frame = ScreenFrame {
            object: ObjectRef::Float(1),
            cx: 100.0,
            cy: 100.0,
            w: 100.0,
            h: 20.0,
            degrees: 90.0,
            page: [0.0, 0.0, 800.0, 1000.0],
        };
        assert!(frame.contains(100.0, 140.0));
        assert!(!frame.contains(140.0, 100.0));
        assert_eq!(ResizeHandle::East.cursor_octant(0.0), 0);
        assert_eq!(ResizeHandle::East.cursor_octant(90.0), 2);
        assert_eq!(ResizeHandle::SouthEast.cursor_octant(0.0), 1);
    }
}
