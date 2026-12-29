//! The mouse wheel moves the list of the window or menu on top, and never the document behind it.

use kata_model::{BookmarkSpan, Paragraph, ParagraphProps, TabAlignment, TabLeader, TabStop};
use kata_primitives::Twip;
use kata_render::UiDrawCmd;
use kata_ui::widgets::{BackstageSection, build_word_ui_frame};
use kata_ui::{
    ActivePopover, AppController, ModalDialogKind, Modifiers, RibbonCommand, RibbonTab, UiEvent,
    UiKey, WidgetAction,
};

const DOWN: f32 = -48.0;
const UP: f32 = 48.0;

fn wheel(ctrl: &mut AppController, delta_y: f32) {
    ctrl.handle_event(UiEvent::Scroll { delta_y });
}

/// Several pages, with more headings, bookmarks and tab stops than their dialogs show at once.
fn long_document() -> AppController {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.handle_event(UiEvent::Resize {
        width: 1280,
        height: 820,
    });
    for n in 0..30_u32 {
        ctrl.handle_event(UiEvent::TextInput {
            text: format!("Heading {n}"),
            timestamp_ms: 0,
        });
        let style = RibbonCommand::ApplyStyle("Heading1".into());
        ctrl.handle_event(UiEvent::RibbonAction(style));
        ctrl.handle_event(UiEvent::RibbonAction(RibbonCommand::InsertPageBreak));
        ctrl.handle_event(UiEvent::KeyDown {
            key: UiKey::Enter,
            mods: Modifiers::default(),
            timestamp_ms: 0,
        });
    }
    let para = ctrl.doc.selection.head.paragraph;
    for id in 1..=20 {
        let bookmark = BookmarkSpan {
            id,
            name: format!("mark{id}"),
            start_para: para,
            start_offset: 0,
            end_para: para,
            end_offset: 0,
        };
        ctrl.doc.bookmarks.insert(id, bookmark);
    }
    let tabs = (1..=9).map(|n| TabStop {
        position: Twip(n * 400),
        alignment: TabAlignment::Left,
        leader: TabLeader::None,
    });
    let props = ParagraphProps {
        tabs: tabs.collect(),
        ..ParagraphProps::default()
    };
    let with_tabs = Paragraph::new(para, props);
    ctrl.doc.paragraphs.insert(para, with_tabs);
    ctrl.relayout();
    ctrl.scroll_y_px = 900.0;
    ctrl
}

fn texts(ctrl: &AppController) -> Vec<String> {
    let front = build_word_ui_frame(ctrl).front;
    let text = |c| match c {
        UiDrawCmd::Text { text, .. } => Some(text),
        _ => None,
    };
    front.into_iter().filter_map(text).collect()
}

/// Every dialog and menu. A new kind has to be added here, or this does not compile.
fn dialogs() -> Vec<ModalDialogKind> {
    use ModalDialogKind as D;
    let all = vec![
        D::Font,
        D::Paragraph,
        D::PageSetup,
        D::WordCount,
        D::Shortcuts,
        D::GoTo,
        D::Tabs,
        D::BordersAndShading,
        D::Bookmark,
        D::Symbol,
        D::TableProperties,
        D::ModifyStyle,
        D::CustomWatermark,
        D::SaveChanges,
        D::FilePassword,
        D::FontManager,
        D::Problem,
    ];
    for dialog in &all {
        match dialog {
            D::Font
            | D::Paragraph
            | D::PageSetup
            | D::WordCount
            | D::Shortcuts
            | D::GoTo
            | D::Tabs
            | D::BordersAndShading
            | D::Bookmark
            | D::Symbol
            | D::TableProperties
            | D::ModifyStyle
            | D::CustomWatermark
            | D::SaveChanges
            | D::FilePassword
            | D::FontManager
            | D::Problem => {}
        }
    }
    all
}

fn popovers() -> [ActivePopover; 14] {
    use ActivePopover as P;
    [
        P::FontFamily,
        P::FontSize,
        P::FontColor,
        P::HighlightColor,
        P::LineSpacing,
        P::TableGrid,
        P::MarkupMode,
        P::Margins,
        P::Watermark,
        P::PasteMode,
        P::ChangeCase,
        P::ParagraphBorders,
        P::More(RibbonTab::Home),
        P::More(RibbonTab::Insert),
    ]
}

