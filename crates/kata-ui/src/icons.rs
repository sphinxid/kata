//! Icons that can be inserted. They are shapes, so they can be recoloured and stay sharp.
//!
//! Each is written on a grid of 24 by 24: `R` rectangle (x y w h), `U` the same with round corners
//! (and a radius), `O` circle (x y r), `S` thick line (x y x y width), `G` gear and `T` star
//! (x y radius radius points), `M … L … C … Z` any outline. Small first letters cut a hole.

use kata_model::ThemeColorSlot;
use kata_model::shape::{CustomGeometry, CustomPath, Fill, Geometry, PathStep, Shape, Tone};

pub(crate) struct Icon {
    pub name: &'static str,
    path: &'static str,
}

const fn icon(name: &'static str, path: &'static str) -> Icon {
    Icon { name, path }
}

pub(crate) const GROUPS: [(&str, &[Icon]); 6] = [
    (
        "Signs",
        &[
            icon(
                "Check Mark",
                "S 3.5 12.5 9.8 18.8 3.2 S 8.2 18.8 20.5 5.5 3.2",
            ),
            icon("Cross Mark", "S 5 5 19 19 3.2 S 19 5 5 19 3.2"),
            icon(
                "Plus Sign in Circle",
                "O 12 12 10 m 10.6 6 L 13.4 6 L 13.4 10.6 L 18 10.6 L 18 13.4 L 13.4 13.4 L 13.4 18 L 10.6 18 L 10.6 13.4 L 6 13.4 L 6 10.6 L 10.6 10.6 Z",
            ),
            icon("Information", "O 12 12 10 o 12 7.2 1.6 r 10.6 10.4 2.8 7.6"),
            icon(
                "Warning",
                "M 12 2 L 23 21.5 L 1 21.5 Z m 10.7 9 L 13.3 9 L 12.9 15.5 L 11.1 15.5 Z o 12 18.2 1.3",
            ),
            icon("Star", "T 12 12.6 11 4.4 5"),
            icon(
                "Heart",
                "M 12 21 C 4 14.5 1.5 11.5 1.5 8 C 1.5 5 3.8 3 6.5 3 C 8.7 3 10.8 4.2 12 6.2 C 13.2 4.2 15.3 3 17.5 3 C 20.2 3 22.5 5 22.5 8 C 22.5 11.5 20 14.5 12 21 Z",
            ),
            icon(
                "Flag",
                "S 5 2 5 22.5 2 M 6 3 L 20.5 3 L 17 7.5 L 20.5 12 L 6 12 Z",
            ),
            icon(
                "Arrow Right",
                "S 2 12 16 12 3.4 M 14 4.5 L 22.5 12 L 14 19.5 Z",
            ),
            icon("Arrow Up", "S 12 22 12 8 3.4 M 4.5 10 L 12 1.5 L 19.5 10 Z"),
            icon("Search", "O 10 10 8 o 10 10 5.6 S 15.2 15.2 21.5 21.5 3.2"),
            icon("Settings", "G 12 12 11 8 8 o 12 12 3.8"),
            icon(
                "Lock",
                "U 4 10 16 12.5 2 O 12 8 5.6 o 12 8 3.4 o 12 16.3 1.8",
            ),
            icon(
                "Key",
                "O 7 12 5.4 o 6.6 12 2.4 S 11.5 12 22.5 12 2.6 R 16.6 12 2.2 5 R 20.3 12 2.2 4",
            ),
        ],
    ),
    (
        "People and Communication",
        &[
            icon(
                "Person",
                "O 12 7 5 M 2.5 22 C 2.5 16.5 6.5 13.5 12 13.5 C 17.5 13.5 21.5 16.5 21.5 22 Z",
            ),
            icon(
                "People",
                "O 8.2 7.6 4 M 0.8 20 C 0.8 15.6 4 13 8.2 13 C 12.4 13 15.6 15.6 15.6 20 Z O 17.4 8.6 3.2 M 17 20 L 23.2 20 C 23.2 16 20.8 13.4 17.2 13.4 C 16.4 13.4 15.6 13.5 15 13.8 C 16.4 15.4 17.1 17.6 17 20 Z",
            ),
            icon(
                "Speech Bubble",
                "U 2 3 20 14 3 M 6 16 L 6 22.5 L 12.5 16 Z r 6 7 12 1.8 r 6 11 8 1.8",
            ),
            icon(
                "Smiling Face",
                "O 12 12 10 o 8.4 9 1.4 o 15.6 9 1.4 m 6.4 13.5 L 17.6 13.5 C 16.6 19.6 7.4 19.6 6.4 13.5 Z",
            ),
            icon(
                "Envelope",
                "U 2 5 20 14.5 1.5 m 3.6 6.8 L 12 13.4 L 20.4 6.8 L 20.4 8.9 L 12 15.5 L 3.6 8.9 Z",
            ),
            icon(
                "Graduation Cap",
                "M 12 3.5 L 23 9 L 12 14.5 L 1 9 Z M 5.5 12.6 L 12 15.9 L 18.5 12.6 L 18.5 17.3 C 15 20.6 9 20.6 5.5 17.3 Z S 21.6 9.6 21.6 17 1.4",
            ),
        ],
    ),
    (
        "Business",
        &[
            icon(
                "Briefcase",
                "M 8 7 L 8 3 L 16 3 L 16 7 L 14.2 7 L 14.2 4.8 L 9.8 4.8 L 9.8 7 Z U 2 7 20 14 2 r 3 13 7 1.3 r 14 13 7 1.3 r 11 12.2 2 3",
            ),
            icon(
                "Bar Chart",
                "R 3 12 4.4 9.5 R 9.8 7 4.4 14.5 R 16.6 2.5 4.4 19",
            ),
            icon(
                "Line Chart",
                "S 3 2.5 3 21.5 1.6 S 2.2 21 22 21 1.6 S 5.5 17 10 11 1.9 S 10 11 14 14 1.9 S 14 14 21 5 1.9 O 10 11 1.7 O 14 14 1.7",
            ),
            icon(
                "Pie Chart",
                "M 11 13 L 11 3 C 5.8 3.3 2 7.5 2 12.6 C 2 18 6.3 22 11.4 22 C 16.4 22 20.7 18 21 13 Z M 13 2 L 13 11 L 22 11 C 21.7 6.2 17.8 2.3 13 2 Z",
            ),
            icon(
                "Calendar",
                "U 2 4 20 18.5 2 r 4 9.5 16 11 S 7 1.8 7 6 2 S 17 1.8 17 6 2 R 6 11.6 3 2.6 R 10.5 11.6 3 2.6 R 15 11.6 3 2.6 R 6 16 3 2.6 R 10.5 16 3 2.6",
            ),
            icon(
                "Clock",
                "O 12 12 10.5 o 12 12 8.3 S 12 13 12 5.8 1.9 S 11.4 11.8 16.8 14.8 1.9",
            ),
            icon(
                "Document",
                "M 5 1.5 L 14 1.5 L 19.5 7 L 19.5 22.5 L 5 22.5 Z r 8 9.6 8.4 1.6 r 8 13.2 8.4 1.6 r 8 16.8 5.4 1.6",
            ),
            icon(
                "Folder",
                "M 1.5 4.5 L 9 4.5 L 11.2 7.2 L 22.5 7.2 L 22.5 20 L 1.5 20 Z",
            ),
            icon(
                "Target",
                "O 12 12 10.5 o 12 12 8.4 O 12 12 6.2 o 12 12 4.2 O 12 12 2.1",
            ),
            icon(
                "Shopping Cart",
                "M 1 3 L 5 3 L 6 6 L 22.5 6 L 19.8 15.5 L 7.4 15.5 L 3.7 5 L 1 5 Z O 9 19.4 2.1 O 17.4 19.4 2.1",
            ),
            icon(
                "Light Bulb",
                "O 12 9 7.2 M 8.4 14 L 15.6 14 L 15 18 L 9 18 Z R 9 19 6 1.5 R 10 21.2 4 1.5",
            ),
            icon(
                "Gift",
                "R 2 8 9 4.4 R 13 8 9 4.4 R 3.4 13.6 7.6 9 R 13 13.6 7.6 9 M 11.6 7 C 5 7 4.6 1.6 8 1.6 C 10.2 1.6 11.4 4 11.6 7 Z M 12.4 7 C 19 7 19.4 1.6 16 1.6 C 13.8 1.6 12.6 4 12.4 7 Z",
            ),
        ],
    ),
    (
        "Technology",
        &[
            icon(
                "Computer",
                "U 1.5 3 21 14 1.5 r 3.5 5 17 10 R 10 17 4 2.8 R 6.5 19.6 11 2",
            ),
            icon(
                "Laptop",
                "U 4 4.5 16 12 1.4 r 5.8 6.3 12.4 8.4 M 1 18 L 23 18 L 21.6 20.5 L 2.4 20.5 Z",
            ),
            icon("Phone", "U 6 1.5 12 21 2 r 7.7 4.4 8.6 13.4 o 12 20.1 1.1"),
            icon(
                "Camera",
                "M 7.6 6 L 9.4 3.2 L 14.6 3.2 L 16.4 6 Z U 1.5 6 21 14.5 2 o 12 13.2 4.8 O 12 13.2 3",
            ),
            icon(
                "Printer",
                "R 6 2 12 5 U 1.5 8 21 9 1.5 o 19 10.6 1 R 6 18.2 12 4.2",
            ),
            icon(
                "Battery",
                "U 1.5 7 19 10 1.6 r 3.4 8.9 15.2 6.2 R 21.2 10 1.8 4 R 4.8 10.2 8 3.6",
            ),
            icon(
                "Play Button",
                "O 12 12 10.5 m 9.3 6.8 L 17.8 12 L 9.3 17.2 Z",
            ),
            icon(
                "Microphone",
                "U 8.3 1.5 7.4 12.5 3.6 M 4.6 10 L 6.6 10 C 6.6 17 17.4 17 17.4 10 L 19.4 10 C 19.4 19.6 4.6 19.6 4.6 10 Z R 11 16.6 2 4.4 R 7.4 20.6 9.2 1.9",
            ),
            icon(
                "Music",
                "O 6.6 18.2 3.6 O 17.8 16.2 3.6 R 8.4 5 1.8 13 R 19.6 3 1.8 13 M 8.4 5 L 21.4 2.4 L 21.4 6.4 L 8.4 9 Z",
            ),
        ],
    ),
    (
        "Nature and Weather",
        &[
            icon(
                "Sun",
                "O 12 12 5 S 12 0.8 12 4.6 2 S 12 19.4 12 23.2 2 S 0.8 12 4.6 12 2 S 19.4 12 23.2 12 2 S 4 4 6.8 6.8 2 S 17.2 17.2 20 20 2 S 20 4 17.2 6.8 2 S 6.8 17.2 4 20 2",
            ),
            icon(
                "Moon",
                "M 14 2 C 7 3 3 8 3.5 13 C 4 18.5 9 22 14 22 C 17 22 19.5 20.8 21 19 C 14.5 19.5 10.5 15.5 10.5 10.5 C 10.5 7 12 4 14 2 Z",
            ),
            icon(
                "Cloud",
                "O 6.8 14.2 5 O 12.6 10.4 6 O 18.2 14.6 4.6 R 6.8 13 11.4 6.2",
            ),
            icon(
                "Lightning",
                "M 13.5 1 L 4 14 L 11 14 L 9.5 23 L 20 9.5 L 12.5 9.5 Z",
            ),
            icon(
                "Snowflake",
                "S 12 1.5 12 22.5 1.9 S 2.9 6.7 21.1 17.3 1.9 S 21.1 6.7 2.9 17.3 1.9 S 12 6 8.6 2.9 1.5 S 12 6 15.4 2.9 1.5 S 12 18 8.6 21.1 1.5 S 12 18 15.4 21.1 1.5",
            ),
            icon(
                "Water Drop",
                "M 12 1.5 C 17 8 19.5 11.5 19.5 15 C 19.5 19 16 22.5 12 22.5 C 8 22.5 4.5 19 4.5 15 C 4.5 11.5 7 8 12 1.5 Z",
            ),
            icon(
                "Flame",
                "M 13 1.5 C 13 6 19.5 9 19.5 15 C 19.5 19.5 16 22.5 12 22.5 C 8 22.5 4.5 19.5 4.5 15.5 C 4.5 12.5 6 10.5 7.5 9 C 8 11 9 12 10 12 C 10.5 8 10 4.5 13 1.5 Z",
            ),
            icon(
                "Leaf",
                "M 21.5 2.5 C 9 2.5 3 8 4.4 18.2 C 14.5 20 21.5 14 21.5 2.5 Z S 2 22.4 6 16.6 2",
            ),
            icon(
                "Tree",
                "M 12 1 L 18 9 L 15.5 9 L 20.5 16 L 3.5 16 L 8.5 9 L 6 9 Z R 10.6 16 2.8 7",
            ),
            icon(
                "Paw Print",
                "O 12 16.5 4.9 O 4.6 11 2.4 O 19.4 11 2.4 O 9 5.6 2.5 O 15 5.6 2.5",
            ),
        ],
    ),
    (
        "Places and Travel",
        &[
            icon(
                "House",
                "M 12 1.8 L 23 12 L 20 12 L 20 22 L 4 22 L 4 12 L 1 12 Z r 9.8 14.5 4.4 7.5",
            ),
            icon(
                "Building",
                "R 4.5 1.5 15 21 r 7.5 4.5 3 3 r 13.5 4.5 3 3 r 7.5 9.5 3 3 r 13.5 9.5 3 3 r 7.5 14.5 3 3 r 13.5 14.5 3 3",
            ),
            icon(
                "Location Pin",
                "M 12 23 C 7 16.5 4.5 13 4.5 9.5 C 4.5 5.3 7.9 1.8 12 1.8 C 16.1 1.8 19.5 5.3 19.5 9.5 C 19.5 13 17 16.5 12 23 Z o 12 9.4 3.1",
            ),
            icon(
                "Car",
                "M 5.5 5.5 L 18.5 5.5 L 21 11.6 L 22.8 12.8 L 22.8 18 L 1.2 18 L 1.2 12.8 L 3 11.6 Z m 7 7.3 L 17 7.3 L 18.6 11.6 L 5.4 11.6 Z O 6.4 18.4 2.5 O 17.6 18.4 2.5",
            ),
            icon(
                "Airplane",
                "M 12 1 C 13.3 1 13.8 3 13.8 5 L 13.8 9 L 22.5 14.5 L 22.5 17 L 13.8 14 L 13.8 19 L 16.5 21 L 16.5 22.8 L 12 21.5 L 7.5 22.8 L 7.5 21 L 10.2 19 L 10.2 14 L 1.5 17 L 1.5 14.5 L 10.2 9 L 10.2 5 C 10.2 3 10.7 1 12 1 Z",
            ),
            icon(
                "Cup",
                "M 2.5 5 L 17 5 L 17 14.5 C 17 17.6 15 19.5 12 19.5 L 7.5 19.5 C 4.5 19.5 2.5 17.6 2.5 14.5 Z O 17.4 10.4 4.7 o 17.4 10.4 2.7 R 2 20.8 16 1.7",
            ),
            icon(
                "Open Book",
                "M 11.2 5 C 8 3 4.5 3 1.2 3.8 L 1.2 19.6 C 4.5 18.8 8 18.9 11.2 20.9 Z M 12.8 5 C 16 3 19.5 3 22.8 3.8 L 22.8 19.6 C 19.5 18.8 16 18.9 12.8 20.9 Z",
            ),
        ],
    ),
];

pub(crate) fn find(name: &str) -> Option<&'static Icon> {
    let mut all = GROUPS.iter().flat_map(|(_, icons)| icons.iter());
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

fn circle([x, y]: Point, r: f64) -> Contour {
    let k = r * 0.5523;
    Contour {
        start: [x + r, y],
        parts: vec![
            vec![[x + r, y + k], [x + k, y + r], [x, y + r]],
            vec![[x - k, y + r], [x - r, y + k], [x - r, y]],
            vec![[x - r, y - k], [x - k, y - r], [x, y - r]],
            vec![[x + k, y - r], [x + r, y - k], [x + r, y]],
        ],
    }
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
            ("S", &[x0, y0, x1, y1, width]) => {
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
        for icon in GROUPS.iter().flat_map(|(_, icons)| icons.iter()) {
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
