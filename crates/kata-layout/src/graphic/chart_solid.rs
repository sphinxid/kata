//! Charts that look solid: columns, lines, areas and pies with a depth, and surfaces.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use kata_model::graphic::chart::{nice_scale, shown_number};
use kata_model::graphic::{Chart, ChartKind, LabelPlace, Stacking};
use kata_primitives::Color;

use super::chart::{
    Frame, LINE, Look, Notes, Plot, Stack, Wanted, label_texts, note, place_of, plot, series_name,
    slice,
};
use super::sketch::{Hold, Sketch};
use crate::geometry::Step;

type Spot = (f64, f64);

/// A darker colour, for the sides that get less light.
pub(super) fn dim(color: Color, by: f64) -> Color {
    let part = |v: u8| (f64::from(v) * by).round().clamp(0.0, 255.0) as u8;
    Color {
        r: part(color.r),
        g: part(color.g),
        b: part(color.b),
        a: color.a,
    }
}

pub(super) fn polygon(points: &[Spot]) -> Vec<Step> {
    let mut steps: Vec<Step> = points.iter().map(|p| Step::Line(p.0, p.1)).collect();
    if let Some(first) = points.first() {
        steps[0] = Step::Move(first.0, first.1);
    }
    steps.push(Step::Close);
    steps
}

const TOP: f64 = 0.85;
const SIDE: f64 = 0.68;

/// A box between two places along the axis, two values and two depths.
struct Block {
    along: (f64, f64),
    up: (f64, f64),
    deep: (f64, f64),
    color: Color,
}

impl Block {
    fn draw(&self, s: &mut Sketch<'_>, plot: &Plot) {
        let at = |t: f64, v: f64, z: f64| plot.deep(t, v, z);
        let (t, v, z) = (self.along, self.up, self.deep);
        let front = [
            at(t.0, v.0, z.0),
            at(t.1, v.0, z.0),
            at(t.1, v.1, z.0),
            at(t.0, v.1, z.0),
        ];
        let left = front.iter().map(|p| p.0).fold(f64::MAX, f64::min);
        let right = front.iter().map(|p| p.0).fold(f64::MIN, f64::max);
        let top = front.iter().map(|p| p.1).fold(f64::MAX, f64::min);
        let low = front.iter().map(|p| p.1).fold(f64::MIN, f64::max);
        let far = plot.depth.0 * (z.1 - z.0);
        let high = plot.depth.1 * (z.1 - z.0);
        let upper = [
            (left, top),
            (right, top),
            (right + far, top - high),
            (left + far, top - high),
        ];
        let side = [
            (right, top),
            (right, low),
            (right + far, low - high),
            (right + far, top - high),
        ];
        s.fill(&polygon(&upper), dim(self.color, TOP));
        s.fill(&polygon(&side), dim(self.color, SIDE));
        s.fill(&polygon(&front), self.color);
    }

    /// Those that hide others come later.
    fn order(&self, plot: &Plot) -> (f64, f64, f64) {
        let at = plot.place(self.along.0, self.up.0.min(self.up.1));
        if plot.sideways {
            (-self.deep.0, -at.1, at.0)
        } else {
            (-self.deep.0, at.0, -at.1)
        }
    }
}

