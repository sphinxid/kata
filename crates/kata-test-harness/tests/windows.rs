//! Several windows, and what the user can set up: options, tabs and shortcuts.

use kata_render::UiDrawCmd;
use kata_ui::form::{FormAction, Input};
use kata_ui::forms::FormKind;
use kata_ui::page_view::ViewCommand;
use kata_ui::widgets::{UiRect, build_word_ui_frame};
use kata_ui::workspace::{Shell, WindowCommand, WindowKey, Workspace};
use kata_ui::{
    AppController, Modifiers, RibbonTab, StarterTemplate, UiEvent, UiKey, UiTheme, ViewMode,
    WidgetAction, WordCommand,
};

const DESK: UiRect = UiRect {
    x: 0.0,
    y: 0.0,
    w: 1600.0,
    h: 900.0,
};

fn blank() -> AppController {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.use_system_clipboard = false;
    ctrl
}

fn space(ctrl: AppController) -> Workspace {
    Workspace::new(ctrl, None, |ctrl| ctrl.use_system_clipboard = false)
}

fn type_text(ctrl: &mut AppController, text: &str) {
    ctrl.handle_event(UiEvent::TextInput {
        text: text.into(),
        timestamp_ms: 0,
    });
}

fn press_with(ctrl: &mut AppController, key: UiKey, mods: Modifiers) {
    ctrl.handle_event(UiEvent::KeyDown {
        key,
        mods,
        timestamp_ms: 0,
    });
}

fn press(ctrl: &mut AppController, key: UiKey) {
    press_with(ctrl, key, Modifiers::default());
}

fn act(ctrl: &mut AppController, action: WidgetAction) {
    ctrl.dispatch_widget_action(action, 0.0, 0.0);
}

fn window(space: &mut Workspace, key: WindowKey, command: WindowCommand) -> Vec<Shell> {
    act(
        space.enter(key).expect("is open"),
        WidgetAction::Word(WordCommand::Window(command)),
    );
    space.settle(key, DESK)
}

fn text(ctrl: &AppController) -> String {
    let ids = ctrl.doc.ordered_paragraph_ids();
    let all = ids.iter().filter_map(|id| ctrl.doc.paragraph(*id));
    all.map(|p| p.plain_text() + "\n").collect()
}

fn long() -> AppController {
    let mut ctrl = blank();
    for n in 0..60 {
        type_text(
            &mut ctrl,
            &format!("Paragraph {n}. {}", "Some words to fill lines. ".repeat(12)),
        );
        press(&mut ctrl, UiKey::Enter);
    }
    ctrl.doc.selection =
        kata_model::Selection::caret(kata_model::DocPos::body(ctrl.doc.first_paragraph_id(), 0));
    ctrl.ensure_caret_visible();
    ctrl
}

#[test]
fn two_windows_show_one_document() {
    let mut space = space(long());
    assert_eq!(space.title(1), "Document1.docx • Modified");
    assert_eq!(
        window(&mut space, 1, WindowCommand::New),
        [Shell::Create(2)]
    );
    assert_eq!(space.title(1), "Document1.docx:1 • Modified");
    assert_eq!(space.title(2), "Document1.docx:2 • Modified");

    for (key, end) in [(1, ":1"), (2, ":2")] {
        let frame = build_word_ui_frame(space.enter(key).expect("is open"));
        let title = frame.front.iter().any(|c| {
            matches!(c, UiDrawCmd::Text { text, .. } if text.starts_with(&format!("Document1.docx{end}")))
        });
        assert!(title, "the title bar has the number {end}");
    }

    // Each has its own view, place and cursor.
    let second = space.enter(2).expect("is open");
    second.handle_event(UiEvent::Resize {
        width: 900,
        height: 700,
    });
    press_with(
        second,
        UiKey::End,
        Modifiers {
            ctrl: true,
            ..Modifiers::default()
        },
    );
    act(second, WidgetAction::SetViewMode(ViewMode::Draft));
    let place = second.scroll_y_px;
    let cursor = second.doc.selection;
    assert!(place > 1000.0);
    space.settle(2, DESK);
    let first = space.enter(1).expect("is open");
    assert_eq!(first.view_mode, ViewMode::PrintLayout);
    assert!(first.scroll_y_px < 200.0);
    assert_ne!(first.doc.selection, cursor);

    // What is typed in one shows in the other.
    type_text(first, "New start. ");
    let orders = space.settle(1, DESK);
    assert!(orders.contains(&Shell::Redraw(2)), "{orders:?}");
    let second = space.enter(2).expect("is open");
    assert_eq!(second.view_mode, ViewMode::Draft);
    assert_eq!(second.doc.selection, cursor);
    assert!(text(second).starts_with("New start. Paragraph 0"));
    let shown = &second.layout.pages[0].lines[0].line;
    assert!(
        shown.plain_text().starts_with("New start."),
        "laid out anew"
    );

    // One of two windows closes without a question; the last one asks.
    assert!(space.close_window(2, DESK).contains(&Shell::Close(2)));
    assert_eq!(space.keys(), [1]);
    assert_eq!(space.title(1), "Document1.docx • Modified");
    assert!(!space.close_window(1, DESK).contains(&Shell::Close(1)));
    let first = space.enter(1).expect("is open");
    assert!(first.modal_dialog.is_some());
    act(first, WidgetAction::SaveChangesDiscard);
    assert_eq!(space.settle(1, DESK), [Shell::Close(1)]);
    assert!(space.is_empty());
}

