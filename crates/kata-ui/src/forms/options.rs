//! Options of the program, and the user's own tabs and shortcuts.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::FormData;
use crate::commands::key_name;
use crate::controller::{AppController, Modifiers, RibbonTab, UiKey, UiTheme};
use crate::form::{Form, Key, Unit};
use crate::forms::FormKind;
use crate::overlays::{PaletteEntry, all_palette_commands};
use crate::screen::{SCREEN_CHOICES, Scaling, TEXT_CHOICES};
use crate::widgets::WidgetAction;

/// How the program looks at its start.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub theme: UiTheme,
    pub show_marks: bool,
    pub hide_ruler: bool,
    pub show_navigation: bool,
    pub no_spelling: bool,
    /// Zoom of new windows; 0 for 100.
    pub zoom: u16,
    /// Draws with the graphics card instead of the processor.
    pub graphics_card: bool,
    pub scaling: Scaling,
    /// Where dialogs for files start.
    pub folder: Option<PathBuf>,
}

/// Commands by the names that Tell Me shows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OwnGroup {
    pub name: String,
    pub commands: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TabSetting {
    pub name: String,
    pub hidden: bool,
    /// Made by the user; the others are those of the program.
    pub own: bool,
    pub groups: Vec<OwnGroup>,
}

/// A shortcut of the user. Without a command it only takes the usual one away.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OwnKey {
    pub keys: String,
    pub command: String,
}

/// The tabs that can be hidden and moved, in their usual order.
pub const TABS: [&str; 10] = [
    "Home",
    "Insert",
    "Draw",
    "Design",
    "Layout",
    "References",
    "Mailings",
    "Review",
    "View",
    "Developer",
];
/// As many as fit on a tab.
const MOST: usize = 24;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Row {
    Tab(usize),
    Group(usize, usize),
    Command(usize, usize, usize),
}

/// The tabs as the user wants them. Tabs that came with a newer version are at the end.
pub(crate) fn all_tabs(kept: &[TabSetting]) -> Vec<TabSetting> {
    let mut tabs: Vec<TabSetting> = kept
        .iter()
        .filter(|t| t.own || TABS.contains(&t.name.as_str()))
        .cloned()
        .collect();
    for name in TABS {
        if !tabs.iter().any(|t| !t.own && t.name == name) {
            tabs.push(TabSetting {
                name: name.into(),
                ..TabSetting::default()
            });
        }
    }
    tabs
}

fn rows(tabs: &[TabSetting]) -> Vec<(Row, String)> {
    let mut out = Vec::new();
    for (t, tab) in tabs.iter().enumerate() {
        let sign = if tab.hidden { "[ ]" } else { "[x]" };
        let own = if tab.own { " (Custom)" } else { "" };
        out.push((Row::Tab(t), format!("{sign} {}{own}", tab.name)));
        for (g, group) in tab.groups.iter().enumerate() {
            out.push((Row::Group(t, g), format!("        {}", group.name)));
            for (c, command) in group.commands.iter().enumerate() {
                let label = format!("                {command}");
                out.push((Row::Command(t, g, c), label));
            }
        }
    }
    out
}

pub(crate) fn entry_named(title: &str) -> Option<PaletteEntry> {
    let all = all_palette_commands().into_iter();
    all.into_iter().find(|e| e.title == title)
}

fn titles(search: &str) -> Vec<String> {
    let wanted = search.trim().to_lowercase();
    let mut all: Vec<String> = all_palette_commands()
        .iter()
        .map(|e| e.title.to_string())
        .filter(|t| t.to_lowercase().contains(&wanted))
        .collect();
    all.sort_by_key(|t| t.to_lowercase());
    all.dedup();
    all
}

impl AppController {
    /// What the options say about the window.
    pub(crate) fn use_look(&mut self) {
        let look = &self.settings.look;
        self.theme = look.theme;
        self.show_formatting_marks = look.show_marks;
        self.show_ruler = !look.hide_ruler;
        self.show_navigation_pane = look.show_navigation;
        self.spellcheck_enabled = !look.no_spelling;
        if look.zoom > 0 {
            self.zoom_percent = look.zoom.clamp(10, 500);
        }
    }

