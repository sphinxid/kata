//! Words with a similar meaning: from the thesaurus files of the computer (as `LibreOffice` and
//! others install them), or else from the lists for English that are part of Kata: a short one with
//! the most usual words, and `WordNet`. `assets/make_thesaurus.py` says how the second is written.

use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use flate2::read::GzDecoder;

/// One meaning of a word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meaning {
    /// Kind of word and first synonym
    pub name: String,
    pub words: Vec<String>,
}

/// Words of a line mean the same. `n`, `v`, `a` and `r` are nouns, verbs, adjectives and adverbs.
const GROUPS: &str = include_str!("thesaurus_en.txt");

/// `WordNet`, unpacked when a word is looked up for the first time.
fn word_net() -> &'static str {
    static PACKED: &[u8] = include_bytes!("../assets/thesaurus.txt.gz");
    static TEXT: OnceLock<String> = OnceLock::new();
    TEXT.get_or_init(|| {
        let mut text = String::new();
        if let Err(why) = GzDecoder::new(PACKED).read_to_string(&mut text) {
            tracing::error!("The thesaurus cannot be read: {why}");
        }
        text
    })
}

/// Whether there is a thesaurus for this language.
pub fn has_thesaurus(lang: &str) -> bool {
    is_english(lang) || installed(lang).is_some()
}

fn is_english(lang: &str) -> bool {
    lang.split(['-', '_']).next() == Some("en")
}

/// The meanings of a word, or none if it is not known.
pub fn synonyms(word: &str, lang: &str) -> Vec<Meaning> {
    let word = word.trim().to_lowercase();
    if word.is_empty() {
        return Vec::new();
    }
    for candidate in base_forms(&word, lang) {
        let found = installed(lang)
            .and_then(|files| look_up(&files.0, &files.1, &candidate))
            .filter(|m| !m.is_empty())
            .or_else(|| is_english(lang).then(|| built_in(&candidate)));
        if let Some(found) = found.filter(|m| !m.is_empty()) {
            return found;
        }
    }
    Vec::new()
}

/// The word itself, then what it may be derived from.
fn base_forms(word: &str, lang: &str) -> Vec<String> {
    let mut out = vec![word.to_string()];
    if is_english(lang) {
        // "went"
        let forms = word_net().lines().rev().map_while(|l| l.strip_prefix("x "));
        for line in forms {
            let mut words = line.split(',');
            if words.next() == Some(word) {
                out.extend(words.map(str::to_owned));
            }
        }
        for (end, instead) in [
            ("ies", "y"),
            ("es", ""),
            ("s", ""),
            ("ied", "y"),
            ("ed", ""),
            ("ed", "e"),
            ("ing", ""),
            ("ing", "e"),
            ("ier", "y"),
            ("iest", "y"),
            ("er", ""),
            ("er", "e"),
            ("est", ""),
            ("est", "e"),
        ] {
            if let Some(stem) = word.strip_suffix(end).filter(|s| s.len() > 2) {
                out.push(format!("{stem}{instead}"));
                // "stopped"
                let mut chars = stem.chars().rev();
                if chars.next() == chars.next() && end != "s" {
                    out.push(stem[..stem.len() - 1].to_string());
                }
            }
        }
    }
    out
}

/// What the two lists for English say.
fn built_in(word: &str) -> Vec<Meaning> {
    let mut out = from_list(word);
    for meaning in from_word_net(word) {
        match out.iter_mut().find(|m| m.name == meaning.name) {
            Some(known) => {
                for word in meaning.words {
                    if !known.words.contains(&word) {
                        known.words.push(word);
                    }
                }
            }
            None => out.push(meaning),
        }
    }
    out
}

/// The most usual meaning comes first.
fn from_word_net(word: &str) -> Vec<Meaning> {
    let mut found = Vec::new();
    for line in word_net().lines() {
        let Some((kind, rest)) = line.split_once(' ') else {
            continue;
        };
        let mut groups = rest.split('|');
        let own = groups.next().unwrap_or("").split(',');
        let own = own.map(|w| w.split_once(':').unwrap_or((w, "0")));
        let Some((_, count)) = own.clone().find(|(w, _)| w.eq_ignore_ascii_case(word)) else {
            continue;
        };
        if kind == "x" {
            continue;
        }
        let own = own.map(|(w, _)| w);
        let words = own.chain(groups.flat_map(|g| g.split(',')));
        let words = words.filter(|w| !w.is_empty() && !w.eq_ignore_ascii_case(word));
        let words: Vec<String> = words.map(str::to_owned).collect();
        if let Some(first) = words.first() {
            let name = format!("({}) {first}", kind_name(kind));
            found.push((count.parse::<u32>().unwrap_or(0), Meaning { name, words }));
        }
    }
    found.sort_by_key(|(count, _)| Reverse(*count));
    found.into_iter().map(|(_, meaning)| meaning).collect()
}

fn kind_name(kind: &str) -> &'static str {
    match kind {
        "n" => "noun",
        "v" => "verb",
        "a" => "adj",
        _ => "adv",
    }
}

fn from_list(word: &str) -> Vec<Meaning> {
    let mut out = Vec::new();
    for line in GROUPS.lines() {
        let Some((kind, words)) = line.split_once(' ') else {
            continue;
        };
        let words: Vec<&str> = words.split(',').map(str::trim).collect();
        if !words.contains(&word) {
            continue;
        }
        let others = words.iter().filter(|w| **w != word);
        let others: Vec<String> = others.map(ToString::to_string).collect();
        out.push(Meaning {
            name: format!("({}) {}", kind_name(kind), others[0]),
            words: others,
        });
    }
    out
}

