//! Works out formulas.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};

use super::format::{general, moment_of, number_of, round_to};
use super::parse::{Expr, Op, parse};
use super::{Area, Book, Fault, Place, Value, functions};
use crate::Moment;

/// The most cells that one formula may bring together.
const MOST: usize = 4_000_000;

pub(super) type Rows = Vec<Vec<Value>>;

/// What a part of a formula stands for.
#[derive(Clone, Debug)]
pub(super) enum Got {
    One(Value),
    Cells(usize, Area),
    Many(Rows),
}

pub(super) struct Calc<'a> {
    pub book: &'a Book,
    /// The cell of the formula: its sheet, row and column
    pub at: Place,
    pub now: f64,
}

pub(super) type Res<T> = Result<T, Fault>;

pub(super) fn number(value: &Value) -> Res<f64> {
    match value {
        Value::Empty => Ok(0.0),
        Value::Number(n) => Ok(*n),
        Value::Bool(on) => Ok(f64::from(*on)),
        Value::Text(text) => number_in(text).ok_or(Fault::Value),
        Value::Error(fault) => Err(*fault),
    }
}

/// The number that a text such as `12`, `$1,200` or `3/4/2026` stands for.
pub(super) fn number_in(text: &str) -> Option<f64> {
    if text.contains(|c: char| c.is_ascii_digit()) {
        let number = crate::graphic::chart::number(text);
        number
            .or_else(|| Moment::read(text).map(number_of))
            .or_else(|| time_in(text))
    } else {
        None
    }
}

/// `14:30`, `2:30 PM` or `0:15:20` as a part of a day
pub(super) fn time_in(text: &str) -> Option<f64> {
    let text = text.trim();
    let lower = text.to_ascii_lowercase();
    let half = ["am", "pm"].iter().position(|h| lower.ends_with(h));
    let digits = if half.is_some() {
        &text[..text.len() - 2]
    } else {
        text
    };
    let mut parts = digits.trim().split(':');
    let mut next = || parts.next().map(|p| p.trim().parse::<u32>().ok());
    let hour = next()??;
    let minute = next()??;
    let second = next().unwrap_or(Some(0))?;
    if parts.next().is_some() || minute > 59 || second > 59 {
        return None;
    }
    let hour = match half {
        Some(n) if (1..=12).contains(&hour) => hour % 12 + 12 * n as u32,
        Some(_) => return None,
        None => hour,
    };
    (hour < 10_000).then(|| f64::from(hour * 3600 + minute * 60 + second) / 86_400.0)
}

pub(super) fn text(value: &Value) -> Res<String> {
    Ok(match value {
        Value::Empty => String::new(),
        Value::Number(n) => general(*n),
        Value::Bool(on) => if *on { "TRUE" } else { "FALSE" }.into(),
        Value::Text(text) => text.clone(),
        Value::Error(fault) => return Err(*fault),
    })
}

pub(super) fn truth(value: &Value) -> Res<bool> {
    match value {
        Value::Text(text) if text.eq_ignore_ascii_case("true") => Ok(true),
        Value::Text(text) if text.eq_ignore_ascii_case("false") => Ok(false),
        other => number(other).map(|n| n != 0.0),
    }
}

