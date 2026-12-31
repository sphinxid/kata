//! Stocks, pies with more slices beside them, and the kinds of charts that came with Office 2016.

use std::f64::consts::{FRAC_PI_2, TAU};

use kata_model::graphic::chart::{ChartBranch, shown_number};
use kata_model::graphic::{
    Chart, ChartAxis, ChartKind, ChartSeries, ChartType, LabelPlace, Stacking,
};
use kata_primitives::Color;

use super::chart::{
    Frame, LINE, Look, Notes, Stack, Wanted, flat, label_texts, note, place_of, plot, series_name,
    slice,
};
use super::chart_solid::dim;
use super::sketch::{Hold, Ink, Sketch, rect_steps};

fn range_of(values: impl Iterator<Item = f64>) -> (f64, f64) {
    values.fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)))
}

/// White on dark colours, black on light ones.
fn on(color: Color) -> Color {
    let light = u32::from(color.r) * 299 + u32::from(color.g) * 587 + u32::from(color.b) * 114;
    if light > 165_000 {
        Color::rgb(0x26, 0x26, 0x26)
    } else {
        Color::WHITE
    }
}

fn edge_of(chart: &Chart) -> Color {
    if chart.light_text {
        Color::rgb(0x40, 0x40, 0x40)
    } else {
        Color::WHITE
    }
}

// ------------------------------------------------------------------------------------------ stocks

pub(super) fn stock(s: &mut Sketch<'_>, chart: &Chart, look: &Look, room: Frame) {
    let labels = label_texts(chart);
    let volume = chart.kind.form >= 2 && chart.series.len() > 1;
    let first = usize::from(volume);
    let prices = &chart.series[first..];
    let values = |series: &[ChartSeries]| {
        let all = series.iter();
        range_of(all.flat_map(|s| (0..labels.len()).filter_map(|n| s.value(n))))
    };
    let wanted = Wanted {
        labels: &labels,
        range: values(if volume { &chart.series[..1] } else { prices }),
        second: volume.then(|| (values(prices), ChartAxis::default())),
        percent: false,
        to_edges: false,
        layers: 0,
    };
    let Some(plot) = plot(s, chart, look, room, &wanted) else {
        return;
    };
    let scale = plot.other.unwrap_or(plot.scale);
    let at = |c: usize, v: f64| plot.place(plot.middle(c), scale.share(v).clamp(0.0, 1.0));
    let wide = plot.area[2] * plot.step;
    if volume {
        let color = s.color(&chart.tone(0, 0));
        for c in 0..labels.len() {
            let Some(v) = chart.series[0].value(c) else {
                continue;
            };
            let (x, y) = plot.place(plot.middle(c), plot.share(v));
            let foot = plot.place(0.0, plot.ground()).1;
            let half = wide * 0.35;
            let bar = [x - half, y.min(foot), half * 2.0, (foot - y).abs()];
            s.fill(&rect_steps(bar), color);
        }
    }
    plot.floor(s, chart, look);
    let line = if chart.light_text {
        Color::rgb(0xF2, 0xF2, 0xF2)
    } else {
        Color::rgb(0x40, 0x40, 0x40)
    };
    for c in 0..labels.len() {
        let here: Vec<f64> = prices.iter().filter_map(|s| s.value(c)).collect();
        if here.is_empty() {
            continue;
        }
        let (low, high) = range_of(here.iter().copied());
        s.line(at(c, low), at(c, high), 0.75, line);
        let last = prices.last().and_then(|s| s.value(c));
        if chart.kind.form % 2 == 1 {
            let open = prices.first().and_then(|s| s.value(c));
            let (Some(open), Some(close)) = (open, last) else {
                continue;
            };
            let (a, b) = (at(c, open), at(c, close));
            let half = (wide * 0.2).min(12.0);
            let bar = [
                a.0 - half,
                a.1.min(b.1),
                half * 2.0,
                (a.1 - b.1).abs().max(0.75),
            ];
            let up = close >= open;
            let fill = if up {
                Color::WHITE
            } else {
                Color::rgb(0x40, 0x40, 0x40)
            };
            s.fill(&rect_steps(bar), fill);
            s.stroke(&rect_steps(bar), 0.75, line);
        } else if let Some(close) = last {
            let a = at(c, close);
            s.line(a, (a.0 + (wide * 0.15).min(6.0), a.1), 1.5, line);
        }
    }
    for (n, series) in chart.series.iter().enumerate().skip(first) {
        for c in 0..labels.len() {
            if let Some(v) = series.value(c) {
                let place = at(c, v);
                let place = (place.0 + 4.0, place.1);
                note(s, chart, look, (n, c), v, None, place, Hold::Start);
            }
        }
    }
}

