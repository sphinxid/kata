//! Lists of people for mail merge, from tables, workbooks, documents and address books.

use std::path::Path;

use kata_model::{Block, Document, RecipientList};
use kata_ooxml::sheet::{Cell, read_workbook};

use crate::IoError;

/// A sheet of a workbook or a table of a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedList {
    pub name: String,
    pub list: RecipientList,
}

/// Reads all lists of a file. Most kinds of files only have one.
pub fn read_recipient_lists(path: &Path) -> Result<Vec<NamedList>, IoError> {
    let kind = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let one = |list: RecipientList| {
        vec![NamedList {
            name: String::new(),
            list,
        }]
    };
    let text = || -> Result<String, IoError> { Ok(decoded(&std::fs::read(path)?)) };
    let mut lists = match kind.to_ascii_lowercase().as_str() {
        "xlsx" | "xlsm" => {
            let sheets =
                read_workbook(&std::fs::read(path)?).map_err(|e| IoError::Format(e.to_string()))?;
            let lists = sheets.into_iter().map(|sheet| NamedList {
                name: sheet.name,
                list: RecipientList::from_table(
                    sheet
                        .rows
                        .iter()
                        .map(|r| r.iter().map(Cell::text).collect())
                        .collect(),
                ),
            });
            lists.collect()
        }
        "json" => one(parse_json_list(&text()?)?),
        "vcf" => one(parse_cards(&text()?)),
        "csv" | "tsv" | "txt" | "tab" | "" => one(short(parse_csv_list(&text()?))),
        _ => tables_of(&crate::open_document_file(path)?),
    };
    lists.retain(|l| !l.list.is_empty() || lists_nothing_else(kind));
    if lists.iter().all(|l| l.list.columns.is_empty()) {
        return Err(IoError::Format("there is no list of people in it".into()));
    }
    Ok(lists)
}

/// Outlook writes about ninety columns for contacts, most of them empty. Those are left out.
fn short(mut list: RecipientList) -> RecipientList {
    const MANY: usize = 40;
    if list.columns.len() < MANY {
        return list;
    }
    let used: Vec<bool> = (0..list.columns.len())
        .map(|n| {
            list.rows
                .iter()
                .any(|r| r.get(n).is_some_and(|v| !v.is_empty()))
        })
        .collect();
    let keep = |row: &mut Vec<String>| {
        let mut used = used.iter();
        row.retain(|_| used.next().is_none_or(|u| *u));
    };
    keep(&mut list.columns);
    list.rows.iter_mut().for_each(keep);
    list
}

/// A list without entries is still one that can be filled in.
fn lists_nothing_else(kind: &str) -> bool {
    matches!(kind.to_ascii_lowercase().as_str(), "csv" | "tsv" | "txt")
}

/// Old programs do not write UTF-8.
fn decoded(bytes: &[u8]) -> String {
    let wide = |of: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes[2..].as_chunks().0.iter().map(|p| of(*p)).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, ..] => wide(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => wide(u16::from_be_bytes),
        _ => match std::str::from_utf8(bytes) {
            Ok(text) => text.trim_start_matches('\u{FEFF}').to_string(),
            Err(_) => bytes.iter().map(|b| char::from(*b)).collect(),
        },
    }
}

/// Reads values with commas, semicolons or tabs between them. The first row has the names.
pub fn parse_csv_list(text: &str) -> RecipientList {
    let text = text.trim_start_matches('\u{FEFF}');
    // What the first row has most of, outside of quotes, is between the values. Commas are the
    // most usual ones within them.
    let mut counts = [(',', 0), ('|', 0), (';', 0), ('\t', 0)];
    let mut quoted = false;
    for c in text.chars() {
        match c {
            '"' => quoted = !quoted,
            '\n' if !quoted => break,
            c if !quoted => {
                for (sign, count) in &mut counts {
                    *count += i32::from(*sign == c);
                }
            }
            _ => {}
        }
    }
    let best = counts.iter().max_by_key(|c| c.1).filter(|c| c.1 > 0);
    let sign = best.map_or(',', |b| b.0);
    let mut rows = vec![Vec::new()];
    let mut value = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let end = |rows: &mut Vec<Vec<String>>, value: &mut String| {
            if let Some(row) = rows.last_mut() {
                row.push(std::mem::take(value));
            }
        };
        match c {
            '"' if quoted && chars.next_if_eq(&'"').is_some() => value.push('"'),
            '"' if quoted => quoted = false,
            '"' if value.trim().is_empty() => {
                value.clear();
                quoted = true;
            }
            c if quoted => value.push(c),
            c if c == sign => end(&mut rows, &mut value),
            '\r' => {}
            '\n' => {
                end(&mut rows, &mut value);
                rows.push(Vec::new());
            }
            c => value.push(c),
        }
    }
    if let Some(row) = rows.last_mut() {
        row.push(value);
    }
    RecipientList::from_table(rows)
}

