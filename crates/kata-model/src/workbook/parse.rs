//! Reads formulas such as `SUM(A1:B9)*1.1` or `IF(Sheet2!B3>0,"yes","no")`.

use std::fmt::Write as _;

use super::{Area, Fault, Value};
use crate::graphic::chart::column_name;

/// More would not be typed by anyone, and would use up the stack.
const DEEPEST: usize = 64;
const LONGEST: usize = 8_192;
pub(super) const ROWS: usize = 1_048_576;
pub(super) const COLUMNS: usize = 16_384;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Add,
    Subtract,
    Multiply,
    Divide,
    Power,
    Join,
    Equal,
    Unequal,
    Less,
    More,
    AtMost,
    AtLeast,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Is(Value),
    /// Cells of this or another sheet
    Cells(Option<String>, Area),
    Name(String),
    Minus(Box<Expr>),
    Plus(Box<Expr>),
    Percent(Box<Expr>),
    Both(Op, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
    List(Vec<Vec<Value>>),
    /// An argument that was left out
    Missing,
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(f64),
    Text(String),
    /// Letters, digits, dots, underscores and dollar signs
    Word(String),
    /// A sheet and an exclamation mark
    Sheet(String),
    Fault(Fault),
    Sign(char),
    AtMost,
    AtLeast,
    Unequal,
}

struct Spot {
    token: Token,
    from: usize,
    to: usize,
}

fn tokens(text: &str) -> Option<Vec<Spot>> {
    let mut out: Vec<Spot> = Vec::new();
    let bytes = text.as_bytes();
    let mut at = 0;
    let quoted = |from: usize, mark: char| -> Option<(String, usize)> {
        let mut inner = String::new();
        let mut chars = text[from + 1..].char_indices().peekable();
        while let Some((n, c)) = chars.next() {
            if c != mark {
                inner.push(c);
            } else if chars.peek().is_some_and(|x| x.1 == mark) {
                inner.push(mark);
                chars.next();
            } else {
                return Some((inner, from + 1 + n + 1));
            }
        }
        None
    };
    while let Some(c) = text.get(at..)?.chars().next() {
        let from = at;
        let is_word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.' | '$' | '\\' | '?');
        let token = if c.is_whitespace() {
            at += c.len_utf8();
            continue;
        } else if c.is_ascii_digit()
            || (c == '.' && bytes.get(at + 1).is_some_and(u8::is_ascii_digit))
        {
            let rest = &text[at..];
            let mut end = rest
                .find(|c: char| !c.is_ascii_digit() && c != '.')
                .unwrap_or(rest.len());
            let tail = &rest.as_bytes()[end..];
            if tail.first().is_some_and(|c| c.eq_ignore_ascii_case(&b'e')) {
                let sign = usize::from(matches!(tail.get(1), Some(b'+' | b'-')));
                let digits = tail[1 + sign..].iter().take_while(|c| c.is_ascii_digit());
                let digits = digits.count();
                if digits > 0 {
                    end += 1 + sign + digits;
                }
            }
            at += end;
            // Rows such as `3:5` start with a number too.
            Token::Number(rest[..end].parse().ok()?)
        } else if c == '"' {
            let (inner, to) = quoted(at, '"')?;
            at = to;
            Token::Text(inner)
        } else if c == '\'' {
            let (inner, to) = quoted(at, '\'')?;
            if bytes.get(to) != Some(&b'!') {
                return None;
            }
            at = to + 1;
            Token::Sheet(inner)
        } else if c == '#' {
            let fault = Fault::ALL.iter().find(|f| {
                let name = f.name();
                text[at..]
                    .get(..name.len())
                    .is_some_and(|t| t.eq_ignore_ascii_case(name))
            })?;
            at += fault.name().len();
            Token::Fault(*fault)
        } else if is_word(c) {
            let rest = &text[at..];
            let end = rest.find(|c: char| !is_word(c)).unwrap_or(rest.len());
            at += end;
            if bytes.get(at) == Some(&b'!') {
                at += 1;
                Token::Sheet(rest[..end].to_string())
            } else {
                Token::Word(rest[..end].to_string())
            }
        } else {
            let two = text[at..].get(..2);
            let (token, long) = match two {
                Some("<=") => (Token::AtMost, 2),
                Some(">=") => (Token::AtLeast, 2),
                Some("<>") => (Token::Unequal, 2),
                _ if "+-*/^&=<>%(),;:{}".contains(c) => (Token::Sign(c), 1),
                _ => return None,
            };
            at += long;
            token
        };
        out.push(Spot {
            token,
            from,
            to: at,
        });
    }
    Some(out)
}

