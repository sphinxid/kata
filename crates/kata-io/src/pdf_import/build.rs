//! Turns rows of text, tables and pictures into a document.
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use kata_layout::FontDatabase;
use kata_model::shape::{Fill, Shape};
use kata_model::{
    Alignment, AnchorRelH, AnchorRelV, Block, BorderSpec, BorderStyle, CellBorders, CellMargins,
    CellVerticalAlign, ColorValue, Document, FloatContent, FloatingObject, FontRef,
    HeaderFooterStory, HyperlinkSpan, ImageCrop, InlineKind, LineSpacing, ListRef, ObjectTransform,
    Orientation, Paragraph, ParagraphProps, Run, RunProps, Section, SectionBreakType, SectionProps,
    TabAlignment, TabLeader, TabStop, Table, TableAutoFit, TableCell, TableRow, ToggleProp,
    UnderlineStyle, VMerge, VerticalAlign, WrapMode,
};
use kata_primitives::{Color, EighthPt, Emu, HalfPt, NodeId, Twip};

use super::PdfImport;
use super::aligned::take_aligned_tables;
use super::content::{PageItems, PlacedImage, Rect, Rule, apply_text_rules};
use super::drawings::{take_drawings, take_leftovers, take_turned_text};
use super::fit::fit;
use super::fonts::Face;
use super::images::Picture;
use super::lines::{Element, Look, Row, Word, bands, is_cjk, rows};
use super::tables::{FoundTable, join, take_bars, take_ruled_tables, take_tables};
use crate::IoError;

const BULLETS: &str = "•◦▪➢✓‣●○■□*·–—-";
/// Space Word leaves between the side of a cell and its text.
const CELL_PADDING: f64 = 5.4;
/// Room at the right margin, so that rounding does not push the last word to the next line.
const SLACK: f64 = 1.5;

/// Drawings can consist of any number of strokes; beyond this nobody meant to rule a table.
const MAX_LINES: usize = 100_000;

fn twips(points: f64) -> Twip {
    Twip((points * 20.0).round() as i32)
}

fn emu(points: f64) -> Emu {
    Emu((points * 12_700.0).round() as i64)
}

#[derive(Default)]
struct Item {
    kind: Kind,
    /// Left and right edge of the text area this item belongs to.
    area: (f64, f64),
    space_before: f64,
    space_after: f64,
    page_break: bool,
    /// Where the text of the page begins that this item is the first of.
    page_top: Option<f64>,
    /// The number of that page.
    page: Option<usize>,
    /// Ends the column before this item.
    column_break: bool,
    /// Where it starts and ends on the page.
    top: f64,
    bottom: f64,
    /// Lines over and under the text, and how far away they are.
    line_above: Option<(Rule, f64)>,
    line_below: Option<(Rule, f64)>,
    /// Lines somewhere else near this item.
    lines: Vec<Rule>,
    indent_right: Option<f64>,
    floats: Vec<(PlacedImage, WrapMode, f64)>,
}

#[derive(Default)]
enum Kind {
    #[default]
    Empty,
    Text(TextBlock),
    Images(Vec<PlacedImage>),
    Table(FoundTable),
}

struct TextBlock {
    rows: Vec<Row>,
    line_height: f64,
    /// Right edge that text could have reached.
    limit: f64,
    marker: Marker,
    tabbed: bool,
}

#[derive(Copy, Clone, PartialEq)]
enum Marker {
    None,
    Bullet,
    /// Numbers are kept as text, so that they stay what they were.
    Number,
}

struct SectionDraft {
    size: (f64, f64),
    columns: usize,
    gutter: f64,
    new_page: bool,
    /// Which stretch the headers come from, and whether this section begins it.
    stretch: usize,
    begins: bool,
    items: Vec<Item>,
}

/// A line of a header or footer.
#[derive(Clone)]
struct Running {
    row: Row,
    /// The page number as printed in `row`, if there is one.
    number: Option<String>,
    is_header: bool,
    /// The line that sets it apart from the text, and how far away it is.
    line: Option<(Rule, f64)>,
}

/// The fonts that the document will be shown with here. They tell how the text has to be set so
/// that lines end where they did.
pub(super) fn fonts() -> &'static Arc<FontDatabase> {
    static FONTS: OnceLock<Arc<FontDatabase>> = OnceLock::new();
    FONTS.get_or_init(|| Arc::new(FontDatabase::system_with_fallback()))
}

/// Height of a line and width of the letters, in points.
fn natural_height(look: &Look) -> f64 {
    let fonts = fonts();
    let id = fonts.resolve_font(&look.face.family, look.face.bold, look.face.italic);
    let (.., height) = fonts.line_metrics_twips(id, HalfPt(2000));
    f64::from(height.0) / 20_000.0 * look.size
}

fn natural_width(text: &str, look: &Look) -> f64 {
    let fonts = fonts();
    let face = &look.face;
    let id = fonts.resolve_font(&face.family, face.bold, face.italic);
    let wide = |c| fonts.measure_char_with_fallback(id, face.bold, face.italic, HalfPt(2000), c);
    let sum: i64 = text.chars().map(|c| i64::from(wide(c).2.0)).sum();
    sum as f64 / 20_000.0 * look.size
}

/// How much wider or narrower the letters of the PDF are than those of the fonts here, in percent.
fn widths(pages: &[Vec<Row>]) -> HashMap<Rc<Face>, u16> {
    let mut sums: HashMap<Rc<Face>, (f64, f64)> = HashMap::new();
    let words = pages.iter().flatten().flat_map(|r| &r.words);
    for word in words {
        // The place of a part of a word is not known.
        let [(text, look)] = word.pieces.as_slice() else {
            continue;
        };
        if look.script != 0 || text.chars().count() < 2 {
            continue;
        }
        let sum = sums.entry(Rc::clone(&look.face)).or_default();
        if sum.1 > 20_000.0 {
            continue;
        }
        let gaps = text.chars().count().saturating_sub(1) as f64;
        sum.0 += (word.x1 - word.x0 - gaps * f64::from(look.spacing) / 20.0).max(0.0) / look.size;
        sum.1 += natural_width(text, look) / look.size;
    }
    sums.into_iter()
        .filter(|(_, (_, here))| *here > 5.0)
        .map(|(face, (there, here))| (face, (there / here * 100.0 + 0.3).floor()))
        .filter(|(_, share)| (75.0..=130.0).contains(share) && (*share < 99.0 || *share > 101.0))
        .map(|(face, share)| (face, share as u16))
        .collect()
}

struct Metrics {
    /// Usual distance between lines by font size in half points.
    leading: HashMap<i64, f64>,
    body: f64,
    /// Sizes that mark headings, largest first.
    headings: Vec<i64>,
}

fn size_key(size: f64) -> i64 {
    (size * 2.0).round() as i64
}

impl Metrics {
    fn measure(pages: &[Vec<Row>]) -> Self {
        let mut distances: HashMap<i64, BTreeMap<i64, usize>> = HashMap::new();
        let mut letters: BTreeMap<i64, usize> = BTreeMap::new();
        for rows in pages {
            let widest = rows.iter().map(|r| r.x1() - r.x0()).fold(0.0, f64::max);
            for row in rows {
                *letters.entry(size_key(row.size)).or_default() += row.text().len();
            }
            for (i, a) in rows.iter().enumerate() {
                let below = rows[i + 1..]
                    .iter()
                    .take(6)
                    .find(|b| b.x0() < a.x1() && b.x1() > a.x0() && b.y - a.y > 0.8 * a.size);
                // Short lines are paragraphs of their own and stand further apart.
                if let Some(b) = below
                    && a.x1() - a.x0() > (0.7 * widest.min(300.0)).max(150.0)
                    && size_key(a.size) == size_key(b.size)
                    && b.y - a.y < 2.2 * a.size
                {
                    let distance = ((b.y - a.y) * 4.0).round() as i64;
                    *distances
                        .entry(size_key(a.size))
                        .or_default()
                        .entry(distance)
                        .or_default() += 1;
                }
            }
        }
        let leading = distances
            .into_iter()
            .filter_map(|(size, counts)| {
                let (distance, _) = counts.iter().max_by_key(|(d, n)| (**n, -**d))?;
                Some((size, *distance as f64 / 4.0))
            })
            .collect();
        let body = letters
            .iter()
            .max_by_key(|(_, n)| **n)
            .map_or(22, |(s, _)| *s);
        let mut headings: Vec<i64> = letters
            .keys()
            .copied()
            .filter(|s| *s as f64 > body as f64 * 1.12)
            .collect();
        headings.reverse();
        Self {
            leading,
            body: body as f64 / 2.0,
            headings,
        }
    }

    fn leading(&self, size: f64) -> f64 {
        self.leading
            .get(&size_key(size))
            .copied()
            .unwrap_or(size * 1.17)
    }
}

pub(super) fn build(
    mut pages: Vec<PageItems>,
    mut pictures: Vec<Picture>,
) -> Result<PdfImport, IoError> {
    let mut notices = Vec::new();
    let unknown: usize = pages.iter().map(|p| p.unknown_chars).sum();
    let known: usize = pages.iter().map(|p| p.chars.len()).sum();
    if unknown > 0 && unknown * 50 > known {
        notices.push(
            "some text uses fonts that do not say which characters they contain and is missing"
                .into(),
        );
    }
    let count = |n: usize, what: &str| {
        format!(
            "{n} {what}{} not be brought in",
            if n == 1 { " could" } else { "s could" }
        )
    };
    let lost: usize = pages.iter().map(|p| p.lost_images).sum();
    if lost > 0 {
        notices.push(count(lost, "picture"));
    }
    let drawings = pages.iter().filter(|p| p.drawings > 0).count();
    if drawings > 0 {
        notices.push(format!(
            "drawings on {drawings} page{} were left out",
            if drawings == 1 { "" } else { "s" }
        ));
    }
    let scans = pages
        .iter()
        .filter(|p| p.images.iter().any(|i| is_scan(i, p)) && (p.chars.is_empty() || p.hidden_text))
        .count();
    if scans > 0 {
        notices.push(format!(
            "{scans} scanned page{} came in as pictures",
            if scans == 1 { "" } else { "s" }
        ));
    }

    let mut tables: Vec<Vec<FoundTable>> = Vec::new();
    let mut page_rows = Vec::new();
    for page in &mut pages {
        take_drawings(page, &mut pictures);
        let mut found = take_ruled_tables(page);
        if page.horizontal.len() <= MAX_LINES {
            page.horizontal = join(&page.horizontal);
        }
        found.extend(take_tables(page));
        found.extend(take_bars(page, &found));
        found.extend(take_aligned_tables(page));
        take_leftovers(page, &found, &mut pictures);
        take_turned_text(page, &mut pictures);
        tables.push(found);
        apply_text_rules(&mut page.chars, &mut page.horizontal);
        page_rows.push(rows(std::mem::take(&mut page.chars)));
    }
    let has_tables: Vec<bool> = tables.iter().map(|t| !t.is_empty()).collect();
    let running = take_running(&mut pages, &mut page_rows, &has_tables, &pictures);
    let metrics = Metrics::measure(&page_rows);
    let widths = widths(&page_rows);

    let mut layout = Layout {
        metrics,
        sections: Vec::new(),
        stretches: running.iter().map(|s| s.first).collect(),
        stretch: 0,
        ends: BTreeMap::new(),
        justified: false,
    };
    let mut areas: Vec<Rect> = Vec::new();
    for ((page, tables), rows) in pages.iter_mut().zip(tables).zip(page_rows) {
        layout.page(page, tables, rows, &mut areas);
    }

    let mut writer = Writer {
        doc: Document::new_empty(),
        media: Vec::new(),
        metrics: layout.metrics,
        widths,
        starts: Vec::new(),
        next_float: 1,
        next_link: 1,
        next_story: 1,
    };
    writer.doc.reset_for_import();
    for (i, picture) in pictures.into_iter().enumerate() {
        let id = format!("image{}.{}", i + 1, picture.extension);
        let size = image::ImageReader::new(std::io::Cursor::new(&picture.bytes))
            .with_guessed_format()
            .ok()
            .and_then(|r| r.into_dimensions().ok());
        let is_known = size.is_some() || picture.extension == "emf";
        writer.media.push(is_known.then(|| id.clone()));
        if is_known {
            writer.doc.media.insert(id, picture.bytes);
        }
    }
    writer.write(layout.sections, &areas, &running, &layout.ends);
    let mut doc = writer.doc;
    fit(&mut doc, &writer.starts, areas.len());
    doc.check_invariants()
        .map_err(|e| IoError::Format(format!("cannot rebuild the PDF as a document: {e}")))?;
    if doc.paragraphs.values().all(|p| p.runs.is_empty()) && doc.floats.is_empty() {
        notices.push("no text or pictures were found".into());
    }
    Ok(PdfImport {
        doc,
        notices,
        converted: true,
    })
}

