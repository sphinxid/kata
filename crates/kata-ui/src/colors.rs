//! Choosing a colour: the menus with theme and standard colours, and the "Colors" dialog.

use kata_model::shape::{Fill, Tone};
use kata_model::style::{ColorValue, ThemeColorSlot};
use kata_primitives::Color;
use kata_render::UiDrawCmd;
use serde::{Deserialize, Serialize};

use crate::controller::{AppController, DragMode};
use crate::form::{Form, FormAction, Input, Key, Unit, act};
use crate::forms::FormKind;
use crate::object_change::{Change, LineChange};
use crate::paint::Paint;
use crate::widgets::UiRect;

/// What a colour is chosen for.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ColorFor {
    Text,
    /// Behind the selected text, or behind whole paragraphs.
    Shading,
    Underline,
    Page,
    Cells,
    TablePen,
    Fill,
    Outline,
    TextFill,
    TextOutline,
    /// A field of the dialog below.
    Field(Key),
}

/// Colours that buttons use again, and the last ones from the "Colors" dialog.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorMemory {
    pub text: Option<ColorValue>,
    pub highlight: Option<Color>,
    pub shading: Option<ColorValue>,
    pub recent: Vec<Color>,
}

impl Default for ColorMemory {
    fn default() -> Self {
        Self {
            text: Some(ColorValue::Rgb(Color::rgb(0xFF, 0, 0))),
            highlight: Some(HIGHLIGHTS[0].1),
            shading: Some(ColorValue::Theme {
                slot: ThemeColorSlot::Light1,
                tint: None,
                shade: Some(0xD8),
            }),
            recent: Vec::new(),
        }
    }
}

/// The colours of a highlighter that Word files can have.
pub(crate) const HIGHLIGHTS: [(&str, Color); 15] = [
    ("Yellow", Color::rgb(0xFF, 0xFF, 0)),
    ("Bright Green", Color::rgb(0, 0xFF, 0)),
    ("Turquoise", Color::rgb(0, 0xFF, 0xFF)),
    ("Pink", Color::rgb(0xFF, 0, 0xFF)),
    ("Blue", Color::rgb(0, 0, 0xFF)),
    ("Red", Color::rgb(0xFF, 0, 0)),
    ("Dark Blue", Color::rgb(0, 0, 0x80)),
    ("Teal", Color::rgb(0, 0x80, 0x80)),
    ("Green", Color::rgb(0, 0x80, 0)),
    ("Violet", Color::rgb(0x80, 0, 0x80)),
    ("Dark Red", Color::rgb(0x80, 0, 0)),
    ("Dark Yellow", Color::rgb(0x80, 0x80, 0)),
    ("Gray 50%", Color::rgb(0x80, 0x80, 0x80)),
    ("Gray 25%", Color::rgb(0xC0, 0xC0, 0xC0)),
    ("Black", Color::rgb(0, 0, 0)),
];

pub(crate) const STANDARD: [(&str, Color); 10] = [
    ("Dark Red", Color::rgb(0xC0, 0, 0)),
    ("Red", Color::rgb(0xFF, 0, 0)),
    ("Orange", Color::rgb(0xFF, 0xC0, 0)),
    ("Yellow", Color::rgb(0xFF, 0xFF, 0)),
    ("Light Green", Color::rgb(0x92, 0xD0, 0x50)),
    ("Green", Color::rgb(0, 0xB0, 0x50)),
    ("Light Blue", Color::rgb(0, 0xB0, 0xF0)),
    ("Blue", Color::rgb(0, 0x70, 0xC0)),
    ("Dark Blue", Color::rgb(0, 0x20, 0x60)),
    ("Purple", Color::rgb(0x70, 0x30, 0xA0)),
];

const THEME: [(ThemeColorSlot, &str); 10] = [
    (ThemeColorSlot::Light1, "White"),
    (ThemeColorSlot::Dark1, "Black"),
    (ThemeColorSlot::Light2, "Light Gray"),
    (ThemeColorSlot::Dark2, "Dark Blue-Gray"),
    (ThemeColorSlot::Accent1, "Accent 1"),
    (ThemeColorSlot::Accent2, "Accent 2"),
    (ThemeColorSlot::Accent3, "Accent 3"),
    (ThemeColorSlot::Accent4, "Accent 4"),
    (ThemeColorSlot::Accent5, "Accent 5"),
    (ThemeColorSlot::Accent6, "Accent 6"),
];

