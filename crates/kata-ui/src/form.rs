//! Dialogs with fields to fill in, as Word has them: tabs, lists, numbers, colours, OK and Cancel.
//!
//! A [`Form`] only holds what is on the screen. [`crate::forms`] says which fields a dialog
//! has and what OK does. Only fields that were changed take effect, so a selection with different
//! formats keeps its differences.

use kata_model::{ColorValue, Theme};
use kata_primitives::Color;
use kata_render::UiDrawCmd;

use crate::controller::{AppController, Modifiers, UiKey};
use crate::forms::{FormData, FormKind};
use crate::grid::{CELL, Grid, LINE, Pressed, draw_lines};
use crate::object_geometry::read_length;
use crate::paint::{Choice, Paint, TEXT};
use crate::popups::{PopupList, draw_scroll_mark};
use crate::text_field::{FieldId, TextField};
use crate::widgets::{UiRect, WidgetAction};

/// Names a field of a form.
pub type Key = &'static str;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Unit {
    /// Shown in inches, kept in twips.
    Inches,
    /// Shown in points, kept in twips.
    Points,
    Percent,
    Degrees,
    /// A plain number.
    Count,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FormAction {
    Tab(usize),
    Toggle(Key),
    /// Opens or closes a drop-down list.
    Open(Key),
    Choose(Key, usize),
    Color(Key, Option<ColorValue>),
    /// Opens the "Colors" dialog for a field.
    MoreColors(Key),
    /// A colour of the "Colors" dialog.
    Paint(Color),
    /// The mouse went down on all colours, or on the bar for how light they are.
    Spectrum {
        light: bool,
    },
    Step(Key, i32),
    Press(Key),
    /// Chooses a cell of a table.
    Cell(Key, usize, usize),
    /// Ticks a row of a table, or all of them.
    Tick(Key, Option<usize>),
    /// A click on the name of a column.
    Head(Key, usize),
    /// A click on the number of a row.
    Row(Key, usize),
    /// Shows other columns of a table.
    Across(Key, i32),
    Ok,
    Cancel,
}

#[derive(Clone, Debug)]
pub enum Input {
    /// Heads a group of fields.
    Title,
    Note,
    Text(TextField),
    /// Text of several lines, this many of which show.
    Lines(TextField, usize),
    Grid(Box<Grid>),
    Number {
        field: TextField,
        unit: Unit,
        step: f64,
        range: (f64, f64),
    },
    /// `None`: the selection has both.
    Check(Option<bool>),
    /// A drop-down list.
    Pick {
        options: Vec<String>,
        chosen: Option<usize>,
        start: usize,
    },
    /// A list that is always open.
    List {
        options: Vec<String>,
        chosen: Option<usize>,
        start: usize,
        rows: usize,
    },
    Color {
        value: Option<ColorValue>,
        /// What the entry without a colour is called.
        none: &'static str,
    },
    Button,
    /// A part of the "Colors" dialog.
    Well(crate::colors::Well),
    /// Drawn by the dialog itself, this high.
    Preview(f32),
}

#[derive(Clone, Debug)]
pub struct Part {
    pub tab: usize,
    pub key: Key,
    pub label: String,
    /// Width in twelfths of the dialog.
    pub span: u8,
    pub input: Input,
    pub changed: bool,
    pub enabled: bool,
    /// A password: only dots show.
    pub secret: bool,
}

#[derive(Clone, Debug)]
pub struct Form {
    pub kind: FormKind,
    pub title: String,
    pub tabs: Vec<&'static str>,
    pub tab: usize,
    pub parts: Vec<Part>,
    pub focus: Option<Key>,
    pub open: Option<Key>,
    pub error: Option<String>,
    /// What the main button says.
    pub ok: &'static str,
    pub width: f32,
    /// What the dialog works on besides its fields.
    pub data: FormData,
    pub(crate) picture: Option<Sample>,
    pub(crate) scroll: f32,
}

/// A piece of a page, drawn as it will be in the document.
#[derive(Clone, Debug)]
pub struct Sample {
    pub commands: Vec<kata_layout::DrawCommand>,
    pub dpi: f32,
}

const ROW: f32 = 24.0;
const GAP: f32 = 10.0;
const LIST_ROW: f32 = 22.0;
/// Entries of an open drop-down list that show at once.
const PICK_ROWS: usize = 12;
const TOP: f32 = 48.0;
const TABS: f32 = 34.0;
const BOTTOM: f32 = 56.0;