fn folders() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = [
        "/usr/share/mythes",
        "/usr/share/myspell/dicts",
        "/usr/share/myspell",
        "/usr/local/share/mythes",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    for office in [
        "/usr/lib/libreoffice/share/extensions",
        "/opt/libreoffice/share/extensions",
        "/Applications/LibreOffice.app/Contents/Resources/extensions",
        "C:\\Program Files\\LibreOffice\\share\\extensions",
    ] {
        let entries = std::fs::read_dir(office).into_iter().flatten().flatten();
        out.extend(entries.map(|e| e.path()));
    }
    out
}

/// Index and data of the thesaurus for a language.
fn installed(lang: &str) -> Option<(PathBuf, PathBuf)> {
    let safe = lang.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if !safe || lang.is_empty() {
        return None;
    }
    let name = lang.replace('-', "_");
    let short = lang.split('-').next().unwrap_or(lang).to_string();
    for folder in folders() {
        let entries = std::fs::read_dir(&folder).into_iter().flatten().flatten();
        let mut files: Vec<PathBuf> = entries.map(|e| e.path()).collect();
        files.sort();
        for wanted in [format!("th_{name}"), format!("th_{short}")] {
            let index = files.iter().find(|p| {
                let file = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
                file.starts_with(&wanted) && p.extension().is_some_and(|x| x == "idx")
            });
            if let Some(index) = index {
                let data = index.with_extension("dat");
                if data.is_file() {
                    return Some((index.clone(), data));
                }
            }
        }
    }
    None
}

fn decoded(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => bytes.iter().map(|b| char::from(*b)).collect(),
    }
}

/// Reads an entry of a `MyThes` file.
fn look_up(index: &Path, data: &Path, word: &str) -> Option<Vec<Meaning>> {
    let bytes = std::fs::read(index).ok()?;
    let place = bytes.split(|b| *b == b'\n').find_map(|line| {
        let line = decoded(line);
        let (entry, at) = line.trim_end().rsplit_once('|')?;
        (entry == word).then(|| at.parse::<u64>().ok())?
    })?;
    let mut file = std::fs::File::open(data).ok()?;
    file.seek(SeekFrom::Start(place)).ok()?;
    let mut lines = BufReader::new(file.take(200_000)).split(b'\n');
    let head = decoded(&lines.next()?.ok()?);
    let count: usize = head.trim_end().rsplit_once('|')?.1.parse().ok()?;
    let mut out = Vec::new();
    for line in lines.take(count.min(60)) {
        let line = decoded(&line.ok()?);
        let mut parts = line.trim_end().split('|');
        let kind = parts.next().unwrap_or("").trim().to_string();
        let mut seen = BTreeSet::new();
        let words = parts.map(str::trim).filter(|w| !w.is_empty() && *w != word);
        // "(generic term)" and the like are remarks about the word.
        let words: Vec<String> = words
            .filter(|w| !w.contains("(antonym)"))
            .map(|w| w.split(" (").next().unwrap_or(w).to_string())
            .filter(|w| seen.insert(w.clone()))
            .collect();
        if let Some(first) = words.first() {
            out.push(Meaning {
                name: format!("{kind} {first}").trim().to_string(),
                words,
            });
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_list_is_in_order() {
        for line in GROUPS.lines() {
            let (kind, words) = line.split_once(' ').unwrap();
            assert!(["n", "v", "a", "r"].contains(&kind), "{line}");
            let words: Vec<&str> = words.split(',').map(str::trim).collect();
            assert!(words.len() >= 3 && !words.contains(&""), "{line}");
            let mut unique = words.clone();
            unique.sort_unstable();
            unique.dedup();
            assert_eq!(unique.len(), words.len(), "{line}");
        }
        assert!(
            from_list("important")
                .iter()
                .any(|m| m.words.contains(&"significant".into()))
        );
        assert!(base_forms("stopped", "en-US").contains(&"stop".into()));
    }

    #[test]
    fn usual_words_are_known() {
        let words = "house car water computer run walk write think happy beautiful quickly never \
                     document letter meeting customer children went better bigger happiest cities";
        for word in words.split_whitespace() {
            assert!(!synonyms(word, "en-US").is_empty(), "{word}");
        }
        let has = |word: &str, other: &str| {
            let found = synonyms(word, "en-GB");
            found.iter().any(|m| m.words.iter().any(|w| w == other))
        };
        assert!(has("car", "automobile"));
        assert!(has("Went", "travel"));
        assert!(!has("car", "car"));
        assert_eq!(synonyms("xyzzy", "en-US"), []);
        assert_eq!(synonyms(",", "en-US"), []);
    }

    #[test]
    fn usual_meanings_come_first() {
        assert_eq!(from_word_net("car")[0].name, "(noun) auto");
    }

    #[test]
    fn other_languages_do_not_get_english_words() {
        assert!(has_thesaurus("en-AU"));
        assert!(!has_thesaurus("xx-XX"));
        assert_eq!(synonyms("gift", "xx-XX"), []);
    }

    #[test]
    fn files_of_other_programs_are_read() {
        let folder = std::env::temp_dir().join(format!("kata-thesaurus-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let data =
            "UTF-8\nbig|2\n(adj)|large|great (similar term)|small (antonym)\n(adv)|boastfully\n";
        std::fs::write(folder.join("t.dat"), data).unwrap();
        std::fs::write(folder.join("t.idx"), "UTF-8\n1\nbig|6\n").unwrap();
        let found = look_up(&folder.join("t.idx"), &folder.join("t.dat"), "big").unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(found[0].words, ["large", "great"]);
        assert_eq!(found[1].name, "(adv) boastfully");
    }
}
