//! Runs the drawing commands of a page and records what ends up where.
//!
//! All positions are in points from the top left corner of the page as it is displayed.
use std::collections::HashMap;
use std::rc::Rc;

use kata_primitives::Color;
use lopdf::content::Content;
use lopdf::{Dictionary, Document as Pdf, Object, ObjectId, Stream};

use super::fonts::{Face, PdfFont};
use super::images::{Picture, Space, convert};
use super::{MAX_STREAM, number};

const MAX_NESTING: usize = 12;
/// Drawing commands accepted per document, against files made to never finish.
const MAX_OPERATIONS: usize = 20_000_000;

#[derive(Copy, Clone, Debug)]
pub(super) struct Matrix(pub [f64; 6]);

impl Matrix {
    const IDENTITY: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    /// Applies `self` first and `next` afterwards.
    fn then(self, next: Self) -> Self {
        let ([a, b, c, d, e, f], [g, h, i, j, k, l]) = (self.0, next.0);
        Self([
            a * g + b * i,
            a * h + b * j,
            c * g + d * i,
            c * h + d * j,
            e * g + f * i + k,
            e * h + f * j + l,
        ])
    }

    fn apply(self, x: f64, y: f64) -> (f64, f64) {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }

    fn from_operands(operands: &[Object]) -> Option<Self> {
        let v: Vec<f64> = operands
            .iter()
            .filter_map(number)
            .filter(|v| v.is_finite())
            .collect();
        v.try_into().ok().map(Self)
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) struct Rect {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl Rect {
    fn around(points: &[(f64, f64)]) -> Self {
        let mut r = Self {
            x0: f64::INFINITY,
            y0: f64::INFINITY,
            x1: f64::NEG_INFINITY,
            y1: f64::NEG_INFINITY,
        };
        for (x, y) in points {
            r.x0 = r.x0.min(*x);
            r.y0 = r.y0.min(*y);
            r.x1 = r.x1.max(*x);
            r.y1 = r.y1.max(*y);
        }
        r
    }

    pub fn width(&self) -> f64 {
        self.x1 - self.x0
    }

    pub fn height(&self) -> f64 {
        self.y1 - self.y0
    }

    /// The part that is in both.
    pub fn common(&self, other: &Self) -> Option<Self> {
        let r = Self {
            x0: self.x0.max(other.x0),
            y0: self.y0.max(other.y0),
            x1: self.x1.min(other.x1),
            y1: self.y1.min(other.y1),
        };
        (r.x0 <= r.x1 && r.y0 <= r.y1).then_some(r)
    }

    pub fn contains(&self, x: f64, y: f64) -> bool {
        self.x0 <= x && x <= self.x1 && self.y0 <= y && y <= self.y1
    }
}

#[derive(Clone, Debug)]
pub(super) struct Char {
    pub text: Rc<str>,
    pub x0: f64,
    pub x1: f64,
    /// Baseline.
    pub y: f64,
    pub size: f64,
    pub face: Rc<Face>,
    pub color: Color,
    pub underline: bool,
    pub strike: bool,
    pub background: Option<Color>,
    pub link: Option<Rc<str>>,
}

#[derive(Clone, Debug)]
pub(super) struct Rule {
    /// `y` of a horizontal rule, `x` of a vertical one.
    pub at: f64,
    pub from: f64,
    pub to: f64,
    pub thickness: f64,
    pub color: Color,
}

#[derive(Clone, Debug)]
pub(super) struct PlacedImage {
    /// Index into [`Interpreter::pictures`].
    pub picture: usize,
    pub bounds: Rect,
    /// Size before rotation.
    pub width: f64,
    pub height: f64,
    pub degrees: f64,
    pub flipped: bool,
}

#[derive(Default)]
pub(super) struct PageItems {
    pub width: f64,
    pub height: f64,
    pub chars: Vec<Char>,
    /// Text that does not run from left to right, by angle in degrees. Positions are relative to
    /// the direction of the text.
    pub turned: HashMap<i32, Vec<Char>>,
    pub horizontal: Vec<Rule>,
    pub vertical: Vec<Rule>,
    pub fills: Vec<(Rect, Color)>,
    pub images: Vec<PlacedImage>,
    pub links: Vec<(Rect, Rc<str>)>,
    pub unknown_chars: usize,
    pub drawings: usize,
    /// Small round shapes, which may be the bullets of a list.
    dots: Vec<(Rect, Color, &'static str)>,
    pub lost_images: usize,
    /// Invisible text, usually from text recognition on a scan.
    pub hidden_text: bool,
}

#[derive(Clone)]
struct State<'a> {
    ctm: Matrix,
    fill: Color,
    stroke: Color,
    fill_space: Option<Space>,
    stroke_space: Option<Space>,
    /// From 0 for invisible to 1 for solid
    fill_opacity: f64,
    stroke_opacity: f64,
    line_width: f64,
    font: Option<Rc<PdfFont<'a>>>,
    size: f64,
    char_spacing: f64,
    word_spacing: f64,
    scale: f64,
    leading: f64,
    rise: f64,
    mode: i64,
    /// Box around the area that can be painted on. Its exact shape is not kept.
    clip: Option<Rect>,
}

impl State<'_> {
    fn fill_paint(&self, area: Option<Rect>, items: &PageItems) -> Option<Color> {
        seen_through(self.fill, self.fill_opacity, area, items)
    }

    fn cut(&mut self, clipping: &mut bool, path: Option<Rect>) {
        if !std::mem::take(clipping) {
            return;
        }
        let Some(path) = path else {
            return;
        };
        let Some(clip) = self.clip else {
            self.clip = Some(path);
            return;
        };
        self.clip = Some(clip.common(&path).unwrap_or(Rect {
            x1: path.x0,
            y1: path.y0,
            ..path
        }));
    }
}

pub(super) struct Interpreter<'a> {
    pdf: &'a Pdf,
    fonts: HashMap<ObjectId, Rc<PdfFont<'a>>>,
    images: HashMap<ObjectId, Option<usize>>,
    pub pictures: Vec<Picture>,
    operations: usize,
}

