//! Diagrams of shapes with text (`SmartArt`): a list of entries with levels, drawn in one of
//! several layouts.

use serde::{Deserialize, Serialize};

use super::layouts::DiagramLayout;
use crate::shape::{Fill, Geometry, Line, Tone};
use crate::style::{ColorValue, Theme, ThemeColorSlot};
use kata_primitives::Color;

/// The picture of an entry.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DiagramPicture {
    /// Its name among the pictures of the document.
    pub media_id: String,
    /// Across and down in pixels, or nothing if that is not known.
    pub size: [u32; 2],
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DiagramNode {
    pub text: String,
    /// `0` for the outermost entries.
    pub level: u8,
    /// Stands beside the line from its boss to the others of an organization chart.
    #[serde(default)]
    pub assistant: bool,
    /// Shown by layouts with places for pictures, and kept by the others.
    #[serde(default)]
    pub picture: Option<DiagramPicture>,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DiagramColors {
    /// Outline of the first dark colour, outline of the second, filled with the second.
    Dark(u8),
    /// `0` takes one accent colour after the other, `1..=4` goes from that one plus one to the next.
    Colorful(u8),
    /// An accent colour (`0..6`) as outline, fill, range of shades, shades that come back, or
    /// more and more see-through.
    Accent(u8, u8),
}

impl Default for DiagramColors {
    fn default() -> Self {
        Self::Accent(0, 1)
    }
}

const ACCENTS: [ThemeColorSlot; 6] = [
    ThemeColorSlot::Accent1,
    ThemeColorSlot::Accent2,
    ThemeColorSlot::Accent3,
    ThemeColorSlot::Accent4,
    ThemeColorSlot::Accent5,
    ThemeColorSlot::Accent6,
];

impl DiagramColors {
    pub const DARK: [&'static str; 3] = ["Dark 1 Outline", "Dark 2 Outline", "Dark 2 Fill"];
    pub const COLORFUL: [&'static str; 5] = [
        "Accent Colors",
        "Accent Colors 2 to 3",
        "Accent Colors 3 to 4",
        "Accent Colors 4 to 5",
        "Accent Colors 5 to 6",
    ];
    pub const ACCENT: [&'static str; 5] = [
        "Colored Outline",
        "Colored Fill",
        "Gradient Range",
        "Gradient Loop",
        "Transparent Gradient Range",
    ];

    /// The end of its name in files.
    pub fn id(self) -> String {
        match self {
            Self::Dark(n) => format!("accent0_{}", n + 1),
            Self::Colorful(n) => format!("colorful{}", n + 1),
            Self::Accent(n, kind) => format!("accent{}_{}", n + 1, kind + 1),
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        if let Some(n) = id.strip_prefix("colorful") {
            let n: u8 = n.parse().ok()?;
            return (1..=5).contains(&n).then(|| Self::Colorful(n - 1));
        }
        let (n, kind) = id.strip_prefix("accent")?.split_once('_')?;
        let (n, kind): (u8, u8) = (n.parse().ok()?, kind.parse().ok()?);
        match (n, kind) {
            (0, 1..=3) => Some(Self::Dark(kind - 1)),
            (1..=6, 1..=5) => Some(Self::Accent(n - 1, kind - 1)),
            _ => None,
        }
    }

    pub fn is_outline(self) -> bool {
        matches!(self, Self::Dark(0 | 1) | Self::Accent(_, 0))
    }

    /// The colour of one of several shapes.
    pub fn tone(self, n: usize, count: usize, theme: &Theme) -> Tone {
        let part = if count > 1 {
            n.min(count - 1) as f64 / (count - 1) as f64
        } else {
            0.0
        };
        let slot = |n: usize| Tone::theme(ACCENTS[n % ACCENTS.len()]);
        match self {
            Self::Dark(0) => Tone::theme(ThemeColorSlot::Dark1),
            Self::Dark(_) => Tone::theme(ThemeColorSlot::Dark2),
            Self::Colorful(0) => slot(1 + n % 5),
            Self::Colorful(k) => mixed(
                &slot(usize::from(k)),
                slot(usize::from(k) + 1).resolve(theme),
                part,
                theme,
            ),
            Self::Accent(a, 0 | 1) => slot(usize::from(a)),
            Self::Accent(a, 2) => mixed(&slot(usize::from(a)), Color::WHITE, part * 0.45, theme),
            Self::Accent(a, 3) => {
                let there = 1.0 - (part * 2.0 - 1.0).abs();
                mixed(&slot(usize::from(a)), Color::WHITE, there * 0.45, theme)
            }
            Self::Accent(a, _) => Tone {
                opacity: (900.0 - part * 400.0) as u16,
                ..slot(usize::from(a))
            },
        }
    }
}

/// `part` of the way to another colour.
fn mixed(tone: &Tone, to: Color, part: f64, theme: &Theme) -> Tone {
    if part <= 0.0 {
        return tone.clone();
    }
    let from = tone.resolve(theme);
    let mix = |a: u8, b: u8| (f64::from(a) + (f64::from(b) - f64::from(a)) * part).round() as u8;
    let color = Color::rgb(mix(from.r, to.r), mix(from.g, to.g), mix(from.b, to.b));
    Tone {
        color: ColorValue::Rgb(color),
        opacity: tone.opacity,
    }
}

/// Names of the styles; their number is kept in [`Diagram::style`].
pub const DIAGRAM_STYLES: [&str; 5] = [
    "Simple Fill",
    "White Outline",
    "Subtle Effect",
    "Moderate Effect",
    "Intense Effect",
];

/// A line of text in a shape.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DiagramText {
    pub text: String,
    /// `0` without a bullet, further in with every step.
    pub bullet: u8,
    /// In hundredths of a point.
    pub size: u32,
    pub bold: bool,
    pub tone: Tone,
}

/// A shape of the finished drawing. Places are in EMU from the corner of the frame.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DiagramShape {
    /// The entry it stands for.
    pub node: Option<usize>,
    pub frame: [i64; 4],
    /// In 60000ths of a degree.
    pub turn: i32,
    pub flip: [bool; 2],
    pub geometry: Geometry,
    pub fill: Fill,
    pub line: Option<Line>,
    pub text: Vec<DiagramText>,
    /// Where the text goes, unless it is the whole frame.
    pub room: Option<[i64; 4]>,
    /// The text starts at the top left instead of being in the middle.
    pub from_top: bool,
    /// How far the text is turned about the middle of its room, in 60000ths of a degree. The
    /// turn of the shape does not matter for it.
    #[serde(default)]
    pub text_turn: i32,
}

/// The drawing another program saved with a diagram.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DrawnDiagram {
    pub shapes: Vec<DiagramShape>,
    /// The frame it was made for.
    pub size: [i64; 2],
}

