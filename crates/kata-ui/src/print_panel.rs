//! The Print page of the File menu: settings on the left, a preview of the sheets on the right.

use kata_io::{PrintJobOptions, PrintPaper, Printer, Sides};
use kata_layout::{LayoutPage, LayoutSnapshot};
use kata_model::{
    Block, DocOp, DocPos, Document, MarkupDisplayMode, Paragraph, ParagraphProps, Run, RunProps,
    Selection, ToggleProp, Transaction,
};
use kata_primitives::{Color, NodeId, Twip};
use kata_render::UiDrawCmd;

use crate::controller::{AppController, Modifiers, UiKey};
use crate::forms::FormKind;
use crate::paint::{Choice, Paint, TEXT};
use crate::text_field::{FieldId, TextField};
use crate::widgets::{BACKSTAGE_RAIL_W, BackstageSection, UiRect, WidgetAction};

/// Which pages are printed.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PrintPages {
    All,
    Selection,
    Current,
    Custom,
    Odd,
    Even,
}

/// The drop-down lists of the page.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PrintList {
    Printer,
    Pages,
    Sides,
    Collate,
    Color,
    PerSheet,
    Paper,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PrintAction {
    Print,
    FindPrinters,
    ToggleList(PrintList),
    Printer(usize),
    Pages(PrintPages),
    Sides(Sides),
    Collate(bool),
    Color(bool),
    PerSheet(u8),
    /// Keeps the paper size of the document instead of fitting pages to the printer's paper.
    DocumentPaper(bool),
    Markup(bool),
    Copies(i32),
    Turn(i32),
    PageSetup,
}