/// Column and row of a place such as `$BC$12`, and which of them stay when formulas are copied.
pub fn cell_named(name: &str) -> Option<(usize, usize, [bool; 2])> {
    let (fixed_column, rest) = strip_dollar(name);
    let letters = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
    let (column, rest) = rest.split_at(letters);
    let (fixed_row, digits) = strip_dollar(rest);
    if !digits.bytes().all(|c| c.is_ascii_digit()) || digits.starts_with('0') {
        return None;
    }
    let row = digits.parse::<usize>().ok()?;
    let column = column_named(column)?;
    (row <= ROWS).then(|| (row - 1, column, [fixed_row, fixed_column]))
}

fn strip_dollar(text: &str) -> (bool, &str) {
    text.strip_prefix('$')
        .map_or((false, text), |rest| (true, rest))
}

fn column_named(letters: &str) -> Option<usize> {
    if letters.is_empty() || letters.len() > 3 {
        return None;
    }
    let mut column = 0;
    for c in letters.bytes() {
        if !c.is_ascii_alphabetic() {
            return None;
        }
        column = column * 26 + usize::from(c.to_ascii_uppercase() - b'A') + 1;
    }
    (column <= COLUMNS).then(|| column - 1)
}

/// `B:D` or `3:5`: whole columns or rows
fn line_named(name: &str) -> Option<(bool, usize, bool)> {
    let (fixed, rest) = strip_dollar(name);
    if let Some(column) = column_named(rest) {
        return Some((true, column, fixed));
    }
    let row = rest.parse::<usize>().ok()?;
    (1..=ROWS).contains(&row).then(|| (false, row - 1, fixed))
}

struct Parser {
    spots: Vec<Spot>,
    at: usize,
    depth: usize,
}

impl Parser {
    fn token(&self) -> Option<&Token> {
        self.spots.get(self.at).map(|s| &s.token)
    }

    fn take(&mut self, sign: char) -> bool {
        let found = self.token() == Some(&Token::Sign(sign));
        self.at += usize::from(found);
        found
    }

    fn compare(&mut self) -> Option<Expr> {
        self.depth += 1;
        if self.depth > DEEPEST {
            return None;
        }
        let mut left = self.join()?;
        loop {
            let op = match self.token() {
                Some(Token::Sign('=')) => Op::Equal,
                Some(Token::Sign('<')) => Op::Less,
                Some(Token::Sign('>')) => Op::More,
                Some(Token::AtMost) => Op::AtMost,
                Some(Token::AtLeast) => Op::AtLeast,
                Some(Token::Unequal) => Op::Unequal,
                _ => break,
            };
            self.at += 1;
            left = Expr::Both(op, Box::new(left), Box::new(self.join()?));
        }
        self.depth -= 1;
        Some(left)
    }

    fn chain(&mut self, next: fn(&mut Self) -> Option<Expr>, signs: &[(char, Op)]) -> Option<Expr> {
        let mut left = next(self)?;
        // A long sum is as deep as it is long.
        let mut count = 0;
        while let Some((_, op)) = signs.iter().find(|(sign, _)| self.take(*sign)) {
            count += 1;
            if count > 1_000 {
                return None;
            }
            left = Expr::Both(*op, Box::new(left), Box::new(next(self)?));
        }
        Some(left)
    }

    fn join(&mut self) -> Option<Expr> {
        self.chain(Self::sum, &[('&', Op::Join)])
    }

    fn sum(&mut self) -> Option<Expr> {
        self.chain(Self::product, &[('+', Op::Add), ('-', Op::Subtract)])
    }

    fn product(&mut self) -> Option<Expr> {
        self.chain(Self::power, &[('*', Op::Multiply), ('/', Op::Divide)])
    }

    fn power(&mut self) -> Option<Expr> {
        self.chain(Self::signed, &[('^', Op::Power)])
    }

    fn signed(&mut self) -> Option<Expr> {
        self.depth += 1;
        if self.depth > DEEPEST {
            return None;
        }
        let out = if self.take('-') {
            Expr::Minus(Box::new(self.signed()?))
        } else if self.take('+') {
            Expr::Plus(Box::new(self.signed()?))
        } else {
            let mut value = self.atom()?;
            while self.take('%') {
                value = Expr::Percent(Box::new(value));
            }
            value
        };
        self.depth -= 1;
        Some(out)
    }

