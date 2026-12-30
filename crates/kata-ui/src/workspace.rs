//! Several windows. Each document has one controller; the windows of a document take turns with it
//! and keep what is their own: the place, the view, the dialogs and the cursor.

use std::path::Path;

use kata_layout::{LayoutConfig, LayoutEngine};
use kata_model::{Document, Selection};

use crate::controller::{AppController, PendingConfirmAction, ViewMode};
use crate::widgets::UiRect;

pub type WindowKey = u64;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum WindowCommand {
    /// Another window of the same document
    New,
    ArrangeAll,
    /// Next to another window, or the one that comes after this. Again to end it.
    Beside(Option<WindowKey>),
    /// Both windows scroll together.
    ScrollTogether,
    ResetPlaces,
    Next,
    Switch(WindowKey),
    Close,
}

/// What a controller cannot do by itself.
#[derive(Clone, Debug, PartialEq)]
pub enum WindowRequest {
    /// Opens a document, in a window of its own if there is one in this window.
    Start(PendingConfirmAction),
    Command(WindowCommand),
}

/// What the desktop has to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Shell {
    Create(WindowKey),
    Close(WindowKey),
    Focus(WindowKey),
    Redraw(WindowKey),
    Place(WindowKey, UiRect),
    /// Back to where it was before `Place`.
    Restore(WindowKey),
}

/// Protects unsaved work while the app runs.
pub trait SessionKeeper {
    /// Called after every batch of events.
    fn sync(&mut self, ctrl: &mut AppController);
    /// Called when the user closes the document, having saved or discarded the work.
    fn finish(&mut self);
}

/// Makes what protects the work in a new window.
pub type KeeperMaker = Box<dyn FnMut(&mut AppController) -> Option<Box<dyn SessionKeeper>>>;

macro_rules! own_state {
    ($($field:ident: $type:ty = $first:expr;)*) => {
        /// What a window has for itself.
        struct OwnState { $($field: $type),* }

        impl OwnState {
            /// For a new window on the same document.
            fn beside(ctrl: &AppController) -> Self {
                Self { $($field: { let make: fn(&AppController) -> $type = $first; make(ctrl) }),* }
            }

            fn swap(&mut self, ctrl: &mut AppController) {
                $(std::mem::swap(&mut self.$field, &mut ctrl.$field);)*
            }
        }
    };
}

own_state! {
    viewport_width: u32 = |c| c.viewport_width;
    viewport_height: u32 = |c| c.viewport_height;
    zoom_percent: u16 = |c| c.zoom_percent;
    scroll_x_px: f32 = |c| c.scroll_x_px;
    scroll_y_px: f32 = |c| c.scroll_y_px;
    view_mode: ViewMode = |_| ViewMode::PrintLayout;
    page_flow: crate::page_view::PageFlow = |c| c.page_flow;
    split: Option<crate::page_view::Split> = |_| None;
    show_grid: bool = |c| c.show_grid;
    show_ruler: bool = |c| c.show_ruler;
    full_screen: bool = |_| false;
    paper_zoom: Option<u16> = |_| None;
    show_navigation_pane: bool = |_| false;
    nav_tab: crate::nav_pane::NavTab = |_| crate::nav_pane::NavTab::default();
    nav_scroll: f32 = |_| 0.0;
    show_comments_pane: bool = |_| false;
    comments_scroll: Option<usize> = |_| None;
    side_pane: Option<crate::side_panes::SidePane> = |_| None;
    active_tab: crate::controller::RibbonTab = |_| crate::controller::RibbonTab::Home;
    outline: crate::outline::Outline = |_| crate::outline::Outline::default();
    layout: kata_layout::LayoutSnapshot = |c| c.layout.clone();
    print_layout: Option<kata_layout::LayoutSnapshot> = |_| None;
    shown_key: crate::reading::ViewKey = |_| crate::reading::ViewKey::default();
    hover_pos: (f32, f32) = |_| (-1.0, -1.0);
    status_message: Option<String> = |_| None;
    backstage_open: bool = |_| false;
    print: Option<Box<crate::print_panel::PrintPanel>> = |_| None;
    active_popover: Option<crate::widgets::ActivePopover> = |_| None;
    context_menu: Option<crate::overlays::ContextMenuState> = |_| None;
    command_palette_open: bool = |_| false;
    inline_modal: Option<crate::widgets::InlineModalKind> = |_| None;
    modal_dialog: Option<crate::overlays::ModalDialogKind> = |_| None;
    pending_confirm: Option<PendingConfirmAction> = |_| None;
    form: Option<crate::form::Form> = |_| None;
    file_browser: Option<crate::file_panel::FileBrowserState> = |_| None;
    find_open: bool = |_| false;
}

