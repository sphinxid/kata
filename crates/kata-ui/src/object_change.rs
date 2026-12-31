//! What the galleries and the Format Object dialog change in shapes, pictures and text.

use kata_model::Graphic;
use kata_model::shape::{
    ArrowHead, ArtisticEffect, Bevel, BevelKind, Dash, Effects, Fill, Geometry, Glow, Line,
    PictureFormat, PictureSource, Recolor, Reflection, Shadow, Solid, TextAnchor, Tone, WHOLE,
};
use kata_model::{
    ColorValue, DocOp, FloatContent, FloatingObject, ImageCrop, RunProps, TextEffects,
    ThemeColorSlot, WrapMode,
};
use kata_primitives::{Color, Emu, RectTwip, Twip};
use kata_render::picture_effects::{apply_effects, compressed};

use crate::controller::AppController;
use crate::gallery::{outer_shadow, picture_styles, shape_styles, word_art_styles};
use crate::object_edit::{PictureParts, upsert};
use crate::object_geometry::ObjectRef;
use crate::shape_edit::Drawing;

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// A colour from a menu. `None` takes it away or makes it the usual one.
    Color(crate::colors::ColorFor, Option<Tone>),
    Highlight(Option<Color>),
    /// The colour of the selected cells of a table.
    CellColor(Tone),
    PenColor(Option<Tone>),
    /// The next drag on the page draws this.
    Draw(Drawing),
    Icon(&'static str),
    WordArt(usize),
    ShapeStyle(usize),
    Fill(Fill),
    Line(LineChange),
    Effect(EffectChange),
    Geometry(&'static str),
    TextFill(Fill),
    TextLine(LineChange),
    TextEffect(EffectChange),
    TextStyle(usize),
    ClearTextEffects,
    /// A setting for the letters of a font and its value, by their names in a file.
    LetterForm(&'static str, &'static str),
    /// Bends the text of a shape along a path.
    Warp(Option<&'static str>),
    /// One of nine places on the page, from the left and from the top.
    Position {
        column: u8,
        row: u8,
    },
    PictureStyle(usize),
    Light {
        brightness: i16,
        contrast: i16,
    },
    Opacity(u16),
    Sharpness(i16),
    Recolor(Recolor),
    Saturation(u16),
    Warmth(u16),
    Artistic(Option<ArtisticEffect>),
    Compress {
        ppi: u16,
        all: bool,
    },
    /// One step up or down in the Format Object dialog.
    Step(Setting, i32),
}

#[derive(Clone, Debug, PartialEq)]
pub enum LineChange {
    Color(Option<Tone>),
    Width(Emu),
    Dash(Dash),
    Ends(ArrowHead, ArrowHead),
}

#[derive(Clone, Debug, PartialEq)]
pub enum EffectChange {
    Shadow(Option<Shadow>),
    Reflection(Option<Reflection>),
    Glow(Option<Glow>),
    SoftEdge(Option<Emu>),
    Bevel(Option<BevelKind>),
    /// A view by its name in files.
    Rotation(Option<&'static str>),
    Depth(Emu),
    /// All of that at once
    Solid(Option<Box<Solid>>),
}

impl LineChange {
    fn apply(&self, line: &mut Option<Line>) {
        if let Self::Color(None) = self {
            *line = None;
            return;
        }
        let line = line.get_or_insert_with(|| Line::new(Tone::theme(ThemeColorSlot::Dark1), 1.0));
        match self {
            Self::Color(Some(tone)) => line.tone = tone.clone(),
            Self::Color(None) => {}
            Self::Width(width) => line.width = *width,
            Self::Dash(dash) => line.dash = *dash,
            Self::Ends(start, end) => {
                line.start.head = *start;
                line.end.head = *end;
            }
        }
    }
}

impl EffectChange {
    pub(crate) fn apply(&self, effects: &mut Effects) {
        match self {
            Self::Shadow(shadow) => effects.shadow.clone_from(shadow),
            Self::Reflection(reflection) => effects.reflection.clone_from(reflection),
            Self::Glow(glow) => effects.glow.clone_from(glow),
            Self::SoftEdge(soft) => effects.soft_edge = *soft,
            Self::Solid(solid) => effects.solid.clone_from(solid),
            Self::Bevel(_) | Self::Rotation(_) | Self::Depth(_) => {
                let solid = effects.solid.get_or_insert_default();
                match self {
                    Self::Bevel(kind) => {
                        let known = BevelKind::ALL.iter().find(|k| Some(k.0) == *kind);
                        solid.bevel = known.map(|k| Bevel {
                            kind: k.0,
                            width: points(k.3[0]),
                            height: points(k.3[1]),
                        });
                    }
                    Self::Rotation(view) => solid.look_from(view.unwrap_or("orthographicFront")),
                    Self::Depth(depth) => solid.depth = *depth,
                    _ => {}
                }
                if **solid == Solid::default() {
                    effects.solid = None;
                }
            }
        }
    }
}

/// Numbers in the Format Object dialog.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Setting {
    FillTransparency,
    LineWidth,
    LineTransparency,
    ShadowTransparency,
    ShadowSize,
    ShadowBlur,
    ShadowAngle,
    ShadowDistance,
    ReflectionTransparency,
    ReflectionSize,
    ReflectionDistance,
    GlowSize,
    GlowTransparency,
    SoftEdge,
    Brightness,
    Contrast,
    PictureTransparency,
    InsetLeft,
    InsetTop,
    InsetRight,
    InsetBottom,
}

impl Setting {
    pub const LOOK: [Self; 14] = [
        Self::FillTransparency,
        Self::LineWidth,
        Self::LineTransparency,
        Self::ShadowTransparency,
        Self::ShadowSize,
        Self::ShadowBlur,
        Self::ShadowAngle,
        Self::ShadowDistance,
        Self::ReflectionTransparency,
        Self::ReflectionSize,
        Self::ReflectionDistance,
        Self::GlowSize,
        Self::GlowTransparency,
        Self::SoftEdge,
    ];
    pub const PICTURE: [Self; 3] = [Self::Brightness, Self::Contrast, Self::PictureTransparency];
    pub const TEXT: [Self; 4] = [
        Self::InsetLeft,
        Self::InsetTop,
        Self::InsetRight,
        Self::InsetBottom,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::FillTransparency => "Fill transparency",
            Self::LineWidth => "Line width",
            Self::LineTransparency => "Line transparency",
            Self::ShadowTransparency => "Shadow transparency",
            Self::ShadowSize => "Shadow size",
            Self::ShadowBlur => "Shadow blur",
            Self::ShadowAngle => "Shadow angle",
            Self::ShadowDistance => "Shadow distance",
            Self::ReflectionTransparency => "Reflection transparency",
            Self::ReflectionSize => "Reflection size",
            Self::ReflectionDistance => "Reflection distance",
            Self::GlowSize => "Glow size",
            Self::GlowTransparency => "Glow transparency",
            Self::SoftEdge => "Soft edges",
            Self::Brightness => "Brightness",
            Self::Contrast => "Contrast",
            Self::PictureTransparency => "Picture transparency",
            Self::InsetLeft => "Left margin",
            Self::InsetTop => "Top margin",
            Self::InsetRight => "Right margin",
            Self::InsetBottom => "Bottom margin",
        }
    }

    pub fn unit(self) -> &'static str {
        match self {
            Self::LineWidth
            | Self::ShadowBlur
            | Self::ShadowDistance
            | Self::ReflectionDistance
            | Self::GlowSize
            | Self::SoftEdge
            | Self::InsetLeft
            | Self::InsetTop
            | Self::InsetRight
            | Self::InsetBottom => "pt",
            Self::ShadowAngle => "°",
            _ => "%",
        }
    }

    fn range(self) -> (f64, f64) {
        match self {
            Self::Brightness | Self::Contrast => (-100.0, 100.0),
            Self::ShadowAngle => (0.0, 359.0),
            Self::ShadowSize => (1.0, 200.0),
            Self::ShadowBlur | Self::ShadowDistance | Self::ReflectionDistance => (0.0, 200.0),
            Self::GlowSize => (0.0, 150.0),
            Self::LineWidth
            | Self::InsetLeft
            | Self::InsetTop
            | Self::InsetRight
            | Self::InsetBottom => (0.0, 1584.0),
            _ => (0.0, 100.0),
        }
    }

    fn step(self) -> f64 {
        match self {
            Self::LineWidth => 0.25,
            Self::ShadowAngle => 15.0,
            _ if self.unit() == "pt" => 1.0,
            _ => 5.0,
        }
    }
}

