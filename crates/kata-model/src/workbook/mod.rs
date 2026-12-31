//! Workbooks: sheets of cells with values, formulas and looks.

use std::collections::BTreeMap;
use std::sync::Arc;

use kata_primitives::{Color, HalfPt, Twip};
use serde::{Deserialize, Serialize};

use crate::Moment;

mod calc;
pub mod format;
mod functions;
pub mod parse;

pub use format::{Shown, show, with_places};
pub use parse::{Move, Shift, moved};

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Fault {
    Null,
    Divide,
    Value,
    Reference,
    Name,
    Number,
    Missing,
}

impl Fault {
    pub const ALL: [Self; 7] = [
        Self::Null,
        Self::Divide,
        Self::Value,
        Self::Reference,
        Self::Name,
        Self::Number,
        Self::Missing,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Null => "#NULL!",
            Self::Divide => "#DIV/0!",
            Self::Value => "#VALUE!",
            Self::Reference => "#REF!",
            Self::Name => "#NAME?",
            Self::Number => "#NUM!",
            Self::Missing => "#N/A",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.name() == name)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Value {
    #[default]
    Empty,
    Number(f64),
    Text(String),
    Bool(bool),
    Error(Fault),
}

/// Rows and columns from the first to the last, counted from zero.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Area {
    pub rows: [usize; 2],
    pub cols: [usize; 2],
}

impl Area {
    pub fn cell(row: usize, column: usize) -> Self {
        Self {
            rows: [row, row],
            cols: [column, column],
        }
    }

    /// As large as it must be to hold this cell too.
    #[must_use]
    pub fn with(self, row: usize, column: usize) -> Self {
        let grown = |[from, to]: [usize; 2], at: usize| [from.min(at), to.max(at)];
        Self {
            rows: grown(self.rows, row),
            cols: grown(self.cols, column),
        }
    }

    pub fn is_cell(self) -> bool {
        self.rows[0] == self.rows[1] && self.cols[0] == self.cols[1]
    }

    pub fn holds(self, row: usize, column: usize) -> bool {
        (self.rows[0]..=self.rows[1]).contains(&row)
            && (self.cols[0]..=self.cols[1]).contains(&column)
    }

    pub fn size(self) -> usize {
        (self.rows[1] - self.rows[0] + 1).saturating_mul(self.cols[1] - self.cols[0] + 1)
    }

    /// Its name, such as `B2:C9`.
    pub fn name(self) -> String {
        let cell = |row: usize, column: usize| {
            format!("{}{}", crate::graphic::chart::column_name(column), row + 1)
        };
        let first = cell(self.rows[0], self.cols[0]);
        if self.is_cell() {
            first
        } else {
            format!("{first}:{}", cell(self.rows[1], self.cols[1]))
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        let (from, to) = name.split_once(':').unwrap_or((name, name));
        let (row, column, _) = parse::cell_named(from.trim())?;
        let (last_row, last_column, _) = parse::cell_named(to.trim())?;
        Some(Self::cell(row, column).with(last_row, last_column))
    }
}

/// Sheet, row and column
pub type Place = (usize, usize, usize);

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Side {
    /// Numbers to the right, texts to the left
    #[default]
    Usual,
    Left,
    Center,
    Right,
}

/// How a cell looks.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Look {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub size: HalfPt,
    pub font: String,
    pub color: Option<Color>,
    pub fill: Option<Color>,
    pub side: Side,
    pub wrap: bool,
    /// Lines at the left, top, right and bottom
    pub edges: [Option<Color>; 4],
    /// The number format
    pub format: String,
}

pub const GENERAL: &str = "General";

impl Default for Look {
    fn default() -> Self {
        Self {
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            size: HalfPt(22),
            font: "Calibri".into(),
            color: None,
            fill: None,
            side: Side::Usual,
            wrap: false,
            edges: [None; 4],
            format: GENERAL.into(),
        }
    }
}

