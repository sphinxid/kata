//! The layouts a diagram can have, read from `layouts.txt`.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

/// What names of layouts begin with in files, unless they have a longer one of their own.
const URN: &str = "urn:microsoft.com/office/officeart/";

/// One of the entries of `layouts.txt`.
#[derive(
    Copy, Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub struct DiagramLayout(u8);

/// A length of a part: shares of its cell and of the way to the next one.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub(super) struct Len {
    share: f64,
    high: f64,
    wide: f64,
    step: f64,
}

impl Len {
    /// Reads a sum such as `1-0.72h`.
    fn parse(text: &str) -> Option<Self> {
        let mut out = Self::default();
        let mut rest = text;
        while !rest.is_empty() {
            let end = rest[1..].find(['+', '-']).map_or(rest.len(), |n| n + 1);
            let term = &rest[..end];
            rest = &rest[end..];
            let number = term.trim_end_matches(['h', 'w', 'u']);
            let value: f64 = number.trim_start_matches('+').parse().ok()?;
            *match &term[number.len()..] {
                "h" => &mut out.high,
                "w" => &mut out.wide,
                "u" => &mut out.step,
                _ => &mut out.share,
            } += value;
        }
        Some(out)
    }

    pub fn of(self, whole: f64, (w, h): (f64, f64), step: f64) -> f64 {
        self.share * whole + self.high * h + self.wide * w + self.step * step
    }
}

fn four(words: &[&str]) -> Option<[Len; 4]> {
    let mut out = [Len::default(); 4];
    for (n, len) in out.iter_mut().enumerate() {
        *len = Len::parse(words.get(n)?)?;
    }
    Some(out)
}

/// Which text or picture of an entry a part shows.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(super) enum What {
    Nothing,
    Head,
    Below,
    Whole,
    /// The entries below, each in a shape of its own.
    Each,
    Picture,
}

/// A shape of a cell.
#[derive(Clone, Debug)]
pub(super) struct Part {
    pub look: char,
    pub shape: &'static str,
    pub at: [Len; 4],
    pub what: What,
    pub room: Option<[Len; 4]>,
    flags: Vec<&'static str>,
}

impl Part {
    fn parse(words: &[&'static str]) -> Option<Self> {
        let look = words.first()?.chars().next()?;
        let at = four(words.get(2..6)?)?;
        let mut flags: Vec<&'static str> = words[6..].to_vec();
        let what = match flags.first() {
            Some(&"none") => What::Nothing,
            Some(&"head") => What::Head,
            Some(&"below") => What::Below,
            Some(&"whole") => What::Whole,
            Some(&"each") => What::Each,
            Some(&"pic") => What::Picture,
            _ => {
                flags.insert(0, "");
                What::Nothing
            }
        };
        flags.remove(0);
        let room = flags.iter().find_map(|f| f.strip_prefix("room="));
        let room = match room {
            Some(list) => Some(four(&list.split(',').collect::<Vec<_>>())?),
            None => None,
        };
        Some(Self {
            look,
            shape: words.get(1)?,
            at,
            what,
            room,
            flags,
        })
    }

    pub fn has(&self, flag: &str) -> bool {
        self.flags.contains(&flag)
    }

    /// The value of a flag such as `last=rect`.
    pub fn value(&self, name: &str) -> Option<&'static str> {
        let with = self.flags.iter().filter_map(|f| f.split_once('='));
        with.into_iter().find(|(n, _)| *n == name).map(|(_, v)| v)
    }

    /// Whether it is as wide as something is high.
    fn needs_flat_cells(&self) -> bool {
        self.at[0].high != 0.0 || self.at[2].high != 0.0
    }
}

/// How the cells of the entries stand.
#[derive(Clone, Debug, Default)]
pub(super) struct Cells {
    pub kind: &'static str,
    words: Vec<&'static str>,
}

impl Cells {
    pub fn has(&self, word: &str) -> bool {
        self.words.contains(&word)
    }

