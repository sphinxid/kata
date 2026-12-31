use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use accesskit_winit::{Adapter, Event as AidEvent, WindowEvent as AidWindowEvent};
use kata_render::CpuPageRenderer;
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::monitor::MonitorHandle;
use winit::window::{CursorIcon, Fullscreen, Window, WindowAttributes, WindowId};

use crate::controller::{AppController, DragMode, Modifiers, UiEvent, UiKey};
use crate::graphics::{CardState, Graphics};
use crate::screen::{Screen, first_size};
use crate::start_signal::StartSignal;
use crate::widgets::{ActivePopover, HitTarget, UiRect, WidgetAction};
use crate::workspace::{KeeperMaker, Shell, WindowKey, Workspace};

/// A window of the desktop.
struct Pane {
    key: WindowKey,
    renderer: CpuPageRenderer,
    window: Rc<Window>,
    screen: Screen,
    /// What the system says about the scaling
    system_scale: f64,
    /// Screen readers and other aids of the system
    aids: Adapter,
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    surface_size: (u32, u32),
    modifiers: ModifiersState,
    /// In the units of Kata, as all places here
    cursor_pos: (f32, f32),
    last_click_time: Instant,
    last_click_pos: (f32, f32),
    click_count: u8,
    last_blink: Instant,
    /// When ink that is shown again was drawn on last.
    last_step: Instant,
    last_title: String,
    cached_hits: Vec<HitTarget>,
    cached_canvas: UiRect,
    last_hover_idx: Option<usize>,
    last_cursor_icon: CursorIcon,
    alt_solo_pending: bool,
    focused: bool,
    /// Place and size before the windows were arranged
    before: Option<(Option<PhysicalPosition<i32>>, PhysicalSize<u32>)>,
}

struct DesktopApp {
    space: Workspace,
    panes: Vec<Pane>,
    proxy: EventLoopProxy<AidEvent>,
    graphics: Graphics,
    start: StartSignal,
}

