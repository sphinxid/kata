//! Workbooks (`.xlsx`): the values of their sheets, and simple ones to go with charts.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{Cursor, Read, Write as _};

use kata_model::Moment;
pub use kata_model::graphic::chart::column_name;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

use crate::OoxmlError;
use crate::reader::SecurityLimits;
use crate::writer::xml_escape;
use crate::xml_tree::Node;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Cell {
    #[default]
    Empty,
    Text(String),
    Number(f64),
    Day(Moment),
}

impl Cell {
    pub fn text(&self) -> String {
        match self {
            Self::Empty => String::new(),
            Self::Text(text) => text.clone(),
            Self::Number(n) => number_text(*n),
            Self::Day(day) if (day.hour, day.minute, day.second) == (0, 0, 0) => {
                day.show("M/d/yyyy")
            }
            Self::Day(day) => day.show("M/d/yyyy h:mm AM/PM"),
        }
    }
}

/// Without the noise of the last digits: `0.1 + 0.2` is `0.3`.
pub fn number_text(n: f64) -> String {
    let rounded = format!("{n:.12}");
    let text = rounded.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0" } else { text }.to_string()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<Cell>>,
}

/// More would not fit on a screen or into memory.
const MOST_ROWS: usize = 200_000;
const MOST_COLUMNS: usize = 16_384;

fn text_of(node: &Node<'_>, out: &mut String) {
    match node.name.as_str() {
        "t" => {
            let text = quick_xml::escape::unescape(node.inner);
            out.push_str(&text.map_or_else(|_| node.text.clone(), std::borrow::Cow::into_owned));
        }
        // How words are read aloud in Japanese
        "rPh" => {}
        _ => {
            for child in &node.children {
                text_of(child, out);
            }
        }
    }
}

/// Column and row of a place such as `BC12`, counted from zero.
fn place(name: &str) -> Option<(usize, usize)> {
    let letters = name.chars().take_while(char::is_ascii_alphabetic);
    let mut column = 0_usize;
    let mut count = 0;
    for c in letters {
        column = column * 26 + (c.to_ascii_uppercase() as usize - 'A' as usize + 1);
        count += 1;
        if column > MOST_COLUMNS {
            return None;
        }
    }
    let row: usize = name.get(count..)?.parse().ok()?;
    (column > 0 && row > 0).then(|| (column - 1, row - 1))
}

/// Days are numbers that count from the end of 1899, or from 1904.
pub(crate) fn day(number: f64, from_1904: bool) -> Option<Moment> {
    let number = if from_1904 { number + 1462.0 } else { number };
    if !(0.0..2_958_466.0).contains(&number) {
        return None;
    }
    let mut left = number.floor() as i64;
    // Excel believes that 1900 was a leap year.
    if left < 60 {
        left += 1;
    }
    let mut year = 1899;
    let mut month = 12;
    left += 29;
    loop {
        let days = i64::from(kata_model::moment::days_in_month(year, month));
        if left < days {
            break;
        }
        left -= days;
        month += 1;
        if month > 12 {
            (year, month) = (year + 1, 1);
        }
    }
    let seconds = (number.fract() * 86_400.0).round() as u32;
    let seconds = seconds.min(86_399);
    Some(Moment {
        hour: seconds / 3600,
        minute: seconds / 60 % 60,
        second: seconds % 60,
        ..Moment::day(year, month, left as u32 + 1)?
    })
}

/// Which formats of cells show dates.
fn date_formats(styles: Option<&str>) -> Vec<bool> {
    let Some(root) = styles.and_then(|xml| Node::parse(xml, "styleSheet", &[])) else {
        return Vec::new();
    };
    let own = root.child("numFmts").into_iter().flat_map(|n| &n.children);
    let own: BTreeMap<i64, bool> = own
        .filter_map(|n| {
            let code = n.attr("formatCode")?;
            // Texts and colours can have the letters of dates in them.
            let mut plain = String::new();
            let mut closed = None;
            for c in code.chars() {
                match (closed, c) {
                    (Some(end), c) if c == end => closed = None,
                    (Some(_), _) => {}
                    (None, '"') => closed = Some('"'),
                    (None, '[') => closed = Some(']'),
                    (None, c) => plain.push(c.to_ascii_lowercase()),
                }
            }
            Some((n.int("numFmtId")?, plain.contains(['y', 'd', 'h'])))
        })
        .collect();
    let formats = root.child("cellXfs").into_iter().flat_map(|n| &n.children);
    formats
        .map(|xf| {
            let id = xf.int("numFmtId").unwrap_or(0);
            let usual = (14..=22).contains(&id) || (45..=47).contains(&id);
            own.get(&id).copied().unwrap_or(usual)
        })
        .collect()
}

