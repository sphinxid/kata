//! The pane at the left: headings, small pictures of the pages and what a search found.

use kata_layout::LayoutPage;
use kata_primitives::{Color, NodeId};
use kata_render::{PagePlace, UiDrawCmd};

use crate::controller::AppController;
use crate::paint::Paint;
use crate::theme::WordPalette;
use crate::widgets::{NAV_PANE_W, UiRect, WidgetAction};

/// Where the list starts below the top of the pane.
const HEAD: f32 = 62.0;
const ROW: f32 = 28.0;
const RESULT: f32 = 46.0;
const THUMB_W: f32 = 132.0;
/// Room for the number below a picture of a page.
const NUMBER: f32 = 28.0;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum NavTab {
    #[default]
    Headings,
    Pages,
    Results,
}

/// Part of a paragraph around a match, with the match in the middle.
fn around(text: &str, start: usize, end: usize) -> (String, String, String) {
    let before: String = text[..start].chars().rev().take(12).collect();
    let before: String = before.chars().rev().collect();
    let after: String = text[end..].chars().take(40).collect();
    (before, text[start..end].to_string(), after)
}

impl AppController {
    /// The list in the pane, without the row of tabs.
    fn nav_list(&self) -> UiRect {
        let chrome = self.chrome();
        let bottom = self.viewport_height as f32 - chrome.status;
        let top = chrome.top + HEAD;
        UiRect::new(0.0, top, chrome.nav, (bottom - top).max(0.0))
    }

    /// Zoom, width and height of the picture of a page.
    fn thumb(page: &LayoutPage) -> (f32, f32, f32) {
        let (w, h) = (page.width.to_px_f32(96.0), page.height.to_px_f32(96.0));
        // Very long pages are cut off.
        let part = THUMB_W / w.max(1.0);
        (96.0 * part, THUMB_W, (h * part).min(3.0 * THUMB_W))
    }

    fn nav_height(&self) -> f32 {
        match self.nav_tab {
            NavTab::Headings => self.navigation_headings().len() as f32 * ROW,
            NavTab::Pages => {
                let pages = self.layout.pages.iter();
                pages.map(|p| Self::thumb(p).2 + NUMBER).sum()
            }
            NavTab::Results => self.find_matches.len() as f32 * RESULT + 40.0,
        }
    }

    pub(crate) fn over_nav_pane(&self) -> bool {
        self.chrome().nav > 0.0 && self.nav_list().contains(self.hover_pos.0, self.hover_pos.1)
    }

    pub(crate) fn scroll_nav_pane(&mut self, delta: f32) {
        self.nav_scroll = self.nav_start() - delta;
        self.nav_scroll = self.nav_start();
    }

    /// How far the list is scrolled. It may have become shorter since.
    pub(crate) fn nav_start(&self) -> f32 {
        let most = (self.nav_height() + 8.0 - self.nav_list().h).max(0.0);
        self.nav_scroll.clamp(0.0, most)
    }

    /// The frames of the pictures of pages that show.
    fn thumbs(&self) -> Vec<(usize, UiRect, f32)> {
        let list = self.nav_list();
        let mut y = list.y - self.nav_start();
        let mut out = Vec::new();
        for (n, page) in self.layout.pages.iter().enumerate() {
            let (dpi, w, h) = Self::thumb(page);
            if y > list.y + list.h {
                break;
            }
            if y + h + NUMBER > list.y {
                out.push((n, UiRect::new((NAV_PANE_W - w) * 0.5, y, w, h), dpi));
            }
            y += h + NUMBER;
        }
        out
    }

    /// The pages in the pane. They are drawn below everything else.
    pub(crate) fn thumb_draws(&self) -> Vec<PagePlace<'_>> {
        if self.chrome().nav <= 0.0 || self.nav_tab != NavTab::Pages {
            return Vec::new();
        }
        let list = self.nav_list();
        let place = |(n, r, dpi): (usize, UiRect, f32)| {
            let page: &LayoutPage = &self.layout.pages[n];
            let top = r.y.max(list.y);
            let bottom = (r.y + r.h).min(list.y + list.h);
            PagePlace {
                page: &page.display_list,
                x: r.x,
                y: r.y,
                dpi,
                clip: Some([r.x, top, r.w, (bottom - top).max(0.0)]),
            }
        };
        self.thumbs().into_iter().map(place).collect()
    }

    pub(crate) fn go_to_page(&mut self, page: usize) {
        let first = self.layout.pages.get(page).and_then(|p| {
            let line = p.editable_lines().next()?;
            Some((line.line.para_id, line.line.byte_start))
        });
        if let Some((para, at)) = first {
            self.doc.selection = kata_model::Selection::caret(kata_model::DocPos::body(para, at));
            self.pending_run_props = None;
        }
        self.show_place(page, kata_primitives::Twip(500));
    }

    pub(crate) fn go_to_match(&mut self, n: usize) {
        if n < self.find_matches.len() {
            self.find_active_idx = n;
            self.select_active_find_match();
        }
    }

    /// The heading that the cursor is below.
    fn heading_here(&self, headings: &[NodeId]) -> Option<usize> {
        let all = self.doc.ordered_paragraph_ids();
        let place = |id: &NodeId| all.iter().position(|p| p == id);
        let here = place(&self.doc.selection.head.paragraph)?;
        headings
            .iter()
            .rposition(|h| place(h).is_some_and(|p| p <= here))
    }
}

