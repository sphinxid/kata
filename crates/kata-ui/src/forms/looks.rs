//! The dialogs for how shapes are filled with several colours, and for how objects look in space.

use kata_layout::objects::shape_commands;
use kata_model::shape::{
    Bevel, BevelKind, Fill, Geometry, Gradient, GradientKind, GradientStop, Line, Shape, Solid,
    Tone, WHOLE,
};
use kata_model::{ColorValue, ThemeColorSlot};
use kata_primitives::{Color, Emu, RectTwip, Twip};

use super::{FormData, FormKind, place};
use crate::controller::AppController;
use crate::form::{Form, Input, Key, Sample, Unit};

const MOST_STOPS: usize = 10;
const TURNS: [(Key, &str); 3] = [
    ("turn_x", "X rotation:"),
    ("turn_y", "Y rotation:"),
    ("turn_z", "Z rotation:"),
];

fn stop_names(gradient: &Gradient) -> Vec<String> {
    let name = |(n, s): (usize, &GradientStop)| format!("Stop {}: {}%", n + 1, s.at / 10);
    gradient.stops.iter().enumerate().map(name).collect()
}

/// The colour between two others.
fn between(theme: &kata_model::Theme, a: &Tone, b: &Tone) -> Tone {
    let (x, y) = (a.resolve(theme), b.resolve(theme));
    let mid = |a: u8, b: u8| a.midpoint(b);
    Tone {
        color: ColorValue::Rgb(Color::rgb(mid(x.r, y.r), mid(x.g, y.g), mid(x.b, y.b))),
        opacity: a.opacity.midpoint(b.opacity),
    }
}

fn sample_rect(room: (f32, f32), edge: f32) -> RectTwip {
    let side = |px: f32| Twip((px * 15.0) as i32);
    RectTwip::new(
        side(edge),
        side(edge),
        side(room.0 - edge * 2.0),
        side(room.1 - edge * 2.0),
    )
}

fn emu(twips: Option<f64>) -> Option<Emu> {
    twips.map(|v| Emu((v.max(0.0) * 635.0).round() as i64))
}

fn in_twips(v: Emu) -> f64 {
    v.0 as f64 / 635.0
}

impl AppController {
    // -------------------------------------------------------------------------------- gradients

    pub(super) fn gradient_form(&mut self) -> Option<Form> {
        let Some(fill) = self.selected_shape().map(|s| s.fill.clone()) else {
            self.say("Select a shape or text box first");
            return None;
        };
        let gradient = match fill {
            Fill::Gradient(gradient) => gradient,
            fill => {
                let usual = Tone::theme(ThemeColorSlot::Accent1);
                let to = fill.main_tone().cloned().unwrap_or(usual);
                let from = between(
                    &self.doc.theme,
                    &to,
                    &Tone::solid(ColorValue::Rgb(Color::WHITE)),
                );
                Gradient {
                    stops: vec![
                        GradientStop { at: 0, tone: from },
                        GradientStop { at: 1000, tone: to },
                    ],
                    kind: GradientKind::Linear { angle: 5_400_000 },
                }
            }
        };
        let mut f = Form::new(FormKind::GradientFill, "Gradient Fill", 560.0);
        let (radial, angle) = match gradient.kind {
            GradientKind::Linear { angle } => (0, angle),
            GradientKind::Radial => (1, 0),
        };
        f.pick(
            "kind",
            "Type:",
            4,
            ["Linear", "Radial, from the center"],
            Some(radial),
        );
        let degrees = f64::from(angle) / 60_000.0;
        f.number(
            "angle",
            "Angle:",
            3,
            Unit::Degrees,
            Some(degrees),
            15.0,
            (0.0, 359.9),
        );
        f.enable("angle", radial == 0);
        f.add("sample", "Preview:", 5, Input::Preview(96.0));
        f.list(
            "stops",
            "Gradient stops:",
            5,
            6,
            stop_names(&gradient),
            Some(0),
        );
        let first = &gradient.stops[0];
        f.color("color", "Color:", 4, "", Some(first.tone.color.clone()));
        let at = Some(f64::from(first.at) / 10.0);
        f.number(
            "position",
            "Position:",
            3,
            Unit::Percent,
            at,
            5.0,
            (0.0, 100.0),
        );
        let seen = Some(100.0 - f64::from(first.tone.opacity) / 10.0);
        f.number(
            "clear",
            "Transparency:",
            4,
            Unit::Percent,
            seen,
            5.0,
            (0.0, 100.0),
        );
        f.button("add", "Add Stop", 3);
        f.button("remove", "Remove Stop", 3);
        f.enable("remove", gradient.stops.len() > 2);
        f.note("Stops say which color is where. In between, one color turns into the next.");
        f.data = FormData::Gradient(Box::new(gradient));
        Some(f)
    }

