//! What is kept of the last layout, so that only what changed is made again.
//!
//! Documents share their paragraphs and tables until one is changed. So it is quick to see that a
//! paragraph is still the one that was laid out. The same goes for pages: one is used again if all
//! that it was made from is the same.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use kata_model::numbering::NumberingRegistry;
use kata_model::review::ChangeView;
use kata_model::style::StyleRegistry;
use kata_model::table_style::TableStyleDef;
use kata_model::{
    Block, DocGrid, Document, DocumentSettings, FloatingObject, InlineKind, ListCounterEvaluator,
    ListRef, MarkupDisplayMode, NoteStory, Numerals, Paragraph, SectionProps, Table, Theme,
};
use kata_primitives::{NodeId, Twip};

use crate::fonts::FontDatabase;
use crate::margins::PageFields;
use crate::paginator::LayoutPage;
use crate::paragraph::{FieldEvalContext, LaidOutParagraph, LineBox, ParagraphLayouter};
use crate::table::{LaidOutTable, TableLayouter};

/// Text, indent and hanging indent of a number or bullet.
pub(crate) type Marker = (String, Twip, Twip);

/// What the look of every paragraph depends on.
#[derive(PartialEq)]
struct Format {
    settings: DocumentSettings,
    styles: StyleRegistry,
    table_styles: BTreeMap<String, TableStyleDef>,
    numbering: NumberingRegistry,
    theme: Theme,
    markup_mode: MarkupDisplayMode,
    change_view: ChangeView,
    numerals: Numerals,
    show_field_codes: bool,
    highlight_merge: bool,
    hide_ink: bool,
}

impl Format {
    fn of(doc: &Document) -> Self {
        Self {
            settings: doc.settings.clone(),
            styles: doc.styles.clone(),
            table_styles: doc.table_styles.clone(),
            numbering: doc.numbering.clone(),
            theme: doc.theme.clone(),
            markup_mode: doc.markup_mode,
            change_view: doc.change_view.clone(),
            numerals: doc.numerals,
            show_field_codes: doc.show_field_codes,
            highlight_merge: doc.highlight_merge,
            hide_ink: doc.hide_ink,
        }
    }

    fn fits(&self, doc: &Document) -> bool {
        self.settings == doc.settings
            && self.styles == doc.styles
            && self.table_styles == doc.table_styles
            && self.numbering == doc.numbering
            && self.theme == doc.theme
            && self.markup_mode == doc.markup_mode
            && self.change_view == doc.change_view
            && self.numerals == doc.numerals
            && self.show_field_codes == doc.show_field_codes
            && self.highlight_merge == doc.highlight_merge
            && self.hide_ink == doc.hide_ink
    }
}

fn same<T: PartialEq>(a: &Arc<T>, b: &Arc<T>) -> bool {
    Arc::ptr_eq(a, b) || a == b
}

/// Notes that a text refers to, with what their marks show.
type Labels = Vec<(u32, bool, String)>;

fn labels_in<'a>(doc: &Document, paragraphs: impl Iterator<Item = &'a Paragraph>) -> Labels {
    let runs = paragraphs.flat_map(|p| &p.runs);
    let refs = runs.filter_map(|run| match run.content {
        InlineKind::FootnoteRef(id) => Some((id, false)),
        InlineKind::EndnoteRef(id) => Some((id, true)),
        _ => None,
    });
    refs.map(|(id, end)| (id, end, doc.note_label(id, end)))
        .collect()
}

fn labels_fit(doc: &Document, labels: &Labels) -> bool {
    let fits = |(id, end, label): &(u32, bool, String)| doc.note_label(*id, *end) == *label;
    labels.iter().all(fits)
}

/// How a paragraph is laid out besides its own format.
#[derive(Clone, Default, PartialEq)]
struct Place {
    width: Twip,
    marker: Option<Marker>,
    grid: Option<DocGrid>,
    /// For a paragraph of an endnote: the number, and whether it is the first of a group.
    note: Option<(Option<String>, bool)>,
}