    pub fn value(&self, name: &str) -> Option<f64> {
        let words = self.words.iter().filter_map(|w| w.split_once('='));
        words
            .into_iter()
            .find(|(n, _)| *n == name)
            .and_then(|(_, v)| v.parse().ok())
    }

    pub fn get(&self, name: &str) -> f64 {
        self.value(name).unwrap_or(0.0)
    }
}

/// What is between two cells.
#[derive(Clone, Debug)]
pub(super) struct Between {
    pub shape: &'static str,
    pub size: [f64; 2],
    /// Below the middle, as a share of the height.
    pub lower: f64,
}

/// How a layout draws its entries.
#[derive(Clone, Debug, Default)]
pub(super) struct Recipe {
    /// Drawn by a function of this name, with some words about how.
    pub own: Vec<&'static str>,
    pub area: Option<[f64; 4]>,
    pub cells: Cells,
    pub places: Vec<[f64; 4]>,
    pub behind: Vec<Part>,
    pub titles: Vec<Part>,
    pub parts: Vec<Part>,
    pub over: Vec<Part>,
    pub boxes: Vec<Part>,
    /// Shape in the middle of a ring, and how large it is seen from a cell.
    pub center: Option<(Part, f64)>,
    pub between: Option<Between>,
    pub spokes: Option<&'static str>,
    /// The cells are for what is below the first entry.
    pub of_first: bool,
    /// Cells are never higher than this share of their width.
    pub flat: bool,
}

/// What is known about a layout.
#[derive(Clone, Debug)]
pub(super) struct LayoutInfo {
    file: &'static str,
    name: &'static str,
    groups: Vec<&'static str>,
    /// Levels of the entries of a new one.
    pub sample: &'static str,
    /// The most cells it can show.
    pub most: usize,
    pub recipe: Recipe,
}

impl LayoutInfo {
    fn parse(head: &'static str) -> Self {
        let mut parts = head.split('|');
        let mut next = || parts.next().unwrap_or("");
        Self {
            file: next(),
            name: next(),
            groups: next().split(',').collect(),
            sample: next(),
            most: usize::MAX,
            recipe: Recipe::default(),
        }
    }

    /// Takes in one line about how it is drawn. `None` if there is something wrong with it.
    fn line(&mut self, line: &'static str) -> Option<()> {
        let words: Vec<&'static str> = line.split_whitespace().collect();
        let numbers = |words: &[&str]| -> Option<Vec<f64>> {
            words.iter().map(|w| w.parse::<f64>().ok()).collect()
        };
        let recipe = &mut self.recipe;
        let rest = words.get(1..)?;
        match *words.first()? {
            "own" => recipe.own = rest.to_vec(),
            "max" => self.most = rest.first()?.parse().ok()?,
            "area" => recipe.area = Some(numbers(rest)?.try_into().ok()?),
            "at" => recipe.places.push(numbers(rest)?.try_into().ok()?),
            "cells" => {
                recipe.of_first = rest.contains(&"of=below");
                recipe.cells = Cells {
                    kind: rest.first()?,
                    words: rest[1..].to_vec(),
                };
            }
            "behind" => recipe.behind.push(Part::parse(rest)?),
            "title" => recipe.titles.push(Part::parse(rest)?),
            "over" => recipe.over.push(Part::parse(rest)?),
            "box" => recipe.boxes.push(Part::parse(rest)?),
            "centre" => {
                let size: f64 = rest.get(2)?.parse().ok()?;
                let part = [rest[0], rest[1], "0", "0", "1", "1", rest.get(3)?];
                recipe.center = Some((Part::parse(&part)?, size));
            }
            "between" => {
                let size = numbers(rest.get(1..3)?)?.try_into().ok()?;
                let lower = rest.get(3).and_then(|w| w.strip_prefix("y="));
                recipe.between = Some(Between {
                    shape: rest[0],
                    size,
                    lower: lower.map_or(Some(0.0), |v| v.parse().ok())?,
                });
            }
            "spokes" => recipe.spokes = Some(rest.first()?),
            _ => {
                let part = Part::parse(&words)?;
                recipe.flat |= part.needs_flat_cells();
                recipe.parts.push(part);
            }
        }
        Some(())
    }
}

