//! Objects as things in space: turned, with depth and with bevelled edges.

use kata_model::Theme;
use kata_model::shape::{Effects, Solid, Tone};
use kata_primitives::{Color, RectTwip, Twip};

use crate::display::{DrawCommand, Paint, PathOp, PathStroke};
use crate::geometry::{Step, flatten};
use crate::objects::{EMU_PER_TWIP, to_op, to_ops, tone_color};

/// Right, up, and towards the one who looks.
type Point = [f64; 3];

/// Where the light comes from
const LIGHT: Point = [-0.45, 0.65, 0.61];
/// Pieces in each direction for what is seen in perspective
const PIECES: usize = 7;
const MOST_CORNERS: usize = 240;

/// Brings places on the page into space and back onto the page.
pub(crate) struct Space {
    middle: (f64, f64),
    /// Of the three angles
    trig: [(f64, f64); 3],
    /// How far away the eye is; without perspective there is none.
    eye: Option<f64>,
    /// Where the back is moved to for each step backwards
    slant: (f64, f64),
}

impl Space {
    fn new(solid: &Solid, [x, y, w, h]: [f64; 4]) -> Self {
        let view = f64::from(solid.view.min(150)).to_radians();
        let eye = (solid.view > 0).then(|| w.max(h).max(1.0) * 0.6 / (view / 2.0).tan());
        let name = solid.camera.to_lowercase();
        let side = |low: &str, high: &str| {
            let toward = if name.contains(low) { -1.0 } else { 1.0 };
            if name.contains(low) || name.contains(high) {
                toward * 0.5
            } else {
                0.0
            }
        };
        let slant = if name.contains("oblique") {
            (side("left", "right"), side("top", "bottom"))
        } else {
            (0.0, 0.0)
        };
        Self {
            middle: (x + w / 2.0, y + h / 2.0),
            trig: solid
                .turn
                .map(|t| (f64::from(t) / 60_000.0).to_radians().sin_cos()),
            eye,
            slant,
        }
    }

    fn turned(&self, [x, y, z]: Point) -> Point {
        let [(sa, ca), (sb, cb), (sc, cc)] = self.trig;
        let (x, z) = (x * ca - z * sa, x * sa + z * ca);
        let (y, z) = (y * cb - z * sb, y * sb + z * cb);
        [x * cc - y * sc, x * sc + y * cc, z]
    }

    /// The place on the page of a point that is `z` in front of the page before turning, and how
    /// near it is.
    fn place(&self, (x, y): (f64, f64), z: f64) -> ((f64, f64), f64) {
        let (mx, my) = self.middle;
        let [px, py, near] = self.turned([x - mx, my - y, z]);
        let share = self
            .eye
            .map_or(1.0, |eye| eye / (eye - near).max(eye * 0.05));
        let at = (
            mx + px * share - z * self.slant.0,
            my - py * share - z * self.slant.1,
        );
        (at, near)
    }

    fn on_page(&self, x: f64, y: f64) -> (f64, f64) {
        self.place((x, y), 0.0).0
    }

    /// Curves stay smooth, and long lines are bent where perspective needs it.
    fn steps(&self, steps: &[Step]) -> Vec<Step> {
        if self.eye.is_none() {
            return steps
                .iter()
                .map(|s| s.map(|x, y| self.on_page(x, y)))
                .collect();
        }
        let mut out = Vec::new();
        for line in flatten(steps, 4_000.0) {
            for (n, (x, y)) in line.iter().enumerate() {
                let (x, y) = self.on_page(*x, *y);
                out.push(if n == 0 {
                    Step::Move(x, y)
                } else {
                    Step::Line(x, y)
                });
            }
            if line.len() > 2 && line.first() == line.last() {
                out.push(Step::Close);
            }
        }
        out
    }

    /// The matrix that is right at three points: a corner and the ends of its two sides.
    fn matrix(&self, [x, y, w, h]: [f64; 4]) -> [i64; 6] {
        let (o, p, q) = (
            self.on_page(x, y),
            self.on_page(x + w, y),
            self.on_page(x, y + h),
        );
        // The fourth corner counts as much as the others.
        let r = self.on_page(x + w, y + h);
        let across = |p: f64, o: f64, r: f64, q: f64| f64::midpoint(p - o, r - q) / w.max(1.0);
        let down = |q: f64, o: f64, r: f64, p: f64| f64::midpoint(q - o, r - p) / h.max(1.0);
        let (a, b) = (across(p.0, o.0, r.0, q.0), across(p.1, o.1, r.1, q.1));
        let (c, d) = (down(q.0, o.0, r.0, p.0), down(q.1, o.1, r.1, p.1));
        let mid = |i: fn(&(f64, f64)) -> f64| [o, p, q, r].iter().map(i).sum::<f64>() / 4.0;
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        let e = mid(|p| p.0) - a * cx - c * cy;
        let f = mid(|p| p.1) - b * cx - d * cy;
        let part = |v: f64| (v * 1e6).round() as i64;
        [
            part(a),
            part(b),
            part(c),
            part(d),
            e.round() as i64,
            f.round() as i64,
        ]
    }