struct KnownParagraph {
    source: Arc<Paragraph>,
    list: Option<ListRef>,
    place: Place,
    labels: Labels,
    /// What fields of a mail merge show.
    merge: Vec<(usize, String)>,
    laid: Arc<LaidOutParagraph>,
}

struct KnownTable {
    source: Arc<Table>,
    parts: Vec<Part>,
    width: Twip,
    lists: (ListCounterEvaluator, ListCounterEvaluator),
    labels: Labels,
    laid: Arc<LaidOutTable>,
}

struct KnownNote {
    parts: Vec<Part>,
    label: String,
    width: Twip,
    lines: Arc<Vec<Arc<LineBox>>>,
}

/// Something that a page was made from.
#[derive(Clone)]
pub(crate) enum Part {
    Paragraph(Arc<Paragraph>),
    Table(Arc<Table>),
    Float(Box<FloatingObject>),
    Note(Box<NoteStory>, String),
}

impl PartialEq for Part {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Paragraph(a), Self::Paragraph(b)) => same(a, b),
            (Self::Table(a), Self::Table(b)) => same(a, b),
            (Self::Float(a), Self::Float(b)) => a == b,
            (Self::Note(a, x), Self::Note(b, y)) => a == b && x == y,
            _ => false,
        }
    }
}

/// The objects of the document by the paragraph they are anchored in.
pub(crate) struct Anchors<'a> {
    by_paragraph: HashMap<NodeId, Vec<&'a FloatingObject>>,
    /// Text boxes whose text goes on in another one.
    linked: Vec<&'a FloatingObject>,
}

impl<'a> Anchors<'a> {
    pub fn of(doc: &'a Document) -> Self {
        let mut by_paragraph: HashMap<NodeId, Vec<&FloatingObject>> = HashMap::new();
        for float in doc.floats.values() {
            by_paragraph
                .entry(float.anchor_para)
                .or_default()
                .push(float);
        }
        let goes_on = |f: &&FloatingObject| f.shape().is_some_and(|s| s.next.is_some());
        let is_goal = |f: &FloatingObject| {
            let mut shapes = doc.floats.values().filter_map(FloatingObject::shape);
            shapes.any(|s| s.next == Some(f.id))
        };
        let linked = if doc.floats.values().any(|f| goes_on(&f)) {
            let all = doc.floats.values();
            all.filter(|f| goes_on(f) || is_goal(f)).collect()
        } else {
            Vec::new()
        };
        Self {
            by_paragraph,
            linked,
        }
    }

    pub fn at(&self, paragraph: NodeId) -> &[&'a FloatingObject] {
        self.by_paragraph.get(&paragraph).map_or(&[], Vec::as_slice)
    }
}

/// Collects what blocks of text are made from, with all objects and footnotes in them.
struct Gather<'a> {
    doc: &'a Document,
    anchors: &'a Anchors<'a>,
    parts: Vec<Part>,
    /// Text boxes can hold objects that are anchored in themselves.
    depth: u8,
}

impl Gather<'_> {
    fn blocks(&mut self, blocks: &[Block]) {
        for block in blocks {
            match block {
                Block::Paragraph(id) => {
                    if let Some(p) = self.doc.paragraphs.shared(id) {
                        self.parts.push(Part::Paragraph(Arc::clone(p)));
                        self.around(p);
                    }
                }
                Block::Table(id) => {
                    if let Some(table) = self.doc.tables.shared(id) {
                        self.parts.push(Part::Table(Arc::clone(table)));
                        self.cells(table);
                    }
                }
            }
        }
    }

    fn cells(&mut self, table: &Table) {
        if self.depth > 16 {
            return;
        }
        self.depth += 1;
        for cell in table.rows.iter().flat_map(|r| &r.cells) {
            self.blocks(&cell.blocks);
        }
        self.depth -= 1;
    }

    fn float(&mut self, float: &FloatingObject) {
        self.parts.push(Part::Float(Box::new(float.clone())));
        if let Some(shape) = float.shape() {
            self.blocks(&shape.blocks);
        }
    }

    /// Objects and footnotes of a paragraph.
    fn around(&mut self, paragraph: &Paragraph) {
        if self.depth > 16 {
            return;
        }
        self.depth += 1;
        let anchors = self.anchors;
        for float in anchors.at(paragraph.id) {
            self.float(float);
            if anchors.linked.iter().any(|l| l.id == float.id) {
                for other in &anchors.linked {
                    self.float(other);
                }
            }
        }
        for run in &paragraph.runs {
            if let InlineKind::FootnoteRef(id) = run.content
                && let Some(note) = self.doc.footnotes.get(&id)
            {
                let label = self.doc.note_label(id, false);
                self.parts.push(Part::Note(Box::new(note.clone()), label));
                self.blocks(&note.blocks);
            }
        }
        self.depth -= 1;
    }
}

