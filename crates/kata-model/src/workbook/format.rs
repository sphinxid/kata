//! Number formats of cells such as `#,##0.00`, `0%`, `d-mmm-yy` or `[Red]-0.0;"none"`.

// Numbers of cells are compared as exactly as a spreadsheet does.
#![allow(clippy::float_cmp)]

use std::fmt::Write as _;

use kata_primitives::Color;

use super::Value;
use crate::Moment;
use crate::moment::{MONTHS, WEEKDAYS};

/// How a value looks in its cell.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub text: String,
    /// The color that the format asks for
    pub color: Option<Color>,
}

#[derive(Clone, Debug, PartialEq)]
enum Part {
    Literal(String),
    /// `0`, `#` or `?`
    Digit(char),
    Point,
    Comma,
    Percent,
    /// Whether a plus sign shows
    Exponent(bool),
    Slash,
    /// `y`, `m`, `d`, `h` or `s` and how often
    Date(char, usize),
    /// Minutes, which look like months
    Minutes(usize),
    /// Hours, minutes or seconds that go on past the day
    Elapsed(char, usize),
    HalfDay(&'static str, &'static str),
    General,
    Text,
}

#[derive(Clone, Debug, Default)]
struct Section {
    parts: Vec<Part>,
    color: Option<Color>,
    /// `>`, `<`, `=`, `>=`, `<=` or `<>` with a number
    when: Option<(String, f64)>,
}

fn color_named(name: &str) -> Option<Color> {
    let rgb = |r, g, b| Some(Color::rgb(r, g, b));
    match name.to_ascii_lowercase().as_str() {
        "black" => rgb(0, 0, 0),
        "white" => rgb(0xFF, 0xFF, 0xFF),
        "red" => rgb(0xFF, 0, 0),
        "green" => rgb(0, 0x80, 0),
        "blue" => rgb(0, 0, 0xFF),
        "yellow" => rgb(0xFF, 0xC0, 0),
        "magenta" => rgb(0xFF, 0, 0xFF),
        "cyan" => rgb(0, 0xB0, 0xB0),
        _ => None,
    }
}

