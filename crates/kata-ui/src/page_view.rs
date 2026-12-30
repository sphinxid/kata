//! Where the pages are in the window: below each other, several in a row or side by side, in one
//! or two parts of a split window.

use kata_primitives::{PointTwip, Twip};

use crate::controller::{AppController, DragMode, ViewMode};
use crate::widgets::{
    COMMENTS_PANE_W, NAV_PANE_W, RIBBON_TOTAL_H, RULER_H, SCROLLBAR_W, STATUS_BAR_H, TITLE_BAR_H,
    UiRect,
};

/// Room beside a page that is as wide as the window.
const SIDE: f32 = 20.0;
pub(crate) const SPLIT_BAR_H: f32 = 6.0;
pub(crate) const SIDE_RULER_W: f32 = 20.0;
/// The bar that Read Mode has in place of the ribbon.
pub(crate) const READ_BAR_H: f32 = 36.0;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum PageFlow {
    #[default]
    Column,
    /// As many in a row as fit.
    Many,
    /// All in one row.
    Side,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ViewCommand {
    Flow(PageFlow),
    Split,
    Grid,
    FullScreen,
    /// Zoom to the usual size.
    FullSize,
    Wide,
    /// Goes to the page before or after.
    Turn(i32),
}

/// A window that shows two places of the document.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Split {
    /// How much of the height the upper part has.
    pub share: f32,
    pub lower_active: bool,
    /// Where the part without the cursor is scrolled to.
    pub other: (f32, f32),
}

/// One part of the window with pages.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct PagePart {
    pub canvas: UiRect,
    pub scroll: (f32, f32),
    pub active: bool,
}

/// The edge of the text that a mark on a ruler moves.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MarginSide {
    Left,
    Right,
    Top,
    Bottom,
}

/// What is around the pages.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct Chrome {
    /// Where the ribbon ends.
    pub top: f32,
    pub ruler: f32,
    pub side_ruler: f32,
    pub nav: f32,
    pub right: f32,
    pub status: f32,
}

/// Places of the pages, counted from the corner of everything that can be scrolled to.
pub(crate) struct Spots {
    pub pages: Vec<[f32; 4]>,
    pub size: (f32, f32),
}

impl AppController {
    /// Paper is on the screen, and not text without pages.
    pub(crate) fn has_paper(&self) -> bool {
        matches!(self.view_mode, ViewMode::PrintLayout | ViewMode::FocusMode)
    }

    pub(crate) fn is_reading(&self) -> bool {
        matches!(self.view_mode, ViewMode::Read | ViewMode::Immersive)
    }

    pub(crate) fn shows_ribbon(&self) -> bool {
        !self.full_screen && !self.is_reading() && self.view_mode != ViewMode::FocusMode
    }

    /// Pages that fill the window are turned and not scrolled.
    pub(crate) fn turns_pages(&self) -> bool {
        self.view_mode == ViewMode::Read && self.settings.reading.pages
    }

    pub(crate) fn ribbon_turned(&self) -> f32 {
        let (tab, by) = self.ribbon_turn;
        if tab == self.shown_tab() { by } else { 0.0 }
    }

    pub(crate) fn turn_ribbon(&mut self, by: f32) {
        let end = crate::widgets::build_word_ui_frame(self).ribbon_end;
        let most = (end - (self.viewport_width as f32 - 34.0)).max(0.0);
        let to = (self.ribbon_turned() + by).clamp(0.0, most);
        self.ribbon_turn = (self.shown_tab(), to);
    }

    pub(crate) fn over_ribbon(&self) -> bool {
        let y = self.hover_pos.1;
        self.shows_ribbon() && y > TITLE_BAR_H && y < RIBBON_TOTAL_H
    }

    pub(crate) fn chrome(&self) -> Chrome {
        if self.full_screen {
            return Chrome {
                top: 0.0,
                ruler: 0.0,
                side_ruler: 0.0,
                nav: 0.0,
                right: 0.0,
                status: 0.0,
            };
        }
        let alone = self.view_mode == ViewMode::FocusMode || self.is_reading();
        let top = match self.view_mode {
            ViewMode::FocusMode => TITLE_BAR_H,
            ViewMode::Read | ViewMode::Immersive => TITLE_BAR_H + READ_BAR_H,
            _ => RIBBON_TOTAL_H,
        };
        let has_right = self.show_comments_pane || self.side_pane.is_some();
        let on = |on: bool, size: f32| if on { size } else { 0.0 };
        Chrome {
            top,
            ruler: on(self.has_ruler(), RULER_H),
            side_ruler: on(
                self.has_ruler() && self.view_mode == ViewMode::PrintLayout,
                SIDE_RULER_W,
            ),
            nav: on(self.show_navigation_pane && !alone, NAV_PANE_W),
            right: on(has_right && !alone, COMMENTS_PANE_W),
            status: STATUS_BAR_H,
        }
    }