fn read_sheet(xml: &str, shared: &[String], dates: &[bool], from_1904: bool) -> Vec<Vec<Cell>> {
    let mut rows: Vec<Vec<Cell>> = Vec::new();
    let Some(data) = Node::parse(xml, "sheetData", &[]) else {
        return rows;
    };
    let mut next_row = 0;
    for row in data.children.iter().filter(|r| r.name == "row") {
        let at = row.int("r").and_then(|r| usize::try_from(r - 1).ok());
        let at = at.unwrap_or(next_row);
        if at >= MOST_ROWS {
            break;
        }
        next_row = at + 1;
        if rows.len() <= at {
            rows.resize(at + 1, Vec::new());
        }
        let cells = &mut rows[at];
        for cell in row.children.iter().filter(|c| c.name == "c") {
            let column = cell.attr("r").and_then(place).map_or(cells.len(), |p| p.0);
            let raw = cell.child("v").map_or("", |v| v.text.trim());
            let value = match cell.attr("t") {
                Some("s") => {
                    let text = raw.parse::<usize>().ok().and_then(|n| shared.get(n));
                    text.map_or(Cell::Empty, |t| Cell::Text(t.clone()))
                }
                Some("inlineStr") => {
                    let mut text = String::new();
                    if let Some(is) = cell.child("is") {
                        text_of(is, &mut text);
                    }
                    Cell::Text(text)
                }
                Some("str" | "e") => {
                    let inner = cell.child("v").map_or("", |v| v.inner);
                    let text = quick_xml::escape::unescape(inner);
                    Cell::Text(text.map_or_else(|_| raw.into(), std::borrow::Cow::into_owned))
                }
                Some("b") => Cell::Text(if raw == "1" { "TRUE" } else { "FALSE" }.into()),
                Some("d") => Moment::read(raw).map_or(Cell::Text(raw.into()), Cell::Day),
                _ => {
                    let style = cell.int("s").and_then(|s| usize::try_from(s).ok());
                    let is_day = style.and_then(|s| dates.get(s)).copied().unwrap_or(false);
                    match raw.parse::<f64>() {
                        Ok(n) if is_day => day(n, from_1904).map_or(Cell::Number(n), Cell::Day),
                        Ok(n) => Cell::Number(n),
                        Err(_) => Cell::Empty,
                    }
                }
            };
            if cells.len() <= column {
                cells.resize(column + 1, Cell::Empty);
            }
            cells[column] = value;
        }
    }
    rows
}

/// Reads the values of all sheets that hold cells.
pub fn read_workbook(bytes: &[u8]) -> Result<Vec<Sheet>, OoxmlError> {
    let limits = SecurityLimits::default();
    let mut archive = ZipArchive::new(Cursor::new(bytes))?;
    if archive.len() > limits.max_entries {
        return Err(OoxmlError::ResourceLimitExceeded(
            "too many parts in the workbook".into(),
        ));
    }
    let mut parts: BTreeMap<String, String> = BTreeMap::new();
    let mut left = limits.max_total_uncompressed_bytes;
    for n in 0..archive.len() {
        let mut entry = archive.by_index(n)?;
        let name = entry.name()?.trim_start_matches('/').to_string();
        let is_xml = std::path::Path::new(&name)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("xml") || e.eq_ignore_ascii_case("rels"));
        if !is_xml {
            continue;
        }
        let mut text = Vec::new();
        (&mut entry).take(left as u64 + 1).read_to_end(&mut text)?;
        if text.len() > left {
            return Err(OoxmlError::ResourceLimitExceeded(
                "the workbook is too large".into(),
            ));
        }
        left -= text.len();
        parts.insert(name, String::from_utf8_lossy(&text).into_owned());
    }
    let book = parts
        .get("xl/workbook.xml")
        .ok_or_else(|| OoxmlError::MissingPart("xl/workbook.xml".into()))?;
    let root = Node::parse(book, "workbook", &[])
        .ok_or_else(|| OoxmlError::Xml("the workbook cannot be read".into()))?;
    let from_1904 = root.child("workbookPr").is_some_and(|p| p.flag("date1904"));
    let mut shared = Vec::new();
    if let Some(xml) = parts.get("xl/sharedStrings.xml")
        && let Some(list) = Node::parse(xml, "sst", &[])
    {
        for item in list.children.iter().filter(|c| c.name == "si") {
            let mut text = String::new();
            text_of(item, &mut text);
            shared.push(text);
        }
    }
    let dates = date_formats(parts.get("xl/styles.xml").map(String::as_str));
    let rels = parts.get("xl/_rels/workbook.xml.rels");
    let rels = rels.and_then(|xml| Node::parse(xml, "Relationships", &[]));
    let target = |id: &str| {
        let mut all = rels.iter().flat_map(|r| &r.children);
        let target = all.find(|r| r.attr("Id") == Some(id))?.attr("Target")?;
        Some(match target.strip_prefix('/') {
            Some(whole) => whole.to_string(),
            None => format!("xl/{target}"),
        })
    };
    let mut out = Vec::new();
    let sheets = root.child("sheets").into_iter().flat_map(|s| &s.children);
    for sheet in sheets {
        let part = sheet.attr("id").and_then(target);
        if let Some(xml) = part.and_then(|p| parts.get(&p)) {
            out.push(Sheet {
                name: sheet.attr("name").unwrap_or("Sheet").to_string(),
                rows: read_sheet(xml, &shared, &dates, from_1904),
            });
        }
    }
    Ok(out)
}