    fn tabs_that_show(&self) -> Vec<RibbonTab> {
        let all = all_tabs(&self.settings.ribbon);
        let shown = all.iter().enumerate().filter(|(_, t)| !t.hidden);
        shown
            .map(|(n, t)| {
                if t.own {
                    RibbonTab::Own(n as u8)
                } else {
                    crate::widgets::usual_tab(&t.name).0
                }
            })
            .collect()
    }

    /// Tabs that come and go by themselves are never hidden.
    pub(crate) fn is_hidden_tab(&self, tab: RibbonTab) -> bool {
        if let RibbonTab::Own(_) = tab {
            return !self.tabs_that_show().contains(&tab);
        }
        !self.settings.ribbon.is_empty()
            && TABS.iter().any(|t| crate::widgets::usual_tab(t).0 == tab)
            && !self.tabs_that_show().contains(&tab)
    }

    pub(crate) fn first_tab(&self) -> RibbonTab {
        let shown = self.tabs_that_show();
        if shown.contains(&RibbonTab::Home) {
            return RibbonTab::Home;
        }
        shown.first().copied().unwrap_or_default()
    }

    pub(crate) fn use_theme_look(&mut self, theme: UiTheme) {
        self.theme = theme;
        self.settings.look.theme = theme;
        self.save_settings();
    }

    pub(super) fn options_form(&self) -> Form {
        let s = &self.settings;
        let mut f = Form::new(FormKind::Options, "Options", 560.0);
        f.tab("General");
        f.title("Personalize your copy of Kata");
        f.text("name", "User name:", 6, self.doc.track_author.clone());
        let themes = ["Light", "Dark", "Dark with Dark Pages", "High Contrast"];
        f.pick("theme", "Theme:", 6, themes, Some(self.theme as usize));
        f.title("Start");
        f.number(
            "zoom",
            "Zoom of new windows:",
            6,
            Unit::Percent,
            if s.look.zoom == 0 {
                Some(100.0)
            } else {
                Some(f64::from(s.look.zoom))
            },
            10.0,
            (10.0, 500.0),
        );
        f.tab("Display");
        f.title("Page display");
        f.check("ruler", "Show rulers", 12, Some(self.show_ruler));
        f.check(
            "navigation",
            "Show the Navigation pane",
            12,
            Some(self.show_navigation_pane),
        );
        f.title("Always show these on the screen");
        f.check(
            "marks",
            "Formatting marks",
            12,
            Some(self.show_formatting_marks),
        );
        f.title("Drawing");
        f.check(
            "graphics_card",
            "Use the graphics card (GPU) to draw the windows",
            12,
            Some(s.look.graphics_card),
        );
        f.note(self.graphics.describe());
        f.tab("Scaling");
        f.title("Screen scaling");
        let now = s.look.scaling;
        let percent = |p: &u16| format!("{p}%");
        let (system, used) = self.scales;
        let system = (system * 100.0).round();
        let automatic = format!("Automatic: as the system says ({system}%)");
        let screens = std::iter::once(automatic).chain(SCREEN_CHOICES.iter().map(percent));
        let chosen = match now.screen {
            0 => Some(0),
            p => SCREEN_CHOICES.iter().position(|c| *c == p).map(|n| n + 1),
        };
        f.pick(
            "screen_scale",
            "Size of the whole window:",
            8,
            screens,
            chosen,
        );
        f.title("Text scaling");
        let text = if now.text == 0 { 100 } else { now.text };
        let chosen = TEXT_CHOICES.iter().position(|c| *c == text);
        let texts = TEXT_CHOICES.iter().map(percent);
        f.pick(
            "text_scale",
            "Size of the ribbon, menus and dialogs:",
            8,
            texts,
            chosen,
        );
        f.note("The page keeps its size. Use the zoom to make it larger.");
        f.note(format!(
            "In use now, both together: {}%",
            (used * 100.0).round()
        ));
        f.tab("Proofing");
        f.title("When correcting spelling and grammar");
        f.check(
            "spelling",
            "Check spelling as you type",
            12,
            Some(self.spellcheck_enabled),
        );
        f.check(
            "grammar",
            "Check grammar with spelling",
            12,
            Some(!s.skip_grammar),
        );
        f.title("Change text as it is typed");
        f.button("correct", "AutoCorrect Options...", 4);
        f.tab("Save");
        f.title("Save documents");
        f.check(
            "auto",
            "Save a changed document by itself (AutoSave)",
            12,
            Some(s.auto_save),
        );
        f.check(
            "versions",
            "Keep the version before each time a document is saved",
            12,
            Some(!s.forget_versions),
        );
        let folder = s.look.folder.as_ref().map(|p| p.display().to_string());
        f.text(
            "folder",
            "Folder that file dialogs start in:",
            12,
            folder.unwrap_or_default(),
        );
        f.note("Empty for the folder Documents");
        f.tab("Customize");
        f.title("Tabs and shortcuts");
        f.button("ribbon", "Customize Ribbon...", 4);
        f.button("keys", "Customize Keyboard...", 4);
        f
    }

