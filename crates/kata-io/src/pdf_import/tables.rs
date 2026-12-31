//! Finds tables from the lines drawn around or between their cells.
use kata_primitives::Color;

use super::content::{Char, PageItems, PlacedImage, Rect, Rule, apply_text_rules};
use super::lines::{Row, rows};

#[derive(Clone)]
pub(super) struct FoundCell {
    pub row: usize,
    pub col: usize,
    pub rows: usize,
    pub cols: usize,
    pub bounds: Rect,
    pub shading: Option<Color>,
    /// The lines above, left, below and right, if not all cells of the table have the same.
    pub edges: Option<[Option<Rule>; 4]>,
    pub chars: Vec<Char>,
    pub images: Vec<PlacedImage>,
}

#[derive(Clone)]
pub(super) struct FoundTable {
    pub bounds: Rect,
    pub xs: Vec<f64>,
    pub ys: Vec<f64>,
    pub cells: Vec<FoundCell>,
    pub line: Rule,
    /// Space at the left and right of the cells, if it was measured.
    pub padding: Option<(f64, f64)>,
}

const TOUCH: f64 = 3.0;
const MAX_RULES: usize = 4000;

/// Joins rules that continue each other, as cells are often outlined one by one.
pub(super) fn join(rules: &[Rule]) -> Vec<Rule> {
    let mut sorted = rules.to_vec();
    sorted.sort_by(|a, b| a.at.total_cmp(&b.at).then(a.from.total_cmp(&b.from)));
    let mut out: Vec<Rule> = Vec::new();
    for rule in sorted {
        let known = out
            .iter_mut()
            .rev()
            .take_while(|o| rule.at - o.at < 1.5)
            .find(|o| rule.from <= o.to + 2.5 && rule.to >= o.from - 2.5);
        if let Some(known) = known {
            known.from = known.from.min(rule.from);
            known.to = known.to.max(rule.to);
        } else {
            out.push(rule);
        }
    }
    out.retain(|r| r.to - r.from > 4.0);
    out
}

fn positions(rules: &[&Rule]) -> Vec<f64> {
    let mut at: Vec<f64> = rules.iter().map(|r| r.at).collect();
    at.sort_by(f64::total_cmp);
    at.dedup_by(|b, a| *b - *a < TOUCH);
    at
}

fn root(parents: &mut [usize], mut i: usize) -> usize {
    while parents[i] != i {
        parents[i] = parents[parents[i]];
        i = parents[i];
    }
    i
}

/// Takes tables, and everything in them, out of the page.
pub(super) fn take_tables(items: &mut PageItems) -> Vec<FoundTable> {
    if items.horizontal.len() > MAX_RULES || items.vertical.len() > MAX_RULES {
        return Vec::new();
    }
    let (h, v) = (join(&items.horizontal), join(&items.vertical));
    if h.len() * v.len() > 1_000_000 {
        return Vec::new();
    }
    let mut parents: Vec<usize> = (0..h.len() + v.len()).collect();
    for (i, a) in h.iter().enumerate() {
        for (j, b) in v.iter().enumerate() {
            let meet = b.at >= a.from - TOUCH
                && b.at <= a.to + TOUCH
                && a.at >= b.from - TOUCH
                && a.at <= b.to + TOUCH;
            if meet {
                let (x, y) = (root(&mut parents, i), root(&mut parents, h.len() + j));
                parents[x] = y;
            }
        }
    }
    let mut groups: std::collections::BTreeMap<usize, (Vec<&Rule>, Vec<&Rule>)> =
        std::collections::BTreeMap::new();
    for (i, rule) in h.iter().enumerate() {
        groups
            .entry(root(&mut parents, i))
            .or_default()
            .0
            .push(rule);
    }
    for (j, rule) in v.iter().enumerate() {
        groups
            .entry(root(&mut parents, h.len() + j))
            .or_default()
            .1
            .push(rule);
    }

    let mut tables = Vec::new();
    for (across, down) in groups.values() {
        let (xs, ys) = (positions(down), positions(across));
        if xs.len() < 2 || ys.len() < 2 || xs.len() > 64 || ys.len() > 500 {
            continue;
        }
        let bounds = Rect {
            x0: xs[0],
            y0: ys[0],
            x1: xs[xs.len() - 1],
            y1: ys[ys.len() - 1],
        };
        let single = xs.len() == 2 && ys.len() == 2;
        // A frame around the page is a page border, not a table.
        if single && (bounds.height() > items.height * 0.6 || bounds.height() < 8.0) {
            continue;
        }
        if let Some(table) = build(items, &xs, &ys, across, down, bounds) {
            tables.push(table);
        }
    }
    tables
}

