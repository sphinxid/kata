//! What is drawn around the pages: scroll bars, the bar of a split window, the ruler at the side
//! and lines to place objects by.

use kata_layout::LayoutPage;
use kata_primitives::{Color, Twip};
use kata_render::UiDrawCmd;

use crate::controller::{AppController, DragMode};
use crate::nav_pane::GRID;
use crate::page_view::{MarginSide, SIDE_RULER_W};
use crate::paint::Paint;
use crate::widgets::{SCROLLBAR_W, UiRect, WidgetAction};

/// Lines over a page every eighth of an inch from the corner of the text, as in Word.
pub(crate) fn draw_page_extras(
    out: &mut Vec<UiDrawCmd>,
    ctrl: &AppController,
    page: &LayoutPage,
    [left, top, w, h]: [f32; 4],
) {
    if !ctrl.show_grid {
        return;
    }
    let dpi = ctrl.effective_dpi();
    let mut step = Twip(180).to_px_f32(dpi);
    // Lines that are too close would only be a grey area.
    while step < 5.0 {
        step *= 2.0;
    }
    let body = page.body_rect;
    let mut line = |x0: f32, y0: f32, x1: f32, y1: f32| {
        out.push(UiDrawCmd::StrokeLine {
            x0,
            y0,
            x1,
            y1,
            width: 1.0,
            color: GRID,
        });
    };
    let first = |start: Twip| start.to_px_f32(dpi) % step;
    let mut x = first(body.x);
    while x < w {
        line(left + x, top, left + x, top + h);
        x += step;
    }
    let mut y = first(body.y);
    while y < h {
        line(left, top + y, left + w, top + y);
        y += step;
    }
}

pub(crate) fn draw_scroll_bars(paint: &mut Paint<'_>, ctrl: &AppController) {
    let pal = paint.pal;
    let area = ctrl.page_area();
    for part in ctrl.page_parts() {
        let c = part.canvas;
        let bar = UiRect::new(c.x + c.w, c.y, SCROLLBAR_W, c.h);
        paint.fill(bar, 0.0, pal.chrome_bg);
        let size = ctrl.spots_of(&part);
        let most = (size.1 - c.h).max(0.0);
        if most > 1.0 {
            let thumb = ((c.h / size.1) * c.h).clamp(32.0_f32.min(c.h * 0.5), c.h);
            let at = (part.scroll.1 / most).clamp(0.0, 1.0);
            let r = UiRect::new(
                bar.x + 3.0,
                c.y + 4.0 + at * (c.h - thumb - 8.0).max(0.0),
                SCROLLBAR_W - 6.0,
                thumb,
            );
            let hover = paint.over(bar);
            paint.fill(r, 4.0, if hover { pal.text_muted } else { pal.border });
            paint.hit(
                bar,
                WidgetAction::ScrollbarTrackClick(c.y),
                "Scroll document",
            );
        }
        let most = (size.0 - c.w).max(0.0);
        if part.active && most > 1.0 && !ctrl.turns_pages() {
            // One bar at the bottom is for the part with the cursor.
            let bar = UiRect::new(area.x, area.y + area.h, area.w + SCROLLBAR_W, SCROLLBAR_W);
            paint.fill(bar, 0.0, pal.chrome_bg);
            let thumb = ((c.w / size.0) * c.w).clamp(32.0, c.w);
            let at = (part.scroll.0 / most).clamp(0.0, 1.0);
            let r = UiRect::new(
                bar.x + 4.0 + at * (c.w - thumb - 8.0).max(0.0),
                bar.y + 3.0,
                thumb,
                SCROLLBAR_W - 6.0,
            );
            let hover = paint.over(bar);
            paint.fill(r, 4.0, if hover { pal.text_muted } else { pal.border });
            paint.hit(bar, WidgetAction::SideScrollClick, "Scroll sideways");
        }
    }
    if let Some(bar) = ctrl.split_bar() {
        let hover = paint.over(bar) || ctrl.drag_mode == DragMode::SplitBar;
        paint.fill(bar, 0.0, if hover { pal.accent } else { pal.border });
        let tip = "Drag to move, double-click to remove the split";
        paint.hit(bar, WidgetAction::SplitBar, tip);
    }
}