fn is_scan(image: &PlacedImage, page: &PageItems) -> bool {
    image.bounds.width() * image.bounds.height() > 0.7 * page.width * page.height
}

// ------------------------------------------------------------------ headers and footers

/// Replaces every number by `#` and returns the numbers.
fn numbers(text: &str) -> (String, Vec<String>) {
    let mut pattern = String::new();
    let mut found: Vec<String> = Vec::new();
    let mut inside = false;
    for c in text.chars() {
        if c.is_ascii_digit() {
            if inside {
                if let Some(n) = found.last_mut() {
                    n.push(c);
                }
            } else {
                pattern.push('#');
                found.push(c.to_string());
            }
            inside = true;
        } else {
            pattern.push(c);
            inside = false;
        }
    }
    (pattern, found)
}

/// What is printed above and below the text of one page.
#[derive(Clone, Default)]
struct PageRunning {
    header: Vec<Running>,
    footer: Vec<Running>,
    /// Pictures above and below the text, with the number that alike ones share.
    pictures: Vec<(bool, usize, PlacedImage)>,
    number: Option<i64>,
}

impl PageRunning {
    /// The same for pages that differ in nothing but their number.
    fn key(&self) -> String {
        let mut key = String::new();
        for running in self.header.iter().chain(&self.footer) {
            let text = running.row.text();
            let text = match &running.number {
                Some(number) => text.replacen(number.as_str(), "#", 1),
                None => text,
            };
            let _ = writeln!(
                key,
                "{}|{text}|{:.0}",
                running.is_header,
                running.row.y / 4.0
            );
        }
        for (is_header, which, image) in &self.pictures {
            let place = |v: f64| (v / 4.0).round();
            let (x, y) = (place(image.bounds.x0), place(image.bounds.y0));
            let _ = writeln!(key, "{is_header}|{which}|{x}|{y}");
        }
        key
    }
}

/// Whether a picture is above the text, which one it is and where it stands
type Place = (bool, usize, i64, i64);

/// Takes pictures out of the pages that come back in the same place above or below the text.
fn take_running_pictures(
    pages: &mut [PageItems],
    rows: &[Vec<Row>],
    pictures: &[Picture],
    found: &mut [PageRunning],
) {
    let mut kinds: HashMap<&[u8], usize> = HashMap::new();
    let kinds: Vec<usize> = pictures
        .iter()
        .enumerate()
        .map(|(n, p)| *kinds.entry(p.bytes.as_slice()).or_insert(n))
        .collect();
    let mut seen: BTreeMap<Place, Vec<(usize, usize)>> = BTreeMap::new();
    for (p, (page, rows)) in pages.iter().zip(rows).enumerate() {
        for (i, image) in page.images.iter().enumerate() {
            let b = &image.bounds;
            let is_header = if b.y1 < page.height * 0.2 {
                true
            } else if b.y0 > page.height * 0.8 {
                false
            } else {
                continue;
            };
            // Not in the middle of the text
            let apart = rows.iter().all(|r| {
                let middle = f64::midpoint(r.top(), r.bottom());
                if is_header {
                    middle > b.y0
                } else {
                    middle < b.y1
                }
            });
            if apart {
                let place = |v: f64| (v / 4.0).round() as i64;
                let key = (is_header, kinds[image.picture], place(b.x0), place(b.y0));
                seen.entry(key).or_default().push((p, i));
            }
        }
    }
    let mut remove = Vec::new();
    for ((is_header, which, ..), places) in seen {
        if places.len() < 2 || places.windows(2).any(|w| w[0].0 == w[1].0) {
            continue;
        }
        for (p, i) in places {
            let mut image = pages[p].images[i].clone();
            image.behind = true;
            found[p].pictures.push((is_header, which, image));
            remove.push((p, i));
        }
    }
    remove.sort_unstable();
    for (p, i) in remove.into_iter().rev() {
        pages[p].images.remove(i);
    }
    // What is alone below the text of its page must not become a part of the text.
    for (page, rows) in pages.iter_mut().zip(rows) {
        let end = rows.last().map(Row::bottom);
        for image in &mut page.images {
            let is_low = image.bounds.y0 > page.height * 0.88;
            image.behind |= is_low && end.is_some_and(|end| end < image.bounds.y0);
        }
    }
}

/// The headers and footers of pages from `first` on, as Word organizes them.
struct Stretch {
    first: usize,
    title_page: Option<PageRunning>,
    normal: PageRunning,
    even: Option<PageRunning>,
    number: Option<i64>,
}

fn take_running(
    pages: &mut [PageItems],
    rows: &mut [Vec<Row>],
    has_tables: &[bool],
    pictures: &[Picture],
) -> Vec<Stretch> {
    let bucket = |row: &Row| (row.y / 3.0).round() as i64;
    let candidate = |page: &PageItems, rows: &[Row], i: usize| {
        let row = &rows[i];
        if i < 3 && row.y < page.height * 0.14 {
            Some(true)
        } else if i + 3 >= rows.len() && row.y > page.height * 0.86 {
            Some(false)
        } else {
            None
        }
    };
    let mut seen: BTreeMap<(bool, i64), Vec<(usize, usize)>> = BTreeMap::new();
    for (p, (page, rows)) in pages.iter().zip(rows.iter()).enumerate() {
        for (i, row) in rows.iter().enumerate() {
            if let Some(header) = candidate(page, rows, i) {
                seen.entry((header, bucket(row))).or_default().push((p, i));
            }
        }
    }
    // How far printed page numbers are ahead of the position in the file.
    let mut offsets: BTreeMap<i64, usize> = BTreeMap::new();
    for (p, i) in seen.values().flatten() {
        for n in numbers(&rows[*p][*i].text()).1 {
            if let Ok(n) = n.parse::<i64>() {
                *offsets.entry(n - *p as i64).or_default() += 1;
            }
        }
    }
    let offset = offsets
        .iter()
        .max_by_key(|(_, n)| **n)
        .filter(|(o, n)| **n >= 2 && (-500..=5000).contains(*o))
        .map(|(o, _)| *o);

    let mut found: Vec<PageRunning> = vec![PageRunning::default(); pages.len()];
    let mut remove = Vec::new();
    let content: Vec<usize> = rows.iter().map(Vec::len).collect();
    let full_pages = content.iter().filter(|n| **n > 0).count();
    for ((is_header, _), places) in seen {
        let number_of = |p: usize, i: usize| {
            let wanted = (p as i64 + offset?).to_string();
            let found = numbers(&rows[p][i].text()).1;
            found.contains(&wanted).then_some(wanted)
        };
        let mut texts: HashMap<String, usize> = HashMap::new();
        for (p, i) in &places {
            let text = rows[*p][*i].text();
            let text = number_of(*p, *i).map_or(text.clone(), |n| text.replacen(&n, "#", 1));
            *texts.entry(text).or_default() += 1;
        }
        // Text that comes back, and lines with the page number, wherever most pages have one.
        let numbered = places.iter().filter(|(p, i)| number_of(*p, *i).is_some());
        let mostly_numbered = numbered.count() * 10 >= places.len() * 7;
        let common = places.len() >= 3 && places.len() * 5 >= full_pages * 2;
        // Pages with a single line each have no header, but little text.
        let alone = places
            .iter()
            .filter(|(p, _)| content[*p] == 1 && pages[*p].images.is_empty() && !has_tables[*p]);
        if alone.count() * 2 > places.len() {
            continue;
        }
        for (p, i) in places {
            let row = &rows[p][i];
            let number = number_of(p, i);
            let text = row.text();
            let text = number
                .as_ref()
                .map_or(text.clone(), |n| text.replacen(n, "#", 1));
            let repeats = texts[&text];
            let everywhere = repeats >= 2 && repeats * 2 >= full_pages;
            let set_apart = {
                let near = if is_header {
                    rows[p].get(i + 1)
                } else {
                    i.checked_sub(1).map(|i| &rows[p][i])
                };
                near.is_none_or(|n| (n.y - row.y).abs() > 1.5 * n.size.max(row.size))
            };
            let varies =
                common && set_apart && (mostly_numbered && number.is_some() || repeats >= 3);
            if !everywhere && !varies {
                continue;
            }
            let page = &mut pages[p];
            let line = page.horizontal.iter().position(|r| {
                let distance = if is_header {
                    r.at - row.y
                } else {
                    row.top() - r.at
                };
                r.to - r.from > page.width * 0.25 && (0.0..row.size * 2.0).contains(&distance)
            });
            let running = Running {
                row: row.clone(),
                is_header,
                line: line.map(|i| {
                    let rule = page.horizontal.remove(i);
                    // The line height given to the row reaches this far.
                    let (top, bottom) = (row.y - 0.93 * row.size, row.y + 0.24 * row.size);
                    let distance = if is_header {
                        rule.at - bottom
                    } else {
                        top - rule.at
                    };
                    (rule, distance.clamp(0.0, 31.0).round())
                }),
                number,
            };
            if running.number.is_some() {
                found[p].number = offset.map(|o| p as i64 + o);
            }
            if is_header {
                found[p].header.push(running);
            } else {
                found[p].footer.push(running);
            }
            remove.push((p, i));
        }
    }
    remove.sort_unstable();
    for (p, i) in remove.into_iter().rev() {
        rows[p].remove(i);
    }
    take_running_pictures(pages, rows, pictures, &mut found);
    stretches(&found, &content)
}