fn build(
    items: &mut PageItems,
    xs: &[f64],
    ys: &[f64],
    across: &[&Rule],
    down: &[&Rule],
    bounds: Rect,
) -> Option<FoundTable> {
    let (rows, cols) = (ys.len() - 1, xs.len() - 1);
    let covers = |rules: &[&Rule], at: f64, middle: f64| {
        rules
            .iter()
            .any(|r| (r.at - at).abs() < TOUCH && r.from <= middle && middle <= r.to)
    };
    let open_right = |r: usize, c: usize| !covers(down, xs[c + 1], f64::midpoint(ys[r], ys[r + 1]));
    let open_below =
        |r: usize, c: usize| !covers(across, ys[r + 1], f64::midpoint(xs[c], xs[c + 1]));

    let mut taken = vec![false; rows * cols];
    let mut cells = Vec::new();
    for row in 0..rows {
        for col in 0..cols {
            if taken[row * cols + col] {
                continue;
            }
            let mut w = 1;
            while col + w < cols && !taken[row * cols + col + w] && open_right(row, col + w - 1) {
                w += 1;
            }
            let mut h = 1;
            while row + h < rows
                && (col..col + w)
                    .all(|c| open_below(row + h - 1, c) && !taken[(row + h) * cols + c])
                && (col..col + w - 1).all(|c| open_right(row + h, c))
            {
                h += 1;
            }
            for r in row..row + h {
                taken[r * cols + col..r * cols + col + w].fill(true);
            }
            let bounds = Rect {
                x0: xs[col],
                y0: ys[row],
                x1: xs[col + w],
                y1: ys[row + h],
            };
            let middle = (
                f64::midpoint(bounds.x0, bounds.x1),
                f64::midpoint(bounds.y0, bounds.y1),
            );
            let shading = items
                .fills
                .iter()
                .rev()
                .find(|(r, _)| {
                    r.contains(middle.0, middle.1)
                        && r.width() > bounds.width() * 0.7
                        && r.height() > bounds.height() * 0.7
                })
                .map(|(_, color)| *color)
                .filter(|c| *c != Color::WHITE);
            cells.push(FoundCell {
                row,
                col,
                rows: h,
                cols: w,
                bounds,
                shading,
                edges: None,
                chars: Vec::new(),
                images: Vec::new(),
            });
        }
    }

    if !fill_cells(items, &mut cells) {
        return None;
    }
    let inside = |r: &Rule, vertical: bool| {
        let middle = f64::midpoint(r.from, r.to);
        let (x, y) = if vertical {
            (r.at, middle)
        } else {
            (middle, r.at)
        };
        x > bounds.x0 - TOUCH
            && x < bounds.x1 + TOUCH
            && y > bounds.y0 - TOUCH
            && y < bounds.y1 + TOUCH
    };
    // What is not part of the grid may underline text.
    let mut others: Vec<Rule> = items
        .horizontal
        .extract_if(.., |r| inside(r, false))
        .filter(|r| {
            ys.iter().all(|y| (r.at - y).abs() >= TOUCH) || r.to - r.from < 0.5 * (xs[1] - xs[0])
        })
        .collect();
    for cell in &mut cells {
        apply_text_rules(&mut cell.chars, &mut others);
    }
    items.vertical.retain(|r| !inside(r, true));
    Some(FoundTable {
        bounds,
        xs: xs.to_vec(),
        ys: ys.to_vec(),
        cells,
        line: (*across.first()?).clone(),
        padding: None,
    })
}

