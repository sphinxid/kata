//! What screen readers and other aids are told: every control that can be clicked, with its name
//! and state, the text of the dialogs, and the document with its caret.
//!
//! The controls are taken from what is on the screen, so that none can be forgotten.

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};

use accesskit::{
    Action, ActionData, ActionRequest, HasPopup, Live, Node, NodeId as Id, Rect, Role,
    TextDirection, TextPosition, TextSelection, Toggled, TreeId, TreeInfo, TreeUpdate,
};
use kata_layout::{LayoutPage, PlacedLine};
use kata_model::{Block, ColorValue, DocPos, Document, InlineKind, Selection, TableCell, Theme};
use kata_primitives::{Color, NodeId, Twip, rgb_to_hsl};
use kata_render::UiDrawCmd;
use unicode_segmentation::UnicodeSegmentation;

use crate::RibbonCommand;
use crate::controller::{AppController, Modifiers, RibbonTab, UiEvent, UiKey};
use crate::form::{Form, FormAction, Input};
use crate::grid::Grid;
use crate::i18n::Translator;
use crate::text_field::FieldId;
use crate::widgets::{
    ActivePopover, HitTarget, UiFrame, UiRect, WidgetAction, build_word_ui_frame, ribbon_tabs,
};

const WINDOW: Id = Id(1);
const DOCUMENT: Id = Id(2);
const TABS: Id = Id(3);
const RIBBON: Id = Id(4);
const STATUS: Id = Id(5);
const SEARCH: Id = Id(6);
const MENU: Id = Id(7);
const MESSAGE: Id = Id(8);
const FILE: Id = Id(9);

fn id_of(kind: &str, what: impl Hash) -> Id {
    let mut h = DefaultHasher::new();
    (kind, what).hash(&mut h);
    // The lowest ones are given to fixed parts.
    Id(h.finish() | 1 << 63)
}

fn bounds(r: UiRect) -> Rect {
    let [x, y, w, h] = [r.x, r.y, r.w, r.h].map(f64::from);
    Rect::new(x, y, x + w, y + h)
}

/// Something written on the screen.
struct Words<'a> {
    text: &'a str,
    x: f32,
    y: f32,
}

/// Everything written on the screen that nothing covers.
fn visible_words(commands: &[UiDrawCmd]) -> Vec<Words<'_>> {
    let mut out: Vec<Words<'_>> = Vec::new();
    let mut clips: Vec<UiRect> = Vec::new();
    for command in commands {
        match command {
            UiDrawCmd::Text {
                x,
                baseline_y,
                text,
                ..
            } => {
                let (x, y) = (*x + 1.0, *baseline_y - 3.0);
                if !text.trim().is_empty() && clips.iter().all(|c| c.contains(x, y)) {
                    out.push(Words { text, x, y });
                }
            }
            UiDrawCmd::FillRect { x, y, w, h, color }
            | UiDrawCmd::FillRoundedRect {
                x, y, w, h, color, ..
            } if color.a == 255 => {
                let cover = UiRect::new(*x, *y, *w, *h);
                out.retain(|t| !cover.contains(t.x, t.y));
            }
            UiDrawCmd::PushClip { x, y, w, h } => clips.push(UiRect::new(*x, *y, *w, *h)),
            UiDrawCmd::PopClip => {
                clips.pop();
            }
            _ => {}
        }
    }
    out
}

/// The topmost target at a point.
fn on_top(hits: &[HitTarget], x: f32, y: f32) -> Option<usize> {
    hits.iter().rposition(|h| h.rect.contains(x, y))
}

/// A point of a target that nothing covers.
fn free_point(hits: &[HitTarget], n: usize) -> Option<(f32, f32)> {
    let r = hits[n].rect;
    let inset = |part: f32, whole: f32| (whole * part).clamp(1.0, (whole - 1.0).max(1.0));
    [(0.5, 0.5), (0.1, 0.5), (0.9, 0.5), (0.5, 0.1), (0.5, 0.9)]
        .map(|(a, b)| (r.x + inset(a, r.w), r.y + inset(b, r.h)))
        .into_iter()
        .find(|(x, y)| on_top(hits, *x, *y) == Some(n))
}

/// A name for the same control each time, whatever else is on the screen.
fn control_id(action: &WidgetAction, used: &mut HashMap<Id, u32>) -> Id {
    let name = match action {
        // Where the text starts can change.
        WidgetAction::ClickField { id, .. } => format!("{id:?}"),
        WidgetAction::RulerTrackClick(_) => "ruler".into(),
        WidgetAction::ScrollbarTrackClick(_) => "scroll bar".into(),
        WidgetAction::ZoomSliderClick(_) => "zoom".into(),
        action => format!("{action:?}"),
    };
    let id = id_of("control", &name);
    let count = used.entry(id).or_default();
    *count += 1;
    if *count > 1 { id_of(&name, *count) } else { id }
}

/// Keys that a description of a button ends with: `Bold (Ctrl+B)`.
fn split_keys(tooltip: &str) -> (&str, Option<&str>) {
    let keys = tooltip
        .strip_suffix(')')
        .and_then(|t| t.rsplit_once(" ("))
        .filter(|(_, keys)| {
            let first = keys.split(['+', ' ']).next().unwrap_or("");
            matches!(first, "Ctrl" | "Alt" | "Shift" | "Esc")
                || (first.starts_with('F') && first[1..].parse::<u8>().is_ok())
        });
    keys.map_or((tooltip, None), |(name, keys)| (name, Some(keys)))
}

/// Where a control belongs.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Home {
    Fixed(Id),
    /// On a panel, menu or dialog: the number of its background among the targets.
    Panel(usize),
}

/// The part of a form that an action is about.
fn form_key(action: &WidgetAction) -> Option<&'static str> {
    match action {
        WidgetAction::ClickField {
            id: FieldId::Form(key) | FieldId::Line(key, ..),
            ..
        } => Some(key),
        WidgetAction::Form(action) => match &**action {
            FormAction::Toggle(key)
            | FormAction::Open(key)
            | FormAction::Press(key)
            | FormAction::MoreColors(key)
            | FormAction::Choose(key, _)
            | FormAction::Color(key, _)
            | FormAction::Step(key, _)
            | FormAction::Cell(key, ..)
            | FormAction::Tick(key, _)
            | FormAction::Head(key, _)
            | FormAction::Across(key, _) => Some(key),
            _ => None,
        },
        _ => None,
    }
}

