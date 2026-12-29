//! Reads the dictionaries that Linux, `LibreOffice` and macOS use (`.aff` and `.dic` files).
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Nothing sensible is larger; protects against reading something else by accident.
const MAX_FILE: u64 = 64 << 20;

type Flag = u32;

#[derive(Clone, Copy, Debug, Default)]
enum FlagKind {
    #[default]
    Char,
    Long,
    Number,
}

#[derive(Clone, Debug)]
struct Affix {
    flag: Flag,
    /// May be combined with an affix at the other end of the word.
    cross: bool,
    strip: String,
    add: String,
    condition: Vec<Class>,
    /// Flags of the word this affix makes, for a second suffix.
    flags: Vec<Flag>,
}

/// One position of a condition such as `[^aeiou]y`.
#[derive(Clone, Debug)]
struct Class {
    chars: Vec<char>,
    negated: bool,
}

impl Class {
    fn matches(&self, c: char) -> bool {
        self.chars.contains(&c) != self.negated
    }
}

fn parse_condition(text: &str) -> Vec<Class> {
    let mut out = Vec::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        out.push(match c {
            '.' => Class {
                chars: Vec::new(),
                negated: true,
            },
            '[' => {
                let mut class: Vec<char> = chars.by_ref().take_while(|c| *c != ']').collect();
                let negated = class.first() == Some(&'^');
                if negated {
                    class.remove(0);
                }
                Class {
                    chars: class,
                    negated,
                }
            }
            c => Class {
                chars: vec![c],
                negated: false,
            },
        });
    }
    out
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Dictionary {
    words: HashMap<String, Vec<Flag>>,
    /// Affixes that may be combined with one at the other end.
    cross: HashSet<(bool, Flag)>,
    /// By their last (suffix) or first (prefix) character; those that add nothing under `None`.
    suffixes: HashMap<Option<char>, Vec<Affix>>,
    prefixes: HashMap<Option<char>, Vec<Affix>>,
    letters: Vec<char>,
    flag_kind: FlagKind,
    aliases: Vec<Vec<Flag>>,
    forbidden: Option<Flag>,
    need_affix: Option<Flag>,
    only_in_compound: Option<Flag>,
    no_suggest: Option<Flag>,
    /// Languages such as German that write compounds as one word.
    compounds: bool,
}

fn read_text(path: &Path) -> Option<Vec<u8>> {
    let size = std::fs::metadata(path).ok()?.len();
    (size <= MAX_FILE).then(|| std::fs::read(path).ok())?
}

/// `None` for the encodings that are not supported.
fn decode(bytes: &[u8], encoding: &str) -> Option<String> {
    match encoding.to_ascii_uppercase().replace('-', "").as_str() {
        "UTF8" => Some(String::from_utf8_lossy(bytes).into_owned()),
        "ISO88591" => Some(bytes.iter().map(|b| char::from(*b)).collect()),
        "ISO885915" => Some(bytes.iter().map(|b| latin9(*b)).collect()),
        _ => None,
    }
}

fn latin9(b: u8) -> char {
    match b {
        0xA4 => '€',
        0xA6 => 'Š',
        0xA8 => 'š',
        0xB4 => 'Ž',
        0xB8 => 'ž',
        0xBC => 'Œ',
        0xBD => 'œ',
        0xBE => 'Ÿ',
        b => char::from(b),
    }
}

impl Dictionary {
    pub fn load(aff: &Path) -> Option<Self> {
        let rules = read_text(aff)?;
        let words = read_text(&aff.with_extension("dic"))?;
        let head = String::from_utf8_lossy(&rules);
        let encoding = head
            .lines()
            .find_map(|l| l.trim_start_matches('\u{feff}').strip_prefix("SET "))
            .map_or("ISO8859-1", str::trim)
            .to_string();
        Some(Self::parse(
            &decode(&rules, &encoding)?,
            &decode(&words, &encoding)?,
        ))
    }

    fn parse_flags(&self, text: &str) -> Vec<Flag> {
        if !self.aliases.is_empty()
            && let Ok(n) = text.parse::<usize>()
        {
            let alias = n.checked_sub(1).and_then(|i| self.aliases.get(i));
            return alias.cloned().unwrap_or_default();
        }
        self.plain_flags(text)
    }

    fn plain_flags(&self, text: &str) -> Vec<Flag> {
        match self.flag_kind {
            FlagKind::Char => text.chars().map(u32::from).collect(),
            FlagKind::Number => text
                .split(',')
                .filter_map(|n| n.trim().parse().ok())
                .collect(),
            FlagKind::Long => {
                let chars: Vec<u32> = text.chars().map(u32::from).collect();
                let (pairs, _) = chars.as_chunks::<2>();
                pairs
                    .iter()
                    .map(|[a, b]| (a << 16) | (b & 0xFFFF))
                    .collect()
            }
        }
    }