/// Numbers come before texts, and texts before truth values.
pub(super) fn order(a: &Value, b: &Value) -> Ordering {
    let rank = |v: &Value| match v {
        Value::Empty | Value::Number(_) => 0,
        Value::Text(_) => 1,
        Value::Bool(_) => 2,
        Value::Error(_) => 3,
    };
    match (a, b) {
        (Value::Empty, Value::Text(t)) if t.is_empty() => Ordering::Equal,
        (Value::Text(t), Value::Empty) if t.is_empty() => Ordering::Equal,
        (Value::Empty, Value::Bool(b)) => false.cmp(b),
        (Value::Bool(a), Value::Empty) => a.cmp(&false),
        (Value::Text(a), Value::Text(b)) => a.to_lowercase().cmp(&b.to_lowercase()),
        (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
        _ if rank(a) == 0 && rank(b) == 0 => {
            let (a, b) = (number(a).unwrap_or(0.0), number(b).unwrap_or(0.0));
            a.partial_cmp(&b).unwrap_or(Ordering::Equal)
        }
        _ => rank(a).cmp(&rank(b)),
    }
}

/// Numbers beyond all bounds are no results.
pub(super) fn finite(n: f64) -> Value {
    if n.is_finite() {
        Value::Number(n)
    } else {
        Value::Error(Fault::Number)
    }
}

fn both(op: Op, a: &Value, b: &Value) -> Value {
    let work = || -> Res<Value> {
        for value in [a, b] {
            if let Value::Error(fault) = value {
                return Err(*fault);
            }
        }
        let is = |wanted: fn(Ordering) -> bool| Value::Bool(wanted(order(a, b)));
        Ok(match op {
            Op::Join => Value::Text(text(a)? + &text(b)?),
            Op::Equal => is(Ordering::is_eq),
            Op::Unequal => is(Ordering::is_ne),
            Op::Less => is(Ordering::is_lt),
            Op::More => is(Ordering::is_gt),
            Op::AtMost => is(Ordering::is_le),
            Op::AtLeast => is(Ordering::is_ge),
            _ => {
                let (x, y) = (number(a)?, number(b)?);
                finite(match op {
                    // What is left of `0.3 - 0.1 - 0.2` is nothing.
                    Op::Add | Op::Subtract => {
                        let y = if op == Op::Add { y } else { -y };
                        let sum = x + y;
                        if sum.abs() < x.abs().max(y.abs()) * 1e-15 {
                            0.0
                        } else {
                            sum
                        }
                    }
                    Op::Multiply => x * y,
                    Op::Divide if y == 0.0 => return Err(Fault::Divide),
                    Op::Divide => x / y,
                    _ if x == 0.0 && y == 0.0 => return Err(Fault::Number),
                    _ if x == 0.0 && y < 0.0 => return Err(Fault::Divide),
                    _ => x.powf(y),
                })
            }
        })
    };
    work().unwrap_or_else(Value::Error)
}

impl Calc<'_> {
    pub fn cell(&self, sheet: usize, row: usize, column: usize) -> Value {
        let cell = self.book.sheets[sheet].cells.get(&(row, column));
        cell.map_or(Value::Empty, |c| c.value.clone())
    }

    fn sheet(&self, name: Option<&str>) -> Res<usize> {
        let Some(name) = name else {
            return Ok(self.at.0);
        };
        let mut sheets = self.book.sheets.iter();
        let found = sheets.position(|s| s.name.to_lowercase() == name.to_lowercase());
        found.ok_or(Fault::Reference)
    }

    /// The part of an area that has cells at all.
    pub fn used(&self, sheet: usize, area: Area) -> Area {
        let (rows, cols) = self.book.sheets[sheet].size();
        let end = |[from, to]: [usize; 2], size: usize| [from, to.min(size.max(from + 1) - 1)];
        Area {
            rows: end(area.rows, rows),
            cols: end(area.cols, cols),
        }
    }

    pub fn rows(&self, got: &Got) -> Res<Rows> {
        match got {
            Got::One(value) => Ok(vec![vec![value.clone()]]),
            Got::Many(rows) => Ok(rows.clone()),
            Got::Cells(sheet, area) => {
                let area = self.used(*sheet, *area);
                let [r0, r1] = area.rows;
                let [c0, c1] = area.cols;
                if (r1 - r0 + 1).saturating_mul(c1 - c0 + 1) > MOST {
                    return Err(Fault::Number);
                }
                let mut out = vec![vec![Value::Empty; c1 - c0 + 1]; r1 - r0 + 1];
                let cells = &self.book.sheets[*sheet].cells;
                for ((r, c), cell) in cells.range((r0, 0)..=(r1, usize::MAX)) {
                    if (c0..=c1).contains(c) {
                        out[r - r0][c - c0] = cell.value.clone();
                    }
                }
                Ok(out)
            }
        }
    }

    /// Goes through values without copying them. The second argument says whether they are in
    /// cells.
    pub fn each(&self, got: &Got, f: &mut dyn FnMut(&Value, bool) -> Res<()>) -> Res<()> {
        match got {
            Got::One(value) => f(value, false),
            Got::Many(rows) => rows.iter().flatten().try_for_each(|v| f(v, true)),
            Got::Cells(sheet, area) => {
                let [r0, r1] = area.rows;
                let cells = self.book.sheets[*sheet]
                    .cells
                    .range((r0, 0)..=(r1, usize::MAX));
                for ((_, c), cell) in cells {
                    if (area.cols[0]..=area.cols[1]).contains(c) {
                        f(&cell.value, true)?;
                    }
                }
                Ok(())
            }
        }
    }

    /// One value. Of an area, the one in the row or column of the formula.
    pub fn single(&self, got: &Got) -> Value {
        match got {
            Got::One(value) => value.clone(),
            Got::Many(rows) => {
                let first = rows.first().and_then(|r| r.first());
                first.cloned().unwrap_or(Value::Empty)
            }
            Got::Cells(sheet, area) => {
                let (_, row, column) = self.at;
                let place = |[from, to]: [usize; 2], own: usize| {
                    if from == to {
                        Some(from)
                    } else {
                        (from..=to).contains(&own).then_some(own)
                    }
                };
                let one_line = area.rows[0] == area.rows[1] || area.cols[0] == area.cols[1];
                match (place(area.rows, row), place(area.cols, column)) {
                    (Some(r), Some(c)) if one_line => self.cell(*sheet, r, c),
                    _ => Value::Error(Fault::Value),
                }
            }
        }
    }

    pub fn value(&self, expr: &Expr) -> Value {
        self.single(&self.get(expr))
    }

    pub fn number(&self, expr: &Expr) -> Res<f64> {
        number(&self.value(expr))
    }

    pub fn text(&self, expr: &Expr) -> Res<String> {
        text(&self.value(expr))
    }

    fn each_one(&self, expr: &Expr, f: impl Fn(&Value) -> Value) -> Got {
        let got = self.get(expr);
        if let Got::One(value) = &got {
            return Got::One(f(value));
        }
        match self.rows(&got) {
            Ok(rows) => Got::Many(rows.iter().map(|r| r.iter().map(&f).collect()).collect()),
            Err(fault) => Got::One(Value::Error(fault)),
        }
    }

    pub fn get(&self, expr: &Expr) -> Got {
        let turned = |sign: f64| {
            move |v: &Value| match number(v) {
                Ok(n) => Value::Number(sign * n),
                Err(fault) => Value::Error(fault),
            }
        };
        match expr {
            Expr::Is(value) => Got::One(value.clone()),
            Expr::Missing => Got::One(Value::Empty),
            Expr::List(rows) => Got::Many(rows.clone()),
            Expr::Cells(sheet, area) => match self.sheet(sheet.as_deref()) {
                Ok(sheet) => Got::Cells(sheet, *area),
                Err(fault) => Got::One(Value::Error(fault)),
            },
            Expr::Name(name) => match self.book.named(name, self.at.0) {
                Some(inner) => self.get(&inner),
                None => Got::One(Value::Error(Fault::Name)),
            },
            Expr::Minus(inner) => self.each_one(inner, turned(-1.0)),
            Expr::Plus(inner) => self.get(inner),
            Expr::Percent(inner) => self.each_one(inner, turned(0.01)),
            Expr::Both(op, a, b) => {
                let (a, b) = (self.get(a), self.get(b));
                let lone = |got: &Got| match got {
                    Got::Cells(sheet, area) if area.is_cell() => {
                        Some(self.cell(*sheet, area.rows[0], area.cols[0]))
                    }
                    Got::One(value) => Some(value.clone()),
                    _ => None,
                };
                if let (Some(a), Some(b)) = (lone(&a), lone(&b)) {
                    return Got::One(both(*op, &a, &b));
                }
                match (self.rows(&a), self.rows(&b)) {
                    (Ok(a), Ok(b)) => Got::Many(spread(&a, &b, |a, b| both(*op, a, b))),
                    (Err(fault), _) | (_, Err(fault)) => Got::One(Value::Error(fault)),
                }
            }
            Expr::Call(name, args) => functions::call(self, name, args)
                .unwrap_or_else(|fault| Got::One(Value::Error(fault))),
        }
    }
}