/// How the cells of a sheet look in a document. The format of a look only says whether there is a
/// number in the cell.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SheetView {
    pub looks: Vec<Look>,
    /// The look of each cell, by rows
    pub places: Vec<Vec<u16>>,
    pub widths: Vec<Twip>,
    pub heights: Vec<Twip>,
    /// First and last row and column of cells that are one
    pub merged: Vec<[usize; 4]>,
    /// Lines show between the cells.
    pub lines: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    /// Without its equals sign
    pub formula: Option<String>,
    pub value: Value,
    /// Its place among the looks of the book
    pub look: usize,
    /// Its content as it was in the file, as long as nobody typed in it: the type and the elements
    pub kept: Option<(String, String)>,
    /// A formula that fills several cells or a table of trials. It stays as it is.
    pub frozen: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    pub name: String,
    pub cells: BTreeMap<(usize, usize), Cell>,
    /// Widths of columns, in points
    pub widths: BTreeMap<usize, f64>,
    pub usual_width: f64,
    /// Heights of rows, in points
    pub heights: BTreeMap<usize, f64>,
    pub usual_height: f64,
    pub merged: Vec<Area>,
    pub hides_lines: bool,
    pub hidden: bool,
    /// It is protected against changes.
    pub locked: bool,
    /// Parts that cannot be typed in, such as the headings of tables
    pub fixed: Vec<Area>,
    /// What it has that keeps rows and columns from being added or removed, such as a chart
    pub holds: Option<&'static str>,
    /// Its columns have other widths than in the file.
    pub resized: bool,
    /// Rows or columns were added or removed, in this order.
    pub shifts: Vec<Shift>,
}

impl Sheet {
    /// Rows and columns up to the last cell with a value
    pub fn size(&self) -> (usize, usize) {
        let mut size = (0, 0);
        for ((row, column), cell) in &self.cells {
            if cell.value != Value::Empty || cell.formula.is_some() {
                size = (size.0.max(row + 1), size.1.max(column + 1));
            }
        }
        size
    }

    pub fn width(&self, column: usize) -> f64 {
        self.widths
            .get(&column)
            .copied()
            .unwrap_or(self.usual_width)
    }