    pub fn parse(rules: &str, words: &str) -> Self {
        let mut d = Self::default();
        let first_flag = |d: &Self, text: Option<&&str>| {
            let flags = text.map(|t| d.plain_flags(t));
            flags.and_then(|f| f.first().copied())
        };
        let mut alias_header = true;
        for line in rules.lines() {
            let line = line.trim_start_matches('\u{feff}');
            let parts: Vec<&str> = line.split_whitespace().collect();
            match parts.first().copied() {
                Some("FLAG") => {
                    d.flag_kind = match parts.get(1).copied() {
                        Some("long") => FlagKind::Long,
                        Some("num") => FlagKind::Number,
                        _ => FlagKind::Char,
                    };
                }
                Some("AF") => {
                    // The first one says how many there are.
                    if !std::mem::take(&mut alias_header) {
                        let flags = parts.get(1).map(|f| d.plain_flags(f));
                        d.aliases.push(flags.unwrap_or_default());
                    }
                }
                Some("TRY") => {
                    d.letters = parts
                        .get(1)
                        .map(|s| s.chars().collect())
                        .unwrap_or_default();
                }
                Some("FORBIDDENWORD") => d.forbidden = first_flag(&d, parts.get(1)),
                Some("NEEDAFFIX" | "PSEUDOROOT") => d.need_affix = first_flag(&d, parts.get(1)),
                Some("ONLYINCOMPOUND") => d.only_in_compound = first_flag(&d, parts.get(1)),
                Some("NOSUGGEST") => d.no_suggest = first_flag(&d, parts.get(1)),
                Some("COMPOUNDFLAG" | "COMPOUNDBEGIN" | "COMPOUNDEND") => d.compounds = true,
                Some(kind @ ("PFX" | "SFX")) if parts.len() >= 4 => {
                    d.add_affix(kind == "SFX", &parts);
                }
                _ => {}
            }
        }
        for line in words.lines().skip(1) {
            let entry = line.split('\t').next().unwrap_or("").trim();
            if entry.is_empty() || entry.starts_with('#') {
                continue;
            }
            // Descriptions such as `po:noun` follow after a space.
            let entry = entry.split(' ').next().unwrap_or(entry);
            let (word, flags) = entry.split_once('/').unwrap_or((entry, ""));
            let flags = if flags.is_empty() {
                Vec::new()
            } else {
                d.parse_flags(flags)
            };
            d.words.entry(word.to_string()).or_default().extend(flags);
        }
        d
    }

    fn add_affix(&mut self, is_suffix: bool, parts: &[&str]) {
        let Some(&flag) = self.plain_flags(parts[1]).first() else {
            return;
        };
        // The first line of a group: `SFX D Y 4`
        if parts.len() == 4 && matches!(parts[2], "Y" | "N") {
            if parts[2] == "Y" {
                self.cross.insert((is_suffix, flag));
            }
            return;
        }
        let (add, flags) = parts[3].split_once('/').unwrap_or((parts[3], ""));
        let zero = |s: &str| {
            if s == "0" {
                String::new()
            } else {
                s.to_string()
            }
        };
        let affix = Affix {
            flag,
            cross: self.cross.contains(&(is_suffix, flag)),
            strip: zero(parts[2]),
            add: zero(add),
            condition: parse_condition(parts.get(4).copied().unwrap_or(".")),
            flags: if flags.is_empty() {
                Vec::new()
            } else {
                self.parse_flags(flags)
            },
        };
        let key = if is_suffix {
            affix.add.chars().next_back()
        } else {
            affix.add.chars().next()
        };
        let table = if is_suffix {
            &mut self.suffixes
        } else {
            &mut self.prefixes
        };
        table.entry(key).or_default().push(affix);
    }

    fn stem_has(&self, stem: &str, wanted: &[Flag]) -> bool {
        self.words.get(stem).is_some_and(|flags| {
            wanted.iter().all(|f| flags.contains(f)) && !self.is_forbidden(flags)
        })
    }

    fn is_forbidden(&self, flags: &[Flag]) -> bool {
        self.forbidden.is_some_and(|f| flags.contains(&f))
    }