#[test]
fn the_cursor_survives_text_deleted_in_the_other_window() {
    let mut space = space(long());
    window(&mut space, 1, WindowCommand::New);
    let all = Modifiers {
        ctrl: true,
        ..Modifiers::default()
    };
    press_with(space.enter(2).expect("open"), UiKey::End, all);
    let first = space.enter(1).expect("open");
    press_with(first, UiKey::Char('a'), all);
    press(first, UiKey::Backspace);
    space.settle(1, DESK);
    let second = space.enter(2).expect("open");
    build_word_ui_frame(second);
    type_text(second, "Again");
    assert_eq!(text(second), "Again\n");
}

#[test]
fn documents_open_in_windows_of_their_own() {
    let folder = tempfile::tempdir().expect("folder");
    let (a, b) = (folder.path().join("a.docx"), folder.path().join("b.docx"));
    for path in [&a, &b] {
        let mut ctrl = blank();
        type_text(&mut ctrl, &path.file_stem().unwrap().to_string_lossy());
        assert!(ctrl.save_file_path(path));
    }
    let mut space = space(blank());
    // An empty window is used.
    space.enter(1).expect("open").request_open(a.clone());
    assert_eq!(space.settle(1, DESK), []);
    assert_eq!(space.title(1), "a.docx");
    space.enter(1).expect("open").request_open(b.clone());
    assert_eq!(space.settle(1, DESK), [Shell::Create(2)]);
    assert_eq!(space.title(2), "b.docx");
    assert_eq!(text(space.enter(1).expect("open")), "a\n");
    // A file that is open already comes to the front.
    space.enter(2).expect("open").request_open(a.clone());
    assert_eq!(space.settle(2, DESK), [Shell::Focus(1)]);
    // A file that cannot be read leaves no window behind.
    let gone = folder.path().join("gone.docx");
    space.enter(2).expect("open").request_open(gone);
    assert_eq!(space.settle(2, DESK), []);
    assert!(space.enter(2).expect("open").modal_dialog.is_some());
    act(
        space.enter(2).expect("open"),
        WidgetAction::CloseModalDialog,
    );
    // New
    act(
        space.enter(1).expect("open"),
        WidgetAction::BackstageNewTemplate(StarterTemplate::Blank),
    );
    assert_eq!(space.settle(1, DESK), [Shell::Create(3)]);

    // Copied in one, pasted in the other
    let primary = Modifiers {
        ctrl: true,
        ..Modifiers::default()
    };
    let first = space.enter(1).expect("open");
    press_with(first, UiKey::Char('a'), primary);
    press_with(first, UiKey::Char('c'), primary);
    space.settle(1, DESK);
    space.settle(3, DESK);
    let third = space.enter(3).expect("open");
    press_with(third, UiKey::Char('v'), primary);
    assert!(text(third).starts_with('a'));

    // The menu knows all of them.
    let third = space.enter(3).expect("open");
    assert_eq!(third.windows.names.len(), 3);
    assert_eq!(
        window(&mut space, 3, WindowCommand::Switch(2)),
        [Shell::Focus(2)]
    );
    assert_eq!(
        window(&mut space, 3, WindowCommand::Next),
        [Shell::Focus(1)]
    );
    let orders = window(&mut space, 1, WindowCommand::ArrangeAll);
    assert_eq!(
        orders[1],
        Shell::Place(2, UiRect::new(0.0, 300.0, 1600.0, 300.0))
    );

    // Closing the document of the last window leaves an empty one.
    window(&mut space, 1, WindowCommand::Close);
    window(&mut space, 2, WindowCommand::Close);
    assert_eq!(space.keys(), [3]);
    let third = space.enter(3).expect("open");
    act(third, WidgetAction::CloseWindow);
    space.settle(3, DESK);
    let third = space.enter(3).expect("open");
    assert!(third.modal_dialog.is_some(), "asks to save");
    act(third, WidgetAction::SaveChangesDiscard);
    assert_eq!(space.settle(3, DESK), []);
    assert_eq!(text(space.enter(3).expect("open")), "\n");
    assert!(window(&mut space, 3, WindowCommand::Close).contains(&Shell::Close(3)));
}

