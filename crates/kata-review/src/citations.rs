//! Citations in the text and bibliographies, written the way the usual styles ask for.

use kata_model::{CitationStyle, Document, FieldCode, InlineKind, Names, Person, Source};

/// A piece of text, and whether it is in italics.
pub type Piece = (String, bool);

/// The tags of a citation: the source it names and the ones added to it, each with its own options.
fn parts(code: &FieldCode) -> Vec<FieldCode> {
    let mut out = vec![FieldCode {
        name: code.name.clone(),
        args: code.args.clone(),
        switches: Vec::new(),
    }];
    for (name, value) in &code.switches {
        if name == "m" {
            out.push(FieldCode {
                name: code.name.clone(),
                args: value.iter().cloned().collect(),
                switches: Vec::new(),
            });
        } else if let Some(last) = out.last_mut() {
            last.switches.push((name.clone(), value.clone()));
        }
    }
    out.retain(|p| !p.args.is_empty());
    out
}

/// Tags of all sources that the text cites, in the order in which they come up.
pub fn cited_tags(doc: &Document) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let ids = doc.reading_order();
    for p in ids.iter().filter_map(|id| doc.paragraph(*id)) {
        for run in &p.runs {
            let InlineKind::Field { code, .. } = &run.content else {
                continue;
            };
            let code = FieldCode::parse(code);
            if code.name != "CITATION" {
                continue;
            }
            for part in parts(&code) {
                let tag = part.args[0].clone();
                if !out.contains(&tag) {
                    out.push(tag);
                }
            }
        }
    }
    out
}

/// The sources in the order in which a bibliography lists them.
pub fn listed(doc: &Document, cited: &[String]) -> Vec<Source> {
    let mut out: Vec<Source> = doc.settings.sources.clone();
    out.retain(|s| !s.is_placeholder());
    let by_name = |s: &Source| {
        let title = s.field("Title").to_lowercase();
        (
            s.first_name().to_lowercase(),
            s.field("Year").to_string(),
            title,
        )
    };
    out.sort_by_cached_key(by_name);
    if doc.settings.citation_style.is_numbered() {
        let place = |s: &Source| cited.iter().position(|t| *t == s.tag);
        out.sort_by_key(|s| place(s).unwrap_or(usize::MAX));
    }
    out
}

fn short_names(source: &Source, style: CitationStyle) -> String {
    let and = match style {
        CitationStyle::Apa | CitationStyle::Harvard => "&",
        CitationStyle::IsoDate => ",",
        _ => "and",
    };
    let Some(names) = source.creator() else {
        return source.field("Title").to_string();
    };
    match names {
        Names::Group(name) => name.clone(),
        Names::Persons(people) => match people.as_slice() {
            [] => String::new(),
            [one] => one.last.clone(),
            [a, b] if and == "," => format!("{}, {}", a.last, b.last),
            [a, b] => format!("{} {and} {}", a.last, b.last),
            [a, b, c] if style == CitationStyle::Chicago || style == CitationStyle::Turabian => {
                format!("{}, {}, and {}", a.last, b.last, c.last)
            }
            [first, ..] if style == CitationStyle::Harvard => format!("{}, et al.", first.last),
            [first, ..] => format!("{} et al.", first.last),
        },
    }
}

