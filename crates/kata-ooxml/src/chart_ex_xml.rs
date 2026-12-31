//! The charts that came with Office 2016: `word/charts/chartEx1.xml`.

use std::fmt::Write as _;

use kata_model::graphic::chart::number;
use kata_model::graphic::{
    Chart, ChartAxis, ChartBins, ChartColors, ChartColumn, ChartKind, ChartLabels, ChartPlace,
    ChartSeries, ChartType, LabelPlace,
};
use kata_model::shape::{Fill, Tone};
use kata_model::{Theme, ThemeColorSlot};

use crate::chart_xml::{ChartReader, all_text, text_look};
use crate::shape_xml::{Colors, write_fill, write_line};
use crate::sheet::{column_name, number_text};
use crate::writer::xml_escape;
use crate::xml_tree::Node;

const MOST_POINTS: usize = 10_000;
const MOST_SERIES: usize = 500;

fn on(node: &Node<'_>, name: &str) -> bool {
    matches!(node.attr(name), Some("1" | "true"))
}

fn layout_of(kind: ChartKind) -> Option<&'static str> {
    Some(match kind {
        ChartKind::Treemap => "treemap",
        ChartKind::Sunburst => "sunburst",
        ChartKind::Histogram => "clusteredColumn",
        ChartKind::BoxWhisker => "boxWhisker",
        ChartKind::Waterfall => "waterfall",
        ChartKind::Funnel => "funnel",
        _ => return None,
    })
}

// ------------------------------------------------------------------------------------------ reading

fn level(node: &Node<'_>) -> Vec<String> {
    let count = node.int("ptCount").unwrap_or(0).max(0) as usize;
    let mut out = vec![String::new(); count.min(MOST_POINTS)];
    for point in node.children.iter().filter(|c| c.name == "pt") {
        let n = point.int("idx").unwrap_or(0).max(0) as usize;
        if n >= MOST_POINTS {
            continue;
        }
        if n >= out.len() {
            out.resize(n + 1, String::new());
        }
        out[n].clone_from(&point.text);
    }
    out
}

fn title(node: Option<&Node<'_>>) -> Option<String> {
    let tx = node?.child("tx")?;
    let mut out = String::new();
    if let Some(rich) = tx.child("rich") {
        all_text(rich, &mut out);
    } else {
        out.clone_from(&tx.at(&["txData", "v"])?.text);
    }
    (!out.trim().is_empty()).then_some(out)
}

fn axis(node: &Node<'_>) -> ChartAxis {
    let scaling = node.child("valScaling");
    let end = |name| {
        let v = scaling.and_then(|s| s.attr(name)).and_then(number);
        v.map(number_text).unwrap_or_default()
    };
    let format = node.child("numFmt").and_then(|f| f.attr("formatCode"));
    let format = format.filter(|f| !f.eq_ignore_ascii_case("general"));
    ChartAxis {
        hidden: on(node, "hidden"),
        title: title(node.child("title")),
        gridlines: node.child("majorGridlines").is_some(),
        min: end("min"),
        max: end("max"),
        format: format.unwrap_or("").to_string(),
        reversed: false,
    }
}

fn labels(node: &Node<'_>) -> Option<ChartLabels> {
    let shown = node.child("visibility")?;
    let labels = ChartLabels {
        value: on(shown, "value"),
        percent: false,
        category: on(shown, "categoryName"),
        series: on(shown, "seriesName"),
        place: match node.attr("pos") {
            Some("ctr") => LabelPlace::Center,
            Some("inEnd") => LabelPlace::InsideEnd,
            Some("inBase") => LabelPlace::InsideBase,
            Some("outEnd") => LabelPlace::OutsideEnd,
            _ => LabelPlace::Usual,
        },
    };
    (labels.value || labels.category || labels.series).then_some(labels)
}