#[test]
fn windows_side_by_side_scroll_together() {
    let mut space = space(long());
    window(&mut space, 1, WindowCommand::New);
    let orders = window(&mut space, 1, WindowCommand::Beside(None));
    assert_eq!(
        orders,
        [
            Shell::Place(1, UiRect::new(0.0, 0.0, 800.0, 900.0)),
            Shell::Place(2, UiRect::new(800.0, 0.0, 800.0, 900.0)),
        ]
    );
    let place = |space: &mut Workspace, key| space.enter(key).expect("open").scroll_y_px;
    let (one, two) = (place(&mut space, 1), place(&mut space, 2));
    let scroll = |space: &mut Workspace, key| {
        let ctrl = space.enter(key).expect("open");
        ctrl.handle_event(UiEvent::PointerMove { x: 600.0, y: 500.0 });
        ctrl.handle_event(UiEvent::Scroll { delta_y: -300.0 });
        space.settle(key, DESK)
    };
    assert!(scroll(&mut space, 1).contains(&Shell::Redraw(2)));
    assert_eq!(place(&mut space, 1), one + 300.0);
    assert_eq!(place(&mut space, 2), two + 300.0);
    scroll(&mut space, 2);
    assert_eq!(place(&mut space, 1), one + 600.0);
    // Each by itself
    window(&mut space, 1, WindowCommand::ScrollTogether);
    scroll(&mut space, 1);
    assert_eq!(place(&mut space, 2), two + 600.0);
    let orders = window(&mut space, 1, WindowCommand::Beside(None));
    assert_eq!(orders, [Shell::Restore(1), Shell::Restore(2)]);
}

fn open(ctrl: &mut AppController, kind: FormKind) {
    act(ctrl, WidgetAction::Word(WordCommand::Form(kind)));
    assert!(ctrl.form.is_some());
}

fn on_form(ctrl: &mut AppController, action: FormAction) {
    act(ctrl, WidgetAction::Form(Box::new(action)));
}

/// Types into the field above the list of commands.
fn search(ctrl: &mut AppController, words: &str) {
    let form = ctrl.form.as_mut().expect("open");
    form.set_text("search", "");
    form.focus = Some("search");
    type_text(ctrl, words);
}

#[test]
fn options_are_kept() {
    let folder = tempfile::tempdir().expect("folder");
    let path = folder.path().join("settings.json");
    let mut ctrl = blank();
    ctrl.use_settings(
        kata_ui::settings::UserSettings::default(),
        Some(path.clone()),
    );
    open(&mut ctrl, FormKind::Options);
    let form = ctrl.form.as_mut().expect("open");
    form.set_text("name", "Kim");
    form.set_text("zoom", "120%");
    form.choose("theme", 1);
    form.set_check("marks", true);
    form.set_check("ruler", false);
    form.set_check("spelling", false);
    form.set_text("folder", "/no/such/folder");
    on_form(&mut ctrl, FormAction::Ok);
    assert!(ctrl.form.as_ref().expect("still open").error.is_some());
    let form = ctrl.form.as_mut().expect("open");
    form.set_text("folder", folder.path().to_string_lossy());
    on_form(&mut ctrl, FormAction::Ok);
    assert!(ctrl.form.is_none());
    assert_eq!(ctrl.theme, UiTheme::Dark);
    assert!(ctrl.show_formatting_marks && !ctrl.show_ruler && !ctrl.spellcheck_enabled);
    assert_eq!(ctrl.doc.track_author, "Kim");

    // The next start
    let mut next = blank();
    next.use_settings(kata_ui::settings::UserSettings::load(&path), Some(path));
    assert_eq!((next.theme, next.zoom_percent), (UiTheme::Dark, 120));
    assert!(next.show_formatting_marks && !next.show_ruler && !next.spellcheck_enabled);
    assert_eq!(next.last_folder.as_deref(), Some(folder.path()));
}