    /// The whole area for pages, without scroll bars.
    pub(crate) fn page_area(&self) -> UiRect {
        let around = self.chrome();
        let (w, h) = (self.viewport_width as f32, self.viewport_height as f32);
        let x = around.nav + around.side_ruler;
        let y = around.top + around.ruler;
        let wide = (w - x - around.right - SCROLLBAR_W).max(160.0);
        let mut high = (h - around.status - y).max(40.0);
        if !self.turns_pages() && self.spots_in(wide, high).size.0 > wide + 1.0 {
            high = (high - SCROLLBAR_W).max(40.0);
        }
        UiRect::new(x, y, wide, high)
    }

    /// The parts of the window, the one with the cursor last.
    pub(crate) fn page_parts(&self) -> Vec<PagePart> {
        let area = self.page_area();
        let own = (self.scroll_x_px, self.scroll_y_px);
        let Some(split) = self.split else {
            return vec![PagePart {
                canvas: area,
                scroll: own,
                active: true,
            }];
        };
        let upper_h = ((area.h - SPLIT_BAR_H) * split.share).max(20.0);
        let lower_h = (area.h - SPLIT_BAR_H - upper_h).max(20.0);
        let upper = UiRect::new(area.x, area.y, area.w, upper_h);
        let lower = UiRect::new(area.x, area.y + upper_h + SPLIT_BAR_H, area.w, lower_h);
        let (here, there) = if split.lower_active {
            (lower, upper)
        } else {
            (upper, lower)
        };
        vec![
            PagePart {
                canvas: there,
                scroll: split.other,
                active: false,
            },
            PagePart {
                canvas: here,
                scroll: own,
                active: true,
            },
        ]
    }

    /// The part with the cursor.
    pub(crate) fn active_part(&self) -> PagePart {
        let mut parts = self.page_parts();
        parts.pop().expect("there is always one")
    }

    /// The bar between the parts.
    pub(crate) fn split_bar(&self) -> Option<UiRect> {
        self.split?;
        let area = self.page_area();
        let parts = self.page_parts();
        let top = parts
            .iter()
            .map(|p| p.canvas)
            .min_by(|a, b| a.y.total_cmp(&b.y))?;
        Some(UiRect::new(
            area.x,
            top.y + top.h,
            area.w + SCROLLBAR_W,
            SPLIT_BAR_H,
        ))
    }

    fn spots_in(&self, wide: f32, high: f32) -> Spots {
        let dpi = self.effective_dpi();
        let gap = if self.is_seamless() {
            0.0
        } else {
            Self::PAGE_GAP_PX
        };
        let sizes: Vec<(f32, f32)> = self
            .layout
            .pages
            .iter()
            .map(|p| (p.width.to_px_f32(dpi), p.height.to_px_f32(dpi)))
            .collect();
        let widest = sizes.iter().map(|s| s.0).fold(1.0, f32::max);
        let across = match self.shown_flow() {
            PageFlow::Column => 1,
            PageFlow::Many => (((wide - 2.0 * SIDE + gap) / (widest + gap)) as usize).max(1),
            PageFlow::Side => sizes.len().max(1),
        };
        let row_w = |row: &[(f32, f32)]| {
            row.iter().map(|s| s.0).sum::<f32>() + gap * row.len().saturating_sub(1) as f32
        };
        let mut total_w = sizes
            .chunks(across)
            .map(row_w)
            .fold(0.0, f32::max)
            .max(wide - 2.0 * SIDE)
            + 2.0 * SIDE;
        let mut pages = Vec::with_capacity(sizes.len());
        let mut top = gap.max(12.0);
        // Rows that are not full start where the others do.
        let left_of = |row: &[(f32, f32)]| {
            let own = row_w(row);
            let missing = (across - row.len()) as f32;
            let full = if sizes.len() > across {
                own + missing * (widest + gap)
            } else {
                own
            };
            ((total_w - full) * 0.5).max(SIDE)
        };
        for row in sizes.chunks(across) {
            let tallest = row.iter().map(|s| s.1).fold(0.0, f32::max);
            if self.shown_flow() == PageFlow::Side {
                top = ((high - tallest) * 0.5).max(if self.is_reading() { 0.0 } else { gap });
            }
            let mut left = left_of(row);
            if self.view_mode == ViewMode::Draft {
                left = SIDE;
            }
            for (w, h) in row {
                pages.push([left, top, *w, *h]);
                left += w + gap;
            }
            top += tallest + gap;
        }
        // The last pages show where the first ones do.
        if self.turns_pages() {
            let step = self.read_columns(wide).0;
            let missing = (step - sizes.len() % step) % step;
            total_w += missing as f32 * (widest + gap);
        }
        Spots {
            pages,
            size: (total_w, top),
        }
    }