/// The parts that shapes and pictures have in common.
struct Look<'a> {
    fill: Option<&'a mut Fill>,
    line: &'a mut Option<Line>,
    effects: &'a mut Effects,
}

fn seen(tone: &Tone) -> f64 {
    100.0 - f64::from(tone.opacity) / 10.0
}

fn hide(tone: &mut Tone, transparency: f64) {
    tone.opacity = (f64::from(WHOLE) - transparency * 10.0).round() as u16;
}

fn points(v: f64) -> Emu {
    Emu((v * Emu::PER_PT as f64).round() as i64)
}

fn in_points(v: Emu) -> f64 {
    v.0 as f64 / Emu::PER_PT as f64
}

impl Look<'_> {
    fn get(&self, setting: Setting) -> Option<f64> {
        let shadow = self.effects.shadow.as_ref();
        let reflection = self.effects.reflection.as_ref();
        let glow = self.effects.glow.as_ref();
        match setting {
            Setting::FillTransparency => match self.fill.as_deref()? {
                Fill::Picture { opacity, .. } => Some(100.0 - f64::from(*opacity) / 10.0),
                fill => fill.main_tone().map(seen),
            },
            Setting::LineWidth => Some(self.line.as_ref().map_or(0.0, Line::points)),
            Setting::LineTransparency => self.line.as_ref().map(|l| seen(&l.tone)),
            Setting::ShadowTransparency => shadow.map(|s| seen(&s.tone)),
            Setting::ShadowSize => shadow.map(|s| f64::from(s.scale) / 10.0),
            Setting::ShadowBlur => shadow.map(|s| in_points(s.blur)),
            Setting::ShadowAngle => shadow.map(|s| f64::from(s.angle) / 60_000.0),
            Setting::ShadowDistance => shadow.map(|s| in_points(s.distance)),
            Setting::ReflectionTransparency => {
                reflection.map(|r| 100.0 - f64::from(r.opacity) / 10.0)
            }
            Setting::ReflectionSize => reflection.map(|r| f64::from(r.size) / 10.0),
            Setting::ReflectionDistance => reflection.map(|r| in_points(r.distance)),
            Setting::GlowSize => Some(glow.map_or(0.0, |g| in_points(g.radius))),
            Setting::GlowTransparency => glow.map(|g| seen(&g.tone)),
            Setting::SoftEdge => Some(self.effects.soft_edge.map_or(0.0, in_points)),
            _ => None,
        }
    }

    /// Effects that are not there yet begin with the usual values.
    fn set(&mut self, setting: Setting, v: f64) {
        let new_shadow = || outer_shadow(3.0, 4.0, 45, 400);
        let new_reflection = || Reflection {
            opacity: 500,
            size: 550,
            distance: Emu(0),
        };
        let new_glow = || Glow {
            tone: Tone {
                color: crate::gallery::theme_color(ThemeColorSlot::Accent1, None, None),
                opacity: 400,
            },
            radius: points(5.0),
        };
        let permille = (v * 10.0).round() as u16;
        match setting {
            Setting::FillTransparency => match self.fill.as_deref_mut() {
                Some(Fill::Solid(tone) | Fill::Other { shown: tone, .. }) => hide(tone, v),
                Some(Fill::Gradient(g)) => g.stops.iter_mut().for_each(|s| hide(&mut s.tone, v)),
                Some(Fill::Picture { opacity, .. }) => *opacity = WHOLE - permille.min(WHOLE),
                Some(Fill::None) | None => {}
            },
            Setting::LineWidth if v <= 0.0 => *self.line = None,
            Setting::LineWidth => LineChange::Width(points(v)).apply(self.line),
            Setting::LineTransparency => {
                if let Some(line) = self.line {
                    hide(&mut line.tone, v);
                }
            }
            Setting::ReflectionTransparency
            | Setting::ReflectionSize
            | Setting::ReflectionDistance => {
                let r = self.effects.reflection.get_or_insert_with(new_reflection);
                match setting {
                    Setting::ReflectionTransparency => r.opacity = WHOLE - permille.min(WHOLE),
                    Setting::ReflectionSize => r.size = permille.max(10),
                    _ => r.distance = points(v),
                }
            }
            Setting::GlowSize if v <= 0.0 => self.effects.glow = None,
            Setting::GlowSize => {
                self.effects.glow.get_or_insert_with(new_glow).radius = points(v);
            }
            Setting::GlowTransparency => {
                hide(&mut self.effects.glow.get_or_insert_with(new_glow).tone, v);
            }
            Setting::SoftEdge => {
                self.effects.soft_edge = Some(points(v)).filter(|s| s.0 > 0);
            }
            _ => {
                let s = self.effects.shadow.get_or_insert_with(new_shadow);
                match setting {
                    Setting::ShadowTransparency => hide(&mut s.tone, v),
                    Setting::ShadowSize => s.scale = permille,
                    Setting::ShadowBlur => s.blur = points(v),
                    Setting::ShadowAngle => s.angle = (v * 60_000.0).round() as i32,
                    _ => s.distance = points(v),
                }
            }
        }
    }
}