impl Pane {
    fn now_ms() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64)
    }

    fn sync_window_title(&mut self, title: &str) {
        let title = format!("{title} — Kata");
        if title != self.last_title {
            self.window.set_title(&title);
            self.last_title = title;
        }
    }

    fn update_cursor_icon_and_hover(&mut self, ctrl: &AppController) -> bool {
        let (x, y) = self.cursor_pos;
        let hit_idx = self
            .cached_hits
            .iter()
            .rposition(|h| ctrl.hit_covers(h, x, y));
        let draws = ctrl.drawing.is_some() || ctrl.table_tool.is_some() || ctrl.ink.tool.is_some();
        let icon = if draws && self.cached_canvas.contains(x, y) {
            CursorIcon::Crosshair
        } else if ctrl.points_at_text(x, y) {
            CursorIcon::Text
        } else if let Some(idx) = hit_idx {
            match self.cached_hits[idx].action {
                WidgetAction::TableResizeCol { .. } => CursorIcon::EwResize,
                WidgetAction::TableResizeRow { .. } => CursorIcon::NsResize,
                WidgetAction::TableResizeCorner { .. } => CursorIcon::NwseResize,
                WidgetAction::TableSelectAll(_) | WidgetAction::ObjectSelect(_) => CursorIcon::Move,
                WidgetAction::ObjectRotate(_) => CursorIcon::Grab,
                WidgetAction::ObjectResize { octant, .. }
                | WidgetAction::ObjectCrop { octant, .. } => match octant {
                    0 => CursorIcon::EwResize,
                    1 => CursorIcon::NwseResize,
                    2 => CursorIcon::NsResize,
                    _ => CursorIcon::NeswResize,
                },
                WidgetAction::ClickField { .. } => CursorIcon::Text,
                WidgetAction::Noop => CursorIcon::Default,
                _ => CursorIcon::Pointer,
            }
        } else if !ctrl.backstage_open && self.cached_canvas.contains(x, y) {
            CursorIcon::Text
        } else {
            CursorIcon::Default
        };
        if icon != self.last_cursor_icon {
            self.window.set_cursor(icon);
            self.last_cursor_icon = icon;
        }
        let hover_changed = hit_idx != self.last_hover_idx;
        self.last_hover_idx = hit_idx;
        hover_changed
    }

    fn redraw(&mut self, ctrl: &mut AppController, graphics: &mut Graphics) {
        graphics.follow(ctrl.settings.look.graphics_card);
        // The options were changed, here or in another window.
        if (self.wanted_scale(ctrl) - self.screen.scale()).abs() > 1e-6 {
            self.fit(ctrl, self.window.inner_size(), self.system_scale);
        }
        ctrl.scales = (self.system_scale, self.screen.scale());
        let Some(surface) = self.surface.as_mut() else {
            return;
        };
        let screen = self.screen;
        let (w, h) = (screen.width, screen.height);
        if self.surface_size != (w, h)
            && let (Some(nw), Some(nh)) = (NonZeroU32::new(w), NonZeroU32::new(h))
        {
            let _ = surface.resize(nw, nh);
            self.surface_size = (w, h);
        }
        if let Ok(mut buf) = surface.buffer_mut() {
            let renderer = &mut self.renderer;
            let (_, hits, canvas_rect) =
                ctrl.draw_frame(|frame| graphics.draw(renderer, &screen.frame(frame), &mut buf));
            let _ = buf.present();
            self.cached_hits = hits;
            self.cached_canvas = canvas_rect;
            let (x, y) = self.cursor_pos;
            self.last_hover_idx = self.cached_hits.iter().rposition(|h| h.rect.contains(x, y));
        }
        let state = graphics.state();
        if ctrl.graphics != state {
            if let CardState::Failed(_) = state {
                ctrl.say(state.describe());
                self.window.request_redraw();
            }
            ctrl.graphics = state;
        }
    }

    /// Takes over the size of the window and the scaling of the system.
    fn fit(&mut self, ctrl: &mut AppController, size: PhysicalSize<u32>, system: f64) {
        self.system_scale = system;
        let scale = self.wanted_scale(ctrl);
        self.screen = Screen::new(size.width, size.height, scale);
        ctrl.scales = (system, scale);
        let (width, height) = self.screen.units();
        ctrl.handle_event(UiEvent::Resize { width, height });
        self.window.request_redraw();
    }

    /// The scaling of the system, or that of the options.
    fn wanted_scale(&self, ctrl: &AppController) -> f64 {
        let monitor = self.window.current_monitor().map(|m| m.size().into());
        ctrl.settings.look.scaling.scale(self.system_scale, monitor)
    }

    fn describe(&mut self, ctrl: &AppController) {
        let screen = self.screen;
        self.aids
            .update_if_active(|| screen.described(ctrl.build_accesskit_tree()));
    }

    /// Passes what the user does on to the controller, which shows this window.
    fn handle(&mut self, ctrl: &mut AppController, event: WindowEvent) {
        match event {
            WindowEvent::Resized(size) => self.fit(ctrl, size, self.window.scale_factor()),
            // Another scaling was chosen, or the window came to another screen.
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.fit(ctrl, self.window.inner_size(), scale_factor);
            }
            WindowEvent::ModifiersChanged(m) => {
                let next = m.state();
                let alt_pressed_alone = next.alt_key()
                    && !self.modifiers.alt_key()
                    && !next.control_key()
                    && !next.shift_key()
                    && !next.super_key();
                let alt_released = !next.alt_key() && self.modifiers.alt_key();
                self.modifiers = next;
                ctrl.handle_event(UiEvent::ModifiersChanged(map_mods(next)));
                if ctrl.drag_mode != DragMode::None {
                    self.window.request_redraw();
                }
                if alt_pressed_alone {
                    self.alt_solo_pending = true;
                } else if alt_released && self.alt_solo_pending {
                    self.alt_solo_pending = false;
                    ctrl.handle_event(UiEvent::KeyDown {
                        key: UiKey::AltOnly,
                        mods: map_mods(self.modifiers),
                        timestamp_ms: Self::now_ms(),
                    });
                    self.window.request_redraw();
                } else if next.control_key() || next.shift_key() || next.super_key() {
                    self.alt_solo_pending = false;
                }
            }
            WindowEvent::CursorLeft { .. } if ctrl.drag_mode == DragMode::None => {
                ctrl.hover_pos = (-1.0, -1.0);
                self.window.request_redraw();
            }
            WindowEvent::CursorMoved { position, .. } => {
                let screen = self.screen;
                self.cursor_pos = (screen.to_units(position.x), screen.to_units(position.y));
                ctrl.handle_event(UiEvent::PointerMove {
                    x: self.cursor_pos.0,
                    y: self.cursor_pos.1,
                });
                let hover_changed = self.update_cursor_icon_and_hover(ctrl);
                let needs_redraw = hover_changed
                    || ctrl.drag_mode != DragMode::None
                    || ctrl.by_hand.is_some()
                    || ctrl.eraser_px().is_some()
                    || matches!(ctrl.active_popover, Some(ActivePopover::TableGrid));
                if needs_redraw {
                    self.window.request_redraw();
                }
            }
            // Only pens tell how hard they press. Other touches come as clicks as well.
            WindowEvent::Touch(touch) if ctrl.ink.tool.is_some() => {
                let (screen, at) = (self.screen, touch.location);
                let (x, y) = (screen.to_units(at.x), screen.to_units(at.y));
                self.cursor_pos = (x, y);
                ctrl.ink.force = touch.force.map(|f| f.normalized() as f32);
                ctrl.handle_event(match touch.phase {
                    TouchPhase::Started => UiEvent::PointerDown {
                        x,
                        y,
                        clicks: 1,
                        mods: map_mods(self.modifiers),
                    },
                    TouchPhase::Moved => UiEvent::PointerMove { x, y },
                    TouchPhase::Ended | TouchPhase::Cancelled => UiEvent::PointerUp { x, y },
                });
                if matches!(touch.phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                    ctrl.ink.force = None;
                }
                self.window.request_redraw();
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let now = Instant::now();
                let dx = (self.cursor_pos.0 - self.last_click_pos.0).abs();
                let dy = (self.cursor_pos.1 - self.last_click_pos.1).abs();
                if now.duration_since(self.last_click_time) <= Duration::from_millis(420)
                    && dx <= 6.0
                    && dy <= 6.0
                {
                    self.click_count = (self.click_count % 3) + 1;
                } else {
                    self.click_count = 1;
                }
                self.last_click_time = now;
                self.last_click_pos = self.cursor_pos;
                self.last_blink = now;

                ctrl.handle_event(UiEvent::PointerDown {
                    x: self.cursor_pos.0,
                    y: self.cursor_pos.1,
                    clicks: self.click_count,
                    mods: map_mods(self.modifiers),
                });
                self.window.request_redraw();
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                ctrl.handle_event(UiEvent::PointerUp {
                    x: self.cursor_pos.0,
                    y: self.cursor_pos.1,
                });
                self.window.request_redraw();
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } => {
                ctrl.handle_event(UiEvent::ContextMenu {
                    x: self.cursor_pos.0,
                    y: self.cursor_pos.1,
                });
                self.window.request_redraw();
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y * 48.0,
                    MouseScrollDelta::PixelDelta(p) => self.screen.to_units(p.y),
                };
                if map_mods(self.modifiers).primary() {
                    ctrl.handle_event(UiEvent::ZoomWheel { delta: dy });
                } else {
                    ctrl.handle_event(UiEvent::Scroll { delta_y: dy });
                }
                self.window.request_redraw();
            }
            WindowEvent::Ime(ime) => {
                self.last_blink = Instant::now();
                match ime {
                    Ime::Preedit(text, _) => {
                        ctrl.handle_event(UiEvent::ImePreedit(text));
                    }
                    Ime::Commit(text) => {
                        ctrl.handle_event(UiEvent::ImeCommit {
                            text,
                            timestamp_ms: Self::now_ms(),
                        });
                    }
                    _ => {}
                }
                self.window.request_redraw();
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                self.alt_solo_pending = false;
                let mods = map_mods(self.modifiers);
                let ts = Self::now_ms();
                self.last_blink = Instant::now();

                // Named keys (Enter, Backspace, Arrows, Tab, Esc, Delete) OR Ctrl/Cmd/Alt shortcuts -> KeyDown
                if let Some(named) = map_named_key(&event.logical_key) {
                    ctrl.handle_event(UiEvent::KeyDown {
                        key: named,
                        mods,
                        timestamp_ms: ts,
                    });
                } else if mods.primary() || mods.alt {
                    if let Some(ch_key) = map_char_key(&event.logical_key) {
                        ctrl.handle_event(UiEvent::KeyDown {
                            key: ch_key,
                            mods,
                            timestamp_ms: ts,
                        });
                    }
                } else if let Some(txt) = event.text {
                    let s = txt.to_string();
                    if !s.is_empty() && !s.chars().all(char::is_control) {
                        ctrl.handle_event(UiEvent::TextInput {
                            text: s,
                            timestamp_ms: ts,
                        });
                    }
                } else if let Some(ch_key) = map_char_key(&event.logical_key) {
                    ctrl.handle_event(UiEvent::KeyDown {
                        key: ch_key,
                        mods,
                        timestamp_ms: ts,
                    });
                }
                self.window.request_redraw();
            }
            WindowEvent::Focused(on) => self.focused = on,
            _ => {}
        }
    }

    /// Fills the screen, or stops that.
    fn sync_full_screen(&self, ctrl: &AppController) {
        if self.window.fullscreen().is_some() != ctrl.full_screen {
            let full = ctrl.full_screen.then_some(Fullscreen::Borderless(None));
            self.window.set_fullscreen(full);
        }
    }

    /// The part of the screen that this window is on, without what is around windows.
    fn desk(&self) -> UiRect {
        let Some(screen) = self.window.current_monitor() else {
            return UiRect::new(0.0, 0.0, 1280.0, 800.0);
        };
        let (at, size) = (screen.position(), screen.size());
        UiRect::new(
            at.x as f32,
            at.y as f32,
            size.width as f32,
            size.height as f32,
        )
    }

    fn place(&mut self, r: UiRect) {
        let at = self.window.outer_position().ok();
        self.before.get_or_insert((at, self.window.inner_size()));
        self.window.set_maximized(false);
        // The frame of the window takes part of the room.
        let (outer, inner) = (self.window.outer_size(), self.window.inner_size());
        let frame = (
            outer.width.saturating_sub(inner.width),
            outer.height.saturating_sub(inner.height),
        );
        let size = PhysicalSize::new(
            (r.w as u32).saturating_sub(frame.0).max(320),
            (r.h as u32).saturating_sub(frame.1).max(240),
        );
        self.window
            .set_outer_position(PhysicalPosition::new(r.x as i32, r.y as i32));
        let _ = self.window.request_inner_size(size);
    }

    fn restore(&mut self) {
        if let Some((at, size)) = self.before.take() {
            if let Some(at) = at {
                self.window.set_outer_position(at);
            }
            let _ = self.window.request_inner_size(size);
        }
    }
}