fn section(code: &[char]) -> Section {
    let mut out = Section::default();
    let mut at = 0;
    let literal = |parts: &mut Vec<Part>, c: char| match parts.last_mut() {
        Some(Part::Literal(text)) => text.push(c),
        _ => parts.push(Part::Literal(c.to_string())),
    };
    while at < code.len() {
        let c = code[at];
        let run = code[at..]
            .iter()
            .take_while(|x| x.eq_ignore_ascii_case(&c))
            .count();
        let start = at;
        let ahead = |text: &str| {
            let part = code[start..].iter().take(text.len());
            part.collect::<String>().eq_ignore_ascii_case(text)
        };
        at += 1;
        match c {
            '"' => {
                while let Some(c) = code.get(at).filter(|c| **c != '"') {
                    literal(&mut out.parts, *c);
                    at += 1;
                }
                at += 1;
            }
            '\\' | '!' => {
                if let Some(c) = code.get(at) {
                    literal(&mut out.parts, *c);
                }
                at += 1;
            }
            // Room as wide as the next character
            '_' => {
                literal(&mut out.parts, ' ');
                at += 1;
            }
            // Fills the cell with the next character
            '*' => at += 1,
            '[' => {
                let end = code[at..].iter().position(|c| *c == ']');
                let inner: String = code[at..].iter().take(end.unwrap_or(0)).collect();
                at += inner.chars().count() + 1;
                let first = inner.chars().next().unwrap_or(' ');
                if let Some(rest) = inner.strip_prefix('$') {
                    let sign = rest.split('-').next().unwrap_or("");
                    sign.chars().for_each(|c| literal(&mut out.parts, c));
                } else if "<>=".contains(first) {
                    let split = inner.find(|c| !"<>=".contains(c)).unwrap_or(inner.len());
                    let (sign, number) = inner.split_at(split);
                    if let Ok(number) = number.trim().parse() {
                        out.when = Some((sign.to_string(), number));
                    }
                } else if inner.chars().all(|c| c.eq_ignore_ascii_case(&first))
                    && "hmsHMS".contains(first)
                {
                    let count = inner.len();
                    out.parts
                        .push(Part::Elapsed(first.to_ascii_lowercase(), count));
                } else {
                    out.color = color_named(&inner).or(out.color);
                }
            }
            '0' | '#' | '?' => out.parts.push(Part::Digit(c)),
            '.' => out.parts.push(Part::Point),
            ',' => out.parts.push(Part::Comma),
            '%' => out.parts.push(Part::Percent),
            '/' if out.parts.iter().any(|p| matches!(p, Part::Digit(_))) => {
                out.parts.push(Part::Slash);
            }
            '@' => out.parts.push(Part::Text),
            'E' | 'e' if matches!(code.get(at), Some('+' | '-')) => {
                out.parts.push(Part::Exponent(code[at] == '+'));
                at += 1;
            }
            _ if ahead("General") => {
                out.parts.push(Part::General);
                at += "General".len() - 1;
            }
            _ if ahead("AM/PM") => {
                out.parts.push(Part::HalfDay("AM", "PM"));
                at += 4;
            }
            _ if ahead("A/P") => {
                out.parts.push(Part::HalfDay("A", "P"));
                at += 2;
            }
            'y' | 'Y' | 'm' | 'M' | 'd' | 'D' | 'h' | 'H' | 's' | 'S' => {
                out.parts.push(Part::Date(c.to_ascii_lowercase(), run));
                at += run - 1;
            }
            c => literal(&mut out.parts, c),
        }
    }
    // `m` next to hours or seconds stands for minutes.
    let is_time =
        |p: &Part, c: char| matches!(p, Part::Date(x, _) | Part::Elapsed(x, _) if *x == c);
    let dated: Vec<usize> = (0..out.parts.len())
        .filter(|n| matches!(out.parts[*n], Part::Date(..) | Part::Elapsed(..)))
        .collect();
    for (k, n) in dated.iter().enumerate() {
        if let Part::Date('m', count) = out.parts[*n] {
            let before = k > 0 && is_time(&out.parts[dated[k - 1]], 'h');
            let after = dated
                .get(k + 1)
                .is_some_and(|x| is_time(&out.parts[*x], 's'));
            if count < 3 && (before || after) {
                out.parts[*n] = Part::Minutes(count);
            }
        }
    }
    out
}

fn sections(code: &str) -> Vec<Section> {
    let chars: Vec<char> = code.chars().collect();
    let mut out = Vec::new();
    let (mut start, mut at) = (0, 0);
    let mut closing = None;
    while at < chars.len() {
        let c = chars[at];
        match (closing, c) {
            (Some(end), _) if end == c => closing = None,
            (None, '"') => closing = Some('"'),
            (None, '[') => closing = Some(']'),
            (None, '\\') => at += 1,
            (None, ';') => {
                out.push(section(&chars[start..at]));
                start = at + 1;
            }
            _ => {}
        }
        at += 1;
    }
    out.push(section(&chars[start.min(chars.len())..]));
    out
}

/// Rounds as one does on paper: `2.675` becomes `2.68`, although no such number exists in a
/// computer.
pub fn round_to(value: f64, places: i32) -> f64 {
    if !(-300..=300).contains(&places) {
        return if places > 0 { value } else { 0.0 };
    }
    let scale = 10_f64.powi(places.abs());
    let scaled = if places >= 0 {
        value * scale
    } else {
        value / scale
    };
    if !scaled.is_finite() || scaled.abs() > 1e15 {
        return value;
    }
    let whole = (scaled.abs() * (1.0 + 4.0 * f64::EPSILON)).round();
    let back = if places >= 0 {
        whole / scale
    } else {
        whole * scale
    };
    back.copysign(value)
}

fn trimmed(text: &str) -> &str {
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        text
    }
}