/// Reads the table, with the lines that are not right.
fn read(text: &'static str) -> (Vec<LayoutInfo>, Vec<&'static str>) {
    let (mut all, mut wrong) = (Vec::<LayoutInfo>::new(), Vec::new());
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(head) = line.strip_prefix('@') {
            all.push(LayoutInfo::parse(head));
        } else if all.last_mut().is_none_or(|last| last.line(line).is_none()) {
            wrong.push(line);
        }
    }
    for one in &mut all {
        if !one.recipe.places.is_empty() {
            one.most = one.most.min(one.recipe.places.len());
        }
    }
    (all, wrong)
}

const TABLE: &str = include_str!("layouts.txt");

fn table() -> &'static [LayoutInfo] {
    static TABLE_READ: OnceLock<Vec<LayoutInfo>> = OnceLock::new();
    TABLE_READ.get_or_init(|| read(TABLE).0)
}

/// Kinds of layouts, in the order of the dialog.
const GROUPS: [&str; 8] = [
    "List",
    "Process",
    "Cycle",
    "Hierarchy",
    "Relationship",
    "Matrix",
    "Pyramid",
    "Picture",
];

/// The way entries follow each other, in the few words that files have for it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DiagramFlow {
    Rows,
    Across,
    Down,
    Round,
    Tree,
}

impl DiagramLayout {
    pub const BLOCK_LIST: Self = Self(0);
    pub const BULLET_LIST: Self = Self(1);
    pub const COLUMN_LIST: Self = Self(2);
    pub const PROCESS: Self = Self(3);
    pub const DOWN_PROCESS: Self = Self(4);
    pub const ARROW_PROCESS: Self = Self(5);
    pub const CHEVRONS: Self = Self(6);
    pub const EQUATION: Self = Self(7);
    pub const CYCLE: Self = Self(8);
    pub const RADIAL: Self = Self(9);
    pub const ORG_CHART: Self = Self(10);
    pub const HIERARCHY: Self = Self(11);
    pub const SIDE_HIERARCHY: Self = Self(12);
    pub const VENN: Self = Self(13);
    pub const TARGET: Self = Self(14);
    pub const MATRIX: Self = Self(15);
    pub const PYRAMID: Self = Self(16);
    pub const INVERTED_PYRAMID: Self = Self(17);

    pub fn all() -> impl Iterator<Item = Self> {
        (0..table().len()).map(|n| Self(n as u8))
    }