/// Divides the pages into as few parts as possible that each need only one set of headers.
fn stretches(pages: &[PageRunning], content: &[usize]) -> Vec<Stretch> {
    let keys: Vec<String> = pages.iter().map(PageRunning::key).collect();
    // Empty pages go with anything.
    let fits = |p: usize, key: &str| keys[p] == key || content[p] == 0;
    let mut out: Vec<Stretch> = Vec::new();
    let mut first = 0;
    while first < pages.len() {
        let same = |from: usize, step: usize| {
            let mut p = from;
            while p < pages.len() && fits(p, &keys[from + (p - from) % step]) {
                p += 1;
            }
            p
        };
        let number = |p: usize| pages[p].number.unwrap_or(p as i64 + 1);
        let alternating = |from: usize| {
            let even = usize::from(number(from).rem_euclid(2) != 0);
            let normal = pages.get(from + 1 - even)?;
            Some((normal.clone(), pages.get(from + even)?.clone()))
        };
        let plain = same(first, 1);
        let titled = if first + 1 < pages.len() {
            same(first + 1, 1)
        } else {
            0
        };
        let double = same(first, 2);
        let titled_double = if first + 1 < pages.len() {
            same(first + 1, 2)
        } else {
            0
        };
        let mut stretch = Stretch {
            first,
            title_page: None,
            normal: pages[first].clone(),
            even: None,
            number: pages[first].number,
        };
        let mut end = plain;
        if titled > end + 1 || titled == pages.len() && titled > end {
            end = titled;
            stretch.title_page = Some(pages[first].clone());
            stretch.normal = pages[first + 1].clone();
        }
        if double > end + 1
            && let Some((normal, even)) = alternating(first)
        {
            end = double;
            stretch.title_page = None;
            (stretch.normal, stretch.even) = (normal, Some(even));
        }
        if titled_double > end + 1
            && let Some((normal, even)) = alternating(first + 1)
        {
            end = titled_double;
            stretch.title_page = Some(pages[first].clone());
            (stretch.normal, stretch.even) = (normal, Some(even));
        }
        // The first page may leave out its number.
        if stretch.number.is_none() {
            let numbered = (first..end).find_map(|p| Some((p, pages[p].number?)));
            stretch.number = numbered.map(|(p, n)| n - (p - first) as i64);
        }
        out.push(stretch);
        first = end.max(first + 1);
    }
    out
}

// ------------------------------------------------------------------ paragraphs

struct Layout {
    metrics: Metrics,
    sections: Vec<SectionDraft>,
    /// First pages of the stretches, and the current one.
    stretches: Vec<usize>,
    stretch: usize,
    /// How many lines end at each distance from the left, in points.
    ends: BTreeMap<i64, usize>,
    justified: bool,
}

impl Layout {
    fn page(
        &mut self,
        page: &mut PageItems,
        tables: Vec<FoundTable>,
        rows: Vec<Row>,
        areas: &mut Vec<Rect>,
    ) {
        let size = (page.width, page.height);
        for row in &rows {
            *self.ends.entry(row.x1().round() as i64).or_default() += 1;
        }
        let mut elements: Vec<Element> = rows.into_iter().map(Element::Row).collect();
        elements.extend(tables.into_iter().map(Element::Table));
        let mut background = Vec::new();
        for image in std::mem::take(&mut page.images) {
            let covers_text = elements
                .iter()
                .filter(|e| {
                    let middle = f64::midpoint(e.top(), e.bottom());
                    matches!(e, Element::Row(r) if image.bounds.contains(f64::midpoint(r.x0(), r.x1()), middle))
                })
                .count();
            let beside_table = elements.iter().any(|e| {
                let Element::Table(t) = e else { return false };
                let (a, b) = (&t.bounds, &image.bounds);
                let common = a.y1.min(b.y1) - a.y0.max(b.y0);
                let next_to =
                    common > 0.5 * b.height() && (a.x1 <= b.x0 + 3.0 || b.x1 <= a.x0 + 3.0);
                let under = common > 0.3 * a.height().min(b.height()) && a.common(b).is_some();
                next_to || under
            });
            if image.behind || beside_table || covers_text > 0 && !page.hidden_text {
                background.push(image);
            } else {
                elements.push(Element::Image(image));
            }
        }
        for rule in std::mem::take(&mut page.horizontal) {
            if rule.to - rule.from > page.width * 0.12
                && rule.thickness < 6.0
                && rule.color != Color::WHITE
            {
                elements.push(Element::Rule(rule));
            }
        }
        elements.sort_by(|a, b| a.top().total_cmp(&b.top()));

        let solid = elements.iter().filter(|e| !matches!(e, Element::Rule(_)));
        let area = solid.clone().fold(None, |r: Option<Rect>, e| {
            let (x0, x1) = match e {
                Element::Row(r) => (r.x0(), r.x1()),
                Element::Table(t) => {
                    let sides = t.padding.map_or(CELL_PADDING, |_| 0.0);
                    (t.bounds.x0 + sides, t.bounds.x1 - sides)
                }
                Element::Image(i) => (i.bounds.x0, i.bounds.x1),
                Element::Rule(r) => (r.from, r.to),
            };
            let r = r.unwrap_or(Rect {
                x0,
                y0: e.top(),
                x1,
                y1: e.bottom(),
            });
            Some(Rect {
                x0: r.x0.min(x0),
                y0: r.y0.min(e.top()),
                x1: r.x1.max(x1),
                y1: r.y1.max(e.bottom()),
            })
        });
        let area = area.unwrap_or(Rect {
            x0: 72.0,
            y0: 72.0,
            x1: page.width - 72.0,
            y1: page.height - 72.0,
        });
        areas.push(area);

        let first_page = self.sections.is_empty();
        let same_size = self
            .sections
            .last()
            .is_some_and(|s| (s.size.0 - size.0).abs() < 2.0 && (s.size.1 - size.1).abs() < 2.0);
        let mut fresh = true;
        let mut bands = bands(elements);
        let page_index = areas.len() - 1;
        let wanted = self
            .stretches
            .iter()
            .rposition(|first| *first <= page_index);
        let wanted = wanted.unwrap_or(0);
        let mut turn = !first_page && wanted != self.stretch;
        if turn && same_size {
            // Never tear a paragraph apart for the sake of a header.
            let opening = bands.first_mut().and_then(|b| b.columns.first_mut());
            if let Some((left, right, elements)) = opening {
                let edges = (*left, *right);
                let start: Vec<Element> = elements.iter().take(6).cloned().collect();
                let (items, _) = self.flow(start, edges, area.y0);
                turn = !items.first().is_some_and(|i| self.continues(i));
            }
        }
        if turn || first_page {
            self.stretch = wanted;
        }
        let nothing = bands
            .iter()
            .flat_map(|b| &b.columns)
            .flat_map(|c| &c.2)
            .all(|e| matches!(e, Element::Rule(_)));
        let mut alone = None;
        if nothing {
            let mut rest = bands.drain(..).flat_map(|b| b.columns).flat_map(|c| c.2);
            alone = rest.find_map(|e| match e {
                Element::Rule(rule) => Some((rule, 0.0)),
                _ => None,
            });
        }
        if nothing && !first_page && same_size {
            // An empty page.
            self.push(Item {
                page: Some(page_index),
                page_top: Some(area.y0),
                line_below: alone.take(),
                area: (area.x0, area.x1),
                page_break: true,
                ..Item::default()
            });
        }
        let mut cursor = area.y0;
        // Where the items of this page begin
        let mut start: Option<(usize, usize)> = None;
        for band in bands {
            let columns = band.columns.len();
            let gutter = match band.columns.as_slice() {
                [a, b, ..] => b.0 - a.1,
                _ => 0.0,
            };
            if columns > 1
                && !fresh
                && let Some(last) = self.sections.last_mut().and_then(|s| s.items.last_mut())
            {
                // The space above columns belongs to what is above all of them.
                let starts = band.columns.iter().filter_map(|c| c.2.first());
                let start = starts.map(Element::top).fold(f64::INFINITY, f64::min);
                if start.is_finite() && start > cursor {
                    last.space_after += start - cursor;
                    cursor = start;
                }
            }
            let continues = self.sections.last().is_some_and(|s| s.columns == columns) && same_size;
            let new_page = fresh && (!same_size || turn);
            if !continues || new_page {
                self.sections.push(SectionDraft {
                    size,
                    columns,
                    gutter,
                    new_page,
                    stretch: self.stretch,
                    begins: fresh && (turn || first_page),
                    items: Vec::new(),
                });
            }
            let top = cursor;
            let mut bottom = cursor;
            let mut above = area.y1;
            for (place, (left, right, elements)) in band.columns.into_iter().enumerate() {
                let (left, right) = if columns == 1 {
                    (area.x0, area.x1)
                } else {
                    (left, right)
                };
                let (mut items, end) = self.flow(elements, (left, right), top);
                bottom = bottom.max(end);
                if fresh {
                    if same_size && !turn {
                        self.start_page(&mut items);
                    }
                    if let Some(first) = items.first_mut().filter(|i| new_page || i.page_break) {
                        first.page_top = Some(area.y0);
                        first.page = Some(page_index);
                    }
                    let last = self.sections.len().saturating_sub(1);
                    start = Some((last, self.sections.last().map_or(0, |s| s.items.len())));
                }
                fresh = false;
                let joined = !new_page && self.join(&mut items);
                // A column that is full ends by itself.
                let ends_early = place > 0 && area.y1 - above > 30.0;
                above = end;
                if ends_early
                    && !joined
                    && let Some(first) = items.first_mut()
                {
                    first.column_break = true;
                }
                for (i, item) in items.into_iter().enumerate() {
                    if i > 0 || !joined {
                        self.push(item);
                    }
                }
            }
            cursor = bottom;
        }
        if !background.is_empty() {
            let area = (area.x0, area.x1);
            let (section, first) = start.unwrap_or((self.sections.len().saturating_sub(1), 0));
            if self.sections.is_empty() || start.is_none() {
                self.push(Item {
                    area,
                    ..Item::default()
                });
            }
            if let Some(section) = self.sections.get_mut(section) {
                // Positioned relative to the page, so any paragraph on it will do. The first one
                // is the least likely to move to another page.
                let own = section.items.iter().skip(first);
                let own = own
                    .take_while(|i| !matches!(i.kind, Kind::Table(_)))
                    .count();
                if own == 0 {
                    let gap = Item {
                        area,
                        ..Item::default()
                    };
                    section.items.insert(first.min(section.items.len()), gap);
                }
                if let Some(anchor) = section.items.get_mut(first) {
                    anchor.floats.extend(
                        background
                            .into_iter()
                            .map(|i| (i, WrapMode::BehindText, 0.0)),
                    );
                }
            }
        }
        if self.sections.is_empty() {
            self.sections.push(SectionDraft {
                size,
                columns: 1,
                gutter: 0.0,
                new_page: true,
                stretch: self.stretch,
                begins: true,
                items: Vec::new(),
            });
        }
    }

    fn push(&mut self, item: Item) {
        if let Some(section) = self.sections.last_mut() {
            section.items.push(item);
        }
    }

    /// Starts a new page, unless a paragraph goes on from the page before.
    fn start_page(&self, items: &mut Vec<Item>) {
        let Some(first) = items.first() else {
            return;
        };
        if self.continues(first) {
            return;
        }
        if matches!(first.kind, Kind::Table(_)) {
            items.insert(
                0,
                Item {
                    area: first.area,
                    page_break: true,
                    ..Item::default()
                },
            );
        } else {
            items[0].page_break = true;
        }
    }

    fn continues(&self, next: &Item) -> bool {
        let last = self.sections.last().and_then(|s| s.items.last());
        let (Some(last), Kind::Text(next)) = (last, &next.kind) else {
            return false;
        };
        let Kind::Text(text) = &last.kind else {
            return false;
        };
        let (Some(end), Some(start)) = (text.rows.last(), next.rows.first()) else {
            return false;
        };
        let (closing, opening) = (end.text(), start.text());
        let sentence_over = closing.ends_with(['.', '!', '?', ':', ';', '”', '"']);
        let lower = opening.starts_with(char::is_lowercase);
        !text.tabbed
            && !next.tabbed
            && next.marker == Marker::None
            && size_key(end.size) == size_key(start.size)
            && last.line_below.is_none()
            && (lower || !sentence_over)
            && end.x1() + start.words[0].x1 - start.words[0].x0 > text.limit - end.size * 0.5
            && (lower || text.rows.len() > 1)
    }