    /// Makes a column as wide as given, in points.
    pub fn set_width(&mut self, column: usize, width: f64) {
        self.widths.insert(column, width.clamp(4.0, 900.0));
        self.resized = true;
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Book {
    pub sheets: Vec<Sheet>,
    /// Looks of cells, with the one from the file that each came from
    pub looks: Vec<(Look, Option<usize>)>,
    /// Names for parts of formulas, in small letters, with the sheet that they belong to
    pub names: BTreeMap<(String, Option<usize>), String>,
    pub active: usize,
    /// Days count from 1904.
    pub from_1904: bool,
    /// The part that shows in a document
    pub shown: Option<Area>,
    /// The file it was read from
    pub file: Arc<Vec<u8>>,
}

/// What a typed text means.
#[derive(Clone, Debug, PartialEq)]
pub struct Typed {
    pub value: Value,
    /// The format such a text asks for
    pub format: Option<&'static str>,
}

/// Reads a text as it is typed into a cell. `1,200` is a number, `50%` a half and `3/4/2026` a day.
pub fn typed(text: &str) -> Typed {
    let plain = |value| Typed {
        value,
        format: None,
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return plain(Value::Empty);
    }
    if let Some(rest) = text.strip_prefix('\'') {
        return plain(Value::Text(rest.to_string()));
    }
    match trimmed.to_ascii_uppercase().as_str() {
        "TRUE" => return plain(Value::Bool(true)),
        "FALSE" => return plain(Value::Bool(false)),
        upper => {
            if let Some(fault) = Fault::named(upper) {
                return plain(Value::Error(fault));
            }
        }
    }
    let (inner, sign) = match trimmed.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
        Some(inner) if inner.starts_with(|c: char| c.is_ascii_digit() || c == '$') => (inner, -1.0),
        _ => (trimmed, 1.0),
    };
    // Spaces between digits and commas in odd places are no numbers.
    let digits = inner.trim_start_matches(['-', '+']).trim_start_matches('$');
    let grouped = digits.contains(',');
    let is_grouped = || {
        let whole = digits.split(['.', '%']).next().unwrap_or("");
        let mut parts = whole.split(',');
        let first = parts.next().unwrap_or("");
        (1..=3).contains(&first.len()) && parts.all(|p| p.len() == 3)
    };
    let body = inner.trim_end_matches('%').trim_end();
    if !body.contains(char::is_whitespace)
        && digits.starts_with(|c: char| c.is_ascii_digit() || c == '.')
        && (!grouped || is_grouped())
        && let Some(n) = crate::graphic::chart::number(&inner.replacen("-$", "-", 1))
    {
        let places = digits.contains('.');
        let format = if inner.ends_with('%') {
            Some(if places { "0.00%" } else { "0%" })
        } else if inner.contains('$') {
            Some(if places {
                "\"$\"#,##0.00"
            } else {
                "\"$\"#,##0"
            })
        } else if grouped {
            Some(if places { "#,##0.00" } else { "#,##0" })
        } else if digits.contains(['e', 'E']) {
            Some("0.00E+00")
        } else {
            None
        };
        return Typed {
            value: Value::Number(sign * n),
            format,
        };
    }
    let written = trimmed.contains(|c: char| c.is_ascii_digit());
    if written
        && let Some(day) = Moment::read(trimmed)
        && day.year >= 1900
    {
        let timed = trimmed.contains(':');
        let iso = trimmed.as_bytes().get(4) == Some(&b'-');
        return Typed {
            value: Value::Number(format::number_of(day)),
            format: Some(match (iso, timed) {
                (true, false) => "yyyy\\-mm\\-dd",
                (true, true) => "yyyy\\-mm\\-dd\\ hh:mm",
                (false, false) => "m/d/yyyy",
                (false, true) => "m/d/yyyy h:mm",
            }),
        };
    }
    if let Some(time) = calc::time_in(trimmed) {
        let half = trimmed.to_ascii_lowercase().ends_with('m');
        let seconds = trimmed.matches(':').count() > 1;
        return Typed {
            value: Value::Number(time),
            format: Some(match (half, seconds) {
                (true, true) => "h:mm:ss AM/PM",
                (true, false) => "h:mm AM/PM",
                (false, true) => "h:mm:ss",
                (false, false) => "h:mm",
            }),
        };
    }
    plain(Value::Text(text.to_string()))
}

/// A number with all digits that mean something.
fn exact(n: f64) -> String {
    let rounded: f64 = format!("{n:.14e}").parse().unwrap_or(n);
    if rounded != 0.0 && !(1e-9..1e15).contains(&rounded.abs()) {
        format!("{rounded:E}")
    } else {
        format!("{rounded}")
    }
}

impl Book {
    /// A book with one empty sheet.
    pub fn new() -> Self {
        Self {
            sheets: vec![Self::new_sheet("Sheet1".into())],
            looks: vec![(Look::default(), None)],
            ..Self::default()
        }
    }

    pub fn new_sheet(name: String) -> Sheet {
        Sheet {
            name,
            usual_width: 48.0,
            usual_height: 15.0,
            ..Sheet::default()
        }
    }

    pub fn look(&self, sheet: usize, row: usize, column: usize) -> &Look {
        let cell = self.sheets[sheet].cells.get(&(row, column));
        &self.looks[cell.map_or(0, |c| c.look).min(self.looks.len() - 1)].0
    }

    /// What one would type for a cell to be as it is.
    pub fn input(&self, sheet: usize, row: usize, column: usize) -> String {
        let Some(cell) = self.sheets[sheet].cells.get(&(row, column)) else {
            return String::new();
        };
        if let Some(formula) = &cell.formula {
            return format!("={formula}");
        }
        let code = &self.look(sheet, row, column).format;
        match &cell.value {
            Value::Empty => String::new(),
            Value::Bool(_) | Value::Error(_) => show(&cell.value, GENERAL).text,
            Value::Number(n) if format::shows_dates(code) => {
                let code = match (n.floor() > 0.0, n.fract() > 0.0) {
                    (true, false) => "m/d/yyyy",
                    (true, true) => "m/d/yyyy h:mm:ss",
                    _ => "h:mm:ss",
                };
                show(&cell.value, code).text
            }
            Value::Number(n) if code.contains('%') => format!("{}%", exact(n * 100.0)),
            Value::Number(n) => exact(*n),
            Value::Text(text) => {
                let same = typed(text).value == cell.value && !text.starts_with('=');
                if same {
                    text.clone()
                } else {
                    format!("'{text}")
                }
            }
        }
    }

    pub fn shown(&self, sheet: usize, row: usize, column: usize) -> Shown {
        let Some(cell) = self.sheets[sheet].cells.get(&(row, column)) else {
            return Shown::default();
        };
        show(&cell.value, &self.look(sheet, row, column).format)
    }

