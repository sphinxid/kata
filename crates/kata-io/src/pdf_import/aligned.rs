//! Finds tables that are drawn without any lines, by text that stands in columns.
use kata_primitives::Color;

use super::content::{Char, PageItems, Rect, Rule};
use super::lines::{Row, rows};
use super::tables::{FoundCell, FoundTable, fill_cells, padding};

const MIN_LINES: usize = 3;
const MIN_COLUMNS: usize = 3;
const MAX_COLUMNS: usize = 20;

/// Words that stand close together.
struct Segment {
    x0: f64,
    x1: f64,
    words: usize,
}

struct Line {
    y0: f64,
    y1: f64,
    size: f64,
    segments: Vec<Segment>,
}

fn line(row: &Row) -> Line {
    let mut segments: Vec<Segment> = Vec::new();
    for word in &row.words {
        match segments.last_mut() {
            Some(last) if word.x0 - last.x1 < (0.9 * row.size).max(6.0) => {
                last.x1 = last.x1.max(word.x1);
                last.words += 1;
            }
            _ => segments.push(Segment {
                x0: word.x0,
                x1: word.x1,
                words: 1,
            }),
        }
    }
    Line {
        y0: row.top(),
        y1: row.bottom(),
        size: row.size,
        segments,
    }
}

/// Lines of the page. Cells of one row that stand a little higher or lower are one line.
fn lines(chars: Vec<Char>) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    for row in rows(chars) {
        let mut next = line(&row);
        let joined = out.last_mut().filter(|last| {
            let apart = last.segments.iter().all(|a| {
                let mut others = next.segments.iter();
                others.all(|b| a.x1 + 3.0 < b.x0 || b.x1 + 3.0 < a.x0)
            });
            next.y1 - last.y1 < 0.5 * last.size.min(next.size) && apart
        });
        if let Some(last) = joined {
            last.segments.append(&mut next.segments);
            last.segments.sort_by(|a, b| a.x0.total_cmp(&b.x0));
            (last.y0, last.y1) = (last.y0.min(next.y0), last.y1.max(next.y1));
        } else {
            out.push(next);
        }
    }
    out
}

/// Left and right edge of the columns that the text of all lines leaves room between.
fn columns(lines: &[Line]) -> Vec<(f64, f64)> {
    let mut parts: Vec<(f64, f64)> = lines
        .iter()
        .flat_map(|l| &l.segments)
        .map(|s| (s.x0, s.x1))
        .collect();
    parts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (x0, x1) in parts {
        match out.last_mut() {
            Some(last) if x0 - last.1 < 4.0 => last.1 = last.1.max(x1),
            _ => out.push((x0, x1)),
        }
    }
    out
}

/// Whether the columns look like those of a table and not like text that happens to have gaps.
fn is_table(lines: &[Line], columns: &[(f64, f64)]) -> bool {
    if !(MIN_COLUMNS..=MAX_COLUMNS).contains(&columns.len()) {
        return false;
    }
    let full: Vec<&Line> = lines.iter().filter(|l| l.segments.len() > 1).collect();
    let segments: usize = full.iter().map(|l| l.segments.len()).sum();
    let words: usize = full.iter().flat_map(|l| &l.segments).map(|s| s.words).sum();
    if full.len() < MIN_LINES
        || full.len() * 3 < lines.len() * 2
        || segments * 4 < full.len() * columns.len() * 3
        || words * 2 > segments * 7
    {
        return false;
    }
    // Text begins, ends or is centered at the same place in nearly every row.
    let aligned = columns.iter().filter(|(x0, x1)| {
        let inside: Vec<&Segment> = full
            .iter()
            .flat_map(|l| &l.segments)
            .filter(|s| s.x0 >= x0 - 0.5 && s.x1 <= x1 + 0.5)
            .collect();
        let edges: [fn(&Segment) -> f64; 3] = [|s| s.x0, |s| s.x1, |s| f64::midpoint(s.x0, s.x1)];
        edges.iter().any(|edge| {
            let near = |at: f64| inside.iter().filter(|s| (edge(s) - at).abs() < 1.5).count();
            inside.iter().map(|s| near(edge(s))).max().unwrap_or(0) * 10 >= inside.len() * 7
        })
    });
    aligned.count() == columns.len()
}

