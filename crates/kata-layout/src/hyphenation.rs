//! Where words can be divided at the end of a line, found with Liang's patterns.
//!
//! The patterns for English are part of Kata. Those for other languages come from the
//! dictionaries that are installed on the computer.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};

const ENGLISH: &str = include_str!("hyph-en-us.tex");

#[derive(Default)]
struct Patterns {
    /// Letters, and the value before each of them and after the last one.
    values: HashMap<Box<str>, Box<[u8]>>,
    exceptions: HashMap<Box<str>, Vec<usize>>,
    longest: usize,
    /// Letters that have to stay together at the start and the end of a word.
    ends: (usize, usize),
}

impl Patterns {
    fn add(&mut self, pattern: &str) {
        let mut letters = String::new();
        let mut values = vec![0_u8];
        for c in pattern.chars() {
            if let Some(digit) = c.to_digit(10) {
                if let Some(last) = values.last_mut() {
                    *last = digit as u8;
                }
            } else {
                letters.push(c);
                values.push(0);
            }
        }
        self.longest = self.longest.max(values.len() - 1);
        self.values.insert(letters.into(), values.into());
    }

    fn from_tex(text: &str) -> Self {
        let mut own = Self {
            ends: (2, 3),
            ..Self::default()
        };
        let mut part = "";
        for line in text.lines() {
            let line = line.split('%').next().unwrap_or_default().trim();
            match line {
                "\\patterns{" | "\\hyphenation{" => part = line,
                "}" => part = "",
                "" => {}
                _ if part == "\\patterns{" => line.split_whitespace().for_each(|p| own.add(p)),
                _ if part == "\\hyphenation{" => {
                    let mut at = 0;
                    let mut places = Vec::new();
                    for piece in line.split('-') {
                        at += piece.len();
                        places.push(at);
                    }
                    places.pop();
                    own.exceptions.insert(line.replace('-', "").into(), places);
                }
                _ => {}
            }
        }
        own
    }

    /// Reads a `hyph_*.dic` file, as `LibreOffice` and others install them.
    fn from_dic(bytes: &[u8]) -> Self {
        let is_utf8 = bytes
            .get(..5)
            .is_some_and(|b| b.eq_ignore_ascii_case(b"UTF-8"));
        let text: String = if is_utf8 {
            String::from_utf8_lossy(bytes).into_owned()
        } else {
            bytes.iter().map(|b| char::from(*b)).collect()
        };
        let mut own = Self {
            ends: (2, 2),
            ..Self::default()
        };
        for line in text.lines().skip(1).map(str::trim) {
            let mut words = line.split_whitespace();
            let first = words.next().unwrap_or_default();
            let number = words.next().and_then(|n| n.parse().ok());
            match (first, number) {
                ("LEFTHYPHENMIN", Some(n)) => own.ends.0 = n,
                ("RIGHTHYPHENMIN", Some(n)) => own.ends.1 = n,
                // Words that change their spelling when divided, and settings.
                _ if first.is_empty() || first.contains(['/', '%', '#']) => {}
                _ if first.chars().any(char::is_uppercase) => {}
                _ => own.add(first),
            }
        }
        own
    }

    /// Offsets in bytes at which `word` can be divided.
    fn divide(&self, word: &str) -> Vec<usize> {
        let mut starts: Vec<usize> = word.char_indices().map(|(at, _)| at).collect();
        starts.push(word.len());
        let count = starts.len() - 1;
        let (left, right) = (self.ends.0.max(1), self.ends.1.max(1));
        if count < left + right {
            return Vec::new();
        }
        let lower: Vec<char> = word
            .chars()
            .map(|c| c.to_lowercase().next().unwrap_or(c))
            .collect();
        let plain: String = lower.iter().collect();
        if let Some(places) = self.exceptions.get(plain.as_str()) {
            return places.clone();
        }
        let dotted: Vec<char> = std::iter::once('.')
            .chain(lower)
            .chain(std::iter::once('.'))
            .collect();
        let mut best = vec![0_u8; dotted.len() + 1];
        let mut piece = String::new();
        for from in 0..dotted.len() {
            piece.clear();
            for c in dotted[from..].iter().take(self.longest) {
                piece.push(*c);
                if let Some(values) = self.values.get(piece.as_str()) {
                    for (n, value) in values.iter().enumerate() {
                        best[from + n] = best[from + n].max(*value);
                    }
                }
            }
        }
        (left..=count - right)
            .filter(|n| best[n + 1] % 2 == 1)
            .map(|n| starts[n])
            .collect()
    }
}

