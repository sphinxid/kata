use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use kata_render::{CpuPageRenderer, RenderBackend, resolve_runtime_backend};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{CursorIcon, Window, WindowAttributes, WindowId};

use crate::controller::{AppController, DragMode, Modifiers, UiEvent, UiKey};
use crate::widgets::{ActivePopover, HitTarget, UiRect, WidgetAction};

struct DesktopApp {
    controller: AppController,
    renderer: CpuPageRenderer,
    window: Option<Rc<Window>>,
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    surface_size: (u32, u32),
    modifiers: ModifiersState,
    cursor_pos: (f32, f32),
    scale_factor: f32,
    last_click_time: Instant,
    last_click_pos: (f32, f32),
    click_count: u8,
    last_blink: Instant,
    last_title: String,
    cached_hits: Vec<HitTarget>,
    cached_canvas: UiRect,
    last_hover_idx: Option<usize>,
    last_cursor_icon: CursorIcon,
    alt_solo_pending: bool,
    keeper: Option<Box<dyn SessionKeeper>>,
}

/// Protects unsaved work while the app runs.
pub trait SessionKeeper {
    /// Called after every batch of events.
    fn sync(&mut self, ctrl: &mut AppController);
    /// Called when the user closes the app, having saved or discarded the work.
    fn finish(&mut self);
}

impl DesktopApp {
    fn now_ms() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64)
    }

    fn sync_window_title(&mut self) {
        let title = format!("{} — Kata", self.controller.display_document_title());
        if title != self.last_title
            && let Some(win) = &self.window
        {
            win.set_title(&title);
            self.last_title = title;
        }
    }

    fn update_cursor_icon_and_hover(&mut self) -> bool {
        let (x, y) = self.cursor_pos;
        let hit_idx = self
            .cached_hits
            .iter()
            .rposition(|h| self.controller.hit_covers(h, x, y));
        let icon = if let Some(idx) = hit_idx {
            match self.cached_hits[idx].action {
                WidgetAction::TableResizeCol { .. } => CursorIcon::EwResize,
                WidgetAction::TableResizeRow { .. } => CursorIcon::NsResize,
                WidgetAction::TableResizeCorner { .. } => CursorIcon::NwseResize,
                WidgetAction::TableSelectAll(_) | WidgetAction::ObjectSelect(_) => CursorIcon::Move,
                WidgetAction::ObjectRotate(_) => CursorIcon::Grab,
                WidgetAction::ObjectResize { octant, .. } => match octant {
                    0 => CursorIcon::EwResize,
                    1 => CursorIcon::NwseResize,
                    2 => CursorIcon::NsResize,
                    _ => CursorIcon::NeswResize,
                },
                WidgetAction::ClickField { .. } => CursorIcon::Text,
                WidgetAction::Noop => CursorIcon::Default,
                _ => CursorIcon::Pointer,
            }
        } else if !self.controller.backstage_open && self.cached_canvas.contains(x, y) {
            CursorIcon::Text
        } else {
            CursorIcon::Default
        };
        if icon != self.last_cursor_icon
            && let Some(win) = &self.window
        {
            win.set_cursor(icon);
            self.last_cursor_icon = icon;
        }
        let hover_changed = hit_idx != self.last_hover_idx;
        self.last_hover_idx = hit_idx;
        hover_changed
    }

    fn redraw(&mut self) {
        self.sync_window_title();
        let Some(surface) = self.surface.as_mut() else {
            return;
        };
        let w = self.controller.viewport_width.max(1);
        let h = self.controller.viewport_height.max(1);
        if self.surface_size != (w, h)
            && let (Some(nw), Some(nh)) = (NonZeroU32::new(w), NonZeroU32::new(h))
        {
            let _ = surface.resize(nw, nh);
            self.surface_size = (w, h);
        }
        if let Ok(mut buf) = surface.buffer_mut() {
            let (hits, canvas_rect) = self
                .controller
                .render_frame_into_xrgb(&mut self.renderer, &mut buf);
            let _ = buf.present();
            self.cached_hits = hits;
            self.cached_canvas = canvas_rect;
            let (x, y) = self.cursor_pos;
            self.last_hover_idx = self.cached_hits.iter().rposition(|h| h.rect.contains(x, y));
        }
    }
}