    pub(super) fn press_in_options(&mut self, key: Key) {
        // What was changed already counts.
        let Some(mut form) = self.form.take() else {
            return;
        };
        if let Err(problem) = self.apply_options(&mut form) {
            form.error = Some(problem);
            self.form = Some(form);
            return;
        }
        self.open_form(match key {
            "correct" => FormKind::AutoCorrect,
            "ribbon" => FormKind::CustomizeRibbon,
            _ => FormKind::CustomizeKeyboard,
        });
    }

    pub(super) fn apply_options(&mut self, f: &mut Form) -> Result<(), String> {
        let folder = f.text_of("folder").trim().to_string();
        let folder = (!folder.is_empty()).then(|| PathBuf::from(&folder));
        if folder.as_ref().is_some_and(|p| !p.is_dir()) {
            return Err("There is no such folder".into());
        }
        let name = f.text_of("name").trim().to_string();
        let zoom = f.number_of("zoom").unwrap_or(100.0);
        let theme = match f.chosen("theme") {
            Some(1) => UiTheme::Dark,
            Some(2) => UiTheme::DarkPage,
            Some(3) => UiTheme::HighContrast,
            _ => UiTheme::Light,
        };
        if !name.is_empty() && name != self.doc.track_author {
            self.settings.user_name.clone_from(&name);
            self.doc.track_author = name;
        }
        let mut scaling = self.settings.look.scaling;
        // Another value from the file of the settings stays if nothing is chosen.
        if let Some(at) = f.chosen("screen_scale") {
            scaling.screen = at.checked_sub(1).map_or(0, |n| SCREEN_CHOICES[n]);
        }
        if let Some(at) = f.chosen("text_scale") {
            scaling.text = TEXT_CHOICES[at];
        }
        let zoom_now = self.zoom_percent;
        let s = &mut self.settings;
        s.skip_grammar = !f.is_on("grammar");
        s.auto_save = f.is_on("auto");
        s.forget_versions = !f.is_on("versions");
        let moved = s.look.folder != folder;
        s.look = Look {
            theme,
            show_marks: f.is_on("marks"),
            hide_ruler: !f.is_on("ruler"),
            show_navigation: f.is_on("navigation"),
            no_spelling: !f.is_on("spelling"),
            zoom: zoom as u16,
            graphics_card: f.is_on("graphics_card"),
            scaling,
            folder: folder.clone(),
        };
        self.use_look();
        self.zoom_percent = zoom_now;
        if moved && folder.is_some() {
            self.last_folder = folder;
        }
        self.refresh_spellcheck();
        self.save_settings();
        Ok(())
    }

    // --- Tabs ---

