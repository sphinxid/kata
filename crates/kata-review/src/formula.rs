//! Table formulas such as `=SUM(ABOVE)`, `=A1*B1` or `=ROUND(AVERAGE(B2:B9), 1) \# "#,##0.00"`.

/// The numbers of a table, by row and column, and the cell the formula is in.
pub(crate) struct Cells<'a> {
    pub grid: &'a [Vec<Option<f64>>],
    pub row: usize,
    pub col: usize,
}

/// Guards against formulas that are nested without end.
const MAX_DEPTH: usize = 32;

/// The number in a cell text such as `$1,200.50`, `(35)` or `12 %`.
pub(crate) fn parse_number(text: &str) -> Option<f64> {
    let text = text.trim();
    let (text, sign) = match text.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
        Some(inner) => (inner, -1.0),
        None => (text, 1.0),
    };
    let is_mark = |c: char| matches!(c, '$' | '€' | '£' | '¥' | '%') || c.is_whitespace();
    let digits = text.trim_matches(is_mark).replace(',', "");
    // Rust also reads "inf" and "nan" as numbers.
    let plain = digits
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+'));
    digits
        .parse::<f64>()
        .ok()
        .filter(|_| plain)
        .map(|n| n * sign)
}

pub(crate) fn evaluate(code: &str, cells: &Cells<'_>) -> Option<String> {
    let body = code.trim().strip_prefix('=')?;
    let (body, format) = match body.split_once("\\#") {
        Some((body, format)) => {
            let format = format.split("\\*").next().unwrap_or(format).trim();
            (body, Some(format.trim_matches('"')))
        }
        None => (body.split("\\*").next().unwrap_or(body), None),
    };
    let text: Vec<char> = body.to_ascii_uppercase().chars().collect();
    let mut parser = Parser {
        text: &text,
        at: 0,
        cells,
        depth: 0,
    };
    let value = parser.sum()?;
    parser.space();
    if parser.at != text.len() || !value.is_finite() {
        return None;
    }
    Some(format.map_or_else(|| plain(value), |f| formatted(value, f)))
}

