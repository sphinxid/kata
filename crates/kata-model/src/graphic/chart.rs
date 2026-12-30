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
        }
    }

    const fn points(kind: ChartKind, markers: bool, lines: bool, smooth: bool) -> Self {
        Self {
            kind,
            stacking: Stacking::None,
            markers,
            lines,
            smooth,
        }
    }

    const fn marked(mut self) -> Self {
        self.markers = true;
        self
    }

    /// The types to choose from, by group.
    pub const ALL: [(&'static str, &'static [(&'static str, Self)]); 9] = {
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
                ],
            ),
            ("Pie", &[("Pie", new(K::Pie, S::None))]),
            ("Doughnut", &[("Doughnut", new(K::Doughnut, S::None))]),
            (
                "Bar",
                &[
                    ("Clustered Bar", new(K::Bar, S::None)),
                    ("Stacked Bar", new(K::Bar, S::Stacked)),
                    ("100% Stacked Bar", new(K::Bar, S::Percent)),
                ],
            ),
            (
                "Area",
                &[
                    ("Area", new(K::Area, S::None)),
                    ("Stacked Area", new(K::Area, S::Stacked)),
                    ("100% Stacked Area", new(K::Area, S::Percent)),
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
            ("Bubble", &[("Bubble", new(K::Bubble, S::None))]),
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
        matches!(self.kind, ChartKind::Pie | ChartKind::Doughnut)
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
    value.is_finite().then_some(value * share)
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
        if kind.is_round() {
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

    /// Changes the type and what goes with it, and keeps the numbers.
    pub fn set_type(&mut self, kind: ChartType) {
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
        self.kind = kind;
        let bars = matches!(kind.kind, ChartKind::Column | ChartKind::Bar);
        let stacked = kind.stacking != Stacking::None;
        (self.gap, self.overlap) = match (bars, stacked) {
            (true, true) => (150, 100),
            (true, false) if kind.kind == ChartKind::Bar => (182, 0),
            (true, false) => (219, -27),
            _ => (219, 0),
        };
        self.across.gridlines = xy;
        if !kind.is_round() {
            self.up.gridlines = true;
        }
        if kind.kind != ChartKind::Column {
            for series in &mut self.series {
                series.as_line = false;
                series.second_axis = false;
            }
        }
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
        if self.kind.is_round() {
            let values = self.series.iter().map(|s| s.values.len()).max();
            self.categories.len().max(values.unwrap_or(0))
        } else {
            self.series.len()
        }
    }

    /// The colour of a series, or of a slice of it.
    pub fn tone(&self, series: usize, point: usize) -> Tone {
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
            ChartColumn::Labels if !self.kind.is_xy() => String::new(),
            ChartColumn::Labels | ChartColumn::Places(_) => "X-Values".into(),
            ChartColumn::Values(n) => self.series[*n].name.clone(),
            ChartColumn::Sizes(_) => "Size".into(),
        });
        let cells = |column: &ChartColumn| match column {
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
        let own = self.columns().first() != Some(&ChartColumn::Labels);
        let bubbles = self.kind.kind == ChartKind::Bubble;
        let step = 1 + usize::from(own) + usize::from(bubbles);
        let mut series = Vec::new();
        for (n, at) in (usize::from(!own)..head.len()).step_by(step).enumerate() {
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
        self.categories = if own { Vec::new() } else { cells(0) };
        self.series = series;
        self.points.retain(|(n, _)| (*n as usize) < lines);
    }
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
    if !(low.is_finite() && high.is_finite()) {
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
