//! Charts: `word/charts/chart1.xml` and the workbook with their numbers.

use std::fmt::Write as _;

use kata_model::graphic::chart::number;
use kata_model::graphic::{
    Chart, ChartAxis, ChartColors, ChartColumn, ChartKind, ChartLabels, ChartPlace, ChartSeries,
    ChartType, LabelPlace, Stacking,
};
use kata_model::shape::{Fill, Line, Tone};
use kata_model::{ColorValue, Theme, ThemeColorSlot};
use kata_primitives::Color;

use crate::shape_xml::{Colors, read_fill, read_line, write_fill, write_line, write_tone};
use crate::sheet::{Cell, Sheet, column_name, day, number_text};
use crate::writer::xml_escape;
use crate::xml_tree::Node;

/// More would only slow everything down.
const MOST_POINTS: usize = 10_000;
const MOST_SERIES: usize = 500;

// ------------------------------------------------------------------------------------------ reading

struct ChartReader<'a> {
    colors: Colors<'a>,
    theme: &'a Theme,
}

fn val<'n>(node: &'n Node<'_>, name: &str) -> Option<&'n str> {
    node.child(name)?.attr("val")
}

/// An element such as `c:delete`, which says yes when it says nothing.
fn yes(node: &Node<'_>, name: &str) -> bool {
    let child = node.child(name);
    child.is_some_and(|c| !matches!(c.attr("val"), Some("0" | "false")))
}

fn all_text(node: &Node<'_>, out: &mut String) {
    match node.name.as_str() {
        "t" => out.push_str(&node.text),
        "p" if !out.is_empty() => out.push('\n'),
        "br" => out.push('\n'),
        _ => {}
    }
    for child in &node.children {
        all_text(child, out);
    }
}

/// The values of a `c:strRef`, `c:numRef` or of the literals in its place.
fn points(holder: Option<&Node<'_>>) -> (Vec<String>, String) {
    let Some(data) = holder.and_then(|h| h.children.first()) else {
        return (Vec::new(), String::new());
    };
    let cache = data
        .children
        .iter()
        .find(|c| c.name.ends_with("Cache"))
        .unwrap_or(data);
    let format = cache.child("formatCode").map_or("", |f| f.text.trim());
    // Of several levels of labels the first is the innermost.
    let level = cache.child("lvl").unwrap_or(cache);
    let count = cache.child("ptCount").and_then(|c| c.int("val"));
    let mut out = vec![String::new(); (count.unwrap_or(0).max(0) as usize).min(MOST_POINTS)];
    for point in level.children.iter().filter(|c| c.name == "pt") {
        let n = point.int("idx").unwrap_or(0).max(0) as usize;
        if n >= MOST_POINTS {
            continue;
        }
        if n >= out.len() {
            out.resize(n + 1, String::new());
        }
        if let Some(v) = point.child("v") {
            out[n].clone_from(&v.text);
        }
    }
    if cache.name.starts_with("num") {
        let is_date = format.chars().any(|c| matches!(c, 'y' | 'd' | 'Y' | 'D'))
            && !format.contains(['0', '#']);
        for v in &mut out {
            let Ok(n) = v.trim().parse::<f64>() else {
                continue;
            };
            *v = match day(n, false).filter(|_| is_date) {
                Some(day) => {
                    let picture = format.split(';').next().unwrap_or("");
                    // Months are small letters in workbooks and capital ones in documents.
                    let picture = picture.split(']').next_back().unwrap_or("");
                    let picture = picture.replace('m', "M").replace(['\\', '@'], "");
                    day.show(&picture)
                }
                None => number_text(n),
            };
        }
    }
    let format = if format.eq_ignore_ascii_case("general") {
        ""
    } else {
        format
    };
    (out, format.to_string())
}