impl DesktopApp {
    fn create(&mut self, event_loop: &ActiveEventLoop, key: WindowKey) {
        let title = format!("{} — Kata", self.space.title(key));
        let Some(ctrl) = self.space.enter(key) else {
            return;
        };
        let on = event_loop
            .primary_monitor()
            .or_else(|| event_loop.available_monitors().next());
        let system = on.as_ref().map_or(1.0, MonitorHandle::scale_factor);
        let size = on.map(|m| (m.size().width, m.size().height));
        let scale = ctrl.settings.look.scaling.scale(system, size);
        let on = size.map(|(w, h)| Screen::new(w, h, scale));
        let wanted = (
            ctrl.viewport_width.min(1_600),
            ctrl.viewport_height.min(1_000),
        );
        let (width, height) = first_size(wanted, on);
        // The system counts with its own scaling.
        let logical = |units: u32| f64::from(units) * scale / system;
        let attrs = WindowAttributes::default()
            .with_title(title.clone())
            // Screen readers must be told about it before it shows.
            .with_visible(false)
            .with_inner_size(winit::dpi::LogicalSize::new(
                logical(width),
                logical(height),
            ));
        let attrs = self.start.give(event_loop, attrs);
        let Ok(win) = event_loop.create_window(attrs) else {
            return;
        };
        let aids = Adapter::with_event_loop_proxy(event_loop, &win, self.proxy.clone());
        win.set_visible(true);
        let size = win.inner_size();
        let scale = win.scale_factor();
        win.set_ime_allowed(true);
        let win = Rc::new(win);
        let context = softbuffer::Context::new(Rc::clone(&win)).ok();
        let surface = context.and_then(|c| softbuffer::Surface::new(&c, Rc::clone(&win)).ok());
        let now = Instant::now();
        let mut pane = Pane {
            key,
            renderer: CpuPageRenderer::new_desktop(),
            window: win,
            screen: Screen::new(size.width, size.height, scale),
            system_scale: scale,
            aids,
            surface,
            surface_size: (0, 0),
            modifiers: ModifiersState::empty(),
            cursor_pos: (-1.0, -1.0),
            last_click_time: now.checked_sub(Duration::from_secs(10)).unwrap_or(now),
            last_click_pos: (0.0, 0.0),
            click_count: 1,
            last_blink: now,
            last_step: now,
            last_title: title,
            cached_hits: Vec::new(),
            cached_canvas: UiRect::new(0.0, 0.0, 0.0, 0.0),
            last_hover_idx: None,
            last_cursor_icon: CursorIcon::Default,
            alt_solo_pending: false,
            focused: true,
            before: None,
        };
        pane.fit(ctrl, size, scale);
        self.panes.push(pane);
    }