// ------------------------------------------------------------------------------- slices beside a pie

pub(super) fn beside_pie(s: &mut Sketch<'_>, chart: &Chart, look: &Look, [x, y, w, h]: Frame) {
    let Some(series) = chart.series.first() else {
        return;
    };
    let count = series.values.len();
    let value = |c: usize| series.value(c).unwrap_or(0.0).abs();
    let sum: f64 = (0..count).map(value).sum();
    if sum <= 0.0 {
        return;
    }
    let first = count - chart.beside_pie();
    let other: f64 = (first..count).map(value).sum();
    let radius = (h / 2.0).min(w / 4.2).max(2.0)
        - if chart.labels.is_some() {
            look.size
        } else {
            0.0
        };
    let radius = radius.max(2.0);
    let center = (x + w / 2.0 - radius * 1.05, y + h / 2.0);
    let edge = edge_of(chart);
    let half = TAU * other / sum / 2.0;
    let mut notes = Vec::new();
    let piece = |s: &mut Sketch<'_>, at, r: f64, from: f64, to: f64, tone: usize| {
        let steps = slice(at, (0.0, r), from, to);
        let color = s.color(&chart.tone(0, tone));
        s.fill(&steps, color);
        s.stroke(&steps, 1.5, edge);
    };
    let spot = |at: (f64, f64), far: f64, angle: f64| {
        let (sin, cos) = (angle - FRAC_PI_2).sin_cos();
        (at.0 + cos * far, at.1 + sin * far)
    };
    // The slice for the others looks to the right.
    let mut angle = FRAC_PI_2 + half;
    for c in 0..first {
        let next = angle + TAU * value(c) / sum;
        if value(c) > 0.0 {
            piece(s, center, radius, angle, next, c);
            notes.push((c, spot(center, radius * 0.65, f64::midpoint(angle, next))));
        }
        angle = next;
    }
    if other > 0.0 {
        piece(s, center, radius, FRAC_PI_2 - half, FRAC_PI_2 + half, count);
        let small = radius * 0.75;
        let right = center.0 + radius * 2.35;
        let line = Color::rgb(0xA6, 0xA6, 0xA6);
        let bar = chart.kind.form == 1;
        let near = if bar { right - small * 0.5 } else { right };
        let ends = [FRAC_PI_2 - half, FRAC_PI_2 + half].map(|a| spot(center, radius, a));
        s.line(ends[0], (near, center.1 - small), 0.75, line);
        s.line(ends[1], (near, center.1 + small), 0.75, line);
        let mut at = if bar { center.1 - small } else { 0.0 };
        for c in first..count {
            let part = value(c) / other;
            if part <= 0.0 {
                continue;
            }
            if bar {
                let high = part * small * 2.0;
                let steps = rect_steps([right - small * 0.5, at, small, high]);
                let color = s.color(&chart.tone(0, c));
                s.fill(&steps, color);
                s.stroke(&steps, 1.5, edge);
                notes.push((c, (right, at + high / 2.0)));
                at += high;
            } else {
                piece(s, (right, center.1), small, at, at + TAU * part, c);
                let middle = at + TAU * part / 2.0;
                notes.push((c, spot((right, center.1), small * 0.62, middle)));
                at += TAU * part;
            }
        }
    }
    for (c, at) in notes {
        let own = Look {
            text: on(s.color(&chart.tone(0, c))),
            ..*look
        };
        let v = value(c);
        note(s, chart, &own, (0, c), v, Some(v / sum), at, Hold::Middle);
    }
}

// -------------------------------------------------------------------------------- treemap, sunburst