pub fn write_csv_list(list: &RecipientList) -> String {
    let mut out = String::new();
    for row in std::iter::once(&list.columns).chain(&list.rows) {
        let values = row.iter().map(|value| {
            if value.contains([',', '"', '\n', '\r', ';', '\t']) {
                format!("\"{}\"", value.replace('"', "\"\""))
            } else {
                value.clone()
            }
        });
        let values: Vec<String> = values.collect();
        out.push_str(&values.join(","));
        out.push('\n');
    }
    out
}

/// Reads a list of flat objects: `[{"Name": "Ann", "Paid": 100}, ...]`.
pub fn parse_json_list(json: &str) -> Result<RecipientList, IoError> {
    let format = |why: String| IoError::Format(why);
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format(format!("invalid JSON: {e}")))?;
    let items = value
        .as_array()
        .ok_or_else(|| format("the list has to be an array of objects".into()))?;
    let mut columns: Vec<String> = Vec::new();
    for item in items {
        let entry = item
            .as_object()
            .ok_or_else(|| format("each entry of the list has to be an object".into()))?;
        for key in entry.keys() {
            if !columns.contains(key) {
                columns.push(key.clone());
            }
        }
    }
    let shown = |value: Option<&serde_json::Value>| match value {
        None | Some(serde_json::Value::Null) => String::new(),
        Some(serde_json::Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
    };
    let rows = items.iter().map(|item| {
        let values = columns.iter().map(|c| shown(item.get(c)));
        values.collect()
    });
    let rows = rows.collect();
    Ok(RecipientList { columns, rows })
}

/// Reads `=C3=BC` in an encoding such as `Windows-1252`. Line breaks become spaces.
fn quoted_printable(text: &str, encoding: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('=') {
        bytes.extend(rest[..at].bytes());
        let code = rest.get(at + 1..at + 3);
        let code = code.and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match code {
            Some(b'\r') => {}
            Some(b'\n') => bytes.push(b' '),
            Some(byte) => bytes.push(byte),
            None => bytes.push(b'='),
        }
        rest = &rest[at + if code.is_some() { 3 } else { 1 }..];
    }
    bytes.extend(rest.bytes());
    let encoding = encoding_rs::Encoding::for_label(encoding.as_bytes());
    let encoding = encoding.unwrap_or(encoding_rs::UTF_8);
    encoding.decode(&bytes).0.into_owned()
}

/// Reads an address book of contact cards.
fn parse_cards(text: &str) -> RecipientList {
    // Long lines go on after a space, and in the way of Outlook after a `=`.
    let mut whole = String::with_capacity(text.len());
    let mut goes_on = false;
    for line in text.lines() {
        if !goes_on {
            whole.push('\n');
        }
        let head = line.split(':').next().unwrap_or("").to_ascii_uppercase();
        let quoted = goes_on || head.contains("QUOTED-PRINTABLE");
        goes_on = quoted && line.ends_with('=');
        whole.push_str(if goes_on {
            &line[..line.len() - 1]
        } else {
            line
        });
    }
    let text = whole
        .replace("\r\n", "\n")
        .replace("\n ", "")
        .replace("\n\t", "");
    let columns = RecipientList::USUAL_COLUMNS.map(str::to_string).to_vec();
    let mut rows = Vec::new();
    let mut card: Vec<String> = Vec::new();
    for line in text.lines() {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let mut name = name.split(';');
        let key = name.next().unwrap_or("").to_ascii_uppercase();
        // Cards can be in groups: `item1.EMAIL`.
        let key = key.rsplit('.').next().unwrap_or("");
        let kinds: Vec<String> = name.map(str::to_ascii_uppercase).collect();
        let is = |kind: &str| kinds.iter().any(|k| k.contains(kind));
        let decoded = is("QUOTED-PRINTABLE").then(|| {
            let label = kinds.iter().find_map(|k| k.strip_prefix("CHARSET="));
            quoted_printable(value, label.unwrap_or("UTF-8"))
        });
        let value = decoded.as_deref().unwrap_or(value);
        let mut parts: Vec<String> = vec![String::new()];
        let mut chars = value.chars();
        while let Some(c) = chars.next() {
            let last = parts.len() - 1;
            match c {
                '\\' => match chars.next() {
                    Some('n' | 'N') => parts[last].push(' '),
                    Some(c) => parts[last].push(c),
                    None => {}
                },
                ';' => parts.push(String::new()),
                c => parts[last].push(c),
            }
        }
        let part = |n: usize| parts.get(n).map(|p| p.trim().to_string());
        let mut put = |column: usize, value: Option<String>| {
            if let (Some(place), Some(value)) = (card.get_mut(column), value)
                && place.is_empty()
            {
                *place = value;
            }
        };
        match key {
            "BEGIN" => card = vec![String::new(); columns.len()],
            "END" => {
                if card.iter().any(|v| !v.is_empty()) {
                    rows.push(std::mem::take(&mut card));
                }
            }
            "N" => {
                put(0, part(3));
                put(1, part(1));
                put(2, part(0));
            }
            "FN" => {
                // Only for cards without the parts of the name
                if let Some(whole) = part(0) {
                    let (first, last) = whole.rsplit_once(' ').unwrap_or(("", &whole));
                    if card
                        .get(1..3)
                        .is_some_and(|n| n.iter().all(String::is_empty))
                    {
                        card[1] = first.to_string();
                        card[2] = last.to_string();
                    }
                }
            }
            "ORG" => put(3, part(0)),
            "ADR" => {
                put(4, part(2));
                put(5, part(1));
                put(6, part(3));
                put(7, part(4));
                put(8, part(5));
                put(9, part(6));
            }
            "TEL" => put(if is("WORK") { 11 } else { 10 }, part(0)),
            "EMAIL" => put(12, part(0)),
            _ => {}
        }
    }
    RecipientList { columns, rows }
}