struct Away {
    state: OwnState,
    selection: Selection,
    /// How often the text had been laid out when the window was left.
    layouts: u64,
}

struct View {
    key: WindowKey,
    doc: usize,
    /// `None` while the controller shows this window.
    away: Option<Box<Away>>,
    /// Where it was scrolled to when it was last looked at.
    scroll: (f32, f32),
    layouts: u64,
}

struct Open {
    id: usize,
    ctrl: AppController,
    keeper: Option<Box<dyn SessionKeeper>>,
}

/// Two windows next to each other.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Pair {
    left: WindowKey,
    right: WindowKey,
    together: bool,
}

pub struct Workspace {
    docs: Vec<Open>,
    views: Vec<View>,
    next: u64,
    pair: Option<Pair>,
    /// Whose clipboard and settings are the newest.
    last_doc: usize,
    settings_saved: u32,
    keepers: Option<KeeperMaker>,
    /// Prepares the controller of a new document for work on a desktop.
    prepare: fn(&mut AppController),
}

fn same_file(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

impl AppController {
    /// Nothing was opened, written or changed here.
    pub(crate) fn is_untouched(&self) -> bool {
        let first = self.doc.first_paragraph_id();
        !self.dirty_since_save
            && self.current_file.is_none()
            && self.suggested_file.is_none()
            && self.locked_file.is_none()
            && self.doc.ordered_paragraph_ids().len() == 1
            && self
                .doc
                .paragraph(first)
                .is_some_and(|p| p.runs.iter().all(|r| r.logical_len() == 0))
            && self.doc.floats.is_empty()
    }

    /// Hands something over to the workspace. Returns `false` if there is only one window.
    pub(crate) fn ask_workspace(&mut self, request: WindowRequest) -> bool {
        if self.many_windows {
            self.window_request = Some(request);
        }
        self.many_windows
    }

    pub(crate) fn run_window_command(&mut self, command: WindowCommand) {
        if !self.ask_workspace(WindowRequest::Command(command)) {
            if command == WindowCommand::Close {
                self.request_close_window();
            } else {
                self.say("Only one window can be open here");
            }
        }
    }

    /// Closes the document and leaves an empty one.
    fn close_document(&mut self) {
        let then = PendingConfirmAction::CloseDocument;
        if self.dirty_since_save {
            self.ask_to_save(then);
        } else {
            self.execute_pending_confirm(then);
        }
    }
}

impl Workspace {
    pub fn new(
        mut ctrl: AppController,
        mut keepers: Option<KeeperMaker>,
        prepare: fn(&mut AppController),
    ) -> Self {
        prepare(&mut ctrl);
        ctrl.many_windows = true;
        let keeper = keepers.as_mut().and_then(|make| make(&mut ctrl));
        let settings_saved = ctrl.settings_saved;
        let view = View {
            key: 1,
            doc: 1,
            away: None,
            scroll: (ctrl.scroll_x_px, ctrl.scroll_y_px),
            layouts: ctrl.layouts_made,
        };
        let mut space = Self {
            docs: vec![Open {
                id: 1,
                ctrl,
                keeper,
            }],
            views: vec![view],
            next: 2,
            pair: None,
            last_doc: 1,
            settings_saved,
            keepers,
            prepare,
        };
        space.name_windows();
        space
    }

    pub fn keys(&self) -> Vec<WindowKey> {
        self.views.iter().map(|v| v.key).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.views.is_empty()
    }

    fn view(&self, key: WindowKey) -> Option<usize> {
        self.views.iter().position(|v| v.key == key)
    }

    fn doc(&mut self, id: usize) -> &mut Open {
        let doc = self.docs.iter_mut().find(|d| d.id == id);
        doc.expect("a window has its document")
    }

    fn windows_of(&self, doc: usize) -> usize {
        self.views.iter().filter(|v| v.doc == doc).count()
    }

    /// The controller, showing a window. `None` for one that is closed.
    pub fn enter(&mut self, key: WindowKey) -> Option<&mut AppController> {
        let at = self.view(key)?;
        let id = self.views[at].doc;
        if let Some(mut away) = self.views[at].away.take() {
            let before = self
                .views
                .iter()
                .position(|v| v.doc == id && v.key != key && v.away.is_none());
            let ctrl = &mut self.doc(id).ctrl;
            let selection = std::mem::replace(&mut ctrl.doc.selection, away.selection);
            let layouts = std::mem::replace(&mut away.layouts, ctrl.layouts_made);
            away.selection = selection;
            away.state.swap(ctrl);
            ctrl.windows.here = key;
            ctrl.doc.clamp_selection();
            if layouts != ctrl.layouts_made {
                ctrl.rebuild_view();
            }
            if let Some(before) = before {
                self.views[before].away = Some(away);
            }
        }
        Some(&mut self.doc(id).ctrl)
    }

    /// Work that goes on by itself. Returns the windows that look different now.
    pub fn tick(&mut self) -> Vec<WindowKey> {
        let mut changed = Vec::new();
        for open in &mut self.docs {
            let fonts = open.ctrl.poll_font_downloads();
            let printing = open.ctrl.poll_printing();
            let speech = open.ctrl.poll_aloud();
            if fonts || printing || speech {
                changed.push(open.id);
            }
            match open.keeper.as_mut() {
                Some(keeper) => keeper.sync(&mut open.ctrl),
                None => drop(open.ctrl.drain_wal_records()),
            }
        }
        let views = self.views.iter().filter(|v| changed.contains(&v.doc));
        views.map(|v| v.key).collect()
    }

    /// The user wants a window gone. Asks to save if that would lose work.
    pub fn close_window(&mut self, key: WindowKey, desk: UiRect) -> Vec<Shell> {
        let Some(at) = self.view(key) else {
            return Vec::new();
        };
        if self.windows_of(self.views[at].doc) > 1 {
            return self.drop_window(key);
        }
        if let Some(ctrl) = self.enter(key) {
            ctrl.request_close_window();
        }
        self.settle(key, desk)
    }

    fn drop_window(&mut self, key: WindowKey) -> Vec<Shell> {
        let Some(at) = self.view(key) else {
            return Vec::new();
        };
        let id = self.views[at].doc;
        let other = self.views.iter().find(|v| v.doc == id && v.key != key);
        if let Some(other) = other.map(|v| v.key) {
            // The controller goes on with another window.
            self.enter(other);
        }
        if self.pair.is_some_and(|p| p.left == key || p.right == key) {
            self.pair = None;
        }
        self.views.retain(|v| v.key != key);
        if self.windows_of(id) == 0 {
            if let Some(keeper) = self.doc(id).keeper.as_mut() {
                keeper.finish();
            }
            self.docs.retain(|d| d.id != id);
        }
        self.name_windows();
        let mut out = vec![Shell::Close(key)];
        out.extend(self.views.iter().map(|v| Shell::Redraw(v.key)));
        out
    }

    /// Does what the events of a window asked for, and tells the desktop what is left to it.
    /// `desk` is the part of the screen that windows can use.
    pub fn settle(&mut self, key: WindowKey, desk: UiRect) -> Vec<Shell> {
        let mut out = Vec::new();
        let Some(at) = self.view(key) else {
            return out;
        };
        let id = self.views[at].doc;
        self.share(id);
        let Some(ctrl) = self.enter(key) else {
            return out;
        };
        if std::mem::take(&mut ctrl.should_exit) {
            return self.drop_window(key);
        }
        let request = ctrl.window_request.take();
        let layouts = ctrl.layouts_made;
        let scroll = (ctrl.scroll_x_px, ctrl.scroll_y_px);
        let view = &mut self.views[at];
        let edited = std::mem::replace(&mut view.layouts, layouts) != layouts;
        let before = std::mem::replace(&mut view.scroll, scroll);
        if edited {
            let others = self.views.iter().filter(|v| v.doc == id && v.key != key);
            out.extend(others.map(|v| Shell::Redraw(v.key)));
        }
        let moved = (scroll.0 - before.0, scroll.1 - before.1);
        if moved != (0.0, 0.0)
            && let Some(other) = self.partner(key)
        {
            if let Some(ctrl) = self.enter(other) {
                ctrl.scroll_x_px += moved.0;
                ctrl.scroll_y_px += moved.1;
                ctrl.clamp_scroll();
                let now = (ctrl.scroll_x_px, ctrl.scroll_y_px);
                if let Some(n) = self.view(other) {
                    self.views[n].scroll = now;
                }
            }
            self.enter(key);
            out.push(Shell::Redraw(other));
        }
        match request {
            Some(WindowRequest::Start(action)) => out.extend(self.start(key, action)),
            Some(WindowRequest::Command(command)) => out.extend(self.run(key, command, desk)),
            None => {}
        }
        self.name_windows();
        out
    }

    /// The window that scrolls along.
    fn partner(&self, key: WindowKey) -> Option<WindowKey> {
        let pair = self.pair.filter(|p| p.together)?;
        match key {
            k if k == pair.left => Some(pair.right),
            k if k == pair.right => Some(pair.left),
            _ => None,
        }
    }

    /// The clipboard and the settings are the same in all windows.
    fn share(&mut self, id: usize) {
        if self.last_doc != id && self.docs.iter().any(|d| d.id == self.last_doc) {
            let last = self.last_doc;
            let from = &self.doc(last).ctrl;
            let clipboard = from.clipboard.clone();
            let objects = from.copied_objects.clone();
            let cells = from.copied_cells.clone();
            let clips = from.clips.clone();
            let to = &mut self.doc(id).ctrl;
            to.clipboard = clipboard;
            to.copied_objects = objects;
            to.copied_cells = cells;
            to.clips = clips;
        }
        self.last_doc = id;
        let known = self.settings_saved;
        let ctrl = &self.doc(id).ctrl;
        if ctrl.settings_saved != known {
            let (saved, settings) = (ctrl.settings_saved, ctrl.settings.clone());
            self.settings_saved = saved;
            for open in &mut self.docs {
                open.ctrl.settings_saved = saved;
                if open.id != id {
                    open.ctrl.settings = settings.clone();
                    open.ctrl.theme = settings.look.theme;
                }
            }
        }
    }

    fn start(&mut self, key: WindowKey, action: PendingConfirmAction) -> Vec<Shell> {
        if let PendingConfirmAction::Open(path) = &action {
            let here = self.view(key).map(|n| self.views[n].doc);
            let open = self.docs.iter().find(|d| {
                let file = d.ctrl.current_file.as_deref();
                file.is_some_and(|f| same_file(f, path))
            });
            let open = open.map(|d| d.id).filter(|id| Some(*id) != here);
            let open = self.views.iter().find(|v| Some(v.doc) == open);
            if let Some(shown) = open.map(|v| v.key) {
                if let Some(ctrl) = self.enter(key) {
                    ctrl.file_browser = None;
                    ctrl.backstage_open = false;
                }
                return vec![Shell::Focus(shown)];
            }
        }
        let Some(ctrl) = self.enter(key) else {
            return Vec::new();
        };
        let again = matches!(&action, PendingConfirmAction::Open(path)
            if ctrl.current_file.as_deref().is_some_and(|f| same_file(f, path)));
        if ctrl.is_untouched() || again {
            if ctrl.dirty_since_save {
                ctrl.file_browser = None;
                ctrl.ask_to_save(action);
            } else {
                ctrl.execute_pending_confirm(action);
            }
            return Vec::new();
        }
        let mut doc = Document::new_empty();
        ctrl.settings.apply_to(&mut doc);
        let engine = LayoutEngine::new(ctrl.layout_engine.fonts_arc(), LayoutConfig::default());
        let mut fresh = AppController::new(doc, engine);
        fresh.use_settings(ctrl.settings.clone(), ctrl.settings_path.clone());
        fresh.settings_saved = ctrl.settings_saved;
        fresh.theme = ctrl.theme;
        fresh.use_system_clipboard = ctrl.use_system_clipboard;
        fresh.last_folder.clone_from(&ctrl.last_folder);
        fresh.lost_work.clone_from(&ctrl.lost_work);
        (fresh.viewport_width, fresh.viewport_height) = (ctrl.viewport_width, ctrl.viewport_height);
        (self.prepare)(&mut fresh);
        fresh.many_windows = true;
        fresh.execute_pending_confirm(action);
        if fresh.modal_dialog == Some(crate::overlays::ModalDialogKind::Problem) {
            // The message belongs to where the file was asked for.
            let problem = fresh.problem;
            if let Some(ctrl) = self.enter(key) {
                ctrl.report_problem(problem);
            }
            return Vec::new();
        }
        if let Some(ctrl) = self.enter(key) {
            ctrl.file_browser = None;
            ctrl.backstage_open = false;
        }
        let keeper = self.keepers.as_mut().and_then(|make| make(&mut fresh));
        let id = self.docs.iter().map(|d| d.id).max().unwrap_or(0) + 1;
        let (scroll, layouts) = ((fresh.scroll_x_px, fresh.scroll_y_px), fresh.layouts_made);
        self.docs.push(Open {
            id,
            ctrl: fresh,
            keeper,
        });
        self.add_view(id, None, scroll, layouts)
    }

    fn add_view(
        &mut self,
        doc: usize,
        away: Option<Box<Away>>,
        scroll: (f32, f32),
        layouts: u64,
    ) -> Vec<Shell> {
        let key = self.next;
        self.next += 1;
        self.views.push(View {
            key,
            doc,
            away,
            scroll,
            layouts,
        });
        self.name_windows();
        vec![Shell::Create(key)]
    }

    fn run(&mut self, key: WindowKey, command: WindowCommand, desk: UiRect) -> Vec<Shell> {
        let Some(at) = self.view(key) else {
            return Vec::new();
        };
        let id = self.views[at].doc;
        match command {
            WindowCommand::New => {
                let ctrl = &self.doc(id).ctrl;
                let mut state = OwnState::beside(ctrl);
                if ctrl.view_mode != ViewMode::PrintLayout {
                    state.layout = ctrl.print_pages().clone();
                }
                let away = Away {
                    state,
                    selection: ctrl.doc.selection,
                    layouts: ctrl.layouts_made,
                };
                let (scroll, layouts) = ((ctrl.scroll_x_px, ctrl.scroll_y_px), ctrl.layouts_made);
                self.add_view(id, Some(Box::new(away)), scroll, layouts)
            }
            WindowCommand::ArrangeAll => {
                self.pair = None;
                let high = desk.h / self.views.len() as f32;
                let place = |(n, v): (usize, &View)| {
                    let top = desk.y + high * n as f32;
                    Shell::Place(v.key, UiRect::new(desk.x, top, desk.w, high))
                };
                self.views.iter().enumerate().map(place).collect()
            }
            WindowCommand::Beside(other) => {
                if let Some(pair) = self.pair.take()
                    && (other.is_none() || other == Self::other_of(pair, key))
                {
                    return vec![Shell::Restore(pair.left), Shell::Restore(pair.right)];
                }
                let after = self.views[at + 1..].iter().chain(&self.views[..at]);
                let other = other.or(after.map(|v| v.key).next());
                let Some(other) = other.filter(|o| *o != key) else {
                    self.tell(key, "Open a second window first");
                    return Vec::new();
                };
                self.pair = Some(Pair {
                    left: key,
                    right: other,
                    together: true,
                });
                self.side_by_side(desk)
            }
            WindowCommand::ScrollTogether => {
                let Some(pair) = &mut self.pair else {
                    self.tell(key, "First choose View Side by Side");
                    return Vec::new();
                };
                pair.together = !pair.together;
                self.views.iter().map(|v| Shell::Redraw(v.key)).collect()
            }
            WindowCommand::ResetPlaces => {
                if self.pair.is_none() {
                    self.tell(key, "First choose View Side by Side");
                }
                self.side_by_side(desk)
            }
            WindowCommand::Next => {
                let next = self.views[(at + 1) % self.views.len()].key;
                vec![Shell::Focus(next)]
            }
            WindowCommand::Switch(to) => match self.view(to) {
                Some(_) => vec![Shell::Focus(to)],
                None => Vec::new(),
            },
            WindowCommand::Close if self.views.len() > 1 => self.close_window(key, desk),
            WindowCommand::Close => {
                // The last window stays, with nothing in it, unless that is what it shows.
                let ctrl = &mut self.doc(id).ctrl;
                if ctrl.is_untouched() {
                    return self.drop_window(key);
                }
                ctrl.close_document();
                Vec::new()
            }
        }
    }

    fn other_of(pair: Pair, key: WindowKey) -> Option<WindowKey> {
        (pair.left == key)
            .then_some(pair.right)
            .or((pair.right == key).then_some(pair.left))
    }

    fn side_by_side(&self, desk: UiRect) -> Vec<Shell> {
        let Some(pair) = self.pair else {
            return Vec::new();
        };
        let half = desk.w * 0.5;
        vec![
            Shell::Place(pair.left, UiRect::new(desk.x, desk.y, half, desk.h)),
            Shell::Place(pair.right, UiRect::new(desk.x + half, desk.y, half, desk.h)),
        ]
    }

    fn tell(&mut self, key: WindowKey, text: &str) {
        if let Some(ctrl) = self.enter(key) {
            ctrl.say(text);
        }
    }

    /// The name of a window, with a number if its document has several.
    pub fn title(&self, key: WindowKey) -> String {
        let Some(view) = self.views.iter().find(|v| v.key == key) else {
            return String::new();
        };
        let open = self.docs.iter().find(|d| d.id == view.doc);
        let name = open.map_or(String::new(), |d| d.ctrl.display_document_title());
        let mut same = self.views.iter().filter(|v| v.doc == view.doc);
        if same.clone().count() < 2 {
            return name;
        }
        let number = same.position(|v| v.key == key).unwrap_or(0) + 1;
        match name.split_once(" \u{2022} ") {
            Some((file, state)) => format!("{file}:{number} \u{2022} {state}"),
            None => format!("{name}:{number}"),
        }
    }

    /// Every window has the names of all for its menu.
    fn name_windows(&mut self) {
        let keys = self.keys();
        let names: Vec<(WindowKey, String)> = keys.iter().map(|k| (*k, self.title(*k))).collect();
        let (pair, together) = (
            self.pair.map(|p| (p.left, p.right)),
            self.pair.is_some_and(|p| p.together),
        );
        for open in &mut self.docs {
            let shown = self
                .views
                .iter()
                .find(|v| v.doc == open.id && v.away.is_none());
            open.ctrl.windows = WindowList {
                names: names.clone(),
                here: shown.map_or(0, |v| v.key),
                pair,
                together,
            };
        }
    }

    /// Ends the app. The work was saved or discarded.
    pub fn finish(&mut self) {
        for open in &mut self.docs {
            if let Some(keeper) = open.keeper.as_mut() {
                keeper.finish();
            }
        }
    }
}

/// What a window knows about the others.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WindowList {
    pub names: Vec<(WindowKey, String)>,
    pub here: WindowKey,
    pub pair: Option<(WindowKey, WindowKey)>,
    pub together: bool,
}