/// A number in the format `General`: as many digits as there is room for.
pub fn general(value: f64) -> String {
    if value == 0.0 {
        return "0".into();
    }
    let size = value.abs().log10().floor() as i32;
    if (-5..11).contains(&size) {
        let places = (9 - size.max(0)).clamp(0, 9 + 5) as usize;
        let text = format!("{:.places$}", round_to(value, places as i32));
        let text = trimmed(&text);
        return if text == "-0" { "0" } else { text }.to_string();
    }
    let (digits, power) = power_of_ten(value.abs(), 1, 5);
    let sign = if value < 0.0 { "-" } else { "" };
    let mark = if power < 0 { '-' } else { '+' };
    format!("{sign}{}E{mark}{:02}", trimmed(&digits), power.abs())
}

/// Digits and exponent. `whole` is how many digits may stand before the point.
fn power_of_ten(value: f64, whole: i32, places: usize) -> (String, i32) {
    if value == 0.0 {
        return (format!("{:.places$}", 0.0), 0);
    }
    let mut power = value.log10().floor() as i32;
    let step = |power: i32| power.div_euclid(whole) * whole;
    let digits = |power: i32| {
        // In two steps, as the smallest numbers have no reciprocal.
        let half = power / 2;
        let small = value / 10_f64.powi(half) / 10_f64.powi(power - half);
        round_to(small, places as i32)
    };
    power = step(power);
    if digits(power) >= 10_f64.powi(whole) {
        power += whole;
    }
    (format!("{:.places$}", digits(power)), power)
}

/// The day and time of a number that counts days from the end of 1899.
pub fn moment_of(number: f64) -> Option<Moment> {
    if !(0.0..2_958_466.0).contains(&number) {
        return None;
    }
    let mut seconds = (number.fract() * 86_400.0).round() as u32;
    let mut days = number.floor() as i64;
    if seconds == 86_400 {
        (seconds, days) = (0, days + 1);
    }
    // Spreadsheets believe that 1900 was a leap year.
    let days = if days < 60 { days + 1 } else { days };
    let (year, month, day) = civil(days - 25_569);
    Some(Moment {
        hour: seconds / 3600,
        minute: seconds / 60 % 60,
        second: seconds % 60,
        ..Moment::day(year, month, day)?
    })
}

/// The calendar day this many days after the start of 1970.
fn civil(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year as i32, month as u32, day as u32)
}

/// The number for a day. Months and days may be out of range and then count on.
pub fn number_of_day(year: i32, month: i64, day: i64) -> f64 {
    let months = i64::from(year) * 12 + month - 1;
    let (y, m) = (months.div_euclid(12), months.rem_euclid(12) + 1);
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (m + 9) % 12;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + (153 * mp + 2) / 5;
    let days = era * 146_097 + doe - 719_468 + day - 1 + 25_569;
    (if days < 61 { days - 1 } else { days }) as f64
}

pub fn number_of(moment: Moment) -> f64 {
    let day = number_of_day(moment.year, i64::from(moment.month), i64::from(moment.day));
    let seconds = moment.hour * 3600 + moment.minute * 60 + moment.second;
    day + f64::from(seconds) / 86_400.0
}

fn is_date(section: &Section) -> bool {
    let mut parts = section.parts.iter();
    parts.any(|p| matches!(p, Part::Date(..) | Part::Minutes(_) | Part::Elapsed(..)))
}

/// Whether a format shows days or times.
pub fn shows_dates(code: &str) -> bool {
    sections(code).first().is_some_and(is_date)
}

