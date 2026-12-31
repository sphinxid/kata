//! Mail merge: a list of people, and how a document uses it.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// What is made for the people on the list.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MergeKind {
    #[default]
    Letters,
    Envelopes,
    Labels,
    /// All entries one after the other, as in a list of members.
    Directory,
    /// E-mail messages
    Email,
}

impl MergeKind {
    pub const ALL: [(Self, &'static str); 5] = [
        (Self::Letters, "Letters"),
        (Self::Envelopes, "Envelopes"),
        (Self::Labels, "Labels"),
        (Self::Directory, "Directory"),
        (Self::Email, "E-mail Messages"),
    ];

    pub fn name(self) -> &'static str {
        Self::ALL[self as usize].1
    }
}

/// How a value is compared with that of a filter.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Comparison {
    #[default]
    Equal,
    NotEqual,
    Less,
    Greater,
    LessOrEqual,
    GreaterOrEqual,
    Blank,
    NotBlank,
    Contains,
    DoesNotContain,
}

impl Comparison {
    /// With the sign that stands for it in a field code.
    pub const ALL: [(Self, &'static str, &'static str); 10] = [
        (Self::Equal, "Equal to", "="),
        (Self::NotEqual, "Not equal to", "<>"),
        (Self::Less, "Less than", "<"),
        (Self::Greater, "Greater than", ">"),
        (Self::LessOrEqual, "Less than or equal", "<="),
        (Self::GreaterOrEqual, "Greater than or equal", ">="),
        (Self::Blank, "Is blank", ""),
        (Self::NotBlank, "Is not blank", ""),
        (Self::Contains, "Contains", ""),
        (Self::DoesNotContain, "Does not contain", ""),
    ];

    pub fn holds(self, value: &str, with: &str) -> bool {
        let order = || compare_values(value, with);
        let contains = || value.to_lowercase().contains(&with.to_lowercase());
        match self {
            Self::Equal => order() == Ordering::Equal,
            Self::NotEqual => order() != Ordering::Equal,
            Self::Less => order() == Ordering::Less,
            Self::Greater => order() == Ordering::Greater,
            Self::LessOrEqual => order() != Ordering::Greater,
            Self::GreaterOrEqual => order() != Ordering::Less,
            Self::Blank => value.trim().is_empty(),
            Self::NotBlank => !value.trim().is_empty(),
            Self::Contains => contains(),
            Self::DoesNotContain => !contains(),
        }
    }
}

/// Reads a number as people write it: `1,250.50`, `$300`, `12%`.
pub fn plain_number(text: &str) -> Option<f64> {
    let text = text.trim();
    let text = text.trim_start_matches(['$', '€', '£', '¥']).trim();
    let text = text.trim_end_matches(['%', '€']).trim();
    let digits: String = text.chars().filter(|c| *c != ',' && *c != ' ').collect();
    if !digits.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '+' | '.')) {
        return None;
    }
    digits.parse().ok().filter(|v: &f64| v.is_finite())
}

/// Numbers by their size, everything else by its letters. Upper and lower case are the same.
pub fn compare_values(a: &str, b: &str) -> Ordering {
    match (plain_number(a), plain_number(b)) {
        (Some(a), Some(b)) => a.total_cmp(&b),
        _ => a.trim().to_lowercase().cmp(&b.trim().to_lowercase()),
    }
}

/// One condition. The first one of a list has no `or`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FilterRule {
    /// Instead of `and`
    pub or: bool,
    pub column: String,
    pub comparison: Comparison,
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SortKey {
    pub column: String,
    pub descending: bool,
}

/// What a column of a list is for, as address blocks need to know.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum AddressPart {
    Id,
    Title,
    First,
    Middle,
    Last,
    Suffix,
    Nickname,
    JobTitle,
    Company,
    Street1,
    Street2,
    City,
    State,
    PostalCode,
    Country,
    Email,
}

