//! Views that lay the text out for the screen: Web Layout, Draft, Read Mode and the Immersive
//! Reader.
//!
//! They show a changed copy of the document with the same paragraphs in it, as the outline does.
//! The cursor and all commands work on the document itself.

use kata_layout::{DrawCommand, LayoutConfig, LayoutEngine, LayoutPage, LayoutSnapshot, Paint};
use kata_model::{
    AnchorRelH, AnchorRelV, CellBorders, DocPos, Document, InlineKind, LineSpacing, NotePlace,
    PageTextDirection, SectionBreakType, SectionProps, Selection, WrapMode,
};
use kata_primitives::{Color, Emu, Line240, RectTwip, Twip};
use kata_render::UiDrawCmd;
use serde::{Deserialize, Serialize};

use crate::commands::WordCommand;
use crate::commands::extra::contrast;
use crate::controller::{AppController, Modifiers, UiKey, UiTheme, ViewMode};
use crate::page_view::{READ_BAR_H, ViewCommand};
use crate::paint::Paint as Painter;
use crate::widgets::{TITLE_BAR_H, UiRect, WidgetAction};

/// Text that has no end is cut into pieces of this height.
const PIECE: i32 = 200_000;
/// Room above and below a page to turn.
const EDGE: f32 = 8.0;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColumnWidth {
    Narrow,
    #[default]
    Normal,
    Wide,
}

