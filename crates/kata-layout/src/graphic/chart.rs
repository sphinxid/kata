//! Charts.

use std::f64::consts::{FRAC_PI_2, TAU};

use kata_model::graphic::chart::{nice_scale, number, shown_number};
use kata_model::graphic::{
    Chart, ChartAxis, ChartKind, ChartLabels, ChartPlace, LabelPlace, Stacking,
};
use kata_primitives::Color;

use super::sketch::{Hold, Ink, Sketch, rect_steps};
use super::{chart_kinds, chart_solid};
use crate::geometry::Step;

pub(super) const LINE: f64 = 1.33;
const EDGE: f64 = 7.0;

/// Colours of text and of thin lines.
pub(super) struct Look {
    pub text: Color,
    pub faint: Color,
    pub size: f64,
}

impl Look {
    pub fn ink(&self) -> Ink {
        Ink {
            size: self.size,
            bold: false,
            color: self.text,
        }
    }
}

pub(super) type Frame = [f64; 4];

/// The scale of an axis.
#[derive(Copy, Clone)]
pub(super) struct Scale {
    pub low: f64,
    pub high: f64,
    pub step: f64,
}

impl Scale {
    pub fn new((low, high): (f64, f64), axis: &ChartAxis, percent: bool, marks: f64) -> Self {
        let (mut low, mut high, mut step) = if percent {
            let low = if low < 0.0 { -1.0 } else { 0.0 };
            let step = [0.1, 0.2, 0.25, 0.5]
                .into_iter()
                .find(|s| (1.0 - low) / s <= marks.max(2.0) * 1.7);
            (low, 1.0, step.unwrap_or(0.5))
        } else {
            nice_scale(low, high, marks)
        };
        let (own_low, own_high) = (number(&axis.min), number(&axis.max));
        if own_low.is_some() || own_high.is_some() {
            let (a, b) = (own_low.unwrap_or(low), own_high.unwrap_or(high));
            if b > a {
                (low, high) = (a, b);
                if !percent {
                    step = nice_scale(0.0, b - a, marks).2;
                }
            }
        }
        // A thousand marks would only be a grey area.
        if (high - low) / step > 1000.0 {
            step = (high - low) / 10.0;
        }
        Self { low, high, step }
    }

    pub fn share(&self, v: f64) -> f64 {
        ((v - self.low) / (self.high - self.low)).clamp(-0.5, 1.5)
    }

    pub fn marks(&self) -> impl Iterator<Item = f64> + '_ {
        let count = ((self.high - self.low) / self.step + 1e-6).floor() as usize;
        (0..=count).map(|n| {
            let v = self.low + n as f64 * self.step;
            // Without the noise of adding up
            if v.abs() < self.step * 1e-9 { 0.0 } else { v }
        })
    }

    /// Where columns stand on.
    pub fn ground(&self) -> f64 {
        0.0_f64.clamp(self.low, self.high)
    }
}

pub(super) fn axis_text(value: f64, axis: &ChartAxis, percent: bool) -> String {
    let format = match axis.format.as_str() {
        "" | "General" if percent => "0%",
        format => format,
    };
    shown_number(value, format)
}

pub(super) fn draw(s: &mut Sketch<'_>, chart: &Chart, frame: Frame) {
    let [x, y, w, h] = frame;
    let steps = rect_steps(frame);
    s.fill_with(&steps, &chart.background, frame);
    if let Some(line) = &chart.border {
        s.outline(&steps, line);
    }
    let look = Look {
        text: if chart.light_text {
            Color::rgb(0xF2, 0xF2, 0xF2)
        } else {
            Color::rgb(0x59, 0x59, 0x59)
        },
        faint: if chart.light_text {
            Color::rgb(0x7F, 0x7F, 0x7F)
        } else {
            Color::rgb(0xD9, 0xD9, 0xD9)
        },
        size: f64::from(chart.text_size.clamp(2, 400)) / 2.0,
    };
    let mut room = [
        x + EDGE,
        y + EDGE,
        (w - 2.0 * EDGE).max(1.0),
        (h - 2.0 * EDGE).max(1.0),
    ];
    if let Some(title) = chart.title.as_deref().filter(|t| !t.trim().is_empty()) {
        let size = look.size * 14.0 / 9.0;
        for line in s.wrap(title, room[2], size, false) {
            let ink = Ink { size, ..look.ink() };
            let middle = (x + w / 2.0, room[1] + size * LINE / 2.0);
            s.write(&line, middle, Hold::Middle, ink);
            cut_top(&mut room, size * LINE);
        }
        cut_top(&mut room, look.size * 0.6);
    }
    if let Some(place) = chart.legend {
        legend(s, chart, &look, place, &mut room);
    }
    if room[2] < 12.0 || room[3] < 12.0 || chart.series.is_empty() {
        return;
    }
    match chart.kind.kind {
        ChartKind::Pie if chart.kind.form == 1 => chart_solid::pie(s, chart, &look, room),
        ChartKind::Pie | ChartKind::Doughnut => round(s, chart, &look, room),
        ChartKind::Radar => radar(s, chart, &look, room),
        ChartKind::Scatter | ChartKind::Bubble => scatter(s, chart, &look, room),
        ChartKind::OfPie => chart_kinds::beside_pie(s, chart, &look, room),
        ChartKind::Stock => chart_kinds::stock(s, chart, &look, room),
        ChartKind::Surface => chart_solid::surface(s, chart, &look, room),
        ChartKind::Treemap => chart_kinds::treemap(s, chart, &look, room),
        ChartKind::Sunburst => chart_kinds::sunburst(s, chart, &look, room),
        ChartKind::Histogram => chart_kinds::histogram(s, chart, &look, room),
        ChartKind::BoxWhisker => chart_kinds::boxes(s, chart, &look, room),
        ChartKind::Waterfall => chart_kinds::waterfall(s, chart, &look, room),
        ChartKind::Funnel => chart_kinds::funnel(s, chart, &look, room),
        _ => categories(s, chart, &look, room),
    }
}