    /// Reading always turns pages.
    pub(crate) fn shown_flow(&self) -> PageFlow {
        match self.view_mode {
            ViewMode::PrintLayout | ViewMode::FocusMode => self.page_flow,
            ViewMode::Read if self.settings.reading.pages => PageFlow::Side,
            _ => PageFlow::Column,
        }
    }

    pub(crate) fn spots(&self) -> Spots {
        let canvas = self.active_part().canvas;
        self.spots_in(canvas.w, canvas.h)
    }

    /// Width and height of everything that one part can be scrolled to.
    pub(crate) fn spots_of(&self, part: &PagePart) -> (f32, f32) {
        self.spots_in(part.canvas.w, part.canvas.h).size
    }

    pub(crate) fn rects_in(&self, part: &PagePart) -> Vec<[f32; 4]> {
        let spots = self.spots_in(part.canvas.w, part.canvas.h);
        let (left, top) = (part.canvas.x - part.scroll.0, part.canvas.y - part.scroll.1);
        let place = |[x, y, w, h]: [f32; 4]| [x + left, y + top, w, h];
        spots.pages.into_iter().map(place).collect()
    }

    /// The pages on the screen: number, left, top, width and height.
    pub fn page_rects(&self) -> Vec<(usize, [f32; 4])> {
        let rects = self.rects_in(&self.active_part());
        rects.into_iter().enumerate().collect()
    }

    /// The page beside or below a point. A point to the left or right of all pages counts for the
    /// nearest one.
    pub(crate) fn page_beside(&self, x: f32, y: f32) -> Option<(usize, [f32; 4])> {
        let off = |[left, _, w, _]: &[f32; 4]| (left - x).max(x - left - w).max(0.0);
        self.page_rects()
            .into_iter()
            .filter(|(_, [_, top, _, h])| y >= *top && y <= top + h)
            .min_by(|a, b| off(&a.1).total_cmp(&off(&b.1)))
    }

    /// The page at a point of the window and the place on it.
    pub(crate) fn page_point(&self, x: f32, y: f32) -> Option<(usize, PointTwip)> {
        let dpi = self.effective_dpi();
        let (index, [left, top, ..]) = self.page_beside(x, y)?;
        let point = PointTwip {
            x: Twip::from_px_f32(x - left, dpi),
            y: Twip::from_px_f32(y - top, dpi),
        };
        Some((index, point))
    }

    // --- Scrolling ---

    fn most_scroll(&self) -> (f32, f32) {
        let canvas = self.active_part().canvas;
        let size = self.spots_in(canvas.w, canvas.h).size;
        ((size.0 - canvas.w).max(0.0), (size.1 - canvas.h).max(0.0))
    }

    pub fn clamp_scroll(&mut self) {
        let most = self.most_scroll();
        self.scroll_x_px = self.scroll_x_px.clamp(0.0, most.0);
        self.scroll_y_px = self.scroll_y_px.clamp(0.0, most.1);
    }

    /// Scrolls by some pixels, sideways if there is nothing below.
    pub(crate) fn scroll_pages(&mut self, delta: f32, sideways: bool) {
        let other = self.part_under_pointer_is_other();
        if other {
            self.swap_parts();
        }
        if self.turns_pages() {
            let steps = self.wheel_steps(delta, 48.0);
            self.turn_page(steps.signum());
        } else if sideways || self.shown_flow() == PageFlow::Side {
            self.scroll_x_px -= delta;
        } else {
            self.scroll_y_px -= delta;
        }
        self.clamp_scroll();
        if other {
            self.swap_parts();
        }
    }

    fn part_under_pointer_is_other(&self) -> bool {
        let (x, y) = self.hover_pos;
        let parts = self.page_parts();
        let hit = parts.iter().find(|p| p.canvas.contains(x, y));
        hit.is_some_and(|p| !p.active)
    }