/// What a citation shows, such as `(Smith, 2020, p. 12)`.
pub fn citation(doc: &Document, code: &FieldCode, cited: &[String]) -> String {
    let style = doc.settings.citation_style;
    let sources = &doc.settings.sources;
    let numbers = listed(doc, cited);
    let mut texts = Vec::new();
    for part in parts(code) {
        let tag = &part.args[0];
        let Some(source) = sources.iter().find(|s| s.tag == *tag) else {
            return "Invalid source specified.".into();
        };
        let pages = part.value("p").unwrap_or("");
        let volume = part.value("v").unwrap_or("");
        let no_name = part.has("n");
        let mut text = if source.is_placeholder() {
            tag.clone()
        } else if style.is_numbered() {
            let at = numbers.iter().position(|s| s.tag == *tag);
            at.map_or_else(|| tag.clone(), |i| (i + 1).to_string())
        } else {
            let mut words = Vec::new();
            if !no_name {
                words.push(short_names(source, style));
            }
            let year = match source.field("Year") {
                "" if source.kind == "Case" => "",
                "" => "n.d.",
                year => year,
            };
            if style != CitationStyle::Mla && !part.has("y") && !year.is_empty() {
                words.push(year.to_string());
            }
            if style == CitationStyle::Mla && !part.has("t") && source.creator().is_some() {
                // The title is needed only to tell apart what the same people wrote.
                let same = |s: &&Source| s.first_name() == source.first_name();
                if sources.iter().filter(same).count() > 1 {
                    words.push(source.field("Title").to_string());
                }
            }
            words.join(match style {
                CitationStyle::Chicago | CitationStyle::Turabian => " ",
                _ => ", ",
            })
        };
        let locate = |mark: &str, many: &str| {
            let is_many = pages.contains(['-', '–', ',']);
            format!("{} {pages}", if is_many { many } else { mark })
        };
        let place = match style {
            _ if pages.is_empty() => String::new(),
            CitationStyle::Mla => format!(" {pages}"),
            CitationStyle::Chicago | CitationStyle::Turabian => format!(", {pages}"),
            CitationStyle::IsoDate | CitationStyle::IsoNumber => {
                format!(" {}", locate("p.", "pp."))
            }
            _ => format!(", {}", locate("p.", "pp.")),
        };
        if !volume.is_empty() {
            text = match style {
                CitationStyle::Mla | CitationStyle::Chicago | CitationStyle::Turabian => {
                    format!("{text} {volume}")
                }
                _ => format!("{text}, Vol. {volume}"),
            };
        }
        let prefix = part.value("f").unwrap_or("");
        let suffix = part.value("s").unwrap_or("");
        let text = format!("{prefix}{text}{place}{suffix}");
        texts.push(text.trim_start_matches(", ").trim().to_string());
    }
    if texts.is_empty() {
        return "Invalid source specified.".into();
    }
    match style {
        CitationStyle::Ieee => format!("[{}]", texts.join("] [")),
        CitationStyle::IsoNumber => format!("({})", texts.join(", ")),
        _ => format!("({})", texts.join("; ")),
    }
}

/// Collects the pieces of an entry.
#[derive(Default)]
struct Entry {
    pieces: Vec<Piece>,
}

impl Entry {
    fn add(&mut self, text: impl AsRef<str>, italic: bool) -> &mut Self {
        let text = text.as_ref();
        if text.is_empty() {
            return self;
        }
        match self.pieces.last_mut() {
            Some((before, same)) if *same == italic => before.push_str(text),
            _ => self.pieces.push((text.to_string(), italic)),
        }
        self
    }

    /// A part between two others, left out if it is empty.
    fn part(&mut self, before: &str, text: &str, after: &str, italic: bool) -> &mut Self {
        if !text.is_empty() {
            self.add(before, false).add(text, italic).add(after, false);
        }
        self
    }

    /// Ends a sentence, without a second full stop.
    fn stop(&mut self) -> &mut Self {
        let ends = self
            .pieces
            .iter()
            .rev()
            .find_map(|(t, _)| t.trim_end().chars().last());
        match ends {
            Some('.' | '?' | '!') => {
                if !self.pieces.last().is_some_and(|(t, _)| t.ends_with(' ')) {
                    self.add(" ", false);
                }
                self
            }
            None => self,
            _ => self.add(". ", false),
        }
    }

    fn done(mut self) -> Vec<Piece> {
        if let Some((text, _)) = self.pieces.last_mut() {
            *text = text.trim_end_matches([' ', ',']).to_string();
            if !text.ends_with(['.', '/', '?', '!']) {
                text.push('.');
            }
        }
        self.pieces
    }
}

fn initials(p: &Person, gap: &str) -> String {
    let given = format!("{} {}", p.first, p.middle);
    let parts = given.split([' ', '-']).filter_map(|w| w.chars().next());
    parts.map(|c| format!("{c}.")).collect::<Vec<_>>().join(gap)
}

fn joined(names: &[String], and: &str, comma_before: bool) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [a, b] => format!("{a}{} {and} {b}", if comma_before { "," } else { "" }),
        [front @ .., last] => format!(
            "{}{} {and} {last}",
            front.join(", "),
            if comma_before { "," } else { "" }
        ),
    }
}

/// `Smith, John A.` or `John A. Smith`.
fn full(p: &Person, turned: bool) -> String {
    let given = format!("{} {}", p.first, p.middle);
    match (given.trim(), turned) {
        ("", _) => p.last.clone(),
        (given, true) => format!("{}, {given}", p.last),
        (given, false) => format!("{given} {}", p.last),
    }
}

