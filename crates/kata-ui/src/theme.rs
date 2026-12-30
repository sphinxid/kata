use kata_primitives::Color;
use kata_render::UiDrawCmd;

use crate::controller::UiTheme;

/// Exact Microsoft Word 365 Fluent Design color tokens across all 4 supported themes.
#[derive(Copy, Clone, Debug)]
pub struct WordPalette {
    pub title_bar_bg: Color,
    pub title_bar_fg: Color,
    pub title_bar_muted: Color,
    pub chrome_bg: Color,
    pub ribbon_card_bg: Color,
    pub ribbon_card_shadow: Color,
    pub canvas_bg: Color,
    pub page_shadow: Color,
    pub panel_bg: Color,
    pub border: Color,
    pub divider: Color,
    pub text: Color,
    pub text_muted: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub accent_soft: Color,
    pub hover_bg: Color,
    pub active_bg: Color,
    pub active_border: Color,
    pub ruler_bg: Color,
    pub ruler_margin_bg: Color,
    pub ruler_tick: Color,
    pub status_bg: Color,
    pub status_fg: Color,
    pub selection_bg: Color,
    pub find_match_bg: Color,
    pub find_active_bg: Color,
    pub spell_red: Color,
    pub contextual_tab_bg: Color,
    pub contextual_tab_fg: Color,
    pub backstage_rail: Color,
    pub backstage_rail_hover: Color,
    pub backstage_rail_active: Color,
    pub danger: Color,
    pub success: Color,
    pub input_bg: Color,
}