fn look_of(float: &mut FloatingObject) -> Look<'_> {
    match &mut float.content {
        FloatContent::Shape(shape) => Look {
            fill: Some(&mut shape.fill),
            line: &mut shape.line,
            effects: &mut shape.effects,
        },
        FloatContent::Image { format, .. } => look_of_picture(format),
    }
}

fn look_of_picture(format: &mut PictureFormat) -> Look<'_> {
    if let Some(Graphic::Chart(chart)) = format.graphic.as_deref_mut() {
        return Look {
            fill: Some(&mut chart.background),
            line: &mut chart.border,
            effects: &mut format.effects,
        };
    }
    Look {
        fill: None,
        line: &mut format.line,
        effects: &mut format.effects,
    }
}

/// A colour by its name or code.
fn color_from_text(text: &str) -> Option<Color> {
    let names = [
        ("black", 0x00_0000),
        ("white", 0xFF_FFFF),
        ("red", 0xFF_0000),
        ("dark red", 0xC0_0000),
        ("orange", 0xFF_A500),
        ("yellow", 0xFF_FF00),
        ("green", 0x00_8000),
        ("light green", 0x92_D050),
        ("blue", 0x00_70C0),
        ("light blue", 0x00_B0F0),
        ("dark blue", 0x00_2060),
        ("purple", 0x70_30A0),
        ("pink", 0xFF_C0CB),
        ("brown", 0x8B_4513),
        ("gray", 0x80_8080),
        ("grey", 0x80_8080),
    ];
    let name = text.trim().to_lowercase();
    let named = names.iter().find(|(n, _)| *n == name);
    named
        .map(|(_, v)| Color::rgb((v >> 16) as u8, (v >> 8) as u8, *v as u8))
        .or_else(|| Color::from_hex(name.trim_start_matches('#')))
}

