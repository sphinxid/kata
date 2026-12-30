//! What Kata puts right while typing: `AutoCorrect` and `AutoFormat` As You Type.

use std::collections::{BTreeMap, BTreeSet};

use kata_model::{
    BorderSpec, BorderStyle, CellBorders, ColorValue, DocOp, DocPos, ListRef, RunProps, Selection,
    Transaction, UnderlineStyle, VerticalAlign,
};
use kata_primitives::{Color, EighthPt, NodeId};
use serde::{Deserialize, Serialize};

use crate::controller::AppController;

/// Wrong spellings and signs with what replaces them.
const ENTRIES: &[(&str, &str)] = &[
    ("(c)", "©"),
    ("(r)", "®"),
    ("(tm)", "™"),
    ("...", "…"),
    ("-->", "→"),
    ("<--", "←"),
    ("==>", "⇒"),
    ("<==", "⇐"),
    ("<=>", "⇔"),
    (":)", "☺"),
    (":-)", "☺"),
    (":(", "☹"),
    (":-(", "☹"),
    ("--", "—"),
    ("abotu", "about"),
    ("abscence", "absence"),
    ("accomodate", "accommodate"),
    ("accross", "across"),
    ("acheive", "achieve"),
    ("acn", "can"),
    ("adn", "and"),
    ("adress", "address"),
    ("agian", "again"),
    ("ahppen", "happen"),
    ("alot", "a lot"),
    ("alwasy", "always"),
    ("alwyas", "always"),
    ("amoung", "among"),
    ("apparant", "apparent"),
    ("aquire", "acquire"),
    ("arguement", "argument"),
    ("aslo", "also"),
    ("asthe", "as the"),
    ("atthe", "at the"),
    ("baout", "about"),
    ("beacuse", "because"),
    ("becasue", "because"),
    ("becuase", "because"),
    ("beleive", "believe"),
    ("belive", "believe"),
    ("bve", "be"),
    ("calender", "calendar"),
    ("cant", "can't"),
    ("catagory", "category"),
    ("cna", "can"),
    ("comittee", "committee"),
    ("commitee", "committee"),
    ("concensus", "consensus"),
    ("couldnt", "couldn't"),
    ("definately", "definitely"),
    ("definatly", "definitely"),
    ("didnt", "didn't"),
    ("diffrent", "different"),
    ("doens't", "doesn't"),
    ("doesnt", "doesn't"),
    ("dont", "don't"),
    ("embarass", "embarrass"),
    ("enviroment", "environment"),
    ("excercise", "exercise"),
    ("existance", "existence"),
    ("experiance", "experience"),
    ("familar", "familiar"),
    ("feild", "field"),
    ("finaly", "finally"),
    ("foriegn", "foreign"),
    ("fro example", "for example"),
    ("freind", "friend"),
    ("goverment", "government"),
    ("gaurd", "guard"),
    ("hadnt", "hadn't"),
    ("hasnt", "hasn't"),
    ("havent", "haven't"),
    ("hte", "the"),
    ("i", "I"),
    ("i'd", "I'd"),
    ("i'll", "I'll"),
    ("i'm", "I'm"),
    ("i've", "I've"),
    ("im", "I'm"),
    ("immediatly", "immediately"),
    ("independant", "independent"),
    ("intresting", "interesting"),
    ("isnt", "isn't"),
    ("knowlege", "knowledge"),
    ("liason", "liaison"),
    ("libary", "library"),
    ("maintenence", "maintenance"),
    ("managment", "management"),
    ("millenium", "millennium"),
    ("neccessary", "necessary"),
    ("necesary", "necessary"),
    ("noticable", "noticeable"),
    ("nto", "not"),
    ("occassion", "occasion"),
    ("occured", "occurred"),
    ("occurence", "occurrence"),
    ("occurrance", "occurrence"),
    ("ot", "to"),
    ("ofthe", "of the"),
    ("oppertunity", "opportunity"),
    ("peice", "piece"),
    ("percieve", "perceive"),
    ("posession", "possession"),
    ("prefered", "preferred"),
    ("privelege", "privilege"),
    ("probaly", "probably"),
    ("publically", "publicly"),
    ("quater", "quarter"),
    ("reccomend", "recommend"),
    ("recieve", "receive"),
    ("recieved", "received"),
    ("recomend", "recommend"),
    ("refered", "referred"),
    ("relevent", "relevant"),
    ("rythm", "rhythm"),
    ("seige", "siege"),
    ("sentance", "sentence"),
    ("seperate", "separate"),
    ("shoudl", "should"),
    ("shouldnt", "shouldn't"),
    ("similiar", "similar"),
    ("sincerly", "sincerely"),
    ("speach", "speech"),
    ("succesful", "successful"),
    ("successfull", "successful"),
    ("suprise", "surprise"),
    ("taht", "that"),
    ("teh", "the"),
    ("tehy", "they"),
    ("thats", "that's"),
    ("theyre", "they're"),
    ("thier", "their"),
    ("thsi", "this"),
    ("tommorow", "tomorrow"),
    ("tomorow", "tomorrow"),
    ("truely", "truly"),
    ("tyhe", "the"),
    ("unforseen", "unforeseen"),
    ("untill", "until"),
    ("useing", "using"),
    ("usualy", "usually"),
    ("wasnt", "wasn't"),
    ("wierd", "weird"),
    ("whcih", "which"),
    ("whihc", "which"),
    ("wich", "which"),
    ("wiht", "with"),
    ("wont", "won't"),
    ("woudl", "would"),
    ("wouldnt", "wouldn't"),
    ("writting", "writing"),
    ("yera", "year"),
    ("youre", "you're"),
    ("yuo", "you"),
];
/// Words with a full stop that does not end a sentence.
const SHORT_WORDS: &[&str] = &[
    "a.", "abbr.", "acct.", "addn.", "adj.", "adv.", "al.", "amt.", "approx.", "apt.", "assn.",
    "assoc.", "ave.", "b.", "c.", "ca.", "cf.", "cm.", "co.", "corp.", "ct.", "d.", "dept.", "dr.",
    "e.", "e.g.", "ed.", "eq.", "est.", "etc.", "ext.", "f.", "fig.", "g.", "gen.", "gov.", "h.",
    "i.", "i.e.", "in.", "inc.", "j.", "jr.", "k.", "l.", "lab.", "lb.", "ltd.", "m.", "max.",
    "min.", "misc.", "mr.", "mrs.", "ms.", "n.", "no.", "nos.", "o.", "p.", "pp.", "prof.", "pt.",
    "q.", "qty.", "r.", "ref.", "rev.", "s.", "sec.", "sr.", "st.", "t.", "tel.", "u.", "univ.",
    "v.", "vol.", "vs.", "w.", "wt.", "x.", "y.", "z.",
];
const DAYS: [&str; 7] = [
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
];