/// What is only in some kinds.
fn settings(node: &Node<'_>, chart: &mut Chart) {
    let more = &mut chart.more;
    if let Some(shown) = node.child("visibility") {
        let flag = |name| shown.attr(name).map(|_| on(shown, name));
        more.mean_marks = flag("meanMarker").unwrap_or(more.mean_marks);
        more.mean_line = flag("meanLine").unwrap_or(more.mean_line);
        more.outliers = flag("outliers").unwrap_or(more.outliers);
        more.inner_points = flag("nonoutliers").unwrap_or(more.inner_points);
    }
    if let Some(statistics) = node.child("statistics") {
        more.inclusive = statistics.attr("quartileMethod") == Some("inclusive");
    }
    if let Some(bins) = node.child("binning") {
        let value = |name| {
            let child = bins.child(name)?;
            let text = child.attr("val").unwrap_or(&child.text);
            number(text)
        };
        if let Some(width) = value("binSize") {
            more.bins = ChartBins::Width(number_text(width));
        } else if let Some(count) = value("binCount") {
            more.bins = ChartBins::Count(count.clamp(1.0, 1_000.0) as u32);
        }
        let end = |name| {
            let v = bins.attr(name).and_then(number);
            v.map(number_text).unwrap_or_default()
        };
        more.overflow = end("overflow");
        more.underflow = end("underflow");
    }
    if let Some(totals) = node.child("subtotals") {
        let all = totals.children.iter().filter(|c| c.name == "idx");
        let all = all.filter_map(|c| u32::try_from(c.int("val")?).ok());
        more.totals = all.take(MOST_POINTS).collect();
    }
}

/// Reads such a chart. `None` if it is of a kind that Kata does not draw, such as a map.
/// `colors` is the part with its colours.
pub(crate) fn read(xml: &str, colors: Option<&str>, theme: &Theme) -> Option<Chart> {
    let space = Node::parse(xml, "chartSpace", &[])?;
    let root = space.child("chart")?;
    let plot = root.child("plotArea")?;
    let region = plot.child("plotAreaRegion")?;
    let reader = ChartReader {
        colors: Colors::new(theme),
        theme,
    };
    let all = || region.children.iter().filter(|c| c.name == "series");
    let is = |name: &str| all().any(|s| s.attr("layoutId") == Some(name));
    let main = all().find(|s| s.attr("layoutId") != Some("paretoLine"))?;
    let kind = match main.attr("layoutId")? {
        "treemap" => ChartKind::Treemap,
        "sunburst" => ChartKind::Sunburst,
        "clusteredColumn" => ChartKind::Histogram,
        "boxWhisker" => ChartKind::BoxWhisker,
        "waterfall" => ChartKind::Waterfall,
        "funnel" => ChartKind::Funnel,
        _ => return None,
    };
    let mut chart = Chart {
        kind: ChartType {
            kind,
            form: u8::from(is("paretoLine")),
            ..ChartType::default()
        },
        legend: None,
        overlap: 0,
        ..Chart::default()
    };
    let same = main.attr("layoutId");
    for series in all().filter(|s| s.attr("layoutId") == same) {
        if chart.series.len() >= MOST_SERIES {
            break;
        }
        let id = series.child("dataId").and_then(|d| d.attr("val"));
        let data = space.child("chartData")?;
        let mut data = data.children.iter().filter(|d| d.name == "data");
        let data = data.find(|d| d.attr("id") == id);
        let dims = |wanted: &'static str| {
            let children = data.into_iter().flat_map(|d| &d.children);
            children.filter(move |c| c.name == wanted)
        };
        let mut values = Vec::new();
        if let Some(own) = dims("numDim").next().and_then(|d| d.child("lvl")) {
            let format = own.attr("formatCode").unwrap_or("");
            if !format.eq_ignore_ascii_case("general") {
                chart.up.format = format.to_string();
            }
            values = level(own);
            for v in &mut values {
                if let Ok(n) = v.trim().parse::<f64>() {
                    *v = number_text(n);
                }
            }
        }
        let mut names: Vec<Vec<String>> = dims("strDim")
            .next()
            .map(|d| {
                let levels = d.children.iter().filter(|c| c.name == "lvl");
                levels.take(20).map(level).collect()
            })
            .unwrap_or_default();
        if chart.series.is_empty() {
            // The innermost level comes first.
            chart.categories = if names.is_empty() {
                vec![String::new(); values.len()]
            } else {
                names.remove(0)
            };
            names.reverse();
            if kind.is_tree() {
                chart.more.outer = names;
            }
            settings_of(series, &reader, &mut chart);
        }
        let name = series.at(&["tx", "txData", "v"]);
        chart.series.push(ChartSeries {
            name: name.map(|n| n.text.clone()).unwrap_or_default(),
            values,
            fill: reader.tone(series.child("spPr"), false),
            ..ChartSeries::default()
        });
    }
    let mut axes = plot.children.iter().filter(|c| c.name == "axis");
    if chart.kind.has_axes() {
        let format = std::mem::take(&mut chart.up.format);
        if let Some(first) = axes.next() {
            chart.across = axis(first);
            let gap = first.child("catScaling").and_then(|s| s.attr("gapWidth"));
            if let Some(gap) = gap.and_then(number) {
                chart.gap = (gap * 100.0).round().clamp(0.0, 500.0) as u16;
            }
        }
        if let Some(second) = axes.next() {
            chart.up = axis(second);
        } else {
            chart.up.hidden = true;
            chart.up.gridlines = false;
        }
        if chart.up.format.is_empty() {
            chart.up.format = format;
        }
    }
    chart.title = title(root.child("title"));
    if let Some(legend) = root.child("legend") {
        chart.legend = Some(match legend.attr("pos") {
            Some("l") => ChartPlace::Left,
            Some("t") => ChartPlace::Top,
            Some("b") => ChartPlace::Bottom,
            _ => ChartPlace::Right,
        });
    }
    reader.whole(&space, &mut chart);
    let colors = colors.and_then(|xml| Node::parse(xml, "colorStyle", &[]));
    if let Some(id) = colors.and_then(|c| c.int("id")) {
        chart.colors = match id {
            10..=13 => ChartColors::Colorful((id - 10) as u8),
            14..=19 => ChartColors::Shades((id - 14) as u8),
            _ => ChartColors::default(),
        };
    }
    Some(chart)
}