    fn show_stop(f: &mut Form, n: usize) {
        let FormData::Gradient(gradient) = &f.data else {
            return;
        };
        let names = stop_names(gradient);
        let count = names.len();
        let Some(stop) = gradient.stops.get(n).cloned() else {
            return;
        };
        f.set_options("stops", names, Some(n));
        f.set_color("color", Some(stop.tone.color));
        f.set_number("position", f64::from(stop.at) / 10.0);
        f.set_number("clear", 100.0 - f64::from(stop.tone.opacity) / 10.0);
        f.enable("remove", count > 2);
        f.enable("add", count < MOST_STOPS);
    }

    pub(super) fn gradient_changed(f: &mut Form, key: Key) {
        let n = f.chosen("stops").unwrap_or(0);
        if key == "stops" {
            Self::show_stop(f, n);
            return;
        }
        let linear = f.chosen("kind") != Some(1);
        f.enable("angle", linear);
        let turn = f.number_of("angle").unwrap_or(0.0);
        let color = f.color_of("color");
        let permille = |key| f.number_of(key).map(|v| (v * 10.0).round() as u16);
        let (at, clear) = (permille("position"), permille("clear"));
        let FormData::Gradient(gradient) = &mut f.data else {
            return;
        };
        gradient.kind = if linear {
            GradientKind::Linear {
                angle: (turn * 60_000.0).round() as i32,
            }
        } else {
            GradientKind::Radial
        };
        let Some(stop) = gradient.stops.get_mut(n) else {
            return;
        };
        if let Some(color) = color {
            stop.tone.color = color;
        }
        if let Some(clear) = clear {
            stop.tone.opacity = WHOLE - clear.min(WHOLE);
        }
        if key == "position"
            && let Some(at) = at
        {
            stop.at = at.min(WHOLE);
            // The list stays in order while the position is typed; it is sorted when it is used.
            let names = stop_names(gradient);
            f.set_options("stops", names, Some(n));
        }
    }

    pub(super) fn press_in_gradient(&self, f: &mut Form, key: Key) {
        let n = f.chosen("stops").unwrap_or(0);
        let FormData::Gradient(gradient) = &mut f.data else {
            return;
        };
        gradient.stops.sort_by_key(|s| s.at);
        let count = gradient.stops.len();
        let n = n.min(count - 1);
        let shown = match key {
            "add" if count < MOST_STOPS => {
                // In the middle between this one and its neighbour
                let first = n.min(count - 2);
                let (a, b) = (&gradient.stops[first], &gradient.stops[first + 1]);
                let new = GradientStop {
                    at: a.at.midpoint(b.at),
                    tone: between(&self.doc.theme, &a.tone, &b.tone),
                };
                gradient.stops.insert(first + 1, new);
                first + 1
            }
            "remove" if count > 2 => {
                gradient.stops.remove(n);
                n.min(count - 2)
            }
            _ => return,
        };
        Self::show_stop(f, shown);
    }

    fn typed_gradient(f: &Form) -> Option<Fill> {
        let FormData::Gradient(gradient) = &f.data else {
            return None;
        };
        let mut gradient = gradient.as_ref().clone();
        gradient.stops.sort_by_key(|s| s.at);
        Some(Fill::Gradient(gradient))
    }