pub(super) fn cut_top(room: &mut Frame, by: f64) {
    room[1] += by;
    room[3] = (room[3] - by).max(0.0);
}

// ------------------------------------------------------------------------------------------- legend

/// Colour, name, and whether it stands for a line.
fn legend_entries(s: &Sketch<'_>, chart: &Chart) -> Vec<(Color, String, bool)> {
    let named = |(n, name): (usize, String)| (s.color(&chart.tone(0, n)), name, false);
    match chart.kind.kind {
        ChartKind::Treemap | ChartKind::Sunburst => {
            let names = chart.tree().into_iter().map(|b| b.name);
            return names.enumerate().map(named).collect();
        }
        ChartKind::Waterfall => {
            let names = ["Increase", "Decrease", "Total"].map(str::to_string);
            return names.into_iter().enumerate().map(named).collect();
        }
        ChartKind::Surface => return chart_solid::bands(s, chart),
        _ => {}
    }
    if chart.kind.is_round() {
        let count = chart.color_count();
        let other = chart.kind.kind == ChartKind::OfPie && chart.beside_pie() > 0;
        let other = other.then(|| (s.color(&chart.tone(0, count)), "Other".to_string(), false));
        return (0..count)
            .map(|n| {
                let name = chart.categories.get(n).cloned().unwrap_or_default();
                let name = if name.is_empty() {
                    (n + 1).to_string()
                } else {
                    name
                };
                (s.color(&chart.tone(0, n)), name, false)
            })
            .chain(other)
            .collect();
    }
    let solid = chart.kind.is_solid();
    let lines = !solid
        && matches!(
            chart.kind.kind,
            ChartKind::Line | ChartKind::Scatter | ChartKind::Radar
        )
        && (chart.kind.lines || chart.kind.kind == ChartKind::Line);
    let all = chart.series.iter().enumerate();
    all.map(|(n, series)| {
        let name = series_name(chart, n);
        let stock = chart.kind.kind == ChartKind::Stock;
        if stock && (n > 0 || chart.kind.form < 2) {
            // Prices are lines of one colour.
            let clear = Color {
                a: 0,
                ..Color::WHITE
            };
            return (clear, name, false);
        }
        (s.color(&chart.tone(n, 0)), name, lines || series.as_line)
    })
    .collect()
}

pub(super) fn series_name(chart: &Chart, n: usize) -> String {
    let name = &chart.series[n].name;
    if name.trim().is_empty() {
        format!("Series{}", n + 1)
    } else {
        name.clone()
    }
}

fn legend(s: &mut Sketch<'_>, chart: &Chart, look: &Look, place: ChartPlace, room: &mut Frame) {
    let entries = legend_entries(s, chart);
    let high = look.size * 1.6;
    let sign = |line: bool| if line { 22.0 } else { 7.0 };
    let ink = look.ink();
    let draw = |s: &mut Sketch<'_>, x: f64, y: f64, entry: &(Color, String, bool)| {
        let (color, name, line) = entry;
        if *line {
            s.line((x, y), (x + 18.0, y), 2.25, *color);
            if chart.kind.markers {
                s.dot((x + 9.0, y), 2.6, *color);
            }
        } else {
            s.fill(&rect_steps([x, y - 2.5, 5.0, 5.0]), *color);
        }
        s.write(name, (x + sign(*line), y), Hold::Start, ink);
    };
    let [x, y, w, h] = *room;
    match place {
        ChartPlace::Top | ChartPlace::Bottom => {
            // As many rows as it takes, each in the middle
            type Row = (f64, Vec<(Color, String, bool)>);
            let mut rows: Vec<Row> = vec![(0.0, Vec::new())];
            for (color, name, line) in entries {
                let most = w - sign(line) - 4.0;
                let name = s.fitted(&name, most, look.size, false);
                let wide = sign(line) + s.width(&name, look.size, false) + 12.0;
                let row = rows.last_mut().expect("there is one");
                if !row.1.is_empty() && row.0 + wide - 12.0 > w {
                    rows.push((wide, vec![(color, name, line)]));
                } else {
                    row.0 += wide;
                    row.1.push((color, name, line));
                }
            }
            let all = (rows.len() as f64 * high).min(h * 0.6);
            let mut at = if place == ChartPlace::Top {
                y
            } else {
                y + h - all
            } + high / 2.0;
            for (wide, row) in rows {
                if at > y + h {
                    break;
                }
                let mut left = x + f64::midpoint(w - wide, 12.0);
                for entry in &row {
                    draw(s, left, at, entry);
                    left += sign(entry.2) + s.width(&entry.1, look.size, false) + 12.0;
                }
                at += high;
            }
            if place == ChartPlace::Top {
                cut_top(room, all + 4.0);
            } else {
                room[3] = (h - all - 4.0).max(0.0);
            }
        }
        ChartPlace::Left | ChartPlace::Right => {
            let widest = entries
                .iter()
                .map(|e| sign(e.2) + s.width(&e.1, look.size, false));
            let wide = widest.fold(0.0, f64::max).min(w * 0.4);
            let left = if place == ChartPlace::Left {
                x
            } else {
                x + w - wide
            };
            let count = entries.len().min((h / high) as usize);
            let mut at = y + (h - count as f64 * high) / 2.0 + high / 2.0;
            for mut entry in entries.into_iter().take(count) {
                entry.1 = s.fitted(&entry.1, wide - sign(entry.2) + 0.5, look.size, false);
                draw(s, left, at, &entry);
                at += high;
            }
            if place == ChartPlace::Left {
                room[0] += wide + 10.0;
            }
            room[2] = (w - wide - 10.0).max(0.0);
        }
    }
}

// -------------------------------------------------------------------------- charts with categories

/// Where the values of the series start and end, with others below them.
pub(super) struct Stack {
    /// By series and category: from and to, `None` for gaps.
    pub parts: Vec<Vec<Option<(f64, f64)>>>,
}

