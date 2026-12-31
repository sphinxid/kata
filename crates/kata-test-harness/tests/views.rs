//! Views of a document: several pages, split windows, reading, the panes and reading aloud.

use kata_layout::DrawCommand;
use kata_primitives::{Color, Twip};
use kata_ui::nav_pane::NavTab;
use kata_ui::page_view::{MarginSide, PageFlow, ViewCommand};
use kata_ui::read_aloud::{AloudCommand, Speech};
use kata_ui::reading::{ColumnWidth, PaperColor, ReadCommand};
use kata_ui::widgets::build_word_ui_frame;
use kata_ui::{
    AppController, Modifiers, RibbonCommand, UiEvent, UiKey, ViewMode, WidgetAction, WordCommand,
};

fn act(ctrl: &mut AppController, action: WidgetAction) {
    ctrl.dispatch_widget_action(action, 0.0, 0.0);
}

fn look(ctrl: &mut AppController, command: ViewCommand) {
    act(ctrl, WidgetAction::Word(WordCommand::Look(command)));
}

fn read(ctrl: &mut AppController, command: ReadCommand) {
    act(ctrl, WidgetAction::Word(WordCommand::Read(command)));
}

fn type_text(ctrl: &mut AppController, text: &str) {
    ctrl.handle_event(UiEvent::TextInput {
        text: text.into(),
        timestamp_ms: 0,
    });
}

fn press(ctrl: &mut AppController, key: UiKey) {
    press_with(ctrl, key, Modifiers::default());
}

fn press_with(ctrl: &mut AppController, key: UiKey, mods: Modifiers) {
    ctrl.handle_event(UiEvent::KeyDown {
        key,
        mods,
        timestamp_ms: 0,
    });
}

fn blank() -> AppController {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.use_system_clipboard = false;
    ctrl
}

/// Paragraphs with numbers, more than four pages of them.
fn long() -> AppController {
    let mut ctrl = blank();
    let words = "Somebody wrote this paragraph so that there is something to scroll through. ";
    for n in 0..60 {
        type_text(&mut ctrl, &format!("Paragraph {n}. {}", words.repeat(4)));
        press(&mut ctrl, UiKey::Enter);
    }
    assert!(ctrl.layout.pages.len() >= 5, "{}", ctrl.layout.pages.len());
    ctrl
}

fn all_text(ctrl: &AppController) -> String {
    let ids = ctrl.doc.ordered_paragraph_ids();
    let texts = ids.iter().filter_map(|id| ctrl.doc.paragraph(*id));
    texts.map(|p| p.plain_text() + "\n").collect()
}

fn at_start(ctrl: &mut AppController) {
    let first = ctrl.doc.first_paragraph_id();
    ctrl.doc.selection = kata_model::Selection::caret(kata_model::DocPos::body(first, 0));
    ctrl.ensure_caret_visible();
}

fn hover(ctrl: &mut AppController, x: f32, y: f32) {
    ctrl.handle_event(UiEvent::PointerMove { x, y });
}

fn click(ctrl: &mut AppController, x: f32, y: f32) {
    hover(ctrl, x, y);
    ctrl.handle_event(UiEvent::PointerDown {
        x,
        y,
        clicks: 1,
        mods: Modifiers::default(),
    });
    ctrl.handle_event(UiEvent::PointerUp { x, y });
}

/// The middle of a button.
fn place_of(ctrl: &AppController, wanted: &WidgetAction) -> (f32, f32) {
    let frame = build_word_ui_frame(ctrl);
    let hit = frame.hits.iter().find(|h| h.action == *wanted);
    let r = hit.unwrap_or_else(|| panic!("no {wanted:?}")).rect;
    (r.x + r.w * 0.5, r.y + r.h * 0.5)
}

fn pages_on_screen(ctrl: &AppController) -> usize {
    ctrl.visible_page_draws().len()
}

#[test]
fn several_pages_stand_beside_each_other() {
    let mut ctrl = long();
    at_start(&mut ctrl);
    look(&mut ctrl, ViewCommand::Flow(PageFlow::Many));
    let rects = ctrl.page_rects();
    assert_eq!(rects[0].1[1], rects[1].1[1], "two in the first row");
    assert!(rects[1].1[0] > rects[0].1[0] + rects[0].1[2]);
    assert!(rects[2].1[1] > rects[0].1[1]);
    // A click on the second page goes there.
    let [x, y, w, h] = rects[1].1;
    click(&mut ctrl, x + w * 0.5, y + h * 0.3);
    let (page, _) = ctrl
        .layout
        .caret_rect(ctrl.doc.selection.head)
        .expect("shows");
    assert_eq!(page, 1);
}