    fn atom(&mut self) -> Option<Expr> {
        let token = self.token()?.clone();
        self.at += 1;
        match token {
            Token::Sign('(') => {
                let inner = self.compare()?;
                self.take(')').then_some(inner)
            }
            Token::Sign('{') => self.list(),
            Token::Number(n) => {
                if n.fract() == 0.0 && self.token() == Some(&Token::Sign(':')) {
                    return self.cells(None, &format!("{n}"));
                }
                Some(Expr::Is(Value::Number(n)))
            }
            Token::Text(text) => Some(Expr::Is(Value::Text(text))),
            Token::Fault(fault) => Some(Expr::Is(Value::Error(fault))),
            Token::Sheet(sheet) => {
                let word = match self.token()? {
                    Token::Word(word) => word.clone(),
                    Token::Number(n) => format!("{n}"),
                    Token::Fault(fault) => {
                        let fault = *fault;
                        self.at += 1;
                        return Some(Expr::Is(Value::Error(fault)));
                    }
                    _ => return None,
                };
                self.at += 1;
                self.cells(Some(sheet), &word)
            }
            Token::Word(word) => {
                if self.take('(') {
                    let name = word.to_ascii_uppercase();
                    let name = name
                        .trim_start_matches("_XLFN.")
                        .trim_start_matches("_XLWS.");
                    return Some(Expr::Call(name.to_string(), self.arguments()?));
                }
                match word.to_ascii_uppercase().as_str() {
                    "TRUE" => Some(Expr::Is(Value::Bool(true))),
                    "FALSE" => Some(Expr::Is(Value::Bool(false))),
                    _ => self.cells(None, &word),
                }
            }
            _ => None,
        }
    }

    fn word_after_colon(&mut self) -> Option<String> {
        if self.token() != Some(&Token::Sign(':')) {
            return None;
        }
        let word = match &self.spots.get(self.at + 1)?.token {
            Token::Word(word) => word.clone(),
            Token::Number(n) => format!("{n}"),
            _ => return None,
        };
        self.at += 2;
        Some(word)
    }

    fn cells(&mut self, sheet: Option<String>, word: &str) -> Option<Expr> {
        if let Some((row, column, _)) = cell_named(word) {
            let mut area = Area::cell(row, column);
            if let Some(end) = self.word_after_colon() {
                let (row, column, _) = cell_named(&end)?;
                area = area.with(row, column);
            }
            return Some(Expr::Cells(sheet, area));
        }
        if self.token() == Some(&Token::Sign(':')) {
            let (columns, from, _) = line_named(word)?;
            let (same, to, _) = line_named(&self.word_after_colon()?)?;
            if columns != same {
                return None;
            }
            let (from, to) = (from.min(to), from.max(to));
            let (rows, cols) = if columns {
                ([0, ROWS - 1], [from, to])
            } else {
                ([from, to], [0, COLUMNS - 1])
            };
            return Some(Expr::Cells(sheet, Area { rows, cols }));
        }
        Some(Expr::Name(word.to_string()))
    }

    fn arguments(&mut self) -> Option<Vec<Expr>> {
        let mut out = Vec::new();
        if self.take(')') {
            return Some(out);
        }
        loop {
            let ends = matches!(self.token()?, Token::Sign(',' | ';' | ')'));
            out.push(if ends { Expr::Missing } else { self.compare()? });
            if self.take(')') {
                return Some(out);
            }
            if !self.take(',') && !self.take(';') {
                return None;
            }
        }
    }

    /// `{1,2;3,4}`
    fn list(&mut self) -> Option<Expr> {
        let mut rows = vec![Vec::new()];
        loop {
            let minus = self.take('-');
            let value = match self.token()?.clone() {
                Token::Number(n) => Value::Number(if minus { -n } else { n }),
                Token::Text(text) => Value::Text(text),
                Token::Fault(fault) => Value::Error(fault),
                Token::Word(w) if w.eq_ignore_ascii_case("true") => Value::Bool(true),
                Token::Word(w) if w.eq_ignore_ascii_case("false") => Value::Bool(false),
                _ => return None,
            };
            self.at += 1;
            rows.last_mut()?.push(value);
            if self.take('}') {
                return Some(Expr::List(rows));
            }
            if self.take(';') {
                rows.push(Vec::new());
            } else if !self.take(',') {
                return None;
            }
        }
    }
}

