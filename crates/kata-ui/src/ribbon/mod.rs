//! The ribbon: groups of buttons that are described as data and drawn in one way.
//!
//! A group has large buttons, small ones in columns of three and rows of icons. Where a tab
//! needs more room than there is, large buttons get small and small ones lose their names,
//! from the last group to the first.

mod objects;
mod tabs;
mod tools;

use std::collections::BTreeSet;
use std::sync::Mutex;

use kata_layout::FontId;
use kata_primitives::Color;

use crate::button_icons::{IconColors, draw_svg_icon};
use crate::controller::{AppController, RibbonTab};
use crate::gallery::Gallery;
use crate::paint::Paint;
use crate::widgets::{ActivePopover, InlineModalKind, UiRect, WidgetAction};

const TOP: f32 = 6.0;
const TALL: f32 = 70.0;
const ROW: f32 = 23.0;
const LARGE_TEXT: f32 = 10.5;
const SMALL_TEXT: f32 = 11.0;
const ARROW: f32 = 11.0;
/// Between two groups, with the line in the middle.
const GAP: f32 = 9.0;

#[derive(Clone)]
pub(crate) struct Button {
    pub icon: &'static str,
    label: String,
    tip: &'static str,
    pub action: WidgetAction,
    on: bool,
    /// What the arrow beside or below it opens.
    more: Option<Gallery>,
    /// The colour of its bar
    color: Option<Color>,
}

pub(crate) fn button(
    icon: &'static str,
    label: impl Into<String>,
    action: WidgetAction,
    tip: &'static str,
) -> Button {
    Button {
        icon,
        label: label.into(),
        tip,
        action,
        on: false,
        more: None,
        color: None,
    }
}

/// A button that opens a menu.
pub(crate) fn menu(
    icon: &'static str,
    label: impl Into<String>,
    gallery: Gallery,
    tip: &'static str,
) -> Button {
    let action = WidgetAction::TogglePopover(ActivePopover::Gallery(gallery));
    button(icon, label, action, tip)
}

impl Button {
    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }

    pub fn more(mut self, gallery: Gallery) -> Self {
        self.more = Some(gallery);
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Whether it opens a menu, so that it has an arrow.
    fn opens(&self) -> bool {
        matches!(self.action, WidgetAction::TogglePopover(_))
    }

    /// The name and what it does, for the pointer and for screen readers.
    fn tooltip(&self) -> &'static str {
        let name = self.label.trim_end_matches('.');
        let known = self.tip.to_lowercase().starts_with(&name.to_lowercase());
        if name.is_empty() || known {
            self.tip
        } else if self.tip.is_empty() || self.tip.starts_with('(') {
            keep(format!("{name} {}", self.tip).trim_end())
        } else {
            keep(&format!("{name}: {}", self.tip))
        }
    }
}

/// Tooltips live as long as the program. There are only as many as there are buttons.
fn keep(text: &str) -> &'static str {
    static KNOWN: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let Ok(mut known) = KNOWN.lock() else {
        return "";
    };
    if let Some(&text) = known.get(text) {
        return text;
    }
    let text: &'static str = Box::leak(text.to_owned().into_boxed_str());
    known.insert(text);
    text
}

/// A box that shows a choice and opens a list.
#[derive(Clone)]
pub(crate) struct Choice {
    pub text: String,
    pub wide: f32,
    pub action: WidgetAction,
    pub tip: &'static str,
}

/// A size with arrows that change it.
#[derive(Clone)]
pub(crate) struct Amount {
    pub label: &'static str,
    pub value: String,
    pub up: WidgetAction,
    pub down: WidgetAction,
    /// Where to type it.
    pub open: WidgetAction,
}

#[derive(Clone)]
pub(crate) enum Cell {
    Icon(Button),
    Choice(Choice),
    Space,
}

pub(crate) type Draw<'a> = Box<dyn Fn(&mut Paint<'_>, UiRect) + 'a>;