/// Moves text and pictures into the cells they are in, unless hardly any cell has text.
pub(super) fn fill_cells(items: &mut PageItems, cells: &mut [FoundCell]) -> bool {
    let cell_at = |x: f64, y: f64| cells.iter().position(|c| c.bounds.contains(x, y));
    let owner: Vec<Option<usize>> = items
        .chars
        .iter()
        .map(|c| cell_at(f64::midpoint(c.x0, c.x1), c.y - c.size * 0.3))
        .collect();
    let mut filled: Vec<usize> = owner.iter().flatten().copied().collect();
    filled.sort_unstable();
    filled.dedup();
    let pictures: Vec<Option<usize>> = items
        .images
        .iter()
        .map(|i| {
            let b = i.bounds;
            let cell = cell_at(f64::midpoint(b.x0, b.x1), f64::midpoint(b.y0, b.y1))?;
            (b.width() <= cells[cell].bounds.width() + 6.0
                && b.height() <= cells[cell].bounds.height() + 6.0)
                .then_some(cell)
        })
        .collect();
    // The grid of a chart has lines but hardly any text inside.
    if filled.is_empty() || filled.len() * 5 < cells.len() {
        return false;
    }

    let mut owner = owner.into_iter();
    let mut kept = Vec::new();
    for mut c in std::mem::take(&mut items.chars) {
        if let Some(cell) = owner.next().flatten() {
            if c.background == cells[cell].shading {
                c.background = None;
            }
            cells[cell].chars.push(c);
        } else {
            kept.push(c);
        }
    }
    items.chars = kept;
    let mut pictures = pictures.into_iter();
    let mut kept = Vec::new();
    for image in std::mem::take(&mut items.images) {
        match pictures.next().flatten() {
            Some(cell) => cells[cell].images.push(image),
            None => kept.push(image),
        }
    }
    items.images = kept;
    true
}

// ------------------------------------------------------------------ tables without side lines

/// A line between two rows that was drawn cell by cell.
struct Chain {
    at: f64,
    parts: Vec<Rule>,
    /// Where the parts begin and end.
    xs: Vec<f64>,
}

const SAME: f64 = 1.5;

fn is_among(xs: &[f64], x: f64) -> bool {
    xs.iter().any(|known| (known - x).abs() < SAME)
}

fn chains(rules: &[Rule]) -> Vec<Chain> {
    let mut sorted: Vec<&Rule> = rules.iter().filter(|r| r.color != Color::WHITE).collect();
    sorted.sort_by(|a, b| a.at.total_cmp(&b.at));
    let mut levels: Vec<Vec<&Rule>> = Vec::new();
    for rule in sorted {
        match levels.last_mut() {
            Some(level) if rule.at - level[0].at < 0.6 => level.push(rule),
            _ => levels.push(vec![rule]),
        }
    }
    let mut out: Vec<Chain> = Vec::new();
    for mut level in levels {
        level.sort_by(|a, b| a.from.total_cmp(&b.from).then(a.to.total_cmp(&b.to)));
        let first = out.len();
        for rule in level {
            let last = out[first..].last_mut();
            let end = last
                .as_ref()
                .map_or(f64::NEG_INFINITY, |c| c.xs[c.xs.len() - 1]);
            match last {
                Some(chain) if (rule.from - end).abs() <= 1.0 => {
                    chain.xs.push(rule.to);
                    chain.parts.push(rule.clone());
                }
                // Drawn twice.
                Some(_) if rule.to <= end + 0.5 => {}
                _ => out.push(Chain {
                    at: rule.at,
                    parts: vec![rule.clone()],
                    xs: vec![rule.from, rule.to],
                }),
            }
        }
    }
    // Dashes are no cells.
    out.retain(|c| c.parts.len() < 40 && c.parts.iter().all(|r| r.to - r.from > 8.0));
    out
}

/// What the text between two lines says about the columns.
struct Between {
    /// One text or several lines close to each other, in at least two columns.
    is_row: bool,
    /// Borders between columns that text runs across.
    crossed: Vec<usize>,
    /// Top of the last lines that are close to each other.
    top: f64,
    first_baseline: f64,
}

