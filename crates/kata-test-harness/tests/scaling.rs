//! The system can show everything larger, for example at 125%. Kata then draws larger, and a click
//! hits what is shown at its place.
use accesskit_consumer::Tree;
use kata_render::CpuPageRenderer;
use kata_ui::form::FormAction;
use kata_ui::screen::{Screen, first_size};
use kata_ui::widgets::{HitTarget, build_word_ui_frame};
use kata_ui::{AppController, FormKind, Modifiers, RibbonCommand, UiEvent, WidgetAction};

const SCALES: [f64; 5] = [1.0, 1.25, 1.5, 1.75, 2.0];

fn window(width: u32, height: u32, scale: f64) -> (AppController, Screen) {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.use_system_clipboard = false;
    let screen = Screen::new(width, height, scale);
    fit(&mut ctrl, screen);
    (ctrl, screen)
}

fn fit(ctrl: &mut AppController, screen: Screen) {
    let (width, height) = screen.units();
    ctrl.handle_event(UiEvent::Resize { width, height });
}

fn draw(ctrl: &AppController, screen: Screen) -> Vec<u32> {
    const NOTHING: u32 = 0xFFFF_FFFF;
    let mut pixels = vec![NOTHING; (screen.width * screen.height) as usize];
    let mut renderer = CpuPageRenderer::new_desktop();
    ctrl.draw_frame(|frame| renderer.draw_into_xrgb(&screen.frame(frame), &mut pixels));
    assert!(!pixels.contains(&NOTHING), "the whole window is drawn");
    pixels
}

/// Clicks on the middle of something, at its place on the screen in pixels.
fn click(ctrl: &mut AppController, screen: Screen, wanted: impl Fn(&HitTarget) -> bool) {
    let hits = build_word_ui_frame(ctrl).hits;
    let rect = hits.iter().rfind(|h| wanted(h)).expect("it is shown").rect;
    let px = f64::from(rect.x + rect.w / 2.0) * screen.scale();
    let py = f64::from(rect.y + rect.h / 2.0) * screen.scale();
    assert!(px < f64::from(screen.width) && py < f64::from(screen.height));
    let (x, y) = (screen.to_units(px), screen.to_units(py));
    ctrl.handle_event(UiEvent::PointerDown {
        x,
        y,
        clicks: 1,
        mods: Modifiers::default(),
    });
    ctrl.handle_event(UiEvent::PointerUp { x, y });
}

fn is_bold(hit: &HitTarget) -> bool {
    hit.action == WidgetAction::Ribbon(RibbonCommand::ToggleBold)
}

#[test]
fn sizes_follow_the_scaling() {
    assert_eq!(Screen::new(1500, 1000, 1.25).units(), (1200, 800));
    assert_eq!(Screen::new(1920, 1080, 1.2).units(), (1600, 900));
    // Nothing is left out at the edge.
    assert_eq!(Screen::new(1501, 1001, 1.25).units(), (1201, 801));
    for wrong in [0.0, -2.0, f64::NAN, f64::INFINITY] {
        assert_eq!(Screen::new(800, 600, wrong).units(), (800, 600), "{wrong}");
    }
    // A minimized window has no size.
    assert_eq!(Screen::new(0, 0, 1.25).units(), (1, 1));

    // A new window fits on the screen, also if that shows less because all is larger.
    assert_eq!(first_size((1200, 800), None), (1200, 800));
    let large = Screen::new(3840, 2160, 1.5);
    assert_eq!(first_size((1200, 800), Some(large)), (1200, 800));
    let laptop = Screen::new(1920, 1080, 1.5);
    let (w, h) = first_size((1400, 900), Some(laptop));
    assert!(w < 1280 && h < 720 && w > 1100 && h > 600, "{w} x {h}");
}

/// Twice as large, each four pixels together show what one shows without scaling.
#[test]
fn all_is_drawn_larger_and_sharp() {
    let (mut ctrl, one) = window(1000, 640, 1.0);
    ctrl.handle_event(UiEvent::TextInput {
        text: "Sharp letters".into(),
        timestamp_ms: 1,
    });
    let small = draw(&ctrl, one);
    let two = Screen::new(2000, 1280, 2.0);
    assert_eq!(two.units(), one.units());
    let large = draw(&ctrl, two);
    let channel = |p: u32, n: u32| f64::from((p >> (8 * n)) & 0xFF);
    let (mut apart, mut detail) = (0.0, 0_u32);
    for (at, &pixel) in small.iter().enumerate() {
        let (x, y) = (at % 1000, at / 1000);
        let first = 2 * y * 2000 + 2 * x;
        let four = [first, first + 1, first + 2000, first + 2001].map(|n| large[n]);
        detail += u32::from(four.iter().any(|p| *p != four[0]));
        for n in 0..3 {
            let mean = four.iter().map(|p| channel(*p, n)).sum::<f64>() / 4.0;
            apart += (mean - channel(pixel, n)).abs();
        }
    }
    let apart = apart / (small.len() * 3) as f64;
    assert!(apart < 1.0, "the same things at the same places: {apart}");
    assert!(detail > 5_000, "finer, not only stretched: {detail}");
}