    pub(super) fn ribbon_form(&self) -> Form {
        let mut f = Form::new(FormKind::CustomizeRibbon, "Customize Ribbon", 660.0);
        f.data = FormData::Ribbon(all_tabs(&self.settings.ribbon));
        f.text("search", "Search commands:", 6, "");
        f.text("name", "Name of the chosen tab or group:", 4, "");
        f.button("rename", "Rename", 2);
        f.list("commands", "", 6, 12, Vec::<String>::new(), Some(0));
        f.list("tabs", "", 6, 12, Vec::<String>::new(), Some(0));
        f.button("add", "Add >>", 3);
        f.button("remove", "<< Remove", 3);
        f.button("up", "Move Up", 3);
        f.button("down", "Move Down", 3);
        f.button("tab", "New Tab", 3);
        f.button("group", "New Group", 3);
        f.button("show", "Show/Hide Tab", 3);
        f.button("reset", "Reset All", 3);
        f.note("Commands go into your own groups. On the usual tabs these come after the others.");
        Self::sync_ribbon(&mut f, Some(Row::Tab(0)));
        f.set_options("commands", titles(""), Some(0));
        f
    }

    fn sync_ribbon(f: &mut Form, at: Option<Row>) {
        let FormData::Ribbon(tabs) = &f.data else {
            return;
        };
        let rows = rows(tabs);
        let place = match at {
            Some(row) => rows.iter().position(|r| r.0 == row),
            None => f.chosen("tabs").filter(|n| *n < rows.len()),
        };
        let place = place.unwrap_or(0);
        let row = rows[place].0;
        let own = |t: usize| tabs[t].own;
        let (name, renames, removes, adds) = match row {
            Row::Tab(t) => (tabs[t].name.clone(), own(t), own(t), true),
            Row::Group(t, g) => (tabs[t].groups[g].name.clone(), true, true, true),
            Row::Command(..) => (String::new(), false, true, true),
        };
        f.set_options("tabs", rows.into_iter().map(|r| r.1).collect(), Some(place));
        f.set_text("name", name);
        f.enable("name", renames);
        f.enable("rename", renames);
        f.enable("remove", removes);
        f.enable("add", adds);
        f.enable("group", adds);
        f.enable("show", matches!(row, Row::Tab(_)));
    }

    pub(super) fn ribbon_form_changed(f: &mut Form, key: Key) {
        match key {
            "search" => {
                let found = titles(f.text_of("search"));
                f.set_options("commands", found, Some(0));
            }
            "tabs" => Self::sync_ribbon(f, None),
            _ => {}
        }
    }

