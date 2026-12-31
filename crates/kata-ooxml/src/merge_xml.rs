//! Mail merge in the settings of a file.

use std::fmt::Write as _;

use kata_model::{AddressPart, Comparison, FilterRule, MergeKind, MergeSettings, SortKey};

use crate::writer::xml_escape;
use crate::xml_tree::Node;

/// The variable with the entries that the user left out.
pub(crate) const LEFT_OUT: &str = "KataLeftOut";
pub(crate) const SOURCE_ID: &str = "rIdMailMergeSource";

const KINDS: [(MergeKind, &str); 5] = [
    (MergeKind::Letters, "formLetters"),
    (MergeKind::Envelopes, "envelopes"),
    (MergeKind::Labels, "mailingLabels"),
    (MergeKind::Directory, "catalog"),
    (MergeKind::Email, "email"),
];

fn name_in_query(name: &str) -> String {
    format!("`{}`", name.replace('`', ""))
}

fn text_in_query(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

fn write_query(m: &MergeSettings) -> String {
    let mut out = format!(
        "SELECT * FROM {}",
        name_in_query(if m.table.is_empty() {
            &m.source
        } else {
            &m.table
        })
    );
    for (n, rule) in m.filter.iter().enumerate() {
        out.push_str(match (n, rule.or) {
            (0, _) => " WHERE ",
            (_, true) => " OR ",
            _ => " AND ",
        });
        let column = name_in_query(&rule.column);
        let _ = match rule.comparison {
            Comparison::Blank => write!(out, "{column} IS NULL"),
            Comparison::NotBlank => write!(out, "{column} IS NOT NULL"),
            Comparison::Contains => {
                let value = text_in_query(&format!("%{}%", rule.value));
                write!(out, "{column} LIKE {value}")
            }
            Comparison::DoesNotContain => {
                let value = text_in_query(&format!("%{}%", rule.value));
                write!(out, "{column} NOT LIKE {value}")
            }
            other => {
                let sign = Comparison::ALL[other as usize].2;
                write!(out, "{column} {sign} {}", text_in_query(&rule.value))
            }
        };
    }
    for (n, key) in m.sort.iter().enumerate() {
        out.push_str(if n == 0 { " ORDER BY " } else { ", " });
        let _ = write!(
            out,
            "{} {}",
            name_in_query(&key.column),
            if key.descending { "DESC" } else { "ASC" }
        );
    }
    out
}

/// The words of a query. Names and texts keep what they are in front.
fn query_words(query: &str) -> Vec<(char, String)> {
    let mut out = Vec::new();
    let mut chars = query.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '`' | '"' | '[' => {
                let end = if c == '[' { ']' } else { c };
                let name: String = chars.by_ref().take_while(|c| *c != end).collect();
                out.push(('`', name));
            }
            '\'' => {
                let mut text = String::new();
                while let Some(c) = chars.next() {
                    if c == '\'' && chars.next_if_eq(&'\'').is_none() {
                        break;
                    }
                    text.push(c);
                }
                out.push(('\'', text));
            }
            '<' | '>' | '=' => {
                let mut sign = c.to_string();
                while let Some(c) = chars.next_if(|c| matches!(c, '<' | '>' | '=')) {
                    sign.push(c);
                }
                out.push(('=', sign));
            }
            ',' => out.push((',', String::new())),
            c if c.is_whitespace() || matches!(c, '(' | ')' | ';') => {}
            c => {
                let mut word = c.to_string();
                while let Some(c) =
                    chars.next_if(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-' | '#'))
                {
                    word.push(c);
                }
                out.push(('a', word));
            }
        }
    }
    out
}