    /// Draws flat things in space. Paths are exact; pictures and letters are drawn in pieces if
    /// there is perspective.
    fn show(&self, area: [f64; 4], flat: &[DrawCommand], out: &mut Vec<DrawCommand>) {
        if self.eye.is_none() {
            self.show_pieces(area, flat, out);
            return;
        }
        let mut turns: Vec<([f64; 6], DrawCommand)> = Vec::new();
        let mut clips = 0_usize;
        let mut rest: Vec<DrawCommand> = Vec::new();
        for command in flat {
            match command {
                DrawCommand::PushTransform { frame, transform } if clips == 0 => {
                    self.show_rest(area, &turns, &mut rest, out);
                    let part = |v: Twip| f64::from(v.0) * EMU_PER_TWIP;
                    let (x, y) = (part(frame.x), part(frame.y));
                    let [a, b, c, d, e, f] =
                        transform.matrix(x, y, part(frame.width), part(frame.height));
                    let own = [a, b, c, d, e - a * x - c * y, f - b * x - d * y];
                    turns.push((own, command.clone()));
                }
                DrawCommand::PopTransform if clips == 0 => {
                    self.show_rest(area, &turns, &mut rest, out);
                    turns.pop();
                }
                DrawCommand::DrawPath {
                    path,
                    paint,
                    stroke,
                } if clips == 0 && !matches!(paint, Paint::Picture { .. }) => {
                    self.show_rest(area, &turns, &mut rest, out);
                    let turned = |x: f64, y: f64| {
                        turns.iter().rev().fold((x, y), |(x, y), (m, _)| {
                            (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
                        })
                    };
                    let steps: Vec<Step> = crate::soft::to_steps(path)
                        .iter()
                        .map(|s| s.map(turned))
                        .collect();
                    let place = |[x, y]: [i32; 2]| {
                        let (x, y) = turned(f64::from(x), f64::from(y));
                        let (x, y) = self.on_page(x, y);
                        [x, y].map(|v| v.round().clamp(-2e9, 2e9) as i32)
                    };
                    let paint = match paint.clone() {
                        Paint::Linear { from, to, stops } => Paint::Linear {
                            from: place(from),
                            to: place(to),
                            stops,
                        },
                        Paint::Radial {
                            center,
                            radius,
                            stops,
                        } => Paint::Radial {
                            center: place(center),
                            radius,
                            stops,
                        },
                        other => other,
                    };
                    out.push(DrawCommand::DrawPath {
                        path: to_ops(&self.steps(&steps)),
                        paint,
                        stroke: stroke.clone(),
                    });
                }
                other => {
                    match other {
                        DrawCommand::PushClip(_) | DrawCommand::PushClipPath(_) => clips += 1,
                        DrawCommand::PopClip => clips = clips.saturating_sub(1),
                        _ => {}
                    }
                    rest.push(other.clone());
                }
            }
        }
        self.show_rest(area, &turns, &mut rest, out);
    }

    fn show_rest(
        &self,
        area: [f64; 4],
        turns: &[([f64; 6], DrawCommand)],
        rest: &mut Vec<DrawCommand>,
        out: &mut Vec<DrawCommand>,
    ) {
        if rest.is_empty() {
            return;
        }
        let mut all: Vec<DrawCommand> = turns.iter().map(|t| t.1.clone()).collect();
        all.append(rest);
        all.extend(turns.iter().map(|_| DrawCommand::PopTransform));
        self.show_pieces(area, &all, out);
    }

    fn show_pieces(&self, area: [f64; 4], flat: &[DrawCommand], out: &mut Vec<DrawCommand>) {
        if flat.is_empty() {
            return;
        }
        if self.eye.is_none() {
            out.push(DrawCommand::PushMatrix(self.matrix(area)));
            out.extend_from_slice(flat);
            out.push(DrawCommand::PopTransform);
            return;
        }
        let [x, y, w, h] = area;
        let (dx, dy) = (w / PIECES as f64, h / PIECES as f64);
        for row in 0..PIECES {
            for column in 0..PIECES {
                let piece = [x + dx * column as f64, y + dy * row as f64, dx, dy];
                // Pieces go a little under their neighbours, so that no seam shows.
                let (mx, my) = (dx * 0.08, dy * 0.08);
                let twip = |v: f64| Twip((v / EMU_PER_TWIP).round() as i32);
                out.push(DrawCommand::PushMatrix(self.matrix(piece)));
                out.push(DrawCommand::PushClip(RectTwip::new(
                    twip(piece[0] - mx),
                    twip(piece[1] - my),
                    twip(dx + mx * 2.0),
                    twip(dy + my * 2.0),
                )));
                out.extend_from_slice(flat);
                out.push(DrawCommand::PopClip);
                out.push(DrawCommand::PopTransform);
            }
        }
    }
}

fn unit([x, y, z]: Point) -> Point {
    let length = (x * x + y * y + z * z).sqrt().max(1e-9);
    [x / length, y / length, z / length]
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// A colour in more or less light; `by` is from -1 to 1.
fn lit(color: Color, by: f64) -> Color {
    let part = |v: u8| {
        let v = f64::from(v);
        let new = if by > 0.0 {
            v + (255.0 - v) * by.min(1.0)
        } else {
            v * (1.0 + by.max(-1.0))
        };
        new.round() as u8
    };
    Color {
        r: part(color.r),
        g: part(color.g),
        b: part(color.b),
        a: color.a,
    }
}

fn inside(corners: &[Vec<(f64, f64)>], x: f64, y: f64) -> bool {
    let mut inside = false;
    for line in corners {
        for pair in line.windows(2) {
            let ((ax, ay), (bx, by)) = (pair[0], pair[1]);
            if (ay > y) != (by > y) && x < (bx - ax) * (y - ay) / (by - ay) + ax {
                inside = !inside;
            }
        }
    }
    inside
}

/// The outline as closed lines without points that are next to each other.
fn corners(steps: &[Step], size: f64) -> Vec<Vec<(f64, f64)>> {
    let mut coarse = size / 400.0;
    loop {
        let mut out = Vec::new();
        for line in flatten(steps, coarse) {
            let mut kept: Vec<(f64, f64)> = Vec::new();
            for p in line {
                let far = |q: &(f64, f64)| (q.0 - p.0).hypot(q.1 - p.1) > size / 2_000.0;
                if kept.last().is_none_or(far) {
                    kept.push(p);
                }
            }
            if kept.len() > 2 {
                if kept.first() != kept.last() {
                    kept.push(kept[0]);
                }
                out.push(kept);
            }
        }
        let count: usize = out.iter().map(Vec::len).sum();
        if count <= MOST_CORNERS || coarse > size {
            return out;
        }
        coarse *= 2.0;
    }
}

fn polygon(points: &[(f64, f64)], color: Color, seam: bool, out: &mut Vec<DrawCommand>) {
    let mut path: Vec<PathOp> = Vec::with_capacity(points.len() + 1);
    for (n, (x, y)) in points.iter().enumerate() {
        path.push(to_op(if n == 0 {
            Step::Move(*x, *y)
        } else {
            Step::Line(*x, *y)
        }));
    }
    path.push(PathOp::Close);
    out.push(DrawCommand::DrawPath {
        path: path.clone(),
        paint: Paint::Solid(color),
        stroke: None,
    });
    if seam {
        out.push(DrawCommand::DrawPath {
            path,
            paint: Paint::Solid(color),
            stroke: Some(PathStroke {
                width: 2_500,
                ..PathStroke::default()
            }),
        });
    }
}

/// The sides between the front and the back.
fn walls(
    space: &Space,
    lines: &[Vec<(f64, f64)>],
    depth: f64,
    color: Color,
    out: &mut Vec<DrawCommand>,
) {
    let mut all = Vec::new();
    for line in lines {
        for pair in line.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let middle = (f64::midpoint(a.0, b.0), f64::midpoint(a.1, b.1));
            let length = dx.hypot(dy).max(1e-6);
            let mut away = (dy / length, -dx / length);
            let step = length.min(depth) * 0.02 + 1.0;
            if inside(lines, middle.0 + away.0 * step, middle.1 + away.1 * step) {
                away = (-away.0, -away.1);
            }
            let normal = space.turned([away.0, -away.1, 0.0]);
            let near = space.place(middle, -depth / 2.0).1;
            let corners = [
                space.place(a, 0.0).0,
                space.place(b, 0.0).0,
                space.place(b, -depth).0,
                space.place(a, -depth).0,
            ];
            let light = dot(normal, unit(LIGHT));
            all.push((near, corners, lit(color, light * 0.4 - 0.22)));
        }
    }
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, corners, color) in all {
        polygon(&corners, color, color.a == 255, out);
    }
}