    /// Kinds of layouts with those that belong to them. One layout can be in several.
    pub fn groups() -> &'static [(&'static str, Vec<Self>)] {
        static GROUPED: OnceLock<Vec<(&'static str, Vec<DiagramLayout>)>> = OnceLock::new();
        GROUPED.get_or_init(|| {
            let of = |group| Self::all().filter(move |l| l.info().groups.contains(&group));
            GROUPS.iter().map(|g| (*g, of(*g).collect())).collect()
        })
    }

    /// Layouts that show pictures as their main thing.
    pub fn for_pictures() -> &'static [Self] {
        Self::groups().last().map_or(&[], |g| &g.1)
    }

    pub(super) fn info(self) -> &'static LayoutInfo {
        let all = table();
        &all[usize::from(self.0).min(all.len() - 1)]
    }

    pub fn name(self) -> &'static str {
        self.info().name
    }

    /// Its whole name in files.
    pub fn uri(self) -> String {
        let file = self.info().file;
        if file.starts_with("urn:") {
            file.to_string()
        } else {
            format!("{URN}{file}")
        }
    }

    /// The layout with this name in files, which may have a number at the end.
    pub fn from_uri(uri: &str) -> Option<Self> {
        let name = uri.split('#').next().unwrap_or(uri);
        let name = name.strip_prefix(URN).unwrap_or(name);
        Self::all().find(|l| l.info().file == name)
    }

    /// Its kind as files have it.
    pub fn category(self) -> String {
        self.info().groups[0].to_lowercase()
    }

    pub fn flow(self) -> DiagramFlow {
        let recipe = &self.info().recipe;
        match (recipe.own.first(), recipe.cells.kind) {
            (Some(&("tree" | "table" | "architecture")), _) => DiagramFlow::Tree,
            (_, "row" | "shift" | "stairs") => DiagramFlow::Across,
            (_, "col" | "cover" | "nested" | "bowls") => DiagramFlow::Down,
            (_, "ring" | "wedge") | (Some(&"cycle_matrix"), _) => DiagramFlow::Round,
            _ => DiagramFlow::Rows,
        }
    }

    fn shape_with(self, wanted: impl Fn(&&Part) -> bool) -> &'static str {
        let recipe = &self.info().recipe;
        let mut parts = recipe.parts.iter().chain(&recipe.boxes);
        let shape = parts.find(wanted).map_or("rect", |p| p.shape);
        let name = shape.split(':').next().unwrap_or(shape);
        // Files have no name for those drawn by Kata itself.
        match name {
            "wedge" => "pie",
            "gear" => "gear6",
            "arrowIn" | "arrowOut" => "rightArrow",
            "downChevron" => "chevron",
            "sideTrapezoid" => "trapezoid",
            name => name,
        }
    }

    /// The shape most of the text is in.
    pub fn main_shape(self) -> &'static str {
        self.shape_with(|p| matches!(p.what, What::Whole | What::Head))
    }

    pub fn picture_shape(self) -> &'static str {
        self.shape_with(|p| p.what == What::Picture)
    }

    /// Whether it has places for pictures.
    pub fn has_pictures(self) -> bool {
        let recipe = &self.info().recipe;
        let parts = recipe.parts.iter().chain(&recipe.titles);
        parts.chain(&recipe.boxes).any(|p| p.what == What::Picture)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_has_every_layout_and_no_mistakes() {
        let (all, wrong) = read(TABLE);
        assert_eq!(wrong, Vec::<&str>::new());
        assert_eq!(all.len(), 151);
        for (n, one) in all.iter().enumerate() {
            let name = one.name;
            assert!(!name.is_empty() && !one.sample.is_empty(), "{n}: {name}");
            let drawn = !one.recipe.own.is_empty() || !one.recipe.parts.is_empty();
            assert!(drawn, "{name} says how it is drawn");
            assert!(one.groups.iter().all(|g| GROUPS.contains(g)), "{name}");
            let same = |other: &&LayoutInfo| other.file == one.file || other.name == name;
            assert_eq!(all.iter().filter(same).count(), 1, "{name} is there once");
        }
    }

    #[test]
    fn layouts_are_found_by_their_names_in_files() {
        for (layout, uri) in [
            (DiagramLayout::BLOCK_LIST, "2005/8/layout/default"),
            (DiagramLayout::RADIAL, "2005/8/layout/radial1"),
            (DiagramLayout::ORG_CHART, "2005/8/layout/orgChart1"),
            (DiagramLayout::MATRIX, "2005/8/layout/matrix3"),
            (DiagramLayout::INVERTED_PYRAMID, "2005/8/layout/pyramid3"),
        ] {
            assert_eq!(layout.uri(), format!("{URN}{uri}"));
            assert_eq!(
                DiagramLayout::from_uri(&format!("{URN}{uri}#3")),
                Some(layout)
            );
        }
        let own = "urn:diagrams.loki3.com/BracketList";
        let found = DiagramLayout::from_uri(own).expect("known");
        assert_eq!(
            (found.name(), found.uri().as_str()),
            ("Vertical Bracket List", own)
        );
        assert_eq!(DiagramLayout::from_uri("urn:else"), None);
    }

    #[test]
    fn lengths_are_sums() {
        let len = Len::parse("0.12+1.5h-0.25u").expect("a length");
        assert!((len.of(100.0, (50.0, 10.0), 8.0) - 25.0).abs() < 1e-9);
        assert_eq!(Len::parse("-0.5").map(|l| l.share), Some(-0.5));
        assert_eq!(Len::parse("x"), None);
    }
}
