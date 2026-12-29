use kata_model::{MathExpr, MathNode, ResolvedRunProps};
use kata_primitives::{Color, HalfPt, Twip};
use serde::{Deserialize, Serialize};

use crate::display::{DrawCommand, PositionedGlyph};
use crate::fonts::{FontDatabase, FontId};

/// Baseline-aligned 2D layout box produced by the OMML Math layouter (`TC-OBJ-005`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaidOutMathBox {
    pub width: Twip,
    pub ascent: Twip,
    pub descent: Twip,
    /// Drawing commands relative to `(origin_x = 0, baseline_y = 0)`.
    pub commands: Vec<DrawCommand>,
}

impl LaidOutMathBox {
    pub fn total_height(&self) -> Twip {
        self.ascent + self.descent
    }
}

/// Structured 2D Office Math (`<m:oMath>`) layouter supporting fractions, radicals,
/// superscripts/subscripts, n-ary integrals/sums with limits, matrices, and delimiters.
pub struct MathLayouter;

impl MathLayouter {
    pub fn layout(
        expr: &MathExpr,
        fonts: &FontDatabase,
        font_id: FontId,
        props: &ResolvedRunProps,
    ) -> LaidOutMathBox {
        layout_expr(expr, fonts, font_id, props.size, props.color)
    }
}

fn layout_expr(
    expr: &MathExpr,
    fonts: &FontDatabase,
    font_id: FontId,
    size: HalfPt,
    color: Color,
) -> LaidOutMathBox {
    let mut cursor_x = Twip::ZERO;
    let mut max_ascent = Twip((size.to_twip().0 * 80 / 100).max(80));
    let mut max_descent = Twip((size.to_twip().0 * 25 / 100).max(40));
    let mut commands = Vec::new();

    for node in &expr.nodes {
        let child = layout_node(node, fonts, font_id, size, color);
        translate_commands(&child.commands, cursor_x, Twip::ZERO, &mut commands);
        cursor_x += child.width + Twip(20);
        max_ascent = max_ascent.max(child.ascent);
        max_descent = max_descent.max(child.descent);
    }

    if !expr.nodes.is_empty() {
        cursor_x = (cursor_x - Twip(20)).max_zero();
    }

    LaidOutMathBox {
        width: cursor_x.max(Twip(40)),
        ascent: max_ascent,
        descent: max_descent,
        commands,
    }
}