impl ChartReader<'_> {
    fn title(node: Option<&Node<'_>>) -> Option<String> {
        let node = node?;
        let tx = node.child("tx")?;
        let mut out = String::new();
        if let Some(rich) = tx.child("rich") {
            all_text(rich, &mut out);
        } else {
            out = points(Some(tx)).0.join(" ");
        }
        (!out.trim().is_empty()).then_some(out)
    }

    fn fill(&self, node: Option<&Node<'_>>) -> Option<Fill> {
        read_fill(node?, self.colors, &|_| None, &Fill::None)
    }

    /// The colour of a series or of a part of it.
    fn tone(&self, properties: Option<&Node<'_>>, line: bool) -> Option<Tone> {
        let properties = properties?;
        if line {
            return Some(read_line(properties.child("ln"), self.colors, None)?.tone);
        }
        match self.fill(Some(properties))? {
            Fill::Solid(tone) | Fill::Other { shown: tone, .. } => Some(tone),
            Fill::Gradient(g) => Some(g.stops.first()?.tone.clone()),
            _ => None,
        }
    }

    fn axis(node: Option<&Node<'_>>) -> ChartAxis {
        let Some(node) = node else {
            return ChartAxis {
                hidden: true,
                ..ChartAxis::default()
            };
        };
        let end = |name| {
            let v = node.child("scaling").and_then(|s| val(s, name));
            let v = v.and_then(|v| v.parse::<f64>().ok());
            v.map(number_text).unwrap_or_default()
        };
        let format = node.child("numFmt").and_then(|f| f.attr("formatCode"));
        let format = format.filter(|f| !f.eq_ignore_ascii_case("general"));
        let orientation = node.child("scaling").and_then(|s| val(s, "orientation"));
        ChartAxis {
            hidden: yes(node, "delete") || val(node, "tickLblPos") == Some("none"),
            title: Self::title(node.child("title")),
            gridlines: node.child("majorGridlines").is_some(),
            min: end("min"),
            max: end("max"),
            format: format.unwrap_or("").to_string(),
            reversed: orientation == Some("maxMin"),
        }
    }

    fn labels(node: &Node<'_>) -> Option<ChartLabels> {
        let labels = ChartLabels {
            value: yes(node, "showVal"),
            percent: yes(node, "showPercent"),
            category: yes(node, "showCatName"),
            series: yes(node, "showSerName"),
            place: match val(node, "dLblPos") {
                Some("ctr") => LabelPlace::Center,
                Some("inEnd") => LabelPlace::InsideEnd,
                Some("inBase") => LabelPlace::InsideBase,
                Some("outEnd") => LabelPlace::OutsideEnd,
                _ => LabelPlace::Usual,
            },
        };
        let any = labels.value || labels.percent || labels.category || labels.series;
        (any && !yes(node, "delete")).then_some(labels)
    }

    fn read(&self, space: &Node<'_>) -> Option<Chart> {
        let root = space.child("chart")?;
        let plot = root.child("plotArea")?;
        let mut chart = Chart {
            legend: None,
            background: Fill::Solid(Tone::theme(ThemeColorSlot::Light1)),
            ..Chart::default()
        };
        let groups: Vec<&Node<'_>> = plot
            .children
            .iter()
            .filter(|c| c.name.ends_with("Chart"))
            .collect();
        // Lines go over the columns, so the first group that is not one says what it is.
        let is_line = |g: &&&Node<'_>| g.name.starts_with("line");
        let main = groups.iter().find(|g| !is_line(g)).or(groups.first())?;
        chart.kind = kind_of(main)?;
        let alone = groups.len() == 1;
        if !alone && !matches!(chart.kind.kind, ChartKind::Column | ChartKind::Line) {
            return None;
        }
        if let Some(gap) = main.child("gapWidth").and_then(|g| g.int("val")) {
            chart.gap = gap.clamp(0, 500) as u16;
        }
        let overlap = main.child("overlap").and_then(|g| g.int("val"));
        chart.overlap = overlap.unwrap_or(0).clamp(-100, 100) as i8;
        let hole = main.child("holeSize").and_then(|g| g.int("val"));
        chart.hole = hole.unwrap_or(75).clamp(10, 90) as u8;

        let axes: Vec<&Node<'_>> = plot
            .children
            .iter()
            .filter(|c| c.name.ends_with("Ax"))
            .collect();
        let ids = |group: &Node<'_>| -> Vec<String> {
            let ids = group.children.iter().filter(|c| c.name == "axId");
            ids.filter_map(|c| c.attr("val").map(str::to_string))
                .collect()
        };
        let own = ids(main);
        let of_main = |a: &&&Node<'_>| val(a, "axId").is_some_and(|id| own.iter().any(|o| o == id));
        let mut own_axes = axes.iter().filter(of_main);
        if !chart.kind.is_round() {
            let first = own_axes.next().copied();
            let second = own_axes.next().copied();
            // Both are axes of values in a scatter chart; the one at the bottom comes first.
            let (across, up) = match (first, second) {
                (Some(a), b) if a.name == "valAx" && b.is_some_and(|b| b.name != "valAx") => {
                    (b, first)
                }
                (Some(a), Some(b))
                    if a.name == b.name
                        && matches!(val(a, "axPos"), Some("l" | "r"))
                        && matches!(val(b, "axPos"), Some("b" | "t")) =>
                {
                    (Some(b), Some(a))
                }
                other => other,
            };
            chart.across = Self::axis(across);
            chart.up = Self::axis(up);
        }

        let mut found: Vec<(i64, ChartSeries)> = Vec::new();
        for group in &groups {
            let as_line = !alone && chart.kind.kind != ChartKind::Line && is_line(&group);
            let second = ids(group) != own;
            let lines = as_line
                || matches!(
                    chart.kind.kind,
                    ChartKind::Line | ChartKind::Scatter | ChartKind::Radar
                );
            for series in group.children.iter().filter(|c| c.name == "ser") {
                if found.len() >= MOST_SERIES {
                    break;
                }
                let order = series.child("order").and_then(|o| o.int("val"));
                let read = self.series(series, &mut chart, lines);
                let read = ChartSeries {
                    as_line,
                    second_axis: second,
                    ..read
                };
                found.push((order.unwrap_or(0), read));
            }
            for labels in group.children.iter().filter(|c| c.name == "dLbls") {
                chart.labels = chart.labels.or_else(|| Self::labels(labels));
            }
        }
        found.sort_by_key(|(order, _)| *order);
        chart.series = found.into_iter().map(|(_, s)| s).collect();
        Self::places(&mut chart);

        chart.title = Self::title(root.child("title"));
        if chart.title.is_none()
            && root.child("title").is_some()
            && !yes(root, "autoTitleDeleted")
            && let [only] = &chart.series[..]
        {
            chart.title = Some(only.name.clone()).filter(|t| !t.is_empty());
        }
        if let Some(legend) = root.child("legend") {
            chart.legend = Some(match val(legend, "legendPos") {
                Some("l") => ChartPlace::Left,
                Some("t") => ChartPlace::Top,
                Some("b") => ChartPlace::Bottom,
                _ => ChartPlace::Right,
            });
        }
        if let Some(properties) = space.child("spPr") {
            chart.background = self.fill(Some(properties)).unwrap_or(chart.background);
            chart.border = read_line(properties.child("ln"), self.colors, None);
        }
        if let Some(text) = space.child("txPr").and_then(|t| t.find("defRPr")) {
            if let Some(size) = text.int("sz") {
                chart.text_size = (size / 50).clamp(2, 400) as u16;
            }
            let tone = text.child("solidFill").and_then(|f| self.colors.tone(f));
            let color = tone.map(|t| t.color.resolve(self.theme, Color::BLACK));
            let bright = |c: Color| u32::from(c.r) + u32::from(c.g) + u32::from(c.b) > 480;
            chart.light_text = color.is_some_and(bright);
        } else {
            chart.text_size = 20;
        }
        if chart.kind.stacking == Stacking::Percent && chart.up.format == "0%" {
            chart.up.format.clear();
        }
        find_colors(&mut chart);
        Some(chart)
    }

    fn series(&self, node: &Node<'_>, chart: &mut Chart, lines: bool) -> ChartSeries {
        let name = node.child("tx").map(|tx| match tx.child("v") {
            Some(v) => v.text.clone(),
            None => points(Some(tx)).0.join(" "),
        });
        let properties = node.child("spPr");
        let marker = node.child("marker");
        let mark = marker.and_then(|m| m.child("spPr"));
        let own_line = properties.and_then(|p| p.child("ln"));
        let without = own_line.is_some_and(|l| l.child("noFill").is_some());
        let kind = chart.kind.kind;
        if lines {
            let none = marker.is_some_and(|m| val(m, "symbol") == Some("none"));
            let usual = kind == ChartKind::Scatter && marker.is_none();
            chart.kind.markers |= (marker.is_some() && !none) || usual;
            chart.kind.smooth |= yes(node, "smooth");
            if kind == ChartKind::Scatter && without {
                chart.kind.lines = false;
            }
        }
        let mut fill = self.tone(properties, lines);
        if fill.is_none() && lines {
            fill = self.tone(mark, false);
        }
        if fill.is_none() && kind == ChartKind::Radar {
            fill = self.tone(properties, false);
        }
        if let Some(labels) = node.child("dLbls") {
            chart.labels = chart.labels.or_else(|| Self::labels(labels));
        }
        for point in node.children.iter().filter(|c| c.name == "dPt") {
            let n = point.child("idx").and_then(|i| i.int("val"));
            let tone = self.tone(point.child("spPr"), false);
            if let (Some(n), Some(tone)) = (n.and_then(|n| u32::try_from(n).ok()), tone)
                && !chart.points.iter().any(|(have, _)| *have == n)
            {
                chart.points.push((n, tone));
            }
        }
        let (values, format) = points(node.child("val").or_else(|| node.child("yVal")));
        if chart.up.format.is_empty() {
            chart.up.format = format;
        }
        let across = node.child("cat").or_else(|| node.child("xVal"));
        ChartSeries {
            name: name.unwrap_or_default(),
            values,
            xs: points(across).0,
            sizes: points(node.child("bubbleSize")).0,
            fill,
            ..ChartSeries::default()
        }
    }

    /// Labels that all series have in common belong to the chart.
    fn places(chart: &mut Chart) {
        let longest = chart.series.iter().max_by_key(|s| s.xs.len());
        let common = longest.map(|s| s.xs.clone()).unwrap_or_default();
        let same = |s: &ChartSeries| s.xs.is_empty() || s.xs == common;
        if !chart.kind.is_xy() || chart.series.iter().all(same) {
            chart.categories = common;
            for series in &mut chart.series {
                series.xs.clear();
            }
        }
    }
}

