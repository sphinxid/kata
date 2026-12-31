//! The functions that formulas can use.

// Numbers of cells are compared as exactly as a spreadsheet does.
#![allow(clippy::float_cmp)]

use std::cmp::Ordering;

use super::calc::{
    Calc, Got, Res, Rows, day_of, finite, number, number_in, order, spread, text, truth, whole,
};
use super::format::{number_of_day, round_to, show};
use super::parse::Expr;
use super::{Area, Fault, Value};

pub(super) const NAMES: &[&str] = &[
    "ABS",
    "ACOS",
    "ADDRESS",
    "AND",
    "ASIN",
    "ATAN",
    "ATAN2",
    "AVERAGE",
    "AVERAGEA",
    "AVERAGEIF",
    "AVERAGEIFS",
    "CEILING",
    "CEILING.MATH",
    "CHAR",
    "CHOOSE",
    "CLEAN",
    "CODE",
    "COLUMN",
    "COLUMNS",
    "COMBIN",
    "CONCAT",
    "CONCATENATE",
    "COS",
    "COSH",
    "COUNT",
    "COUNTA",
    "COUNTBLANK",
    "COUNTIF",
    "COUNTIFS",
    "DATE",
    "DATEDIF",
    "DATEVALUE",
    "DAY",
    "DAYS",
    "DEGREES",
    "EDATE",
    "EOMONTH",
    "EVEN",
    "EXACT",
    "EXP",
    "FACT",
    "FALSE",
    "FIND",
    "FIXED",
    "FLOOR",
    "FLOOR.MATH",
    "FV",
    "GCD",
    "GEOMEAN",
    "HLOOKUP",
    "HOUR",
    "IF",
    "IFERROR",
    "IFNA",
    "IFS",
    "INDEX",
    "INT",
    "IPMT",
    "ISBLANK",
    "ISERR",
    "ISERROR",
    "ISEVEN",
    "ISLOGICAL",
    "ISNA",
    "ISNONTEXT",
    "ISNUMBER",
    "ISODD",
    "ISTEXT",
    "LARGE",
    "LCM",
    "LEFT",
    "LEN",
    "LN",
    "LOG",
    "LOG10",
    "LOOKUP",
    "LOWER",
    "MATCH",
    "MAX",
    "MAXIFS",
    "MEDIAN",
    "MID",
    "MIN",
    "MINIFS",
    "MINUTE",
    "MOD",
    "MODE",
    "MODE.SNGL",
    "MONTH",
    "MROUND",
    "N",
    "NA",
    "NETWORKDAYS",
    "NOT",
    "NOW",
    "NPER",
    "NPV",
    "ODD",
    "OR",
    "PI",
    "PMT",
    "POWER",
    "PPMT",
    "PRODUCT",
    "PROPER",
    "PV",
    "QUOTIENT",
    "RADIANS",
    "RANK",
    "RANK.EQ",
    "REPLACE",
    "REPT",
    "RIGHT",
    "ROUND",
    "ROUNDDOWN",
    "ROUNDUP",
    "ROW",
    "ROWS",
    "SEARCH",
    "SECOND",
    "SIGN",
    "SIN",
    "SINH",
    "SLN",
    "SMALL",
    "SQRT",
    "STDEV",
    "STDEV.P",
    "STDEV.S",
    "STDEVP",
    "SUBSTITUTE",
    "SUBTOTAL",
    "SUM",
    "SUMIF",
    "SUMIFS",
    "SUMPRODUCT",
    "SUMSQ",
    "SWITCH",
    "T",
    "TAN",
    "TANH",
    "TEXT",
    "TEXTJOIN",
    "TIME",
    "TIMEVALUE",
    "TODAY",
    "TRIM",
    "TRUE",
    "TRUNC",
    "UNICHAR",
    "UNICODE",
    "UPPER",
    "VALUE",
    "VAR",
    "VAR.P",
    "VAR.S",
    "VARP",
    "VLOOKUP",
    "WEEKDAY",
    "WEEKNUM",
    "WORKDAY",
    "XLOOKUP",
    "XOR",
    "YEAR",
    "YEARFRAC",
];

struct Args<'a, 'b> {
    calc: &'a Calc<'b>,
    list: &'a [Expr],
}

impl Args<'_, '_> {
    fn expr(&self, n: usize) -> Res<&Expr> {
        self.list.get(n).ok_or(Fault::Value)
    }

    fn has(&self, n: usize) -> bool {
        self.list.get(n).is_some_and(|e| *e != Expr::Missing)
    }

    fn get(&self, n: usize) -> Res<Got> {
        Ok(self.calc.get(self.expr(n)?))
    }

    fn value(&self, n: usize) -> Res<Value> {
        Ok(self.calc.value(self.expr(n)?))
    }

    fn number(&self, n: usize) -> Res<f64> {
        self.calc.number(self.expr(n)?)
    }

    fn number_or(&self, n: usize, other: f64) -> Res<f64> {
        if self.has(n) {
            self.number(n)
        } else {
            Ok(other)
        }
    }

    fn text(&self, n: usize) -> Res<String> {
        self.calc.text(self.expr(n)?)
    }

    fn truth_or(&self, n: usize, other: bool) -> Res<bool> {
        if self.has(n) {
            truth(&self.value(n)?)
        } else {
            Ok(other)
        }
    }

    fn rows(&self, n: usize) -> Res<Rows> {
        self.calc.rows(&self.get(n)?)
    }

    /// The numbers of all arguments from one on. Texts in cells do not count.
    fn numbers(&self, from: usize) -> Res<Vec<f64>> {
        let mut out = Vec::new();
        for expr in self.list.iter().skip(from) {
            self.calc
                .each(&self.calc.get(expr), &mut |value, in_cells| {
                    match value {
                        Value::Error(fault) => return Err(*fault),
                        Value::Number(n) => out.push(*n),
                        _ if in_cells => {}
                        other => out.push(number(other)?),
                    }
                    Ok(())
                })?;
        }
        Ok(out)
    }

    /// The truth values of all arguments.
    fn truths(&self) -> Res<Vec<bool>> {
        let mut out = Vec::new();
        for expr in self.list {
            self.calc
                .each(&self.calc.get(expr), &mut |value, in_cells| {
                    match value {
                        Value::Error(fault) => return Err(*fault),
                        Value::Empty | Value::Text(_) if in_cells => {}
                        other => out.push(truth(other)?),
                    }
                    Ok(())
                })?;
        }
        if out.is_empty() {
            Err(Fault::Value)
        } else {
            Ok(out)
        }
    }