    fn pane(&mut self, key: WindowKey) -> Option<&mut Pane> {
        self.panes.iter_mut().find(|p| p.key == key)
    }

    /// Does what the workspace leaves to the desktop.
    fn obey(&mut self, event_loop: &ActiveEventLoop, orders: Vec<Shell>) {
        for order in orders {
            match order {
                Shell::Create(key) => self.create(event_loop, key),
                Shell::Close(key) => self.panes.retain(|p| p.key != key),
                Shell::Focus(key) => {
                    if let Some(pane) = self.pane(key) {
                        pane.window.set_minimized(false);
                        pane.window.focus_window();
                        pane.window.request_redraw();
                    }
                }
                Shell::Redraw(key) => {
                    if let Some(pane) = self.pane(key) {
                        pane.window.request_redraw();
                    }
                }
                Shell::Place(key, r) => {
                    if let Some(pane) = self.pane(key) {
                        pane.place(r);
                    }
                }
                Shell::Restore(key) => {
                    if let Some(pane) = self.pane(key) {
                        pane.restore();
                    }
                }
            }
        }
        if self.space.is_empty() {
            event_loop.exit();
        }
    }
}

impl ApplicationHandler<AidEvent> for DesktopApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.panes.is_empty() {
            for key in self.space.keys() {
                self.create(event_loop, key);
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        for key in self.space.tick() {
            if let Some(pane) = self.pane(key) {
                pane.window.request_redraw();
            }
        }
        let now = Instant::now();
        let blink_interval = Duration::from_millis(530);
        let mut next = now + blink_interval;
        // Only the window with the keyboard has a blinking cursor.
        for pane in self.panes.iter_mut().filter(|p| p.focused) {
            let Some(ctrl) = self.space.enter(pane.key) else {
                continue;
            };
            if pane.last_blink.elapsed() >= blink_interval {
                pane.last_blink = now;
                ctrl.handle_event(UiEvent::TickBlink);
                pane.window.request_redraw();
            }
            next = next.min(pane.last_blink + blink_interval);
            if ctrl.replays_ink() {
                let ms = now.duration_since(pane.last_step).as_secs_f64() * 1_000.0;
                ctrl.advance_replay(ms.min(100.0));
                pane.last_step = now;
                pane.window.request_redraw();
                next = next.min(now + Duration::from_millis(33));
            }
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(next));
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(pane) = self.panes.iter_mut().find(|p| p.window.id() == id) else {
            return;
        };
        pane.aids.process_event(&pane.window, &event);
        let key = pane.key;
        if event == WindowEvent::CloseRequested {
            let desk = pane.desk();
            pane.window.request_redraw();
            let orders = self.space.close_window(key, desk);
            self.obey(event_loop, orders);
            return;
        }
        let title = self.space.title(key);
        let Some(ctrl) = self.space.enter(key) else {
            return;
        };
        if event == WindowEvent::RedrawRequested {
            pane.sync_window_title(&title);
            pane.redraw(ctrl, &mut self.graphics);
            pane.describe(ctrl);
            return;
        }
        let before = ctrl.settings.look.scaling;
        pane.handle(ctrl, event);
        let scaled = ctrl.settings.look.scaling != before;
        pane.sync_full_screen(ctrl);
        let desk = pane.desk();
        let orders = self.space.settle(key, desk);
        self.obey(event_loop, orders);
        if scaled {
            for pane in &self.panes {
                pane.window.request_redraw();
            }
        }
    }