/// Reads a formula, which is given without its equals sign.
pub fn parse(text: &str) -> Option<Expr> {
    if text.len() > LONGEST {
        return None;
    }
    let mut parser = Parser {
        spots: tokens(text)?,
        at: 0,
        depth: 0,
    };
    let out = parser.compare()?;
    (parser.at == parser.spots.len()).then_some(out)
}

/// Rows or columns that are put into a sheet or taken out of it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Shift {
    pub rows: bool,
    /// The first line that moves, or that goes
    pub at: usize,
    /// How many lines come (or go, if negative)
    pub by: i64,
}

impl Shift {
    /// Where a line is afterwards. `None`: it is gone.
    pub fn line(self, line: usize) -> Option<usize> {
        if line < self.at {
            Some(line)
        } else if self.by >= 0 {
            Some(line + self.by as usize)
        } else {
            let gone = self.by.unsigned_abs() as usize;
            (line >= self.at + gone).then(|| line - gone)
        }
    }

    /// The first and last line of a part afterwards.
    pub fn span(self, [from, to]: [usize; 2]) -> Option<[usize; 2]> {
        if self.by >= 0 {
            return Some([self.line(from)?, self.line(to)?]);
        }
        let gone = self.at..self.at + self.by.unsigned_abs() as usize;
        let start = if gone.contains(&from) {
            self.at
        } else {
            self.line(from)?
        };
        let end = if gone.contains(&to) {
            self.at.checked_sub(1)?
        } else {
            self.line(to)?
        };
        (start <= end).then_some([start, end])
    }
}

/// How the places in a formula change.
#[derive(Copy, Clone, Debug)]
pub enum Move<'a> {
    /// The formula is copied this many rows and columns on.
    Copy(i64, i64),
    /// Lines of a sheet come or go. The formula is on that sheet itself, or not.
    Lines(Shift, &'a str, bool),
}

fn fixed(on: bool) -> &'static str {
    if on { "$" } else { "" }
}

fn show_cell(row: usize, column: usize, [r, c]: [bool; 2]) -> String {
    format!("{}{}{}{}", fixed(c), column_name(column), fixed(r), row + 1)
}

/// A formula with its places changed. Everything else stays as it was typed.
pub fn moved(text: &str, by: Move<'_>) -> String {
    let Some(spots) = tokens(text) else {
        return text.to_string();
    };
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    let mut n = 0;
    while n < spots.len() {
        let from = n;
        let sheet = match &spots[n].token {
            Token::Sheet(name) => {
                n += 1;
                Some(name.as_str())
            }
            _ => None,
        };
        let word = |n: usize| match spots.get(n).map(|s| &s.token) {
            Some(Token::Word(word)) => Some(word.clone()),
            Some(Token::Number(x)) if x.fract() == 0.0 => Some(format!("{x}")),
            _ => None,
        };
        let is = |n: usize, c: char| spots.get(n).is_some_and(|s| s.token == Token::Sign(c));
        let Some(first) = word(n) else {
            n = from + 1;
            continue;
        };
        let second = if is(n + 1, ':') { word(n + 2) } else { None };
        let is_call = is(n + 1, '(');
        n += 1;
        let concerned = match by {
            Move::Copy(..) => true,
            Move::Lines(_, name, own) => {
                sheet.map_or(own, |sheet| sheet.eq_ignore_ascii_case(name))
            }
        };
        if is_call || !concerned {
            continue;
        }
        let changed = if let Some((row, column, keeps)) = cell_named(&first) {
            let end = second.as_deref().and_then(cell_named);
            change_cells((row, column, keeps), end, by)
        } else {
            let start = second.as_ref().and_then(|_| line_named(&first));
            let end = second.as_deref().and_then(line_named);
            match (start, end) {
                (Some(a), Some(b)) if a.0 == b.0 => change_lines(a, b, by),
                _ => continue,
            }
        };
        if second.is_some() {
            n += 2;
        }
        // The name of the sheet stays.
        let start = if sheet.is_some() { from + 1 } else { from };
        out.push_str(&text[done..spots[start].from]);
        out.push_str(&changed.unwrap_or_else(|| Fault::Reference.name().to_string()));
        done = spots[n - 1].to;
    }
    out.push_str(&text[done..]);
    out
}

type Named = (usize, usize, [bool; 2]);