fn number_text(value: f64) -> String {
    let text = format!("{value:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

impl Unit {
    pub fn show(self, value: f64) -> String {
        match self {
            Self::Inches => format!("{}\"", number_text(value / 1440.0)),
            Self::Points => format!("{} pt", number_text(value / 20.0)),
            Self::Percent => format!("{}%", number_text(value)),
            Self::Degrees => format!("{}°", number_text(value)),
            Self::Count => number_text(value),
        }
    }

    pub fn read(self, text: &str) -> Option<f64> {
        let text = text.trim().replace(',', ".");
        let plain = |t: &str| t.trim().parse::<f64>().ok().filter(|v| v.is_finite());
        match self {
            Self::Inches | Self::Points => {
                if let Some(value) = plain(&text) {
                    return Some(value * if self == Self::Inches { 1440.0 } else { 20.0 });
                }
                let (sign, rest) = match text.strip_prefix('-') {
                    Some(rest) => (-1.0, rest),
                    None => (1.0, text.as_str()),
                };
                read_length(rest).map(|v| sign * v)
            }
            Self::Percent => plain(text.trim_end_matches('%')),
            Self::Degrees => plain(text.trim_end_matches('°')),
            Self::Count => plain(&text),
        }
    }
}

impl Part {
    fn is_focusable(&self) -> bool {
        self.enabled
            && !matches!(
                self.input,
                Input::Title | Input::Note | Input::Preview(_) | Input::Well(_)
            )
    }

    fn has_label_above(&self) -> bool {
        !self.label.is_empty()
            && matches!(
                self.input,
                Input::Text(_)
                    | Input::Lines(..)
                    | Input::Grid(_)
                    | Input::Number { .. }
                    | Input::Pick { .. }
                    | Input::List { .. }
                    | Input::Color { .. }
                    | Input::Preview(_)
            )
    }

    fn height(&self, width: f32) -> f32 {
        let own = match &self.input {
            Input::Note => {
                // As it is drawn, with letters of an ample width
                let most = (width / 5.8).max(10.0) as usize;
                let (mut lines, mut used) = (1_u8, 0);
                for word in self.label.split_whitespace() {
                    let long = word.chars().count() + 1;
                    if used > 0 && used + long > most {
                        (lines, used) = (lines.saturating_add(1), 0);
                    }
                    used += long;
                }
                18.0 * f32::from(lines)
            }
            Input::Title | Input::Check(_) => 20.0,
            Input::List { rows, .. } => *rows as f32 * LIST_ROW + 6.0,
            Input::Preview(h) => *h,
            Input::Well(well) => well.height(),
            Input::Lines(_, rows) => *rows as f32 * LINE + 8.0,
            Input::Grid(grid) => (grid.shown + 1) as f32 * CELL + 2.0,
            _ => ROW,
        };
        own + if self.has_label_above() { 17.0 } else { 0.0 }
    }

    fn list(&self) -> Option<PopupList> {
        match &self.input {
            Input::Pick { options, .. } => Some(PopupList {
                total: options.len(),
                shown: PICK_ROWS.min(options.len()),
            }),
            Input::List { options, rows, .. } => Some(PopupList {
                total: options.len(),
                shown: *rows,
            }),
            _ => None,
        }
    }

    fn start(&self) -> usize {
        match (&self.input, self.list()) {
            (Input::Pick { start, .. } | Input::List { start, .. }, Some(list)) => {
                (*start).min(list.last_start())
            }
            _ => 0,
        }
    }

    fn scroll_to(&mut self, to: usize) {
        let last = self.list().map_or(0, PopupList::last_start);
        if let Input::Pick { start, .. } | Input::List { start, .. } = &mut self.input {
            *start = to.min(last);
        }
    }

    fn show_chosen(&mut self) {
        let (Some(list), Some(at)) = (self.list(), self.chosen()) else {
            return;
        };
        let first = (at + 1).saturating_sub(list.shown);
        self.scroll_to(self.start().clamp(first, at));
    }

    fn chosen(&self) -> Option<usize> {
        match &self.input {
            Input::Pick { chosen, .. } | Input::List { chosen, .. } => *chosen,
            _ => None,
        }
    }
}

impl Form {
    pub fn new(kind: FormKind, title: impl Into<String>, width: f32) -> Self {
        Self {
            kind,
            title: title.into(),
            tabs: Vec::new(),
            tab: 0,
            parts: Vec::new(),
            focus: None,
            open: None,
            error: None,
            ok: "OK",
            width,
            data: FormData::None,
            picture: None,
            scroll: 0.0,
        }
    }

    /// Fields added from here on are on this tab.
    pub fn tab(&mut self, name: &'static str) {
        self.tabs.push(name);
    }

    pub fn add(&mut self, key: Key, label: impl Into<String>, span: u8, input: Input) {
        self.parts.push(Part {
            tab: self.tabs.len().saturating_sub(1),
            key,
            label: label.into(),
            span: span.clamp(1, 12),
            input,
            changed: false,
            enabled: true,
            secret: false,
        });
    }

    pub fn title(&mut self, label: &str) {
        self.add("", label, 12, Input::Title);
    }

    pub fn note(&mut self, label: impl Into<String>) {
        self.add("", label, 12, Input::Note);
    }

    pub fn text(&mut self, key: Key, label: &str, span: u8, value: impl Into<String>) {
        self.add(key, label, span, Input::Text(TextField::new(value)));
    }

    /// Text of several lines.
    pub fn lines(&mut self, key: Key, label: &str, span: u8, rows: usize, value: &str) {
        let input = Input::Lines(TextField::with_lines(value), rows);
        self.add(key, label, span, input);
    }

    pub fn grid(&mut self, key: Key, label: &str, span: u8, mut grid: Grid) {
        grid.wide = self.preview_width(span);
        self.add(key, label, span, Input::Grid(Box::new(grid)));
    }

    /// A field for a password.
    pub fn secret(&mut self, key: Key, label: &str, span: u8) {
        self.text(key, label, span, "");
        if let Some(part) = self.parts.last_mut() {
            part.secret = true;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn number(
        &mut self,
        key: Key,
        label: &str,
        span: u8,
        unit: Unit,
        value: Option<f64>,
        step: f64,
        range: (f64, f64),
    ) {
        let field = TextField::new(value.map(|v| unit.show(v)).unwrap_or_default());
        let input = Input::Number {
            field,
            unit,
            step,
            range,
        };
        self.add(key, label, span, input);
    }

    pub fn check(&mut self, key: Key, label: &str, span: u8, on: Option<bool>) {
        self.add(key, label, span, Input::Check(on));
    }

    pub fn pick<S: Into<String>>(
        &mut self,
        key: Key,
        label: &str,
        span: u8,
        options: impl IntoIterator<Item = S>,
        chosen: Option<usize>,
    ) {
        let options = options.into_iter().map(Into::into).collect();
        let input = Input::Pick {
            options,
            chosen,
            start: 0,
        };
        self.add(key, label, span, input);
    }

    pub fn list<S: Into<String>>(
        &mut self,
        key: Key,
        label: &str,
        span: u8,
        rows: usize,
        options: impl IntoIterator<Item = S>,
        chosen: Option<usize>,
    ) {
        let options = options.into_iter().map(Into::into).collect();
        let input = Input::List {
            options,
            chosen,
            start: 0,
            rows,
        };
        self.add(key, label, span, input);
        if let Some(part) = self.parts.last_mut() {
            part.show_chosen();
        }
    }

    pub fn color(
        &mut self,
        key: Key,
        label: &str,
        span: u8,
        none: &'static str,
        value: Option<ColorValue>,
    ) {
        self.add(key, label, span, Input::Color { value, none });
    }

    pub fn button(&mut self, key: Key, label: &str, span: u8) {
        self.add(key, label, span, Input::Button);
    }

    // ------------------------------------------------------------------------------ what is in it

    pub fn part(&self, key: Key) -> Option<&Part> {
        self.parts.iter().find(|p| p.key == key)
    }

    pub fn part_mut(&mut self, key: Key) -> Option<&mut Part> {
        self.parts.iter_mut().find(|p| p.key == key)
    }

    pub fn was_changed(&self, key: Key) -> bool {
        self.part(key).is_some_and(|p| p.changed)
    }

    /// Whether anything whose name starts like this was changed.
    pub fn any_changed(&self, keys: &[Key]) -> bool {
        keys.iter().any(|k| self.was_changed(k))
    }

    pub fn text_of(&self, key: Key) -> &str {
        match self.part(key).map(|p| &p.input) {
            Some(Input::Text(field) | Input::Lines(field, _) | Input::Number { field, .. }) => {
                field.text()
            }
            _ => "",
        }
    }

    /// The number in a field, within its limits.
    pub fn number_of(&self, key: Key) -> Option<f64> {
        match &self.part(key)?.input {
            Input::Number {
                field, unit, range, ..
            } => unit.read(field.text()).map(|v| v.clamp(range.0, range.1)),
            _ => None,
        }
    }

    pub fn is_on(&self, key: Key) -> bool {
        matches!(
            self.part(key).map(|p| &p.input),
            Some(Input::Check(Some(true)))
        )
    }

    pub fn chosen(&self, key: Key) -> Option<usize> {
        self.part(key)?.chosen()
    }

    pub fn chosen_text(&self, key: Key) -> Option<&str> {
        match &self.part(key)?.input {
            Input::Pick {
                options, chosen, ..
            }
            | Input::List {
                options, chosen, ..
            } => options.get((*chosen)?).map(String::as_str),
            _ => None,
        }
    }

    pub fn color_of(&self, key: Key) -> Option<ColorValue> {
        match &self.part(key)?.input {
            Input::Color { value, .. } => value.clone(),
            _ => None,
        }
    }

    // ------------------------------------------------------------------------------- changing it

    pub fn set_text(&mut self, key: Key, text: impl Into<String>) {
        if let Some(part) = self.part_mut(key)
            && let Input::Text(field) | Input::Lines(field, _) | Input::Number { field, .. } =
                &mut part.input
        {
            *field = if field.has_lines() {
                TextField::with_lines(text)
            } else {
                TextField::new(text)
            };
            part.changed = true;
        }
    }

    pub fn set_number(&mut self, key: Key, value: f64) {
        if let Some(Input::Number { unit, .. }) = self.part(key).map(|p| &p.input) {
            self.set_text(key, unit.show(value));
        }
    }

    pub fn set_check(&mut self, key: Key, on: bool) {
        if let Some(part) = self.part_mut(key) {
            part.input = Input::Check(Some(on));
            part.changed = true;
        }
    }

    pub fn set_options(&mut self, key: Key, list: Vec<String>, at: Option<usize>) {
        if let Some(part) = self.part_mut(key)
            && let Input::Pick {
                options, chosen, ..
            }
            | Input::List {
                options, chosen, ..
            } = &mut part.input
        {
            *options = list;
            *chosen = at.filter(|n| *n < options.len());
            part.show_chosen();
        }
    }

    pub fn choose(&mut self, key: Key, at: usize) {
        if let Some(part) = self.part_mut(key)
            && let Input::Pick {
                options, chosen, ..
            }
            | Input::List {
                options, chosen, ..
            } = &mut part.input
            && at < options.len()
        {
            *chosen = Some(at);
            part.changed = true;
            part.show_chosen();
        }
    }

    pub fn set_color(&mut self, key: Key, to: Option<ColorValue>) {
        if let Some(part) = self.part_mut(key)
            && let Input::Color { value, .. } = &mut part.input
        {
            *value = to;
            part.changed = true;
        }
    }

    pub fn enable(&mut self, key: Key, on: bool) {
        for part in self.parts.iter_mut().filter(|p| p.key == key) {
            part.enabled = on;
        }
    }

    pub(crate) fn field(&mut self, key: Key) -> Option<&mut TextField> {
        match &mut self.part_mut(key)?.input {
            Input::Text(field) | Input::Lines(field, _) | Input::Number { field, .. } => {
                Some(field)
            }
            Input::Grid(grid) if grid.editable => Some(&mut grid.field),
            _ => None,
        }
    }

    pub fn grid_of(&self, key: Key) -> Option<&Grid> {
        match &self.part(key)?.input {
            Input::Grid(grid) => Some(grid),
            _ => None,
        }
    }

    pub fn grid_mut(&mut self, key: Key) -> Option<&mut Grid> {
        match &mut self.part_mut(key)?.input {
            Input::Grid(grid) => Some(grid),
            _ => None,
        }
    }

    pub(crate) fn active_field(&mut self) -> Option<(FieldId, &mut TextField)> {
        let key = self.focus?;
        self.field(key).map(|f| (FieldId::Form(key), f))
    }

    /// Changes what the numbers of a field mean.
    pub fn set_unit(&mut self, key: Key, to: Unit, by: f64, limits: (f64, f64)) {
        if let Some(Input::Number {
            unit, step, range, ..
        }) = self.part_mut(key).map(|p| &mut p.input)
        {
            (*unit, *step, *range) = (to, by, limits);
        }
    }

    fn step(&mut self, key: Key, steps: i32) {
        let at = self.number_of(key);
        if let Some(Input::Number { step, range, .. }) = self.part(key).map(|p| &p.input) {
            let next = at.map_or(range.0.max(0.0), |v| {
                // Lands on whole steps, as in Word.
                let whole = v / step;
                let moved = if steps > 0 {
                    (whole + 1e-6).floor() + f64::from(steps)
                } else {
                    (whole - 1e-6).ceil() + f64::from(steps)
                };
                moved * step
            });
            let next = next.clamp(range.0, range.1);
            self.set_number(key, next);
        }
    }

    /// The first field that cannot be read.
    pub(crate) fn wrong_number(&self) -> Option<&Part> {
        self.parts.iter().find(|p| {
            p.changed
                && p.enabled
                && matches!(&p.input, Input::Number { field, unit, .. }
                    if !field.text().trim().is_empty() && unit.read(field.text()).is_none())
        })
    }

    fn move_focus(&mut self, back: bool) {
        let keys: Vec<Key> = self
            .parts
            .iter()
            .filter(|p| p.tab == self.tab && p.is_focusable())
            .map(|p| p.key)
            .collect();
        if keys.is_empty() {
            return;
        }
        let at = self.focus.and_then(|f| keys.iter().position(|k| *k == f));
        let next = match at {
            Some(at) if back => (at + keys.len() - 1) % keys.len(),
            Some(at) => (at + 1) % keys.len(),
            None if back => keys.len() - 1,
            None => 0,
        };
        self.focus_on(keys[next]);
    }

    pub fn focus_on(&mut self, key: Key) {
        self.focus = Some(key);
        self.open = None;
        if let Some(field) = self.field(key) {
            field.select_all();
        }
    }

    // ------------------------------------------------------------------------------------ places

    /// Places of the fields of the open tab, from the top left corner of the content.
    fn places(&self) -> (Vec<(usize, UiRect)>, f32) {
        self.places_on(self.tab)
    }

    fn places_on(&self, tab: usize) -> (Vec<(usize, UiRect)>, f32) {
        let room = self.width - 36.0;
        let column = (room + GAP) / 12.0;
        let (mut x, mut y, mut high) = (0_u8, 0.0, 0.0_f32);
        let mut out: Vec<(usize, UiRect)> = Vec::new();
        let mut line = 0;
        // Buttons stand beside fields, not beside the labels above those.
        let align = |line: &mut [(usize, UiRect)], high: f32| {
            for (n, r) in line {
                if matches!(self.parts[*n].input, Input::Button) && high == ROW + 17.0 {
                    r.y += high - r.h;
                }
            }
        };
        for (n, part) in self.parts.iter().enumerate() {
            if part.tab != tab {
                continue;
            }
            if x + part.span > 12 {
                align(&mut out[line..], high);
                line = out.len();
                y += high + GAP;
                (x, high) = (0, 0.0);
            }
            let w = column * f32::from(part.span) - GAP;
            let place = UiRect::new(column * f32::from(x), y, w, part.height(w));
            out.push((n, place));
            x += part.span;
            high = high.max(part.height(w));
        }
        align(&mut out[line..], high);
        (out, y + high)
    }

    /// Where a field of the open tab is in the window.
    pub(crate) fn place_on_screen(&self, key: Key, view: (f32, f32)) -> Option<UiRect> {
        let (_, inside, last) = self.frame(view);
        let places = self.places().0;
        let (_, r) = places
            .into_iter()
            .find(|(n, _)| self.parts[*n].key == key)?;
        let y = inside.y + r.y - self.scroll.min(last);
        Some(UiRect::new(inside.x + r.x, y, r.w, r.h))
    }

    /// How wide a preview that spans some of the twelve columns is.
    pub(crate) fn preview_width(&self, span: u8) -> f32 {
        (self.width - 36.0 + GAP) / 12.0 * f32::from(span) - GAP
    }

    /// The window, the part of it with the fields, and how far that can scroll.
    fn frame(&self, view: (f32, f32)) -> (UiRect, UiRect, f32) {
        // All tabs are as high as the highest one.
        let mut content = 0.0_f32;
        for tab in 0..self.tabs.len().max(1) {
            content = content.max(self.places_on(tab).1);
        }
        let head = TOP + if self.tabs.is_empty() { 0.0 } else { TABS };
        let error = if self.error.is_some() { 20.0 } else { 0.0 };
        let shown = content.min((view.1 - 40.0 - head - BOTTOM - error).max(80.0));
        let h = head + shown + 14.0 + error + BOTTOM;
        let x = ((view.0 - self.width) * 0.5).max(4.0).round();
        let y = ((view.1 - h) * 0.5).max(4.0).round();
        let own = self.places().1;
        (
            UiRect::new(x, y, self.width, h),
            UiRect::new(x + 18.0, y + head, self.width - 36.0, shown + 6.0),
            (own - shown).max(0.0),
        )
    }

    pub(crate) fn wheel(&mut self, view: (f32, f32), at: (f32, f32), steps: i32) {
        if let Some(key) = self.open {
            if let Some(part) = self.part_mut(key) {
                part.scroll_to(part.start().saturating_add_signed(steps as isize));
            }
            return;
        }
        let (_, inside, last) = self.frame(view);
        let scroll = self.scroll.min(last);
        let (x, y) = (at.0 - inside.x, at.1 - inside.y + scroll);
        let over = self.places().0.into_iter().find(|(n, r)| {
            let part = &self.parts[*n];
            let scrolls = match &part.input {
                Input::Grid(grid) => grid.scrolls(),
                _ => part.list().is_some_and(|l| l.last_start() > 0),
            };
            r.contains(x, y) && scrolls
        });
        match over {
            Some((n, _)) if matches!(self.parts[n].input, Input::Grid(_)) => {
                if let Input::Grid(grid) = &mut self.parts[n].input {
                    grid.scroll(steps);
                }
            }
            Some((n, _)) if matches!(self.parts[n].input, Input::List { .. }) => {
                let part = &mut self.parts[n];
                part.scroll_to(part.start().saturating_add_signed(steps as isize));
            }
            _ => self.scroll = (scroll + steps as f32 * 12.0).clamp(0.0, last),
        }
    }

    /// Moves the content so that the field with the focus shows.
    fn show_focus(&mut self, view: (f32, f32)) {
        let (_, inside, last) = self.frame(view);
        let places = self.places().0;
        let place = places
            .iter()
            .find(|(n, _)| Some(self.parts[*n].key) == self.focus);
        if let Some((_, r)) = place {
            self.scroll = self
                .scroll
                .min(r.y)
                .max(r.y + r.h - inside.h + 8.0)
                .clamp(0.0, last);
        }
    }
}

// ---------------------------------------------------------------------------------------- drawing

pub(crate) fn act(action: FormAction) -> WidgetAction {
    WidgetAction::Form(Box::new(action))
}

/// The rows of the colour menu: theme colours with lighter and darker ones, then standard ones.
pub(crate) fn color_rows(recent: &[Color]) -> Vec<Vec<ColorValue>> {
    let theme = crate::colors::theme_colors();
    let mut rows: Vec<Vec<ColorValue>> = theme
        .chunks(10)
        .map(|row| row.iter().map(|c| c.1.clone()).collect())
        .collect();
    let standard = crate::colors::STANDARD.map(|c| ColorValue::Rgb(c.1));
    rows.push(standard.to_vec());
    if !recent.is_empty() {
        rows.push(recent.iter().map(|c| ColorValue::Rgb(*c)).collect());
    }
    rows
}

const SWATCH: f32 = 22.0;

fn shown_color(value: Option<&ColorValue>, theme: &Theme) -> Option<Color> {
    match value {
        None | Some(ColorValue::Auto) => None,
        Some(value) => Some(value.resolve(theme, Color::BLACK)),
    }
}

impl Form {
    pub(crate) fn draw(&self, p: &mut Paint<'_>, ctrl: &AppController, view: UiRect) {
        let pal = p.pal;
        let (window, inside, last) = self.frame((view.w, view.h));
        p.dim(view);
        p.window(window, &self.title, act(FormAction::Cancel));
        let mut x = window.x + 18.0;
        for (n, name) in self.tabs.iter().enumerate() {
            let w = p.width(name, TEXT, n == self.tab) + 22.0;
            let r = UiRect::new(x, window.y + 42.0, w, 26.0);
            if n == self.tab {
                p.fill(
                    UiRect::new(r.x + 6.0, r.y + 23.0, w - 12.0, 2.5),
                    1.0,
                    pal.accent,
                );
            } else if p.over(r) {
                p.fill(r, 4.0, pal.hover_bg);
            }
            let color = if n == self.tab { pal.accent } else { pal.text };
            p.write((r.x + 11.0, r.y + 17.0), TEXT, n == self.tab, color, name);
            p.hit(r, act(FormAction::Tab(n)), "");
            x += w;
        }
        let scroll = self.scroll.min(last);
        p.cmds.push(UiDrawCmd::PushClip {
            x: inside.x - 4.0,
            y: inside.y - 4.0,
            w: inside.w + 8.0,
            h: inside.h + 4.0,
        });
        let first_hit = p.hits.len();
        let mut opened = None;
        for (n, place) in self.places().0 {
            let part = &self.parts[n];
            let r = UiRect::new(
                inside.x + place.x,
                inside.y + place.y - scroll,
                place.w,
                place.h,
            );
            if r.y + r.h < inside.y - 40.0 || r.y > inside.y + inside.h {
                continue;
            }
            let own = self.draw_part(p, ctrl, part, r);
            if self.open == Some(part.key) && !part.key.is_empty() {
                opened = Some((part, own));
            }
        }
        // What is scrolled out of sight cannot be clicked.
        for hit in &mut p.hits[first_hit..] {
            let (top, bottom) = (inside.y - 4.0, inside.y + inside.h);
            let end = (hit.rect.y + hit.rect.h).min(bottom);
            hit.rect.y = hit.rect.y.max(top);
            hit.rect.h = (end - hit.rect.y).max(0.0);
        }
        p.cmds.push(UiDrawCmd::PopClip);
        if last > 0.0 {
            let track = UiRect::new(window.x + window.w - 9.0, inside.y, 4.0, inside.h);
            let list = PopupList {
                total: (last + inside.h) as usize,
                shown: inside.h as usize,
            };
            draw_scroll_mark(p.cmds, track, list, scroll as usize, pal);
        }
        if let Some(error) = &self.error {
            let at = (inside.x, window.y + window.h - BOTTOM + 2.0);
            let red = Color::rgb(0xC4, 0x2B, 0x1C);
            let text = p.fitted(error, inside.w, TEXT, false);
            p.write(at, TEXT, false, red, &text);
        }
        let y = window.y + window.h - 44.0;
        let right = window.x + window.w - 18.0;
        let cancel = UiRect::new(right - 88.0, y, 88.0, 28.0);
        let ok_w = (p.width(self.ok, TEXT, true) + 32.0).max(88.0);
        let ok = UiRect::new(cancel.x - ok_w - 10.0, y, ok_w, 28.0);
        p.button(ok, self.ok, true, Some(act(FormAction::Ok)));
        p.button(cancel, "Cancel", false, Some(act(FormAction::Cancel)));
        if let Some((part, anchor)) = opened {
            Self::draw_open(p, ctrl, part, anchor, view);
        }
    }

    /// Draws a field and returns the place of its box.
    fn draw_part(&self, p: &mut Paint<'_>, ctrl: &AppController, part: &Part, r: UiRect) -> UiRect {
        let pal = p.pal;
        let focused = self.focus == Some(part.key) && !part.key.is_empty();
        let text = if part.enabled {
            pal.text
        } else {
            pal.text_muted
        };
        let mut own = r;
        if part.has_label_above() {
            let label = p.fitted(&part.label, r.w, 11.5, false);
            p.write((r.x, r.y + 11.0), 11.5, false, text, &label);
            own = UiRect::new(r.x, r.y + 17.0, r.w, r.h - 17.0);
        }
        let click = |action| part.enabled.then(|| act(action));
        match &part.input {
            Input::Title => {
                p.write((r.x, r.y + 14.0), TEXT, true, pal.text_muted, &part.label);
                let w = p.width(&part.label, TEXT, true);
                let y = r.y + 10.0;
                p.line((r.x + w + 8.0, y), (r.x + r.w, y), 1.0, pal.divider);
            }
            Input::Note => {
                p.write_lines((r.x, r.y + 12.0), r.w, pal.text_muted, &part.label);
            }
            Input::Text(field) if part.secret => {
                let dots = |to: usize| "\u{2022}".repeat(field.text()[..to].chars().count());
                let mut shown = TextField::new(dots(field.text().len()));
                let marked = field.selection();
                shown.select(dots(marked.start).len()..dots(marked.end).len());
                shown.place_cursor(dots(field.cursor()).len(), !marked.is_empty());
                p.field(own, FieldId::Form(part.key), &shown, focused);
            }
            Input::Text(field) => p.field(own, FieldId::Form(part.key), field, focused),
            Input::Lines(field, _) => {
                draw_lines(p, part.key, own, field, focused, part.enabled);
            }
            Input::Grid(grid) => grid.draw(p, part.key, own, focused),
            Input::Number { field, .. } => {
                let edit = UiRect::new(own.x, own.y, own.w - 20.0, own.h);
                p.field(edit, FieldId::Form(part.key), field, focused);
                for (n, steps) in [1, -1].into_iter().enumerate() {
                    let half = own.h * 0.5;
                    let b = UiRect::new(own.x + own.w - 18.0, own.y + half * n as f32, 18.0, half);
                    if p.over(b) && part.enabled {
                        p.fill(b, 2.0, pal.hover_bg);
                    }
                    let middle = (b.x + 9.0, b.y + half * 0.5);
                    p.arrow(middle, (0.0, -(steps as f32)), 3.5, pal.text_muted);
                    if let Some(action) = click(FormAction::Step(part.key, steps)) {
                        p.hit(b, action, "");
                    }
                }
            }
            Input::Check(on) => {
                let action = click(FormAction::Toggle(part.key));
                let label = p.fitted(&part.label, r.w - 26.0, TEXT, false);
                p.check_box((r.x, r.y + 2.0), &label, *on == Some(true), action);
                if on.is_none() {
                    // Part of the selection has it.
                    p.fill(
                        UiRect::new(r.x + 4.0, r.y + 6.0, 8.0, 8.0),
                        1.0,
                        pal.text_muted,
                    );
                }
                if focused {
                    let ring = UiRect::new(r.x - 2.0, r.y, 20.0, 20.0);
                    p.outline(ring, 4.0, 1.5, pal.accent);
                }
            }
            Input::Pick { .. } => {
                let label = self.chosen_text(part.key).unwrap_or_default();
                p.drop_down(own, label, focused, act(FormAction::Open(part.key)));
            }
            Input::Color { value, none } => {
                let color = shown_color(value.as_ref(), &ctrl.doc.theme);
                let label = if color.is_some() { "" } else { *none };
                p.drop_down(own, label, focused, act(FormAction::Open(part.key)));
                if let Some(color) = color {
                    let r = UiRect::new(own.x + 6.0, own.y + 5.0, own.w - 36.0, own.h - 10.0);
                    p.fill(r, 2.0, color);
                    p.outline(r, 2.0, 1.0, pal.border);
                }
            }
            Input::List {
                options, chosen, ..
            } => {
                p.fill(own, 4.0, pal.input_bg);
                let edge = if focused { pal.accent } else { pal.border };
                p.outline(own, 4.0, 1.0, edge);
                let list = part.list().unwrap_or(PopupList { total: 0, shown: 1 });
                let start = part.start();
                for (n, option) in options.iter().enumerate().skip(start).take(list.shown) {
                    let y = own.y + 3.0 + LIST_ROW * (n - start) as f32;
                    let row = UiRect::new(own.x + 3.0, y, own.w - 10.0, LIST_ROW);
                    if *chosen == Some(n) {
                        p.fill(row, 3.0, pal.active_bg);
                    } else if p.over(row) {
                        p.fill(row, 3.0, pal.hover_bg);
                    }
                    let label = UiRect::new(row.x + 6.0, row.y, row.w - 12.0, row.h);
                    p.write_in(label, *chosen == Some(n), pal.text, option);
                    p.hit(row, act(FormAction::Choose(part.key, n)), "");
                }
                let track = UiRect::new(own.x + own.w - 6.0, own.y + 3.0, 3.0, own.h - 6.0);
                draw_scroll_mark(p.cmds, track, list, start, pal);
            }
            Input::Button => {
                p.button(own, &part.label, false, click(FormAction::Press(part.key)));
                if focused {
                    p.outline(own, 4.0, 1.5, pal.accent);
                }
            }
            Input::Well(well) => well.draw(p, own),
            Input::Preview(_) => {
                p.fill(own, 4.0, Color::WHITE);
                p.outline(own, 4.0, 1.0, pal.border);
                p.cmds.push(UiDrawCmd::PushClip {
                    x: own.x + 1.0,
                    y: own.y + 1.0,
                    w: own.w - 2.0,
                    h: own.h - 2.0,
                });
                if let Some(sample) = &self.picture {
                    p.cmds.push(UiDrawCmd::Drawing {
                        x: own.x,
                        y: own.y,
                        dpi: sample.dpi,
                        commands: sample.commands.clone(),
                    });
                } else {
                    ctrl.draw_form_picture(p, self, part.key, own);
                }
                p.cmds.push(UiDrawCmd::PopClip);
            }
        }
        own
    }

    fn draw_open(
        p: &mut Paint<'_>,
        ctrl: &AppController,
        part: &Part,
        anchor: UiRect,
        view: UiRect,
    ) {
        let close = act(FormAction::Open(part.key));
        match &part.input {
            Input::Pick {
                options, chosen, ..
            } => {
                let start = part.start();
                let choices = options.iter().enumerate().skip(start).take(PICK_ROWS);
                let choices = choices.map(|(n, label)| Choice {
                    label: label.clone(),
                    chosen: *chosen == Some(n),
                    action: act(FormAction::Choose(part.key, n)),
                });
                let shell = p.open_list(view, anchor, close, choices.collect());
                let track = UiRect::new(shell.x + shell.w - 6.0, shell.y + 4.0, 3.0, shell.h - 8.0);
                if let Some(list) = part.list() {
                    draw_scroll_mark(p.cmds, track, list, start, p.pal);
                }
            }
            Input::Color { value, none } => {
                p.hit(view, close, "");
                let rows = color_rows(&ctrl.settings.colors.recent);
                let h = SWATCH * rows.len() as f32 + 46.0 + 10.0 + 28.0;
                let w = SWATCH * 10.0 + 16.0;
                let below = anchor.y + anchor.h + 2.0;
                let y = if below + h > view.h - 4.0 {
                    (anchor.y - h - 2.0).max(4.0)
                } else {
                    below
                };
                let shell = UiRect::new(anchor.x.min(view.w - w - 4.0), y, w, h);
                p.fill(shell, 4.0, p.pal.ribbon_card_bg);
                p.outline(shell, 4.0, 1.0, p.pal.border);
                p.hit(shell, WidgetAction::Noop, "");
                let first = UiRect::new(shell.x + 8.0, shell.y + 6.0, w - 16.0, 24.0);
                if p.over(first) {
                    p.fill(first, 3.0, p.pal.hover_bg);
                }
                let label = UiRect::new(first.x + 6.0, first.y, first.w - 12.0, first.h);
                p.write_in(label, value.is_none(), p.pal.text, none);
                p.hit(first, act(FormAction::Color(part.key, None)), "");
                for (n, row) in rows.into_iter().enumerate() {
                    // A little room before the standard and the last colours.
                    let gap = 5.0 * n.saturating_sub(5) as f32;
                    let y = shell.y + 34.0 + SWATCH * n as f32 + gap;
                    for (c, color) in row.into_iter().enumerate() {
                        let x = shell.x + 8.0 + SWATCH * c as f32;
                        let r = UiRect::new(x + 2.0, y + 2.0, SWATCH - 4.0, SWATCH - 4.0);
                        p.fill(r, 2.0, color.resolve(&ctrl.doc.theme, Color::BLACK));
                        let chosen = value.as_ref() == Some(&color);
                        let (wide, edge) = if chosen || p.over(r) {
                            (2.0, p.pal.accent)
                        } else {
                            (1.0, p.pal.border)
                        };
                        p.outline(r, 2.0, wide, edge);
                        p.hit(r, act(FormAction::Color(part.key, Some(color))), "");
                    }
                }
                let last = UiRect::new(first.x, shell.y + h - 30.0, first.w, first.h);
                if p.over(last) {
                    p.fill(last, 3.0, p.pal.hover_bg);
                }
                let label = UiRect::new(last.x + 6.0, last.y, last.w - 12.0, last.h);
                p.write_in(label, false, p.pal.text, "More Colors...");
                p.hit(last, act(FormAction::MoreColors(part.key)), "");
            }
            _ => {}
        }
    }
}

// --------------------------------------------------------------------------------------- using it

impl AppController {
    fn form_view(&self) -> (f32, f32) {
        (self.viewport_width as f32, self.viewport_height as f32)
    }

    /// Opens a dialog. One that is open already waits below it.
    pub fn show_form(&mut self, form: Form) {
        let mut below = std::mem::take(&mut self.forms_below);
        below.extend(self.form.take());
        self.close_popups();
        (self.form, self.forms_below) = (Some(form), below);
        self.refresh_form();
        if let Some(form) = &mut self.form
            && form.focus.is_none()
        {
            form.move_focus(false);
        }
    }

    pub(crate) fn form_action(&mut self, action: FormAction) {
        if self.click_in_sheet(&action) {
            return;
        }
        let Some(form) = &mut self.form else {
            return;
        };
        match action {
            FormAction::Row(key, _) => form.focus = Some(key),
            FormAction::Tab(tab) => {
                form.tab = tab.min(form.tabs.len().saturating_sub(1));
                form.scroll = 0.0;
                (form.open, form.focus) = (None, None);
                form.move_focus(false);
            }
            FormAction::Toggle(key) => {
                (form.focus, form.open) = (Some(key), None);
                let on = form.is_on(key);
                form.set_check(key, !on);
                self.form_changed(key);
            }
            FormAction::Open(key) => {
                form.focus = Some(key);
                form.open = if form.open == Some(key) {
                    None
                } else {
                    Some(key)
                };
                if let Some(part) = form.part_mut(key) {
                    part.show_chosen();
                }
            }
            FormAction::Choose(key, at) => {
                (form.focus, form.open) = (Some(key), None);
                form.choose(key, at);
                self.form_changed(key);
                let is_list = |f: &Form| {
                    let part = f.part(key);
                    matches!(part.map(|p| &p.input), Some(Input::List { .. }))
                };
                if self.clicks == 2 && self.form.as_ref().is_some_and(is_list) {
                    self.form_double_click(key);
                }
            }
            FormAction::Color(key, color) => {
                (form.focus, form.open) = (Some(key), None);
                form.set_color(key, color);
                self.form_changed(key);
            }
            FormAction::MoreColors(key) => {
                (form.focus, form.open) = (Some(key), None);
                self.open_form(FormKind::Colors(crate::colors::ColorFor::Field(key)));
            }
            FormAction::Paint(color) => self.paint_form(color),
            FormAction::Spectrum { light } => self.start_spectrum(light),
            FormAction::Step(key, steps) => {
                form.focus_on(key);
                form.step(key, steps);
                self.form_changed(key);
            }
            FormAction::Press(key) => {
                (form.focus, form.open) = (Some(key), None);
                self.press_form_button(key);
            }
            FormAction::Cell(key, row, col) => {
                (form.focus, form.open) = (Some(key), None);
                if let Some(grid) = form.grid_mut(key) {
                    grid.go_to(row, col);
                }
                if self.clicks == 2 {
                    self.form_double_click(key);
                }
            }
            FormAction::Tick(key, row) => {
                form.focus = Some(key);
                if let Some(ticks) = form.grid_mut(key).and_then(|g| g.ticks.as_mut()) {
                    let all = ticks.iter().all(|t| *t);
                    for (n, tick) in ticks.iter_mut().enumerate() {
                        match row {
                            None => *tick = !all,
                            Some(row) if row == n => *tick = !*tick,
                            Some(_) => {}
                        }
                    }
                }
                self.form_typed(key);
            }
            FormAction::Head(key, column) => {
                form.focus = Some(key);
                self.form_head_clicked(key, column);
            }
            FormAction::Across(key, steps) => {
                if let Some(grid) = form.grid_mut(key) {
                    grid.scroll_across(steps);
                }
            }
            FormAction::Ok => self.submit_form(),
            FormAction::Cancel => self.close_form(),
        }
    }

    /// Goes back to the dialog below or to the document.
    pub fn close_form(&mut self) {
        self.form = self.forms_below.pop();
        self.sync_form_below();
        self.refresh_form();
    }

    pub(crate) fn submit_form(&mut self) {
        let Some(mut form) = self.form.take() else {
            return;
        };
        let wrong = form.wrong_number().map(|p| (p.key, p.tab, p.label.clone()));
        let result = match wrong {
            Some((key, tab, label)) => {
                form.tab = tab;
                form.focus_on(key);
                let label = label.trim_end_matches(':').to_string();
                Err(format!("{label}: this is not a number Kata can use"))
            }
            None => self.apply_form(&mut form),
        };
        match result {
            Err(message) => {
                form.error = Some(message).filter(|m| !m.is_empty());
                self.form = Some(form);
            }
            // What it did may have opened another one.
            Ok(()) if self.form.is_none() => {
                self.close_form();
                if let FormKind::Colors(crate::colors::ColorFor::Field(key)) = form.kind {
                    self.form_changed(key);
                }
            }
            Ok(()) => {}
        }
    }

    /// Handles a key while a form is open.
    pub(crate) fn press_in_form(&mut self, key: UiKey, mods: Modifiers) {
        if self.catch_shortcut(key, mods) {
            return;
        }
        if self.key_in_outline(key, mods) || self.key_in_formula(key, mods) {
            return;
        }
        let view = self.form_view();
        let Some(form) = &mut self.form else {
            return;
        };
        let focus = form.focus.unwrap_or_default();
        let input = form.part(focus).map(|p| p.input.clone());
        if let Some(grid) = form.grid_mut(focus) {
            match grid.press(key, mods) {
                Pressed::Moved => {
                    self.sheet_cell_changed();
                    return;
                }
                Pressed::Typed => {
                    self.form_typed(focus);
                    return;
                }
                Pressed::Leaves | Pressed::Ignored => {}
            }
        }
        match key {
            UiKey::Escape | UiKey::Enter if form.open.is_some() => form.open = None,
            UiKey::Escape => self.close_form(),
            UiKey::Enter if matches!(input, Some(Input::Button)) => {
                self.form_action(FormAction::Press(focus));
            }
            UiKey::Enter | UiKey::Up | UiKey::Down
                if matches!(input, Some(Input::Lines(..))) && !mods.primary() =>
            {
                if let Some(field) = form.field(focus) {
                    field.press(key, mods);
                }
                if key == UiKey::Enter {
                    self.form_typed(focus);
                }
            }
            UiKey::Enter => self.submit_form(),
            UiKey::Tab if mods.primary() && !form.tabs.is_empty() => {
                let count = form.tabs.len();
                let step = if mods.shift { count - 1 } else { 1 };
                let to = (form.tab + step) % count;
                self.form_action(FormAction::Tab(to));
            }
            UiKey::Tab => {
                form.move_focus(mods.shift);
                form.show_focus(view);
            }
            UiKey::Down if mods.alt => self.form_action(FormAction::Open(focus)),
            UiKey::Up | UiKey::Down => match input {
                Some(Input::Number { .. }) => {
                    form.step(focus, if key == UiKey::Up { 1 } else { -1 });
                    self.form_changed(focus);
                }
                Some(Input::Pick { chosen, .. } | Input::List { chosen, .. }) => {
                    let next = match chosen {
                        None => 0,
                        Some(n) if key == UiKey::Up => n.saturating_sub(1),
                        Some(n) => n + 1,
                    };
                    form.choose(focus, next);
                    self.form_changed(focus);
                }
                _ => {}
            },
            UiKey::Space if matches!(input, Some(Input::Check(_))) => {
                self.form_action(FormAction::Toggle(focus));
            }
            UiKey::Space if matches!(input, Some(Input::Button)) => {
                self.form_action(FormAction::Press(focus));
            }
            _ => {
                let Some(field) = form.field(focus) else {
                    // A letter jumps to the next entry that starts with it.
                    if let UiKey::Char(letter) = key {
                        self.jump_in_form(focus, letter);
                    }
                    return;
                };
                let before = field.text().to_string();
                field.press(key, mods);
                if field.text() != before {
                    self.form_typed(focus);
                }
            }
        }
    }

    fn jump_in_form(&mut self, key: Key, letter: char) {
        let Some(form) = &mut self.form else {
            return;
        };
        let Some(
            Input::Pick {
                options, chosen, ..
            }
            | Input::List {
                options, chosen, ..
            },
        ) = form.part(key).map(|p| &p.input)
        else {
            return;
        };
        let starts = |n: &usize| {
            let first = options[*n].chars().next();
            first.is_some_and(|c| c.to_lowercase().eq(letter.to_lowercase()))
        };
        let from = chosen.map_or(0, |n| n + 1);
        if let Some(n) = (from..options.len()).chain(0..from).find(starts) {
            form.choose(key, n);
            self.form_changed(key);
        }
    }

    /// After something was typed or pasted into a field.
    pub(crate) fn form_typed(&mut self, key: Key) {
        if let Some(part) = self.form.as_mut().and_then(|f| f.part_mut(key)) {
            part.changed = true;
            if let Input::Grid(grid) = &mut part.input
                && grid.editable
            {
                grid.typed();
            }
            self.form_changed(key);
        }
    }

    pub(crate) fn scroll_form(&mut self, delta: f32) {
        let steps = self.wheel_steps(delta, 16.0);
        let (view, at) = (self.form_view(), self.hover_pos);
        if let Some(form) = &mut self.form {
            form.wheel(view, at, steps);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Unit;

    #[test]
    fn every_number_can_be_read_as_it_is_shown() {
        for unit in [
            Unit::Inches,
            Unit::Points,
            Unit::Percent,
            Unit::Degrees,
            Unit::Count,
        ] {
            for value in [0.0, 20.0, -20.0, 1440.0, 5.0] {
                let read = unit.read(&unit.show(value)).expect("can be read");
                // Inches have two digits after the point.
                assert!((read - value).abs() < 7.3, "{unit:?} {value} {read}");
            }
        }
    }
}