    /// Which cells of some areas fit the conditions that follow them, as `(area, condition)` pairs.
    fn fitting(&self, from: usize) -> Res<(Vec<Vec<bool>>, usize)> {
        let mut fits: Vec<Vec<bool>> = Vec::new();
        let mut n = from;
        while n + 1 < self.list.len() {
            let test = Test::new(&self.value(n + 1)?);
            let rows = self.full_rows(n)?;
            for (r, row) in rows.iter().enumerate() {
                if n == from {
                    fits.push(row.iter().map(|v| test.fits(v)).collect());
                    continue;
                }
                for (c, value) in row.iter().enumerate() {
                    let place = fits.get_mut(r).and_then(|f| f.get_mut(c));
                    *place.ok_or(Fault::Value)? &= test.fits(value);
                }
            }
            n += 2;
        }
        Ok((fits, n))
    }

    /// The cells of an area, even empty ones at its end, but not those of a whole column.
    fn full_rows(&self, n: usize) -> Res<Rows> {
        let got = self.get(n)?;
        let mut rows = self.calc.rows(&got)?;
        if let Got::Cells(_, area) = got {
            let high = (area.rows[1] - area.rows[0] + 1)
                .min(10_000)
                .max(rows.len());
            let wide = (area.cols[1] - area.cols[0] + 1).min(256);
            for row in &mut rows {
                let wide = wide.max(row.len());
                row.resize(wide, Value::Empty);
            }
            let wide = rows.first().map_or(1, Vec::len);
            rows.resize(high, vec![Value::Empty; wide]);
        }
        Ok(rows)
    }

    /// The numbers of the area at `n` where a condition is met.
    fn chosen(&self, n: usize, fits: &[Vec<bool>]) -> Res<Vec<f64>> {
        let mut out = Vec::new();
        // The area is as large as that of the conditions, wherever it ends.
        let area = match self.get(n)? {
            Got::Cells(sheet, area) => {
                let wide = fits.first().map_or(1, Vec::len);
                let [r, c] = [area.rows[0], area.cols[0]];
                let end = [r + fits.len().max(1) - 1, c + wide.max(1) - 1];
                Got::Cells(
                    sheet,
                    Area {
                        rows: [r, end[0]],
                        cols: [c, end[1]],
                    },
                )
            }
            other => other,
        };
        for (values, fits) in self.calc.rows(&area)?.iter().zip(fits) {
            for (value, fits) in values.iter().zip(fits) {
                match value {
                    Value::Number(n) if *fits => out.push(*n),
                    Value::Error(fault) if *fits => return Err(*fault),
                    _ => {}
                }
            }
        }
        Ok(out)
    }
}

/// A condition such as `">5"`, `"<>done"` or `"A*"`.
struct Test {
    sign: &'static str,
    to: Value,
}

impl Test {
    fn new(value: &Value) -> Self {
        let Value::Text(text) = value else {
            return Self {
                sign: "=",
                to: value.clone(),
            };
        };
        let signs = ["<>", "<=", ">=", "=", "<", ">"];
        let sign = signs.into_iter().find(|s| text.starts_with(s));
        let rest = &text[sign.map_or(0, str::len)..];
        let to = match number_in(rest) {
            Some(n) => Value::Number(n),
            None if rest.eq_ignore_ascii_case("true") => Value::Bool(true),
            None if rest.eq_ignore_ascii_case("false") => Value::Bool(false),
            None => Value::Text(rest.to_string()),
        };
        Self {
            sign: sign.unwrap_or("="),
            to,
        }
    }

    fn fits(&self, value: &Value) -> bool {
        let same = || match (&self.to, value) {
            (Value::Text(wanted), Value::Empty) => wanted.is_empty(),
            (Value::Text(wanted), Value::Text(text)) => matches(wanted, text),
            (Value::Number(n), Value::Text(text)) => number_in(text) == Some(*n),
            (Value::Empty, Value::Number(n)) => *n == 0.0,
            (Value::Number(_), Value::Number(_)) | (Value::Bool(_), Value::Bool(_)) => {
                order(value, &self.to).is_eq()
            }
            _ => false,
        };
        let alike = matches!(
            (&self.to, value),
            (Value::Number(_), Value::Number(_)) | (Value::Text(_), Value::Text(_))
        );
        let than = || order(value, &self.to);
        match self.sign {
            "=" => same(),
            "<>" => !same(),
            "<" => alike && than().is_lt(),
            ">" => alike && than().is_gt(),
            "<=" => alike && than().is_le(),
            _ => alike && than().is_ge(),
        }
    }
}

/// `*` stands for any letters and `?` for one; `~` before them takes that away.
fn matches(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.to_lowercase().chars().collect();
    let text: Vec<char> = text.to_lowercase().chars().collect();
    let (mut p, mut t) = (0, 0);
    let mut back = None;
    loop {
        let own = match pattern.get(p) {
            Some('*') => {
                back = Some((p + 1, t));
                p += 1;
                continue;
            }
            Some('~') if matches!(pattern.get(p + 1), Some('*' | '?' | '~')) => {
                Some((pattern[p + 1], false, 2))
            }
            Some('?') => Some(('?', true, 1)),
            Some(c) => Some((*c, false, 1)),
            None => None,
        };
        match (own, text.get(t)) {
            (Some((c, any, step)), Some(have)) if any || c == *have => (p, t) = (p + step, t + 1),
            (None, None) => return true,
            _ => {
                let Some((from, at)) = back.filter(|(_, at)| *at < text.len()) else {
                    return false;
                };
                (p, t) = (from, at + 1);
                back = Some((from, at + 1));
            }
        }
    }
}

fn mean(values: &[f64]) -> Res<f64> {
    if values.is_empty() {
        return Err(Fault::Divide);
    }
    Ok(values.iter().sum::<f64>() / values.len() as f64)
}