/// The ruler at the left of the page with the cursor.
pub(crate) fn draw_side_ruler(paint: &mut Paint<'_>, ctrl: &AppController) {
    let chrome = ctrl.chrome();
    if chrome.side_ruler <= 0.0 {
        return;
    }
    let pal = paint.pal;
    let area = ctrl.page_area();
    let canvas = ctrl.active_part().canvas;
    let dpi = ctrl.effective_dpi();
    let strip = UiRect::new(chrome.nav, area.y, SIDE_RULER_W, area.h + SCROLLBAR_W);
    paint.fill(strip, 0.0, pal.chrome_bg);
    let index = ctrl.ruler_page();
    let (Some((_, [_, top, _, h])), Some(page)) = (
        ctrl.page_rects().get(index).copied(),
        ctrl.layout.pages.get(index),
    ) else {
        return;
    };
    let edge = strip.x + strip.w - 0.5;
    paint.line((edge, strip.y), (edge, strip.y + strip.h), 1.0, pal.divider);
    paint.cmds.push(UiDrawCmd::PushClip {
        x: strip.x,
        y: canvas.y,
        w: strip.w,
        h: canvas.h,
    });
    let (x, w) = (strip.x + 4.0, strip.w - 8.0);
    let body_top = top + page.body_rect.y.to_px_f32(dpi);
    let body_h = page.body_rect.height.to_px_f32(dpi);
    paint.fill(UiRect::new(x, top, w, h), 0.0, pal.ruler_margin_bg);
    paint.fill(UiRect::new(x, body_top, w, body_h), 0.0, pal.ruler_bg);
    paint.outline(UiRect::new(x, top, w, h), 0.0, 0.8, pal.border);
    let inch = Twip(Twip::PER_INCH).to_px_f32(dpi);
    if inch >= 24.0 {
        let mut n = 0;
        while (n as f32) * inch < body_h {
            let y = body_top + n as f32 * inch;
            if n > 0 {
                let label = n.to_string();
                let wide = paint.width(&label, 9.0, false);
                let at = (x + (w - wide) * 0.5, y + 3.0);
                paint.write(at, 9.0, false, pal.ruler_tick, &label);
            }
            for q in 1..4 {
                let y = y + q as f32 * inch * 0.25;
                if y < body_top + body_h - 2.0 {
                    let long = if q == 2 { 6.0 } else { 3.5 };
                    let from = (x + (w - long) * 0.5, y);
                    paint.line(from, (from.0 + long, y), 0.8, pal.ruler_tick);
                }
            }
            n += 1;
        }
    }
    paint.cmds.push(UiDrawCmd::PopClip);
    for (side, y) in [
        (MarginSide::Top, body_top),
        (MarginSide::Bottom, body_top + body_h),
    ] {
        if y > canvas.y && y < canvas.y + canvas.h {
            let r = UiRect::new(strip.x, y - 3.0, strip.w, 6.0);
            let tip = match side {
                MarginSide::Top => "Drag to change the top margin",
                _ => "Drag to change the bottom margin",
            };
            paint.hit(r, WidgetAction::RulerMargin(side), tip);
        }
    }
}

/// Where a margin goes while its mark is dragged.
pub(crate) fn draw_dragged_margin(paint: &mut Paint<'_>, ctrl: &AppController) {
    let DragMode::Margin(side) = ctrl.drag_mode else {
        return;
    };
    let (x, y) = paint.pointer;
    let rects = ctrl.page_rects();
    let (Some(size), Some((_, [left, top, w, h]))) = (
        ctrl.dragged_margin(side, x, y),
        rects.get(ctrl.ruler_page()).copied(),
    ) else {
        return;
    };
    let canvas = ctrl.active_part().canvas;
    let px = size.to_px_f32(ctrl.effective_dpi());
    let (from, to) = match side {
        MarginSide::Left => ((left + px, canvas.y), (left + px, canvas.y + canvas.h)),
        MarginSide::Right => {
            let x = left + w - px;
            ((x, canvas.y), (x, canvas.y + canvas.h))
        }
        MarginSide::Top => ((canvas.x, top + px), (canvas.x + canvas.w, top + px)),
        MarginSide::Bottom => {
            let y = top + h - px;
            ((canvas.x, y), (canvas.x + canvas.w, y))
        }
    };
    paint.line(from, to, 1.2, paint.pal.accent);
    let label = format!("{:.2}\"", size.0 as f32 / 1_440.0);
    let wide = paint.width(&label, 11.0, true) + 12.0;
    let r = UiRect::new(x + 12.0, y + 10.0, wide, 20.0);
    paint.fill(r, 4.0, Color::rgba(32, 32, 32, 230));
    paint.write((r.x + 6.0, r.y + 14.0), 11.0, true, Color::WHITE, &label);
}