/// Definitions Kata does not know, as they were in the file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct OwnDefinitions {
    pub layout: Option<String>,
    pub colors: Option<String>,
    pub style: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Diagram {
    pub nodes: Vec<DiagramNode>,
    /// For a layout Kata does not know, one that is like it.
    pub layout: DiagramLayout,
    pub colors: DiagramColors,
    /// Place in [`DIAGRAM_STYLES`].
    pub style: u8,
    /// From right to left.
    pub reversed: bool,
    /// Shown until something is changed.
    pub drawn: Option<DrawnDiagram>,
    #[serde(default)]
    pub own: OwnDefinitions,
    /// The relationship of the part it was read from.
    pub origin: Option<String>,
}

/// Where a new entry goes, seen from the chosen one.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum AddPlace {
    After,
    Before,
    Above,
    Below,
    Assistant,
}

/// What text without words shows in the drawing.
pub const EMPTY_ENTRY: &str = "[Text]";
const STEP: &str = "    ";
const DEEPEST: u8 = 6;

impl Diagram {
    pub fn sample(layout: DiagramLayout) -> Self {
        let node = |level| DiagramNode {
            level,
            ..DiagramNode::default()
        };
        let nodes = layout.info().sample.bytes().map(|b| match b {
            b'a' => DiagramNode {
                assistant: true,
                ..node(1)
            },
            level => node(level.saturating_sub(b'0')),
        });
        let nodes = nodes.collect();
        Self {
            nodes,
            layout,
            ..Self::default()
        }
    }

    /// A graphic made from pictures.
    pub fn of_pictures(layout: DiagramLayout, mut nodes: Vec<DiagramNode>) -> Self {
        // Some layouts have one main picture, or a title, with others beside it.
        let recipe = &layout.info().recipe;
        if recipe.of_first {
            let mut once = recipe
                .titles
                .iter()
                .chain(&recipe.behind)
                .chain(&recipe.over);
            if !once.any(|part| part.what == super::layouts::What::Picture) {
                nodes.insert(0, DiagramNode::default());
            }
            nodes.iter_mut().skip(1).for_each(|n| n.level = 1);
        }
        Self {
            nodes,
            layout,
            ..Self::default()
        }
    }