    /// Words from which a suffix may have made `word`.
    fn without_suffix<'a>(&'a self, word: &'a str) -> impl Iterator<Item = (String, &'a Affix)> {
        let last = word.chars().next_back();
        let tables = [self.suffixes.get(&last), self.suffixes.get(&None)];
        tables.into_iter().flatten().flatten().filter_map(move |a| {
            let stem = word.strip_suffix(a.add.as_str())?;
            let stem = format!("{stem}{}", a.strip);
            let mut chars = stem.chars().rev();
            let fits = a
                .condition
                .iter()
                .rev()
                .all(|class| chars.next().is_some_and(|c| class.matches(c)));
            (fits && !stem.is_empty()).then_some((stem, a))
        })
    }

    fn without_prefix<'a>(&'a self, word: &'a str) -> impl Iterator<Item = (String, &'a Affix)> {
        let first = word.chars().next();
        let tables = [self.prefixes.get(&first), self.prefixes.get(&None)];
        tables.into_iter().flatten().flatten().filter_map(move |a| {
            let stem = word.strip_prefix(a.add.as_str())?;
            let stem = format!("{}{stem}", a.strip);
            let mut chars = stem.chars();
            let fits = a
                .condition
                .iter()
                .all(|class| chars.next().is_some_and(|c| class.matches(c)));
            (fits && !stem.is_empty()).then_some((stem, a))
        })
    }

    fn with_suffix(&self, word: &str, also: Option<&Affix>) -> bool {
        self.without_suffix(word).any(|(stem, a)| {
            let mut wanted = vec![a.flag];
            if let Some(prefix) = also {
                if !(a.cross && prefix.cross) {
                    return false;
                }
                wanted.push(prefix.flag);
            }
            // A second suffix on top of the first
            self.stem_has(&stem, &wanted)
                || self
                    .without_suffix(&stem)
                    .any(|(root, b)| b.flags.contains(&a.flag) && self.stem_has(&root, &[b.flag]))
        })
    }

    fn is_exact(&self, word: &str) -> bool {
        if let Some(flags) = self.words.get(word) {
            if self.is_forbidden(flags) {
                return false;
            }
            let partial = [self.need_affix, self.only_in_compound];
            if !partial.iter().flatten().any(|f| flags.contains(f)) {
                return true;
            }
        }
        self.with_suffix(word, None)
            || self.without_prefix(word).any(|(stem, a)| {
                self.stem_has(&stem, &[a.flag]) || self.with_suffix(&stem, Some(a))
            })
    }

    /// Lenient: two or three known words of some length make a compound.
    fn is_compound(&self, word: &str, parts: usize) -> bool {
        const MIN: usize = 3;
        let ends = word.char_indices().map(|(i, _)| i).skip(MIN);
        ends.filter(|&i| word[i..].chars().count() >= MIN).any(|i| {
            let (left, right) = word.split_at(i);
            let known = |part: &str| self.is_exact(part) || self.is_exact(&capitalized(part));
            // A linking s, as in "Arbeitszimmer"
            let left_known = known(left) || left.strip_suffix('s').is_some_and(known);
            left_known && (known(right) || (parts > 2 && self.is_compound(right, parts - 1)))
        })
    }

    pub fn contains(&self, word: &str) -> bool {
        let word = word.replace('\u{2019}', "'");
        let lower = word.to_lowercase();
        let starts_big = word.chars().next().is_some_and(char::is_uppercase);
        self.is_exact(&word)
            || (starts_big && (self.is_exact(&lower) || self.is_exact(&capitalized(&lower))))
            || (self.compounds && self.is_compound(&lower, 3))
    }

    /// Words one change away, then listed words two changes away.
    pub fn near(&self, word: &str) -> Vec<String> {
        let word = word.replace('\u{2019}', "'").to_lowercase();
        let chars: Vec<char> = word.chars().collect();
        let letters: Vec<char> = if self.letters.is_empty() {
            ('a'..='z').collect()
        } else {
            let lower = self.letters.iter().filter(|c| !c.is_uppercase());
            lower.copied().collect()
        };
        let mut found: Vec<String> = Vec::new();
        let mut offer = |candidate: Vec<char>| {
            let text: String = candidate.into_iter().collect();
            let text = if self.is_exact(&text) {
                text
            } else if self.is_exact(&capitalized(&text)) {
                capitalized(&text)
            } else {
                return;
            };
            let rude = self.no_suggest.is_some_and(|f| {
                self.words
                    .get(&text)
                    .is_some_and(|flags| flags.contains(&f))
            });
            if !rude && !found.contains(&text) {
                found.push(text);
            }
        };
        for i in 1..chars.len() {
            let mut c = chars.clone();
            c.swap(i - 1, i);
            offer(c);
        }
        for i in 0..chars.len() {
            for &l in &letters {
                let mut c = chars.clone();
                c[i] = l;
                offer(c);
            }
        }
        for i in 0..=chars.len() {
            for &l in &letters {
                let mut c = chars.clone();
                c.insert(i, l);
                offer(c);
            }
        }
        for i in 0..chars.len() {
            let mut c = chars.clone();
            c.remove(i);
            offer(c);
        }
        found
    }

    /// Words as they are listed, without endings.
    pub fn listed(&self) -> impl Iterator<Item = &String> {
        let hidden = [self.forbidden, self.no_suggest, self.only_in_compound];
        self.words
            .iter()
            .filter(move |(_, flags)| !hidden.iter().flatten().any(|f| flags.contains(f)))
            .map(|(word, _)| word)
    }
}