fn tables_of(doc: &Document) -> Vec<NamedList> {
    let blocks = doc.sections.iter().flat_map(|s| &s.blocks);
    let tables = blocks.filter_map(|b| match b {
        Block::Table(id) => doc.tables.get(id),
        Block::Paragraph(_) => None,
    });
    let text = |blocks: &[Block]| {
        let lines = blocks.iter().filter_map(|b| match b {
            Block::Paragraph(id) => doc.paragraph(*id).map(kata_model::Paragraph::visible_text),
            Block::Table(_) => None,
        });
        lines.collect::<Vec<_>>().join("\n")
    };
    tables
        .enumerate()
        .map(|(n, table)| NamedList {
            name: format!("Table {}", n + 1),
            list: RecipientList::from_table(
                table
                    .rows
                    .iter()
                    .map(|r| r.cells.iter().map(|c| text(&c.blocks)).collect())
                    .collect(),
            ),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_with_any_separator() {
        let list =
            parse_csv_list("\u{FEFF}Name;Note\r\n\"O\"\"Hara\";\"two\nlines; here\"\r\n\r\n");
        assert_eq!(list.columns, ["Name", "Note"]);
        assert_eq!(list.rows, [["O\"Hara", "two\nlines; here"]]);
        assert_eq!(parse_csv_list(&write_csv_list(&list)), list);
        let tabs = parse_csv_list("A\tB, C\n1\t2");
        assert_eq!(tabs.columns, ["A", "B, C"]);
        // Names of columns are different, and short rows are filled up.
        let odd = parse_csv_list("Name,Name,\nAnn\nBob,x,y");
        assert_eq!(odd.columns, ["Name", "Name 2", "Column 3"]);
        assert_eq!(odd.rows[0], ["Ann", "", ""]);
        assert_eq!(parse_csv_list(""), RecipientList::default());
    }

    #[test]
    fn contact_cards() {
        let cards = "BEGIN:VCARD\r\nVERSION:3.0\r\nN:Lovelace;Ada;;Countess;\r\nORG:Engines\\, Ltd\r\n\
                     ADR;TYPE=HOME:;;12 Square;London;;W1;UK\r\nitem1.EMAIL;TYPE=INTERNET:ada@example.com\r\n\
                     END:VCARD\r\nBEGIN:VCARD\r\nFN:Alan M.\r\n  Turing\r\nEND:VCARD\r\n";
        let list = parse_cards(cards);
        assert_eq!(list.value(0, "Last Name"), Some("Lovelace"));
        assert_eq!(list.value(0, "Company Name"), Some("Engines, Ltd"));
        assert_eq!(list.value(0, "City"), Some("London"));
        assert_eq!(list.value(0, "E-mail Address"), Some("ada@example.com"));
        assert_eq!(list.value(1, "First Name"), Some("Alan M."));
        assert_eq!(list.value(1, "Last Name"), Some("Turing"));
    }

    #[test]
    fn contact_cards_of_outlook() {
        let list = parse_cards(
            "BEGIN:VCARD\r\nVERSION:2.1\r\nN;LANGUAGE=en-us;CHARSET=Windows-1252;\
             ENCODING=QUOTED-PRINTABLE:M=FCller;Zo=EB\r\n\
             ADR;WORK;PREF;ENCODING=QUOTED-PRINTABLE:;;1 Main St=0D=0A=\r\n\
             Floor 2;Bonn;;53111;Germany\r\n\
             EMAIL;PREF;INTERNET:zoe@example.org\r\nEND:VCARD\r\n",
        );
        let row = &list.rows[0];
        assert_eq!((row[1].as_str(), row[2].as_str()), ("Zoë", "Müller"));
        assert_eq!(
            (row[4].as_str(), row[6].as_str()),
            ("1 Main St Floor 2", "Bonn")
        );
        assert_eq!(row[12], "zoe@example.org");
    }
}