/// The choices of the `AutoCorrect` dialog, with their names there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools)]
pub struct AutoCorrect {
    pub replace: bool,
    pub two_capitals: bool,
    pub sentences: bool,
    pub days: bool,
    pub quotes: bool,
    pub ordinals: bool,
    pub fractions: bool,
    pub dashes: bool,
    pub links: bool,
    pub lists: bool,
    pub borders: bool,
    /// Entries the user added or changed.
    pub added: BTreeMap<String, String>,
    /// Built-in entries that are not wanted.
    pub removed: BTreeSet<String>,
    /// Words in which two capitals at the start stay.
    pub capital_exceptions: BTreeSet<String>,
}

impl Default for AutoCorrect {
    fn default() -> Self {
        Self {
            replace: true,
            two_capitals: true,
            sentences: true,
            days: true,
            quotes: true,
            ordinals: true,
            fractions: true,
            dashes: true,
            links: true,
            lists: true,
            borders: true,
            added: BTreeMap::new(),
            removed: BTreeSet::new(),
            capital_exceptions: ["IDs", "PCs", "CDs", "TVs", "OKs"].map(String::from).into(),
        }
    }
}

/// A piece of the paragraph that gets another text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fix {
    pub start: usize,
    pub end: usize,
    pub text: String,
    /// Raises the text instead of replacing it.
    pub raise: bool,
}