fn gathered(
    doc: &Document,
    anchors: &Anchors<'_>,
    fill: impl FnOnce(&mut Gather<'_>),
) -> Vec<Part> {
    let mut gather = Gather {
        doc,
        anchors,
        parts: Vec::new(),
        depth: 0,
    };
    fill(&mut gather);
    gather.parts
}

/// What pages depend on besides the blocks of text on them.
#[derive(PartialEq)]
pub(crate) struct Around {
    sections: Vec<SectionProps>,
    margins: Vec<(u32, Vec<Block>)>,
    parts: Vec<Part>,
}

impl Around {
    pub fn of(doc: &Document, anchors: &Anchors<'_>) -> Self {
        let stories = doc.headers.values().chain(doc.footers.values());
        let mut margins: Vec<_> = stories.map(|s| (s.id, s.blocks.clone())).collect();
        margins.push((doc.headers.len() as u32, Vec::new()));
        let parts = gathered(doc, anchors, |g| {
            for story in doc.headers.values().chain(doc.footers.values()) {
                g.blocks(&story.blocks);
            }
            // Numbers of lines look like the first paragraph.
            if doc.sections.iter().any(|s| s.props.line_numbers.is_some())
                && let Some(p) = doc.paragraphs.shared(&doc.first_paragraph_id())
            {
                g.parts.push(Part::Paragraph(Arc::clone(p)));
            }
        });
        Self {
            sections: doc.sections.iter().map(|s| s.props.clone()).collect(),
            margins,
            parts,
        }
    }
}

/// A paragraph or table of the text itself, laid out.
#[derive(Clone)]
pub(crate) enum LaidOutBlock {
    Paragraph(Arc<LaidOutParagraph>),
    Table(Arc<LaidOutTable>),
}

/// The text of a section, laid out.
#[derive(Default)]
pub(crate) struct Flow {
    pub blocks: Vec<LaidOutBlock>,
    /// What stands on the pages because of a block: objects and footnotes.
    around: BTreeMap<usize, Vec<Part>>,
}

impl Flow {
    pub fn push(&mut self, block: LaidOutBlock, around: Vec<Part>) {
        if !around.is_empty() {
            self.around.insert(self.blocks.len(), around);
        }
        self.blocks.push(block);
    }

    fn is_same_at(&self, n: usize, other: &Self, m: usize) -> bool {
        let same = match (&self.blocks[n], &other.blocks[m]) {
            (LaidOutBlock::Paragraph(a), LaidOutBlock::Paragraph(b)) => Arc::ptr_eq(a, b),
            (LaidOutBlock::Table(a), LaidOutBlock::Table(b)) => Arc::ptr_eq(a, b),
            _ => false,
        };
        same && self.around.get(&n) == other.around.get(&m)
    }
}

/// Which blocks are not the ones of the last layout.
#[derive(Copy, Clone, Debug)]
pub(crate) struct Change {
    /// Section and block of the first one.
    pub first: (usize, usize),
    /// The section of the last one.
    pub last_section: usize,
    /// How many blocks at the end of that section are the same.
    pub tail: usize,
}

impl Change {
    /// `None` if all are the same.
    pub fn between(old: &[Flow], new: &[Flow]) -> Option<Self> {
        let first = old
            .iter()
            .zip(new)
            .enumerate()
            .find_map(|(section, (a, b))| {
                let shared = a.blocks.len().min(b.blocks.len());
                let at = (0..shared).find(|n| !a.is_same_at(*n, b, *n));
                let at = at.or((a.blocks.len() != b.blocks.len()).then_some(shared));
                at.map(|n| (section, n))
            })?;
        let pairs = old.iter().zip(new).enumerate().rev();
        let (last_section, tail) = pairs
            .map(|(section, (a, b))| {
                let (x, y) = (a.blocks.len(), b.blocks.len());
                let start = if section == first.0 { first.1 } else { 0 };
                let most = x.min(y) - start.min(x.min(y));
                let same = |n: &usize| a.is_same_at(x - 1 - n, b, y - 1 - n);
                (section, (0..most).take_while(same).count(), x == y)
            })
            .find(|(section, tail, same)| {
                *section == first.0 || !same || *tail < new[*section].blocks.len()
            })
            .map_or((first.0, 0), |(section, tail, _)| (section, tail));
        Some(Self {
            first,
            last_section,
            tail,
        })
    }
}

/// Counts the lines of sections that ask for it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct LineCount {
    pub number: u32,
    pub section: usize,
}