impl AppController {
    pub fn apply_change(&mut self, change: Change) {
        // The dialog stays open while its values change.
        self.active_popover = None;
        match change {
            Change::Color(what, tone) => self.use_color(what, tone),
            Change::Highlight(color) => self.highlight_text(color),
            Change::Draw(what) => self.start_drawing(what),
            Change::CellColor(tone) => self.shade_cells(Some(&tone.color)),
            Change::PenColor(tone) => {
                self.table_pen.color = tone.map_or(kata_model::ColorValue::Auto, |t| t.color);
                self.pick_up_pen();
            }
            Change::Icon(name) => self.insert_icon(name),
            Change::WordArt(n) => {
                if let Some((_, art, color)) = word_art_styles().into_iter().nth(n) {
                    self.insert_word_art(art, color);
                }
            }
            Change::ShapeStyle(n) => self.apply_shape_style(n),
            Change::Fill(fill) if self.selected_chart().is_some() => {
                self.edit_chart("Chart Fill", |chart| chart.background = fill);
            }
            Change::Fill(fill) => {
                self.edit_shapes("Shape Fill", |shape| shape.fill = fill.clone());
            }
            Change::Line(line) => self.edit_looks("Outline", |look| line.apply(look.line)),
            Change::Effect(effect) => {
                self.edit_looks("Effects", |look| effect.apply(look.effects));
            }
            Change::Geometry(name) => self.change_geometry(name),
            Change::TextFill(fill) => self.fill_text(&fill),
            Change::TextLine(line) => {
                self.edit_text_effects("Text Outline", |art| line.apply(&mut art.line));
            }
            Change::TextEffect(effect) => {
                self.edit_text_effects("Text Effects", |art| effect.apply(&mut art.effects));
            }
            Change::TextStyle(n) => {
                if let Some((_, art, color)) = word_art_styles().into_iter().nth(n) {
                    self.edit_shape_text("WordArt Style", |delta, _| {
                        delta.color = Some(color.clone());
                        delta.effects = Some(Box::new(art.clone()));
                    });
                }
            }
            Change::LetterForm(name, value) => {
                self.edit_shape_text("Typography", |delta, _| {
                    let setting = kata_model::typography::setting(name, value);
                    delta.extras.insert(name.into(), setting);
                });
            }
            Change::ClearTextEffects => {
                self.edit_shape_text("Clear Text Effects", |delta, _| {
                    delta.effects = Some(Box::default());
                });
            }
            Change::Warp(warp) => {
                self.edit_shapes("Transform", |shape| {
                    shape.text.warp = warp.map(ToString::to_string);
                });
            }
            Change::Position { column, row } => self.position_selected(column, row),
            Change::PictureStyle(n) => {
                if let Some((_, style)) = picture_styles().into_iter().nth(n) {
                    self.edit_pictures("Picture Style", |p| {
                        p.format.geometry = style.geometry.clone();
                        p.format.line.clone_from(&style.line);
                        p.format.effects = style.effects.clone();
                    });
                }
            }
            Change::Light {
                brightness,
                contrast,
            } => self.edit_pictures("Corrections", |p| {
                p.format.look.brightness = brightness;
                p.format.look.contrast = contrast;
            }),
            Change::Opacity(opacity) => {
                self.edit_pictures("Transparency", |p| p.format.look.opacity = opacity);
            }
            Change::Recolor(recolor) => {
                self.edit_pictures("Recolor", |p| p.format.look.recolor = recolor.clone());
            }
            Change::Sharpness(v) => self.remake_picture("Sharpness", |s| s.sharpness = v),
            Change::Saturation(v) => {
                self.remake_picture("Color Saturation", |s| s.saturation = v);
            }
            Change::Warmth(v) => self.remake_picture("Color Tone", |s| s.warmth = v),
            Change::Artistic(effect) => {
                self.remake_picture("Artistic Effect", |s| s.effect = effect);
            }
            Change::Compress { ppi, all } => self.compress_pictures(ppi, all),
            Change::Step(setting, by) => {
                if let Some(v) = self.setting(setting) {
                    let step = setting.step();
                    let next = ((v / step).round() + f64::from(by)) * step;
                    self.set_setting(setting, next);
                } else {
                    // An effect that is not there yet begins with its usual values.
                    let start = if setting == Setting::ShadowSize {
                        100.0
                    } else {
                        50.0
                    };
                    let start = match setting {
                        Setting::ShadowAngle => 45.0,
                        _ if setting.unit() == "pt" => 4.0,
                        _ => start,
                    };
                    self.set_setting(setting, start);
                }
            }
        }
    }