#[test]
fn a_tab_of_ones_own() {
    let mut ctrl = blank();
    open(&mut ctrl, FormKind::CustomizeRibbon);
    let press_button = |ctrl: &mut AppController, key| on_form(ctrl, FormAction::Press(key));
    press_button(&mut ctrl, "tab");
    let form = ctrl.form.as_mut().expect("open");
    form.set_text("name", "Favorites");
    press_button(&mut ctrl, "rename");
    for command in ["Small Caps", "Read Mode"] {
        search(&mut ctrl, command);
        press_button(&mut ctrl, "add");
    }
    // Hide Draw.
    let form = ctrl.form.as_ref().expect("open");
    let Some(Input::List { options, .. }) = form.part("tabs").map(|p| &p.input) else {
        panic!("a list of tabs");
    };
    let draw = options.iter().position(|r| r.ends_with("Draw"));
    on_form(&mut ctrl, FormAction::Choose("tabs", draw.expect("there")));
    press_button(&mut ctrl, "show");
    on_form(&mut ctrl, FormAction::Ok);

    let frame = build_word_ui_frame(&ctrl);
    let tabs: Vec<RibbonTab> = frame
        .hits
        .iter()
        .filter_map(|h| match h.action {
            WidgetAction::SelectTab(tab) => Some(tab),
            _ => None,
        })
        .collect();
    assert!(!tabs.contains(&RibbonTab::Draw));
    let own = tabs.iter().find(|t| matches!(t, RibbonTab::Own(_)));
    act(&mut ctrl, WidgetAction::SelectTab(*own.expect("a tab")));
    let frame = build_word_ui_frame(&ctrl);
    let button = |c: WordCommand| {
        let hit = frame
            .hits
            .iter()
            .find(|h| h.action == WidgetAction::Word(c));
        hit.is_some()
    };
    assert!(button(WordCommand::SmallCaps));
    assert!(button(WordCommand::View(ViewMode::Read)));

    // Everything as it was
    open(&mut ctrl, FormKind::CustomizeRibbon);
    press_button(&mut ctrl, "reset");
    on_form(&mut ctrl, FormAction::Ok);
    assert_eq!(ctrl.settings.ribbon, []);
    assert_eq!(ctrl.shown_tab(), RibbonTab::Home);
}

/// Picks a file in the dialog that is open.
fn pick_file(ctrl: &mut AppController, path: &std::path::Path) {
    let browser = ctrl.file_browser.as_mut().expect("open");
    browser.navigate_to(path.parent().expect("a folder").to_path_buf());
    let n = browser.entries.iter().position(|e| e.path == path);
    act(
        ctrl,
        WidgetAction::FileBrowserClickEntry(n.expect("listed")),
    );
    act(ctrl, WidgetAction::FileBrowserConfirm);
}

