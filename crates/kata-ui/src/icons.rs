//! Icons that can be inserted. They are shapes, so they can be recoloured and stay sharp.
//!
//! Each is written on a grid of 24 by 24: `R` rectangle (x y w h), `U` the same with round corners
//! (and a radius), `O` circle (x y r), `E` ellipse (x y rx ry), `A` ring (x y r width), `S` thick
//! line (x y x y width), `P` thick line through points with round corners (width x y x y …), `G`
//! gear and `T` star (x y radius radius points), `M … L … C … Z` any outline. Small first letters
//! cut a hole.

use std::sync::LazyLock;

use kata_model::ThemeColorSlot;
use kata_model::shape::{CustomGeometry, CustomPath, Fill, Geometry, PathStep, Shape, Tone};

pub(crate) struct Icon {
    pub name: &'static str,
    path: &'static str,
}

/// The name of a group and its icons.
type Group = (&'static str, Vec<Icon>);

/// In the file, `#` heads a group, and a line holds the name and the outlines of an icon.
static GROUPS: LazyLock<Vec<Group>> = LazyLock::new(|| {
    let mut groups: Vec<Group> = Vec::new();
    for line in include_str!("icons.txt").lines() {
        if let Some(title) = line.strip_prefix("# ") {
            groups.push((title, Vec::new()));
        } else if let Some((name, path)) = line.split_once(" | ")
            && let Some((_, icons)) = groups.last_mut()
        {
            icons.push(Icon { name, path });
        }
    }
    groups
});

pub(crate) fn groups() -> &'static [Group] {
    &GROUPS
}

pub(crate) fn find(name: &str) -> Option<&'static Icon> {
    let mut all = GROUPS.iter().flat_map(|(_, icons)| icons);
    all.find(|icon| icon.name == name)
}

type Point = [f64; 2];

/// An outline: where it starts, and lines (one point) or curves (three points).
struct Contour {
    start: Point,
    parts: Vec<Vec<Point>>,
}

impl Contour {
    fn polygon(points: &[Point]) -> Self {
        Self {
            start: points[0],
            parts: points[1..].iter().map(|p| vec![*p]).collect(),
        }
    }

    fn area(&self) -> f64 {
        let mut points = vec![self.start];
        points.extend(self.parts.iter().flatten());
        let next = points.iter().cycle().skip(1);
        points
            .iter()
            .zip(next)
            .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
            .sum()
    }

    fn reversed(self) -> Self {
        let mut points = vec![self.start];
        let sizes: Vec<usize> = self.parts.iter().map(Vec::len).collect();
        points.extend(self.parts.into_iter().flatten());
        points.reverse();
        let mut rest = points[1..].iter().copied();
        let parts = sizes.iter().rev();
        Self {
            start: points[0],
            parts: parts.map(|n| rest.by_ref().take(*n).collect()).collect(),
        }
    }

    /// Holes run the other way round than what they are cut out of.
    fn turned(self, hole: bool) -> Self {
        if (self.area() > 0.0) == hole {
            self.reversed()
        } else {
            self
        }
    }
}

fn circle(center: Point, r: f64) -> Contour {
    ellipse(center, [r, r])
}

fn ellipse([x, y]: Point, [rx, ry]: Point) -> Contour {
    let (kx, ky) = (rx * 0.5523, ry * 0.5523);
    Contour {
        start: [x + rx, y],
        parts: vec![
            vec![[x + rx, y + ky], [x + kx, y + ry], [x, y + ry]],
            vec![[x - kx, y + ry], [x - rx, y + ky], [x - rx, y]],
            vec![[x - rx, y - ky], [x - kx, y - ry], [x, y - ry]],
            vec![[x + kx, y - ry], [x + rx, y - ky], [x + rx, y]],
        ],
    }
}