    pub(super) fn apply_gradient(&mut self, f: &Form) {
        if let Some(fill) = Self::typed_gradient(f) {
            self.edit_shapes("Gradient Fill", |shape| shape.fill = fill.clone());
        }
    }

    // ------------------------------------------------------------------------------ three dimensions

    /// How the selected object looks in space.
    pub(crate) fn selected_solid(&self) -> Option<Solid> {
        let solid = if let Some(shape) = self.selected_shape() {
            shape.effects.solid.clone()
        } else {
            let object = self.selected_object()?;
            self.picture_source(object)?.format.effects.solid.clone()
        };
        Some(solid.map(|s| *s).unwrap_or_default())
    }

    pub(super) fn solid_form(&mut self) -> Option<Form> {
        let Some(solid) = self.selected_solid() else {
            self.say("Select a shape or a picture first");
            return None;
        };
        let mut f = Form::new(FormKind::ThreeD, "3-D Format and Rotation", 600.0);
        let points = |f: &mut Form, key, label, span, v: Emu| {
            let v = Some(in_twips(v));
            f.number(
                key,
                label,
                span,
                Unit::Points,
                v,
                20.0,
                (0.0, 1584.0 * 20.0),
            );
        };
        f.tab("3-D Rotation");
        let views = Solid::VIEWS.iter().map(|v| v.0);
        let views = std::iter::once("None or own angles").chain(views);
        let at = Solid::VIEWS
            .iter()
            .position(|v| v.1 == solid.camera && Solid::view_of(v.1) == (solid.turn, solid.view));
        f.list(
            "view",
            "Presets:",
            6,
            9,
            views,
            Some(at.map_or(0, |n| n + 1)),
        );
        f.add("sample", "Preview:", 6, Input::Preview(190.0));
        for ((key, label), turn) in TURNS.into_iter().zip(solid.turn) {
            let degrees = Some(f64::from(turn) / 60_000.0);
            f.number(key, label, 3, Unit::Degrees, degrees, 5.0, (0.0, 359.9));
        }
        let view = Some(f64::from(solid.view));
        f.number(
            "perspective",
            "Perspective:",
            3,
            Unit::Degrees,
            view,
            5.0,
            (0.0, 120.0),
        );
        f.tab("3-D Format");
        let kinds = BevelKind::ALL.iter().map(|k| k.1);
        let kinds = std::iter::once("No bevel").chain(kinds);
        let bevel = solid.bevel.as_ref();
        let at = bevel.and_then(|b| place(BevelKind::ALL.iter().map(|k| k.0), &b.kind));
        f.pick("bevel", "Bevel:", 6, kinds, Some(at.map_or(0, |n| n + 1)));
        points(
            &mut f,
            "bevel_w",
            "Width:",
            3,
            bevel.map_or(Emu(0), |b| b.width),
        );
        points(
            &mut f,
            "bevel_h",
            "Height:",
            3,
            bevel.map_or(Emu(0), |b| b.height),
        );
        let color = |t: &Option<Tone>| t.as_ref().map(|t| t.color.clone());
        let usual = "Like the object";
        f.color(
            "depth_color",
            "Depth color:",
            6,
            usual,
            color(&solid.depth_tone),
        );
        points(&mut f, "depth", "Depth:", 3, solid.depth);
        f.color(
            "contour_color",
            "Contour color:",
            6,
            usual,
            color(&solid.contour_tone),
        );
        points(&mut f, "contour", "Contour:", 3, solid.contour);
        f.data = FormData::Solid(Box::new(solid));
        Some(f)
    }