    /// How high a row is, in points: as chosen, or as its largest letters need.
    pub fn height(&self, sheet: usize, row: usize) -> f64 {
        let own = &self.sheets[sheet];
        if let Some(high) = own.heights.get(&row) {
            return *high;
        }
        let cells = own.cells.range((row, 0)..=(row, usize::MAX));
        let need = cells.map(|(_, c)| f64::from(self.looks[c.look].0.size.0) * 0.66);
        need.fold(own.usual_height, f64::max)
    }

    /// What a document shows of the chosen sheet: its texts and how they look.
    pub fn view(&self, most_rows: usize, most_columns: usize) -> (Vec<Vec<String>>, SheetView) {
        let sheet = &self.sheets[self.active];
        let area = self.visible();
        let rows: Vec<usize> = (area.rows[0]..=area.rows[1])
            .filter(|r| self.height(self.active, *r) > 0.0)
            .take(most_rows)
            .collect();
        let columns: Vec<usize> = (area.cols[0]..=area.cols[1])
            .filter(|c| sheet.width(*c) > 0.0)
            .take(most_columns)
            .collect();
        let twips = |points: f64| Twip((points * 20.0).round() as i32);
        let mut view = SheetView {
            widths: columns.iter().map(|c| twips(sheet.width(*c))).collect(),
            heights: rows
                .iter()
                .map(|r| twips(self.height(self.active, *r)))
                .collect(),
            lines: !sheet.hides_lines,
            ..SheetView::default()
        };
        let mut texts = Vec::new();
        for row in &rows {
            let mut line = Vec::new();
            let mut looks = Vec::new();
            for column in &columns {
                let shown = self.shown(self.active, *row, *column);
                let mut look = self.look(self.active, *row, *column).clone();
                look.color = shown.color.or(look.color);
                let cell = sheet.cells.get(&(*row, *column));
                let value = cell.map_or(&Value::Empty, |c| &c.value);
                if look.side == Side::Usual {
                    look.side = match value {
                        Value::Number(_) => Side::Right,
                        Value::Bool(_) | Value::Error(_) => Side::Center,
                        _ => Side::Left,
                    };
                }
                look.format = if matches!(value, Value::Empty | Value::Text(_)) {
                    ""
                } else {
                    GENERAL
                }
                .into();
                let at = view.looks.iter().position(|l| *l == look);
                let at = at.unwrap_or_else(|| {
                    view.looks.push(look);
                    view.looks.len() - 1
                });
                looks.push(at.min(usize::from(u16::MAX)) as u16);
                line.push(shown.text);
            }
            texts.push(line);
            view.places.push(looks);
        }
        let span = |lines: &[usize], [from, to]: [usize; 2]| {
            let start = lines.partition_point(|l| *l < from);
            let end = lines.partition_point(|l| *l <= to);
            (start < end).then(|| [start, end - 1])
        };
        for area in &sheet.merged {
            if let (Some(r), Some(c)) = (span(&rows, area.rows), span(&columns, area.cols)) {
                view.merged.push([r[0], r[1], c[0], c[1]]);
            }
        }
        (texts, view)
    }

    /// Makes columns wider whose numbers or texts would be cut off, unless someone chose a width.
    pub fn fit_columns(&mut self, sheet: usize) {
        self.fit(sheet, [0, usize::MAX], false, false);
    }

    /// Fits columns to what is in them: to numbers only, or also those whose width was chosen.
    pub fn fit(&mut self, sheet: usize, columns: [usize; 2], numbers: bool, all: bool) {
        let mut wide: BTreeMap<usize, f64> = BTreeMap::new();
        let own = &self.sheets[sheet];
        for ((row, column), cell) in &own.cells {
            let left_out = (own.widths.contains_key(column) && !all)
                || (numbers && !matches!(cell.value, Value::Number(_) | Value::Error(_)))
                || !(columns[0]..=columns[1]).contains(column);
            if left_out || own.merged.iter().any(|a| a.holds(*row, *column)) {
                continue;
            }
            let look = self.look(sheet, *row, *column);
            let letters = self.shown(sheet, *row, *column).text.chars().count() as f64;
            let each = f64::from(look.size.0) * if look.bold { 0.3 } else { 0.28 };
            let need = if look.wrap { 0.0 } else { letters * each + 8.0 };
            let most = wide.entry(*column).or_insert(0.0);
            *most = most.max(need);
        }
        for (column, need) in wide {
            if need > self.sheets[sheet].usual_width || (all && need > 8.0) {
                self.sheets[sheet].set_width(column, need.min(260.0));
            }
        }
    }