static KNOWN: LazyLock<Mutex<HashMap<String, Option<Arc<Patterns>>>>> =
    LazyLock::new(Mutex::default);

fn folders() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = [
        "/usr/share/hyphen",
        "/usr/local/share/hyphen",
        "/usr/share/myspell/dicts",
        "/Library/Spelling",
    ]
    .map(PathBuf::from)
    .into();
    if let Some(home) = std::env::var_os("HOME") {
        out.insert(0, PathBuf::from(home).join(".local/share/hyphen"));
    }
    out
}

fn installed(lang: &str) -> Option<Patterns> {
    let short = lang.split('_').next()?;
    for folder in folders() {
        let Ok(files) = std::fs::read_dir(&folder) else {
            continue;
        };
        let mut names: Vec<PathBuf> = files.flatten().map(|f| f.path()).collect();
        names.sort();
        let stem = |path: &PathBuf| {
            let name = path.file_name()?.to_str()?;
            Some(
                name.strip_prefix("hyph_")?
                    .strip_suffix(".dic")?
                    .to_string(),
            )
        };
        let exact = names.iter().find(|p| stem(p).as_deref() == Some(lang));
        let near = || {
            let same = |p: &&PathBuf| stem(p).is_some_and(|s| s.split('_').next() == Some(short));
            names.iter().find(same)
        };
        if let Some(path) = exact.or_else(near) {
            return std::fs::read(path).ok().map(|b| Patterns::from_dic(&b));
        }
    }
    None
}

fn patterns(lang: &str) -> Option<Arc<Patterns>> {
    let lang = lang.replace('-', "_");
    let mut known = KNOWN.lock().ok()?;
    let entry = known.entry(lang).or_insert_with_key(|lang| {
        let own = installed(lang).or_else(|| {
            let english = lang.is_empty() || lang.starts_with("en");
            english.then(|| Patterns::from_tex(ENGLISH))
        });
        own.map(Arc::new)
    });
    entry.clone()
}

/// Whether words of a language can be divided on this computer.
pub fn has_language(lang: &str) -> bool {
    patterns(lang).is_some()
}

/// Offsets in bytes at which a word can be divided.
pub fn divide(word: &str, lang: &str) -> Vec<usize> {
    patterns(lang).map_or_else(Vec::new, |p| p.divide(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(word: &str) -> String {
        let english = Patterns::from_tex(ENGLISH);
        let mut out = word.to_string();
        for at in english.divide(word).into_iter().rev() {
            out.insert(at, '-');
        }
        out
    }

    #[test]
    fn english_words_are_divided_as_in_tex() {
        for word in [
            "hy-phen-ation",
            "com-puter",
            "al-go-rithm",
            "Doc-u-ment",
            "ta-ble",
            "project",
            "word",
        ] {
            assert_eq!(shown(&word.replace('-', "")), word);
        }
    }

    #[test]
    fn reads_installed_dictionaries() {
        let dic =
            Patterns::from_dic("UTF-8\nLEFTHYPHENMIN 2\nRIGHTHYPHENMIN 2\n1ka\nä1n\n".as_bytes());
        assert_eq!(dic.divide("lokaki"), vec![2]);
        assert_eq!(dic.divide("häno"), vec![3]);
    }
}