/// Takes tables without lines out of the page.
pub(super) fn take_aligned_tables(items: &mut PageItems) -> Vec<FoundTable> {
    let (first, last) = (items.height * 0.07, items.height * 0.93);
    let all = lines(items.chars.clone());
    let all: Vec<Line> = all
        .into_iter()
        .filter(|l| l.y0 > first && l.y1 < last)
        .collect();
    let mut found = Vec::new();
    let mut from = 0;
    while from < all.len() {
        if all[from].segments.len() < MIN_COLUMNS {
            from += 1;
            continue;
        }
        let mut end = from + 1;
        let mut best = None;
        while end < all.len() {
            let (above, next) = (&all[end - 1], &all[end]);
            let gap = next.y0 - above.y1;
            let columns = columns(&all[from..=end]);
            let single = next.segments.len() == 1;
            // The rest of a cell stands right below it.
            let goes_on = single && gap < 0.6 * next.size && next.segments[0].words < 12;
            if gap > 3.0 * next.size.max(above.size)
                || columns.len() < MIN_COLUMNS
                || single && !goes_on
            {
                break;
            }
            if is_table(&all[from..=end], &columns) {
                best = Some(end + 1);
            }
            end += 1;
        }
        let Some(end) = best else {
            from += 1;
            continue;
        };
        found.extend(table(items, &all[from..end]));
        from = end;
    }
    found
}

fn table(items: &mut PageItems, lines: &[Line]) -> Option<FoundTable> {
    let columns = columns(lines);
    // A line with a single part belongs to the row above it.
    let mut parts: Vec<(f64, f64)> = Vec::new();
    for line in lines {
        match parts.last_mut() {
            Some(last) if line.segments.len() == 1 => last.1 = last.1.max(line.y1),
            _ => parts.push((line.y0, line.y1)),
        }
    }
    let mut xs = vec![columns.first()?.0 - 2.0];
    xs.extend(columns.windows(2).map(|w| w[1].0 - 2.0));
    xs.push(columns.last()?.1 + 2.0);
    let mut ys = vec![parts.first()?.0];
    ys.extend(parts.windows(2).map(|w| w[1].0.max(w[0].1)));
    ys.push(parts.last()?.1);
    let bounds = Rect {
        x0: xs[0],
        y0: ys[0],
        x1: xs[xs.len() - 1],
        y1: ys[ys.len() - 1],
    };
    let crosses = |r: &Rule| {
        r.at > bounds.x0 && r.at < bounds.x1 && r.to.min(bounds.y1) - r.from.max(bounds.y0) > 4.0
    };
    if items.vertical.iter().any(crosses) {
        return None;
    }
    let mut cells = Vec::new();
    for (row, y) in ys.windows(2).enumerate() {
        for (col, x) in xs.windows(2).enumerate() {
            cells.push(FoundCell {
                row,
                col,
                rows: 1,
                cols: 1,
                bounds: Rect {
                    x0: x[0],
                    y0: y[0],
                    x1: x[1],
                    y1: y[1],
                },
                shading: None,
                edges: Some([None, None, None, None]),
                chars: Vec::new(),
                images: Vec::new(),
            });
        }
    }
    if !fill_cells(items, &mut cells) {
        return None;
    }
    Some(FoundTable {
        bounds,
        padding: Some(padding(&cells)),
        cells,
        line: Rule {
            at: ys[0],
            from: xs[0],
            to: xs[xs.len() - 1],
            thickness: 0.0,
            color: Color::BLACK,
        },
        xs,
        ys,
    })
}