fn dated(section: &Section, value: f64) -> Option<String> {
    let parts = &section.parts;
    // Places for parts of a second come as a point with zeros.
    let mut places = 0;
    for (n, part) in parts.iter().enumerate() {
        if *part == Part::Point {
            let zeros = parts[n + 1..].iter();
            places = zeros.take_while(|p| **p == Part::Digit('0')).count();
        }
    }
    let value = if places == 0 {
        (value * 86_400.0).round() / 86_400.0
    } else {
        value
    };
    let at = moment_of(value)?;
    let half = parts.iter().any(|p| matches!(p, Part::HalfDay(..)));
    let pad = |n: u32, count: usize| {
        if count > 1 {
            format!("{n:02}")
        } else {
            n.to_string()
        }
    };
    let mut out = String::new();
    let mut skip = 0;
    for part in parts {
        if skip > 0 {
            skip -= 1;
            continue;
        }
        match part {
            Part::Literal(text) => out.push_str(text),
            Part::Date('y', count) if *count < 3 => {
                let _ = write!(out, "{:02}", at.year % 100);
            }
            Part::Date('y', _) => {
                let _ = write!(out, "{:04}", at.year);
            }
            Part::Date('m', count) => {
                let name = MONTHS[at.month as usize - 1];
                match count {
                    1 | 2 => out += &pad(at.month, *count),
                    3 => out += &name[..3],
                    5 => out += &name[..1],
                    _ => out += name,
                }
            }
            Part::Date('d', count) => match count {
                1 | 2 => out += &pad(at.day, *count),
                3 => out += &WEEKDAYS[at.weekday()][..3],
                _ => out += WEEKDAYS[at.weekday()],
            },
            Part::Date('h', count) => {
                let hour = if half {
                    (at.hour + 11) % 12 + 1
                } else {
                    at.hour
                };
                out += &pad(hour, *count);
            }
            Part::Minutes(count) => out += &pad(at.minute, *count),
            Part::Date(_, count) => out += &pad(at.second, *count),
            Part::Elapsed(unit, count) => {
                let by = match unit {
                    'h' => 24.0,
                    'm' => 1_440.0,
                    _ => 86_400.0,
                };
                let whole = (value * by + 1e-7).floor();
                let _ = write!(out, "{whole:0count$.0}");
            }
            Part::HalfDay(am, pm) => out += if at.hour < 12 { am } else { pm },
            Part::Point if places > 0 => {
                let seconds = value.fract() * 86_400.0;
                let rest = format!("{:.places$}", seconds.fract());
                out += rest.trim_start_matches('0');
                skip = places;
            }
            Part::Point => out.push('.'),
            Part::Comma => out.push(','),
            Part::Slash => out.push('/'),
            Part::Percent => out.push('%'),
            Part::Digit(_) | Part::Exponent(_) | Part::General | Part::Text => {}
        }
    }
    Some(out)
}

/// The fraction closest to a number between 0 and 1.
fn fraction(value: f64, most: u32) -> (u32, u32) {
    let mut best = (0, 1);
    let mut miss = value;
    for below in 1..=most {
        let above = (value * f64::from(below)).round();
        let off = (value - above / f64::from(below)).abs();
        if off < miss - 1e-12 {
            (best, miss) = ((above as u32, below), off);
        }
    }
    best
}

fn with_fraction(parts: &[Part], value: f64) -> String {
    let slash = parts.iter().position(|p| *p == Part::Slash).unwrap_or(0);
    let below = parts[slash + 1..].iter();
    let below = below.take_while(|p| matches!(p, Part::Digit(_))).count();
    // A fixed number below, such as `# ?/8`
    let fixed = match parts.get(slash + 1) {
        Some(Part::Literal(text)) => text.trim().parse::<u32>().ok().filter(|n| *n > 0),
        _ => None,
    };
    let first = parts.iter().position(|p| matches!(p, Part::Digit(_)));
    let gap = parts[..slash]
        .iter()
        .rposition(|p| matches!(p, Part::Literal(_)));
    let has_whole = gap.is_some_and(|g| first.is_some_and(|f| f < g));
    let (whole, rest) = if has_whole {
        (value.floor(), value.fract())
    } else {
        (0.0, value)
    };
    let most = 10_u32.pow(below.clamp(1, 3) as u32) - 1;
    let (above, below) = match fixed {
        Some(n) => ((rest * f64::from(n)).round() as u32, n),
        None if has_whole => fraction(rest, most),
        None => {
            let (a, b) = fraction(rest.fract(), most);
            (a + rest.floor() as u32 * b, b)
        }
    };
    if has_whole && above == below {
        return format!("{:.0}", whole + 1.0);
    }
    if has_whole && above == 0 {
        return format!("{whole:.0}");
    }
    if has_whole && whole > 0.0 {
        format!("{whole:.0} {above}/{below}")
    } else {
        format!("{above}/{below}")
    }
}