    pub(super) fn press_in_ribbon(f: &mut Form, key: Key) {
        let place = f.chosen("tabs").unwrap_or(0);
        let command = f.chosen_text("commands").map(str::to_string);
        let name = f.text_of("name").trim().to_string();
        let FormData::Ribbon(tabs) = &mut f.data else {
            return;
        };
        let Some((row, _)) = rows(tabs).get(place).cloned() else {
            return;
        };
        let (Row::Tab(t) | Row::Group(t, _) | Row::Command(t, ..)) = row;
        let mut error = None;
        let next = match key {
            "tab" => {
                let new = TabSetting {
                    name: "New Tab".into(),
                    own: true,
                    groups: vec![OwnGroup {
                        name: "New Group".into(),
                        commands: Vec::new(),
                    }],
                    hidden: false,
                };
                tabs.insert(t + 1, new);
                Row::Group(t + 1, 0)
            }
            "group" => {
                tabs[t].groups.push(OwnGroup {
                    name: "New Group".into(),
                    commands: Vec::new(),
                });
                Row::Group(t, tabs[t].groups.len() - 1)
            }
            "add" => {
                let count: usize = tabs[t].groups.iter().map(|g| g.commands.len()).sum();
                if tabs[t].groups.is_empty() {
                    tabs[t].groups.push(OwnGroup {
                        name: "New Group".into(),
                        commands: Vec::new(),
                    });
                }
                let (g, c) = match row {
                    Row::Tab(_) => (0, tabs[t].groups[0].commands.len()),
                    Row::Group(_, g) => (g, tabs[t].groups[g].commands.len()),
                    Row::Command(_, g, c) => (g, c + 1),
                };
                match command {
                    Some(_) if count >= MOST => {
                        error = Some(format!("A tab has room for {MOST} commands"));
                        row
                    }
                    Some(command) => {
                        tabs[t].groups[g].commands.insert(c, command);
                        Row::Command(t, g, c)
                    }
                    None => row,
                }
            }
            "remove" => match row {
                Row::Tab(t) => {
                    tabs.remove(t);
                    Row::Tab(t.saturating_sub(1))
                }
                Row::Group(t, g) => {
                    tabs[t].groups.remove(g);
                    Row::Tab(t)
                }
                Row::Command(t, g, c) => {
                    tabs[t].groups[g].commands.remove(c);
                    if c > 0 {
                        Row::Command(t, g, c - 1)
                    } else {
                        Row::Group(t, g)
                    }
                }
            },
            "up" | "down" => {
                let step = |n: usize, count: usize| {
                    let to = if key == "up" {
                        n.checked_sub(1)
                    } else {
                        Some(n + 1)
                    };
                    to.filter(|to| *to < count).unwrap_or(n)
                };
                match row {
                    Row::Tab(t) => {
                        let to = step(t, tabs.len());
                        tabs.swap(t, to);
                        Row::Tab(to)
                    }
                    Row::Group(t, g) => {
                        let to = step(g, tabs[t].groups.len());
                        tabs[t].groups.swap(g, to);
                        Row::Group(t, to)
                    }
                    Row::Command(t, g, c) => {
                        let commands = &mut tabs[t].groups[g].commands;
                        let to = step(c, commands.len());
                        commands.swap(c, to);
                        Row::Command(t, g, to)
                    }
                }
            }
            "show" => {
                tabs[t].hidden = !tabs[t].hidden;
                row
            }
            "rename" => {
                if name.is_empty() {
                    error = Some("Type a name first".into());
                } else {
                    match row {
                        Row::Tab(t) => tabs[t].name = name,
                        Row::Group(t, g) => tabs[t].groups[g].name = name,
                        Row::Command(..) => {}
                    }
                }
                row
            }
            _ => {
                *tabs = all_tabs(&[]);
                Row::Tab(0)
            }
        };
        Self::sync_ribbon(f, Some(next));
        f.error = error;
    }

    pub(super) fn apply_ribbon(&mut self, f: &mut Form) -> Result<(), String> {
        let FormData::Ribbon(tabs) = &f.data else {
            return Ok(());
        };
        if tabs.iter().all(|t| t.hidden) {
            return Err("At least one tab has to show".into());
        }
        self.settings.ribbon = if *tabs == all_tabs(&[]) {
            Vec::new()
        } else {
            tabs.clone()
        };
        self.save_settings();
        Ok(())
    }

    // --- Shortcuts ---

    pub(super) fn keyboard_form(&self) -> Form {
        let mut f = Form::new(FormKind::CustomizeKeyboard, "Customize Keyboard", 560.0);
        f.data = FormData::Keys(self.settings.keys.clone());
        f.text("search", "Search commands:", 12, "");
        f.list("commands", "Commands:", 12, 9, titles(""), Some(0));
        f.add("current", "", 12, crate::form::Input::Note);
        f.text("keys", "Press new shortcut keys here:", 6, "");
        f.button("assign", "Assign", 3);
        f.button("remove", "Remove", 3);
        f.add("taken", "", 9, crate::form::Input::Note);
        f.button("reset", "Reset All", 3);
        Self::sync_keyboard(&mut f);
        f
    }

    fn sync_keyboard(f: &mut Form) {
        let FormData::Keys(own) = &f.data else {
            return;
        };
        let command = f.chosen_text("commands").unwrap_or_default().to_string();
        let keys = keys_of(own, &command);
        let current = if keys.is_empty() {
            "Current keys: none".to_string()
        } else {
            format!("Current keys: {}", keys.join(", "))
        };
        let typed = f.text_of("keys").to_string();
        let taken = if typed.is_empty() {
            String::new()
        } else {
            let who = command_of(own, &typed).unwrap_or_else(|| "nothing".into());
            format!("{typed} is used for: {who}")
        };
        for (key, label) in [("current", current), ("taken", taken)] {
            if let Some(part) = f.part_mut(key) {
                part.label = label;
            }
        }
        f.enable("assign", !typed.is_empty() && !command.is_empty());
        f.enable("remove", !keys.is_empty());
    }