impl Default for LineCount {
    fn default() -> Self {
        Self {
            number: 0,
            section: usize::MAX,
        }
    }
}

/// Where a page starts, with all that matters from the pages before it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Start {
    pub section: usize,
    pub block: usize,
    pub line: usize,
    pub style_above: Option<String>,
    pub space_after: Twip,
    /// The paragraph before ended with a break.
    pub broken: bool,
    /// Pages of the section before this one.
    pub offset: usize,
    /// The number of the page before.
    pub number_before: Option<u32>,
    pub count: LineCount,
}

/// What is remembered of a page to make the ones after it again without it.
#[derive(Clone, Debug)]
pub(crate) struct Mark {
    pub start: Start,
    /// Whether `start` tells everything: no footnote goes on, no object makes the text narrower.
    pub whole: bool,
    /// Section and block of the last one that was looked at to make the page.
    pub reads_to: (usize, usize),
}

/// The pages of the last layout and what they were made from.
pub(crate) struct Last {
    pub around: Around,
    pub flows: Vec<Flow>,
    pub pages: Vec<Arc<LayoutPage>>,
    pub marks: Vec<Mark>,
    /// Results of fields in headers and footers.
    pub margins: Vec<BTreeMap<String, String>>,
    /// How many pages there are, if some text says it.
    pub total: Option<u32>,
}

#[derive(Default)]
pub(crate) struct Kept {
    format: Option<Format>,
    paragraphs: HashMap<NodeId, KnownParagraph>,
    tables: HashMap<NodeId, KnownTable>,
    notes: HashMap<u32, KnownNote>,
    pub last: Option<Last>,
}

impl Kept {
    /// Forgets what cannot be used for this document.
    pub fn prepare(&mut self, doc: &Document) {
        if !self.format.as_ref().is_some_and(|f| f.fits(doc)) {
            *self = Self {
                format: Some(Format::of(doc)),
                ..Self::default()
            };
        }
        // Deleted text and copies for other views leave something behind that nobody asks for.
        let most = 2 * doc.paragraphs.len() + 2_000;
        if self.paragraphs.len() > most || self.tables.len() > 2 * doc.tables.len() + 500 {
            self.paragraphs.clear();
            self.tables.clear();
        }
        if self.notes.len() > 2 * doc.footnotes.len() + 500 {
            self.notes.clear();
        }
    }