fn numeric(section: &Section, value: f64) -> String {
    let parts = &section.parts;
    if parts.contains(&Part::Slash) {
        return with_fraction(parts, value);
    }
    let is_digit = |p: &Part| matches!(p, Part::Digit(_));
    let last = parts.iter().rposition(is_digit);
    let point = parts.iter().position(|p| *p == Part::Point);
    let power = parts.iter().position(|p| matches!(p, Part::Exponent(_)));
    let end = point.or(power).unwrap_or(parts.len());
    let whole = parts[..end].iter().filter(|p| is_digit(p)).count();
    let places = point.map_or(0, |at| {
        let to = power.unwrap_or(parts.len()).max(at);
        parts[at..to].iter().filter(|p| is_digit(p)).count()
    });
    let mut value = value;
    for (n, part) in parts.iter().enumerate() {
        match part {
            Part::Percent => value *= 100.0,
            // Commas after the last digit divide by thousands.
            Part::Comma
                if last.is_some_and(|l| {
                    n > l && parts[l..n].iter().all(|p| !matches!(p, Part::Literal(_)))
                }) =>
            {
                value /= 1000.0;
            }
            _ => {}
        }
    }
    let first = parts.iter().position(is_digit);
    let grouped = parts[..end].iter().enumerate().any(|(n, p)| {
        *p == Part::Comma && first.is_some_and(|f| f < n) && last.is_some_and(|l| n < l)
    });
    let (text, exponent) = match power {
        Some(_) => power_of_ten(value, whole.max(1) as i32, places),
        None => (format!("{:.places$}", round_to(value, places as i32)), 0),
    };
    let (before, after) = text.split_once('.').unwrap_or((&text, ""));
    let before = if before == "0" { "" } else { before };
    // The digits before the point fill their places from the right.
    let digits: Vec<char> = before.chars().collect();
    let mut left = digits.len();
    let mut seen = 0;
    let mut filled: Vec<String> = vec![String::new(); end];
    for n in (0..end).rev() {
        let Part::Digit(kind) = parts[n] else {
            continue;
        };
        let more = !parts[..n].iter().any(is_digit);
        let mut here = Vec::new();
        loop {
            let digit = if left > 0 {
                left -= 1;
                digits[left]
            } else if here.is_empty() && kind != '#' {
                if kind == '0' { '0' } else { ' ' }
            } else {
                break;
            };
            if grouped && seen > 0 && seen % 3 == 0 && digit != ' ' {
                here.push(',');
            }
            here.push(digit);
            seen += 1;
            if !more {
                break;
            }
        }
        filled[n] = here.into_iter().rev().collect();
    }
    let mut after = after.chars().collect::<Vec<char>>();
    let kinds: Vec<char> = parts[end..power.unwrap_or(parts.len()).max(end)]
        .iter()
        .filter_map(|p| match p {
            Part::Digit(kind) => Some(*kind),
            _ => None,
        })
        .collect();
    for n in (0..after.len()).rev() {
        match (after[n], kinds.get(n)) {
            ('0', Some('#')) => {
                after.pop();
            }
            ('0', Some('?')) => after[n] = ' ',
            _ => break,
        }
    }
    let mut out = String::new();
    let mut after = after.into_iter();
    for (n, part) in parts.iter().enumerate() {
        match part {
            Part::Literal(text) => out.push_str(text),
            Part::Digit(_) if n < end => out.push_str(&filled[n]),
            Part::Digit(_) if power.is_none_or(|p| n < p) => out.extend(after.next()),
            Part::Point if point == Some(n) => out.push('.'),
            Part::Percent => out.push('%'),
            Part::General => out.push_str(&general(value)),
            Part::Exponent(plus) => {
                out.push('E');
                if exponent < 0 {
                    out.push('-');
                } else if *plus {
                    out.push('+');
                }
                let wide = parts[n..].iter().filter(|p| is_digit(p)).count();
                let _ = write!(out, "{:0wide$}", exponent.abs());
            }
            _ => {}
        }
    }
    out
}