#[test]
fn themes_are_applied_kept_in_files_and_taken_from_them() {
    use kata_ui::gallery::Gallery;
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("House Style.thmx");
    let mut ctrl = blank();
    let before = ctrl.doc.theme.clone();
    act(
        &mut ctrl,
        WidgetAction::Word(WordCommand::Gallery(Gallery::Themes)),
    );
    let themes: Vec<&str> = build_word_ui_frame(&ctrl)
        .hits
        .iter()
        .filter_map(|h| match h.action {
            WidgetAction::ApplyDesignTheme(name) => Some(name),
            _ => None,
        })
        .collect();
    assert!(themes.contains(&"Harbor"));
    act(&mut ctrl, WidgetAction::ApplyDesignTheme("Harbor"));
    assert_eq!(ctrl.doc.theme.name, "Harbor");
    assert_eq!(ctrl.doc.theme.fonts.minor_latin, "Trebuchet MS");
    let harbor = ctrl.doc.theme.colors.clone();

    ctrl.last_folder = Some(folder.path().to_path_buf());
    act(&mut ctrl, WidgetAction::Word(WordCommand::SaveTheme));
    let browser = ctrl.file_browser.as_mut().expect("open");
    browser.set_file_name("House Style.thmx");
    act(&mut ctrl, WidgetAction::FileBrowserConfirm);
    assert!(file.is_file());
    press_with(
        &mut ctrl,
        UiKey::Char('z'),
        Modifiers {
            ctrl: true,
            ..Modifiers::default()
        },
    );
    assert_eq!(ctrl.doc.theme, before, "one step back");

    act(&mut ctrl, WidgetAction::Word(WordCommand::BrowseThemes));
    pick_file(&mut ctrl, &file);
    assert_eq!(ctrl.doc.theme.name, "House Style");
    assert_eq!(ctrl.doc.theme.colors, harbor);
    assert!(ctrl.file_browser.is_none());

    // Not a theme
    let other = folder.path().join("other.thmx");
    std::fs::write(&other, "nothing").expect("written");
    act(&mut ctrl, WidgetAction::Word(WordCommand::BrowseThemes));
    pick_file(&mut ctrl, &other);
    let error = ctrl.file_browser.as_ref().and_then(|b| b.error_msg.clone());
    assert!(error.is_some_and(|e| e.contains("other.thmx")));
    assert_eq!(ctrl.doc.theme.name, "House Style");
}

#[test]
fn a_group_of_ones_own_on_a_usual_tab() {
    let mut ctrl = blank();
    open(&mut ctrl, FormKind::CustomizeRibbon);
    let form = ctrl.form.as_ref().expect("open");
    let Some(Input::List { options, .. }) = form.part("tabs").map(|p| &p.input) else {
        panic!("a list of tabs");
    };
    let review = options.iter().position(|r| r.ends_with("Review"));
    on_form(
        &mut ctrl,
        FormAction::Choose("tabs", review.expect("there")),
    );
    on_form(&mut ctrl, FormAction::Press("group"));
    ctrl.form
        .as_mut()
        .expect("open")
        .set_text("name", "My Tools");
    on_form(&mut ctrl, FormAction::Press("rename"));
    search(&mut ctrl, "Small Caps");
    on_form(&mut ctrl, FormAction::Press("add"));
    on_form(&mut ctrl, FormAction::Ok);

    let shown = |ctrl: &AppController| {
        let frame = build_word_ui_frame(ctrl);
        let small_caps = WidgetAction::Word(WordCommand::SmallCaps);
        frame.hits.iter().any(|h| h.action == small_caps)
    };
    act(&mut ctrl, WidgetAction::SelectTab(RibbonTab::View));
    assert!(!shown(&ctrl));
    act(&mut ctrl, WidgetAction::SelectTab(RibbonTab::Review));
    assert!(shown(&ctrl));
    let spelling = |ctrl: &AppController| build_word_ui_frame(ctrl).hits.len();
    let with = spelling(&ctrl);

    // The usual tabs stay when their group is removed.
    open(&mut ctrl, FormKind::CustomizeRibbon);
    on_form(&mut ctrl, FormAction::Choose("tabs", review.unwrap()));
    assert!(!ctrl.form.as_ref().unwrap().part("remove").unwrap().enabled);
    on_form(&mut ctrl, FormAction::Choose("tabs", review.unwrap() + 1));
    on_form(&mut ctrl, FormAction::Press("remove"));
    on_form(&mut ctrl, FormAction::Ok);
    assert!(!shown(&ctrl) && spelling(&ctrl) < with);
    assert_eq!(ctrl.settings.ribbon, []);
}

#[test]
fn shortcuts_of_ones_own() {
    let mut ctrl = blank();
    type_text(&mut ctrl, "text");
    let keys = Modifiers {
        ctrl: true,
        alt: true,
        ..Modifiers::default()
    };
    open(&mut ctrl, FormKind::CustomizeKeyboard);
    search(&mut ctrl, "Gridlines (on/off)");
    ctrl.form.as_mut().expect("open").focus = Some("keys");
    press_with(&mut ctrl, UiKey::Char('g'), keys);
    assert_eq!(
        ctrl.form.as_ref().expect("open").text_of("keys"),
        "Ctrl+Alt+G"
    );
    on_form(&mut ctrl, FormAction::Press("assign"));
    // Takes the usual shortcut from another command
    search(&mut ctrl, "Split Window");
    on_form(&mut ctrl, FormAction::Press("remove"));
    on_form(&mut ctrl, FormAction::Ok);

    press_with(&mut ctrl, UiKey::Char('g'), keys);
    assert!(ctrl.show_grid);
    press_with(&mut ctrl, UiKey::Char('s'), keys);
    assert!(ctrl.split.is_none(), "the shortcut was taken away");
    act(
        &mut ctrl,
        WidgetAction::Word(WordCommand::Look(ViewCommand::Split)),
    );
    assert!(ctrl.split.is_some());
}

