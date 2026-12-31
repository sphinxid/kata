//! Tables of a `.doc` file: the mark at the end of each row says how the row looks.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use super::bytes::{i16_at, u8_at, u16_at};
use super::format::{Change, new_line, new_shade, old_line, old_shade, shade_xml};

const SIDES: [&str; 4] = ["top", "left", "bottom", "right"];

/// The line at a side of a cell. `None` if there is none.
type Line = Option<String>;

#[derive(Clone, Default)]
struct Cell {
    flags: u16,
    /// `None`: as the table says.
    borders: [Option<Line>; 4],
    shade: Option<[String; 3]>,
    margins: BTreeMap<&'static str, i32>,
    turned: Option<u16>,
    align: Option<u8>,
}

#[derive(Clone, Default)]
pub(super) struct Row {
    /// Left edges of the cells, and the right one of the last.
    edges: Vec<i32>,
    cells: Vec<Cell>,
    borders: BTreeMap<&'static str, String>,
    gap: i32,
    align: u8,
    height: i32,
    is_header: bool,
    keeps_together: bool,
    margins: BTreeMap<&'static str, i32>,
    right_to_left: bool,
    /// How much of the text the table is wide, in 1/50 percent.
    percent: Option<i32>,
    autofit: bool,
}

impl Row {
    pub fn read<'a>(all: impl Iterator<Item = Change<'a>>) -> Self {
        let mut row = Self::default();
        for c in all {
            row.apply(&c);
        }
        row
    }

    fn apply(&mut self, c: &Change<'_>) {
        let (b, word) = (c.value, c.number());
        match c.what {
            0xD608 => self.define(b),
            0x9601 => {
                let first = self.edges.first().copied().unwrap_or(0);
                let by = word - first - self.gap;
                self.edges.iter_mut().for_each(|e| *e += by);
            }
            0x9602 => {
                if let Some(first) = self.edges.first_mut() {
                    *first += self.gap - word;
                }
                self.gap = word;
            }
            0x5400 | 0x548A => self.align = c.byte(),
            0x9407 => self.height = word,
            0x3404 => self.is_header = c.on(),
            0x3403 | 0x3466 => self.keeps_together = c.on(),
            0x3615 => self.autofit = c.on(),
            0x560B | 0x5664 => self.right_to_left = c.on(),
            0xF614 if c.byte() == 2 => self.percent = i16_at(b, 1),
            0xD605 => self.all_borders(b, 4, old_line),
            0xD613 => self.all_borders(b, 8, new_line),
            0xD609 => {
                for (n, cell) in self.cells.iter_mut().enumerate() {
                    if let Some(word) = u16_at(b, n * 2)
                        && cell.shade.is_none()
                    {
                        cell.shade = old_shade(word);
                    }
                }
            }
            0xD612 | 0xD670 => self.shades(b, 0),
            0xD616 | 0xD671 => self.shades(b, 22),
            0xD60C | 0xD672 => self.shades(b, 44),
            0xD61A => self.side_colors(b, 0),
            0xD61B => self.side_colors(b, 1),
            0xD61C => self.side_colors(b, 2),
            0xD61D => self.side_colors(b, 3),
            0xD620 | 0xD62F => {
                let line = b.get(3..).unwrap_or(&[]);
                let line = if c.what == 0xD620 {
                    old_line(line)
                } else {
                    new_line(line)
                };
                let which = u8_at(b, 2).unwrap_or(0);
                for cell in self.some_cells(b) {
                    for side in 0..4 {
                        if which >> side & 1 == 1 {
                            cell.borders[side] = Some(line.clone());
                        }
                    }
                }
            }
            0xD632 | 0xD634 => {
                let (which, unit) = (u8_at(b, 2).unwrap_or(0), u8_at(b, 3).unwrap_or(0));
                let width = if unit == 3 {
                    i16_at(b, 4).unwrap_or(0)
                } else {
                    0
                };
                let sides = (0..4).filter(|n| which >> n & 1 == 1);
                let margins: BTreeMap<_, _> = sides.map(|n| (SIDES[n], width)).collect();
                if c.what == 0xD634 {
                    self.margins.extend(margins);
                } else {
                    for cell in self.some_cells(b) {
                        cell.margins.extend(&margins);
                    }
                }
            }
            0xD62C => {
                let how = u8_at(b, 2).unwrap_or(0);
                for cell in self.some_cells(b) {
                    cell.align = Some(how);
                }
            }
            0x7629 => {
                let (from, to) = (c.byte(), u8_at(b, 1).unwrap_or(0));
                let how = u16_at(b, 2).unwrap_or(0);
                let cells = self.cells.iter_mut().enumerate();
                for (_, cell) in cells.filter(|(n, _)| (from.into()..to.into()).contains(n)) {
                    cell.turned = Some(how);
                }
            }
            _ => {}
        }
    }

    fn some_cells(&mut self, b: &[u8]) -> impl Iterator<Item = &mut Cell> {
        let (from, to) = (u8_at(b, 0).unwrap_or(0), u8_at(b, 1).unwrap_or(0));
        let count = usize::from(to.saturating_sub(from));
        self.cells.iter_mut().skip(from.into()).take(count)
    }

    fn define(&mut self, b: &[u8]) {
        let count = usize::from(u8_at(b, 0).unwrap_or(0)).min(64);
        self.edges = (0..=count).filter_map(|n| i16_at(b, 1 + n * 2)).collect();
        let first = 1 + (count + 1) * 2;
        self.cells = (0..count)
            .map(|n| {
                let cell = b.get(first + n * 20..).unwrap_or(&[]);
                let side = |i: usize| {
                    let line = cell.get(4 + i * 4..8 + i * 4)?;
                    (line != [0; 4]).then(|| old_line(line))
                };
                Cell {
                    flags: u16_at(cell, 0).unwrap_or(0),
                    borders: [side(0), side(1), side(2), side(3)],
                    ..Cell::default()
                }
            })
            .collect();
    }

    fn all_borders(&mut self, b: &[u8], size: usize, read: fn(&[u8]) -> Line) {
        let names = ["top", "left", "bottom", "right", "insideH", "insideV"];
        for (n, name) in names.into_iter().enumerate() {
            let Some(line) = b.get(n * size..(n + 1) * size) else {
                break;
            };
            match read(line) {
                Some(line) => self.borders.insert(name, line),
                None => self.borders.remove(name),
            };
        }
    }

    fn shades(&mut self, b: &[u8], from: usize) {
        for (n, cell) in self.cells.iter_mut().skip(from).enumerate() {
            let Some(shade) = b.get(n * 10..n * 10 + 10) else {
                break;
            };
            cell.shade = new_shade(shade);
        }
    }

    /// The colors of the lines at one side of all cells, which old lines have only roughly.
    fn side_colors(&mut self, b: &[u8], side: usize) {
        for (n, cell) in self.cells.iter_mut().enumerate() {
            let (Some(color), Some(Some(line))) =
                (b.get(n * 4..n * 4 + 4), &mut cell.borders[side])
            else {
                continue;
            };
            if color == [0xFF; 4] {
                continue;
            }
            if let Some(at) = line.find("w:color=") {
                line.truncate(at);
                let _ = write!(line, "w:color=\"{}\"", super::format::color(color, 0));
            }
        }
    }

    fn row_xml(&self, all: &[i32], contents: &[String]) -> String {
        let mut out = String::from("<w:tr><w:trPr>");
        let column = |edge: i32| all.partition_point(|e| *e < edge);
        let before = self.edges.first().map_or(0, |e| column(*e));
        if before > 0 {
            let _ = write!(out, "<w:gridBefore w:val=\"{before}\"/>");
        }
        if self.height != 0 {
            let rule = if self.height < 0 { "exact" } else { "atLeast" };
            let _ = write!(
                out,
                "<w:trHeight w:val=\"{}\" w:hRule=\"{rule}\"/>",
                self.height.abs()
            );
        }
        if self.is_header {
            out.push_str("<w:tblHeader/>");
        }
        if self.keeps_together {
            out.push_str("<w:cantSplit/>");
        }
        out.push_str("</w:trPr>");
        let mut n = 0;
        while n < self.cells.len().max(usize::from(self.cells.is_empty())) {
            let Some(cell) = self.cells.get(n) else {
                break;
            };
            // Cells that were merged with this one
            let mut last = n;
            while cell.flags & 3 == 1 && self.cells.get(last + 1).is_some_and(|c| c.flags & 2 != 0)
            {
                last += 1;
            }
            let (from, to) = (self.edges[n], self.edges[last + 1]);
            let span = column(to).saturating_sub(column(from));
            let content = contents.get(n).map_or("<w:p/>", String::as_str);
            n = last + 1;
            if span == 0 {
                continue;
            }
            let _ = write!(
                out,
                "<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/>",
                to - from
            );
            if span > 1 {
                let _ = write!(out, "<w:gridSpan w:val=\"{span}\"/>");
            }
            match cell.flags >> 5 & 3 {
                0 => {}
                1 => out.push_str("<w:vMerge/>"),
                _ => out.push_str("<w:vMerge w:val=\"restart\"/>"),
            }
            out.push_str(&cell.look_xml(&self.cells[last]));
            let _ = write!(out, "</w:tcPr>{content}</w:tc>");
        }
        // Text without a description of its cells
        if self.cells.is_empty() {
            for content in contents {
                let _ = write!(out, "<w:tc>{content}</w:tc>");
            }
        }
        out.push_str("</w:tr>");
        out
    }
}

