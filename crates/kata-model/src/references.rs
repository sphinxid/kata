//! What long documents need: sources of citations, numbering of notes, and the properties of the
//! document.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::numbering::NumFmt;

/// Something that is cited: a book, an article, a web site.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Source {
    /// The short name that citations use.
    pub tag: String,
    /// The name of the kind in files, see `KINDS`.
    pub kind: String,
    pub guid: String,
    /// `Title`, `Year`, `Publisher` and so on, by their names in files.
    pub fields: BTreeMap<String, String>,
    /// `Author`, `Editor` and other roles.
    pub people: BTreeMap<String, Names>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Names {
    Persons(Vec<Person>),
    /// A company or another group.
    Group(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Person {
    pub last: String,
    pub first: String,
    pub middle: String,
}

/// A kind of source: name in files, name to show, and the fields that are usual for it.
pub struct SourceKind {
    pub name: &'static str,
    pub title: &'static str,
    pub fields: &'static [&'static str],
}

const fn kind(
    name: &'static str,
    title: &'static str,
    fields: &'static [&'static str],
) -> SourceKind {
    SourceKind {
        name,
        title,
        fields,
    }
}

pub const KINDS: [SourceKind; 17] = [
    kind(
        "Book",
        "Book",
        &["Author", "Title", "Year", "City", "Publisher", "Edition"],
    ),
    kind(
        "BookSection",
        "Book Section",
        &[
            "Author",
            "Title",
            "BookAuthor",
            "BookTitle",
            "Year",
            "Pages",
            "City",
            "Publisher",
        ],
    ),
    kind(
        "JournalArticle",
        "Journal Article",
        &[
            "Author",
            "Title",
            "JournalName",
            "Year",
            "Pages",
            "Volume",
            "Issue",
            "DOI",
        ],
    ),
    kind(
        "ArticleInAPeriodical",
        "Article in a Periodical",
        &[
            "Author",
            "Title",
            "PeriodicalTitle",
            "Year",
            "Month",
            "Day",
            "Pages",
        ],
    ),
    kind(
        "ConferenceProceedings",
        "Conference Proceedings",
        &[
            "Author",
            "Title",
            "Pages",
            "Year",
            "ConferenceName",
            "City",
            "Publisher",
        ],
    ),
    kind(
        "Report",
        "Report",
        &["Author", "Title", "Year", "Publisher", "City"],
    ),
    kind(
        "InternetSite",
        "Web site",
        &[
            "Author",
            "Title",
            "InternetSiteTitle",
            "Year",
            "Month",
            "Day",
            "YearAccessed",
            "MonthAccessed",
            "DayAccessed",
            "URL",
        ],
    ),
    kind(
        "DocumentFromInternetSite",
        "Document From Web site",
        &[
            "Author",
            "Title",
            "InternetSiteTitle",
            "Year",
            "Month",
            "Day",
            "YearAccessed",
            "MonthAccessed",
            "DayAccessed",
            "URL",
        ],
    ),
    kind(
        "ElectronicSource",
        "Electronic Source",
        &["Author", "Title", "City", "Publisher", "Year", "Medium"],
    ),
    kind(
        "Art",
        "Art",
        &["Artist", "Title", "Institution", "City", "Year"],
    ),
    kind(
        "SoundRecording",
        "Sound Recording",
        &[
            "Composer",
            "Title",
            "Performer",
            "ProductionCompany",
            "Year",
        ],
    ),
    kind(
        "Performance",
        "Performance",
        &["Performer", "Title", "Theater", "City", "Year"],
    ),
    kind(
        "Film",
        "Film",
        &["Title", "Director", "Distributor", "Year", "Medium"],
    ),
    kind(
        "Interview",
        "Interview",
        &[
            "Interviewee",
            "Title",
            "Interviewer",
            "Year",
            "Month",
            "Day",
        ],
    ),
    kind(
        "Patent",
        "Patent",
        &["Inventor", "Title", "Year", "CountryRegion", "PatentNumber"],
    ),
    kind(
        "Case",
        "Case",
        &["Title", "Court", "CaseNumber", "Reporter", "Year"],
    ),
    kind(
        "Misc",
        "Miscellaneous",
        &[
            "Author",
            "Title",
            "PublicationTitle",
            "Year",
            "City",
            "Publisher",
        ],
    ),
];

/// Fields that hold people and not text.
pub const ROLES: [&str; 16] = [
    "Author",
    "Editor",
    "Translator",
    "BookAuthor",
    "Artist",
    "Performer",
    "Composer",
    "Conductor",
    "Director",
    "ProducerName",
    "Writer",
    "Interviewee",
    "Interviewer",
    "Inventor",
    "Compiler",
    "Counsel",
];