/// Writes one sheet with texts and numbers.
pub fn write_workbook(sheet: &Sheet) -> Result<Vec<u8>, OoxmlError> {
    const HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
    const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    const RELS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let mut data = String::new();
    for (r, row) in sheet.rows.iter().enumerate() {
        let _ = write!(data, r#"<row r="{}">"#, r + 1);
        for (c, cell) in row.iter().enumerate() {
            let at = format!("{}{}", column_name(c), r + 1);
            match cell {
                Cell::Empty => {}
                Cell::Number(n) => {
                    let _ = write!(data, r#"<c r="{at}"><v>{n}</v></c>"#);
                }
                other => {
                    let _ = write!(
                        data,
                        r#"<c r="{at}" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
                        xml_escape(&other.text())
                    );
                }
            }
        }
        data.push_str("</row>");
    }
    let name = if sheet.name.is_empty() {
        "Sheet1"
    } else {
        &sheet.name
    };
    let mime = "application/vnd.openxmlformats-officedocument.spreadsheetml";
    let package = "http://schemas.openxmlformats.org/package/2006";
    let parts = [
        (
            "[Content_Types].xml",
            format!(
                concat!(
                    r#"{0}<Types xmlns="{1}/content-types">"#,
                    r#"<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>"#,
                    r#"<Default Extension="xml" ContentType="application/xml"/>"#,
                    r#"<Override PartName="/xl/workbook.xml" ContentType="{2}.sheet.main+xml"/>"#,
                    r#"<Override PartName="/xl/worksheets/sheet1.xml" ContentType="{2}.worksheet+xml"/></Types>"#
                ),
                HEAD, package, mime
            ),
        ),
        (
            "_rels/.rels",
            format!(
                concat!(
                    r#"{0}<Relationships xmlns="{1}/relationships"><Relationship Id="rId1" "#,
                    r#"Type="{2}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
                ),
                HEAD, package, RELS
            ),
        ),
        (
            "xl/workbook.xml",
            format!(
                concat!(
                    r#"{}<workbook xmlns="{}" xmlns:r="{}"><sheets>"#,
                    r#"<sheet name="{}" sheetId="1" r:id="rId1"/></sheets></workbook>"#
                ),
                HEAD,
                MAIN,
                RELS,
                xml_escape(name)
            ),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            format!(
                concat!(
                    r#"{0}<Relationships xmlns="{1}/relationships"><Relationship Id="rId1" "#,
                    r#"Type="{2}/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#
                ),
                HEAD, package, RELS
            ),
        ),
        (
            "xl/worksheets/sheet1.xml",
            format!(r#"{HEAD}<worksheet xmlns="{MAIN}"><sheetData>{data}</sheetData></worksheet>"#),
        ),
    ];
    let mut out = Cursor::new(Vec::new());
    let mut zip = ZipWriter::new(&mut out);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, text) in parts {
        zip.start_file(name, options)?;
        zip.write_all(text.as_bytes())?;
    }
    zip.finish()?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheets_survive() {
        let sheet = Sheet {
            name: "People & more".into(),
            rows: vec![
                vec![Cell::Text("Name".into()), Cell::Text("Paid".into())],
                vec![Cell::Text(" Ann <b> ".into()), Cell::Number(12.5)],
                vec![Cell::Empty, Cell::Number(-3.0)],
            ],
        };
        let back = read_workbook(&write_workbook(&sheet).unwrap()).unwrap();
        assert_eq!(back, [sheet]);
    }

    #[test]
    fn places_and_days() {
        assert_eq!(place("A1"), Some((0, 0)));
        assert_eq!(place("AB10"), Some((27, 9)));
        assert_eq!((place("7"), place("A"), place("A0")), (None, None, None));
        assert_eq!((column_name(0), column_name(27)), ("A".into(), "AB".into()));
        let shown = |n: f64| day(n, false).map(|d| d.show("yyyy-MM-dd HH:mm"));
        assert_eq!(shown(1.0).unwrap(), "1900-01-01 00:00");
        assert_eq!(shown(61.0).unwrap(), "1900-03-01 00:00");
        assert_eq!(shown(46_385.75).unwrap(), "2026-12-29 18:00");
        assert_eq!(number_text(0.1 + 0.2), "0.3");
    }
}