/// What a colour looks like, in words: `Dark blue`.
fn color_name(color: Color) -> String {
    let [h, s, l] = rgb_to_hsl([color.r, color.g, color.b].map(|v| f64::from(v) / 255.0));
    let hue = if s < 0.1 {
        match l {
            l if l < 0.05 => return "Black".into(),
            l if l > 0.97 => return "White".into(),
            _ => "gray",
        }
    } else {
        match (h * 360.0).round() as u16 {
            16..=44 => "orange",
            45..=69 => "yellow",
            70..=159 => "green",
            160..=199 => "turquoise",
            200..=254 => "blue",
            255..=289 => "purple",
            290..=344 => "pink",
            _ => "red",
        }
    };
    let light = match l {
        l if l < 0.35 => "Dark ",
        l if l > 0.65 => "Light ",
        _ => "",
    };
    let mut name = format!("{light}{hue}");
    name[..1].make_ascii_uppercase();
    let [r, g, b] = [color.r, color.g, color.b];
    format!("{name}, red {r}, green {g}, blue {b}")
}

/// What a field is called: some only have a title above them.
fn part_name(form: &Form, key: &str) -> String {
    let at = form.parts.iter().position(|p| p.key == key).unwrap_or(0);
    let near = form.parts[..=at].iter().rev();
    let mut near = near.filter(|p| p.tab == form.parts[at].tab && !p.label.trim().is_empty());
    let name = near
        .next()
        .map_or(form.title.as_str(), |p| p.label.as_str());
    name.trim_end_matches(':').to_string()
}

fn describe_cell(grid: &Grid, action: &WidgetAction, table: &str, node: &mut Node) -> bool {
    let WidgetAction::Form(own) = action else {
        // The cell that is typed in
        let (row, col) = grid.at;
        let column = grid.columns.get(col).map_or("", String::as_str);
        node.set_role(Role::TextInput);
        node.set_label(format!("{table}: {column}, row {}", row + 1));
        node.set_value(grid.field.text());
        return true;
    };
    match &**own {
        FormAction::Cell(_, row, col) => {
            let column = grid.columns.get(*col).map_or("", String::as_str);
            node.set_label(format!("{table}: {column}, row {}", row + 1));
            node.set_value(grid.spoken(*row, *col));
            node.set_selected(grid.area().holds(*row, *col));
        }
        FormAction::Head(_, col) => {
            let column = grid.columns.get(*col).map_or("", String::as_str);
            node.set_label(format!("Column {column}"));
        }
        FormAction::Row(_, row) => node.set_label(format!("Row {}", row + 1)),
        FormAction::Tick(_, row) => {
            let ticks = grid.ticks.as_deref().unwrap_or_default();
            node.set_role(Role::CheckBox);
            node.set_label(match row {
                Some(row) => format!("Row {}: {}", row + 1, grid.cell(*row, 0)),
                None => "All rows".into(),
            });
            node.set_toggled(Toggled::from(match row {
                Some(row) => ticks.get(*row).copied().unwrap_or(false),
                None => !ticks.is_empty() && ticks.iter().all(|t| *t),
            }));
        }
        FormAction::Across(_, step) => node.set_label(if *step > 0 {
            "Columns to the right"
        } else {
            "Columns to the left"
        }),
        _ => return false,
    }
    true
}

fn describe_form(
    theme: &Theme,
    form: &Form,
    action: &WidgetAction,
    written: &str,
    node: &mut Node,
) -> bool {
    if let WidgetAction::Form(own) = action {
        match &**own {
            FormAction::Tab(n) => {
                node.set_role(Role::Tab);
                node.set_selected(*n == form.tab);
                node.set_label(form.tabs.get(*n).copied().unwrap_or(written));
                return true;
            }
            FormAction::Ok => node.set_role(Role::DefaultButton),
            FormAction::Paint(color) => {
                node.set_label(color_name(*color));
                return true;
            }
            FormAction::Color(key, Some(color)) => {
                let name = color_name(color.resolve(theme, Color::BLACK));
                let kind = match color {
                    ColorValue::Theme { .. } => "Theme color: ",
                    _ => "",
                };
                node.set_label(format!("{kind}{name}"));
                node.set_selected(form.color_of(key).as_ref() == Some(color));
                return true;
            }
            FormAction::Spectrum { light } => {
                node.set_role(Role::ColorWell);
                node.set_label(if *light {
                    "How light the color is"
                } else {
                    "All colors"
                });
                return true;
            }
            _ => {}
        }
    }
    let Some(part) = form_key(action).and_then(|key| form.part(key)) else {
        return false;
    };
    let label = part_name(form, part.key);
    let label = label.as_str();
    if !part.enabled {
        node.set_disabled();
    }
    match (&part.input, action) {
        (_, WidgetAction::Form(own)) if matches!(**own, FormAction::Step(..)) => {
            let more = matches!(**own, FormAction::Step(_, by) if by > 0);
            node.set_label(format!("{label}: {}", if more { "more" } else { "less" }));
        }
        (Input::Text(field), _) => {
            node.set_role(if part.secret {
                Role::PasswordInput
            } else {
                Role::TextInput
            });
            node.set_label(label);
            if !part.secret {
                node.set_value(field.text());
            }
        }
        (Input::Lines(field, _), _) => {
            node.set_role(Role::MultilineTextInput);
            node.set_label(label);
            node.set_value(field.text());
        }
        (Input::Number { field, .. }, _) => {
            node.set_role(Role::SpinButton);
            node.set_label(label);
            node.set_value(field.text());
            node.add_action(Action::Increment);
            node.add_action(Action::Decrement);
        }
        (Input::Check(on), _) => {
            node.set_role(Role::CheckBox);
            node.set_label(label);
            node.set_toggled(match on {
                Some(on) => Toggled::from(*on),
                None => Toggled::Mixed,
            });
        }
        (
            Input::Pick {
                options, chosen, ..
            }
            | Input::List {
                options, chosen, ..
            },
            action,
        ) => {
            if let WidgetAction::Form(own) = action
                && let FormAction::Choose(_, n) = &**own
            {
                node.set_role(Role::ListBoxOption);
                node.set_label(options.get(*n).map_or(written, String::as_str));
                node.set_selected(Some(*n) == *chosen);
                node.set_position_in_set(*n);
                node.set_size_of_set(options.len());
            } else {
                node.set_role(Role::ComboBox);
                node.set_label(label);
                node.set_has_popup(HasPopup::Listbox);
                node.set_expanded(form.open == Some(part.key));
                let chosen = chosen.and_then(|n| options.get(n));
                node.set_value(chosen.map_or("", String::as_str));
            }
        }
        (Input::Color { .. }, WidgetAction::Form(own)) if matches!(**own, FormAction::Open(_)) => {
            node.set_role(Role::ColorWell);
            node.set_label(label);
            node.set_value(written);
            node.set_expanded(form.open == Some(part.key));
        }
        (Input::Grid(grid), action) => return describe_cell(grid, action, label, node),
        (Input::Button, _) => node.set_label(label),
        _ => return false,
    }
    true
}

