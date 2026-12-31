//! Outlines, fills, lines and effects of `DrawingML`: reading and writing.

use std::fmt::Write as _;

use kata_model::shape::{
    ArrowHead, ArtisticEffect, BackgroundMark, Bevel, BevelKind, CustomGeometry, CustomPath, Dash,
    Effects, Fill, Geometry, Glow, Gradient, GradientKind, GradientStop, Line, LineEnd, PathStep,
    PictureLook, PictureSource, Recolor, Reflection, Shadow, Solid, TextAnchor, TextBody,
    TextEffects, TextTurn, Tone, WHOLE,
};
use kata_model::{ColorValue, Theme, ThemeColorSlot};
use kata_primitives::{Color, Emu, hsl_to_rgb, rgb_to_hsl};

use crate::reader::parse_theme_color_slot;
use crate::writer::xml_escape;
use crate::xml_tree::Node;

/// Largest line or distance accepted from a file (20 inches).
const MAX_LENGTH: i64 = Emu::PER_INCH * 20;

fn length(value: i64) -> Emu {
    Emu(value.clamp(-MAX_LENGTH, MAX_LENGTH))
}

/// Thousandths from thousandths of a percent.
fn share(value: i64) -> u16 {
    (value / 100).clamp(0, i64::from(u16::MAX)) as u16
}

fn angle(value: i64) -> i32 {
    value.rem_euclid(21_600_000) as i32
}

// ------------------------------------------------------------------------------------------ colours

const COLOR_NAMES: [(&str, u32); 24] = [
    ("black", 0x0000_0000),
    ("white", 0x00FF_FFFF),
    ("red", 0x00FF_0000),
    ("green", 0x0000_8000),
    ("blue", 0x0000_00FF),
    ("yellow", 0x00FF_FF00),
    ("orange", 0x00FF_A500),
    ("purple", 0x0080_0080),
    ("gray", 0x0080_8080),
    ("grey", 0x0080_8080),
    ("ltGray", 0x00D3_D3D3),
    ("dkGray", 0x00A9_A9A9),
    ("silver", 0x00C0_C0C0),
    ("cyan", 0x0000_FFFF),
    ("magenta", 0x00FF_00FF),
    ("lime", 0x0000_FF00),
    ("navy", 0x0000_0080),
    ("teal", 0x0000_8080),
    ("maroon", 0x0080_0000),
    ("olive", 0x0080_8000),
    ("brown", 0x00A5_2A2A),
    ("pink", 0x00FF_C0CB),
    ("gold", 0x00FF_D700),
    ("dkBlue", 0x0000_008B),
];

/// Mixes with white or black the way light does.
fn in_linear_light(parts: [f64; 3], mix: impl Fn(f64) -> f64) -> [f64; 3] {
    parts.map(|v| {
        let light = if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        };
        let mixed = mix(light).clamp(0.0, 1.0);
        if mixed <= 0.003_130_8 {
            mixed * 12.92
        } else {
            1.055 * mixed.powf(1.0 / 2.4) - 0.055
        }
    })
}

/// What a scheme colour of a shape style stands for while the style is read.
#[derive(Copy, Clone, Default)]
pub(crate) struct Colors<'a> {
    theme: Option<&'a Theme>,
    /// The colour called `phClr`.
    placeholder: Option<&'a Tone>,
}

impl<'a> Colors<'a> {
    pub fn new(theme: &'a Theme) -> Self {
        Self {
            theme: Some(theme),
            placeholder: None,
        }
    }

    /// The colour in an element such as `a:solidFill`.
    pub fn tone(self, parent: &Node<'_>) -> Option<Tone> {
        parent.children.iter().find_map(|node| self.color(node))
    }

    fn color(self, node: &Node<'_>) -> Option<Tone> {
        let value = node.attr("val").unwrap_or("");
        let mut opacity = WHOLE;
        let base = match node.name.as_str() {
            "srgbClr" => ColorValue::Rgb(Color::from_hex(value)?),
            "sysClr" => {
                let last = node.attr("lastClr").and_then(Color::from_hex);
                let usual = if value == "window" {
                    Color::WHITE
                } else {
                    Color::BLACK
                };
                ColorValue::Rgb(last.unwrap_or(usual))
            }
            "prstClr" => {
                let named = COLOR_NAMES.iter().find(|(name, _)| *name == value);
                let rgb = named.map_or(0x0080_8080, |(_, rgb)| *rgb);
                ColorValue::Rgb(Color::rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8))
            }
            "scrgbClr" => {
                let part = |name| (node.int(name).unwrap_or(0) as f64 / 100_000.0).clamp(0.0, 1.0);
                let byte = |v: f64| (v.powf(1.0 / 2.2) * 255.0).round() as u8;
                ColorValue::Rgb(Color::rgb(
                    byte(part("r")),
                    byte(part("g")),
                    byte(part("b")),
                ))
            }
            "hslClr" => {
                let part = |name, whole: f64| (node.int(name).unwrap_or(0) as f64 / whole).abs();
                ColorValue::Rgb(Color::from_parts(hsl_to_rgb([
                    part("hue", 21_600_000.0),
                    part("sat", 100_000.0).min(1.0),
                    part("lum", 100_000.0).min(1.0),
                ])))
            }
            "schemeClr" if value == "phClr" => {
                let tone = self.placeholder?;
                opacity = tone.opacity;
                tone.color.clone()
            }
            "schemeClr" => {
                let slot = match value {
                    "bg1" => ThemeColorSlot::Light1,
                    "tx1" => ThemeColorSlot::Dark1,
                    "bg2" => ThemeColorSlot::Light2,
                    "tx2" => ThemeColorSlot::Dark2,
                    other => parse_theme_color_slot(other)?,
                };
                ColorValue::Theme {
                    slot,
                    tint: None,
                    shade: None,
                }
            }
            _ => return None,
        };
        let mut changes = Vec::new();
        for change in &node.children {
            let Some(value) = change.int("val") else {
                continue;
            };
            if change.name == "alpha" {
                opacity = share(value).min(WHOLE);
            } else {
                changes.push((change.name.as_str(), value));
            }
        }
        let color = self.changed(base, &changes);
        Some(Tone { color, opacity })
    }

    fn changed(self, base: ColorValue, changes: &[(&str, i64)]) -> ColorValue {
        let byte = |v: i64| (v * 255 + 50_000).div_euclid(100_000).clamp(0, 255) as u8;
        let simple = match changes {
            [] => return base,
            [("lumMod", keep), ("lumOff", add)] if (keep + add - 100_000).abs() < 1_500 => {
                Some((Some(byte(*keep)), None))
            }
            [("lumMod", keep)] if *keep <= 100_000 => Some((None, Some(byte(*keep)))),
            _ => None,
        };
        if let (
            ColorValue::Theme {
                slot,
                tint: None,
                shade: None,
            },
            Some((tint, shade)),
        ) = (&base, simple)
        {
            return ColorValue::Theme {
                slot: *slot,
                tint,
                shade,
            };
        }
        let theme = self.theme.cloned().unwrap_or_default();
        let mut parts = base.resolve(&theme, Color::BLACK).parts();
        for (name, value) in changes {
            let v = *value as f64 / 100_000.0;
            let mut hsl = rgb_to_hsl(parts);
            match *name {
                "lumMod" => hsl[2] *= v,
                "lumOff" => hsl[2] += v,
                "lum" => hsl[2] = v,
                "satMod" => hsl[1] *= v,
                "satOff" => hsl[1] += v,
                "hueOff" => hsl[0] += *value as f64 / 21_600_000.0,
                "tint" => {
                    parts = in_linear_light(parts, |light| light * v + 1.0 - v);
                    continue;
                }
                "shade" => {
                    parts = in_linear_light(parts, |light| light * v);
                    continue;
                }
                _ => continue,
            }
            let [h, s, l] = hsl;
            parts = hsl_to_rgb([h, s.clamp(0.0, 1.0), l.clamp(0.0, 1.0)]);
        }
        ColorValue::Rgb(Color::from_parts(parts))
    }
}