fn long_names(names: &Names, style: CitationStyle) -> String {
    let people = match names {
        Names::Group(name) => return name.clone(),
        Names::Persons(people) => people,
    };
    let turned = |p: &Person| match initials(p, " ").as_str() {
        "" => p.last.clone(),
        given => format!("{}, {given}", p.last),
    };
    match style {
        CitationStyle::Apa => {
            let all: Vec<String> = people.iter().map(turned).collect();
            joined(&all, "&", true)
        }
        CitationStyle::Harvard => {
            let all: Vec<String> = people.iter().map(turned).collect();
            joined(&all, "&", false)
        }
        CitationStyle::Ieee => {
            let one = |p: &Person| {
                format!("{} {}", initials(p, " "), p.last)
                    .trim()
                    .to_string()
            };
            let all: Vec<String> = people.iter().map(one).collect();
            joined(&all, "and", false)
        }
        CitationStyle::IsoDate | CitationStyle::IsoNumber => {
            let all: Vec<String> = people.iter().map(|p| full(p, true)).collect();
            joined(&all, "and", false)
        }
        _ => {
            let each = people.iter().enumerate();
            let all: Vec<String> = each.map(|(i, p)| full(p, i == 0)).collect();
            joined(&all, "and", true)
        }
    }
}

fn first_of<'a>(source: &'a Source, names: &[&str]) -> &'a str {
    let mut found = names.iter().map(|n| source.field(n));
    found.find(|v| !v.is_empty()).unwrap_or("")
}

/// `2020, March 4` or the other way round, from fields with this ending.
fn date(source: &Source, ending: &str, year_first: bool) -> String {
    let get = |name: &str| source.field(&format!("{name}{ending}"));
    let (year, month, day) = (get("Year"), get("Month"), get("Day"));
    let front = if year_first {
        format!("{month} {day}")
    } else {
        format!("{day} {month}")
    };
    let front = front.trim();
    match (year, front, year_first) {
        ("", front, _) => front.to_string(),
        (year, "", _) => year.to_string(),
        (year, front, true) => format!("{year}, {front}"),
        (year, front, false) => format!("{front} {year}"),
    }
}

/// `City: Publisher`
fn made_by(source: &Source, between: &str) -> String {
    let publisher = first_of(
        source,
        &[
            "Publisher",
            "Institution",
            "ProductionCompany",
            "Distributor",
            "Theater",
            "Court",
        ],
    );
    let place = first_of(source, &["City", "CountryRegion"]);
    match (place, publisher) {
        ("", publisher) => publisher.to_string(),
        (place, "") => place.to_string(),
        _ => format!("{place}{between}{publisher}"),
    }
}