/// `below` gets what lies under the pictures of pages.
pub(crate) fn draw_nav_pane(
    paint: &mut Paint<'_>,
    below: &mut Vec<UiDrawCmd>,
    ctrl: &AppController,
) {
    let pal = paint.pal;
    let list = ctrl.nav_list();
    let pane = UiRect::new(0.0, list.y - HEAD, list.w, list.h + HEAD);
    let ground = UiDrawCmd::FillRect {
        x: pane.x,
        y: pane.y,
        w: pane.w,
        h: pane.h,
        color: pal.panel_bg,
    };
    if ctrl.nav_tab == NavTab::Pages {
        below.push(ground);
        // Pictures end below the tabs.
        paint.fill(
            UiRect::new(0.0, pane.y, pane.w, HEAD - 4.0),
            0.0,
            pal.panel_bg,
        );
    } else {
        paint.cmds.push(ground);
    }
    let edge = pane.w - 0.5;
    paint.line((edge, pane.y), (edge, pane.y + pane.h), 1.0, pal.divider);
    paint.write((14.0, pane.y + 24.0), 13.0, true, pal.text, "Navigation");
    let close = UiRect::new(pane.w - 28.0, pane.y + 8.0, 20.0, 20.0);
    if paint.over(close) {
        paint.fill(close, 4.0, pal.hover_bg);
    }
    paint.write(
        (close.x + 6.0, close.y + 14.5),
        12.0,
        true,
        pal.text_muted,
        "x",
    );
    paint.hit(
        close,
        WidgetAction::ToggleNavigationPane,
        "Close Navigation Pane",
    );

    let mut x = 14.0;
    for (tab, name) in [
        (NavTab::Headings, "Headings"),
        (NavTab::Pages, "Pages"),
        (NavTab::Results, "Results"),
    ] {
        let on = ctrl.nav_tab == tab;
        let w = paint.width(name, 11.0, true);
        let color = if on { pal.accent } else { pal.text_muted };
        paint.write((x, pane.y + 46.0), 11.0, on, color, name);
        if on {
            paint.line((x, pane.y + 52.0), (x + w, pane.y + 52.0), 2.0, pal.accent);
        }
        let r = UiRect::new(x - 6.0, pane.y + 32.0, w + 12.0, 22.0);
        paint.hit(r, WidgetAction::NavTab(tab), "");
        x += w + 20.0;
    }

    paint.cmds.push(UiDrawCmd::PushClip {
        x: list.x,
        y: list.y,
        w: list.w,
        h: list.h,
    });
    match ctrl.nav_tab {
        NavTab::Headings => draw_headings(paint, ctrl, list),
        NavTab::Pages => draw_thumbs(paint, ctrl, list),
        NavTab::Results => draw_results(paint, ctrl, list),
    }
    paint.cmds.push(UiDrawCmd::PopClip);
}

/// A row that can be clicked, cut to what shows of the list.
fn row_hit(
    paint: &mut Paint<'_>,
    list: UiRect,
    r: UiRect,
    action: WidgetAction,
    tip: &'static str,
) {
    let top = r.y.max(list.y);
    let bottom = (r.y + r.h).min(list.y + list.h);
    if bottom - top > 2.0 {
        paint.hit(UiRect::new(r.x, top, r.w, bottom - top), action, tip);
    }
}

fn draw_headings(paint: &mut Paint<'_>, ctrl: &AppController, list: UiRect) {
    let pal: WordPalette = paint.pal;
    let headings = ctrl.navigation_headings();
    if headings.is_empty() {
        let about = "Give headings a heading style and they show here.";
        paint.write_lines((14.0, list.y + 14.0), list.w - 28.0, pal.text_muted, about);
        return;
    }
    let ids: Vec<NodeId> = headings.iter().map(|h| h.paragraph).collect();
    let here = ctrl.heading_here(&ids);
    let mut y = list.y - ctrl.nav_start();
    for (n, h) in headings.iter().enumerate() {
        let r = UiRect::new(8.0, y, list.w - 16.0, ROW - 2.0);
        y += ROW;
        if r.y + r.h < list.y || r.y > list.y + list.h {
            continue;
        }
        let on = here == Some(n);
        if on || paint.over(r) {
            paint.fill(r, 4.0, if on { pal.active_bg } else { pal.hover_bg });
        }
        let indent = f32::from(h.level.min(6)) * 12.0;
        let title = if h.title.trim().is_empty() {
            "(Untitled Heading)"
        } else {
            &h.title
        };
        let bold = h.level == 0;
        let title = paint.fitted(title, r.w - indent - 16.0, 11.5, bold);
        let color = if on { pal.accent } else { pal.text };
        let at = (r.x + 8.0 + indent, r.y + 17.0);
        paint.write(at, 11.5, bold, color, &title);
        let action = WidgetAction::JumpToHeading(h.paragraph);
        row_hit(paint, list, r, action, "Jump to heading");
    }
}