    /// Types a text into a cell. Formulas start with `=`.
    pub fn enter(&mut self, sheet: usize, row: usize, column: usize, text: &str) {
        let look = self.sheets[sheet]
            .cells
            .get(&(row, column))
            .map_or(0, |c| c.look);
        let mut cell = Cell {
            look,
            ..Cell::default()
        };
        if let Some(formula) = text.strip_prefix('=').filter(|f| !f.trim().is_empty()) {
            cell.formula = Some(formula.trim().to_string());
            cell.value = match self.knows(formula, sheet) {
                Ok(()) => Value::Empty,
                Err(_) => Value::Error(Fault::Name),
            };
            // A sum of money is money, and a day later is a day.
            if self.looks[look].0.format == GENERAL
                && let Some(format) = self.format_of(formula, sheet)
            {
                cell.look = self.look_with(look, |l| l.format = format);
            }
        } else {
            let typed = typed(text);
            if let Some(format) = typed.format
                && (self.looks[look].0.format == GENERAL
                    || format::shows_dates(format)
                        != format::shows_dates(&self.looks[look].0.format))
            {
                cell.look = self.look_with(look, |l| l.format = format.into());
            }
            cell.value = typed.value;
        }
        let cells = &mut self.sheets[sheet].cells;
        if cell.value == Value::Empty && cell.formula.is_none() && cell.look == 0 {
            cells.remove(&(row, column));
        } else {
            cells.insert((row, column), cell);
        }
    }

    /// The format of the first cell that a sum or a simple formula is about.
    fn format_of(&self, formula: &str, sheet: usize) -> Option<String> {
        use parse::{Expr, Op};
        fn first(expr: &Expr) -> Option<Area> {
            match expr {
                Expr::Cells(None, area) => Some(*area),
                Expr::Both(Op::Add | Op::Subtract, a, b) => first(a).or_else(|| first(b)),
                Expr::Call(name, args)
                    if matches!(
                        name.as_str(),
                        "SUM" | "AVERAGE" | "MIN" | "MAX" | "ROUND" | "SUBTOTAL" | "MEDIAN"
                    ) =>
                {
                    args.iter().find_map(first)
                }
                _ => None,
            }
        }
        // Between two days there is a number of days.
        let expr = parse::parse(formula)?;
        // A price times a number is a price again.
        if let Expr::Both(Op::Multiply, a, b) = &expr {
            let format = |side: &Expr| {
                let area = first(side)?;
                let format = &self.look(sheet, area.rows[0], area.cols[0]).format;
                format
                    .contains(['$', '€', '£', '¥'])
                    .then(|| format.clone())
            };
            return format(a).or_else(|| format(b));
        }
        let area = first(&expr)?;
        let format = &self.look(sheet, area.rows[0], area.cols[0]).format;
        let apart = matches!(expr, Expr::Both(Op::Subtract, ..));
        (format != GENERAL && !(apart && format::shows_dates(format))).then(|| format.clone())
    }

    /// The place of a look like another one with something changed.
    pub fn look_with(&mut self, look: usize, change: impl FnOnce(&mut Look)) -> usize {
        let (mut new, base) = self.looks[look].clone();
        change(&mut new);
        let base = base.or((!self.file.is_empty()).then_some(look));
        let found = self
            .looks
            .iter()
            .position(|(l, b)| *l == new && (b.is_none() || *b == base));
        found.unwrap_or_else(|| {
            self.looks.push((new, base));
            self.looks.len() - 1
        })
    }

    /// Changes how cells look.
    pub fn style(&mut self, sheet: usize, area: Area, change: impl Fn(&mut Look)) {
        for row in area.rows[0]..=area.rows[1] {
            for column in area.cols[0]..=area.cols[1] {
                let old = self.sheets[sheet]
                    .cells
                    .get(&(row, column))
                    .map_or(0, |c| c.look);
                let look = self.look_with(old, &change);
                if look != old {
                    self.sheets[sheet]
                        .cells
                        .entry((row, column))
                        .or_default()
                        .look = look;
                }
            }
        }
    }