pub(super) fn draw(
    s: &mut Sketch<'_>,
    chart: &Chart,
    look: &Look,
    plot: &Plot,
    stack: &Stack,
    notes: &mut Notes,
) {
    let behind = chart.kind.form == 2;
    let layers = if behind { chart.series.len().max(1) } else { 1 };
    // The first series is in front.
    let layer = |n: usize| {
        let each = 1.0 / layers as f64;
        let from = if behind { n as f64 * each } else { 0.0 };
        (from + each * 0.1, from + each * 0.9)
    };
    if matches!(chart.kind.kind, ChartKind::Column | ChartKind::Bar) {
        columns(s, chart, look, plot, stack, notes, &layer);
        plot.floor(s, chart, look);
        return;
    }
    let area = chart.kind.kind == ChartKind::Area;
    let stacked = chart.kind.stacking != Stacking::None;
    let order: Vec<usize> = if behind {
        (0..chart.series.len()).rev().collect()
    } else {
        (0..chart.series.len()).collect()
    };
    for n in order {
        let color = s.color(&chart.tone(n, 0));
        let z = layer(n);
        let parts = &stack.parts[n];
        let ends = |c: usize| {
            let (from, to) = parts[c].unwrap_or((0.0, 0.0));
            let from = if stacked { from } else { plot.scale.ground() };
            (plot.share(from), plot.share(to))
        };
        let mut slopes: Vec<(usize, f64)> = Vec::new();
        for c in 1..parts.len() {
            if !area && (parts[c - 1].is_none() || parts[c].is_none()) {
                continue;
            }
            slopes.push((c, ends(c).1 - ends(c - 1).1));
        }
        for (c, slope) in slopes {
            let (a, b) = (plot.middle(c - 1), plot.middle(c));
            let (from, to) = (ends(c - 1).1, ends(c).1);
            let band = [
                plot.deep(a, from, z.0),
                plot.deep(b, to, z.0),
                plot.deep(b, to, z.1),
                plot.deep(a, from, z.1),
            ];
            let light = if slope < 0.0 { TOP } else { 0.95 };
            s.fill(&polygon(&band), dim(color, light));
            s.stroke(&polygon(&band), 0.4, dim(color, SIDE));
        }
        if area && !parts.is_empty() {
            let last = parts.len() - 1;
            let side = [
                plot.deep(plot.middle(last), ends(last).0, z.0),
                plot.deep(plot.middle(last), ends(last).1, z.0),
                plot.deep(plot.middle(last), ends(last).1, z.1),
                plot.deep(plot.middle(last), ends(last).0, z.1),
            ];
            s.fill(&polygon(&side), dim(color, SIDE));
            let upper = (0..=last).map(|c| plot.deep(plot.middle(c), ends(c).1, z.0));
            let lower = (0..=last).rev();
            let lower = lower.map(|c| plot.deep(plot.middle(c), ends(c).0, z.0));
            let front: Vec<Spot> = upper.chain(lower).collect();
            s.fill(&polygon(&front), color);
        }
        for (c, part) in parts.iter().enumerate() {
            if part.is_none() {
                continue;
            }
            let (from, to) = ends(c);
            let at = if area {
                plot.deep(plot.middle(c), f64::midpoint(from, to), z.0)
            } else {
                let at = plot.deep(plot.middle(c), to, z.0);
                (at.0, at.1 - look.size * 0.9)
            };
            notes.push((n, c, at, Hold::Middle));
        }
    }
    plot.floor(s, chart, look);
}

fn columns(
    s: &mut Sketch<'_>,
    chart: &Chart,
    look: &Look,
    plot: &Plot,
    stack: &Stack,
    notes: &mut Notes,
    layer: &dyn Fn(usize) -> (f64, f64),
) {
    let one = chart.kind.stacking != Stacking::None || chart.kind.form == 2;
    let beside = if one { 1 } else { chart.series.len().max(1) };
    let gap = f64::from(chart.gap) / 100.0;
    let thick = plot.step / (beside as f64 + gap);
    let mut blocks = Vec::new();
    for (n, parts) in stack.parts.iter().enumerate() {
        for (c, part) in parts.iter().enumerate() {
            let Some((from, to)) = *part else { continue };
            let nth = if one { 0.0 } else { n as f64 };
            let from = if chart.kind.stacking == Stacking::None {
                plot.scale.ground()
            } else {
                from
            };
            let start = plot.middle(c) - plot.step / 2.0 + thick * (gap / 2.0 + nth);
            let block = Block {
                along: (start, start + thick),
                up: (plot.share(from), plot.share(to)),
                deep: layer(n),
                color: s.color(&chart.tone(n, c)),
            };
            let on_top =
                place_of(chart) == LabelPlace::Usual && chart.kind.stacking == Stacking::None;
            let up = if on_top {
                block.up.1
            } else {
                f64::midpoint(block.up.0, block.up.1)
            };
            let mut at = plot.deep(start + thick / 2.0, up, block.deep.0);
            let mut hold = Hold::Middle;
            if on_top && plot.sideways {
                at.0 += plot.depth.0 * (block.deep.1 - block.deep.0) + 3.0;
                hold = Hold::Start;
            } else if on_top {
                at.0 += plot.depth.0 * (block.deep.1 - block.deep.0) / 2.0;
                at.1 -= plot.depth.1 * (block.deep.1 - block.deep.0) + look.size * 0.7;
            }
            notes.push((n, c, at, hold));
            blocks.push(block);
        }
    }
    blocks.sort_by(|a, b| {
        let (a, b) = (a.order(plot), b.order(plot));
        a.0.total_cmp(&b.0)
            .then(a.1.total_cmp(&b.1))
            .then(a.2.total_cmp(&b.2))
    });
    for block in &blocks {
        block.draw(s, plot);
    }
}