fn draw_thumbs(paint: &mut Paint<'_>, ctrl: &AppController, list: UiRect) {
    let pal = paint.pal;
    let here = ctrl.page_in_view();
    for (n, r, _) in ctrl.thumbs() {
        let on = n == here;
        let (width, color) = if on {
            (2.5, pal.accent)
        } else {
            (1.0, pal.border)
        };
        paint.outline(
            UiRect::new(r.x - 1.0, r.y, r.w + 2.0, r.h + 1.0),
            1.0,
            width,
            color,
        );
        let number = (n + 1).to_string();
        let x = r.x + (r.w - paint.width(&number, 11.0, on)) * 0.5;
        let color = if on { pal.accent } else { pal.text };
        paint.write((x, r.y + r.h + 16.0), 11.0, on, color, &number);
        row_hit(paint, list, r, WidgetAction::GoToPage(n), "Go to this page");
    }
}

fn draw_results(paint: &mut Paint<'_>, ctrl: &AppController, list: UiRect) {
    let pal = paint.pal;
    let mut y = list.y - ctrl.nav_start();
    let count = ctrl.find_matches.len();
    let search = UiRect::new(12.0, y + 2.0, list.w - 24.0, 24.0);
    let action = WidgetAction::OpenFind {
        with_replace: false,
    };
    let label = if ctrl.find_query.is_empty() {
        "Search the document...".to_string()
    } else {
        let what = if count == 1 { "result" } else { "results" };
        format!("{count} {what} for \"{}\"", ctrl.find_query)
    };
    let label = paint.fitted(&label, search.w - 16.0, 11.0, false);
    let color = if paint.over(search) {
        pal.hover_bg
    } else {
        pal.input_bg
    };
    paint.fill(search, 4.0, color);
    paint.outline(search, 4.0, 1.0, pal.border);
    let at = (search.x + 8.0, search.y + 16.0);
    paint.write(at, 11.0, false, pal.text, &label);
    row_hit(paint, list, search, action, "Find in Document (Ctrl+F)");
    y += 34.0;
    for (n, m) in ctrl.find_matches.iter().enumerate() {
        let r = UiRect::new(8.0, y, list.w - 16.0, RESULT - 4.0);
        y += RESULT;
        if r.y + r.h < list.y || r.y > list.y + list.h {
            continue;
        }
        let on = n == ctrl.find_active_idx;
        if on || paint.over(r) {
            paint.fill(r, 4.0, if on { pal.active_bg } else { pal.hover_bg });
        }
        let text = ctrl
            .doc
            .paragraph(m.paragraph)
            .map(kata_model::Paragraph::plain_text);
        let text = text.unwrap_or_default();
        // Pictures and fields count in the text but have no letters of their own.
        let fits = text.is_char_boundary(m.start) && text.get(m.start..m.end).is_some();
        let (before, word, after) = if fits {
            around(&text, m.start, m.end)
        } else {
            (String::new(), m.matched_text.clone(), String::new())
        };
        let mut x = r.x + 8.0;
        for (part, bold) in [(before, false), (word, true), (after, false)] {
            let room = r.x + r.w - 6.0 - x;
            if room > 8.0 && !part.is_empty() {
                let part = paint.fitted(&part, room, 11.5, bold);
                let color = if bold { pal.accent } else { pal.text };
                paint.write((x, r.y + 16.0), 11.5, bold, color, &part);
                x += paint.width(&part, 11.5, bold);
            }
        }
        let place = ctrl
            .layout
            .caret_rect(kata_model::DocPos::body(m.paragraph, m.start));
        if let Some((page, _)) = place {
            let page = format!("Page {}", page + 1);
            paint.write((r.x + 8.0, r.y + 33.0), 10.0, false, pal.text_muted, &page);
        }
        row_hit(
            paint,
            list,
            r,
            WidgetAction::GoToMatch(n),
            "Go to this place",
        );
    }
}

/// Grey that can be seen on paper of any color.
pub(crate) const GRID: Color = Color::rgba(0x80, 0x88, 0x98, 70);