impl AddressPart {
    /// Name in the dialog, name in the codes of fields, and what lists call it.
    pub const ALL: [(Self, &'static str, &'static str, &'static [&'static str]); 16] = [
        (
            Self::Id,
            "Unique Identifier",
            "",
            &["id", "uniqueidentifier", "number", "no", "customerid"],
        ),
        (
            Self::Title,
            "Courtesy Title",
            "TITLE0",
            &[
                "title",
                "courtesytitle",
                "salutation",
                "prefix",
                "mr",
                "honorific",
            ],
        ),
        (
            Self::First,
            "First Name",
            "FIRST0",
            &[
                "firstname",
                "first",
                "givenname",
                "forename",
                "fname",
                "name1",
            ],
        ),
        (
            Self::Middle,
            "Middle Name",
            "MIDDLE0",
            &["middlename", "middle", "middleinitial", "additionalname"],
        ),
        (
            Self::Last,
            "Last Name",
            "LAST0",
            &[
                "lastname",
                "last",
                "surname",
                "familyname",
                "lname",
                "name",
                "fullname",
            ],
        ),
        (Self::Suffix, "Suffix", "SUFFIX0", &["suffix", "namesuffix"]),
        (Self::Nickname, "Nickname", "NICK0", &["nickname", "nick"]),
        (
            Self::JobTitle,
            "Job Title",
            "",
            &["jobtitle", "job", "position", "role"],
        ),
        (
            Self::Company,
            "Company",
            "COMPANY",
            &[
                "company",
                "companyname",
                "organization",
                "organisation",
                "organizationname",
                "business",
                "firm",
            ],
        ),
        (
            Self::Street1,
            "Address 1",
            "STREET1",
            &[
                "address1",
                "addressline1",
                "address",
                "street",
                "streetaddress",
                "businessstreet",
                "homestreet",
                "street1",
                "address1street",
                "homeaddress",
                "workaddress",
            ],
        ),
        (
            Self::Street2,
            "Address 2",
            "STREET2",
            &[
                "address2",
                "addressline2",
                "street2",
                "businessstreet2",
                "homestreet2",
            ],
        ),
        (
            Self::City,
            "City",
            "CITY",
            &[
                "city",
                "town",
                "businesscity",
                "homecity",
                "locality",
                "address1city",
                "workcity",
            ],
        ),
        (
            Self::State,
            "State",
            "STATE",
            &[
                "state",
                "province",
                "region",
                "county",
                "stateorprovince",
                "businessstate",
                "homestate",
                "address1region",
                "workstate",
            ],
        ),
        (
            Self::PostalCode,
            "Postal Code",
            "POSTAL",
            &[
                "postalcode",
                "zipcode",
                "zip",
                "postcode",
                "businesspostalcode",
                "homepostalcode",
                "address1postalcode",
                "homezipcode",
                "workzipcode",
                "plz",
            ],
        ),
        (
            Self::Country,
            "Country or Region",
            "COUNTRY",
            &[
                "country",
                "countryorregion",
                "countryregion",
                "businesscountry",
                "businesscountryregion",
                "homecountry",
                "homecountryregion",
                "address1country",
                "nation",
            ],
        ),
        (
            Self::Email,
            "E-mail Address",
            "",
            &[
                "email",
                "emailaddress",
                "mail",
                "email1value",
                "primaryemail",
            ],
        ),
    ];

    pub fn name(self) -> &'static str {
        Self::ALL[self as usize].1
    }

    /// The part that a code such as `_FIRST0_` stands for.
    pub fn of_code(code: &str) -> Option<Self> {
        let found = Self::ALL.iter().find(|p| !p.2.is_empty() && p.2 == code);
        found.map(|p| p.0)
    }

    /// The part that a field of another program is called after, such as `First Name`.
    pub fn of_name(name: &str) -> Option<Self> {
        let name = bare(name);
        let found = Self::ALL
            .iter()
            .find(|p| bare(p.1) == name || p.3.contains(&name.as_str()));
        found.map(|p| p.0)
    }
}

/// Only the letters and digits of a name, in lower case.
fn bare(name: &str) -> String {
    let kept = name.chars().filter(|c| c.is_alphanumeric());
    kept.flat_map(char::to_lowercase).collect()
}

/// How a document is merged. Kept in the file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct MergeSettings {
    pub kind: MergeKind,
    /// Path of the file with the list.
    pub source: String,
    /// The sheet or table in that file.
    pub table: String,
    pub filter: Vec<FilterRule>,
    pub sort: Vec<SortKey>,
    /// Columns that the user chose for the parts of an address. An empty name: there is none.
    pub matches: BTreeMap<AddressPart, String>,
    /// Entries that were left out by hand, by their place in the list.
    pub left_out: Vec<usize>,
    /// For e-mail messages: the column with the addresses, the subject, and whether the document is
    /// attached to the message.
    pub mail_column: String,
    pub mail_subject: String,
    pub mail_attached: bool,
    /// Elements that are kept for Word.
    pub extras: Vec<String>,
}

/// The people that a document is for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecipientList {
    pub columns: Vec<String>,
    /// As many values in each as there are columns
    pub rows: Vec<Vec<String>>,
}

impl RecipientList {
    /// The columns Word has in a new list.
    pub const USUAL_COLUMNS: [&'static str; 13] = [
        "Title",
        "First Name",
        "Last Name",
        "Company Name",
        "Address Line 1",
        "Address Line 2",
        "City",
        "State",
        "ZIP Code",
        "Country or Region",
        "Home Phone",
        "Work Phone",
        "E-mail Address",
    ];