    /// Appends the first of `items` to the last paragraph if it is the rest of it.
    fn join(&mut self, items: &mut [Item]) -> bool {
        let Some(first) = items.first_mut() else {
            return false;
        };
        if first.page_break || !self.continues(first) {
            return false;
        }
        let last = self.sections.last_mut().and_then(|s| s.items.last_mut());
        let (Some(last), Kind::Text(next)) = (last, &mut first.kind) else {
            return false;
        };
        let shift = last.area.0 - first.area.0;
        if let Kind::Text(text) = &mut last.kind {
            for mut row in std::mem::take(&mut next.rows) {
                for word in &mut row.words {
                    word.x0 += shift;
                    word.x1 += shift;
                }
                text.rows.push(row);
            }
        }
        last.floats.append(&mut first.floats);
        last.line_below = first.line_below.take();
        true
    }

    /// Lays out one column. Returns the items and where they end.
    fn flow(&mut self, elements: Vec<Element>, area: (f64, f64), top: f64) -> (Vec<Item>, f64) {
        let rows: Vec<(f64, f64, f64)> = elements
            .iter()
            .filter_map(|e| match e {
                Element::Row(r) => Some((f64::midpoint(r.top(), r.bottom()), r.x0(), r.x1())),
                _ => None,
            })
            .collect();
        let beside = |b: &Rect| {
            let next_to = rows
                .iter()
                .filter(|(y, x0, x1)| {
                    *y > b.y0 && *y < b.y1 && (*x0 > b.x1 - 2.0 || *x1 < b.x0 + 2.0)
                })
                .count();
            next_to >= 2
        };
        let mut floating: Vec<PlacedImage> = Vec::new();
        let mut items: Vec<Item> = Vec::new();
        let mut pending: Vec<Row> = Vec::new();
        let mut cursor = top;
        let mut waiting: Vec<PlacedImage> = Vec::new();
        let mut lines: Vec<(Rule, usize)> = Vec::new();
        for element in elements {
            match element {
                Element::Row(row) => pending.push(row),
                Element::Image(image) if beside(&image.bounds) => {
                    floating.push(image.clone());
                    waiting.push(image);
                }
                Element::Image(image) => {
                    self.text(
                        &mut pending,
                        area,
                        &mut cursor,
                        &mut items,
                        &floating,
                        &mut waiting,
                    );
                    // Pictures next to each other share a paragraph.
                    if let Some(Item {
                        kind: Kind::Images(row),
                        ..
                    }) = items.last_mut()
                        && row.iter().all(|i| {
                            i.bounds.x1 <= image.bounds.x0 + 2.0
                                || i.bounds.x0 >= image.bounds.x1 - 2.0
                        })
                        && image.bounds.y0 < cursor - 0.5 * image.bounds.height()
                    {
                        cursor = cursor.max(image.bounds.y1);
                        row.push(image);
                        row.sort_by(|a, b| a.bounds.x0.total_cmp(&b.bounds.x0));
                        continue;
                    }
                    items.push(Item {
                        area,
                        space_before: (image.bounds.y0 - cursor).max(0.0),
                        top: image.bounds.y0,
                        bottom: image.bounds.y1,
                        kind: Kind::Images(vec![image.clone()]),
                        ..Item::default()
                    });
                    cursor = image.bounds.y1;
                }
                Element::Table(table) => {
                    self.text(
                        &mut pending,
                        area,
                        &mut cursor,
                        &mut items,
                        &floating,
                        &mut waiting,
                    );
                    let gap = (table.bounds.y0 - cursor).max(0.0);
                    let end = table.bounds.y1;
                    match items.last_mut() {
                        Some(Item {
                            kind: Kind::Table(_),
                            ..
                        }) => items.push(Item {
                            area,
                            space_before: gap - 2.0,
                            top: cursor,
                            bottom: table.bounds.y0,
                            ..Item::default()
                        }),
                        Some(before) => before.space_after = gap,
                        None => {}
                    }
                    items.push(Item {
                        area,
                        top: table.bounds.y0,
                        bottom: end,
                        kind: Kind::Table(table),
                        ..Item::default()
                    });
                    cursor = end;
                }
                Element::Rule(rule) => {
                    self.text(
                        &mut pending,
                        area,
                        &mut cursor,
                        &mut items,
                        &floating,
                        &mut waiting,
                    );
                    lines.push((rule, items.len()));
                }
            }
        }
        self.text(
            &mut pending,
            area,
            &mut cursor,
            &mut items,
            &floating,
            &mut waiting,
        );
        for (rule, next) in lines {
            place_line(rule, next, &mut items);
        }
        // Programs do not agree whether the space above a paragraph counts for the position of
        // what is anchored to it, so that space goes to what is before it.
        let mut i = 1;
        while i < items.len() {
            let (before, item) = items.split_at_mut(i);
            let (before, item) = (&mut before[i - 1], &mut item[0]);
            let anchors = !(item.lines.is_empty() && item.floats.is_empty());
            if anchors && !item.page_break && item.space_before > 0.0 {
                let space = std::mem::take(&mut item.space_before);
                if matches!(before.kind, Kind::Table(_)) {
                    let gap = Item {
                        area,
                        space_before: space,
                        top: before.bottom,
                        bottom: item.top,
                        ..Item::default()
                    };
                    items.insert(i, gap);
                } else {
                    before.space_after = before.space_after.max(space);
                }
            }
            i += 1;
        }
        for image in waiting {
            items.push(Item {
                area,
                kind: Kind::Images(vec![image]),
                ..Item::default()
            });
        }
        (items, cursor)
    }

    fn text(
        &mut self,
        rows: &mut Vec<Row>,
        area: (f64, f64),
        cursor: &mut f64,
        items: &mut Vec<Item>,
        floating: &[PlacedImage],
        waiting: &mut Vec<PlacedImage>,
    ) {
        let rows = std::mem::take(rows);
        if rows.is_empty() {
            return;
        }
        for mut block in self.paragraphs(rows, area, floating) {
            if let [only] = block.rows.as_slice()
                && self.metrics.body.is_finite()
            {
                // Lines set close together.
                let room = (only.y - *cursor) / 0.8;
                block.line_height = block.line_height.min(room.max(only.size));
            }
            let (first, last) = (&block.rows[0], &block.rows[block.rows.len() - 1]);
            let top = first.y - block.line_height * 0.8;
            let end = last.y + block.line_height * 0.2;
            let anchored: Vec<_> = waiting.extract_if(.., |i| i.bounds.y0 < end).collect();
            items.push(Item {
                area,
                space_before: (top - *cursor).max(0.0),
                top,
                bottom: end,
                floats: anchored
                    .into_iter()
                    .map(|i| {
                        let offset = i.bounds.y0 - top;
                        (i, WrapMode::Square, offset)
                    })
                    .collect(),
                kind: Kind::Text(block),
                ..Item::default()
            });
            *cursor = end;
        }
    }

    fn paragraphs(
        &mut self,
        rows: Vec<Row>,
        area: (f64, f64),
        floating: &[PlacedImage],
    ) -> Vec<TextBlock> {
        let markers: Vec<Marker> = rows.iter().map(marker).collect();
        let tabbed: Vec<bool> = rows
            .iter()
            .zip(&markers)
            .map(|(r, m)| segments(r, usize::from(*m != Marker::None)).len() > 1)
            .collect();
        let bold = |r: &Row| {
            r.words
                .iter()
                .flat_map(|w| &w.pieces)
                .all(|(_, look)| look.face.bold)
        };
        let bolds: Vec<bool> = rows.iter().map(bold).collect();

        // First split where the look or the distance changes, …
        let mut starts = vec![0];
        for i in 1..rows.len() {
            let (p, c) = (&rows[i - 1], &rows[i]);
            let distance = c.y - p.y;
            let block = starts[starts.len() - 1];
            let usual = if i - block >= 2 {
                rows[i - 1].y - rows[i - 2].y
            } else if rows.get(i + 1).is_some_and(|n| {
                size_key(n.size) == size_key(c.size)
                    && n.y - c.y > 0.9 * c.size
                    && n.y - c.y < 2.2 * c.size
            }) {
                (rows[i + 1].y - c.y).max(self.metrics.leading(c.size))
            } else {
                self.metrics.leading(c.size)
            };
            let split = distance > usual * 1.2
                || (p.size - c.size).abs() > 0.08 * p.size.max(c.size)
                || tabbed[i]
                || tabbed[i - 1]
                || markers[i] == Marker::Bullet
                || (bolds[i - 1] != bolds[i] && (bolds[i - 1] || !bolds[i]) && i - block == 1)
                || p.right_to_left != c.right_to_left;
            if split {
                starts.push(i);
            }
        }
        starts.push(rows.len());

        // … then where a line ended although there was room for the next word.
        let mut blocks = Vec::new();
        let mut rows = rows.into_iter();
        for range in starts.windows(2) {
            let block: Vec<Row> = rows.by_ref().take(range[1] - range[0]).collect();
            let markers = &markers[range[0]..range[1]];
            let tabbed = tabbed[range[0]];
            let limits: Vec<f64> = limits(&block, area, floating);
            let left = block.iter().map(Row::x0).fold(f64::INFINITY, f64::min);
            let indent = |r: &Row| r.x0() > left + 0.8 * r.size;
            let centered = block.len() > 1
                && block.iter().all(|r| is_centered(r, area))
                && block.iter().any(|r| (r.x0() - block[0].x0()).abs() > 2.0);
            let hanging = markers[0] == Marker::None
                && block.len() >= 3
                && !indent(&block[0])
                && block.iter().filter(|r| indent(r)).count() * 2 >= block.len();
            let mut current: Vec<Row> = Vec::new();
            let mut start = 0;
            let mut cuts = Vec::new();
            for i in 1..block.len() {
                let (p, c) = (&block[i - 1], &block[i]);
                let word = c.words[0].x1 - c.words[0].x0;
                let gap = 0.25 * c.size;
                let room = if centered {
                    p.x1() - p.x0() + gap + word < (area.1 - area.0) * 0.8
                } else {
                    p.x1() + gap + word < limits[i - 1] - 1.0
                };
                let steps_in = if hanging {
                    !indent(c)
                } else {
                    !centered && markers[start] == Marker::None && indent(c) && !indent(p)
                };
                let new_number =
                    markers[i] == Marker::Number && (markers[start] == Marker::Number || room);
                if !c.right_to_left && (room || steps_in) || new_number {
                    cuts.push(i);
                    start = i;
                }
            }
            for (i, row) in block.into_iter().enumerate() {
                if cuts.contains(&i) {
                    let limit = limits[i - 1];
                    let first = markers[i - current.len()];
                    self.finish_block(&mut current, first, tabbed, limit, &mut blocks);
                }
                current.push(row);
            }
            let first = markers.len() - current.len();
            let limit = limits[limits.len() - 1];
            self.finish_block(&mut current, markers[first], tabbed, limit, &mut blocks);
        }
        blocks
    }

    fn finish_block(
        &mut self,
        rows: &mut Vec<Row>,
        marker: Marker,
        tabbed: bool,
        limit: f64,
        blocks: &mut Vec<TextBlock>,
    ) {
        let rows = std::mem::take(rows);
        let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
            return;
        };
        let line_height = if rows.len() > 1 {
            (last.y - first.y) / (rows.len() - 1) as f64
        } else {
            self.metrics.leading(first.size)
        };
        let full = |r: &Row| (r.x1() - limit).abs() < 1.2;
        if rows.len() >= 4 && rows[..rows.len() - 1].iter().all(full) {
            self.justified = true;
        }
        blocks.push(TextBlock {
            rows,
            line_height,
            limit,
            marker,
            tabbed,
        });
    }
}