struct TextPosition {
    matrix: Matrix,
    line: Matrix,
}

impl<'a> Interpreter<'a> {
    pub fn new(pdf: &'a Pdf) -> Self {
        Self {
            pdf,
            fonts: HashMap::new(),
            images: HashMap::new(),
            pictures: Vec::new(),
            operations: 0,
        }
    }

    /// Looks up a page attribute that may be inherited.
    fn inherited(&self, page: &'a Dictionary, key: &[u8]) -> Option<&'a Object> {
        let mut node = page;
        for _ in 0..32 {
            if let Ok(value) = node.get_deref(key, self.pdf) {
                return Some(value);
            }
            node = node.get_deref(b"Parent", self.pdf).ok()?.as_dict().ok()?;
        }
        None
    }

    pub fn page(&mut self, id: ObjectId) -> Option<PageItems> {
        let page = self.pdf.get_dictionary(id).ok()?;
        let page_box = |key: &[u8]| -> Option<Rect> {
            let v: Vec<f64> = self
                .inherited(page, key)?
                .as_array()
                .ok()?
                .iter()
                .filter_map(|o| number(self.pdf.dereference(o).ok()?.1))
                .collect();
            let [a, b, c, d] = v.try_into().ok()?;
            let r = Rect::around(&[(a, b), (c, d)]);
            (r.width() >= 10.0
                && r.height() >= 10.0
                && r.width() < 20_000.0
                && r.height() < 20_000.0)
                .then_some(r)
        };
        let media = page_box(b"MediaBox").unwrap_or(Rect {
            x0: 0.0,
            y0: 0.0,
            x1: 612.0,
            y1: 792.0,
        });
        let b = page_box(b"CropBox").map_or(media, |c| Rect {
            x0: c.x0.max(media.x0),
            y0: c.y0.max(media.y0),
            x1: c.x1.min(media.x1),
            y1: c.y1.min(media.y1),
        });
        let b = if b.width() < 10.0 || b.height() < 10.0 {
            media
        } else {
            b
        };
        let turn = self
            .inherited(page, b"Rotate")
            .and_then(number)
            .unwrap_or(0.0) as i64;
        let (to_page, width, height) = match turn.rem_euclid(360) {
            90 => ([0.0, 1.0, 1.0, 0.0, -b.y0, -b.x0], b.height(), b.width()),
            180 => ([-1.0, 0.0, 0.0, 1.0, b.x1, -b.y0], b.width(), b.height()),
            270 => ([0.0, -1.0, -1.0, 0.0, b.y1, b.x1], b.height(), b.width()),
            _ => ([1.0, 0.0, 0.0, -1.0, -b.x0, b.y1], b.width(), b.height()),
        };
        let to_page = Matrix(to_page);
        let mut items = PageItems {
            width,
            height,
            ..PageItems::default()
        };
        self.read_links(page, to_page, &mut items);

        let resources = self
            .inherited(page, b"Resources")
            .and_then(|o| o.as_dict().ok());
        let state = State {
            ctm: to_page,
            fill: Color::BLACK,
            stroke: Color::BLACK,
            fill_space: None,
            stroke_space: None,
            fill_opacity: 1.0,
            stroke_opacity: 1.0,
            line_width: 1.0,
            font: None,
            size: 0.0,
            char_spacing: 0.0,
            word_spacing: 0.0,
            scale: 1.0,
            leading: 0.0,
            rise: 0.0,
            mode: 0,
            clip: None,
        };
        if let Ok(content) = self.pdf.get_page_content_with_limit(id, MAX_STREAM) {
            self.run(&content, resources, state, &mut items, 0);
        }
        Self::finish(&mut items);
        Some(items)
    }

    fn read_links(&self, page: &'a Dictionary, to_page: Matrix, items: &mut PageItems) {
        let Some(list) = page
            .get_deref(b"Annots", self.pdf)
            .ok()
            .and_then(|o| o.as_array().ok())
        else {
            return;
        };
        for annotation in list {
            let link = (|| {
                let annotation = self.pdf.dereference(annotation).ok()?.1.as_dict().ok()?;
                let action = annotation.get_deref(b"A", self.pdf).ok()?.as_dict().ok()?;
                let uri = action.get_deref(b"URI", self.pdf).ok()?.as_str().ok()?;
                let r: Vec<f64> = annotation
                    .get_deref(b"Rect", self.pdf)
                    .ok()?
                    .as_array()
                    .ok()?
                    .iter()
                    .filter_map(number)
                    .collect();
                let [a, b, c, d] = r.try_into().ok()?;
                let uri = String::from_utf8_lossy(uri).trim().to_string();
                let safe = ["http://", "https://", "mailto:", "ftp://", "tel:"]
                    .iter()
                    .any(|s| uri.to_ascii_lowercase().starts_with(s));
                safe.then(|| {
                    (
                        Rect::around(&[to_page.apply(a, b), to_page.apply(c, d)]),
                        Rc::from(uri),
                    )
                })
            })();
            items.links.extend(link);
        }
    }

    #[allow(clippy::too_many_lines)]
    fn run(
        &mut self,
        content: &[u8],
        resources: Option<&'a Dictionary>,
        state: State<'a>,
        items: &mut PageItems,
        depth: usize,
    ) {
        let Ok(content) = Content::decode(content) else {
            return;
        };
        let mut s = state;
        let mut saved: Vec<State<'a>> = Vec::new();
        let mut text = TextPosition {
            matrix: Matrix::IDENTITY,
            line: Matrix::IDENTITY,
        };
        let mut path = Path::default();
        // The current path becomes the clipping path after it is painted.
        let mut clipping = false;
        // Replacement text of marked content, and how deeply nested we are inside it.
        let mut actual: Option<(Option<Rc<str>>, usize)> = None;
        let mut marked = 0_usize;

        for op in &content.operations {
            self.operations += 1;
            if self.operations > MAX_OPERATIONS {
                return;
            }
            let args = &op.operands;
            let n = |i: usize| {
                args.get(i)
                    .and_then(number)
                    .filter(|v| v.is_finite())
                    .unwrap_or(0.0)
            };
            match op.operator.as_str() {
                "q" if saved.len() < 512 => saved.push(s.clone()),
                "Q" => {
                    if let Some(old) = saved.pop() {
                        s = old;
                    }
                }
                "cm" => {
                    if let Some(m) = Matrix::from_operands(args) {
                        s.ctm = m.then(s.ctm);
                    }
                }
                "w" => s.line_width = n(0),
                "gs" => {
                    let name = args.first().and_then(|o| o.as_name().ok());
                    if let Some(look) = name.and_then(|name| self.graphics_look(resources?, name)) {
                        let opacity = |key: &[u8]| {
                            let value = look.get_deref(key, self.pdf).ok().and_then(number);
                            value.filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 1.0))
                        };
                        s.fill_opacity = opacity(b"ca").unwrap_or(s.fill_opacity);
                        s.stroke_opacity = opacity(b"CA").unwrap_or(s.stroke_opacity);
                    }
                }
                "g" | "rg" | "k" | "G" | "RG" | "K" => {
                    let space = match op.operator.as_str() {
                        "g" | "G" => Space::Gray,
                        "rg" | "RG" => Space::Rgb,
                        _ => Space::Cmyk,
                    };
                    let color = to_color(&space, args);
                    if op.operator.starts_with(|c: char| c.is_ascii_lowercase()) {
                        (s.fill, s.fill_space) = (color, Some(space));
                    } else {
                        (s.stroke, s.stroke_space) = (color, Some(space));
                    }
                }
                "cs" | "CS" => {
                    let space = args
                        .first()
                        .and_then(|o| Space::resolve(self.pdf, o, resources, 0));
                    if op.operator == "cs" {
                        (s.fill, s.fill_space) = (Color::BLACK, space);
                    } else {
                        (s.stroke, s.stroke_space) = (Color::BLACK, space);
                    }
                }
                "sc" | "scn" => {
                    if let Some(space) = &s.fill_space {
                        s.fill = to_color(space, args);
                    }
                }
                "SC" | "SCN" => {
                    if let Some(space) = &s.stroke_space {
                        s.stroke = to_color(space, args);
                    }
                }

                "BT" => {
                    text.matrix = Matrix::IDENTITY;
                    text.line = Matrix::IDENTITY;
                }
                "Tf" => {
                    s.size = n(1);
                    s.font = args
                        .first()
                        .and_then(|o| o.as_name().ok())
                        .and_then(|name| self.font(resources?, name));
                }
                "Tc" => s.char_spacing = n(0),
                "Tw" => s.word_spacing = n(0),
                "Tz" => s.scale = n(0) / 100.0,
                "TL" => s.leading = n(0),
                "Ts" => s.rise = n(0),
                "Tr" => s.mode = n(0) as i64,
                "Td" | "TD" => {
                    if op.operator == "TD" {
                        s.leading = -n(1);
                    }
                    text.next_line(n(0), n(1));
                }
                "Tm" => {
                    if let Some(m) = Matrix::from_operands(args) {
                        text.matrix = m;
                        text.line = m;
                    }
                }
                "T*" => text.next_line(0.0, -s.leading),
                "Tj" | "'" | "\"" | "TJ" => {
                    if op.operator == "\"" {
                        s.word_spacing = n(0);
                        s.char_spacing = n(1);
                    }
                    if op.operator == "'" || op.operator == "\"" {
                        text.next_line(0.0, -s.leading);
                    }
                    let single;
                    let parts: &[Object] = match args.last() {
                        Some(Object::Array(parts)) => parts,
                        Some(other) => {
                            single = [other.clone()];
                            &single
                        }
                        None => &[],
                    };
                    for part in parts {
                        if let Object::String(bytes, _) = part {
                            let replacement = actual.as_mut().map(|(text, _)| text);
                            show(&s, &mut text, bytes, replacement, items);
                        } else if let Some(shift) = number(part).filter(|v| v.is_finite()) {
                            text.advance(-shift / 1000.0 * s.size * s.scale);
                        }
                    }
                }
                "BMC" | "BDC" => {
                    marked += 1;
                    if actual.is_none()
                        && let Some(replacement) =
                            args.get(1).and_then(|o| self.actual_text(o, resources))
                    {
                        actual = Some((Some(Rc::from(replacement)), marked));
                    }
                }
                "EMC" => {
                    if actual.as_ref().is_some_and(|(_, level)| *level == marked) {
                        actual = None;
                    }
                    marked = marked.saturating_sub(1);
                }

                "m" => path.move_to(s.ctm.apply(n(0), n(1))),
                "l" => path.line_to(s.ctm.apply(n(0), n(1))),
                "c" => path.curve_to(s.ctm.apply(n(4), n(5))),
                "v" | "y" => path.curve_to(s.ctm.apply(n(2), n(3))),
                "h" => path.close(),
                "re" => {
                    let (x, y, w, h) = (n(0), n(1), n(2), n(3));
                    path.move_to(s.ctm.apply(x, y));
                    path.line_to(s.ctm.apply(x + w, y));
                    path.line_to(s.ctm.apply(x + w, y + h));
                    path.line_to(s.ctm.apply(x, y + h));
                    path.close();
                }
                "W" | "W*" => clipping = true,
                "f" | "F" | "f*" => {
                    let bounds = path.bounds();
                    let paint = Paint {
                        fill: s.fill_paint(bounds, items),
                        even_odd: op.operator.ends_with('*'),
                        stroke: None,
                        clip: s.clip,
                    };
                    path.paint(&paint, items);
                    s.cut(&mut clipping, bounds);
                }
                "S" | "s" | "B" | "B*" | "b" | "b*" => {
                    if op.operator.starts_with(['s', 'b']) {
                        path.close();
                    }
                    let bounds = path.bounds();
                    let [a, b, ..] = s.ctm.0;
                    let paint = Paint {
                        fill: s
                            .fill_paint(bounds, items)
                            .filter(|_| op.operator.starts_with(['b', 'B'])),
                        even_odd: op.operator.ends_with('*'),
                        stroke: seen_through(s.stroke, s.stroke_opacity, bounds, items)
                            .map(|color| (color, s.line_width * a.hypot(b))),
                        clip: s.clip,
                    };
                    path.paint(&paint, items);
                    s.cut(&mut clipping, bounds);
                }
                "n" => {
                    let bounds = std::mem::take(&mut path).bounds();
                    s.cut(&mut clipping, bounds);
                }
                "sh" => items.drawings += 1,

                "Do" => {
                    let object = args
                        .first()
                        .and_then(|o| o.as_name().ok())
                        .and_then(|name| {
                            let objects = resources?
                                .get_deref(b"XObject", self.pdf)
                                .ok()?
                                .as_dict()
                                .ok()?;
                            let entry = objects.get(name).ok()?;
                            let (id, object) = self.pdf.dereference(entry).ok()?;
                            Some((id, object.as_stream().ok()?))
                        });
                    if let Some((id, stream)) = object {
                        self.draw_object(id, stream, resources, &s, items, depth);
                    }
                }
                "BI" => {
                    if let Some(Object::Stream(stream)) = args.first() {
                        let picture = convert(self.pdf, stream, resources, s.fill);
                        let index = picture.map(|p| self.keep(p));
                        place(index, s.ctm, items);
                    }
                }
                _ => {}
            }
        }
    }

    fn actual_text(
        &self,
        properties: &Object,
        resources: Option<&'a Dictionary>,
    ) -> Option<String> {
        let dict = match properties {
            Object::Dictionary(dict) => dict,
            Object::Name(name) => {
                let list = resources?
                    .get_deref(b"Properties", self.pdf)
                    .ok()?
                    .as_dict()
                    .ok()?;
                list.get_deref(name, self.pdf).ok()?.as_dict().ok()?
            }
            _ => return None,
        };
        lopdf::decode_text_string(dict.get_deref(b"ActualText", self.pdf).ok()?).ok()
    }

    fn graphics_look(&self, resources: &'a Dictionary, name: &[u8]) -> Option<&'a Dictionary> {
        let looks = resources.get_deref(b"ExtGState", self.pdf).ok()?;
        let look = looks.as_dict().ok()?.get_deref(name, self.pdf).ok()?;
        look.as_dict().ok()
    }

    fn font(&mut self, resources: &'a Dictionary, name: &[u8]) -> Option<Rc<PdfFont<'a>>> {
        let fonts = resources
            .get_deref(b"Font", self.pdf)
            .ok()?
            .as_dict()
            .ok()?;
        let (id, object) = self.pdf.dereference(fonts.get(name).ok()?).ok()?;
        if let Some(font) = id.and_then(|id| self.fonts.get(&id)) {
            return Some(Rc::clone(font));
        }
        let font = Rc::new(PdfFont::load(self.pdf, object.as_dict().ok()?));
        if let Some(id) = id {
            self.fonts.insert(id, Rc::clone(&font));
        }
        Some(font)
    }

    fn keep(&mut self, picture: Picture) -> usize {
        self.pictures.push(picture);
        self.pictures.len() - 1
    }

    fn draw_object(
        &mut self,
        id: Option<ObjectId>,
        stream: &'a Stream,
        resources: Option<&'a Dictionary>,
        s: &State<'a>,
        items: &mut PageItems,
        depth: usize,
    ) {
        match stream.dict.get(b"Subtype").and_then(Object::as_name) {
            Ok(b"Form") if depth < MAX_NESTING => {
                let mut inner = s.clone();
                if let Some(m) = stream
                    .dict
                    .get_deref(b"Matrix", self.pdf)
                    .and_then(Object::as_array)
                    .ok()
                    .and_then(|m| Matrix::from_operands(m))
                {
                    inner.ctm = m.then(inner.ctm);
                }
                let frame: Option<Vec<f64>> = stream
                    .dict
                    .get_deref(b"BBox", self.pdf)
                    .and_then(Object::as_array)
                    .ok()
                    .map(|list| list.iter().filter_map(number).collect());
                if let Some([a, b, c, d]) = frame.as_deref() {
                    let corners = [(*a, *b), (*c, *b), (*c, *d), (*a, *d)];
                    let corners = corners.map(|(x, y)| inner.ctm.apply(x, y));
                    inner.cut(&mut true, Some(Rect::around(&corners)));
                }
                let own = stream
                    .dict
                    .get_deref(b"Resources", self.pdf)
                    .and_then(Object::as_dict)
                    .ok();
                if let Ok(content) = stream.get_plain_content_with_limit(MAX_STREAM) {
                    self.run(&content, own.or(resources), inner, items, depth + 1);
                }
            }
            Ok(b"Image") => {
                let known = id.and_then(|id| self.images.get(&id).copied());
                let index = known.unwrap_or_else(|| {
                    let picture = convert(self.pdf, stream, resources, s.fill);
                    let index = picture.map(|p| self.keep(p));
                    if let Some(id) = id {
                        self.images.insert(id, index);
                    }
                    index
                });
                place(index, s.ctm, items);
            }
            _ => {}
        }
    }

    /// Connects text with the links, underlines and coloured boxes drawn around it.
    fn finish(items: &mut PageItems) {
        let (width, height) = (items.width, items.height);
        read_bullets(items);
        items
            .chars
            .retain(|c| c.x1 > 0.0 && c.x0 < width && c.y > 0.0 && c.y - c.size < height);
        for c in &mut items.chars {
            let (x, middle) = (f64::midpoint(c.x0, c.x1), c.y - c.size * 0.3);
            c.link = items
                .links
                .iter()
                .find(|(r, _)| r.contains(x, middle))
                .map(|(_, uri)| Rc::clone(uri));
            c.background = items
                .fills
                .iter()
                .rev()
                .find(|(r, _)| r.contains(x, middle))
                .map(|(_, color)| *color)
                .filter(|color| *color != Color::WHITE);
        }
    }
}

/// Browsers draw the bullets of lists as small shapes. Those before a line become characters.
fn read_bullets(items: &mut PageItems) {
    const MOST: usize = 1000;
    let mut dots = std::mem::take(&mut items.dots);
    let squares = items.fills.iter().filter(|(r, _)| is_small(r));
    dots.extend(squares.map(|(r, color)| (*r, *color, "▪")));
    if dots.len() > MOST {
        items.drawings += 1;
        return;
    }
    let mut found = Vec::new();
    for (r, color, text) in dots {
        let middle = f64::midpoint(r.y0, r.y1);
        let beside = |c: &&Char| {
            (0.1..0.6).contains(&((c.y - middle) / c.size)) && !c.text.trim().is_empty()
        };
        let after = |c: &&Char| {
            (0.0..3.0 * c.size).contains(&(c.x0 - r.x1))
                && (0.15..0.75).contains(&(r.width() / c.size))
        };
        let line = || items.chars.iter().filter(beside);
        let next = line().filter(after).min_by(|a, b| a.x0.total_cmp(&b.x0));
        let first = next.filter(|next| {
            let before = |c: &Char| c.x0 < r.x0 && c.x1 > r.x0 - 1.5 * next.size;
            !line().any(before)
        });
        if let Some(first) = first {
            found.push(Char {
                text: Rc::from(text),
                x0: r.x0,
                x1: r.x1,
                color,
                underline: false,
                strike: false,
                background: None,
                link: None,
                ..first.clone()
            });
            items.fills.retain(|(fill, _)| *fill != r);
        } else if text != "▪" {
            items.drawings += 1;
        }
    }
    items.chars.extend(found);
}

/// About as large as a bullet, and as wide as high
fn is_small(r: &Rect) -> bool {
    (1.5..9.0).contains(&r.width()) && (r.width() - r.height()).abs() < 0.15 * r.width()
}

/// Marks text with a rule at its foot or through its middle, and drops those rules.
pub(super) fn apply_text_rules(chars: &mut [Char], rules: &mut Vec<Rule>) {
    rules.retain(|rule| {
        if rule.thickness > 3.0 {
            return true;
        }
        let mut under = Vec::new();
        let mut through = Vec::new();
        for (i, c) in chars.iter().enumerate() {
            let x = f64::midpoint(c.x0, c.x1);
            if x < rule.from || x > rule.to {
                continue;
            }
            let below = (rule.at - c.y) / c.size.max(1.0);
            if (0.0..0.28).contains(&below) {
                under.push(i);
            } else if (-0.42..-0.18).contains(&below) {
                through.push(i);
            }
        }
        // A line that goes on far beyond the text separates it from what follows.
        let covers = |list: &[usize]| {
            let left = list.iter().map(|i| chars[*i].x0);
            let right = list.iter().map(|i| chars[*i].x1);
            let written: f64 = left.clone().zip(right.clone()).map(|(a, b)| b - a).sum();
            let spread = right.fold(rule.from, f64::max) - left.fold(rule.to, f64::min);
            let length = rule.to - rule.from;
            written > 0.5 * length && spread > 0.7 * length
        };
        let (under_it, through_it) = (covers(&under), covers(&through));
        for i in under.into_iter().filter(|_| under_it) {
            chars[i].underline = !chars[i].text.trim().is_empty();
        }
        for i in through.into_iter().filter(|_| through_it) {
            chars[i].strike = !chars[i].text.trim().is_empty();
        }
        !(under_it || through_it)
    });
}

/// How a colour looks that lets what is below it show through. Nothing if it cannot be seen.
fn seen_through(
    color: Color,
    opacity: f64,
    area: Option<Rect>,
    items: &PageItems,
) -> Option<Color> {
    if opacity >= 1.0 {
        return Some(color);
    }
    if opacity <= 0.0 {
        return None;
    }
    let below = area.and_then(|r| {
        let (x, y) = (f64::midpoint(r.x0, r.x1), f64::midpoint(r.y0, r.y1));
        let mut fills = items.fills.iter().rev();
        fills.find(|(fill, _)| fill.contains(x, y)).map(|(_, c)| *c)
    });
    let below = below.unwrap_or(Color::WHITE);
    let mix = |top: u8, below: u8| {
        (f64::from(top) * opacity + f64::from(below) * (1.0 - opacity)).round() as u8
    };
    Some(Color::rgb(
        mix(color.r, below.r),
        mix(color.g, below.g),
        mix(color.b, below.b),
    ))
}

fn to_color(space: &Space, args: &[Object]) -> Color {
    let values: Vec<f64> = args.iter().filter_map(number).collect();
    if values.is_empty() {
        return Color::BLACK;
    }
    let [r, g, b] = space.to_rgb(&values);
    Color::rgb(r, g, b)
}

impl TextPosition {
    fn next_line(&mut self, x: f64, y: f64) {
        self.line = Matrix([1.0, 0.0, 0.0, 1.0, x, y]).then(self.line);
        self.matrix = self.line;
    }

    fn advance(&mut self, x: f64) {
        self.matrix = Matrix([1.0, 0.0, 0.0, 1.0, x, 0.0]).then(self.matrix);
    }
}

fn show(
    s: &State<'_>,
    position: &mut TextPosition,
    bytes: &[u8],
    mut replacement: Option<&mut Option<Rc<str>>>,
    items: &mut PageItems,
) {
    let Some(font) = &s.font else {
        return;
    };
    for glyph in font.decode(bytes) {
        let at = position.matrix.then(s.ctm);
        let [a, b, c, d, ..] = at.0;
        let across = a.hypot(b);
        let size = (s.size * c.hypot(d)).abs();
        let mut step = glyph.width * s.size + s.char_spacing;
        if glyph.is_space_code {
            step += s.word_spacing;
        }
        step *= s.scale;
        let ink = (glyph.width * s.size * s.scale * across).abs();
        let (x, y) = at.apply(0.0, s.rise);
        position.advance(step);

        // Text replaced as a whole is attached to its first glyph.
        let text = match &mut replacement {
            Some(whole) => whole.take(),
            None => glyph.text,
        };
        let Some(text) = text else {
            if replacement.is_none() {
                items.unknown_chars += 1;
            } else if let Some(whole) = items.chars.last_mut().filter(|c| (c.y - y).abs() < 0.01) {
                // One of several glyphs for the same text, which is as wide as all of them.
                whole.x1 = whole.x1.max(x + ink);
            }
            continue;
        };
        if s.mode == 3 || s.mode == 7 || s.fill_opacity <= 0.0 {
            items.hidden_text = true;
        }
        if text.is_empty() || !(0.5..2000.0).contains(&size) || !x.is_finite() || !y.is_finite() {
            continue;
        }
        let sign = if s.size < 0.0 { -1.0 } else { 1.0 };
        let angle = (b * sign).atan2(a * sign).to_degrees().round() as i32;
        let mut face = Rc::clone(&font.face);
        if s.mode == 2 && !face.bold {
            Rc::make_mut(&mut face).bold = true;
        }
        let (x0, y) = if angle.abs() <= 2 {
            (x, y)
        } else {
            let (sin, cos) = f64::from(angle).to_radians().sin_cos();
            (x * cos + y * sin, y * cos - x * sin)
        };
        let middle = y - size * 0.3;
        let spot = Rect {
            x0,
            y0: middle,
            x1: x0 + ink,
            y1: middle,
        };
        let c = Char {
            text,
            x0,
            x1: x0 + ink,
            y,
            size,
            face,
            color: s.fill_paint(Some(spot), items).unwrap_or(s.fill),
            underline: false,
            strike: false,
            background: None,
            link: None,
        };
        if angle.abs() <= 2 {
            items.chars.push(c);
        } else {
            items.turned.entry(angle).or_default().push(c);
        }
    }
}

fn place(picture: Option<usize>, ctm: Matrix, items: &mut PageItems) {
    let bounds = Rect::around(
        &[(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].map(|(x, y)| ctm.apply(x, y)),
    );
    let [a, b, c, d, ..] = ctm.0;
    let (width, height) = (a.hypot(b), c.hypot(d));
    let page = items.width.max(items.height);
    if !(1.5..page * 4.0).contains(&width) || !(1.5..page * 4.0).contains(&height) {
        return;
    }
    if bounds.x1 < 0.0 || bounds.y1 < 0.0 || bounds.x0 > items.width || bounds.y0 > items.height {
        return;
    }
    let Some(picture) = picture else {
        items.lost_images += 1;
        return;
    };
    // Pictures are stored upside down relative to the page's direction of y.
    let flipped = a * d - b * c > 0.0;
    items.images.push(PlacedImage {
        picture,
        bounds,
        width,
        height,
        degrees: b.atan2(a).to_degrees(),
        flipped,
    });
}

#[derive(Default)]
struct Part {
    points: Vec<(f64, f64)>,
    curved: bool,
}

impl Part {
    fn bounds(&self) -> Option<Rect> {
        let r = Rect::around(&self.points);
        (r.x0.is_finite() && r.y0.is_finite() && r.x1.is_finite() && r.y1.is_finite()).then_some(r)
    }

    /// Twice the area, negative if it runs the other way round.
    fn area(&self) -> f64 {
        let next = self.points.iter().cycle().skip(1);
        let pairs = self.points.iter().zip(next);
        pairs.map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum()
    }

    fn is_straight(&self) -> bool {
        let level =
            |w: &[(f64, f64)]| (w[0].0 - w[1].0).abs() < 0.3 || (w[0].1 - w[1].1).abs() < 0.3;
        !self.curved && self.points.windows(2).all(level)
    }

    /// Whether it is a small circle.
    fn is_dot(&self, r: &Rect) -> bool {
        let share = self.area().abs() / 2.0 / (r.width() * r.height());
        self.curved && is_small(r) && (0.45..0.85).contains(&share)
    }

    /// Whether it is a box, which may have rounded corners.
    fn is_box(&self, r: &Rect) -> bool {
        if self.curved {
            self.points.len() >= 8
                && r.width().min(r.height()) > 3.0
                && self.area().abs() / 2.0 > 0.85 * r.width() * r.height()
        } else {
            self.points.len() >= 4 && self.is_straight()
        }
    }
}

#[derive(Default)]
struct Path {
    parts: Vec<Part>,
}

/// How a path is painted.
struct Paint {
    fill: Option<Color>,
    /// Overlapping parts cut holes into each other.
    even_odd: bool,
    stroke: Option<(Color, f64)>,
    clip: Option<Rect>,
}

impl Path {
    fn move_to(&mut self, p: (f64, f64)) {
        self.parts.push(Part {
            points: vec![p],
            curved: false,
        });
    }

    fn line_to(&mut self, p: (f64, f64)) {
        match self.parts.last_mut() {
            Some(part) => part.points.push(p),
            None => self.move_to(p),
        }
    }

    fn curve_to(&mut self, p: (f64, f64)) {
        self.line_to(p);
        if let Some(part) = self.parts.last_mut() {
            part.curved = true;
        }
    }

    fn close(&mut self) {
        if let Some(part) = self.parts.last_mut()
            && let Some(first) = part.points.first().copied()
            && part.points.last() != Some(&first)
        {
            part.points.push(first);
        }
    }

    fn bounds(&self) -> Option<Rect> {
        let all = self.parts.iter().filter_map(Part::bounds);
        all.reduce(|a, b| Rect {
            x0: a.x0.min(b.x0),
            y0: a.y0.min(b.y0),
            x1: a.x1.max(b.x1),
            y1: a.y1.max(b.y1),
        })
    }

    /// The sides of a frame that is painted as a box with a hole in it.
    fn frame(&self, even_odd: bool) -> Option<[Rect; 4]> {
        let [outer, inner] = self.parts.as_slice() else {
            return None;
        };
        let (mut a, mut b) = (outer.bounds()?, inner.bounds()?);
        if !outer.is_box(&a) || !inner.is_box(&b) {
            return None;
        }
        if !even_odd && (outer.area() < 0.0) == (inner.area() < 0.0) {
            return None;
        }
        if b.width() > a.width() {
            std::mem::swap(&mut a, &mut b);
        }
        let widths = [b.x0 - a.x0, b.y0 - a.y0, a.x1 - b.x1, a.y1 - b.y1];
        let side = |x0, y0, x1, y1| Rect { x0, y0, x1, y1 };
        widths.iter().all(|w| (-0.1..=8.0).contains(w)).then_some([
            side(a.x0, a.y0, b.x0, a.y1),
            side(a.x0, a.y0, a.x1, b.y0),
            side(b.x1, a.y0, a.x1, a.y1),
            side(a.x0, b.y1, a.x1, a.y1),
        ])
    }

    fn paint(&mut self, paint: &Paint, items: &mut PageItems) {
        let path = std::mem::take(self);
        if paint.fill.is_none() && paint.stroke.is_none() {
            return;
        }
        if let Some(color) = paint.fill
            && let Some(sides) = path.frame(paint.even_odd)
        {
            for side in sides {
                if side.width() > 0.05 && side.height() > 0.05 {
                    add_fill(side, color, paint.clip, items);
                }
            }
        } else {
            for part in &path.parts {
                let Some(r) = part.bounds() else {
                    continue;
                };
                if part.is_box(&r) {
                    if let Some(color) = paint.fill {
                        add_fill(r, color, paint.clip, items);
                    }
                } else if !part.is_straight() {
                    if paint.clip.is_some_and(|clip| clip.common(&r).is_none()) {
                        continue;
                    }
                    let line = paint.stroke.map(|(color, _)| (color, "◦"));
                    match paint.fill.map(|color| (color, "•")).or(line) {
                        Some((color, text)) if part.is_dot(&r) => {
                            items.dots.push((r, color, text));
                        }
                        Some(_) => items.drawings += 1,
                        None => {}
                    }
                }
            }
        }
        let Some((color, thickness)) = paint.stroke else {
            return;
        };
        for part in &path.parts {
            if part.curved && paint.fill.is_none() && part.bounds().is_some_and(|r| part.is_box(&r))
            {
                items.drawings += 1;
            }
            if !part.is_straight() {
                continue;
            }
            for w in part.points.windows(2) {
                let mut r = Rect::around(w);
                if !(r.x0 + r.x1 + r.y0 + r.y1).is_finite() || r.width() < 0.3 && r.height() < 0.3 {
                    continue;
                }
                if let Some(clip) = paint.clip {
                    let half = thickness / 2.0;
                    let room = Rect {
                        x0: clip.x0 - half,
                        y0: clip.y0 - half,
                        x1: clip.x1 + half,
                        y1: clip.y1 + half,
                    };
                    match room.common(&r) {
                        Some(rest) => r = rest,
                        None => continue,
                    }
                }
                let (list, at, from, to) = if r.width() >= r.height() {
                    (&mut items.horizontal, r.y0, r.x0, r.x1)
                } else {
                    (&mut items.vertical, r.x0, r.y0, r.y1)
                };
                list.push(Rule {
                    at,
                    from,
                    to,
                    thickness,
                    color,
                });
            }
        }
    }
}

/// Adds a filled box, or a line if it is thin.
fn add_fill(r: Rect, color: Color, clip: Option<Rect>, items: &mut PageItems) {
    const THIN: f64 = 3.05;
    let r = match clip {
        None => r,
        Some(clip) => match clip.common(&r) {
            // What is cut off entirely leaves an edge of no width.
            Some(rest)
                if (rest.width() > 0.05 || r.width() <= 0.05)
                    && (rest.height() > 0.05 || r.height() <= 0.05) =>
            {
                rest
            }
            _ => return,
        },
    };
    if r.height() <= THIN && (r.width() > r.height() || r.width() <= THIN) {
        // Specks are the dots and dashes of a line.
        items.horizontal.push(Rule {
            at: f64::midpoint(r.y0, r.y1),
            from: r.x0,
            to: r.x1,
            thickness: r.height(),
            color,
        });
    } else if r.width() <= THIN {
        items.vertical.push(Rule {
            at: f64::midpoint(r.x0, r.x1),
            from: r.y0,
            to: r.y1,
            thickness: r.width(),
            color,
        });
    } else {
        items.fills.push((r, color));
    }
}