    /// Makes a list whose first row has the names of the columns.
    pub fn from_table(mut rows: Vec<Vec<String>>) -> Self {
        rows.retain(|r| r.iter().any(|v| !v.trim().is_empty()));
        if rows.is_empty() {
            return Self::default();
        }
        let mut columns: Vec<String> = Vec::new();
        let width = rows.iter().map(Vec::len).max().unwrap_or(0);
        let mut first = rows.remove(0);
        first.resize(width, String::new());
        // Columns without any text at the end do not count.
        while first.last().is_some_and(|c| c.trim().is_empty())
            && rows
                .iter()
                .all(|r| r.get(first.len() - 1).is_none_or(|v| v.trim().is_empty()))
        {
            first.pop();
        }
        for (n, name) in first.into_iter().enumerate() {
            let name = name.trim().trim_start_matches('\u{FEFF}').to_string();
            let base = if name.is_empty() {
                format!("Column {}", n + 1)
            } else {
                name
            };
            let mut name = base.clone();
            let mut count = 1;
            while columns.iter().any(|c| c.eq_ignore_ascii_case(&name)) {
                count += 1;
                name = format!("{base} {count}");
            }
            columns.push(name);
        }
        for row in &mut rows {
            row.resize(columns.len(), String::new());
            for value in row {
                *value = value.trim().to_string();
            }
        }
        Self { columns, rows }
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Finds a column by its name. Word writes `First_Name` for `First Name`.
    pub fn column(&self, name: &str) -> Option<usize> {
        let at = |same: &dyn Fn(&str) -> bool| self.columns.iter().position(|c| same(c));
        let plain = |t: &str| t.replace(['_', ' '], "").to_lowercase();
        at(&|c| c == name)
            .or_else(|| at(&|c| c.eq_ignore_ascii_case(name)))
            .or_else(|| at(&|c| plain(c) == plain(name)))
    }

    pub fn value(&self, row: usize, column: &str) -> Option<&str> {
        let at = self.column(column)?;
        self.rows.get(row)?.get(at).map(String::as_str)
    }

    /// The columns that the parts of an address come from.
    pub fn matched(&self, own: &BTreeMap<AddressPart, String>) -> BTreeMap<AddressPart, usize> {
        let mut out = BTreeMap::new();
        for (part, _, _, names) in AddressPart::ALL {
            let at = match own.get(&part) {
                Some(name) if name.is_empty() => None,
                Some(name) => self.column(name),
                None => names
                    .iter()
                    .find_map(|n| self.columns.iter().position(|c| bare(c) == *n)),
            };
            if let Some(at) = at {
                out.insert(part, at);
            }
        }
        out
    }

    /// The rows that take part, in their order.
    pub fn chosen(&self, how: &MergeSettings) -> Vec<usize> {
        let passes = |row: &usize| {
            let mut all = true;
            // `and` binds tighter than `or`.
            let mut any = false;
            for (n, rule) in how.filter.iter().enumerate() {
                if n > 0 && rule.or {
                    any |= all;
                    all = true;
                }
                let value = self.value(*row, &rule.column).unwrap_or("");
                all &= rule.comparison.holds(value, &rule.value);
            }
            any || all
        };
        let mut rows: Vec<usize> = (0..self.rows.len())
            .filter(|r| !how.left_out.contains(r))
            .filter(passes)
            .collect();
        rows.sort_by(|a, b| {
            let mut keys = how.sort.iter().map(|key| {
                let value = |row: usize| self.value(row, &key.column).unwrap_or("");
                let order = compare_values(value(*a), value(*b));
                if key.descending {
                    order.reverse()
                } else {
                    order
                }
            });
            keys.find(|o| *o != Ordering::Equal)
                .unwrap_or(Ordering::Equal)
        });
        rows
    }

    /// Pairs of entries that say the same, as far as names and addresses go.
    pub fn duplicates(&self, how: &MergeSettings) -> Vec<(usize, usize)> {
        let matched = self.matched(&how.matches);
        let key = |row: &Vec<String>| {
            use AddressPart as A;
            let parts = [A::First, A::Last, A::Company, A::Street1, A::City, A::Email];
            let values = parts.iter().filter_map(|p| matched.get(p));
            let values: Vec<String> = values
                .map(|c| row.get(*c).map_or(String::new(), |v| bare(v)))
                .collect();
            if values.is_empty() {
                row.iter().map(|v| bare(v)).collect()
            } else {
                values
            }
        };
        let mut seen: BTreeMap<Vec<String>, usize> = BTreeMap::new();
        let mut out = Vec::new();
        for (n, row) in self.rows.iter().enumerate() {
            let key = key(row);
            if key.iter().all(String::is_empty) {
                continue;
            }
            match seen.get(&key) {
                Some(first) => out.push((*first, n)),
                None => {
                    seen.insert(key, n);
                }
            }
        }
        out
    }
}