fn kind_of(group: &Node<'_>) -> Option<ChartType> {
    let stacking = match val(group, "grouping") {
        Some("stacked") => Stacking::Stacked,
        Some("percentStacked") => Stacking::Percent,
        _ => Stacking::None,
    };
    let kind = match group.name.as_str() {
        "barChart" | "bar3DChart" if val(group, "barDir") == Some("bar") => ChartKind::Bar,
        "barChart" | "bar3DChart" => ChartKind::Column,
        "lineChart" | "line3DChart" => ChartKind::Line,
        "areaChart" | "area3DChart" => ChartKind::Area,
        "pieChart" | "pie3DChart" => ChartKind::Pie,
        "doughnutChart" => ChartKind::Doughnut,
        "scatterChart" => ChartKind::Scatter,
        "bubbleChart" => ChartKind::Bubble,
        "radarChart" => ChartKind::Radar,
        // Stocks, surfaces and pies of pies stay as they are.
        _ => return None,
    };
    let filled = val(group, "radarStyle") == Some("filled");
    Some(ChartType {
        kind,
        stacking,
        markers: false,
        lines: !(kind == ChartKind::Radar && filled),
        smooth: false,
    })
}

/// Recognizes the colours that Kata gives, so that they can follow other ones.
fn find_colors(chart: &mut Chart) {
    let count = chart.color_count();
    if chart.kind.is_round() {
        for series in &mut chart.series {
            series.fill = None;
        }
        for (colors, _) in ChartColors::ALL {
            let given = |(n, tone): &(u32, Tone)| colors.tone(*n as usize, count) == *tone;
            if !chart.points.is_empty() && chart.points.iter().all(given) {
                chart.colors = colors;
                chart.points.clear();
                return;
            }
        }
        return;
    }
    if chart.series.len() != 1 {
        chart.points.clear();
    }
    for (colors, _) in ChartColors::ALL {
        let mut all = chart.series.iter().enumerate();
        if all.all(|(n, s)| s.fill == Some(colors.tone(n, count))) {
            chart.colors = colors;
            for series in &mut chart.series {
                series.fill = None;
            }
            return;
        }
    }
}