    /// Adds or removes rows or columns, and changes all formulas that look at them.
    pub fn shift(&mut self, sheet: usize, shift: Shift) -> Result<(), String> {
        let frozen = self
            .sheets
            .iter()
            .any(|s| s.cells.values().any(|c| c.frozen));
        let holds = self.sheets[sheet]
            .holds
            .or(frozen.then_some("array formulas"));
        if let Some(what) = holds {
            return Err(format!(
                "Rows and columns of a sheet with {what} can only be added in a spreadsheet program"
            ));
        }
        let name = self.sheets[sheet].name.clone();
        for (at, other) in self.sheets.iter_mut().enumerate() {
            for cell in other.cells.values_mut() {
                if let Some(formula) = &mut cell.formula {
                    let new = moved(formula, Move::Lines(shift, &name, at == sheet));
                    if new != *formula {
                        *formula = new;
                        cell.kept = None;
                    }
                }
            }
        }
        for formula in self.names.values_mut() {
            *formula = moved(formula, Move::Lines(shift, &name, false));
        }
        let own = &mut self.sheets[sheet];
        let cells = std::mem::take(&mut own.cells);
        own.cells = cells
            .into_iter()
            .filter_map(|((row, column), cell)| {
                let place = if shift.rows {
                    (shift.line(row)?, column)
                } else {
                    (row, shift.line(column)?)
                };
                Some((place, cell))
            })
            .collect();
        let sizes = if shift.rows {
            &mut own.heights
        } else {
            &mut own.widths
        };
        *sizes = std::mem::take(sizes)
            .into_iter()
            .filter_map(|(line, size)| Some((shift.line(line)?, size)))
            .collect();
        own.merged = std::mem::take(&mut own.merged)
            .into_iter()
            .filter_map(|mut area| {
                let span = if shift.rows {
                    &mut area.rows
                } else {
                    &mut area.cols
                };
                *span = shift.span(*span)?;
                (!area.is_cell()).then_some(area)
            })
            .collect();
        own.shifts.push(shift);
        Ok(())
    }

    /// Adds a sheet after the others and returns its place.
    pub fn add_sheet(&mut self) -> usize {
        let taken = |name: &str| {
            self.sheets
                .iter()
                .any(|s| s.name.eq_ignore_ascii_case(name))
        };
        let mut names = (1..).map(|n| format!("Sheet{n}"));
        let name = names.find(|n| !taken(n)).unwrap_or_default();
        self.sheets.push(Self::new_sheet(name));
        self.sheets.len() - 1
    }

