//! Workbooks that can be changed. What is not understood stays as it is in the file.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{Cursor, Read, Write as _};

use kata_model::graphic::chart::column_name;
use kata_model::workbook::format::shows_dates;
use kata_model::workbook::{
    Area, Book, Cell, Fault, GENERAL, Look, Move, Sheet, Side, Value, moved,
};
use kata_primitives::{Color, HalfPt};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

use crate::OoxmlError;
use crate::reader::SecurityLimits;
use crate::sheet::Sheet as Values;
use crate::writer::xml_escape;
use crate::xml_tree::Node;

/// Column widths are counted in digits of 7 pixels.
const POINTS_PER_DIGIT: f64 = 7.0 * 0.75;
const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const RELS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const WORKBOOK: &str = "xl/workbook.xml";
const WORKBOOK_RELS: &str = "xl/_rels/workbook.xml.rels";
const TYPES: &str = "[Content_Types].xml";

type Parts = Vec<(String, Vec<u8>)>;

fn parts_of(bytes: &[u8]) -> Result<Parts, OoxmlError> {
    let limits = SecurityLimits::default();
    let mut archive = ZipArchive::new(Cursor::new(bytes))?;
    if archive.len() > limits.max_entries {
        return Err(OoxmlError::ResourceLimitExceeded(
            "too many parts in the workbook".into(),
        ));
    }
    let mut left = limits.max_total_uncompressed_bytes;
    let mut parts = Vec::new();
    for n in 0..archive.len() {
        let mut entry = archive.by_index(n)?;
        let name = entry.name()?.trim_start_matches('/').to_string();
        if name.ends_with('/') {
            continue;
        }
        let mut data = Vec::new();
        (&mut entry).take(left as u64 + 1).read_to_end(&mut data)?;
        if data.len() > left {
            return Err(OoxmlError::ResourceLimitExceeded(
                "the workbook is too large".into(),
            ));
        }
        left -= data.len();
        parts.push((name, data));
    }
    Ok(parts)
}

fn text_of(parts: &Parts, name: &str) -> Option<String> {
    let part = parts.iter().find(|p| p.0.eq_ignore_ascii_case(name))?;
    Some(String::from_utf8_lossy(&part.1).into_owned())
}

/// Names and parts of all sheets with cells.
fn sheets_of(parts: &Parts) -> Result<Vec<(String, String, bool)>, OoxmlError> {
    let book = text_of(parts, WORKBOOK).ok_or_else(|| OoxmlError::MissingPart(WORKBOOK.into()))?;
    let root = Node::parse(&book, "workbook", &[])
        .ok_or_else(|| OoxmlError::Xml("the workbook cannot be read".into()))?;
    let rels = text_of(parts, WORKBOOK_RELS).unwrap_or_default();
    let rels = Node::parse(&rels, "Relationships", &[]);
    let mut out = Vec::new();
    for sheet in root.child("sheets").into_iter().flat_map(|s| &s.children) {
        let id = sheet.attr("id");
        let mut all = rels.iter().flat_map(|r| &r.children);
        let rel = all.find(|r| r.attr("Id") == id);
        let is_sheet = rel.and_then(|r| r.attr("Type"));
        let target = rel.and_then(|r| r.attr("Target"));
        let (Some(true), Some(target)) = (is_sheet.map(|t| t.ends_with("/worksheet")), target)
        else {
            continue;
        };
        let part = match target.strip_prefix('/') {
            Some(whole) => whole.to_string(),
            None => format!("xl/{target}"),
        };
        let hidden = sheet.attr("state").is_some_and(|s| s != "visible");
        out.push((
            sheet.attr("name").unwrap_or("Sheet").to_string(),
            part,
            hidden,
        ));
    }
    Ok(out)
}

// ------------------------------------------------------------------------------------------- looks

/// The number formats that have a number instead of a code.
const FORMATS: [(i64, &str); 28] = [
    (0, GENERAL),
    (1, "0"),
    (2, "0.00"),
    (3, "#,##0"),
    (4, "#,##0.00"),
    (9, "0%"),
    (10, "0.00%"),
    (11, "0.00E+00"),
    (12, "# ?/?"),
    (13, "# ??/??"),
    (14, "m/d/yyyy"),
    (15, "d-mmm-yy"),
    (16, "d-mmm"),
    (17, "mmm-yy"),
    (18, "h:mm AM/PM"),
    (19, "h:mm:ss AM/PM"),
    (20, "h:mm"),
    (21, "h:mm:ss"),
    (22, "m/d/yyyy h:mm"),
    (37, "#,##0_);(#,##0)"),
    (38, "#,##0_);[Red](#,##0)"),
    (39, "#,##0.00_);(#,##0.00)"),
    (40, "#,##0.00_);[Red](#,##0.00)"),
    (45, "mm:ss"),
    (46, "[h]:mm:ss"),
    (47, "mm:ss.0"),
    (48, "##0.0E+0"),
    (49, "@"),
];

/// The colours that old files give by number.
const INDEXED: [u32; 56] = [
    0x0000_0000,
    0x00FF_FFFF,
    0x00FF_0000,
    0x0000_FF00,
    0x0000_00FF,
    0x00FF_FF00,
    0x00FF_00FF,
    0x0000_FFFF,
    0x0080_0000,
    0x0000_8000,
    0x0000_0080,
    0x0080_8000,
    0x0080_0080,
    0x0000_8080,
    0x00C0_C0C0,
    0x0080_8080,
    0x0099_99FF,
    0x0099_3366,
    0x00FF_FFCC,
    0x00CC_FFFF,
    0x0066_0066,
    0x00FF_8080,
    0x0000_66CC,
    0x00CC_CCFF,
    0x0000_0080,
    0x00FF_00FF,
    0x00FF_FF00,
    0x0000_FFFF,
    0x0080_0080,
    0x0080_0000,
    0x0000_8080,
    0x0000_00FF,
    0x0000_CCFF,
    0x00CC_FFFF,
    0x00CC_FFCC,
    0x00FF_FF99,
    0x0099_CCFF,
    0x00FF_99CC,
    0x00CC_99FF,
    0x00FF_CC99,
    0x0033_66FF,
    0x0033_CCCC,
    0x0099_CC00,
    0x00FF_CC00,
    0x00FF_9900,
    0x00FF_6600,
    0x0066_6699,
    0x0096_9696,
    0x0000_3366,
    0x0033_9966,
    0x0000_3300,
    0x0033_3300,
    0x0099_3300,
    0x0099_3366,
    0x0033_3399,
    0x0033_3333,
];

fn rgb(value: u32) -> Color {
    let [_, r, g, b] = value.to_be_bytes();
    Color::rgb(r, g, b)
}

/// Makes a colour lighter (above zero) or darker, in the way of spreadsheets.
fn tinted(color: Color, tint: f64) -> Color {
    if tint == 0.0 {
        return color;
    }
    let [r, g, b] = [color.r, color.g, color.b].map(|c| f64::from(c) / 255.0);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let old = f64::midpoint(most, least);
    let new = if tint < 0.0 {
        old * (1.0 + tint)
    } else {
        old * (1.0 - tint) + tint
    };
    let new = new.clamp(0.0, 1.0);
    let strength = |light: f64| 1.0 - (2.0 * light - 1.0).abs();
    let factor = if strength(old) > 1e-9 {
        strength(new) / strength(old)
    } else {
        0.0
    };
    let one = |c: f64| (((c - old) * factor + new).clamp(0.0, 1.0) * 255.0).round() as u8;
    Color::rgb(one(r), one(g), one(b))
}