/// Pairs the values of two areas. One with a single row or column goes with every other.
pub(super) fn spread(a: &Rows, b: &Rows, f: impl Fn(&Value, &Value) -> Value) -> Rows {
    let wide = |rows: &Rows| rows.first().map_or(0, Vec::len);
    let height = a.len().max(b.len());
    let width = wide(a).max(wide(b));
    let pick = |rows: &Rows, r: usize, c: usize| -> Value {
        let r = if rows.len() == 1 { 0 } else { r };
        let c = if wide(rows) == 1 { 0 } else { c };
        rows.get(r)
            .and_then(|row| row.get(c))
            .cloned()
            .unwrap_or(Value::Empty)
    };
    let row = |r: usize| {
        (0..width)
            .map(|c| f(&pick(a, r, c), &pick(b, r, c)))
            .collect()
    };
    (0..height).map(row).collect()
}

/// Whether everything in a formula can be worked out here.
fn is_known(book: &Book, expr: &Expr, sheet: usize, depth: usize) -> bool {
    let all = |list: &[Expr]| list.iter().all(|e| is_known(book, e, sheet, depth));
    match expr {
        Expr::Is(_) | Expr::Missing | Expr::List(_) => true,
        Expr::Cells(name, _) => name.as_ref().is_none_or(|n| !n.contains('[')),
        Expr::Name(name) => {
            let inner = book.named(name, sheet);
            depth < 16 && inner.is_some_and(|e| is_known(book, &e, sheet, depth + 1))
        }
        Expr::Minus(e) | Expr::Plus(e) | Expr::Percent(e) => is_known(book, e, sheet, depth),
        Expr::Both(_, a, b) => is_known(book, a, sheet, depth) && is_known(book, b, sheet, depth),
        Expr::Call(name, args) => functions::NAMES.contains(&name.as_str()) && all(args),
    }
}