fn change_cells(start: Named, end: Option<Named>, by: Move<'_>) -> Option<String> {
    let copy = |(row, column, keeps): Named, down: i64, right: i64| {
        let step = |at: usize, by: i64, keep: bool, most: usize| {
            let to = at as i64 + if keep { 0 } else { by };
            usize::try_from(to).ok().filter(|to| *to < most)
        };
        let row = step(row, down, keeps[0], ROWS)?;
        let column = step(column, right, keeps[1], COLUMNS)?;
        Some(show_cell(row, column, keeps))
    };
    match by {
        Move::Copy(down, right) => {
            let first = copy(start, down, right)?;
            Some(match end {
                Some(end) => format!("{first}:{}", copy(end, down, right)?),
                None => first,
            })
        }
        Move::Lines(shift, ..) => {
            let last = end.unwrap_or(start);
            let (mut rows, mut cols) = ([start.0, last.0], [start.1, last.1]);
            let span = if shift.rows { &mut rows } else { &mut cols };
            // The corners may be given the other way round.
            if span[0] > span[1] {
                span.swap(0, 1);
            }
            *span = shift.span(*span)?;
            let mut out = show_cell(rows[0], cols[0], start.2);
            if end.is_some() {
                let _ = write!(out, ":{}", show_cell(rows[1], cols[1], last.2));
            }
            Some(out)
        }
    }
}

fn change_lines(a: (bool, usize, bool), b: (bool, usize, bool), by: Move<'_>) -> Option<String> {
    let columns = a.0;
    let show = |line: usize, keep: bool| {
        let name = if columns {
            column_name(line)
        } else {
            (line + 1).to_string()
        };
        format!("{}{name}", fixed(keep))
    };
    let [from, to] = match by {
        Move::Copy(down, right) => {
            let by = if columns { right } else { down };
            let step = |(_, line, keep): (bool, usize, bool)| {
                usize::try_from(line as i64 + if keep { 0 } else { by }).ok()
            };
            [step(a)?, step(b)?]
        }
        Move::Lines(shift, ..) if shift.rows != columns => {
            shift.span([a.1.min(b.1), a.1.max(b.1)])?
        }
        Move::Lines(..) => [a.1, b.1],
    };
    Some(format!("{}:{}", show(from, a.2), show(to, b.2)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_move_with_their_formula() {
        let copy = |text: &str, down, right| moved(text, Move::Copy(down, right));
        assert_eq!(copy("A1+$B$2*C$3", 1, 1), "B2+$B$2*D$3");
        assert_eq!(
            copy("SUM(A1:B2, 'My sheet'!C3)", 2, 0),
            "SUM(A3:B4, 'My sheet'!C5)"
        );
        assert_eq!(copy("\"A1\"&A1&LOG10(A1)", 1, 0), "\"A1\"&A2&LOG10(A2)");
        assert_eq!(copy("A1", -1, 0), "#REF!");
        assert_eq!(copy("SUM(A:A)+SUM(2:3)", 1, 1), "SUM(B:B)+SUM(3:4)");

        let shift = |at, by| Shift { rows: true, at, by };
        let lines = |text: &str, s| moved(text, Move::Lines(s, "Data", false));
        assert_eq!(lines("Data!A5+A5", shift(2, 1)), "Data!A6+A5");
        let own = |text: &str, s| moved(text, Move::Lines(s, "Data", true));
        assert_eq!(own("SUM(A1:A5)", shift(2, 2)), "SUM(A1:A7)");
        assert_eq!(own("SUM(A1:A5)", shift(4, -1)), "SUM(A1:A4)");
        assert_eq!(own("SUM(A1:A5)", shift(0, -1)), "SUM(A1:A4)");
        assert_eq!(own("A3+Other!A3", shift(2, -1)), "#REF!+Other!A3");
        assert_eq!(own("SUM(2:4)+SUM(A:B)", shift(0, 1)), "SUM(3:5)+SUM(A:B)");
    }

    #[test]
    fn nonsense_is_no_formula() {
        for text in [
            "", "1+", "(1", "SUM(1", "1 2", "\"a", "{1,}", "'x'A1", "A1:", "@",
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
        assert_eq!(parse(&"(".repeat(5_000)), None);
        assert_eq!(parse(&"-".repeat(5_000)), None);
        assert!(parse("1+2*-3%").is_some() && parse("IF(,1,)").is_some());
        assert!(matches!(parse("Rate"), Some(Expr::Name(_))));
    }
}