impl AppController {
    /// Everything that a screen reader can tell about the window.
    pub fn build_accesskit_tree(&self) -> TreeUpdate {
        Describer::new(self, &build_word_ui_frame(self)).finish()
    }

    /// Whether a button stays pressed: `None` for buttons that do not.
    fn pressed(&self, action: &WidgetAction) -> Option<bool> {
        type R = RibbonCommand;
        let ribbon = || self.ribbon_state();
        let props = || self.current_run_props();
        Some(match action {
            WidgetAction::Ribbon(R::ToggleBold) => ribbon().is_bold,
            WidgetAction::Ribbon(R::ToggleItalic) => ribbon().is_italic,
            WidgetAction::Ribbon(R::ToggleUnderline) => ribbon().is_underline,
            WidgetAction::Ribbon(R::Align(align)) => ribbon().alignment == *align,
            WidgetAction::Ribbon(R::ToggleTrackChanges) => self.doc.track_changes,
            WidgetAction::Ribbon(R::ToggleFormattingMarks) => self.show_formatting_marks,
            WidgetAction::Ribbon(R::ApplyStyle(style)) => ribbon().active_style == *style,
            WidgetAction::ToggleStrikethrough => props()?.strike,
            WidgetAction::ToggleSubscript => {
                props()?.vertical_align == kata_model::VerticalAlign::Subscript
            }
            WidgetAction::ToggleSuperscript => {
                props()?.vertical_align == kata_model::VerticalAlign::Superscript
            }
            WidgetAction::ToggleFindCase => self.find_match_case,
            WidgetAction::ToggleFindWildcards => self.find_wildcards,
            _ => return None,
        })
    }

    fn current_run_props(&self) -> Option<kata_model::ResolvedRunProps> {
        let at = self.doc.selection.head;
        let para = self.doc.paragraph(at.paragraph)?;
        let mut end = 0;
        let run = para.runs.iter().find(|run| {
            end += run.logical_len();
            end >= at.byte_offset
        });
        self.doc
            .resolve_run_props(at.paragraph, &run?.props.clone())
    }

    /// Does what a screen reader or another aid asks for. Returns whether something was done.
    pub fn do_accesskit_action(&mut self, request: &ActionRequest) -> bool {
        let frame = build_word_ui_frame(self);
        let describer = Describer::new(self, &frame);
        let target = request.target_node;
        if request.action == Action::SetTextSelection {
            let Some(ActionData::SetTextSelection(range)) = &request.data else {
                return false;
            };
            let ends = [range.anchor, range.focus].map(|p| describer.place_of(p));
            let [Some(anchor), Some(head)] = ends else {
                return false;
            };
            self.doc.selection = Selection { anchor, head };
            self.pending_run_props = None;
            self.ensure_caret_visible();
            return true;
        }
        let control = describer.controls.get(&target).copied();
        if control.is_none() {
            let text = match &request.data {
                Some(ActionData::Value(text)) => text.to_string(),
                _ => return false,
            };
            let types = request.action == Action::ReplaceSelectedText && target == DOCUMENT;
            if types {
                self.type_for_aid(text);
            }
            return types;
        }
        let Some(n) = control else {
            return false;
        };
        let action = frame.hits[n].action.clone();
        let Some((x, y)) = free_point(&frame.hits, n) else {
            return false;
        };
        let step = match request.action {
            Action::Increment => 1,
            Action::Decrement => -1,
            _ => 0,
        };
        if step != 0 {
            let Some(key) = form_key(&action) else {
                return false;
            };
            let step = WidgetAction::Form(Box::new(FormAction::Step(key, step)));
            self.dispatch_widget_action(step, x, y);
            return true;
        }
        if !matches!(
            request.action,
            Action::Click | Action::Focus | Action::SetValue | Action::Expand | Action::Collapse
        ) {
            return false;
        }
        let is_field = matches!(
            action,
            WidgetAction::ClickField { .. }
                | WidgetAction::FocusFindInput
                | WidgetAction::FocusReplaceInput
                | WidgetAction::FocusInlineModalInput
        );
        // Being looked at must not press a button.
        if request.action == Action::Focus && !is_field {
            return false;
        }
        // The same as with the mouse, so that everything works that works with it.
        self.handle_event(UiEvent::PointerDown {
            x,
            y,
            clicks: 1,
            mods: Modifiers::default(),
        });
        self.handle_event(UiEvent::PointerUp { x, y });
        if let (Action::SetValue, Some(ActionData::Value(text))) = (request.action, &request.data) {
            if !is_field {
                return true;
            }
            let mods = Modifiers {
                ctrl: true,
                ..Modifiers::default()
            };
            self.handle_event(UiEvent::KeyDown {
                key: UiKey::Char('a'),
                mods,
                timestamp_ms: 0,
            });
            self.type_for_aid(text.to_string());
        }
        true
    }

    fn type_for_aid(&mut self, text: String) {
        self.handle_event(UiEvent::TextInput {
            text,
            timestamp_ms: 0,
        });
    }
}