/// A straight line of some width.
fn bar([x0, y0]: Point, [x1, y1]: Point, width: f64) -> Contour {
    let (dx, dy) = (x1 - x0, y1 - y0);
    let half = width / 2.0 / dx.hypot(dy).max(0.001);
    let (nx, ny) = (-dy * half, dx * half);
    Contour::polygon(&[
        [x0 + nx, y0 + ny],
        [x1 + nx, y1 + ny],
        [x1 - nx, y1 - ny],
        [x0 - nx, y0 - ny],
    ])
}

fn round_rect(x: f64, y: f64, w: f64, h: f64, r: f64) -> Contour {
    let k = r * 0.4477;
    let (right, bottom) = (x + w, y + h);
    Contour {
        start: [x + r, y],
        parts: vec![
            vec![[right - r, y]],
            vec![[right - k, y], [right, y + k], [right, y + r]],
            vec![[right, bottom - r]],
            vec![
                [right, bottom - k],
                [right - k, bottom],
                [right - r, bottom],
            ],
            vec![[x + r, bottom]],
            vec![[x + k, bottom], [x, bottom - k], [x, bottom - r]],
            vec![[x, y + r]],
            vec![[x, y + k], [x + k, y], [x + r, y]],
        ],
    }
}

/// The outline of a thick line through points, with pointed corners.
fn band(points: &[Point], width: f64) -> Contour {
    let side = |points: &[Point]| {
        let normal = |a: Point, b: Point| {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let long = dx.hypot(dy).max(0.001);
            [-dy / long, dx / long]
        };
        let last = points.len() - 1;
        let place = |n: usize| {
            let before = normal(points[n.max(1) - 1], points[n.max(1)]);
            let after = normal(points[n.min(last - 1)], points[n.min(last - 1) + 1]);
            let sum = [before[0] + after[0], before[1] + after[1]];
            let share = (sum[0] * after[0] + sum[1] * after[1]).max(0.3);
            let far = width / 2.0 / share;
            [points[n][0] + sum[0] * far, points[n][1] + sum[1] * far]
        };
        (0..=last).map(place).collect::<Vec<Point>>()
    };
    let mut outline = side(points);
    let back: Vec<Point> = points.iter().rev().copied().collect();
    outline.extend(side(&back));
    Contour::polygon(&outline)
}

/// `corners` points for each tooth, at these radii and shares of its width.
fn teeth(center: Point, count: f64, corners: &[(f64, f64)]) -> Contour {
    let mut points = Vec::new();
    for tooth in 0..count as usize {
        for (radius, at) in corners {
            let turn = (tooth as f64 + at) / count * std::f64::consts::TAU;
            points.push([
                center[0] + radius * turn.sin(),
                center[1] - radius * turn.cos(),
            ]);
        }
    }
    Contour::polygon(&points)
}