// --------------------------------------------------------------------------------------------- pie

/// A pie seen from above at an angle.
pub(super) fn pie(s: &mut Sketch<'_>, chart: &Chart, look: &Look, [x, y, w, h]: Frame) {
    const FLAT: f64 = 0.55;
    const HIGH: f64 = 0.22;
    let Some(series) = chart.series.first() else {
        return;
    };
    let value = |c: usize| series.value(c).unwrap_or(0.0).abs();
    let values: Vec<f64> = (0..series.values.len()).map(value).collect();
    let sum: f64 = values.iter().sum();
    if sum <= 0.0 {
        return;
    }
    let outside = chart.labels.is_some()
        && matches!(place_of(chart), LabelPlace::OutsideEnd | LabelPlace::Usual);
    let margin = if outside { look.size * 2.2 } else { 0.0 };
    let radius = (w / 2.0 - margin * 1.5).min((h - margin * 2.0) / (2.0 * FLAT + HIGH));
    let radius = radius.max(2.0);
    let deep = radius * HIGH;
    let center = (x + w / 2.0, y + h / 2.0 - deep / 2.0);
    let squash = |a: f64, b: f64| (a, center.1 + (b - center.1) * FLAT);
    let on_edge = |angle: f64| {
        let (sin, cos) = (angle - FRAC_PI_2).sin_cos();
        squash(center.0 + radius * cos, center.1 + radius * sin)
    };
    let mut angle = 0.0;
    let mut pieces = Vec::new();
    for (c, value) in values.iter().enumerate() {
        let next = angle + TAU * value / sum;
        if *value > 0.0 {
            pieces.push((c, *value, angle, next, s.color(&chart.tone(0, c))));
        }
        angle = next;
    }
    // The rim can be seen in the lower half only.
    for (_, _, from, to, color) in &pieces {
        let (from, to) = (from.max(FRAC_PI_2), to.min(PI + FRAC_PI_2));
        if to <= from {
            continue;
        }
        let count = ((to - from) / 0.05).ceil().max(1.0) as usize;
        let at = |n: usize| on_edge(from + (to - from) * n as f64 / count as f64);
        let upper = (0..=count).map(at);
        let lower = (0..=count).rev().map(at).map(|p| (p.0, p.1 + deep));
        let rim: Vec<Spot> = upper.chain(lower).collect();
        s.fill(&polygon(&rim), dim(*color, SIDE));
    }
    let edge = if chart.light_text {
        Color::rgb(0x40, 0x40, 0x40)
    } else {
        Color::WHITE
    };
    for (_, _, from, to, color) in &pieces {
        let steps = slice(center, (0.0, radius), *from, *to);
        let steps: Vec<Step> = steps.iter().map(|p| p.map(squash)).collect();
        s.fill(&steps, *color);
        s.stroke(&steps, 1.0, edge);
    }
    for (c, value, from, to, _) in pieces {
        let (sin, cos) = (f64::midpoint(from, to) - FRAC_PI_2).sin_cos();
        let far = if outside {
            radius + look.size * 1.3
        } else {
            radius * 0.62
        };
        let mut at = squash(center.0 + cos * far, center.1 + sin * far);
        if outside && sin > 0.0 {
            at.1 += deep;
        }
        let hold = match cos {
            _ if !outside => Hold::Middle,
            cos if cos > 0.35 => Hold::Start,
            cos if cos < -0.35 => Hold::End,
            _ => Hold::Middle,
        };
        note(s, chart, look, (0, c), value, Some(value / sum), at, hold);
    }
}