/// Gives a line to the paragraph above or below it, or lets it stand by itself where it is.
fn place_line(rule: Rule, next: usize, items: &mut [Item]) {
    /// Word cannot put a border further away.
    const REACH: f64 = 31.0;
    let fits = |item: &Item| -> Option<Option<f64>> {
        let Kind::Text(text) = &item.kind else {
            return None;
        };
        let (left, right) = item.area;
        let alignment = block_alignment(text, item.area, false);
        let start = left + indents(text, left, alignment).0;
        let stands_out = 0.05 * (right - left);
        if rule.from > start + 4.0 || rule.from < start - stands_out.max(8.0) {
            return None;
        }
        let widest = text.rows.iter().map(Row::x1).fold(0.0, f64::max);
        if rule.to > right - 4.0 {
            // The margin is a little further to the right than the text.
            let exact = (text.rows.len() == 1).then_some(SLACK);
            (rule.to < right + stands_out.max(8.0)).then_some(exact)
        } else {
            let shorter = alignment == Alignment::Left && text.rows.len() == 1;
            (shorter && rule.to > widest - 1.0).then_some(Some(right + SLACK - rule.to))
        }
    };
    let above = next.checked_sub(1).and_then(|i| {
        let item = &items[i];
        let distance = (rule.at - item.bottom).max(0.0);
        let indent = fits(item).filter(|_| item.line_below.is_none() && distance <= REACH)?;
        Some((i, distance, indent))
    });
    let below = items.get(next).and_then(|item| {
        let distance = (item.top - rule.at).max(0.0);
        let indent = fits(item).filter(|_| item.line_above.is_none() && distance <= REACH)?;
        Some((next, distance, indent))
    });
    match (above, below) {
        (Some((i, distance, indent)), below)
            if below.is_none_or(|(_, other, _)| distance <= other) =>
        {
            let distance = distance.round();
            items[i].line_below = Some((rule, distance));
            items[i].indent_right = items[i].indent_right.or(indent);
            items[i].bottom += distance;
            close_up(items, next);
        }
        (_, Some((i, distance, indent))) => {
            let distance = distance.round();
            items[i].line_above = Some((rule, distance));
            items[i].indent_right = items[i].indent_right.or(indent);
            items[i].top -= distance;
            close_up(items, next);
        }
        _ => {
            let distance = |item: &Item| (item.top - rule.at).max(rule.at - item.bottom).max(0.0);
            let nearest = items
                .iter_mut()
                .filter(|i| !matches!(i.kind, Kind::Table(_)))
                .min_by(|a, b| distance(a).total_cmp(&distance(b)));
            if let Some(item) = nearest {
                item.lines.push(rule);
            }
        }
    }
}

/// Corrects the space between an item and the one before it.
fn close_up(items: &mut [Item], index: usize) {
    let Some((before, [item, ..])) = items.split_at_mut_checked(index) else {
        return;
    };
    let Some(before) = before.last_mut() else {
        let gone = item.line_above.as_ref().map_or(0.0, |(_, d)| *d);
        item.space_before = (item.space_before - gone).max(0.0);
        return;
    };
    let gap = (item.top - before.bottom).max(0.0);
    if matches!(item.kind, Kind::Table(_)) {
        before.space_after = gap;
    } else {
        item.space_before = gap;
    }
}

/// How far to the right each row could have reached.
fn limits(rows: &[Row], area: (f64, f64), floating: &[PlacedImage]) -> Vec<f64> {
    let widest = rows.iter().map(Row::x1).fold(0.0, f64::max);
    // A narrower paragraph is one whose lines end at the same place.
    let even = rows
        .iter()
        .filter(|r| widest - r.x1() < 3.0 * r.size)
        .count();
    let words: usize = rows.iter().map(|r| r.words.len()).sum();
    let narrower = even >= 3 && even * 3 >= rows.len() * 2 && words >= rows.len() * 4;
    let usual = if narrower || area.1 - widest < 0.05 * (area.1 - area.0) {
        widest
    } else {
        area.1
    };
    let blocked = |r: &Row| {
        floating.iter().position(|f| {
            let y = f64::midpoint(r.top(), r.bottom());
            y > f.bounds.y0 && y < f.bounds.y1 && f.bounds.x0 > r.x0()
        })
    };
    let places: Vec<Option<usize>> = rows.iter().map(blocked).collect();
    places
        .iter()
        .map(|place| match place {
            None => usual,
            Some(_) => rows
                .iter()
                .zip(&places)
                .filter(|(_, p)| *p == place)
                .map(|(r, _)| r.x1())
                .fold(0.0, f64::max),
        })
        .collect()
}

fn is_centered(row: &Row, area: (f64, f64)) -> bool {
    let (before, after) = (row.x0() - area.0, area.1 - row.x1());
    (before - after).abs() < 4.0 && before > (area.1 - area.0) * 0.05
}

fn marker(row: &Row) -> Marker {
    let [first, second, ..] = row.words.as_slice() else {
        return Marker::None;
    };
    if row.right_to_left {
        return Marker::None;
    }
    let text = first.text();
    let mut chars = text.chars();
    let gap = second.x0 - first.x1;
    if let (Some(c), None) = (chars.next(), chars.next())
        && BULLETS.contains(c)
        && (gap > 0.35 * row.size || !"-–—*·".contains(c))
    {
        return Marker::Bullet;
    }
    let body = text.trim_start_matches('(');
    let Some(body) = body.strip_suffix(['.', ')']) else {
        return Marker::None;
    };
    let number = body.len() <= 3 && !body.is_empty() && body.chars().all(|c| c.is_ascii_digit());
    let letter = body.len() == 1 && body.chars().all(|c| c.is_ascii_alphabetic());
    let roman = body.len() <= 5 && !body.is_empty() && body.chars().all(|c| "ivxIVX".contains(c));
    let nested = body.split('.').count() > 1
        && body
            .split('.')
            .all(|p| p.len() <= 2 && p.parse::<u8>().is_ok());
    if (number || letter || roman || nested) && gap > 0.2 * row.size {
        Marker::Number
    } else {
        Marker::None
    }
}

/// Parts of a row that are set apart like with tabs, and whether dots lead up to them.
fn segments(row: &Row, skip: usize) -> Vec<(Vec<Word>, bool)> {
    let is_leader = |t: &str| t.len() >= 2 && t.chars().all(|c| matches!(c, '.' | '…' | '_'));
    let mut out: Vec<(Vec<Word>, bool)> = Vec::new();
    let mut dots = false;
    let mut gaps: Vec<f64> = row.words.windows(2).map(|w| w[1].x0 - w[0].x1).collect();
    gaps.sort_by(f64::total_cmp);
    let usual = gaps.get(gaps.len() / 2).copied().unwrap_or(0.0);
    let alone = row.words.iter().filter(|w| w.text() == ".").count() >= 4;
    for word in row.words.iter().skip(skip) {
        let mut word = word.clone();
        let text = word.text();
        if is_leader(&text) && text.len() >= 4 || alone && text == "." {
            dots = true;
            continue;
        }
        // Dots stuck to the words around them.
        let mut trailing = false;
        if let [(only, look)] = word.pieces.as_mut_slice() {
            let cut = only.trim_end_matches('.').len();
            if only.len() - cut >= 4 {
                only.truncate(cut);
                trailing = true;
            } else if only.len() - only.trim_start_matches('.').len() >= 4 {
                *only = only.trim_start_matches('.').to_string();
                dots = true;
            } else if let Some((before, after)) = only.split_once("....") {
                let after = after.trim_start_matches('.').to_string();
                let look = look.clone();
                let before = before.to_string();
                let width = after.chars().count() as f64 * look.size * 0.5;
                let last = Word {
                    x0: word.x1 - width,
                    x1: word.x1,
                    pieces: vec![(after, look)],
                };
                word.pieces[0].0 = before;
                word.x1 = last.x0;
                match out.last_mut() {
                    Some((words, _)) if !dots => words.push(word),
                    _ => out.push((vec![word], dots)),
                }
                out.push((vec![last], true));
                dots = false;
                continue;
            }
        }
        let gap = out
            .last()
            .and_then(|(w, _)| w.last())
            .map(|w| word.x0 - w.x1);
        let apart = dots || gap.is_none_or(|g| g > 1.9 * row.size && g > 2.5 * usual.min(row.size));
        if apart || out.is_empty() {
            out.push((vec![word], dots));
        } else if let Some((words, _)) = out.last_mut() {
            words.push(word);
        }
        dots = trailing;
    }
    if row.right_to_left { Vec::new() } else { out }
}

// ------------------------------------------------------------------ document

struct Writer {
    /// Paragraphs that begin a page, with the number of the page
    starts: Vec<(usize, NodeId)>,
    /// Width of the letters of some fonts in percent
    widths: HashMap<Rc<Face>, u16>,
    doc: Document,
    media: Vec<Option<String>>,
    metrics: Metrics,
    next_float: u32,
    next_link: u32,
    next_story: u32,
}

#[derive(Default)]
struct Runs {
    list: Vec<Run>,
    links: Vec<HyperlinkSpan>,
    offset: usize,
}

impl Runs {
    fn push(
        &mut self,
        content: InlineKind,
        props: RunProps,
        link: Option<&Rc<str>>,
        next_link: &mut u32,
    ) {
        let start = self.offset;
        self.offset += content.logical_len();
        match (&content, self.list.last_mut()) {
            (
                InlineKind::Text(more),
                Some(Run {
                    content: InlineKind::Text(text),
                    props: known,
                    ..
                }),
            ) if *known == props => text.push_str(more),
            _ => self.list.push(Run {
                props,
                content,
                revision: None,
                passthrough: None,
            }),
        }
        let Some(link) = link else {
            return;
        };
        if let Some(last) = self.links.last_mut()
            && *last.target == **link
            && last.end_offset + 1 >= start
        {
            last.end_offset = self.offset;
            return;
        }
        self.links.push(HyperlinkSpan {
            id: *next_link,
            target: link.to_string(),
            tooltip: None,
            start_offset: start,
            end_offset: self.offset,
        });
        *next_link += 1;
    }

    fn last_text(&mut self) -> Option<&mut String> {
        match self.list.last_mut() {
            Some(Run {
                content: InlineKind::Text(text),
                ..
            }) => Some(text),
            _ => None,
        }
    }
}