    /// A paragraph of the text itself, with its number or bullet.
    pub fn paragraph(
        &mut self,
        doc: &Document,
        fonts: &FontDatabase,
        id: NodeId,
        width: Twip,
        grid: Option<DocGrid>,
        lists: &mut ListCounterEvaluator,
    ) -> (Arc<LaidOutParagraph>, Option<Marker>) {
        let source = doc.paragraphs.shared(&id).expect("INV-01: valid paragraph");
        let known = self.paragraphs.get(&id);
        let list = match known.filter(|k| same(&k.source, source)) {
            Some(known) => known.list,
            None => doc.resolve_paragraph_props(id).and_then(|p| p.list_ref),
        };
        let marker = list.and_then(|list| lists.next_marker(&doc.numbering, list));
        let place = Place {
            width,
            marker: marker.clone(),
            grid,
            note: None,
        };
        let laid = self.known(doc, source, list, place, || {
            let tabs = doc.settings.default_tab_stop;
            let laid = ParagraphLayouter::layout_paragraph_full(
                doc,
                source,
                fonts,
                width,
                tabs,
                marker.clone(),
                &[],
                Twip::ZERO,
                FieldEvalContext::default(),
            );
            crate::paginator::on_grid(doc, Arc::new(laid), grid)
        });
        (laid, marker)
    }

    /// A paragraph of an endnote. The first one of a group stands apart from the text.
    pub fn endnote(
        &mut self,
        doc: &Document,
        fonts: &FontDatabase,
        id: NodeId,
        width: Twip,
        label: Option<&str>,
        first: bool,
    ) -> Option<Arc<LaidOutParagraph>> {
        let source = doc.paragraphs.shared(&id)?;
        let place = Place {
            width,
            note: Some((label.map(str::to_owned), first)),
            ..Place::default()
        };
        Some(self.known(doc, source, None, place, || {
            let mut laid =
                ParagraphLayouter::layout_note_paragraph(doc, source, fonts, width, label);
            if first {
                laid.resolved_ppr.space_before = Twip(280);
                laid.resolved_ppr.contextual_spacing = false;
            }
            Arc::new(laid)
        }))
    }

    fn known(
        &mut self,
        doc: &Document,
        source: &Arc<Paragraph>,
        list: Option<ListRef>,
        place: Place,
        make: impl FnOnce() -> Arc<LaidOutParagraph>,
    ) -> Arc<LaidOutParagraph> {
        let own = (source.id, 0)..=(source.id, usize::MAX);
        let shown = doc.merge_preview.range(own);
        let merge: Vec<(usize, String)> = shown.map(|((_, at), s)| (*at, s.clone())).collect();
        if let Some(known) = self.paragraphs.get_mut(&source.id)
            && known.place == place
            && known.merge == merge
            && same(&known.source, source)
            && labels_fit(doc, &known.labels)
        {
            if !Arc::ptr_eq(&known.source, source) {
                known.source = Arc::clone(source);
            }
            return Arc::clone(&known.laid);
        }
        let laid = make();
        let known = KnownParagraph {
            source: Arc::clone(source),
            list,
            place,
            labels: labels_in(doc, std::iter::once(source.as_ref())),
            merge,
            laid: Arc::clone(&laid),
        };
        self.paragraphs.insert(source.id, known);
        laid
    }

    pub fn table(
        &mut self,
        doc: &Document,
        fonts: &FontDatabase,
        id: NodeId,
        width: Twip,
        lists: &mut ListCounterEvaluator,
    ) -> Option<Arc<LaidOutTable>> {
        let source = doc.tables.shared(&id)?;
        let mut parts = Vec::new();
        cells_of(doc, source, 0, &mut parts);
        if let Some(known) = self.tables.get(&id)
            && doc.merge_preview.is_empty()
            && known.width == width
            && known.lists.0 == *lists
            && same(&known.source, source)
            && known.parts == parts
            && labels_fit(doc, &known.labels)
        {
            lists.clone_from(&known.lists.1);
            return Some(Arc::clone(&known.laid));
        }
        let before = lists.clone();
        let laid = TableLayouter::layout_table_with_lists(
            doc,
            source,
            fonts,
            width,
            0,
            lists,
            PageFields::default(),
        );
        let laid = Arc::new(laid);
        if doc.merge_preview.is_empty() {
            let paragraphs = parts.iter().filter_map(|part| match part {
                Part::Paragraph(p) => Some(p.as_ref()),
                _ => None,
            });
            let labels = labels_in(doc, paragraphs);
            let known = KnownTable {
                source: Arc::clone(source),
                parts,
                width,
                lists: (before, lists.clone()),
                labels,
                laid: Arc::clone(&laid),
            };
            self.tables.insert(id, known);
        } else {
            self.tables.remove(&id);
        }
        Some(laid)
    }