    /// Whether the picture of an entry can be seen in the drawing.
    pub fn shows_picture_of(&self, n: usize, theme: &Theme) -> bool {
        let Some(picture) = self.nodes.get(n).and_then(|node| node.picture.as_ref()) else {
            return false;
        };
        let shapes = self.shapes(theme, [5_486_400, 3_200_400]);
        shapes.iter().any(
            |s| matches!(&s.fill, Fill::Picture { media_id, .. } if *media_id == picture.media_id),
        )
    }

    /// Forgets the drawing that came with the file, as it is no longer right.
    fn changed(&mut self) {
        self.drawn = None;
    }

    pub fn set_layout(&mut self, layout: DiagramLayout) {
        self.layout = layout;
        self.own.layout = None;
        self.changed();
    }

    pub fn set_colors(&mut self, colors: DiagramColors) {
        self.colors = colors;
        self.own.colors = None;
        self.changed();
    }

    pub fn set_style(&mut self, style: u8) {
        self.style = style;
        self.own.style = None;
        self.changed();
    }

    pub fn turn_around(&mut self) {
        self.reversed = !self.reversed;
        self.changed();
    }

    /// Back to the look a new diagram has.
    pub fn reset(&mut self) {
        self.set_colors(DiagramColors::default());
        self.set_style(0);
        self.reversed = false;
    }

    /// How many shapes the layout has room for, if some entries are not shown because of that.
    pub fn too_few_places(&self) -> Option<usize> {
        let info = self.layout.info();
        let level = u8::from(info.recipe.of_first);
        let shown = self.nodes.iter().filter(|n| n.level == level).count();
        (shown > info.most).then_some(info.most)
    }

    /// The names of all pictures it shows.
    pub fn media(&self) -> impl Iterator<Item = &str> {
        let own = self.nodes.iter().filter_map(|n| n.picture.as_ref());
        let own = own.map(|p| p.media_id.as_str());
        let drawn = self.drawn.iter().flat_map(|d| &d.shapes);
        own.chain(drawn.filter_map(|s| match &s.fill {
            Fill::Picture { media_id, .. } => Some(media_id.as_str()),
            _ => None,
        }))
    }

    /// Uses the picture `new` wherever `old` was used.
    pub fn rename_media(&mut self, old: &str, new: &str) {
        let own = self.nodes.iter_mut().filter_map(|n| n.picture.as_mut());
        let own = own.map(|p| &mut p.media_id);
        let drawn = self.drawn.iter_mut().flat_map(|d| &mut d.shapes);
        let drawn = drawn.filter_map(|s| match &mut s.fill {
            Fill::Picture { media_id, .. } => Some(media_id),
            _ => None,
        });
        for name in own.chain(drawn).filter(|n| *n == old) {
            *name = new.to_string();
        }
    }

    pub fn set_picture(&mut self, n: usize, picture: Option<DiagramPicture>) {
        if let Some(node) = self.nodes.get_mut(n) {
            node.picture = picture;
            self.changed();
        }
    }

    /// The entry after the last one below this.
    pub fn end_of(&self, n: usize) -> usize {
        let level = self.nodes.get(n).map_or(0, |node| node.level);
        let below = self.nodes.iter().skip(n + 1);
        n + 1 + below.take_while(|node| node.level > level).count()
    }

    pub fn parent_of(&self, n: usize) -> Option<usize> {
        let level = self.nodes.get(n)?.level;
        (0..n).rev().find(|m| self.nodes[*m].level < level)
    }

    /// The entry of the same level before this one.
    fn before(&self, n: usize) -> Option<usize> {
        let level = self.nodes.get(n)?.level;
        let found = (0..n).rev().find(|m| self.nodes[*m].level <= level)?;
        (self.nodes[found].level == level).then_some(found)
    }

