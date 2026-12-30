//! The graphics card draws the same as the processor, and the processor steps in when it cannot.
//! Without a card, a driver that works without one is used. If there is none either, as always on
//! Windows, the test says so and only checks that Kata goes on with the processor.
use std::time::{Duration, Instant};

use kata_render::{CpuPageRenderer, GpuPageRenderer};
use kata_ui::forms::FormKind;
use kata_ui::graphics::{CardState, Graphics};
use kata_ui::screen::Screen;
use kata_ui::widgets::ActivePopover;
use kata_ui::{AppController, BackstageSection, UiEvent, UiTheme, ViewMode, WidgetAction};

fn blank() -> AppController {
    let mut ctrl = AppController::new_blank_deterministic();
    ctrl.use_system_clipboard = false;
    ctrl.handle_event(UiEvent::Resize {
        width: 1100,
        height: 700,
    });
    ctrl
}

fn act(ctrl: &mut AppController, action: WidgetAction) {
    ctrl.dispatch_widget_action(action, 0.0, 0.0);
}

fn type_text(ctrl: &mut AppController, text: &str) {
    ctrl.handle_event(UiEvent::TextInput {
        text: text.into(),
        timestamp_ms: 1,
    });
}

/// How far two pictures are apart: the mean difference of a pixel, and the part of all pixels that
/// differ clearly.
fn apart(a: &[u32], b: &[u32]) -> (f64, f64) {
    let (mut sum, mut far) = (0_u64, 0_u64);
    for (a, b) in a.iter().zip(b) {
        let (a, b) = (a.to_be_bytes(), b.to_be_bytes());
        let most = (1..4).map(|n| a[n].abs_diff(b[n])).max().unwrap_or(0);
        sum += u64::from(most);
        far += u64::from(most > 48);
    }
    let count = a.len() as f64;
    (sum as f64 / count, far as f64 / count)
}