/// What a cell with this value and format shows.
pub fn show(value: &Value, code: &str) -> Shown {
    let sections = sections(code);
    let count = sections.len();
    let plain = |text: String| Shown { text, color: None };
    let number = match value {
        Value::Empty => return Shown::default(),
        Value::Bool(on) => return plain(if *on { "TRUE" } else { "FALSE" }.into()),
        Value::Error(fault) => return plain(fault.name().into()),
        Value::Text(text) => {
            let own = sections.get(3).or_else(|| {
                let last = sections.last()?;
                last.parts.contains(&Part::Text).then_some(last)
            });
            let Some(section) = own else {
                return plain(text.clone());
            };
            let mut out = String::new();
            for part in &section.parts {
                match part {
                    Part::Literal(more) => out.push_str(more),
                    Part::Text | Part::General => out.push_str(text),
                    _ => {}
                }
            }
            return Shown {
                text: out,
                color: section.color,
            };
        }
        Value::Number(n) => *n,
    };
    let holds = |(sign, to): &(String, f64)| match sign.as_str() {
        ">" => number > *to,
        "<" => number < *to,
        ">=" => number >= *to,
        "<=" => number <= *to,
        "<>" => number != *to,
        _ => number == *to,
    };
    let numbers = count.min(3);
    let conditions = sections[..numbers].iter().any(|s| s.when.is_some());
    let (at, own_sign) = if conditions {
        let found = (0..numbers).find(|n| sections[*n].when.as_ref().is_some_and(holds));
        let open = (0..numbers).find(|n| sections[*n].when.is_none());
        let Some(at) = found.or(open) else {
            return plain("#".repeat(8));
        };
        // A sign that the condition implies is left out.
        let implied =
            matches!(&sections[at].when, Some((s, to)) if s.starts_with('<') && *to <= 0.0);
        (at, implied)
    } else if number < 0.0 && count > 1 {
        (1, true)
    } else if number == 0.0 && count > 2 {
        (2, true)
    } else {
        (0, false)
    };
    let section = &sections[at];
    if section.parts.is_empty() && count == 1 {
        return plain(general(number));
    }
    let text = if is_date(section) {
        // Days before 1900 cannot be shown.
        dated(section, number).unwrap_or_else(|| "#".repeat(8))
    } else if section.parts == [Part::Text] {
        general(number)
    } else {
        let text = numeric(section, number.abs());
        let is_zero = !text.contains(|c: char| ('1'..='9').contains(&c));
        if number < 0.0 && !own_sign && !is_zero {
            format!("-{text}")
        } else {
            text
        }
    };
    Shown {
        text,
        color: section.color,
    }
}