    /// Changes the parts without moving the cursor.
    fn swap_parts(&mut self) {
        if let Some(split) = &mut self.split {
            split.lower_active = !split.lower_active;
            let own = (self.scroll_x_px, self.scroll_y_px);
            (self.scroll_x_px, self.scroll_y_px) = split.other;
            split.other = own;
        }
    }

    /// The part that is clicked takes the cursor.
    pub(crate) fn enter_part_at(&mut self, x: f32, y: f32) {
        let parts = self.page_parts();
        let hit = parts.iter().find(|p| {
            let r = p.canvas;
            UiRect::new(r.x, r.y, r.w + SCROLLBAR_W, r.h).contains(x, y)
        });
        if hit.is_some_and(|p| !p.active) {
            self.swap_parts();
        }
    }

    pub fn ensure_caret_visible(&mut self) {
        self.comments_scroll = None;
        if self.view_mode == ViewMode::Outline && self.caret_is_folded() {
            self.relayout();
        }
        let Some((page, rect)) = self.caret_place(self.doc.selection.head) else {
            return;
        };
        if self.turns_pages() {
            self.show_spread_of(page);
            return;
        }
        let dpi = self.effective_dpi();
        let canvas = self.active_part().canvas;
        let spots = self.spots_in(canvas.w, canvas.h);
        let Some([left, page_top, page_w, _]) = spots.pages.get(page).copied() else {
            return;
        };
        let top = page_top + rect.y.to_px_f32(dpi);
        let bottom = top + rect.height.to_px_f32(dpi);
        if top < self.scroll_y_px + 24.0 {
            self.scroll_y_px = (top - 48.0).max(0.0);
        } else if bottom > self.scroll_y_px + canvas.h - 24.0 {
            self.scroll_y_px = (bottom - canvas.h + 48.0).max(0.0);
        }
        let x = left + rect.x.to_px_f32(dpi);
        if x < self.scroll_x_px + 12.0 || x > self.scroll_x_px + canvas.w - 24.0 {
            // The whole page if that fits, or else the place itself.
            self.scroll_x_px = if page_w + 2.0 * SIDE <= canvas.w {
                left - (canvas.w - page_w) * 0.5
            } else {
                x - canvas.w * 0.5
            };
        }
        self.clamp_scroll();
    }

    /// Scrolls so that a place on a page is near the top of the window.
    pub(crate) fn show_place(&mut self, page: usize, y: Twip) {
        let spots = self.spots();
        if let Some([left, top, w, _]) = spots.pages.get(page).copied() {
            let canvas = self.active_part().canvas;
            self.scroll_y_px = top + y.to_px_f32(self.effective_dpi()) - 60.0;
            self.scroll_x_px = left - ((canvas.w - w) * 0.5).max(SIDE);
            self.clamp_scroll();
        }
    }

    /// The page that most of the window shows.
    pub(crate) fn page_in_view(&self) -> usize {
        let canvas = self.active_part().canvas;
        let middle = (canvas.x + canvas.w * 0.5, canvas.y + canvas.h * 0.4);
        let far = |[x, y, w, h]: &[f32; 4]| {
            let dx = (x - middle.0).max(middle.0 - x - w).max(0.0);
            let dy = (y - middle.1).max(middle.1 - y - h).max(0.0);
            dx + dy
        };
        let pages = self.page_rects().into_iter();
        let nearest = pages.min_by(|a, b| far(&a.1).total_cmp(&far(&b.1)));
        nearest.map_or(0, |p| p.0)
    }

    fn page_at_left(&self, spots: &Spots) -> usize {
        let shows = |p: &[f32; 4]| p[0] + p[2] * 0.5 >= self.scroll_x_px;
        spots.pages.iter().position(shows).unwrap_or(0)
    }

    /// Turns to the pages that a page shows with in Read Mode.
    pub(crate) fn show_spread_of(&mut self, page: usize) {
        if !self.turns_pages() {
            self.show_place(page, Twip::ZERO);
            return;
        }
        let step = self.read_columns(self.active_part().canvas.w).0;
        if let Some(p) = self.spots().pages.get(page - page % step) {
            self.scroll_x_px = p[0] - SIDE;
            self.scroll_y_px = 0.0;
            self.clamp_scroll();
        }
    }

