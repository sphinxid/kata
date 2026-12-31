//! What windows, menus and lists on top of the document have in common: the mouse wheel moves the
//! one on top and never the document behind it, and text fields work the same everywhere.

use kata_io::ClipboardBundle;
use kata_layout::CatalogFont;
use kata_render::UiDrawCmd;

use crate::controller::{AppController, DragMode, PendingConfirmAction, UiKey};
use crate::file_panel::BrowserLayout;
use crate::overlays::{ModalDialogKind, filtered_palette_commands};
use crate::paint::{TEXT, width};
use crate::text_field::{FieldId, TextField};
use crate::theme::WordPalette;
use crate::widgets::{
    ActivePopover, TAB_BAR_H, TITLE_BAR_H, UiRect, WidgetAction, build_word_ui_frame,
};

/// Entries that show at once.
pub(crate) const PALETTE_ROWS: usize = 10;
pub(crate) const FONT_MENU_ROWS: usize = 14;
pub(crate) const FONT_MANAGER_ROWS: usize = 8;
pub(crate) const BOOKMARK_ROWS: usize = 6;
pub(crate) const GO_TO_ROWS: usize = 4;

/// How long the list in a popup is.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PopupList {
    pub total: usize,
    pub shown: usize,
}

impl PopupList {
    pub(crate) fn last_start(self) -> usize {
        self.total.saturating_sub(self.shown)
    }
}

/// Shows which part of a list is visible, at the right edge of `track`.
pub(crate) fn draw_scroll_mark(
    cmds: &mut Vec<UiDrawCmd>,
    track: UiRect,
    list: PopupList,
    start: usize,
    pal: WordPalette,
) {
    if list.last_start() == 0 {
        return;
    }
    let part = track.h / list.total as f32;
    let h = (part * list.shown as f32).max(16.0);
    let y = track.y + (track.h - h) * start as f32 / list.last_start() as f32;
    for (y, h, color) in [(track.y, track.h, pal.divider), (y, h, pal.text_muted)] {
        cmds.push(UiDrawCmd::FillRoundedRect {
            x: track.x + track.w - 4.0,
            y,
            w: 4.0,
            h,
            radius: 2.0,
            color,
        });
    }
}

/// Where menus start that no button on the ribbon opened.
pub(crate) const USUAL_MENU_TOP: f32 = TITLE_BAR_H + TAB_BAR_H + 38.0;

impl AppController {
    /// Whether something is on top of the document that takes the mouse wheel.
    pub fn popup_open(&self) -> bool {
        self.file_browser.is_some()
            || self.backstage_open
            || self.modal_dialog.is_some()
            || self.form.is_some()
            || self.command_palette_open
            || self.context_menu.is_some()
            || self.active_popover.is_some()
    }

    /// The list in the topmost menu or dialog, if it has one that can be longer than its box.
    /// Everything drawn from [`Self::popup_start`] on has to be here, or it cannot be scrolled.
    pub fn popup_list(&self) -> Option<PopupList> {
        let list = |total, shown| Some(PopupList { total, shown });
        if self.file_browser.is_some() || self.backstage_open {
            return None;
        }
        if let Some(dialog) = self.modal_dialog {
            return match dialog {
                ModalDialogKind::FontManager => {
                    list(self.font_manager_entries().len(), FONT_MANAGER_ROWS)
                }
                ModalDialogKind::Bookmark => {
                    list(self.doc.named_bookmarks().count(), BOOKMARK_ROWS)
                }
                ModalDialogKind::GoTo => {
                    let places =
                        self.navigation_headings().len() + self.doc.named_bookmarks().count();
                    list(places, GO_TO_ROWS)
                }
                _ => None,
            };
        }
        if self.command_palette_open {
            let found = filtered_palette_commands(&self.command_palette_query);
            return list(found.len(), PALETTE_ROWS);
        }
        match self.active_popover {
            Some(ActivePopover::FontFamily) => list(self.font_menu().len(), FONT_MENU_ROWS),
            Some(ActivePopover::Control) => self.control_popup_list(),
            Some(ActivePopover::Gallery(gallery)) => {
                Some(crate::gallery::popup_list(self, gallery))
            }
            _ => None,
        }
    }

    /// The first entry that shows of the list in the open menu or dialog.
    pub fn popup_start(&self) -> usize {
        let list = self.popup_list();
        list.map_or(0, |list| self.menu_scroll.min(list.last_start()))
    }