/// What the print system said, from another thread because it can be slow.
#[derive(Debug)]
pub(crate) enum PrintNews {
    Printers(Result<Vec<Printer>, String>),
    Done {
        printer: String,
        result: Result<(), String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrinterList {
    Searching,
    Found(Vec<Printer>),
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct PrintPanel {
    /// The whole document, as it was when the page was opened.
    source: Document,
    /// What is printed: `source` with or without markup, or only the selected part of it.
    pub doc: Document,
    pub layout: LayoutSnapshot,
    /// Laid-out pages of `source` with the markup it shows, to not lay it out again.
    source_layout: Option<LayoutSnapshot>,
    pub printers: PrinterList,
    pub printer: usize,
    pub copies: TextField,
    pub collate: bool,
    pub pages: PrintPages,
    pub custom_pages: TextField,
    pub sides: Sides,
    pub color: bool,
    pub per_sheet: u8,
    pub document_paper: bool,
    pub markup: bool,
    /// The sheet in the preview.
    pub sheet: usize,
    pub open_list: Option<PrintList>,
    pub focus: Option<FieldId>,
    /// How far the settings are scrolled, in pixels.
    pub scroll: f32,
    pub message: Option<String>,
    pub sending: bool,
    current_page: usize,
    merged: bool,
}

const PER_SHEET: [u8; 6] = [1, 2, 4, 6, 9, 16];
const SETTINGS_W: f32 = 330.0;
const EDGE: f32 = 28.0;

/// The part of the page numbers like `1-3, 5, 8-` that exists, counted from 0.
pub fn parse_pages(text: &str, count: usize) -> Result<Vec<usize>, String> {
    let number = |text: &str| -> Result<usize, String> {
        let text = text.trim();
        let n = text.parse::<usize>().ok().filter(|n| *n > 0);
        let n = n.ok_or(format!("\u{201c}{text}\u{201d} is not a page number"))?;
        if n > count {
            return Err(match count {
                1 => "There is only 1 page".to_string(),
                _ => format!("There are only {count} pages"),
            });
        }
        Ok(n)
    };
    let mut pages = Vec::new();
    for part in text.split([',', ';']).map(str::trim) {
        if part.is_empty() {
            continue;
        }
        match part.split_once(['-', '\u{2013}']) {
            Some((from, to)) if !(from.trim().is_empty() && to.trim().is_empty()) => {
                let from = if from.trim().is_empty() {
                    1
                } else {
                    number(from)?
                };
                let to = if to.trim().is_empty() {
                    count
                } else {
                    number(to)?
                };
                if from <= to {
                    pages.extend((from..=to).map(|n| n - 1));
                } else {
                    pages.extend((to..=from).rev().map(|n| n - 1));
                }
            }
            _ => pages.push(number(part)? - 1),
        }
    }
    if pages.is_empty() {
        return Err("Enter page numbers, for example 1-3, 5".into());
    }
    Ok(pages)
}

/// A sheet of paper on the screen and the pages on it: number, left, top and dots per inch.
pub(crate) struct SheetPreview {
    pub sheet: UiRect,
    pub pages: Vec<(usize, f32, f32, f32)>,
}

fn preview_area(vw: f32, vh: f32) -> Option<UiRect> {
    let left = BACKSTAGE_RAIL_W + SETTINGS_W;
    let area = UiRect::new(left + 24.0, 24.0, vw - left - 48.0, vh - 84.0);
    (area.w > 80.0 && area.h > 80.0).then_some(area)
}

impl PrintPanel {
    pub(crate) fn new(source: Document, layout: Option<LayoutSnapshot>, merged: bool) -> Self {
        let marked = has_markup(&source);
        let shows_markup = matches!(
            source.markup_mode,
            MarkupDisplayMode::AllMarkup | MarkupDisplayMode::SimpleMarkup
        );
        let caret = source.selection.head;
        let place = layout.as_ref().and_then(|l| l.caret_rect(caret));
        Self {
            doc: source.clone(),
            layout: layout.clone().unwrap_or_else(|| LayoutSnapshot {
                revision: source.revision,
                pages: Vec::new(),
                fuel_used: 0,
            }),
            source,
            source_layout: layout,
            printers: PrinterList::Searching,
            printer: 0,
            copies: TextField::new("1"),
            collate: true,
            pages: PrintPages::All,
            custom_pages: TextField::default(),
            sides: Sides::One,
            color: true,
            per_sheet: 1,
            document_paper: false,
            markup: marked && shows_markup,
            sheet: 0,
            open_list: None,
            focus: None,
            scroll: 0.0,
            message: None,
            sending: false,
            current_page: place.map_or(0, |(page, _)| page),
            merged,
        }
    }

    pub fn has_selection(&self) -> bool {
        !self.merged && !self.source.selection.is_collapsed()
    }

    pub fn has_markup(&self) -> bool {
        has_markup(&self.source)
    }

    /// Puts together what the settings ask for.
    fn prepare(&mut self, lay_out: impl Fn(&Document) -> Option<LayoutSnapshot>) {
        let mode = match self.source.markup_mode {
            MarkupDisplayMode::Original if !self.markup => MarkupDisplayMode::Original,
            _ if !self.markup => MarkupDisplayMode::NoMarkup,
            MarkupDisplayMode::SimpleMarkup => MarkupDisplayMode::SimpleMarkup,
            _ => MarkupDisplayMode::AllMarkup,
        };
        let mut doc = self.source.clone();
        doc.markup_mode = mode;
        doc.track_changes = false;
        let part = self.pages == PrintPages::Selection;
        if part {
            keep_only(&mut doc, self.source.selection);
        }
        let comments = self.markup && !part && !self.source.comments.is_empty();
        if comments {
            append_comments(&mut doc, self.source_layout.as_ref());
        }
        let as_shown = !part && !comments && mode == self.source.markup_mode;
        let layout = self.source_layout.clone().filter(|_| as_shown);
        if let Some(layout) = layout.or_else(|| lay_out(&doc)) {
            self.layout = layout;
        }
        self.doc = doc;
        self.sheet = 0;
    }

    /// The pages to print in their order, or what is wrong with the page numbers.
    pub fn chosen_pages(&self) -> Result<Vec<usize>, String> {
        let count = self.layout.pages.len();
        let all = 0..count;
        Ok(match self.pages {
            PrintPages::All | PrintPages::Selection => all.collect(),
            PrintPages::Current => vec![self.current_page.min(count.saturating_sub(1))],
            PrintPages::Odd => all.step_by(2).collect(),
            PrintPages::Even => {
                let pages: Vec<usize> = all.skip(1).step_by(2).collect();
                if pages.is_empty() {
                    return Err("There are no even pages".into());
                }
                pages
            }
            PrintPages::Custom => parse_pages(self.custom_pages.text(), count)?,
        })
    }

    pub fn sheet_count(&self) -> usize {
        let pages = self.chosen_pages().map_or(0, |p| p.len());
        pages.div_ceil(usize::from(self.per_sheet))
    }

    pub fn copy_count(&self) -> Option<u16> {
        let count = self.copies.text().trim().parse().ok();
        count.filter(|n| (1..=999).contains(n))
    }

    pub(crate) fn preview(&self, vw: f32, vh: f32) -> Option<SheetPreview> {
        let area = preview_area(vw, vh)?;
        let chosen = self.chosen_pages().ok()?;
        let pages: Vec<(usize, &LayoutPage)> = chosen
            .chunks(usize::from(self.per_sheet))
            .nth(self.sheet)?
            .iter()
            .filter_map(|n| Some((*n, self.layout.pages.get(*n)?)))
            .collect();
        let inches = |t: Twip| t.to_px_f32(1.0);
        let first = pages.first()?.1;
        let (page_w, page_h) = (inches(first.width), inches(first.height));
        let (columns, rows, turned) = kata_io::arrangement(self.per_sheet, page_h >= page_w);
        let (sheet_w, sheet_h) = if turned {
            (page_h, page_w)
        } else {
            (page_w, page_h)
        };
        let scale = (area.w / sheet_w).min(area.h / sheet_h);
        let (w, h) = (sheet_w * scale, sheet_h * scale);
        let sheet = UiRect::new(
            (area.x + (area.w - w) * 0.5).round(),
            (area.y + (area.h - h) * 0.5).round(),
            w,
            h,
        );
        // Printers leave a little room around several pages on one sheet.
        let gap = if self.per_sheet > 1 { w * 0.012 } else { 0.0 };
        let (cell_w, cell_h) = (w / columns as f32, h / rows as f32);
        let placed = pages.iter().enumerate().map(|(place, (n, page))| {
            let (pw, ph) = (inches(page.width), inches(page.height));
            let dpi = ((cell_w - 2.0 * gap) / pw).min((cell_h - 2.0 * gap) / ph);
            let x = sheet.x + cell_w * (place % columns) as f32 + (cell_w - pw * dpi) * 0.5;
            let y = sheet.y + cell_h * (place / columns) as f32 + (cell_h - ph * dpi) * 0.5;
            (*n, x, y, dpi)
        });
        Some(SheetPreview {
            pages: placed.collect(),
            sheet,
        })
    }

    pub(crate) fn turn(&mut self, step: i32) {
        let last = self.sheet_count().saturating_sub(1);
        self.sheet = self.sheet.saturating_add_signed(step as isize).min(last);
    }

    pub(crate) fn field(&mut self, id: FieldId) -> Option<&mut TextField> {
        match id {
            FieldId::PrintCopies => Some(&mut self.copies),
            FieldId::PrintPages => Some(&mut self.custom_pages),
            FieldId::FileName | FieldId::FolderName | FieldId::Form(_) | FieldId::Line(..) => None,
        }
    }

    pub(crate) fn active_field(&mut self) -> Option<(FieldId, &mut TextField)> {
        let id = self.focus.filter(|_| self.open_list.is_none())?;
        Some((id, self.field(id)?))
    }

    fn printer_name(&self) -> Option<&str> {
        match &self.printers {
            PrinterList::Found(list) => list.get(self.printer).map(|p| p.name.as_str()),
            _ => None,
        }
    }

    /// Why nothing can be printed now.
    pub fn problem(&self) -> Option<String> {
        if self.copy_count().is_none() {
            return Some("Enter between 1 and 999 copies".into());
        }
        self.chosen_pages().err()
    }

    /// The settings for the print system and the pages.
    pub fn job(&self, title: String) -> Result<(PrintJobOptions, LayoutSnapshot), String> {
        let copies = self.copy_count().ok_or("Enter between 1 and 999 copies")?;
        let pages = self.chosen_pages()?;
        let layout = LayoutSnapshot {
            revision: self.layout.revision,
            pages: pages
                .iter()
                .map(|n| self.layout.pages[*n].clone())
                .collect(),
            fuel_used: 0,
        };
        let paper = match layout.pages.first().filter(|_| self.document_paper) {
            Some(page) => PrintPaper::Document {
                width: page.width.to_pt_f32().round() as u32,
                height: page.height.to_pt_f32().round() as u32,
            },
            None => PrintPaper::Printer,
        };
        let options = PrintJobOptions {
            printer_name: self.printer_name().map(str::to_string),
            title,
            copies,
            collate: self.collate,
            sides: self.sides,
            color: self.color,
            pages_per_sheet: self.per_sheet,
            paper,
            to_file: None,
        };
        Ok((options, layout))
    }
}

/// Prints the pages as pictures, sharp enough for the small letters of a normal page.
fn print_pictures(
    doc: &Document,
    layout: &LayoutSnapshot,
    fonts: &kata_layout::FontDatabase,
    options: &PrintJobOptions,
) -> Result<(), kata_io::IoError> {
    let mut renderer = kata_render::CpuPageRenderer::new();
    let mut page = |n: usize| picture_of(&mut renderer, &layout.pages[n], fonts, &doc.media);
    kata_io::print_pages(layout.pages.len(), &mut page, options)
}

fn picture_of(
    renderer: &mut kata_render::CpuPageRenderer,
    page: &LayoutPage,
    fonts: &kata_layout::FontDatabase,
    media: &std::collections::BTreeMap<String, Vec<u8>>,
) -> Result<kata_io::PrintedPage, kata_io::IoError> {
    /// Larger paper gets fewer dots, as it needs a lot of memory otherwise.
    const MOST_DOTS: f32 = 36_000_000.0;
    let (width, height) = (page.width.to_pt_f32(), page.height.to_pt_f32());
    let square_inches = (width * height / (72.0 * 72.0)).max(1.0);
    let dpi = (MOST_DOTS / square_inches).sqrt().clamp(150.0, 600.0);
    let image = renderer.render_page_with_media_to_rgba(&page.display_list, fonts, media, dpi);
    let png = kata_render::png_bytes(&image).map_err(|e| kata_io::IoError::Print(e.to_string()))?;
    Ok(kata_io::PrintedPage { png, width, height })
}

fn has_markup(doc: &Document) -> bool {
    let changed = |p: &Paragraph| p.runs.iter().any(|r| r.revision.is_some());
    !doc.comments.is_empty() || doc.paragraphs.values().any(changed)
}

fn contains(doc: &Document, block: Block, para: NodeId) -> bool {
    match block {
        Block::Paragraph(id) => id == para,
        Block::Table(id) => doc.tables.get(&id).is_some_and(|table| {
            let mut cells = table.rows.iter().flat_map(|row| &row.cells);
            cells.any(|cell| cell.blocks.iter().any(|b| contains(doc, *b, para)))
        }),
    }
}

/// Leaves out everything but the selected part. Of a table, the rows that are touched stay.
fn keep_only(doc: &mut Document, selection: Selection) {
    let order = doc.all_editable_paragraph_ids();
    let place = |pos: DocPos| {
        let n = order.iter().position(|id| *id == pos.paragraph);
        (n, pos.byte_offset)
    };
    let (mut from, mut to) = (selection.anchor, selection.head);
    if place(from) > place(to) {
        std::mem::swap(&mut from, &mut to);
    }
    let blocks = doc.sections.iter().enumerate().flat_map(|(s, section)| {
        let blocks = section.blocks.iter().enumerate();
        blocks.map(move |(b, block)| (s, b, *block))
    });
    let find = |para| {
        let mut blocks = blocks.clone();
        blocks.find(|(_, _, block)| contains(doc, *block, para))
    };
    let (Some(first), Some(last)) = (find(from.paragraph), find(to.paragraph)) else {
        // Selected text of a header, a note or a text box.
        let text = doc.paragraph(from.paragraph).cloned();
        if let Some(text) = text {
            doc.sections.truncate(1);
            doc.sections[0].blocks = vec![Block::Paragraph(text.id)];
            trim(doc, from, to);
        }
        return without_margins(doc);
    };
    for (_, _, block) in [first, last] {
        if let Block::Table(id) = block
            && let Some(table) = doc.tables.get(&id)
        {
            let touched = |para: NodeId| {
                let has = |b: &Block| contains(doc, *b, para);
                let mut rows = table.rows.iter();
                rows.position(|row| row.cells.iter().any(|cell| cell.blocks.iter().any(has)))
            };
            let start = touched(from.paragraph).unwrap_or(0);
            let end = touched(to.paragraph).unwrap_or(table.rows.len().saturating_sub(1));
            if let Some(table) = doc.tables.get_mut(&id) {
                table.rows.truncate(end + 1);
                table.rows.drain(..start.min(end));
            }
        }
    }
    trim(doc, from, to);
    doc.sections[last.0].blocks.truncate(last.1 + 1);
    doc.sections.truncate(last.0 + 1);
    doc.sections[first.0].blocks.drain(..first.1);
    doc.sections.drain(..first.0);
    without_margins(doc);
}

/// Cuts off the text before `from` and after `to`.
fn trim(doc: &mut Document, from: DocPos, to: DocPos) {
    let end = doc
        .paragraph(to.paragraph)
        .map_or(0, Paragraph::logical_len);
    let cut = |para, start, end| DocOp::DeleteRange { para, start, end };
    let mut ops = Vec::new();
    if to.byte_offset < end {
        ops.push(cut(to.paragraph, to.byte_offset, end));
    }
    if from.byte_offset > 0 {
        ops.push(cut(from.paragraph, 0, from.byte_offset));
    }
    if !ops.is_empty() {
        doc.protect(None);
        doc.mark_final(false);
        let _ = doc.apply(Transaction::new("Print Selection", ops));
    }
}

/// A selected part is printed without headers and footers, as in Word.
fn without_margins(doc: &mut Document) {
    for section in &mut doc.sections {
        let p = &mut section.props;
        p.header_default = None;
        p.header_first = None;
        p.header_even = None;
        p.footer_default = None;
        p.footer_first = None;
        p.footer_even = None;
    }
}

/// Lists the comments on a page of their own at the end.
fn append_comments(doc: &mut Document, layout: Option<&LayoutSnapshot>) {
    let bold = || RunProps {
        bold: ToggleProp::ToggleOn,
        ..RunProps::default()
    };
    let order = doc.all_editable_paragraph_ids();
    let place = |id: NodeId| order.iter().position(|p| *p == id);
    let mut threads: Vec<_> = doc.comments.values().cloned().collect();
    threads.sort_by_key(|c| (place(c.start_para), c.start_offset, c.id));
    let (replies, starts): (Vec<_>, Vec<_>) = threads.into_iter().partition(|c| {
        c.parent_id
            .is_some_and(|parent| doc.comments.contains_key(&parent))
    });

    let mut lines: Vec<(Vec<Run>, i32, bool)> = Vec::new();
    lines.push((vec![Run::text("Comments", bold())], 0, true));
    for (n, comment) in starts.iter().enumerate() {
        let start = DocPos::body(comment.start_para, comment.start_offset);
        let page = layout.and_then(|l| l.caret_rect(start));
        let page = page.map_or_else(String::new, |(page, _)| format!(", page {}", page + 1));
        let done = if comment.resolved { ", resolved" } else { "" };
        let mut head = vec![Run::text(
            format!("{}. {}{page}{done}", n + 1, comment.author),
            bold(),
        )];
        let quote = doc.paragraph(comment.start_para).map(|p| {
            let text = p.plain_text();
            let end = if comment.end_para == comment.start_para {
                comment.end_offset
            } else {
                text.len()
            };
            let quote = text.get(comment.start_offset..end.min(text.len()));
            quote.unwrap_or("").chars().take(120).collect::<String>()
        });
        if let Some(quote) = quote.filter(|q| !q.trim().is_empty()) {
            let quote = format!(" \u{2014} \u{201c}{}\u{201d}", quote.trim());
            head.push(Run::text(quote, RunProps::default()));
        }
        lines.push((head, 0, false));
        lines.push((
            vec![Run::text(comment.text.clone(), RunProps::default())],
            360,
            false,
        ));
        for reply in replies.iter().filter(|r| r.parent_id == Some(comment.id)) {
            let runs = vec![
                Run::text(format!("{}: ", reply.author), bold()),
                Run::text(reply.text.clone(), RunProps::default()),
            ];
            lines.push((runs, 720, false));
        }
    }
    for (runs, indent, heading) in lines {
        let id = doc.alloc_node_id();
        let mut para = Paragraph::new(
            id,
            ParagraphProps {
                page_break_before: Some(heading),
                indent_left: Some(Twip(indent)),
                space_after: Some(Twip(if heading { 160 } else { 80 })),
                ..ParagraphProps::default()
            },
        );
        para.runs = runs;
        doc.paragraphs.insert(id, para);
        if let Some(section) = doc.sections.last_mut() {
            section.blocks.push(Block::Paragraph(id));
        }
    }
}

impl AppController {
    /// Opens the Print page for the document, or for the letters of a mail merge.
    pub(crate) fn open_print_page(&mut self, merged: Option<Document>) {
        let is_merged = merged.is_some();
        let mut panel = match merged {
            Some(doc) => PrintPanel::new(doc, None, true),
            None => match crate::mailing::as_printed(&self.doc) {
                Some(doc) => PrintPanel::new(doc, None, false),
                None => PrintPanel::new(self.doc.clone(), Some(self.print_pages().clone()), false),
            },
        };
        panel.prepare(self.quiet_layout());
        self.close_popups();
        self.print = Some(Box::new(panel));
        self.backstage_open = true;
        self.backstage_section = BackstageSection::Print;
        if is_merged {
            self.say("These are the merged letters; the document stays as it is");
        }
        self.find_printers();
    }

    /// Lays out other documents without disturbing the pages of the open one.
    pub(crate) fn quiet_layout(&self) -> impl Fn(&Document) -> Option<LayoutSnapshot> + use<> {
        let fonts = self.layout_engine.fonts_arc();
        move |doc| {
            let config = kata_layout::LayoutConfig::default();
            let mut engine = kata_layout::LayoutEngine::new(fonts.clone(), config);
            engine.layout_full(doc).ok()
        }
    }

    fn find_printers(&mut self) {
        let Some(panel) = &mut self.print else {
            return;
        };
        panel.message = None;
        if !self.may_start_programs {
            panel.printers = PrinterList::Found(Vec::new());
            return;
        }
        panel.printers = PrinterList::Searching;
        let news = self.print_tx.clone();
        std::thread::spawn(move || {
            let printers = kata_io::list_printers().map_err(|e| e.to_string());
            let _ = news.send(PrintNews::Printers(printers));
        });
    }

    /// Takes in what the print system answered. Returns `true` if something changed.
    pub fn poll_printing(&mut self) -> bool {
        let mut changed = false;
        while let Ok(news) = self.print_rx.try_recv() {
            changed = true;
            match news {
                PrintNews::Printers(result) => self.take_printers(result),
                PrintNews::Done { printer, result } => self.finish_printing(&printer, result),
            }
        }
        changed
    }

    pub(crate) fn take_printers(&mut self, result: Result<Vec<Printer>, String>) {
        let Some(panel) = &mut self.print else {
            return;
        };
        panel.printers = match result {
            Ok(list) => {
                let last = self.last_printer.as_deref();
                let known = list.iter().position(|p| Some(p.name.as_str()) == last);
                let default = || list.iter().position(|p| p.is_default);
                panel.printer = known.or_else(default).unwrap_or(0);
                PrinterList::Found(list)
            }
            Err(e) => PrinterList::Failed(e),
        };
    }

    fn finish_printing(&mut self, printer: &str, result: Result<(), String>) {
        match (result, &mut self.print) {
            (Ok(()), _) => {
                self.print = None;
                if self.backstage_section == BackstageSection::Print {
                    self.backstage_open = false;
                }
                self.say(format!("Sent to {printer}"));
            }
            (Err(e), Some(panel)) => {
                panel.sending = false;
                panel.message = Some(format!("Could not print: {e}"));
            }
            (Err(e), None) => self.report_problem(format!("Could not print: {e}")),
        }
    }

    fn print_now(&mut self) {
        let title = self.document_name();
        let fonts = self.layout_engine.fonts_arc();
        let may_print = self.may_start_programs;
        let Some(panel) = &mut self.print else {
            return;
        };
        let (options, layout) = match panel.job(title) {
            Ok(job) => job,
            Err(problem) => {
                panel.message = Some(problem);
                return;
            }
        };
        let Some(printer) = options.printer_name.clone().filter(|_| !panel.sending) else {
            return;
        };
        self.last_printer = Some(printer.clone());
        if !may_print {
            return;
        }
        panel.sending = true;
        panel.message = None;
        let doc = panel.doc.clone();
        let news = self.print_tx.clone();
        std::thread::spawn(move || {
            let result = if kata_io::PRINTS_PICTURES {
                print_pictures(&doc, &layout, &fonts, &options)
            } else {
                kata_io::export_pdf_bytes(&doc, &layout, &fonts)
                    .and_then(|pdf| kata_io::print_pdf(&pdf, &options))
            };
            let result = result.map_err(|e| e.to_string());
            let _ = news.send(PrintNews::Done { printer, result });
        });
    }

    pub(crate) fn run_print_action(&mut self, action: PrintAction) {
        let lay_out = self.quiet_layout();
        let Some(panel) = &mut self.print else {
            return;
        };
        let was_open = panel.open_list.take();
        panel.focus = None;
        match action {
            PrintAction::Print => return self.print_now(),
            PrintAction::FindPrinters => return self.find_printers(),
            PrintAction::PageSetup => {
                self.print = None;
                self.backstage_open = false;
                self.open_form(FormKind::PageSetup);
                return;
            }
            PrintAction::ToggleList(list) => {
                panel.open_list = Some(list).filter(|l| was_open != Some(*l));
            }
            PrintAction::Printer(n) => {
                panel.printer = n;
                panel.message = None;
            }
            PrintAction::Pages(pages) => {
                let before = std::mem::replace(&mut panel.pages, pages);
                if pages == PrintPages::Custom {
                    panel.focus = Some(FieldId::PrintPages);
                    panel.custom_pages.select_all();
                }
                let part = PrintPages::Selection;
                if (before == part) != (pages == part) {
                    panel.prepare(lay_out);
                }
            }
            PrintAction::Sides(sides) => panel.sides = sides,
            PrintAction::Collate(on) => panel.collate = on,
            PrintAction::Color(on) => panel.color = on,
            PrintAction::PerSheet(n) => panel.per_sheet = n,
            PrintAction::DocumentPaper(on) => panel.document_paper = on,
            PrintAction::Markup(on) => {
                panel.markup = on;
                panel.prepare(lay_out);
            }
            PrintAction::Copies(step) => {
                let now = i32::from(panel.copy_count().unwrap_or(1));
                panel.copies = TextField::new((now + step).clamp(1, 999).to_string());
            }
            PrintAction::Turn(step) => return panel.turn(step),
        }
        panel.turn(0);
    }

    pub(crate) fn press_on_print_page(&mut self, key: UiKey, mods: Modifiers) {
        let Some(panel) = &mut self.print else {
            return;
        };
        if panel.open_list.is_some() {
            if matches!(key, UiKey::Escape | UiKey::Enter) {
                panel.open_list = None;
            }
            return;
        }
        match key {
            UiKey::Escape => self.close_backstage(),
            UiKey::Enter => {
                if panel.problem().is_none() {
                    self.run_print_action(PrintAction::Print);
                }
            }
            UiKey::Tab => {
                let custom = panel.pages == PrintPages::Custom;
                panel.focus = match panel.focus {
                    Some(FieldId::PrintCopies) if custom => Some(FieldId::PrintPages),
                    Some(FieldId::PrintCopies) => None,
                    _ => Some(FieldId::PrintCopies),
                };
                if let Some((_, field)) = panel.active_field() {
                    field.select_all();
                }
            }
            UiKey::PageDown => panel.turn(1),
            UiKey::PageUp => panel.turn(-1),
            UiKey::Up | UiKey::Down if panel.focus == Some(FieldId::PrintCopies) => {
                let step = if key == UiKey::Up { 1 } else { -1 };
                self.run_print_action(PrintAction::Copies(step));
                if let Some(panel) = &mut self.print {
                    panel.focus = Some(FieldId::PrintCopies);
                }
            }
            key => {
                if let Some((_, field)) = panel.active_field() {
                    if field.press(key, mods) {
                        panel.message = None;
                        panel.turn(0);
                    }
                    return;
                }
                match key {
                    UiKey::Right | UiKey::Down | UiKey::Space => panel.turn(1),
                    UiKey::Left | UiKey::Up => panel.turn(-1),
                    UiKey::Home => panel.sheet = 0,
                    UiKey::End => panel.turn(i32::MAX),
                    _ => {}
                }
            }
        }
    }

    /// The mouse wheel turns the pages, or moves the settings if they do not fit.
    pub(crate) fn scroll_print_page(&mut self, delta: f32) {
        let rest = self.viewport_height as f32;
        let over_settings = self.hover_pos.0 < BACKSTAGE_RAIL_W + SETTINGS_W;
        let steps = self.wheel_steps(delta, 48.0);
        let Some(panel) = &mut self.print else {
            return;
        };
        if panel.open_list.is_some() {
            return;
        }
        let hidden = (settings_height(panel) - rest).max(0.0);
        if over_settings && hidden > 0.0 {
            panel.scroll = (panel.scroll - delta).clamp(0.0, hidden);
        } else {
            panel.turn(steps);
        }
    }
}

fn settings_height(panel: &PrintPanel) -> f32 {
    let custom = panel.pages == PrintPages::Custom;
    if custom { 726.0 } else { 670.0 }
}

pub(crate) fn draw_print_page(p: &mut Paint, panel: &PrintPanel, vw: f32, vh: f32) {
    let pal = p.pal;
    let view = UiRect::new(0.0, 0.0, vw, vh);
    let column = UiRect::new(
        BACKSTAGE_RAIL_W,
        0.0,
        SETTINGS_W.min(vw - BACKSTAGE_RAIL_W),
        vh,
    );
    p.fill(column, 0.0, pal.panel_bg);
    let edge = column.x + column.w;
    p.line((edge, 0.0), (edge, vh), 1.0, pal.divider);
    p.cmds.push(UiDrawCmd::PushClip {
        x: column.x,
        y: column.y,
        w: column.w,
        h: column.h,
    });

    let hidden = (settings_height(panel) - vh).max(0.0);
    let top = -panel.scroll.min(hidden);
    let left = column.x + EDGE;
    let w = column.w - 2.0 * EDGE;
    p.write((left, top + 58.0), 24.0, true, pal.text, "Print");

    let printers = match &panel.printers {
        PrinterList::Found(list) => list.as_slice(),
        _ => &[],
    };
    let ready = !printers.is_empty() && !panel.sending && panel.problem().is_none();
    let print = UiRect::new(left, top + 80.0, 110.0, 42.0);
    let act = |action| WidgetAction::Print(action);
    let label = if panel.sending {
        "Printing\u{2026}"
    } else {
        "Print"
    };
    p.button(print, label, true, ready.then_some(act(PrintAction::Print)));
    p.write(
        (left + 128.0, top + 105.5),
        TEXT,
        false,
        pal.text,
        "Copies:",
    );
    let copies = UiRect::new(left + 178.0, top + 86.0, 52.0, 30.0);
    let focus = panel.focus.filter(|_| panel.open_list.is_none());
    p.field(
        copies,
        FieldId::PrintCopies,
        &panel.copies,
        focus == Some(FieldId::PrintCopies),
    );
    for (n, step) in [(0, 1), (1, -1)] {
        let y = copies.y + 15.0 * n as f32;
        let button = UiRect::new(copies.x + copies.w + 2.0, y, 20.0, 15.0);
        let tip = if step > 0 { "One more" } else { "One fewer" };
        let color = p.icon_button(button, tip, Some(act(PrintAction::Copies(step))));
        let direction = (0.0, -(step as f32));
        p.arrow((button.x + 10.0, y + 7.5), direction, 4.0, color);
    }

    let mut y = top + 154.0;
    let heading = |p: &mut Paint, y: f32, text: &str| {
        p.write((left, y), 14.0, true, pal.text, text);
    };
    heading(p, y, "Printer");
    let refresh = UiRect::new(left + w - 66.0, y - 17.0, 66.0, 24.0);
    let searching = panel.printers == PrinterList::Searching;
    let again = (!searching).then_some(act(PrintAction::FindPrinters));
    p.button(refresh, "Refresh", false, again);
    y += 14.0;
    let mut lists: Vec<(PrintList, UiRect, Vec<Choice>)> = Vec::new();
    let printer_box = UiRect::new(left, y, w, 34.0);
    if printers.is_empty() {
        let (title, help) = match &panel.printers {
            PrinterList::Searching => ("Looking for printers\u{2026}".to_string(), ""),
            PrinterList::Found(_) => (
                "No printer found".to_string(),
                "Add one in the settings of your computer, then press Refresh.",
            ),
            PrinterList::Failed(reason) => (
                format!("No printer: {reason}"),
                "You can use Export to PDF and print that file elsewhere.",
            ),
        };
        let next = p.write_lines((left, y + 16.0), w, pal.text, &title);
        p.write_lines((left, next), w, pal.text_muted, help);
    } else {
        let choices = printers.iter().enumerate().map(|(n, printer)| Choice {
            label: if printer.is_default {
                format!("{} (default)", printer.name)
            } else {
                printer.name.clone()
            },
            chosen: n == panel.printer,
            action: act(PrintAction::Printer(n)),
        });
        lists.push((PrintList::Printer, printer_box, choices.collect()));
    }
    y += 88.0;
    heading(p, y, "Settings");
    y += 14.0;

    let mut list = |y: f32, list: PrintList, choices: Vec<(String, bool, PrintAction)>| {
        let choices = choices.into_iter().map(|(label, chosen, action)| Choice {
            label,
            chosen,
            action: act(action),
        });
        lists.push((list, UiRect::new(left, y, w, 34.0), choices.collect()));
    };
    let mut pages = vec![(PrintPages::All, "Print All Pages")];
    if panel.has_selection() {
        pages.push((PrintPages::Selection, "Print Selection"));
    }
    if !panel.merged {
        pages.push((PrintPages::Current, "Print Current Page"));
    }
    pages.extend([
        (PrintPages::Custom, "Custom Pages"),
        (PrintPages::Odd, "Only Odd Pages"),
        (PrintPages::Even, "Only Even Pages"),
    ]);
    let pages = pages.into_iter().map(|(pages, label)| {
        let chosen = panel.pages == pages;
        (label.to_string(), chosen, PrintAction::Pages(pages))
    });
    list(y, PrintList::Pages, pages.collect());
    y += 42.0;
    if panel.pages == PrintPages::Custom {
        p.write((left, y + 19.5), TEXT, false, pal.text, "Pages:");
        let field = UiRect::new(left + 50.0, y, w - 50.0, 30.0);
        let focused = focus == Some(FieldId::PrintPages);
        p.field(field, FieldId::PrintPages, &panel.custom_pages, focused);
        let hint = "Page numbers or ranges, such as 1-3, 5, 8-";
        p.write((left + 50.0, y + 44.0), 10.0, false, pal.text_muted, hint);
        y += 56.0;
    }
    let sides = [
        (Sides::One, "Print One Sided"),
        (Sides::LongEdge, "Both Sides: flip on long edge"),
        (Sides::ShortEdge, "Both Sides: flip on short edge"),
    ];
    let sides = sides.map(|(s, l)| (l.to_string(), panel.sides == s, PrintAction::Sides(s)));
    list(y, PrintList::Sides, sides.to_vec());
    y += 42.0;
    let collate = [
        (true, "Collated: 1,2,3  1,2,3"),
        (false, "Uncollated: 1,1  2,2  3,3"),
    ];
    let collate =
        collate.map(|(on, l)| (l.to_string(), panel.collate == on, PrintAction::Collate(on)));
    list(y, PrintList::Collate, collate.to_vec());
    y += 42.0;
    let color = [(true, "Colour"), (false, "Black and White")];
    let color = color.map(|(on, l)| (l.to_string(), panel.color == on, PrintAction::Color(on)));
    list(y, PrintList::Color, color.to_vec());
    y += 42.0;
    let first = panel.layout.pages.first();
    let size = first.map_or_else(String::new, |page| {
        let mm = |t: Twip| t.to_px_f32(25.4).round();
        format!(" ({} \u{d7} {} mm)", mm(page.width), mm(page.height))
    });
    let paper = [
        (false, "Scale to the Printer's Paper".to_string()),
        (true, format!("Paper Size of the Document{size}")),
    ];
    let paper = paper.map(|(on, l)| {
        let chosen = panel.document_paper == on;
        (l, chosen, PrintAction::DocumentPaper(on))
    });
    list(y, PrintList::Paper, paper.to_vec());
    y += 42.0;
    let per_sheet = PER_SHEET.map(|n| {
        let label = if n == 1 {
            "1 Page per Sheet".to_string()
        } else {
            format!("{n} Pages per Sheet")
        };
        (label, panel.per_sheet == n, PrintAction::PerSheet(n))
    });
    list(y, PrintList::PerSheet, per_sheet.to_vec());
    y += 48.0;

    for (which, r, choices) in &lists {
        let now = choices.iter().find(|c| c.chosen);
        let label = now.map_or("", |c| c.label.as_str());
        let open = panel.open_list == Some(*which);
        p.drop_down(*r, label, open, act(PrintAction::ToggleList(*which)));
    }
    let markup = panel.has_markup();
    let toggle = markup.then_some(act(PrintAction::Markup(!panel.markup)));
    p.check_box((left, y), "Print Markup", panel.markup, toggle);
    let what = if markup {
        "Changes and comments"
    } else {
        "No changes or comments"
    };
    p.write((left + 24.0, y + 29.0), 10.0, false, pal.text_muted, what);
    if !panel.merged {
        let setup = UiRect::new(left + w - 98.0, y - 5.0, 98.0, 26.0);
        p.button(
            setup,
            "Page Setup\u{2026}",
            false,
            Some(act(PrintAction::PageSetup)),
        );
    }
    y += 54.0;
    let message = panel.message.clone().or_else(|| panel.problem());
    if let Some(message) = message {
        p.write_lines((left, y), w, pal.danger, &message);
    }
    p.cmds.push(UiDrawCmd::PopClip);

    draw_sheet_buttons(p, panel, vw, vh);

    if let Some(open) = panel.open_list
        && let Some(at) = lists.iter().position(|(which, ..)| *which == open)
    {
        let (which, r, choices) = lists.swap_remove(at);
        p.open_list(view, r, act(PrintAction::ToggleList(which)), choices);
    }
}

/// Which sheet the preview shows, with buttons to turn to others.
fn draw_sheet_buttons(p: &mut Paint, panel: &PrintPanel, vw: f32, vh: f32) {
    let pal = p.pal;
    let Some(area) = preview_area(vw, vh) else {
        return;
    };
    let count = panel.sheet_count();
    if count == 0 {
        let text = "There is nothing to show for these pages.";
        let w = p.width(text, TEXT, false);
        let at = (area.x + (area.w - w) * 0.5, area.y + area.h * 0.5);
        p.write(at, TEXT, false, pal.text_muted, text);
        return;
    }
    let what = if panel.per_sheet > 1 { "Sheet " } else { "" };
    let text = format!("{what}{} of {count}", panel.sheet + 1);
    let w = p.width(&text, TEXT, false);
    let (x, y) = (area.x + area.w * 0.5, vh - 34.0);
    p.write((x - w * 0.5, y + 4.3), TEXT, false, pal.text, &text);
    for (side, step, tip, more) in [
        (-1.0, -1, "Previous page (Page Up)", panel.sheet > 0),
        (1.0, 1, "Next page (Page Down)", panel.sheet + 1 < count),
    ] {
        let middle = x + side * (w * 0.5 + 24.0);
        let button = UiRect::new(middle - 14.0, y - 14.0, 28.0, 28.0);
        let action = more.then_some(WidgetAction::Print(PrintAction::Turn(step)));
        let color = p.icon_button(button, tip, action);
        p.arrow((middle, y), (side, 0.0), 7.0, color);
    }
}

/// The paper behind the pages of the preview.
pub(crate) fn draw_sheet(cmds: &mut Vec<UiDrawCmd>, sheet: UiRect, shadow: Color) {
    for (r, color) in [
        (
            UiRect::new(sheet.x + 3.0, sheet.y + 4.0, sheet.w, sheet.h),
            shadow,
        ),
        (sheet, Color::WHITE),
    ] {
        cmds.push(UiDrawCmd::FillRect {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            color,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_become_sharp_pictures() {
        let mut doc = Document::new_empty();
        // A small card
        doc.sections[0].props.page_width = Twip(2880);
        doc.sections[0].props.page_height = Twip(1440);
        doc.sections[0].props.margin_top = Twip(200);
        doc.sections[0].props.margin_bottom = Twip(200);
        let mut engine = kata_layout::LayoutEngine::deterministic();
        let layout = engine.layout_full(&doc).unwrap();
        let mut renderer = kata_render::CpuPageRenderer::new();
        let made = picture_of(&mut renderer, &layout.pages[0], engine.fonts(), &doc.media).unwrap();
        assert_eq!((made.width, made.height), (144.0, 72.0));
        // The size is at bytes 16 to 23 of a PNG.
        let side = |at: usize| u32::from_be_bytes(made.png[at..at + 4].try_into().unwrap());
        assert_eq!((side(16), side(20)), (1200, 600));
    }
}