#[test]
fn pages_side_to_side_scroll_with_the_wheel() {
    let mut ctrl = long();
    at_start(&mut ctrl);
    look(&mut ctrl, ViewCommand::Flow(PageFlow::Side));
    let rects = ctrl.page_rects();
    assert!(
        rects
            .windows(2)
            .all(|p| (p[0].1[1] - p[1].1[1]).abs() < 0.01)
    );
    let canvas = build_word_ui_frame(&ctrl).canvas_rect;
    assert!(rects[0].1[3] <= canvas.h, "a whole page shows");
    hover(&mut ctrl, canvas.x + 200.0, canvas.y + 200.0);
    let before = ctrl.scroll_x_px;
    ctrl.handle_event(UiEvent::Scroll { delta_y: -200.0 });
    assert!(ctrl.scroll_x_px > before);
    // Moving the cursor brings its page back.
    ctrl.handle_event(UiEvent::Scroll { delta_y: -9000.0 });
    press(&mut ctrl, UiKey::Right);
    let [x, _, w, _] = ctrl.page_rects()[0].1;
    assert!(x + w > canvas.x && x < canvas.x + canvas.w);
    look(&mut ctrl, ViewCommand::Flow(PageFlow::Column));
    assert_eq!(ctrl.scroll_x_px, 0.0);
}

#[test]
fn a_page_wider_than_the_window_scrolls_sideways() {
    let mut ctrl = long();
    at_start(&mut ctrl);
    act(&mut ctrl, WidgetAction::SetZoom(200));
    let (x, y) = place_of(&ctrl, &WidgetAction::SideScrollClick);
    ctrl.handle_event(UiEvent::PointerDown {
        x: x * 1.6,
        y,
        clicks: 1,
        mods: Modifiers::default(),
    });
    assert!(ctrl.scroll_x_px > 0.0);
    ctrl.handle_event(UiEvent::PointerUp { x, y });
    look(&mut ctrl, ViewCommand::FullSize);
    assert_eq!((ctrl.zoom_percent, ctrl.scroll_x_px), (100, 0.0));
}

#[test]
fn a_split_window_shows_two_places() {
    let mut ctrl = long();
    at_start(&mut ctrl);
    look(&mut ctrl, ViewCommand::Split);
    let bar = place_of(&ctrl, &WidgetAction::SplitBar);
    // The wheel scrolls the part under the pointer, and the cursor stays where it is.
    let own = ctrl.scroll_y_px;
    hover(&mut ctrl, bar.0, bar.1 + 60.0);
    ctrl.handle_event(UiEvent::Scroll { delta_y: -2500.0 });
    assert_eq!(ctrl.scroll_y_px, own);
    let split = ctrl.split.expect("is split");
    assert!(split.other.1 > 1000.0);
    // A click there takes the cursor along.
    click(&mut ctrl, bar.0, bar.1 + 60.0);
    let (page, _) = ctrl
        .layout
        .caret_rect(ctrl.doc.selection.head)
        .expect("shows");
    assert!(page >= 1, "{page}");
    assert!(ctrl.split.expect("is split").lower_active);
    assert_eq!(ctrl.split.expect("is split").other.1, own);
    // Text typed in one part shows in the other as well: both draw the same page.
    type_text(&mut ctrl, "X");
    assert!(pages_on_screen(&ctrl) >= 2);

    // The bar can be dragged, and ends the split at the top.
    ctrl.handle_event(UiEvent::PointerDown {
        x: bar.0,
        y: bar.1,
        clicks: 1,
        mods: Modifiers::default(),
    });
    hover(&mut ctrl, bar.0, bar.1 - 80.0);
    assert!(ctrl.split.expect("is split").share < 0.45);
    hover(&mut ctrl, bar.0, 170.0);
    ctrl.handle_event(UiEvent::PointerUp { x: bar.0, y: 170.0 });
    assert!(ctrl.split.is_none());
    assert!(ctrl.scroll_y_px > 1000.0, "the larger part stays");
}