/// One entry of a bibliography, without its number.
pub fn entry(source: &Source, style: CitationStyle) -> Vec<Piece> {
    let title = source.field("Title");
    let names = source.creator().map(|n| long_names(n, style));
    let names = names.unwrap_or_default();
    let container = first_of(
        source,
        &[
            "JournalName",
            "PeriodicalTitle",
            "BookTitle",
            "ConferenceName",
            "PublicationTitle",
            "InternetSiteTitle",
        ],
    );
    // A part of something bigger: the big thing is in italics.
    let is_part = !container.is_empty() && source.kind != "InternetSite";
    let is_web = !source.field("URL").is_empty();
    let volume = source.field("Volume");
    let issue = source.field("Issue");
    let pages = source.field("Pages");
    let edition = source.field("Edition");
    let year = match source.field("Year") {
        "" => "n.d.",
        year => year,
    };
    let url = source.field("URL");
    let editor = source
        .people
        .get("Editor")
        .or(source.people.get("BookAuthor"));
    let editor = editor.filter(|_| source.people.contains_key("Author"));
    let mut e = Entry::default();
    match style {
        CitationStyle::Apa => {
            let when = match date(source, "", true) {
                when if when.is_empty() => "n.d.".into(),
                when => when,
            };
            if names.is_empty() {
                e.add(title, true).add(format!(". ({when}). "), false);
            } else {
                e.add(&names, false)
                    .stop()
                    .add(format!("({when}). "), false);
                e.add(title, !is_part);
            }
            e.part(" (", edition, " ed.)", false).stop();
            if is_part {
                if let Some(editor) = editor {
                    e.add(format!("In {}, ", long_names(editor, style)), false);
                }
                e.add(container, true).part(", ", volume, "", true);
                e.part("(", issue, ")", false)
                    .part(", ", pages, "", false)
                    .stop();
            }
            if is_web {
                let site = source.field("InternetSiteTitle");
                e.add("Retrieved ", false);
                let seen = date(source, "Accessed", true);
                e.part("", &seen, ", ", false).add("from ", false);
                e.part("", site, ": ", false).add(url, false);
            } else {
                e.add(made_by(source, ": "), false);
            }
        }
        CitationStyle::Harvard => {
            e.part("", &names, &format!(", {year}. "), false);
            e.add(title, !is_part);
            if names.is_empty() {
                e.add(format!(", {year}"), false);
            }
            e.stop().part("", edition, " ed. ", false);
            if is_part {
                e.add(container, true);
                match (volume, issue) {
                    ("", "") => {}
                    (v, "") => {
                        e.add(format!(", Volume {v}"), false);
                    }
                    (v, i) => {
                        e.add(format!(", {v}({i})"), false);
                    }
                }
                e.part(", pp. ", pages, "", false).stop();
            }
            if is_web {
                e.add("[Online] ", false).stop();
                e.add(format!("Available at: {url}"), false);
                let seen = date(source, "Accessed", false);
                e.part(" [Accessed ", &seen, "]", false);
            } else {
                e.add(made_by(source, ": "), false);
            }
        }
        CitationStyle::Ieee => {
            e.part("", &names, ", ", false);
            if is_part || is_web {
                e.add(format!("\"{title},\" "), false);
            } else {
                e.add(title, true).add(", ", false);
            }
            if is_part {
                e.add(container, true).add(", ", false);
            }
            e.part("", edition, " ed., ", false);
            e.part("vol. ", volume, ", ", false)
                .part("no. ", issue, ", ", false);
            if is_part {
                e.part("pp. ", pages, ", ", false);
            }
            e.part("", &made_by(source, ": "), ", ", false);
            let when = date(source, "", false);
            e.part("", &when, "", false);
            if is_web {
                e.stop().add(format!("[Online]. Available: {url}. "), false);
                let seen = date(source, "Accessed", false);
                e.part("[Accessed ", &seen, "]", false);
            }
        }
        CitationStyle::IsoDate | CitationStyle::IsoNumber => {
            e.add(&names, false).stop();
            if style == CitationStyle::IsoDate {
                e.add(format!("{year}. "), false);
            }
            e.add(title, !is_part).stop();
            e.part("", edition, ". ", false);
            if is_part {
                e.add(container, true).stop();
            }
            e.part("", &made_by(source, " : "), ", ", false);
            e.add(date(source, "", false), false);
            e.part(", Vol. ", volume, "", false)
                .part(", ", issue, "", false);
            e.part(", pp. ", pages, "", false).stop();
            e.part("", url, "", false);
        }
        CitationStyle::Mla => {
            e.add(&names, false).stop();
            if is_part || is_web {
                e.add(format!("\"{title}.\" "), false);
            } else {
                e.add(title, true).stop();
            }
            e.part("", edition, " ed. ", false);
            if is_part || is_web {
                e.add(container, true);
                if volume.is_empty() && issue.is_empty() {
                    e.stop();
                } else {
                    let number = [volume, issue].map(str::to_string);
                    let number: Vec<String> =
                        number.into_iter().filter(|n| !n.is_empty()).collect();
                    e.add(format!(" {}", number.join(".")), false);
                }
            }
            let publisher = made_by(source, ": ");
            if volume.is_empty() {
                e.part("", &publisher, ", ", false);
                e.add(date(source, "", false), false);
                e.part(": ", pages, "", false);
            } else {
                e.add(format!(" ({year})"), false)
                    .part(": ", pages, "", false);
            }
            e.stop();
            if is_web {
                e.part("", &date(source, "Accessed", false), ". ", false);
                e.add(format!("<{url}>"), false);
            }
        }
        CitationStyle::Chicago | CitationStyle::Turabian => {
            if names.is_empty() {
                e.add(title, true).add(format!(". {year}. "), false);
            } else {
                e.add(&names, false).stop().add(format!("{year}. "), false);
                if is_part || is_web {
                    e.add(format!("\"{title}.\" "), false);
                } else {
                    e.add(title, true).stop();
                }
            }
            e.part("", edition, ". ", false);
            if is_part || is_web {
                e.add(container, true).part(" ", volume, "", false);
                e.part(" (", issue, ")", false);
                e.part(
                    if volume.is_empty() { ", " } else { ": " },
                    pages,
                    "",
                    false,
                );
                e.stop();
            }
            e.add(made_by(source, ": "), false).stop();
            if is_web {
                e.part("Accessed ", &date(source, "Accessed", true), ". ", false);
                e.add(url, false);
            }
        }
    }
    e.done()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(tag: &str, kind: &str, author: &str, fields: &[(&str, &str)]) -> Source {
        let mut out = Source {
            tag: tag.into(),
            kind: kind.into(),
            ..Source::default()
        };
        if let Some(names) = Names::parse(author) {
            out.people.insert("Author".into(), names);
        }
        for (name, value) in fields {
            out.fields.insert((*name).into(), (*value).into());
        }
        out
    }

    fn book() -> Source {
        source(
            "Smi20",
            "Book",
            "Smith, John Adam; Doe, Jane",
            &[
                ("Title", "Deep Water"),
                ("Year", "2020"),
                ("City", "London"),
                ("Publisher", "Harbour Press"),
            ],
        )
    }

    fn article() -> Source {
        source(
            "Lee19",
            "JournalArticle",
            "Lee, Ann",
            &[
                ("Title", "On Tides"),
                ("JournalName", "Sea Studies"),
                ("Year", "2019"),
                ("Volume", "12"),
                ("Issue", "3"),
                ("Pages", "1-10"),
            ],
        )
    }

    fn text(source: &Source, style: CitationStyle) -> String {
        let pieces = entry(source, style);
        pieces.into_iter().map(|(t, _)| t).collect()
    }

    #[test]
    fn entries_follow_their_style() {
        let expected = [
            (
                CitationStyle::Apa,
                "Smith, J. A., & Doe, J. (2020). Deep Water. London: Harbour Press.",
                "Lee, A. (2019). On Tides. Sea Studies, 12(3), 1-10.",
            ),
            (
                CitationStyle::Chicago,
                "Smith, John Adam, and Jane Doe. 2020. Deep Water. London: Harbour Press.",
                "Lee, Ann. 2019. \"On Tides.\" Sea Studies 12 (3): 1-10.",
            ),
            (
                CitationStyle::Harvard,
                "Smith, J. A. & Doe, J., 2020. Deep Water. London: Harbour Press.",
                "Lee, A., 2019. On Tides. Sea Studies, 12(3), pp. 1-10.",
            ),
            (
                CitationStyle::Ieee,
                "J. A. Smith and J. Doe, Deep Water, London: Harbour Press, 2020.",
                "A. Lee, \"On Tides,\" Sea Studies, vol. 12, no. 3, pp. 1-10, 2019.",
            ),
            (
                CitationStyle::Mla,
                "Smith, John Adam, and Jane Doe. Deep Water. London: Harbour Press, 2020.",
                "Lee, Ann. \"On Tides.\" Sea Studies 12.3 (2019): 1-10.",
            ),
            (
                CitationStyle::IsoNumber,
                "Smith, John Adam and Doe, Jane. Deep Water. London : Harbour Press, 2020.",
                "Lee, Ann. On Tides. Sea Studies. 2019, Vol. 12, 3, pp. 1-10.",
            ),
        ];
        for (style, a, b) in expected {
            assert_eq!(text(&book(), style), a, "{style:?}");
            assert_eq!(text(&article(), style), b, "{style:?}");
        }
        assert!(entry(&book(), CitationStyle::Apa).contains(&("Deep Water".into(), true)));
    }

    #[test]
    fn citations_follow_their_style() {
        let mut doc = Document::new_empty();
        doc.settings.sources = vec![book(), article(), source("Later", "", "", &[])];
        let cited = vec!["Lee19".to_string(), "Smi20".to_string()];
        let mut show = |style, code: &str| {
            doc.settings.citation_style = style;
            citation(&doc, &FieldCode::parse(code), &cited)
        };
        let apa = CitationStyle::Apa;
        assert_eq!(show(apa, "CITATION Smi20"), "(Smith & Doe, 2020)");
        assert_eq!(
            show(apa, "CITATION Smi20 \\p 12 \\m Lee19 \\l 1033"),
            "(Smith & Doe, 2020, p. 12; Lee, 2019)"
        );
        assert_eq!(show(apa, "CITATION Smi20 \\n"), "(2020)");
        assert_eq!(
            show(apa, "CITATION Smi20 \\y \\p 3-4"),
            "(Smith & Doe, pp. 3-4)"
        );
        assert_eq!(show(apa, "CITATION Later"), "(Later)");
        assert_eq!(show(apa, "CITATION None"), "Invalid source specified.");
        let ieee = CitationStyle::Ieee;
        assert_eq!(show(ieee, "CITATION Smi20 \\p 12"), "[2, p. 12]");
        assert_eq!(show(CitationStyle::IsoNumber, "CITATION Lee19"), "(1)");
        assert_eq!(show(CitationStyle::Mla, "CITATION Lee19 \\p 5"), "(Lee 5)");
        assert_eq!(
            show(CitationStyle::Chicago, "CITATION Lee19 \\p 5"),
            "(Lee 2019, 5)"
        );
    }
}
