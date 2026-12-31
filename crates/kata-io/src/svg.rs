//! Charts and the like as pictures of lines (`SVG`) for web pages and Markdown.

use std::fmt::Write as _;
use std::sync::OnceLock;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use kata_layout::graphic::graphic_commands;
use kata_layout::{DrawCommand, FontDatabase, Paint, PathOp};
use kata_model::{Graphic, Theme};
use kata_primitives::{Color, Emu, RectTwip, Twip};

/// EMU in a pixel.
const PX: f64 = 9_525.0;

fn px(v: Twip) -> f64 {
    f64::from(v.0) / 15.0
}

fn paint(color: Color, what: &str) -> String {
    let mut out = format!(r##" {what}="#{}""##, color.to_hex_rgb());
    if color.a < 255 {
        let _ = write!(
            out,
            r#" {what}-opacity="{:.3}""#,
            f64::from(color.a) / 255.0
        );
    }
    out
}

fn outline(path: &[PathOp]) -> String {
    let mut out = String::new();
    let n = |v: i32| (f64::from(v) / PX * 100.0).round() / 100.0;
    for op in path {
        match op {
            PathOp::Move([x, y]) => {
                let _ = write!(out, "M{} {}", n(*x), n(*y));
            }
            PathOp::Line([x, y]) => {
                let _ = write!(out, "L{} {}", n(*x), n(*y));
            }
            PathOp::Cubic(v) => {
                let [a, b, c, d, e, f] = v.map(n);
                let _ = write!(out, "C{a} {b} {c} {d} {e} {f}");
            }
            PathOp::Close => out.push('Z'),
        }
    }
    out
}

fn escape(text: &str) -> String {
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    text.replace('>', "&gt;")
}

/// A graphic of this size as an `SVG` file.
pub fn graphic_svg(graphic: &Graphic, theme: &Theme, (w, h): (Emu, Emu)) -> String {
    static FONTS: OnceLock<FontDatabase> = OnceLock::new();
    let fonts = FONTS.get_or_init(FontDatabase::deterministic);
    let (w, h) = (w.to_twip(), h.to_twip());
    let rect = RectTwip::new(Twip::ZERO, Twip::ZERO, w, h);
    let mut out = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{0:.0}" height="{1:.0}" viewBox="0 0 {0:.2} {1:.2}">"#,
        px(w),
        px(h)
    );
    let family = escape(&theme.fonts.minor_latin).replace('"', "");
    for command in graphic_commands(graphic, theme, fonts, rect) {
        match command {
            DrawCommand::DrawPath {
                path,
                paint: how,
                stroke,
            } => {
                let color = match &how {
                    Paint::Solid(color) => *color,
                    Paint::Linear { stops, .. } | Paint::Radial { stops, .. } => {
                        stops.first().map_or(Color::WHITE, |s| s.1)
                    }
                    Paint::Picture { .. } => continue,
                };
                let d = outline(&path);
                let look = match stroke {
                    None => format!(r#"{} fill-rule="evenodd""#, paint(color, "fill")),
                    Some(stroke) => {
                        let wide = f64::from(stroke.width) / PX;
                        let line = paint(color, "stroke");
                        format!(r#" fill="none"{line} stroke-width="{wide:.2}""#)
                    }
                };
                let _ = write!(out, r#"<path d="{d}"{look}/>"#);
            }
            DrawCommand::DrawGlyphRun {
                font_size,
                origin_x,
                baseline_y,
                color,
                text,
                glyphs,
                ..
            } => {
                let wide: i32 = glyphs.iter().map(|g| g.advance.0).sum();
                let _ = write!(
                    out,
                    concat!(
                        r#"<text x="{:.2}" y="{:.2}" font-family="{}, sans-serif" font-size="{:.2}" "#,
                        r#"textLength="{:.2}" lengthAdjust="spacingAndGlyphs"{}>{}</text>"#
                    ),
                    px(origin_x),
                    px(baseline_y),
                    family,
                    px(font_size.to_twip()),
                    px(Twip(wide)),
                    paint(color, "fill"),
                    escape(&text)
                );
            }
            DrawCommand::PushTransform { frame, transform } => {
                let middle = |start: Twip, side: Twip| px(start) + px(side) / 2.0;
                let _ = write!(
                    out,
                    r#"<g transform="rotate({} {:.2} {:.2})">"#,
                    transform.degrees(),
                    middle(frame.x, frame.width),
                    middle(frame.y, frame.height)
                );
            }
            DrawCommand::PushMatrix(matrix) => {
                let [a, b, c, d, e, f] = matrix.map(|v| v as f64);
                let [e, f] = [e, f].map(|v| v / 9_525.0);
                let [a, b, c, d] = [a, b, c, d].map(|v| v / 1e6);
                let _ = write!(
                    out,
                    r#"<g transform="matrix({a:.4} {b:.4} {c:.4} {d:.4} {e:.2} {f:.2})">"#
                );
            }
            DrawCommand::PopTransform => out.push_str("</g>"),
            _ => {}
        }
    }
    out.push_str("</svg>");
    out
}

/// The same as an address that holds the picture itself.
pub(crate) fn graphic_url(graphic: &Graphic, theme: &Theme, size: (Emu, Emu)) -> String {
    let svg = graphic_svg(graphic, theme, size);
    format!("data:image/svg+xml;base64,{}", STANDARD.encode(svg))
}