fn layout_node(
    node: &MathNode,
    fonts: &FontDatabase,
    font_id: FontId,
    size: HalfPt,
    color: Color,
) -> LaidOutMathBox {
    let em = size.to_twip().0.max(80);
    let small_size = HalfPt(((u32::from(size.0) * 72) / 100).max(6) as u16);
    let rule_thick = Twip((em / 18).max(10));

    match node {
        MathNode::Run(text) => layout_text_box(text, fonts, font_id, size, color),
        MathNode::Frac { num, den } => {
            let num_box = layout_expr(num, fonts, font_id, small_size, color);
            let den_box = layout_expr(den, fonts, font_id, small_size, color);
            let pad_x = Twip(36);
            let inner_w = num_box.width.max(den_box.width);
            let total_w = inner_w + pad_x + pad_x;
            let bar_y = Twip(-em * 28 / 100);
            let gap = Twip(32);

            let num_baseline = bar_y - gap - num_box.descent;
            let den_baseline = bar_y + gap + den_box.ascent;
            let num_x = pad_x + Twip((inner_w.0 - num_box.width.0) / 2);
            let den_x = pad_x + Twip((inner_w.0 - den_box.width.0) / 2);

            let mut commands = Vec::new();
            translate_commands(&num_box.commands, num_x, num_baseline, &mut commands);
            commands.push(DrawCommand::StrokeLine {
                x0: Twip(12),
                y0: bar_y,
                x1: total_w - Twip(12),
                y1: bar_y,
                width: rule_thick,
                color,
                dashed: false,
                dotted: false,
            });
            translate_commands(&den_box.commands, den_x, den_baseline, &mut commands);

            let ascent = (-num_baseline + num_box.ascent).max(Twip(em));
            let descent = (den_baseline + den_box.descent).max(Twip(em / 3));
            LaidOutMathBox {
                width: total_w,
                ascent,
                descent,
                commands,
            }
        }
        MathNode::Radical { degree, body } => {
            let body_box = layout_expr(body, fonts, font_id, size, color);
            let check_w = Twip((em * 55 / 100).max(80));
            let top_pad = Twip(36);
            let overbar_y = -(body_box.ascent + top_pad);
            let bottom_y = body_box.descent;
            let deg_offset = if let Some(deg) = degree {
                let dbox = layout_expr(deg, fonts, font_id, small_size, color);
                dbox.width.max(Twip(40))
            } else {
                Twip::ZERO
            };

            let mut commands = Vec::new();
            if let Some(deg) = degree {
                let dbox = layout_expr(deg, fonts, font_id, small_size, color);
                translate_commands(
                    &dbox.commands,
                    Twip::ZERO,
                    overbar_y + Twip(60),
                    &mut commands,
                );
            }
            let x_check0 = deg_offset;
            let x_check1 = x_check0 + Twip(check_w.0 / 3);
            let x_check2 = x_check0 + check_w;
            let total_w = x_check2 + body_box.width + Twip(24);
            // Radical check mark + vinculum bar
            commands.push(DrawCommand::StrokeLine {
                x0: x_check0,
                y0: Twip(-em * 20 / 100),
                x1: x_check1,
                y1: bottom_y,
                width: rule_thick,
                color,
                dashed: false,
                dotted: false,
            });
            commands.push(DrawCommand::StrokeLine {
                x0: x_check1,
                y0: bottom_y,
                x1: x_check2,
                y1: overbar_y,
                width: rule_thick,
                color,
                dashed: false,
                dotted: false,
            });
            commands.push(DrawCommand::StrokeLine {
                x0: x_check2,
                y0: overbar_y,
                x1: total_w,
                y1: overbar_y,
                width: rule_thick,
                color,
                dashed: false,
                dotted: false,
            });
            translate_commands(
                &body_box.commands,
                x_check2 + Twip(12),
                Twip::ZERO,
                &mut commands,
            );

            LaidOutMathBox {
                width: total_w,
                ascent: body_box.ascent + top_pad + Twip(16),
                descent: body_box.descent,
                commands,
            }
        }
        MathNode::Script { base, sub, sup } => {
            let base_box = layout_node(base, fonts, font_id, size, color);
            let sub_box = sub
                .as_ref()
                .map(|s| layout_expr(s, fonts, font_id, small_size, color));
            let sup_box = sup
                .as_ref()
                .map(|s| layout_expr(s, fonts, font_id, small_size, color));

            let mut commands = base_box.commands.clone();
            let mut script_w = Twip::ZERO;
            let mut ascent = base_box.ascent;
            let mut descent = base_box.descent;

            let script_x = base_box.width + Twip(12);
            if let Some(sb) = &sub_box {
                let sub_y = Twip(em * 32 / 100);
                translate_commands(&sb.commands, script_x, sub_y, &mut commands);
                script_w = script_w.max(sb.width);
                descent = descent.max(sub_y + sb.descent);
            }
            if let Some(sp) = &sup_box {
                let sup_y = Twip(-em * 45 / 100);
                translate_commands(&sp.commands, script_x, sup_y, &mut commands);
                script_w = script_w.max(sp.width);
                ascent = ascent.max(-sup_y + sp.ascent);
            }

            LaidOutMathBox {
                width: script_x + script_w,
                ascent,
                descent,
                commands,
            }
        }
        MathNode::Nary {
            op,
            lower,
            upper,
            body,
        } => {
            let big_size = HalfPt(((u32::from(size.0) * 145) / 100).min(200) as u16);
            let op_box = layout_text_box(op, fonts, font_id, big_size, color);
            let low_box = lower
                .as_ref()
                .map(|l| layout_expr(l, fonts, font_id, small_size, color));
            let up_box = upper
                .as_ref()
                .map(|u| layout_expr(u, fonts, font_id, small_size, color));
            let body_box = layout_expr(body, fonts, font_id, size, color);

            let op_col_w = op_box
                .width
                .max(low_box.as_ref().map_or(Twip::ZERO, |b| b.width))
                .max(up_box.as_ref().map_or(Twip::ZERO, |b| b.width));

            let mut commands = Vec::new();
            let op_x = Twip((op_col_w.0 - op_box.width.0) / 2);
            translate_commands(&op_box.commands, op_x, Twip(em * 12 / 100), &mut commands);

            let mut ascent = op_box.ascent.max(body_box.ascent);
            let mut descent = op_box.descent.max(body_box.descent);

            if let Some(ub) = &up_box {
                let up_y = -(op_box.ascent + ub.descent + Twip(20));
                let ux = Twip((op_col_w.0 - ub.width.0) / 2);
                translate_commands(&ub.commands, ux, up_y, &mut commands);
                ascent = ascent.max(-up_y + ub.ascent);
            }
            if let Some(lb) = &low_box {
                let low_y = op_box.descent + lb.ascent + Twip(30);
                let lx = Twip((op_col_w.0 - lb.width.0) / 2);
                translate_commands(&lb.commands, lx, low_y, &mut commands);
                descent = descent.max(low_y + lb.descent);
            }

            let body_x = op_col_w + Twip(40);
            translate_commands(&body_box.commands, body_x, Twip::ZERO, &mut commands);

            LaidOutMathBox {
                width: body_x + body_box.width,
                ascent,
                descent,
                commands,
            }
        }
        MathNode::Matrix { rows } => {
            if rows.is_empty() {
                return LaidOutMathBox {
                    width: Twip(80),
                    ascent: Twip(em),
                    descent: Twip(em / 3),
                    commands: Vec::new(),
                };
            }
            let num_cols = rows.iter().map(Vec::len).max().unwrap_or(0);
            let laid_rows: Vec<Vec<LaidOutMathBox>> = rows
                .iter()
                .map(|r| {
                    r.iter()
                        .map(|c| layout_expr(c, fonts, font_id, small_size, color))
                        .collect()
                })
                .collect();

            let mut col_w = vec![Twip(60); num_cols];
            for row in &laid_rows {
                for (ci, cell) in row.iter().enumerate() {
                    col_w[ci] = col_w[ci].max(cell.width);
                }
            }
            let col_gap = Twip(100);
            let row_gap = Twip(40);
            let row_heights: Vec<(Twip, Twip)> = laid_rows
                .iter()
                .map(|r| {
                    let a = r.iter().map(|c| c.ascent).max().unwrap_or(Twip(em / 2));
                    let d = r.iter().map(|c| c.descent).max().unwrap_or(Twip(em / 4));
                    (a, d)
                })
                .collect();

            let total_h: Twip = row_heights
                .iter()
                .map(|(a, d)| *a + *d)
                .fold(Twip::ZERO, |acc, h| acc + h)
                + Twip(row_gap.0 * (laid_rows.len().saturating_sub(1) as i32));
            let inner_w: Twip = col_w.iter().copied().fold(Twip::ZERO, |acc, w| acc + w)
                + Twip(col_gap.0 * (num_cols.saturating_sub(1) as i32));

            let bracket_w = Twip(60);
            let total_w = inner_w + bracket_w + bracket_w;
            let top_y = Twip(-(total_h.0 / 2) - em / 4);
            let bot_y = top_y + total_h;

            let mut commands = Vec::new();
            // Left bracket `[`
            commands.push(DrawCommand::StrokeLine {
                x0: Twip(20),
                y0: top_y,
                x1: Twip(20),
                y1: bot_y,
                width: rule_thick,
                color,
                dashed: false,
                dotted: false,
            });
            commands.push(DrawCommand::StrokeLine {
                x0: Twip(20),
                y0: top_y,
                x1: Twip(48),
                y1: top_y,
                width: rule_thick,
                color,
                dashed: false,
                dotted: false,
            });
            commands.push(DrawCommand::StrokeLine {
                x0: Twip(20),
                y0: bot_y,
                x1: Twip(48),
                y1: bot_y,
                width: rule_thick,
                color,
                dashed: false,
                dotted: false,
            });
            // Right bracket `]`
            let rx = total_w - Twip(20);
            commands.push(DrawCommand::StrokeLine {
                x0: rx,
                y0: top_y,
                x1: rx,
                y1: bot_y,
                width: rule_thick,
                color,
                dashed: false,
                dotted: false,
            });
            commands.push(DrawCommand::StrokeLine {
                x0: rx - Twip(28),
                y0: top_y,
                x1: rx,
                y1: top_y,
                width: rule_thick,
                color,
                dashed: false,
                dotted: false,
            });
            commands.push(DrawCommand::StrokeLine {
                x0: rx - Twip(28),
                y0: bot_y,
                x1: rx,
                y1: bot_y,
                width: rule_thick,
                color,
                dashed: false,
                dotted: false,
            });

            let mut cur_y = top_y;
            for (ri, row) in laid_rows.iter().enumerate() {
                let (ra, rd) = row_heights[ri];
                let baseline_y = cur_y + ra;
                let mut cur_x = bracket_w;
                for (ci, cell) in row.iter().enumerate() {
                    let cx = cur_x + Twip((col_w[ci].0 - cell.width.0) / 2);
                    translate_commands(&cell.commands, cx, baseline_y, &mut commands);
                    cur_x += col_w[ci] + col_gap;
                }
                cur_y += ra + rd + row_gap;
            }

            LaidOutMathBox {
                width: total_w,
                ascent: (-top_y).max(Twip(em)),
                descent: bot_y.max(Twip(em / 3)),
                commands,
            }
        }
        MathNode::Delim { open, close, body } => {
            let open_box = if open.is_empty() {
                None
            } else {
                Some(layout_text_box(open, fonts, font_id, size, color))
            };
            let body_box = layout_expr(body, fonts, font_id, size, color);
            let close_box = if close.is_empty() {
                None
            } else {
                Some(layout_text_box(close, fonts, font_id, size, color))
            };
            let mut commands = Vec::new();
            let mut x = Twip::ZERO;
            let mut ascent = body_box.ascent;
            let mut descent = body_box.descent;
            if let Some(ob) = open_box {
                translate_commands(&ob.commands, x, Twip::ZERO, &mut commands);
                x += ob.width;
                ascent = ascent.max(ob.ascent);
                descent = descent.max(ob.descent);
            }
            translate_commands(&body_box.commands, x, Twip::ZERO, &mut commands);
            x += body_box.width;
            if let Some(cb) = close_box {
                translate_commands(&cb.commands, x, Twip::ZERO, &mut commands);
                x += cb.width;
                ascent = ascent.max(cb.ascent);
                descent = descent.max(cb.descent);
            }
            LaidOutMathBox {
                width: x,
                ascent,
                descent,
                commands,
            }
        }
    }
}