    /// Adds an entry and gives its place.
    pub fn add(&mut self, from: Option<usize>, place: AddPlace) -> usize {
        self.changed();
        let from = from.filter(|n| *n < self.nodes.len());
        let Some(n) = from.or_else(|| self.nodes.len().checked_sub(1)) else {
            self.nodes.push(DiagramNode::default());
            return 0;
        };
        let level = self.nodes[n].level;
        let end = self.end_of(n);
        let (at, level) = match place {
            AddPlace::After => (end, level),
            AddPlace::Before => (n, level),
            AddPlace::Above => {
                for node in &mut self.nodes[n..end] {
                    node.level += 1;
                }
                (n, level)
            }
            AddPlace::Below => (end, level + 1),
            AddPlace::Assistant => (n + 1, level + 1),
        };
        let node = DiagramNode {
            level,
            assistant: place == AddPlace::Assistant,
            ..DiagramNode::default()
        };
        self.nodes.insert(at, node);
        at
    }

    pub fn remove(&mut self, n: usize) {
        if n >= self.nodes.len() {
            return;
        }
        self.changed();
        let end = self.end_of(n);
        self.nodes.remove(n);
        // What was below moves up.
        for node in &mut self.nodes[n..end - 1] {
            node.level -= 1;
        }
    }

    /// Moves an entry with everything below it one level out or in. Says whether it could.
    pub fn shift(&mut self, n: usize, inwards: bool) -> bool {
        let possible = match self.nodes.get(n) {
            None => false,
            Some(node) if inwards => node.level < DEEPEST && self.before(n).is_some(),
            Some(node) => node.level > 0,
        };
        if possible {
            self.changed();
            let end = self.end_of(n);
            for node in &mut self.nodes[n..end] {
                node.level = if inwards {
                    node.level + 1
                } else {
                    node.level - 1
                };
                node.assistant = false;
            }
        }
        possible
    }

    /// Changes places with the entry before or after it. Gives the new place.
    pub fn reorder(&mut self, n: usize, down: bool) -> Option<usize> {
        let end = self.end_of(n);
        if down {
            let next = self.nodes.get(end)?;
            if next.level != self.nodes[n].level {
                return None;
            }
            let far = self.end_of(end);
            self.nodes[n..far].rotate_left(end - n);
            self.changed();
            Some(n + far - end)
        } else {
            let before = self.before(n)?;
            self.nodes[before..end].rotate_right(end - n);
            self.changed();
            Some(before)
        }
    }

    /// The entries as lines of text, further in with every level.
    pub fn outline(&self) -> String {
        let lines = self
            .nodes
            .iter()
            .map(|node| format!("{}{}", STEP.repeat(usize::from(node.level)), node.text));
        lines.collect::<Vec<_>>().join("\n")
    }

    /// Takes the entries from lines of text; spaces or tabs at the start make a level.
    pub fn set_outline(&mut self, text: &str) {
        let old = std::mem::take(&mut self.nodes);
        let written: Vec<&str> = text.split('\n').map(str::trim).collect();
        let mut taken = vec![false; old.len()];
        let mut deepest = 0;
        for (n, line) in text.split('\n').enumerate() {
            let text = line.trim_start();
            let lead = &line[..line.len() - text.len()];
            let spaces: usize = lead.chars().map(|c| if c == '\t' { 4 } else { 1 }).sum();
            let level = (spaces.div_ceil(4) as u8).min(deepest);
            deepest = (level + 1).min(DEEPEST);
            let before = old.get(n).filter(|o| o.level == level);
            let text = text.trim_end();
            // A picture stays with its words, or else in its line.
            let same = |i: &usize| !text.is_empty() && old[*i].text == text && !taken[*i];
            let here = Some(n).filter(|i| *i < old.len());
            let from = here.filter(same).or_else(|| (0..old.len()).find(same));
            let moved = |o: &DiagramNode| !o.text.is_empty() && written.contains(&o.text.trim());
            let from = from.or(here.filter(|i| !taken[*i] && !moved(&old[*i])));
            if let Some(i) = from {
                taken[i] = true;
            }
            self.nodes.push(DiagramNode {
                text: text.to_string(),
                level,
                assistant: before.is_some_and(|o| o.assistant),
                picture: from.and_then(|i| old[i].picture.clone()),
            });
        }
        if self.nodes != old {
            self.changed();
        }
    }

    /// Drops lines without text that were left at the end while typing.
    pub fn trim_end(&mut self) {
        let empty = |n: &DiagramNode| n.text.is_empty();
        if self.nodes.iter().all(empty) {
            return;
        }
        while self.nodes.last().is_some_and(empty) {
            self.nodes.pop();
        }
    }