    pub(super) fn keyboard_form_changed(f: &mut Form, key: Key) {
        if key == "search" {
            let found = titles(f.text_of("search"));
            f.set_options("commands", found, Some(0));
        }
        Self::sync_keyboard(f);
    }

    pub(super) fn press_in_keyboard(f: &mut Form, key: Key) {
        let command = f.chosen_text("commands").unwrap_or_default().to_string();
        let typed = f.text_of("keys").to_string();
        let FormData::Keys(own) = &mut f.data else {
            return;
        };
        match key {
            "assign" => {
                own.retain(|k| k.keys != typed);
                own.push(OwnKey {
                    keys: typed,
                    command,
                });
                f.set_text("keys", "");
            }
            "remove" => {
                let usual = entry_named(&command).map_or("", |e| e.shortcut).to_string();
                own.retain(|k| k.command != command);
                if !usual.is_empty() && !own.iter().any(|k| k.keys == usual) {
                    own.push(OwnKey {
                        keys: usual,
                        command: String::new(),
                    });
                }
            }
            _ => own.clear(),
        }
        Self::sync_keyboard(f);
    }

    pub(super) fn apply_keyboard(&mut self, f: &mut Form) {
        if let FormData::Keys(own) = &f.data {
            self.settings.keys.clone_from(own);
            self.save_settings();
        }
    }

    /// Puts keys into the field for a new shortcut instead of doing what they stand for.
    pub(crate) fn catch_shortcut(&mut self, key: UiKey, mods: Modifiers) -> bool {
        let Some(form) = &mut self.form else {
            return false;
        };
        if form.kind != FormKind::CustomizeKeyboard || form.focus != Some("keys") {
            return false;
        }
        let function = matches!(key, UiKey::F(_) | UiKey::F12);
        if !function && !mods.primary() && !mods.alt {
            // Typing goes on without a shortcut, except that nothing else belongs here.
            if matches!(key, UiKey::Backspace | UiKey::Delete) {
                form.set_text("keys", "");
                Self::sync_keyboard(form);
            }
            return matches!(
                key,
                UiKey::Char(_) | UiKey::Space | UiKey::Backspace | UiKey::Delete
            );
        }
        if let Some(name) = key_name(key, mods) {
            form.set_text("keys", name);
            Self::sync_keyboard(form);
        }
        true
    }

    /// What the user wants a shortcut to do, which can be nothing at all.
    pub(crate) fn own_key(&self, key: UiKey, mods: Modifiers) -> Option<WidgetAction> {
        if self.settings.keys.is_empty() {
            return None;
        }
        let name = key_name(key, mods)?;
        let own = self.settings.keys.iter().find(|k| k.keys == name)?;
        Some(entry_named(&own.command).map_or(WidgetAction::Noop, |e| e.action))
    }
}

/// All keys of a command, those of the user first.
fn keys_of(own: &[OwnKey], command: &str) -> Vec<String> {
    let mine = own.iter().filter(|k| k.command == command);
    let mut keys: Vec<String> = mine.map(|k| k.keys.clone()).collect();
    let usual = entry_named(command).map_or("", |e| e.shortcut);
    if !usual.is_empty() && !own.iter().any(|k| k.keys == usual) {
        keys.push(usual.into());
    }
    keys
}

fn command_of(own: &[OwnKey], keys: &str) -> Option<String> {
    match own.iter().find(|k| k.keys == keys) {
        Some(own) if own.command.is_empty() => None,
        Some(own) => Some(own.command.clone()),
        None => {
            let mut all = all_palette_commands().into_iter();
            all.find(|e| e.shortcut == keys).map(|e| e.title.into())
        }
    }
}