/// `Smith, John A.; Doe, Jane` and the other way round.
impl Names {
    pub fn parse(text: &str) -> Option<Self> {
        let person = |part: &str| {
            let part = part.trim();
            let (last, rest) = match part.split_once(',') {
                Some((last, rest)) => (last.trim(), rest.trim()),
                // "John A. Smith"
                None => part.rsplit_once(' ').map_or((part, ""), |(a, b)| (b, a)),
            };
            let (first, middle) = rest.split_once(' ').unwrap_or((rest, ""));
            Person {
                last: last.to_string(),
                first: first.trim().to_string(),
                middle: middle.trim().to_string(),
            }
        };
        let people = text.split(';').filter(|p| !p.trim().is_empty());
        let people: Vec<Person> = people.map(person).collect();
        (!people.is_empty()).then_some(Self::Persons(people))
    }

    pub fn text(&self) -> String {
        match self {
            Self::Group(name) => name.clone(),
            Self::Persons(people) => {
                let one = |p: &Person| {
                    let given = format!("{} {}", p.first, p.middle);
                    match given.trim() {
                        "" => p.last.clone(),
                        given => format!("{}, {given}", p.last),
                    }
                };
                people.iter().map(one).collect::<Vec<_>>().join("; ")
            }
        }
    }
}

impl Source {
    pub fn field(&self, name: &str) -> &str {
        self.fields.get(name).map_or("", String::as_str)
    }

    /// Who comes first in a bibliography: the author, or whoever has that place.
    pub fn creator(&self) -> Option<&Names> {
        let main = [
            "Author",
            "Artist",
            "Composer",
            "Performer",
            "Interviewee",
            "Inventor",
            "Director",
            "Editor",
        ];
        main.iter().find_map(|role| self.people.get(*role))
    }

    /// The first family name, or the group or title if there is none.
    pub fn first_name(&self) -> &str {
        match self.creator() {
            Some(Names::Group(name)) => name,
            Some(Names::Persons(people)) => people.first().map_or("", |p| &p.last),
            None => self.field("Title"),
        }
    }

    /// How it is shown in lists of sources: name, title and year.
    pub fn summary(&self) -> String {
        let parts = [self.first_name(), self.field("Title")];
        let mut out = parts[0].to_string();
        if parts[1] != parts[0] && !parts[1].is_empty() {
            out = format!("{out}; {}", parts[1]);
        }
        match self.field("Year") {
            "" => out,
            year => format!("{out} ({year})"),
        }
    }

    /// A short name as Word makes them: `Smi20`, and `Smi201` if that is taken.
    pub fn new_tag(&self, taken: &[Self]) -> String {
        let letters = self.first_name().chars().filter(|c| c.is_alphanumeric());
        let year = self.field("Year");
        let year = year.get(year.len().saturating_sub(2)..).unwrap_or("");
        let base: String = letters.take(3).collect::<String>() + year;
        let base = if base.is_empty() { "Src".into() } else { base };
        let is_free = |tag: &String| !taken.iter().any(|s| s.tag == *tag);
        let numbered = (1..).map(|n| format!("{base}{n}"));
        let mut names = std::iter::once(base.clone()).chain(numbered);
        names.find(is_free).unwrap_or(base)
    }

    /// Only the place of a source that will be written down later.
    pub fn is_placeholder(&self) -> bool {
        self.fields.is_empty() && self.people.is_empty()
    }
}

/// How citations and bibliographies are written.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CitationStyle {
    #[default]
    Apa,
    Chicago,
    Harvard,
    Ieee,
    IsoDate,
    IsoNumber,
    Mla,
    Turabian,
}

impl CitationStyle {
    /// Name to show, and name and file of the style in documents.
    pub const ALL: [(Self, &str, &str, &str); 8] = [
        (Self::Apa, "APA", "APA", "\\APASixthEditionOfficeOnline.xsl"),
        (Self::Chicago, "Chicago", "Chicago", "\\CHICAGO.XSL"),
        (
            Self::Harvard,
            "Harvard - Anglia",
            "Harvard - Anglia",
            "\\HarvardAnglia2008OfficeOnline.xsl",
        ),
        (Self::Ieee, "IEEE", "IEEE", "\\IEEE2006OfficeOnline.xsl"),
        (
            Self::IsoDate,
            "ISO 690 - First Element and Date",
            "ISO 690 - First Element and Date",
            "\\ISO690.XSL",
        ),
        (
            Self::IsoNumber,
            "ISO 690 - Numerical Reference",
            "ISO 690 - Numerical Reference",
            "\\ISO690Nmerical.XSL",
        ),
        (
            Self::Mla,
            "MLA",
            "MLA",
            "\\MLASeventhEditionOfficeOnline.xsl",
        ),
        (Self::Turabian, "Turabian", "Turabian", "\\TURABIAN.XSL"),
    ];

