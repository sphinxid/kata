//! Page setup of the sections of a `.doc` file.

use std::fmt::Write;

use super::bytes::{Places, i16_at, i32_at, u8_at, u16_at};
use super::file::{File, Table};
use super::format::{changes, new_line, old_line};
use super::styles::number_format;

/// Ends of the sections in the text, and the elements of their page setup.
pub(super) fn sections(file: &File<'_>) -> (Vec<usize>, Vec<String>) {
    let list = Places::read(file.list(Table::Sections), 12);
    let ends = list.at.iter().skip(1).copied().collect();
    let setups = (0..list.len()).map(|n| {
        let at = i32_at(list.record(n), 2).unwrap_or(-1);
        let found = usize::try_from(at).ok().and_then(|at| {
            let size = usize::from(u16_at(file.main, at)?);
            file.main.get(at + 2..at + 2 + size)
        });
        setup_xml(found.unwrap_or(&[]))
    });
    (ends, setups.collect())
}

fn setup_xml(list: &[u8]) -> String {
    let (mut width, mut height, mut wide) = (12_240, 15_840, false);
    // Left, right, top, bottom, gutter, header, footer
    let mut margins = [1800, 1800, 1440, 1440, 0, 720, 720];
    let (mut kind, mut title) = (2, false);
    let (mut columns, mut gap, mut line_between, mut even) = (1, 720, false, true);
    let mut widths = [(0, 0); 45];
    let (mut number_kind, mut restarts, mut first) = (0, false, 1);
    let (mut every, mut restart_lines, mut line_distance, mut first_line) = (0, 0, 0, 0);
    let (mut align, mut borders) = (0, Vec::new());
    let (mut border_flags, mut grid, mut pitch, mut flow, mut to_left) = (0, 0, 0, 0, false);
    for c in changes(list) {
        let word = c.number();
        match c.what {
            0x3009 => kind = c.byte(),
            0x300A => title = c.on(),
            0x500B => columns = word + 1,
            0x900C => gap = word,
            0x3005 => even = c.on(),
            0xF203 | 0xF204 => {
                let value = i16_at(c.value, 1).unwrap_or(0);
                if let Some(column) = widths.get_mut(usize::from(c.byte())) {
                    if c.what == 0xF203 {
                        column.0 = value;
                    } else {
                        column.1 = value;
                    }
                }
            }
            0x3019 => line_between = c.on(),
            0x300E => number_kind = c.byte(),
            0x3011 => restarts = c.on(),
            0x501C => first = word,
            0x7044 => first = i32_at(c.value, 0).unwrap_or(1),
            0x301A => align = c.byte(),
            0x301D => wide = c.byte() == 2,
            0xB01F => width = i32::from(u16_at(c.value, 0).unwrap_or(12_240)),
            0xB020 => height = i32::from(u16_at(c.value, 0).unwrap_or(15_840)),
            0xB021 => margins[0] = word,
            0xB022 => margins[1] = word,
            0x9023 => margins[2] = word,
            0x9024 => margins[3] = word,
            0xB025 => margins[4] = word,
            0xB017 => margins[5] = word,
            0xB018 => margins[6] = word,
            0x5015 => every = word,
            0x3013 => restart_lines = c.byte(),
            0x9016 => line_distance = word,
            0x501B => first_line = word,
            0x3228 => to_left = c.on(),
            0x522F => border_flags = word,
            0x5032 => grid = word,
            0x9031 => pitch = word,
            0x5033 => flow = word,
            0x702B..=0x702E => {
                borders.push((usize::from(c.what - 0x702B), old_line(c.value)));
            }
            0xD234..=0xD237 => {
                borders.push((usize::from(c.what - 0xD234), new_line(c.value)));
            }
            _ => {}
        }
    }
    let kinds = [
        "continuous",
        "nextColumn",
        "nextPage",
        "evenPage",
        "oddPage",
    ];
    let kind = kinds.get(usize::from(kind)).unwrap_or(&"nextPage");
    let turned = if wide { " w:orient=\"landscape\"" } else { "" };
    let [left, right, top, bottom, gutter, header, footer] = margins;
    let mut out = format!(
        "<w:type w:val=\"{kind}\"/><w:pgSz w:w=\"{width}\" w:h=\"{height}\"{turned}/>\
         <w:pgMar w:top=\"{top}\" w:right=\"{right}\" w:bottom=\"{bottom}\" w:left=\"{left}\" \
         w:header=\"{header}\" w:footer=\"{footer}\" w:gutter=\"{gutter}\"/>"
    );
    let borders: Vec<_> = borders
        .into_iter()
        .filter_map(|(side, line)| Some((*["top", "left", "bottom", "right"].get(side)?, line?)))
        .collect();
    if !borders.is_empty() {
        let shown = ["allPages", "firstPage", "notFirstPage"];
        let shown = shown
            .get((border_flags & 7) as usize)
            .unwrap_or(&"allPages");
        let from = if border_flags >> 5 & 7 == 1 {
            "page"
        } else {
            "text"
        };
        let _ = write!(
            out,
            "<w:pgBorders w:display=\"{shown}\" w:offsetFrom=\"{from}\">"
        );
        for (side, line) in borders {
            let _ = write!(out, "<w:{side} {line}/>");
        }
        out.push_str("</w:pgBorders>");
    }
    if every > 0 {
        let how = ["newPage", "newSection", "continuous"];
        let how = how.get(usize::from(restart_lines)).unwrap_or(&"newPage");
        let _ = write!(
            out,
            "<w:lnNumType w:countBy=\"{every}\" w:restart=\"{how}\" w:distance=\"{line_distance}\" \
             w:start=\"{first_line}\"/>"
        );
    }
    let _ = write!(out, "<w:pgNumType w:fmt=\"{}\"", number_format(number_kind));
    if restarts {
        let _ = write!(out, " w:start=\"{first}\"");
    }
    let _ = write!(
        out,
        "/><w:cols w:num=\"{columns}\" w:space=\"{gap}\" w:sep=\"{}\"",
        u8::from(line_between)
    );
    if even || columns < 2 {
        out.push_str("/>");
    } else {
        out.push_str(" w:equalWidth=\"0\">");
        for (width, space) in widths.iter().take(columns as usize) {
            let _ = write!(out, "<w:col w:w=\"{width}\" w:space=\"{space}\"/>");
        }
        out.push_str("</w:cols>");
    }
    match align {
        1 => out.push_str("<w:vAlign w:val=\"center\"/>"),
        2 => out.push_str("<w:vAlign w:val=\"both\"/>"),
        3 => out.push_str("<w:vAlign w:val=\"bottom\"/>"),
        _ => {}
    }
    if title {
        out.push_str("<w:titlePg/>");
    }
    match flow {
        1 | 5 => out.push_str("<w:textDirection w:val=\"tbRl\"/>"),
        2 => out.push_str("<w:textDirection w:val=\"btLr\"/>"),
        _ => {}
    }
    if to_left {
        out.push_str("<w:bidi/>");
    }
    if pitch > 0 && grid > 0 {
        let names = ["default", "linesAndChars", "lines", "snapToChars"];
        let name = names.get(grid as usize).unwrap_or(&"lines");
        let _ = write!(
            out,
            "<w:docGrid w:type=\"{name}\" w:linePitch=\"{pitch}\"/>"
        );
    }
    out
}

/// Settings of the whole document.
pub(super) fn settings_xml(file: &File<'_>) -> String {
    let b = file.list(Table::Settings);
    let mut out = String::new();
    if u8_at(b, 0).is_some_and(|n| n & 1 == 1) {
        out.push_str("<w:evenAndOddHeaders/>");
    }
    let tab = u16_at(b, 10).filter(|n| *n > 0).unwrap_or(720);
    let _ = write!(out, "<w:defaultTabStop w:val=\"{tab}\"/>");
    out
}