    /// Objects and footnotes that a block brings to its pages.
    pub fn around(&self, doc: &Document, anchors: &Anchors<'_>, block: Block) -> Vec<Part> {
        let nothing = doc.footnotes.is_empty() && doc.floats.is_empty();
        match block {
            _ if nothing => Vec::new(),
            Block::Paragraph(id) => {
                let noted = self
                    .paragraphs
                    .get(&id)
                    .is_some_and(|k| !k.labels.is_empty());
                match doc.paragraph(id) {
                    Some(p) if noted || !anchors.at(id).is_empty() => {
                        gathered(doc, anchors, |g| g.around(p))
                    }
                    _ => Vec::new(),
                }
            }
            Block::Table(id) => {
                let known = self.tables.get(&id);
                let plain = known.is_some_and(|k| {
                    let anchored = |part: &Part| match part {
                        Part::Paragraph(p) => !anchors.at(p.id).is_empty(),
                        _ => false,
                    };
                    k.labels.is_empty() && !k.parts.iter().any(anchored)
                });
                match doc.tables.get(&id) {
                    Some(table) if !plain => gathered(doc, anchors, |g| g.cells(table)),
                    _ => Vec::new(),
                }
            }
        }
    }

    /// The lines of a footnote.
    pub fn footnote(
        &mut self,
        doc: &Document,
        fonts: &FontDatabase,
        id: u32,
        width: Twip,
    ) -> Option<Arc<Vec<Arc<LineBox>>>> {
        let note = doc.footnotes.get(&id)?;
        let label = doc.note_label(id, false);
        let paragraphs = || {
            note.blocks.iter().filter_map(|block| match block {
                Block::Paragraph(id) => doc.paragraphs.shared(id),
                Block::Table(_) => None,
            })
        };
        let parts: Vec<Part> = paragraphs()
            .map(|p| Part::Paragraph(Arc::clone(p)))
            .collect();
        if let Some(known) = self.notes.get(&id)
            && known.width == width
            && known.label == label
            && known.parts == parts
        {
            return Some(Arc::clone(&known.lines));
        }
        let mut lines = Vec::new();
        let mut mark = Some(label.as_str());
        for p in paragraphs() {
            let laid = ParagraphLayouter::layout_note_paragraph(doc, p, fonts, width, mark.take());
            lines.extend(laid.lines);
        }
        let lines = Arc::new(lines);
        let known = KnownNote {
            parts,
            label,
            width,
            lines: Arc::clone(&lines),
        };
        self.notes.insert(id, known);
        Some(lines)
    }
}

/// The paragraphs and tables in the cells of a table.
fn cells_of(doc: &Document, table: &Table, depth: u8, parts: &mut Vec<Part>) {
    for block in table
        .rows
        .iter()
        .flat_map(|r| &r.cells)
        .flat_map(|c| &c.blocks)
    {
        match block {
            Block::Paragraph(id) => {
                let p = doc.paragraphs.shared(id);
                parts.extend(p.map(|p| Part::Paragraph(Arc::clone(p))));
            }
            Block::Table(id) if depth < 16 => {
                if let Some(table) = doc.tables.shared(id) {
                    parts.push(Part::Table(Arc::clone(table)));
                    cells_of(doc, table, depth + 1, parts);
                }
            }
            Block::Table(_) => {}
        }
    }
}