impl ApplicationHandler for DesktopApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let title = format!("{} — Kata", self.controller.display_document_title());
        let attrs = WindowAttributes::default()
            .with_title(title.clone())
            .with_inner_size(winit::dpi::LogicalSize::new(
                self.controller.viewport_width,
                self.controller.viewport_height,
            ));
        if let Ok(win) = event_loop.create_window(attrs) {
            self.scale_factor = win.scale_factor() as f32;
            let phys = win.inner_size();
            self.controller.handle_event(UiEvent::Resize {
                width: phys.width.max(320),
                height: phys.height.max(240),
            });
            win.set_ime_allowed(true);
            let win = Rc::new(win);
            if let Ok(ctx) = softbuffer::Context::new(Rc::clone(&win))
                && let Ok(surface) = softbuffer::Surface::new(&ctx, Rc::clone(&win))
            {
                self.surface = Some(surface);
            }
            self.last_title = title;
            win.request_redraw();
            self.window = Some(win);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let fonts = self.controller.poll_font_downloads();
        let printing = self.controller.poll_printing();
        if (fonts || printing)
            && let Some(win) = &self.window
        {
            win.request_redraw();
        }
        match self.keeper.as_mut() {
            Some(keeper) => keeper.sync(&mut self.controller),
            None => drop(self.controller.drain_wal_records()),
        }
        let blink_interval = Duration::from_millis(530);
        let elapsed = self.last_blink.elapsed();
        if elapsed >= blink_interval {
            self.last_blink = Instant::now();
            self.controller.handle_event(UiEvent::TickBlink);
            if let Some(win) = &self.window {
                win.request_redraw();
            }
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(self.last_blink + blink_interval));
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                if self.controller.request_close_window() {
                    event_loop.exit();
                } else if let Some(win) = &self.window {
                    win.request_redraw();
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.scale_factor = scale_factor as f32;
                if let Some(win) = &self.window {
                    win.request_redraw();
                }
            }
            WindowEvent::Resized(size) => {
                self.controller.handle_event(UiEvent::Resize {
                    width: size.width,
                    height: size.height,
                });
                if let Some(win) = &self.window {
                    win.request_redraw();
                }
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
                self.controller
                    .handle_event(UiEvent::ModifiersChanged(map_mods(next)));
                if self.controller.drag_mode != DragMode::None
                    && let Some(win) = &self.window
                {
                    win.request_redraw();
                }
                if alt_pressed_alone {
                    self.alt_solo_pending = true;
                } else if alt_released && self.alt_solo_pending {
                    self.alt_solo_pending = false;
                    self.controller.handle_event(UiEvent::KeyDown {
                        key: UiKey::AltOnly,
                        mods: map_mods(self.modifiers),
                        timestamp_ms: Self::now_ms(),
                    });
                    if let Some(win) = &self.window {
                        win.request_redraw();
                    }
                } else if next.control_key() || next.shift_key() || next.super_key() {
                    self.alt_solo_pending = false;
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_pos = (position.x as f32, position.y as f32);
                self.controller.handle_event(UiEvent::PointerMove {
                    x: self.cursor_pos.0,
                    y: self.cursor_pos.1,
                });
                let hover_changed = self.update_cursor_icon_and_hover();
                let needs_redraw = hover_changed
                    || self.controller.drag_mode != DragMode::None
                    || matches!(
                        self.controller.active_popover,
                        Some(ActivePopover::TableGrid)
                    );
                if needs_redraw && let Some(win) = &self.window {
                    win.request_redraw();
                }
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

                self.controller.handle_event(UiEvent::PointerDown {
                    x: self.cursor_pos.0,
                    y: self.cursor_pos.1,
                    clicks: self.click_count,
                    mods: map_mods(self.modifiers),
                });
                if let Some(win) = &self.window {
                    win.request_redraw();
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                self.controller.handle_event(UiEvent::PointerUp {
                    x: self.cursor_pos.0,
                    y: self.cursor_pos.1,
                });
                if let Some(win) = &self.window {
                    win.request_redraw();
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } => {
                self.controller.handle_event(UiEvent::ContextMenu {
                    x: self.cursor_pos.0,
                    y: self.cursor_pos.1,
                });
                if let Some(win) = &self.window {
                    win.request_redraw();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y * 48.0,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32,
                };
                if map_mods(self.modifiers).primary() {
                    self.controller
                        .handle_event(UiEvent::ZoomWheel { delta: dy });
                } else {
                    self.controller
                        .handle_event(UiEvent::Scroll { delta_y: dy });
                }
                if let Some(win) = &self.window {
                    win.request_redraw();
                }
            }
            WindowEvent::Ime(ime) => {
                self.last_blink = Instant::now();
                match ime {
                    Ime::Preedit(text, _) => {
                        self.controller.handle_event(UiEvent::ImePreedit(text));
                    }
                    Ime::Commit(text) => {
                        self.controller.handle_event(UiEvent::ImeCommit {
                            text,
                            timestamp_ms: Self::now_ms(),
                        });
                    }
                    _ => {}
                }
                if let Some(win) = &self.window {
                    win.request_redraw();
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                self.alt_solo_pending = false;
                let mods = map_mods(self.modifiers);
                let ts = Self::now_ms();
                self.last_blink = Instant::now();

                // Named keys (Enter, Backspace, Arrows, Tab, Esc, Delete) OR Ctrl/Cmd/Alt shortcuts -> KeyDown
                if let Some(named) = map_named_key(&event.logical_key) {
                    self.controller.handle_event(UiEvent::KeyDown {
                        key: named,
                        mods,
                        timestamp_ms: ts,
                    });
                } else if mods.primary() || mods.alt {
                    if let Some(ch_key) = map_char_key(&event.logical_key) {
                        self.controller.handle_event(UiEvent::KeyDown {
                            key: ch_key,
                            mods,
                            timestamp_ms: ts,
                        });
                    }
                } else if let Some(txt) = event.text {
                    let s = txt.to_string();
                    if !s.is_empty() && !s.chars().all(char::is_control) {
                        self.controller.handle_event(UiEvent::TextInput {
                            text: s,
                            timestamp_ms: ts,
                        });
                    }
                } else if let Some(ch_key) = map_char_key(&event.logical_key) {
                    self.controller.handle_event(UiEvent::KeyDown {
                        key: ch_key,
                        mods,
                        timestamp_ms: ts,
                    });
                }
                if let Some(win) = &self.window {
                    win.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                if self.controller.should_exit {
                    event_loop.exit();
                    return;
                }
                self.redraw();
            }
            _ => {}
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
    keeper: Option<Box<dyn SessionKeeper>>,
) -> Result<(), String> {
    controller.may_start_programs = true;
    if controller.current_file.is_none() {
        controller.use_document_folder();
    }
    controller.spell_checker.use_installed_dictionaries();
    controller.refresh_spellcheck();
    let backend = resolve_runtime_backend(RenderBackend::select_default());
    tracing::info!("Starting Kata desktop shell (resolved backend: {backend:?})");
    let event_loop = EventLoop::new().map_err(|e| e.to_string())?;
    let now = Instant::now();
    let mut app = DesktopApp {
        controller,
        renderer: CpuPageRenderer::new_desktop(),
        window: None,
        surface: None,
        surface_size: (0, 0),
        modifiers: ModifiersState::empty(),
        cursor_pos: (-1.0, -1.0),
        scale_factor: 1.0,
        last_click_time: now.checked_sub(Duration::from_secs(10)).unwrap_or(now),
        last_click_pos: (0.0, 0.0),
        click_count: 1,
        last_blink: now,
        last_title: String::new(),
        cached_hits: Vec::new(),
        cached_canvas: UiRect::new(0.0, 0.0, 0.0, 0.0),
        last_hover_idx: None,
        last_cursor_icon: CursorIcon::Default,
        alt_solo_pending: false,
        keeper,
    };
    event_loop.run_app(&mut app).map_err(|e| e.to_string())?;
    if let Some(keeper) = app.keeper.as_mut() {
        keeper.finish();
    }
    Ok(())
}