/// What the first series says about the whole chart.
fn settings_of(series: &Node<'_>, reader: &ChartReader<'_>, chart: &mut Chart) {
    chart.labels = series.child("dataLabels").and_then(labels);
    if let Some(node) = series.child("layoutPr") {
        settings(node, chart);
    }
    for point in series.children.iter().filter(|c| c.name == "dataPt") {
        let n = point.int("idx").and_then(|n| u32::try_from(n).ok());
        if let (Some(n), Some(tone)) = (n, reader.tone(point.child("spPr"), false)) {
            chart.points.push((n, tone));
        }
    }
    if chart.kind.kind.is_tree() || chart.kind.kind == ChartKind::Waterfall {
        chart.points.clear();
    }
}

// ------------------------------------------------------------------------------------------ writing

struct Writer<'a> {
    chart: &'a Chart,
    theme: &'a Theme,
    columns: Vec<ChartColumn>,
    out: String,
}

impl Writer<'_> {
    fn range(&self, from: ChartColumn, to: ChartColumn, len: usize) -> String {
        let at = |c| self.columns.iter().position(|have| *have == c).unwrap_or(0);
        let (from, to) = (column_name(at(from)), column_name(at(to)));
        format!("Sheet1!${from}$2:${to}${}", len.max(1) + 1)
    }

    fn points(&mut self, cells: &[String], numbers: bool) {
        for (n, cell) in cells.iter().enumerate().filter(|(_, c)| !c.is_empty()) {
            if numbers {
                if let Some(v) = number(cell) {
                    let _ = write!(self.out, r#"<cx:pt idx="{n}">{v}</cx:pt>"#);
                }
            } else {
                let text = xml_escape(cell);
                let _ = write!(self.out, r#"<cx:pt idx="{n}">{text}</cx:pt>"#);
            }
        }
    }

    fn data(&mut self, n: usize) {
        let chart = self.chart;
        let _ = write!(self.out, r#"<cx:data id="{n}">"#);
        if chart.categories.iter().any(|c| !c.is_empty()) {
            let outer = if chart.kind.kind.is_tree() {
                &chart.more.outer[..]
            } else {
                &[]
            };
            let first = if outer.is_empty() {
                ChartColumn::Labels
            } else {
                ChartColumn::Outer(0)
            };
            let len = chart.categories.len();
            let range = self.range(first, ChartColumn::Labels, len);
            let _ = write!(self.out, r#"<cx:strDim type="cat"><cx:f>{range}</cx:f>"#);
            for level in std::iter::once(&chart.categories).chain(outer.iter().rev()) {
                let _ = write!(self.out, r#"<cx:lvl ptCount="{}">"#, level.len());
                self.points(level, false);
                self.out.push_str("</cx:lvl>");
            }
            self.out.push_str("</cx:strDim>");
        }
        let values = &chart.series[n].values;
        let column = ChartColumn::Values(n);
        let kind = if chart.kind.kind.is_tree() {
            "size"
        } else {
            "val"
        };
        let format = match chart.up.format.as_str() {
            "" => "General",
            own => own,
        };
        let _ = write!(
            self.out,
            r#"<cx:numDim type="{kind}"><cx:f>{}</cx:f><cx:lvl ptCount="{}" formatCode="{}">"#,
            self.range(column, column, values.len()),
            values.len(),
            xml_escape(format)
        );
        self.points(values, true);
        self.out.push_str("</cx:lvl></cx:numDim></cx:data>");
    }

    fn title(&mut self, text: &str, size: u32, whole: bool) {
        self.out.push_str(if whole {
            r#"<cx:title pos="t" align="ctr" overlay="0"><cx:tx><cx:rich><a:bodyPr/>"#
        } else {
            "<cx:title><cx:tx><cx:rich><a:bodyPr/>"
        });
        for line in text.split('\n') {
            self.out.push_str(r#"<a:p><a:pPr algn="ctr">"#);
            text_look(self.chart, self.theme, size, &mut self.out);
            let _ = write!(
                self.out,
                r#"</a:pPr><a:r><a:rPr lang="en-US" sz="{size}"/><a:t>{}</a:t></a:r></a:p>"#,
                xml_escape(line)
            );
        }
        self.out.push_str("</cx:rich></cx:tx></cx:title>");
    }

    fn fill(&mut self, tone: &Tone) {
        self.out.push_str("<cx:spPr>");
        let fill = Fill::Solid(tone.clone());
        write_fill(&fill, self.theme, &|_| None, &mut self.out);
        self.out.push_str("</cx:spPr>");
    }

    fn series(&mut self, n: usize) {
        let chart = self.chart;
        let kind = chart.kind.kind;
        let Some(layout) = layout_of(kind) else {
            return;
        };
        let series = &chart.series[n];
        // Only boxes stand next to each other; other kinds show one series.
        let hidden = if n > 0 && kind != ChartKind::BoxWhisker {
            r#" hidden="1""#
        } else {
            ""
        };
        let _ = write!(
            self.out,
            concat!(
                r#"<cx:series layoutId="{}"{} uniqueId="{{00000000-0000-4000-8000-{:012X}}}">"#,
                "<cx:tx><cx:txData><cx:f>Sheet1!${}$1</cx:f><cx:v>{}</cx:v></cx:txData></cx:tx>"
            ),
            layout,
            hidden,
            n + 1,
            column_name(
                self.columns
                    .iter()
                    .position(|c| *c == ChartColumn::Values(n))
                    .unwrap_or(0)
            ),
            xml_escape(&series.name)
        );
        if let Some(tone) = &series.fill {
            self.fill(tone);
        }
        if n == 0 && !kind.is_tree() && kind != ChartKind::Waterfall && chart.series.len() == 1 {
            for (point, tone) in &chart.points {
                let _ = write!(self.out, r#"<cx:dataPt idx="{point}">"#);
                self.fill(tone);
                self.out.push_str("</cx:dataPt>");
            }
        }
        if kind == ChartKind::Waterfall {
            for (point, part) in chart.waterfall().iter().enumerate() {
                let Some((from, to)) = part else { continue };
                let total = chart.more.totals.contains(&(point as u32));
                let tone = match (total, to < from) {
                    (true, _) => 2,
                    (false, true) => 1,
                    _ => 0,
                };
                let _ = write!(self.out, r#"<cx:dataPt idx="{point}">"#);
                self.fill(&chart.tone(0, tone));
                self.out.push_str("</cx:dataPt>");
            }
        }
        if let Some(labels) = chart.labels {
            let place = match labels.place {
                LabelPlace::Usual => "",
                LabelPlace::Center => r#" pos="ctr""#,
                LabelPlace::InsideEnd => r#" pos="inEnd""#,
                LabelPlace::InsideBase => r#" pos="inBase""#,
                LabelPlace::OutsideEnd => r#" pos="outEnd""#,
            };
            let _ = write!(
                self.out,
                concat!(
                    r#"<cx:dataLabels{}><cx:visibility seriesName="{}" categoryName="{}" "#,
                    r#"value="{}"/></cx:dataLabels>"#
                ),
                place,
                u8::from(labels.series),
                u8::from(labels.category),
                u8::from(labels.value)
            );
        }
        let _ = write!(self.out, r#"<cx:dataId val="{n}"/>"#);
        self.settings();
        if kind == ChartKind::Histogram && chart.kind.form == 1 {
            self.out.push_str(r#"<cx:axisId val="1"/>"#);
        }
        self.out.push_str("</cx:series>");
    }

    fn settings(&mut self) {
        let (chart, more) = (self.chart, &self.chart.more);
        self.out.push_str("<cx:layoutPr>");
        match chart.kind.kind {
            ChartKind::Treemap => self
                .out
                .push_str(r#"<cx:parentLabelLayout val="overlapping"/>"#),
            ChartKind::Histogram if chart.categories.iter().any(|c| !c.is_empty()) => {
                self.out.push_str("<cx:aggregation/>");
            }
            ChartKind::Histogram => {
                self.out.push_str(r#"<cx:binning intervalClosed="r""#);
                for (name, end) in [("underflow", &more.underflow), ("overflow", &more.overflow)] {
                    if let Some(v) = number(end) {
                        let _ = write!(self.out, r#" {name}="{v}""#);
                    }
                }
                self.out.push('>');
                match &more.bins {
                    ChartBins::Automatic => {}
                    ChartBins::Width(width) => {
                        if let Some(v) = number(width) {
                            let _ = write!(self.out, r#"<cx:binSize val="{v}"/>"#);
                        }
                    }
                    ChartBins::Count(count) => {
                        let _ = write!(self.out, r#"<cx:binCount val="{count}"/>"#);
                    }
                }
                self.out.push_str("</cx:binning>");
            }
            ChartKind::BoxWhisker => {
                let method = if more.inclusive {
                    "inclusive"
                } else {
                    "exclusive"
                };
                let _ = write!(
                    self.out,
                    concat!(
                        r#"<cx:visibility meanLine="{}" meanMarker="{}" nonoutliers="{}" "#,
                        r#"outliers="{}"/><cx:statistics quartileMethod="{}"/>"#
                    ),
                    u8::from(more.mean_line),
                    u8::from(more.mean_marks),
                    u8::from(more.inner_points),
                    u8::from(more.outliers),
                    method
                );
            }
            ChartKind::Waterfall => {
                self.out
                    .push_str(r#"<cx:visibility connectorLines="1"/><cx:subtotals>"#);
                for n in &more.totals {
                    let _ = write!(self.out, r#"<cx:idx val="{n}"/>"#);
                }
                self.out.push_str("</cx:subtotals>");
            }
            _ => {}
        }
        self.out.push_str("</cx:layoutPr>");
    }

    fn axis(&mut self, up: bool) {
        let chart = self.chart;
        let axis = if up { &chart.up } else { &chart.across };
        let hidden = if axis.hidden { r#" hidden="1""# } else { "" };
        let _ = write!(self.out, r#"<cx:axis id="{}"{hidden}>"#, u8::from(up));
        if up {
            self.out.push_str("<cx:valScaling");
            for (name, end) in [("max", &axis.max), ("min", &axis.min)] {
                if let Some(v) = number(end) {
                    let _ = write!(self.out, r#" {name}="{v}""#);
                }
            }
            self.out.push_str("/>");
        } else {
            let gap = f64::from(chart.gap) / 100.0;
            let _ = write!(self.out, r#"<cx:catScaling gapWidth="{gap}"/>"#);
        }
        if let Some(title) = axis.title.as_deref().filter(|t| !t.trim().is_empty()) {
            self.title(title, u32::from(chart.text_size) * 50 * 10 / 9, false);
        }
        if axis.gridlines {
            self.out.push_str("<cx:majorGridlines/>");
        }
        self.out.push_str("<cx:tickLabels/>");
        if !axis.format.is_empty() {
            let format = xml_escape(&axis.format);
            let _ = write!(
                self.out,
                r#"<cx:numFmt formatCode="{format}" sourceLinked="0"/>"#
            );
        }
        self.out.push_str("</cx:axis>");
    }

    fn write(mut self) -> String {
        let chart = self.chart;
        self.out.push_str(concat!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
            "\n",
            r#"<cx:chartSpace xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" "#,
            r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" "#,
            r#"xmlns:cx="http://schemas.microsoft.com/office/drawing/2014/chartex">"#,
            r#"<cx:chartData><cx:externalData r:id="rId1" cx:autoUpdate="0"/>"#
        ));
        for n in 0..chart.series.len() {
            self.data(n);
        }
        self.out.push_str("</cx:chartData><cx:chart>");
        if let Some(title) = chart.title.as_deref().filter(|t| !t.trim().is_empty()) {
            self.title(title, u32::from(chart.text_size) * 50 * 14 / 9, true);
        }
        self.out.push_str("<cx:plotArea><cx:plotAreaRegion>");
        for n in 0..chart.series.len() {
            self.series(n);
        }
        let pareto = chart.kind.kind == ChartKind::Histogram && chart.kind.form == 1;
        if pareto {
            self.out.push_str(concat!(
                r#"<cx:series layoutId="paretoLine" ownerIdx="0" "#,
                r#"uniqueId="{00000000-0000-4000-8000-0000000F0001}">"#,
                r#"<cx:axisId val="2"/></cx:series>"#
            ));
        }
        self.out.push_str("</cx:plotAreaRegion>");
        if chart.kind.has_axes() {
            self.axis(false);
            self.axis(true);
            if pareto {
                self.out.push_str(concat!(
                    r#"<cx:axis id="2"><cx:valScaling max="1" min="0"/>"#,
                    r#"<cx:units unit="percentage"/><cx:tickLabels/></cx:axis>"#
                ));
            }
        }
        self.out.push_str("</cx:plotArea>");
        if let Some(place) = chart.legend {
            let place = match place {
                ChartPlace::Right => "r",
                ChartPlace::Left => "l",
                ChartPlace::Top => "t",
                ChartPlace::Bottom => "b",
            };
            let _ = write!(
                self.out,
                r#"<cx:legend pos="{place}" align="ctr" overlay="0"/>"#
            );
        }
        self.out.push_str("</cx:chart><cx:spPr>");
        write_fill(&chart.background, self.theme, &|_| None, &mut self.out);
        write_line(chart.border.as_ref(), self.theme, "a:ln", &mut self.out);
        self.out
            .push_str("</cx:spPr><cx:txPr><a:bodyPr/><a:p><a:pPr>");
        let size = u32::from(chart.text_size) * 50;
        text_look(chart, self.theme, size, &mut self.out);
        self.out
            .push_str(r#"</a:pPr><a:endParaRPr lang="en-US"/></a:p></cx:txPr></cx:chartSpace>"#);
        self.out
    }
}

/// The chart part. Its workbook has the relationship `rId1`.
pub(crate) fn write(chart: &Chart, theme: &Theme) -> String {
    let writer = Writer {
        chart,
        theme,
        columns: chart.columns(),
        out: String::new(),
    };
    writer.write()
}

/// The part with the colours that series and branches take in turn.
pub(crate) fn write_colors(chart: &Chart) -> String {
    let (id, method) = match chart.colors {
        ChartColors::Colorful(n) => (10 + n, "cycle"),
        ChartColors::Shades(n) => (14 + n, "withinLinear"),
    };
    let mut out = format!(
        concat!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
            "\n",
            r#"<cs:colorStyle xmlns:cs="http://schemas.microsoft.com/office/drawing/2012/chartStyle" "#,
            r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" meth="{}" id="{}">"#
        ),
        method, id
    );
    let count = match chart.colors {
        ChartColors::Colorful(_) => 6,
        ChartColors::Shades(_) => 1,
    };
    for n in 0..count {
        let tone = chart.colors.tone(n, 6);
        let slot = match (&chart.colors, &tone.color) {
            (ChartColors::Shades(n), _) => usize::from(*n) % 6 + 1,
            (_, kata_model::ColorValue::Theme { slot, .. }) => accent(*slot),
            _ => 1,
        };
        let _ = write!(out, r#"<a:schemeClr val="accent{slot}"/>"#);
    }
    if count == 6 {
        out.push_str(concat!(
            r#"<cs:variation/><cs:variation><a:lumMod val="60000"/></cs:variation>"#,
            r#"<cs:variation><a:lumMod val="80000"/><a:lumOff val="20000"/></cs:variation>"#
        ));
    }
    out + "</cs:colorStyle>"
}

fn accent(slot: ThemeColorSlot) -> usize {
    match slot {
        ThemeColorSlot::Accent2 => 2,
        ThemeColorSlot::Accent3 => 3,
        ThemeColorSlot::Accent4 => 4,
        ThemeColorSlot::Accent5 => 5,
        ThemeColorSlot::Accent6 => 6,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(kind: ChartKind) -> Chart {
        let all = ChartType::ALL.iter().flat_map(|g| g.1);
        let kind = all.into_iter().find(|t| t.1.kind == kind).expect("known").1;
        Chart::sample(kind)
    }

    fn again(chart: &Chart) -> Chart {
        let theme = Theme::default();
        let xml = write(chart, &theme);
        read(&xml, Some(&write_colors(chart)), &theme).expect("is a chart")
    }

    #[test]
    fn settings_of_each_kind_are_kept() {
        let mut chart = sample(ChartKind::Histogram);
        chart.more.bins = ChartBins::Width("7.5".into());
        chart.more.overflow = "40".into();
        chart.more.underflow = "5".into();
        chart.points = vec![(1, Tone::theme(ThemeColorSlot::Accent4))];
        chart.up.title = Some("How & many".into());
        chart.up.max = "20".into();
        chart.up.format = "0.0".into();
        chart.across.hidden = true;
        chart.gap = 30;
        assert_eq!(again(&chart), chart);
        chart.more.bins = ChartBins::Count(4);
        assert_eq!(again(&chart), chart);

        let mut chart = sample(ChartKind::BoxWhisker);
        chart.more.inclusive = true;
        chart.more.mean_line = true;
        chart.more.mean_marks = false;
        chart.more.outliers = false;
        chart.more.inner_points = true;
        chart.series[1].fill = Some(Tone::theme(ThemeColorSlot::Accent6));
        chart.series[2].values[3].clear();
        assert_eq!(again(&chart), chart);

        let mut chart = sample(ChartKind::Waterfall);
        chart.more.totals = vec![2];
        chart.title = None;
        chart.legend = Some(ChartPlace::Right);
        chart.light_text = true;
        assert_eq!(again(&chart), chart);

        let mut chart = sample(ChartKind::Sunburst);
        chart.more.outer[1][3].clear();
        chart.colors = ChartColors::Shades(4);
        chart.labels = None;
        assert_eq!(again(&chart), chart);
    }

    #[test]
    fn maps_and_damaged_charts_are_left_alone() {
        let theme = Theme::default();
        let map = write(&sample(ChartKind::Funnel), &theme).replace("funnel", "regionMap");
        assert!(read(&map, None, &theme).is_none());
        for xml in [
            "",
            "<cx:chartSpace/>",
            "<cx:chartSpace><cx:chart><cx:plotArea><cx:plotAreaRegion/></cx:plotArea></cx:chart></cx:chartSpace>",
        ] {
            assert!(read(xml, None, &theme).is_none());
        }
        let odd = concat!(
            r#"<cx:chartSpace><cx:chartData><cx:data id="0"><cx:numDim type="val">"#,
            r#"<cx:lvl ptCount="99999999999"><cx:pt idx="-1">x</cx:pt></cx:lvl></cx:numDim>"#,
            r#"</cx:data></cx:chartData><cx:chart><cx:plotArea><cx:plotAreaRegion>"#,
            r#"<cx:series layoutId="waterfall"><cx:dataId val="0"/></cx:series>"#,
            "</cx:plotAreaRegion></cx:plotArea></cx:chart></cx:chartSpace>"
        );
        assert_eq!(read(odd, None, &theme).expect("is a chart").series.len(), 1);
    }
}