/// Light and shade on the edge of the front, inside the outline.
fn bevel(
    space: &Space,
    solid: &Solid,
    lines: &[Vec<(f64, f64)>],
    size: f64,
    out: &mut Vec<DrawCommand>,
) {
    let Some(bevel) = solid.bevel.as_ref().filter(|b| b.width.0 > 0) else {
        return;
    };
    let width = (bevel.width.0 as f64).min(size / 2.0);
    let height = bevel.height.0 as f64;
    let rings = 9;
    let flat = dot(space.turned([0.0, 0.0, 1.0]), unit(LIGHT));
    for line in lines {
        let count = line.len() - 1;
        let normal = |n: usize| {
            let (a, b) = (line[n % count], line[n % count + 1]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let length = dx.hypot(dy).max(1e-6);
            (-dy / length, dx / length)
        };
        // Which side of the line is inside
        let turn = {
            let hits = (0..count).filter(|n| {
                let (a, b, to) = (line[*n], line[n + 1], normal(*n));
                let step = size * 0.004 + 1.0;
                let (x, y) = (f64::midpoint(a.0, b.0), f64::midpoint(a.1, b.1));
                inside(lines, x + to.0 * step, y + to.1 * step)
            });
            if hits.count() * 2 >= count { 1.0 } else { -1.0 }
        };
        // How every corner goes inwards, and how far there is room
        let inward: Vec<((f64, f64), f64)> = (0..count)
            .map(|n| {
                let (a, b) = (normal(n + count - 1), normal(n));
                let (x, y) = (a.0 + b.0, a.1 + b.1);
                let square = (x * x + y * y).max(0.3);
                let to = (x * 2.0 / square * turn, y * 2.0 / square * turn);
                (to, room(lines, line[n], to, width))
            })
            .collect();
        for ring in 0..rings {
            let (from, to) = (
                f64::from(ring) / f64::from(rings),
                f64::from(ring + 1) / f64::from(rings),
            );
            let rise =
                (bevel.kind.height(to) - bevel.kind.height(from)) * height / (width * (to - from));
            for n in 0..count {
                let next = (n + 1) % count;
                let at = |n: usize, t: f64| {
                    let ((dx, dy), room) = inward[n];
                    let far = width.min(room) * t;
                    let (x, y) = line[n];
                    space.on_page(x + dx * far, y + dy * far)
                };
                let own = normal(n);
                let slope = unit([-own.0 * turn * rise, own.1 * turn * rise, 1.0]);
                let light = dot(space.turned(slope), unit(LIGHT)) - flat;
                let light = light.clamp(-1.0, 1.0);
                if light.abs() < 0.015 {
                    continue;
                }
                let color = if light > 0.0 {
                    Color::WHITE
                } else {
                    Color::BLACK
                };
                let color = Color {
                    a: (light.abs().powf(0.85) * 175.0) as u8,
                    ..color
                };
                let corners = [at(n, from), at(next, from), at(next, to), at(n, to)];
                polygon(&corners, color, false, out);
            }
        }
    }
}

/// How far a corner can go inwards before it meets one from the other side.
fn room(lines: &[Vec<(f64, f64)>], (x, y): (f64, f64), (dx, dy): (f64, f64), most: f64) -> f64 {
    let mut room = most * 2.0;
    for pair in lines.iter().flat_map(|l| l.windows(2)) {
        let ((ax, ay), (bx, by)) = (pair[0], pair[1]);
        let (ex, ey) = (bx - ax, by - ay);
        let cross = dx * ey - dy * ex;
        if cross.abs() < 1e-9 {
            continue;
        }
        let far = ((ax - x) * ey - (ay - y) * ex) / cross;
        let along = ((ax - x) * dy - (ay - y) * dx) / cross;
        // Not the lines that begin or end here
        if far > most * 0.02 && (-0.001..=1.001).contains(&along) {
            room = room.min(far);
        }
    }
    room / 2.0
}

/// What an object is made of.
pub(crate) struct Thing<'a> {
    /// Its place on the page in EMU, before it is turned
    pub frame: [f64; 4],
    /// Around it on the page, as it is turned on the page
    pub outline: &'a [Step],
    pub filled: bool,
    pub tone: Color,
    pub effects: &'a Effects,
    pub theme: &'a Theme,
}