    pub(super) fn solid_changed(f: &mut Form, key: Key) {
        match key {
            "view" => {
                let n = f.chosen("view").unwrap_or(0);
                let (turn, view) = match n.checked_sub(1).and_then(|n| Solid::VIEWS.get(n)) {
                    Some(v) => Solid::view_of(v.1),
                    None => ([0; 3], 0),
                };
                for ((key, _), turn) in TURNS.into_iter().zip(turn) {
                    f.set_number(key, f64::from(turn) / 60_000.0);
                }
                f.set_number("perspective", f64::from(view));
            }
            "turn_x" | "turn_y" | "turn_z" | "perspective" => {
                let names = Solid::VIEWS.iter().map(|v| v.0.to_string());
                let names = std::iter::once("None or own angles".to_string()).chain(names);
                f.set_options("view", names.collect(), Some(0));
            }
            "bevel" => {
                let n = f.chosen("bevel").unwrap_or(0);
                let kind = n.checked_sub(1).and_then(|n| BevelKind::ALL.get(n));
                let [w, h] = kind.map_or([0.0; 2], |k| k.3);
                f.set_number("bevel_w", w * 20.0);
                f.set_number("bevel_h", h * 20.0);
            }
            _ => {}
        }
    }

    fn typed_solid(f: &Form) -> Option<Solid> {
        let FormData::Solid(old) = &f.data else {
            return None;
        };
        let mut solid = old.as_ref().clone();
        let chosen = |key| f.chosen(key).and_then(|n| n.checked_sub(1));
        let angle = |key| {
            f.number_of(key)
                .map_or(0, |v| (v * 60_000.0).round() as i32)
        };
        solid.turn = TURNS.map(|(key, _)| angle(key));
        solid.view = f.number_of("perspective").map_or(0, |v| v.round() as u16);
        if let Some(view) = chosen("view").and_then(|n| Solid::VIEWS.get(n)) {
            solid.camera = view.1.into();
        } else if (solid.turn, solid.view) != (old.turn, old.view)
            || Solid::VIEWS.iter().any(|v| v.1 == solid.camera)
        {
            // Own angles, seen from the front
            solid.camera = if solid.view > 0 {
                "perspectiveFront".into()
            } else {
                "orthographicFront".into()
            };
        }
        let kind = chosen("bevel").and_then(|n| BevelKind::ALL.get(n));
        let size = |key| emu(f.number_of(key)).unwrap_or(Emu(0));
        solid.bevel = kind
            .map(|k| Bevel {
                kind: k.0,
                width: size("bevel_w"),
                height: size("bevel_h"),
            })
            .filter(|b| b.width.0 > 0);
        solid.depth = size("depth");
        solid.contour = size("contour");
        let tone = |key, old: &Option<Tone>| {
            let color = f.color_of(key)?;
            let same = old.clone().filter(|t| t.color == color);
            Some(same.unwrap_or_else(|| Tone::solid(color)))
        };
        solid.depth_tone = tone("depth_color", &old.depth_tone);
        solid.contour_tone = tone("contour_color", &old.contour_tone);
        Some(solid)
    }

    pub(super) fn apply_solid(&mut self, f: &Form) {
        if let Some(solid) = Self::typed_solid(f) {
            let solid = (solid != Solid::default()).then(|| Box::new(solid));
            self.apply_change(crate::object_change::Change::Effect(
                crate::object_change::EffectChange::Solid(solid),
            ));
        }
    }

    // ---------------------------------------------------------------------------------- previews

    pub(super) fn looks_sample(&self, f: &Form, room: (f32, f32)) -> Option<Sample> {
        let mut shape = self.selected_shape().cloned().unwrap_or_else(|| Shape {
            fill: Fill::Solid(Tone::theme(ThemeColorSlot::Accent1)),
            line: None,
            ..Shape::default()
        });
        let edge = if f.kind == FormKind::GradientFill {
            shape = Shape {
                geometry: Geometry::default(),
                fill: Self::typed_gradient(f)?,
                line: Some(Line::new(Tone::theme(ThemeColorSlot::Accent3), 0.5)),
                ..Shape::default()
            };
            4.0
        } else {
            shape.effects.solid = Self::typed_solid(f).map(Box::new);
            room.1 * 0.26
        };
        Some(Sample {
            commands: shape_commands(&self.doc, &shape, sample_rect(room, edge)),
            dpi: 96.0,
        })
    }
}
