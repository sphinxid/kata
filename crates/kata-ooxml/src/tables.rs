//! Borders, shading, and the properties of tables, cells and table styles.
use std::collections::BTreeMap;
use std::fmt::Write as _;

use kata_model::{
    BorderPages, BorderSpec, BorderStyle, CellBorders, CellDirection, CellMargins,
    CellVerticalAlign, ColorValue, Document, RawTableStyle, SectionProps, Table, TableAlign,
    TableAutoFit, TableCell, TableCondKind, TableCondStyle, TableRow, TableStyleDef, Theme,
    UnknownXmlBag, VMerge,
};
use kata_primitives::{Color, EighthPt, NodeId, Pct50, Twip};
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::OoxmlError;
use crate::capture::root_children;
use crate::reader::{
    SecurityLimits, apply_ppr_element, apply_rpr_element, attr_val, local_name, parse_bool_attr,
    parse_theme_color_slot,
};
use crate::writer::{theme_color_slot_name, write_ppr_inner, write_rpr_inner, xml_escape};

/// Elements whose children are named after the four sides of a box.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum SideGroup {
    PageBorders,
    ParagraphBorders,
    TableBorders,
    CellBorders,
    TableMargins,
    CellMargins,
}

impl SideGroup {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "pgBorders" => Self::PageBorders,
            "pBdr" => Self::ParagraphBorders,
            "tblBorders" => Self::TableBorders,
            "tcBorders" => Self::CellBorders,
            "tblCellMar" => Self::TableMargins,
            "tcMar" => Self::CellMargins,
            _ => return None,
        })
    }
}

// ------------------------------------------------------------------------- borders and shading