    /// Notes the frame a drawing from a file was made for. One Kata would draw the same way is
    /// not kept, so that it adapts to another size.
    pub fn settle(&mut self, theme: &Theme, size: [i64; 2]) {
        if let Some(drawn) = &mut self.drawn {
            drawn.size = size;
            if self.own == OwnDefinitions::default()
                && self.drawn.as_ref().map(|d| &d.shapes)
                    == Some(&super::arrange::arrange(self, theme, size))
            {
                self.drawn = None;
            }
        }
    }

    /// The finished drawing for a frame of this size in EMU.
    pub fn shapes(&self, theme: &Theme, size: [i64; 2]) -> Vec<DiagramShape> {
        let Some(drawn) = &self.drawn else {
            return super::arrange::arrange(self, theme, size);
        };
        let mut shapes = drawn.shapes.clone();
        if drawn.size != size && drawn.size.iter().all(|v| *v > 0) {
            let factor = [0, 1].map(|n| size[n] as f64 / drawn.size[n] as f64);
            let text = factor[0].min(factor[1]);
            for shape in &mut shapes {
                for frame in std::iter::once(&mut shape.frame).chain(&mut shape.room) {
                    for (n, v) in frame.iter_mut().enumerate() {
                        *v = (*v as f64 * factor[n % 2]).round() as i64;
                    }
                }
                for line in &mut shape.text {
                    line.size = (f64::from(line.size) * text).round() as u32;
                }
            }
        }
        shapes
    }
}

/// Colours of shapes in one diagram.
pub(super) struct Look<'a> {
    pub theme: &'a Theme,
    colors: DiagramColors,
    style: u8,
}

impl<'a> Look<'a> {
    pub fn new(diagram: &Diagram, theme: &'a Theme) -> Self {
        Self {
            theme,
            colors: diagram.colors,
            style: diagram.style,
        }
    }

    pub fn tone(&self, n: usize, count: usize) -> Tone {
        self.colors.tone(n, count, self.theme)
    }

    /// Fill, outline and colour of the text of a main shape.
    pub fn node(&self, n: usize, count: usize) -> (Fill, Option<Line>, Tone) {
        let tone = self.tone(n, count);
        let (light, dark) = (
            Tone::theme(ThemeColorSlot::Light1),
            Tone::theme(ThemeColorSlot::Dark1),
        );
        if self.colors.is_outline() {
            return (Fill::Solid(light), Some(Line::new(tone, 1.0)), dark);
        }
        let to = |to: Color, part: f64| mixed(&tone, to, part, self.theme);
        let fade = |a: Tone, b: Tone| {
            Fill::Gradient(crate::shape::Gradient {
                stops: vec![
                    crate::shape::GradientStop { at: 0, tone: a },
                    crate::shape::GradientStop { at: 1000, tone: b },
                ],
                kind: crate::shape::GradientKind::Linear { angle: 5_400_000 },
            })
        };
        match self.style {
            1 => (
                Fill::Solid(tone),
                Some(Line::new(light.clone(), 3.0)),
                light,
            ),
            2 => (
                fade(to(Color::WHITE, 0.72), to(Color::WHITE, 0.45)),
                Some(Line::new(tone.clone(), 0.5)),
                dark,
            ),
            3 => (fade(to(Color::WHITE, 0.18), tone.clone()), None, light),
            4 => (
                fade(to(Color::WHITE, 0.12), to(Color::BLACK, 0.28)),
                Some(Line::new(to(Color::BLACK, 0.3), 0.5)),
                light,
            ),
            _ => (
                Fill::Solid(tone),
                Some(Line::new(light.clone(), 1.0)),
                light,
            ),
        }
    }

    /// The same for a light shape behind or below a main one.
    pub fn soft(&self, n: usize, count: usize) -> (Fill, Option<Line>, Tone) {
        let tone = self.tone(n, count);
        let dark = Tone::theme(ThemeColorSlot::Dark1);
        if self.colors.is_outline() {
            let light = Tone::theme(ThemeColorSlot::Light1);
            return (Fill::Solid(light), Some(Line::new(tone, 1.0)), dark);
        }
        let pale = mixed(&tone, Color::WHITE, 0.72, self.theme);
        (Fill::Solid(pale.clone()), Some(Line::new(pale, 1.0)), dark)
    }

    /// Arrows between shapes.
    pub fn arrow(&self, n: usize, count: usize) -> Fill {
        Fill::Solid(mixed(&self.tone(n, count), Color::WHITE, 0.55, self.theme))
    }
}