fn plain(value: f64) -> String {
    if value.fract().abs() < 1e-9 {
        return format!("{value:.0}").replace("-0", if value == 0.0 { "0" } else { "-0" });
    }
    let text = format!("{value:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Number formats such as `0.00`, `#,##0` or `$#,##0.00`.
fn formatted(value: f64, format: &str) -> String {
    let format = format.split(';').next().unwrap_or(format);
    let is_digit = |c: char| matches!(c, '0' | '#' | ',' | '.');
    let Some(from) = format.find(is_digit) else {
        return plain(value);
    };
    let to = format.rfind(is_digit).map_or(from, |i| i + 1);
    let digits = &format[from..to];
    let places = digits
        .split_once('.')
        .map_or(0, |(_, after)| after.len().min(12));
    let number = format!("{:.places$}", value.abs());
    let (whole, rest) = number.split_once('.').unwrap_or((&number, ""));
    let mut out = String::new();
    if value < 0.0 && number.chars().any(|c| ('1'..='9').contains(&c)) {
        out.push('-');
    }
    out.push_str(&format[..from]);
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && digits.contains(',') && (whole.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if !rest.is_empty() {
        out.push('.');
        out.push_str(rest);
    }
    out.push_str(&format[to..]);
    out
}

struct Parser<'a> {
    text: &'a [char],
    at: usize,
    cells: &'a Cells<'a>,
    depth: usize,
}

impl Parser<'_> {
    fn space(&mut self) {
        while self.text.get(self.at).is_some_and(|c| c.is_whitespace()) {
            self.at += 1;
        }
    }

    fn take(&mut self, wanted: char) -> bool {
        self.space();
        let found = self.text.get(self.at) == Some(&wanted);
        self.at += usize::from(found);
        found
    }

    fn sum(&mut self) -> Option<f64> {
        let mut value = self.product()?;
        loop {
            if self.take('+') {
                value += self.product()?;
            } else if self.take('-') {
                value -= self.product()?;
            } else {
                return Some(value);
            }
        }
    }

    fn product(&mut self) -> Option<f64> {
        let mut value = self.power()?;
        loop {
            if self.take('*') {
                value *= self.power()?;
            } else if self.take('/') {
                value /= self.power()?;
            } else {
                return Some(value);
            }
        }
    }

    fn power(&mut self) -> Option<f64> {
        if self.take('-') {
            return self.guarded(Self::power).map(|v| -v);
        }
        let base = self.atom()?;
        if self.take('^') {
            let exponent = self.guarded(Self::power)?;
            return Some(base.powf(exponent));
        }
        Some(base)
    }

    fn guarded(&mut self, step: fn(&mut Self) -> Option<f64>) -> Option<f64> {
        if self.depth >= MAX_DEPTH {
            return None;
        }
        self.depth += 1;
        let value = step(self);
        self.depth -= 1;
        value
    }

    fn word(&mut self) -> String {
        self.space();
        let rest = &self.text[self.at..];
        let word: String = rest
            .iter()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect();
        self.at += word.len();
        word
    }

    fn atom(&mut self) -> Option<f64> {
        if self.take('(') {
            let value = self.guarded(Self::sum)?;
            return self.take(')').then_some(value);
        }
        self.space();
        let next = *self.text.get(self.at)?;
        let value = if next.is_ascii_digit() || next == '.' {
            let rest = &self.text[self.at..];
            let is_part = |c: &&char| c.is_ascii_digit() || **c == '.';
            let number: String = rest.iter().take_while(is_part).collect();
            self.at += number.len();
            number.parse().ok()?
        } else {
            let word = self.word();
            if self.take('(') {
                self.function(&word)?
            } else {
                let (row, col) = cell_place(&word)?;
                self.number_at(row, col).unwrap_or(0.0)
            }
        };
        Some(if self.take('%') { value / 100.0 } else { value })
    }

    fn number_at(&self, row: usize, col: usize) -> Option<f64> {
        *self.cells.grid.get(row)?.get(col)?
    }

    /// Everything up to the closing bracket: ranges, directions and values.
    fn arguments(&mut self) -> Option<Vec<f64>> {
        let mut out = Vec::new();
        if self.take(')') {
            return Some(out);
        }
        loop {
            let before = self.at;
            let word = self.word();
            let (row, col) = (self.cells.row, self.cells.col);
            let rows = self.cells.grid.len();
            let places: Option<Vec<(usize, usize)>> = match word.as_str() {
                "ABOVE" => Some((0..row).map(|r| (r, col)).collect()),
                "BELOW" => Some((row + 1..rows).map(|r| (r, col)).collect()),
                "LEFT" => Some((0..col).map(|c| (row, c)).collect()),
                "RIGHT" => {
                    let end = self.cells.grid.get(row).map_or(0, Vec::len);
                    Some((col + 1..end).map(|c| (row, c)).collect())
                }
                _ => match cell_place(&word) {
                    Some(from) if self.take(':') => {
                        let to = cell_place(&self.word())?;
                        let last_row = from.0.max(to.0).min(rows.saturating_sub(1));
                        let widest = self.cells.grid.iter().map(Vec::len).max().unwrap_or(0);
                        let last_col = from.1.max(to.1).min(widest.saturating_sub(1));
                        let rows = from.0.min(to.0)..=last_row;
                        let columns = from.1.min(to.1)..=last_col;
                        Some(
                            rows.flat_map(|r| columns.clone().map(move |c| (r, c)))
                                .collect(),
                        )
                    }
                    _ => None,
                },
            };
            if let Some(places) = places {
                out.extend(places.into_iter().filter_map(|(r, c)| self.number_at(r, c)));
            } else {
                self.at = before;
                // An empty cell does not count.
                let word = self.word();
                self.space();
                let ends = matches!(self.text.get(self.at), Some(',' | ';' | ')'));
                if let Some((r, c)) = cell_place(&word).filter(|_| ends) {
                    out.extend(self.number_at(r, c));
                } else {
                    self.at = before;
                    out.push(self.guarded(Self::sum)?);
                }
            }
            if self.take(')') {
                return Some(out);
            }
            if !self.take(',') && !self.take(';') {
                return None;
            }
        }
    }

    fn function(&mut self, name: &str) -> Option<f64> {
        let values = self.arguments()?;
        let first = values.first().copied();
        #[allow(clippy::cast_precision_loss)]
        let count = values.len() as f64;
        Some(match name {
            "SUM" => values.iter().sum(),
            "AVERAGE" | "PRODUCT" if values.is_empty() => 0.0,
            "AVERAGE" => values.iter().sum::<f64>() / count,
            "COUNT" => count,
            "PRODUCT" => values.iter().product(),
            "MIN" => values.iter().copied().reduce(f64::min).unwrap_or(0.0),
            "MAX" => values.iter().copied().reduce(f64::max).unwrap_or(0.0),
            "ABS" => first?.abs(),
            "INT" => first?.floor(),
            "SIGN" => {
                let value = first?;
                if value == 0.0 { 0.0 } else { value.signum() }
            }
            "MOD" => first?.rem_euclid(*values.get(1)?),
            "ROUND" => {
                #[allow(clippy::cast_possible_truncation)]
                let places = values.get(1)?.clamp(-12.0, 12.0) as i32;
                let scale = 10_f64.powi(places);
                (first? * scale).round() / scale
            }
            _ => return None,
        })
    }
}

/// Row and column of a cell name such as `B3`.
fn cell_place(name: &str) -> Option<(usize, usize)> {
    let split = name.find(|c: char| c.is_ascii_digit())?;
    let (letters, digits) = name.split_at(split);
    if letters.is_empty() || letters.len() > 2 || digits.len() > 5 {
        return None;
    }
    let mut col = 0_usize;
    for c in letters.bytes() {
        if !c.is_ascii_uppercase() {
            return None;
        }
        col = col * 26 + usize::from(c - b'A') + 1;
    }
    let row = digits.parse::<usize>().ok()?.checked_sub(1)?;
    Some((row, col - 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas() {
        let grid = vec![
            vec![Some(2.0), Some(3.0), None],
            vec![Some(4.0), None, Some(1000.5)],
            vec![None, None, None],
        ];
        let cells = Cells {
            grid: &grid,
            row: 2,
            col: 0,
        };
        for (code, wanted) in [
            ("=SUM(ABOVE)", "6"),
            ("= average( above )", "3"),
            ("=COUNT(A1:C2)", "4"),
            ("=A1*B1+2", "8"),
            ("=(A1+B1)*-2", "-10"),
            ("=2^3^2", "512"),
            ("=MAX(A1:B2, 7)", "7"),
            ("=MIN(A1,B1,B2)", "2"),
            ("=PRODUCT(ABOVE)", "8"),
            ("=ROUND(10/3, 2)", "3.33"),
            ("=C2*1000 \\# \"$#,##0.00\"", "$1,000,500.00"),
            ("=0-C2 \\# \"0\"", "-1000"),
            ("=50%", "0.5"),
            ("=SUM(RIGHT)", "0"),
            ("=1-1", "0"),
        ] {
            assert_eq!(evaluate(code, &cells).as_deref(), Some(wanted), "{code}");
        }
        let deep = format!("={}1{}", "(".repeat(500), ")".repeat(500));
        for wrong in [
            "=",
            "=SUM(",
            "=A1 B1",
            "=1/0",
            "=FOO(1)",
            "=SUM(A1:)",
            deep.as_str(),
        ] {
            assert_eq!(evaluate(wrong, &cells), None, "{wrong}");
        }
        for (text, wanted) in [("$1,200.50", 1200.5), ("(35)", -35.0), ("12 %", 12.0)] {
            assert_eq!(parse_number(text), Some(wanted));
        }
        assert_eq!(parse_number("inf"), None);
    }
}