/// The mean square of the distances to the mean. `all`: the values are not just a sample.
fn variance(values: &[f64], all: bool) -> Res<f64> {
    let count = values.len() as f64 - if all { 0.0 } else { 1.0 };
    if count <= 0.0 {
        return Err(Fault::Divide);
    }
    let middle = mean(values)?;
    Ok(values.iter().map(|v| (v - middle).powi(2)).sum::<f64>() / count)
}

fn sorted(mut values: Vec<f64>) -> Vec<f64> {
    values.sort_by(f64::total_cmp);
    values
}

fn gcd(a: f64, b: f64) -> f64 {
    let (mut a, mut b) = (a, b);
    while b > 0.0 {
        (a, b) = (b, a % b);
    }
    a
}

/// Which value in a line is the one looked for. `near` is 0 for the same value, 1 for the largest
/// that is not above it and -1 for the smallest that is not below it.
fn find(line: &[Value], wanted: &Value, near: i32) -> Res<usize> {
    if let Value::Error(fault) = wanted {
        return Err(*fault);
    }
    let kind = |v: &Value| match v {
        Value::Number(_) => 1,
        Value::Text(_) => 2,
        Value::Bool(_) => 3,
        _ => 0,
    };
    let wanted = if *wanted == Value::Empty {
        &Value::Number(0.0)
    } else {
        wanted
    };
    if near == 0 {
        let same = |v: &Value| match (wanted, v) {
            (Value::Text(pattern), Value::Text(text)) => matches(pattern, text),
            _ => kind(wanted) == kind(v) && order(wanted, v).is_eq(),
        };
        return line.iter().position(same).ok_or(Fault::Missing);
    }
    let mut found = None;
    for (n, value) in line.iter().enumerate() {
        if kind(value) != kind(wanted) {
            continue;
        }
        let side = order(value, wanted);
        let past = if near > 0 {
            Ordering::Greater
        } else {
            Ordering::Less
        };
        if side == past {
            break;
        }
        found = Some(n);
    }
    found.ok_or(Fault::Missing)
}

fn turned(rows: &Rows) -> Rows {
    let wide = rows.first().map_or(0, Vec::len);
    let column = |c: usize| rows.iter().map(|r| r[c].clone()).collect();
    (0..wide).map(column).collect()
}

/// The capital of a letter. Those that would become two letters stay.
fn upper(c: char) -> char {
    let mut capitals = c.to_uppercase();
    match (capitals.next(), capitals.next()) {
        (Some(one), None) => one,
        _ => c,
    }
}

/// Every value on its own, in one line.
fn line(rows: Rows) -> Vec<Value> {
    rows.into_iter().flatten().collect()
}

/// Payment for each period of a loan.
fn payment(rate: f64, periods: f64, now: f64, later: f64, early: bool) -> Res<f64> {
    if periods == 0.0 {
        return Err(Fault::Number);
    }
    if rate == 0.0 {
        return Ok(-(now + later) / periods);
    }
    let grown = (1.0 + rate).powf(periods);
    let start = if early { 1.0 + rate } else { 1.0 };
    Ok(-(now * grown + later) * rate / (start * (grown - 1.0)))
}

fn future(rate: f64, periods: f64, paid: f64, now: f64, early: bool) -> f64 {
    if rate == 0.0 {
        return -(now + paid * periods);
    }
    let grown = (1.0 + rate).powf(periods);
    let start = if early { 1.0 + rate } else { 1.0 };
    -(now * grown + paid * start * (grown - 1.0) / rate)
}

fn is_free_day(day: f64) -> bool {
    // Day 1 was a Sunday in the eyes of spreadsheets.
    matches!(day.rem_euclid(7.0) as i64, 0 | 1)
}