#[test]
fn margins_are_dragged_on_the_rulers() {
    let mut ctrl = long();
    at_start(&mut ctrl);
    let old = ctrl.doc.sections[0].props.clone();
    for (side, dx, dy) in [(MarginSide::Left, 48.0, 0.0), (MarginSide::Top, 0.0, 48.0)] {
        let (x, y) = place_of(&ctrl, &WidgetAction::RulerMargin(side));
        ctrl.handle_event(UiEvent::PointerDown {
            x,
            y,
            clicks: 1,
            mods: Modifiers::default(),
        });
        hover(&mut ctrl, x + dx, y + dy);
        ctrl.handle_event(UiEvent::PointerUp {
            x: x + dx,
            y: y + dy,
        });
    }
    let new = &ctrl.doc.sections[0].props;
    assert_eq!(new.margin_left, Twip(old.margin_left.0 + 720));
    assert_eq!(new.margin_top, Twip(old.margin_top.0 + 720));
    assert_eq!(new.margin_right, old.margin_right);
    act(&mut ctrl, WidgetAction::Ribbon(RibbonCommand::Undo));
    act(&mut ctrl, WidgetAction::Ribbon(RibbonCommand::Undo));
    assert_eq!(ctrl.doc.sections[0].props, old);
}

#[test]
fn gridlines_cover_the_page() {
    let mut ctrl = blank();
    let count = |ctrl: &AppController| build_word_ui_frame(ctrl).page_overlays.len();
    let before = count(&ctrl);
    look(&mut ctrl, ViewCommand::Grid);
    // 8.5 by 11 inches with eight lines for an inch
    let lines = count(&ctrl) - before;
    assert!((150..=160).contains(&lines), "{lines}");
}

#[test]
fn the_full_screen_has_only_pages() {
    let mut ctrl = long();
    look(&mut ctrl, ViewCommand::FullScreen);
    let frame = build_word_ui_frame(&ctrl);
    assert_eq!(frame.canvas_rect.y, 0.0);
    assert_eq!(frame.canvas_rect.h, ctrl.viewport_height as f32);
    let ribbon = |h: &kata_ui::widgets::HitTarget| {
        matches!(
            h.action,
            WidgetAction::SelectTab(_) | WidgetAction::SetViewMode(_)
        )
    };
    assert!(!frame.hits.iter().any(ribbon));
    type_text(&mut ctrl, "still typing");
    press(&mut ctrl, UiKey::Escape);
    assert!(!ctrl.full_screen);
    assert!(build_word_ui_frame(&ctrl).hits.iter().any(ribbon));
}

#[test]
fn web_layout_fills_the_window() {
    let mut ctrl = long();
    let printed = ctrl.layout.pages.len();
    act(&mut ctrl, WidgetAction::SetViewMode(ViewMode::WebLayout));
    assert_eq!(ctrl.layout.pages.len(), 1, "one page without end");
    let wide = ctrl.layout.pages[0].width;
    ctrl.handle_event(UiEvent::Resize {
        width: 800,
        height: 700,
    });
    assert!(ctrl.layout.pages[0].width < wide);
    assert_eq!(ctrl.page_rects().len(), 1);
    // Typing works, and the pages for printing are the usual ones.
    type_text(&mut ctrl, "New words");
    assert_eq!(ctrl.doc.selection.head.byte_offset, 9);
    act(&mut ctrl, WidgetAction::SetViewMode(ViewMode::PrintLayout));
    assert_eq!(ctrl.layout.pages.len(), printed);
}

#[test]
fn a_draft_shows_where_pages_end_and_no_objects() {
    let mut ctrl = long();
    act(&mut ctrl, WidgetAction::SetViewMode(ViewMode::Draft));
    assert_eq!(ctrl.layout.pages.len(), 1);
    at_start(&mut ctrl);
    ctrl.handle_event(UiEvent::Scroll { delta_y: -600.0 });
    let dots = |ctrl: &AppController| {
        let frame = build_word_ui_frame(ctrl);
        frame
            .page_overlays
            .iter()
            .filter(|c| {
                matches!(c, kata_render::UiDrawCmd::StrokeLine { color, width, .. }
                    if *color == Color::rgb(0x80, 0x80, 0x80) && *width < 1.1)
            })
            .count()
    };
    assert!(dots(&ctrl) > 200, "{}", dots(&ctrl));
    // The caret can be placed by a click.
    let canvas = build_word_ui_frame(&ctrl).canvas_rect;
    click(&mut ctrl, canvas.x + canvas.w * 0.5, canvas.y + 100.0);
    assert_ne!(
        ctrl.doc.selection.head.paragraph,
        ctrl.doc.first_paragraph_id()
    );
}