impl Stack {
    pub fn new(chart: &Chart, count: usize) -> Self {
        let stacking = chart.kind.stacking;
        let mut sums = vec![0.0; count];
        if stacking == Stacking::Percent {
            for (n, sum) in sums.iter_mut().enumerate() {
                let all = chart.series.iter().filter(|s| !s.as_line);
                *sum = all.filter_map(|s| s.value(n)).map(f64::abs).sum();
            }
        }
        let lines = matches!(chart.kind.kind, ChartKind::Line | ChartKind::Area);
        // Values below zero grow downwards on their own.
        let (mut up, mut down) = (vec![0.0; count], vec![0.0; count]);
        let mut parts = Vec::new();
        for series in &chart.series {
            let part = |n: usize| {
                let v = series.value(n)?;
                if stacking == Stacking::None || series.as_line {
                    return Some((0.0, v));
                }
                let v = match stacking {
                    Stacking::Percent if sums[n] > 0.0 => v / sums[n],
                    Stacking::Percent => 0.0,
                    _ => v,
                };
                let base = if v < 0.0 && !lines {
                    &mut down[n]
                } else {
                    &mut up[n]
                };
                let from = *base;
                *base += v;
                Some((from, *base))
            };
            parts.push((0..count).map(part).collect());
        }
        Self { parts }
    }

    pub fn range(&self, wanted: impl Fn(usize) -> bool) -> (f64, f64) {
        let parts = self.parts.iter().enumerate().filter(|(n, _)| wanted(*n));
        let ends = parts.flat_map(|(_, p)| p.iter().flatten().map(|p| p.1));
        ends.fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)))
    }
}

/// The titles of the axes at the left and at the bottom.
fn axis_titles(
    s: &mut Sketch<'_>,
    look: &Look,
    (bottom, left): (&ChartAxis, &ChartAxis),
    room: &mut Frame,
) {
    let size = look.size * 10.0 / 9.0;
    let ink = Ink { size, ..look.ink() };
    let text = |axis: &ChartAxis| axis.title.clone().filter(|t| !t.trim().is_empty());
    let high = size * LINE + 2.0;
    let (bottom, left) = (text(bottom), text(left));
    let [x, y, w, h] = *room;
    if let Some(title) = &bottom {
        let shift = if left.is_some() { high / 2.0 } else { 0.0 };
        let middle = (x + w / 2.0 + shift, y + h - high / 2.0);
        s.write(title, middle, Hold::Middle, ink);
        room[3] = (h - high).max(0.0);
    }
    if let Some(title) = &left {
        s.write_turned(title, (x + high / 2.0, y + room[3] / 2.0), 270.0, ink);
        room[0] += high;
        room[2] = (w - high).max(0.0);
    }
}

/// What the plot of a chart with labels along one axis needs to know.
pub(super) struct Wanted<'a> {
    pub labels: &'a [String],
    pub range: (f64, f64),
    /// Of the values that count on the axis at the right, and the settings of that.
    pub second: Option<((f64, f64), ChartAxis)>,
    pub percent: bool,
    /// The first and the last label are at the ends of the axis.
    pub to_edges: bool,
    /// How many layers there are behind each other, 0 for a flat chart.
    pub layers: usize,
}

/// The area between the axes.
pub(super) struct Plot {
    pub area: Frame,
    pub scale: Scale,
    pub other: Option<Scale>,
    /// How much of the axis each label has.
    pub step: f64,
    pub to_edges: bool,
    pub sideways: bool,
    reversed: [bool; 2],
    /// How far the back wall is moved to the right and up.
    pub depth: (f64, f64),
}

impl Plot {
    /// From the way along the axis and the share of the scale to the page.
    pub fn place(&self, t: f64, v: f64) -> (f64, f64) {
        let [x, y, w, h] = self.area;
        let [back, down] = self.reversed;
        let v = if down { 1.0 - v } else { v };
        if self.sideways {
            // The first category of a bar chart is at the bottom.
            let t = if back { t } else { 1.0 - t };
            (x + w * v, y + h * t)
        } else {
            let t = if back { 1.0 - t } else { t };
            (x + w * t, y + h * (1.0 - v))
        }
    }

    /// The same, some way to the back wall.
    pub fn deep(&self, t: f64, v: f64, z: f64) -> (f64, f64) {
        let (x, y) = self.place(t, v);
        (x + self.depth.0 * z, y - self.depth.1 * z)
    }

    pub fn middle(&self, n: usize) -> f64 {
        if self.to_edges {
            n as f64 * self.step
        } else {
            (n as f64 + 0.5) * self.step
        }
    }

    /// Where a value is on the scale.
    pub fn share(&self, v: f64) -> f64 {
        self.scale.share(v).clamp(0.0, 1.0)
    }

    pub fn ground(&self) -> f64 {
        self.share(self.scale.ground())
    }

    /// The line the columns stand on.
    pub fn floor(&self, s: &mut Sketch<'_>, chart: &Chart, look: &Look) {
        if !chart.across.hidden {
            let ground = self.ground();
            s.line(
                self.place(0.0, ground),
                self.place(1.0, ground),
                0.75,
                look.faint,
            );
        }
    }
}