#[test]
fn clicks_hit_what_is_shown_there() {
    for scale in SCALES {
        let (mut ctrl, screen) = window(2200, 1500, scale);
        let before = draw(&ctrl, screen);
        click(&mut ctrl, screen, is_bold);
        let after = draw(&ctrl, screen);
        assert!(ctrl.ribbon_state().is_bold, "{scale}");

        // The button is seen to be on, at the place that was clicked.
        let hits = build_word_ui_frame(&ctrl).hits;
        let rect = hits.iter().rfind(|h| is_bold(h)).unwrap().rect;
        let at = |v: f32| (f64::from(v) * scale) as usize;
        let changed = (at(rect.y)..at(rect.y + rect.h))
            .flat_map(|y| (at(rect.x)..at(rect.x + rect.w)).map(move |x| y * 2200 + x))
            .filter(|n| before[*n] != after[*n])
            .count() as f64;
        let area = f64::from(rect.w * rect.h) * scale * scale;
        assert!(changed > area * 0.5, "{scale}: {changed} of {area}");

        // A dialog, down to its last button.
        ctrl.dispatch_widget_action(WidgetAction::OpenForm(FormKind::Options), 0.0, 0.0);
        draw(&ctrl, screen);
        click(&mut ctrl, screen, |h| {
            h.action == WidgetAction::Form(Box::new(FormAction::Cancel))
        });
        assert!(ctrl.form.is_none(), "{scale}");
    }
}

#[test]
fn thin_lines_stay_sharp() {
    // The edge between the window and what is below the ribbon is one step, not a blurred one.
    for scale in [1.25, 1.5, 1.75] {
        let (ctrl, screen) = window(1500, 1000, scale);
        let pixels = draw(&ctrl, screen);
        let page = ctrl.visible_page_draws()[0].x;
        let row = 700 * 1500;
        let edge = (f64::from(page) * scale).round() as usize;
        assert_eq!(pixels[row + edge + 4], 0x00FF_FFFF, "{scale}: paper");
        let half = pixels[row + edge - 3..row + edge + 4]
            .windows(2)
            .filter(|w| w[0] != w[1])
            .count();
        assert!(half <= 3, "{scale}: {half}");
    }
}

#[test]
fn another_scaling_while_the_window_is_open() {
    let (mut ctrl, screen) = window(1600, 1000, 1.0);
    ctrl.handle_event(UiEvent::TextInput {
        text: "stays".into(),
        timestamp_ms: 1,
    });
    let (words, at) = (ctrl.doc.paragraphs.clone(), ctrl.doc.selection);
    let zoom = ctrl.zoom_percent;
    draw(&ctrl, screen);
    for scale in [1.25, 2.0, 1.0] {
        // The window goes to a screen with another scaling, and keeps its size in pixels.
        let screen = Screen::new(1600, 1000, scale);
        fit(&mut ctrl, screen);
        draw(&ctrl, screen);
        assert_eq!(ctrl.viewport_width, (1600.0 / scale) as u32);
        click(&mut ctrl, screen, is_bold);
        assert_eq!(
            (ctrl.doc.paragraphs.clone(), ctrl.doc.selection),
            (words.clone(), at)
        );
        assert_eq!(ctrl.zoom_percent, zoom);
    }
}

#[test]
fn screen_readers_get_places_in_pixels() {
    for scale in SCALES {
        let (ctrl, screen) = window(2200, 1500, scale);
        let tree = Tree::new(screen.described(ctrl.build_accesskit_tree()), true);
        let mut open = vec![tree.state().root()];
        let mut seen = None;
        while let Some(node) = open.pop() {
            if node.label().as_deref() == Some("Bold") {
                seen = node.bounding_box();
            }
            open.extend(node.children());
        }
        let seen = seen.expect("there is a button Bold");
        let hits = build_word_ui_frame(&ctrl).hits;
        let rect = hits.iter().rfind(|h| is_bold(h)).unwrap().rect;
        assert!((seen.x0 - f64::from(rect.x) * scale).abs() < 0.1, "{scale}");
        let bottom = f64::from(rect.y + rect.h) * scale;
        assert!((seen.y1 - bottom).abs() < 0.1, "{scale}");
    }
}