impl Cell {
    fn look_xml(&self, last: &Self) -> String {
        let mut out = String::new();
        let mut borders = self.borders.clone();
        borders[3].clone_from(&last.borders[3]);
        if borders.iter().any(Option::is_some) {
            out.push_str("<w:tcBorders>");
            for (side, line) in SIDES.iter().zip(&borders) {
                match line {
                    Some(Some(line)) => {
                        let _ = write!(out, "<w:{side} {line}/>");
                    }
                    Some(None) => {
                        let _ = write!(out, "<w:{side} w:val=\"nil\"/>");
                    }
                    None => {}
                }
            }
            out.push_str("</w:tcBorders>");
        }
        if let Some(shade) = &self.shade {
            out.push_str(&shade_xml(shade));
        }
        if !self.margins.is_empty() {
            let _ = write!(out, "<w:tcMar>{}</w:tcMar>", margins_xml(&self.margins));
        }
        let turned = self.turned.unwrap_or(self.flags >> 2 & 7);
        match turned {
            1 | 5 => out.push_str("<w:textDirection w:val=\"tbRl\"/>"),
            3 => out.push_str("<w:textDirection w:val=\"btLr\"/>"),
            _ => {}
        }
        let align = self.align.unwrap_or((self.flags >> 7 & 3) as u8);
        match align {
            1 => out.push_str("<w:vAlign w:val=\"center\"/>"),
            2 => out.push_str("<w:vAlign w:val=\"bottom\"/>"),
            _ => {}
        }
        out
    }
}

