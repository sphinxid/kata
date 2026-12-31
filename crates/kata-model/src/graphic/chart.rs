//! Charts and the table behind them.

use serde::{Deserialize, Serialize};

use crate::shape::{Fill, Line, Tone};
use crate::style::{ColorValue, ThemeColorSlot};

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ChartKind {
    #[default]
    Column,
    Bar,
    Line,
    Area,
    Pie,
    Doughnut,
    Scatter,
    Bubble,
    Radar,
    /// The highest, lowest and last price, perhaps with the first one and the volume.
    Stock,
    Surface,
    /// Small slices are shown once more beside the pie.
    OfPie,
    Treemap,
    Sunburst,
    Histogram,
    BoxWhisker,
    Waterfall,
    Funnel,
}

impl ChartKind {
    /// Whether it came with Office 2016 and is saved in the format of that time.
    pub fn is_new(self) -> bool {
        matches!(
            self,
            Self::Treemap
                | Self::Sunburst
                | Self::Histogram
                | Self::BoxWhisker
                | Self::Waterfall
                | Self::Funnel
        )
    }

    /// Whether its labels have several levels.
    pub fn is_tree(self) -> bool {
        matches!(self, Self::Treemap | Self::Sunburst)
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Stacking {
    #[default]
    None,
    Stacked,
    Percent,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ChartType {
    pub kind: ChartKind,
    pub stacking: Stacking,
    /// A mark at every point of a line.
    pub markers: bool,
    /// Lines between the points.
    pub lines: bool,
    pub smooth: bool,
    /// Which of the forms of a kind. Columns, bars, lines, areas and bubbles: 1 is solid, 2 has
    /// the series one behind the other, [`Self::COMBINED`] and [`Self::COMBINED_2`] are columns
    /// with a line. Stocks: 1 with the first price, 2 with the volume, 3 with both. Surfaces: 1
    /// only lines, 2 from above, 3 both. Pies: 1 solid; beside a pie: 1 a bar. Histograms: 1 for
    /// Pareto.
    #[serde(default)]
    pub form: u8,
}

impl Default for ChartType {
    fn default() -> Self {
        Self::new(ChartKind::Column, Stacking::None)
    }
}

impl ChartType {
    const fn new(kind: ChartKind, stacking: Stacking) -> Self {
        Self {
            kind,
            stacking,
            markers: false,
            lines: true,
            smooth: false,
            form: 0,
        }
    }

    pub const COMBINED: u8 = 10;
    pub const COMBINED_2: u8 = 11;

    const fn formed(mut self, form: u8) -> Self {
        self.form = form;
        self
    }

    const fn points(kind: ChartKind, markers: bool, lines: bool, smooth: bool) -> Self {
        Self {
            kind,
            stacking: Stacking::None,
            markers,
            lines,
            smooth,
            form: 0,
        }
    }

    const fn marked(mut self) -> Self {
        self.markers = true;
        self
    }

    /// The types to choose from, by group.
    pub const ALL: [(&'static str, &'static [(&'static str, Self)]); 18] = {
        use ChartKind as K;
        use Stacking as S;
        const fn new(kind: ChartKind, stacking: Stacking) -> ChartType {
            ChartType::new(kind, stacking)
        }
        [
            (
                "Column",
                &[
                    ("Clustered Column", new(K::Column, S::None)),
                    ("Stacked Column", new(K::Column, S::Stacked)),
                    ("100% Stacked Column", new(K::Column, S::Percent)),
                    ("3-D Clustered Column", new(K::Column, S::None).formed(1)),
                    ("3-D Stacked Column", new(K::Column, S::Stacked).formed(1)),
                    (
                        "3-D 100% Stacked Column",
                        new(K::Column, S::Percent).formed(1),
                    ),
                    ("3-D Column", new(K::Column, S::None).formed(2)),
                ],
            ),
            (
                "Line",
                &[
                    ("Line", new(K::Line, S::None)),
                    ("Stacked Line", new(K::Line, S::Stacked)),
                    ("100% Stacked Line", new(K::Line, S::Percent)),
                    ("Line with Markers", new(K::Line, S::None).marked()),
                    (
                        "Stacked Line with Markers",
                        new(K::Line, S::Stacked).marked(),
                    ),
                    (
                        "100% Stacked Line with Markers",
                        new(K::Line, S::Percent).marked(),
                    ),
                    ("3-D Line", new(K::Line, S::None).formed(2)),
                ],
            ),
            (
                "Pie",
                &[
                    ("Pie", new(K::Pie, S::None)),
                    ("3-D Pie", new(K::Pie, S::None).formed(1)),
                    ("Pie of Pie", new(K::OfPie, S::None)),
                    ("Bar of Pie", new(K::OfPie, S::None).formed(1)),
                ],
            ),
            ("Doughnut", &[("Doughnut", new(K::Doughnut, S::None))]),
            (
                "Bar",
                &[
                    ("Clustered Bar", new(K::Bar, S::None)),
                    ("Stacked Bar", new(K::Bar, S::Stacked)),
                    ("100% Stacked Bar", new(K::Bar, S::Percent)),
                    ("3-D Clustered Bar", new(K::Bar, S::None).formed(1)),
                    ("3-D Stacked Bar", new(K::Bar, S::Stacked).formed(1)),
                    ("3-D 100% Stacked Bar", new(K::Bar, S::Percent).formed(1)),
                ],
            ),
            (
                "Area",
                &[
                    ("Area", new(K::Area, S::None)),
                    ("Stacked Area", new(K::Area, S::Stacked)),
                    ("100% Stacked Area", new(K::Area, S::Percent)),
                    ("3-D Area", new(K::Area, S::None).formed(2)),
                    ("3-D Stacked Area", new(K::Area, S::Stacked).formed(1)),
                    ("3-D 100% Stacked Area", new(K::Area, S::Percent).formed(1)),
                ],
            ),
            (
                "X Y (Scatter)",
                &[
                    ("Scatter", ChartType::points(K::Scatter, true, false, false)),
                    (
                        "Scatter with Smooth Lines and Markers",
                        ChartType::points(K::Scatter, true, true, true),
                    ),
                    (
                        "Scatter with Smooth Lines",
                        ChartType::points(K::Scatter, false, true, true),
                    ),
                    (
                        "Scatter with Straight Lines and Markers",
                        ChartType::points(K::Scatter, true, true, false),
                    ),
                    (
                        "Scatter with Straight Lines",
                        ChartType::points(K::Scatter, false, true, false),
                    ),
                ],
            ),
            (
                "Bubble",
                &[
                    ("Bubble", new(K::Bubble, S::None)),
                    ("3-D Bubble", new(K::Bubble, S::None).formed(1)),
                ],
            ),
            (
                "Radar",
                &[
                    ("Radar", ChartType::points(K::Radar, false, true, false)),
                    (
                        "Radar with Markers",
                        ChartType::points(K::Radar, true, true, false),
                    ),
                    (
                        "Filled Radar",
                        ChartType::points(K::Radar, false, false, false),
                    ),
                ],
            ),
            (
                "Stock",
                &[
                    ("High-Low-Close", new(K::Stock, S::None)),
                    ("Open-High-Low-Close", new(K::Stock, S::None).formed(1)),
                    ("Volume-High-Low-Close", new(K::Stock, S::None).formed(2)),
                    (
                        "Volume-Open-High-Low-Close",
                        new(K::Stock, S::None).formed(3),
                    ),
                ],
            ),
            (
                "Surface",
                &[
                    ("3-D Surface", new(K::Surface, S::None)),
                    ("Wireframe 3-D Surface", new(K::Surface, S::None).formed(1)),
                    ("Contour", new(K::Surface, S::None).formed(2)),
                    ("Wireframe Contour", new(K::Surface, S::None).formed(3)),
                ],
            ),
            ("Treemap", &[("Treemap", new(K::Treemap, S::None))]),
            ("Sunburst", &[("Sunburst", new(K::Sunburst, S::None))]),
            (
                "Histogram",
                &[
                    ("Histogram", new(K::Histogram, S::None)),
                    ("Pareto", new(K::Histogram, S::None).formed(1)),
                ],
            ),
            (
                "Box & Whisker",
                &[("Box and Whisker", new(K::BoxWhisker, S::None))],
            ),
            ("Waterfall", &[("Waterfall", new(K::Waterfall, S::None))]),
            ("Funnel", &[("Funnel", new(K::Funnel, S::None))]),
            (
                "Combo",
                &[
                    (
                        "Clustered Column - Line",
                        new(K::Column, S::None).formed(Self::COMBINED),
                    ),
                    (
                        "Clustered Column - Line on Secondary Axis",
                        new(K::Column, S::None).formed(Self::COMBINED_2),
                    ),
                ],
            ),
        ]
    };

    /// Group and place in it.
    pub fn place(&self) -> (usize, usize) {
        for (g, (_, types)) in Self::ALL.iter().enumerate() {
            if let Some(n) = types.iter().position(|(_, t)| t == self) {
                return (g, n);
            }
        }
        let same = |(_, types): &(&str, &[(&str, Self)])| types[0].1.kind == self.kind;
        (Self::ALL.iter().position(same).unwrap_or(0), 0)
    }

    pub fn name(&self) -> &'static str {
        let (group, n) = self.place();
        Self::ALL[group].1[n].0
    }

    /// Whether every slice has a colour of its own.
    pub fn is_round(&self) -> bool {
        matches!(
            self.kind,
            ChartKind::Pie | ChartKind::Doughnut | ChartKind::OfPie
        )
    }

    /// Whether it has two axes.
    pub fn has_axes(&self) -> bool {
        !self.is_round() && !self.kind.is_tree()
    }

    /// Whether it is drawn as if it were solid.
    pub fn is_solid(&self) -> bool {
        let solid = matches!(
            self.kind,
            ChartKind::Column | ChartKind::Bar | ChartKind::Line | ChartKind::Area
        );
        solid && matches!(self.form, 1 | 2)
    }

    /// Whether both directions count, so that the first column holds numbers.
    pub fn is_xy(&self) -> bool {
        matches!(self.kind, ChartKind::Scatter | ChartKind::Bubble)
    }
}

/// A row of values with a name. Values stay as they were typed; what is no number is a gap.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ChartSeries {
    pub name: String,
    pub values: Vec<String>,
    /// Places to the right, if they are not those of the chart.
    pub xs: Vec<String>,
    /// Sizes of bubbles.
    pub sizes: Vec<String>,
    /// `None` takes a colour from the colours of the chart.
    pub fill: Option<Tone>,
    /// Drawn as a line among columns.
    pub as_line: bool,
    /// Counts on an axis of its own on the right.
    pub second_axis: bool,
}

impl ChartSeries {
    pub fn new(name: &str, values: &[&str]) -> Self {
        Self {
            name: name.into(),
            values: values.iter().map(|v| (*v).to_string()).collect(),
            ..Self::default()
        }
    }

    pub fn value(&self, n: usize) -> Option<f64> {
        number(self.values.get(n)?)
    }
}

/// Reads a number the way it is typed: with a percent sign, spaces or thousands separators.
pub fn number(text: &str) -> Option<f64> {
    let text = text.trim();
    let (text, share) = match text.strip_suffix('%') {
        Some(rest) => (rest.trim(), 0.01),
        None => (text, 1.0),
    };
    let plain: String = text.chars().filter(|c| *c != ',' && *c != ' ').collect();
    let plain = plain.trim_start_matches(['$', '€', '£', '¥']);
    let value: f64 = plain.parse().ok()?;
    // Beyond that, sums and squares are no numbers any more.
    (value.abs() < 1e100).then_some(value * share)
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ChartPlace {
    Right,
    Left,
    Top,
    #[default]
    Bottom,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LabelPlace {
    /// Where the kind of chart has them usually
    #[default]
    Usual,
    Center,
    InsideEnd,
    InsideBase,
    OutsideEnd,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ChartLabels {
    pub value: bool,
    pub percent: bool,
    pub category: bool,
    pub series: bool,
    pub place: LabelPlace,
}

impl Default for ChartLabels {
    fn default() -> Self {
        Self {
            value: true,
            percent: false,
            category: false,
            series: false,
            place: LabelPlace::Usual,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ChartAxis {
    pub hidden: bool,
    pub title: Option<String>,
    pub gridlines: bool,
    /// Ends of the scale; empty for what fits.
    pub min: String,
    pub max: String,
    /// Such as `0.00` or `0%`; empty for `General`.
    pub format: String,
    pub reversed: bool,
}

/// What a column of the table behind a chart holds, by the number of the series.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ChartColumn {
    /// Labels of a level around the usual ones, from the outermost.
    Outer(usize),
    Labels,
    Places(usize),
    Values(usize),
    Sizes(usize),
}

/// The colours that series take in turn.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ChartColors {
    /// The accents of the theme, in one of four orders.
    Colorful(u8),
    /// Shades of one accent (`0..6`), from dark to light.
    Shades(u8),
}

impl Default for ChartColors {
    fn default() -> Self {
        Self::Colorful(0)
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

impl ChartColors {
    pub const ALL: [(Self, &'static str); 10] = [
        (Self::Colorful(0), "Colorful Palette 1"),
        (Self::Colorful(1), "Colorful Palette 2"),
        (Self::Colorful(2), "Colorful Palette 3"),
        (Self::Colorful(3), "Colorful Palette 4"),
        (Self::Shades(0), "Monochromatic Palette 1"),
        (Self::Shades(1), "Monochromatic Palette 2"),
        (Self::Shades(2), "Monochromatic Palette 3"),
        (Self::Shades(3), "Monochromatic Palette 4"),
        (Self::Shades(4), "Monochromatic Palette 5"),
        (Self::Shades(5), "Monochromatic Palette 6"),
    ];

    /// The colour of one of `count` series.
    pub fn tone(self, n: usize, count: usize) -> Tone {
        let theme = |slot, tint, shade| Tone::solid(ColorValue::Theme { slot, tint, shade });
        match self {
            Self::Colorful(order) => {
                let order: [usize; 6] = match order {
                    0 => [0, 1, 2, 3, 4, 5],
                    1 => [0, 2, 4, 1, 3, 5],
                    2 => [1, 3, 5, 0, 2, 4],
                    _ => [5, 4, 3, 2, 1, 0],
                };
                let slot = ACCENTS[order[n % 6]];
                // Further rounds are darker, then lighter.
                match n / 6 % 3 {
                    0 => theme(slot, None, None),
                    1 => theme(slot, None, Some(153)),
                    _ => theme(slot, Some(153), None),
                }
            }
            Self::Shades(accent) => {
                let slot = ACCENTS[usize::from(accent) % 6];
                let at = if count > 1 {
                    n.min(count - 1) as f64 / (count - 1) as f64
                } else {
                    0.4
                };
                // From 55% shade over the colour itself to 55% tint
                let keep = |v: f64| Some((v * 255.0).round() as u8);
                if at < 0.4 {
                    theme(slot, None, keep(0.55 + 0.45 * at / 0.4))
                } else if at > 0.4 {
                    theme(slot, keep(1.0 - 0.55 * (at - 0.4) / 0.6), None)
                } else {
                    theme(slot, None, None)
                }
            }
        }
    }
}

/// How the values of a histogram are put together.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ChartBins {
    #[default]
    Automatic,
    Width(String),
    Count(u32),
}

/// What only some kinds of charts have.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ChartMore {
    /// Levels of labels around the usual ones, from the outermost.
    pub outer: Vec<Vec<String>>,
    /// The columns of a waterfall that start at the bottom.
    pub totals: Vec<u32>,
    pub bins: ChartBins,
    /// Values above or below go together; empty for none.
    pub overflow: String,
    pub underflow: String,
    /// The median counts for the quartiles.
    pub inclusive: bool,
    pub mean_marks: bool,
    pub mean_line: bool,
    pub outliers: bool,
    pub inner_points: bool,
    /// How many slices are beside the pie, 0 for a third of them.
    pub split: u32,
}

impl Default for ChartMore {
    fn default() -> Self {
        Self {
            outer: Vec::new(),
            totals: Vec::new(),
            bins: ChartBins::Automatic,
            overflow: String::new(),
            underflow: String::new(),
            inclusive: false,
            mean_marks: true,
            mean_line: false,
            outliers: true,
            inner_points: false,
            split: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Chart {
    pub kind: ChartType,
    pub title: Option<String>,
    /// Labels along the axis, or the places to the right of a scatter chart.
    pub categories: Vec<String>,
    pub series: Vec<ChartSeries>,
    /// Colours of single slices or columns, by their number.
    pub points: Vec<(u32, Tone)>,
    pub legend: Option<ChartPlace>,
    pub labels: Option<ChartLabels>,
    /// The axis with the categories, and the one with the values.
    pub across: ChartAxis,
    pub up: ChartAxis,
    pub colors: ChartColors,
    pub background: Fill,
    pub border: Option<Line>,
    /// Light text for a dark background.
    pub light_text: bool,
    /// Size of the text in half points.
    pub text_size: u16,
    /// Room between columns in percent of their width.
    pub gap: u16,
    /// How far columns of one group cover each other, in percent.
    pub overlap: i8,
    /// Size of the hole of a doughnut in percent.
    pub hole: u8,
    #[serde(default)]
    pub more: ChartMore,
    /// The relationship of the part it was read from. That is kept as it is until the chart
    /// says something else.
    pub origin: Option<String>,
}

impl Default for Chart {
    fn default() -> Self {
        Self {
            kind: ChartType::ALL[0].1[0].1,
            title: None,
            categories: Vec::new(),
            series: Vec::new(),
            points: Vec::new(),
            legend: Some(ChartPlace::Bottom),
            labels: None,
            across: ChartAxis::default(),
            up: ChartAxis {
                gridlines: true,
                ..ChartAxis::default()
            },
            colors: ChartColors::default(),
            background: Fill::Solid(Tone::theme(ThemeColorSlot::Light1)),
            border: None,
            light_text: false,
            text_size: 18,
            gap: 219,
            overlap: -27,
            hole: 75,
            more: ChartMore::default(),
            origin: None,
        }
    }
}

impl Chart {
    /// A chart of this type with numbers to start from.
    pub fn sample(kind: ChartType) -> Self {
        let text = |items: &[&str]| items.iter().map(|s| (*s).to_string()).collect();
        let mut chart = Self {
            title: Some("Chart Title".into()),
            ..Self::default()
        };
        if kind.kind == ChartKind::OfPie {
            chart.title = Some("Sales".into());
            chart.categories = text(&["1st Qtr", "2nd Qtr", "3rd Qtr", "4th Qtr"]);
            chart.series = vec![ChartSeries::new("Sales", &["58", "23", "10", "9"])];
        } else if chart.newer_sample(kind) {
            // Its numbers are in place.
        } else if kind.is_round() {
            chart.title = Some("Sales".into());
            chart.categories = text(&["1st Qtr", "2nd Qtr", "3rd Qtr", "4th Qtr"]);
            chart.series = vec![ChartSeries::new("Sales", &["8.2", "3.2", "1.4", "1.2"])];
        } else if kind.is_xy() {
            chart.title = Some("Y-Values".into());
            chart.categories = text(&["0.7", "1.8", "2.6"]);
            let mut series = ChartSeries::new("Y-Values", &["2.7", "3.2", "0.8"]);
            if kind.kind == ChartKind::Bubble {
                series.sizes = text(&["10", "4", "8"]);
            }
            chart.series = vec![series];
            chart.legend = None;
        } else if kind.kind == ChartKind::Radar {
            chart.categories = text(&["Speed", "Price", "Service", "Quality", "Choice"]);
            chart.series = vec![
                ChartSeries::new("Series 1", &["32", "32", "28", "12", "15"]),
                ChartSeries::new("Series 2", &["12", "12", "12", "21", "28"]),
            ];
        } else {
            chart.categories = text(&["Category 1", "Category 2", "Category 3", "Category 4"]);
            chart.series = vec![
                ChartSeries::new("Series 1", &["4.3", "2.5", "3.5", "4.5"]),
                ChartSeries::new("Series 2", &["2.4", "4.4", "1.8", "2.8"]),
                ChartSeries::new("Series 3", &["2", "2", "3", "5"]),
            ];
        }
        chart.set_type(kind);
        chart
    }

    /// Fills in numbers for the kinds that need special ones.
    fn newer_sample(&mut self, kind: ChartType) -> bool {
        let text = |items: &str| items.split('|').map(str::to_string).collect::<Vec<_>>();
        let series = |name: &str, items: &str| ChartSeries {
            name: name.into(),
            values: text(items),
            ..ChartSeries::default()
        };
        match kind.kind {
            ChartKind::Stock => {
                self.categories = text("1/5|1/6|1/7|1/8|1/9");
                if kind.form >= 2 {
                    self.series.push(series("Volume", "70|120|150|135|148"));
                }
                if kind.form % 2 == 1 {
                    self.series.push(series("Open", "44|25|38|50|34"));
                }
                self.series.push(series("High", "55|57|57|58|58"));
                self.series.push(series("Low", "11|12|13|11|25"));
                self.series.push(series("Close", "32|35|34|35|43"));
            }
            ChartKind::Surface => {
                self.categories = text("Category 1|Category 2|Category 3|Category 4");
                self.series = vec![
                    series("Series 1", "4.3|2.5|3.5|4.5"),
                    series("Series 2", "2.4|4.4|1.8|2.8"),
                    series("Series 3", "2|2|3|5"),
                ];
            }
            ChartKind::Treemap | ChartKind::Sunburst => {
                self.more.outer = vec![
                    text(
                        "Branch 1|Branch 1|Branch 1|Branch 1|Branch 1|Branch 2|Branch 2|Branch 2|Branch 2|Branch 3|Branch 3|Branch 3|Branch 3",
                    ),
                    text(
                        "Stem 1|Stem 1|Stem 1|Stem 2|Stem 2|Stem 3|Stem 3|Stem 4|Stem 4|Stem 5|Stem 5|Stem 6|Stem 6",
                    ),
                ];
                self.categories = text(
                    "Leaf 1|Leaf 2|Leaf 3|Leaf 4|Leaf 5|Leaf 6|Leaf 7|Leaf 8|Leaf 9|Leaf 10|Leaf 11|Leaf 12|Leaf 13",
                );
                self.series = vec![series("Series1", "22|12|18|87|88|17|14|25|16|24|89|16|19")];
            }
            ChartKind::Histogram if kind.form == 1 => {
                self.categories = text("Reason 1|Reason 2|Reason 3|Reason 4|Reason 5|Reason 6");
                self.series = vec![series("Series1", "44|31|12|20|8|5")];
            }
            ChartKind::Histogram => {
                self.categories = vec![String::new(); 30];
                self.series = vec![series(
                    "Series1",
                    "1|3|3|3|7|7|8|9|10|12|15|16|16|17|18|19|20|23|25|26|28|30|33|36|40|41|46|50|53|59",
                )];
            }
            ChartKind::BoxWhisker => {
                self.categories = text(
                    "Category 1|Category 1|Category 1|Category 1|Category 1|Category 2|Category 2|Category 2|Category 2|Category 2",
                );
                self.series = vec![
                    series("Series1", "-7|-3|5|8|21|-10|3|11|14|40"),
                    series("Series2", "-3|1|7|13|22|4|9|12|18|31"),
                    series("Series3", "-24|2|11|14|28|1|6|10|19|24"),
                ];
            }
            ChartKind::Waterfall => {
                self.categories = text(
                    "Category 1|Category 2|Category 3|Category 4|Category 5|Category 6|Category 7|Category 8",
                );
                self.series = vec![series("Series1", "100|20|50|-40|130|-60|70|140")];
                self.more.totals = vec![4, 7];
            }
            ChartKind::Funnel => {
                self.categories = text("Stage 1|Stage 2|Stage 3|Stage 4|Stage 5");
                self.series = vec![series("Series1", "500|425|200|150|100")];
                self.legend = None;
            }
            _ => return false,
        }
        true
    }

    /// Changes the type and what goes with it, and keeps the numbers.
    pub fn set_type(&mut self, kind: ChartType) {
        let only_names = ChartLabels {
            value: false,
            category: true,
            ..ChartLabels::default()
        };
        if kind.kind.is_tree() {
            self.labels = self.labels.or(Some(only_names));
        } else if matches!(kind.kind, ChartKind::Waterfall | ChartKind::Funnel) {
            self.labels = Some(self.labels.filter(|l| l.value).unwrap_or_default());
        } else if self.kind.kind.is_new() && !kind.kind.is_new() {
            self.labels = None;
        }
        if !kind.kind.is_tree() {
            self.more.outer.clear();
        }
        if kind.kind != ChartKind::Waterfall {
            self.more.totals.clear();
        }
        if kind.kind.is_new() {
            // Only boxes stand in groups, and their colours are those of the series.
            for series in &mut self.series {
                series.sizes.clear();
                series.xs.clear();
            }
            self.across.reversed = false;
            self.up.reversed = false;
        }
        let xy = kind.is_xy();
        if xy && !self.kind.is_xy() && self.categories.iter().any(|c| number(c).is_none()) {
            // Words cannot be places; they are counted.
            for (n, category) in self.categories.iter_mut().enumerate() {
                *category = (n + 1).to_string();
            }
        }
        if kind.kind == ChartKind::Bubble {
            for series in &mut self.series {
                if series.sizes.is_empty() {
                    series.sizes = vec!["1".into(); series.values.len()];
                }
            }
        }
        let was = std::mem::replace(&mut self.kind, kind);
        let bars = matches!(kind.kind, ChartKind::Column | ChartKind::Bar);
        let stacked = kind.stacking != Stacking::None;
        (self.gap, self.overlap) = match (bars, stacked) {
            (true, true) => (150, 100),
            (true, false) if kind.kind == ChartKind::Bar => (182, 0),
            (true, false) => (219, -27),
            _ if kind.kind == ChartKind::Histogram => (0, 0),
            _ if kind.kind == ChartKind::Waterfall => (50, 0),
            _ if kind.kind == ChartKind::BoxWhisker => (100, 0),
            _ if kind.kind == ChartKind::Funnel => (6, 0),
            _ => (219, 0),
        };
        if kind.is_solid() {
            (self.gap, self.overlap) = (150, 0);
        }
        if kind.kind == ChartKind::OfPie {
            self.gap = 100;
        }
        self.across.gridlines = xy;
        if (kind.kind == ChartKind::Funnel) != (was.kind == ChartKind::Funnel) {
            // Its bars are read by their labels.
            self.up.hidden = kind.kind == ChartKind::Funnel;
        }
        if kind.has_axes() {
            self.up.gridlines = kind.kind != ChartKind::Funnel;
        }
        let combined = matches!(kind.form, ChartType::COMBINED | ChartType::COMBINED_2);
        if kind.kind != ChartKind::Column || kind.is_solid() || combined {
            for series in &mut self.series {
                series.as_line = false;
                series.second_axis = false;
            }
        }
        if combined
            && self.series.len() > 1
            && let Some(last) = self.series.last_mut()
        {
            last.as_line = true;
            last.second_axis = kind.form == ChartType::COMBINED_2;
        }
        self.settle_combination();
    }

    /// Notes whether there is a line among the columns.
    pub fn settle_combination(&mut self) {
        if self.kind.kind != ChartKind::Column || self.kind.is_solid() {
            return;
        }
        let lines = self.series.iter().filter(|s| s.as_line).count();
        let second = self.series.iter().any(|s| s.as_line && s.second_axis);
        let plain = self.kind.stacking == Stacking::None;
        self.kind.form = match (lines, second) {
            (1.., false) if plain => ChartType::COMBINED,
            (1.., true) if plain => ChartType::COMBINED_2,
            _ => 0,
        };
    }

    /// The levels of the labels of one entry, up to where it ends.
    fn path(&self, n: usize, before: &[String]) -> Vec<String> {
        let levels = self
            .more
            .outer
            .iter()
            .chain(std::iter::once(&self.categories));
        let own: Vec<&str> = levels.map(|l| l.get(n).map_or("", |t| t.trim())).collect();
        let last = own.iter().rposition(|t| !t.is_empty());
        let mut out: Vec<String> = Vec::new();
        for (level, text) in own.iter().enumerate().take(last.map_or(0, |l| l + 1)) {
            // An empty cell says the same as the one above it.
            out.push(if text.is_empty() {
                before.get(level).cloned().unwrap_or_default()
            } else {
                (*text).to_string()
            });
        }
        if out.is_empty() {
            out.push((n + 1).to_string());
        }
        out
    }

    /// The entries of a treemap or sunburst with those below them.
    pub fn tree(&self) -> Vec<ChartBranch> {
        let mut out = Vec::new();
        let Some(series) = self.series.first() else {
            return out;
        };
        let mut before = Vec::new();
        for n in 0..series.values.len() {
            let path = self.path(n, &before);
            if let Some(value) = series.value(n).filter(|v| *v > 0.0) {
                ChartBranch::add(&mut out, &path, value, n);
            }
            before = path;
        }
        out
    }

    /// The numbers of a series, by the labels they belong to.
    pub fn by_label(&self, series: usize) -> Vec<(String, Vec<(usize, f64)>)> {
        let mut out: Vec<(String, Vec<(usize, f64)>)> = Vec::new();
        for label in &self.categories {
            if !out.iter().any(|(have, _)| have == label.trim()) && !label.trim().is_empty() {
                out.push((label.trim().to_string(), Vec::new()));
            }
        }
        if out.is_empty() {
            out.push((String::new(), Vec::new()));
        }
        let Some(series) = self.series.get(series) else {
            return out;
        };
        let mut at = 0;
        for n in 0..series.values.len() {
            let label = self.categories.get(n).map_or("", |t| t.trim());
            if let Some(found) = out.iter().position(|(have, _)| have == label) {
                at = found;
            }
            if let Some(value) = series.value(n) {
                out[at].1.push((n, value));
            }
        }
        out
    }

    /// The columns of a histogram: what they are called, and how high they are.
    pub fn histogram(&self) -> Vec<(String, f64)> {
        let sorted = |mut out: Vec<(String, f64)>| {
            if self.kind.form == 1 {
                out.sort_by(|a, b| b.1.total_cmp(&a.1));
            }
            out
        };
        if self.categories.iter().any(|c| !c.trim().is_empty()) {
            let all = self.by_label(0).into_iter();
            let sums = all.map(|(name, v)| (name, v.iter().map(|v| v.1).sum()));
            return sorted(sums.collect());
        }
        let Some(series) = self.series.first() else {
            return Vec::new();
        };
        let values = (0..series.values.len()).filter_map(|n| series.value(n));
        let mut values: Vec<f64> = values.collect();
        values.sort_by(f64::total_cmp);
        let (Some(&low), Some(&high)) = (values.first(), values.last()) else {
            return Vec::new();
        };
        let under = number(&self.more.underflow);
        let over = number(&self.more.overflow).filter(|o| under.is_none_or(|u| *o > u));
        let start = under.unwrap_or(low);
        let end = over.unwrap_or(high).max(start);
        let count = values.len() as f64;
        let mean = values.iter().sum::<f64>() / count;
        let spread = values.iter().map(|v| (v - mean).powi(2)).sum::<f64>();
        let spread = (spread / (count - 1.0).max(1.0)).sqrt();
        let width = match &self.more.bins {
            ChartBins::Width(text) => number(text).filter(|w| *w > 0.0),
            ChartBins::Count(n) => Some((end - start) / f64::from((*n).max(1))),
            ChartBins::Automatic => None,
        };
        let width = width.unwrap_or_else(|| {
            // Scott's rule, to two digits
            let raw = 3.49 * spread / count.cbrt();
            let digit = 10_f64.powf(raw.max(1e-300).log10().floor() - 1.0);
            (raw / digit).ceil() * digit
        });
        let width = if width.is_finite() && width > 0.0 {
            width.max((end - start) / 1000.0)
        } else {
            1.0
        };
        let bins = (((end - start) / width - 1e-9).ceil().max(1.0) as usize).min(1000);
        let digits = (2.0 - width.log10().floor()).clamp(0.0, 6.0) as usize;
        let show = |v: f64| {
            let text = format!("{v:.digits$}");
            if text.contains('.') {
                text.trim_end_matches('0').trim_end_matches('.').to_string()
            } else {
                text
            }
        };
        let mut out = Vec::new();
        if let Some(under) = under {
            let n = values.iter().filter(|v| **v <= under).count();
            out.push((format!("\u{2264} {}", show(under)), n as f64));
        }
        for n in 0..bins {
            let (from, to) = (start + width * n as f64, start + width * (n + 1) as f64);
            let first = n == 0 && under.is_none();
            let slack = width * 1e-9;
            let inside = |v: &&f64| {
                let above = **v > from + slack || (first && **v >= from - slack);
                above && **v <= to + slack && over.is_none_or(|o| **v <= o)
            };
            let lead = if first { '[' } else { '(' };
            let name = format!("{lead}{}, {}]", show(from), show(to));
            out.push((name, values.iter().filter(inside).count() as f64));
        }
        if let Some(over) = over {
            let n = values.iter().filter(|v| **v > over).count();
            out.push((format!("> {}", show(over)), n as f64));
        }
        sorted(out)
    }

    /// What a box shows of these numbers.
    pub fn box_of(&self, values: &[f64]) -> Option<ChartBox> {
        let mut sorted = values.to_vec();
        sorted.sort_by(f64::total_cmp);
        let count = sorted.len();
        if count == 0 {
            return None;
        }
        let at = |share: f64| {
            let place = if self.more.inclusive {
                share * (count - 1) as f64
            } else {
                share * (count + 1) as f64 - 1.0
            };
            let place = place.clamp(0.0, (count - 1) as f64);
            let (low, part) = (place.floor() as usize, place.fract());
            let high = (low + 1).min(count - 1);
            sorted[low] + (sorted[high] - sorted[low]) * part
        };
        let (low, median, high) = (at(0.25), at(0.5), at(0.75));
        let reach = (high - low) * 1.5;
        let near = |v: &&f64| **v >= low - reach && **v <= high + reach;
        let inside = sorted.iter().filter(near);
        let ends = inside.fold((low, high), |(a, b), v| (a.min(*v), b.max(*v)));
        Some(ChartBox {
            quartiles: [low, median, high],
            ends,
            mean: sorted.iter().sum::<f64>() / count as f64,
        })
    }

    /// Where the columns of a waterfall start and end.
    pub fn waterfall(&self) -> Vec<Option<(f64, f64)>> {
        let Some(series) = self.series.first() else {
            return Vec::new();
        };
        let mut now = 0.0;
        let part = |n: usize| {
            let v = series.value(n)?;
            let from = if self.more.totals.contains(&(n as u32)) {
                0.0
            } else {
                now
            };
            now = from + v;
            Some((from, now))
        };
        (0..series.values.len()).map(part).collect()
    }

    /// How many slices are shown beside the pie.
    pub fn beside_pie(&self) -> usize {
        let count = self.series.first().map_or(0, |s| s.values.len());
        let own = match self.more.split {
            0 => count.div_ceil(3),
            n => n as usize,
        };
        own.min(count.saturating_sub(1))
    }

    /// Labels and values change places.
    pub fn turn_table(&mut self) {
        let columns: Vec<String> = self.series.iter().map(|s| s.name.clone()).collect();
        let rows = self.categories.iter().enumerate();
        let series: Vec<ChartSeries> = rows
            .map(|(n, name)| ChartSeries {
                name: name.clone(),
                values: self
                    .series
                    .iter()
                    .map(|s| s.values.get(n).cloned().unwrap_or_default())
                    .collect(),
                ..ChartSeries::default()
            })
            .collect();
        if series.is_empty() || columns.is_empty() {
            return;
        }
        self.categories = columns;
        self.series = series;
        self.points.clear();
    }

    /// How many different colours there are.
    pub fn color_count(&self) -> usize {
        if self.kind.kind.is_tree() {
            self.tree().len()
        } else if self.kind.kind == ChartKind::Waterfall {
            3
        } else if self.kind.is_round() {
            let values = self.series.iter().map(|s| s.values.len()).max();
            self.categories.len().max(values.unwrap_or(0))
        } else {
            self.series.len()
        }
    }

    /// The colour of a series, or of a slice of it.
    pub fn tone(&self, series: usize, point: usize) -> Tone {
        if self.kind.kind.is_tree() || self.kind.kind == ChartKind::Waterfall {
            // Here `point` is the branch, or whether it goes up, goes down or is a sum.
            return self.colors.tone(point.min(1_000), self.color_count());
        }
        let own = self.points.iter().find(|(n, _)| *n as usize == point);
        let alone = self.kind.is_round() || self.series.len() == 1;
        if let Some((_, tone)) = own.filter(|_| alone) {
            return tone.clone();
        }
        let n = if self.kind.is_round() { point } else { series };
        let own = self.series.get(series).and_then(|s| s.fill.clone());
        own.filter(|_| !self.kind.is_round())
            .unwrap_or_else(|| self.colors.tone(n, self.color_count()))
    }

    /// What the columns of the table hold.
    pub fn columns(&self) -> Vec<ChartColumn> {
        let bubbles = self.kind.kind == ChartKind::Bubble;
        let own = self.kind.is_xy() && self.series.iter().any(|s| !s.xs.is_empty());
        let mut out = Vec::new();
        if self.kind.kind.is_tree() {
            out.extend((0..self.more.outer.len()).map(ChartColumn::Outer));
        }
        if !own {
            out.push(ChartColumn::Labels);
        }
        for n in 0..self.series.len() {
            if own {
                out.push(ChartColumn::Places(n));
            }
            out.push(ChartColumn::Values(n));
            if bubbles {
                out.push(ChartColumn::Sizes(n));
            }
        }
        out
    }

    /// The table as it is typed: a line with the names, then one for each label.
    pub fn table(&self) -> (Vec<String>, Vec<Vec<String>>) {
        let columns = self.columns();
        let head = columns.iter().map(|column| match column {
            ChartColumn::Outer(_) => String::new(),
            ChartColumn::Labels if !self.kind.is_xy() => String::new(),
            ChartColumn::Labels | ChartColumn::Places(_) => "X-Values".into(),
            ChartColumn::Values(n) => self.series[*n].name.clone(),
            ChartColumn::Sizes(_) => "Size".into(),
        });
        let cells = |column: &ChartColumn| match column {
            ChartColumn::Outer(n) => &self.more.outer[*n],
            ChartColumn::Labels => &self.categories,
            ChartColumn::Places(n) => &self.series[*n].xs,
            ChartColumn::Values(n) => &self.series[*n].values,
            ChartColumn::Sizes(n) => &self.series[*n].sizes,
        };
        let rows = columns.iter().map(|c| cells(c).len()).max().unwrap_or(0);
        let row = |n: usize| {
            let row = columns.iter().map(|c| cells(c).get(n).cloned());
            row.map(Option::unwrap_or_default).collect()
        };
        (head.collect(), (0..rows).map(row).collect())
    }

    /// Takes over a changed table. Empty lines and columns are left out.
    pub fn set_table(&mut self, head: &[String], rows: &[Vec<String>]) {
        let used = |row: &Vec<String>| row.iter().any(|c| !c.trim().is_empty());
        let lines = rows.iter().rposition(used).map_or(0, |n| n + 1);
        let cells = |n: usize| -> Vec<String> {
            let cell = |row: &Vec<String>| row.get(n).map_or("", |c| c.trim()).to_string();
            rows[..lines].iter().map(cell).collect()
        };
        let is_label = |c: &&ChartColumn| matches!(c, ChartColumn::Outer(_) | ChartColumn::Labels);
        let labels = self.columns().iter().filter(is_label).count();
        let own = labels == 0;
        let bubbles = self.kind.kind == ChartKind::Bubble;
        let step = 1 + usize::from(own) + usize::from(bubbles);
        let mut series = Vec::new();
        for (n, at) in (labels..head.len()).step_by(step).enumerate() {
            let at = at + usize::from(own);
            let name = head.get(at).map_or("", |h| h.trim()).to_string();
            let values = cells(at);
            if name.is_empty() && values.iter().all(String::is_empty) {
                continue;
            }
            let old = self.series.get(n).cloned().unwrap_or_default();
            series.push(ChartSeries {
                name,
                values,
                sizes: if bubbles { cells(at + 1) } else { Vec::new() },
                xs: if own { cells(at - 1) } else { Vec::new() },
                ..old
            });
        }
        self.categories = if own { Vec::new() } else { cells(labels - 1) };
        self.more.outer = (0..labels.saturating_sub(1)).map(cells).collect();
        self.more.totals.retain(|n| (*n as usize) < lines);
        self.series = series;
        self.points.retain(|(n, _)| (*n as usize) < lines);
    }
}

/// An entry of a treemap or sunburst.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChartBranch {
    pub name: String,
    /// Of all that is in it.
    pub value: f64,
    /// The line of the table it was found in first.
    pub row: usize,
    pub parts: Vec<Self>,
}

impl ChartBranch {
    fn add(all: &mut Vec<Self>, path: &[String], value: f64, row: usize) {
        let Some((first, rest)) = path.split_first() else {
            return;
        };
        let at = all.iter().position(|b| b.name == *first);
        let at = at.unwrap_or_else(|| {
            all.push(Self {
                name: first.clone(),
                row,
                ..Self::default()
            });
            all.len() - 1
        });
        all[at].value += value;
        Self::add(&mut all[at].parts, rest, value, row);
    }

    pub fn depth(&self) -> usize {
        1 + self.parts.iter().map(Self::depth).max().unwrap_or(0)
    }
}

/// A box with its whiskers.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ChartBox {
    pub quartiles: [f64; 3],
    /// The last values that are no outliers.
    pub ends: (f64, f64),
    pub mean: f64,
}

/// The letters of a column.
pub fn column_name(mut column: usize) -> String {
    let mut out = String::new();
    loop {
        out.insert(0, char::from(b'A' + (column % 26) as u8));
        if column < 26 {
            return out;
        }
        column = column / 26 - 1;
    }
}

/// Shows a number in a format such as `#,##0.00`, `0%` or `General`.
pub fn shown_number(value: f64, format: &str) -> String {
    // `[$€-407]` stands for a sign of a currency; others are colours and conditions.
    let mut own = String::new();
    let mut rest = format.split(';').next().unwrap_or("");
    while let Some((before, inside)) = rest.split_once('[') {
        own.push_str(before);
        let (inside, after) = inside.split_once(']').unwrap_or((inside, ""));
        let sign = inside.strip_prefix('$').unwrap_or("");
        own.push_str(sign.split('-').next().unwrap_or(""));
        rest = after;
    }
    own.push_str(rest);
    let format = own.as_str();
    let plain = |v: f64| {
        let text = format!("{v:.10}");
        let text = text.trim_end_matches('0').trim_end_matches('.');
        if text == "-0" { "0" } else { text }.to_string()
    };
    if format.is_empty() || format.eq_ignore_ascii_case("general") {
        return plain(value);
    }
    let digits = |c: char| matches!(c, '0' | '#' | '?' | ',' | '.');
    let (Some(start), Some(end)) = (format.find(digits), format.rfind(digits)) else {
        return plain(value);
    };
    let (lead, core, tail) = (&format[..start], &format[start..=end], &format[end + 1..]);
    let share = lead.contains('%') || tail.contains('%');
    let value = if share { value * 100.0 } else { value };
    let places = core.split_once('.').map_or("", |p| p.1);
    let most = places.chars().filter(|c| matches!(c, '0' | '#' | '?'));
    let (most, least) = (most.count(), places.matches('0').count());
    // Halves are rounded up, not to the next even number.
    let shift = 10_f64.powi(most.min(12) as i32);
    let mut text = format!("{:.most$}", (value.abs() * shift).round() / shift);
    if let Some(dot) = text.find('.') {
        while text.len() > dot + 1 + least && text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    let whole = core.split('.').next().unwrap_or("");
    if whole.contains(',') {
        let end = text.find('.').unwrap_or(text.len());
        let mut at = end;
        while at > 3 {
            at -= 3;
            text.insert(at, ',');
        }
    }
    let around = |part: &str| -> String {
        let part = part.replace("_)", " ").replace("_(", "");
        let shown = |c: &char| !matches!(c, '"' | '\\' | '*' | '_' | '(' | ')');
        part.chars().filter(shown).collect()
    };
    let nothing = text.chars().all(|c| matches!(c, '0' | '.' | ','));
    let sign = if value < 0.0 && !nothing { "-" } else { "" };
    format!("{sign}{}{text}{}", around(lead), around(tail))
}

/// Ends of a scale and the step between its marks, all of them even numbers.
pub fn nice_scale(low: f64, high: f64, marks: f64) -> (f64, f64, f64) {
    let (mut low, mut high) = (low.min(high), low.max(high));
    // Without any values the ends are the wrong way around, as far apart as can be.
    if !(high - low).is_finite() {
        return (0.0, 1.0, 0.2);
    }
    if high - low < f64::EPSILON * high.abs().max(1.0) {
        (low, high) = match high {
            h if h > 0.0 => (0.0, h),
            h if h < 0.0 => (h, 0.0),
            _ => (0.0, 1.0),
        };
    }
    let range = high - low;
    // Values far from zero do not start there.
    if low > 0.0 && range / high > 1.0 / 6.0 {
        low = 0.0;
    } else if high < 0.0 && range / low.abs() > 1.0 / 6.0 {
        high = 0.0;
    }
    let top = if high > 0.0 {
        high + (high - low) * 0.05
    } else {
        0.0
    };
    let bottom = if low < 0.0 {
        low - (high - low) * 0.05
    } else if low > 0.0 {
        low - range / 2.0
    } else {
        0.0
    };
    let raw = (top - bottom) / marks.max(1.0);
    let size = 10_f64.powf(raw.log10().floor());
    let steps = [1.0, 2.0, 5.0, 10.0].into_iter();
    let mut steps = steps.map(|s| s * size).filter(|s| *s >= raw * 0.999);
    let step = steps.next().unwrap_or(10.0 * size);
    (
        (bottom / step).floor() * step,
        (top / step).ceil() * step,
        step,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_shown_in_their_format() {
        for (value, format, wanted) in [
            (4.5, "", "4.5"),
            (1234.5, "#,##0.00", "1,234.50"),
            (-1234.5, "#,##0", "-1,235"),
            (0.256, "0%", "26%"),
            (0.256, "0.0%", "25.6%"),
            (3.0, "0.##", "3"),
            (12.0, "\"$\"#,##0.00_)", "$12.00 "),
            (7.0, "[$€-407] 0.0", "€ 7.0"),
            (1_234_567.0, "#,##0", "1,234,567"),
        ] {
            assert_eq!(shown_number(value, format), wanted, "{value} {format}");
        }
        assert_eq!(number(" 1,250.5 "), Some(1250.5));
        assert_eq!(number("12%"), Some(0.12));
        assert_eq!(number("n/a"), None);
    }

    #[test]
    fn scales_end_at_even_numbers() {
        assert_eq!(nice_scale(1.8, 5.0, 5.6), (0.0, 6.0, 1.0));
        assert_eq!(nice_scale(0.0, 100.0, 6.0), (0.0, 120.0, 20.0));
        assert_eq!(nice_scale(0.0, 0.0, 5.0).0, 0.0);
        let (low, high, step) = nice_scale(-3.0, 8.0, 6.0);
        assert!(low <= -3.0 && high >= 8.0 && step > 0.0);
        let (low, ..) = nice_scale(980.0, 1000.0, 5.0);
        assert!(low > 0.0, "values far from zero do not start there");
        assert!(nice_scale(f64::NAN, 1.0, 5.0).1 > 0.0);
    }

    #[test]
    fn the_newer_kinds_count_as_office_does() {
        let of = |group: usize, n: usize| Chart::sample(ChartType::ALL[group].1[n].1);
        let named = |name: &str| {
            let at = ChartType::ALL.iter().position(|g| g.0 == name);
            at.expect("there is one")
        };
        let tree = of(named("Treemap"), 0);
        let branches = tree.tree();
        let sizes: Vec<f64> = branches.iter().map(|b| b.value).collect();
        assert_eq!(sizes, [227.0, 72.0, 148.0]);
        assert_eq!((branches[0].depth(), branches[0].parts.len()), (3, 2));
        // Empty cells go on with what is above them.
        let mut short = tree.clone();
        for level in &mut short.more.outer {
            let mut before = String::new();
            for cell in level {
                if *cell == before {
                    cell.clear();
                } else {
                    before.clone_from(cell);
                }
            }
        }
        assert_eq!(short.tree(), branches);

        let water = of(named("Waterfall"), 0).waterfall();
        assert_eq!(water[3], Some((170.0, 130.0)));
        assert_eq!(water[4], Some((0.0, 130.0)));
        assert_eq!(water[7], Some((0.0, 140.0)));

        let mut many = of(named("Histogram"), 0);
        let all: f64 = many.histogram().iter().map(|b| b.1).sum();
        assert_eq!(all, 30.0);
        many.more.bins = ChartBins::Width("10".into());
        many.more.underflow = "10".into();
        many.more.overflow = "40".into();
        let bins = many.histogram();
        let names: Vec<&str> = bins.iter().map(|b| b.0.as_str()).collect();
        assert_eq!(
            names,
            ["\u{2264} 10", "(10, 20]", "(20, 30]", "(30, 40]", "> 40"]
        );
        let counts: Vec<f64> = bins.iter().map(|b| b.1).collect();
        assert_eq!(counts, [9.0, 8.0, 5.0, 3.0, 5.0]);
        let pareto = of(named("Histogram"), 1).histogram();
        assert!(pareto.windows(2).all(|p| p[0].1 >= p[1].1));

        let mut boxes = of(named("Box & Whisker"), 0);
        let values = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 30.0];
        let found = boxes.box_of(&values).expect("there are values");
        assert_eq!(found.quartiles, [2.5, 5.0, 7.5]);
        assert_eq!(found.ends, (1.0, 8.0));
        boxes.more.inclusive = true;
        let found = boxes.box_of(&values).expect("there are values");
        assert_eq!(found.quartiles, [3.0, 5.0, 7.0]);
        assert!(boxes.box_of(&[]).is_none());

        let sums: Vec<usize> = (1..8)
            .map(|count| {
                let mut pie = of(2, 2);
                pie.series[0].values = vec!["1".into(); count];
                pie.beside_pie()
            })
            .collect();
        assert_eq!(sums, [0, 1, 1, 2, 2, 2, 3]);
    }

    #[test]
    fn a_table_goes_in_and_out() {
        for (_, types) in ChartType::ALL {
            for (name, kind) in types {
                let chart = Chart::sample(*kind);
                assert_eq!(chart.kind.name(), *name);
                let (head, rows) = chart.table();
                let mut other = chart.clone();
                other.set_table(&head, &rows);
                assert_eq!(other, chart, "{name}");
            }
        }
        let mut chart = Chart::sample(ChartType::default());
        chart.turn_table();
        assert_eq!(chart.series.len(), 4);
        assert_eq!(chart.series[1].values, ["2.5", "4.4", "2"]);
        // Words become numbers for a scatter chart.
        chart.set_type(ChartType::ALL[6].1[0].1);
        assert_eq!(chart.categories, ["1", "2", "3"]);
    }
}
