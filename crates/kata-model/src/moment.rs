//! Dates and times as fields and date pickers show them.

/// A day of the Gregorian calendar with a time.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Moment {
    pub year: i32,
    /// From 1
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

pub const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

pub const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

impl Moment {
    pub fn day(year: i32, month: u32, day: u32) -> Option<Self> {
        let fits = (1..=9999).contains(&year)
            && (1..=12).contains(&month)
            && (1..=days_in_month(year, month)).contains(&day);
        fits.then_some(Self {
            year,
            month,
            day,
            ..Self::default()
        })
    }

    /// Days since the first of January of the year 1, which was a Monday.
    fn number(self) -> i64 {
        let years = i64::from(self.year - 1);
        let before = years * 365 + years / 4 - years / 100 + years / 400;
        let months = (1..self.month).map(|m| i64::from(days_in_month(self.year, m)));
        before + months.sum::<i64>() + i64::from(self.day) - 1
    }

    /// Zero is Sunday.
    pub fn weekday(self) -> usize {
        ((self.number() + 1) % 7) as usize
    }

    /// The same day in another month, or its last one.
    pub fn plus_months(self, months: i32) -> Self {
        let all = self.year * 12 + self.month as i32 - 1 + months;
        let (year, month) = (all.div_euclid(12), all.rem_euclid(12) as u32 + 1);
        let year = year.clamp(1, 9999);
        Self {
            year,
            month,
            day: self.day.min(days_in_month(year, month)),
            ..self
        }
    }

    /// `2026-12-29T00:00:00Z`
    pub fn stamp(self) -> String {
        let Self {
            year,
            month,
            day,
            hour,
            minute,
            second,
        } = self;
        format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
    }

    /// Reads a day the way people write it. `3/4/2026` is a day in March.
    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        let (date, time) = match text.split_once(['T', ' ']) {
            Some((date, time)) if date.contains(['-', '/', '.']) => (date, time),
            _ => (text, ""),
        };
        let numbers: Vec<&str> = date.split(['-', '/', '.']).collect();
        let mut out = if let [a, b, c] = numbers.as_slice()
            && let (Ok(a), Ok(b), Ok(c)) = (a.parse::<i32>(), b.parse::<i32>(), c.parse::<i32>())
        {
            let year = |y: i32| match y {
                0..=49 => 2000 + y,
                50..=99 => 1900 + y,
                _ => y,
            };
            let positive = |n: i32| u32::try_from(n).unwrap_or(0);
            if numbers[0].len() == 4 {
                Self::day(a, positive(b), positive(c))?
            } else if date.contains('.') || a > 12 {
                Self::day(year(c), positive(b), positive(a))?
            } else {
                Self::day(year(c), positive(a), positive(b))?
            }
        } else {
            Self::read_words(text)?
        };
        let time = time.trim_end_matches('Z');
        let mut parts = time.split([':', '.', '+']).map(|p| p.trim().parse::<u32>());
        if let Some(Ok(hour)) = parts.next() {
            out.hour = hour.min(23);
            out.minute = parts.next().and_then(Result::ok).unwrap_or(0).min(59);
            out.second = parts.next().and_then(Result::ok).unwrap_or(0).min(59);
        }
        Some(out)
    }

    /// `29 December 2026` or `December 29, 2026`
    fn read_words(text: &str) -> Option<Self> {
        let (mut month, mut day, mut year) = (None, None, None);
        for word in text.split([' ', ',', '.']).filter(|w| !w.is_empty()) {
            let lower = word.to_lowercase();
            let named = |m: &str| lower.len() >= 3 && m.to_lowercase().starts_with(&lower);
            if let Some(at) = MONTHS.iter().position(|m| named(m)) {
                month = Some(at as u32 + 1);
            } else if let Ok(n) = lower
                .trim_end_matches(|c: char| c.is_ascii_alphabetic())
                .parse::<u32>()
            {
                if n > 31 {
                    year = Some(n);
                } else {
                    day = day.or(Some(n));
                }
            } else if !WEEKDAYS.iter().any(|m| named(m)) {
                return None;
            }
        }
        Self::day(i32::try_from(year?).ok()?, month?, day.unwrap_or(1))
    }

    /// The date the way a Word picture such as `dddd, d MMMM yyyy` asks for.
    pub fn show(self, picture: &str) -> String {
        let mut out = String::new();
        let mut rest = picture;
        let has_half = picture.to_lowercase().contains("am/pm");
        while let Some(c) = rest.chars().next() {
            if rest.to_lowercase().starts_with("am/pm") {
                out.push_str(if self.hour < 12 { "AM" } else { "PM" });
                rest = &rest["am/pm".len()..];
                continue;
            }
            if c == '\'' {
                let quoted = rest[1..].split('\'').next().unwrap_or("");
                out.push_str(quoted);
                rest = rest.get(quoted.len() + 2..).unwrap_or("");
                continue;
            }
            let len = rest.chars().take_while(|x| *x == c).count();
            let month = MONTHS[(self.month.clamp(1, 12) - 1) as usize];
            let weekday = WEEKDAYS[self.weekday()];
            let half = match self.hour % 12 {
                0 => 12,
                hour => hour,
            };
            let number = |n: u32| {
                if len == 1 {
                    n.to_string()
                } else {
                    padded(n, 2)
                }
            };
            match (c, len) {
                ('y' | 'Y', 1 | 2) => out += &padded(self.year % 100, 2),
                ('y' | 'Y', _) => out += &padded(self.year, 4),
                ('M', 1 | 2) => out.push_str(&number(self.month)),
                ('M', 3) => out.push_str(&month[..3]),
                ('M', _) => out.push_str(month),
                ('d' | 'D', 1 | 2) => out.push_str(&number(self.day)),
                ('d' | 'D', 3) => out.push_str(&weekday[..3]),
                ('d' | 'D', _) => out.push_str(weekday),
                ('H', _) if !has_half => out.push_str(&number(self.hour)),
                ('h' | 'H', _) => out.push_str(&number(half)),
                ('m', _) => out.push_str(&number(self.minute)),
                ('s', _) => out.push_str(&number(self.second)),
                _ => out.extend(std::iter::repeat_n(c, len)),
            }
            rest = &rest[len * c.len_utf8()..];
        }
        out
    }
}

fn padded(n: impl std::fmt::Display, width: usize) -> String {
    format!("{n:0>width$}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_are_read_and_shown() {
        let day = Moment::day(2026, 12, 29).unwrap();
        assert_eq!(day.weekday(), 2);
        assert_eq!(day.show("dddd, d MMMM yyyy"), "Tuesday, 29 December 2026");
        assert_eq!(day.show("MM/dd/yy 'at' h:mm AM/PM"), "12/29/26 at 12:00 AM");
        for text in [
            "2026-12-29",
            "2026-12-29T00:00:00Z",
            "12/29/2026",
            "29/12/2026",
            "29.12.26",
            "December 29, 2026",
            "Tue, 29 Dec 2026",
        ] {
            assert_eq!(Moment::read(text), Some(day), "{text}");
        }
        for text in ["", "tomorrow", "2026-02-30", "13/13/2026", "12"] {
            assert_eq!(Moment::read(text), None, "{text}");
        }
        assert_eq!(
            Moment::read("2026-12-29 14:05").unwrap().show("H:mm"),
            "14:05"
        );
        let last = Moment::day(2024, 1, 31).unwrap().plus_months(1);
        assert_eq!((last.month, last.day), (2, 29));
        assert_eq!(day.plus_months(1).year, 2027);
    }
}