pub(crate) enum Part<'a> {
    Large(Button),
    Small(Button),
    Check(&'static str, bool, WidgetAction),
    Amount(Amount),
    Choice(Choice),
    /// Two rows of icons
    Rows([Vec<Cell>; 2]),
    /// Something else, with its smallest and largest width. In between it grows by whole pieces.
    Free([f32; 3], Draw<'a>),
    /// The next small button starts a column.
    Column,
}

pub(crate) struct Group<'a> {
    title: String,
    parts: Vec<Part<'a>>,
    /// Opens the dialog of the group.
    launcher: Option<(WidgetAction, &'static str)>,
}

pub(crate) fn group(title: impl Into<String>, parts: Vec<Part<'_>>) -> Group<'_> {
    Group {
        title: title.into(),
        parts,
        launcher: None,
    }
}

impl Group<'_> {
    pub fn launcher(mut self, action: WidgetAction, tip: &'static str) -> Self {
        self.launcher = Some((action, tip));
        self
    }

    fn buttons(&self) -> impl Iterator<Item = &Button> {
        self.parts.iter().flat_map(|part| match part {
            Part::Large(b) | Part::Small(b) => vec![b],
            Part::Rows(rows) => {
                let cells = rows.iter().flatten();
                cells
                    .filter_map(|c| match c {
                        Cell::Icon(b) => Some(b),
                        _ => None,
                    })
                    .collect()
            }
            _ => Vec::new(),
        })
    }
}

/// How much room a group gets.
#[derive(Copy, Clone, Debug, PartialEq, PartialOrd)]
enum Size {
    Full,
    /// Large buttons are small ones.
    Small,
    /// Only icons
    Icons,
}

/// What stands beside each other in a group.
enum Column<'g, 'a> {
    Large(&'g Button),
    Stack(Vec<&'g Part<'a>>),
    Rows(&'g [Vec<Cell>; 2]),
    Free([f32; 3], &'g Draw<'a>),
}

/// A name in one or two lines, whichever is less wide.
fn lines(p: &Paint<'_>, button: &Button) -> (Vec<String>, f32) {
    let wide = |text: &str| p.width(text, LARGE_TEXT, false);
    let arrow = if button.opens() || button.more.is_some() {
        ARROW
    } else {
        0.0
    };
    let label = button.label.as_str();
    let mut best = (vec![label.to_string()], wide(label));
    // The arrow has a line of its own below a single one.
    for (at, _) in label.match_indices(' ') {
        let (first, second) = (&label[..at], &label[at + 1..]);
        let w = wide(first).max(wide(second) + arrow);
        if w < best.1 {
            best = (vec![first.to_string(), second.to_string()], w);
        }
    }
    best
}

fn small_width(p: &Paint<'_>, button: &Button, size: Size) -> f32 {
    let arrow = if button.opens() || button.more.is_some() {
        ARROW + 1.0
    } else {
        0.0
    };
    let name = if size == Size::Icons {
        0.0
    } else {
        p.width(&button.label, SMALL_TEXT, false) + 5.0
    };
    24.0 + name + arrow
}

fn cell_width(cell: &Cell) -> f32 {
    match cell {
        Cell::Icon(b) if b.more.is_some() => 38.0,
        Cell::Icon(b) if b.opens() => 34.0,
        Cell::Icon(_) => 26.0,
        Cell::Choice(c) => c.wide,
        Cell::Space => 6.0,
    }
}

const AMOUNT_BOX: f32 = 62.0;

impl<'a> Group<'a> {
    fn columns(&self, size: Size) -> Vec<Column<'_, 'a>> {
        let mut out: Vec<Column<'_, 'a>> = Vec::new();
        let mut open = false;
        for part in &self.parts {
            match part {
                Part::Large(button) if size == Size::Full => {
                    out.push(Column::Large(button));
                    open = false;
                }
                Part::Rows(rows) => {
                    out.push(Column::Rows(rows));
                    open = false;
                }
                Part::Free(sizes, draw) => {
                    out.push(Column::Free(*sizes, draw));
                    open = false;
                }
                // Narrow groups fill every column.
                Part::Column => open = open && size != Size::Full,
                _ => match out.last_mut() {
                    Some(Column::Stack(stack)) if open && stack.len() < 3 => stack.push(part),
                    _ => {
                        out.push(Column::Stack(vec![part]));
                        open = true;
                    }
                },
            }
        }
        out
    }

    fn column_width(p: &Paint<'_>, column: &Column<'_, '_>, size: Size) -> f32 {
        match column {
            Column::Large(button) => (lines(p, button).1 + 8.0).max(44.0),
            Column::Stack(parts) => {
                let wide = parts.iter().map(|part| match part {
                    Part::Large(b) | Part::Small(b) => small_width(p, b, size),
                    Part::Check(label, ..) => p.width(label, SMALL_TEXT, false) + 30.0,
                    Part::Amount(a) => p.width(a.label, SMALL_TEXT, false) + AMOUNT_BOX + 10.0,
                    Part::Choice(c) => c.wide,
                    _ => 0.0,
                });
                wide.fold(0.0, f32::max)
            }
            Column::Rows(rows) => cells_width(rows),
            Column::Free([least, ..], _) => *least,
        }
    }

    fn width(&self, p: &Paint<'_>, size: Size) -> f32 {
        let columns = self.columns(size);
        let wide = columns.iter().map(|c| Self::column_width(p, c, size) + 2.0);
        let launcher = if self.launcher.is_some() { 32.0 } else { 0.0 };
        let title = p.width(&self.title, 10.0, false) + launcher;
        wide.sum::<f32>().max(title)
    }

    /// How much wider it gets where there is room for so much more.
    fn growth(&self, room: f32) -> f32 {
        let free = self.parts.iter().map(|part| match part {
            Part::Free([least, most, piece], _) if *piece > 0.0 => {
                (room.min(most - least) / piece).floor() * piece
            }
            _ => 0.0,
        });
        free.fold(0.0, f32::max)
    }
}

struct Pen<'p, 'a> {
    p: &'p mut Paint<'a>,
    popover: Option<ActivePopover>,
}

impl Pen<'_, '_> {
    fn icon(&mut self, button: &Button, center: (f32, f32), size: f32) {
        let colors = IconColors {
            text: self.p.pal.text,
            accent: self.p.pal.accent,
            own: button.color,
        };
        draw_svg_icon(self.p.cmds, button.icon, center, size, colors);
    }

    fn arrow(&mut self, center: (f32, f32)) {
        let color = self.p.pal.text_muted;
        self.p.arrow(center, (0.0, 1.0), 3.0, color);
    }

    /// The background of a button and of its arrow, if that is a button of its own.
    fn back(&mut self, button: &Button, main: UiRect, more: Option<UiRect>) {
        let open = |g| self.popover == Some(ActivePopover::Gallery(g));
        let opened = match &button.action {
            WidgetAction::TogglePopover(popover) => self.popover == Some(*popover),
            _ => button.more.is_some_and(open),
        };
        let (on, pal) = (button.on || opened, self.p.pal);
        let whole = more.map_or(main, |m| {
            let (right, end) = (m.x + m.w, m.y + m.h);
            UiRect::new(main.x, main.y, right - main.x, end - main.y)
        });
        if on {
            self.p.fill(whole, 4.0, pal.active_bg);
        }
        for r in [Some(main), more].into_iter().flatten() {
            if self.p.over(r) && !on {
                self.p.fill(r, 4.0, pal.hover_bg);
            }
        }
        let touched = more.is_some() && self.p.over(whole);
        if on || touched {
            let edge = if on { pal.active_border } else { pal.border };
            self.p.outline(whole, 4.0, 1.0, edge);
        }
        self.p.hit(main, button.action.clone(), button.tooltip());
        if let (Some(r), Some(gallery)) = (more, button.more) {
            let action = WidgetAction::TogglePopover(ActivePopover::Gallery(gallery));
            let tip = keep(&format!("{}: more choices", button.label));
            self.p.hit(r, action, tip);
        }
    }

    fn large(&mut self, button: &Button, r: UiRect) {
        let split = 36.0;
        let more = button
            .more
            .map(|_| UiRect::new(r.x, r.y + split, r.w, r.h - split));
        let main = if more.is_some() {
            UiRect::new(r.x, r.y, r.w, split)
        } else {
            r
        };
        self.back(button, main, more);
        let middle = r.x + r.w * 0.5;
        self.icon(button, (middle, r.y + 19.0), 26.0);
        let (text, _) = lines(self.p, button);
        let arrow = button.opens() || button.more.is_some();
        let color = self.p.pal.text;
        for (n, line) in text.iter().enumerate() {
            let last = n == 1 && arrow;
            let w = self.p.width(line, LARGE_TEXT, false);
            let whole = w + if last { ARROW } else { 0.0 };
            let x = middle - whole / 2.0;
            let y = r.y + 48.0 + 13.0 * n as f32;
            self.p.write((x, y), LARGE_TEXT, false, color, line);
            if last {
                self.arrow((x + w + 6.0, y - 3.5));
            }
        }
        if arrow && text.len() == 1 {
            self.arrow((middle, r.y + 58.0));
        }
    }

    fn small(&mut self, button: &Button, r: UiRect, named: bool) {
        let more = button.more.map(|_| {
            let w = ARROW + 3.0;
            UiRect::new(r.x + r.w - w, r.y, w, r.h)
        });
        let main = UiRect::new(r.x, r.y, r.w - more.map_or(0.0, |m| m.w), r.h);
        self.back(button, main, more);
        self.icon(button, (r.x + 12.0, r.y + r.h * 0.5), 17.0);
        if named {
            let color = self.p.pal.text;
            let at = (r.x + 25.0, r.y + r.h * 0.5 + 4.0);
            self.p.write(at, SMALL_TEXT, false, color, &button.label);
        }
        if more.is_some() || button.opens() {
            self.arrow((r.x + r.w - 7.0, r.y + r.h * 0.5));
        }
    }

    fn choice(&mut self, choice: &Choice, r: UiRect) {
        let open = matches!(&choice.action, WidgetAction::TogglePopover(popover)
            if self.popover == Some(*popover));
        let pal = self.p.pal;
        let (back, edge) = if open {
            (pal.active_bg, pal.accent)
        } else if self.p.over(r) {
            (pal.hover_bg, pal.border)
        } else {
            (pal.input_bg, pal.border)
        };
        self.p.fill(r, 3.0, back);
        self.p.outline(r, 3.0, 1.0, edge);
        let text = self.p.fitted(&choice.text, r.w - 22.0, 11.5, false);
        let at = (r.x + 6.0, r.y + r.h * 0.5 + 4.0);
        self.p.write(at, 11.5, false, pal.text, &text);
        self.arrow((r.x + r.w - 9.0, r.y + r.h * 0.5));
        self.p.hit(r, choice.action.clone(), choice.tip);
    }

    fn amount(&mut self, amount: &Amount, r: UiRect) {
        let pal = self.p.pal;
        let at = (r.x + 4.0, r.y + r.h * 0.5 + 4.0);
        self.p.write(at, SMALL_TEXT, false, pal.text, amount.label);
        let field = UiRect::new(r.x + r.w - AMOUNT_BOX, r.y + 1.5, AMOUNT_BOX, r.h - 3.0);
        self.p.fill(field, 2.0, pal.input_bg);
        self.p.outline(field, 2.0, 1.0, pal.border);
        let at = (field.x + 5.0, at.1);
        let text = self
            .p
            .fitted(&amount.value, field.w - 20.0, SMALL_TEXT, false);
        self.p.write(at, SMALL_TEXT, false, pal.text, &text);
        let name = amount.label.trim_end_matches(':');
        let typed = UiRect::new(field.x, field.y, field.w - 15.0, field.h);
        self.p.hit(
            typed,
            amount.open.clone(),
            keep(&format!("{name}: type a number")),
        );
        let half = field.h * 0.5;
        for (n, action, way) in [(0.0, &amount.up, "more"), (1.0, &amount.down, "less")] {
            let r = UiRect::new(field.x + field.w - 15.0, field.y + n * half, 14.0, half);
            if self.p.over(r) {
                self.p.fill(r, 0.0, pal.hover_bg);
            }
            let down = n * 2.0 - 1.0;
            let middle = (r.x + r.w * 0.5, r.y + r.h * 0.5);
            self.p.arrow(middle, (0.0, down), 2.5, pal.text);
            self.p
                .hit(r, action.clone(), keep(&format!("{name}: {way}")));
        }
    }

    fn stack(&mut self, parts: &[&Part<'_>], place: UiRect, size: Size) {
        for (n, part) in parts.iter().enumerate() {
            let y = place.y + ROW * n as f32;
            let row = UiRect::new(place.x, y, place.w, ROW - 1.0);
            match part {
                Part::Large(button) | Part::Small(button) => {
                    let named = size != Size::Icons;
                    let own = UiRect {
                        w: small_width(self.p, button, size),
                        ..row
                    };
                    self.small(button, own, named);
                }
                Part::Check(label, on, action) => {
                    if self.p.over(row) {
                        self.p.fill(row, 4.0, self.p.pal.hover_bg);
                    }
                    let at = (row.x + 4.0, row.y + 3.0);
                    self.p.check_box(at, label, *on, Some(action.clone()));
                    // The whole row is the button, with a name.
                    self.p.hits.pop();
                    self.p.hit(row, action.clone(), label);
                }
                Part::Amount(amount) => self.amount(amount, row),
                Part::Choice(choice) => self.choice(choice, row),
                _ => {}
            }
        }
    }

    fn rows(&mut self, rows: &[Vec<Cell>; 2], place: UiRect) {
        for (n, row) in rows.iter().enumerate() {
            let (mut x, y) = (place.x, place.y + 3.0 + 33.0 * n as f32);
            for cell in row {
                let r = UiRect::new(x, y, cell_width(cell) - 1.0, 27.0);
                match cell {
                    Cell::Icon(button) => {
                        let split = 24.0;
                        let more = button
                            .more
                            .map(|_| UiRect::new(r.x + split, r.y, r.w - split, r.h));
                        let main = UiRect::new(r.x, r.y, r.w - more.map_or(0.0, |m| m.w), r.h);
                        self.back(button, main, more);
                        let arrow = button.opens() || more.is_some();
                        self.icon(button, (r.x + 12.5, r.y + r.h * 0.5), 19.0);
                        if arrow {
                            self.arrow((r.x + r.w - 6.0, r.y + r.h * 0.5));
                        }
                    }
                    Cell::Choice(choice) => self.choice(choice, r),
                    Cell::Space => {}
                }
                x += cell_width(cell);
            }
        }
    }

    fn launcher(&mut self, r: UiRect, action: &WidgetAction, tip: &'static str) {
        if self.p.over(r) {
            self.p.fill(r, 2.0, self.p.pal.hover_bg);
        }
        let color = self.p.pal.text_muted;
        let (x, y) = (r.x + 3.5, r.y + 3.5);
        for (from, to) in [
            ((0.0, 5.0), (0.0, 0.0)),
            ((0.0, 0.0), (5.0, 0.0)),
            ((3.0, 3.0), (7.5, 7.5)),
            ((7.5, 3.5), (7.5, 7.5)),
            ((3.5, 7.5), (7.5, 7.5)),
        ] {
            let at = |p: (f32, f32)| (x + p.0, y + p.1);
            self.p.line(at(from), at(to), 1.0, color);
        }
        self.p.hit(r, action.clone(), tip);
    }
}

/// The buttons for text that show next to a selection.
pub(crate) fn mini(ctrl: &AppController, slanted: FontId) -> [Vec<Cell>; 2] {
    let home = tabs::home(ctrl, slanted);
    let named = |icon: &str| {
        let button = home
            .iter()
            .flat_map(Group::buttons)
            .find(|b| b.icon == icon);
        button.cloned().map(Cell::Icon)
    };
    let choices = home
        .iter()
        .flat_map(|g| &g.parts)
        .flat_map(|part| match part {
            Part::Rows(rows) => rows[0].as_slice(),
            _ => &[],
        });
    let mut upper: Vec<Cell> = choices
        .filter(|c| matches!(c, Cell::Choice(_)))
        .cloned()
        .collect();
    let row = ["grow", "shrink", "clear", "painter", "stylesPane"];
    upper.extend(row.into_iter().filter_map(named));
    let row = [
        "bold",
        "italic",
        "underline",
        "highlight",
        "highlightNoColor",
        "fontcolor",
        "shading",
        "bullets",
        "numbering",
    ];
    let mut lower: Vec<Cell> = row.into_iter().filter_map(named).collect();
    let modal = WidgetAction::OpenInlineModal;
    lower.extend([
        Cell::Icon(button(
            "link",
            "Link",
            modal(InlineModalKind::Hyperlink),
            "(Ctrl+K)",
        )),
        Cell::Icon(button(
            "newComment",
            "New Comment",
            modal(InlineModalKind::NewComment),
            "",
        )),
    ]);
    [upper, lower]
}

pub(crate) fn cells_width(rows: &[Vec<Cell>; 2]) -> f32 {
    let wide = rows.iter().map(|r| r.iter().map(cell_width).sum::<f32>());
    wide.fold(0.0, f32::max)
}

pub(crate) fn draw_cells(
    p: &mut Paint<'_>,
    ctrl: &AppController,
    rows: &[Vec<Cell>; 2],
    place: UiRect,
) {
    let mut pen = Pen {
        p,
        popover: ctrl.active_popover,
    };
    pen.rows(rows, place);
}

/// Everything on a tab, with the groups of the user. The slanted font is for samples of styles.
pub(crate) fn groups(ctrl: &AppController, tab: RibbonTab, slanted: FontId) -> Vec<Group<'_>> {
    let kept = &ctrl.settings.ribbon;
    if let RibbonTab::Own(n) = tab {
        let tab = crate::forms::all_tabs(kept).into_iter().nth(n.into());
        return tab.map_or(Vec::new(), |tab| own(ctrl, &tab, slanted));
    }
    let mut groups = built_in(ctrl, tab, slanted);
    let setting = kept
        .iter()
        .find(|t| !t.own && crate::widgets::usual_tab(&t.name).0 == tab);
    if let Some(setting) = setting.filter(|t| !t.groups.is_empty()) {
        groups.extend(own(ctrl, setting, slanted));
    }
    groups
}

fn built_in(ctrl: &AppController, tab: RibbonTab, slanted: FontId) -> Vec<Group<'_>> {
    match tab {
        RibbonTab::Insert => tabs::insert(),
        RibbonTab::Draw => tools::draw(ctrl),
        RibbonTab::Design => tabs::design(ctrl),
        RibbonTab::Layout => tabs::layout(ctrl),
        RibbonTab::References => tabs::references(),
        RibbonTab::Mailings => tabs::mailings(ctrl),
        RibbonTab::Review => tabs::review(ctrl),
        RibbonTab::View => tabs::view(ctrl),
        RibbonTab::Developer => tools::developer(ctrl),
        RibbonTab::TableDesign => tools::table_design(ctrl),
        RibbonTab::TableLayout => tools::table_layout(ctrl),
        RibbonTab::ChartDesign => objects::chart(),
        RibbonTab::SmartArtDesign => objects::smart_art(),
        RibbonTab::PictureFormat => objects::picture(ctrl),
        RibbonTab::BackgroundRemoval => objects::background(ctrl),
        RibbonTab::ShapeFormat => objects::shape(ctrl),
        RibbonTab::HeaderFooter => tools::header_footer(ctrl),
        RibbonTab::Equation => tools::equation(ctrl),
        RibbonTab::Outlining => tools::outlining(ctrl),
        _ => tabs::home(ctrl, slanted),
    }
}

/// The icon a button has on one of the tabs.
fn icon_of(all: &[Group<'_>], action: &WidgetAction) -> &'static str {
    let mut buttons = all.iter().flat_map(Group::buttons);
    if let Some(button) = buttons.find(|b| b.action == *action) {
        return button.icon;
    }
    // Commands open the same menus and dialogs in other words.
    let same = |b: &&Button| match (&b.action, action) {
        (WidgetAction::TogglePopover(ActivePopover::Gallery(a)), WidgetAction::Word(b)) => {
            *b == crate::commands::WordCommand::Gallery(*a)
        }
        _ => false,
    };
    let mut buttons = all.iter().flat_map(Group::buttons);
    buttons.find(same).map_or("docPrefs", |b| b.icon)
}

/// The groups that the user made on a tab.
fn own<'a>(
    ctrl: &'a AppController,
    tab: &crate::forms::TabSetting,
    slanted: FontId,
) -> Vec<Group<'a>> {
    let all: Vec<Group<'_>> = [
        RibbonTab::Home,
        RibbonTab::Insert,
        RibbonTab::Draw,
        RibbonTab::Design,
        RibbonTab::Layout,
        RibbonTab::References,
        RibbonTab::Mailings,
        RibbonTab::Review,
        RibbonTab::View,
        RibbonTab::Developer,
        RibbonTab::TableDesign,
        RibbonTab::TableLayout,
        RibbonTab::Equation,
    ]
    .into_iter()
    .flat_map(|tab| built_in(ctrl, tab, slanted))
    .collect();
    let groups = tab.groups.iter().map(|g| {
        let known = g.commands.iter();
        let known = known.filter_map(|name| crate::forms::entry_named(name));
        let parts = known.map(|entry| {
            let icon = icon_of(&all, &entry.action);
            Part::Small(button(icon, entry.title, entry.action, ""))
        });
        group(g.name.clone(), parts.collect())
    });
    groups.collect()
}

/// Draws the open tab from the left end of the card on.
pub(crate) fn draw(p: &mut Paint<'_>, ctrl: &AppController, card: UiRect, slanted: FontId) {
    let groups = groups(ctrl, ctrl.shown_tab(), slanted);
    let room = card.w - 14.0;
    let mut sizes = vec![Size::Full; groups.len()];
    let mut widths: Vec<f32> = groups.iter().map(|g| g.width(p, Size::Full)).collect();
    let total = |widths: &[f32]| widths.iter().map(|w| w + GAP).sum::<f32>() - GAP;
    for size in [Size::Small, Size::Icons] {
        for (n, group) in groups.iter().enumerate().rev() {
            if total(&widths) <= room {
                break;
            }
            let wide = group.width(p, size);
            if wide < widths[n] {
                (sizes[n], widths[n]) = (size, wide);
            }
        }
    }
    // What became small for nothing gets its room back, the first groups first.
    for size in [Size::Full, Size::Small] {
        for (n, group) in groups.iter().enumerate() {
            let wide = group.width(p, size);
            if sizes[n] > size && total(&widths) - widths[n] + wide <= room {
                (sizes[n], widths[n]) = (size, wide);
            }
        }
    }
    let mut spare = (room - total(&widths)).max(0.0);
    let mut pen = Pen {
        p,
        popover: ctrl.active_popover,
    };
    let mut x = card.x + 7.0;
    for (n, group) in groups.iter().enumerate() {
        let more = group.growth(spare);
        spare -= more;
        let wide = widths[n] + more;
        let columns = group.columns(sizes[n]);
        let own: Vec<f32> = columns
            .iter()
            .map(|c| Group::column_width(pen.p, c, sizes[n]))
            .collect();
        let used = own.iter().map(|w| w + 2.0).sum::<f32>();
        // A long name leaves room around a few buttons.
        let mut at = x + ((widths[n] - used) * 0.5).max(0.0);
        for (column, wide) in columns.iter().zip(own) {
            let mut place = UiRect::new(at, card.y + TOP, wide, TALL);
            match column {
                Column::Large(button) => pen.large(button, place),
                Column::Stack(parts) => pen.stack(parts, place, sizes[n]),
                Column::Rows(rows) => pen.rows(rows, place),
                Column::Free(_, draw) => {
                    place.w += more;
                    draw(pen.p, place);
                }
            }
            at += place.w + 2.0;
        }
        let muted = pen.p.pal.text_muted;
        let title = pen.p.width(&group.title, 10.0, false);
        let below = card.y + card.h - 6.0;
        let left = x + (wide - title) * 0.5;
        pen.p.write((left, below), 10.0, false, muted, &group.title);
        if let Some((action, tip)) = &group.launcher {
            let r = UiRect::new(x + wide - 14.0, below - 11.0, 14.0, 14.0);
            pen.launcher(r, action, tip);
        }
        x += wide + GAP;
        if n + 1 < groups.len() {
            let color = pen.p.pal.divider;
            let line = x - GAP * 0.5;
            let (from, to) = ((line, card.y + 8.0), (line, card.y + card.h - 8.0));
            pen.p.line(from, to, 1.0, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_button_has_an_icon() {
        let ctrl = AppController::new_blank_deterministic();
        for tab in [
            RibbonTab::Home,
            RibbonTab::Insert,
            RibbonTab::Draw,
            RibbonTab::Design,
            RibbonTab::Layout,
            RibbonTab::References,
            RibbonTab::Mailings,
            RibbonTab::Review,
            RibbonTab::View,
            RibbonTab::Developer,
            RibbonTab::TableDesign,
            RibbonTab::TableLayout,
            RibbonTab::ChartDesign,
            RibbonTab::SmartArtDesign,
            RibbonTab::PictureFormat,
            RibbonTab::BackgroundRemoval,
            RibbonTab::ShapeFormat,
            RibbonTab::HeaderFooter,
            RibbonTab::Equation,
            RibbonTab::Outlining,
        ] {
            let groups = groups(&ctrl, tab, FontId(0));
            assert!(!groups.is_empty());
            for button in groups.iter().flat_map(Group::buttons) {
                let known = crate::button_icons::is_icon(button.icon);
                assert!(known, "{tab:?}: {} has no icon", button.label);
                assert!(!button.label.is_empty(), "{tab:?}: a button without a name");
            }
        }
    }
}