/// Turns the wheel to the end and back.
fn check_list(name: &str, ctrl: &mut AppController) {
    let list = ctrl
        .popup_list()
        .unwrap_or_else(|| panic!("{name}: no list"));
    assert!(list.total > list.shown, "{name}: too short to test");
    let start = texts(ctrl);
    wheel(ctrl, DOWN);
    let moved = texts(ctrl);
    assert_ne!(moved, start, "{name}: the wheel does nothing");
    assert_eq!(ctrl.popup_start(), 3.min(list.total - list.shown), "{name}");
    for _ in 0..200 {
        wheel(ctrl, DOWN);
    }
    let end = texts(ctrl);
    assert_eq!(ctrl.popup_start(), list.total - list.shown, "{name}");
    // Turning on at the end must not have to be made up for.
    wheel(ctrl, UP);
    assert_ne!(texts(ctrl), end, "{name}: stuck at the end");
    for _ in 0..200 {
        wheel(ctrl, UP);
    }
    assert_eq!(texts(ctrl), start, "{name}: back at the start");
    // Touchpads send small steps.
    for _ in 0..6 {
        wheel(ctrl, -8.0);
    }
    assert_eq!(texts(ctrl), moved, "{name}: touchpad");
}

#[test]
fn the_document_scrolls_when_nothing_is_on_top() {
    let mut ctrl = long_document();
    let at = ctrl.scroll_y_px;
    wheel(&mut ctrl, DOWN);
    assert!(ctrl.scroll_y_px > at);
}

#[test]
fn long_lists_in_dialogs_and_menus_scroll() {
    for dialog in [
        ModalDialogKind::FontManager,
        ModalDialogKind::Bookmark,
        ModalDialogKind::GoTo,
        ModalDialogKind::Tabs,
    ] {
        let mut ctrl = long_document();
        ctrl.dispatch_widget_action(WidgetAction::OpenModalDialog(dialog), 0.0, 0.0);
        check_list(&format!("{dialog:?}"), &mut ctrl);
    }
    let mut ctrl = long_document();
    ctrl.dispatch_widget_action(WidgetAction::OpenCommandPalette, 0.0, 0.0);
    check_list("command search", &mut ctrl);
    // Typing starts at the top again, and the arrow keys keep the chosen entry in view.
    ctrl.handle_event(UiEvent::TextInput {
        text: "e".into(),
        timestamp_ms: 0,
    });
    assert_eq!(ctrl.popup_start(), 0);
    for _ in 0..12 {
        ctrl.handle_event(UiEvent::KeyDown {
            key: UiKey::Down,
            mods: Modifiers::default(),
            timestamp_ms: 0,
        });
    }
    let list = ctrl.popup_list().unwrap();
    let at = ctrl.command_palette_idx;
    assert!((ctrl.popup_start()..ctrl.popup_start() + list.shown).contains(&at));
}

#[test]
fn the_font_menu_scrolls_when_it_is_long() {
    let mut ctrl = long_document();
    let font = kata_ui::WidgetAction::TogglePopover(ActivePopover::FontFamily);
    let bytes = {
        let id = ctrl.fonts().resolve_font("Liberation Sans", false, false);
        ctrl.fonts().font_bytes(id).unwrap().to_vec()
    };
    for n in 0..20 {
        let name = format!("Extra {n:02}");
        let fonts = ctrl.layout_engine.fonts_mut();
        fonts.register_font_bytes(&name, false, false, bytes.clone());
    }
    ctrl.dispatch_widget_action(font, 0.0, 0.0);
    check_list("font menu", &mut ctrl);
    assert_eq!(ctrl.active_popover, Some(ActivePopover::FontFamily));
}