fn theme_colors(parts: &Parts) -> Vec<Color> {
    let xml = parts
        .iter()
        .find(|(name, _)| name.starts_with("xl/theme/theme"))
        .map(|(_, data)| String::from_utf8_lossy(data).into_owned())
        .unwrap_or_default();
    let usual = [
        0x00FF_FFFF,
        0x0000_0000,
        0x00E7_E6E6,
        0x0044_546A,
        0x0044_72C4,
        0x00ED_7D31,
        0x00A5_A5A5,
        0x00FF_C000,
        0x005B_9BD5,
        0x0070_AD47,
        0x0005_63C1,
        0x0095_4F72,
    ];
    let mut colors: Vec<Color> = usual.into_iter().map(rgb).collect();
    if let Some(scheme) = Node::parse(&xml, "clrScheme", &[]) {
        let names = [
            "lt1", "dk1", "lt2", "dk2", "accent1", "accent2", "accent3", "accent4", "accent5",
            "accent6", "hlink", "folHlink",
        ];
        for (color, name) in colors.iter_mut().zip(names) {
            let own = scheme.child(name).and_then(|n| n.children.first());
            let hex = own.and_then(|c| c.attr("lastClr").or_else(|| c.attr("val")));
            if let Some(value) = hex.and_then(|h| u32::from_str_radix(h, 16).ok()) {
                *color = rgb(value);
            }
        }
    }
    colors
}

fn read_color(node: &Node<'_>, theme: &[Color]) -> Option<Color> {
    let base = if let Some(hex) = node.attr("rgb") {
        let hex = hex.get(hex.len().checked_sub(6)?..)?;
        rgb(u32::from_str_radix(hex, 16).ok()?)
    } else if let Some(n) = node.int("theme") {
        *theme.get(usize::try_from(n).ok()?)?
    } else {
        // The first eight come twice.
        let n = usize::try_from(node.int("indexed")?).ok()?;
        rgb(*INDEXED.get(if n >= 8 { n - 8 } else { n })?)
    };
    let tint = node
        .attr("tint")
        .and_then(|t| t.parse().ok())
        .unwrap_or(0.0);
    Some(tinted(base, tint))
}

fn children<'a, 'b>(root: Option<&'a Node<'b>>, name: &str) -> &'a [Node<'b>] {
    let list = root.and_then(|r| r.child(name));
    list.map_or(&[], |n| n.children.as_slice())
}

fn read_looks(xml: &str, theme: &[Color]) -> Vec<(Look, Option<usize>)> {
    let root = Node::parse(xml, "styleSheet", &[]);
    let list = |name: &str| children(root.as_ref(), name).iter();
    let codes: BTreeMap<i64, &str> = list("numFmts")
        .filter_map(|n| Some((n.int("numFmtId")?, n.attr("formatCode")?)))
        .collect();
    let fonts: Vec<&Node<'_>> = list("fonts").collect();
    let fills: Vec<&Node<'_>> = list("fills").collect();
    let borders: Vec<&Node<'_>> = list("borders").collect();
    let mut looks = Vec::new();
    for (n, xf) in list("cellXfs").enumerate() {
        let mut look = Look::default();
        let part = |list: &[&'_ Node<'_>], id: &str| -> Option<usize> {
            let at = usize::try_from(xf.int(id)?).ok()?;
            (at < list.len()).then_some(at)
        };
        if let Some(font) = part(&fonts, "fontId").map(|at| fonts[at]) {
            let on = |name: &str| {
                font.child(name)
                    .is_some_and(|b| !matches!(b.attr("val"), Some("0" | "false" | "none")))
            };
            (look.bold, look.italic) = (on("b"), on("i"));
            (look.underline, look.strike) = (on("u"), on("strike"));
            let size = font
                .child("sz")
                .and_then(|s| s.attr("val")?.parse::<f64>().ok());
            if let Some(size) = size {
                look.size = HalfPt((size * 2.0).round().clamp(2.0, 818.0) as u16);
            }
            if let Some(name) = font.child("name").and_then(|n| n.attr("val")) {
                look.font = name.to_string();
            }
            look.color = font.child("color").and_then(|c| read_color(c, theme));
        }
        if let Some(fill) = part(&fills, "fillId").map(|at| fills[at])
            && let Some(pattern) = fill.child("patternFill")
            && !matches!(pattern.attr("patternType"), None | Some("none" | "gray125"))
        {
            look.fill = pattern.child("fgColor").and_then(|c| read_color(c, theme));
        }
        if let Some(border) = part(&borders, "borderId").map(|at| borders[at]) {
            for (edge, name) in look
                .edges
                .iter_mut()
                .zip(["left", "top", "right", "bottom"])
            {
                let own = border.child(name);
                let own = own.filter(|b| b.attr("style").is_some_and(|s| s != "none"));
                *edge = own.map(|b| {
                    let color = b.child("color").and_then(|c| read_color(c, theme));
                    color.unwrap_or(Color::BLACK)
                });
            }
        }
        if let Some(place) = xf.child("alignment") {
            look.side = match place.attr("horizontal") {
                Some("left") => Side::Left,
                Some("center" | "centerContinuous") => Side::Center,
                Some("right") => Side::Right,
                _ => Side::Usual,
            };
            look.wrap = place.flag("wrapText");
        }
        let id = xf.int("numFmtId").unwrap_or(0);
        let usual = FORMATS.iter().find(|f| f.0 == id).map(|f| f.1);
        look.format = codes.get(&id).copied().or(usual).unwrap_or(GENERAL).into();
        looks.push((look, Some(n)));
    }
    if looks.is_empty() {
        looks.push((Look::default(), Some(0)));
    }
    looks
}

// ----------------------------------------------------------------------------------------- reading

fn all_text(node: &Node<'_>, out: &mut String) {
    match node.name.as_str() {
        "t" => {
            let text = quick_xml::escape::unescape(node.inner);
            out.push_str(&text.map_or_else(|_| node.text.clone(), std::borrow::Cow::into_owned));
        }
        "rPh" => {}
        _ => node.children.iter().for_each(|c| all_text(c, out)),
    }
}

fn number_at(node: &Node<'_>, name: &str) -> Option<f64> {
    let n: f64 = node.attr(name)?.parse().ok()?;
    n.is_finite().then_some(n)
}

/// What a sheet has that would no longer fit if rows or columns moved.
const HOLDS: [(&str, &str); 14] = [
    ("tableParts", "tables"),
    ("drawing", "pictures or charts"),
    ("legacyDrawing", "comments"),
    ("oleObjects", "embedded objects"),
    ("controls", "buttons"),
    ("conditionalFormatting", "conditional formats"),
    ("dataValidations", "rules for values"),
    ("autoFilter", "a filter"),
    ("hyperlinks", "links"),
    ("protectedRanges", "protected parts"),
    ("rowBreaks", "page breaks"),
    ("colBreaks", "page breaks"),
    ("scenarios", "scenarios"),
    ("extLst", "features of newer programs"),
];