    /// A screen reader or another aid wants to know or do something.
    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: AidEvent) {
        let Some(pane) = self
            .panes
            .iter_mut()
            .find(|p| p.window.id() == event.window_id)
        else {
            return;
        };
        let key = pane.key;
        let Some(ctrl) = self.space.enter(key) else {
            return;
        };
        match event.window_event {
            AidWindowEvent::InitialTreeRequested => {
                pane.describe(ctrl);
            }
            AidWindowEvent::ActionRequested(request) => {
                if ctrl.do_accesskit_action(&request) {
                    pane.window.request_redraw();
                    let desk = pane.desk();
                    let orders = self.space.settle(key, desk);
                    self.obey(event_loop, orders);
                }
            }
            AidWindowEvent::AccessibilityDeactivated => {}
        }
    }
}

fn map_mods(m: ModifiersState) -> Modifiers {
    Modifiers {
        ctrl: m.control_key(),
        shift: m.shift_key(),
        alt: m.alt_key(),
        meta: m.super_key(),
    }
}

fn map_named_key(key: &Key) -> Option<UiKey> {
    match key {
        Key::Named(NamedKey::Enter) => Some(UiKey::Enter),
        Key::Named(NamedKey::Backspace) => Some(UiKey::Backspace),
        Key::Named(NamedKey::Delete) => Some(UiKey::Delete),
        Key::Named(NamedKey::Tab) => Some(UiKey::Tab),
        Key::Named(NamedKey::Space) => Some(UiKey::Space),
        Key::Named(NamedKey::ArrowLeft) => Some(UiKey::Left),
        Key::Named(NamedKey::ArrowRight) => Some(UiKey::Right),
        Key::Named(NamedKey::ArrowUp) => Some(UiKey::Up),
        Key::Named(NamedKey::ArrowDown) => Some(UiKey::Down),
        Key::Named(NamedKey::Home) => Some(UiKey::Home),
        Key::Named(NamedKey::End) => Some(UiKey::End),
        Key::Named(NamedKey::PageUp) => Some(UiKey::PageUp),
        Key::Named(NamedKey::PageDown) => Some(UiKey::PageDown),
        Key::Named(NamedKey::Escape) => Some(UiKey::Escape),
        Key::Named(NamedKey::F1) => Some(UiKey::F(1)),
        Key::Named(NamedKey::F2) => Some(UiKey::F(2)),
        Key::Named(NamedKey::F3) => Some(UiKey::F(3)),
        Key::Named(NamedKey::F4) => Some(UiKey::F(4)),
        Key::Named(NamedKey::F5) => Some(UiKey::F(5)),
        Key::Named(NamedKey::F6) => Some(UiKey::F(6)),
        Key::Named(NamedKey::F7) => Some(UiKey::F(7)),
        Key::Named(NamedKey::F8) => Some(UiKey::F(8)),
        Key::Named(NamedKey::F9) => Some(UiKey::F(9)),
        Key::Named(NamedKey::F10) => Some(UiKey::F(10)),
        Key::Named(NamedKey::F11) => Some(UiKey::F(11)),
        Key::Named(NamedKey::F12) => Some(UiKey::F12),
        _ => None,
    }
}

fn map_char_key(key: &Key) -> Option<UiKey> {
    match key {
        Key::Character(s) => s.chars().next().map(UiKey::Char),
        _ => None,
    }
}

/// Launches the native cross-platform Kata desktop window.
pub fn run_desktop_app(
    mut controller: AppController,
    keepers: Option<KeeperMaker>,
    start: StartSignal,
) -> Result<(), String> {
    tracing::info!("Starting Kata desktop shell");
    let event_loop = EventLoop::<AidEvent>::with_user_event()
        .build()
        .map_err(|e| e.to_string())?;
    if controller.current_file.is_none() {
        controller.use_document_folder();
    }
    let mut app = DesktopApp {
        space: Workspace::new(controller, keepers, |ctrl| {
            ctrl.may_start_programs = true;
            ctrl.spell_checker.use_installed_dictionaries();
            ctrl.refresh_spellcheck();
        }),
        panes: Vec::new(),
        proxy: event_loop.create_proxy(),
        graphics: Graphics::default(),
        start,
    };
    event_loop.run_app(&mut app).map_err(|e| e.to_string())?;
    app.space.finish();
    Ok(())
}