fn between(text: &[Row], xs: &[f64], top: f64, bottom: f64) -> Option<Between> {
    let (left, right) = (xs[0] - SAME, xs[xs.len() - 1] + SAME);
    let mut inside: Vec<Row> = Vec::new();
    for row in text {
        if row.y < top || row.y - row.size * 0.3 > bottom {
            continue;
        }
        let words = row.words.iter().filter(|w| w.x1 > left && w.x0 < right);
        let words: Vec<_> = words.cloned().collect();
        if !words.is_empty() {
            inside.push(Row {
                words,
                ..row.clone()
            });
        }
    }
    let last = inside.last()?;
    let mut top = last.top();
    let mut size = last.size;
    let mut close = true;
    for row in inside.iter().rev().skip(1) {
        if top - row.bottom() > 1.2 * size {
            close = false;
            break;
        }
        top = top.min(row.top());
        size = row.size;
    }
    let kept: Vec<&Row> = inside.iter().filter(|r| r.top() >= top - 0.1).collect();
    let column = |x: f64| xs.iter().rposition(|edge| *edge <= x).unwrap_or(0);
    let mut columns = Vec::new();
    let mut crossed = Vec::new();
    for row in &kept {
        for (i, word) in row.words.iter().enumerate() {
            columns.push(column(f64::midpoint(word.x0, word.x1)));
            let start = match i.checked_sub(1).map(|i| &row.words[i]) {
                Some(before) if word.x0 - before.x1 < 0.5 * row.size => before.x1 - 1.0,
                _ => word.x0,
            };
            for (k, edge) in xs.iter().enumerate().take(xs.len() - 1).skip(1) {
                if start < edge - 0.5 && word.x1 > edge + 0.5 {
                    crossed.push(k);
                }
            }
        }
    }
    for list in [&mut columns, &mut crossed] {
        list.sort_unstable();
        list.dedup();
    }
    let sticks_out = kept.iter().any(|r| r.x0() < left || r.x1() > right);
    Some(Between {
        is_row: close && columns.len() > 1 && !sticks_out,
        crossed,
        top,
        first_baseline: kept.first()?.y,
    })
}

/// Takes tables out of the page that have lines only between their rows.
pub(super) fn take_ruled_tables(items: &mut PageItems) -> Vec<FoundTable> {
    if items.horizontal.len() > MAX_RULES || items.vertical.len() > MAX_RULES {
        return Vec::new();
    }
    let mut chains = chains(&items.horizontal);
    if chains.iter().all(|c| c.parts.len() < 2) {
        return Vec::new();
    }
    let text = rows(items.chars.clone());
    let mut tables = Vec::new();
    while let Some(most) = chains.iter().max_by_key(|c| c.parts.len()) {
        if most.parts.len() < 2 {
            break;
        }
        let xs = most.xs.clone();
        let (group, rest): (Vec<_>, Vec<_>) = chains
            .into_iter()
            .partition(|c| c.xs.iter().all(|x| is_among(&xs, *x)));
        chains = rest;
        // Lines with a row of the table between them.
        let mut runs: Vec<Vec<Chain>> = Vec::new();
        for chain in group {
            let goes_on = runs.last().and_then(|run| run.last()).is_some_and(|above| {
                between(&text, &xs, above.at, chain.at).is_some_and(|b| {
                    let open = |c: &Chain, k: &usize| !is_among(&c.xs, xs[*k]);
                    b.is_row && b.crossed.iter().all(|k| open(above, k) || open(&chain, k))
                })
            });
            match runs.last_mut().filter(|_| goes_on) {
                Some(run) => run.push(chain),
                None => runs.push(vec![chain]),
            }
        }
        for run in runs {
            if run.iter().any(|c| c.parts.len() > 1) {
                tables.extend(ruled_table(items, &text, &xs, &run));
            }
        }
    }
    tables
}