fn contours(path: &str) -> Vec<Contour> {
    let mut out: Vec<Contour> = Vec::new();
    let mut words = path.split_whitespace().peekable();
    let mut hole = false;
    while let Some(word) = words.next() {
        let mut v = Vec::new();
        while let Some(number) = words.peek().and_then(|w| w.parse::<f64>().ok()) {
            v.push(number);
            words.next();
        }
        if !matches!(word, "L" | "C" | "Z") {
            hole = word.chars().all(char::is_lowercase);
        }
        let new = match (word.to_ascii_uppercase().as_str(), &v[..]) {
            ("R", &[x, y, w, h]) => {
                Contour::polygon(&[[x, y], [x + w, y], [x + w, y + h], [x, y + h]])
            }
            ("U", &[x, y, w, h, r]) => round_rect(x, y, w, h, r),
            ("O", &[x, y, r]) => circle([x, y], r),
            ("E", &[x, y, rx, ry]) => ellipse([x, y], [rx, ry]),
            ("A", &[x, y, r, width]) => {
                out.push(circle([x, y], r).turned(hole));
                out.push(circle([x, y], r - width).turned(!hole));
                continue;
            }
            ("S", &[x0, y0, x1, y1, width]) => bar([x0, y0], [x1, y1], width),
            ("P", &[width, ref points @ ..]) => {
                let points = points.as_chunks::<2>().0;
                if hole {
                    // Holes must not lie on each other, so this is one outline.
                    out.push(band(points, width).turned(hole));
                    continue;
                }
                for pair in points.windows(2) {
                    out.push(bar(pair[0], pair[1], width).turned(hole));
                }
                let round = points.iter().map(|p| circle(*p, width / 2.0).turned(hole));
                out.extend(round);
                continue;
            }
            ("G", &[x, y, outer, inner, count]) => {
                let tooth = [(outer, -0.18), (outer, 0.18), (inner, 0.3), (inner, 0.7)];
                teeth([x, y], count, &tooth)
            }
            ("T", &[x, y, outer, inner, count]) => {
                teeth([x, y], count, &[(outer, 0.0), (inner, 0.5)])
            }
            ("M", &[x, y]) => Contour {
                start: [x, y],
                parts: Vec::new(),
            },
            ("L" | "C", points) => {
                if let Some(last) = out.last_mut() {
                    let points = points.as_chunks::<2>().0;
                    last.parts.push(points.to_vec());
                }
                continue;
            }
            // The direction is known when the outline is complete.
            ("Z", _) => {
                if let Some(last) = out.pop() {
                    out.push(last.turned(hole));
                }
                continue;
            }
            _ => continue,
        };
        out.push(new.turned(hole));
    }
    out
}

/// The icon as a shape in the main colour of the theme.
pub(crate) fn shape(icon: &Icon) -> Shape {
    const GRID: f64 = 1000.0;
    let text = |p: &Point| p.map(|v| format!("{:.0}", v * GRID));
    let mut steps = Vec::new();
    for contour in contours(icon.path) {
        steps.push(PathStep::Move(text(&contour.start)));
        for part in &contour.parts {
            if let [a, b, c] = &part[..] {
                let ([ax, ay], [bx, by], [cx, cy]) = (text(a), text(b), text(c));
                steps.push(PathStep::Cubic([ax, ay, bx, by, cx, cy]));
            } else {
                steps.extend(part.iter().map(|p| PathStep::Line(text(p))));
            }
        }
        steps.push(PathStep::Close);
    }
    let side = (24.0 * GRID) as i64;
    let path = CustomPath {
        width: side,
        height: side,
        filled: true,
        stroked: true,
        steps,
    };
    Shape {
        geometry: Geometry::Custom(Box::new(CustomGeometry {
            paths: vec![path],
            ..CustomGeometry::default()
        })),
        fill: Fill::Solid(Tone::theme(ThemeColorSlot::Accent1)),
        line: None,
        alt: format!("{} icon", icon.name),
        ..Shape::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_can_be_drawn_and_stays_on_its_grid() {
        for icon in GROUPS.iter().flat_map(|(_, icons)| icons) {
            let contours = contours(icon.path);
            assert!(!contours.is_empty(), "{}", icon.name);
            for contour in &contours {
                assert!(contour.parts.len() > 1, "{}: too few points", icon.name);
                let points = contour.parts.iter().flatten();
                for [x, y] in points.chain([&contour.start]) {
                    let fits = (-1.0..=25.0).contains(x) && (-1.0..=25.0).contains(y);
                    assert!(fits, "{}: {x} {y}", icon.name);
                }
            }
        }
    }

    #[test]
    fn holes_run_the_other_way_round() {
        let ring = contours("O 12 12 10 o 12 12 5");
        assert!(ring[0].area() * ring[1].area() < 0.0);
        let cut = contours("M 0 0 L 10 0 L 10 10 L 0 10 Z m 2 2 L 8 2 L 8 8 L 2 8 Z");
        assert!(cut[0].area() * cut[1].area() < 0.0);
        let lines = contours("S 0 0 10 10 2 S 10 10 0 0 2 O 5 5 3");
        assert!(lines.iter().all(|c| c.area() * lines[0].area() > 0.0));
    }
}