fn photo() -> Vec<u8> {
    let picture = image::RgbImage::from_fn(160, 120, |x, y| {
        image::Rgb([(x * 3 / 2) as u8, (y * 2) as u8, 120])
    });
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn scenes() -> Vec<(&'static str, AppController)> {
    let mut all = Vec::new();
    let mut ctrl = blank();
    type_text(&mut ctrl, "Some words with wrlds in them. ");
    assert!(ctrl.insert_picture_bytes(photo(), "photo.png"));
    all.push(("a picture", ctrl));

    let mut ctrl = blank();
    act(&mut ctrl, WidgetAction::InsertTable { rows: 3, cols: 3 });
    type_text(&mut ctrl, "cell");
    ctrl.theme = UiTheme::Dark;
    all.push(("dark, a table", ctrl));

    let mut ctrl = blank();
    let menu = ActivePopover::Gallery(kata_ui::gallery::Gallery::TextEffects);
    act(&mut ctrl, WidgetAction::TogglePopover(menu));
    all.push(("a menu", ctrl));

    let mut ctrl = blank();
    act(&mut ctrl, WidgetAction::OpenForm(FormKind::Options));
    all.push(("a dialog", ctrl));

    let mut ctrl = blank();
    act(
        &mut ctrl,
        WidgetAction::OpenBackstage(BackstageSection::Print),
    );
    all.push(("the print page", ctrl));

    let mut ctrl = blank();
    type_text(&mut ctrl, "to be read");
    act(&mut ctrl, WidgetAction::SetViewMode(ViewMode::Read));
    all.push(("reading", ctrl));
    all
}

#[test]
fn the_card_draws_the_same_as_the_processor() {
    let mut card = match GpuPageRenderer::new(true) {
        Ok(card) => card,
        Err(e) => {
            eprintln!("skipped: {e}");
            return;
        }
    };
    let mut processor = CpuPageRenderer::new_desktop();
    for (name, mut ctrl) in scenes() {
        for (width, height, scale) in [(1100, 700, 1.0), (1254, 801, 1.25)] {
            let screen = Screen::new(width, height, scale);
            let (w, h) = screen.units();
            ctrl.handle_event(UiEvent::Resize {
                width: w,
                height: h,
            });
            let size = (width * height) as usize;
            let (mut a, mut b) = (vec![0_u32; size], vec![0x00FF_00FF; size]);
            let (drawn, ..) = ctrl.draw_frame(|frame| {
                let frame = screen.frame(frame);
                processor.draw_into_xrgb(&frame, &mut a);
                card.draw_into_xrgb(&frame, &mut b)
            });
            assert!(drawn.unwrap(), "{name}: too much for the card");
            let (mean, far) = apart(&a, &b);
            println!("{name} {width}x{height}: mean {mean:.3}, far {far:.5}");
            assert!(mean < 1.0 && far < 0.01, "{name}: {mean} {far}");
        }
    }
}

/// Things that do not fit into the memory of the library would be missing without a word.
#[test]
fn what_is_too_much_for_the_card_is_left_to_the_processor() {
    let Ok(mut card) = GpuPageRenderer::new(true) else {
        eprintln!("skipped: no graphics driver");
        return;
    };
    let mut ctrl = blank();
    let line = "Many words on one page make it full of letters. ".repeat(120);
    type_text(&mut ctrl, &line);
    let mut pixels = vec![0; 1100 * 700];
    let (one, ..) = ctrl.draw_frame(|frame| card.draw_into_xrgb(frame, &mut pixels));
    assert!(one.unwrap(), "a full page fits");
    let page = ctrl.layout.pages[0].display_list.clone();
    let (many, ..) = ctrl.draw_frame(|frame| {
        let place = kata_render::PagePlace {
            page: &page,
            x: 0.0,
            y: 0.0,
            dpi: 20.0,
            clip: None,
        };
        let pages = vec![place; 60];
        let frame = kata_render::Frame {
            pages: &pages,
            ..*frame
        };
        card.draw_into_xrgb(&frame, &mut pixels)
    });
    assert!(!many.unwrap(), "60 full pages do not");
}

fn wait(graphics: &mut Graphics) -> CardState {
    let start = Instant::now();
    loop {
        graphics.follow(true);
        let state = graphics.state();
        if state != CardState::GetsReady {
            return state;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "never ready");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_window_is_drawn_whatever_the_card_does() {
    let ctrl = blank();
    let mut processor = CpuPageRenderer::new_desktop();
    let mut shown = |graphics: &mut Graphics| {
        let mut pixels = vec![0x00FF_00FF; 1100 * 700];
        let (by_card, ..) =
            ctrl.draw_frame(|frame| graphics.draw(&mut processor, frame, &mut pixels));
        assert!(!pixels.contains(&0x00FF_00FF), "something is not drawn");
        by_card
    };
    // The user did not ask for it.
    let mut graphics = Graphics::with_order(None);
    graphics.follow(false);
    assert_eq!(graphics.state(), CardState::Off);
    assert!(!shown(&mut graphics));
    // While it gets ready
    graphics.follow(true);
    assert!(!shown(&mut graphics));
    let state = wait(&mut graphics);
    assert_eq!(shown(&mut graphics), matches!(state, CardState::Draws(_)));
    graphics.follow(false);
    assert_eq!(graphics.state(), CardState::Off);

    let mut never = Graphics::with_order(Some("cpu"));
    never.follow(true);
    assert_eq!(never.state(), CardState::Off);
    let mut always = Graphics::with_order(Some("GPU"));
    let state = wait(&mut always);
    assert_eq!(shown(&mut always), matches!(state, CardState::Draws(_)));
}

#[test]
fn the_option_is_off_at_first_and_is_kept() {
    let mut ctrl = blank();
    assert!(!ctrl.settings.look.graphics_card);
    act(&mut ctrl, WidgetAction::OpenForm(FormKind::Options));
    let form = ctrl.form.as_mut().unwrap();
    assert!(!form.is_on("graphics_card"));
    form.set_check("graphics_card", true);
    let ok = kata_ui::form::FormAction::Ok;
    act(&mut ctrl, WidgetAction::Form(Box::new(ok)));
    assert!(ctrl.form.is_none());
    assert!(ctrl.settings.look.graphics_card);
    let kept = serde_json::to_string(&ctrl.settings).unwrap();
    let back: kata_ui::settings::UserSettings = serde_json::from_str(&kept).unwrap();
    assert!(back.look.graphics_card);
}