/// Shares out a rectangle so that the parts are as square as can be.
fn tiles(sizes: &[f64], [mut x, mut y, mut w, mut h]: Frame) -> Vec<Frame> {
    let sum: f64 = sizes.iter().sum();
    let mut out = vec![[x, y, 0.0, 0.0]; sizes.len()];
    if sum <= 0.0 || w <= 0.0 || h <= 0.0 {
        return out;
    }
    let area = w * h / sum;
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by(|a, b| sizes[*b].total_cmp(&sizes[*a]));
    let mut at = 0;
    while at < order.len() {
        let side = w.min(h).max(1e-6);
        // The longest side against the shortest one, for a row of these
        let worst = |row: &[usize]| {
            let all: f64 = row.iter().map(|n| sizes[*n] * area).sum();
            let deep = all / side;
            let ratio = |n: &usize| {
                let long = (sizes[*n] * area / deep.max(1e-9)).max(1e-9);
                (long / deep).max(deep / long)
            };
            row.iter().map(ratio).fold(0.0, f64::max)
        };
        let mut end = at + 1;
        while end < order.len() && worst(&order[at..=end]) <= worst(&order[at..end]) {
            end += 1;
        }
        let row = &order[at..end];
        let all: f64 = row.iter().map(|n| sizes[*n] * area).sum();
        let deep = all / side;
        let mut along = 0.0;
        for n in row {
            let long = if deep > 0.0 {
                sizes[*n] * area / deep
            } else {
                0.0
            };
            out[*n] = if w >= h {
                [x, y + along, deep, long]
            } else {
                [x + along, y, long, deep]
            };
            along += long;
        }
        if w >= h {
            (x, w) = (x + deep, (w - deep).max(0.0));
        } else {
            (y, h) = (y + deep, (h - deep).max(0.0));
        }
        at = end;
    }
    out
}

/// What is written on an entry of a tree.
fn branch_text(chart: &Chart, branch: &ChartBranch) -> String {
    let Some(labels) = chart.labels else {
        return String::new();
    };
    let mut parts = Vec::new();
    if labels.series {
        parts.push(series_name(chart, 0));
    }
    if labels.category {
        parts.push(branch.name.clone());
    }
    if labels.value {
        parts.push(shown_number(branch.value, &chart.up.format));
    }
    parts.join("; ")
}

pub(super) fn treemap(s: &mut Sketch<'_>, chart: &Chart, look: &Look, room: Frame) {
    let tree = chart.tree();
    let sizes: Vec<f64> = tree.iter().map(|b| b.value).collect();
    let edge = edge_of(chart);
    let line_high = look.size * LINE;
    for (n, (branch, frame)) in tree.iter().zip(tiles(&sizes, room)).enumerate() {
        let color = s.color(&chart.tone(0, n));
        leaves(s, chart, look, branch, frame, color);
        if !branch.parts.is_empty() {
            // The name of the branch is in the corner, larger than those of the leaves.
            let size = look.size * 1.3;
            let ink = Ink {
                size,
                bold: true,
                color: on(color),
            };
            let text = branch_text(chart, branch);
            let text = s.fitted(&text, frame[2] - 8.0, size, true);
            if frame[3] > line_high * 1.6 {
                let at = (frame[0] + 5.0, frame[1] + 4.0 + size * LINE / 2.0);
                s.write(&text, at, Hold::Start, ink);
            }
        }
        s.stroke(&rect_steps(frame), 2.25, edge);
    }
}

fn leaves(
    s: &mut Sketch<'_>,
    chart: &Chart,
    look: &Look,
    branch: &ChartBranch,
    frame: Frame,
    color: Color,
) {
    if !branch.parts.is_empty() {
        let sizes: Vec<f64> = branch.parts.iter().map(|b| b.value).collect();
        for (part, frame) in branch.parts.iter().zip(tiles(&sizes, frame)) {
            leaves(s, chart, look, part, frame, color);
        }
        return;
    }
    let steps = rect_steps(frame);
    s.fill(&steps, color);
    s.stroke(&steps, 0.75, edge_of(chart));
    let line_high = look.size * LINE;
    let text = branch_text(chart, branch);
    let room = frame[2] - 8.0;
    let mut lines = s.wrap(&text, room, look.size, false);
    let ink = Ink {
        color: on(color),
        ..look.ink()
    };
    // At the lower edge, where the name of the branch does not reach
    let fits = ((frame[3] - 4.0) / line_high).max(0.0) as usize;
    let wide = lines
        .iter()
        .any(|l| s.width(l, look.size, false) > room + 0.1);
    if fits == 0 || wide {
        return;
    }
    if lines.len() > fits {
        lines = vec![s.fitted(&text, room, look.size, false)];
        if lines[0].chars().count() < 4 {
            return;
        }
    }
    let top = frame[1] + frame[3] - 3.0 - line_high * lines.len() as f64;
    for (n, line) in lines.iter().enumerate() {
        let at = (frame[0] + 5.0, top + line_high * (n as f64 + 0.5));
        s.write(line, at, Hold::Start, ink);
    }
}