/// Reads a chart part. `None` if it is of a kind that Kata does not draw.
pub(crate) fn read(xml: &str, theme: &Theme) -> Option<Chart> {
    let space = Node::parse(xml, "chartSpace", &[])?;
    let reader = ChartReader {
        colors: Colors::new(theme),
        theme,
    };
    reader.read(&space)
}

// ------------------------------------------------------------------------------------------ writing

/// The numbers of a chart as a workbook.
pub(crate) fn workbook(chart: &Chart) -> Sheet {
    let (head, rows) = chart.table();
    let labels = chart.columns().first() == Some(&ChartColumn::Labels) && !chart.kind.is_xy();
    let cell = |n: usize, text: &String| {
        if text.is_empty() {
            Cell::Empty
        } else if let Some(n) = number(text).filter(|_| n > 0 || !labels) {
            Cell::Number(n)
        } else {
            Cell::Text(text.clone())
        }
    };
    let head = head.iter().map(|text| Cell::Text(text.clone())).collect();
    let rows = rows
        .iter()
        .map(|row| row.iter().enumerate().map(|(n, t)| cell(n, t)).collect());
    Sheet {
        name: "Sheet1".into(),
        rows: std::iter::once(head).chain(rows).collect(),
    }
}

struct ChartWriter<'a> {
    chart: &'a Chart,
    theme: &'a Theme,
    columns: Vec<ChartColumn>,
    out: String,
}

const ACROSS: u32 = 111_111_111;
const UP: u32 = 222_222_222;
const ACROSS_2: u32 = 333_333_333;
const UP_2: u32 = 444_444_444;