/// A line of the document as a screen reader gets it.
struct Run {
    id: Id,
    paragraph: NodeId,
    start: usize,
    end: usize,
    /// Where the characters begin, counted from the start of the line.
    characters: Vec<usize>,
}

struct Describer<'a> {
    ctrl: &'a AppController,
    nodes: Vec<(Id, Node)>,
    /// Which target of the screen a node stands for.
    controls: HashMap<Id, usize>,
    runs: Vec<Run>,
    focus: Id,
}

impl<'a> Describer<'a> {
    fn new(ctrl: &'a AppController, frame: &UiFrame) -> Self {
        let mut own = Self {
            ctrl,
            nodes: Vec::new(),
            controls: HashMap::new(),
            runs: Vec::new(),
            focus: DOCUMENT,
        };
        own.window(frame);
        own
    }

    fn finish(self) -> TreeUpdate {
        TreeUpdate {
            nodes: self.nodes,
            tree: Some(TreeInfo::new(WINDOW)),
            tree_id: TreeId::ROOT,
            focus: self.focus,
        }
    }

    fn window(&mut self, frame: &UiFrame) {
        let ctrl = self.ctrl;
        let hits = &frame.hits;
        let screen = UiRect::new(
            0.0,
            0.0,
            ctrl.viewport_width as f32,
            ctrl.viewport_height as f32,
        );
        let words = visible_words(&frame.front);
        // What is written on each control, and what is written elsewhere
        let mut on: BTreeMap<usize, Vec<&Words<'_>>> = BTreeMap::new();
        let mut loose: Vec<(Home, &Words<'_>)> = Vec::new();
        for word in &words {
            let own = on_top(hits, word.x, word.y);
            match own.filter(|n| hits[*n].action != WidgetAction::Noop) {
                Some(n) => on.entry(n).or_default().push(word),
                None => {
                    if let Some(home) = self.home(frame, own, word.x, word.y) {
                        loose.push((home, word));
                    }
                }
            }
        }
        let names = crate::gallery::entry_names(ctrl);
        let mut children: Vec<(Home, Id)> = Vec::new();
        let mut used = HashMap::new();
        for (n, hit) in hits.iter().enumerate() {
            let id = control_id(&hit.action, &mut used);
            if hit.action == WidgetAction::Noop {
                continue;
            }
            let Some((x, y)) = free_point(hits, n) else {
                continue;
            };
            let Some(home) = self.home(frame, Some(n), x, y) else {
                continue;
            };
            let mut written = on.remove(&n).unwrap_or_default();
            written.sort_by(|a, b| (a.y.round(), a.x).partial_cmp(&(b.y.round(), b.x)).unwrap());
            let written: Vec<&str> = written.iter().map(|w| w.text.trim()).collect();
            let name = names.iter().find(|(action, _)| *action == hit.action);
            let name = name.map(|(_, name)| name.as_str());
            let node = self.control(hit, &written.join(" "), name, home);
            self.controls.insert(id, n);
            self.look_for_focus(&hit.action, id);
            children.push((home, id));
            self.nodes.push((id, node));
        }
        for (home, word) in &loose {
            let id = id_of("text", (word.text, word.x as i32, word.y as i32));
            let mut node = Node::new(Role::Label);
            node.set_value(word.text);
            node.set_bounds(bounds(UiRect::new(word.x, word.y - 9.0, 40.0, 14.0)));
            if self.nodes.iter().all(|(other, _)| *other != id) {
                children.push((*home, id));
                self.nodes.push((id, node));
            }
        }

        let mut root = Node::new(Role::Window);
        let kata = Translator::t(ctrl.locale, "app.title");
        root.set_label(format!("{} - {kata}", ctrl.display_document_title()));
        root.set_bounds(bounds(screen));
        let tab = ctrl.shown_tab();
        let ribbon = match ribbon_tabs(ctrl).into_iter().find(|t| t.0 == tab) {
            Some((_, name, ..)) if tab != RibbonTab::Home => format!("{name} Ribbon"),
            _ => Translator::t(ctrl.locale, "ribbon.home").to_string(),
        };
        let mut below: Vec<Id> = Vec::new();
        let hidden = ctrl.backstage_open;
        let of = |home: Home| -> Vec<Id> {
            let own = children.iter().filter(|(h, _)| *h == home);
            own.map(|(_, id)| *id).collect()
        };
        for (id, role, label) in [
            (FILE, Role::Group, "File"),
            (TABS, Role::TabList, "Ribbon tabs"),
            (RIBBON, Role::Toolbar, ribbon.as_str()),
        ] {
            self.group(id, role, label, of(Home::Fixed(id)), &mut below);
        }
        if !hidden {
            self.document(frame);
            below.push(DOCUMENT);
        }
        for (id, role, label) in [
            (SEARCH, Role::Search, "Find and Replace"),
            (STATUS, Role::Group, "Status bar"),
            (MENU, Role::Menu, "Menu"),
        ] {
            self.group(id, role, label, of(Home::Fixed(id)), &mut below);
        }
        let mut panels: Vec<usize> = children
            .iter()
            .filter_map(|(h, _)| match h {
                Home::Panel(n) => Some(*n),
                Home::Fixed(_) => None,
            })
            .collect();
        panels.sort_unstable();
        panels.dedup();
        for (place, n) in panels.iter().enumerate() {
            let home = Home::Panel(*n);
            let mut own: Vec<&Words<'_>> = Vec::new();
            own.extend(loose.iter().filter(|(h, _)| *h == home).map(|(_, w)| *w));
            own.sort_by(|a, b| (a.y.round(), a.x).partial_cmp(&(b.y.round(), b.x)).unwrap());
            let is_last = Some(n) == panels.last();
            let id = id_of("panel", place);
            let dialog = is_last
                && (ctrl.form.is_some()
                    || ctrl.file_browser.is_some()
                    || ctrl.modal_dialog.is_some()
                    || ctrl.inline_modal.is_some()
                    || ctrl.command_palette_open);
            let menu = is_last && (ctrl.active_popover.is_some() || ctrl.context_menu.is_some());
            let role = if dialog {
                Role::Dialog
            } else if menu {
                Role::Menu
            } else {
                Role::Group
            };
            let mut node = Node::new(role);
            let title = ctrl
                .form
                .as_ref()
                .filter(|_| dialog)
                .map(|f| f.title.clone());
            let first = own.first().map(|w| w.text.to_string());
            node.set_label(title.or(first).unwrap_or_else(|| "Panel".into()));
            if dialog {
                node.set_modal();
                if ctrl.form.is_none() && own.len() > 1 {
                    // Read aloud when the dialog opens
                    let text: Vec<&str> = own[1..].iter().map(|w| w.text).collect();
                    node.set_description(text.join(" "));
                }
            }
            node.set_bounds(bounds(hits[*n].rect));
            node.set_children(of(home));
            self.nodes.push((id, node));
            below.push(id);
            if dialog && !self.nodes.iter().any(|(own, _)| *own == self.focus) {
                self.focus = id;
            }
            if dialog && self.focus == DOCUMENT {
                self.focus = id;
            }
        }
        if let Some(text) = &ctrl.status_message {
            let mut node = Node::new(Role::Label);
            node.set_value(text.as_str());
            node.set_live(Live::Polite);
            self.nodes.push((MESSAGE, node));
            below.push(MESSAGE);
        }
        root.set_children(below);
        if self.nodes.iter().all(|(id, _)| *id != self.focus) {
            self.focus = WINDOW;
        }
        self.nodes.insert(0, (WINDOW, root));
    }

    fn group(&mut self, id: Id, role: Role, label: &str, children: Vec<Id>, out: &mut Vec<Id>) {
        if children.is_empty() {
            return;
        }
        let mut node = Node::new(role);
        node.set_label(label);
        node.set_children(children);
        self.nodes.push((id, node));
        out.push(id);
    }

    /// Where something belongs that is at this point, on top of a target or not.
    fn home(&self, frame: &UiFrame, hit: Option<usize>, x: f32, y: f32) -> Option<Home> {
        let ctrl = self.ctrl;
        let hits = &frame.hits;
        let whole = ctrl.viewport_width as f32 * ctrl.viewport_height as f32 * 0.98;
        let until = hit.map_or(0, |n| n + 1);
        let panel = hits[..until].iter().rposition(|h| {
            let r = h.rect;
            h.action == WidgetAction::Noop && r.contains(x, y) && r.w * r.h < whole
        });
        if let Some(n) = panel {
            return Some(Home::Panel(n));
        }
        if ctrl.backstage_open {
            return Some(Home::Fixed(FILE));
        }
        let action = hit.map(|n| &hits[n].action);
        if matches!(
            action,
            Some(
                WidgetAction::FocusFindInput
                    | WidgetAction::FocusReplaceInput
                    | WidgetAction::FindNext
                    | WidgetAction::FindPrev
                    | WidgetAction::FindReplaceOne
                    | WidgetAction::FindReplaceAll
                    | WidgetAction::ToggleFindCase
                    | WidgetAction::ToggleFindWildcards
                    | WidgetAction::CloseFind
            )
        ) {
            return Some(Home::Fixed(SEARCH));
        }
        let around = ctrl.chrome();
        let status = ctrl.viewport_height as f32 - around.status;
        // Menus without a background of their own lie over the ribbon or the page.
        let last = hits.iter().rposition(|h| h.rect.y >= status);
        if ctrl.active_popover.is_some() && hit.zip(last).is_some_and(|(n, last)| n > last) {
            return Some(Home::Fixed(MENU));
        }
        if matches!(action, Some(WidgetAction::SelectTab(_))) {
            return Some(Home::Fixed(TABS));
        }
        if y < around.top {
            // The names of the groups say nothing that the buttons do not.
            return hit.map(|_| Home::Fixed(RIBBON));
        }
        if y >= status {
            return Some(Home::Fixed(STATUS));
        }
        // Rulers, handles and scroll bars are of no use without a mouse. There are commands for
        // all that they do.
        None
    }

    fn control(&self, hit: &HitTarget, written: &str, name: Option<&str>, home: Home) -> Node {
        let ctrl = self.ctrl;
        let mut node = Node::new(Role::Button);
        node.set_bounds(bounds(hit.rect));
        node.add_action(Action::Click);
        let form = ctrl.form.as_ref();
        if let Some(form) = form
            && describe_form(&ctrl.doc.theme, form, &hit.action, written, &mut node)
        {
            node.add_action(Action::Focus);
            if matches!(hit.action, WidgetAction::ClickField { .. }) {
                node.add_action(Action::SetValue);
            }
            return node;
        }
        let translated = match &hit.action {
            WidgetAction::Ribbon(RibbonCommand::ToggleBold) => Some("ribbon.bold"),
            WidgetAction::Ribbon(RibbonCommand::ToggleItalic) => Some("ribbon.italic"),
            WidgetAction::Ribbon(RibbonCommand::ToggleUnderline) => Some("ribbon.underline"),
            _ => None,
        };
        let tooltip = translated.map_or(hit.tooltip, |key| Translator::t(ctrl.locale, key));
        let (tooltip, keys) = split_keys(tooltip);
        if let Some(keys) = keys {
            node.set_keyboard_shortcut(keys);
        }
        // What a button does, and more about it behind a colon
        let (short, more) = tooltip.split_once(": ").unwrap_or((tooltip, ""));
        let in_menu = home == Home::Fixed(MENU);
        let label = match name {
            Some(name) => name,
            None if in_menu && !written.is_empty() => written,
            None if short.is_empty() => written,
            None if more == "more choices" => tooltip,
            None => short,
        };
        node.set_label(label);
        if !more.is_empty() && more != "more choices" {
            node.set_description(more);
        }
        let shows_state = !written.is_empty() && !label.contains(written) && !in_menu;
        if shows_state && written.chars().count() > 1 {
            node.set_value(written);
        }
        match &hit.action {
            WidgetAction::SelectTab(tab) => {
                node.set_role(Role::Tab);
                let tabs = ribbon_tabs(ctrl).into_iter();
                if let Some(name) = tabs.into_iter().find(|t| t.0 == *tab) {
                    node.set_label(name.1);
                }
                node.set_selected(ctrl.ribbon_state().active_tab == *tab);
            }
            WidgetAction::SetViewMode(mode) => {
                node.set_label(format!("{written} view"));
                node.set_toggled(Toggled::from(ctrl.view_mode == *mode));
            }
            WidgetAction::TogglePopover(popover) => {
                node.set_has_popup(HasPopup::Menu);
                node.set_expanded(ctrl.active_popover == Some(*popover));
                let lists = [ActivePopover::FontFamily, ActivePopover::FontSize];
                if lists.contains(popover) {
                    node.set_role(Role::ComboBox);
                }
            }
            WidgetAction::ClickField { id, .. } => {
                node.set_role(Role::TextInput);
                node.set_label(match id {
                    FieldId::FileName => "File name",
                    FieldId::FolderName => "Name of the new folder",
                    FieldId::PrintCopies => "Copies",
                    FieldId::PrintPages => "Pages",
                    FieldId::Form(_) | FieldId::Line(..) => label,
                });
                node.set_value(written);
                node.add_action(Action::SetValue);
                node.add_action(Action::Focus);
            }
            WidgetAction::FocusFindInput | WidgetAction::FocusReplaceInput => {
                node.set_role(Role::SearchInput);
                let text = if hit.action == WidgetAction::FocusFindInput {
                    &ctrl.find_query
                } else {
                    &ctrl.replace_query
                };
                node.set_value(text.as_str());
                node.add_action(Action::SetValue);
                node.add_action(Action::Focus);
            }
            WidgetAction::FocusInlineModalInput => {
                node.set_role(Role::TextInput);
                node.set_value(ctrl.inline_modal_text.as_str());
                node.add_action(Action::SetValue);
                node.add_action(Action::Focus);
            }
            WidgetAction::ZoomSliderClick(_) => {
                node.set_role(Role::Slider);
                node.set_label("Zoom");
                node.set_numeric_value(f64::from(ctrl.zoom_percent));
                node.set_min_numeric_value(50.0);
                node.set_max_numeric_value(250.0);
            }
            WidgetAction::FileBrowserClickEntry(n) => {
                node.set_role(Role::ListBoxOption);
                node.set_selected(
                    ctrl.file_browser
                        .as_ref()
                        .is_some_and(|b| b.selected_entry == Some(*n)),
                );
            }
            WidgetAction::ExecutePaletteCommand(n) => {
                node.set_role(Role::ListBoxOption);
                node.set_selected(ctrl.command_palette_idx == *n);
            }
            WidgetAction::JumpToHeading(_) | WidgetAction::GoToMatch(_) => {
                node.set_role(Role::Link);
            }
            action => {
                if let Some(on) = ctrl.pressed(action) {
                    node.set_toggled(Toggled::from(on));
                } else if in_menu || name.is_some() {
                    node.set_role(Role::MenuItem);
                }
            }
        }
        node
    }

    /// Remembers the control that the keyboard types into.
    fn look_for_focus(&mut self, action: &WidgetAction, id: Id) {
        let ctrl = self.ctrl;
        let in_browser = ctrl.file_browser.as_ref();
        let here = if let Some(browser) = in_browser {
            match action {
                WidgetAction::ClickField { id, .. } => match id {
                    FieldId::FileName => {
                        browser.new_folder.is_none()
                            && browser.focus == crate::file_panel::BrowserFocus::Name
                    }
                    FieldId::FolderName => browser.new_folder.is_some(),
                    _ => false,
                },
                WidgetAction::FileBrowserClickEntry(n) => {
                    browser.focus == crate::file_panel::BrowserFocus::List
                        && browser.selected_entry == Some(*n)
                }
                _ => false,
            }
        } else if let Some(form) = &ctrl.form {
            let first = !self.nodes.iter().any(|(own, _)| *own == self.focus);
            let is_step =
                matches!(action, WidgetAction::Form(a) if matches!(**a, FormAction::Step(..)));
            first && !is_step && form.focus.is_some() && form_key(action) == form.focus
        } else if ctrl.inline_modal.is_some() {
            *action == WidgetAction::FocusInlineModalInput
        } else if ctrl.command_palette_open {
            matches!(action, WidgetAction::ExecutePaletteCommand(n) if *n == ctrl.command_palette_idx)
        } else if ctrl.find_open && ctrl.modal_dialog.is_none() {
            if ctrl.find_focus_replace {
                *action == WidgetAction::FocusReplaceInput
            } else {
                *action == WidgetAction::FocusFindInput
            }
        } else {
            false
        };
        if here {
            self.focus = id;
        }
    }

    /// The position in the document for a character of a line.
    fn place_of(&self, at: TextPosition) -> Option<DocPos> {
        let run = self.runs.iter().find(|r| r.id == at.node)?;
        let offset = run.characters.get(at.character_index).copied();
        let offset = offset.map_or(run.end, |o| (run.start + o).min(run.end));
        Some(DocPos::body(run.paragraph, offset))
    }

    fn position(&self, at: DocPos) -> Option<TextPosition> {
        let own = |r: &&Run| r.paragraph == at.paragraph && r.start <= at.byte_offset;
        let run = self.runs.iter().rfind(own)?;
        let offset = at.byte_offset.min(run.end) - run.start;
        Some(TextPosition {
            node: run.id,
            character_index: run.characters.iter().filter(|c| **c < offset).count(),
        })
    }

    /// The text around the caret and on the screen: all of a long book would take too long.
    fn document(&mut self, frame: &UiFrame) {
        let ctrl = self.ctrl;
        let doc = &ctrl.doc;
        let caret = doc.selection.head.paragraph;
        let pages = &ctrl.layout.pages;
        let has = |lines: &[PlacedLine]| lines.iter().any(|l| l.line.para_id == caret);
        let of_caret = pages.iter().position(|page| {
            let objects = page.texts.iter().chain(&page.turned);
            has(&page.lines)
                || has(&page.table_lines)
                || has(&page.note_lines)
                || has(&page.header_lines)
                || has(&page.footer_lines)
                || objects.into_iter().any(|t| has(&t.lines))
        });
        let canvas = frame.canvas_rect;
        let mut chosen: Vec<(usize, [f32; 4])> = Vec::new();
        for (n, [x, y, w, h]) in ctrl.page_rects() {
            let near = of_caret.is_some_and(|c| n.abs_diff(c) <= 1);
            let seen = y < canvas.y + canvas.h && y + h > canvas.y;
            if near || seen {
                chosen.push((n, [x, y, w, h]));
            }
        }
        let dpi = ctrl.effective_dpi();
        let mut lines: HashMap<NodeId, Vec<Line<'_>>> = HashMap::new();
        let mut order: Vec<NodeId> = Vec::new();
        let kind = of_caret.map_or(Kind::Body, |n| Kind::of(&pages[n], caret));
        for (n, [left, top, ..]) in &chosen {
            let Some(page) = pages.get(*n) else {
                continue;
            };
            for (line, turned) in kind.lines(page, caret) {
                let at = (!turned).then(|| {
                    let x = left + line.x.to_px_f32(dpi);
                    [x, top + line.y.to_px_f32(dpi)]
                });
                let own = lines.entry(line.line.para_id).or_insert_with(|| {
                    order.push(line.line.para_id);
                    Vec::new()
                });
                if own
                    .iter()
                    .all(|l| l.line.line.byte_start != line.line.byte_start)
                {
                    own.push(Line { line, at });
                }
            }
        }
        for own in lines.values_mut() {
            own.sort_by_key(|l| l.line.line.byte_start);
        }
        let mut node = Node::new(Role::MultilineTextInput);
        node.set_label(Translator::t(ctrl.locale, "canvas.label"));
        node.set_bounds(bounds(canvas));
        for action in [
            Action::Focus,
            Action::SetTextSelection,
            Action::ReplaceSelectedText,
        ] {
            node.add_action(action);
        }
        if ctrl.read_only_file {
            node.set_read_only();
        }
        let mut children = Vec::new();
        if kind == Kind::Body {
            for section in &doc.sections {
                self.blocks(&section.blocks, &mut lines, dpi, &mut children);
            }
        }
        // What is not in the body, such as a header
        for para in order {
            if let Some(own) = lines.remove(&para) {
                children.push(self.paragraph(para, &own, dpi));
            }
        }
        let on_pages: HashSet<usize> = chosen.iter().map(|c| c.0).collect();
        for float in doc.floats.values() {
            let placed = pages.iter().filter(|p| on_pages.contains(&p.page_index));
            let mut placed = placed.flat_map(|p| p.floats.iter().map(move |f| (p.page_index, f)));
            let Some((page, place)) = placed.find(|(_, f)| f.float_id == float.id) else {
                continue;
            };
            let id = id_of("object", float.id);
            let mut node = Node::new(Role::Image);
            let alt = float.alt();
            node.set_label(if alt.is_empty() {
                "Picture or shape"
            } else {
                alt
            });
            if let Some((_, [left, top, ..])) = chosen.iter().find(|c| c.0 == page) {
                let px = |t: Twip| t.to_px_f32(dpi);
                let r = place.rect;
                let r = UiRect::new(left + px(r.x), top + px(r.y), px(r.width), px(r.height));
                node.set_bounds(bounds(r));
            }
            children.push(id);
            self.nodes.push((id, node));
        }
        node.set_children(children);
        let selection = doc.selection;
        if let (Some(anchor), Some(focus)) = (
            self.position(selection.anchor)
                .or_else(|| self.far_end(doc, selection)),
            self.position(selection.head),
        ) {
            node.set_text_selection(TextSelection { anchor, focus });
        }
        self.nodes.push((DOCUMENT, node));
    }

    /// Stands in for the start of a selection that is too far away: the first or last character.
    fn far_end(&self, doc: &Document, selection: Selection) -> Option<TextPosition> {
        let order = doc.all_editable_paragraph_ids();
        let place = |pos: DocPos| order.iter().position(|id| *id == pos.paragraph);
        if place(selection.anchor) < place(selection.head) {
            return Some(TextPosition {
                node: self.runs.first()?.id,
                character_index: 0,
            });
        }
        let last = self.runs.last()?;
        Some(TextPosition {
            node: last.id,
            character_index: last.characters.len(),
        })
    }

    fn blocks(
        &mut self,
        blocks: &[Block],
        lines: &mut HashMap<NodeId, Vec<Line<'_>>>,
        dpi: f32,
        out: &mut Vec<Id>,
    ) {
        for block in blocks {
            match block {
                Block::Paragraph(id) => {
                    if let Some(own) = lines.remove(id) {
                        out.push(self.paragraph(*id, &own, dpi));
                    }
                }
                Block::Table(id) => self.table(*id, lines, dpi, out),
            }
        }
    }

    fn table(
        &mut self,
        id: NodeId,
        lines: &mut HashMap<NodeId, Vec<Line<'_>>>,
        dpi: f32,
        out: &mut Vec<Id>,
    ) {
        let Some(table) = self.ctrl.doc.tables.get(&id) else {
            return;
        };
        let mut rows = Vec::new();
        for (r, row) in table.rows.iter().enumerate() {
            let mut cells = Vec::new();
            for (c, cell) in row.cells.iter().enumerate() {
                let cell: &TableCell = cell;
                let mut own = Vec::new();
                self.blocks(&cell.blocks, lines, dpi, &mut own);
                if own.is_empty() {
                    continue;
                }
                let mut node = Node::new(Role::Cell);
                node.set_row_index(r);
                node.set_column_index(c);
                node.set_children(own);
                let id = id_of("cell", (id.0, r, c));
                self.nodes.push((id, node));
                cells.push(id);
            }
            if cells.is_empty() {
                continue;
            }
            let mut node = Node::new(Role::Row);
            node.set_row_index(r);
            node.set_children(cells);
            let id = id_of("row", (id.0, r));
            self.nodes.push((id, node));
            rows.push(id);
        }
        if rows.is_empty() {
            return;
        }
        let mut node = Node::new(Role::Table);
        node.set_row_count(table.rows.len());
        node.set_column_count(table.rows.iter().map(|r| r.cells.len()).max().unwrap_or(0));
        node.set_children(rows);
        let id = id_of("table", id.0);
        self.nodes.push((id, node));
        out.push(id);
    }

    fn paragraph(&mut self, id: NodeId, lines: &[Line<'_>], dpi: f32) -> Id {
        let doc = &self.ctrl.doc;
        let node_id = id_of("paragraph", id.0);
        let level = doc
            .resolve_paragraph_props(id)
            .and_then(|p| p.outline_level);
        let marker = lines.iter().find_map(|l| l.line.line.list_marker.as_ref());
        let mut node = Node::new(match (level, marker) {
            (Some(_), _) => Role::Heading,
            (None, Some(_)) => Role::ListItem,
            _ => Role::Paragraph,
        });
        if let Some(level) = level {
            node.set_level(usize::from(level) + 1);
            if let Some(para) = doc.paragraph(id) {
                node.set_label(para.plain_text());
            }
        }
        let mut children = Vec::new();
        if let Some(marker) = marker {
            let id = id_of("marker", id.0);
            let mut node = Node::new(Role::ListMarker);
            node.set_label(marker.text.as_str());
            self.nodes.push((id, node));
            children.push(id);
        }
        let Some(para) = doc.paragraph(id) else {
            return node_id;
        };
        let text = para.plain_text();
        for line in lines {
            children.push(self.line(id, &text, line, dpi));
        }
        for (n, run) in para.runs.iter().enumerate() {
            if let InlineKind::InlineImage { alt, .. } = &run.content {
                let id = id_of("picture", (id.0, n));
                let mut node = Node::new(Role::Image);
                node.set_label(if alt.is_empty() { "Picture" } else { alt });
                self.nodes.push((id, node));
                children.push(id);
            }
        }
        node.set_children(children);
        self.nodes.push((node_id, node));
        node_id
    }

    fn line(&mut self, para: NodeId, text: &str, placed: &Line<'_>, dpi: f32) -> Id {
        let line = &placed.line.line;
        let fit = |at: usize| (0..=at.min(text.len())).rfind(|n| text.is_char_boundary(*n));
        let start = fit(line.byte_start).unwrap_or(0);
        let end = fit(line.byte_end).unwrap_or(0).max(start);
        let mut value = text[start..end].to_string();
        let mut characters: Vec<usize> = Vec::new();
        let mut lengths: Vec<u8> = Vec::new();
        for (at, letter) in value.grapheme_indices(true) {
            characters.push(at);
            lengths.push(u8::try_from(letter.len()).unwrap_or(u8::MAX));
        }
        let mut words = Vec::new();
        let mut after_space = false;
        for (n, at) in characters.iter().enumerate() {
            let space = value[*at..].starts_with(char::is_whitespace);
            if !space && after_space {
                words.extend(u8::try_from(n));
            }
            after_space = space;
        }
        if end == text.len() {
            // Paragraphs end with a line break, as readers expect it.
            characters.push(value.len());
            lengths.push(1);
            value.push('\n');
        }
        let id = id_of("line", (para.0, start));
        let mut node = Node::new(Role::TextRun);
        let slots = || {
            line.spans
                .iter()
                .flat_map(|s| s.glyphs.iter().map(move |g| (s, g)))
        };
        if let Some([x, y]) = placed.at {
            let px = |t: Twip| t.to_px_f32(dpi);
            let h = px(line.height);
            let width = px(line.content_width);
            node.set_bounds(bounds(UiRect::new(x + px(line.x_start), y, width, h)));
            let one_way = !line.spans.iter().any(|s| s.is_rtl);
            if one_way {
                let mut known: BTreeMap<usize, (f32, f32)> = BTreeMap::new();
                for (span, glyph) in slots() {
                    let from = px(span.x + glyph.x_offset - line.x_start);
                    let place = known.entry(glyph.byte_start).or_insert((from, 0.0));
                    place.1 = place.1.max(px(glyph.advance));
                }
                let mut at = 0.0;
                let (mut starts, mut widths) = (Vec::new(), Vec::new());
                for offset in &characters {
                    let (from, wide) = known.get(&(start + offset)).copied().unwrap_or((at, 0.0));
                    starts.push(from);
                    widths.push(wide);
                    at = from + wide;
                }
                node.set_character_positions(starts);
                node.set_character_widths(widths);
            }
        }
        if line.spans.iter().any(|s| s.is_rtl) {
            node.set_text_direction(TextDirection::RightToLeft);
        }
        node.set_value(value);
        node.set_character_lengths(lengths);
        node.set_word_starts(words);
        self.nodes.push((id, node));
        self.runs.push(Run {
            id,
            paragraph: para,
            start,
            end,
            characters,
        });
        id
    }
}

struct Line<'a> {
    line: &'a PlacedLine,
    /// The corner of the line in the window, if it is not turned.
    at: Option<[f32; 2]>,
}

/// The part of a page that the caret is in.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Kind {
    Body,
    Margins,
    Notes,
    Object(u32),
}