pub(super) fn sunburst(s: &mut Sketch<'_>, chart: &Chart, look: &Look, [x, y, w, h]: Frame) {
    let tree = chart.tree();
    let deep = tree.iter().map(ChartBranch::depth).max().unwrap_or(0);
    let sum: f64 = tree.iter().map(|b| b.value).sum();
    if deep == 0 || sum <= 0.0 {
        return;
    }
    let center = (x + w / 2.0, y + h / 2.0);
    let ring = w.min(h) / 2.0 / (deep as f64 + 0.5);
    let mut angle = 0.0;
    for (n, branch) in tree.iter().enumerate() {
        let next = angle + TAU * branch.value / sum;
        let color = s.color(&chart.tone(0, n));
        rings(
            s,
            chart,
            look,
            branch,
            (center, ring),
            (angle, next, 0),
            color,
        );
        angle = next;
    }
}

fn rings(
    s: &mut Sketch<'_>,
    chart: &Chart,
    look: &Look,
    branch: &ChartBranch,
    (center, ring): ((f64, f64), f64),
    (from, to, level): (f64, f64, usize),
    color: Color,
) {
    let inner = ring * (level as f64 + 0.5);
    let steps = slice(center, (inner, inner + ring), from, to);
    s.fill(&steps, color);
    s.stroke(&steps, 1.0, edge_of(chart));
    let text = branch_text(chart, branch);
    let fits = s.width(&text, look.size, false) <= ring - 3.0;
    let middle = f64::midpoint(from, to);
    let far = inner + ring / 2.0;
    if (to - from) * far > look.size * LINE && fits {
        let (sin, cos) = (middle - FRAC_PI_2).sin_cos();
        let at = (center.0 + cos * far, center.1 + sin * far);
        // The words go from the middle outwards, never upside down.
        let mut turn = (middle - FRAC_PI_2).to_degrees().rem_euclid(360.0);
        if turn > 90.0 && turn < 270.0 {
            turn -= 180.0;
        }
        let ink = Ink {
            color: on(color),
            ..look.ink()
        };
        s.write_turned(&text, at, turn.rem_euclid(360.0), ink);
    }
    let mut angle = from;
    for part in &branch.parts {
        let next = angle + (to - from) * part.value / branch.value;
        let place = (angle, next, level + 1);
        rings(s, chart, look, part, (center, ring), place, color);
        angle = next;
    }
}

// --------------------------------------------------------------------- histogram, boxes and the like

pub(super) fn histogram(s: &mut Sketch<'_>, chart: &Chart, look: &Look, room: Frame) {
    let bins = chart.histogram();
    if bins.is_empty() {
        return;
    }
    let pareto = chart.kind.form == 1;
    let text = |v: f64| shown_number(v, "");
    let first = chart.series[0].clone();
    let mut columns = Chart {
        kind: ChartType::default(),
        categories: bins.iter().map(|b| b.0.clone()).collect(),
        series: vec![ChartSeries {
            values: bins.iter().map(|b| text(b.1)).collect(),
            ..first
        }],
        overlap: 0,
        ..chart.clone()
    };
    if chart.gap == 0 {
        // A thin line between the columns
        columns.gap = 4;
    }
    let mut second = None;
    if pareto {
        let sum: f64 = bins.iter().map(|b| b.1).sum::<f64>().max(f64::MIN_POSITIVE);
        let mut now = 0.0;
        let share = |b: &(String, f64)| {
            now += b.1;
            text(now / sum)
        };
        columns.series.push(ChartSeries {
            name: "Pareto".into(),
            values: bins.iter().map(share).collect(),
            as_line: true,
            second_axis: true,
            ..ChartSeries::default()
        });
        let axis = ChartAxis {
            min: "0".into(),
            max: "1".into(),
            format: "0%".into(),
            ..ChartAxis::default()
        };
        second = Some(((0.0, 1.0), axis));
    }
    let labels = label_texts(&columns);
    let stack = Stack::new(&columns, labels.len());
    let wanted = Wanted {
        labels: &labels,
        range: stack.range(|n| n == 0),
        second,
        percent: false,
        to_edges: false,
        layers: 0,
    };
    let Some(plot) = plot(s, &columns, look, room, &wanted) else {
        return;
    };
    let mut notes: Notes = Vec::new();
    flat(s, &columns, look, &plot, &stack, &mut notes);
    for (n, c, at, hold) in notes {
        if n == 0 {
            note(s, &columns, look, (n, c), bins[c].1, None, at, hold);
        }
    }
}