pub(super) fn call(calc: &Calc<'_>, name: &str, list: &[Expr]) -> Res<Got> {
    let a = Args { calc, list };
    let done = |v: Value| Ok(Got::One(v));
    let num = |n: f64| Ok(Got::One(finite(n)));
    let yes = |on: bool| Ok(Got::One(Value::Bool(on)));
    let words = |t: String| Ok(Got::One(Value::Text(t)));
    let ratio = |f: fn(f64) -> f64| -> Res<Got> {
        let got = a.get(0)?;
        let one = |v: &Value| number(v).map_or_else(Value::Error, |n| finite(f(n)));
        match &got {
            Got::Many(rows) => {
                let rows = rows.iter().map(|r| r.iter().map(one).collect());
                Ok(Got::Many(rows.collect()))
            }
            other => Ok(Got::One(one(&calc.single(other)))),
        }
    };
    let date = |n: usize| day_of(a.number(n)?);
    match name {
        // ---------------------------------------------------------------- sums and statistics
        "SUM" => num(a.numbers(0)?.iter().sum()),
        "SUMSQ" => num(a.numbers(0)?.iter().map(|n| n * n).sum()),
        "PRODUCT" => {
            let all = a.numbers(0)?;
            num(if all.is_empty() {
                0.0
            } else {
                all.iter().product()
            })
        }
        "AVERAGE" => num(mean(&a.numbers(0)?)?),
        "AVERAGEA" => {
            let mut all = Vec::new();
            for expr in list {
                calc.each(&calc.get(expr), &mut |v, _| {
                    match v {
                        Value::Empty => {}
                        Value::Text(_) => all.push(0.0),
                        other => all.push(number(other)?),
                    }
                    Ok(())
                })?;
            }
            num(mean(&all)?)
        }
        "GEOMEAN" => {
            let all = a.numbers(0)?;
            if all.iter().any(|n| *n <= 0.0) {
                return Err(Fault::Number);
            }
            let logs: Vec<f64> = all.iter().map(|n| n.ln()).collect();
            num(mean(&logs)?.exp())
        }
        "MIN" | "MAX" => {
            let all = a.numbers(0)?.into_iter();
            let best = if name == "MIN" {
                all.reduce(f64::min)
            } else {
                all.reduce(f64::max)
            };
            num(best.unwrap_or(0.0))
        }
        "COUNT" | "COUNTA" | "COUNTBLANK" => {
            let mut count = 0_usize;
            let mut room = 0_usize;
            for expr in list {
                let got = calc.get(expr);
                if let Got::Cells(_, area) = &got {
                    room += area.size();
                }
                calc.each(&got, &mut |v, in_cells| {
                    count += usize::from(match (name, v) {
                        ("COUNT", Value::Number(_)) => true,
                        ("COUNT", Value::Text(t)) => !in_cells && number_in(t).is_some(),
                        ("COUNT", Value::Bool(_)) => !in_cells,
                        ("COUNTA", v) => *v != Value::Empty,
                        ("COUNT", _) | (_, Value::Empty) => false,
                        (_, Value::Text(t)) => !t.is_empty(),
                        _ => true,
                    });
                    Ok(())
                })?;
            }
            num(if name == "COUNTBLANK" {
                room.saturating_sub(count)
            } else {
                count
            } as f64)
        }
        "MEDIAN" => {
            let all = sorted(a.numbers(0)?);
            let half = all.len() / 2;
            match all.len() {
                0 => Err(Fault::Number),
                n if n % 2 == 1 => num(all[half]),
                _ => num(f64::midpoint(all[half - 1], all[half])),
            }
        }
        "MODE" | "MODE.SNGL" => {
            let all = a.numbers(0)?;
            let mut best = (1, None);
            let ordered = sorted(all.clone());
            for n in &all {
                let count =
                    ordered.partition_point(|x| x <= n) - ordered.partition_point(|x| x < n);
                if count > best.0 {
                    best = (count, Some(*n));
                }
            }
            num(best.1.ok_or(Fault::Missing)?)
        }
        "STDEV" | "STDEV.S" => num(variance(&a.numbers(0)?, false)?.sqrt()),
        "STDEVP" | "STDEV.P" => num(variance(&a.numbers(0)?, true)?.sqrt()),
        "VAR" | "VAR.S" => num(variance(&a.numbers(0)?, false)?),
        "VARP" | "VAR.P" => num(variance(&a.numbers(0)?, true)?),
        "LARGE" | "SMALL" => {
            let first = Args {
                calc,
                list: &list[..list.len().min(1)],
            };
            let mut all = sorted(first.numbers(0)?);
            if name == "LARGE" {
                all.reverse();
            }
            let at = whole(a.number(1)?);
            if at < 1.0 || at > all.len() as f64 {
                return Err(Fault::Number);
            }
            num(all[at as usize - 1])
        }
        "RANK" | "RANK.EQ" => {
            let wanted = a.number(0)?;
            let second = Args {
                calc,
                list: list.get(1..2).unwrap_or(&[]),
            };
            let all = second.numbers(0)?;
            let up = a.number_or(2, 0.0)? != 0.0;
            if !all.contains(&wanted) {
                return Err(Fault::Missing);
            }
            let before = all
                .iter()
                .filter(|n| if up { **n < wanted } else { **n > wanted });
            num(before.count() as f64 + 1.0)
        }
        "SUBTOTAL" => {
            let kind = a.number(0)? as i32 % 100;
            let names = [
                "AVERAGE", "COUNT", "COUNTA", "MAX", "MIN", "PRODUCT", "STDEV", "STDEVP", "SUM",
                "VAR", "VARP",
            ];
            let at = usize::try_from(kind - 1).ok();
            let name = at.and_then(|n| names.get(n)).ok_or(Fault::Value)?;
            call(calc, name, &list[1..])
        }
        "SUMPRODUCT" => {
            let mut all = a.rows(0)?;
            for n in 1..list.len() {
                let next = a.rows(n)?;
                all = spread(&all, &next, |a, b| match (a, b) {
                    (Value::Error(f), _) | (_, Value::Error(f)) => Value::Error(*f),
                    (Value::Number(a), Value::Number(b)) => Value::Number(a * b),
                    _ => Value::Number(0.0),
                });
            }
            let mut sum = 0.0;
            for value in all.iter().flatten() {
                match value {
                    Value::Number(n) => sum += n,
                    Value::Error(fault) => return Err(*fault),
                    _ => {}
                }
            }
            num(sum)
        }
        "SUMIF" | "AVERAGEIF" | "COUNTIF" => {
            let first = Args {
                calc,
                list: &list[..list.len().min(2)],
            };
            let (fits, _) = first.fitting(0)?;
            if name == "COUNTIF" {
                return num(fits.iter().flatten().filter(|f| **f).count() as f64);
            }
            let values = a.chosen(if a.has(2) { 2 } else { 0 }, &fits)?;
            num(if name == "SUMIF" {
                values.iter().sum()
            } else {
                mean(&values)?
            })
        }
        "COUNTIFS" => {
            let (fits, _) = a.fitting(0)?;
            num(fits.iter().flatten().filter(|f| **f).count() as f64)
        }
        "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS" => {
            let (fits, _) = a.fitting(1)?;
            let values = a.chosen(0, &fits)?;
            num(match name {
                "SUMIFS" => values.iter().sum(),
                "AVERAGEIFS" => mean(&values)?,
                "MAXIFS" => values.into_iter().reduce(f64::max).unwrap_or(0.0),
                _ => values.into_iter().reduce(f64::min).unwrap_or(0.0),
            })
        }
        // ------------------------------------------------------------------------- numbers
        "ABS" => ratio(f64::abs),
        "INT" => ratio(whole),
        "SIGN" => ratio(|n| if n == 0.0 { 0.0 } else { n.signum() }),
        "SQRT" => ratio(f64::sqrt),
        "EXP" => ratio(f64::exp),
        "LN" => ratio(f64::ln),
        "LOG10" => ratio(f64::log10),
        "SIN" => ratio(f64::sin),
        "COS" => ratio(f64::cos),
        "TAN" => ratio(f64::tan),
        "ASIN" => ratio(f64::asin),
        "ACOS" => ratio(f64::acos),
        "ATAN" => ratio(f64::atan),
        "SINH" => ratio(f64::sinh),
        "COSH" => ratio(f64::cosh),
        "TANH" => ratio(f64::tanh),
        "DEGREES" => ratio(f64::to_degrees),
        "RADIANS" => ratio(f64::to_radians),
        "ATAN2" => {
            let (x, y) = (a.number(0)?, a.number(1)?);
            if x == 0.0 && y == 0.0 {
                return Err(Fault::Divide);
            }
            num(y.atan2(x))
        }
        "PI" => num(std::f64::consts::PI),
        "LOG" => {
            let base = a.number_or(1, 10.0)?;
            let value = a.number(0)?;
            // The logarithms of exact powers are whole.
            num(round_to(value.ln() / base.ln(), 14))
        }
        "POWER" => num(a.number(0)?.powf(a.number(1)?)),
        "MOD" => {
            let (n, by) = (a.number(0)?, a.number(1)?);
            if by == 0.0 {
                return Err(Fault::Divide);
            }
            num(round_to(n - by * (n / by).floor(), 12))
        }
        "QUOTIENT" => {
            let by = a.number(1)?;
            if by == 0.0 {
                return Err(Fault::Divide);
            }
            num((a.number(0)? / by).trunc())
        }
        "ROUND" | "ROUNDUP" | "ROUNDDOWN" | "TRUNC" => {
            let value = a.number(0)?;
            let places = a.number_or(1, 0.0)?.clamp(-300.0, 300.0) as i32;
            if name == "ROUND" {
                return num(round_to(value, places));
            }
            let scale = 10_f64.powi(places);
            let scaled = round_to(value.abs() * scale, 9);
            let cut = if name == "ROUNDUP" {
                scaled.ceil()
            } else {
                scaled.floor()
            };
            num(round_to((cut / scale).copysign(value), places))
        }
        "CEILING" | "FLOOR" | "CEILING.MATH" | "FLOOR.MATH" | "MROUND" => {
            let value = a.number(0)?;
            let step = a.number_or(1, 1.0)?.abs();
            if step == 0.0 {
                return num(0.0);
            }
            let steps = round_to(value / step, 9);
            let steps = match name {
                "MROUND" => round_to(steps, 0),
                "CEILING" | "CEILING.MATH" => steps.ceil(),
                _ => steps.floor(),
            };
            num(round_to(steps * step, 12))
        }
        "EVEN" | "ODD" => {
            let value = a.number(0)?;
            let size = value.abs().ceil();
            let odd = name == "ODD";
            let wrong = (size % 2.0 == 1.0) != odd;
            let size = if wrong { size + 1.0 } else { size };
            num(if value < 0.0 { -size } else { size })
        }
        "FACT" => {
            let n = whole(a.number(0)?);
            if !(0.0..=170.0).contains(&n) {
                return Err(Fault::Number);
            }
            num((1..=n as u32).map(f64::from).product())
        }
        "COMBIN" => {
            let (n, k) = (whole(a.number(0)?), whole(a.number(1)?));
            if k < 0.0 || n < k || n > 1e6 {
                return Err(Fault::Number);
            }
            let k = k.min(n - k) as u32;
            num((1..=k)
                .fold(1.0, |all, i| all * (n - f64::from(k - i)) / f64::from(i))
                .round())
        }
        "GCD" | "LCM" => {
            let all: Vec<f64> = a.numbers(0)?.into_iter().map(whole).collect();
            if all.is_empty() || all.iter().any(|n| *n < 0.0 || *n > 9e15) {
                return Err(Fault::Number);
            }
            num(if name == "GCD" {
                all.into_iter().fold(0.0, gcd)
            } else {
                all.into_iter()
                    .fold(1.0, |a, b| if b == 0.0 { 0.0 } else { a / gcd(a, b) * b })
            })
        }
        // ----------------------------------------------------------------------- decisions
        "TRUE" => yes(true),
        "FALSE" => yes(false),
        "IF" => {
            if truth(&a.value(0)?)? {
                a.get(1)
            } else if list.len() > 2 {
                a.get(2)
            } else {
                yes(false)
            }
        }
        "IFS" => {
            for n in (0..list.len()).step_by(2) {
                if truth(&a.value(n)?)? {
                    return a.get(n + 1);
                }
            }
            Err(Fault::Missing)
        }
        "SWITCH" => {
            let wanted = a.value(0)?;
            let mut n = 1;
            while n + 1 < list.len() {
                if order(&wanted, &a.value(n)?).is_eq() {
                    return a.get(n + 1);
                }
                n += 2;
            }
            if n < list.len() {
                a.get(n)
            } else {
                Err(Fault::Missing)
            }
        }
        "CHOOSE" => {
            let at = whole(a.number(0)?);
            if at < 1.0 || at >= list.len() as f64 {
                return Err(Fault::Value);
            }
            a.get(at as usize)
        }
        "AND" => yes(a.truths()?.iter().all(|t| *t)),
        "OR" => yes(a.truths()?.iter().any(|t| *t)),
        "XOR" => yes(a.truths()?.iter().filter(|t| **t).count() % 2 == 1),
        "NOT" => yes(!truth(&a.value(0)?)?),
        "IFERROR" | "IFNA" => {
            let got = a.get(0)?;
            match calc.single(&got) {
                Value::Error(fault) if name == "IFERROR" || fault == Fault::Missing => a.get(1),
                _ => Ok(got),
            }
        }
        "NA" => Err(Fault::Missing),
        "ISBLANK" => yes(a.value(0)? == Value::Empty),
        "ISNUMBER" => yes(matches!(a.value(0)?, Value::Number(_))),
        "ISTEXT" => yes(matches!(a.value(0)?, Value::Text(_))),
        "ISNONTEXT" => yes(!matches!(a.value(0)?, Value::Text(_))),
        "ISLOGICAL" => yes(matches!(a.value(0)?, Value::Bool(_))),
        "ISERROR" => yes(matches!(a.value(0)?, Value::Error(_))),
        "ISERR" => yes(matches!(a.value(0)?, Value::Error(f) if f != Fault::Missing)),
        "ISNA" => yes(a.value(0)? == Value::Error(Fault::Missing)),
        "ISEVEN" => yes(a.number(0)?.trunc() % 2.0 == 0.0),
        "ISODD" => yes(a.number(0)?.trunc() % 2.0 != 0.0),
        "N" => match a.value(0)? {
            Value::Text(_) | Value::Empty => num(0.0),
            other => num(number(&other)?),
        },
        // ------------------------------------------------------------------------- looking up
        "ROW" | "COLUMN" => {
            let (_, row, column) = calc.at;
            let (row, column) = match list.first() {
                None => (row, column),
                Some(_) => match a.get(0)? {
                    Got::Cells(_, area) => (area.rows[0], area.cols[0]),
                    _ => return Err(Fault::Value),
                },
            };
            num(if name == "ROW" { row } else { column } as f64 + 1.0)
        }
        "ROWS" | "COLUMNS" => {
            let (rows, cols) = match a.get(0)? {
                Got::Cells(_, area) => (
                    area.rows[1] - area.rows[0] + 1,
                    area.cols[1] - area.cols[0] + 1,
                ),
                other => {
                    let rows = calc.rows(&other)?;
                    (rows.len(), rows.first().map_or(0, Vec::len))
                }
            };
            num(if name == "ROWS" { rows } else { cols } as f64)
        }
        "ADDRESS" => {
            let (row, column) = (whole(a.number(0)?), whole(a.number(1)?));
            if !(1.0..=1_048_576.0).contains(&row) || !(1.0..=16_384.0).contains(&column) {
                return Err(Fault::Value);
            }
            let kind = a.number_or(2, 1.0)? as i32;
            let mark = |on: bool| if on { "$" } else { "" };
            words(format!(
                "{}{}{}{row}",
                mark(matches!(kind, 1 | 3)),
                crate::graphic::chart::column_name(column as usize - 1),
                mark(matches!(kind, 1 | 2))
            ))
        }
        "INDEX" => {
            let (mut row, mut column) = (a.number_or(1, 0.0)?, a.number_or(2, 0.0)?);
            let got = a.get(0)?;
            let size = match &got {
                Got::Cells(_, area) => [
                    area.rows[1] - area.rows[0] + 1,
                    area.cols[1] - area.cols[0] + 1,
                ],
                other => {
                    let rows = calc.rows(other)?;
                    [rows.len(), rows.first().map_or(0, Vec::len)]
                }
            };
            // In a single row, the only number counts the columns.
            if list.len() == 2 && size[0] == 1 {
                (row, column) = (1.0, row);
            }
            if row < 0.0 || column < 0.0 {
                return Err(Fault::Value);
            }
            let (row, column) = (row as usize, column as usize);
            if row > size[0] || column > size[1] {
                return Err(Fault::Reference);
            }
            let part = |at: usize, size: usize| {
                if at == 0 {
                    [0, size - 1]
                } else {
                    [at - 1, at - 1]
                }
            };
            let (rows, cols) = (part(row, size[0]), part(column, size[1]));
            Ok(match got {
                Got::Cells(sheet, area) => Got::Cells(
                    sheet,
                    Area {
                        rows: rows.map(|r| r + area.rows[0]),
                        cols: cols.map(|c| c + area.cols[0]),
                    },
                ),
                other => {
                    let all = calc.rows(&other)?;
                    let lines = all[rows[0]..=rows[1]].iter();
                    Got::Many(lines.map(|r| r[cols[0]..=cols[1]].to_vec()).collect())
                }
            })
        }
        "MATCH" => {
            let near = a.number_or(2, 1.0)?;
            let near = if near == 0.0 { 0 } else { near.signum() as i32 };
            num(find(&line(a.rows(1)?), &a.value(0)?, near)? as f64 + 1.0)
        }
        "VLOOKUP" | "HLOOKUP" => {
            let near = i32::from(a.truth_or(3, true)?);
            let table = a.rows(1)?;
            let table = if name == "VLOOKUP" {
                table
            } else {
                turned(&table)
            };
            let at = whole(a.number(2)?);
            if at < 1.0 {
                return Err(Fault::Value);
            }
            let keys: Vec<Value> = table.iter().map(|r| r[0].clone()).collect();
            let row = find(&keys, &a.value(0)?, near)?;
            done(
                table[row]
                    .get(at as usize - 1)
                    .cloned()
                    .ok_or(Fault::Reference)?,
            )
        }
        "LOOKUP" => {
            let keys = line(a.rows(1)?);
            let row = find(&keys, &a.value(0)?, 1)?;
            let values = if a.has(2) { line(a.rows(2)?) } else { keys };
            done(values.get(row).cloned().ok_or(Fault::Missing)?)
        }
        "XLOOKUP" => {
            let keys = line(a.rows(1)?);
            let near = a.number_or(4, 0.0)?;
            let wanted = a.value(0)?;
            let mut found = find(&keys, &wanted, 0);
            if found.is_err() && near != 0.0 && near.abs() == 1.0 {
                // The next smaller or larger one, in any order
                let side = if near < 0.0 {
                    Ordering::Less
                } else {
                    Ordering::Greater
                };
                let near = keys
                    .iter()
                    .enumerate()
                    .filter(|(_, k)| order(k, &wanted) == side);
                let best = near.reduce(|a, b| if order(a.1, b.1) == side { a } else { b });
                found = best.map(|(n, _)| n).ok_or(Fault::Missing);
            }
            match found {
                Ok(at) => {
                    let rows = a.rows(2)?;
                    let rows = if rows.len() == 1 && keys.len() > 1 {
                        turned(&rows)
                    } else {
                        rows
                    };
                    Ok(Got::Many(vec![rows.get(at).cloned().ok_or(Fault::Value)?]))
                }
                Err(_) if a.has(3) => a.get(3),
                Err(fault) => Err(fault),
            }
        }
        // --------------------------------------------------------------------------- texts
        "CONCATENATE" | "CONCAT" => {
            let mut out = String::new();
            for expr in list {
                calc.each(&calc.get(expr), &mut |v, _| {
                    out.push_str(&text(v)?);
                    Ok(())
                })?;
            }
            words(out)
        }
        "TEXTJOIN" => {
            let between = a.text(0)?;
            let skip = a.truth_or(1, true)?;
            let mut parts = Vec::new();
            for n in 2..list.len() {
                for value in line(a.rows(n)?) {
                    let part = text(&value)?;
                    if !skip || !part.is_empty() {
                        parts.push(part);
                    }
                }
            }
            words(parts.join(&between))
        }
        "LEFT" | "RIGHT" => {
            let whole_text = a.text(0)?;
            let count = a.number_or(1, 1.0)?;
            if count < 0.0 {
                return Err(Fault::Value);
            }
            let all = whole_text.chars().count();
            let count = (count as usize).min(all);
            let skip = if name == "LEFT" { 0 } else { all - count };
            words(whole_text.chars().skip(skip).take(count).collect())
        }
        "MID" => {
            let (from, count) = (a.number(1)?, a.number(2)?);
            if from < 1.0 || count < 0.0 {
                return Err(Fault::Value);
            }
            let all = a.text(0)?;
            words(
                all.chars()
                    .skip(from as usize - 1)
                    .take(count as usize)
                    .collect(),
            )
        }
        "LEN" => num(a.text(0)?.chars().count() as f64),
        "LOWER" => words(a.text(0)?.to_lowercase()),
        "UPPER" => words(a.text(0)?.chars().map(upper).collect()),
        "PROPER" => {
            let mut inside = false;
            let mut out = String::new();
            for c in a.text(0)?.chars() {
                if inside {
                    out.extend(c.to_lowercase());
                } else {
                    out.extend(c.to_uppercase());
                }
                inside = c.is_alphabetic();
            }
            words(out)
        }
        "TRIM" => {
            let all = a.text(0)?;
            let parts: Vec<&str> = all.split(' ').filter(|p| !p.is_empty()).collect();
            words(parts.join(" "))
        }
        "CLEAN" => words(a.text(0)?.chars().filter(|c| *c >= ' ').collect()),
        "T" => match a.value(0)? {
            Value::Text(t) => words(t),
            Value::Error(fault) => Err(fault),
            _ => words(String::new()),
        },
        "SUBSTITUTE" => {
            let (all, old, new) = (a.text(0)?, a.text(1)?, a.text(2)?);
            if old.is_empty() {
                return words(all);
            }
            if !a.has(3) {
                return words(all.replace(&old, &new));
            }
            let nth = a.number(3)?;
            if nth < 1.0 {
                return Err(Fault::Value);
            }
            words(match all.match_indices(&old).nth(nth as usize - 1) {
                Some((at, _)) => format!("{}{new}{}", &all[..at], &all[at + old.len()..]),
                None => all.clone(),
            })
        }
        "REPLACE" => {
            let all: Vec<char> = a.text(0)?.chars().collect();
            let (from, count) = (a.number(1)?, a.number(2)?);
            if from < 1.0 || count < 0.0 {
                return Err(Fault::Value);
            }
            let from = (from as usize - 1).min(all.len());
            let to = from.saturating_add(count as usize).min(all.len());
            let new = a.text(3)?;
            words(
                all[..from]
                    .iter()
                    .chain(&new.chars().collect::<Vec<_>>())
                    .chain(&all[to..])
                    .collect(),
            )
        }
        "FIND" | "SEARCH" => {
            let (mut wanted, mut all) = (a.text(0)?, a.text(1)?);
            if name == "SEARCH" {
                (wanted, all) = (wanted.to_lowercase(), all.to_lowercase());
            }
            let from = a.number_or(2, 1.0)?;
            let all: Vec<char> = all.chars().collect();
            if from < 1.0 || from as usize > all.len() + 1 {
                return Err(Fault::Value);
            }
            let from = from as usize - 1;
            let wild = name == "SEARCH" && wanted.contains(['*', '?', '~']);
            let found = (from..=all.len()).find(|n| {
                let rest: String = all[*n..].iter().collect();
                if wild {
                    matches(&format!("{wanted}*"), &rest)
                } else {
                    rest.starts_with(&wanted)
                }
            });
            num(found.ok_or(Fault::Value)? as f64 + 1.0)
        }
        "REPT" => {
            let (part, count) = (a.text(0)?, a.number(1)?);
            if count < 0.0 || part.len() as f64 * count > 32_767.0 {
                return Err(Fault::Value);
            }
            words(part.repeat(count as usize))
        }
        "EXACT" => yes(a.text(0)? == a.text(1)?),
        "TEXT" => {
            let value = match a.value(0)? {
                Value::Text(t) => number_in(&t).map_or(Value::Text(t), Value::Number),
                Value::Empty => Value::Number(0.0),
                other => other,
            };
            if let Value::Error(fault) = value {
                return Err(fault);
            }
            words(show(&value, &a.text(1)?).text)
        }
        "FIXED" => {
            let places = a.number_or(1, 2.0)?.clamp(-127.0, 127.0) as i32;
            let value = round_to(a.number(0)?, places);
            let whole = if a.truth_or(2, false)? { "0" } else { "#,##0" };
            let code = if places > 0 {
                format!("{whole}.{}", "0".repeat(places as usize))
            } else {
                whole.to_string()
            };
            words(show(&Value::Number(value), &code).text)
        }
        "VALUE" | "DATEVALUE" | "TIMEVALUE" => {
            let value = a.number(0)?;
            num(match name {
                "DATEVALUE" => value.floor(),
                "TIMEVALUE" => value.fract(),
                _ => value,
            })
        }
        "CHAR" | "UNICHAR" => {
            let code = a.number(0)?;
            let found = char::from_u32(code as u32).filter(|_| code >= 1.0);
            words(found.ok_or(Fault::Value)?.to_string())
        }
        "CODE" | "UNICODE" => {
            let first = a.text(0)?.chars().next().ok_or(Fault::Value)?;
            num(f64::from(u32::from(first)))
        }
        // ------------------------------------------------------------------- days and times
        "TODAY" => num(calc.now.floor()),
        "NOW" => num(calc.now),
        "DATE" => {
            let year = whole(a.number(0)?);
            let year = if (0.0..1900.0).contains(&year) {
                year + 1900.0
            } else {
                year
            };
            let (month, day) = (whole(a.number(1)?), whole(a.number(2)?));
            if !(1900.0..10_000.0).contains(&year) || month.abs() > 1e6 || day.abs() > 1e7 {
                return Err(Fault::Number);
            }
            let out = number_of_day(year as i32, month as i64, day as i64);
            if out < 0.0 {
                Err(Fault::Number)
            } else {
                num(out)
            }
        }
        "TIME" => {
            let seconds = a.number(0)? * 3600.0 + a.number(1)? * 60.0 + a.number(2)?;
            if seconds < 0.0 {
                Err(Fault::Number)
            } else {
                num((seconds / 86_400.0).fract())
            }
        }
        "YEAR" => num(f64::from(date(0)?.year)),
        "MONTH" => num(f64::from(date(0)?.month)),
        "DAY" => num(f64::from(date(0)?.day)),
        "HOUR" => num(f64::from(date(0)?.hour)),
        "MINUTE" => num(f64::from(date(0)?.minute)),
        "SECOND" => num(f64::from(date(0)?.second)),
        "WEEKDAY" => {
            let day = a.number(0)?.floor();
            // From 1 for Sunday
            let own = (day - 1.0).rem_euclid(7.0) + 1.0;
            num(match a.number_or(1, 1.0)? as i32 {
                1 | 17 => own,
                2 | 11 => (own + 5.0) % 7.0 + 1.0,
                3 => (own + 5.0) % 7.0,
                _ => return Err(Fault::Number),
            })
        }
        "WEEKNUM" => {
            let at = date(0)?;
            let start = number_of_day(at.year, 1, 1);
            let monday = a.number_or(1, 1.0)? as i32 == 2;
            let lead = (start - 1.0 - f64::from(monday)).rem_euclid(7.0);
            num(((a.number(0)?.floor() - start + lead) / 7.0).floor() + 1.0)
        }
        "DAYS" => num(a.number(0)?.floor() - a.number(1)?.floor()),
        "EDATE" | "EOMONTH" => {
            let at = date(0)?;
            let months = whole(a.number(1)?) as i64;
            let month = i64::from(at.month) + months;
            if name == "EOMONTH" {
                return num(number_of_day(at.year, month + 1, 0));
            }
            let last = number_of_day(at.year, month + 1, 0);
            num(number_of_day(at.year, month, i64::from(at.day)).min(last))
        }
        "DATEDIF" => {
            let (from, to) = (date(0)?, date(1)?);
            let days = a.number(1)?.floor() - a.number(0)?.floor();
            if days < 0.0 {
                return Err(Fault::Number);
            }
            let months = (to.year - from.year) * 12 + to.month as i32 - from.month as i32;
            let months = months - i32::from(to.day < from.day);
            num(match a.text(2)?.to_ascii_uppercase().as_str() {
                "D" => days,
                "M" => f64::from(months),
                "Y" => f64::from(months / 12),
                "YM" => f64::from(months % 12),
                _ => return Err(Fault::Number),
            })
        }
        "YEARFRAC" => {
            let (from, to) = (date(0)?, date(1)?);
            let days = (a.number(1)?.floor() - a.number(0)?.floor()).abs();
            num(match a.number_or(2, 0.0)? as i32 {
                // Months of 30 days, counted in the American or the European way
                kind @ (0 | 4) => {
                    let last = |m: crate::Moment| {
                        m.month == 2 && m.day == crate::moment::days_in_month(m.year, 2)
                    };
                    let (from, to) = if from <= to { (from, to) } else { (to, from) };
                    let start = if kind == 0 && last(from) {
                        30
                    } else {
                        from.day.min(30)
                    };
                    let end = if kind == 4 || start == 30 {
                        to.day.min(30)
                    } else {
                        to.day
                    };
                    let of = |m: crate::Moment, day: u32| {
                        i64::from(m.year) * 360 + i64::from(m.month) * 30 + i64::from(day)
                    };
                    (of(to, end) - of(from, start)) as f64 / 360.0
                }
                1 => days / 365.25,
                2 => days / 360.0,
                3 => days / 365.0,
                _ => return Err(Fault::Number),
            })
        }
        "NETWORKDAYS" | "WORKDAY" => {
            let free: Vec<f64> = if a.has(2) {
                line(a.rows(2)?)
                    .iter()
                    .filter_map(|v| number(v).ok())
                    .collect()
            } else {
                Vec::new()
            };
            let works = |day: f64| !is_free_day(day) && !free.contains(&day);
            let (start, second) = (a.number(0)?.floor(), whole(a.number(1)?));
            if name == "WORKDAY" {
                let mut day = start;
                let mut left = second.abs();
                if left > 100_000.0 {
                    return Err(Fault::Number);
                }
                while left > 0.0 {
                    day += second.signum();
                    left -= f64::from(works(day));
                }
                return num(day);
            }
            if (second - start).abs() > 1e6 {
                return Err(Fault::Number);
            }
            let (from, to) = (start.min(second), start.max(second));
            let days = (0..=(to - from) as u32).filter(|n| works(from + f64::from(*n)));
            num(days.count() as f64 * if second < start { -1.0 } else { 1.0 })
        }
        // --------------------------------------------------------------------------- money
        "PMT" | "IPMT" | "PPMT" => {
            // Interest and repayment are for one period.
            let more = usize::from(name != "PMT");
            let rate = a.number(0)?;
            let periods = a.number(1 + more)?;
            let now = a.number(2 + more)?;
            let later = a.number_or(3 + more, 0.0)?;
            let early = a.number_or(4 + more, 0.0)? != 0.0;
            let paid = payment(rate, periods, now, later, early)?;
            if name == "PMT" {
                return num(paid);
            }
            let period = a.number(1)?;
            if period < 1.0 || period > periods {
                return Err(Fault::Number);
            }
            let interest = match (early, period == 1.0) {
                (true, true) => 0.0,
                (true, false) => (future(rate, period - 2.0, paid, now, true) - paid) * rate,
                (false, _) => future(rate, period - 1.0, paid, now, false) * rate,
            };
            num(if name == "IPMT" {
                interest
            } else {
                paid - interest
            })
        }
        "FV" | "PV" => {
            let (rate, periods, paid) = (a.number(0)?, a.number(1)?, a.number_or(2, 0.0)?);
            let other = a.number_or(3, 0.0)?;
            let early = a.number_or(4, 0.0)? != 0.0;
            if name == "FV" {
                return num(future(rate, periods, paid, other, early));
            }
            let grown = (1.0 + rate).powf(periods);
            num(-(other - future(rate, periods, paid, 0.0, early)) / grown)
        }
        "NPER" => {
            let (rate, paid, now) = (a.number(0)?, a.number(1)?, a.number(2)?);
            let later = a.number_or(3, 0.0)?;
            if rate == 0.0 {
                return num(-(now + later) / paid);
            }
            let start = if a.number_or(4, 0.0)? == 0.0 {
                paid
            } else {
                paid * (1.0 + rate)
            };
            let grown = (start - later * rate) / (start + now * rate);
            num(grown.ln() / (1.0 + rate).ln())
        }
        "NPV" => {
            let rate = a.number(0)?;
            let values = a.numbers(1)?;
            let each = values.iter().enumerate();
            num(each.map(|(n, v)| v / (1.0 + rate).powi(n as i32 + 1)).sum())
        }
        "SLN" => num((a.number(0)? - a.number(1)?) / a.number(2)?),
        _ => Err(Fault::Name),
    }
}