/// Changes how many places after the point a format shows.
pub fn with_places(code: &str, more: bool, now: &str) -> String {
    let code = if code.is_empty() || code.eq_ignore_ascii_case("general") {
        // As many places as there are to be seen
        let places = now.split_once('.').map_or(0, |(_, rest)| {
            rest.chars().take_while(char::is_ascii_digit).count()
        });
        if places == 0 {
            "0".to_string()
        } else {
            format!("0.{}", "0".repeat(places))
        }
    } else {
        code.to_string()
    };
    let change = |part: &str| -> String {
        let Some(last) = part.rfind(['0', '#', '?']) else {
            return part.to_string();
        };
        match part.find('.') {
            Some(point) if point < last => {
                let places = part[point + 1..]
                    .chars()
                    .take_while(|c| "0#?".contains(*c))
                    .count();
                let end = point + 1 + places;
                if more {
                    format!("{}0{}", &part[..end], &part[end..])
                } else if places <= 1 {
                    format!("{}{}", &part[..point], &part[end..])
                } else {
                    format!("{}{}", &part[..end - 1], &part[end..])
                }
            }
            _ if more => {
                let end = part.find(['E', 'e']).unwrap_or(last + 1).min(last + 1);
                format!("{}.0{}", &part[..end], &part[end..])
            }
            _ => part.to_string(),
        }
    };
    code.split(';').map(change).collect::<Vec<_>>().join(";")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(value: f64, code: &str) -> String {
        show(&Value::Number(value), code).text
    }

    #[test]
    fn numbers_look_as_their_format_says() {
        for (value, code, wanted) in [
            (1234.5, "General", "1234.5"),
            (0.1 + 0.2, "General", "0.3"),
            (1e15, "General", "1E+15"),
            (-1.25e-7, "General", "-1.25E-07"),
            (1234.5, "0", "1235"),
            (2.675, "0.00", "2.68"),
            (1_234_567.891, "#,##0.00", "1,234,567.89"),
            (0.5, "#,##0", "1"),
            (0.0, "#,##0", "0"),
            (0.0, "#", ""),
            (12.0, "#,##0", "12"),
            (-1234.0, "#,##0", "-1,234"),
            (-1234.0, "#,##0_);(#,##0)", "(1,234)"),
            (1234.0, "#,##0_);(#,##0)", "1,234 "),
            (0.256, "0%", "26%"),
            (0.256, "0.0%", "25.6%"),
            (1234.5, "\"$\"#,##0.00", "$1,234.50"),
            (1234.5, "#,##0.00\\ [$€-407]", "1,234.50 €"),
            (12_345.678, "0.00E+00", "1.23E+04"),
            (0.000_123, "0.0E+0", "1.2E-4"),
            (0.0, "0.00E+00", "0.00E+00"),
            (1_500_000.0, "0.0,,\"M\"", "1.5M"),
            (5.0, "000", "005"),
            (5_551_234.0, "000-0000", "555-1234"),
            (2.5, "# ?/?", "2 1/2"),
            (0.333, "# ??/??", "1/3"),
            (1.5, "0.0##", "1.5"),
            (-3.0, "0;\"minus \"0;\"none\"", "minus 3"),
            (0.0, "0;\"minus \"0;\"none\"", "none"),
            (-0.001, "0.00", "0.00"),
            (150.0, "[>100]\"much\";[<=100]\"little\"", "much"),
            (-4.0, "0.0;[Red]0.0", "4.0"),
        ] {
            assert_eq!(number(value, code), wanted, "{value} as {code}");
        }
        let red = show(&Value::Number(-4.0), "0.0;[Red]0.0");
        assert_eq!(red.color, Some(Color::rgb(0xFF, 0, 0)));
        let text = show(&Value::Text("ab".into()), "0;-0;0;\"<\"@\">\"");
        assert_eq!(text.text, "<ab>");
    }

    #[test]
    fn days_and_times() {
        let day = number_of_day(2026, 12, 31);
        for (value, code, wanted) in [
            (day, "m/d/yyyy", "12/31/2026"),
            (day, "d-mmm-yy", "31-Dec-26"),
            (day, "dddd, mmmm dd, yyyy", "Thursday, December 31, 2026"),
            (day + 0.75, "h:mm AM/PM", "6:00 PM"),
            (day + 0.5 + 1.0 / 1440.0, "hh:mm:ss", "12:01:00"),
            (day, "yyyy\\-mm\\-dd", "2026-12-31"),
            (1.5, "[h]:mm", "36:00"),
            (0.000_015, "mm:ss.0", "00:01.3"),
            (day, "[$-409]mmm\\ yyyy;@", "Dec 2026"),
        ] {
            assert_eq!(number(value, code), wanted, "{value} as {code}");
        }
        for n in [1.0, 59.0, 61.0, 1000.0, 46_387.0, 2_958_465.0] {
            assert_eq!(number_of(moment_of(n).unwrap()), n);
        }
        assert_eq!(number_of_day(1900, 1, 1), 1.0);
        assert_eq!(number_of_day(1900, 3, 1), 61.0);
        assert_eq!(number_of_day(2026, 14, 0), number_of_day(2027, 1, 31));
        assert_eq!(number(-1.0, "m/d/yyyy"), "########");
        assert!(shows_dates("[h]:mm") && !shows_dates("\"day\" 0"));
    }

    #[test]
    fn places_are_added_and_taken_away() {
        assert_eq!(with_places("General", true, "12"), "0.0");
        assert_eq!(with_places("General", false, "1.25"), "0.0");
        assert_eq!(with_places("#,##0.00", true, ""), "#,##0.000");
        assert_eq!(with_places("0.0%", false, ""), "0%");
        assert_eq!(with_places("0", false, ""), "0");
        assert_eq!(
            with_places("#,##0_);(#,##0)", true, ""),
            "#,##0.0_);(#,##0.0)"
        );
    }
}