    pub fn name(self) -> &'static str {
        let mut all = Self::ALL.iter();
        all.find(|s| s.0 == self).map_or("APA", |s| s.1)
    }

    /// From the names in a file. Editions differ between versions of Word.
    pub fn from_file(file: &str, name: &str) -> Option<Self> {
        let both = format!("{file} {name}").to_ascii_lowercase();
        let known = [
            ("nmerical", Self::IsoNumber),
            ("numerical", Self::IsoNumber),
            ("iso", Self::IsoDate),
            ("harvard", Self::Harvard),
            ("chicago", Self::Chicago),
            ("turabian", Self::Turabian),
            ("ieee", Self::Ieee),
            ("mla", Self::Mla),
            ("apa", Self::Apa),
        ];
        known
            .iter()
            .find(|(part, _)| both.contains(part))
            .map(|k| k.1)
    }

    /// Whether citations are numbers in the order in which they appear.
    pub fn is_numbered(self) -> bool {
        matches!(self, Self::Ieee | Self::IsoNumber)
    }
}

/// Where the notes are.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NotePlace {
    /// Footnotes at the bottom of the page, endnotes at the end of the document.
    #[default]
    Usual,
    /// Footnotes below the text, endnotes at the end of their section.
    Closer,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NoteRestart {
    #[default]
    Continuous,
    Section,
    Page,
}

/// How notes are numbered.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NoteNumbering {
    pub place: NotePlace,
    pub format: NumFmt,
    pub start: u32,
    pub restart: NoteRestart,
}

impl NoteNumbering {
    pub const FOOTNOTES: Self = Self {
        place: NotePlace::Usual,
        format: NumFmt::Decimal,
        start: 1,
        restart: NoteRestart::Continuous,
    };
    pub const ENDNOTES: Self = Self {
        format: NumFmt::LowerRoman,
        ..Self::FOOTNOTES
    };

    pub fn usual(endnotes: bool) -> Self {
        if endnotes {
            Self::ENDNOTES
        } else {
            Self::FOOTNOTES
        }
    }
}

/// Title, author and the like.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct DocProperties {
    pub title: String,
    pub subject: String,
    pub author: String,
    pub manager: String,
    pub company: String,
    pub category: String,
    pub keywords: String,
    pub comments: String,
    pub status: String,
    pub last_modified_by: String,
    /// `2026-12-29T10:00:00Z`
    pub created: String,
    pub modified: String,
    pub revision: u32,
}

impl DocProperties {
    /// The properties that can be shown in the text: name to show, name of the field, and value.
    pub fn shown(&self) -> [(&'static str, &'static str, &str); 9] {
        [
            ("Author", "AUTHOR", &self.author),
            ("Category", "DOCPROPERTY Category", &self.category),
            ("Comments", "COMMENTS", &self.comments),
            ("Company", "DOCPROPERTY Company", &self.company),
            ("Keywords", "KEYWORDS", &self.keywords),
            ("Manager", "DOCPROPERTY Manager", &self.manager),
            ("Status", "DOCPROPERTY \"Content status\"", &self.status),
            ("Subject", "SUBJECT", &self.subject),
            ("Title", "TITLE", &self.title),
        ]
    }
}

/// Kinds of entries in a table of authorities, numbered from 1 in files.
pub const AUTHORITIES: [&str; 7] = [
    "Cases",
    "Statutes",
    "Other Authorities",
    "Rules",
    "Treatises",
    "Regulations",
    "Constitutional Provisions",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_read_and_written() {
        let names = Names::parse("Smith, John A.; Jane Doe").unwrap();
        assert_eq!(names.text(), "Smith, John A.; Doe, Jane");
        assert_eq!(Names::parse(" ; "), None);
    }

    #[test]
    fn tags_are_short_and_different() {
        let mut source = Source::default();
        source
            .people
            .insert("Author".into(), Names::parse("Smith, John").unwrap());
        source.fields.insert("Year".into(), "2020".into());
        let tag = source.new_tag(&[]);
        assert_eq!(tag, "Smi20");
        source.tag = tag;
        assert_eq!(source.new_tag(std::slice::from_ref(&source)), "Smi201");
        assert_eq!(Source::default().new_tag(&[]), "Src");
    }

    #[test]
    fn styles_are_known_by_their_file() {
        for (style, _, name, file) in CitationStyle::ALL {
            assert_eq!(CitationStyle::from_file(file, name), Some(style));
        }
        assert_eq!(CitationStyle::from_file("\\GOST.XSL", "GOST"), None);
    }
}