fn color_attrs(color: &ColorValue, theme: &Theme, attr: &str, prefix: &str) -> String {
    match color {
        ColorValue::Auto => format!(r#" w:{attr}="auto""#),
        ColorValue::Rgb(c) => format!(r#" w:{attr}="{}""#, c.to_hex_rgb()),
        ColorValue::Theme { slot, tint, shade } => {
            // The resolved colour is a fallback for programs that ignore themes.
            let mut s = format!(
                r#" w:{attr}="{}" w:{prefix}{}="{}""#,
                color.resolve(theme, Color::BLACK).to_hex_rgb(),
                if prefix == "theme" { "Color" } else { "" },
                theme_color_slot_name(*slot)
            );
            if let Some(t) = tint {
                let _ = write!(s, r#" w:{prefix}Tint="{t:02X}""#);
            }
            if let Some(sh) = shade {
                let _ = write!(s, r#" w:{prefix}Shade="{sh:02X}""#);
            }
            s
        }
    }
}

fn parse_color(e: &BytesStart<'_>, attr: &str, theme_attr: &str, prefix: &str) -> ColorValue {
    let hex = |name: String| attr_val(e, &name).and_then(|h| u8::from_str_radix(&h, 16).ok());
    if let Some(slot) = attr_val(e, theme_attr).and_then(|t| parse_theme_color_slot(&t)) {
        return ColorValue::Theme {
            slot,
            tint: hex(format!("{prefix}Tint")),
            shade: hex(format!("{prefix}Shade")),
        };
    }
    attr_val(e, attr)
        .and_then(|v| Color::from_hex(&v))
        .map_or(ColorValue::Auto, ColorValue::Rgb)
}

pub(crate) fn write_shading(color: &ColorValue, theme: &Theme, out: &mut String) {
    let attrs = color_attrs(color, theme, "fill", "themeFill");
    let _ = write!(out, r#"<w:shd w:val="clear" w:color="auto"{attrs}/>"#);
}

/// How much of a pattern is in the color of its lines or dots.
fn pattern_share(name: &str) -> f32 {
    let percent = name.strip_prefix("pct").and_then(|n| n.parse::<f32>().ok());
    match (name, percent) {
        (_, Some(12.0)) => 0.125,
        (_, Some(37.0)) => 0.375,
        (_, Some(62.0)) => 0.625,
        (_, Some(87.0)) => 0.875,
        (_, Some(n)) => (n / 100.0).clamp(0.0, 1.0),
        ("solid", _) => 1.0,
        ("" | "clear" | "nil", _) => 0.0,
        (thin, _) if thin.starts_with("thin") => 0.25,
        _ => 0.4,
    }
}

/// The color behind text. Patterns become the color that they look like from afar.
pub(crate) fn parse_shading(e: &BytesStart<'_>) -> Option<ColorValue> {
    let fill = parse_color(e, "fill", "themeFill", "themeFill");
    let share = attr_val(e, "val").map_or(0.0, |v| pattern_share(&v));
    let lines = parse_color(e, "color", "themeColor", "theme");
    if share >= 1.0 {
        return Some(match lines {
            ColorValue::Auto => ColorValue::Rgb(Color::BLACK),
            color => color,
        });
    }
    let plain = |color: &ColorValue, usual| match color {
        ColorValue::Auto => Some(usual),
        ColorValue::Rgb(color) => Some(*color),
        ColorValue::Theme { .. } => None,
    };
    if share > 0.0
        && let (Some(front), Some(back)) = (plain(&lines, Color::BLACK), plain(&fill, Color::WHITE))
    {
        let mix =
            |a: u8, b: u8| (f32::from(a) * share + f32::from(b) * (1.0 - share)).round() as u8;
        return Some(ColorValue::Rgb(Color::rgb(
            mix(front.r, back.r),
            mix(front.g, back.g),
            mix(front.b, back.b),
        )));
    }
    Some(fill).filter(|c| *c != ColorValue::Auto)
}

pub(crate) fn write_border(side: &str, b: &BorderSpec, theme: &Theme, out: &mut String) {
    let val = match b.style {
        BorderStyle::None => "nil",
        BorderStyle::Single => "single",
        BorderStyle::Double => "double",
        BorderStyle::Dashed => "dashed",
        BorderStyle::Dotted => "dotted",
        BorderStyle::Thick => "thick",
    };
    let color = color_attrs(&b.color, theme, "color", "theme");
    let _ = write!(
        out,
        r#"<w:{side} w:val="{val}" w:sz="{}" w:space="{}"{color}/>"#,
        b.width.0, b.space_pt
    );
}

pub(crate) fn parse_border(e: &BytesStart<'_>) -> BorderSpec {
    let number = |name| attr_val(e, name).and_then(|s| s.parse::<u16>().ok());
    BorderSpec {
        style: match attr_val(e, "val").as_deref() {
            None | Some("nil" | "none") => BorderStyle::None,
            Some("thick") => BorderStyle::Thick,
            Some("dotted") => BorderStyle::Dotted,
            Some(v) if v.starts_with("dash") || v.starts_with("dotDash") => BorderStyle::Dashed,
            Some(v) if v == "double" || v == "triple" || v.contains("Thin") => BorderStyle::Double,
            Some(_) => BorderStyle::Single,
        },
        width: EighthPt(number("sz").unwrap_or(4)),
        color: parse_color(e, "color", "themeColor", "theme"),
        space_pt: number("space").unwrap_or(0),
    }
}

/// Stores a border by its element name; `false` when the name is not one of the four sides.
pub(crate) fn set_side(borders: &mut CellBorders, side: &str, spec: BorderSpec) -> bool {
    let slot = match side {
        "top" => &mut borders.top,
        "bottom" => &mut borders.bottom,
        "left" | "start" => &mut borders.left,
        "right" | "end" => &mut borders.right,
        _ => return false,
    };
    *slot = Some(spec);
    true
}

/// `inside` adds `insideH` and `insideV`.
fn write_border_group(
    tag: &str,
    outer: &CellBorders,
    inside: Option<&CellBorders>,
    theme: &Theme,
    out: &mut String,
) {
    let mut sides = String::new();
    for (name, spec) in [
        ("top", &outer.top),
        ("left", &outer.left),
        ("bottom", &outer.bottom),
        ("right", &outer.right),
        ("insideH", inside.map_or(&None, |b| &b.top)),
        ("insideV", inside.map_or(&None, |b| &b.left)),
    ] {
        if let Some(b) = spec {
            write_border(name, b, theme, &mut sides);
        }
    }
    if !sides.is_empty() {
        let name = tag.split(' ').next().unwrap_or(tag);
        let _ = write!(out, "<w:{tag}>{sides}</w:{name}>");
    }
}

pub(crate) fn write_paragraph_borders(borders: &CellBorders, theme: &Theme, out: &mut String) {
    write_border_group("pBdr", borders, None, theme, out);
}

pub(crate) fn write_page_borders(sp: &SectionProps, theme: &Theme, out: &mut String) {
    let mut tag = "pgBorders".to_string();
    match sp.border_pages {
        BorderPages::All => {}
        BorderPages::First => tag.push_str(r#" w:display="firstPage""#),
        BorderPages::NotFirst => tag.push_str(r#" w:display="notFirstPage""#),
    }
    if !sp.border_from_text {
        tag.push_str(r#" w:offsetFrom="page""#);
    }
    write_border_group(&tag, &sp.page_borders, None, theme, out);
}

/// Table borders as Word stores them: the outline and the lines between cells.
#[derive(Default)]
struct ParsedBorders {
    outer: CellBorders,
    inside_h: Option<BorderSpec>,
    inside_v: Option<BorderSpec>,
}

impl ParsedBorders {
    fn apply(&mut self, e: &BytesStart<'_>, side: &str) {
        match side {
            "insideH" => self.inside_h = Some(parse_border(e)),
            "insideV" => self.inside_v = Some(parse_border(e)),
            _ => {
                set_side(&mut self.outer, side, parse_border(e));
            }
        }
    }

    /// Splits into the borders of every cell and those that differ on the outline.
    fn split(self) -> (CellBorders, CellBorders) {
        let inner = CellBorders {
            top: self.inside_h.clone(),
            bottom: self.inside_h,
            left: self.inside_v.clone(),
            right: self.inside_v,
        };
        let outline = if inner == self.outer {
            CellBorders::default()
        } else {
            self.outer
        };
        (inner, outline)
    }
}

/// Outline of a table: its own setting where present, otherwise the same as every cell.
fn outline_of(cells: &CellBorders, outline: &CellBorders) -> CellBorders {
    let mut merged = cells.clone();
    merged.merge_from(outline);
    merged
}

// -------------------------------------------------------------------------------- cell margins

fn apply_margin(margins: &mut CellMargins, e: &BytesStart<'_>, side: &str) {
    let width = attr_val(e, "w")
        .and_then(|s| s.parse::<i32>().ok())
        .map(|w| Twip(w.max(0)));
    match side {
        "top" => margins.top = width,
        "left" | "start" => margins.left = width,
        "bottom" => margins.bottom = width,
        "right" | "end" => margins.right = width,
        _ => {}
    }
}

fn margins_xml(tag: &str, margins: &CellMargins) -> Option<String> {
    let mut sides = String::new();
    for (side, width) in [
        ("top", margins.top),
        ("left", margins.left),
        ("bottom", margins.bottom),
        ("right", margins.right),
    ] {
        if let Some(w) = width {
            let _ = write!(sides, r#"<w:{side} w:w="{}" w:type="dxa"/>"#, w.0);
        }
    }
    (!sides.is_empty()).then(|| format!("<w:{tag}>{sides}</w:{tag}>"))
}

// ------------------------------------------------------------------------------ schema ordering

const TBL_PR_ORDER: &[&str] = &[
    "tblStyle",
    "tblpPr",
    "tblOverlap",
    "bidiVisual",
    "tblStyleRowBandSize",
    "tblStyleColBandSize",
    "tblW",
    "jc",
    "tblCellSpacing",
    "tblInd",
    "tblBorders",
    "shd",
    "tblLayout",
    "tblCellMar",
    "tblLook",
    "tblCaption",
    "tblDescription",
];

const TC_PR_ORDER: &[&str] = &[
    "tcW",
    "gridSpan",
    "hMerge",
    "vMerge",
    "tcBorders",
    "shd",
    "noWrap",
    "tcMar",
    "textDirection",
    "tcFitText",
    "vAlign",
    "hideMark",
];

fn element_name(xml: &str) -> &str {
    let name = xml
        .trim_start_matches('<')
        .split([' ', '/', '>'])
        .next()
        .unwrap_or("");
    name.rsplit_once(':').map_or(name, |(_, local)| local)
}

/// Joins property elements in the order the schema demands. Earlier entries win over later ones
/// with the same name.
fn in_schema_order(items: Vec<String>, order: &[&str], out: &mut String) {
    let mut by_rank: BTreeMap<usize, String> = BTreeMap::new();
    for item in items.into_iter().filter(|i| !i.is_empty()) {
        if let Some(rank) = order.iter().position(|n| *n == element_name(&item)) {
            by_rank.entry(rank).or_insert(item);
        }
    }
    out.extend(by_rank.into_values());
}

fn xml_of(write: impl FnOnce(&mut String)) -> String {
    let mut s = String::new();
    write(&mut s);
    s
}

// ------------------------------------------------------------------------------------- reading

/// Collects the children of `w:tblPr`.
#[derive(Default)]
pub(crate) struct TableProps {
    style_id: Option<String>,
    borders: ParsedBorders,
    margins: CellMargins,
    width_pct: Option<Pct50>,
    indent: Option<Twip>,
    fixed: bool,
    align: TableAlign,
    right_to_left: bool,
    title: String,
    description: String,
    /// first row, last row, first column, last column, banded rows, banded columns
    look: Option<[bool; 6]>,
    raw: Vec<String>,
}

impl TableProps {
    pub fn apply(&mut self, e: &BytesStart<'_>) {
        let raw = || format!("<{}/>", e.as_ref());
        match local_name(e.name().as_ref()).as_str() {
            "tblStyle" => self.style_id = attr_val(e, "val"),
            "tblW" => {
                self.width_pct = parse_percent(e);
                if self.width_pct.is_some() {
                    self.raw.push(raw());
                }
            }
            "tblInd" if attr_val(e, "type").is_none_or(|t| t == "dxa") => {
                self.indent = attr_val(e, "w").and_then(|w| w.parse().ok()).map(Twip);
            }
            "tblLayout" => self.fixed = attr_val(e, "type").as_deref() == Some("fixed"),
            "tblLook" => self.look = Some(parse_look(e)),
            "jc" => {
                self.align = match attr_val(e, "val").as_deref() {
                    Some("center") => TableAlign::Center,
                    Some("right" | "end") => TableAlign::Right,
                    _ => TableAlign::Left,
                }
            }
            "bidiVisual" => self.right_to_left = parse_bool_attr(e),
            "tblCaption" => self.title = attr_val(e, "val").unwrap_or_default(),
            "tblDescription" => self.description = attr_val(e, "val").unwrap_or_default(),
            _ => self.raw.push(raw()),
        }
    }

    pub fn apply_side(&mut self, group: SideGroup, e: &BytesStart<'_>, side: &str) {
        match group {
            SideGroup::TableBorders => self.borders.apply(e, side),
            SideGroup::TableMargins => apply_margin(&mut self.margins, e, side),
            _ => {}
        }
    }

    pub fn into_table(mut self, id: NodeId, grid_cols: Vec<Twip>, rows: Vec<TableRow>) -> Table {
        let sized_cells = rows
            .iter()
            .flat_map(|r| &r.cells)
            .any(|c| c.width.is_some() || c.width_pct.is_some());
        let auto_fit = if self.fixed {
            TableAutoFit::Fixed
        } else if sized_cells {
            // Word saved the column widths it had worked out; keep them.
            self.raw
                .push(r#"<w:tblLayout w:type="autofit"/>"#.to_string());
            TableAutoFit::Fixed
        } else if self.width_pct.is_some() {
            TableAutoFit::Window
        } else {
            TableAutoFit::Contents
        };
        let look = self.look.unwrap_or([true, false, true, false, true, false]);
        let (borders, outer_borders) = self.borders.split();
        Table {
            id,
            style_id: self.style_id,
            auto_fit,
            width_pct: self.width_pct,
            indent: self.indent,
            align: self.align,
            right_to_left: self.right_to_left,
            title: self.title,
            description: self.description,
            borders,
            outer_borders,
            cell_margins: self.margins,
            first_row: look[0],
            last_row: look[1],
            first_col: look[2],
            last_col: look[3],
            band_rows: look[4],
            band_cols: look[5],
            grid_cols,
            rows,
            passthrough: (!self.raw.is_empty()).then(|| UnknownXmlBag {
                raw_children: self.raw,
                extra_attributes: Vec::new(),
            }),
        }
    }
}

/// Percentage widths are stored as fiftieths of a percent or, by newer versions, as `50%`.
fn parse_percent(e: &BytesStart<'_>) -> Option<Pct50> {
    let width = attr_val(e, "w")?;
    if let Some(percent) = width.strip_suffix('%') {
        return percent
            .parse::<f64>()
            .ok()
            .map(|p| Pct50((p * 50.0) as i32));
    }
    let pct = attr_val(e, "type").as_deref() == Some("pct");
    pct.then(|| width.parse().ok().map(Pct50)).flatten()
}

fn parse_look(e: &BytesStart<'_>) -> [bool; 6] {
    let bits = attr_val(e, "val")
        .and_then(|v| u32::from_str_radix(&v, 16).ok())
        .unwrap_or(0);
    let flag = |name: &str, mask: u32| {
        attr_val(e, name).map_or(bits & mask != 0, |v| {
            !matches!(v.as_str(), "0" | "false" | "off")
        })
    };
    [
        flag("firstRow", 0x0020),
        flag("lastRow", 0x0040),
        flag("firstColumn", 0x0080),
        flag("lastColumn", 0x0100),
        !flag("noHBand", 0x0200),
        !flag("noVBand", 0x0400),
    ]
}

pub(crate) fn apply_cell_margin(e: &BytesStart<'_>, cell: &mut TableCell, side: &str) {
    apply_margin(&mut cell.margins, e, side);
}

pub(crate) fn apply_cell_prop(e: &BytesStart<'_>, cell: &mut TableCell) {
    let number = |name| attr_val(e, name).and_then(|s| s.parse::<i32>().ok());
    match local_name(e.name().as_ref()).as_str() {
        "gridSpan" => {
            if let Some(v) = number("val") {
                cell.grid_span = u16::try_from(v.max(1)).unwrap_or(1);
            }
        }
        "vMerge" => {
            cell.v_merge = match attr_val(e, "val").as_deref() {
                Some("restart") => VMerge::Restart,
                _ => VMerge::Continue,
            };
        }
        "tcW" => {
            cell.width_pct = parse_percent(e);
            if cell.width_pct.is_none() && attr_val(e, "type").as_deref() != Some("auto") {
                cell.width = number("w").map(|w| Twip(w.max(120)));
            }
        }
        // "auto" takes the colour of a table style away.
        "shd" => {
            let stated = attr_val(e, "fill").is_some();
            cell.shading = parse_shading(e).or(stated.then_some(ColorValue::Auto));
        }
        "vAlign" => {
            cell.v_align = match attr_val(e, "val").as_deref() {
                Some("center") => CellVerticalAlign::Center,
                Some("bottom") => CellVerticalAlign::Bottom,
                _ => CellVerticalAlign::Top,
            };
        }
        "textDirection" => {
            cell.direction = match attr_val(e, "val").as_deref() {
                Some("tbRl" | "tbRlV" | "tb" | "rl") => CellDirection::Down,
                Some("btLr" | "lr") => CellDirection::Up,
                _ => CellDirection::Across,
            };
        }
        _ => cell.extra_props.push(format!("<{}/>", e.as_ref())),
    }
}

// ------------------------------------------------------------------------------------- writing

pub(crate) fn write_table_props(tbl: &Table, theme: &Theme, out: &mut String) {
    let preserved = tbl
        .passthrough
        .as_ref()
        .map_or(&[][..], |bag| bag.raw_children.as_slice());
    let mut items = Vec::new();
    if let Some(sid) = &tbl.style_id {
        items.push(format!(r#"<w:tblStyle w:val="{}"/>"#, xml_escape(sid)));
    }
    let keep = |name: &str| preserved.iter().any(|raw| element_name(raw) == name);
    match tbl.auto_fit {
        TableAutoFit::Fixed => {
            if !keep("tblW") {
                let total: i32 = tbl.grid_cols.iter().map(|w| w.0).sum();
                items.push(match total {
                    0 => r#"<w:tblW w:w="0" w:type="auto"/>"#.to_string(),
                    w => format!(r#"<w:tblW w:w="{w}" w:type="dxa"/>"#),
                });
            }
            if !keep("tblLayout") {
                items.push(r#"<w:tblLayout w:type="fixed"/>"#.to_string());
            }
        }
        TableAutoFit::Contents => {
            items.push(r#"<w:tblW w:w="0" w:type="auto"/>"#.to_string());
            items.push(r#"<w:tblLayout w:type="autofit"/>"#.to_string());
        }
        TableAutoFit::Window => {
            let pct = tbl.width_pct.unwrap_or(Pct50::FULL).0;
            items.push(format!(r#"<w:tblW w:w="{pct}" w:type="pct"/>"#));
            items.push(r#"<w:tblLayout w:type="autofit"/>"#.to_string());
        }
    }
    if let Some(indent) = tbl.indent {
        items.push(format!(r#"<w:tblInd w:w="{}" w:type="dxa"/>"#, indent.0));
    }
    match tbl.align {
        TableAlign::Left => {}
        TableAlign::Center => items.push(r#"<w:jc w:val="center"/>"#.to_string()),
        TableAlign::Right => items.push(r#"<w:jc w:val="right"/>"#.to_string()),
    }
    if tbl.right_to_left {
        items.push("<w:bidiVisual/>".to_string());
    }
    for (name, text) in [
        ("tblCaption", &tbl.title),
        ("tblDescription", &tbl.description),
    ] {
        if !text.is_empty() {
            items.push(format!(r#"<w:{name} w:val="{}"/>"#, xml_escape(text)));
        }
    }
    items.push(xml_of(|s| {
        let outline = outline_of(&tbl.borders, &tbl.outer_borders);
        write_border_group("tblBorders", &outline, Some(&tbl.borders), theme, s);
    }));
    items.extend(margins_xml("tblCellMar", &tbl.cell_margins));
    let flags = [
        (tbl.first_row, "firstRow", 0x0020),
        (tbl.last_row, "lastRow", 0x0040),
        (tbl.first_col, "firstColumn", 0x0080),
        (tbl.last_col, "lastColumn", 0x0100),
        (!tbl.band_rows, "noHBand", 0x0200),
        (!tbl.band_cols, "noVBand", 0x0400),
    ];
    let bits: u32 = flags.iter().filter(|f| f.0).map(|f| f.2).sum();
    let mut look = format!(r#"<w:tblLook w:val="{bits:04X}""#);
    for (on, name, _) in flags {
        let _ = write!(look, r#" w:{name}="{}""#, u8::from(on));
    }
    look.push_str("/>");
    items.push(look);
    items.extend(preserved.iter().cloned());

    out.push_str("<w:tblPr>");
    in_schema_order(items, TBL_PR_ORDER, out);
    out.push_str("</w:tblPr>");
}

/// `columns` are the grid columns the cell covers.
pub(crate) fn write_cell_props(
    cell: &TableCell,
    columns: &[Twip],
    theme: &Theme,
    out: &mut String,
) {
    let mut items = Vec::new();
    if let Some(pct) = cell.width_pct {
        items.push(format!(r#"<w:tcW w:w="{}" w:type="pct"/>"#, pct.0));
    } else if let Some(own) = cell.width {
        // Dragging a column border changes the grid only.
        let grid: i32 = columns.iter().map(|w| w.0).sum();
        let width = if grid > 0 { grid } else { own.0 };
        items.push(format!(r#"<w:tcW w:w="{width}" w:type="dxa"/>"#));
    }
    if cell.grid_span > 1 {
        items.push(format!(r#"<w:gridSpan w:val="{}"/>"#, cell.grid_span));
    }
    match cell.v_merge {
        VMerge::Restart => items.push(r#"<w:vMerge w:val="restart"/>"#.to_string()),
        VMerge::Continue => items.push("<w:vMerge/>".to_string()),
        VMerge::None => {}
    }
    items.push(xml_of(|s| {
        write_border_group("tcBorders", &cell.borders, None, theme, s);
        let mut own = String::new();
        for (name, line) in ["tl2br", "tr2bl"].into_iter().zip(&cell.diagonals) {
            if let Some(line) = line {
                write_border(name, line, theme, &mut own);
            }
        }
        match s.rfind("</w:tcBorders>") {
            _ if own.is_empty() => {}
            Some(end) => s.insert_str(end, &own),
            None => *s = format!("<w:tcBorders>{own}</w:tcBorders>"),
        }
    }));
    match cell.direction {
        CellDirection::Across => {}
        CellDirection::Down => items.push(r#"<w:textDirection w:val="tbRl"/>"#.to_string()),
        CellDirection::Up => items.push(r#"<w:textDirection w:val="btLr"/>"#.to_string()),
    }
    if let Some(color) = &cell.shading {
        items.push(xml_of(|s| write_shading(color, theme, s)));
    }
    items.extend(margins_xml("tcMar", &cell.margins));
    match cell.v_align {
        CellVerticalAlign::Center => items.push(r#"<w:vAlign w:val="center"/>"#.to_string()),
        CellVerticalAlign::Bottom => items.push(r#"<w:vAlign w:val="bottom"/>"#.to_string()),
        CellVerticalAlign::Top => {}
    }
    items.extend(
        cell.extra_props
            .iter()
            .filter(|raw| element_name(raw) != "tcMar")
            .cloned(),
    );
    out.push_str("<w:tcPr>");
    in_schema_order(items, TC_PR_ORDER, out);
    out.push_str("</w:tcPr>");
}

// -------------------------------------------------------------------------------- table styles

const CONDITIONS: &[(&str, TableCondKind)] = &[
    ("wholeTable", TableCondKind::WholeTable),
    ("firstRow", TableCondKind::FirstRow),
    ("lastRow", TableCondKind::LastRow),
    ("firstCol", TableCondKind::FirstCol),
    ("lastCol", TableCondKind::LastCol),
    ("band1Vert", TableCondKind::Band1Vert),
    ("band2Vert", TableCondKind::Band2Vert),
    ("band1Horz", TableCondKind::Band1Horz),
    ("band2Horz", TableCondKind::Band2Horz),
    ("neCell", TableCondKind::NeCell),
    ("nwCell", TableCondKind::NwCell),
    ("seCell", TableCondKind::SeCell),
    ("swCell", TableCondKind::SwCell),
];

/// Reads the table styles of `styles.xml` into `doc.table_styles`, keeping their source as well.
pub(crate) fn parse_table_styles(
    bytes: &[u8],
    doc: &mut Document,
    limits: SecurityLimits,
) -> Result<(), OoxmlError> {
    let mut own: BTreeMap<String, (String, Option<String>, TableStyleDef)> = BTreeMap::new();
    for child in root_children(bytes, &["style"], limits)? {
        if child.kind.as_deref() != Some("table") {
            continue;
        }
        let Some(id) = child.id.filter(|id| !id.is_empty()) else {
            continue;
        };
        let (def, based_on) = parse_table_style(&id, &child.xml)?;
        own.insert(id, (child.xml, based_on, def));
    }
    for (id, (xml, _, _)) in &own {
        // Oldest ancestor first; the length limit also ends reference cycles.
        let mut chain = vec![id];
        while chain.len() < 16
            && let Some((_, Some(parent), _)) = own.get(chain[chain.len() - 1])
            && own.contains_key(parent)
        {
            chain.push(parent);
        }
        let mut merged = TableStyleDef {
            id: id.clone(),
            name: own[id].2.name.clone(),
            conditionals: BTreeMap::new(),
            outer_borders: CellBorders::default(),
        };
        for ancestor in chain.into_iter().rev() {
            let def = &own[ancestor].2;
            merged.outer_borders.merge_from(&def.outer_borders);
            for (kind, layer) in &def.conditionals {
                let target = merged.conditionals.entry(*kind).or_default();
                target.borders.merge_from(&layer.borders);
                target.rpr.apply_delta(&layer.rpr);
                target.ppr.apply_delta(&layer.ppr);
                if layer.shading.is_some() {
                    target.shading.clone_from(&layer.shading);
                }
            }
        }
        doc.passthrough.table_styles.insert(
            id.clone(),
            RawTableStyle {
                xml: xml.clone(),
                parsed: merged.clone(),
            },
        );
        doc.table_styles.insert(id.clone(), merged);
    }
    Ok(())
}

fn parse_table_style(id: &str, xml: &str) -> Result<(TableStyleDef, Option<String>), OoxmlError> {
    let mut reader = Reader::from_reader(xml.as_bytes());
    let mut buf = Vec::new();
    let mut def = TableStyleDef {
        id: id.to_string(),
        name: id.to_string(),
        conditionals: BTreeMap::new(),
        outer_borders: CellBorders::default(),
    };
    let mut based_on = None;
    let mut kind = TableCondKind::WholeTable;
    let mut layer = TableCondStyle::default();
    let mut whole = TableCondStyle::default();
    let mut borders = ParsedBorders::default();
    let mut whole_borders = ParsedBorders::default();
    let mut in_group = false;
    let mut in_rpr = false;
    let mut in_ppr = false;
    let mut in_condition = false;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => match local_name(e.name().as_ref()).as_str() {
                "tblStylePr" => {
                    in_condition = true;
                    let wanted = attr_val(e, "type").unwrap_or_default();
                    kind = CONDITIONS
                        .iter()
                        .find(|(name, _)| *name == wanted)
                        .map_or(TableCondKind::WholeTable, |(_, k)| *k);
                    layer = TableCondStyle::default();
                    borders = ParsedBorders::default();
                }
                "tblBorders" | "tcBorders" => in_group = true,
                "rPr" => in_rpr = true,
                "pPr" => in_ppr = true,
                _ => {}
            },
            Ok(Event::Empty(ref e)) => {
                let name = local_name(e.name().as_ref());
                let (style, lines) = if in_condition {
                    (&mut layer, &mut borders)
                } else {
                    (&mut whole, &mut whole_borders)
                };
                if in_group {
                    lines.apply(e, &name);
                } else if in_rpr {
                    apply_rpr_element(e, &mut style.rpr);
                } else if in_ppr {
                    apply_ppr_element(e, &mut style.ppr);
                } else {
                    match name.as_str() {
                        "shd" => style.shading = parse_shading(e),
                        "name" => def.name = attr_val(e, "val").unwrap_or_default(),
                        "basedOn" => based_on = attr_val(e, "val"),
                        _ => {}
                    }
                }
            }
            Ok(Event::End(ref e)) => match local_name(e.name().as_ref()).as_str() {
                "tblBorders" | "tcBorders" => in_group = false,
                "rPr" => in_rpr = false,
                "pPr" => in_ppr = false,
                "tblStylePr" => {
                    in_condition = false;
                    let mut done = std::mem::take(&mut layer);
                    done.borders = region_borders(kind, std::mem::take(&mut borders));
                    def.conditionals.insert(kind, done);
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(e) => return Err(OoxmlError::Xml(e.to_string())),
            _ => {}
        }
        buf.clear();
    }
    let (cells, outline) = whole_borders.split();
    whole.borders = cells;
    if whole != TableCondStyle::default() {
        def.conditionals.insert(TableCondKind::WholeTable, whole);
    }
    def.outer_borders = outline;
    Ok((def, based_on))
}

/// A row region's left and right borders lie on the table's outline, and the lines between its
/// cells are `insideV`. Kata applies a region's borders to each cell.
fn region_borders(kind: TableCondKind, parsed: ParsedBorders) -> CellBorders {
    let ParsedBorders {
        mut outer,
        inside_h,
        inside_v,
    } = parsed;
    match kind {
        TableCondKind::FirstRow
        | TableCondKind::LastRow
        | TableCondKind::Band1Horz
        | TableCondKind::Band2Horz => {
            outer.left.clone_from(&inside_v);
            outer.right = inside_v;
        }
        TableCondKind::FirstCol
        | TableCondKind::LastCol
        | TableCondKind::Band1Vert
        | TableCondKind::Band2Vert => {
            outer.top.clone_from(&inside_h);
            outer.bottom = inside_h;
        }
        _ => {}
    }
    outer
}

/// Every table style the document needs. Styles that came from a file and were not changed are
/// written back exactly as they were.
pub(crate) fn write_table_styles(doc: &Document, out: &mut String) {
    let used: Vec<&str> = doc
        .tables
        .values()
        .filter_map(|t| t.style_id.as_deref())
        .collect();
    let builtin = [
        TableStyleDef::table_grid(),
        TableStyleDef::grid_table_accent1(),
    ];
    for (id, def) in &doc.table_styles {
        if let Some(raw) = doc.passthrough.table_styles.get(id)
            && raw.parsed == *def
        {
            out.push_str(&raw.xml);
            out.push('\n');
        } else if used.contains(&id.as_str()) || !builtin.contains(def) {
            write_table_style(def, &doc.theme, out);
        }
    }
}

fn write_table_style(def: &TableStyleDef, theme: &Theme, out: &mut String) {
    let _ = write!(
        out,
        r#"<w:style w:type="table"{} w:styleId="{}"><w:name w:val="{}"/>"#,
        if kata_model::table_design::is_design(&def.id) {
            ""
        } else {
            r#" w:customStyle="1""#
        },
        xml_escape(&def.id),
        xml_escape(&def.name)
    );
    let none = TableCondStyle::default();
    let whole = def
        .conditionals
        .get(&TableCondKind::WholeTable)
        .unwrap_or(&none);
    write_look_text(whole, theme, out);
    out.push_str(
        r#"<w:tblPr><w:tblStyleRowBandSize w:val="1"/><w:tblStyleColBandSize w:val="1"/>"#,
    );
    let outline = outline_of(&whole.borders, &def.outer_borders);
    write_border_group("tblBorders", &outline, Some(&whole.borders), theme, out);
    out.push_str("</w:tblPr>");
    let write_layer = |layer: &TableCondStyle, inside: Option<&CellBorders>, out: &mut String| {
        if layer.shading.is_none() && inside.is_none() {
            return;
        }
        out.push_str("<w:tcPr>");
        if let Some(inside) = inside {
            write_border_group("tcBorders", &layer.borders, Some(inside), theme, out);
        }
        if let Some(color) = &layer.shading {
            write_shading(color, theme, out);
        }
        out.push_str("</w:tcPr>");
    };
    write_layer(whole, None, out);
    for (name, kind) in CONDITIONS {
        let Some(layer) = def.conditionals.get(kind) else {
            continue;
        };
        if *kind == TableCondKind::WholeTable {
            continue;
        }
        let _ = write!(out, r#"<w:tblStylePr w:type="{name}">"#);
        write_look_text(layer, theme, out);
        write_layer(layer, Some(&layer.borders), out);
        out.push_str("</w:tblStylePr>");
    }
    out.push_str("</w:style>\n");
}

/// How a part of a table style wants its paragraphs and letters.
fn write_look_text(look: &TableCondStyle, theme: &Theme, out: &mut String) {
    let mut ppr = String::new();
    write_ppr_inner(&look.ppr, theme, &mut ppr);
    if !ppr.is_empty() {
        let _ = write!(out, "<w:pPr>{ppr}</w:pPr>");
    }
    if !look.rpr.is_empty() {
        out.push_str("<w:rPr>");
        write_rpr_inner(&look.rpr, theme, out);
        out.push_str("</w:rPr>");
    }
}

/// Everything about a row that is not in its cells.
pub(crate) fn write_row_props(row: &TableRow, out: &mut String) {
    let mut props = String::new();
    let before = row.cells.iter().take_while(|c| c.spacer);
    let (columns, width) = before.fold((0, 0), |(n, w), c| {
        (n + c.grid_span.max(1), w + c.width.map_or(0, |w| w.0))
    });
    if columns > 0 {
        let _ = write!(props, r#"<w:gridBefore w:val="{columns}"/>"#);
        if width > 0 {
            let _ = write!(props, r#"<w:wBefore w:w="{width}" w:type="dxa"/>"#);
        }
    }
    if row.cant_split {
        props.push_str("<w:cantSplit/>");
    }
    if let Some(h) = row.height {
        let rule = if row.exact { "exact" } else { "atLeast" };
        let _ = write!(props, r#"<w:trHeight w:val="{}" w:hRule="{rule}"/>"#, h.0);
    }
    if row.is_header {
        props.push_str("<w:tblHeader/>");
    }
    if let Some(revision) = &row.revision {
        props.push_str(&crate::writer::mark_xml(revision));
    }
    if !props.is_empty() {
        let _ = write!(out, "<w:trPr>{props}</w:trPr>");
    }
}

pub(crate) fn apply_row_prop(e: &BytesStart<'_>, row: &mut TableRow) {
    match local_name(e.name().as_ref()).as_str() {
        tag @ ("ins" | "del") => {
            let revision = crate::reader::read_revision(e, tag);
            row.revision = Some(revision.over(row.revision.as_ref()));
        }
        "gridBefore" => {
            let columns = attr_val(e, "val").and_then(|v| v.parse::<u16>().ok());
            if let Some(columns) = columns.filter(|n| (1..=1000).contains(n)) {
                let mut free = TableCell {
                    grid_span: columns,
                    spacer: true,
                    ..TableCell::default()
                };
                free.borders = CellBorders::all(kata_model::table_grid::no_border());
                row.cells.insert(0, free);
            }
        }
        "wBefore" => {
            let width = attr_val(e, "w").and_then(|w| w.parse().ok()).map(Twip);
            if let Some(free) = row.cells.first_mut().filter(|c| c.spacer) {
                free.width = width;
            }
        }

        "tblHeader" => row.is_header = parse_bool_attr(e),
        "cantSplit" => row.cant_split = parse_bool_attr(e),
        "trHeight" => {
            row.height = attr_val(e, "val")
                .and_then(|s| s.parse::<i32>().ok())
                .filter(|h| *h > 0 && attr_val(e, "hRule").as_deref() != Some("auto"))
                .map(Twip);
            row.exact = attr_val(e, "hRule").as_deref() == Some("exact");
        }
        _ => {}
    }
}