// ---------------------------------------------------------------------------------------- surfaces

/// The borders between the colours of a surface.
fn borders(chart: &Chart) -> Vec<f64> {
    let count = chart
        .series
        .iter()
        .map(|s| s.values.len())
        .max()
        .unwrap_or(0);
    let all = chart.series.iter();
    let all = all.flat_map(|s| (0..count).map(|n| s.value(n).unwrap_or(0.0)));
    let (low, high) = all.fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)));
    let number = kata_model::graphic::chart::number;
    let low = number(&chart.up.min).unwrap_or(low);
    let high = number(&chart.up.max).unwrap_or(high);
    let (from, to, step) = nice_scale(low, high, 7.0);
    let count = ((to - from) / step).round().clamp(1.0, 40.0) as usize;
    (0..=count).map(|n| from + step * n as f64).collect()
}

/// The colours of a surface with their names, for the legend.
pub(super) fn bands(s: &Sketch<'_>, chart: &Chart) -> Vec<(Color, String, bool)> {
    let ends = borders(chart);
    let count = ends.len() - 1;
    let format = &chart.up.format;
    let name = |v: f64| shown_number(v, format);
    (0..count)
        .map(|n| {
            let color = s.color(&chart.colors.tone(n, count));
            let text = format!("{}-{}", name(ends[n]), name(ends[n + 1]));
            (color, text, false)
        })
        .collect()
}

/// A corner: the way along the axis, the way to the back, and the value.
type Corner = [f64; 3];

/// The part of a polygon on one side of a value.
fn cut(points: &[Corner], at: f64, above: bool) -> Vec<Corner> {
    let inside = |p: &Corner| if above { p[2] >= at } else { p[2] <= at };
    let mut out = Vec::new();
    for (n, here) in points.iter().enumerate() {
        let next = &points[(n + 1) % points.len()];
        if inside(here) {
            out.push(*here);
        }
        if inside(here) != inside(next) {
            let part = (at - here[2]) / (next[2] - here[2]);
            out.push([0, 1, 2].map(|i| here[i] + (next[i] - here[i]) * part));
        }
    }
    out
}

/// The part of a line between two values.
fn piece_between(a: Corner, b: Corner, (low, high): (f64, f64)) -> Option<(Corner, Corner)> {
    let rise = b[2] - a[2];
    if rise.abs() < 1e-12 {
        return (a[2] >= low && a[2] <= high).then_some((a, b));
    }
    let at = |v: f64| (v - a[2]) / rise;
    let from = at(low).min(at(high)).max(0.0);
    let to = at(low).max(at(high)).min(1.0);
    let point = |part: f64| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * part);
    (to > from).then(|| (point(from), point(to)))
}