/// Finds the room for the plot, and draws its axes and lines.
#[allow(clippy::too_many_lines)]
pub(super) fn plot(
    s: &mut Sketch<'_>,
    chart: &Chart,
    look: &Look,
    mut room: Frame,
    wanted: &Wanted<'_>,
) -> Option<Plot> {
    let sideways = matches!(chart.kind.kind, ChartKind::Bar | ChartKind::Funnel);
    if sideways {
        axis_titles(s, look, (&chart.up, &chart.across), &mut room);
    } else {
        axis_titles(s, look, (&chart.across, &chart.up), &mut room);
    }
    let labels = wanted.labels;
    let count = labels.len();
    let percent = wanted.percent;
    let line_high = look.size * LINE;

    // The longer the axis, the more marks it has.
    let along = if sideways { room[2] } else { room[3] };
    let per_mark = if sideways {
        look.size * 5.0
    } else {
        look.size * 3.0
    };
    let marks = ((along - line_high * 1.5) / per_mark).clamp(2.0, 12.0);
    let scale = Scale::new(wanted.range, &chart.up, percent, marks);
    let other = wanted.second.as_ref();
    let other = other.map(|(range, axis)| (Scale::new(*range, axis, false, marks), axis));

    let wide = |s: &Sketch<'_>, scale: &Scale, axis: &ChartAxis, percent| {
        let texts = scale.marks().map(|v| axis_text(v, axis, percent));
        let widths = texts.map(|t| s.width(&t, look.size, false));
        widths.fold(0.0, f64::max)
    };
    let values_wide = wide(s, &scale, &chart.up, percent);
    let [mut x, mut y, mut w, mut h] = room;
    let mut turned = 0.0_f64;
    let mut every = 1;
    if sideways {
        if !chart.up.hidden {
            h -= line_high + 4.0;
            // The last number is in the middle below its mark.
            w -= values_wide / 2.0;
        }
        if !chart.across.hidden {
            let widest = labels.iter().map(|t| s.width(t, look.size, false));
            let widest = widest.fold(0.0, f64::max).min(w * 0.4) + 6.0;
            x += widest;
            w -= widest;
        } else if !chart.up.hidden {
            x += values_wide / 2.0;
            w -= values_wide / 2.0;
        }
    } else {
        if !chart.up.hidden {
            x += values_wide + 6.0;
            w -= values_wide + 6.0;
            y += line_high / 2.0;
            h -= line_high / 2.0;
        }
        if let Some((other, axis)) = &other {
            w -= wide(s, other, axis, false) + 6.0;
        }
        if !chart.across.hidden && wanted.to_edges {
            // The first and the last label are below the ends of the axis.
            let half = |s: &Sketch<'_>, n: usize| {
                let word = labels[n]
                    .split_whitespace()
                    .map(|w| s.width(w, look.size, false));
                word.fold(0.0, f64::max).min(w * 0.3) / 2.0
            };
            let lead = (half(s, 0) - (x - room[0])).max(0.0);
            let tail = (half(s, count - 1) - (room[0] + room[2] - x - w)).max(0.0);
            (x, w) = (x + lead, w - lead - tail);
        }
    }
    let mut depth = (0.0, 0.0);
    if wanted.layers > 0 {
        let each = if sideways { h } else { w } / count.max(1) as f64;
        let layer = each / (1.0 + f64::from(chart.gap) / 100.0);
        let most = w.min(h) * 0.35;
        let deep = (layer * 0.8 * wanted.layers as f64).clamp(w.min(h) * 0.06, most.max(1.0));
        depth = (deep * 0.8, deep * 0.6);
        y += depth.1;
        h -= depth.1;
        w -= depth.0;
    }
    if !sideways && !chart.across.hidden {
        let each = w / count as f64;
        let words = |t: &String| {
            let words = t.split_whitespace().map(|w| s.width(w, look.size, false));
            words.fold(0.0, f64::max)
        };
        let longest_word = labels.iter().map(words).fold(0.0, f64::max);
        if longest_word <= each - 2.0 {
            let lines = labels
                .iter()
                .map(|t| s.wrap(t, each - 2.0, look.size, false));
            let lines = lines.map(|l| l.len()).max().unwrap_or(1).min(3);
            h -= line_high * lines as f64 + 4.0;
        } else {
            // Turned labels need less room next to each other, though not below.
            every = (line_high / each).ceil().max(1.0) as usize;
            let widest = labels.iter().map(|t| s.width(t, look.size, false));
            turned = widest.fold(0.0, f64::max).min(h * 0.4);
            h -= turned + 6.0;
        }
    }
    if w < 4.0 || h < 4.0 {
        return None;
    }
    let step = if wanted.to_edges {
        1.0 / (count - 1) as f64
    } else {
        1.0 / count as f64
    };
    let made = Plot {
        area: [x, y, w, h],
        scale,
        other: other.as_ref().map(|o| o.0),
        step,
        to_edges: wanted.to_edges,
        sideways,
        // A funnel starts at the top.
        reversed: [
            chart.across.reversed || chart.kind.kind == ChartKind::Funnel,
            chart.up.reversed,
        ],
        depth,
    };
    let solid = wanted.layers > 0;
    let ink = look.ink();
    for v in scale.marks() {
        let share = scale.share(v);
        if chart.up.gridlines {
            let line = [
                made.place(0.0, share),
                made.deep(0.0, share, 1.0),
                made.deep(1.0, share, 1.0),
            ];
            if solid {
                s.line(line[0], line[1], 0.75, look.faint);
            }
            s.line(line[1], line[2], 0.75, look.faint);
        }
        if !chart.up.hidden {
            let text = axis_text(v, &chart.up, percent);
            if sideways {
                let at = (made.place(0.0, share).0, y + h + 4.0 + line_high / 2.0);
                s.write(&text, at, Hold::Middle, ink);
            } else {
                s.write(&text, (x - 6.0, made.place(0.0, share).1), Hold::End, ink);
            }
        }
    }
    if let Some((other, axis)) = &other {
        for v in other.marks() {
            let at = (x + w + 6.0, y + h * (1.0 - other.share(v)));
            s.write(&axis_text(v, axis, false), at, Hold::Start, ink);
        }
    }
    if chart.across.gridlines {
        for n in 0..=count {
            let t = (n as f64 * step).min(1.0);
            let ends = (made.deep(t, 0.0, 1.0), made.deep(t, 1.0, 1.0));
            s.line(ends.0, ends.1, 0.75, look.faint);
        }
    }
    if !chart.across.hidden {
        for (n, text) in labels.iter().enumerate().step_by(every) {
            let at = made.place(made.middle(n), 0.0);
            if sideways {
                let text = s.fitted(text, x - room[0] - 5.0, look.size, false);
                s.write(&text, (x - 6.0, at.1), Hold::End, ink);
            } else if turned > 0.0 {
                let text = s.fitted(text, turned, look.size, false);
                let wide = s.width(&text, look.size, false);
                s.write_turned(&text, (at.0, y + h + 5.0 + wide / 2.0), 270.0, ink);
            } else {
                let lines = s.wrap(text, w * step - 2.0, look.size, false);
                for (l, line) in lines.iter().take(3).enumerate() {
                    let below = y + h + 4.0 + line_high * (l as f64 + 0.5);
                    s.write(line, (at.0, below), Hold::Middle, ink);
                }
            }
        }
    }
    Some(made)
}