impl ChartWriter<'_> {
    fn tag(&mut self, name: &str, value: impl std::fmt::Display) {
        let _ = write!(self.out, r#"<c:{name} val="{value}"/>"#);
    }

    fn text_look(&mut self, size: u32) {
        let tone = if self.chart.light_text {
            Tone::theme(ThemeColorSlot::Light1)
        } else {
            // 65% of black, as Word has it
            Tone::solid(ColorValue::Theme {
                slot: ThemeColorSlot::Dark1,
                tint: Some(166),
                shade: None,
            })
        };
        let _ = write!(self.out, r#"<a:defRPr sz="{size}" b="0"><a:solidFill>"#);
        write_tone(&tone, self.theme, &mut self.out);
        self.out.push_str("</a:solidFill></a:defRPr>");
    }

    fn title(&mut self, text: &str, size: u32, turned: bool) {
        self.out.push_str("<c:title><c:tx><c:rich>");
        self.out.push_str(if turned {
            r#"<a:bodyPr rot="-5400000" vert="horz"/>"#
        } else {
            "<a:bodyPr/>"
        });
        for line in text.split('\n') {
            self.out.push_str("<a:p><a:pPr>");
            self.text_look(size);
            let _ = write!(
                self.out,
                r#"</a:pPr><a:r><a:rPr lang="en-US"/><a:t>{}</a:t></a:r></a:p>"#,
                xml_escape(line)
            );
        }
        self.out
            .push_str(r#"</c:rich></c:tx><c:overlay val="0"/></c:title>"#);
    }

    fn faint() -> Line {
        let tone = Tone::solid(ColorValue::Theme {
            slot: ThemeColorSlot::Dark1,
            tint: Some(38),
            shade: None,
        });
        Line::new(tone, 0.75)
    }

    /// The place of a column in the workbook, below its name.
    fn range(&self, column: ChartColumn, len: usize) -> Option<String> {
        let n = self.columns.iter().position(|c| *c == column)?;
        let name = column_name(n);
        Some(format!("Sheet1!${name}$2:${name}${}", len.max(1) + 1))
    }

    fn numbers(&mut self, tag: &str, column: ChartColumn, cells: &[String]) {
        let Some(range) = self.range(column, cells.len()) else {
            return;
        };
        let _ = write!(
            self.out,
            "<c:{tag}><c:numRef><c:f>{range}</c:f><c:numCache>"
        );
        let format = match column {
            ChartColumn::Values(_) if !self.chart.up.format.is_empty() => &self.chart.up.format,
            _ => "General",
        };
        let _ = write!(
            self.out,
            r#"<c:formatCode>{}</c:formatCode><c:ptCount val="{}"/>"#,
            xml_escape(format),
            cells.len()
        );
        for (n, cell) in cells.iter().enumerate() {
            if let Some(v) = number(cell) {
                let _ = write!(self.out, r#"<c:pt idx="{n}"><c:v>{v}</c:v></c:pt>"#);
            }
        }
        let _ = write!(self.out, "</c:numCache></c:numRef></c:{tag}>");
    }

    fn texts(&mut self, tag: &str, range: &str, cells: &[String]) {
        let _ = write!(
            self.out,
            r#"<c:{tag}><c:strRef><c:f>{range}</c:f><c:strCache><c:ptCount val="{}"/>"#,
            cells.len()
        );
        for (n, cell) in cells.iter().enumerate().filter(|(_, c)| !c.is_empty()) {
            let _ = write!(
                self.out,
                r#"<c:pt idx="{n}"><c:v>{}</c:v></c:pt>"#,
                xml_escape(cell)
            );
        }
        let _ = write!(self.out, "</c:strCache></c:strRef></c:{tag}>");
    }

    /// Colour of an area, or of a line and its marks.
    fn color(&mut self, tone: &Tone, line: bool) {
        self.out.push_str("<c:spPr>");
        if line {
            write_line(
                Some(&Line::new(tone.clone(), 2.25)),
                self.theme,
                "a:ln",
                &mut self.out,
            );
        } else {
            write_fill(
                &Fill::Solid(tone.clone()),
                self.theme,
                &|_| None,
                &mut self.out,
            );
        }
        self.out.push_str("</c:spPr>");
    }

    fn labels(&mut self, as_line: bool) {
        let Some(labels) = self.chart.labels else {
            return;
        };
        let kind = if as_line {
            ChartKind::Line
        } else {
            self.chart.kind.kind
        };
        let stacked = self.chart.kind.stacking != Stacking::None;
        // Word refuses the whole file when a place does not fit the kind of chart.
        let place = match (kind, labels.place) {
            (_, LabelPlace::Usual) | (ChartKind::Pie, LabelPlace::InsideBase) => None,
            (ChartKind::Column | ChartKind::Bar, LabelPlace::OutsideEnd) if stacked => None,
            (ChartKind::Column | ChartKind::Bar | ChartKind::Pie, place) => Some(place),
            (ChartKind::Line | ChartKind::Scatter | ChartKind::Bubble, LabelPlace::Center) => {
                Some(LabelPlace::Center)
            }
            _ => None,
        };
        self.out.push_str("<c:dLbls>");
        match (kind, place) {
            (_, Some(place)) => self.tag(
                "dLblPos",
                match place {
                    LabelPlace::InsideEnd => "inEnd",
                    LabelPlace::InsideBase => "inBase",
                    LabelPlace::OutsideEnd => "outEnd",
                    LabelPlace::Center | LabelPlace::Usual => "ctr",
                },
            ),
            (ChartKind::Line | ChartKind::Scatter, None) => self.tag("dLblPos", "t"),
            _ => {}
        }
        self.tag("showLegendKey", 0);
        self.tag("showVal", u8::from(labels.value));
        self.tag("showCatName", u8::from(labels.category));
        self.tag("showSerName", u8::from(labels.series));
        self.tag("showPercent", u8::from(labels.percent));
        self.tag("showBubbleSize", 0);
        self.out.push_str("</c:dLbls>");
    }

    fn series(&mut self, n: usize) {
        let chart = self.chart;
        let series = &chart.series[n];
        let kind = chart.kind.kind;
        let as_line = series.as_line || kind == ChartKind::Line;
        let _ = write!(self.out, r#"<c:ser><c:idx val="{n}"/><c:order val="{n}"/>"#);
        let place = ChartColumn::Values(n);
        if let Some(column) = self.columns.iter().position(|c| *c == place) {
            let cell = format!("Sheet1!${}$1", column_name(column));
            self.texts("tx", &cell, std::slice::from_ref(&series.name));
        }
        let tone = chart.tone(n, usize::MAX);
        let marks = as_line || matches!(kind, ChartKind::Scatter | ChartKind::Radar);
        let filled = kind == ChartKind::Radar && !chart.kind.lines;
        if kind == ChartKind::Scatter && !chart.kind.lines {
            self.out
                .push_str(r#"<c:spPr><a:ln w="19050"><a:noFill/></a:ln></c:spPr>"#);
        } else if !chart.kind.is_round() {
            self.color(&tone, marks && !filled);
        }
        if marks && !filled {
            if chart.kind.markers {
                self.out
                    .push_str(r#"<c:marker><c:symbol val="circle"/><c:size val="5"/>"#);
                self.color(&tone, false);
                self.out.push_str("</c:marker>");
            } else {
                self.out
                    .push_str(r#"<c:marker><c:symbol val="none"/></c:marker>"#);
            }
        } else if !as_line && matches!(kind, ChartKind::Column | ChartKind::Bar | ChartKind::Bubble)
        {
            self.tag("invertIfNegative", 0);
        }
        let points: Vec<(u32, Tone)> = if chart.kind.is_round() {
            let all = 0..series.values.len();
            all.map(|c| (c as u32, chart.tone(n, c))).collect()
        } else if chart.series.len() == 1 && !marks {
            chart.points.clone()
        } else {
            Vec::new()
        };
        for (c, tone) in points {
            let _ = write!(self.out, r#"<c:dPt><c:idx val="{c}"/>"#);
            if matches!(kind, ChartKind::Column | ChartKind::Bar | ChartKind::Bubble) {
                self.tag("invertIfNegative", 0);
            }
            if kind != ChartKind::Area {
                self.tag("bubble3D", 0);
            }
            if chart.kind.is_round() {
                self.out.push_str("<c:spPr>");
                write_fill(&Fill::Solid(tone), self.theme, &|_| None, &mut self.out);
                let edge = Line::new(Tone::theme(ThemeColorSlot::Light1), 1.5);
                write_line(Some(&edge), self.theme, "a:ln", &mut self.out);
                self.out.push_str("</c:spPr>");
            } else {
                self.color(&tone, false);
            }
            self.out.push_str("</c:dPt>");
        }
        self.labels(as_line);
        if chart.kind.is_xy() {
            if series.xs.is_empty() {
                self.numbers("xVal", ChartColumn::Labels, &chart.categories);
            } else {
                self.numbers("xVal", ChartColumn::Places(n), &series.xs);
            }
            self.numbers("yVal", ChartColumn::Values(n), &series.values);
            if kind == ChartKind::Bubble {
                self.numbers("bubbleSize", ChartColumn::Sizes(n), &series.sizes);
                self.tag("bubble3D", 0);
            }
        } else {
            if let Some(range) = self.range(ChartColumn::Labels, chart.categories.len()) {
                self.texts("cat", &range, &chart.categories);
            }
            self.numbers("val", ChartColumn::Values(n), &series.values);
        }
        if as_line || kind == ChartKind::Scatter {
            self.tag("smooth", u8::from(chart.kind.smooth));
        }
        self.out.push_str("</c:ser>");
    }

    /// Series that share an axis, as columns, lines and so on.
    fn group(&mut self, series: &[usize], as_line: bool, second: bool) {
        let chart = self.chart;
        let kind = if as_line {
            ChartKind::Line
        } else {
            chart.kind.kind
        };
        let grouping = match (chart.kind.stacking, kind) {
            _ if as_line && chart.kind.kind != ChartKind::Line => "standard",
            (Stacking::Stacked, _) => "stacked",
            (Stacking::Percent, _) => "percentStacked",
            (Stacking::None, ChartKind::Column | ChartKind::Bar) => "clustered",
            (Stacking::None, _) => "standard",
        };
        let name = match kind {
            ChartKind::Column | ChartKind::Bar => "barChart",
            ChartKind::Line => "lineChart",
            ChartKind::Area => "areaChart",
            ChartKind::Pie => "pieChart",
            ChartKind::Doughnut => "doughnutChart",
            ChartKind::Scatter => "scatterChart",
            ChartKind::Bubble => "bubbleChart",
            ChartKind::Radar => "radarChart",
        };
        let _ = write!(self.out, "<c:{name}>");
        match kind {
            ChartKind::Column => self.tag("barDir", "col"),
            ChartKind::Bar => self.tag("barDir", "bar"),
            ChartKind::Scatter => self.tag("scatterStyle", "lineMarker"),
            ChartKind::Radar if !chart.kind.lines => self.tag("radarStyle", "filled"),
            ChartKind::Radar => self.tag("radarStyle", "marker"),
            _ => {}
        }
        if matches!(
            kind,
            ChartKind::Column | ChartKind::Bar | ChartKind::Line | ChartKind::Area
        ) {
            self.tag("grouping", grouping);
        }
        self.tag("varyColors", u8::from(chart.kind.is_round()));
        for n in series {
            self.series(*n);
        }
        match kind {
            ChartKind::Column | ChartKind::Bar => {
                self.tag("gapWidth", chart.gap);
                self.tag("overlap", chart.overlap);
            }
            ChartKind::Line => self.tag("marker", 1),
            ChartKind::Pie => self.tag("firstSliceAng", 0),
            ChartKind::Doughnut => {
                self.tag("firstSliceAng", 0);
                self.tag("holeSize", chart.hole);
            }
            ChartKind::Bubble => {
                self.tag("bubbleScale", 100);
                self.tag("showNegBubbles", 0);
            }
            _ => {}
        }
        if !chart.kind.is_round() {
            let (a, b) = if second {
                (ACROSS_2, UP_2)
            } else {
                (ACROSS, UP)
            };
            self.tag("axId", a);
            self.tag("axId", b);
        }
        let _ = write!(self.out, "</c:{name}>");
    }

    fn axis(&mut self, up: bool, second: bool) {
        let chart = self.chart;
        let axis = if up { &chart.up } else { &chart.across };
        let sideways = chart.kind.kind == ChartKind::Bar;
        let values = up || chart.kind.is_xy();
        let name = if values { "valAx" } else { "catAx" };
        let (own, other) = match (up, second) {
            (true, false) => (UP, ACROSS),
            (false, false) => (ACROSS, UP),
            (true, true) => (UP_2, ACROSS_2),
            (false, true) => (ACROSS_2, UP_2),
        };
        let _ = write!(self.out, "<c:{name}>");
        self.tag("axId", own);
        self.out.push_str("<c:scaling>");
        self.tag(
            "orientation",
            if axis.reversed && !second {
                "maxMin"
            } else {
                "minMax"
            },
        );
        if values && !second {
            for (tag, end) in [("max", &axis.max), ("min", &axis.min)] {
                if let Some(v) = number(end) {
                    self.tag(tag, v);
                }
            }
        }
        self.out.push_str("</c:scaling>");
        let hidden = if second { !up } else { axis.hidden };
        self.tag("delete", u8::from(hidden));
        let place = match (up != sideways, second) {
            (true, false) => "l",
            (true, true) => "r",
            (false, _) => "b",
        };
        self.tag("axPos", place);
        if axis.gridlines && !second {
            self.out.push_str("<c:majorGridlines><c:spPr>");
            let line = Self::faint();
            write_line(Some(&line), self.theme, "a:ln", &mut self.out);
            self.out.push_str("</c:spPr></c:majorGridlines>");
        }
        if let Some(title) = axis.title.as_deref().filter(|_| !second) {
            let size = u32::from(chart.text_size) * 50 * 10 / 9;
            self.title(title, size, place == "l");
        }
        let format = match axis.format.as_str() {
            "" if up && !second && chart.kind.stacking == Stacking::Percent => "0%",
            "" => "General",
            other if second && up => {
                let _ = other;
                "General"
            }
            other => other,
        };
        let _ = write!(
            self.out,
            r#"<c:numFmt formatCode="{}" sourceLinked="0"/>"#,
            xml_escape(format)
        );
        self.tag("majorTickMark", "none");
        self.tag("minorTickMark", "none");
        self.tag("tickLblPos", if up { "nextTo" } else { "low" });
        self.out.push_str("<c:spPr>");
        let line = (!up || chart.kind.is_xy()).then(Self::faint);
        write_line(line.as_ref(), self.theme, "a:ln", &mut self.out);
        self.out.push_str("</c:spPr>");
        self.tag("crossAx", other);
        self.tag("crosses", if second && up { "max" } else { "autoZero" });
        if values {
            let area = chart.kind.kind == ChartKind::Area || chart.kind.is_xy();
            self.tag("crossBetween", if area { "midCat" } else { "between" });
        } else {
            self.tag("auto", 1);
            self.tag("lblAlgn", "ctr");
            self.tag("lblOffset", 100);
            self.tag("noMultiLvlLbl", 0);
        }
        let _ = write!(self.out, "</c:{name}>");
    }

    fn write(mut self) -> String {
        let chart = self.chart;
        self.out.push_str(concat!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
            "\n",
            r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" "#,
            r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" "#,
            r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">"#,
            r#"<c:date1904 val="0"/><c:roundedCorners val="0"/><c:chart>"#
        ));
        let title = chart.title.as_deref().filter(|t| !t.trim().is_empty());
        if let Some(title) = title {
            let size = u32::from(chart.text_size) * 50 * 14 / 9;
            self.title(title, size, false);
        }
        self.tag("autoTitleDeleted", u8::from(title.is_none()));
        self.out.push_str("<c:plotArea><c:layout/>");
        let second = chart.series.iter().any(|s| s.second_axis);
        let combined = chart.kind.kind == ChartKind::Column;
        for (as_line, on_second) in [(false, false), (true, false), (false, true), (true, true)] {
            let own = |n: &usize| {
                let s = &chart.series[*n];
                (combined && s.as_line) == as_line && s.second_axis == on_second
            };
            let own: Vec<usize> = (0..chart.series.len()).filter(own).collect();
            // Without a group there would be no chart.
            let empty = chart.series.is_empty() && !as_line && !on_second;
            if !own.is_empty() || empty {
                self.group(&own, as_line, on_second);
            }
        }
        if !chart.kind.is_round() {
            self.axis(false, false);
            self.axis(true, false);
            if second {
                self.axis(true, true);
                self.axis(false, true);
            }
        }
        self.out
            .push_str("<c:spPr><a:noFill/><a:ln><a:noFill/></a:ln></c:spPr></c:plotArea>");
        if let Some(place) = chart.legend {
            self.out.push_str("<c:legend>");
            self.tag(
                "legendPos",
                match place {
                    ChartPlace::Right => "r",
                    ChartPlace::Left => "l",
                    ChartPlace::Top => "t",
                    ChartPlace::Bottom => "b",
                },
            );
            self.tag("overlay", 0);
            self.out.push_str("</c:legend>");
        }
        self.tag("plotVisOnly", 1);
        self.tag("dispBlanksAs", "gap");
        self.out.push_str("</c:chart><c:spPr>");
        write_fill(&chart.background, self.theme, &|_| None, &mut self.out);
        write_line(chart.border.as_ref(), self.theme, "a:ln", &mut self.out);
        self.out
            .push_str("</c:spPr><c:txPr><a:bodyPr/><a:p><a:pPr>");
        self.text_look(u32::from(chart.text_size) * 50);
        self.out.push_str(concat!(
            r#"</a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr>"#,
            r#"<c:externalData r:id="rId1"><c:autoUpdate val="0"/></c:externalData></c:chartSpace>"#
        ));
        self.out
    }
}

/// The chart part. Its workbook has the relationship `rId1`.
pub(crate) fn write(chart: &Chart, theme: &Theme) -> String {
    let writer = ChartWriter {
        chart,
        theme,
        columns: chart.columns(),
        out: String::new(),
    };
    writer.write()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn again(chart: &Chart) -> Chart {
        let theme = Theme::default();
        read(&write(chart, &theme), &theme).expect("is a chart")
    }

    #[test]
    fn every_type_is_read_back_as_it_was() {
        for (_, types) in ChartType::ALL {
            for (name, kind) in types {
                let chart = Chart::sample(*kind);
                assert_eq!(again(&chart), chart, "{name}");
            }
        }
    }

    #[test]
    fn settings_are_kept() {
        let mut chart = Chart::sample(ChartType::default());
        chart.title = Some("A & B\nsecond line".into());
        chart.legend = Some(ChartPlace::Left);
        chart.labels = Some(ChartLabels {
            category: true,
            place: LabelPlace::InsideEnd,
            ..ChartLabels::default()
        });
        chart.across.title = Some("Months".into());
        chart.up.title = Some("Money".into());
        chart.up.max = "7.5".into();
        chart.up.format = "#,##0.00".into();
        chart.across.reversed = true;
        chart.series[1].as_line = true;
        chart.series[2].as_line = true;
        chart.series[2].second_axis = true;
        chart.series[0].fill = Some(Tone::solid(ColorValue::Rgb(Color::rgb(1, 2, 3))));
        for n in 1..3 {
            chart.series[n].fill = Some(chart.colors.tone(n, 3));
        }
        chart.series[0].values[2].clear();
        chart.light_text = true;
        chart.background = Fill::Solid(Tone::solid(ColorValue::Rgb(Color::rgb(0x26, 0x26, 0x26))));
        assert_eq!(again(&chart), chart);

        let mut chart = Chart::sample(ChartType::ALL[2].1[0].1);
        chart.colors = ChartColors::Shades(3);
        assert_eq!(again(&chart), chart);
        chart.points = (0..4)
            .map(|n| {
                (
                    n,
                    Tone::solid(ColorValue::Rgb(Color::rgb(9 * n as u8, 0, 0))),
                )
            })
            .collect();
        chart.colors = ChartColors::default();
        assert_eq!(again(&chart), chart);
    }

    #[test]
    fn points_with_places_of_their_own_keep_them() {
        let mut chart = Chart::sample(ChartType::ALL[6].1[1].1);
        let mut other = ChartSeries::new("Second", &["1", "2"]);
        other.xs = vec!["5".into(), "6".into()];
        chart.series[0].xs = std::mem::take(&mut chart.categories);
        chart.series.push(other);
        assert_eq!(again(&chart), chart);
        let (head, rows) = chart.table();
        assert_eq!(head, ["X-Values", "Y-Values", "X-Values", "Second"]);
        assert_eq!(rows[1], ["1.8", "3.2", "6", "2"]);
    }

    #[test]
    fn damaged_charts_are_left_alone() {
        let theme = Theme::default();
        for xml in [
            "",
            "<c:chartSpace/>",
            "<c:chartSpace><c:chart><c:plotArea/></c:chart></c:chartSpace>",
            "<c:chartSpace><c:chart><c:plotArea><c:surfaceChart/></c:plotArea></c:chart></c:chartSpace>",
        ] {
            assert!(read(xml, &theme).is_none());
        }
        let odd = concat!(
            "<c:chartSpace><c:chart><c:plotArea><c:barChart><c:ser><c:val><c:numRef><c:numCache>",
            r#"<c:ptCount val="99999999999"/><c:pt idx="-4"><c:v>x</c:v></c:pt>"#,
            "</c:numCache></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"
        );
        let chart = read(odd, &theme).expect("is a chart");
        assert_eq!(chart.series.len(), 1);
    }
}