impl ColumnWidth {
    /// The text in pixels at 100 %.
    fn px(self) -> f32 {
        match self {
            Self::Narrow => 340.0,
            Self::Normal => 560.0,
            Self::Wide => 860.0,
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PaperColor {
    #[default]
    White,
    Sepia,
    Dark,
}

impl PaperColor {
    pub(crate) fn color(self) -> Color {
        match self {
            Self::White => Color::WHITE,
            Self::Sepia => Color::rgb(0xF4, 0xEC, 0xD8),
            Self::Dark => DARK,
        }
    }
}

const DARK: Color = Color::rgb(0x26, 0x26, 0x28);

/// How the user likes to read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReadingOptions {
    /// Pages made for the screen, or else the printed ones.
    pub pages: bool,
    pub width: ColumnWidth,
    pub color: PaperColor,
    /// More room between letters, words and lines
    pub spacing: bool,
    /// Points between syllables
    pub syllables: bool,
    /// How many lines are not dimmed; 0 for all.
    pub lines: u8,
    /// From -5 to 5
    pub speed: i8,
    /// Empty for the usual one.
    pub voice: String,
}

impl Default for ReadingOptions {
    fn default() -> Self {
        Self {
            pages: true,
            width: ColumnWidth::Normal,
            color: PaperColor::White,
            spacing: false,
            syllables: false,
            lines: 0,
            speed: 0,
            voice: String::new(),
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ReadCommand {
    Width(ColumnWidth),
    Color(PaperColor),
    Pages(bool),
    Spacing,
    Syllables,
    Lines(u8),
}

/// What the layout of the screen depends on besides the document.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ViewKey {
    mode: ViewMode,
    size: (i32, i32),
    zoom: u32,
    options: Option<ReadingOptions>,
    dark: bool,
}

/// The place that the text gets.
struct Sheet {
    width: Twip,
    height: Twip,
    side: Twip,
    top: Twip,
}

fn for_screen(
    source: Document,
    sheet: &Sheet,
    mode: ViewMode,
    options: &ReadingOptions,
) -> Document {
    let mut doc = source;
    let text_w = Twip(sheet.width.0 - 2 * sheet.side.0);
    let reads = matches!(mode, ViewMode::Read | ViewMode::Immersive);
    for section in &mut doc.sections {
        let old = &section.props;
        // Draft shows lines as long as on paper.
        let (width, side) = if mode == ViewMode::Draft {
            let text = old.page_width.0 - old.margin_left.0 - old.margin_right.0 - old.gutter.0;
            let columns = i32::from(old.columns.max(1));
            let gaps = old.column_spacing.0 * (columns - 1);
            let text = ((text - gaps) / columns).max(1_440);
            (Twip(text + 2 * sheet.side.0), sheet.side)
        } else {
            (sheet.width, sheet.side)
        };
        section.props = SectionProps {
            page_width: width,
            page_height: sheet.height,
            margin_top: sheet.top,
            margin_bottom: sheet.top,
            margin_left: side,
            margin_right: side,
            gutter: Twip::ZERO,
            header_distance: Twip::ZERO,
            footer_distance: Twip::ZERO,
            text_direction: PageTextDirection::Horizontal,
            break_type: SectionBreakType::Continuous,
            different_first_page: false,
            different_odd_even: false,
            columns: 1,
            watermark: None,
            page_borders: CellBorders::default(),
            header_default: None,
            header_first: None,
            header_even: None,
            footer_default: None,
            footer_first: None,
            footer_even: None,
            line_numbers: None,
            grid: None,
            ..section.props.clone()
        };
    }
    if reads {
        doc.settings.page_color = None;
    }
    let most_h = Twip((sheet.height.0 - 2 * sheet.top.0).max(1_440));
    for p in doc.paragraphs.values_mut() {
        p.props.page_break_before = Some(false);
        for run in &mut p.runs {
            match &mut run.content {
                InlineKind::PageBreak | InlineKind::ColumnBreak => {
                    run.content = InlineKind::SoftBreak;
                }
                InlineKind::InlineImage { width, height, .. } if reads => {
                    let most = (Emu::from_twip(text_w).0, Emu::from_twip(most_h).0);
                    let part = (most.0 as f64 / width.0.max(1) as f64)
                        .min(most.1 as f64 / height.0.max(1) as f64);
                    if part < 1.0 {
                        width.0 = (width.0 as f64 * part) as i64;
                        height.0 = (height.0 as f64 * part) as i64;
                    }
                }
                _ => {}
            }
            if mode == ViewMode::Immersive && options.spacing {
                let own = run.props.spacing.unwrap_or(Twip::ZERO);
                run.props.spacing = Some(Twip(own.0 + 40));
            }
        }
        if mode == ViewMode::Immersive && options.spacing {
            p.props.line_spacing = Some(LineSpacing::Auto(Line240(456)));
        }
    }
    if reads {
        for table in doc.tables.values_mut() {
            let wide = |r: &kata_model::TableRow| {
                r.cells
                    .iter()
                    .filter_map(|c| c.width)
                    .map(|w| w.0)
                    .sum::<i32>()
            };
            let widest = table.rows.iter().map(wide).max().unwrap_or(0);
            if widest > text_w.0 {
                for cell in table.rows.iter_mut().flat_map(|r| &mut r.cells) {
                    if let Some(w) = &mut cell.width {
                        w.0 = (i64::from(w.0) * i64::from(text_w.0) / i64::from(widest)) as i32;
                    }
                }
            }
        }
    }
    if mode == ViewMode::Draft {
        doc.floats.clear();
    }
    if sheet.height.0 == PIECE {
        doc.settings.footnotes.place = NotePlace::Closer;
    }
    if reads {
        for float in doc.floats.values_mut().filter(|f| f.group.is_none()) {
            let over = matches!(
                float.wrap_mode,
                WrapMode::BehindText | WrapMode::InFrontOfText
            );
            if float.width > text_w {
                let high = i64::from(float.height.0) * i64::from(text_w.0);
                float.height = Twip((high / i64::from(float.width.0.max(1))) as i32);
                float.width = text_w;
            }
            float.rel_h = AnchorRelH::Column;
            float.x_offset = if over {
                Twip(float.x_offset.0.clamp(0, text_w.0 - float.width.0))
            } else {
                Twip((text_w.0 - float.width.0) / 2)
            };
            if !over || float.rel_v != AnchorRelV::Paragraph {
                float.y_offset = Twip::ZERO;
            }
            float.rel_v = AnchorRelV::Paragraph;
            if !over {
                float.wrap_mode = WrapMode::TopAndBottom;
            }
        }
    }
    doc.mark_all_dirty();
    doc
}

/// Puts pages on paper of another color. Text that could not be read on it becomes lighter.
pub(crate) fn tint(page: &mut LayoutPage, paper: Color) {
    let mut shaded: Vec<(RectTwip, Color)> = Vec::new();
    let inside = |r: &RectTwip, x: Twip, y: Twip| {
        x >= r.x && x <= r.x + r.width && y >= r.y && y <= r.y + r.height
    };
    let readable = |color: &mut Color, ground: Color| {
        if contrast(*color, ground) < 3.0 {
            let light = contrast(Color::WHITE, ground) > contrast(Color::BLACK, ground);
            // The other end of the scale in the same color, never quite white or black
            let turn = |v: u8| {
                let v = 255 - v;
                if light { v.max(0xD8) } else { v.min(0x30) }
            };
            *color = Color::rgba(turn(color.r), turn(color.g), turn(color.b), color.a);
        }
    };
    for (n, command) in page.display_list.commands.iter_mut().enumerate() {
        match command {
            DrawCommand::FillRect { color, .. } if n == 0 => *color = paper,
            DrawCommand::FillRect { rect, color } => {
                if rect.height.0 > 60 && rect.width.0 > 60 {
                    if color.a > 200 {
                        shaded.push((*rect, *color));
                    }
                } else {
                    readable(color, paper);
                }
            }
            DrawCommand::StrokeLine { color, .. }
            | DrawCommand::DrawPath {
                paint: Paint::Solid(color),
                stroke: Some(_),
                ..
            } => readable(color, paper),
            DrawCommand::DrawGlyphRun {
                color,
                origin_x,
                baseline_y,
                ..
            } => {
                let (x, y) = (Twip(origin_x.0 + 20), Twip(baseline_y.0 - 40));
                let ground = shaded.iter().rev().find(|(r, _)| inside(r, x, y));
                readable(color, ground.map_or(paper, |g| g.1));
            }
            _ => {}
        }
    }
}

impl AppController {
    fn pages_shown(&self) -> String {
        let canvas = self.active_part().canvas;
        let all = self.layout.pages.len();
        let shows = |r: &[f32; 4]| {
            let middle = r[0] + r[2] * 0.5;
            middle > canvas.x && middle < canvas.x + canvas.w
        };
        let rects = self.page_rects();
        let mut shown = rects.iter().filter(|(_, r)| shows(r)).map(|p| p.0 + 1);
        let first = shown.next().unwrap_or(1);
        match shown.next_back() {
            Some(last) if self.turns_pages() => format!("Pages {first}-{last} of {all}"),
            _ if self.turns_pages() => format!("Page {first} of {all}"),
            _ => format!("Page {} of {all}", self.page_in_view() + 1),
        }
    }

    fn sheet(&self) -> Option<Sheet> {
        let area = self.page_area();
        let dpi = self.effective_dpi();
        let twip = |px: f32| Twip::from_px_f32(px, dpi);
        let zoom = self.page_scale();
        let text = (self.settings.reading.width.px() * zoom).max(120.0);
        Some(match self.view_mode {
            ViewMode::WebLayout => Sheet {
                width: twip(area.w - 40.0).max(Twip(2_880)),
                height: Twip(PIECE),
                side: Twip(200),
                top: Twip::ZERO,
            },
            ViewMode::Draft => Sheet {
                width: Twip(12_240),
                height: Twip(PIECE),
                side: Twip(300),
                top: Twip::ZERO,
            },
            ViewMode::Immersive => {
                let wide = (area.w - 40.0).max(160.0);
                Sheet {
                    width: twip(wide),
                    height: Twip(PIECE),
                    side: twip(((wide - text) * 0.5).max(16.0)),
                    top: Twip::ZERO,
                }
            }
            ViewMode::Read if self.settings.reading.pages => {
                let (_, wide) = self.read_columns(area.w);
                Sheet {
                    width: twip(wide),
                    height: twip((area.h - 2.0 * EDGE).max(120.0)),
                    side: twip(((wide - text) * 0.5).max(28.0)),
                    top: twip(28.0),
                }
            }
            _ => return None,
        })
    }

    /// How many pages stand side by side in Read Mode, and their width.
    pub(crate) fn read_columns(&self, wide: f32) -> (usize, f32) {
        let zoom = self.page_scale();
        let need = self.settings.reading.width.px() * zoom + 56.0;
        let room = wide - 40.0;
        let gap = Self::PAGE_GAP_PX;
        // Nobody reads four columns at once.
        let count = (((room + gap) / (need + gap)) as usize).clamp(1, 3);
        (count, (room - gap * (count - 1) as f32) / count as f32)
    }

    fn view_key(&self) -> ViewKey {
        let dark = self.theme == UiTheme::DarkPage;
        let needs_size = self.sheet().is_some() && self.view_mode != ViewMode::Draft;
        let area = self.page_area();
        ViewKey {
            mode: self.view_mode,
            size: if needs_size {
                (area.w as i32, area.h as i32)
            } else {
                (0, 0)
            },
            zoom: if needs_size {
                (self.page_scale() * 1_000.0).round() as u32
            } else {
                0
            },
            options: self.is_reading().then(|| self.settings.reading.clone()),
            dark,
        }
    }

    /// Lays the text out anew if the window, the zoom or the options are not what they were.
    pub(crate) fn refit_view(&mut self) {
        if self.view_mode == ViewMode::Outline || self.view_key() == self.shown_key {
            return;
        }
        let middle = self.place_in_view();
        self.rebuild_view();
        if let Some(pos) = middle {
            self.show_pos(pos);
        }
    }

    /// Makes the pages of the view from the printed ones.
    pub(crate) fn rebuild_view(&mut self) {
        // Colors were changed in the pages themselves.
        let clean = self.layout_engine.layout_incremental(&self.doc);
        if let Ok(pages) = clean {
            self.layout = pages;
            self.print_layout = None;
            self.lay_out_view();
            self.tint_pages();
        }
        self.clamp_scroll();
    }

    /// The first text that shows.
    pub(crate) fn place_in_view(&self) -> Option<DocPos> {
        let canvas = self.active_part().canvas;
        let dpi = self.effective_dpi();
        let rects = self.page_rects();
        let shown = rects.iter().filter(|(_, r)| canvas.shows(*r));
        for (n, [_, top, ..]) in shown {
            let from = Twip::from_px_f32((canvas.y - top).max(0.0), dpi);
            let page = &self.layout.pages[*n];
            let vertical = || page.vertical_text()?.lines.first();
            let line = page.body_lines().find(|l| l.y >= from);
            if let Some(line) = line.or_else(vertical) {
                return Some(DocPos::body(line.line.para_id, line.line.byte_start));
            }
        }
        None
    }

    pub(crate) fn show_pos(&mut self, pos: DocPos) {
        if let Some((page, rect)) = self.layout.caret_rect(pos) {
            if self.view_mode == ViewMode::Read {
                self.show_spread_of(page);
            } else {
                self.show_place(page, rect.y);
            }
        }
    }

    pub(crate) fn lay_out_for_screen(&mut self) {
        let Some(sheet) = self.sheet() else {
            self.print_layout = None;
            return;
        };
        let copy = self.doc.copy_for_view();
        let doc = for_screen(copy, &sheet, self.view_mode, &self.settings.reading);
        // Paragraphs that are as before are not laid out again.
        let fonts = self.layout_engine.fonts_arc();
        let engine = self.view_engine.take();
        let engine = engine.filter(|e| std::sync::Arc::ptr_eq(&e.fonts_arc(), &fonts));
        let mut engine =
            engine.unwrap_or_else(|| LayoutEngine::new(fonts, LayoutConfig::default()));
        let view = engine.layout_incremental(&doc);
        self.view_engine = Some(engine);
        let Ok(mut view) = view else {
            self.print_layout = None;
            return;
        };
        if self.view_mode != ViewMode::Read {
            let last = view.pages.len().saturating_sub(1);
            for (n, page) in view.pages.iter_mut().enumerate() {
                cut_page(
                    std::sync::Arc::make_mut(page),
                    Twip(if n == last { 900 } else { 0 }),
                );
            }
        }
        let head = self.doc.selection.head;
        if !self.is_reading() && view.caret_rect(head).is_none() {
            // Text in a place that this view does not show.
            self.view_mode = ViewMode::PrintLayout;
            self.print_layout = None;
            return;
        }
        let pages: LayoutSnapshot = std::mem::replace(&mut self.layout, view);
        self.print_layout = Some(pages);
    }

    pub(crate) fn tint_pages(&mut self) {
        self.shown_key = self.view_key();
        let paper = if self.is_reading() {
            self.settings.reading.color.color()
        } else if self.theme == UiTheme::DarkPage {
            DARK
        } else {
            return;
        };
        if paper != Color::WHITE {
            // The colors are only for the screen.
            if self.print_layout.is_none() {
                self.print_layout = Some(self.layout.clone());
            }
            for page in &mut self.layout.pages {
                tint(std::sync::Arc::make_mut(page), paper);
            }
        }
    }

    /// Views that show text without edges of pages.
    pub(crate) fn is_seamless(&self) -> bool {
        matches!(
            self.view_mode,
            ViewMode::WebLayout | ViewMode::Draft | ViewMode::Immersive
        )
    }

    /// What is behind the text where there are no pages.
    pub(crate) fn ground(&self) -> Option<Color> {
        if self.is_reading() {
            return Some(self.settings.reading.color.color());
        }
        self.is_seamless().then(|| {
            if self.theme == UiTheme::DarkPage {
                DARK
            } else {
                self.doc.settings.page_color.unwrap_or(Color::WHITE)
            }
        })
    }

    pub(crate) fn caret_color(&self) -> Color {
        let page = self.doc.settings.page_color.unwrap_or(Color::WHITE);
        let ground = match self.ground() {
            Some(color) => color,
            None if self.theme == UiTheme::DarkPage => DARK,
            None => page,
        };
        if contrast(Color::BLACK, ground) > contrast(Color::WHITE, ground) {
            Color::BLACK
        } else {
            Color::WHITE
        }
    }

    pub(crate) fn run_read_command(&mut self, command: ReadCommand) {
        let options = &mut self.settings.reading;
        match command {
            ReadCommand::Width(width) => options.width = width,
            ReadCommand::Color(color) => options.color = color,
            ReadCommand::Pages(on) => options.pages = on,
            ReadCommand::Spacing => options.spacing = !options.spacing,
            ReadCommand::Syllables => options.syllables = !options.syllables,
            ReadCommand::Lines(count) => options.lines = count,
        }
        self.save_settings();
        if !self.is_reading() {
            let mode = match command {
                ReadCommand::Pages(_) | ReadCommand::Width(_) | ReadCommand::Color(_) => {
                    ViewMode::Read
                }
                _ => ViewMode::Immersive,
            };
            self.set_view(mode);
        }
        if let ReadCommand::Lines(1..) = command
            && let Some(pos) = self.place_in_view()
        {
            self.doc.selection = Selection::caret(pos);
        }
        self.refit_view();
    }

    /// Keys while reading. Nothing is typed into the document.
    pub(crate) fn press_while_reading(&mut self, key: UiKey, mods: Modifiers) -> bool {
        if mods.primary() || mods.alt {
            return match key {
                UiKey::Char(c) => !matches!(
                    c.to_ascii_lowercase(),
                    'a' | 'c' | 'f' | 'p' | 's' | 'o' | 'n' | 'w' | 'm' | ' ' | 'h'
                ),
                UiKey::Backspace | UiKey::Delete | UiKey::Enter | UiKey::Tab => true,
                _ => false,
            };
        }
        let turns = self.view_mode == ViewMode::Read;
        match key {
            UiKey::Escape => self.set_view(ViewMode::PrintLayout),
            UiKey::PageDown | UiKey::Space | UiKey::Right | UiKey::Down | UiKey::Enter if turns => {
                self.turn_page(1);
            }
            UiKey::PageUp | UiKey::Left | UiKey::Up | UiKey::Backspace if turns => {
                self.turn_page(-1);
            }
            UiKey::Home if turns => self.show_spread_of(0),
            UiKey::End if turns => {
                self.show_spread_of(self.layout.pages.len().saturating_sub(1));
            }
            UiKey::Space => {
                let step = self.active_part().canvas.h - 60.0;
                self.scroll_pages(-step, false);
            }
            // The cursor moves the lines that show.
            UiKey::Up
            | UiKey::Down
            | UiKey::PageUp
            | UiKey::PageDown
            | UiKey::Home
            | UiKey::End
            | UiKey::Left
            | UiKey::Right
            | UiKey::F(_) => return false,
            _ => {}
        }
        true
    }

    // --- Drawing ---

    /// The rows of the bar: label, whether it is on, action and hint.
    fn bar_items(&self) -> Vec<Vec<(String, bool, WidgetAction, &'static str)>> {
        let options = &self.settings.reading;
        let read = |c| WidgetAction::Word(WordCommand::Read(c));
        let item = |label: &str, on: bool, action: WidgetAction, tip: &'static str| {
            (label.to_string(), on, action, tip)
        };
        let width = |w, label: &str| {
            item(
                label,
                options.width == w,
                read(ReadCommand::Width(w)),
                "Width of the text",
            )
        };
        let color = |c, label: &str| {
            item(
                label,
                options.color == c,
                read(ReadCommand::Color(c)),
                "Color of the page",
            )
        };
        let mut out = vec![vec![item(
            "Close",
            false,
            WidgetAction::SetViewMode(ViewMode::PrintLayout),
            "Back to editing (Esc)",
        )]];
        if self.view_mode == ViewMode::Read {
            let turn = |by| WidgetAction::Word(WordCommand::Look(ViewCommand::Turn(by)));
            out.push(vec![
                item("\u{2190}", false, turn(-1), "Page before (Page Up)"),
                item("\u{2192}", false, turn(1), "Next page (Page Down)"),
            ]);
            out.push(vec![
                item(
                    "Columns",
                    options.pages,
                    read(ReadCommand::Pages(true)),
                    "Pages made for this window",
                ),
                item(
                    "Paper",
                    !options.pages,
                    read(ReadCommand::Pages(false)),
                    "Pages as they are printed",
                ),
            ]);
        }
        if self.view_mode == ViewMode::Immersive || options.pages {
            out.push(vec![
                width(ColumnWidth::Narrow, "Narrow"),
                width(ColumnWidth::Normal, "Normal"),
                width(ColumnWidth::Wide, "Wide"),
            ]);
        }
        out.push(vec![
            color(PaperColor::White, "White"),
            color(PaperColor::Sepia, "Sepia"),
            color(PaperColor::Dark, "Dark"),
        ]);
        if self.view_mode == ViewMode::Immersive {
            out.push(vec![
                item(
                    "Text Spacing",
                    options.spacing,
                    read(ReadCommand::Spacing),
                    "More room between letters and lines",
                ),
                item(
                    "Syllables",
                    options.syllables,
                    read(ReadCommand::Syllables),
                    "Points between syllables",
                ),
            ]);
            let lines = |n: u8, label: &str| {
                item(
                    label,
                    options.lines == n,
                    read(ReadCommand::Lines(n)),
                    "How many lines are not dimmed. The arrow keys move them",
                )
            };
            out.push(vec![
                lines(0, "All Lines"),
                lines(1, "1"),
                lines(3, "3"),
                lines(5, "5"),
            ]);
        }
        out.push(vec![item(
            "Read Aloud",
            self.aloud.is_some(),
            WidgetAction::Word(WordCommand::Aloud(crate::read_aloud::AloudCommand::Toggle)),
            "Have the text read to you",
        )]);
        out
    }

    /// The line with the cursor and those that show with it, as numbers of the page and frames.
    fn focus_lines(&self) -> Option<(usize, Twip, Twip)> {
        let count = usize::from(self.settings.reading.lines);
        if self.view_mode != ViewMode::Immersive || count == 0 {
            return None;
        }
        let (page, caret) = self.layout.caret_rect(self.doc.selection.head)?;
        let middle = caret.y.0 + caret.height.0 / 2;
        let mut lines: Vec<(i32, i32)> = self
            .layout
            .pages
            .get(page)?
            .body_lines()
            .map(|l| (l.y.0, l.y.0 + l.line.height.0))
            .collect();
        lines.sort_unstable();
        lines.dedup();
        let at = lines.iter().position(|l| l.0 <= middle && middle <= l.1)?;
        let last = (at + count - 1).min(lines.len() - 1);
        Some((page, Twip(lines[at].0), Twip(lines[last].1)))
    }
}

/// Ends a page a little below its last line.
pub(crate) fn cut_page(page: &mut LayoutPage, room: Twip) {
    let lines = page
        .lines
        .iter()
        .chain(&page.table_lines)
        .chain(&page.note_lines);
    let bottom = lines.map(|l| l.y.0 + l.line.height.0);
    let tables = page.tables.iter().map(|t| t.y.0 + t.height.0);
    let floats = page.floats.iter().map(|f| f.rect.y.0 + f.rect.height.0);
    let bottom = bottom.chain(tables).chain(floats).max().unwrap_or(0);
    let height = Twip((bottom + room.0).clamp(600, PIECE.max(page.height.0)));
    page.height = height;
    page.display_list.height = height;
    if let Some(DrawCommand::FillRect { rect, .. }) = page.display_list.commands.first_mut() {
        rect.height = height;
    }
}

pub(crate) fn draw_read_bar(paint: &mut Painter<'_>, ctrl: &AppController) {
    if !ctrl.is_reading() || ctrl.full_screen {
        return;
    }
    let pal = paint.pal;
    let wide = ctrl.viewport_width as f32;
    let bar = UiRect::new(0.0, TITLE_BAR_H, wide, READ_BAR_H);
    paint.fill(bar, 0.0, pal.chrome_bg);
    let bottom = bar.y + bar.h - 0.5;
    paint.line((0.0, bottom), (wide, bottom), 1.0, pal.divider);
    let mut x = 12.0;
    for group in ctrl.bar_items() {
        for (label, on, action, tip) in group {
            let w = paint.width(&label, 11.5, on) + 18.0;
            let r = UiRect::new(x, bar.y + 6.0, w, 24.0);
            if on || paint.over(r) {
                paint.fill(r, 4.0, if on { pal.active_bg } else { pal.hover_bg });
            }
            let color = if on { pal.accent } else { pal.text };
            paint.write((x + 9.0, r.y + 16.0), 11.5, on, color, &label);
            paint.hit(r, action, tip);
            x += w + 2.0;
        }
        paint.line(
            (x + 5.0, bar.y + 9.0),
            (x + 5.0, bar.y + 27.0),
            1.0,
            pal.divider,
        );
        x += 11.0;
    }
    if ctrl.view_mode == ViewMode::Read {
        let place = ctrl.pages_shown();
        let w = paint.width(&place, 11.5, false);
        let at = (wide - w - 16.0, bar.y + 22.0);
        if at.0 > x {
            paint.write(at, 11.5, false, pal.text_muted, &place);
        }
    }
}

/// Marks over the text of the views in this file.
pub(crate) fn draw_reading_marks(
    out: &mut Vec<UiDrawCmd>,
    ctrl: &AppController,
    number: usize,
    page: &LayoutPage,
    [left, top, w, h]: [f32; 4],
    canvas: UiRect,
) {
    let dpi = ctrl.effective_dpi();
    if ctrl.view_mode == ViewMode::Draft {
        draw_page_ends(out, ctrl, number, page, [left, top, w, h]);
    }
    if ctrl.view_mode == ViewMode::Immersive && ctrl.settings.reading.syllables {
        for line in page.body_lines() {
            let y = top + (line.y + line.line.baseline).to_px_f32(dpi);
            if y < canvas.y - 40.0 || y > canvas.y + canvas.h + 40.0 {
                continue;
            }
            for span in &line.line.spans {
                draw_syllables(
                    out,
                    span,
                    left + (line.x + line.line.x_start).to_px_f32(dpi),
                    y,
                    dpi,
                );
            }
        }
    }
    if let Some((shown, from, to)) = ctrl.focus_lines() {
        let paper = ctrl.settings.reading.color.color();
        let color = Color::rgba(paper.r, paper.g, paper.b, 222);
        let mut dim = |from: f32, to: f32| {
            if to > from {
                out.push(UiDrawCmd::FillRect {
                    x: left,
                    y: from,
                    w,
                    h: to - from,
                    color,
                });
            }
        };
        if shown == number {
            dim(top, top + from.to_px_f32(dpi));
            dim(top + to.to_px_f32(dpi), top + h);
        } else {
            dim(top, top + h);
        }
    }
}

fn draw_syllables(
    out: &mut Vec<UiDrawCmd>,
    span: &kata_layout::LineSpan,
    left: f32,
    baseline: f32,
    dpi: f32,
) {
    let lang = span.props.lang.clone();
    let mut at = 0;
    for word in span.text.split(|c: char| !c.is_alphabetic()) {
        let start = word.as_ptr() as usize - span.text.as_ptr() as usize;
        at = at.max(start);
        if word.chars().count() < 4 {
            continue;
        }
        for cut in kata_layout::hyphenation::divide(word, &lang) {
            let place = span.byte_start + start + cut;
            let mut x = span.x;
            for glyph in &span.glyphs {
                if glyph.byte_start >= place {
                    break;
                }
                x += glyph.advance;
            }
            let size = 2.2;
            out.push(UiDrawCmd::FillRoundedRect {
                x: left + x.to_px_f32(dpi) - size * 0.5,
                y: baseline - f32::from(span.props.size.0) * 0.5 * dpi / 72.0 * 0.28,
                w: size,
                h: size,
                radius: size * 0.5,
                color: Color::rgb(0xC0, 0x50, 0x30),
            });
        }
    }
}

/// Dotted lines where a new page starts on paper.
fn draw_page_ends(
    out: &mut Vec<UiDrawCmd>,
    ctrl: &AppController,
    number: usize,
    page: &LayoutPage,
    [left, top, _, _]: [f32; 4],
) {
    let dpi = ctrl.effective_dpi();
    let mut section = 0;
    for sheet in &ctrl.print_pages().pages {
        let new_section = sheet.section_idx != section;
        section = sheet.section_idx;
        if sheet.page_index == 0 {
            continue;
        }
        let Some(first) = sheet.body_lines().next() else {
            continue;
        };
        let at = DocPos::body(first.line.para_id, first.line.byte_start);
        let Some((n, rect)) = ctrl.layout.caret_rect(at) else {
            continue;
        };
        if n != number {
            continue;
        }
        let y = top + rect.y.to_px_f32(dpi) - 2.0;
        let body = page.body_rect;
        let (from, to) = (
            left + body.x.to_px_f32(dpi),
            left + (body.x + body.width).to_px_f32(dpi),
        );
        let mut x = from;
        while x < to {
            for dy in if new_section { &[0.0, 3.0][..] } else { &[0.0] } {
                out.push(UiDrawCmd::StrokeLine {
                    x0: x,
                    y0: y + dy,
                    x1: (x + 2.0).min(to),
                    y1: y + dy,
                    width: 1.0,
                    color: Color::rgb(0x80, 0x80, 0x80),
                });
            }
            x += 5.0;
        }
    }
}