pub(super) fn boxes(s: &mut Sketch<'_>, chart: &Chart, look: &Look, room: Frame) {
    let groups: Vec<_> = (0..chart.series.len()).map(|n| chart.by_label(n)).collect();
    let Some(first) = groups.first() else {
        return;
    };
    let labels: Vec<String> = first.iter().map(|g| g.0.clone()).collect();
    let all = groups
        .iter()
        .flatten()
        .flat_map(|g| g.1.iter().map(|v| v.1));
    let wanted = Wanted {
        labels: &labels,
        range: range_of(all),
        second: None,
        percent: false,
        to_edges: false,
        layers: 0,
    };
    let Some(plot) = plot(s, chart, look, room, &wanted) else {
        return;
    };
    plot.floor(s, chart, look);
    let gap = f64::from(chart.gap) / 100.0;
    let count = groups.len() as f64;
    let thick = plot.step / (count + gap);
    for (n, group) in groups.iter().enumerate() {
        let color = s.color(&chart.tone(n, 0));
        let dark = dim(color, 0.6);
        let mut means = Vec::new();
        for (c, (_, values)) in group.iter().enumerate() {
            let numbers: Vec<f64> = values.iter().map(|v| v.1).collect();
            let Some(shown) = chart.box_of(&numbers) else {
                means.push(None);
                continue;
            };
            let from = plot.middle(c) - plot.step / 2.0 + thick * (gap / 2.0 + n as f64 + 0.1);
            let to = from + thick * 0.8;
            let middle = f64::midpoint(from, to);
            let at = |t: f64, v: f64| plot.place(t, plot.share(v));
            let [low, median, high] = shown.quartiles;
            for (end, side) in [(shown.ends.0, low), (shown.ends.1, high)] {
                s.line(at(middle, side), at(middle, end), 1.0, dark);
                let cap = (to - from) * 0.25;
                s.line(at(middle - cap, end), at(middle + cap, end), 1.0, dark);
            }
            let (a, b) = (at(from, high), at(to, low));
            let frame = [a.0.min(b.0), a.1, (b.0 - a.0).abs(), (b.1 - a.1).max(0.5)];
            s.fill(&rect_steps(frame), color);
            s.stroke(&rect_steps(frame), 1.0, dark);
            s.line(at(from, median), at(to, median), 1.25, dark);
            let mean = at(middle, shown.mean);
            if chart.more.mean_marks {
                let r = 2.5;
                for (a, b) in [((-r, -r), (r, r)), ((-r, r), (r, -r))] {
                    let shift = |p: (f64, f64)| (mean.0 + p.0, mean.1 + p.1);
                    s.line(shift(a), shift(b), 1.0, dark);
                }
            }
            means.push(Some(mean));
            for (row, v) in values {
                let outside = *v < shown.ends.0 || *v > shown.ends.1;
                let wanted = if outside {
                    chart.more.outliers
                } else {
                    chart.more.inner_points
                };
                if wanted {
                    s.dot(at(middle, *v), 1.8, dark);
                }
                let _ = row;
            }
            if chart.labels.is_some() {
                for v in [low, median, high, shown.ends.0, shown.ends.1] {
                    let place = at(to, v);
                    let place = (place.0 + 3.0, place.1);
                    note(s, chart, look, (n, c), v, None, place, Hold::Start);
                }
            }
        }
        if chart.more.mean_line {
            super::chart::curve(s, &means, false, dark);
        }
    }
}