impl Kind {
    fn of(page: &LayoutPage, caret: NodeId) -> Self {
        let has = |lines: &[PlacedLine]| lines.iter().any(|l| l.line.para_id == caret);
        if has(&page.header_lines) || has(&page.footer_lines) {
            return Self::Margins;
        }
        if has(&page.note_lines) {
            return Self::Notes;
        }
        let object = page.texts.iter().find(|t| has(&t.lines));
        object.map_or(Self::Body, |t| Self::Object(t.float_id))
    }

    /// The lines and whether they are turned or in an object.
    fn lines(self, page: &LayoutPage, caret: NodeId) -> Vec<(&PlacedLine, bool)> {
        match self {
            Self::Body => {
                let turned = page.turned.iter().flat_map(|t| &t.lines).map(|l| (l, true));
                let own = page.lines.iter().chain(&page.table_lines);
                own.map(|l| (l, false)).chain(turned).collect()
            }
            Self::Margins => {
                let in_header = page.header_lines.iter().any(|l| l.line.para_id == caret);
                let lines = if in_header {
                    &page.header_lines
                } else {
                    &page.footer_lines
                };
                lines.iter().map(|l| (l, false)).collect()
            }
            Self::Notes => page.note_lines.iter().map(|l| (l, false)).collect(),
            Self::Object(id) => {
                let own = page.texts.iter().filter(|t| t.float_id == id);
                own.flat_map(|t| &t.lines).map(|l| (l, true)).collect()
            }
        }
    }
}