    pub(crate) fn turn_page(&mut self, by: i32) {
        let last = self.layout.pages.len().saturating_sub(1);
        let canvas = self.active_part().canvas;
        if by == 0 {
            return;
        }
        let spots = self.spots();
        if self.turns_pages() {
            let step = self.read_columns(canvas.w).0;
            let first = self.page_at_left(&spots) / step;
            let to = first.saturating_add_signed(by as isize) * step;
            self.show_spread_of(to.min(last));
        } else if self.shown_flow() == PageFlow::Side {
            // As many pages as show at once
            let step = spots.pages.first().map_or(1, |p| {
                ((canvas.w / (p[2] + Self::PAGE_GAP_PX)) as usize).max(1)
            });
            let first = self.page_at_left(&spots);
            let to = first.saturating_add_signed(by as isize * step as isize);
            let to = to.min(last - last % step);
            let to = to - to % step;
            if let Some(p) = spots.pages.get(to) {
                let shown = &spots.pages[to..(to + step).min(last + 1)];
                let wide = shown.last().map_or(0.0, |l| l[0] + l[2]) - p[0];
                let full = step as f32 * (p[2] + Self::PAGE_GAP_PX) - Self::PAGE_GAP_PX;
                self.scroll_x_px = p[0] - ((canvas.w - wide.max(full)) * 0.5).max(0.0);
                self.clamp_scroll();
            }
        } else {
            let to = self.page_in_view().saturating_add_signed(by as isize);
            self.show_place(to.min(last), Twip::from_px_f32(40.0, self.effective_dpi()));
        }
    }

    pub(crate) fn update_scroll_from_pointer_y(&mut self, py: f32, canvas_top: f32) {
        let canvas = self.active_part().canvas;
        let part = ((py - canvas_top) / canvas.h).clamp(0.0, 1.0);
        self.scroll_y_px = part * self.most_scroll().1;
    }

    pub(crate) fn update_scroll_from_pointer_x(&mut self, px: f32) {
        let canvas = self.active_part().canvas;
        let part = ((px - canvas.x) / canvas.w).clamp(0.0, 1.0);
        self.scroll_x_px = part * self.most_scroll().0;
    }

    // --- Commands ---

    pub(crate) fn run_view_command(&mut self, command: ViewCommand) {
        match command {
            ViewCommand::Flow(flow) => self.set_page_flow(flow),
            ViewCommand::Split => {
                self.split = if self.split.is_some() {
                    None
                } else {
                    Some(Split {
                        share: 0.5,
                        lower_active: false,
                        other: (self.scroll_x_px, self.scroll_y_px),
                    })
                };
                self.clamp_scroll();
            }
            ViewCommand::Grid => self.show_grid = !self.show_grid,
            ViewCommand::FullScreen => self.set_full_screen(!self.full_screen),
            ViewCommand::FullSize => {
                self.zoom_percent = 100;
                self.clamp_scroll();
            }
            ViewCommand::Wide => self.zoom_to_width(),
            ViewCommand::Turn(by) => self.turn_page(by),
        }
    }

    pub(crate) fn set_full_screen(&mut self, on: bool) {
        self.full_screen = on;
        self.clamp_scroll();
        if on {
            self.say("Press Esc to leave the full screen");
        }
    }

    fn set_page_flow(&mut self, flow: PageFlow) {
        let page = self.page_in_view();
        if !matches!(self.view_mode, ViewMode::PrintLayout | ViewMode::FocusMode) {
            self.set_view(ViewMode::PrintLayout);
        }
        self.page_flow = flow;
        let area = self.page_area();
        if let Some(first) = self.layout.pages.first() {
            let (w, h) = (first.width.to_px_f32(96.0), first.height.to_px_f32(96.0));
            let gap = Self::PAGE_GAP_PX;
            // Room for the scroll bar that comes with a row of pages
            let high = (area.h - SCROLLBAR_W - 2.0 * gap) / h;
            let zoom = match flow {
                PageFlow::Column => None,
                PageFlow::Many => Some((area.w - 2.0 * SIDE - gap) / (2.0 * w)),
                PageFlow::Side => Some(high),
            };
            if let Some(zoom) = zoom {
                self.zoom_percent = (zoom * 100.0).floor().clamp(10.0, 500.0) as u16;
            }
        }
        self.show_place(page, Twip::from_px_f32(40.0, self.effective_dpi()));
    }