pub(super) fn surface(s: &mut Sketch<'_>, chart: &Chart, look: &Look, mut room: Frame) {
    let labels = label_texts(chart);
    let (across, deep) = (labels.len(), chart.series.len());
    let borders = borders(chart);
    let (lines, flat) = (chart.kind.form % 2 == 1, chart.kind.form >= 2);
    let names: Vec<String> = (0..deep).map(|n| series_name(chart, n)).collect();
    let widest = names.iter().map(|t| s.width(t, look.size, false));
    let widest = widest.fold(0.0, f64::max).min(room[2] * 0.25) + 6.0;
    let line_high = look.size * LINE;
    let ink = look.ink();
    let mut chart = chart.clone();
    chart.gap = 120;
    let ends = (borders[0], borders[borders.len() - 1]);
    let place: Box<dyn Fn(Corner) -> Spot>;
    if flat {
        let below = if chart.across.hidden {
            0.0
        } else {
            line_high + 4.0
        };
        let [x, y, w, h] = room;
        let (x, w, h) = (x + widest, w - widest * 1.5, h - below);
        if w < 4.0 || h < 4.0 {
            return;
        }
        place = Box::new(move |[t, z, _]| (x + w * t, y + h * (1.0 - z)));
        if !chart.across.hidden {
            for (n, text) in labels.iter().enumerate() {
                let t = n as f64 / (across - 1).max(1) as f64;
                let each = w / across as f64;
                let text = s.fitted(text, each, look.size, false);
                let at = (x + w * t, y + h + 4.0 + line_high / 2.0);
                s.write(&text, at, Hold::Middle, ink);
            }
        }
        for (n, text) in names.iter().enumerate() {
            let z = n as f64 / (deep - 1).max(1) as f64;
            let text = s.fitted(text, widest - 5.0, look.size, false);
            s.write(&text, (x - 6.0, y + h * (1.0 - z)), Hold::End, ink);
        }
    } else {
        room[2] -= widest;
        chart.up.min = ends.0.to_string();
        chart.up.max = ends.1.to_string();
        let wanted = Wanted {
            labels: &labels,
            range: ends,
            second: None,
            percent: false,
            to_edges: across > 1,
            layers: deep.max(2),
        };
        let Some(plot) = plot(s, &chart, look, room, &wanted) else {
            return;
        };
        for (n, text) in names.iter().enumerate() {
            let z = n as f64 / (deep - 1).max(1) as f64;
            let at = plot.deep(1.0, 0.0, z);
            let text = s.fitted(text, widest - 5.0, look.size, false);
            s.write(&text, (at.0 + 6.0, at.1), Hold::Start, ink);
        }
        place = Box::new(move |[t, z, v]| plot.deep(t, plot.share(v), z));
    }
    let count = borders.len() - 1;
    let colors: Vec<Color> = (0..count)
        .map(|n| s.color(&chart.colors.tone(n, count)))
        .collect();
    let corner = |c: usize, n: usize| -> Corner {
        let value = chart.series[n].value(c).unwrap_or(0.0);
        [
            c as f64 / (across - 1).max(1) as f64,
            n as f64 / (deep - 1).max(1) as f64,
            value.clamp(ends.0, ends.1),
        ]
    };
    for n in (1..deep).rev() {
        for c in 1..across {
            let around = [
                corner(c - 1, n - 1),
                corner(c, n - 1),
                corner(c, n),
                corner(c - 1, n),
            ];
            let middle = [0, 1, 2].map(|i| around.iter().map(|p| p[i]).sum::<f64>() / 4.0);
            for side in 0..4 {
                let (a, b) = (around[side], around[(side + 1) % 4]);
                let piece = [a, b, middle];
                for band in 0..count {
                    let (from, to) = (borders[band], borders[band + 1]);
                    let color = colors[band];
                    if lines && flat {
                        // Only where one colour ends and the next begins
                        let part = cut(&piece, from, true);
                        let on_border = |p: &&Corner| (p[2] - from).abs() < 1e-9;
                        let ends: Vec<Spot> =
                            part.iter().filter(on_border).map(|p| place(*p)).collect();
                        if let [a, b] = ends[..]
                            && band > 0
                        {
                            s.line(a, b, 1.25, color);
                        }
                        continue;
                    }
                    if lines {
                        if let Some((a, b)) = piece_between(a, b, (from, to)) {
                            s.line(place(a), place(b), 1.0, color);
                        }
                        continue;
                    }
                    let part = cut(&cut(&piece, from, true), to, false);
                    if part.len() > 2 {
                        let part: Vec<Spot> = part.into_iter().map(&place).collect();
                        // The sides that face the front are darker.
                        let light = [0.86, 0.95, 1.0, 0.92][side];
                        let color = if flat { color } else { dim(color, light) };
                        s.fill(&polygon(&part), color);
                        s.stroke(&polygon(&part), 0.15, color);
                    }
                }
            }
            if !lines && !flat {
                let edge: Vec<Spot> = around.into_iter().map(&place).collect();
                s.stroke(&polygon(&edge), 0.4, look.faint);
            }
        }
    }
}