fn read_sheet(xml: &str, shared: &[String]) -> Option<Sheet> {
    let root = Node::parse(xml, "worksheet", &[])?;
    let mut sheet = Sheet {
        usual_width: 48.0,
        usual_height: 15.0,
        locked: root
            .child("sheetProtection")
            .is_some_and(|p| p.flag("sheet")),
        ..Sheet::default()
    };
    let views = root.child("sheetViews").and_then(|v| v.children.first());
    sheet.hides_lines =
        views.is_some_and(|v| matches!(v.attr("showGridLines"), Some("0" | "false")));
    if let Some(usual) = root.child("sheetFormatPr") {
        if let Some(height) = number_at(usual, "defaultRowHeight") {
            sheet.usual_height = height.clamp(0.0, 409.0);
        }
        if let Some(width) = number_at(usual, "defaultColWidth") {
            sheet.usual_width = (width * POINTS_PER_DIGIT).clamp(0.0, 1_400.0);
        }
    }
    for col in root.child("cols").into_iter().flat_map(|c| &c.children) {
        let (Some(from), Some(to)) = (col.int("min"), col.int("max")) else {
            continue;
        };
        let width = if col.flag("hidden") {
            0.0
        } else {
            let width = number_at(col, "width").map(|w| w * POINTS_PER_DIGIT);
            width.unwrap_or(sheet.usual_width).clamp(0.0, 1_400.0)
        };
        // The last ones often go on to the end of the sheet.
        for column in from.clamp(1, 16_384)..=to.clamp(1, 16_384).min(from.saturating_add(255)) {
            sheet.widths.insert(column as usize - 1, width);
        }
    }
    for merged in root
        .child("mergeCells")
        .into_iter()
        .flat_map(|m| &m.children)
    {
        sheet
            .merged
            .extend(merged.attr("ref").and_then(Area::named));
    }
    let holds = HOLDS.iter().find(|(name, _)| root.child(name).is_some());
    sheet.holds = holds.map(|h| h.1);
    // Formulas that are only written once for many cells
    let mut masters: BTreeMap<i64, (usize, usize, String)> = BTreeMap::new();
    let mut next_row = 0;
    for row in root
        .child("sheetData")
        .into_iter()
        .flat_map(|d| &d.children)
    {
        let at = row.int("r").and_then(|r| usize::try_from(r - 1).ok());
        let at = at.unwrap_or(next_row).min(1_048_575);
        next_row = at + 1;
        if row.flag("hidden") {
            sheet.heights.insert(at, 0.0);
        } else if let Some(height) = number_at(row, "ht") {
            sheet.heights.insert(at, height.clamp(0.0, 409.0));
        }
        let mut next_column = 0;
        for c in row.children.iter().filter(|c| c.name == "c") {
            let place = c.attr("r").and_then(Area::named);
            let column = place.map_or(next_column, |p| p.cols[0]);
            next_column = column + 1;
            let raw = c.child("v").map_or("", |v| v.text.trim());
            let kind = c.attr("t").unwrap_or("n");
            let value = match kind {
                "s" => {
                    let text = raw.parse::<usize>().ok().and_then(|n| shared.get(n));
                    text.map_or(Value::Empty, |t| Value::Text(t.clone()))
                }
                "inlineStr" => {
                    let mut text = String::new();
                    if let Some(is) = c.child("is") {
                        all_text(is, &mut text);
                    }
                    Value::Text(text)
                }
                "str" => {
                    let inner = c.child("v").map_or("", |v| v.inner);
                    let text = quick_xml::escape::unescape(inner);
                    Value::Text(text.map_or_else(|_| raw.into(), std::borrow::Cow::into_owned))
                }
                "e" => Value::Error(Fault::named(raw).unwrap_or(Fault::Value)),
                "b" => Value::Bool(raw == "1"),
                "d" => kata_model::Moment::read(raw).map_or(Value::Text(raw.into()), |day| {
                    Value::Number(kata_model::workbook::format::number_of(day))
                }),
                _ => raw.parse().map_or(Value::Empty, |n: f64| {
                    if n.is_finite() {
                        Value::Number(n)
                    } else {
                        Value::Empty
                    }
                }),
            };
            let mut cell = Cell {
                value,
                look: c
                    .int("s")
                    .and_then(|s| usize::try_from(s).ok())
                    .unwrap_or(0),
                ..Cell::default()
            };
            let mut attributes = String::new();
            for (name, value) in c.attributes() {
                if name != "r" && name != "s" {
                    let _ = write!(attributes, r#" {name}="{}""#, xml_escape(value));
                }
            }
            cell.kept = Some((attributes, c.inner.to_string()));
            if let Some(f) = c.child("f") {
                let code = f.text.trim().to_string();
                match f.attr("t") {
                    Some("array" | "dataTable") => {
                        (cell.formula, cell.frozen) = (Some(code), true);
                    }
                    Some("shared") => {
                        let group = f.int("si").unwrap_or(0);
                        if code.is_empty() {
                            cell.formula = masters.get(&group).map(|(r, c, master)| {
                                let down = at as i64 - *r as i64;
                                let right = column as i64 - *c as i64;
                                moved(master, Move::Copy(down, right))
                            });
                        } else {
                            masters.insert(group, (at, column, code.clone()));
                            cell.formula = Some(code);
                        }
                    }
                    _ if !code.is_empty() => cell.formula = Some(code),
                    _ => {}
                }
            }
            sheet.cells.insert((at, column), cell);
        }
    }
    Some(sheet)
}

/// Reads a workbook with all that Kata can show and change.
pub fn read_book(bytes: &[u8]) -> Result<Book, OoxmlError> {
    let parts = parts_of(bytes)?;
    let main = text_of(&parts, WORKBOOK).ok_or_else(|| OoxmlError::MissingPart(WORKBOOK.into()))?;
    let root = Node::parse(&main, "workbook", &[])
        .ok_or_else(|| OoxmlError::Xml("the workbook cannot be read".into()))?;
    let mut shared = Vec::new();
    if let Some(xml) = text_of(&parts, "xl/sharedStrings.xml")
        && let Some(list) = Node::parse(&xml, "sst", &[])
    {
        for item in list.children.iter().filter(|c| c.name == "si") {
            let mut text = String::new();
            all_text(item, &mut text);
            shared.push(text);
        }
    }
    let theme = theme_colors(&parts);
    let mut book = Book {
        looks: read_looks(
            &text_of(&parts, "xl/styles.xml").unwrap_or_default(),
            &theme,
        ),
        from_1904: root.child("workbookPr").is_some_and(|p| p.flag("date1904")),
        file: std::sync::Arc::new(bytes.to_vec()),
        ..Book::default()
    };
    // Other parts look at the cells too.
    let linked = parts.iter().find_map(|(name, _)| {
        [
            ("/charts/", "charts"),
            ("/pivot", "pivot tables"),
            ("/externalLinks/", "links to other files"),
        ]
        .into_iter()
        .find(|(part, _)| name.contains(part))
        .map(|(_, what)| what)
    });
    for (name, part, hidden) in sheets_of(&parts)? {
        let xml = text_of(&parts, &part).ok_or_else(|| OoxmlError::MissingPart(part.clone()))?;
        let mut sheet = read_sheet(&xml, &shared)
            .ok_or_else(|| OoxmlError::Xml(format!("the sheet {name} cannot be read")))?;
        for cell in sheet.cells.values_mut() {
            cell.look = cell.look.min(book.looks.len() - 1);
            // Days are counted from another one. They are only shown.
            if let Value::Number(n) = &mut cell.value
                && book.from_1904
                && shows_dates(&book.looks[cell.look].0.format)
            {
                *n += 1462.0;
            }
        }
        sheet.locked |= book.from_1904;
        sheet.holds = sheet.holds.or(linked);
        sheet.fixed = headings(&parts, &part);
        (sheet.name, sheet.hidden) = (name, hidden);
        book.sheets.push(sheet);
    }
    if book.sheets.is_empty() {
        return Err(OoxmlError::Xml("there is no sheet in the workbook".into()));
    }
    for name in root
        .child("definedNames")
        .into_iter()
        .flat_map(|n| &n.children)
    {
        if let Some(own) = name.attr("name") {
            let sheet = name
                .int("localSheetId")
                .and_then(|n| usize::try_from(n).ok());
            book.names
                .insert((own.to_lowercase(), sheet), name.text.trim().to_string());
        }
    }
    let view = root.child("bookViews").and_then(|v| v.children.first());
    let active = view.and_then(|v| v.int("activeTab")).unwrap_or(0);
    // Sheets with only a chart are not among ours.
    let sheets = root.child("sheets").into_iter().flat_map(|s| &s.children);
    let active = sheets.into_iter().nth(usize::try_from(active).unwrap_or(0));
    let active = active.and_then(|s| s.attr("name"));
    book.active = book
        .sheets
        .iter()
        .position(|s| Some(s.name.as_str()) == active)
        .unwrap_or(0);
    let shown = root.child("oleSize").and_then(|o| o.attr("ref"));
    book.shown = shown.and_then(Area::named);
    // Some programs leave it to the reader to work formulas out.
    let missing = |c: &Cell| c.formula.is_some() && !c.frozen && c.value == Value::Empty;
    if book.sheets.iter().any(|s| s.cells.values().any(missing)) {
        book.calculate(None);
    }
    Ok(book)
}

/// The headings of the tables on a sheet. Their texts are in another part as well.
fn headings(parts: &Parts, sheet: &str) -> Vec<Area> {
    let (folder, file) = sheet.rsplit_once('/').unwrap_or(("", sheet));
    let rels = text_of(parts, &format!("{folder}/_rels/{file}.rels")).unwrap_or_default();
    let Some(rels) = Node::parse(&rels, "Relationships", &[]) else {
        return Vec::new();
    };
    let tables = rels
        .children
        .iter()
        .filter(|r| r.attr("Type").is_some_and(|t| t.ends_with("/table")));
    let mut out = Vec::new();
    for table in tables.filter_map(|r| r.attr("Target")) {
        let file = table.rsplit('/').next().unwrap_or(table);
        let xml = text_of(parts, &format!("xl/tables/{file}")).unwrap_or_default();
        if let Some(root) = Node::parse(&xml, "table", &[])
            && root.int("headerRowCount") != Some(0)
            && let Some(mut area) = root.attr("ref").and_then(Area::named)
        {
            area.rows[1] = area.rows[0];
            out.push(area);
        }
    }
    out
}

/// A book with these values and no looks.
pub fn plain_book(values: &Values) -> Book {
    let mut book = Book::new();
    if !values.name.is_empty() {
        book.sheets[0].name.clone_from(&values.name);
    }
    for (r, row) in values.rows.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            let text = match cell {
                crate::sheet::Cell::Text(text) => format!("'{text}"),
                other => other.text(),
            };
            book.enter(0, r, c, &text);
        }
    }
    book
}