impl Writer {
    fn write(
        &mut self,
        sections: Vec<SectionDraft>,
        areas: &[Rect],
        running: &[Stretch],
        ends: &BTreeMap<i64, usize>,
    ) {
        let low = |values: Vec<f64>, share: f64| {
            let mut v = values;
            v.sort_by(f64::total_cmp);
            v[((v.len() - 1) as f64 * share) as usize]
        };
        // Pages that stick out must not decide the margins of all others.
        let left = low(areas.iter().map(|a| a.x0).collect(), 0.1);
        let high = |values: Vec<f64>, share: f64| {
            let mut v = values;
            v.sort_by(f64::total_cmp);
            v[((v.len() - 1) as f64 * share).ceil() as usize]
        };
        let widest = high(areas.iter().map(|a| a.x1).collect(), 0.9);
        // Justified lines all end at the margin, while tables and long words may go beyond it.
        let lines: usize = ends.values().sum();
        let usual = ends.iter().max_by_key(|(_, n)| **n);
        // Where lines that are not justified end most often is no margin: others go beyond it.
        let beyond = |x: i64| ends.range(x + 2..).map(|(_, n)| n).sum::<usize>();
        let right = usual
            .filter(|(x, n)| **n * 8 >= lines && **n >= 8 && **x as f64 > widest * 0.8)
            .filter(|(x, n)| beyond(**x) * 4 <= **n)
            .map_or(widest, |(x, _)| *x as f64 + 0.5);
        let top = low(areas.iter().map(|a| a.y0).collect(), 0.1);
        let bottom = high(areas.iter().map(|a| a.y1).collect(), 0.95);

        let doubled = running.iter().any(|s| s.even.is_some());
        let mut stories = Vec::new();
        for stretch in running {
            let normal = self.stories(&stretch.normal, (left, right));
            let title = stretch
                .title_page
                .as_ref()
                .map(|p| self.stories(p, (left, right)));
            // The setting for even pages counts for the whole document.
            let even = match &stretch.even {
                Some(even) => self.stories(even, (left, right)),
                None if doubled => normal,
                None => (None, None),
            };
            stories.push((normal, title, even));
        }
        let mut expected = 1;
        let count = sections.len();
        for (i, section) in sections.into_iter().enumerate() {
            let (width, height) = section.size;
            let margin = |v: f64, size: f64| twips(v.clamp(size.min(200.0) * 0.05, size * 0.4));
            let stretch = running.get(section.stretch);
            let (normal, title, even) = stories.get(section.stretch).copied().unwrap_or_default();
            let title = title.filter(|_| section.begins);
            let edge = |pick: fn(&PageRunning) -> &Vec<Running>, last: bool| {
                let list = pick(&stretch?.normal);
                if last { list.last() } else { list.first() }.map(|r| r.row.clone())
            };
            let number = stretch
                .filter(|s| section.begins && s.number.is_some_and(|n| n != expected))
                .and_then(|s| u32::try_from(s.number?).ok());
            if let Some(stretch) = stretch.filter(|_| section.begins) {
                let next = running
                    .get(section.stretch + 1)
                    .map_or(stretch.first, |s| s.first);
                expected = stretch.number.unwrap_or(expected) + (next - stretch.first) as i64;
            }
            // Fonts differ a little in height; a page should still hold what it held.
            let slack = if count == 1 && areas.len() == 1 {
                ((height - bottom) * 0.5).max(6.0)
            } else {
                ((height - bottom) * 0.3).clamp(6.0, 12.0)
            };
            let props = SectionProps {
                page_width: twips(width),
                page_height: twips(height),
                orientation: if width > height {
                    Orientation::Landscape
                } else {
                    Orientation::Portrait
                },
                margin_left: margin(left, width),
                margin_right: margin(width - right - SLACK, width),
                margin_top: margin(top, height),
                margin_bottom: margin(height - bottom - slack, height),
                header_distance: margin(
                    edge(|p| &p.header, false).map_or(36.0, |r| r.top()),
                    height,
                ),
                footer_distance: margin(
                    edge(|p| &p.footer, true).map_or(36.0, |r| height - r.bottom()),
                    height,
                ),
                break_type: if section.new_page {
                    SectionBreakType::NextPage
                } else {
                    SectionBreakType::Continuous
                },
                columns: section.columns as u16,
                column_spacing: twips(section.gutter.max(7.0)),
                different_first_page: title.is_some(),
                different_odd_even: doubled,
                header_default: normal.0,
                footer_default: normal.1,
                header_first: title.and_then(|t| t.0),
                footer_first: title.and_then(|t| t.1),
                header_even: even.0,
                footer_even: even.1,
                page_number_start: number,
                ..SectionProps::default()
            };
            let mut items = section.items;
            for item in &mut items {
                if let Some(from) = item.page_top {
                    let more = (from - f64::from(props.margin_top.0) / 20.0).max(0.0);
                    if matches!(item.kind, Kind::Table(_)) {
                        continue;
                    }
                    item.space_before += more;
                }
            }
            let mut blocks = self.blocks(items);
            if !matches!(blocks.last(), Some(Block::Paragraph(_)))
                && (i + 1 == count || blocks.is_empty())
            {
                blocks.push(self.empty(0.0, false));
            }
            self.doc.sections.push(Section { props, blocks });
        }
        self.doc.selection = kata_model::Selection::caret(kata_model::DocPos::body(
            self.doc.first_paragraph_id(),
            0,
        ));
        self.doc.mark_all_dirty();
    }

    /// The header and the footer of a kind of page.
    fn stories(&mut self, page: &PageRunning, area: (f64, f64)) -> (Option<u32>, Option<u32>) {
        let mut both = [true, false].map(|is_header| {
            let rows = if is_header {
                &page.header
            } else {
                &page.footer
            };
            let images = page.pictures.iter().filter(|(h, ..)| *h == is_header);
            let images: Vec<PlacedImage> = images.map(|(.., i)| i.clone()).collect();
            self.story(rows, &images, is_header, area)
        });
        (both[0].take(), both[1].take())
    }

    fn story(
        &mut self,
        rows: &[Running],
        images: &[PlacedImage],
        is_header: bool,
        area: (f64, f64),
    ) -> Option<u32> {
        if rows.is_empty() && images.is_empty() {
            return None;
        }
        let mut blocks = Vec::new();
        for running in rows {
            let row = running.row.clone();
            let block = TextBlock {
                line_height: row.size * 1.17,
                limit: area.1,
                marker: Marker::None,
                tabbed: segments(&row, 0).len() > 1,
                rows: vec![row],
            };
            let mut item = Item {
                area,
                ..Item::default()
            };
            if is_header {
                item.line_below.clone_from(&running.line);
            } else {
                item.line_above.clone_from(&running.line);
            }
            // Not a heading, whatever its size.
            let headings = std::mem::take(&mut self.metrics.headings);
            let body = std::mem::replace(&mut self.metrics.body, f64::INFINITY);
            blocks.push(self.paragraph(&item, &block, running.number.as_deref()));
            self.metrics.headings = headings;
            self.metrics.body = body;
        }
        if blocks.is_empty() {
            blocks.push(self.empty(1.0, false));
        }
        if let Some(Block::Paragraph(anchor)) = blocks.first().copied() {
            for image in images {
                self.float(anchor, image, WrapMode::BehindText, 0.0, area);
            }
        }
        let id = self.next_story;
        self.next_story += 1;
        let story = HeaderFooterStory { id, blocks };
        if is_header {
            self.doc.headers.insert(id, story);
        } else {
            self.doc.footers.insert(id, story);
        }
        Some(id)
    }

    fn insert(&mut self, props: ParagraphProps, runs: Runs) -> NodeId {
        let id = self.doc.alloc_node_id();
        let mut paragraph = Paragraph::new(id, props);
        paragraph.runs = runs.list;
        paragraph.hyperlinks = runs.links;
        paragraph.normalize_runs();
        self.doc.paragraphs.insert(id, paragraph);
        id
    }

    fn empty(&mut self, height: f64, page_break: bool) -> Block {
        let props = ParagraphProps {
            space_before: Some(Twip::ZERO),
            space_after: Some(Twip::ZERO),
            line_spacing: Some(LineSpacing::Exact(twips(height.max(1.0)))),
            page_break_before: page_break.then_some(true),
            ..ParagraphProps::default()
        };
        Block::Paragraph(self.insert(props, Runs::default()))
    }

    /// A paragraph of hardly any height that sends what follows to the next column.
    fn column_break(&mut self) -> Block {
        let block = self.empty(1.0, false);
        if let Block::Paragraph(id) = &block
            && let Some(paragraph) = self.doc.paragraphs.get_mut(id)
        {
            paragraph.runs = vec![Run {
                props: RunProps::default(),
                content: InlineKind::ColumnBreak,
                revision: None,
                passthrough: None,
            }];
        }
        block
    }

    fn blocks(&mut self, items: Vec<Item>) -> Vec<Block> {
        let mut blocks = Vec::new();
        for item in items {
            if item.column_break {
                blocks.push(self.column_break());
            }
            let block = match &item.kind {
                Kind::Empty => self.empty(item.space_before, item.page_break),
                Kind::Text(text) => self.paragraph(&item, text, None),
                Kind::Images(images) => self.pictures(&item, images),
                Kind::Table(_) => {
                    if let Kind::Table(table) = item.kind {
                        let table = self.table(table, item.area);
                        if let (Some(page), Block::Table(id)) = (item.page, &table)
                            && let Some(row) = self.doc.tables[id].rows.first()
                            && let Some(Block::Paragraph(first)) =
                                row.cells.first().and_then(|c| c.blocks.first())
                        {
                            self.starts.push((page, *first));
                        }
                        blocks.push(table);
                    }
                    continue;
                }
            };
            if let Block::Paragraph(anchor) = block {
                self.starts.extend(item.page.map(|page| (page, anchor)));
                for (image, wrap, offset) in &item.floats {
                    self.float(anchor, image, *wrap, *offset, item.area);
                }
                for rule in &item.lines {
                    self.line(anchor, rule, &item);
                }
            }
            blocks.push(block);
        }
        blocks
    }

    fn look(&self, look: &Look, heading: bool) -> RunProps {
        let toggle = |on: bool| match (on, heading) {
            (true, _) => ToggleProp::ToggleOn,
            (false, true) => ToggleProp::ForceOff,
            (false, false) => ToggleProp::Inherit,
        };
        RunProps {
            font: Some(FontRef::Direct(look.face.family.clone())),
            size: Some(HalfPt(size_key(look.size).clamp(2, 3276) as u16)),
            bold: toggle(look.face.bold),
            italic: toggle(look.face.italic),
            underline: look.underline.then_some(UnderlineStyle::Single),
            strike: if look.strike {
                ToggleProp::ToggleOn
            } else {
                ToggleProp::Inherit
            },
            color: (heading || look.color != Color::BLACK).then_some(ColorValue::Rgb(look.color)),
            highlight: look.background,
            vertical_align: match look.script {
                1 => Some(VerticalAlign::Superscript),
                -1 => Some(VerticalAlign::Subscript),
                _ => None,
            },
            scale: self.widths.get(&look.face).copied(),
            spacing: (look.spacing != 0).then_some(Twip(look.spacing)),
            ..RunProps::default()
        }
    }

    fn words(
        &mut self,
        out: &mut Runs,
        words: &[Word],
        heading: bool,
        number: Option<&str>,
        no_highlight: bool,
    ) {
        for (i, word) in words.iter().enumerate() {
            if i > 0
                && let Some((_, before)) = words[i - 1].pieces.last()
            {
                let next = &word.pieces[0].1;
                // The space around words in a typewriter font is that of the text around them.
                let fixed =
                    |l: &Look| l.face.family.contains("Courier") || l.face.family.contains("Mono");
                let source = if fixed(before) && !fixed(next) {
                    next
                } else {
                    before
                };
                let mut props = self.look(source, heading);
                if !before.underline {
                    props.underline = None;
                }
                if !next.underline {
                    props.underline = None;
                }
                if !next.strike {
                    props.strike = ToggleProp::Inherit;
                }
                if no_highlight || next.background != before.background {
                    props.highlight = None;
                }
                props.vertical_align = None;
                let link = before
                    .link
                    .as_ref()
                    .filter(|l| next.link.as_ref() == Some(l));
                out.push(
                    InlineKind::Text(" ".into()),
                    props,
                    link,
                    &mut self.next_link,
                );
            }
            for (text, look) in &word.pieces {
                let mut props = self.look(look, heading);
                if no_highlight {
                    props.highlight = None;
                }
                let place = number.and_then(|n| {
                    let at = text.find(n)?;
                    let end = at + n.len();
                    let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
                    (!digit(text[..at].chars().next_back()) && !digit(text[end..].chars().next()))
                        .then_some((at, end))
                });
                let mut push = |content| {
                    out.push(
                        content,
                        props.clone(),
                        look.link.as_ref(),
                        &mut self.next_link,
                    );
                };
                if let Some((at, end)) = place {
                    push(InlineKind::Text(text[..at].into()));
                    push(InlineKind::Field {
                        code: "PAGE".into(),
                        cached_result: text[at..end].into(),
                        flags: kata_model::FieldFlags::default(),
                    });
                    push(InlineKind::Text(text[end..].into()));
                } else {
                    push(InlineKind::Text(text.clone()));
                }
            }
        }
    }