fn margins_xml(margins: &BTreeMap<&'static str, i32>) -> String {
    let mut out = String::new();
    for (side, width) in margins {
        let _ = write!(out, "<w:{side} w:w=\"{width}\" w:type=\"dxa\"/>");
    }
    out
}

/// A table from its rows and what stands in their cells.
pub(super) fn table_xml(rows: &[(Row, Vec<String>)]) -> String {
    let edges: BTreeSet<i32> = rows.iter().flat_map(|(r, _)| &r.edges).copied().collect();
    let edges: Vec<i32> = edges.into_iter().collect();
    let nothing = Row::default();
    let first = rows.first().map_or(&nothing, |(r, _)| r);
    let mut out = String::from("<w:tbl><w:tblPr>");
    let width = edges.last().zip(edges.first()).map_or(0, |(b, a)| b - a);
    match first.percent {
        Some(n) => {
            let _ = write!(out, "<w:tblW w:w=\"{n}\" w:type=\"pct\"/>");
        }
        None => {
            let _ = write!(out, "<w:tblW w:w=\"{width}\" w:type=\"dxa\"/>");
        }
    }
    let align = ["left", "center", "right"];
    if let Some(name) = align
        .get(usize::from(first.align))
        .filter(|_| first.align > 0)
    {
        let _ = write!(out, "<w:jc w:val=\"{name}\"/>");
    }
    let mut margins = first.margins.clone();
    margins.entry("left").or_insert(first.gap);
    margins.entry("right").or_insert(first.gap);
    let indent = edges.first().map_or(0, |e| e + margins["left"]);
    let _ = write!(out, "<w:tblInd w:w=\"{indent}\" w:type=\"dxa\"/>");
    if first.right_to_left {
        out.push_str("<w:bidiVisual/>");
    }
    if !first.borders.is_empty() {
        out.push_str("<w:tblBorders>");
        for (side, line) in &first.borders {
            let _ = write!(out, "<w:{side} {line}/>");
        }
        out.push_str("</w:tblBorders>");
    }
    let layout = if first.autofit { "autofit" } else { "fixed" };
    let _ = write!(
        out,
        "<w:tblLayout w:type=\"{layout}\"/><w:tblCellMar>{}</w:tblCellMar></w:tblPr><w:tblGrid>",
        margins_xml(&margins)
    );
    for pair in edges.windows(2) {
        let _ = write!(out, "<w:gridCol w:w=\"{}\"/>", pair[1] - pair[0]);
    }
    out.push_str("</w:tblGrid>");
    for (row, contents) in rows {
        out.push_str(&row.row_xml(&edges, contents));
    }
    out.push_str("</w:tbl>");
    out
}