/// The names below the axis; those without one are counted.
pub(super) fn label_texts(chart: &Chart) -> Vec<String> {
    let longest = chart.series.iter().map(|s| s.values.len()).max();
    let count = longest.unwrap_or(0).max(chart.categories.len()).max(1);
    let label = |n: usize| {
        let own = chart.categories.get(n).filter(|c| !c.trim().is_empty());
        own.cloned().unwrap_or_else(|| (n + 1).to_string())
    };
    (0..count).map(label).collect()
}

/// Note of a point: series, place in it, where it is, and how it is held there.
pub(super) type Notes = Vec<(usize, usize, (f64, f64), Hold)>;

fn categories(s: &mut Sketch<'_>, chart: &Chart, look: &Look, room: Frame) {
    let labels = label_texts(chart);
    let count = labels.len();
    let stack = Stack::new(chart, count);
    let kind = chart.kind.kind;
    let second = |n: usize| chart.series[n].second_axis;
    let other = chart.series.iter().any(|s| s.second_axis);
    let layers = match (chart.kind.is_solid(), chart.kind.form) {
        (true, 2) => chart.series.len(),
        (true, _) => 1,
        _ => 0,
    };
    let wanted = Wanted {
        labels: &labels,
        range: stack.range(|n| !second(n)),
        second: other.then(|| (stack.range(second), ChartAxis::default())),
        percent: chart.kind.stacking == Stacking::Percent,
        to_edges: kind == ChartKind::Area && count > 1,
        layers,
    };
    let Some(plot) = plot(s, chart, look, room, &wanted) else {
        return;
    };
    let mut notes: Notes = Vec::new();
    if layers > 0 {
        chart_solid::draw(s, chart, look, &plot, &stack, &mut notes);
    } else {
        flat(s, chart, look, &plot, &stack, &mut notes);
    }
    for (n, c, at, hold) in notes {
        let value = chart.series[n].value(c).unwrap_or(0.0);
        note(s, chart, look, (n, c), value, None, at, hold);
    }
}

pub(super) fn flat(
    s: &mut Sketch<'_>,
    chart: &Chart,
    look: &Look,
    plot: &Plot,
    stack: &Stack,
    notes: &mut Notes,
) {
    let count = stack.parts.first().map_or(0, Vec::len);
    let place = |t: f64, v: f64| plot.place(t, v);
    let (sideways, step) = (plot.sideways, plot.step);
    // The columns that stand next to each other
    let stacked = chart.kind.stacking != Stacking::None;
    let bars: Vec<usize> = (0..chart.series.len())
        .filter(|n| !chart.series[*n].as_line)
        .collect();
    let is_bar = matches!(chart.kind.kind, ChartKind::Column | ChartKind::Bar);
    let other = plot.other.as_ref();
    let scale_of = |n: usize| {
        let own = other.filter(|_| chart.series[n].second_axis);
        own.unwrap_or(&plot.scale)
    };
    if is_bar {
        let beside = if stacked { 1 } else { bars.len().max(1) };
        let cover = f64::from(chart.overlap.clamp(-100, 100)) / 100.0;
        let cover = if stacked { 0.0 } else { cover };
        let units = beside as f64 - (beside - 1) as f64 * cover + f64::from(chart.gap) / 100.0;
        let thick = step / units;
        for (b, &n) in bars.iter().enumerate() {
            for (c, part) in stack.parts[n].iter().enumerate() {
                let Some((from, to)) = *part else { continue };
                let scale = scale_of(n);
                let from = if stacked { from } else { scale.ground() };
                let nth = if stacked { 0.0 } else { b as f64 };
                let start = plot.middle(c) - step / 2.0
                    + thick * (f64::from(chart.gap) / 200.0 + nth * (1.0 - cover));
                let a = place(start, scale.share(from).clamp(0.0, 1.0));
                let z = place(start + thick, scale.share(to).clamp(0.0, 1.0));
                let bar = [
                    a.0.min(z.0),
                    a.1.min(z.1),
                    (a.0 - z.0).abs(),
                    (a.1 - z.1).abs(),
                ];
                let color = s.color(&chart.tone(n, c));
                s.fill(&rect_steps(bar), color);
                notes.push((
                    n,
                    c,
                    bar_note(chart, look, bar, (sideways, to < from)),
                    Hold::Middle,
                ));
                if sideways
                    && !stacked
                    && let Some(note) = notes.last_mut()
                    && matches!(place_of(chart), LabelPlace::Usual | LabelPlace::OutsideEnd)
                {
                    note.3 = if to < from { Hold::End } else { Hold::Start };
                }
            }
        }
    }
    if chart.kind.kind == ChartKind::Area {
        // Those in front do not hide the others when they are drawn from the back.
        let order: Vec<usize> = if stacked {
            (0..chart.series.len()).rev().collect()
        } else {
            (0..chart.series.len()).collect()
        };
        for n in order {
            let scale = scale_of(n);
            let ground = scale.share(scale.ground());
            let part = |c: usize| stack.parts[n][c].unwrap_or((0.0, 0.0));
            let mut steps = Vec::new();
            for c in 0..count {
                let (px, py) = place(plot.middle(c), scale.share(part(c).1).clamp(0.0, 1.0));
                steps.push(if c == 0 {
                    Step::Move(px, py)
                } else {
                    Step::Line(px, py)
                });
            }
            for c in (0..count).rev() {
                let low = if stacked {
                    scale.share(part(c).0).clamp(0.0, 1.0)
                } else {
                    ground
                };
                let (px, py) = place(plot.middle(c), low);
                steps.push(Step::Line(px, py));
            }
            steps.push(Step::Close);
            let color = s.color(&chart.tone(n, 0));
            s.fill(&steps, color);
            for c in 0..count {
                let (from, to) = part(c);
                let at = place(plot.middle(c), scale.share(f64::midpoint(from, to)));
                notes.push((n, c, at, Hold::Middle));
            }
        }
    }
    // The axis covers the feet of the columns.
    plot.floor(s, chart, look);
    for n in 0..chart.series.len() {
        if chart.kind.kind != ChartKind::Line && !chart.series[n].as_line {
            continue;
        }
        let scale = scale_of(n);
        let points: Vec<Option<(f64, f64)>> = stack.parts[n]
            .iter()
            .enumerate()
            .map(|(c, part)| {
                let v = scale.share((*part)?.1).clamp(0.0, 1.0);
                Some(place(plot.middle(c), v))
            })
            .collect();
        let color = s.color(&chart.tone(n, 0));
        curve(s, &points, chart.kind.smooth, color);
        for (c, at) in points.iter().enumerate() {
            let Some(at) = *at else { continue };
            if chart.kind.markers {
                s.dot(at, 2.75, color);
            }
            let above = if place_of(chart) == LabelPlace::Center {
                0.0
            } else {
                look.size * 0.9
            };
            notes.push((n, c, (at.0, at.1 - above), Hold::Middle));
        }
    }
}