fn capitalized(word: &str) -> String {
    let mut chars = word.chars();
    let first = chars.next().map(|c| c.to_uppercase().to_string());
    first.unwrap_or_default() + chars.as_str()
}

fn folders() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(paths) = std::env::var_os("DICPATH") {
        out.extend(std::env::split_paths(&paths));
    }
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        out.push(home.join(".local/share/hunspell"));
        out.push(home.join("Library/Spelling"));
    }
    let shared = [
        "/usr/share/hunspell",
        "/usr/share/myspell",
        "/usr/share/myspell/dicts",
        "/usr/local/share/hunspell",
        "/Library/Spelling",
    ];
    out.extend(shared.iter().map(PathBuf::from));
    out
}

/// The installed dictionary for a language such as `en-US`. A name without a country takes any.
pub(crate) fn find_installed(lang: &str) -> Option<Dictionary> {
    let safe = lang.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if !safe || lang.is_empty() {
        return None;
    }
    let name = lang.replace('-', "_");
    for folder in folders() {
        let exact = [name.as_str(), lang, lang.split('-').next().unwrap_or(lang)];
        let mut files: Vec<PathBuf> = exact
            .iter()
            .map(|n| folder.join(format!("{n}.aff")))
            .collect();
        if !lang.contains('-') {
            let entries = std::fs::read_dir(&folder).into_iter().flatten().flatten();
            let mut others: Vec<PathBuf> = entries
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "aff"))
                .filter(|p| {
                    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                    stem.starts_with(&format!("{lang}_"))
                })
                .collect();
            others.sort();
            files.extend(others);
        }
        if let Some(d) = files
            .iter()
            .filter(|f| f.is_file())
            .find_map(|f| Dictionary::load(f))
        {
            return Some(d);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES: &str = "SET UTF-8\nTRY abcdefghijklmnopqrstuvwxyz'\nFORBIDDENWORD !\nNOSUGGEST ?\n\
        PFX U Y 1\nPFX U 0 un .\n\
        SFX D Y 4\nSFX D 0 ed [aeiou]y\nSFX D 0 d e\nSFX D y ied [^aeiou]y\nSFX D 0 ed [^ey]\n\
        SFX L Y 1\nSFX L 0 able/N .\nSFX N N 1\nSFX N 0 ness .\n";
    const WORDS: &str =
        "8\nwalk/DL\ntie/DU\ncarry/D\nParis\nisn't\nbad/!\nrude/?\nplay/D\tpo:verb\n";

    #[test]
    fn endings_prefixes_and_capitals() {
        let d = Dictionary::parse(RULES, WORDS);
        for good in [
            "walk",
            "walked",
            "Walked",
            "walkable",
            "walkableness",
            "tied",
            "untie",
            "untied",
            "carried",
            "Paris",
            "isn't",
            "isn\u{2019}t",
            "played",
            "rude",
        ] {
            assert!(d.contains(good), "{good}");
        }
        for wrong in [
            "walkd", "carryed", "paris", "unwalk", "bad", "walkness", "xyz",
        ] {
            assert!(!d.contains(wrong), "{wrong}");
        }
        assert_eq!(d.near("wlak"), ["walk"]);
        assert_eq!(d.near("pari"), ["Paris"]);
        assert_eq!(d.near("rud"), [] as [std::string::String; 0]);
    }

    #[test]
    fn numbered_flags_aliases_and_compounds() {
        let rules = "SET UTF-8\nFLAG num\nCOMPOUNDFLAG 7\nAF 2\nAF 101,7\nAF 7\n\
            SFX 101 Y 1\nSFX 101 0 e .\n";
        let d = Dictionary::parse(rules, "3\nTisch/1\nLampe/2\nArbeit/2\n");
        for good in [
            "Tisch",
            "Tische",
            "Tischlampe",
            "Arbeitstisch",
            "Arbeitstischlampe",
        ] {
            assert!(d.contains(good), "{good}");
        }
        assert!(!d.contains("Tischlamp"));
    }
}