// ----------------------------------------------------------------------------------------- writing

const EMPTY_STYLES: &str = concat!(
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
    r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">"#,
    r#"<fonts count="1"><font><sz val="11"/><name val="Calibri"/><family val="2"/></font></fonts>"#,
    r#"<fills count="2"><fill><patternFill patternType="none"/></fill>"#,
    r#"<fill><patternFill patternType="gray125"/></fill></fills>"#,
    r#"<borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders>"#,
    r#"<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>"#,
    r#"<cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/></cellXfs>"#,
    r#"<cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles>"#,
    "</styleSheet>"
);
const HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const SHEET_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml";

fn empty_sheet() -> String {
    format!(r#"{HEAD}<worksheet xmlns="{MAIN}" xmlns:r="{RELS}"><sheetData/></worksheet>"#)
}

/// A workbook without any sheet.
fn empty_parts() -> Parts {
    let package = "http://schemas.openxmlformats.org/package/2006";
    let mime = "application/vnd.openxmlformats-officedocument.spreadsheetml";
    let types = format!(
        concat!(
            r#"{0}<Types xmlns="{1}/content-types">"#,
            r#"<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>"#,
            r#"<Default Extension="xml" ContentType="application/xml"/>"#,
            r#"<Override PartName="/xl/workbook.xml" ContentType="{2}.sheet.main+xml"/>"#,
            r#"<Override PartName="/xl/styles.xml" ContentType="{2}.styles+xml"/></Types>"#
        ),
        HEAD, package, mime
    );
    let rels = |inner: String| {
        format!(r#"{HEAD}<Relationships xmlns="{package}/relationships">{inner}</Relationships>"#)
    };
    let first = format!(
        r#"<Relationship Id="rId1" Type="{RELS}/officeDocument" Target="xl/workbook.xml"/>"#
    );
    let styles = format!(r#"<Relationship Id="rId1" Type="{RELS}/styles" Target="styles.xml"/>"#);
    let book = format!(
        r#"{HEAD}<workbook xmlns="{MAIN}" xmlns:r="{RELS}"><bookViews><workbookView/></bookViews><sheets></sheets></workbook>"#
    );
    [
        (TYPES, types),
        ("_rels/.rels", rels(first)),
        (WORKBOOK, book),
        (WORKBOOK_RELS, rels(styles)),
        ("xl/styles.xml", EMPTY_STYLES.to_string()),
    ]
    .map(|(name, text)| (name.to_string(), text.into_bytes()))
    .into()
}

fn set(parts: &mut Parts, name: &str, text: String) {
    match parts.iter_mut().find(|p| p.0.eq_ignore_ascii_case(name)) {
        Some(part) => part.1 = text.into_bytes(),
        None => parts.push((name.to_string(), text.into_bytes())),
    }
}

/// Where an element is in a text: its start, the start and end of its content, and its end.
fn span(whole: &str, node: &Node<'_>) -> [usize; 4] {
    let from = node.outer.as_ptr() as usize - whole.as_ptr() as usize;
    let to = from + node.outer.len();
    if node.inner.is_empty() {
        let inner = node.outer.find('>').map_or(to, |n| from + n + 1);
        return [from, inner, inner, to];
    }
    let inner = node.inner.as_ptr() as usize - whole.as_ptr() as usize;
    [from, inner, inner + node.inner.len(), to]
}

/// The prefix that a text uses for the elements of workbooks, such as `x:`.
fn prefix(xml: &str, root: &str) -> String {
    let outer = Node::parse(xml, root, &[]).map_or("", |n| n.outer);
    let name = outer.trim_start_matches('<');
    let name = &name[..name
        .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .unwrap_or(0)];
    name.strip_suffix(root).unwrap_or("").to_string()
}

/// Puts an element in the place of the one with its name, or after the last of those that come
/// before it.
fn put(xml: &str, root: &str, name: &str, before: &[&str], element: &str) -> String {
    let Some(tree) = Node::parse(xml, root, &[]) else {
        return xml.to_string();
    };
    let old: Vec<[usize; 4]> = tree
        .children
        .iter()
        .filter(|c| c.name == name)
        .map(|c| span(xml, c))
        .collect();
    let (from, to) = if let (Some(first), Some(last)) = (old.first(), old.last()) {
        (first[0], last[3])
    } else {
        let last = tree
            .children
            .iter()
            .rfind(|c| before.contains(&c.name.as_str()));
        let at = last.map_or_else(|| span(xml, &tree)[1], |c| span(xml, c)[3]);
        (at, at)
    };
    format!("{}{element}{}", &xml[..from], &xml[to..])
}

/// Adds an element at the end of a list and gives its number. `<list/>` is opened.
fn append(xml: &mut String, list: &str, element: &str) -> usize {
    let (at, count, open) = {
        let Some(node) = Node::parse(xml, list, &[]) else {
            return 0;
        };
        (
            span(xml, &node),
            node.children.len(),
            node.outer.ends_with("/>"),
        )
    };
    let mut start = xml[at[0]..at[1]]
        .trim_end_matches("/>")
        .trim_end_matches('>')
        .to_string();
    if let Some(from) = start.find(" count=\"") {
        let end = start[from + 8..]
            .find('"')
            .map_or(start.len(), |n| from + 9 + n);
        start.replace_range(from..end, &format!(" count=\"{}\"", count + 1));
    }
    let name = start[1..]
        .split(char::is_whitespace)
        .next()
        .unwrap_or(list)
        .to_string();
    let inner = if open { "" } else { &xml[at[1]..at[2]] };
    let new = format!("{start}>{inner}{element}</{name}>");
    xml.replace_range(at[0]..at[3], &new);
    count
}

fn hex(color: Color) -> String {
    format!("FF{:02X}{:02X}{:02X}", color.r, color.g, color.b)
}

/// Adds the looks that are not in the file yet. Returns the number of each look in the file.
fn write_looks(book: &Book, xml: &mut String) -> Vec<usize> {
    let p = prefix(xml, "styleSheet");
    let mut numbers = Vec::new();
    for (n, (look, base)) in book.looks.iter().enumerate() {
        let original = base.filter(|b| *b == n && !book.file.is_empty());
        if let Some(number) = original.or((n == 0 && book.file.is_empty()).then_some(0)) {
            numbers.push(number);
            continue;
        }
        let from = base.unwrap_or(0);
        let old = base.map_or_else(Look::default, |b| book.looks[b].0.clone());
        let (attributes, font, rest) = {
            let list = Node::parse(xml, "cellXfs", &[]);
            let xf = list.as_ref().and_then(|l| l.children.get(from));
            let attributes: Vec<(String, String)> =
                xf.map_or(Vec::new(), |x| x.attributes().to_vec());
            let font_id = xf
                .and_then(|x| usize::try_from(x.int("fontId")?).ok())
                .unwrap_or(0);
            let fonts = Node::parse(xml, "fonts", &[]);
            let font = fonts.as_ref().and_then(|f| f.children.get(font_id));
            let kept = font.map_or(String::new(), |f| {
                let others = f.children.iter().filter(|c| {
                    !matches!(
                        c.name.as_str(),
                        "b" | "i" | "u" | "strike" | "sz" | "color" | "name" | "scheme"
                    )
                });
                others.map(|c| c.outer).collect()
            });
            let color = font
                .and_then(|f| f.child("color"))
                .map_or("", |c| c.outer)
                .to_string();
            let scheme = font
                .and_then(|f| f.child("scheme"))
                .map_or("", |c| c.outer)
                .to_string();
            let rest = xf.map_or(String::new(), |x| {
                let others = x.children.iter().filter(|c| c.name != "alignment");
                others.map(|c| c.outer).collect()
            });
            (attributes, (kept, color, scheme), rest)
        };
        let mut own: BTreeMap<String, String> = attributes.into_iter().collect();
        let mut give = |id: &str, value: usize, apply: &str| {
            own.insert(id.into(), value.to_string());
            own.insert(apply.into(), "1".into());
        };
        let letters = |l: &Look| {
            (
                l.bold,
                l.italic,
                l.underline,
                l.strike,
                l.size,
                l.font.clone(),
                l.color,
            )
        };
        if letters(look) != letters(&old) {
            let mut out = format!("<{p}font>");
            for (on, name) in [
                (look.bold, "b"),
                (look.italic, "i"),
                (look.strike, "strike"),
                (look.underline, "u"),
            ] {
                if on {
                    let _ = write!(out, "<{p}{name}/>");
                }
            }
            let _ = write!(out, r#"<{p}sz val="{}"/>"#, f64::from(look.size.0) / 2.0);
            match look.color {
                color if color == old.color => out.push_str(&font.1),
                Some(color) => {
                    let _ = write!(out, r#"<{p}color rgb="{}"/>"#, hex(color));
                }
                None => {}
            }
            let _ = write!(
                out,
                r#"<{p}name val="{}"/>{}"#,
                xml_escape(&look.font),
                font.0
            );
            if look.font == old.font {
                out.push_str(&font.2);
            }
            let _ = write!(out, "</{p}font>");
            give("fontId", append(xml, "fonts", &out), "applyFont");
        }
        if look.fill != old.fill {
            let id = look.fill.map_or(0, |color| {
                let fill = format!(
                    concat!(
                        r#"<{0}fill><{0}patternFill patternType="solid"><{0}fgColor rgb="{1}"/>"#,
                        r#"<{0}bgColor indexed="64"/></{0}patternFill></{0}fill>"#
                    ),
                    p,
                    hex(color)
                );
                append(xml, "fills", &fill)
            });
            give("fillId", id, "applyFill");
        }
        if look.edges != old.edges {
            let mut out = format!("<{p}border>");
            // In this order
            for (n, name) in [(0, "left"), (2, "right"), (1, "top"), (3, "bottom")] {
                let _ = match look.edges[n] {
                    Some(color) => write!(
                        out,
                        r#"<{p}{name} style="thin"><{p}color rgb="{}"/></{p}{name}>"#,
                        hex(color)
                    ),
                    None => write!(out, "<{p}{name}/>"),
                };
            }
            let _ = write!(out, "<{p}diagonal/></{p}border>");
            give("borderId", append(xml, "borders", &out), "applyBorder");
        }
        if look.format != old.format {
            let usual = FORMATS
                .iter()
                .find(|f| f.1 == look.format)
                .map(|f| f.0 as usize);
            let id = usual.unwrap_or_else(|| write_format(xml, &p, &look.format));
            give("numFmtId", id, "applyNumberFormat");
        }
        if (look.side, look.wrap) != (Side::Usual, false) {
            own.insert("applyAlignment".into(), "1".into());
        }
        own.entry("xfId".into()).or_insert_with(|| "0".into());
        let mut xf = format!("<{p}xf");
        for (name, value) in &own {
            let _ = write!(xf, r#" {name}="{}""#, xml_escape(value));
        }
        xf.push('>');
        if (look.side, look.wrap) != (Side::Usual, false) {
            let _ = write!(xf, "<{p}alignment");
            match look.side {
                Side::Usual => {}
                Side::Left => xf.push_str(r#" horizontal="left""#),
                Side::Center => xf.push_str(r#" horizontal="center""#),
                Side::Right => xf.push_str(r#" horizontal="right""#),
            }
            if look.wrap {
                xf.push_str(r#" wrapText="1""#);
            }
            xf.push_str("/>");
        }
        let _ = write!(xf, "{rest}</{p}xf>");
        numbers.push(append(xml, "cellXfs", &xf));
    }
    numbers
}

/// The number of a format code, which is added if it is not there yet.
fn write_format(xml: &mut String, p: &str, code: &str) -> usize {
    let mut most = 163;
    let mut found = None;
    let has_list = {
        let list = Node::parse(xml, "numFmts", &[]);
        for own in list.iter().flat_map(|l| &l.children) {
            let id = own.int("numFmtId").unwrap_or(0);
            most = most.max(id);
            if own.attr("formatCode") == Some(code) {
                found = Some(id);
            }
        }
        list.is_some()
    };
    if let Some(id) = found {
        return usize::try_from(id).unwrap_or(0);
    }
    if !has_list {
        *xml = put(
            xml,
            "styleSheet",
            "numFmts",
            &[],
            &format!(r#"<{p}numFmts count="0"></{p}numFmts>"#),
        );
    }
    let id = most + 1;
    let element = format!(
        r#"<{p}numFmt numFmtId="{id}" formatCode="{}"/>"#,
        xml_escape(code)
    );
    append(xml, "numFmts", &element);
    usize::try_from(id).unwrap_or(0)
}

fn write_cell(out: &mut String, p: &str, at: &str, style: usize, cell: &Cell) {
    let _ = write!(out, r#"<{p}c r="{at}""#);
    if style > 0 {
        let _ = write!(out, r#" s="{style}""#);
    }
    if let Some((attributes, inner)) = &cell.kept
        && (cell.formula.is_none() || cell.frozen)
    {
        if inner.is_empty() {
            out.push_str("/>");
        } else {
            let _ = write!(out, "{attributes}>{inner}</{p}c>");
        }
        return;
    }
    let formula = cell.formula.as_ref();
    let kind = match (&cell.value, formula) {
        (Value::Empty | Value::Number(_), _) => "",
        (Value::Text(_), Some(_)) => r#" t="str""#,
        (Value::Text(_), None) => r#" t="inlineStr""#,
        (Value::Bool(_), _) => r#" t="b""#,
        (Value::Error(_), _) => r#" t="e""#,
    };
    let _ = write!(out, "{kind}>");
    if let Some(formula) = formula {
        let _ = write!(out, "<{p}f>{}</{p}f>", xml_escape(formula));
    }
    let _ = match &cell.value {
        Value::Empty => Ok(()),
        Value::Number(n) => write!(out, "<{p}v>{n}</{p}v>"),
        Value::Text(text) if formula.is_some() => {
            write!(out, r"<{p}v>{}</{p}v>", xml_escape(text))
        }
        Value::Text(text) => {
            let text = xml_escape(text);
            write!(
                out,
                r#"<{p}is><{p}t xml:space="preserve">{text}</{p}t></{p}is>"#
            )
        }
        Value::Bool(on) => write!(out, "<{p}v>{}</{p}v>", i32::from(*on)),
        Value::Error(fault) => write!(out, "<{p}v>{}</{p}v>", fault.name()),
    };
    let _ = write!(out, "</{p}c>");
}

fn write_sheet(xml: &str, sheet: &Sheet, styles: &[usize]) -> String {
    const FIRST: [&str; 4] = ["sheetPr", "dimension", "sheetViews", "sheetFormatPr"];
    let p = prefix(xml, "worksheet");
    // What rows have besides their cells
    let mut rows: BTreeMap<usize, String> = BTreeMap::new();
    let line = |mut at: usize, of_rows: bool| {
        for shift in sheet.shifts.iter().filter(|s| s.rows == of_rows) {
            at = shift.line(at)?;
        }
        Some(at)
    };
    let mut columns: Vec<ColumnRun> = Vec::new();
    if let Some(root) = Node::parse(xml, "worksheet", &[]) {
        for row in root
            .child("sheetData")
            .into_iter()
            .flat_map(|d| &d.children)
        {
            let at = row.int("r").and_then(|r| usize::try_from(r - 1).ok());
            let Some(at) = at.and_then(|at| line(at, true)) else {
                continue;
            };
            let mut attributes = String::new();
            for (name, value) in row.attributes() {
                // How far the cells of a row go is only a hint.
                if name != "r" && name != "spans" && name != "dyDescent" {
                    let _ = write!(attributes, r#" {name}="{}""#, xml_escape(value));
                }
            }
            rows.insert(at, attributes);
        }
        for col in root.child("cols").into_iter().flat_map(|c| &c.children) {
            let end = |name| usize::try_from(col.int(name)? - 1).ok();
            if let (Some(from), Some(to)) = (end("min"), end("max")) {
                let others = col.attributes().iter();
                let others = others.filter(|a| a.0 != "min" && a.0 != "max").cloned();
                columns.push((from, to, others.collect()));
            }
        }
    }
    for (row, _) in sheet.cells.keys() {
        rows.entry(*row).or_default();
    }
    let mut data = format!("<{p}sheetData>");
    for (row, attributes) in &rows {
        let _ = write!(data, r#"<{p}row r="{}"{attributes}>"#, row + 1);
        for ((_, column), cell) in sheet.cells.range((*row, 0)..=(*row, usize::MAX)) {
            let at = format!("{}{}", column_name(*column), row + 1);
            let style = styles.get(cell.look).copied().unwrap_or(0);
            write_cell(&mut data, &p, &at, style, cell);
        }
        let _ = write!(data, "</{p}row>");
    }
    let _ = write!(data, "</{p}sheetData>");
    let mut before = FIRST.to_vec();
    before.push("cols");
    let mut out = put(xml, "worksheet", "sheetData", &before, &data);
    if sheet.resized || !sheet.shifts.is_empty() {
        let list = write_columns(&p, sheet, columns, &line);
        out = put(&out, "worksheet", "cols", &FIRST, &list);
    }
    if !sheet.shifts.is_empty() {
        let mut list = String::new();
        if !sheet.merged.is_empty() {
            let _ = write!(list, r#"<{p}mergeCells count="{}">"#, sheet.merged.len());
            for area in &sheet.merged {
                let _ = write!(list, r#"<{p}mergeCell ref="{}"/>"#, area.name());
            }
            let _ = write!(list, "</{p}mergeCells>");
        }
        let before = [
            "sheetData",
            "sheetCalcPr",
            "sheetProtection",
            "sortState",
            "dataConsolidate",
            "customSheetViews",
        ];
        out = put(&out, "worksheet", "mergeCells", &before, &list);
    }
    let (high, wide) = sheet.size();
    let size = Area {
        rows: [0, high.max(1) - 1],
        cols: [0, wide.max(1) - 1],
    };
    let size = format!(r#"<{p}dimension ref="{}"/>"#, size.name());
    put(&out, "worksheet", "dimension", &["sheetPr"], &size)
}

/// The first and the last of some columns, and the attributes they have.
type ColumnRun = (usize, usize, Vec<(String, String)>);

/// The list of columns with their widths.
fn write_columns(
    p: &str,
    sheet: &Sheet,
    old: Vec<ColumnRun>,
    line: &dyn Fn(usize, bool) -> Option<usize>,
) -> String {
    let mut parts: BTreeMap<usize, (usize, Vec<(String, String)>)> = BTreeMap::new();
    for (from, to, attributes) in old {
        // Each column that can have moved or changed on its own, and the rest as one
        let near = to.min(from.saturating_add(255));
        for column in from..=near {
            if let Some(at) = line(column, false) {
                parts.insert(at, (at, attributes.clone()));
            }
        }
        if near < to {
            parts.insert(near + 1, (to, attributes));
        }
    }
    for (column, width) in &sheet.widths {
        let entry = parts
            .entry(*column)
            .or_insert_with(|| (*column, Vec::new()));
        if *width > 0.0 {
            let has = |name: &str| entry.1.iter().find(|a| a.0 == name).map(|a| a.1.clone());
            let now = has("width").and_then(|w| w.parse::<f64>().ok());
            let wanted = width / POINTS_PER_DIGIT;
            if now.is_none_or(|n| (n - wanted).abs() > 0.01) {
                entry.1.retain(|a| a.0 != "width" && a.0 != "customWidth");
                entry.1.push(("width".into(), format!("{wanted:.4}")));
                entry.1.push(("customWidth".into(), "1".into()));
            }
        }
    }
    if parts.is_empty() {
        return String::new();
    }
    let mut out = format!("<{p}cols>");
    for (from, (to, attributes)) in parts {
        let _ = write!(out, r#"<{p}col min="{}" max="{}""#, from + 1, to + 1);
        for (name, value) in attributes {
            let _ = write!(out, r#" {name}="{}""#, xml_escape(&value));
        }
        out.push_str("/>");
    }
    let _ = write!(out, "</{p}cols>");
    out
}

/// Takes an attribute out of the start of an element and puts another value in, if there is one.
fn with_attribute(element: &str, name: &str, value: Option<&str>) -> String {
    let mut out = element.to_string();
    if let Some(from) = out.find(&format!(" {name}=\"")) {
        let start = from + name.len() + 3;
        let end = out[start..].find('"').map_or(out.len(), |n| start + n + 1);
        out.replace_range(from..end, "");
    }
    if let Some(value) = value {
        let end = out.find('>').unwrap_or(out.len());
        let end = if out[..end].ends_with('/') {
            end - 1
        } else {
            end
        };
        out.insert_str(end, &format!(" {name}=\"{}\"", xml_escape(value)));
    }
    out
}

/// Writes a workbook. Everything in its file that was not changed stays.
pub fn write_book(book: &Book) -> Result<Vec<u8>, OoxmlError> {
    let mut parts = if book.file.is_empty() {
        empty_parts()
    } else {
        parts_of(&book.file)?
    };
    let mut styles = text_of(&parts, "xl/styles.xml").unwrap_or_else(|| EMPTY_STYLES.to_string());
    let numbers = write_looks(book, &mut styles);
    set(&mut parts, "xl/styles.xml", styles);
    let mut main = text_of(&parts, WORKBOOK).unwrap_or_default();
    let mut rels = text_of(&parts, WORKBOOK_RELS).unwrap_or_default();
    let mut types = text_of(&parts, TYPES).unwrap_or_default();
    let p = prefix(&main, "workbook");
    let known = sheets_of(&parts)?;
    for (n, sheet) in book.sheets.iter().enumerate() {
        // Sheets are only ever added at the end.
        let (part, xml) = if let Some((_, part, _)) = known.get(n) {
            (
                part.clone(),
                text_of(&parts, part).unwrap_or_else(empty_sheet),
            )
        } else {
            let taken = |name: &str| parts.iter().any(|p| p.0.eq_ignore_ascii_case(name));
            let mut names = (1..).map(|n| format!("xl/worksheets/sheet{n}.xml"));
            let part = names.find(|n| !taken(n)).unwrap_or_default();
            let mut ids = (1..).map(|n| format!("rId{n}"));
            let id = ids
                .find(|id| !rels.contains(&format!("\"{id}\"")))
                .unwrap_or_default();
            let target = part.trim_start_matches("xl/");
            let own = prefix(&rels, "Relationships");
            append(
                &mut rels,
                "Relationships",
                &format!(
                    r#"<{own}Relationship Id="{id}" Type="{RELS}/worksheet" Target="{target}"/>"#
                ),
            );
            let own = prefix(&types, "Types");
            append(
                &mut types,
                "Types",
                &format!(r#"<{own}Override PartName="/{part}" ContentType="{SHEET_TYPE}"/>"#),
            );
            let number = {
                let list = Node::parse(&main, "sheets", &[]);
                let ids = list.iter().flat_map(|l| &l.children);
                ids.filter_map(|s| s.int("sheetId")).max().unwrap_or(0) + 1
            };
            append(
                &mut main,
                "sheets",
                &format!(
                    r#"<{p}sheet xmlns:r="{RELS}" name="{}" sheetId="{number}" r:id="{id}"/>"#,
                    xml_escape(&sheet.name)
                ),
            );
            (part, empty_sheet())
        };
        set(&mut parts, &part, write_sheet(&xml, sheet, &numbers));
    }
    // The order of formulas, which is found out again
    let chain = parts
        .iter()
        .position(|p| p.0.eq_ignore_ascii_case("xl/calcChain.xml"));
    if let Some(at) = chain {
        parts.remove(at);
        for (text, root, attribute) in [
            (&mut rels, "Relationships", "Target"),
            (&mut types, "Types", "PartName"),
        ] {
            let found = Node::parse(text, root, &[]).and_then(|tree| {
                let mut all = tree.children.iter();
                let own = all.find(|c| {
                    let to = c.attr(attribute);
                    to.is_some_and(|t| t.to_lowercase().ends_with("calcchain.xml"))
                })?;
                Some(span(text, own))
            });
            if let Some([from, .., to]) = found {
                text.replace_range(from..to, "");
            }
        }
    }
    let changed = book.sheets.iter().any(|s| !s.shifts.is_empty());
    if changed && let Some(list) = Node::parse(&main, "definedNames", &[]) {
        let mut out = format!("<{p}definedNames>");
        for name in &list.children {
            let own = name.attr("name").unwrap_or("").to_lowercase();
            let sheet = name
                .int("localSheetId")
                .and_then(|n| usize::try_from(n).ok());
            let start = &name.outer[..name.outer.find('>').map_or(0, |n| n + 1)];
            let formula = book.names.get(&(own, sheet)).map_or("", String::as_str);
            let _ = write!(out, "{start}{}</{p}definedName>", xml_escape(formula));
        }
        let _ = write!(out, "</{p}definedNames>");
        main = put(&main, "workbook", "definedNames", &[], &out);
    }
    let active = {
        let name = &book.sheets[book.active.min(book.sheets.len() - 1)].name;
        let list = Node::parse(&main, "sheets", &[]);
        let mut all = list.iter().flat_map(|l| &l.children);
        all.position(|s| s.attr("name") == Some(name)).unwrap_or(0)
    };
    let views = Node::parse(&main, "bookViews", &[]).map(|views| {
        let first = views.children.first().map_or("", |v| v.outer);
        let first = if first.is_empty() {
            format!("<{p}workbookView/>")
        } else {
            first.to_string()
        };
        let number = active.to_string();
        with_attribute(&first, "activeTab", (active > 0).then_some(&number))
    });
    let views = views.unwrap_or_else(|| format!(r#"<{p}workbookView activeTab="{active}"/>"#));
    main = put(
        &main,
        "workbook",
        "bookViews",
        &[
            "fileVersion",
            "fileSharing",
            "workbookPr",
            "AlternateContent",
            "revisionPtr",
            "absPath",
            "workbookProtection",
        ],
        &format!("<{p}bookViews>{views}</{p}bookViews>"),
    );
    if book
        .sheets
        .iter()
        .any(|s| s.cells.values().any(|c| c.formula.is_some()))
    {
        let old = Node::parse(&main, "calcPr", &[]).map(|c| c.outer.to_string());
        let old = old.unwrap_or_else(|| format!("<{p}calcPr/>"));
        let new = with_attribute(&old, "fullCalcOnLoad", Some("1"));
        let before = [
            "sheets",
            "functionGroups",
            "externalReferences",
            "definedNames",
        ];
        main = put(&main, "workbook", "calcPr", &before, &new);
    }
    if let Some(area) = book.shown {
        let before = [
            "sheets",
            "functionGroups",
            "externalReferences",
            "definedNames",
            "calcPr",
        ];
        let element = format!(r#"<{p}oleSize ref="{}"/>"#, area.name());
        main = put(&main, "workbook", "oleSize", &before, &element);
    }
    set(&mut parts, WORKBOOK, main);
    set(&mut parts, WORKBOOK_RELS, rels);
    set(&mut parts, TYPES, types);
    let mut out = Cursor::new(Vec::new());
    let mut zip = ZipWriter::new(&mut out);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, data) in parts {
        zip.start_file(name, options)?;
        zip.write_all(&data)?;
    }
    zip.finish()?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use kata_model::workbook::Shift;

    use super::*;

    fn cell(book: &Book, sheet: usize, name: &str) -> String {
        let area = Area::named(name).unwrap();
        book.shown(sheet, area.rows[0], area.cols[0]).text
    }

    fn enter(book: &mut Book, name: &str, text: &str) {
        let area = Area::named(name).unwrap();
        book.enter(0, area.rows[0], area.cols[0], text);
    }

    fn sample() -> Book {
        let mut book = Book::new();
        for (name, text) in [
            ("A1", "Item & more"),
            ("B1", "Price"),
            ("A2", "Apples"),
            ("B2", "$1.50"),
            ("A3", "Pears"),
            ("B3", "$2.25"),
            ("B4", "=SUM(B2:B3)"),
            ("C2", "3/4/2026"),
            ("C3", "=IF(B4>3,\"a <b>\",\"no\")"),
            ("C4", "50%"),
            ("D4", "=1/0"),
            ("D1", "TRUE"),
        ] {
            enter(&mut book, name, text);
        }
        let head = Area::named("A1:B1").unwrap();
        book.style(0, head, |l| {
            (l.bold, l.fill, l.side) = (true, Some(Color::rgb(0xDD, 0xEE, 0xFF)), Side::Center);
            l.edges[3] = Some(Color::BLACK);
        });
        book.style(0, Area::named("B4").unwrap(), |l| {
            (l.italic, l.color, l.size) = (true, Some(Color::rgb(0xC0, 0, 0)), HalfPt(28));
            l.format = "0.0000".into();
        });
        book.sheets[0].set_width(0, 105.0);
        book.calculate(None);
        book
    }

    #[test]
    fn a_book_comes_back_as_it_was() {
        let mut book = sample();
        let more = book.add_sheet();
        book.enter(more, 0, 0, "=Sheet1!B4*2");
        book.calculate(None);
        book.active = more;
        let bytes = write_book(&book).unwrap();
        let mut back = read_book(&bytes).unwrap();
        assert_eq!((back.sheets.len(), back.active), (2, 1));
        assert_eq!(cell(&back, 1, "A1"), "7.5");
        for name in ["A1", "B1", "B2", "B4", "C2", "C3", "C4", "D4", "D1"] {
            assert_eq!(cell(&back, 0, name), cell(&book, 0, name), "{name}");
            let area = Area::named(name).unwrap();
            let (row, column) = (area.rows[0], area.cols[0]);
            assert_eq!(
                back.input(0, row, column),
                book.input(0, row, column),
                "{name}"
            );
            assert_eq!(
                back.look(0, row, column),
                book.look(0, row, column),
                "{name}"
            );
        }
        assert!((back.sheets[0].width(0) - 105.0).abs() < 0.01);
        assert_eq!(
            write_book(&back).unwrap(),
            bytes,
            "writing it again changes nothing"
        );

        // Changes go into the file that is there already.
        enter(&mut back, "B2", "3");
        back.style(0, Area::named("A2").unwrap(), |l| l.underline = true);
        back.shift(
            0,
            Shift {
                rows: true,
                at: 1,
                by: 1,
            },
        )
        .unwrap();
        back.calculate(None);
        let again = read_book(&write_book(&back).unwrap()).unwrap();
        assert_eq!(cell(&again, 0, "B3"), "$3.00");
        assert_eq!(again.input(0, 4, 1), "=SUM(B3:B4)");
        assert_eq!(cell(&again, 0, "B5"), "5.2500");
        assert_eq!(cell(&again, 1, "A1"), "10.5");
        assert!(again.look(0, 2, 0).underline && !again.look(0, 3, 0).underline);
        assert!(again.look(0, 0, 0).bold);
    }

    #[test]
    fn colors_of_themes_get_lighter_and_darker() {
        let blue = Color::rgb(0x44, 0x72, 0xC4);
        assert_eq!(tinted(blue, 0.8), Color::rgb(0xDA, 0xE3, 0xF3));
        assert_eq!(tinted(blue, -0.25), Color::rgb(0x2F, 0x55, 0x97));
        assert_eq!(tinted(Color::WHITE, -0.5), Color::rgb(0x80, 0x80, 0x80));
    }

    #[test]
    fn elements_are_put_where_they_belong() {
        let xml = r#"<x:book xmlns:x="u"><x:a/><x:d>1</x:d></x:book>"#;
        assert_eq!(prefix(xml, "book"), "x:");
        assert_eq!(
            put(xml, "book", "b", &["a"], "<x:b/>"),
            r#"<x:book xmlns:x="u"><x:a/><x:b/><x:d>1</x:d></x:book>"#
        );
        assert_eq!(
            put(xml, "book", "d", &["a"], "<x:d/>"),
            r#"<x:book xmlns:x="u"><x:a/><x:d/></x:book>"#
        );
        let mut list = r#"<s><f count="1"><g/></f><e/></s>"#.to_string();
        assert_eq!(append(&mut list, "f", "<h/>"), 1);
        assert_eq!(append(&mut list, "e", "<h/>"), 0);
        assert_eq!(list, r#"<s><f count="2"><g/><h/></f><e><h/></e></s>"#);
        assert_eq!(
            with_attribute(r#"<v a="1" b="2"/>"#, "a", Some("3")),
            r#"<v b="2" a="3"/>"#
        );
    }
}