pub(super) fn place_of(chart: &Chart) -> LabelPlace {
    chart.labels.map(|l| l.place).unwrap_or_default()
}

/// Where the label of a column is.
pub(super) fn bar_note(
    chart: &Chart,
    look: &Look,
    [x, y, w, h]: Frame,
    (sideways, below): (bool, bool),
) -> (f64, f64) {
    let stacked = chart.kind.stacking != Stacking::None;
    let place = match place_of(chart) {
        LabelPlace::Usual | LabelPlace::OutsideEnd if stacked => LabelPlace::Center,
        LabelPlace::Usual => LabelPlace::OutsideEnd,
        place => place,
    };
    let off = look.size * 0.75;
    if sideways {
        let (end, base, out) = if below {
            (x, x + w, -1.0)
        } else {
            (x + w, x, 1.0)
        };
        let at = match place {
            LabelPlace::Center | LabelPlace::Usual => x + w / 2.0,
            LabelPlace::InsideEnd => end - out * off * 1.5,
            LabelPlace::InsideBase => base + out * off * 1.5,
            LabelPlace::OutsideEnd => end + out * 3.0,
        };
        return (at, y + h / 2.0);
    }
    let (end, base, out) = if below {
        (y + h, y, 1.0)
    } else {
        (y, y + h, -1.0)
    };
    let at = match place {
        LabelPlace::Center | LabelPlace::Usual => y + h / 2.0,
        LabelPlace::InsideEnd => end - out * off,
        LabelPlace::InsideBase => base + out * off,
        LabelPlace::OutsideEnd => end + out * off,
    };
    (x + w / 2.0, at)
}

/// What the label of a point says.
pub(super) fn note_text(
    chart: &Chart,
    labels: ChartLabels,
    (n, c): (usize, usize),
    value: f64,
    share: Option<f64>,
) -> String {
    let mut parts = Vec::new();
    if labels.series {
        parts.push(series_name(chart, n));
    }
    if labels.category {
        parts.push(chart.categories.get(c).cloned().unwrap_or_default());
    }
    if labels.value {
        let format = if chart.up.format.is_empty() {
            "General"
        } else {
            &chart.up.format
        };
        parts.push(shown_number(value, format));
    }
    if labels.percent
        && let Some(share) = share
    {
        parts.push(shown_number(share, "0%"));
    }
    parts.join("; ")
}

#[allow(clippy::too_many_arguments)]
pub(super) fn note(
    s: &mut Sketch<'_>,
    chart: &Chart,
    look: &Look,
    which: (usize, usize),
    value: f64,
    share: Option<f64>,
    at: (f64, f64),
    hold: Hold,
) {
    if let Some(labels) = chart.labels {
        let text = note_text(chart, labels, which, value, share);
        s.write(&text, at, hold, look.ink());
    }
}

/// A line through points, broken where one is missing.
pub(super) fn curve(s: &mut Sketch<'_>, points: &[Option<(f64, f64)>], smooth: bool, color: Color) {
    for part in points.split(Option::is_none) {
        let part: Vec<(f64, f64)> = part.iter().flatten().copied().collect();
        if part.len() < 2 {
            continue;
        }
        let mut steps = vec![Step::Move(part[0].0, part[0].1)];
        for n in 1..part.len() {
            let (a, b) = (part[n - 1], part[n]);
            if smooth {
                // Each piece leaves a point in the direction from the one before to the next.
                let before = part[n.saturating_sub(2)];
                let after = part[(n + 1).min(part.len() - 1)];
                let lead = (a.0 + (b.0 - before.0) / 6.0, a.1 + (b.1 - before.1) / 6.0);
                let tail = (b.0 - (after.0 - a.0) / 6.0, b.1 - (after.1 - a.1) / 6.0);
                steps.push(Step::Cubic([lead.0, lead.1, tail.0, tail.1, b.0, b.1]));
            } else {
                steps.push(Step::Line(b.0, b.1));
            }
        }
        s.stroke(&steps, 2.25, color);
    }
}

// ------------------------------------------------------------------------------ scatter and bubbles