impl Fix {
    fn new(start: usize, end: usize, text: impl Into<String>) -> Self {
        Self {
            start,
            end,
            text: text.into(),
            raise: false,
        }
    }
}

fn first_upper(word: &str) -> String {
    let mut letters = word.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

fn is_link(word: &str) -> bool {
    let rest = ["http://", "https://", "ftp://", "mailto:"];
    let long = rest
        .iter()
        .any(|p| word.len() > p.len() && word.starts_with(p));
    let dots = |s: &str| s.split('.').count() > 1 && s.split('.').all(|part| !part.is_empty());
    let mail = word
        .split_once('@')
        .is_some_and(|(name, host)| !name.is_empty() && !host.contains('@') && dots(host));
    long || (word.starts_with("www.") && word.len() > 4) || mail
}

impl AutoCorrect {
    /// Nothing but the list of replacements.
    pub fn only_words() -> Self {
        Self {
            two_capitals: false,
            sentences: false,
            days: false,
            quotes: false,
            ordinals: false,
            fractions: false,
            links: false,
            lists: false,
            borders: false,
            ..Self::default()
        }
    }

    /// All entries in use, in the order of the list.
    pub fn entries(&self) -> BTreeMap<String, String> {
        let own = self.added.iter().map(|(a, b)| (a.clone(), b.clone()));
        let built_in = ENTRIES.iter().filter(|(a, _)| !self.removed.contains(*a));
        let built_in = built_in.map(|(a, b)| ((*a).to_string(), (*b).to_string()));
        built_in.chain(own).collect()
    }

    pub fn add(&mut self, from: &str, to: &str) {
        self.removed.remove(from);
        if ENTRIES.contains(&(from, to)) {
            self.added.remove(from);
        } else {
            self.added.insert(from.to_string(), to.to_string());
        }
    }

    pub fn remove(&mut self, from: &str) {
        self.added.remove(from);
        if ENTRIES.iter().any(|(a, _)| *a == from) {
            self.removed.insert(from.to_string());
        }
    }

    fn replacement(&self, word: &str) -> Option<String> {
        let find = |word: &str| {
            let built_in = || {
                let found = ENTRIES.iter().find(|(a, _)| *a == word)?;
                (!self.removed.contains(word)).then(|| found.1.to_string())
            };
            self.added.get(word).cloned().or_else(built_in)
        };
        if let Some(exact) = find(word) {
            return Some(exact);
        }
        // "Teh" becomes "The".
        let lower = word.to_lowercase();
        let capital = word.chars().next().is_some_and(char::is_uppercase);
        let rest_small = word.chars().skip(1).all(|c| !c.is_uppercase());
        (capital && rest_small && word.chars().count() > 1)
            .then(|| find(&lower).map(|to| first_upper(&to)))?
    }

    /// Whether a sentence starts at the end of `before`.
    fn starts_sentence(before: &str) -> bool {
        let before = before.trim_end_matches(['"', '\'', '(', '[', '“', '‘', '«']);
        let text = before.trim_end();
        if text.is_empty() {
            return true;
        }
        if text.len() == before.len() {
            return false;
        }
        let end = text.trim_end_matches(['"', '\'', ')', ']', '”', '’', '»']);
        if !end.ends_with(['.', '!', '?']) || end.ends_with("...") {
            return false;
        }
        let word = end.rsplit(char::is_whitespace).next().unwrap_or(end);
        let word = word.trim_start_matches(['"', '\'', '(', '[', '“', '‘', '«']);
        !SHORT_WORDS.contains(&word.to_lowercase().as_str())
    }

    /// What to put right after `typed` was written at the end of `before`. The places are those
    /// in `before`, and `typed` itself is the character behind it.
    pub fn fix(&self, before: &str, typed: char) -> Option<Fix> {
        let at = before.len();
        if self.quotes && matches!(typed, '"' | '\'') {
            let opens = before
                .chars()
                .next_back()
                .is_none_or(|c| c.is_whitespace() || "([{<-–—/“‘\u{a0}".contains(c));
            let quote = match (typed, opens) {
                ('"', true) => "“",
                ('"', false) => "”",
                (_, true) => "‘",
                (_, false) => "’",
            };
            return Some(Fix::new(at, at + 1, quote));
        }
        // Signs such as (c) and --> change with their last character.
        if self.replace && !typed.is_alphanumeric() && !typed.is_whitespace() {
            let whole = format!("{before}{typed}");
            let start = whole.rfind(char::is_whitespace).map_or(0, |i| {
                i + whole[i..].chars().next().map_or(1, char::len_utf8)
            });
            for (from, _) in whole[start..].char_indices() {
                let sign = &whole[start + from..];
                if sign.chars().count() < 2 {
                    break;
                }
                let is_sign = sign.starts_with(|c: char| !c.is_alphanumeric()) && sign != "--";
                if is_sign && let Some(to) = self.replacement(sign) {
                    // "a:)" is no smile, but "end..." has three dots.
                    if from > 0 && sign != "..." && !sign.starts_with('(') {
                        continue;
                    }
                    return Some(Fix::new(start + from, whole.len(), to));
                }
            }
        }
        let ends_word = typed.is_whitespace() || ".,;:!?)]}\"”’\u{a0}".contains(typed);
        if !ends_word {
            return None;
        }
        let start = before
            .char_indices()
            .rev()
            .find(|(_, c)| c.is_whitespace() || "([{\"“‘".contains(*c))
            .map_or(0, |(i, c)| i + c.len_utf8());
        let word = &before[start..];
        if word.is_empty() {
            return None;
        }
        if self.replace
            && (word != "--" || self.dashes)
            && let Some(to) = self.replacement(word)
        {
            let capital = self.sentences && Self::starts_sentence(&before[..start]);
            let to = if capital { first_upper(&to) } else { to };
            return Some(Fix::new(start, at, to));
        }
        if self.fractions
            && typed != '/'
            && let Some(sign) = match word {
                "1/2" => Some("½"),
                "1/4" => Some("¼"),
                "3/4" => Some("¾"),
                _ => None,
            }
        {
            return Some(Fix::new(start, at, sign));
        }
        if self.ordinals
            && let Some(split) = word.find(|c: char| !c.is_ascii_digit())
        {
            let (digits, ending) = word.split_at(split);
            let teen = digits.ends_with("11") || digits.ends_with("12") || digits.ends_with("13");
            let right = match digits.chars().next_back() {
                Some('1') if !teen => "st",
                Some('2') if !teen => "nd",
                Some('3') if !teen => "rd",
                Some(_) => "th",
                None => "",
            };
            if !right.is_empty() && ending == right {
                return Some(Fix {
                    raise: true,
                    ..Fix::new(start + split, at, right)
                });
            }
        }
        if self.dashes {
            // "one--two " and "one - two "
            if let Some((left, right)) = word.split_once("--")
                && left.ends_with(char::is_alphanumeric)
                && right.starts_with(char::is_alphanumeric)
            {
                let from = start + left.len();
                return Some(Fix::new(from, from + 2, "—"));
            }
            let head = before[..start].trim_end_matches(' ');
            let one_space = before[..start].len() == head.len() + 1;
            if one_space
                && word.starts_with(char::is_alphanumeric)
                && let Some(left) = head.strip_suffix(" -").or(head.strip_suffix(" --"))
                && left.ends_with(|c: char| c.is_alphanumeric() || c == ')')
            {
                return Some(Fix::new(left.len() + 1, head.len(), "–"));
            }
        }
        if is_link(word) || word.contains(['/', '\\', '@', '_']) || word.contains('.') {
            return None;
        }
        if self.days && DAYS.contains(&word) {
            return Some(Fix::new(start, at, first_upper(word)));
        }
        let letters: Vec<char> = word.chars().collect();
        if self.two_capitals
            && letters.len() > 2
            && letters[..2].iter().all(|c| c.is_uppercase())
            && letters[2..].iter().all(|c| c.is_lowercase())
            && !self.capital_exceptions.contains(word)
        {
            let lower = letters[1..].iter().flat_map(|c| c.to_lowercase());
            let text: String = std::iter::once(letters[0]).chain(lower).collect();
            return Some(Fix::new(start, at, text));
        }
        // Words such as "iPhone" keep their small letter.
        let small = letters[0].is_lowercase() && letters.iter().all(|c| !c.is_uppercase());
        // The first part of an address is no word.
        let is_word = word != "www" || typed != '.';
        if self.sentences && small && is_word && Self::starts_sentence(&before[..start]) {
            return Some(Fix::new(start, at, first_upper(word)));
        }
        None
    }
}

/// The list that a mark at the start of a paragraph begins: number format, text and start.
fn list_mark(text: &str) -> Option<(Option<kata_model::NumFmt>, String, u32)> {
    use kata_model::NumFmt;
    match text {
        "*" | "•" => return Some((None, "•".into(), 1)),
        "-" | "–" => return Some((None, "–".into(), 1)),
        ">" => return Some((None, "➢".into(), 1)),
        _ => {}
    }
    let (open, inner) = match text.strip_prefix('(') {
        Some(rest) => ("(", rest),
        None => ("", text),
    };
    let end = inner
        .chars()
        .next_back()
        .filter(|c| matches!(c, '.' | ')'))?;
    if open == "(" && end != ')' {
        return None;
    }
    let body = &inner[..inner.len() - 1];
    let (fmt, start) = match body {
        "a" => (NumFmt::LowerLetter, 1),
        "A" => (NumFmt::UpperLetter, 1),
        "i" => (NumFmt::LowerRoman, 1),
        "I" => (NumFmt::UpperRoman, 1),
        _ => (NumFmt::Decimal, body.parse().ok().filter(|n| *n < 1000)?),
    };
    Some((Some(fmt), format!("{open}%1{end}"), start))
}

impl AppController {
    /// Runs after a character was typed at `offset`.
    pub(crate) fn correct_typing(&mut self, para: NodeId, offset: usize, typed: char) {
        if !self.autocorrect_enabled {
            return;
        }
        let plain = self
            .doc
            .paragraph(para)
            .map(kata_model::Paragraph::plain_text);
        let Some(before) = plain.and_then(|t| t.get(..offset).map(String::from)) else {
            return;
        };
        if typed == ' ' && self.settings.auto_correct.lists && self.start_list(para, &before) {
            return;
        }
        let rules = &self.settings.auto_correct;
        if let Some(fix) = rules.fix(&before, typed) {
            // What another person deleted stays as it is.
            let p = self.doc.paragraph(para);
            let hidden =
                |p: &kata_model::Paragraph| (fix.start..fix.end).any(|at| p.is_deleted_at(at));
            if !p.is_some_and(hidden) {
                self.apply_fix(para, &fix);
            }
            return;
        }
        if rules.links && (typed.is_whitespace() || typed == '\n') {
            self.link_word_before(para, &before);
        }
    }

    fn apply_fix(&mut self, para: NodeId, fix: &Fix) {
        let sel = self.doc.selection;
        let Some(p) = self.doc.paragraph(para) else {
            return;
        };
        if fix.raise {
            let op = DocOp::FormatRange {
                para,
                start: fix.start,
                end: fix.end,
                delta: RunProps {
                    vertical_align: Some(VerticalAlign::Superscript),
                    ..RunProps::default()
                },
            };
            let tx = Transaction::new("AutoFormat", vec![op]);
            self.commit_tx(tx.with_selections(sel, sel));
            return;
        }
        let props = p.run_props_at(fix.end);
        let ops = vec![
            DocOp::DeleteRange {
                para,
                start: fix.start,
                end: fix.end,
            },
            DocOp::InsertText {
                para,
                offset: fix.start,
                text: fix.text.clone(),
                props,
            },
        ];
        let mut after = sel;
        if sel.head.paragraph == para && sel.head.byte_offset >= fix.end {
            let caret = sel.head.byte_offset - (fix.end - fix.start) + fix.text.len();
            after = Selection::caret(DocPos::body(para, caret));
        }
        let tx = Transaction::new("AutoCorrect", ops).with_selections(sel, after);
        self.commit_tx(tx);
    }

    /// Turns an address in front of the cursor into a link.
    pub(crate) fn link_word_before(&mut self, para: NodeId, before: &str) {
        let start = before
            .char_indices()
            .rev()
            .find(|(_, c)| c.is_whitespace() || "([{<\"“".contains(*c))
            .map_or(0, |(i, c)| i + c.len_utf8());
        let word = before[start..].trim_end_matches(['.', ',', ';', ':', '!', '?', ')', '"', '”']);
        let end = start + word.len();
        let Some(p) = self.doc.paragraph(para).filter(|_| is_link(word)) else {
            return;
        };
        if p.hyperlinks
            .iter()
            .any(|h| h.start_offset < end && h.end_offset > start)
        {
            return;
        }
        let target = if word.starts_with("www.") {
            format!("http://{word}")
        } else if word.contains('@') && !word.contains(':') {
            format!("mailto:{word}")
        } else {
            word.to_string()
        };
        let id = p.hyperlinks.iter().map(|h| h.id).max().unwrap_or(0) + 1;
        let sel = self.doc.selection;
        let ops = vec![
            DocOp::FormatRange {
                para,
                start,
                end,
                delta: RunProps {
                    color: Some(ColorValue::Rgb(Color::rgb(0x05, 0x63, 0xC1))),
                    underline: Some(UnderlineStyle::Single),
                    ..RunProps::default()
                },
            },
            DocOp::SetHyperlink {
                para,
                id,
                start,
                end,
                target,
                tooltip: None,
            },
        ];
        let tx = Transaction::new("AutoFormat: Link", ops);
        self.commit_tx(tx.with_selections(sel, sel));
    }

    /// "1. " or "* " at the start of a paragraph begins a list.
    fn start_list(&mut self, para: NodeId, before: &str) -> bool {
        let Some((fmt, text, start)) = list_mark(before) else {
            return false;
        };
        let in_list = self
            .doc
            .resolve_paragraph_props(para)
            .is_none_or(|p| p.list_ref.is_some());
        if in_list {
            return false;
        }
        let Some(p) = self.doc.paragraph(para) else {
            return false;
        };
        let mut numbering = self.doc.numbering.clone();
        let num_id = match (fmt, text.as_str()) {
            (None, "•") => 1,
            (Some(kata_model::NumFmt::Decimal), "%1.") if start == 1 => {
                numbering.create_restarted_num(2, 0, 1)
            }
            _ => numbering.add_list(if fmt.is_some() { 2 } else { 1 }, |level| {
                if level.ilvl == 0 {
                    level.start = start;
                    level.lvl_text.clone_from(&text);
                    level.fmt = fmt.unwrap_or(kata_model::NumFmt::Bullet);
                }
            }),
        };
        let mut props = p.props.clone();
        props.list_ref = Some(ListRef { num_id, ilvl: 0 });
        let sel = self.doc.selection;
        let ops = vec![
            DocOp::SetNumberingRegistry { numbering },
            DocOp::DeleteRange {
                para,
                start: 0,
                end: before.len() + 1,
            },
            DocOp::SetParagraphProps { para, props },
        ];
        let after = Selection::caret(DocPos::body(para, 0));
        let tx = Transaction::new("AutoFormat: List", ops).with_selections(sel, after);
        self.commit_tx(tx);
        true
    }

    /// Three signs and Enter draw a line below the paragraph above. Says whether they did.
    pub(crate) fn line_from_signs(&mut self, para: NodeId) -> bool {
        if !self.autocorrect_enabled || !self.settings.auto_correct.borders {
            return false;
        }
        let Some(p) = self.doc.paragraph(para) else {
            return false;
        };
        let text = p.plain_text();
        let Some(sign) = text.chars().next() else {
            return false;
        };
        if text.chars().count() < 3 || text.chars().any(|c| c != sign) {
            return false;
        }
        let (style, width) = match sign {
            '-' => (BorderStyle::Single, 6),
            '_' => (BorderStyle::Single, 12),
            '=' => (BorderStyle::Double, 6),
            '*' => (BorderStyle::Dotted, 18),
            '#' => (BorderStyle::Thick, 24),
            '~' => (BorderStyle::Dashed, 6),
            _ => return false,
        };
        let mut props = p.props.clone();
        props
            .borders
            .get_or_insert_with(CellBorders::default)
            .bottom = Some(BorderSpec {
            style,
            width: EighthPt(width),
            color: ColorValue::Auto,
            space_pt: 1,
        });
        let sel = self.doc.selection;
        let ops = vec![
            DocOp::DeleteRange {
                para,
                start: 0,
                end: text.len(),
            },
            DocOp::SetParagraphProps { para, props },
        ];
        let after = Selection::caret(DocPos::body(para, 0));
        let tx = Transaction::new("AutoFormat: Line", ops).with_selections(sel, after);
        self.commit_tx(tx);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(text: &str) -> String {
        let rules = AutoCorrect::default();
        let mut out = String::new();
        for c in text.chars() {
            let fix = rules.fix(&out, c);
            out.push(c);
            if let Some(fix) = fix.filter(|f| !f.raise) {
                out.replace_range(fix.start..fix.end, &fix.text);
            }
        }
        out
    }

    #[test]
    fn words_signs_and_capitals_are_put_right() {
        for (given, wanted) in [
            (
                "teh cat adn dog. it recieved ",
                "The cat and dog. It received ",
            ),
            ("say \"hello\" and don't ", "Say “hello” and don’t "),
            ("Copyright (c) 2026 Kata(tm) ", "Copyright © 2026 Kata™ "),
            ("See e.g. this, etc. and so ", "See e.g. this, etc. and so "),
            ("On monday THe IDs ", "On Monday The IDs "),
            ("One - two one--two ", "One – two one—two "),
            ("Take 1/2 cup and 11/2 ", "Take ½ cup and 11/2 "),
            ("An iPhone. iPhone users ", "An iPhone. iPhone users "),
            ("Wait... what --> here ", "Wait… what → here "),
            (
                "Mail me@example.com. www.example.com ",
                "Mail me@example.com. www.example.com ",
            ),
        ] {
            assert_eq!(typed(given), wanted, "typed: {given}");
        }
    }

    #[test]
    fn removed_entries_stay_away_and_new_ones_work() {
        let mut rules = AutoCorrect::default();
        rules.remove("teh");
        rules.add("kwp", "Kata");
        assert_eq!(rules.fix("A teh", ' '), None);
        assert_eq!(rules.fix("A kwp", ' ').unwrap().text, "Kata");
        assert!(!rules.entries().contains_key("teh"));
        rules.add("teh", "the");
        assert!(rules.added.len() == 1 && rules.removed.is_empty());
    }

    #[test]
    fn marks_for_lists_are_recognised() {
        assert!(list_mark("*").is_some_and(|m| m.0.is_none()));
        assert_eq!(list_mark("3)").unwrap().2, 3);
        assert_eq!(list_mark("(a)").unwrap().1, "(%1)");
        for no in ["", ".", "ab.", "1", "(1."] {
            assert!(list_mark(no).is_none(), "{no} is no list");
        }
    }
}