#[test]
fn read_mode_turns_pages_and_changes_nothing() {
    let mut ctrl = long();
    at_start(&mut ctrl);
    let before = all_text(&ctrl);
    act(&mut ctrl, WidgetAction::SetViewMode(ViewMode::Read));
    let canvas = build_word_ui_frame(&ctrl).canvas_rect;
    let shown = |ctrl: &AppController| -> Vec<usize> {
        let on = |r: &[f32; 4]| r[0] >= canvas.x && r[0] + r[2] <= canvas.x + canvas.w + 1.0;
        let rects = ctrl.page_rects();
        rects.iter().filter(|(_, r)| on(r)).map(|p| p.0).collect()
    };
    let first = shown(&ctrl);
    assert_eq!(first[0], 0);
    let step = first.len();
    press(&mut ctrl, UiKey::PageDown);
    assert_eq!(shown(&ctrl)[0], step);
    press(&mut ctrl, UiKey::Space);
    assert_eq!(shown(&ctrl)[0], 2 * step);
    press(&mut ctrl, UiKey::Left);
    assert_eq!(shown(&ctrl)[0], step);
    press(&mut ctrl, UiKey::End);
    let last = ctrl.layout.pages.len() - 1;
    assert_eq!(*shown(&ctrl).last().expect("one"), last);
    press(&mut ctrl, UiKey::Home);
    ctrl.handle_event(UiEvent::Scroll { delta_y: -60.0 });
    assert_eq!(shown(&ctrl)[0], step, "the wheel turns too");

    // Nothing can be typed, deleted or pasted.
    type_text(&mut ctrl, "abc");
    press(&mut ctrl, UiKey::Backspace);
    press(&mut ctrl, UiKey::Delete);
    let ctrl_key = Modifiers {
        ctrl: true,
        ..Modifiers::default()
    };
    for key in ['x', 'v', 'b', 'z'] {
        press_with(&mut ctrl, UiKey::Char(key), ctrl_key);
    }
    assert_eq!(all_text(&ctrl), before);

    press(&mut ctrl, UiKey::Escape);
    assert_eq!(ctrl.view_mode, ViewMode::PrintLayout);
}

#[test]
fn reading_options_change_width_and_color() {
    let mut ctrl = long();
    act(&mut ctrl, WidgetAction::SetViewMode(ViewMode::Read));
    let pages = |ctrl: &AppController| ctrl.layout.pages.len();
    read(&mut ctrl, ReadCommand::Width(ColumnWidth::Wide));
    let wide = ctrl.layout.pages[0].body_rect.width;
    read(&mut ctrl, ReadCommand::Width(ColumnWidth::Narrow));
    assert!(ctrl.layout.pages[0].body_rect.width < wide);
    assert!(pages(&ctrl) > 5);
    read(&mut ctrl, ReadCommand::Color(PaperColor::Dark));
    let page = &ctrl.layout.pages[0].display_list;
    let DrawCommand::FillRect { color: paper, .. } = page.commands[0] else {
        panic!("the paper comes first");
    };
    assert!(paper.r < 60);
    let light = page
        .commands
        .iter()
        .any(|c| matches!(c, DrawCommand::DrawGlyphRun { color, .. } if color.r > 200));
    assert!(light, "text can be read on dark paper");
    // It comes back in the same way, and the printed pages have their own colors.
    read(&mut ctrl, ReadCommand::Pages(false));
    act(&mut ctrl, WidgetAction::SetViewMode(ViewMode::PrintLayout));
    let page = &ctrl.layout.pages[0].display_list;
    assert!(matches!(&page.commands[0], DrawCommand::FillRect { color, .. } if color.r == 255));
}