    /// Changes the outline or effects of everything that is selected.
    fn edit_looks(&mut self, label: &str, edit: impl Fn(&mut Look<'_>)) {
        if self.selected_floats().is_empty() {
            self.edit_picture(label, Vec::new(), None, |p| {
                edit(&mut look_of_picture(&mut p.format));
            });
        } else {
            self.edit_floats(label, |float| {
                if !float.shape().is_some_and(|s| s.canvas && s.line.is_none()) {
                    edit(&mut look_of(float));
                }
            });
        }
    }

    /// Changes every selected picture as one step.
    pub(crate) fn edit_pictures(&mut self, label: &str, edit: impl Fn(&mut PictureParts)) {
        let ids = self.selected_floats();
        if self.selected_graphic().is_some() {
            self.say("This works with pictures only");
            return;
        }
        if ids.len() < 2 {
            self.edit_picture(label, Vec::new(), None, edit);
            return;
        }
        let mut found = false;
        let mut ops = Vec::new();
        for id in ids {
            let parts = self.pixels_of(ObjectRef::Float(id));
            if let (Some(mut parts), Some(old)) = (parts, self.doc.floats.get(&id)) {
                found = true;
                edit(&mut parts);
                let mut float = old.clone();
                let transform = float.transform();
                float.content = FloatContent::Image {
                    media_id: parts.media_id,
                    crop: parts.crop,
                    alt: parts.alt,
                    transform,
                    format: parts.format,
                };
                if float != *old {
                    ops.push(upsert(float));
                }
            }
        }
        if !found {
            self.say("Select a picture first");
        } else if !ops.is_empty() {
            self.commit_in_place(label, ops, self.doc.selection);
        }
    }

    /// Changes that need the pixels make a new picture from the original one.
    pub(crate) fn remake_picture(&mut self, label: &str, edit: impl FnOnce(&mut PictureSource)) {
        let Some(parts) = self.selected_object().and_then(|o| self.pixels_of(o)) else {
            self.say("Select a picture first");
            return;
        };
        let old = parts.format.look.source.clone();
        let mut source = old.unwrap_or_else(|| PictureSource::new(parts.media_id.clone()));
        edit(&mut source);
        if source.is_unchanged() {
            self.edit_picture(label, Vec::new(), None, |p| {
                p.media_id = source.media_id;
                p.format.look.source = None;
            });
            return;
        }
        let Some(original) = self.doc.media.get(&source.media_id) else {
            self.say("The original of this picture is not in the document");
            return;
        };
        match apply_effects(original, &source) {
            Ok(bytes) => {
                let media_id = self.unused_media_id("png");
                let ops = vec![DocOp::AddMedia {
                    media_id: media_id.clone(),
                    bytes,
                }];
                self.edit_picture(label, ops, None, |p| {
                    p.media_id = media_id;
                    p.format.look.source = Some(source);
                });
            }
            Err(err) => self.say(format!("This picture cannot be changed: {err}")),
        }
    }

    /// Takes back all changes to the look of the picture, but not its size.
    pub(crate) fn reset_picture_look(&mut self) {
        self.edit_pictures("Reset Picture", |p| {
            if let Some(source) = p.format.look.source.take() {
                p.media_id = source.media_id;
            }
            *p.format = PictureFormat::default();
        });
    }

    /// Makes pictures no finer than they are shown and removes what was cut off.
    fn compress_pictures(&mut self, ppi: u16, all: bool) {
        let mut ops = Vec::new();
        let mut saved = 0_usize;
        let ids: Vec<u32> = if all {
            self.doc.floats.keys().copied().collect()
        } else {
            self.selected_floats()
        };
        let mut objects: Vec<ObjectRef> = ids.into_iter().map(ObjectRef::Float).collect();
        if all {
            objects.extend(self.inline_pictures());
        } else if objects.is_empty() {
            objects.extend(self.selected_object());
        }
        let mut count = 0;
        let mut inline: std::collections::BTreeMap<_, Vec<_>> = std::collections::BTreeMap::new();
        for object in objects {
            let (Some(mut parts), Some(state)) =
                (self.pixels_of(object), self.object_state(object))
            else {
                continue;
            };
            let Some(original) = self.doc.media.get(&parts.media_id) else {
                continue;
            };
            let pixels = |side: Twip| {
                (f64::from(side.0) / 1440.0 * f64::from(ppi))
                    .ceil()
                    .max(1.0) as u32
            };
            let crop = [
                parts.crop.left_permille,
                parts.crop.top_permille,
                parts.crop.right_permille,
                parts.crop.bottom_permille,
            ];
            let size = (pixels(state.width), pixels(state.height));
            let Some((bytes, extension)) = compressed(original, crop, size) else {
                continue;
            };
            saved += original.len().saturating_sub(bytes.len());
            let media_id = self.new_media_id(extension, count);
            count += 1;
            ops.push(DocOp::AddMedia {
                media_id: media_id.clone(),
                bytes,
            });
            parts.media_id = media_id;
            parts.crop = ImageCrop::default();
            parts.format.look.source = None;
            match object {
                ObjectRef::Float(id) => {
                    if let Some(mut float) = self.doc.floats.get(&id).cloned() {
                        float.content = FloatContent::Image {
                            media_id: parts.media_id,
                            crop: parts.crop,
                            alt: parts.alt,
                            transform: state.transform,
                            format: parts.format,
                        };
                        ops.push(upsert(float));
                    }
                }
                ObjectRef::Inline { para, offset } => {
                    inline.entry(para).or_default().push((offset, parts));
                }
                ObjectRef::Group(_) => {}
            }
        }
        for (para, pictures) in inline {
            ops.extend(self.replace_inline_pictures(para, pictures));
        }
        if count == 0 {
            self.say("The pictures are already as small as that");
            return;
        }
        self.commit_in_place("Compress Pictures", ops, self.doc.selection);
        self.say(format!(
            "Compressed {count} picture{}, {} KB less",
            if count == 1 { "" } else { "s" },
            saved / 1024
        ));
    }

    fn change_geometry(&mut self, name: &'static str) {
        let is_picture = |o| self.pixels_of(o).is_some();
        if self.selected_object().is_some_and(is_picture) {
            self.edit_pictures("Crop to Shape", |p| {
                p.format.geometry = Geometry::preset(name);
            });
        } else {
            self.edit_shapes("Change Shape", |shape| {
                if !shape.canvas {
                    shape.geometry = Geometry::preset(name);
                }
            });
        }
    }

    fn apply_shape_style(&mut self, n: usize) {
        let Some(style) = shape_styles().into_iter().nth(n) else {
            return;
        };
        let text = crate::gallery::theme_color(style.text, None, None);
        let color = RunProps {
            color: Some(text),
            ..RunProps::default()
        };
        let mut ops = self.shape_text_ops(&color);
        for id in self.selected_floats() {
            if let Some(mut float) = self.doc.floats.get(&id).cloned()
                && let Some(shape) = float.shape_mut()
            {
                // Lines only take the line.
                if shape.geometry.is_line() {
                    let ends = shape.line.as_ref().map(|l| (l.start, l.end));
                    let mut line = style.line.clone().unwrap_or_else(|| {
                        let tone = style.fill.main_tone().cloned();
                        Line::new(
                            tone.unwrap_or_else(|| Tone::theme(ThemeColorSlot::Dark1)),
                            1.5,
                        )
                    });
                    if let Some((start, end)) = ends {
                        (line.start, line.end) = (start, end);
                    }
                    shape.line = Some(line);
                } else {
                    shape.fill = style.fill.clone();
                    shape.line.clone_from(&style.line);
                }
                shape.effects = style.effects.clone();
                ops.push(upsert(float));
            }
        }
        if ops.is_empty() {
            self.say("Select a shape or text box first");
        } else {
            self.commit_in_place("Shape Style", ops, self.doc.selection);
        }
    }

    fn fill_text(&mut self, fill: &Fill) {
        self.edit_shape_text("Text Fill", |delta, old| {
            let mut art = old.effects.as_deref().cloned().unwrap_or_default();
            match fill {
                Fill::Solid(tone) if tone.opacity == WHOLE => {
                    delta.color = Some(tone.color.clone());
                    art.fill = None;
                }
                other => art.fill = Some(other.clone()),
            }
            delta.effects = Some(Box::new(art));
        });
    }

    fn edit_text_effects(&mut self, label: &str, edit: impl Fn(&mut TextEffects)) {
        self.edit_shape_text(label, |delta, old| {
            let mut art = old.effects.as_deref().cloned().unwrap_or_default();
            edit(&mut art);
            delta.effects = Some(Box::new(art));
        });
    }

    fn insert_icon(&mut self, name: &str) {
        let Some(icon) = crate::icons::find(name) else {
            return;
        };
        let place = RectTwip::new(Twip(360), Twip(200), Twip(1440), Twip(1440));
        let anchor = self.anchor_here();
        let shape = crate::icons::shape(icon);
        self.add_shape(
            "Insert Icon",
            shape,
            Vec::new(),
            anchor,
            place,
            WrapMode::Square,
        );
    }

    /// Colours typed as a name or code, for "More Colors".
    pub(crate) fn answer_object_color(&mut self, text: &str, change: fn(Tone) -> Change) -> bool {
        let Some(color) = color_from_text(text) else {
            return false;
        };
        self.apply_change(change(Tone::solid(ColorValue::Rgb(color))));
        true
    }

    /// Fills the selected shapes with a picture from a file.
    pub(crate) fn fill_with_picture(&mut self, bytes: Vec<u8>, name: &str) {
        let picture = match kata_render::picture::import_picture(bytes) {
            Ok(picture) => picture,
            Err(err) => {
                self.say(format!("Could not use {name}: {err}"));
                return;
            }
        };
        let media_id = self.unused_media_id(picture.extension);
        let mut ops = vec![DocOp::AddMedia {
            media_id: media_id.clone(),
            bytes: picture.bytes,
        }];
        for id in self.selected_floats() {
            if let Some(mut float) = self.doc.floats.get(&id).cloned()
                && let Some(shape) = float.shape_mut()
            {
                shape.fill = Fill::Picture {
                    media_id: media_id.clone(),
                    opacity: WHOLE,
                    crop: [0; 4],
                };
                ops.push(upsert(float));
            }
        }
        if ops.len() < 2 {
            self.say("Select a shape first");
        } else {
            self.commit_in_place("Picture Fill", ops, self.doc.selection);
        }
    }

    // ---------------------------------------------------------------------- Format Object dialog

    /// What the dialog shows, or `None` if the object has no such thing (yet).
    pub fn setting(&self, setting: Setting) -> Option<f64> {
        let object = self.selected_object()?;
        if let Some(mut picture) = self.picture_source(object) {
            let look = &picture.format.look;
            return match setting {
                Setting::Brightness => Some(f64::from(look.brightness) / 10.0),
                Setting::Contrast => Some(f64::from(look.contrast) / 10.0),
                Setting::PictureTransparency => Some(100.0 - f64::from(look.opacity) / 10.0),
                _ => look_of_picture(&mut picture.format).get(setting),
            };
        }
        let mut float = self.selected_floats().iter().find_map(|id| {
            self.doc
                .floats
                .get(id)
                .filter(|f| f.shape().is_some())
                .cloned()
        })?;
        let insets = float.shape()?.text.insets;
        match setting {
            Setting::InsetLeft => Some(in_points(insets[0])),
            Setting::InsetTop => Some(in_points(insets[1])),
            Setting::InsetRight => Some(in_points(insets[2])),
            Setting::InsetBottom => Some(in_points(insets[3])),
            _ => look_of(&mut float).get(setting),
        }
    }

    pub fn set_setting(&mut self, setting: Setting, v: f64) {
        let (least, most) = setting.range();
        let v = if setting == Setting::ShadowAngle {
            v.rem_euclid(360.0)
        } else {
            v.clamp(least, most)
        };
        let part = (v * 10.0).round() as i16;
        let inset = Setting::TEXT.iter().position(|s| *s == setting);
        if let Some(side) = inset {
            self.edit_shapes("Text Margins", |s| s.text.insets[side] = points(v));
        } else if Setting::PICTURE.contains(&setting) {
            self.edit_pictures("Format Picture", |p| {
                let look = &mut p.format.look;
                match setting {
                    Setting::Brightness => look.brightness = part,
                    Setting::Contrast => look.contrast = part,
                    _ => look.opacity = WHOLE - part.unsigned_abs().min(WHOLE),
                }
            });
        } else {
            self.edit_looks("Format Object", |look| look.set(setting, v));
        }
    }

    pub(crate) fn anchor_text(&mut self, anchor: TextAnchor) {
        self.edit_shapes("Align Text", |shape| shape.text.anchor = anchor);
    }
}