fn scatter(s: &mut Sketch<'_>, chart: &Chart, look: &Look, mut room: Frame) {
    axis_titles(s, look, (&chart.across, &chart.up), &mut room);
    let points: Vec<Vec<Option<(f64, f64, f64)>>> = chart
        .series
        .iter()
        .map(|series| {
            let xs = if series.xs.is_empty() {
                &chart.categories
            } else {
                &series.xs
            };
            (0..series.values.len())
                .map(|n| {
                    let size = series.sizes.get(n).and_then(|v| number(v));
                    let x = xs.get(n).and_then(|v| number(v));
                    // Without a place to the right they are counted.
                    let x = x.unwrap_or(n as f64 + 1.0);
                    Some((x, series.value(n)?, size.unwrap_or(1.0)))
                })
                .collect()
        })
        .collect();
    let range = |part: fn(&(f64, f64, f64)) -> f64| {
        let all = points.iter().flatten().flatten().map(part);
        all.fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)))
    };
    let line_high = look.size * LINE;
    let [mut x, mut y, mut w, mut h] = room;
    let up = Scale::new(
        range(|p| p.1),
        &chart.up,
        false,
        ((h - line_high * 1.5) / (look.size * 3.0)).clamp(2.0, 12.0),
    );
    let right = Scale::new(
        range(|p| p.0),
        &chart.across,
        false,
        (w / (look.size * 5.0)).clamp(2.0, 12.0),
    );
    if !chart.up.hidden {
        let texts = up.marks().map(|v| axis_text(v, &chart.up, false));
        let widths = texts.map(|t| s.width(&t, look.size, false));
        let wide = widths.fold(0.0, f64::max) + 6.0;
        (x, w) = (x + wide, w - wide);
        (y, h) = (y + line_high / 2.0, h - line_high / 2.0);
    }
    if !chart.across.hidden {
        h -= line_high + 4.0;
        let last = s.width(
            &axis_text(right.high, &chart.across, false),
            look.size,
            false,
        );
        w -= last / 2.0;
    }
    if w < 4.0 || h < 4.0 {
        return;
    }
    let place = |a: f64, b: f64| {
        let (mut a, mut b) = (right.share(a), up.share(b));
        if chart.across.reversed {
            a = 1.0 - a;
        }
        if chart.up.reversed {
            b = 1.0 - b;
        }
        (x + w * a, y + h * (1.0 - b))
    };
    let ink = look.ink();
    for v in up.marks() {
        let at = place(right.low, v);
        if chart.up.gridlines {
            s.line(at, place(right.high, v), 0.75, look.faint);
        }
        if !chart.up.hidden {
            s.write(
                &axis_text(v, &chart.up, false),
                (x - 6.0, at.1),
                Hold::End,
                ink,
            );
        }
    }
    for v in right.marks() {
        let at = place(v, up.low);
        if chart.across.gridlines {
            s.line(at, place(v, up.high), 0.75, look.faint);
        }
        if !chart.across.hidden {
            let below = (at.0, y + h + 4.0 + line_high / 2.0);
            s.write(
                &axis_text(v, &chart.across, false),
                below,
                Hold::Middle,
                ink,
            );
        }
    }
    let axis = if chart.light_text {
        look.faint
    } else {
        Color::rgb(0xBF, 0xBF, 0xBF)
    };
    if !chart.across.hidden {
        let (a, b) = (
            place(right.low, up.ground()),
            place(right.high, up.ground()),
        );
        s.line(a, b, 0.75, axis);
    }
    if !chart.up.hidden {
        let (a, b) = (
            place(right.ground(), up.low),
            place(right.ground(), up.high),
        );
        s.line(a, b, 0.75, axis);
    }
    let bubbles = chart.kind.kind == ChartKind::Bubble;
    let biggest = range(|p| p.2.abs()).1.max(f64::MIN_POSITIVE);
    for (n, series) in points.iter().enumerate() {
        let mut color = s.color(&chart.tone(n, 0));
        let at = |p: &Option<(f64, f64, f64)>| p.map(|(a, b, _)| place(a, b));
        let on_page: Vec<_> = series.iter().map(at).collect();
        if !bubbles && chart.kind.lines {
            curve(s, &on_page, chart.kind.smooth, color);
        }
        if bubbles {
            color.a = 191;
        }
        for (c, at) in on_page.iter().enumerate() {
            let (Some(at), Some((_, value, size))) = (*at, series[c]) else {
                continue;
            };
            let mut high = look.size * 0.9;
            if bubbles {
                // The area counts; the biggest one takes a quarter of the shorter side.
                let radius = w.min(h) / 8.0 * (size.abs() / biggest).sqrt();
                s.dot(at, radius, color);
                if chart.kind.form == 1 {
                    // Light falls on it from the upper left.
                    for n in 1..8 {
                        let part = f64::from(n) / 8.0;
                        let shift = radius * 0.35 * part;
                        let light = Color {
                            a: 26,
                            ..Color::WHITE
                        };
                        let middle = (at.0 - shift, at.1 - shift);
                        s.dot(middle, radius * (1.0 - part), light);
                    }
                }
                high = 0.0;
            } else if chart.kind.markers {
                s.dot(at, 2.75, color);
            }
            let above = (at.0, at.1 - high);
            note(s, chart, look, (n, c), value, None, above, Hold::Middle);
        }
    }
}

// ------------------------------------------------------------------------------------ round charts

/// A piece of a ring between two angles, which count clockwise from the top.
pub(super) fn slice(
    center: (f64, f64),
    (inner, outer): (f64, f64),
    from: f64,
    to: f64,
) -> Vec<Step> {
    let point = |angle: f64, radius: f64| {
        let (sin, cos) = (angle - FRAC_PI_2).sin_cos();
        (center.0 + radius * cos, center.1 + radius * sin)
    };
    let mut steps = Vec::new();
    let arc = |steps: &mut Vec<Step>, radius: f64, from: f64, to: f64| {
        let pieces = ((to - from).abs() / FRAC_PI_2).ceil().max(1.0);
        let turn = (to - from) / pieces;
        let reach = 4.0 / 3.0 * (turn / 4.0).tan() * radius;
        let mut angle = from;
        for _ in 0..pieces as usize {
            let next = angle + turn;
            let (a, b) = (point(angle, radius), point(next, radius));
            let lead = |angle: f64| ((angle - FRAC_PI_2).sin(), (angle - FRAC_PI_2).cos());
            let ((sa, ca), (sb, cb)) = (lead(angle), lead(next));
            steps.push(Step::Cubic([
                a.0 - sa * reach,
                a.1 + ca * reach,
                b.0 + sb * reach,
                b.1 - cb * reach,
                b.0,
                b.1,
            ]));
            angle = next;
        }
    };
    let start = point(from, outer);
    steps.push(Step::Move(start.0, start.1));
    arc(&mut steps, outer, from, to);
    let whole = to - from > TAU - 1e-6;
    if inner > 0.0 {
        let end = point(to, inner);
        // A whole ring has two outlines.
        steps.push(if whole {
            Step::Move(end.0, end.1)
        } else {
            Step::Line(end.0, end.1)
        });
        arc(&mut steps, inner, to, from);
    } else if !whole {
        steps.push(Step::Line(center.0, center.1));
    }
    steps.push(Step::Close);
    steps
}