#[test]
fn the_immersive_reader_helps() {
    let mut ctrl = long();
    at_start(&mut ctrl);
    act(&mut ctrl, WidgetAction::SetViewMode(ViewMode::Immersive));
    let height = ctrl.layout.pages[0].height;
    read(&mut ctrl, ReadCommand::Spacing);
    assert!(ctrl.layout.pages.iter().map(|p| p.height.0).sum::<i32>() > height.0);
    let marks = |ctrl: &AppController| build_word_ui_frame(ctrl).page_overlays.len();
    let plain = marks(&ctrl);
    read(&mut ctrl, ReadCommand::Syllables);
    assert!(marks(&ctrl) > plain + 20);
    read(&mut ctrl, ReadCommand::Syllables);
    read(&mut ctrl, ReadCommand::Lines(3));
    let dimmed = |ctrl: &AppController| -> f32 {
        let high = |c: &kata_render::UiDrawCmd| match c {
            kata_render::UiDrawCmd::FillRect { h, color, .. } if color.a == 222 => *h,
            _ => 0.0,
        };
        build_word_ui_frame(ctrl)
            .page_overlays
            .iter()
            .map(high)
            .sum()
    };
    let whole: f32 = ctrl.page_rects().iter().map(|p| p.1[3]).sum();
    let shown = whole - dimmed(&ctrl);
    assert!(
        (60.0..200.0).contains(&shown),
        "three lines are clear: {shown} of {whole}"
    );
    let before = all_text(&ctrl);
    let place = ctrl.doc.selection.head;
    press(&mut ctrl, UiKey::Down);
    assert_ne!(
        ctrl.doc.selection.head, place,
        "the lines move with the arrows"
    );
    type_text(&mut ctrl, "abc");
    assert_eq!(all_text(&ctrl), before);
}

#[test]
fn a_dark_page_is_dark_only_on_the_screen() {
    let mut ctrl = long();
    act(
        &mut ctrl,
        WidgetAction::SetTheme(kata_ui::UiTheme::DarkPage),
    );
    let dark = |page: &std::sync::Arc<kata_layout::LayoutPage>| matches!(&page.display_list.commands[0], DrawCommand::FillRect { color, .. } if color.r < 60);
    assert!(dark(&ctrl.layout.pages[0]));
    type_text(&mut ctrl, "more");
    assert!(ctrl.layout.pages.iter().all(dark));
    act(&mut ctrl, WidgetAction::SetTheme(kata_ui::UiTheme::Light));
    assert!(!ctrl.layout.pages.iter().any(dark));
}

#[test]
fn the_navigation_pane_has_pages_and_results() {
    let mut ctrl = long();
    at_start(&mut ctrl);
    act(&mut ctrl, WidgetAction::ToggleNavigationPane);
    act(&mut ctrl, WidgetAction::NavTab(NavTab::Pages));
    let before = pages_on_screen(&ctrl);
    let (x, y) = place_of(&ctrl, &WidgetAction::GoToPage(1));
    click(&mut ctrl, x, y);
    let (page, _) = ctrl
        .layout
        .caret_rect(ctrl.doc.selection.head)
        .expect("shows");
    assert_eq!(page, 1);
    // The wheel moves the pictures and not the document.
    let scroll = ctrl.scroll_y_px;
    ctrl.handle_event(UiEvent::Scroll { delta_y: -400.0 });
    assert_eq!(ctrl.scroll_y_px, scroll);
    let _ = place_of(&ctrl, &WidgetAction::GoToPage(3));
    assert!(before > 2);

    act(
        &mut ctrl,
        WidgetAction::OpenFind {
            with_replace: false,
        },
    );
    type_text(&mut ctrl, "Paragraph 4");
    act(&mut ctrl, WidgetAction::NavTab(NavTab::Results));
    assert_eq!(ctrl.find_matches.len(), 11);
    let (x, y) = place_of(&ctrl, &WidgetAction::GoToMatch(2));
    click(&mut ctrl, x, y);
    assert_eq!(ctrl.find_active_idx, 2);
}

#[test]
fn many_comments_scroll_with_the_wheel() {
    let mut ctrl = long();
    for n in 0..12 {
        let para = ctrl.doc.ordered_paragraph_ids()[n];
        ctrl.doc.selection = kata_model::Selection {
            anchor: kata_model::DocPos::body(para, 0),
            head: kata_model::DocPos::body(para, 9),
        };
        act(
            &mut ctrl,
            WidgetAction::Ribbon(RibbonCommand::AddComment {
                author: "Ann".into(),
                text: format!("Comment {n}"),
            }),
        );
    }
    ctrl.show_comments_pane = true;
    at_start(&mut ctrl);
    let texts = |ctrl: &AppController| -> String {
        let frame = build_word_ui_frame(ctrl);
        let text = |c: &kata_render::UiDrawCmd| match c {
            kata_render::UiDrawCmd::Text { text, .. } => Some(text.clone()),
            _ => None,
        };
        frame
            .front
            .iter()
            .filter_map(text)
            .collect::<Vec<_>>()
            .join("|")
    };
    assert!(texts(&ctrl).contains("Comment 0"));
    assert!(!texts(&ctrl).contains("Comment 11"));
    let right = ctrl.viewport_width as f32;
    hover(&mut ctrl, right - 60.0, 400.0);
    let scroll = ctrl.scroll_y_px;
    ctrl.handle_event(UiEvent::Scroll { delta_y: -2000.0 });
    assert_eq!(ctrl.scroll_y_px, scroll);
    assert!(texts(&ctrl).contains("Comment 11"), "{}", texts(&ctrl));
}