/// Reads as much of a query as a filter can say. The rest is left out.
fn read_query(query: &str, m: &mut MergeSettings) {
    let words = query_words(query);
    let is = |at: usize, word: &str| {
        words
            .get(at)
            .is_some_and(|(kind, w)| *kind == 'a' && w.eq_ignore_ascii_case(word))
    };
    let position = |word: &str| (0..words.len()).find(|n| is(*n, word));
    if let Some((_, table)) = position("FROM").and_then(|n| words.get(n + 1)) {
        m.table.clone_from(table);
    }
    let order = position("ORDER").unwrap_or(words.len());
    let mut at = position("WHERE").map_or(order, |n| n + 1);
    let mut or = false;
    while at < order {
        let Some((_, column)) = words.get(at).cloned() else {
            break;
        };
        let value = |n: usize| words.get(n).map(|w| w.1.clone()).unwrap_or_default();
        let (comparison, text, next) = match words.get(at + 1) {
            Some(('=', sign)) => {
                let known = Comparison::ALL.iter().find(|c| c.2 == sign);
                let known = known.map_or(Comparison::Equal, |c| c.0);
                (known, value(at + 2), at + 3)
            }
            _ if is(at + 1, "IS") && is(at + 2, "NOT") => {
                (Comparison::NotBlank, String::new(), at + 4)
            }
            _ if is(at + 1, "IS") => (Comparison::Blank, String::new(), at + 3),
            _ if is(at + 1, "LIKE") => (Comparison::Contains, value(at + 2), at + 3),
            _ if is(at + 1, "NOT") && is(at + 2, "LIKE") => {
                (Comparison::DoesNotContain, value(at + 3), at + 4)
            }
            _ => break,
        };
        let is_like = matches!(
            comparison,
            Comparison::Contains | Comparison::DoesNotContain
        );
        m.filter.push(FilterRule {
            or,
            column,
            comparison,
            value: if is_like {
                text.trim_matches('%').to_string()
            } else {
                text
            },
        });
        or = is(next, "OR");
        at = next + 1;
    }
    let mut at = order + 2;
    while let Some((_, column)) = words.get(at) {
        m.sort.push(SortKey {
            column: column.clone(),
            descending: is(at + 1, "DESC"),
        });
        at += 1;
        while words.get(at).is_some_and(|w| w.0 == 'a') {
            at += 1;
        }
        at += 1;
    }
}

pub(crate) fn read(settings: &str, source: Option<&str>) -> Option<MergeSettings> {
    let root = Node::parse(settings, "mailMerge", &[])?;
    let mut out = MergeSettings::default();
    for node in &root.children {
        let val = node.attr("val").unwrap_or("");
        match node.name.as_str() {
            "mainDocumentType" => {
                let kind = KINDS.iter().find(|k| k.1 == val);
                out.kind = kind.map_or(MergeKind::Letters, |k| k.0);
            }
            "query" => read_query(val, &mut out),
            "odso" => {
                for (n, field) in node
                    .children
                    .iter()
                    .filter(|c| c.name == "fieldMapData")
                    .enumerate()
                {
                    let get = |name: &str| field.child(name).and_then(|n| n.attr("val"));
                    // Word has them in the order of its dialog.
                    let part = get("mappedName")
                        .and_then(AddressPart::of_name)
                        .or_else(|| AddressPart::ALL.get(n).map(|p| p.0));
                    if let (Some(part), Some(name)) = (part, get("name")) {
                        out.matches.insert(part, name.to_string());
                    }
                }
            }
            "addressFieldName" => out.mail_column = val.to_string(),
            "mailSubject" => out.mail_subject = val.to_string(),
            "mailAsAttachment" => out.mail_attached = !matches!(val, "0" | "false" | "off"),
            // It goes with the kind.
            "destination" if val == "email" => {}
            "dataType" | "connectString" | "dataSource" | "activeRecord" | "viewMergedData"
            | "linkToQuery" => {}
            _ => out.extras.push(node.outer.to_string()),
        }
    }
    out.source = file_path(source.unwrap_or(""));
    if out.table == out.source {
        out.table.clear();
    }
    let vars = Node::parse(settings, "docVars", &[]);
    let own = vars.iter().flat_map(|v| &v.children);
    let mut own = own.filter(|v| v.attr("name") == Some(LEFT_OUT));
    if let Some(list) = own.next().and_then(|v| v.attr("val")) {
        out.left_out = list.split(',').filter_map(|n| n.parse().ok()).collect();
    }
    Some(out)
}

fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let code = (bytes[at] == b'%')
            .then(|| text.get(at + 1..at + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        if let Some(byte) = code {
            out.push(byte);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

/// The file that the address of a relationship means.
fn file_path(address: &str) -> String {
    let Some(rest) = address.strip_prefix("file://") else {
        return percent_decoded(address);
    };
    let path = percent_decoded(rest);
    match path.strip_prefix('/') {
        // `C:\...` has no slash in front, and Windows writes paths the other way.
        Some(p) if p.as_bytes().get(1) == Some(&b':') => p.replace('/', "\\"),
        Some(_) => path,
        // A file on another computer: `\\server\folder\...`
        None => format!("//{path}").replace('/', "\\"),
    }
}

/// The address of a file for a relationship.
pub(crate) fn file_address(path: &str) -> String {
    let path = if path.starts_with('/') {
        path.to_string()
    } else {
        path.replace('\\', "/")
    };
    let mut out = String::from(if path.starts_with("//") {
        "file:"
    } else if path.starts_with('/') {
        "file://"
    } else {
        "file:///"
    });
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~:".contains(&b) {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

pub(crate) fn write(m: &MergeSettings, out: &mut String) {
    let kind = KINDS.iter().find(|k| k.0 == m.kind).map_or("", |k| k.1);
    let _ = write!(
        out,
        r#"  <w:mailMerge><w:mainDocumentType w:val="{kind}"/>"#
    );
    if !m.source.is_empty() {
        let _ = write!(
            out,
            concat!(
                r#"<w:dataType w:val="textFile"/><w:connectString w:val=""/>"#,
                r#"<w:query w:val="{}"/><w:dataSource r:id="{}"/>"#
            ),
            xml_escape(&write_query(m)),
            SOURCE_ID
        );
    }
    // The order of the elements is fixed; `checkErrors` is the only other one after these.
    let is_last = |e: &&String| e.contains("checkErrors");
    m.extras
        .iter()
        .filter(|e| !is_last(e))
        .for_each(|e| out.push_str(e));
    if m.kind == MergeKind::Email {
        out.push_str(r#"<w:destination w:val="email"/>"#);
    }
    if !m.mail_column.is_empty() {
        let name = xml_escape(&m.mail_column);
        let _ = write!(out, r#"<w:addressFieldName w:val="{name}"/>"#);
    }
    if !m.mail_subject.is_empty() {
        let subject = xml_escape(&m.mail_subject);
        let _ = write!(out, r#"<w:mailSubject w:val="{subject}"/>"#);
    }
    if m.mail_attached {
        out.push_str("<w:mailAsAttachment/>");
    }
    m.extras
        .iter()
        .filter(is_last)
        .for_each(|e| out.push_str(e));
    if !m.matches.is_empty() {
        out.push_str("<w:odso>");
        for (part, name) in &m.matches {
            let kind = if name.is_empty() { "null" } else { "dbColumn" };
            let _ = write!(out, r#"<w:fieldMapData><w:type w:val="{kind}"/>"#);
            let _ = write!(
                out,
                concat!(
                    r#"<w:name w:val="{}"/><w:mappedName w:val="{}"/>"#,
                    r#"<w:column w:val="0"/><w:lid w:val="en-US"/></w:fieldMapData>"#
                ),
                xml_escape(name),
                xml_escape(part.name())
            );
        }
        out.push_str("</w:odso>");
    }
    out.push_str("</w:mailMerge>\n");
}

pub(crate) fn write_left_out(m: &MergeSettings, out: &mut String) {
    if !m.left_out.is_empty() {
        let list: Vec<String> = m.left_out.iter().map(ToString::to_string).collect();
        let _ = writeln!(
            out,
            r#"  <w:docVars><w:docVar w:name="{LEFT_OUT}" w:val="{}"/></w:docVars>"#,
            list.join(",")
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_survive_as_queries() {
        let rule = |or, column: &str, comparison, value: &str| FilterRule {
            or,
            column: column.into(),
            comparison,
            value: value.into(),
        };
        let m = MergeSettings {
            source: "/tmp/my people.csv".into(),
            table: "Sheet 1$".into(),
            filter: vec![
                rule(false, "City", Comparison::Equal, "O'Hara"),
                rule(true, "Amount", Comparison::GreaterOrEqual, "12"),
                rule(false, "Name", Comparison::Contains, "ann"),
                rule(false, "Mail", Comparison::NotBlank, ""),
            ],
            sort: vec![
                SortKey {
                    column: "Last Name".into(),
                    descending: true,
                },
                SortKey {
                    column: "City".into(),
                    descending: false,
                },
            ],
            ..MergeSettings::default()
        };
        let mut back = MergeSettings {
            source: m.source.clone(),
            ..MergeSettings::default()
        };
        read_query(&write_query(&m), &mut back);
        assert_eq!(back, m);
        for (path, address) in [
            ("/tmp/my people.csv", "file:///tmp/my%20people.csv"),
            (r"C:\Data\people.csv", "file:///C:/Data/people.csv"),
            (r"\\server\lists\a.csv", "file://server/lists/a.csv"),
        ] {
            assert_eq!(file_address(path), address);
            assert_eq!(file_path(address), path);
        }
        // What Word writes
        let mut word = MergeSettings::default();
        let query = "SELECT * FROM `Office Address List`  WHERE ((`City` = 'Rome' AND `City` IS NOT NULL )) ORDER BY `City` ASC";
        read_query(query, &mut word);
        assert_eq!(word.filter.len(), 2);
        assert_eq!(word.sort[0].column, "City");
    }
}