impl WordPalette {
    pub fn for_theme(theme: UiTheme) -> Self {
        match theme {
            UiTheme::Light => Self {
                title_bar_bg: Color::rgb(0x18, 0x5A, 0xBD),
                title_bar_fg: Color::WHITE,
                title_bar_muted: Color::rgb(0xD2, 0xE3, 0xFC),
                chrome_bg: Color::rgb(0xF3, 0xF2, 0xF1),
                ribbon_card_bg: Color::WHITE,
                ribbon_card_shadow: Color::rgba(0, 0, 0, 18),
                canvas_bg: Color::rgb(0xE8, 0xE8, 0xEC),
                page_shadow: Color::rgba(0, 0, 0, 32),
                panel_bg: Color::rgb(0xFA, 0xF9, 0xF8),
                border: Color::rgb(0xD6, 0xD4, 0xD2),
                divider: Color::rgb(0xE1, 0xDF, 0xDD),
                text: Color::rgb(0x20, 0x1F, 0x1E),
                text_muted: Color::rgb(0x60, 0x5E, 0x5C),
                accent: Color::rgb(0x18, 0x5A, 0xBD),
                accent_hover: Color::rgb(0x10, 0x48, 0x9E),
                accent_soft: Color::rgb(0xE8, 0xF1, 0xFC),
                hover_bg: Color::rgb(0xED, 0xEB, 0xE9),
                active_bg: Color::rgb(0xD4, 0xE6, 0xFC),
                active_border: Color::rgb(0x18, 0x5A, 0xBD),
                ruler_bg: Color::WHITE,
                ruler_margin_bg: Color::rgb(0xE5, 0xE4, 0xE2),
                ruler_tick: Color::rgb(0x79, 0x77, 0x75),
                status_bg: Color::rgb(0xF3, 0xF2, 0xF1),
                status_fg: Color::rgb(0x32, 0x31, 0x30),
                selection_bg: Color::rgba(0x18, 0x74, 0xD2, 72),
                find_match_bg: Color::rgba(0xFF, 0xD6, 0x33, 128),
                find_active_bg: Color::rgba(0xFF, 0x99, 0x00, 175),
                spell_red: Color::rgb(0xD1, 0x34, 0x38),
                contextual_tab_bg: Color::rgb(0xE6, 0xF2, 0xFF),
                contextual_tab_fg: Color::rgb(0x10, 0x48, 0x9E),
                backstage_rail: Color::rgb(0x18, 0x5A, 0xBD),
                backstage_rail_hover: Color::rgb(0x12, 0x4A, 0x9E),
                backstage_rail_active: Color::rgb(0x0D, 0x3B, 0x82),
                danger: Color::rgb(0xC5, 0x0F, 0x1F),
                success: Color::rgb(0x10, 0x7C, 0x10),
                input_bg: Color::WHITE,
            },
            UiTheme::Dark | UiTheme::DarkPage => Self {
                title_bar_bg: Color::rgb(0x14, 0x3D, 0x7A),
                title_bar_fg: Color::rgb(0xF5, 0xF5, 0xF5),
                title_bar_muted: Color::rgb(0xB4, 0xCE, 0xF5),
                chrome_bg: Color::rgb(0x1F, 0x1F, 0x22),
                ribbon_card_bg: Color::rgb(0x2B, 0x2B, 0x30),
                ribbon_card_shadow: Color::rgba(0, 0, 0, 64),
                canvas_bg: Color::rgb(0x14, 0x14, 0x17),
                page_shadow: Color::rgba(0, 0, 0, 96),
                panel_bg: Color::rgb(0x23, 0x23, 0x27),
                border: Color::rgb(0x3D, 0x3D, 0x44),
                divider: Color::rgb(0x38, 0x38, 0x3F),
                text: Color::rgb(0xF0, 0xF0, 0xF2),
                text_muted: Color::rgb(0xA8, 0xA8, 0xB2),
                accent: Color::rgb(0x4C, 0x94, 0xF6),
                accent_hover: Color::rgb(0x69, 0xA8, 0xFF),
                accent_soft: Color::rgb(0x21, 0x36, 0x54),
                hover_bg: Color::rgb(0x37, 0x37, 0x3E),
                active_bg: Color::rgb(0x25, 0x45, 0x70),
                active_border: Color::rgb(0x5C, 0xA2, 0xFF),
                ruler_bg: Color::rgb(0x2E, 0x2E, 0x34),
                ruler_margin_bg: Color::rgb(0x22, 0x22, 0x26),
                ruler_tick: Color::rgb(0x9A, 0x9A, 0xA4),
                status_bg: Color::rgb(0x1F, 0x1F, 0x22),
                status_fg: Color::rgb(0xDC, 0xDC, 0xE0),
                selection_bg: Color::rgba(0x4C, 0x94, 0xF6, 95),
                find_match_bg: Color::rgba(0xFF, 0xC8, 0x2E, 128),
                find_active_bg: Color::rgba(0xFF, 0x8C, 0x00, 185),
                spell_red: Color::rgb(0xFF, 0x6B, 0x6B),
                contextual_tab_bg: Color::rgb(0x1F, 0x3B, 0x61),
                contextual_tab_fg: Color::rgb(0x8E, 0xC0, 0xFF),
                backstage_rail: Color::rgb(0x14, 0x3D, 0x7A),
                backstage_rail_hover: Color::rgb(0x1C, 0x4D, 0x96),
                backstage_rail_active: Color::rgb(0x24, 0x5B, 0xAD),
                danger: Color::rgb(0xF8, 0x71, 0x71),
                success: Color::rgb(0x4A, 0xDE, 0x80),
                input_bg: Color::rgb(0x1C, 0x1C, 0x20),
            },
            UiTheme::HighContrast => Self {
                title_bar_bg: Color::BLACK,
                title_bar_fg: Color::rgb(0xFF, 0xFF, 0x00),
                title_bar_muted: Color::WHITE,
                chrome_bg: Color::BLACK,
                ribbon_card_bg: Color::BLACK,
                ribbon_card_shadow: Color::rgba(0, 0, 0, 0),
                canvas_bg: Color::BLACK,
                page_shadow: Color::rgba(0, 0, 0, 0),
                panel_bg: Color::BLACK,
                border: Color::rgb(0xFF, 0xFF, 0x00),
                divider: Color::WHITE,
                text: Color::WHITE,
                text_muted: Color::rgb(0x00, 0xFF, 0xFF),
                accent: Color::rgb(0xFF, 0xFF, 0x00),
                accent_hover: Color::rgb(0x00, 0xFF, 0xFF),
                accent_soft: Color::rgb(0x00, 0x30, 0x50),
                hover_bg: Color::rgb(0x20, 0x20, 0x20),
                active_bg: Color::rgb(0x00, 0x40, 0x80),
                active_border: Color::rgb(0xFF, 0xFF, 0x00),
                ruler_bg: Color::BLACK,
                ruler_margin_bg: Color::rgb(0x20, 0x20, 0x20),
                ruler_tick: Color::WHITE,
                status_bg: Color::BLACK,
                status_fg: Color::WHITE,
                selection_bg: Color::rgba(0x00, 0xFF, 0xFF, 96),
                find_match_bg: Color::rgba(0xFF, 0xFF, 0x00, 140),
                find_active_bg: Color::rgba(0xFF, 0x00, 0xFF, 160),
                spell_red: Color::rgb(0xFF, 0x40, 0x40),
                contextual_tab_bg: Color::rgb(0x00, 0x30, 0x60),
                contextual_tab_fg: Color::rgb(0xFF, 0xFF, 0x00),
                backstage_rail: Color::BLACK,
                backstage_rail_hover: Color::rgb(0x20, 0x20, 0x20),
                backstage_rail_active: Color::rgb(0x00, 0x40, 0x80),
                danger: Color::rgb(0xFF, 0x40, 0x40),
                success: Color::rgb(0x00, 0xFF, 0x00),
                input_bg: Color::BLACK,
            },
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum IconKind {
    Pointer,
    Lasso,
    Eraser,
    InkToShape,
    Replay,
    Save,
    Undo,
    Redo,
    Pdf,
    Paste,
    Cut,
    Copy,
    AlignLeft,
    AlignCenter,
    AlignRight,
    AlignJustify,
    Bullets,
    Numbering,
    OutlineList,
    IndentDec,
    IndentInc,
    LineSpacing,
    Table,
    Image,
    TextBox,
    PageBreak,
    Equation,
    Footnote,
    HeaderFooter,
    Search,
    Replace,
    Spellcheck,
    Comment,
    TrackChanges,
    Accept,
    Reject,
    Margins,
    Orientation,
    Columns,
    Watermark,
    Navigation,
    Theme,
    ChevronDown,
    BackArrow,
    NewDoc,
    OpenFolder,
    Print,
    Close,
    Envelope,
    Labels,
    People,
    Chart,
    Diagram,
    Book,
    Speaker,
    Lines,
    Window,
}

/// Draws a crisp anti-aliased vector icon centered at `(cx, cy)` with bounding box `size x size`.
pub fn draw_icon(
    cmds: &mut Vec<UiDrawCmd>,
    icon: IconKind,
    cx: f32,
    cy: f32,
    size: f32,
    color: Color,
    accent: Color,
) {
    let h = size * 0.5;
    let x0 = cx - h;
    let y0 = cy - h;
    let stroke = (size * 0.09).clamp(1.1, 2.0);

    let mut polygon = |points: &[(f32, f32)], color: Color| {
        let place = |p: &(f32, f32)| (x0 + size * p.0, y0 + size * p.1);
        cmds.push(UiDrawCmd::FillPolygon {
            points: points.iter().map(place).collect(),
            color,
        });
    };
    match icon {
        IconKind::Pointer => polygon(
            &[
                (0.28, 0.08),
                (0.28, 0.82),
                (0.46, 0.65),
                (0.58, 0.92),
                (0.70, 0.87),
                (0.58, 0.60),
                (0.82, 0.60),
            ],
            color,
        ),
        IconKind::Eraser => {
            polygon(
                &[(0.40, 0.15), (0.92, 0.42), (0.66, 0.80), (0.14, 0.53)],
                accent,
            );
            polygon(
                &[(0.14, 0.53), (0.42, 0.67), (0.30, 0.86), (0.05, 0.70)],
                color,
            );
        }
        IconKind::Book => {
            for side in [-1.0, 1.0] {
                let edge = cx + side * h * 0.92;
                line(
                    cmds,
                    (cx, y0 + size * 0.24),
                    (edge, y0 + size * 0.12),
                    stroke,
                    color,
                );
                line(
                    cmds,
                    (edge, y0 + size * 0.12),
                    (edge, y0 + size * 0.78),
                    stroke,
                    color,
                );
                line(
                    cmds,
                    (edge, y0 + size * 0.78),
                    (cx, y0 + size * 0.9),
                    stroke,
                    color,
                );
            }
            line(
                cmds,
                (cx, y0 + size * 0.24),
                (cx, y0 + size * 0.9),
                stroke,
                accent,
            );
        }
        IconKind::Speaker => {
            let (l, m) = (x0 + size * 0.08, x0 + size * 0.28);
            let r = x0 + size * 0.55;
            for sign in [-1.0, 1.0] {
                line(
                    cmds,
                    (l, cy + sign * h * 0.3),
                    (m, cy + sign * h * 0.3),
                    stroke,
                    color,
                );
                line(
                    cmds,
                    (m, cy + sign * h * 0.3),
                    (r, cy + sign * h * 0.75),
                    stroke,
                    color,
                );
                line(
                    cmds,
                    (x0 + size * 0.7, cy + sign * h * 0.3),
                    (x0 + size * 0.74, cy),
                    stroke,
                    accent,
                );
                line(
                    cmds,
                    (x0 + size * 0.84, cy + sign * h * 0.55),
                    (x0 + size * 0.94, cy),
                    stroke,
                    accent,
                );
            }
            line(cmds, (l, cy - h * 0.3), (l, cy + h * 0.3), stroke, color);
            line(cmds, (r, cy - h * 0.75), (r, cy + h * 0.75), stroke, color);
        }
        IconKind::Lines => {
            for (n, dy) in [-0.6, -0.2, 0.2, 0.6].into_iter().enumerate() {
                let c = if n == 1 { accent } else { color };
                line(
                    cmds,
                    (x0 + size * 0.08, cy + dy * h),
                    (x0 + size * 0.92, cy + dy * h),
                    stroke * if n == 1 { 1.8 } else { 1.0 },
                    c,
                );
            }
        }
        IconKind::Window => {
            let (l, r, t, b) = (
                x0 + size * 0.06,
                x0 + size * 0.94,
                y0 + size * 0.14,
                y0 + size * 0.86,
            );
            for (from, to) in [
                ((l, t), (r, t)),
                ((r, t), (r, b)),
                ((r, b), (l, b)),
                ((l, b), (l, t)),
            ] {
                line(cmds, from, to, stroke, color);
            }
            line(
                cmds,
                (l, t + size * 0.16),
                (r, t + size * 0.16),
                stroke * 1.6,
                accent,
            );
        }
        IconKind::Replay => {
            polygon(&[(0.30, 0.14), (0.86, 0.50), (0.30, 0.86)], accent);
        }
        IconKind::Lasso => {
            let way = [
                (0.50, 0.10),
                (0.80, 0.18),
                (0.92, 0.38),
                (0.80, 0.58),
                (0.50, 0.66),
                (0.20, 0.58),
                (0.08, 0.38),
                (0.20, 0.18),
                (0.50, 0.10),
            ];
            let tail = [(0.24, 0.60), (0.30, 0.74), (0.18, 0.92)];
            let pairs = way.windows(2).step_by(1).chain(tail.windows(2));
            for w in pairs {
                cmds.push(UiDrawCmd::StrokeLine {
                    x0: x0 + size * w[0].0,
                    y0: y0 + size * w[0].1,
                    x1: x0 + size * w[1].0,
                    y1: y0 + size * w[1].1,
                    width: stroke,
                    color: accent,
                });
            }
        }
        IconKind::InkToShape => {
            for w in [
                (0.06, 0.50),
                (0.14, 0.24),
                (0.26, 0.40),
                (0.20, 0.62),
                (0.40, 0.52),
            ]
            .windows(2)
            {
                cmds.push(UiDrawCmd::StrokeLine {
                    x0: x0 + size * w[0].0,
                    y0: y0 + size * w[0].1,
                    x1: x0 + size * w[1].0,
                    y1: y0 + size * w[1].1,
                    width: stroke,
                    color,
                });
            }
            cmds.push(UiDrawCmd::StrokeRect {
                x: x0 + size * 0.50,
                y: y0 + size * 0.40,
                w: size * 0.44,
                h: size * 0.44,
                width: stroke,
                color: accent,
            });
        }
        IconKind::Save => {
            cmds.push(UiDrawCmd::StrokeRoundedRect {
                x: x0 + 1.0,
                y: y0 + 1.0,
                w: size - 2.0,
                h: size - 2.0,
                radius: 2.0,
                width: stroke,
                color,
            });
            cmds.push(UiDrawCmd::FillRect {
                x: x0 + size * 0.25,
                y: y0 + 1.5,
                w: size * 0.48,
                h: size * 0.30,
                color,
            });
            cmds.push(UiDrawCmd::StrokeRect {
                x: x0 + size * 0.22,
                y: y0 + size * 0.56,
                w: size * 0.56,
                h: size * 0.34,
                width: stroke * 0.85,
                color,
            });
        }
        IconKind::Undo => {
            cmds.push(UiDrawCmd::StrokeLine {
                x0: x0 + size * 0.22,
                y0: cy - size * 0.12,
                x1: x0 + size * 0.72,
                y1: cy - size * 0.12,
                width: stroke,
                color,
            });
            cmds.push(UiDrawCmd::StrokeLine {
                x0: x0 + size * 0.72,
                y0: cy - size * 0.12,
                x1: x0 + size * 0.78,
                y1: cy + size * 0.24,
                width: stroke,
                color,
            });
            cmds.push(UiDrawCmd::StrokeLine {
                x0: x0 + size * 0.78,
                y0: cy + size * 0.24,
                x1: x0 + size * 0.44,
                y1: cy + size * 0.24,
                width: stroke,
                color,
            });
            cmds.push(UiDrawCmd::FillPolygon {
                points: vec![
                    (x0 + size * 0.10, cy - size * 0.12),
                    (x0 + size * 0.38, cy - size * 0.36),
                    (x0 + size * 0.38, cy + size * 0.12),
                ],
                color,
            });
        }
        IconKind::Redo => {
            cmds.push(UiDrawCmd::StrokeLine {
                x0: x0 + size * 0.78,
                y0: cy - size * 0.12,
                x1: x0 + size * 0.28,
                y1: cy - size * 0.12,
                width: stroke,
                color,
            });
            cmds.push(UiDrawCmd::StrokeLine {
                x0: x0 + size * 0.28,
                y0: cy - size * 0.12,
                x1: x0 + size * 0.22,
                y1: cy + size * 0.24,
                width: stroke,
                color,
            });
            cmds.push(UiDrawCmd::StrokeLine {
                x0: x0 + size * 0.22,
                y0: cy + size * 0.24,
                x1: x0 + size * 0.56,
                y1: cy + size * 0.24,
                width: stroke,
                color,
            });
            cmds.push(UiDrawCmd::FillPolygon {
                points: vec![
                    (x0 + size * 0.90, cy - size * 0.12),
                    (x0 + size * 0.62, cy - size * 0.36),
                    (x0 + size * 0.62, cy + size * 0.12),
                ],
                color,
            });
        }
        IconKind::Pdf => {
            cmds.push(UiDrawCmd::StrokeRoundedRect {
                x: x0 + size * 0.14,
                y: y0 + 1.0,
                w: size * 0.72,
                h: size - 2.0,
                radius: 2.0,
                width: stroke,
                color,
            });
            cmds.push(UiDrawCmd::FillRect {
                x: x0 + size * 0.20,
                y: cy - size * 0.08,
                w: size * 0.60,
                h: size * 0.34,
                color: Color::rgb(0xD1, 0x34, 0x38),
            });
        }
        IconKind::Paste => {
            // Clipboard backing + crisp white paper sheet
            cmds.push(UiDrawCmd::FillRoundedRect {
                x: x0 + size * 0.10,
                y: y0 + size * 0.14,
                w: size * 0.62,
                h: size * 0.78,
                radius: 2.5,
                color: Color::rgb(0xC2, 0x8A, 0x42),
            });
            cmds.push(UiDrawCmd::FillRoundedRect {
                x: x0 + size * 0.26,
                y: y0 + size * 0.05,
                w: size * 0.30,
                h: size * 0.16,
                radius: 1.5,
                color: Color::rgb(0x79, 0x77, 0x75),
            });
            cmds.push(UiDrawCmd::FillRoundedRect {
                x: x0 + size * 0.36,
                y: y0 + size * 0.32,
                w: size * 0.54,
                h: size * 0.62,
                radius: 2.0,
                color: Color::WHITE,
            });
            cmds.push(UiDrawCmd::StrokeRoundedRect {
                x: x0 + size * 0.36,
                y: y0 + size * 0.32,
                w: size * 0.54,
                h: size * 0.62,
                radius: 2.0,
                width: 1.2,
                color: accent,
            });
            for k in 0..3 {
                let ly = y0 + size * (0.48 + (k as f32) * 0.14);
                cmds.push(UiDrawCmd::StrokeLine {
                    x0: x0 + size * 0.45,
                    y0: ly,
                    x1: x0 + size * 0.81,
                    y1: ly,
                    width: 1.1,
                    color,
                });
            }
        }
        IconKind::Cut => {
            cmds.push(UiDrawCmd::StrokeLine {
                x0: x0 + size * 0.20,
                y0: y0 + size * 0.75,
                x1: x0 + size * 0.82,
                y1: y0 + size * 0.18,
                width: stroke,
                color,
            });
            cmds.push(UiDrawCmd::StrokeLine {
                x0: x0 + size * 0.20,
                y0: y0 + size * 0.22,
                x1: x0 + size * 0.82,
                y1: y0 + size * 0.78,
                width: stroke,
                color,
            });
            cmds.push(UiDrawCmd::StrokeRoundedRect {
                x: x0 + size * 0.08,
                y: y0 + size * 0.10,
                w: size * 0.24,
                h: size * 0.24,
                radius: size * 0.12,
                width: stroke,
                color: accent,
            });
            cmds.push(UiDrawCmd::StrokeRoundedRect {
                x: x0 + size * 0.08,
                y: y0 + size * 0.66,
                w: size * 0.24,
                h: size * 0.24,
                radius: size * 0.12,
                width: stroke,
                color: accent,
            });
        }
        IconKind::Copy => {
            cmds.push(UiDrawCmd::StrokeRoundedRect {
                x: x0 + size * 0.12,
                y: y0 + size * 0.08,
                w: size * 0.54,
                h: size * 0.66,
                radius: 1.5,
                width: stroke,
                color,
            });
            cmds.push(UiDrawCmd::FillRoundedRect {
                x: x0 + size * 0.34,
                y: y0 + size * 0.26,
                w: size * 0.54,
                h: size * 0.66,
                radius: 1.5,
                color: Color::WHITE,
            });
            cmds.push(UiDrawCmd::StrokeRoundedRect {
                x: x0 + size * 0.34,
                y: y0 + size * 0.26,
                w: size * 0.54,
                h: size * 0.66,
                radius: 1.5,
                width: stroke,
                color: accent,
            });
        }
        IconKind::AlignLeft
        | IconKind::AlignCenter
        | IconKind::AlignRight
        | IconKind::AlignJustify => {
            let widths = [0.84_f32, 0.56, 0.84, 0.62];
            for (idx, &wf) in widths.iter().enumerate() {
                let ly = y0 + size * (0.18 + (idx as f32) * 0.21);
                let lw = if icon == IconKind::AlignJustify {
                    size * 0.84
                } else {
                    size * wf
                };
                let lx = match icon {
                    IconKind::AlignCenter => cx - lw * 0.5,
                    IconKind::AlignRight => x0 + size * 0.92 - lw,
                    _ => x0 + size * 0.08,
                };
                cmds.push(UiDrawCmd::StrokeLine {
                    x0: lx,
                    y0: ly,
                    x1: lx + lw,
                    y1: ly,
                    width: stroke,
                    color,
                });
            }
        }
        IconKind::Bullets | IconKind::Numbering | IconKind::OutlineList => {
            for idx in 0..3 {
                let ly = y0 + size * (0.22 + (idx as f32) * 0.28);
                let indent = if icon == IconKind::OutlineList {
                    (idx as f32) * size * 0.12
                } else {
                    0.0
                };
                cmds.push(UiDrawCmd::FillRoundedRect {
                    x: x0 + size * 0.08 + indent,
                    y: ly - 1.5,
                    w: 3.0,
                    h: 3.0,
                    radius: if icon == IconKind::Bullets { 1.5 } else { 0.5 },
                    color: accent,
                });
                cmds.push(UiDrawCmd::StrokeLine {
                    x0: x0 + size * 0.30 + indent,
                    y0: ly,
                    x1: x0 + size * 0.92,
                    y1: ly,
                    width: stroke,
                    color,
                });
            }
        }
        IconKind::IndentDec | IconKind::IndentInc => {
            for idx in 0..3 {
                let ly = y0 + size * (0.22 + (idx as f32) * 0.28);
                cmds.push(UiDrawCmd::StrokeLine {
                    x0: x0 + size * 0.38,
                    y0: ly,
                    x1: x0 + size * 0.92,
                    y1: ly,
                    width: stroke,
                    color,
                });
            }
            let pts = if icon == IconKind::IndentInc {
                vec![
                    (x0 + size * 0.08, cy - size * 0.22),
                    (x0 + size * 0.30, cy),
                    (x0 + size * 0.08, cy + size * 0.22),
                ]
            } else {
                vec![
                    (x0 + size * 0.30, cy - size * 0.22),
                    (x0 + size * 0.08, cy),
                    (x0 + size * 0.30, cy + size * 0.22),
                ]
            };
            cmds.push(UiDrawCmd::FillPolygon {
                points: pts,
                color: accent,
            });
        }
        IconKind::LineSpacing => {
            cmds.push(UiDrawCmd::StrokeLine {
                x0: x0 + size * 0.22,
                y0: y0 + size * 0.16,
                x1: x0 + size * 0.22,
                y1: y0 + size * 0.84,
                width: stroke,
                color: accent,
            });
            for idx in 0..3 {
                let ly = y0 + size * (0.22 + (idx as f32) * 0.28);
                cmds.push(UiDrawCmd::StrokeLine {
                    x0: x0 + size * 0.44,
                    y0: ly,
                    x1: x0 + size * 0.92,
                    y1: ly,
                    width: stroke,
                    color,
                });
            }
        }
        IconKind::Table => {
            cmds.push(UiDrawCmd::FillRect {
                x: x0 + 1.0,
                y: y0 + size * 0.10,
                w: size - 2.0,
                h: size * 0.24,
                color: accent,
            });
            cmds.push(UiDrawCmd::StrokeRect {
                x: x0 + 1.0,
                y: y0 + size * 0.10,
                w: size - 2.0,
                h: size * 0.80,
                width: stroke,
                color,
            });
            for k in 1..3 {
                let gx = x0 + 1.0 + (size - 2.0) * (k as f32) / 3.0;
                cmds.push(UiDrawCmd::StrokeLine {
                    x0: gx,
                    y0: y0 + size * 0.10,
                    x1: gx,
                    y1: y0 + size * 0.90,
                    width: 1.0,
                    color,
                });
                let gy = y0 + size * 0.10 + (size * 0.80) * (k as f32) / 3.0;
                cmds.push(UiDrawCmd::StrokeLine {
                    x0: x0 + 1.0,
                    y0: gy,
                    x1: x0 + size - 1.0,
                    y1: gy,
                    width: 1.0,
                    color,
                });
            }
        }
        IconKind::Image => {
            cmds.push(UiDrawCmd::StrokeRoundedRect {
                x: x0 + 1.0,
                y: y0 + size * 0.12,
                w: size - 2.0,
                h: size * 0.76,
                radius: 2.0,
                width: stroke,
                color,
            });
            cmds.push(UiDrawCmd::FillPolygon {
                points: vec![
                    (x0 + size * 0.12, y0 + size * 0.80),
                    (x0 + size * 0.40, y0 + size * 0.42),
                    (x0 + size * 0.62, y0 + size * 0.66),
                    (x0 + size * 0.76, y0 + size * 0.50),
                    (x0 + size * 0.88, y0 + size * 0.80),
                ],
                color: accent,
            });
        }
        IconKind::TextBox => {
            cmds.push(UiDrawCmd::StrokeRoundedRect {
                x: x0 + 1.0,
                y: y0 + size * 0.14,
                w: size - 2.0,
                h: size * 0.72,
                radius: 2.0,
                width: stroke,
                color: accent,
            });
            for k in 0..3 {
                let ly = y0 + size * (0.34 + (k as f32) * 0.16);
                cmds.push(UiDrawCmd::StrokeLine {
                    x0: x0 + size * 0.22,
                    y0: ly,
                    x1: x0 + size * 0.78,
                    y1: ly,
                    width: 1.2,
                    color,
                });
            }
        }
        IconKind::PageBreak => {
            cmds.push(UiDrawCmd::StrokeRect {
                x: x0 + size * 0.16,
                y: y0 + size * 0.06,
                w: size * 0.68,
                h: size * 0.34,
                width: stroke,
                color,
            });
            cmds.push(UiDrawCmd::StrokeLine {
                x0: x0 + size * 0.08,
                y0: cy,
                x1: x0 + size * 0.92,
                y1: cy,
                width: stroke,
                color: accent,
            });
            cmds.push(UiDrawCmd::StrokeRect {
                x: x0 + size * 0.16,
                y: y0 + size * 0.60,
                w: size * 0.68,
                h: size * 0.34,
                width: stroke,
                color,
            });
        }
        IconKind::Diagram => {
            let mut boxed = |x: f32, y: f32, tint: Color| {
                cmds.push(UiDrawCmd::FillRect {
                    x: x0 + size * x,
                    y: y0 + size * y,
                    w: size * 0.30,
                    h: size * 0.24,
                    color: tint,
                });
            };
            boxed(0.35, 0.10, color);
            boxed(0.08, 0.64, accent);
            boxed(0.62, 0.64, accent);
            for (a, b) in [
                ((0.50, 0.34), (0.50, 0.49)),
                ((0.23, 0.49), (0.77, 0.49)),
                ((0.23, 0.49), (0.23, 0.64)),
                ((0.77, 0.49), (0.77, 0.64)),
            ] {
                cmds.push(UiDrawCmd::StrokeLine {
                    x0: x0 + size * a.0,
                    y0: y0 + size * a.1,
                    x1: x0 + size * b.0,
                    y1: y0 + size * b.1,
                    width: stroke,
                    color,
                });
            }
        }
        IconKind::Chart => {
            for (n, (high, tint)) in [(0.42, accent), (0.74, color), (0.58, accent)]
                .into_iter()
                .enumerate()
            {
                cmds.push(UiDrawCmd::FillRect {
                    x: x0 + size * (0.18 + 0.24 * n as f32),
                    y: y0 + size * (0.88 - high),
                    w: size * 0.17,
                    h: size * high,
                    color: tint,
                });
            }
            cmds.push(UiDrawCmd::StrokeLine {
                x0: x0 + size * 0.08,
                y0: y0 + size * 0.90,
                x1: x0 + size * 0.94,
                y1: y0 + size * 0.90,
                width: stroke,
                color,
            });
        }
        IconKind::Equation => {
            // Pi symbol
            cmds.push(UiDrawCmd::StrokeLine {
                x0: x0 + size * 0.14,
                y0: y0 + size * 0.24,
                x1: x0 + size * 0.86,
                y1: y0 + size * 0.24,
                width: stroke * 1.2,
                color: accent,
            });
            cmds.push(UiDrawCmd::StrokeLine {
                x0: x0 + size * 0.34,
                y0: y0 + size * 0.24,
                x1: x0 + size * 0.30,
                y1: y0 + size * 0.82,
                width: stroke * 1.2,
                color,
            });
            cmds.push(UiDrawCmd::StrokeLine {
                x0: x0 + size * 0.68,
                y0: y0 + size * 0.24,
                x1: x0 + size * 0.68,
                y1: y0 + size * 0.82,
                width: stroke * 1.2,
                color,
            });
        }
        IconKind::Footnote | IconKind::HeaderFooter => {
            cmds.push(UiDrawCmd::StrokeRoundedRect {
                x: x0 + size * 0.16,
                y: y0 + 1.0,
                w: size * 0.68,
                h: size - 2.0,
                radius: 2.0,
                width: stroke,
                color,
            });
            cmds.push(UiDrawCmd::FillRect {
                x: x0 + size * 0.24,
                y: if icon == IconKind::HeaderFooter {
                    y0 + size * 0.14
                } else {
                    y0 + size * 0.68
                },
                w: size * 0.52,
                h: size * 0.18,
                color: accent,
            });
        }
        IconKind::Search => {
            cmds.push(UiDrawCmd::StrokeRoundedRect {
                x: x0 + size * 0.12,
                y: y0 + size * 0.12,
                w: size * 0.52,
                h: size * 0.52,
                radius: size * 0.26,
                width: stroke,
                color: accent,
            });
            cmds.push(UiDrawCmd::StrokeLine {
                x0: x0 + size * 0.56,
                y0: y0 + size * 0.56,
                x1: x0 + size * 0.88,
                y1: y0 + size * 0.88,
                width: stroke * 1.2,
                color,
            });
        }
        IconKind::Replace => {
            cmds.push(UiDrawCmd::StrokeLine {
                x0: x0 + size * 0.14,
                y0: y0 + size * 0.34,
                x1: x0 + size * 0.78,
                y1: y0 + size * 0.34,
                width: stroke,
                color: accent,
            });
            cmds.push(UiDrawCmd::FillPolygon {
                points: vec![
                    (x0 + size * 0.90, y0 + size * 0.34),
                    (x0 + size * 0.66, y0 + size * 0.16),
                    (x0 + size * 0.66, y0 + size * 0.52),
                ],
                color: accent,
            });
            cmds.push(UiDrawCmd::StrokeLine {
                x0: x0 + size * 0.86,
                y0: y0 + size * 0.70,
                x1: x0 + size * 0.22,
                y1: y0 + size * 0.70,
                width: stroke,
                color,
            });
            cmds.push(UiDrawCmd::FillPolygon {
                points: vec![
                    (x0 + size * 0.10, y0 + size * 0.70),
                    (x0 + size * 0.34, y0 + size * 0.52),
                    (x0 + size * 0.34, y0 + size * 0.88),
                ],
                color,
            });
        }
        IconKind::Spellcheck => {
            cmds.push(UiDrawCmd::StrokeLine {
                x0: x0 + size * 0.16,
                y0: cy + size * 0.08,
                x1: x0 + size * 0.38,
                y1: y0 + size * 0.80,
                width: stroke * 1.3,
                color: Color::rgb(0x10, 0x7C, 0x10),
            });
            cmds.push(UiDrawCmd::StrokeLine {
                x0: x0 + size * 0.38,
                y0: y0 + size * 0.80,
                x1: x0 + size * 0.84,
                y1: y0 + size * 0.22,
                width: stroke * 1.3,
                color: Color::rgb(0x10, 0x7C, 0x10),
            });
        }
        IconKind::Comment => {
            cmds.push(UiDrawCmd::StrokeRoundedRect {
                x: x0 + size * 0.10,
                y: y0 + size * 0.14,
                w: size * 0.80,
                h: size * 0.56,
                radius: 3.0,
                width: stroke,
                color: accent,
            });
            cmds.push(UiDrawCmd::FillPolygon {
                points: vec![
                    (x0 + size * 0.26, y0 + size * 0.68),
                    (x0 + size * 0.26, y0 + size * 0.90),
                    (x0 + size * 0.50, y0 + size * 0.68),
                ],
                color: accent,
            });
        }
        IconKind::TrackChanges => {
            cmds.push(UiDrawCmd::StrokeRoundedRect {
                x: x0 + size * 0.14,
                y: y0 + 1.0,
                w: size * 0.72,
                h: size - 2.0,
                radius: 2.0,
                width: stroke,
                color,
            });
            cmds.push(UiDrawCmd::StrokeLine {
                x0: x0 + size * 0.28,
                y0: y0 + size * 0.36,
                x1: x0 + size * 0.72,
                y1: y0 + size * 0.36,
                width: 1.5,
                color: Color::rgb(0xC5, 0x0F, 0x1F),
            });
            cmds.push(UiDrawCmd::StrokeLine {
                x0: x0 + size * 0.28,
                y0: y0 + size * 0.62,
                x1: x0 + size * 0.72,
                y1: y0 + size * 0.62,
                width: 1.5,
                color: accent,
            });
        }
        IconKind::Envelope => {
            let (x, y, w, bottom) = (x0 + 1.0, y0 + size * 0.2, size - 2.0, size * 0.62);
            cmds.push(UiDrawCmd::StrokeRoundedRect {
                x,
                y,
                w,
                h: bottom,
                radius: 1.5,
                width: stroke,
                color,
            });
            for side in [x + 1.0, x + w - 1.0] {
                cmds.push(UiDrawCmd::StrokeLine {
                    x0: side,
                    y0: y + 1.0,
                    x1: cx,
                    y1: y + bottom * 0.58,
                    width: stroke,
                    color: accent,
                });
            }
        }
        IconKind::Labels => {
            for n in 0..4_u8 {
                let (column, row) = (f32::from(n % 2), f32::from(n / 2));
                cmds.push(UiDrawCmd::StrokeRoundedRect {
                    x: x0 + 1.0 + column * size * 0.5,
                    y: y0 + size * 0.14 + row * size * 0.4,
                    w: size * 0.42,
                    h: size * 0.32,
                    radius: 1.5,
                    width: stroke,
                    color: if n == 0 { accent } else { color },
                });
            }
        }
        IconKind::People => {
            for (dx, scale, ink) in [(size * 0.2, 0.8, accent), (-size * 0.12, 1.0, color)] {
                let head = size * 0.28 * scale;
                cmds.push(UiDrawCmd::FillRoundedRect {
                    x: cx + dx - head * 0.5,
                    y: cy - size * 0.36 * scale,
                    w: head,
                    h: head,
                    radius: head * 0.5,
                    color: ink,
                });
                let body = size * 0.52 * scale;
                cmds.push(UiDrawCmd::FillRoundedRect {
                    x: cx + dx - body * 0.5,
                    y: cy + size * 0.02,
                    w: body,
                    h: size * 0.36 * scale,
                    radius: size * 0.14,
                    color: ink,
                });
            }
        }
        IconKind::Accept => {
            cmds.push(UiDrawCmd::StrokeLine {
                x0: x0 + size * 0.16,
                y0: cy,
                x1: x0 + size * 0.42,
                y1: y0 + size * 0.78,
                width: stroke * 1.4,
                color: Color::rgb(0x10, 0x7C, 0x10),
            });
            cmds.push(UiDrawCmd::StrokeLine {
                x0: x0 + size * 0.42,
                y0: y0 + size * 0.78,
                x1: x0 + size * 0.86,
                y1: y0 + size * 0.22,
                width: stroke * 1.4,
                color: Color::rgb(0x10, 0x7C, 0x10),
            });
        }
        IconKind::Reject => {
            cmds.push(UiDrawCmd::StrokeLine {
                x0: x0 + size * 0.22,
                y0: y0 + size * 0.22,
                x1: x0 + size * 0.78,
                y1: y0 + size * 0.78,
                width: stroke * 1.4,
                color: Color::rgb(0xC5, 0x0F, 0x1F),
            });
            cmds.push(UiDrawCmd::StrokeLine {
                x0: x0 + size * 0.78,
                y0: y0 + size * 0.22,
                x1: x0 + size * 0.22,
                y1: y0 + size * 0.78,
                width: stroke * 1.4,
                color: Color::rgb(0xC5, 0x0F, 0x1F),
            });
        }
        IconKind::Margins | IconKind::Orientation | IconKind::Watermark => {
            let (rw, rh) = if icon == IconKind::Orientation {
                (size * 0.84, size * 0.62)
            } else {
                (size * 0.68, size * 0.84)
            };
            let rx = cx - rw * 0.5;
            let ry = cy - rh * 0.5;
            cmds.push(UiDrawCmd::StrokeRoundedRect {
                x: rx,
                y: ry,
                w: rw,
                h: rh,
                radius: 2.0,
                width: stroke,
                color,
            });
            if icon == IconKind::Margins {
                cmds.push(UiDrawCmd::StrokeLine {
                    x0: rx + rw * 0.24,
                    y0: ry,
                    x1: rx + rw * 0.24,
                    y1: ry + rh,
                    width: 1.0,
                    color: accent,
                });
                cmds.push(UiDrawCmd::StrokeLine {
                    x0: rx,
                    y0: ry + rh * 0.24,
                    x1: rx + rw,
                    y1: ry + rh * 0.24,
                    width: 1.0,
                    color: accent,
                });
            } else if icon == IconKind::Watermark {
                cmds.push(UiDrawCmd::StrokeLine {
                    x0: rx + rw * 0.2,
                    y0: ry + rh * 0.75,
                    x1: rx + rw * 0.8,
                    y1: ry + rh * 0.25,
                    width: stroke * 1.2,
                    color: accent,
                });
            }
        }
        IconKind::Columns => {
            cmds.push(UiDrawCmd::StrokeRoundedRect {
                x: x0 + size * 0.10,
                y: y0 + size * 0.10,
                w: size * 0.80,
                h: size * 0.80,
                radius: 2.0,
                width: stroke,
                color,
            });
            cmds.push(UiDrawCmd::StrokeLine {
                x0: cx,
                y0: y0 + size * 0.18,
                x1: cx,
                y1: y0 + size * 0.82,
                width: stroke,
                color: accent,
            });
        }
        IconKind::Navigation => {
            cmds.push(UiDrawCmd::StrokeRoundedRect {
                x: x0 + 1.0,
                y: y0 + size * 0.12,
                w: size - 2.0,
                h: size * 0.76,
                radius: 2.0,
                width: stroke,
                color,
            });
            cmds.push(UiDrawCmd::FillRect {
                x: x0 + 1.5,
                y: y0 + size * 0.14,
                w: size * 0.30,
                h: size * 0.72,
                color: accent,
            });
        }
        IconKind::Theme => {
            cmds.push(UiDrawCmd::StrokeRoundedRect {
                x: x0 + size * 0.14,
                y: y0 + size * 0.14,
                w: size * 0.72,
                h: size * 0.72,
                radius: size * 0.36,
                width: stroke,
                color,
            });
            cmds.push(UiDrawCmd::FillRect {
                x: cx,
                y: y0 + size * 0.16,
                w: size * 0.34,
                h: size * 0.68,
                color,
            });
        }
        IconKind::ChevronDown => {
            cmds.push(UiDrawCmd::FillPolygon {
                points: vec![
                    (cx - size * 0.32, cy - size * 0.16),
                    (cx + size * 0.32, cy - size * 0.16),
                    (cx, cy + size * 0.24),
                ],
                color,
            });
        }
        IconKind::BackArrow => {
            cmds.push(UiDrawCmd::StrokeRoundedRect {
                x: x0 + 1.0,
                y: y0 + 1.0,
                w: size - 2.0,
                h: size - 2.0,
                radius: (size - 2.0) * 0.5,
                width: stroke,
                color,
            });
            cmds.push(UiDrawCmd::StrokeLine {
                x0: x0 + size * 0.30,
                y0: cy,
                x1: x0 + size * 0.72,
                y1: cy,
                width: stroke,
                color,
            });
            cmds.push(UiDrawCmd::FillPolygon {
                points: vec![
                    (x0 + size * 0.24, cy),
                    (x0 + size * 0.48, cy - size * 0.22),
                    (x0 + size * 0.48, cy + size * 0.22),
                ],
                color,
            });
        }
        IconKind::NewDoc => {
            cmds.push(UiDrawCmd::StrokeRoundedRect {
                x: x0 + size * 0.16,
                y: y0 + size * 0.08,
                w: size * 0.68,
                h: size * 0.84,
                radius: 2.0,
                width: stroke,
                color,
            });
            cmds.push(UiDrawCmd::StrokeLine {
                x0: cx - size * 0.18,
                y0: cy,
                x1: cx + size * 0.18,
                y1: cy,
                width: stroke,
                color: accent,
            });
            cmds.push(UiDrawCmd::StrokeLine {
                x0: cx,
                y0: cy - size * 0.18,
                x1: cx,
                y1: cy + size * 0.18,
                width: stroke,
                color: accent,
            });
        }
        IconKind::Close => {
            for (top, bottom) in [(0.2, 0.8), (0.8, 0.2)] {
                cmds.push(UiDrawCmd::StrokeLine {
                    x0: x0 + size * 0.2,
                    y0: y0 + size * top,
                    x1: x0 + size * 0.8,
                    y1: y0 + size * bottom,
                    width: stroke * 1.2,
                    color,
                });
            }
        }
        IconKind::Print => {
            let mut frame = |x: f32, y: f32, w: f32, h: f32| {
                cmds.push(UiDrawCmd::StrokeRect {
                    x: x0 + size * x,
                    y: y0 + size * y,
                    w: size * w,
                    h: size * h,
                    width: stroke,
                    color,
                });
            };
            frame(0.24, 0.06, 0.52, 0.28);
            frame(0.06, 0.34, 0.88, 0.36);
            frame(0.24, 0.58, 0.52, 0.34);
        }
        IconKind::OpenFolder => {
            cmds.push(UiDrawCmd::StrokeRoundedRect {
                x: x0 + size * 0.08,
                y: y0 + size * 0.24,
                w: size * 0.84,
                h: size * 0.60,
                radius: 2.0,
                width: stroke,
                color,
            });
            cmds.push(UiDrawCmd::FillRect {
                x: x0 + size * 0.10,
                y: y0 + size * 0.14,
                w: size * 0.34,
                h: size * 0.14,
                color: accent,
            });
        }
    }
}

fn line(cmds: &mut Vec<UiDrawCmd>, from: (f32, f32), to: (f32, f32), width: f32, color: Color) {
    cmds.push(UiDrawCmd::StrokeLine {
        x0: from.0,
        y0: from.1,
        x1: to.0,
        y1: to.1,
        width,
        color,
    });
}