    pub(crate) fn zoom_to_one_page(&mut self) {
        let page = self.page_in_view();
        self.page_flow = PageFlow::Column;
        let Some(first) = self.layout.pages.first() else {
            return;
        };
        let (w, h) = (first.width.to_px_f32(96.0), first.height.to_px_f32(96.0));
        let area = self.page_area();
        let zoom = ((area.h - 2.0 * Self::PAGE_GAP_PX) / h).min((area.w - 2.0 * SIDE) / w);
        self.zoom_percent = (zoom * 100.0).floor().clamp(10.0, 500.0) as u16;
        self.show_place(page, Twip::from_px_f32(40.0, self.effective_dpi()));
    }

    pub(crate) fn zoom_to_width(&mut self) {
        if let Some(page) = self.layout.pages.first() {
            let wide = page.width.to_px_f32(96.0).max(100.0);
            let zoom = (self.page_area().w - 2.0 * SIDE) / wide * 100.0;
            self.zoom_percent = zoom.floor().clamp(10.0, 500.0) as u16;
            self.clamp_scroll();
        }
    }

    /// Dragging the bar to the top or bottom ends the split.
    pub(crate) fn drag_split_bar(&mut self, y: f32) {
        let area = self.page_area();
        if let Some(split) = &mut self.split {
            split.share = ((y - area.y) / (area.h - SPLIT_BAR_H)).clamp(0.02, 0.98);
        }
        self.clamp_scroll();
    }

    pub(crate) fn finish_split_bar(&mut self) {
        let ends = |s: crate::page_view::Split| s.share < 0.08 || s.share > 0.92;
        if self.split.is_some_and(ends) {
            self.end_split();
        }
    }

    pub(crate) fn end_split(&mut self) {
        // The larger part stays.
        if self
            .split
            .is_some_and(|s| (s.share > 0.5) == s.lower_active)
        {
            self.swap_parts();
        }
        self.split = None;
        self.clamp_scroll();
    }

    // --- Margins on the rulers ---

    /// The page whose margins the rulers show: the one with the cursor.
    pub(crate) fn ruler_page(&self) -> usize {
        let place = self.caret_place(self.doc.selection.head);
        place
            .map_or(0, |(page, _)| page)
            .min(self.layout.pages.len().saturating_sub(1))
    }

    pub(crate) fn grab_of_margin(&self, side: MarginSide, x: f32, y: f32) -> f32 {
        let index = self.ruler_page();
        let (Some((_, [left, top, ..])), Some(page)) = (
            self.page_rects().get(index).copied(),
            self.layout.pages.get(index),
        ) else {
            return 0.0;
        };
        let dpi = self.effective_dpi();
        let body = page.body_rect;
        match side {
            MarginSide::Left => x - left - body.x.to_px_f32(dpi),
            MarginSide::Right => x - left - (body.x + body.width).to_px_f32(dpi),
            MarginSide::Top => y - top - body.y.to_px_f32(dpi),
            MarginSide::Bottom => y - top - (body.y + body.height).to_px_f32(dpi),
        }
    }

    /// Where the margin would be if the mark were let go here, from the edge of the paper.
    pub(crate) fn dragged_margin(&self, side: MarginSide, x: f32, y: f32) -> Option<Twip> {
        let index = self.ruler_page();
        let (_, [left, top, w, h]) = self.page_rects().get(index).copied()?;
        let (x, y) = (x - self.margin_grab, y - self.margin_grab);
        let px = match side {
            MarginSide::Left => x - left,
            MarginSide::Right => left + w - x,
            MarginSide::Top => y - top,
            MarginSide::Bottom => top + h - y,
        };
        let page = self.layout.pages.get(index)?;
        let most = match side {
            MarginSide::Left | MarginSide::Right => page.width,
            MarginSide::Top | MarginSide::Bottom => page.height,
        };
        // In steps of a sixteenth of an inch, and never past the middle
        let at = Twip::from_px_f32(px, self.effective_dpi()).0.max(0);
        Some(Twip(((at + 45) / 90 * 90).min(most.0 / 2 - 360).max(0)))
    }

    pub(crate) fn finish_margin(&mut self, side: MarginSide, x: f32, y: f32) {
        self.drag_mode = DragMode::None;
        let Some(size) = self.dragged_margin(side, x, y) else {
            return;
        };
        let scroll = (self.scroll_x_px, self.scroll_y_px);
        self.edit_section("Margins", |props| match side {
            MarginSide::Left => props.margin_left = size,
            MarginSide::Right => props.margin_right = size,
            MarginSide::Top => props.margin_top = size,
            MarginSide::Bottom => props.margin_bottom = size,
        });
        (self.scroll_x_px, self.scroll_y_px) = scroll;
        self.clamp_scroll();
    }
}