    /// The part of the chosen sheet that shows in a document.
    pub fn visible(&self) -> Area {
        let sheet = &self.sheets[self.active];
        let (rows, columns) = sheet.size();
        self.shown.unwrap_or(Area {
            rows: [0, rows.max(1) - 1],
            cols: [0, columns.max(1) - 1],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(cells: &[(&str, &str)]) -> Book {
        let mut book = Book::new();
        for (name, text) in cells {
            let (row, column, _) = parse::cell_named(name).unwrap();
            book.enter(0, row, column, text);
        }
        let now = Moment::read("2026-12-31 18:00").unwrap();
        book.calculate(Some(now));
        book
    }

    fn shown(book: &Book, name: &str) -> String {
        let (row, column, _) = parse::cell_named(name).unwrap();
        book.shown(0, row, column).text
    }

    /// What a formula gives next to a small table.
    fn result(formula: &str) -> String {
        let table = [
            ("A1", "Fruit"),
            ("B1", "Kilos"),
            ("C1", "Price"),
            ("D1", "Bought"),
            ("A2", "Apples"),
            ("B2", "10"),
            ("C2", "1.5"),
            ("D2", "1/15/2026"),
            ("A3", "Pears"),
            ("B3", "20"),
            ("C3", "2"),
            ("D3", "2/28/2026"),
            ("A4", "Plums"),
            ("B4", "5"),
            ("C4", "3.25"),
            ("D4", "12/31/2026"),
            ("A5", "Apples"),
            ("B5", "15"),
            ("C5", "1.2"),
        ];
        let mut cells = table.to_vec();
        let formula = format!("={formula}");
        cells.push(("F9", &formula));
        shown(&book(&cells), "F9")
    }

    #[test]
    fn formulas_give_what_a_spreadsheet_gives() {
        for (formula, wanted) in [
            ("1+2*3^2", "19"),
            ("-2^2", "4"),
            ("10%*50", "5"),
            ("0.1+0.2-0.3", "0"),
            ("\"a\"&1+1", "a2"),
            ("1/0", "#DIV/0!"),
            ("\"x\"+1", "#VALUE!"),
            ("SUM(B2:B5)", "50"),
            ("SUM(B:B)", "50"),
            ("AVERAGE(B2:B5,30)", "16"),
            ("SUMPRODUCT(B2:B5,C2:C5)", "89.25"),
            ("SUMPRODUCT((A2:A5=\"Apples\")*B2:B5)", "25"),
            ("COUNT(A1:C5)", "8"),
            ("COUNTA(A1:C6)", "15"),
            ("COUNTBLANK(A5:D6)", "5"),
            ("SUMIF(A2:A5,\"Apples\",B2:B5)", "25"),
            ("SUMIF(B2:B5,\">=15\")", "35"),
            ("COUNTIF(A2:A5,\"P*\")", "2"),
            ("SUMIFS(B2:B5,A2:A5,\"Apples\",C2:C5,\"<1.4\")", "15"),
            ("AVERAGEIF(A2:A5,\"<>Apples\",C2:C5)", "2.625"),
            ("VLOOKUP(\"plums\",A2:C5,3,FALSE)", "3.25"),
            (
                "VLOOKUP(12,{0,\"low\";10,\"middle\";20,\"high\"},2)",
                "middle",
            ),
            ("VLOOKUP(\"Figs\",A2:C5,3,FALSE)", "#N/A"),
            ("INDEX(B2:B5,MATCH(\"Pears\",A2:A5,0))", "20"),
            ("SUM(INDEX(B2:C5,0,1))", "50"),
            ("XLOOKUP(\"Pears\",A2:A5,C2:C5)", "2"),
            ("IF(B2>5,\"many\",1/0)", "many"),
            ("IFERROR(1/0,\"none\")", "none"),
            ("IFS(B4>9,\"a\",TRUE,\"b\")", "b"),
            ("AND(B2:B5)", "TRUE"),
            ("ROUND(2.675,2)", "2.68"),
            ("ROUNDUP(-1.21,1)", "-1.3"),
            ("INT(-1.5)", "-2"),
            ("MOD(-3,5)", "2"),
            ("CEILING(4.2,0.5)", "4.5"),
            ("MEDIAN(B2:B5)", "12.5"),
            ("ROUND(STDEV(B2:B5),3)", "6.455"),
            ("LARGE(B2:B5,2)", "15"),
            ("RANK(15,B2:B5)", "2"),
            ("LEFT(\"Straße\",5)", "Straß"),
            ("MID(A2,2,3)&LEN(A2)", "ppl6"),
            ("PROPER(\"two words\")", "Two Words"),
            ("SUBSTITUTE(\"a-b-c\",\"-\",\"+\",2)", "a-b+c"),
            ("SEARCH(\"L?M\",A4)", "2"),
            ("TEXT(1234.5,\"#,##0.00\")", "1,234.50"),
            ("TEXT(D2,\"mmm d\")", "Jan 15"),
            ("TEXTJOIN(\", \",TRUE,A2:A4)", "Apples, Pears, Plums"),
            ("YEAR(D4)-1", "2025"),
            ("DATE(2026,2,30)-D3", "2"),
            ("DAY(EOMONTH(D2,1))", "28"),
            ("DATEDIF(D2,D4,\"m\")", "11"),
            ("WEEKDAY(D4)", "5"),
            ("NETWORKDAYS(D2,D3)", "32"),
            ("TODAY()-D4", "0"),
            ("ROUND(PMT(5%/12,360,-200000),2)", "1073.64"),
            ("ROUND(PV(4%,10,-100),2)", "811.09"),
            ("ROUND(IPMT(10%/12,1,36,8000),2)", "-66.67"),
            ("ROUND(NPER(1%,-100,1000),3)", "10.589"),
            ("ROW()+COLUMN()", "15"),
            ("NOSUCH(1)", "#NAME?"),
            ("Z99", "0"),
        ] {
            assert_eq!(result(formula), wanted, "{formula}");
        }
        assert_eq!(functions::NAMES.len(), {
            let mut names = functions::NAMES.to_vec();
            names.dedup();
            names.len()
        });
    }

    #[test]
    fn every_listed_function_is_there() {
        let book = Book::new();
        for name in functions::NAMES {
            let code = format!("{name}(1,1,1)");
            assert_eq!(book.knows(&code, 0), Ok(()), "{name}");
            let mut own = Book::new();
            own.enter(0, 0, 0, &format!("={code}"));
            own.calculate(None);
            assert_ne!(shown(&own, "A1"), "#NAME?", "{name}");
        }
    }

    #[test]
    fn formulas_wait_for_each_other() {
        let mut cells = vec![("A1".to_string(), "1".to_string())];
        for n in 2..=5_000 {
            cells.push((format!("A{n}"), format!("=A{}+1", n - 1)));
        }
        let given: Vec<(&str, &str)> = cells
            .iter()
            .rev()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        let long = book(&given);
        assert_eq!(shown(&long, "A5000"), "5000");
        let mut round = book(&[("A1", "=B1+1"), ("B1", "=A1+1"), ("C1", "=2+2")]);
        assert!(round.calculate(None), "it says that they go round");
        assert_eq!(shown(&round, "C1"), "4");
    }

    #[test]
    fn typing_finds_numbers_days_and_texts() {
        let mut book = book(&[
            ("A1", "50%"),
            ("A2", "$1,200.50"),
            ("A3", "3/4/2026"),
            ("A4", "2:30 PM"),
            ("A5", "'007"),
            ("A6", "true"),
            ("A7", "1,20"),
            ("A8", "(35)"),
            ("A9", "1 200"),
            ("C1", "-$3.50"),
            ("B1", "=A2*2"),
            ("B2", "=A3+1"),
            ("B3", "=A3-A3"),
            ("B4", "=SUM(A2,1)"),
        ]);
        for (cell, wanted, input) in [
            ("A1", "50%", "50%"),
            ("A2", "$1,200.50", "1200.5"),
            ("A3", "3/4/2026", "3/4/2026"),
            ("A4", "2:30 PM", "14:30:00"),
            ("A5", "007", "'007"),
            ("A6", "TRUE", "TRUE"),
            ("A7", "1,20", "1,20"),
            ("A8", "-35", "-35"),
            ("A9", "1 200", "1 200"),
            ("B1", "$2,401.00", "=A2*2"),
            ("C1", "-$3.50", "-3.5"),
            ("B2", "3/5/2026", "=A3+1"),
            ("B3", "0", "=A3-A3"),
            ("B4", "$1,201.50", "=SUM(A2,1)"),
        ] {
            let (row, column, _) = parse::cell_named(cell).unwrap();
            assert_eq!(shown(&book, cell), wanted, "{cell}");
            assert_eq!(book.input(0, row, column), input, "{cell}");
            // Typing it again changes nothing.
            let text = book.input(0, row, column);
            book.enter(0, row, column, &text);
            book.calculate(None);
            assert_eq!(shown(&book, cell), wanted, "{cell} again");
        }
    }

    #[test]
    fn rows_come_and_go() {
        let mut book = book(&[
            ("A1", "1"),
            ("A2", "2"),
            ("A3", "3"),
            ("B1", "=SUM(A1:A3)"),
            ("B3", "=A3*2"),
        ]);
        let shift = |at, by| Shift { rows: true, at, by };
        book.shift(0, shift(1, 2)).unwrap();
        book.calculate(None);
        assert_eq!(book.input(0, 0, 1), "=SUM(A1:A5)");
        assert_eq!(book.input(0, 4, 1), "=A5*2");
        book.shift(0, shift(4, -1)).unwrap();
        book.calculate(None);
        assert_eq!(
            (shown(&book, "B1"), book.input(0, 0, 1)),
            ("3".into(), "=SUM(A1:A4)".into())
        );
        book.sheets[0].holds = Some("a chart");
        assert!(book.shift(0, shift(0, 1)).is_err());
    }
}