fn ruled_table(
    items: &mut PageItems,
    text: &[Row],
    xs: &[f64],
    lines: &[Chain],
) -> Option<FoundTable> {
    let (left, right) = (xs[0], xs[xs.len() - 1]);
    let mut ys: Vec<f64> = lines.iter().map(|l| l.at).collect();
    let (first, last) = (ys[0], ys[ys.len() - 1]);
    // The first and the last row often have a line on one side only.
    let cells: Vec<Rect> = items
        .fills
        .iter()
        .map(|(r, _)| *r)
        .filter(|r| is_among(xs, r.x0) && is_among(xs, r.x1))
        .collect();
    let above = between(text, xs, first - 72.0, first).filter(|b| b.crossed.is_empty());
    let filled = cells
        .iter()
        .filter(|r| r.y0 < first - 6.0 && r.y1 > first - SAME)
        .map(|r| r.y0)
        .reduce(f64::max);
    if let Some(above) = above {
        let columns = between(text, xs, above.top, first).is_some_and(|b| b.is_row);
        let room = first - text.iter().rfind(|r| r.y < first)?.bottom();
        let top = filled.filter(|y| *y <= above.top + 1.0);
        if columns && (top.is_some() || room < 20.0) {
            ys.insert(0, top.unwrap_or(above.top - room.max(1.0)));
        }
    }
    let filled = cells
        .iter()
        .filter(|r| r.y1 > last + 6.0 && r.y0 < last + SAME)
        .map(|r| r.y1)
        .reduce(f64::min);
    let next = match (filled, lines) {
        (Some(bottom), _) => Some(bottom),
        // Without a line below, the last row still looks like the one before it.
        (None, [.., before, _]) => {
            let height = last - before.at;
            let known = between(text, xs, before.at, last)?.first_baseline - before.at;
            between(text, xs, last, last + height)
                .filter(|b| (b.first_baseline - last - known).abs() < 1.0)
                .map(|_| last + height)
        }
        _ => None,
    };
    if let Some(bottom) = next
        && between(text, xs, last, bottom).is_some_and(|b| b.is_row && b.crossed.is_empty())
    {
        ys.push(bottom);
    }
    if ys.len() < 2 {
        return None;
    }
    let bounds = Rect {
        x0: left,
        y0: ys[0],
        x1: right,
        y1: ys[ys.len() - 1],
    };
    let beside = |r: &Rule| {
        r.at > left - TOUCH
            && r.at < right + TOUCH
            && r.to.min(bounds.y1) - r.from.max(bounds.y0) > 4.0
    };
    if items.vertical.iter().any(beside) {
        return None;
    }

    let line_at = |y: f64, x: f64| {
        let parts = lines
            .iter()
            .filter(|l| (l.at - y).abs() < 0.1)
            .flat_map(|l| &l.parts);
        parts
            .into_iter()
            .find(|r| r.from <= x && x <= r.to)
            .cloned()
    };
    let mut cells = Vec::new();
    for (row, y) in ys.windows(2).enumerate() {
        let crossed = between(text, xs, y[0], y[1]).map_or(Vec::new(), |b| b.crossed);
        let mut col = 0;
        while col + 1 < xs.len() {
            let mut end = col + 1;
            while end + 1 < xs.len() && crossed.contains(&end) {
                end += 1;
            }
            let bounds = Rect {
                x0: xs[col],
                y0: y[0],
                x1: xs[end],
                y1: y[1],
            };
            let middle = f64::midpoint(bounds.x0, bounds.x1);
            let shading = items.fills.iter().rev().find(|(r, _)| {
                r.contains(middle, f64::midpoint(y[0], y[1]))
                    && r.width() > bounds.width() * 0.7
                    && r.height() > bounds.height() * 0.7
            });
            cells.push(FoundCell {
                row,
                col,
                rows: 1,
                cols: end - col,
                bounds,
                shading: shading.map(|(_, c)| *c).filter(|c| *c != Color::WHITE),
                edges: Some([line_at(y[0], middle), None, line_at(y[1], middle), None]),
                chars: Vec::new(),
                images: Vec::new(),
            });
            col = end;
        }
    }
    if !fill_cells(items, &mut cells) {
        return None;
    }
    let inside = |r: &Rule| {
        r.at > bounds.y0 - TOUCH
            && r.at < bounds.y1 + TOUCH
            && r.from > left - TOUCH
            && r.to < right + TOUCH
    };
    let mut others: Vec<Rule> = items
        .horizontal
        .extract_if(.., |r| inside(r))
        .filter(|r| ys.iter().all(|y| (r.at - y).abs() >= 0.6))
        .collect();
    for cell in &mut cells {
        apply_text_rules(&mut cell.chars, &mut others);
    }
    Some(FoundTable {
        bounds,
        xs: xs.to_vec(),
        ys,
        padding: Some(padding(&cells)),
        cells,
        line: lines[0].parts[0].clone(),
    })
}

/// The least space at the left and right of the text in cells.
pub(super) fn padding(cells: &[FoundCell]) -> (f64, f64) {
    let texts = || {
        cells
            .iter()
            .flat_map(|cell| cell.chars.iter().map(move |c| (cell.bounds, c)))
            .filter(|(_, c)| !c.text.trim().is_empty())
    };
    let left = texts().map(|(r, c)| c.x0 - r.x0).fold(20.0, f64::min);
    let right = texts().map(|(r, c)| r.x1 - c.x1).fold(20.0, f64::min);
    (left.max(0.0), right.max(0.0))
}