/// The colour itself and five lighter or darker ones, as Word offers them.
fn shades(slot: ThemeColorSlot) -> [(Option<u8>, Option<u8>, &'static str); 6] {
    use ThemeColorSlot as S;
    match slot {
        S::Light1 => [
            (None, None, ""),
            (None, Some(0xF2), ", Darker 5%"),
            (None, Some(0xD8), ", Darker 15%"),
            (None, Some(0xBF), ", Darker 25%"),
            (None, Some(0xA5), ", Darker 35%"),
            (None, Some(0x7F), ", Darker 50%"),
        ],
        S::Dark1 => [
            (None, None, ""),
            (Some(0x7F), None, ", Lighter 50%"),
            (Some(0xA5), None, ", Lighter 35%"),
            (Some(0xBF), None, ", Lighter 25%"),
            (Some(0xD8), None, ", Lighter 15%"),
            (Some(0xF2), None, ", Lighter 5%"),
        ],
        S::Light2 => [
            (None, None, ""),
            (None, Some(0xE5), ", Darker 10%"),
            (None, Some(0xBF), ", Darker 25%"),
            (None, Some(0x7F), ", Darker 50%"),
            (None, Some(0x3F), ", Darker 75%"),
            (None, Some(0x19), ", Darker 90%"),
        ],
        _ => [
            (None, None, ""),
            (Some(0x33), None, ", Lighter 80%"),
            (Some(0x66), None, ", Lighter 60%"),
            (Some(0x99), None, ", Lighter 40%"),
            (None, Some(0xBF), ", Darker 25%"),
            (None, Some(0x7F), ", Darker 50%"),
        ],
    }
}

/// Six rows of the ten theme colours.
pub(crate) fn theme_colors() -> Vec<(String, ColorValue)> {
    let mut out = Vec::new();
    for row in 0..6 {
        for (slot, name) in THEME {
            let (tint, shade, how) = shades(slot)[row];
            out.push((
                format!("{name}{how}"),
                ColorValue::Theme { slot, tint, shade },
            ));
        }
    }
    out
}

// ---------------------------------------------------------------------------------- hue and light

/// A colour as hue, saturation and light, each from 0 to 1.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Hsl {
    pub hue: f32,
    pub sat: f32,
    pub light: f32,
}

impl Hsl {
    pub fn of(color: Color) -> Self {
        let [r, g, b] = [color.r, color.g, color.b].map(|v| f32::from(v) / 255.0);
        let (top, low) = (r.max(g).max(b), r.min(g).min(b));
        let (light, span) = (f32::midpoint(top, low), top - low);
        if span <= f32::EPSILON {
            return Self {
                hue: 0.0,
                sat: 0.0,
                light,
            };
        }
        let sixth = if color.r >= color.g && color.r >= color.b {
            ((g - b) / span).rem_euclid(6.0)
        } else if color.g >= color.b {
            (b - r) / span + 2.0
        } else {
            (r - g) / span + 4.0
        };
        Self {
            hue: sixth / 6.0,
            sat: span / (1.0 - (2.0 * light - 1.0).abs()),
            light,
        }
    }

    pub fn color(self) -> Color {
        let reach = self.sat * self.light.min(1.0 - self.light);
        let part = |n: f32| {
            let k = (n + self.hue * 12.0).rem_euclid(12.0);
            let v = self.light - reach * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0);
            (v * 255.0).round().clamp(0.0, 255.0) as u8
        };
        Color::rgb(part(0.0), part(8.0), part(4.0))
    }
}

pub(crate) fn hex(color: Color) -> String {
    format!("#{:02X}{:02X}{:02X}", color.r, color.g, color.b)
}