impl Thing<'_> {
    /// The outline as it is seen, or `None` without anything of this kind.
    pub fn seen(&self) -> Option<(Space, Vec<Step>)> {
        let solid = self.effects.solid.as_ref().filter(|s| !s.is_flat())?;
        let space = Space::new(solid, self.frame);
        let steps = space.steps(self.outline);
        Some((space, steps))
    }

    /// Draws the sides, the front, and what is on its edge. `reach` is how far the front goes
    /// beyond the frame.
    pub fn emit(&self, space: &Space, front: &[DrawCommand], out: &mut Vec<DrawCommand>) {
        let Some(solid) = &self.effects.solid else {
            return;
        };
        let [x, y, w, h] = self.frame;
        let size = w.min(h).max(1.0);
        let lines = if self.filled {
            corners(self.outline, w.max(h).max(1.0))
        } else {
            Vec::new()
        };
        let depth = solid.depth.0 as f64;
        let color = |tone: &Option<Tone>, usual: Color| {
            tone.as_ref().map_or(usual, |t| tone_color(t, self.theme))
        };
        let contour = (solid.contour.0 > 0 && self.filled).then(|| PathStroke {
            width: solid.contour.0.clamp(1, 20_000_000) as i32 * 2,
            ..PathStroke::default()
        });
        let around = |z: f64, out: &mut Vec<DrawCommand>| {
            let Some(stroke) = contour.clone() else {
                return;
            };
            let mut path = Vec::new();
            for line in &lines {
                for (n, p) in line.iter().enumerate() {
                    let (x, y) = space.place(*p, z).0;
                    path.push(if n == 0 {
                        Step::Move(x, y)
                    } else {
                        Step::Line(x, y)
                    });
                }
                path.push(Step::Close);
            }
            out.push(DrawCommand::DrawPath {
                path: to_ops(&path),
                paint: Paint::Solid(color(&solid.contour_tone, lit(self.tone, -0.35))),
                stroke: Some(stroke),
            });
        };
        if depth > 0.0 {
            around(-depth, out);
            walls(
                space,
                &lines,
                depth,
                color(&solid.depth_tone, self.tone),
                out,
            );
        }
        around(0.0, out);
        // Lines and letters may go a little beyond the frame.
        let more = size * 0.08 + 40_000.0;
        let area = [x - more, y - more, w + more * 2.0, h + more * 2.0];
        space.show(area, front, out);
        bevel(space, solid, &lines, size, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn normal(camera: &str) -> Point {
        let mut solid = Solid::default();
        solid.look_from(camera);
        Space::new(&solid, [0.0, 0.0, 100.0, 100.0]).turned([0.0, 0.0, 1.0])
    }

    #[test]
    fn three_isometric_views_make_a_cube() {
        let [left, right, top] =
            ["isometricLeftDown", "isometricRightUp", "isometricTopUp"].map(normal);
        assert!(left[0] < -0.6 && right[0] > 0.6, "{left:?} {right:?}");
        assert!(top[0].abs() < 0.01 && top[1] > 0.8, "{top:?}");
        for (a, b) in [(left, right), (right, top), (left, top)] {
            assert!(dot(a, b).abs() < 0.01, "sides of a cube: {a:?} {b:?}");
        }
    }

    #[test]
    fn perspective_makes_the_far_side_shorter() {
        let mut solid = Solid::default();
        solid.look_from("perspectiveRelaxed");
        let space = Space::new(&solid, [0.0, 0.0, 1000.0, 1000.0]);
        let width = |y: f64| space.on_page(1000.0, y).0 - space.on_page(0.0, y).0;
        assert!(width(0.0) < width(1000.0) * 0.8);
        // In front without any turn, everything stays where it is.
        solid.look_from("perspectiveFront");
        let space = Space::new(&solid, [0.0, 0.0, 1000.0, 1000.0]);
        let (x, y) = space.on_page(10.0, 900.0);
        assert!((x - 10.0).abs() < 1e-6 && (y - 900.0).abs() < 1e-6);
    }
}