pub(crate) fn write_tone(tone: &Tone, theme: &Theme, out: &mut String) {
    let (name, value) = match &tone.color {
        ColorValue::Theme { slot, .. } => {
            let name = match slot {
                ThemeColorSlot::Dark1 => "tx1",
                ThemeColorSlot::Light1 => "bg1",
                ThemeColorSlot::Dark2 => "tx2",
                ThemeColorSlot::Light2 => "bg2",
                ThemeColorSlot::Accent1 => "accent1",
                ThemeColorSlot::Accent2 => "accent2",
                ThemeColorSlot::Accent3 => "accent3",
                ThemeColorSlot::Accent4 => "accent4",
                ThemeColorSlot::Accent5 => "accent5",
                ThemeColorSlot::Accent6 => "accent6",
                ThemeColorSlot::Hyperlink => "hlink",
                ThemeColorSlot::FollowedHyperlink => "folHlink",
            };
            ("schemeClr", name.to_string())
        }
        other => ("srgbClr", other.resolve(theme, Color::BLACK).to_hex_rgb()),
    };
    let _ = write!(out, r#"<a:{name} val="{value}">"#);
    if let ColorValue::Theme { tint, shade, .. } = &tone.color {
        let percent = |v: u8| (u32::from(v) * 100_000 + 127) / 255;
        if let Some(keep) = tint.map(percent) {
            let add = 100_000 - keep;
            let _ = write!(out, r#"<a:lumMod val="{keep}"/><a:lumOff val="{add}"/>"#);
        }
        if let Some(keep) = shade.map(percent) {
            let _ = write!(out, r#"<a:lumMod val="{keep}"/>"#);
        }
    }
    if tone.opacity < WHOLE {
        let alpha = u32::from(tone.opacity) * 100;
        let _ = write!(out, r#"<a:alpha val="{alpha}"/>"#);
    }
    let _ = write!(out, "</a:{name}>");
}

// -------------------------------------------------------------------------------------------- fills

const FILLS: [&str; 6] = [
    "noFill",
    "solidFill",
    "gradFill",
    "blipFill",
    "pattFill",
    "grpFill",
];

/// Turns the relationship of a picture into its name in the document.
pub(crate) type MediaOf<'a> = &'a dyn Fn(&str) -> Option<String>;

/// What a fill cuts off its picture, in 100000ths of it.
fn read_crop(fill: &Node<'_>) -> [i32; 4] {
    const ALL: i64 = 100_000;
    let sides = |node: Option<&Node<'_>>| {
        ["l", "t", "r", "b"].map(|name| {
            let own = node.and_then(|n| n.int(name)).unwrap_or(0);
            own.clamp(-10 * ALL, 10 * ALL)
        })
    };
    let own = sides(fill.child("srcRect"));
    // A picture larger than its shape is cut as well.
    let place = sides(fill.child("stretch").and_then(|s| s.child("fillRect")));
    let mut out = [0; 4];
    for n in 0..4 {
        let other = (n + 2) % 4;
        let shown = (ALL - own[n] - own[other]).max(1);
        let size = (ALL - place[n] - place[other]).max(1);
        out[n] = (own[n] - place[n] * shown / size).clamp(-10 * ALL, ALL) as i32;
    }
    out
}

/// The fill given in `parent`, or `None` if it says nothing about it.
pub(crate) fn read_fill(
    parent: &Node<'_>,
    colors: Colors<'_>,
    media: MediaOf<'_>,
    group: &Fill,
) -> Option<Fill> {
    let node = parent
        .children
        .iter()
        .find(|c| FILLS.contains(&c.name.as_str()))?;
    Some(match node.name.as_str() {
        "solidFill" => Fill::Solid(colors.tone(node)?),
        "gradFill" => Fill::Gradient(read_gradient(node, colors)?),
        "blipFill" => {
            let blip = node.child("blip")?;
            let Some(media_id) = blip.attr("embed").and_then(media) else {
                return Some(Fill::None);
            };
            let opacity = blip.child("alphaModFix").and_then(|a| a.int("amt"));
            Fill::Picture {
                media_id,
                opacity: opacity.map_or(WHOLE, |v| share(v).min(WHOLE)),
                crop: read_crop(node),
            }
        }
        "pattFill" => {
            // The two colours seen from afar.
            let tone = |name| node.child(name).and_then(|c| colors.tone(c));
            let theme = colors.theme.cloned().unwrap_or_default();
            let of = |name, usual| {
                tone(name).map_or(usual, |t: Tone| t.color.resolve(&theme, Color::BLACK))
            };
            let (fore, back) = (of("fgClr", Color::BLACK), of("bgClr", Color::WHITE));
            let mix = |a: u8, b: u8| ((u16::from(a) + 2 * u16::from(b)) / 3) as u8;
            let shown = Color::rgb(
                mix(fore.r, back.r),
                mix(fore.g, back.g),
                mix(fore.b, back.b),
            );
            Fill::Other {
                xml: node.outer.to_string(),
                shown: Tone::solid(ColorValue::Rgb(shown)),
            }
        }
        "grpFill" => group.clone(),
        _ => Fill::None,
    })
}

fn read_gradient(node: &Node<'_>, colors: Colors<'_>) -> Option<Gradient> {
    let mut stops: Vec<GradientStop> = node
        .child("gsLst")?
        .children
        .iter()
        .filter_map(|gs| {
            Some(GradientStop {
                at: share(gs.int("pos")?).min(WHOLE),
                tone: colors.tone(gs)?,
            })
        })
        .collect();
    stops.sort_by_key(|s| s.at);
    if stops.is_empty() {
        return None;
    }
    let kind = if node.child("path").is_some() {
        GradientKind::Radial
    } else {
        let turn = node.child("lin").and_then(|l| l.int("ang")).unwrap_or(0);
        GradientKind::Linear { angle: angle(turn) }
    };
    Some(Gradient { stops, kind })
}

/// `rid` finds the relationship of a stored picture.
pub(crate) fn write_fill(
    fill: &Fill,
    theme: &Theme,
    rid: &dyn Fn(&str) -> Option<String>,
    out: &mut String,
) {
    match fill {
        Fill::None => out.push_str("<a:noFill/>"),
        Fill::Solid(tone) => {
            out.push_str("<a:solidFill>");
            write_tone(tone, theme, out);
            out.push_str("</a:solidFill>");
        }
        Fill::Gradient(gradient) => {
            out.push_str(r#"<a:gradFill rotWithShape="1"><a:gsLst>"#);
            for stop in &gradient.stops {
                let _ = write!(out, r#"<a:gs pos="{}">"#, u32::from(stop.at) * 100);
                write_tone(&stop.tone, theme, out);
                out.push_str("</a:gs>");
            }
            out.push_str("</a:gsLst>");
            match gradient.kind {
                GradientKind::Linear { angle } => {
                    let _ = write!(out, r#"<a:lin ang="{angle}" scaled="0"/>"#);
                }
                GradientKind::Radial => out.push_str(concat!(
                    r#"<a:path path="circle"><a:fillToRect l="50000" t="50000" r="50000" "#,
                    r#"b="50000"/></a:path>"#
                )),
            }
            out.push_str("</a:gradFill>");
        }
        Fill::Picture {
            media_id,
            opacity,
            crop,
        } => {
            let Some(rid) = rid(media_id) else {
                out.push_str("<a:noFill/>");
                return;
            };
            let _ = write!(
                out,
                concat!(
                    r#"<a:blipFill><a:blip r:embed="{}"><a:alphaModFix amt="{}"/></a:blip>{}"#,
                    "<a:stretch><a:fillRect/></a:stretch></a:blipFill>"
                ),
                xml_escape(&rid),
                u32::from(*opacity) * 100,
                if *crop == [0; 4] {
                    String::new()
                } else {
                    let [l, t, r, b] = crop;
                    format!(r#"<a:srcRect l="{l}" t="{t}" r="{r}" b="{b}"/>"#)
                }
            );
        }
        Fill::Other { xml, .. } => out.push_str(xml),
    }
}

// -------------------------------------------------------------------------------------------- lines

const DASHES: [(Dash, &str); 8] = [
    (Dash::Solid, "solid"),
    (Dash::RoundDot, "sysDot"),
    (Dash::SquareDot, "sysDash"),
    (Dash::Dash, "dash"),
    (Dash::DashDot, "dashDot"),
    (Dash::LongDash, "lgDash"),
    (Dash::LongDashDot, "lgDashDot"),
    (Dash::LongDashDotDot, "lgDashDotDot"),
];

const HEADS: [(ArrowHead, &str); 6] = [
    (ArrowHead::None, "none"),
    (ArrowHead::Triangle, "triangle"),
    (ArrowHead::Stealth, "stealth"),
    (ArrowHead::Diamond, "diamond"),
    (ArrowHead::Oval, "oval"),
    (ArrowHead::Open, "arrow"),
];

const SIZES: [&str; 3] = ["sm", "med", "lg"];

fn read_end(node: Option<&Node<'_>>) -> LineEnd {
    let Some(node) = node else {
        return LineEnd::default();
    };
    let size = |name| {
        let found = node
            .attr(name)
            .and_then(|v| SIZES.iter().position(|s| *s == v));
        found.unwrap_or(1) as u8
    };
    let head = node.attr("type").unwrap_or("none");
    let head = HEADS.iter().find(|(_, name)| *name == head);
    LineEnd {
        head: head.map_or(ArrowHead::None, |(head, _)| *head),
        width: size("w"),
        length: size("len"),
    }
}

/// Reads `a:ln`. `usual` is the line of the shape's style, for whatever the file leaves out.
pub(crate) fn read_line(
    node: Option<&Node<'_>>,
    colors: Colors<'_>,
    usual: Option<Line>,
) -> Option<Line> {
    let Some(node) = node else {
        return usual;
    };
    let tone = if node.child("noFill").is_some() {
        return None;
    } else if let Some(solid) = node.child("solidFill") {
        colors.tone(solid)
    } else if let Some(gradient) = node.child("gradFill") {
        let gradient = read_gradient(gradient, colors);
        gradient.and_then(|g| Some(g.stops.first()?.tone.clone()))
    } else {
        None
    };
    let tone = tone.or_else(|| usual.as_ref().map(|l| l.tone.clone()))?;
    let normal = usual.map_or(Emu(9_525), |l| l.width);
    let dash = node.child("prstDash").and_then(|d| d.attr("val"));
    let dash = match dash {
        Some("dot") => Dash::RoundDot,
        Some("sysDashDot") => Dash::DashDot,
        Some("sysDashDotDot") => Dash::LongDashDotDot,
        Some(name) => {
            let found = DASHES.iter().find(|(_, n)| *n == name);
            found.map_or(Dash::Dash, |(dash, _)| *dash)
        }
        None if node.child("custDash").is_some() => Dash::Dash,
        None => Dash::Solid,
    };
    Some(Line {
        tone,
        width: node.int("w").map_or(normal, |w| length(w.max(0))),
        dash,
        start: read_end(node.child("headEnd")),
        end: read_end(node.child("tailEnd")),
    })
}

pub(crate) fn write_line(line: Option<&Line>, theme: &Theme, tag: &str, out: &mut String) {
    let Some(line) = line else {
        let _ = write!(out, "<{tag}><a:noFill/></{tag}>");
        return;
    };
    let _ = write!(out, r#"<{tag} w="{}"><a:solidFill>"#, line.width.0);
    write_tone(&line.tone, theme, out);
    out.push_str("</a:solidFill>");
    if line.dash != Dash::Solid {
        let name = DASHES.iter().find(|(d, _)| *d == line.dash);
        let _ = write!(
            out,
            r#"<a:prstDash val="{}"/>"#,
            name.map_or("dash", |d| d.1)
        );
    }
    for (tag, end) in [("headEnd", line.start), ("tailEnd", line.end)] {
        if end.head != ArrowHead::None {
            let name = HEADS.iter().find(|(h, _)| *h == end.head);
            let _ = write!(
                out,
                r#"<a:{tag} type="{}" w="{}" len="{}"/>"#,
                name.map_or("triangle", |h| h.1),
                SIZES[usize::from(end.width.min(2))],
                SIZES[usize::from(end.length.min(2))]
            );
        }
    }
    let _ = write!(out, "</{tag}>");
}

// ------------------------------------------------------------------------------------------ effects

pub(crate) fn read_effects(properties: &Node<'_>, colors: Colors<'_>) -> Effects {
    let mut effects = Effects::default();
    for node in &properties.children {
        match node.name.as_str() {
            "effectLst" => read_effect_list(node, colors, &mut effects),
            "scene3d" | "sp3d" => {
                read_solid(node, colors, effects.solid.get_or_insert_default());
            }
            "effectDag" | "extLst" => effects.other_xml.push_str(node.outer),
            _ => {}
        }
    }
    effects
}

const USUAL_LIGHTS: &str = r#"<a:lightRig rig="threePt" dir="t"/>"#;

fn read_solid(node: &Node<'_>, colors: Colors<'_>, solid: &mut Solid) {
    let size = |node: &Node<'_>, name, usual| length(node.int(name).unwrap_or(usual));
    if node.name == "scene3d" {
        if let Some(camera) = node.child("camera") {
            solid.look_from(camera.attr("prst").unwrap_or("orthographicFront"));
            if let Some(turn) = camera.child("rot") {
                solid.turn = ["lon", "lat", "rev"].map(|n| angle(turn.int(n).unwrap_or(0)));
            }
            if let Some(view) = camera.int("fov").filter(|_| solid.view > 0) {
                solid.view = (view / 60_000).clamp(1, 170) as u16;
            }
        }
        let lights = node.child("lightRig").map(|l| l.outer);
        let lights = lights.filter(|l| *l != USUAL_LIGHTS);
        solid.lights_xml = lights.unwrap_or("").to_string();
        return;
    }
    solid.depth = size(node, "extrusionH", 0);
    solid.contour = size(node, "contourW", 0);
    solid.material = node.attr("prstMaterial").unwrap_or("").to_string();
    for child in &node.children {
        match child.name.as_str() {
            "bevelT" => {
                let name = child.attr("prst").unwrap_or("circle");
                let kind = BevelKind::ALL.iter().find(|k| k.2 == name);
                solid.bevel = Some(Bevel {
                    kind: kind.map_or(BevelKind::Circle, |k| k.0),
                    width: size(child, "w", 76_200),
                    height: size(child, "h", 76_200),
                })
                .filter(|b| b.width.0 > 0);
            }
            "bevelB" => solid.back_xml = child.outer.to_string(),
            "extrusionClr" => solid.depth_tone = colors.tone(child),
            "contourClr" => solid.contour_tone = colors.tone(child),
            _ => {}
        }
    }
}

fn write_solid(solid: &Solid, theme: &Theme, out: &mut String) {
    let camera = xml_escape(&solid.camera);
    let _ = write!(out, r#"<a:scene3d><a:camera prst="{camera}""#);
    if solid.view > 0 {
        let _ = write!(out, r#" fov="{}""#, u32::from(solid.view) * 60_000);
    }
    let [lon, lat, rev] = solid.turn;
    let _ = write!(
        out,
        r#"><a:rot lat="{lat}" lon="{lon}" rev="{rev}"/></a:camera>"#
    );
    out.push_str(if solid.lights_xml.is_empty() {
        USUAL_LIGHTS
    } else {
        &solid.lights_xml
    });
    out.push_str("</a:scene3d><a:sp3d");
    for (name, v) in [("extrusionH", solid.depth), ("contourW", solid.contour)] {
        if v.0 > 0 {
            let _ = write!(out, r#" {name}="{}""#, v.0);
        }
    }
    if !solid.material.is_empty() {
        let _ = write!(out, r#" prstMaterial="{}""#, xml_escape(&solid.material));
    }
    out.push('>');
    if let Some(bevel) = &solid.bevel {
        let kind = BevelKind::ALL.iter().find(|k| k.0 == bevel.kind);
        let _ = write!(
            out,
            r#"<a:bevelT w="{}" h="{}" prst="{}"/>"#,
            bevel.width.0,
            bevel.height.0,
            kind.map_or("circle", |k| k.2)
        );
    }
    out.push_str(&solid.back_xml);
    let tones = [
        ("extrusionClr", &solid.depth_tone),
        ("contourClr", &solid.contour_tone),
    ];
    for (name, tone) in tones {
        if let Some(tone) = tone {
            let _ = write!(out, "<a:{name}>");
            write_tone(tone, theme, out);
            let _ = write!(out, "</a:{name}>");
        }
    }
    out.push_str("</a:sp3d>");
}

fn read_effect_list(list: &Node<'_>, colors: Colors<'_>, effects: &mut Effects) {
    for node in &list.children {
        let size = |name| length(node.int(name).unwrap_or(0));
        match node.name.as_str() {
            "outerShdw" | "innerShdw" => {
                effects.shadow = colors.tone(node).map(|tone| Shadow {
                    tone,
                    blur: size("blurRad"),
                    distance: size("dist"),
                    angle: angle(node.int("dir").unwrap_or(0)),
                    scale: node.int("sx").map_or(WHOLE, |v| share(v).clamp(1, 5000)),
                    inner: node.name == "innerShdw",
                });
            }
            "glow" => {
                effects.glow = colors.tone(node).map(|tone| Glow {
                    tone,
                    radius: size("rad"),
                });
            }
            "softEdge" => effects.soft_edge = Some(size("rad")).filter(|r| r.0 > 0),
            "reflection" => {
                effects.reflection = Some(Reflection {
                    opacity: share(node.int("stA").unwrap_or(100_000)).min(WHOLE),
                    size: share(node.int("endPos").unwrap_or(100_000)).min(WHOLE),
                    distance: size("dist"),
                });
            }
            _ => {}
        }
    }
}

pub(crate) fn write_effects(effects: &Effects, theme: &Theme, out: &mut String) {
    let Effects {
        shadow,
        glow,
        reflection,
        soft_edge,
        solid,
        other_xml,
    } = effects;
    if shadow.is_some() || glow.is_some() || reflection.is_some() || soft_edge.is_some() {
        out.push_str("<a:effectLst>");
        if let Some(glow) = glow {
            let _ = write!(out, r#"<a:glow rad="{}">"#, glow.radius.0);
            write_tone(&glow.tone, theme, out);
            out.push_str("</a:glow>");
        }
        if let Some(shadow) = shadow {
            let Shadow {
                blur,
                distance,
                angle,
                scale,
                ..
            } = shadow;
            let (tag, more) = if shadow.inner {
                ("innerShdw", String::new())
            } else {
                let scale = u32::from(*scale) * 100;
                let more = r#" algn="ctr" rotWithShape="0""#;
                ("outerShdw", format!(r#" sx="{scale}" sy="{scale}"{more}"#))
            };
            let _ = write!(
                out,
                r#"<a:{tag} blurRad="{}" dist="{}" dir="{angle}"{more}>"#,
                blur.0, distance.0
            );
            write_tone(&shadow.tone, theme, out);
            let _ = write!(out, "</a:{tag}>");
        }
        if let Some(r) = reflection {
            let _ = write!(
                out,
                concat!(
                    r#"<a:reflection blurRad="6350" stA="{}" endA="300" endPos="{}" dist="{}" "#,
                    r#"dir="5400000" sy="-100000" algn="bl" rotWithShape="0"/>"#
                ),
                u32::from(r.opacity) * 100,
                u32::from(r.size) * 100,
                r.distance.0
            );
        }
        if let Some(radius) = soft_edge {
            let _ = write!(out, r#"<a:softEdge rad="{}"/>"#, radius.0);
        }
        out.push_str("</a:effectLst>");
    }
    if let Some(solid) = solid {
        write_solid(solid, theme, out);
    }
    out.push_str(other_xml);
}

// ----------------------------------------------------------------------------------------- outlines

pub(crate) fn read_geometry(properties: &Node<'_>) -> Option<Geometry> {
    if let Some(node) = properties.child("prstGeom") {
        let guides = node.child("avLst").map_or(&[][..], |list| &list.children);
        let adjust = guides.iter().filter_map(|gd| {
            let value = gd.attr("fmla")?.strip_prefix("val ")?;
            Some((gd.attr("name")?.to_string(), value.trim().parse().ok()?))
        });
        return Some(Geometry::Preset {
            name: node.attr("prst")?.to_string(),
            adjust: adjust.collect(),
        });
    }
    let node = properties.child("custGeom")?;
    let guides = ["avLst", "gdLst"]
        .iter()
        .filter_map(|list| node.child(list));
    let guides = guides
        .flat_map(|list| &list.children)
        .filter_map(|gd| Some((gd.attr("name")?.to_string(), gd.attr("fmla")?.to_string())));
    let text_rect = node.child("rect").and_then(|rect| {
        let side = |name| rect.attr(name).map(str::to_string);
        Some([side("l")?, side("t")?, side("r")?, side("b")?])
    });
    let paths = node.child("pathLst").map_or(&[][..], |list| &list.children);
    Some(Geometry::Custom(Box::new(CustomGeometry {
        guides: guides.collect(),
        paths: paths.iter().map(read_path).collect(),
        text_rect,
        xml: node.outer.to_string(),
    })))
}

fn read_path(node: &Node<'_>) -> CustomPath {
    let steps = node.children.iter().filter_map(|step| {
        let points: Vec<String> = step
            .children
            .iter()
            .filter(|c| c.name == "pt")
            .flat_map(|pt| ["x", "y"].map(|side| pt.attr(side).unwrap_or("0").to_string()))
            .collect();
        Some(match step.name.as_str() {
            "moveTo" => PathStep::Move(points.try_into().ok()?),
            "lnTo" => PathStep::Line(points.try_into().ok()?),
            "quadBezTo" => PathStep::Quad(points.try_into().ok()?),
            "cubicBezTo" => PathStep::Cubic(points.try_into().ok()?),
            "arcTo" => PathStep::Arc(
                ["wR", "hR", "stAng", "swAng"].map(|n| step.attr(n).unwrap_or("0").to_string()),
            ),
            "close" => PathStep::Close,
            _ => return None,
        })
    });
    CustomPath {
        width: node.int("w").unwrap_or(0),
        height: node.int("h").unwrap_or(0),
        filled: node.attr("fill") != Some("none"),
        stroked: !matches!(node.attr("stroke"), Some("0" | "false")),
        steps: steps.collect(),
    }
}

pub(crate) fn write_geometry(geometry: &Geometry, out: &mut String) {
    match geometry {
        Geometry::Preset { name, adjust } => {
            let _ = write!(out, r#"<a:prstGeom prst="{}"><a:avLst>"#, xml_escape(name));
            for (name, value) in adjust {
                let name = xml_escape(name);
                let _ = write!(out, r#"<a:gd name="{name}" fmla="val {value}"/>"#);
            }
            out.push_str("</a:avLst></a:prstGeom>");
        }
        Geometry::Custom(custom) if !custom.xml.is_empty() => out.push_str(&custom.xml),
        Geometry::Custom(custom) => write_custom(custom, out),
    }
}

/// An outline made in Kata, which has no XML yet.
fn write_custom(custom: &CustomGeometry, out: &mut String) {
    out.push_str("<a:custGeom><a:avLst/><a:gdLst>");
    for (name, formula) in &custom.guides {
        let (name, formula) = (xml_escape(name), xml_escape(formula));
        let _ = write!(out, r#"<a:gd name="{name}" fmla="{formula}"/>"#);
    }
    out.push_str("</a:gdLst><a:ahLst/><a:cxnLst/>");
    let usual = ["l", "t", "r", "b"].map(String::from);
    let [l, t, r, b] = custom
        .text_rect
        .as_ref()
        .unwrap_or(&usual)
        .each_ref()
        .map(|v| xml_escape(v));
    let _ = write!(
        out,
        r#"<a:rect l="{l}" t="{t}" r="{r}" b="{b}"/><a:pathLst>"#
    );
    for path in &custom.paths {
        out.push_str("<a:path");
        // Without a grid the points are in the units of the shape.
        if path.width > 0 || path.height > 0 {
            let _ = write!(out, r#" w="{}" h="{}""#, path.width, path.height);
        }
        if !path.filled {
            out.push_str(r#" fill="none""#);
        }
        if !path.stroked {
            out.push_str(r#" stroke="0""#);
        }
        out.push('>');
        for step in &path.steps {
            let (tag, points): (_, &[String]) = match step {
                PathStep::Move(p) => ("moveTo", p),
                PathStep::Line(p) => ("lnTo", p),
                PathStep::Quad(p) => ("quadBezTo", p),
                PathStep::Cubic(p) => ("cubicBezTo", p),
                PathStep::Arc([rx, ry, start, swing]) => {
                    let _ = write!(
                        out,
                        r#"<a:arcTo wR="{rx}" hR="{ry}" stAng="{start}" swAng="{swing}"/>"#
                    );
                    continue;
                }
                PathStep::Close => {
                    out.push_str("<a:close/>");
                    continue;
                }
            };
            let _ = write!(out, "<a:{tag}>");
            for point in points.chunks(2) {
                let _ = write!(out, r#"<a:pt x="{}" y="{}"/>"#, point[0], point[1]);
            }
            let _ = write!(out, "</a:{tag}>");
        }
        out.push_str("</a:path>");
    }
    out.push_str("</a:pathLst></a:custGeom>");
}

// ------------------------------------------------------------------------------------- text in shapes

pub(crate) fn read_text_body(node: Option<&Node<'_>>) -> TextBody {
    let usual = TextBody::default();
    let Some(node) = node else {
        return usual;
    };
    let [l, t, r, b] = usual.insets;
    let inset = |name, usual: Emu| node.int(name).map_or(usual, length);
    TextBody {
        insets: [
            inset("lIns", l),
            inset("tIns", t),
            inset("rIns", r),
            inset("bIns", b),
        ],
        anchor: match node.attr("anchor") {
            Some("ctr") => TextAnchor::Middle,
            Some("b") => TextAnchor::Bottom,
            _ => TextAnchor::Top,
        },
        turn: match node.attr("vert") {
            Some("vert" | "eaVert" | "wordArtVert" | "mongolianVert") => TextTurn::Right,
            Some("vert270") => TextTurn::Left,
            _ => TextTurn::None,
        },
        warp: node
            .child("prstTxWarp")
            .and_then(|w| w.attr("prst"))
            .filter(|name| *name != "textNoShape")
            .map(str::to_string),
        grows: node.child("spAutoFit").is_some(),
    }
}

pub(crate) fn write_text_body(text: &TextBody, out: &mut String) {
    let [l, t, r, b] = text.insets.map(|v| v.0);
    let anchor = match text.anchor {
        TextAnchor::Top => "t",
        TextAnchor::Middle => "ctr",
        TextAnchor::Bottom => "b",
    };
    let turn = match text.turn {
        TextTurn::None => "horz",
        TextTurn::Right => "vert",
        TextTurn::Left => "vert270",
    };
    let _ = write!(
        out,
        concat!(
            r#"<wps:bodyPr rot="0" vert="{}" wrap="square" lIns="{}" tIns="{}" rIns="{}" "#,
            r#"bIns="{}" anchor="{}" anchorCtr="0">"#
        ),
        turn, l, t, r, b, anchor
    );
    if let Some(warp) = &text.warp {
        let _ = write!(
            out,
            r#"<a:prstTxWarp prst="{}"><a:avLst/></a:prstTxWarp>"#,
            xml_escape(warp)
        );
    }
    out.push_str(if text.grows {
        "<a:spAutoFit/></wps:bodyPr>"
    } else {
        "<a:noAutofit/></wps:bodyPr>"
    });
}

// ------------------------------------------------------------------------------------- text effects

/// Names of the elements of `w:rPr` that hold text effects, in the order Word wants them.
pub(crate) const TEXT_EFFECTS: [&str; 5] = [
    "w14:glow",
    "w14:shadow",
    "w14:reflection",
    "w14:textOutline",
    "w14:textFill",
];

/// Text effects say how much can be seen through a colour, not how much hides what is behind.
fn turn_over(tone: &mut Tone) {
    if tone.opacity < WHOLE {
        tone.opacity = (WHOLE - tone.opacity).clamp(1, WHOLE - 1);
    }
}

fn for_all_tones(effects: &mut TextEffects, change: fn(&mut Tone)) {
    match &mut effects.fill {
        Some(Fill::Solid(tone)) => change(tone),
        Some(Fill::Gradient(g)) => g.stops.iter_mut().for_each(|s| change(&mut s.tone)),
        _ => {}
    }
    let Effects { shadow, glow, .. } = &mut effects.effects;
    let line = effects.line.as_mut().map(|l| &mut l.tone);
    let shadow = shadow.as_mut().map(|s| &mut s.tone);
    let glow = glow.as_mut().map(|g| &mut g.tone);
    line.into_iter().chain(shadow).chain(glow).for_each(change);
}

/// Adds one of [`TEXT_EFFECTS`] to those read before.
pub(crate) fn read_text_effect(xml: &str, theme: &Theme, all: &mut TextEffects) {
    // Shown inside an element of its own, so that lists of effects can be read as in a shape.
    let wrapped = format!(
        "<list>{}</list>",
        xml.replace("w14:shadow", "w14:outerShdw")
    );
    let Some(list) = Node::parse(&wrapped, "list", &[]) else {
        return;
    };
    let colors = Colors::new(theme);
    let mut one = TextEffects::default();
    match list.children.first() {
        Some(node) if node.name == "textFill" => {
            one.fill = read_fill(node, colors, &|_| None, &Fill::None);
            for_all_tones(&mut one, turn_over);
            all.fill = one.fill;
        }
        Some(node) if node.name == "textOutline" => {
            one.line = read_line(Some(node), colors, None);
            for_all_tones(&mut one, turn_over);
            all.line = one.line;
        }
        Some(_) => {
            read_effect_list(&list, colors, &mut one.effects);
            for_all_tones(&mut one, turn_over);
            let Effects {
                shadow,
                glow,
                reflection,
                ..
            } = one.effects;
            all.effects.shadow = shadow.or(all.effects.shadow.take());
            all.effects.glow = glow.or(all.effects.glow.take());
            all.effects.reflection = reflection.or(all.effects.reflection.take());
        }
        None => {}
    }
}

pub(crate) fn write_text_effects(effects: &TextEffects, theme: &Theme, out: &mut String) {
    let mut effects = effects.clone();
    for_all_tones(&mut effects, turn_over);
    let mut xml = String::new();
    let kept = Effects {
        soft_edge: None,
        solid: None,
        other_xml: String::new(),
        ..effects.effects
    };
    write_effects(&kept, theme, &mut xml);
    if effects.line.is_some() {
        write_line(effects.line.as_ref(), theme, "a:textOutline", &mut xml);
    }
    if let Some(fill) = &effects.fill {
        xml.push_str("<a:textFill>");
        write_fill(fill, theme, &|_| None, &mut xml);
        xml.push_str("</a:textFill>");
    }
    for (from, to) in [
        ("<a:effectLst>", ""),
        ("</a:effectLst>", ""),
        ("outerShdw", "shadow"),
        (r#" rotWithShape="0""#, ""),
        (r#" rotWithShape="1""#, ""),
        ("<a:", "<w14:"),
        ("</a:", "</w14:"),
    ] {
        xml = xml.replace(from, to);
    }
    // Attributes of these elements have the prefix too.
    let mut in_tag = false;
    let mut quoted = false;
    for c in xml.chars() {
        match c {
            '<' => in_tag = true,
            '>' if !quoted => in_tag = false,
            '"' if in_tag => quoted = !quoted,
            _ => {}
        }
        out.push(c);
        if c == ' ' && in_tag && !quoted {
            out.push_str("w14:");
        }
    }
}

// ----------------------------------------------------------------------------------------- pictures

/// Marks what Kata adds to a picture: the picture it was made from. Other programs skip it.
const SOURCE_URI: &str = "{5B1C9A52-3E0B-4B6E-9D7C-6B6174610001}";
const SOURCE_NAMESPACE: &str = "urn:kata-editor:picture";

/// Reads how a picture is coloured from its `a:blip`.
pub(crate) fn read_look(blip: &Node<'_>, colors: Colors<'_>, media: MediaOf<'_>) -> PictureLook {
    let mut look = PictureLook::default();
    for node in &blip.children {
        let signed = |name| (node.int(name).unwrap_or(0) / 100).clamp(-1000, 1000) as i16;
        match node.name.as_str() {
            "lum" => {
                look.brightness = signed("bright");
                look.contrast = signed("contrast");
            }
            "alphaModFix" => {
                look.opacity = node.int("amt").map_or(WHOLE, |v| share(v).min(WHOLE));
            }
            "grayscl" => look.recolor = Recolor::Grayscale,
            "biLevel" => {
                let at = node.int("thresh").unwrap_or(50_000);
                look.recolor = Recolor::BlackWhite(share(at).min(WHOLE));
            }
            "duotone" => {
                let mut tones = node.children.iter().filter_map(|c| colors.color(c));
                if let (Some(dark), Some(light)) = (tones.next(), tones.next()) {
                    look.recolor = Recolor::Duotone(dark.color, light.color);
                }
            }
            "extLst" => look.source = node.find("source").and_then(|n| read_source(n, media)),
            _ => {}
        }
    }
    look
}

fn read_source(node: &Node<'_>, media: MediaOf<'_>) -> Option<PictureSource> {
    let mut source = PictureSource::new(media(node.attr("embed")?)?);
    let number =
        |name, usual: i64, low: i64, high: i64| node.int(name).unwrap_or(usual).clamp(low, high);
    source.saturation = number("saturation", 1000, 0, 4000) as u16;
    source.warmth = number("warmth", 6500, 1000, 15_000) as u16;
    source.sharpness = number("sharpness", 0, -1000, 1000) as i16;
    source.no_background = node.flag("noBackground");
    let effect = node.int("effect").and_then(|n| usize::try_from(n).ok());
    let same = |(e, _): &(ArtisticEffect, _)| Some(*e as usize) == effect;
    source.effect = ArtisticEffect::ALL.into_iter().find(same).map(|(e, _)| e);
    source.marks = read_marks(node.attr("marks").unwrap_or(""));
    Some(source)
}

/// Lines like `k10,20 30,40;r5,6`: `k` for what stays and `r` for what is removed.
fn read_marks(text: &str) -> Vec<BackgroundMark> {
    let point = |text: &str| {
        let (x, y) = text.split_once(',')?;
        let place = |v: &str| v.parse::<u16>().ok().map(|v| v.min(10_000));
        Some([place(x)?, place(y)?])
    };
    let mark = |text: &str| {
        let keep = text.starts_with('k');
        let rest = text.strip_prefix(['k', 'r'])?;
        let points: Vec<_> = rest.split(' ').filter_map(point).take(10_000).collect();
        (!points.is_empty()).then_some(BackgroundMark { keep, points })
    };
    text.split(';').filter_map(mark).take(1_000).collect()
}

fn write_marks(marks: &[BackgroundMark], out: &mut String) {
    out.push_str(r#" marks=""#);
    for (n, mark) in marks.iter().enumerate() {
        out.push_str(if n > 0 { ";" } else { "" });
        out.push(if mark.keep { 'k' } else { 'r' });
        for (n, [x, y]) in mark.points.iter().enumerate() {
            out.push_str(if n > 0 { " " } else { "" });
            let _ = write!(out, "{x},{y}");
        }
    }
    out.push('"');
}

pub(crate) fn write_look(
    look: &PictureLook,
    theme: &Theme,
    rid: &dyn Fn(&str) -> Option<String>,
    out: &mut String,
) {
    if look.opacity < WHOLE {
        let _ = write!(
            out,
            r#"<a:alphaModFix amt="{}"/>"#,
            u32::from(look.opacity) * 100
        );
    }
    match &look.recolor {
        Recolor::None => {}
        Recolor::Grayscale => out.push_str("<a:grayscl/>"),
        Recolor::BlackWhite(at) => {
            let _ = write!(out, r#"<a:biLevel thresh="{}"/>"#, u32::from(*at) * 100);
        }
        Recolor::Duotone(dark, light) => {
            out.push_str("<a:duotone>");
            for color in [dark, light] {
                write_tone(&Tone::solid(color.clone()), theme, out);
            }
            out.push_str("</a:duotone>");
        }
    }
    if look.brightness != 0 || look.contrast != 0 {
        let _ = write!(
            out,
            r#"<a:lum bright="{}" contrast="{}"/>"#,
            i32::from(look.brightness) * 100,
            i32::from(look.contrast) * 100
        );
    }
    if let Some(source) = &look.source
        && let Some(rid) = rid(&source.media_id)
    {
        let _ = write!(
            out,
            concat!(
                r#"<a:extLst><a:ext uri="{}"><kata:source xmlns:kata="{}" r:embed="{}" "#,
                r#"saturation="{}" warmth="{}" sharpness="{}" noBackground="{}""#
            ),
            SOURCE_URI,
            SOURCE_NAMESPACE,
            xml_escape(&rid),
            source.saturation,
            source.warmth,
            source.sharpness,
            u8::from(source.no_background)
        );
        if let Some(effect) = source.effect {
            let _ = write!(out, r#" effect="{}""#, effect as usize);
        }
        if !source.marks.is_empty() {
            write_marks(&source.marks, out);
        }
        out.push_str("/></a:ext></a:extLst>");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn things_in_space_are_read_as_written() {
        let theme = Theme::default();
        for (_, camera, ..) in Solid::VIEWS {
            for (kind, _, _, [w, h]) in BevelKind::ALL {
                let mut solid = Solid::default();
                solid.look_from(camera);
                solid.turn[2] += 60_000;
                solid.depth = length(127_000);
                solid.bevel = Some(Bevel {
                    kind,
                    width: length((w * 12_700.0) as i64),
                    height: length((h * 12_700.0) as i64),
                });
                solid.depth_tone = Some(Tone::theme(kata_model::ThemeColorSlot::Accent2));
                solid.contour = length(12_700);
                solid.contour_tone = Some(Tone::solid(ColorValue::Rgb(Color::rgb(1, 2, 3))));
                solid.material = "matte".into();
                let effects = Effects {
                    solid: Some(Box::new(solid)),
                    ..Effects::default()
                };
                let mut xml = String::from(r#"<a:spPr xmlns:a="x">"#);
                write_effects(&effects, &theme, &mut xml);
                xml.push_str("</a:spPr>");
                let node = Node::parse(&xml, "spPr", &[]).unwrap();
                assert_eq!(read_effects(&node, Colors::new(&theme)), effects);
            }
        }
    }

    #[test]
    fn marks_of_the_background_are_read_as_written() {
        let marks = vec![
            BackgroundMark {
                keep: true,
                points: vec![[0, 1], [10_000, 500]],
            },
            BackgroundMark {
                keep: false,
                points: vec![[7, 8]],
            },
        ];
        let mut out = String::new();
        write_marks(&marks, &mut out);
        assert_eq!(out, r#" marks="k0,1 10000,500;r7,8""#);
        assert_eq!(read_marks("k0,1 10000,500;r7,8"), marks);
        assert!(read_marks("").is_empty() && read_marks(";k;x1,2;r-1,3").is_empty());
    }

    #[test]
    fn colors_with_changes_are_read_like_word_shows_them() {
        let theme = Theme::default();
        let colors = Colors::new(&theme);
        let read = |inner: &str| {
            let xml = format!(r#"<a:solidFill xmlns:a="x">{inner}</a:solidFill>"#);
            colors
                .tone(&Node::parse(&xml, "solidFill", &[]).unwrap())
                .unwrap()
        };
        let theme_tone = |tint, shade| ColorValue::Theme {
            slot: ThemeColorSlot::Accent1,
            tint,
            shade,
        };
        let lighter = read(
            r#"<a:schemeClr val="accent1"><a:lumMod val="40000"/><a:lumOff val="60000"/></a:schemeClr>"#,
        );
        assert_eq!(lighter.color, theme_tone(Some(102), None));
        let darker = read(r#"<a:schemeClr val="accent1"><a:lumMod val="50000"/></a:schemeClr>"#);
        assert_eq!(darker.color, theme_tone(None, Some(128)));
        // The outline of a new shape in Word
        let outline = read(r#"<a:srgbClr val="5B9BD5"><a:shade val="50000"/></a:srgbClr>"#);
        assert_eq!(outline.resolve(&theme), Color::rgb(0x41, 0x71, 0x9C));
        let half = read(r#"<a:srgbClr val="FF0000"><a:alpha val="50000"/></a:srgbClr>"#);
        assert_eq!((half.resolve(&theme).r, half.opacity), (255, 500));
        let gray = read(r#"<a:srgbClr val="FF0000"><a:satMod val="0"/></a:srgbClr>"#);
        assert_eq!(gray.resolve(&theme), Color::rgb(128, 128, 128));

        // What is written is read back unchanged.
        for tone in [lighter, darker, half] {
            let mut xml = String::from(r#"<a:solidFill xmlns:a="x">"#);
            write_tone(&tone, &theme, &mut xml);
            xml.push_str("</a:solidFill>");
            assert_eq!(
                colors.tone(&Node::parse(&xml, "solidFill", &[]).unwrap()),
                Some(tone)
            );
        }
    }

    #[test]
    fn text_effects_survive_saving() {
        let theme = Theme::default();
        let half = |rgb| Tone {
            color: ColorValue::Rgb(rgb),
            opacity: 300,
        };
        let effects = TextEffects {
            fill: Some(Fill::Solid(half(Color::rgb(1, 2, 3)))),
            line: Some(Line::new(half(Color::BLACK), 1.5)),
            effects: Effects {
                shadow: Some(Shadow {
                    tone: half(Color::rgb(9, 9, 9)),
                    blur: Emu(50_800),
                    distance: Emu(38_100),
                    angle: 2_700_000,
                    scale: WHOLE,
                    inner: false,
                }),
                glow: Some(Glow {
                    tone: half(Color::rgb(200, 9, 9)),
                    radius: Emu(63_500),
                }),
                reflection: Some(Reflection {
                    opacity: 500,
                    size: 900,
                    distance: Emu(0),
                }),
                ..Effects::default()
            },
        };
        let mut xml = String::new();
        write_text_effects(&effects, &theme, &mut xml);
        // This format counts transparency, not opacity.
        assert!(xml.contains(r#"<w14:alpha w14:val="70000"/>"#), "{xml}");
        let mut read = TextEffects::default();
        for name in TEXT_EFFECTS {
            let from = xml
                .find(&format!("<{name} "))
                .or(xml.find(&format!("<{name}>")));
            let end = format!("</{name}>");
            let to = xml.find(&end).map_or(0, |at| at + end.len());
            let from = from.unwrap_or_else(|| panic!("{name}: {xml}"));
            let to = if to > from {
                to
            } else {
                from + xml[from..].find("/>").unwrap() + 2
            };
            read_text_effect(&xml[from..to], &theme, &mut read);
        }
        assert_eq!(read, effects);
    }

    #[test]
    fn hue_and_brightness_survive_the_conversion() {
        for color in [0x2F_5496, 0xFF_0000, 0x00_FF00, 0x12_3456, 0xFF_FFFF, 0] {
            let color = Color::rgb((color >> 16) as u8, (color >> 8) as u8, color as u8);
            let back = hsl_to_rgb(rgb_to_hsl(color.parts()));
            assert_eq!(Color::from_parts(back), color);
        }
    }

    /// The gradients of the shape styles, with the colours Word itself works out for them.
    #[test]
    fn style_colors_are_those_of_word() {
        let theme = Theme::default();
        let colors = Colors::new(&theme);
        for (base, words) in [
            (
                "5B9BD5",
                ["B1CBE9", "A3C1E5", "92B9E4", "71A6DB", "559BDB", "438AC9"],
            ),
            (
                "4472C4",
                ["A8B7DF", "9AABD9", "879ED7", "6083CB", "3E70CA", "2E61BA"],
            ),
        ] {
            let base = ColorValue::Rgb(Color::from_hex(base).unwrap());
            for (word, (lum, sat, mix)) in words.into_iter().zip([
                (110, 105, ("tint", 67)),
                (105, 103, ("tint", 73)),
                (105, 109, ("tint", 81)),
                (102, 103, ("tint", 94)),
                (100, 110, ("shade", 100)),
                (99, 120, ("shade", 78)),
            ]) {
                let changes = [("lumMod", lum), ("satMod", sat), mix].map(|(n, v)| (n, v * 1000));
                let ours = colors.changed(base.clone(), &changes);
                assert_eq!(ours, ColorValue::Rgb(Color::from_hex(word).unwrap()));
            }
        }
    }
}