// ------------------------------------------------------------------------------ parts of the dialog

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum WellKind {
    /// Colours in the cells of a honeycomb, and greys.
    Honeycomb,
    /// All colours, and how light they are.
    Spectrum,
    /// The new colour above the one there was.
    Compare,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Well {
    pub kind: WellKind,
    pub now: Hsl,
    pub was: Option<Color>,
}

const RINGS: i32 = 6;
/// From a corner of a cell to its middle.
const CELL: f32 = 11.5;
const SLIDER: f32 = 16.0;

impl Well {
    pub(crate) fn height(&self) -> f32 {
        match self.kind {
            WellKind::Honeycomb => 278.0,
            WellKind::Spectrum => 200.0,
            WellKind::Compare => 140.0,
        }
    }

    /// The middles of the cells and their colours.
    fn cells(place: UiRect) -> Vec<(f32, f32, Color)> {
        let across = CELL * 3.0_f32.sqrt();
        let (cx, cy) = (
            place.x + place.w * 0.5,
            place.y + CELL * (1.5 * RINGS as f32 + 1.0) + 2.0,
        );
        let mut out = Vec::new();
        for row in -RINGS..=RINGS {
            let from = (-RINGS).max(-RINGS - row);
            let to = RINGS.min(RINGS - row);
            for column in from..=to {
                let x = across * (column as f32 + row as f32 * 0.5);
                let y = CELL * 1.5 * row as f32;
                let ring = column.abs().max(row.abs()).max((column + row).abs());
                let light = [1.0, 0.94, 0.86, 0.76, 0.64, 0.5, 0.32][ring as usize];
                let hue = (y.atan2(x) / std::f32::consts::TAU).rem_euclid(1.0);
                let color = Hsl {
                    hue,
                    sat: 1.0,
                    light,
                };
                out.push((cx + x, cy + y, color.color()));
            }
        }
        // White, black and the greys between them
        let y = place.y + 262.0;
        for n in 0..14_u8 {
            let v = 255 - (f32::from(n) * 255.0 / 13.0).round() as u8;
            let x = cx + across * (f32::from(n) - 6.5) * 0.98;
            out.push((x, y, Color::rgb(v, v, v)));
        }
        out
    }

    /// The square with all colours and the bar beside it.
    fn spectrum(place: UiRect) -> (UiRect, UiRect) {
        let square = UiRect::new(place.x, place.y, place.w - SLIDER - 16.0, place.h);
        let bar = UiRect::new(place.x + place.w - SLIDER - 6.0, place.y, SLIDER, place.h);
        (square, bar)
    }

    pub(crate) fn draw(&self, p: &mut Paint<'_>, place: UiRect) {
        let (edge, accent) = (p.pal.border, p.pal.accent);
        let now = self.now.color();
        match self.kind {
            WellKind::Honeycomb => {
                let mut chosen = None;
                for (x, y, color) in Self::cells(place) {
                    let corner = |r: f32| {
                        (0..6)
                            .map(|n| {
                                let turn = std::f32::consts::FRAC_PI_3 * (n as f32 + 0.5);
                                (x + r * turn.cos(), y + r * turn.sin())
                            })
                            .collect::<Vec<_>>()
                    };
                    // A rectangle inside the cell, so that neighbours do not overlap.
                    let r = UiRect::new(x - 10.0, y - 8.5, 20.0, 17.0);
                    if p.over(r) || (color == now && chosen.is_none()) {
                        if color == now {
                            chosen = Some((corner(CELL + 2.5), corner(CELL - 0.5), color));
                        } else {
                            chosen = chosen.or(Some((corner(CELL + 1.5), corner(CELL), color)));
                        }
                    }
                    p.cmds.push(UiDrawCmd::FillPolygon {
                        points: corner(CELL),
                        color: edge,
                    });
                    p.cmds.push(UiDrawCmd::FillPolygon {
                        points: corner(CELL - 0.8),
                        color,
                    });
                    p.hit(r, act(FormAction::Paint(color)), "");
                }
                if let Some((outer, inner, color)) = chosen {
                    for (points, color) in [(outer, accent), (inner, color)] {
                        p.cmds.push(UiDrawCmd::FillPolygon { points, color });
                    }
                }
            }
            WellKind::Spectrum => {
                let (square, bar) = Self::spectrum(place);
                let rainbow = (0..=6_u16).map(|n| {
                    let color = Hsl {
                        hue: f32::from(n) / 6.0,
                        sat: 1.0,
                        light: 0.5,
                    };
                    (n * 1000 / 6, color.color())
                });
                p.gradient(square, false, rainbow.collect());
                let grey = Color::rgb(0x80, 0x80, 0x80);
                p.gradient(
                    square,
                    true,
                    vec![(0, Color { a: 0, ..grey }), (1000, grey)],
                );
                let full = Hsl {
                    light: 0.5,
                    ..self.now
                };
                let light = [(0, Color::WHITE), (500, full.color()), (1000, Color::BLACK)];
                p.gradient(bar, true, light.to_vec());
                p.outline(square, 0.0, 1.0, edge);
                p.outline(bar, 0.0, 1.0, edge);
                let (x, y) = (
                    square.x + square.w * self.now.hue,
                    square.y + square.h * (1.0 - self.now.sat),
                );
                for (r, wide, color) in [(6.0, 3.0, Color::WHITE), (6.0, 1.2, Color::BLACK)] {
                    let ring = UiRect::new(x - r, y - r, 2.0 * r, 2.0 * r);
                    p.outline(ring, r, wide, color);
                }
                let y = bar.y + bar.h * (1.0 - self.now.light);
                p.arrow((bar.x + bar.w + 5.0, y), (-1.0, 0.0), 4.0, p.pal.text);
                p.hit(square, act(FormAction::Spectrum { light: false }), "");
                let wide = UiRect::new(bar.x, bar.y, bar.w + 12.0, bar.h);
                p.hit(wide, act(FormAction::Spectrum { light: true }), "");
            }
            WellKind::Compare => {
                let (x, muted) = (place.x + 6.0, p.pal.text_muted);
                let r = UiRect::new(x, place.y + 18.0, place.w - 12.0, 40.0);
                p.write((x, place.y + 12.0), 11.5, false, muted, "New");
                p.fill(r, 0.0, now);
                let below = UiRect::new(r.x, r.y + r.h, r.w, r.h);
                p.fill(below, 0.0, self.was.unwrap_or(p.pal.input_bg));
                p.outline(UiRect::new(r.x, r.y, r.w, 80.0), 0.0, 1.0, edge);
                let text = if self.was.is_some() {
                    "Current"
                } else {
                    "Current: none"
                };
                p.write((x, place.y + 112.0), 11.5, false, muted, text);
                p.write((x, place.y + 132.0), 11.5, true, p.pal.text, &hex(now));
            }
        }
    }
}

const SCALES: [(&str, f32); 2] = [("RGB", 255.0), ("HSL", 255.0)];

impl Form {
    fn well(&self) -> Option<Well> {
        self.parts.iter().find_map(|p| match p.input {
            Input::Well(well) => Some(well),
            _ => None,
        })
    }

    /// Shows a colour in all fields but the one that is being typed in.
    fn paint(&mut self, to: Hsl, but: Key) {
        for part in &mut self.parts {
            if let Input::Well(well) = &mut part.input {
                well.now = to;
            }
        }
        let color = to.color();
        let hsl = self.chosen("model") == Some(1);
        let (names, values) = if hsl {
            let values = [to.hue, to.sat, to.light].map(|v| (v * SCALES[1].1).round());
            (["Hue:", "Sat:", "Lum:"], values)
        } else {
            let values = [color.r, color.g, color.b].map(f32::from);
            (["Red:", "Green:", "Blue:"], values)
        };
        for ((key, name), value) in ["one", "two", "three"].into_iter().zip(names).zip(values) {
            if let Some(part) = self.part_mut(key) {
                part.label = name.to_string();
            }
            if key != but {
                self.set_number(key, f64::from(value));
            }
        }
        if but != "hex" {
            self.set_text("hex", hex(color));
        }
    }
}

impl AppController {
    /// The colour there is now, if any.
    pub(crate) fn color_now(&self, what: ColorFor) -> Option<Color> {
        let theme = &self.doc.theme;
        let solid = |fill: &Fill| fill.main_tone().map(|t| t.resolve(theme));
        let rpr = self.active_resolved_run_props();
        match what {
            ColorFor::Text => Some(rpr.color),
            ColorFor::TextFill => {
                let fill = rpr.effects.as_ref().and_then(|e| e.fill.as_ref());
                fill.and_then(solid).or(Some(rpr.color))
            }
            ColorFor::Underline => Some(rpr.underline_color),
            ColorFor::Shading => rpr.shading.or_else(|| {
                let here = self.doc.paragraph(self.doc.selection.head.paragraph)?;
                let color = here.props.shading.as_ref()?;
                Some(color.resolve(theme, Color::WHITE))
            }),
            ColorFor::Page => self.doc.settings.page_color,
            ColorFor::Fill => self.selected_shape().and_then(|s| solid(&s.fill)),
            ColorFor::Outline => {
                let line = self.selected_shape()?.line.as_ref()?;
                Some(line.tone.resolve(theme))
            }
            ColorFor::Field(key) => {
                let form = match &self.form {
                    Some(form) if !matches!(form.kind, FormKind::Colors(_)) => form,
                    _ => self.forms_below.last()?,
                };
                Some(form.color_of(key)?.resolve(theme, Color::BLACK))
            }
            ColorFor::Cells | ColorFor::TablePen | ColorFor::TextOutline => None,
        }
    }

    pub(crate) fn colors_form(&self, what: ColorFor) -> Form {
        let was = self.color_now(what);
        let now = Hsl::of(was.unwrap_or(Color::rgb(0x44, 0x72, 0xC4)));
        let mut f = Form::new(FormKind::Colors(what), "Colors", 460.0);
        let well = |kind| Input::Well(Well { kind, now, was });
        f.tab("Standard");
        f.add("honeycomb", "", 9, well(WellKind::Honeycomb));
        f.add("compare", "", 3, well(WellKind::Compare));
        f.tab("Custom");
        f.add("spectrum", "", 9, well(WellKind::Spectrum));
        f.add("compare", "", 3, well(WellKind::Compare));
        f.pick("model", "Color model:", 3, SCALES.map(|s| s.0), Some(0));
        for key in ["one", "two", "three"] {
            f.number(key, "Red:", 2, Unit::Count, None, 1.0, (0.0, 255.0));
        }
        f.text("hex", "Hex:", 3, "");
        f.paint(now, "");
        f
    }

    pub(crate) fn colors_form_changed(form: &mut Form, key: Key) {
        let Some(well) = form.well() else {
            return;
        };
        let part = |key| form.number_of(key).map(|v| v.round() as f32);
        let to = match key {
            "model" => Some(well.now),
            "hex" => Color::from_hex(form.text_of("hex")).map(Hsl::of),
            _ => (|| {
                let values = [part("one")?, part("two")?, part("three")?];
                Some(if form.chosen("model") == Some(1) {
                    let [hue, sat, light] = values.map(|v| v / SCALES[1].1);
                    Hsl { hue, sat, light }
                } else {
                    let [r, g, b] = values.map(|v| v as u8);
                    Hsl::of(Color::rgb(r, g, b))
                })
            })(),
        };
        // What is half typed changes nothing yet.
        if let Some(to) = to {
            form.paint(to, key);
        }
    }

    /// A colour was clicked in the dialog.
    pub(crate) fn paint_form(&mut self, color: Color) {
        if let Some(form) = &mut self.form {
            form.paint(Hsl::of(color), "");
        }
        if self.clicks == 2 {
            self.submit_form();
        }
    }

    pub(crate) fn start_spectrum(&mut self, light: bool) {
        self.drag_mode = DragMode::Spectrum { light };
        let (x, y) = self.hover_pos;
        self.drag_spectrum(light, x, y);
    }

    pub(crate) fn drag_spectrum(&mut self, light: bool, x: f32, y: f32) {
        let view = (self.viewport_width as f32, self.viewport_height as f32);
        let Some(form) = &mut self.form else {
            return;
        };
        let (Some(place), Some(well)) = (form.place_on_screen("spectrum", view), form.well())
        else {
            return;
        };
        let (square, bar) = Well::spectrum(place);
        let mut to = well.now;
        let up = |r: UiRect| 1.0 - ((y - r.y) / r.h).clamp(0.0, 1.0);
        if light {
            to.light = up(bar);
        } else {
            to.hue = ((x - square.x) / square.w).clamp(0.0, 1.0);
            to.sat = up(square);
            // Black and white have no hue to see.
            if to.light < 0.02 || to.light > 0.98 {
                to.light = 0.5;
            }
        }
        form.paint(to, "");
    }

    pub(crate) fn apply_colors(&mut self, form: &Form, what: ColorFor) -> Result<(), String> {
        if Color::from_hex(form.text_of("hex")).is_none() {
            return Err("Hex: six digits, such as #4472C4".to_string());
        }
        let Some(well) = form.well() else {
            return Ok(());
        };
        let color = well.now.color();
        let recent = &mut self.settings.colors.recent;
        recent.retain(|c| *c != color);
        recent.insert(0, color);
        recent.truncate(10);
        self.save_settings();
        if let ColorFor::Field(key) = what {
            if let Some(below) = self.forms_below.last_mut() {
                below.set_color(key, Some(ColorValue::Rgb(color)));
            }
        } else {
            self.use_color(what, Some(Tone::solid(ColorValue::Rgb(color))));
        }
        Ok(())
    }

    /// Whether shading goes behind the selected words and not behind whole paragraphs.
    fn shades_words(&self) -> bool {
        if self.doc.selection.is_collapsed() && !self.has_marks() {
            return false;
        }
        let ranges = self.selected_ranges();
        let whole = |range: &(kata_primitives::NodeId, usize, usize)| {
            let text = self.doc.paragraph(range.0).map(|p| p.plain_text().len());
            range.1 == 0 && Some(range.2) >= text
        };
        let first = ranges.first().map(|r| r.0);
        !ranges.iter().all(whole) && ranges.iter().all(|r| Some(r.0) == first)
    }

    /// Gives a colour to what is selected. `None` takes it away or makes it the usual one.
    pub(crate) fn use_color(&mut self, what: ColorFor, tone: Option<Tone>) {
        let value = tone.as_ref().map(|t| t.color.clone());
        let theme = self.doc.theme.clone();
        let plain = value.as_ref().map(|c| c.resolve(&theme, Color::BLACK));
        match what {
            ColorFor::Text => {
                self.settings.colors.text.clone_from(&value);
                self.toggle_run_format(|_, delta| {
                    delta.color = Some(value.unwrap_or(ColorValue::Auto));
                });
                self.save_settings();
            }
            ColorFor::Shading => {
                self.settings.colors.shading.clone_from(&value);
                let shaded = |id: &kata_primitives::NodeId| {
                    let runs = self.doc.paragraph(*id).map(|p| &p.runs);
                    runs.is_some_and(|runs| runs.iter().any(|r| r.props.shading.is_some()))
                };
                let words = self.selected_paragraphs().iter().any(shaded);
                if self.shades_words() || (value.is_none() && words) {
                    let color = value.clone().unwrap_or(ColorValue::Auto);
                    self.toggle_run_format(|_, delta| delta.shading = Some(color));
                }
                if !self.shades_words() {
                    self.edit_paragraphs("Shading", |props| props.shading.clone_from(&value));
                }
                self.save_settings();
            }
            ColorFor::Underline => {
                self.toggle_run_format(|cur, delta| {
                    delta.underline_color = Some(value.unwrap_or(ColorValue::Auto));
                    if cur.underline == kata_model::UnderlineStyle::None {
                        delta.underline = Some(kata_model::UnderlineStyle::Single);
                    }
                });
            }
            ColorFor::Page => self.set_page_color(plain),
            ColorFor::Cells => self.shade_cells(value.as_ref()),
            ColorFor::TablePen => self.apply_change(Change::PenColor(tone)),
            ColorFor::Fill => {
                self.apply_change(Change::Fill(tone.map_or(Fill::None, Fill::Solid)));
            }
            ColorFor::Outline => self.apply_change(Change::Line(LineChange::Color(tone))),
            ColorFor::TextFill => {
                self.apply_change(Change::TextFill(tone.map_or(Fill::None, Fill::Solid)));
            }
            ColorFor::TextOutline => {
                self.apply_change(Change::TextLine(LineChange::Color(tone)));
            }
            ColorFor::Field(_) => {}
        }
    }

    pub(crate) fn highlight_text(&mut self, color: Option<Color>) {
        if color.is_some() {
            self.settings.colors.highlight = color;
            self.save_settings();
        }
        // A colour that cannot be seen takes the highlighting away.
        let color = color.unwrap_or(Color::rgba(0, 0, 0, 0));
        self.toggle_run_format(|_, delta| delta.highlight = Some(color));
    }
}