fn layout_text_box(
    text: &str,
    fonts: &FontDatabase,
    font_id: FontId,
    size: HalfPt,
    color: Color,
) -> LaidOutMathBox {
    let mut glyphs = Vec::new();
    let mut x = Twip::ZERO;
    for (idx, ch) in text.char_indices() {
        let (gid, adv) = fonts.measure_char(font_id, size, ch);
        glyphs.push(PositionedGlyph {
            glyph_id: gid,
            x_offset: x,
            y_offset: Twip::ZERO,
            advance: adv,
            byte_start: idx,
            byte_end: idx + ch.len_utf8(),
        });
        x += adv;
    }
    let (asc, desc, _nat) = fonts.line_metrics_twips(font_id, size);
    let commands = if text.is_empty() {
        Vec::new()
    } else {
        vec![DrawCommand::DrawGlyphRun {
            font_id,
            font_size: size,
            color,
            origin_x: Twip::ZERO,
            baseline_y: Twip::ZERO,
            text: text.to_string(),
            glyphs,
        }]
    };
    LaidOutMathBox {
        width: x.max(Twip(20)),
        ascent: asc.max(Twip(80)),
        descent: desc.max(Twip(30)),
        commands,
    }
}

pub fn translate_commands(src: &[DrawCommand], dx: Twip, dy: Twip, dst: &mut Vec<DrawCommand>) {
    for cmd in src {
        match cmd {
            DrawCommand::DrawGlyphRun {
                font_id,
                font_size,
                color,
                origin_x,
                baseline_y,
                text,
                glyphs,
            } => dst.push(DrawCommand::DrawGlyphRun {
                font_id: *font_id,
                font_size: *font_size,
                color: *color,
                origin_x: *origin_x + dx,
                baseline_y: *baseline_y + dy,
                text: text.clone(),
                glyphs: glyphs.clone(),
            }),
            DrawCommand::StrokeLine {
                x0,
                y0,
                x1,
                y1,
                width,
                color,
                dashed,
                dotted,
            } => dst.push(DrawCommand::StrokeLine {
                x0: *x0 + dx,
                y0: *y0 + dy,
                x1: *x1 + dx,
                y1: *y1 + dy,
                width: *width,
                color: *color,
                dashed: *dashed,
                dotted: *dotted,
            }),
            DrawCommand::FillRect { rect, color } => dst.push(DrawCommand::FillRect {
                rect: kata_primitives::RectTwip::new(
                    rect.x + dx,
                    rect.y + dy,
                    rect.width,
                    rect.height,
                ),
                color: *color,
            }),
            other => dst.push(other.clone()),
        }
    }
}