// ------------------------------------------------------------------ text beside a bar

/// Takes text with a thick line along its left side out of the page, as a table of one cell.
/// Unlike the border of paragraphs, that keeps the space around the text.
pub(super) fn take_bars(items: &mut PageItems, tables: &[FoundTable]) -> Vec<FoundTable> {
    let mut bars: Vec<(Rect, Color)> = Vec::new();
    for r in &items.vertical {
        let half = r.thickness / 2.0;
        let bounds = Rect {
            x0: r.at - half,
            y0: r.from,
            x1: r.at + half,
            y1: r.to,
        };
        bars.push((bounds, r.color));
    }
    bars.extend(items.fills.iter().copied());
    let height = items.height;
    bars.retain(|(r, color)| {
        *color != Color::WHITE
            && (1.4..=8.0).contains(&r.width())
            && r.height() > (3.0 * r.width()).max(12.0)
            && r.height() < height * 0.6
    });
    // The bars of a chart stand next to each other.
    let alone = |bar: &Rect| {
        let same = |(b, _): &&(Rect, Color)| b.y0 < bar.y1 && b.y1 > bar.y0;
        bars.iter().filter(same).count() == 1
    };
    let single: Vec<_> = bars.iter().filter(|(r, _)| alone(r)).copied().collect();
    let mut found = Vec::new();
    for (bar, color) in single {
        found.extend(take_bar(items, tables, bar, color));
    }
    found
}

fn take_bar(
    items: &mut PageItems,
    tables: &[FoundTable],
    bar: Rect,
    color: Color,
) -> Option<FoundTable> {
    let clash = |t: &FoundTable| t.bounds.y0 < bar.y1 && t.bounds.y1 > bar.y0;
    if tables.iter().any(clash) {
        return None;
    }
    let level: Vec<Char> = items
        .chars
        .iter()
        .filter(|c| (bar.y0..bar.y1).contains(&(c.y - c.size * 0.3)))
        .filter(|c| !c.text.trim().is_empty())
        .cloned()
        .collect();
    // The box the bar is a side of.
    let frame = items.fills.iter().rev().find(|(r, _)| {
        (r.y0 - bar.y0).abs() < 2.5
            && (r.y1 - bar.y1).abs() < 2.5
            && (r.x0 - bar.x0).abs().min((r.x0 - bar.x1).abs()) < 2.5
            && r.width() > 30.0
    });
    let text_left = level.iter().map(|c| c.x0).fold(f64::INFINITY, f64::min);
    let text_right = level.iter().map(|c| c.x1).fold(0.0, f64::max);
    let right = frame.map_or_else(
        || items.chars.iter().map(|c| c.x1).fold(0.0, f64::max),
        |(r, _)| r.x1,
    );
    if !(bar.x1 - 0.5..bar.x1 + 40.0).contains(&text_left) || text_right > right + 0.5 {
        return None;
    }
    // Text in columns only happens to be next to the line.
    let apart = |r: &Row| {
        let gaps = r.words.windows(2).map(|w| w[1].x0 - w[0].x1);
        gaps.fold(0.0, f64::max) > 4.0 * r.size
    };
    if frame.is_none() && rows(level).iter().any(apart) {
        return None;
    }
    let shading = frame.map(|(_, c)| *c).filter(|c| *c != Color::WHITE);
    let rule = Rule {
        at: f64::midpoint(bar.x0, bar.x1),
        from: bar.y0,
        to: bar.y1,
        thickness: bar.width(),
        color,
    };
    let bounds = Rect {
        x0: rule.at,
        x1: right,
        ..bar
    };
    let mut cells = vec![FoundCell {
        row: 0,
        col: 0,
        rows: 1,
        cols: 1,
        bounds,
        shading,
        edges: Some([None, Some(rule.clone()), None, None]),
        chars: Vec::new(),
        images: Vec::new(),
    }];
    if !fill_cells(items, &mut cells) {
        return None;
    }
    apply_text_rules(&mut cells[0].chars, &mut items.horizontal);
    items.vertical.retain(|r| (r.at - rule.at).abs() > 0.1);
    Some(FoundTable {
        bounds,
        xs: vec![bounds.x0, bounds.x1],
        ys: vec![bounds.y0, bounds.y1],
        padding: Some(padding(&cells)),
        cells,
        line: rule,
    })
}