#[test]
fn text_is_read_aloud_sentence_by_sentence() {
    let mut ctrl = blank();
    type_text(&mut ctrl, "First one. Second one! Third?");
    press(&mut ctrl, UiKey::Enter);
    type_text(&mut ctrl, "Last.");
    at_start(&mut ctrl);
    let run = |ctrl: &mut AppController, c| act(ctrl, WidgetAction::Word(WordCommand::Aloud(c)));
    // Without a program there is a message and nothing else.
    run(&mut ctrl, AloudCommand::Toggle);
    assert!(!ctrl.reads_aloud());
    assert!(ctrl.status_message.is_some());

    ctrl.speech = Some(Speech::Silent);
    run(&mut ctrl, AloudCommand::Toggle);
    let now = |ctrl: &AppController| ctrl.sentence_read().unwrap_or_default();
    assert_eq!(now(&ctrl), "First one.");
    ctrl.sentence_done();
    assert_eq!(now(&ctrl), "Second one!");
    run(&mut ctrl, AloudCommand::Next);
    run(&mut ctrl, AloudCommand::Next);
    assert_eq!(now(&ctrl), "Last.");
    run(&mut ctrl, AloudCommand::Previous);
    assert_eq!(now(&ctrl), "Third?");
    run(&mut ctrl, AloudCommand::Pause);
    assert!(!ctrl.reads_aloud());
    ctrl.sentence_done();
    assert_eq!(now(&ctrl), "Third?");
    run(&mut ctrl, AloudCommand::Pause);
    ctrl.sentence_done();
    ctrl.sentence_done();
    assert_eq!(ctrl.sentence_read(), None, "ends with the text");
    // Text that changes while it is read
    run(&mut ctrl, AloudCommand::Toggle);
    press_with(
        &mut ctrl,
        UiKey::Char('a'),
        Modifiers {
            ctrl: true,
            ..Modifiers::default()
        },
    );
    press(&mut ctrl, UiKey::Backspace);
    ctrl.sentence_done();
    build_word_ui_frame(&ctrl);
}

/// A script in place of the speech program writes down what it is told to say.
#[cfg(unix)]
#[test]
fn a_speech_program_gets_the_sentences() {
    use std::os::unix::fs::PermissionsExt;

    let folder = tempfile::tempdir().expect("folder");
    let (program, said) = (folder.path().join("speak"), folder.path().join("said"));
    let script = format!("#!/bin/sh\necho \"$2 $(cat)\" >> '{}'\n", said.display());
    std::fs::write(&program, script).expect("written");
    let rights = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(&program, rights).expect("may run");
    let mut ctrl = blank();
    type_text(&mut ctrl, "One -- $(not a command). Two `neither`.");
    at_start(&mut ctrl);
    ctrl.speech = Some(Speech::Espeak(program));
    act(
        &mut ctrl,
        WidgetAction::Word(WordCommand::Aloud(AloudCommand::Speed(1))),
    );
    act(
        &mut ctrl,
        WidgetAction::Word(WordCommand::Aloud(AloudCommand::Toggle)),
    );
    for _ in 0..500 {
        if ctrl.sentence_read().is_none() {
            break;
        }
        ctrl.poll_aloud();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let said = std::fs::read_to_string(said).expect("it was started");
    assert_eq!(said, "200 One -- $(not a command).\n200 Two `neither`.\n");

    // One that does not work does not go through the whole text.
    let broken = folder.path().join("broken");
    std::fs::write(&broken, "#!/bin/sh\nexit 1\n").expect("written");
    std::fs::set_permissions(&broken, std::fs::Permissions::from_mode(0o755)).expect("may run");
    ctrl.speech = Some(Speech::Espeak(broken));
    type_text(&mut ctrl, " Three. Four. Five. Six.");
    at_start(&mut ctrl);
    act(
        &mut ctrl,
        WidgetAction::Word(WordCommand::Aloud(AloudCommand::Toggle)),
    );
    for _ in 0..500 {
        if ctrl.sentence_read().is_none() {
            break;
        }
        ctrl.poll_aloud();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(
        ctrl.status_message
            .as_ref()
            .is_some_and(|m| m.contains("does not work"))
    );
}