/// Two windows side by side are narrow. Nothing may lie on something else, and
/// every tab and button must be reachable.
#[test]
fn narrow_windows_have_everything() {
    use std::collections::BTreeSet;

    let hits = |ctrl: &AppController| build_word_ui_frame(ctrl).hits;
    let reachable = |ctrl: &mut AppController| {
        let mut found = BTreeSet::new();
        loop {
            let shown = hits(ctrl);
            let ribbon = shown.iter().filter(|h| h.rect.y > 60.0 && h.rect.y < 165.0);
            found.extend(ribbon.map(|h| format!("{:?}", h.action)));
            let next = WidgetAction::TurnRibbon(1);
            if !shown.iter().any(|h| h.action == next) {
                break;
            }
            act(ctrl, next);
        }
        // Cards of styles make room; the menu next to them has them all.
        found.retain(|a| !a.starts_with("TurnRibbon") && !a.contains("ApplyStyle"));
        found
    };
    for width in [1000, 800, 700, 600, 480] {
        let mut wide = blank();
        let mut ctrl = blank();
        let long = "A document with quite a long name for a narrow window.docx";
        ctrl.current_file = Some(long.into());
        ctrl.status_message = Some("Something was done that takes many words to say".into());
        wide.handle_event(UiEvent::Resize {
            width: 1600,
            height: 800,
        });
        ctrl.handle_event(UiEvent::Resize { width, height: 800 });
        for tab in [
            RibbonTab::Home,
            RibbonTab::Insert,
            RibbonTab::Layout,
            RibbonTab::Review,
            RibbonTab::View,
        ] {
            act(&mut ctrl, WidgetAction::SelectTab(tab));
            act(&mut wide, WidgetAction::SelectTab(tab));
            let shown = hits(&ctrl);
            assert!(
                shown
                    .iter()
                    .any(|h| h.action == WidgetAction::SelectTab(tab))
            );
            for bar in [0.0..34.0, 34.0..64.0, 772.0..800.0] {
                let mut row: Vec<_> = shown
                    .iter()
                    .filter(|h| bar.contains(&(h.rect.y + h.rect.h / 2.0)))
                    .collect();
                row.sort_by(|a, b| a.rect.x.total_cmp(&b.rect.x));
                for pair in row.windows(2) {
                    let end = pair[0].rect.x + pair[0].rect.w;
                    assert!(
                        end <= pair[1].rect.x + 0.5,
                        "{width}: {:?} lies on {:?}",
                        pair[0].action,
                        pair[1].action
                    );
                }
                let last = row.last().expect("not empty");
                assert!(last.rect.x + last.rect.w <= width as f32 + 0.5, "{width}");
            }
            let (here, all) = (reachable(&mut ctrl), reachable(&mut wide));
            let missing: Vec<_> = all.symmetric_difference(&here).collect();
            assert!(missing.is_empty(), "{width} {tab:?}: {missing:?}");
            // The wheel turns it back.
            ctrl.handle_event(UiEvent::PointerMove { x: 200.0, y: 100.0 });
            for _ in 0..40 {
                ctrl.handle_event(UiEvent::Scroll { delta_y: 100.0 });
            }
            let back = WidgetAction::TurnRibbon(-1);
            assert!(!hits(&ctrl).iter().any(|h| h.action == back));
        }
        // Tabs without room are in the menu.
        let menu = hits(&ctrl).into_iter().find(|h| h.tooltip == "More tabs");
        if let Some(menu) = menu {
            act(&mut ctrl, menu.action);
            let shown = hits(&ctrl);
            let developer = WidgetAction::SelectTab(RibbonTab::Developer);
            assert!(shown.iter().any(|h| h.action == developer), "{width}");
        } else {
            assert_eq!(width, 1000);
        }
    }
}