pub(super) fn waterfall(s: &mut Sketch<'_>, chart: &Chart, look: &Look, room: Frame) {
    let labels = label_texts(chart);
    let parts = chart.waterfall();
    let ends = parts.iter().flatten().flat_map(|p| [p.0, p.1]);
    let wanted = Wanted {
        labels: &labels,
        range: range_of(ends),
        second: None,
        percent: false,
        to_edges: false,
        layers: 0,
    };
    let Some(plot) = plot(s, chart, look, room, &wanted) else {
        return;
    };
    plot.floor(s, chart, look);
    let thick = plot.step / (1.0 + f64::from(chart.gap) / 100.0);
    let line = Color::rgb(0xA6, 0xA6, 0xA6);
    let mut before: Option<(f64, f64)> = None;
    for (c, part) in parts.iter().enumerate() {
        let Some((from, to)) = *part else { continue };
        let start = plot.middle(c) - thick / 2.0;
        let (a, b) = (
            plot.place(start, plot.share(from)),
            plot.place(start + thick, plot.share(to)),
        );
        if let Some(before) = before {
            // To where the last one ended
            s.line(before, (a.0.min(b.0), before.1), 0.75, line);
        }
        let total = chart.more.totals.contains(&(c as u32));
        let kind = match (total, to < from) {
            (true, _) => 2,
            (false, true) => 1,
            _ => 0,
        };
        let color = s.color(&chart.tone(0, kind));
        let bar = [
            a.0.min(b.0),
            a.1.min(b.1),
            (b.0 - a.0).abs(),
            (b.1 - a.1).abs().max(0.75),
        ];
        s.fill(&rect_steps(bar), color);
        before = Some((a.0.max(b.0), b.1));
        let off = look.size * 0.75;
        let at = match place_of(chart) {
            LabelPlace::Center => bar[1] + bar[3] / 2.0,
            LabelPlace::InsideEnd => b.1 + if to < from { -off } else { off },
            _ => b.1 + if to < from { off } else { -off },
        };
        let value = chart.series[0].value(c).unwrap_or(0.0);
        let at = (bar[0] + bar[2] / 2.0, at);
        note(s, chart, look, (0, c), value, None, at, Hold::Middle);
    }
}

pub(super) fn funnel(s: &mut Sketch<'_>, chart: &Chart, look: &Look, room: Frame) {
    debug_assert_eq!(chart.kind.stacking, Stacking::None);
    debug_assert_eq!(chart.kind.kind, ChartKind::Funnel);
    let labels = label_texts(chart);
    let series = &chart.series[0];
    let value = |c: usize| series.value(c).unwrap_or(0.0).max(0.0);
    let most = (0..labels.len()).map(value).fold(0.0, f64::max);
    if most <= 0.0 {
        return;
    }
    let wanted = Wanted {
        labels: &labels,
        range: (0.0, most),
        second: None,
        percent: false,
        to_edges: false,
        layers: 0,
    };
    let Some(plot) = plot(s, chart, look, room, &wanted) else {
        return;
    };
    let thick = plot.step / (1.0 + f64::from(chart.gap) / 100.0);
    for c in 0..labels.len() {
        let half = value(c) / most / 2.0;
        let start = plot.middle(c) - thick / 2.0;
        let (a, b) = (
            plot.place(start, 0.5 - half),
            plot.place(start + thick, 0.5 + half),
        );
        let color = s.color(&chart.tone(0, c));
        let bar = [a.0, a.1.min(b.1), b.0 - a.0, (b.1 - a.1).abs()];
        s.fill(&rect_steps(bar), color);
        let middle = (bar[0] + bar[2] / 2.0, bar[1] + bar[3] / 2.0);
        let text = shown_number(value(c), &chart.up.format);
        // A label that is wider than its bar is on the ground of the chart.
        let inside = s.width(&text, look.size, false) + 4.0 < bar[2];
        let own = Look {
            text: if inside { on(color) } else { look.text },
            ..*look
        };
        if series.value(c).is_some() {
            note(s, chart, &own, (0, c), value(c), None, middle, Hold::Middle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_fill_the_whole_room() {
        let room = [10.0, 20.0, 300.0, 200.0];
        for sizes in [
            &[6.0, 6.0, 4.0, 3.0, 2.0, 2.0, 1.0][..],
            &[1.0],
            &[1.0, 1000.0, 0.0],
        ] {
            let sum: f64 = sizes.iter().sum();
            for (size, [x, y, w, h]) in sizes.iter().zip(tiles(sizes, room)) {
                assert!((w * h - 60_000.0 * size / sum).abs() < 0.01);
                assert!(x >= 9.99 && y >= 19.99);
                assert!(x + w <= 310.01 && y + h <= 220.01);
            }
        }
    }
}