fn round(s: &mut Sketch<'_>, chart: &Chart, look: &Look, [x, y, w, h]: Frame) {
    let doughnut = chart.kind.kind == ChartKind::Doughnut;
    let outside = chart.labels.is_some()
        && !doughnut
        && matches!(place_of(chart), LabelPlace::OutsideEnd | LabelPlace::Usual);
    let margin = if outside { look.size * 2.0 } else { 0.0 };
    let radius = (w.min(h) / 2.0 - margin).max(2.0);
    let center = (x + w / 2.0, y + h / 2.0);
    let rings = if doughnut { chart.series.len() } else { 1 };
    let hole = if doughnut {
        radius * f64::from(chart.hole.clamp(10, 90)) / 100.0
    } else {
        0.0
    };
    let edge = if chart.light_text {
        Color::rgb(0x40, 0x40, 0x40)
    } else {
        Color::WHITE
    };
    for (n, series) in chart.series.iter().enumerate().take(rings) {
        let thick = (radius - hole) / rings as f64;
        let ring = (hole + thick * n as f64, hole + thick * (n + 1) as f64);
        let values: Vec<f64> = (0..series.values.len())
            .map(|c| series.value(c).unwrap_or(0.0).abs())
            .collect();
        let sum: f64 = values.iter().sum();
        if sum <= 0.0 {
            continue;
        }
        let mut angle = 0.0;
        let mut notes = Vec::new();
        for (c, value) in values.iter().enumerate() {
            let next = angle + TAU * value / sum;
            if *value > 0.0 {
                let steps = slice(center, ring, angle, next);
                let color = s.color(&chart.tone(n, c));
                s.fill(&steps, color);
                s.stroke(&steps, 1.5, edge);
                let (sin, cos) = (f64::midpoint(angle, next) - FRAC_PI_2).sin_cos();
                let far = if outside {
                    ring.1 + look.size * 1.1
                } else if place_of(chart) == LabelPlace::InsideEnd {
                    ring.1 - look.size * 1.3
                } else if doughnut {
                    f64::midpoint(ring.0, ring.1)
                } else {
                    ring.1 * 0.62
                };
                notes.push((c, *value, (center.0 + cos * far, center.1 + sin * far), cos));
            }
            angle = next;
        }
        for (c, value, at, cos) in notes {
            let hold = match cos {
                _ if !outside => Hold::Middle,
                cos if cos > 0.35 => Hold::Start,
                cos if cos < -0.35 => Hold::End,
                _ => Hold::Middle,
            };
            let share = Some(value / sum);
            note(s, chart, look, (n, c), value, share, at, hold);
        }
    }
}

fn radar(s: &mut Sketch<'_>, chart: &Chart, look: &Look, [x, y, w, h]: Frame) {
    let longest = chart.series.iter().map(|s| s.values.len()).max();
    let count = longest.unwrap_or(0).max(chart.categories.len()).max(3);
    let all = chart
        .series
        .iter()
        .flat_map(|s| (0..count).filter_map(|n| s.value(n)));
    let range = all.fold((0.0_f64, f64::MIN), |(a, b), v| (a.min(v), b.max(v)));
    let radius = (w.min(h) / 2.0 - look.size * 1.6).max(2.0);
    let scale = Scale::new(
        range,
        &chart.up,
        false,
        (radius / (look.size * 2.2)).clamp(2.0, 8.0),
    );
    let center = (x + w / 2.0, y + h / 2.0);
    let place = |n: usize, far: f64| {
        let (sin, cos) = (TAU * n as f64 / count as f64 - FRAC_PI_2).sin_cos();
        (center.0 + cos * far, center.1 + sin * far)
    };
    let shape = |far: &dyn Fn(usize) -> f64| {
        let mut steps: Vec<Step> = (0..count)
            .map(|n| {
                let (px, py) = place(n, far(n));
                if n == 0 {
                    Step::Move(px, py)
                } else {
                    Step::Line(px, py)
                }
            })
            .collect();
        steps.push(Step::Close);
        steps
    };
    if chart.up.gridlines {
        for v in scale.marks().skip(1) {
            let far = radius * scale.share(v);
            s.stroke(&shape(&|_| far), 0.75, look.faint);
        }
    }
    let filled = !chart.kind.lines;
    for (n, series) in chart.series.iter().enumerate() {
        let far = |c: usize| {
            let v = series.value(c).unwrap_or(scale.low);
            radius * scale.share(v).clamp(0.0, 1.0)
        };
        let steps = shape(&far);
        let color = s.color(&chart.tone(n, 0));
        if filled {
            s.fill(&steps, color);
        } else {
            s.stroke(&steps, 2.25, color);
        }
        for c in 0..count {
            let Some(value) = series.value(c) else {
                continue;
            };
            let at = place(c, far(c));
            if chart.kind.markers {
                s.dot(at, 2.75, color);
            }
            let above = (at.0, at.1 - look.size * 0.9);
            note(s, chart, look, (n, c), value, None, above, Hold::Middle);
        }
    }
    let ink = look.ink();
    if !chart.up.hidden {
        for v in scale.marks() {
            let at = (center.0 - 4.0, center.1 - radius * scale.share(v));
            s.write(&axis_text(v, &chart.up, false), at, Hold::End, ink);
        }
    }
    for n in 0..count {
        let Some(text) = chart.categories.get(n) else {
            continue;
        };
        let at = place(n, radius + look.size * 0.9);
        let hold = match at.0 - center.0 {
            d if d > radius * 0.1 => Hold::Start,
            d if d < -radius * 0.1 => Hold::End,
            _ => Hold::Middle,
        };
        s.write(text, at, hold, ink);
    }
}