#[test]
fn the_file_dialog_scrolls() {
    let dir = tempfile::tempdir().unwrap();
    for n in 0..60 {
        std::fs::write(dir.path().join(format!("file {n}.txt")), "x").unwrap();
    }
    for action in [WidgetAction::FileOpenDialog, WidgetAction::FileSaveAsDialog] {
        let mut ctrl = long_document();
        ctrl.dispatch_widget_action(action, 0.0, 0.0);
        let there = WidgetAction::FileBrowserNavigate(dir.path().to_path_buf());
        ctrl.dispatch_widget_action(there, 0.0, 0.0);
        ctrl.dispatch_widget_action(WidgetAction::FileBrowserSetFormat("txt".into()), 0.0, 0.0);
        let behind = ctrl.scroll_y_px;
        let start = texts(&ctrl);
        let has = |ctrl: &AppController, name: &str| texts(ctrl).iter().any(|t| t == name);
        assert!(has(&ctrl, "file 0.txt") && !has(&ctrl, "file 59.txt"));
        wheel(&mut ctrl, DOWN);
        assert!(!has(&ctrl, "file 0.txt") && has(&ctrl, "file 3.txt"));
        for _ in 0..100 {
            wheel(&mut ctrl, DOWN);
        }
        assert!(has(&ctrl, "file 59.txt"));
        wheel(&mut ctrl, UP);
        assert!(!has(&ctrl, "file 59.txt"), "stuck at the end");
        // Holding Ctrl zooms the document, which is not in front.
        ctrl.handle_event(UiEvent::ZoomWheel { delta: UP });
        for _ in 0..100 {
            wheel(&mut ctrl, UP);
        }
        assert_eq!(texts(&ctrl), start);
        assert_eq!((ctrl.scroll_y_px, ctrl.zoom_percent), (behind, 100));

        // The scroll bar can be pulled.
        let frame = build_word_ui_frame(&ctrl);
        let track = frame.hits.iter().find_map(|h| match h.action {
            WidgetAction::FileBrowserTrack { .. } => Some(h.rect),
            _ => None,
        });
        let track = track.expect("a scroll bar");
        let (x, bottom) = (track.x + 3.0, track.y + track.h);
        ctrl.handle_event(UiEvent::PointerDown {
            x,
            y: track.y + 2.0,
            clicks: 1,
            mods: Modifiers::default(),
        });
        ctrl.handle_event(UiEvent::PointerMove { x, y: bottom });
        ctrl.handle_event(UiEvent::PointerUp { x, y: bottom });
        assert!(has(&ctrl, "file 59.txt"));
    }
}

#[test]
fn nothing_on_top_lets_the_wheel_through_to_the_document() {
    let check = |name: String, open: &dyn Fn(&mut AppController)| {
        let mut ctrl = long_document();
        open(&mut ctrl);
        let before = (ctrl.scroll_y_px, ctrl.zoom_percent);
        for delta in [DOWN, DOWN, UP] {
            wheel(&mut ctrl, delta);
            ctrl.handle_event(UiEvent::ZoomWheel { delta });
        }
        let after = (ctrl.scroll_y_px, ctrl.zoom_percent);
        assert_eq!(after, before, "{name}: the document moved behind it");
        assert!(ctrl.popup_open(), "{name}: closed by the wheel");
    };
    for dialog in dialogs() {
        check(format!("{dialog:?}"), &|ctrl| {
            ctrl.dispatch_widget_action(WidgetAction::OpenModalDialog(dialog), 0.0, 0.0);
        });
    }
    for menu in popovers() {
        check(format!("{menu:?}"), &|ctrl| {
            ctrl.dispatch_widget_action(WidgetAction::TogglePopover(menu), 0.0, 0.0);
        });
    }
    for page in [
        BackstageSection::New,
        BackstageSection::Info,
        BackstageSection::Print,
    ] {
        check(format!("{page:?}"), &|ctrl| {
            ctrl.dispatch_widget_action(WidgetAction::OpenBackstage(page), 0.0, 0.0);
        });
    }
    check("context menu".into(), &|ctrl| {
        ctrl.handle_event(UiEvent::ContextMenu { x: 640.0, y: 500.0 });
    });
}

#[test]
fn the_wheel_turns_the_pages_of_the_print_preview() {
    let mut ctrl = long_document();
    ctrl.dispatch_widget_action(
        WidgetAction::OpenBackstage(BackstageSection::Print),
        0.0,
        0.0,
    );
    ctrl.handle_event(UiEvent::PointerMove { x: 900.0, y: 400.0 });
    let sheet = |ctrl: &AppController| ctrl.print.as_ref().unwrap().sheet;
    wheel(&mut ctrl, DOWN);
    wheel(&mut ctrl, DOWN);
    assert_eq!(sheet(&ctrl), 2);
    wheel(&mut ctrl, UP);
    assert_eq!(sheet(&ctrl), 1);
}