    fn heading_level(&self, item: &Item, text: &TextBlock) -> Option<u8> {
        let first = &text.rows[0];
        let content = text
            .rows
            .iter()
            .map(Row::text)
            .collect::<Vec<_>>()
            .join(" ");
        if text.rows.len() > 3
            || content.len() > 200
            || text.tabbed
            || text.marker == Marker::Bullet
            || content.chars().filter(|c| c.is_alphabetic()).count() < 2
            || item.area.1 - item.area.0 <= 0.0
        {
            return None;
        }
        let rank = self
            .metrics
            .headings
            .iter()
            .position(|s| *s == size_key(first.size));
        if let Some(rank) = rank {
            return Some((rank as u8 + 1).min(3));
        }
        let bold = first
            .words
            .iter()
            .flat_map(|w| &w.pieces)
            .all(|(_, look)| look.face.bold);
        let numbered = first.words.len() > 1
            && first.words[0]
                .text()
                .starts_with(|c: char| c.is_ascii_digit())
            && first.words[0]
                .text()
                .chars()
                .all(|c| c.is_ascii_digit() || c == '.');
        (bold && numbered && first.size >= self.metrics.body - 0.3)
            .then(|| (self.metrics.headings.len() as u8 + 1).min(3))
    }

    fn paragraph(&mut self, item: &Item, text: &TextBlock, number: Option<&str>) -> Block {
        let (left, right) = item.area;
        let rows = &text.rows;
        let first = &rows[0];
        let heading = self.heading_level(item, text);
        let is_heading = heading.is_some();
        let skip = usize::from(text.marker != Marker::None);
        let parts = segments(first, skip);
        let content_left = first.words[skip..].first().map_or(first.x0(), |w| w.x0);

        let looks = rows.iter().flat_map(|r| &r.words).flat_map(|w| &w.pieces);
        let natural = looks.map(|(_, l)| natural_height(l)).fold(0.0, f64::max);

        let mut props = ParagraphProps {
            style_id: heading.map(|l| format!("Heading{l}")),
            space_before: Some(twips(item.space_before.min(720.0))),
            space_after: Some(twips(item.space_after.min(720.0))),
            // Less than what the fonts ask for must be said exactly.
            line_spacing: Some(if text.line_height < natural + 0.05 {
                LineSpacing::Exact(twips(text.line_height.max(first.size)))
            } else {
                LineSpacing::AtLeast(twips(text.line_height))
            }),
            page_break_before: item.page_break.then_some(true),
            bidi: first.right_to_left.then_some(true),
            keep_next: is_heading.then_some(true),
            widow_control: Some(false),
            ..ParagraphProps::default()
        };
        if item.line_below.is_some() || item.line_above.is_some() {
            props.borders = Some(CellBorders {
                top: item.line_above.as_ref().map(border_at),
                bottom: item.line_below.as_ref().map(border_at),
                ..CellBorders::default()
            });
        }

        // Shading behind all of the text belongs to the paragraph.
        let mut backgrounds = rows
            .iter()
            .flat_map(|r| &r.words)
            .flat_map(|w| &w.pieces)
            .map(|(_, l)| l.background);
        let background = backgrounds
            .next()
            .flatten()
            .filter(|c| backgrounds.all(|b| b == Some(*c)));
        props.shading = background.map(ColorValue::Rgb);

        let mut out = Runs::default();
        let in_cell = self.metrics.body == f64::INFINITY;
        let alignment = block_alignment(text, item.area, in_cell);
        if text.marker == Marker::None {
            let (indent, step) = indents(text, left, alignment);
            props.indent_left = (indent > 1.5).then(|| twips(indent));
            props.first_line_indent =
                (step.abs() > 1.5 && step + indent > -1.5).then(|| twips(step));
        } else {
            let hanging = (content_left - first.x0()).max(4.0);
            props.indent_left = Some(twips((content_left - left).max(hanging)));
            props.first_line_indent = Some(twips(-hanging));
            if text.marker == Marker::Bullet {
                let level = match first.words[0].text().chars().next() {
                    Some('◦' | '○') => 1,
                    Some('▪' | '■' | '□') => 2,
                    _ => 0,
                };
                props.list_ref = Some(ListRef {
                    num_id: 1,
                    ilvl: level,
                });
            } else {
                let mark = first.words[0].clone();
                self.words(
                    &mut out,
                    std::slice::from_ref(&mark),
                    is_heading,
                    None,
                    true,
                );
                let look = self.look(&mark.pieces[0].1, is_heading);
                out.push(InlineKind::Tab, look, None, &mut self.next_link);
                props.tabs.push(TabStop {
                    position: twips((content_left - left).max(hanging)),
                    alignment: TabAlignment::Left,
                    leader: TabLeader::None,
                });
            }
        }
        let widest = rows.iter().map(Row::x1).fold(0.0, f64::max);
        if rows.len() >= 3
            && alignment != Alignment::Center
            && right - widest > 0.08 * (right - left)
        {
            let narrower = item.floats.is_empty()
                && (first.x0() - left > 4.0 || alignment == Alignment::Justify);
            props.indent_right = narrower.then(|| twips(right - widest));
        }
        if alignment == Alignment::Right && rows.len() == 1 && !in_cell {
            props.indent_right = Some(twips(SLACK));
        }
        if let Some(indent) = item.indent_right {
            props.indent_right = Some(twips(indent));
        }
        props.alignment = Some(alignment);

        if text.tabbed && parts.len() > 1 {
            for (i, (words, dots)) in parts.iter().enumerate() {
                let (Some(a), Some(z)) = (words.first(), words.last()) else {
                    continue;
                };
                if i > 0 {
                    let width = right - left;
                    let at_edge = i + 1 == parts.len()
                        && ((z.x1 - right).abs() < 4.0
                            || (z.x1 - right).abs() < 0.12 * width && a.x0 - left > 0.6 * width);
                    let position = if at_edge { z.x1.min(right) } else { a.x0 };
                    props.tabs.push(TabStop {
                        position: twips((position - left).max(1.0)),
                        alignment: if at_edge {
                            TabAlignment::Right
                        } else {
                            TabAlignment::Left
                        },
                        leader: if *dots {
                            TabLeader::Dot
                        } else {
                            TabLeader::None
                        },
                    });
                    let look = RunProps {
                        underline: None,
                        ..self.look(&a.pieces[0].1, is_heading)
                    };
                    out.push(InlineKind::Tab, look, None, &mut self.next_link);
                }
                self.words(&mut out, words, is_heading, number, background.is_some());
            }
            props.alignment = Some(Alignment::Left);
        } else {
            for (i, row) in rows.iter().enumerate() {
                let words = if i == 0 {
                    &row.words[skip..]
                } else {
                    &row.words[..]
                };
                if i > 0
                    && let Some(next) = words.first()
                {
                    self.join_lines(&mut out, next, is_heading, background.is_some());
                }
                if row.right_to_left {
                    let mut words = words.to_vec();
                    words.reverse();
                    self.words(&mut out, &words, is_heading, number, background.is_some());
                } else {
                    self.words(&mut out, words, is_heading, number, background.is_some());
                }
            }
        }
        Block::Paragraph(self.insert(props, out))
    }

    /// Adds the space between two lines, or takes away the hyphen of a divided word.
    fn join_lines(&mut self, out: &mut Runs, next: &Word, heading: bool, no_highlight: bool) {
        let following = next.text().chars().next().unwrap_or(' ');
        let mut before = String::new();
        if let Some(text) = out.last_text() {
            before = text.chars().rev().take(2).collect();
            let mut last = before.chars();
            let (end, letter) = (last.next(), last.next());
            let divided = end == Some('\u{AD}')
                || matches!(end, Some('-' | '\u{2010}'))
                    && letter.is_some_and(char::is_lowercase)
                    && following.is_lowercase();
            if divided {
                let cut = text.pop().map_or(0, char::len_utf8);
                out.offset -= cut;
                if let Some(link) = out.links.last_mut() {
                    link.end_offset = link.end_offset.min(out.offset);
                }
                return;
            }
        }
        let end = before.chars().next().unwrap_or(' ');
        if is_cjk(end) && is_cjk(following) || matches!(end, '-' | '\u{2010}' | '/') {
            return;
        }
        let (_, look) = &next.pieces[0];
        let mut props = self.look(look, heading);
        props.vertical_align = None;
        if no_highlight {
            props.highlight = None;
        }
        let link = out
            .links
            .last()
            .filter(|l| l.end_offset == out.offset)
            .map(|l| l.target.clone());
        let link = look
            .link
            .as_ref()
            .filter(|l| link.as_deref() == Some(&***l));
        out.push(
            InlineKind::Text(" ".into()),
            props,
            link,
            &mut self.next_link,
        );
    }

    fn picture(&self, image: &PlacedImage) -> Option<(String, ObjectTransform, ImageCrop)> {
        let id = self.media.get(image.picture)?.clone()?;
        let mut transform = ObjectTransform::default().with_degrees(image.degrees.round());
        transform.flip_v = image.flipped;
        let [left, top, right, bottom] = image.crop.map(|v| (v * 1000.0).round() as u16);
        let crop = ImageCrop {
            left_permille: left,
            top_permille: top,
            right_permille: right,
            bottom_permille: bottom,
        };
        Some((id, transform, crop))
    }

    fn pictures(&mut self, item: &Item, images: &[PlacedImage]) -> Block {
        let (left, right) = item.area;
        let mut out = Runs::default();
        let x0 = images.first().map_or(left, |i| i.bounds.x0);
        let x1 = images.last().map_or(right, |i| i.bounds.x1);
        let room = right - left + 1.0;
        let total: f64 = images.iter().map(|i| i.bounds.width()).sum();
        let shrink = if total > room { room / total } else { 1.0 };
        for (i, image) in images.iter().enumerate() {
            let Some((media_id, transform, crop)) = self.picture(image) else {
                continue;
            };
            if i > 0 {
                out.push(
                    InlineKind::Text(" ".into()),
                    RunProps::default(),
                    None,
                    &mut self.next_link,
                );
            }
            let content = InlineKind::InlineImage {
                media_id,
                width: emu(image.width * shrink),
                height: emu(image.height * shrink),
                crop,
                alt: image.alt.to_string(),
                transform,
                format: Box::default(),
            };
            // Small letters, so that the line is not higher than the picture.
            let small = RunProps {
                size: Some(HalfPt(2)),
                ..RunProps::default()
            };
            out.push(content, small, None, &mut self.next_link);
        }
        let (before, after) = (x0 - left, right - x1);
        let centered = before > 6.0 && (before - after).abs() < 0.03 * room + 4.0;
        let at_right = !centered && after.abs() < 4.0 && before > 0.3 * room;
        let props = ParagraphProps {
            alignment: Some(match () {
                () if centered => Alignment::Center,
                () if at_right => Alignment::Right,
                () => Alignment::Left,
            }),
            indent_left: (!centered && !at_right && before > 2.0 && shrink >= 1.0)
                .then(|| twips(before)),
            space_before: Some(twips(item.space_before.min(720.0))),
            space_after: Some(twips(item.space_after.min(720.0))),
            line_spacing: Some(LineSpacing::default()),
            page_break_before: item.page_break.then_some(true),
            ..ParagraphProps::default()
        };
        Block::Paragraph(self.insert(props, out))
    }