/// The areas a formula looks at.
fn areas(book: &Book, expr: &Expr, sheet: usize, depth: usize, out: &mut Vec<(usize, Area)>) {
    match expr {
        Expr::Cells(name, area) => {
            let at = name.as_ref().map_or(Some(sheet), |name| {
                let name = name.to_lowercase();
                book.sheets
                    .iter()
                    .position(|s| s.name.to_lowercase() == name)
            });
            out.extend(at.map(|at| (at, *area)));
        }
        Expr::Name(name) if depth < 16 => {
            if let Some(inner) = book.named(name, sheet) {
                areas(book, &inner, sheet, depth + 1, out);
            }
        }
        Expr::Minus(e) | Expr::Plus(e) | Expr::Percent(e) => areas(book, e, sheet, depth, out),
        Expr::Both(_, a, b) => {
            areas(book, a, sheet, depth, out);
            areas(book, b, sheet, depth, out);
        }
        // These only ask where a cell is.
        Expr::Call(name, _) if matches!(name.as_str(), "ROW" | "COLUMN" | "ROWS" | "COLUMNS") => {}
        Expr::Call(_, args) => args.iter().for_each(|e| areas(book, e, sheet, depth, out)),
        _ => {}
    }
}

impl Book {
    /// What a name stands for.
    pub(super) fn named(&self, name: &str, sheet: usize) -> Option<Expr> {
        let name = name.to_lowercase();
        let own = self.names.get(&(name.clone(), Some(sheet)));
        parse(own.or_else(|| self.names.get(&(name, None)))?)
    }

    /// Works out every formula. Those with parts that are not known here keep the value from their
    /// file. Says whether formulas lead back to themselves.
    pub fn calculate(&mut self, now: Option<Moment>) -> bool {
        let now = now.map_or(0.0, number_of);
        let mut formulas: BTreeMap<Place, Option<Expr>> = BTreeMap::new();
        for (sheet, tab) in self.sheets.iter().enumerate() {
            for ((row, column), cell) in &tab.cells {
                if let Some(code) = &cell.formula
                    && !cell.frozen
                {
                    let expr = parse(code).filter(|e| is_known(self, e, sheet, 0));
                    formulas.insert((sheet, *row, *column), expr);
                }
            }
        }
        let needs = |book: &Book, at: Place, expr: &Expr| -> Vec<Place> {
            let mut found = Vec::new();
            areas(book, expr, at.0, 0, &mut found);
            let mut out = Vec::new();
            for (sheet, area) in found {
                let [r0, r1] = area.rows;
                let near = formulas.range((sheet, r0, 0)..=(sheet, r1, usize::MAX));
                let inside =
                    near.filter(|((_, _, c), _)| (area.cols[0]..=area.cols[1]).contains(c));
                out.extend(inside.map(|(place, _)| *place));
            }
            out
        };
        // Each formula after those that it needs
        let mut state: HashMap<Place, bool> = HashMap::new();
        let mut round = false;
        let mut waiting: Vec<(Place, Vec<Place>)> = Vec::new();
        for start in formulas.keys() {
            if state.contains_key(start) {
                continue;
            }
            state.insert(*start, false);
            let first = formulas[start]
                .as_ref()
                .map_or(Vec::new(), |e| needs(self, *start, e));
            waiting.push((*start, first));
            while let Some((at, left)) = waiting.last_mut() {
                let at = *at;
                if let Some(next) = left.pop() {
                    match state.get(&next) {
                        Some(true) => {}
                        Some(false) => round = true,
                        None => {
                            state.insert(next, false);
                            let expr = formulas[&next].as_ref();
                            let more = expr.map_or(Vec::new(), |e| needs(self, next, e));
                            waiting.push((next, more));
                        }
                    }
                    continue;
                }
                waiting.pop();
                state.insert(at, true);
                let value = match &formulas[&at] {
                    Some(expr) => {
                        let calc = Calc {
                            book: self,
                            at,
                            now,
                        };
                        match calc.value(expr) {
                            Value::Empty => Value::Number(0.0),
                            value => value,
                        }
                    }
                    // What came with the file is better than nothing.
                    None => continue,
                };
                if let Some(cell) = self.sheets[at.0].cells.get_mut(&(at.1, at.2)) {
                    cell.value = value;
                }
            }
        }
        round
    }

    /// Whether a formula can be read, and only has functions and names that are known.
    pub fn knows(&self, formula: &str, sheet: usize) -> Result<(), String> {
        let expr = parse(formula).ok_or("The formula cannot be read")?;
        if is_known(self, &expr, sheet, 0) {
            return Ok(());
        }
        Err("The formula has a function or name that is not known here".into())
    }
}

pub(super) fn day_of(value: f64) -> Res<Moment> {
    moment_of(value).ok_or(Fault::Number)
}

pub(super) fn whole(value: f64) -> f64 {
    round_to(value, 9).floor()
}
