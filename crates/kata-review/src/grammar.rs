//! Simple rules of grammar and typing that need no dictionary.

use kata_model::{Document, InlineKind, Paragraph, RevisionKind};
use kata_primitives::NodeId;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrammarRule {
    RepeatedWord,
    ExtraSpace,
    SpaceBeforeSign,
    MissingSpace,
    SentenceStart,
    Article,
    WordChoice,
}

impl GrammarRule {
    pub fn title(self) -> &'static str {
        match self {
            Self::RepeatedWord => "Repeated word",
            Self::ExtraSpace => "Extra space",
            Self::SpaceBeforeSign => "Space before a punctuation mark",
            Self::MissingSpace => "Missing space",
            Self::SentenceStart => "Capital letter at the start of a sentence",
            Self::Article => "\"a\" or \"an\"",
            Self::WordChoice => "Word choice",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrammarIssue {
    pub paragraph: NodeId,
    pub start: usize,
    pub end: usize,
    pub rule: GrammarRule,
    /// What belongs there instead.
    pub better: String,
}

/// Words that are often repeated for a reason.
const MAY_REPEAT: [&str; 6] = ["that", "had", "is", "very", "bye", "no"];
const ABBREVIATIONS: [&str; 26] = [
    "e.g", "i.e", "etc", "vs", "mr", "mrs", "ms", "dr", "prof", "st", "no", "vol", "fig", "p",
    "pp", "ca", "approx", "inc", "ltd", "co", "cf", "al", "ch", "sec", "eq", "dept",
];
/// Mistakes that are words themselves, and what is meant. All in small letters.
const CONFUSED: [(&str, &str); 14] = [
    ("could of", "could have"),
    ("should of", "should have"),
    ("would of", "would have"),
    ("must of", "must have"),
    ("might of", "might have"),
    ("alot of", "a lot of"),
    ("more then", "more than"),
    ("less then", "less than"),
    ("rather then", "rather than"),
    ("better then", "better than"),
    ("in regards to", "in regard to"),
    ("for all intensive purposes", "for all intents and purposes"),
    ("your welcome", "you're welcome"),
    ("irregardless", "regardless"),
];

pub fn check_grammar(doc: &Document) -> Vec<GrammarIssue> {
    let mut out = Vec::new();
    for id in doc.all_editable_paragraph_ids() {
        if let Some(p) = doc.paragraph(id) {
            check_paragraph(doc, p, &mut out);
        }
    }
    out
}

fn check_paragraph(doc: &Document, p: &Paragraph, out: &mut Vec<GrammarIssue>) {
    // Other things than text, and deleted text, stop every rule.
    let mut text = String::new();
    for run in &p.runs {
        let deleted = run.revision.as_ref();
        let deleted = deleted.is_some_and(|r| r.kind == RevisionKind::Delete);
        match &run.content {
            InlineKind::Text(t) if !deleted => text.push_str(t),
            other => text.extend(std::iter::repeat_n('\u{1}', other.logical_len())),
        }
    }
    let lang = p
        .runs
        .first()
        .and_then(|r| doc.resolve_run_props(p.id, &r.props));
    let english = lang.is_none_or(|r| r.lang.starts_with("en"));
    // French puts a space before some signs.
    let french = lang_is(doc, p, "fr");
    for (start, end, rule, better) in check_text(&text, english, french) {
        out.push(GrammarIssue {
            paragraph: p.id,
            start,
            end,
            rule,
            better,
        });
    }
}

fn lang_is(doc: &Document, p: &Paragraph, wanted: &str) -> bool {
    let first = p.runs.first();
    let props = first.and_then(|r| doc.resolve_run_props(p.id, &r.props));
    props.is_some_and(|r| r.lang.starts_with(wanted))
}

type Found = (usize, usize, GrammarRule, String);

fn check_text(text: &str, english: bool, french: bool) -> Vec<Found> {
    let mut out = Vec::new();
    let words: Vec<(usize, &str)> = text.unicode_word_indices().collect();
    spaces(text, french, &mut out);
    for pair in words.windows(2) {
        let ((a_at, a), (b_at, b)) = (pair[0], pair[1]);
        let between = &text[a_at + a.len()..b_at];
        let only_space = !between.is_empty() && between.chars().all(|c| c == ' ');
        if only_space
            && a.to_lowercase() == b.to_lowercase()
            && a.chars().all(char::is_alphabetic)
            && !MAY_REPEAT.contains(&a.to_lowercase().as_str())
            // Names such as "Duran Duran"
            && !(b.starts_with(char::is_uppercase) && a.starts_with(char::is_uppercase))
        {
            let end = b_at + b.len();
            out.push((a_at, end, GrammarRule::RepeatedWord, a.to_string()));
        }
        if english && only_space && matches!(a, "a" | "A" | "an" | "An") {
            let vowel = starts_with_vowel_sound(b);
            let has_n = a.len() == 2;
            if let Some(vowel) = vowel.filter(|v| *v != has_n) {
                let better = match (a.starts_with('A'), vowel) {
                    (true, true) => "An",
                    (true, false) => "A",
                    (false, true) => "an",
                    (false, false) => "a",
                };
                out.push((a_at, a_at + a.len(), GrammarRule::Article, better.into()));
            }
        }
    }
    sentence_starts(text, &words, &mut out);
    if english {
        let lower = text.to_ascii_lowercase();
        for (wrong, right) in CONFUSED {
            for (at, _) in lower.match_indices(wrong) {
                let end = at + wrong.len();
                let joined = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
                if joined(lower[..at].chars().next_back()) || joined(lower[end..].chars().next()) {
                    continue;
                }
                let mut better = right.to_string();
                if text[at..].starts_with(char::is_uppercase) {
                    better = capital(&better);
                }
                out.push((at, end, GrammarRule::WordChoice, better));
            }
        }
    }
    out.sort_by_key(|f| (f.0, f.1));
    // One place, one remark.
    let mut last = 0;
    out.retain(|f| {
        let free = f.0 >= last;
        if free {
            last = f.1;
        }
        free
    });
    out
}

fn capital(word: &str) -> String {
    let mut chars = word.chars();
    let first = chars.next().map(|c| c.to_uppercase().to_string());
    first.unwrap_or_default() + chars.as_str()
}

fn spaces(text: &str, french: bool, out: &mut Vec<Found>) {
    let first = text.len() - text.trim_start().len();
    let mut at = first;
    while let Some(found) = text[at..].find(' ') {
        let start = at + found;
        let end = start + text[start..].bytes().take_while(|b| *b == b' ').count();
        let next = text[end..].chars().next();
        let sign = matches!(next, Some(',' | '.' | ';' | ':' | '!' | '?' | ')' | ']'));
        // Not before ".5", "..." or a smiley.
        let after = text[end..].chars().nth(1);
        let lone = after.is_none_or(|c| c == ' ' || c == '\u{1}');
        if sign && lone && !(french && matches!(next, Some(';' | ':' | '!' | '?'))) {
            out.push((start, end, GrammarRule::SpaceBeforeSign, String::new()));
        } else if end - start > 1 && next.is_some_and(|c| c != '\u{1}') {
            // Two spaces between sentences are a habit of some people, several ones an indent.
            let before = text[..start].chars().next_back();
            if end - start == 2 && !matches!(before, Some('.' | '!' | '?' | ':' | '\u{1}')) {
                out.push((start, end, GrammarRule::ExtraSpace, " ".into()));
            }
        }
        at = end;
    }
    // "one,two" and "end.Next"
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    for w in chars.windows(4) {
        let [(_, a), (_, b), (at, sign), (_, next)] = [w[0], w[1], w[2], w[3]];
        let words = a.is_lowercase() && b.is_lowercase();
        let missing = match sign {
            ',' | ';' => next.is_alphabetic(),
            '.' | '!' | '?' => next.is_uppercase(),
            _ => false,
        };
        // Not in addresses such as "www.Example.com"
        let word = text[..at].rsplit(' ').next().unwrap_or("");
        let rest = text[at + 1..].split(' ').next().unwrap_or("");
        let address = word.contains(['/', '@', '.'])
            || rest.contains(['/', '@'])
            || rest.trim_end_matches(['.', ',', ';', ':']).contains('.');
        if words && missing && !address {
            out.push((at, at + 1, GrammarRule::MissingSpace, format!("{sign} ")));
        }
    }
}

fn sentence_starts(text: &str, words: &[(usize, &str)], out: &mut Vec<Found>) {
    for pair in words.windows(2) {
        let ((a_at, a), (b_at, b)) = (pair[0], pair[1]);
        let between = &text[a_at + a.len()..b_at];
        let ends = between.starts_with(['.', '!', '?'])
            && between[1..].chars().all(|c| c == ' ')
            && between.len() > 1;
        let known = a.contains('.') || ABBREVIATIONS.contains(&a.to_lowercase().as_str());
        let initial = a.chars().count() == 1;
        let small = b.chars().next().is_some_and(char::is_lowercase);
        // Names such as "iPhone"
        let odd = b.chars().skip(1).any(char::is_uppercase);
        let number = a.chars().all(|c| c.is_ascii_digit());
        if ends && small && !odd && !known && !initial && !number {
            let end = b_at + b.len();
            out.push((b_at, end, GrammarRule::SentenceStart, capital(b)));
        }
    }
}

/// `None` if one cannot know, as with abbreviations and numbers.
fn starts_with_vowel_sound(word: &str) -> Option<bool> {
    let lower = word.to_lowercase();
    if word.chars().count() < 2 || word.chars().all(char::is_uppercase) {
        return None;
    }
    let silent = ["hour", "honest", "honor", "honour", "heir"];
    if silent.iter().any(|s| lower.starts_with(s)) {
        return Some(true);
    }
    let like_you = [
        "uni", "use", "usa", "usu", "uti", "eu", "ewe", "ubiq", "ura", "uro", "one", "once",
    ];
    let but = ["unin", "unim", "unid", "unill"];
    if like_you.iter().any(|s| lower.starts_with(s)) && !but.iter().any(|s| lower.starts_with(s)) {
        return Some(false);
    }
    let first = lower.chars().next()?;
    first
        .is_ascii_alphabetic()
        .then_some(matches!(first, 'a' | 'e' | 'i' | 'o' | 'u'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corrected(text: &str) -> String {
        let mut out = text.to_string();
        for (start, end, _, better) in check_text(text, true, false).into_iter().rev() {
            out.replace_range(start..end, &better);
        }
        out
    }

    #[test]
    fn mistakes_are_corrected() {
        for (wrong, right) in [
            ("This is the the end.", "This is the end."),
            ("Too  much room", "Too much room"),
            ("Wait , please !", "Wait, please!"),
            ("One,two and end.Next", "One, two and end. Next"),
            ("It ended. then we left.", "It ended. Then we left."),
            ("A apple and an car", "An apple and a car"),
            ("an university, a hour", "a university, an hour"),
            ("You should of come", "You should have come"),
            ("Could of been", "Could have been"),
        ] {
            assert_eq!(corrected(wrong), right);
        }
    }

    #[test]
    fn good_text_is_left_alone() {
        for text in [
            "I know that that is so. She had had enough.",
            "See e.g. page 3, i.e. the last one, etc. and so on.",
            "Duran Duran played at 9.30 p.m. and left.",
            "Two spaces.  After a sentence.",
            "Write to a@b.com or www.Example.com, please.",
            "An uninteresting uniform, a European, a one-off.",
            "A value of .5 or ... or :-) or 3.5",
            "1. first item",
            "An FBI agent, a UN report",
            "    An indented line",
        ] {
            assert_eq!(corrected(text), text);
        }
    }
}