    fn float(
        &mut self,
        anchor: NodeId,
        image: &PlacedImage,
        wrap: WrapMode,
        offset: f64,
        area: (f64, f64),
    ) {
        let Some((media_id, transform, crop)) = self.picture(image) else {
            return;
        };
        let behind = wrap == WrapMode::BehindText;
        // Positions refer to the picture before it is rotated about its centre.
        let x = f64::midpoint(image.bounds.x0, image.bounds.x1) - image.width / 2.0;
        let dy = (image.bounds.height() - image.height) / 2.0;
        self.doc.floats.insert(
            self.next_float,
            FloatingObject {
                id: self.next_float,
                anchor_para: anchor,
                x_offset: twips(if behind { x } else { x - area.0 }),
                y_offset: twips(if behind { image.bounds.y0 } else { offset } + dy),
                width: twips(image.width),
                height: twips(image.height),
                wrap_mode: wrap,
                rel_h: if behind {
                    AnchorRelH::Page
                } else {
                    AnchorRelH::Column
                },
                rel_v: if behind {
                    AnchorRelV::Page
                } else {
                    AnchorRelV::Paragraph
                },
                content: FloatContent::Image {
                    media_id,
                    crop,
                    alt: image.alt.to_string(),
                    transform,
                    format: Box::default(),
                },
                z: i64::from(self.next_float),
                ..FloatingObject::default()
            },
        );
        self.next_float += 1;
    }

    /// A line that belongs to no paragraph becomes a thin box, which moves with the text near it.
    fn line(&mut self, anchor: NodeId, rule: &Rule, item: &Item) {
        let thickness = rule.thickness.max(0.5);
        self.doc.floats.insert(
            self.next_float,
            FloatingObject {
                id: self.next_float,
                anchor_para: anchor,
                x_offset: twips(rule.from - item.area.0),
                y_offset: twips(rule.at - thickness / 2.0 - item.top),
                width: twips(rule.to - rule.from),
                height: twips(thickness),
                wrap_mode: WrapMode::BehindText,
                rel_h: AnchorRelH::Column,
                rel_v: AnchorRelV::Paragraph,
                content: FloatContent::Shape(Box::new(Shape {
                    fill: Fill::color(rule.color),
                    ..Shape::default()
                })),
                z: i64::from(self.next_float),
                ..FloatingObject::default()
            },
        );
        self.next_float += 1;
    }

    fn table(&mut self, found: FoundTable, area: (f64, f64)) -> Block {
        let id = self.doc.alloc_node_id();
        let (rows, cols) = (found.ys.len() - 1, found.xs.len() - 1);
        let mut grid: Vec<Vec<Option<TableCell>>> = vec![vec![None; cols]; rows];
        let sides = found.padding.unwrap_or((CELL_PADDING, CELL_PADDING));
        for cell in found.cells {
            let area = (cell.bounds.x0 + sides.0, cell.bounds.x1 - sides.1);
            let mut elements: Vec<Element> =
                rows_of(cell.chars).into_iter().map(Element::Row).collect();
            elements.extend(cell.images.into_iter().map(Element::Image));
            elements.sort_by(|a, b| a.top().total_cmp(&b.top()));
            let top = elements.first().map_or(cell.bounds.y0, Element::top);
            let bottom = elements.iter().map(Element::bottom).fold(top, f64::max);
            let (above, below) = (top - cell.bounds.y0, cell.bounds.y1 - bottom);
            let mut layout = Layout {
                metrics: Metrics {
                    leading: self.metrics.leading.clone(),
                    body: f64::INFINITY,
                    headings: Vec::new(),
                },
                sections: Vec::new(),
                stretches: Vec::new(),
                stretch: 0,
                ends: BTreeMap::new(),
                justified: false,
            };
            let (mut items, _) = layout.flow(elements, area, top);
            lower_lines(&mut items, cell.bounds.height());
            let ends = items
                .first()
                .zip(items.last())
                .map(|(a, b)| (a.top, b.bottom));
            if let Some(first) = items.first_mut() {
                first.space_before = 0.0;
            }
            let mut margins = roomy_margins(&items, area);
            let headings = std::mem::take(&mut self.metrics.headings);
            let body = std::mem::replace(&mut self.metrics.body, f64::INFINITY);
            let mut blocks = self.blocks(items);
            self.metrics.headings = headings;
            self.metrics.body = body;
            if blocks.is_empty() {
                blocks.push(self.empty(8.0, false));
            }
            // Where the boxes of the first and last line begin and end tells it more precisely.
            let edges = ends.filter(|_| found.padding.is_some());
            let (above, below, near) = edges.map_or((above, below, 3.0), |(top, bottom)| {
                (top - cell.bounds.y0, cell.bounds.y1 - bottom, 1.0)
            });
            let v_align = match () {
                () if (above - below).abs() < near && above > 1.0 => CellVerticalAlign::Center,
                () if below < 3.0 && above > 6.0 => CellVerticalAlign::Bottom,
                () => CellVerticalAlign::Top,
            };
            if v_align == CellVerticalAlign::Top && above > 2.0 {
                let most = if found.padding.is_some() { 72.0 } else { 12.0 };
                let less = if found.padding.is_some() { 0.0 } else { 1.5 };
                margins.top = Some(twips((above - less).min(most)));
            }
            let borders = cell.edges.map_or(CellBorders::default(), |edges| {
                let [top, left, bottom, right] = edges.map(|e| e.as_ref().map(border));
                CellBorders {
                    top,
                    left,
                    bottom,
                    right,
                }
            });
            for r in 0..cell.rows {
                let blocks = if r == 0 {
                    std::mem::take(&mut blocks)
                } else {
                    vec![self.empty(8.0, false)]
                };
                grid[cell.row + r][cell.col] = Some(TableCell {
                    grid_span: cell.cols as u16,
                    v_merge: match r {
                        _ if cell.rows == 1 => VMerge::None,
                        0 => VMerge::Restart,
                        _ => VMerge::Continue,
                    },
                    width: Some(twips(cell.bounds.width())),
                    width_pct: None,
                    borders: borders.clone(),
                    shading: cell.shading.map(ColorValue::Rgb),
                    v_align,
                    margins,
                    extra_props: Vec::new(),
                    blocks,
                    ..TableCell::default()
                });
            }
        }
        let rows = grid
            .into_iter()
            .enumerate()
            .map(|(r, cells)| TableRow {
                is_header: false,
                cant_split: false,
                height: Some(twips(found.ys[r + 1] - found.ys[r])),
                cells: cells.into_iter().flatten().collect(),
                ..TableRow::default()
            })
            .collect();
        let table = Table {
            id,
            style_id: None,
            auto_fit: TableAutoFit::Fixed,
            width_pct: None,
            indent: Some(twips(found.bounds.x0 - area.0)).filter(|i| i.0.abs() > 20),
            borders: if found.padding.is_some() {
                CellBorders::default()
            } else {
                CellBorders::all(border(&found.line))
            },
            outer_borders: CellBorders::default(),
            cell_margins: CellMargins {
                left: found.padding.map(|p| twips(p.0)),
                right: found.padding.map(|p| twips(p.1)),
                ..CellMargins::default()
            },
            first_row: false,
            last_row: false,
            first_col: false,
            last_col: false,
            band_rows: false,
            band_cols: false,
            grid_cols: found.xs.windows(2).map(|w| twips(w[1] - w[0])).collect(),
            rows,
            passthrough: None,
            ..Table::default()
        };
        self.doc.tables.insert(id, table);
        Block::Table(id)
    }
}

fn rows_of(chars: Vec<super::content::Char>) -> Vec<Row> {
    rows(chars)
}

fn border_at((rule, distance): &(Rule, f64)) -> BorderSpec {
    BorderSpec {
        space_pt: *distance as u16,
        ..border(rule)
    }
}

fn border(rule: &Rule) -> BorderSpec {
    BorderSpec {
        style: BorderStyle::Single,
        width: EighthPt((rule.thickness * 8.0).round().clamp(2.0, 48.0) as u16),
        color: ColorValue::Rgb(rule.color),
        space_pt: 0,
    }
}

/// How far apart lines are is unknown where there is only one. The usual distance can be more than
/// the height of the cell, which would make the row higher than it is in the PDF.
fn lower_lines(items: &mut [Item], room: f64) {
    let height = |item: &Item| match &item.kind {
        Kind::Text(text) => item.space_before + text.line_height * text.rows.len() as f64,
        _ => f64::INFINITY,
    };
    let from_second =
        |(n, i): (usize, &Item)| height(i) - if n == 0 { i.space_before } else { 0.0 };
    let all: f64 = items.iter().enumerate().map(from_second).sum();
    if !all.is_finite() || all <= room {
        return;
    }
    for item in items {
        if let Kind::Text(text) = &mut item.kind
            && let [only] = text.rows.as_slice()
        {
            text.line_height = (text.line_height * room / all).max(only.size);
        }
    }
}

/// Fonts here may be a little wider than those of the PDF. Text in cells gets the space beside
/// it, so that a line that just fits there does not need a second line.
fn roomy_margins(items: &[Item], area: (f64, f64)) -> CellMargins {
    let mut left = f64::INFINITY;
    let mut right = f64::INFINITY;
    let mut centered = true;
    for item in items {
        let Kind::Text(text) = &item.kind else {
            return CellMargins::default();
        };
        centered &= block_alignment(text, area, true) == Alignment::Center;
        for row in &text.rows {
            left = left.min(row.x0() - area.0);
            right = right.min(area.1 - row.x1());
        }
    }
    let small = Some(twips(1.0));
    CellMargins {
        left: small.filter(|_| centered || left > right),
        right: small.filter(|_| centered || left <= right),
        ..CellMargins::default()
    }
}

/// Indent of a paragraph without a number, and how much further in its first line starts.
fn indents(text: &TextBlock, left: f64, alignment: Alignment) -> (f64, f64) {
    if text.marker != Marker::None || matches!(alignment, Alignment::Center | Alignment::Right) {
        return (0.0, 0.0);
    }
    let first = text.rows[0].x0();
    let rest = text.rows[1..].iter().map(Row::x0);
    let body = rest.fold(f64::INFINITY, f64::min);
    let body = if body.is_finite() { body } else { first };
    ((body - left).max(0.0), first - body)
}

fn block_alignment(text: &TextBlock, area: (f64, f64), in_cell: bool) -> Alignment {
    // Tabs put each part in its place, counting from the left.
    if text.tabbed && segments(&text.rows[0], usize::from(text.marker != Marker::None)).len() > 1 {
        return Alignment::Left;
    }
    alignment(&text.rows, area, text, in_cell)
}

fn alignment(rows: &[Row], area: (f64, f64), text: &TextBlock, in_cell: bool) -> Alignment {
    let first = &rows[0];
    let rtl = first.right_to_left;
    let left = rows.iter().map(Row::x0).fold(f64::INFINITY, f64::min);
    let right = rows.iter().map(Row::x1).fold(0.0, f64::max);
    if !rtl && text.marker == Marker::None && rows.iter().all(|r| is_centered(r, area)) {
        let same = rows
            .iter()
            .all(|r| (r.x0() - left).abs() < 1.0 && (r.x1() - right).abs() < 1.0);
        if rows.len() == 1 || !same {
            return Alignment::Center;
        }
    }
    let far = left - area.0 > 0.3 * (area.1 - area.0);
    let near = if rows.len() == 1 && far { 5.0 } else { 1.5 };
    let ends_even = rows.iter().all(|r| (r.x1() - area.1).abs() < near);
    let starts_even = rows.iter().all(|r| (r.x0() - left).abs() < 1.5);
    if !rtl
        && ends_even
        && left - area.0
            > if in_cell {
                3.0
            } else {
                0.3 * (area.1 - area.0)
            }
        && (rows.len() == 1 || !starts_even)
    {
        return Alignment::Right;
    }
    let body = &rows[..rows.len() - 1];
    if body.len() >= 2 && body.iter().all(|r| (r.x1() - right).abs() < 1.2) {
        return Alignment::Justify;
    }
    Alignment::Left
}