    /// Below the button that was clicked, or where a menu usually is.
    pub(crate) fn place_for_menu(&self, x: f32, y: f32) -> (f32, f32) {
        let hits = build_word_ui_frame(self).hits;
        let button = hits.iter().rev().find(|h| h.rect.contains(x, y));
        let Some(r) = button.map(|h| h.rect).filter(|r| r.h < 80.0) else {
            return ((x - 24.0).max(4.0), USUAL_MENU_TOP);
        };
        let wide = self.viewport_width as f32;
        // An arrow on the right of a button: the menu starts below the button.
        let x = if r.w < 16.0 && r.h < 40.0 {
            r.x - 24.0
        } else {
            r.x
        };
        (x.min(wide - 230.0).max(4.0), r.y + r.h + 3.0)
    }

    /// Whole steps the mouse wheel moved. What is left over counts for the next time, because
    /// touchpads send many small movements.
    pub(crate) fn wheel_steps(&mut self, delta: f32, step: f32) -> i32 {
        if self.wheel_rest * delta < 0.0 {
            self.wheel_rest = 0.0;
        }
        self.wheel_rest += delta;
        let steps = (self.wheel_rest / step).trunc();
        self.wheel_rest -= steps * step;
        -(steps as i32)
    }

    /// Turning the mouse wheel moves what is on top.
    pub(crate) fn scroll(&mut self, delta: f32) {
        // Three rows for one notch of the wheel.
        const ROW: f32 = 16.0;
        if self.file_browser.is_some() {
            let step = self.wheel_steps(delta, ROW);
            let rows = self.browser_rows();
            if let Some(browser) = &mut self.file_browser
                && browser.question.is_none()
                && !browser.types_open
            {
                browser.scroll_by(step, rows);
            }
        } else if self.form.is_some() {
            self.scroll_form(delta);
        } else if self.backstage_open {
            if self.print.is_some() {
                self.scroll_print_page(delta);
            }
        } else if self.popup_open() {
            let step = self.wheel_steps(delta, ROW);
            self.scroll_popup(step);
        } else if self.side_pane.is_some() && self.over_right_pane() {
            let step = self.wheel_steps(delta, ROW);
            self.scroll_selection_pane(step);
        } else if self.chrome().right > 0.0 && self.over_right_pane() {
            // One comment for a notch
            let step = self.wheel_steps(delta, 48.0);
            self.scroll_comments(step);
        } else if self.over_ribbon() {
            self.turn_ribbon(-delta * 1.5);
        } else if self.over_nav_pane() {
            self.wheel_rest = 0.0;
            self.scroll_nav_pane(delta);
        } else {
            self.wheel_rest = 0.0;
            self.scroll_pages(delta, false);
        }
    }

    pub(crate) fn scroll_popup(&mut self, step: i32) {
        if let Some(list) = self.popup_list() {
            let start = self.popup_start().saturating_add_signed(step as isize);
            self.menu_scroll = start.min(list.last_start());
        }
    }

    /// Moves the command list so that the chosen entry shows.
    pub(crate) fn show_palette_entry(&mut self) {
        let at = self.command_palette_idx;
        let first = (at + 1).saturating_sub(PALETTE_ROWS);
        self.menu_scroll = self.popup_start().clamp(first, at);
    }

    /// Names in the font menu, from A to Z: usual ones, Kata's own and all installed ones.
    pub(crate) fn font_menu(&self) -> Vec<String> {
        let mut names = self.fonts().loaded_families();
        let usual = [
            "Calibri",
            "Times New Roman",
            "Arial",
            "Georgia",
            "Courier New",
        ];
        names.extend(usual.map(String::from));
        names.sort_by_cached_key(|n| n.to_lowercase());
        names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        names
    }

    /// The font menu opens at the font of the text.
    pub(crate) fn start_font_menu(&mut self) {
        let props = self.active_resolved_run_props();
        let names = self.font_menu();
        self.font_typed.clear();
        self.font_choice = names
            .iter()
            .position(|n| n.eq_ignore_ascii_case(&props.font_family));
        self.show_font_choice();
    }

    fn show_font_choice(&mut self) {
        if let Some(at) = self.font_choice {
            let first = (at + 1).saturating_sub(FONT_MENU_ROWS);
            self.menu_scroll = self.popup_start().clamp(first, at);
        }
    }

    /// Goes to the first font whose name starts with the typed letters.
    pub(crate) fn find_typed_font(&mut self) {
        let typed = self.font_typed.trim_start().to_lowercase();
        let names = self.font_menu();
        self.font_choice =
            (names.iter()).position(|n| !typed.is_empty() && n.to_lowercase().starts_with(&typed));
        if let Some(at) = self.font_choice {
            // At the top, so that the fonts with similar names show below it.
            self.menu_scroll = at;
        }
    }

    pub(crate) fn press_in_font_menu(&mut self, key: UiKey) -> bool {
        let last = self.font_menu().len().saturating_sub(1);
        match key {
            UiKey::Down => {
                let next = self.font_choice.map_or(0, |n| n + 1);
                self.font_choice = Some(next.min(last));
            }
            UiKey::Up => {
                let next = self.font_choice.map_or(0, |n| n.saturating_sub(1));
                self.font_choice = Some(next);
            }
            UiKey::Backspace => {
                self.font_typed.pop();
                self.find_typed_font();
                return true;
            }
            UiKey::Space | UiKey::Char(_) => {
                self.font_typed
                    .push(if let UiKey::Char(c) = key { c } else { ' ' });
                self.find_typed_font();
                return true;
            }
            UiKey::Enter => {
                let name = self
                    .font_choice
                    .and_then(|n| self.font_menu().into_iter().nth(n));
                match name {
                    Some(name) => {
                        self.dispatch_widget_action(WidgetAction::SetFontFamily(name), 0.0, 0.0);
                    }
                    None => self.active_popover = None,
                }
                return true;
            }
            _ => return false,
        }
        self.show_font_choice();
        true
    }

    /// Fonts of the chosen group in the font manager.
    pub(crate) fn font_manager_entries(&self) -> Vec<&'static CatalogFont> {
        use kata_layout::{FONT_CATALOG, ScriptTag as S};
        let shown = |script: S| match self.font_manager_filter {
            1 => script == S::Latin,
            2 => script == S::Arabic,
            3 => matches!(script, S::CjkSc | S::CjkTc | S::Japanese | S::Korean),
            4 => matches!(
                script,
                S::Devanagari | S::Thai | S::Hebrew | S::Bengali | S::Tamil | S::Symbols
            ),
            _ => true,
        };
        FONT_CATALOG.iter().filter(|f| shown(f.script)).collect()
    }

    /// Closes menus, so that a page or window can open.
    pub(crate) fn close_popups(&mut self) {
        self.active_popover = None;
        self.context_menu = None;
        self.command_palette_open = false;
        self.show_mini_toolbar = false;
        self.keytips_active = false;
        self.file_browser = None;
        self.modal_dialog = None;
        self.form = None;
        self.forms_below.clear();
    }

    /// Goes back to the document.
    pub(crate) fn close_backstage(&mut self) {
        self.backstage_open = false;
        self.print = None;
    }

    pub(crate) fn browser_rows(&self) -> usize {
        let (vw, vh) = (self.viewport_width as f32, self.viewport_height as f32);
        let browser = self.file_browser.as_ref();
        browser.map_or(1, |_| BrowserLayout::new(vw, vh).rows)
    }

    /// Letters choose an entry of the File menu.
    pub(crate) fn press_file_menu_letter(&mut self, letter: &str) {
        let letter = letter.to_ascii_lowercase();
        let entry = crate::widgets::file_menu();
        let entry = entry.into_iter().find(|e| e.letter == letter);
        if let Some(entry) = entry {
            self.dispatch_widget_action(entry.action, 0.0, 0.0);
        }
    }

    fn active_field(&mut self) -> Option<(FieldId, &mut TextField)> {
        if let Some(browser) = &mut self.file_browser {
            browser.active_field()
        } else if let Some(form) = &mut self.form {
            form.active_field()
        } else if self.backstage_open {
            self.print.as_mut()?.active_field()
        } else {
            None
        }
    }

    fn clipboard_text(&self) -> String {
        let system = || {
            let bundle = kata_io::read_system_clipboard().ok()?;
            Some(bundle.plain_text).filter(|text| !text.is_empty())
        };
        let own = || self.clipboard.as_ref().map(|c| c.plain_text.clone());
        let text = if self.use_system_clipboard {
            system().or_else(own)
        } else {
            own()
        };
        text.unwrap_or_default()
    }

    /// Copies, cuts or pastes in the text field that is being typed in.
    pub(crate) fn edit_field_with_clipboard(&mut self, key: UiKey) -> bool {
        let UiKey::Char(letter) = key else {
            return false;
        };
        let letter = letter.to_ascii_lowercase();
        if !matches!(letter, 'c' | 'x' | 'v') {
            return false;
        }
        if self.file_browser.is_none()
            && let Some(form) = &mut self.form
            && let Some(key) = form.focus
            && let Some(grid) = form.grid_mut(key)
            && letter != 'v'
            && let Some(text) = grid.copy_cells(letter == 'x')
        {
            self.store_clipboard(ClipboardBundle::from_plain_text(&text));
            self.sheet_cell_changed();
            return true;
        }
        if let Some((id, field)) = self.active_field() {
            if letter == 'v' {
                let text = self.clipboard_text();
                if let Some(form) = self.form.as_mut().filter(|_| self.file_browser.is_none())
                    && let Some(key) = form.focus
                    && form
                        .grid_mut(key)
                        .is_some_and(|g| g.paste_cells(&text) || g.paste(&text))
                {
                    self.form_changed(key);
                    return true;
                }
                if let Some((id, field)) = self.active_field() {
                    field.insert(text.trim_end_matches(['\r', '\n']));
                    self.field_edited(id);
                }
                return true;
            }
            let copied = field.selected_text().to_string();
            if letter == 'x' {
                field.insert("");
                self.field_edited(id);
            }
            if !copied.is_empty() {
                self.store_clipboard(ClipboardBundle::from_plain_text(&copied));
            }
            return true;
        }
        let typing = self.command_palette_open
            || self.inline_modal.is_some()
            || self.find_open
            || matches!(
                self.modal_dialog,
                Some(
                    ModalDialogKind::GoTo
                        | ModalDialogKind::Bookmark
                        | ModalDialogKind::FilePassword
                )
            );
        if letter == 'v' && typing && self.file_browser.is_none() && !self.backstage_open {
            let text = self.clipboard_text().replace(['\r', '\n'], " ");
            self.route_text_input(text.trim_end(), 0, false);
            return true;
        }
        false
    }

    fn field_edited(&mut self, id: FieldId) {
        if let FieldId::Form(key) | FieldId::Line(key, _) = id {
            self.form_typed(key);
        }
    }

    /// The place in the text of a field that is `x` pixels from its start.
    fn offset_in_field(&self, text: &str, x: f32) -> usize {
        let font = self.fonts().resolve_font("Liberation Sans", false, false);
        let mut pen = 0.0;
        for (at, c) in text.char_indices() {
            let advance = width(self.fonts(), font, TEXT, c.encode_utf8(&mut [0; 4]));
            if x < pen + advance * 0.5 {
                return at;
            }
            pen += advance;
        }
        text.len()
    }

    fn field_text(&mut self, id: FieldId) -> Option<&mut TextField> {
        if let FieldId::Form(key) | FieldId::Line(key, _) = id {
            return self.form.as_mut()?.field(key);
        }
        match (id, &mut self.file_browser, &mut self.print) {
            (FieldId::FileName, Some(browser), _) => Some(&mut browser.name),
            (FieldId::FolderName, Some(browser), _) => browser.new_folder.as_mut(),
            (id, None, Some(panel)) => panel.field(id),
            _ => None,
        }
    }

    /// Where a line of a field starts, and its text. Most fields only have one.
    fn line_of(&mut self, id: FieldId) -> Option<(usize, String)> {
        let field = self.field_text(id)?;
        Some(match id {
            FieldId::Line(_, n) => {
                let (start, line) = field.line(n);
                (start, line.to_string())
            }
            _ => (0, field.text().to_string()),
        })
    }

    /// One click places the cursor, two select a word and three everything.
    pub(crate) fn click_field(&mut self, id: FieldId, x: f32) {
        if let Some(browser) = &mut self.file_browser {
            if id == FieldId::FileName {
                browser.focus = crate::file_panel::BrowserFocus::Name;
                browser.new_folder = None;
            }
        } else if let (FieldId::Form(key) | FieldId::Line(key, _), Some(form)) =
            (id, &mut self.form)
        {
            (form.focus, form.open) = (Some(key), None);
        } else if let Some(panel) = &mut self.print {
            panel.focus = Some(id);
            panel.open_list = None;
        }
        let Some((start, text)) = self.line_of(id) else {
            return;
        };
        let at = start + self.offset_in_field(&text, x);
        let (clicks, extend) = (self.clicks, self.held_modifiers.shift);
        if clicks < 2 {
            self.drag_mode = DragMode::Field(id);
        }
        if let Some(field) = self.field_text(id) {
            match clicks {
                2 => field.select_word_at(at),
                3 => field.select_all(),
                _ => field.place_cursor(at, extend),
            }
        }
    }

    pub(crate) fn drag_in_field(&mut self, id: FieldId, x: f32) {
        let frame = build_word_ui_frame(self);
        let start = frame.hits.iter().rev().find_map(|hit| match hit.action {
            WidgetAction::ClickField { id: field, text_x } if field == id => Some(text_x),
            _ => None,
        });
        if let (Some(start), Some((line, text))) = (start, self.line_of(id)) {
            let at = line + self.offset_in_field(&text, x - start);
            if let Some(field) = self.field_text(id) {
                field.place_cursor(at, true);
            }
        }
    }

    pub(crate) fn drag_file_list(&mut self, y: f32, top: f32, height: f32) {
        let rows = self.browser_rows();
        self.drag_mode = DragMode::FileList { top, height };
        if let Some(browser) = &mut self.file_browser {
            browser.scroll_to((y - top) / height.max(1.0), rows);
        }
    }

    /// Whether giving up on a dialog also gives up on closing the window or opening a file.
    pub(crate) fn cancel_file_browser(&mut self) {
        self.file_browser = None;
        if let Some(PendingConfirmAction::CloseWindow | PendingConfirmAction::CloseDocument) =
            self.pending_confirm.take()
        {
            self.say("Kata stays open because the document was not saved");
        }
    }
}
