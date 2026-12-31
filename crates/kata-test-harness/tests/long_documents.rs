//! A change in a long document makes only what is different again, and the result is the same as
//! if everything had been made again.

use std::sync::Arc;

use kata_layout::{LayoutEngine, LayoutSnapshot};
use kata_model::{
    AnchorRelH, AnchorRelV, Block, DocOp, DocPos, Document, FloatContent, FloatingObject,
    HeaderFooterStory, InlineKind, LineNumberRestart, LineNumbers, ListRef, MarkupDisplayMode,
    NoteNumbering, NoteRestart, NoteStory, Paragraph, ParagraphProps, Run, RunProps,
    SectionBreakType, SectionProps, Selection, Shape, Transaction, WrapMode,
};
use kata_primitives::{HalfPt, NodeId, Twip};
use kata_ui::{AppController, UiEvent};

const TEXT: &str =
    "The quick brown fox jumps over the lazy dog while the committee reads the report. ";

/// The same numbers each time.
struct Dice(u64);

impl Dice {
    fn below(&mut self, most: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % most.max(1) as u64) as usize
    }
}

const TABLES: u32 = 1;
const MARGINS: u32 = 2;
const TOTAL: u32 = 4;
const NOTES: u32 = 8;
const NOTES_BY_PAGE: u32 = 16;
const OBJECTS: u32 = 32;
const COLUMNS: u32 = 64;
const SECTIONS: u32 = 128;
const LINE_NUMBERS: u32 = 256;
const LISTS: u32 = 512;
const KEEP: u32 = 1024;
const ENDNOTES: u32 = 2048;

fn field(code: &str) -> Run {
    let mut run = Run::text("", RunProps::default());
    run.content = InlineKind::Field {
        code: code.into(),
        cached_result: "1".into(),
        flags: kata_model::FieldFlags::default(),
    };
    run
}

/// The margin has room for a header of several lines. If the header pushed the text down, the
/// heading that it shows could end up on another page, and there would be two right results.
fn small_page() -> SectionProps {
    SectionProps {
        page_width: Twip(6000),
        page_height: Twip(6000),
        margin_top: Twip(1700),
        margin_bottom: Twip(700),
        margin_left: Twip(700),
        margin_right: Twip(700),
        header_distance: Twip(300),
        footer_distance: Twip(300),
        ..SectionProps::default()
    }
}

fn change(doc: &mut Document, ops: Vec<DocOp>) {
    let _ = doc.apply(Transaction::new("Change", ops));
}

fn text(dice: &mut Dice) -> String {
    let words = TEXT.repeat(1 + dice.below(5));
    words[..words.len() - dice.below(60)].to_string()
}

fn add_paragraph(doc: &mut Document, dice: &mut Dice, with: u32, section: usize, block: usize) {
    let id = doc.alloc_node_id();
    let mut props = ParagraphProps::default();
    if with & LISTS != 0 && dice.below(3) == 0 {
        props.list_ref = Some(ListRef {
            num_id: 1 + dice.below(3) as u32,
            ilvl: dice.below(3) as u8,
        });
    }
    if with & KEEP != 0 {
        props.keep_next = Some(dice.below(2) == 0);
        props.keep_lines = Some(dice.below(3) == 0);
        props.page_break_before = Some(dice.below(12) == 0);
    }
    let mut words = text(dice);
    if dice.below(6) == 0 {
        // Short, as it also stands in the header.
        props.style_id = Some("Heading1".into());
        words = format!("Part {}", dice.below(100));
    }
    let paragraph = Paragraph::with_text(id, words, props);
    let op = DocOp::InsertParagraph {
        section_idx: section,
        block_idx: block,
        paragraph,
    };
    change(doc, vec![op]);
}

fn add_story(doc: &mut Document, id: u32, runs: Vec<Run>, header: bool) {
    let para = doc.alloc_node_id();
    let mut paragraph = Paragraph::with_text(para, "", ParagraphProps::default());
    paragraph.runs = runs;
    let story = HeaderFooterStory {
        id,
        blocks: vec![Block::Paragraph(para)],
    };
    let owned_paragraphs = vec![paragraph];
    let op = if header {
        DocOp::UpsertHeader {
            story,
            owned_paragraphs,
        }
    } else {
        DocOp::UpsertFooter {
            story,
            owned_paragraphs,
        }
    };
    change(doc, vec![op]);
}

fn some_paragraph(doc: &Document, dice: &mut Dice) -> NodeId {
    let ids = doc.ordered_paragraph_ids();
    ids[dice.below(ids.len())]
}

fn add_note(doc: &mut Document, dice: &mut Dice, endnote: bool) {
    let at = some_paragraph(doc, dice);
    let notes = if endnote {
        &doc.endnotes
    } else {
        &doc.footnotes
    };
    let id = notes.keys().max().map_or(1, |n| n + 1);
    let para = doc.alloc_node_id();
    let note = NoteStory {
        id,
        blocks: vec![Block::Paragraph(para)],
        mark: None,
    };
    let owned = Paragraph::with_text(para, text(dice), ParagraphProps::default());
    let owned_paragraphs = vec![owned];
    let (upsert, item) = if endnote {
        let op = DocOp::UpsertEndnote {
            note,
            owned_paragraphs,
        };
        (op, InlineKind::EndnoteRef(id))
    } else {
        let op = DocOp::UpsertFootnote {
            note,
            owned_paragraphs,
        };
        (op, InlineKind::FootnoteRef(id))
    };
    let insert = DocOp::InsertInline {
        para: at,
        offset: 0,
        item,
        props: RunProps::default(),
    };
    change(doc, vec![upsert, insert]);
}

fn add_object(doc: &mut Document, dice: &mut Dice) {
    let anchor = some_paragraph(doc, dice);
    let inside = doc.alloc_node_id();
    let id = doc.floats.keys().max().map_or(1, |n| n + 1);
    let modes = [
        WrapMode::Square,
        WrapMode::TopAndBottom,
        WrapMode::BehindText,
        WrapMode::InFrontOfText,
    ];
    let places = [AnchorRelV::Paragraph, AnchorRelV::Page, AnchorRelV::Margin];
    let shape = Shape::text_box(vec![Block::Paragraph(inside)]);
    let float = FloatingObject {
        id,
        anchor_para: anchor,
        x_offset: Twip(dice.below(2000) as i32),
        y_offset: Twip(dice.below(900) as i32),
        width: Twip(1500),
        height: Twip(900),
        wrap_mode: modes[dice.below(modes.len())],
        rel_h: AnchorRelH::Margin,
        rel_v: places[dice.below(places.len())],
        content: FloatContent::Shape(Box::new(shape)),
        ..FloatingObject::default()
    };
    let owned = Paragraph::with_text(inside, "In a box", ParagraphProps::default());
    let op = DocOp::UpsertFloat {
        float,
        owned_paragraphs: vec![owned],
        owned_tables: Vec::new(),
    };
    change(doc, vec![op]);
}

fn build(dice: &mut Dice, with: u32) -> Document {
    let mut doc = Document::new_empty();
    doc.sections[0].props = small_page();
    for n in 0..36 {
        add_paragraph(&mut doc, dice, with, 0, n);
    }
    if with & TABLES != 0 {
        for at in [30, 18, 6] {
            let rows = 2 + dice.below(12);
            doc.insert_table_grid(0, at, rows, 3, Vec::new()).unwrap();
        }
    }
    let props = &mut doc.sections[0].props;
    if with & COLUMNS != 0 {
        props.columns = 2;
        props.column_spacing = Twip(300);
    }
    if with & LINE_NUMBERS != 0 {
        let kinds = [
            LineNumberRestart::Page,
            LineNumberRestart::Section,
            LineNumberRestart::Continuous,
        ];
        props.line_numbers = Some(LineNumbers {
            every: 1 + dice.below(3) as u16,
            restart: kinds[dice.below(3)],
        });
    }
    if with & (MARGINS | TOTAL) != 0 {
        props.header_default = Some(1);
        props.footer_default = Some(2);
        let style = field("STYLEREF \"heading 1\"");
        add_story(&mut doc, 1, vec![style], true);
        let mut runs = vec![field("PAGE")];
        if with & TOTAL != 0 {
            runs.push(field("NUMPAGES"));
        }
        add_story(&mut doc, 2, runs, false);
    }
    if with & NOTES_BY_PAGE != 0 {
        doc.settings.footnotes = NoteNumbering {
            restart: NoteRestart::Page,
            ..NoteNumbering::FOOTNOTES
        };
    }
    for _ in 0..5 {
        if with & (NOTES | NOTES_BY_PAGE) != 0 {
            add_note(&mut doc, dice, false);
        }
        if with & ENDNOTES != 0 {
            add_note(&mut doc, dice, true);
        }
        if with & OBJECTS != 0 {
            add_object(&mut doc, dice);
        }
    }
    if with & SECTIONS != 0 {
        for (at, kind) in [
            (26, SectionBreakType::NextPage),
            (17, SectionBreakType::Continuous),
            (8, SectionBreakType::OddPage),
        ] {
            let mut props = doc.sections[0].props.clone();
            props.break_type = kind;
            if with & COLUMNS != 0 {
                props.columns = 1 + dice.below(3) as u16;
            }
            let fallback_para_id = doc.alloc_node_id();
            let op = DocOp::InsertSectionBreak {
                section_idx: 0,
                block_idx: at,
                new_section_props: props,
                fallback_para_id,
            };
            change(&mut doc, vec![op]);
        }
    }
    doc
}

/// One change of any kind.
fn edit(doc: &mut Document, dice: &mut Dice, with: u32) -> &'static str {
    let para = some_paragraph(doc, dice);
    let section = dice.below(doc.sections.len());
    let block = dice.below(doc.sections[section].blocks.len());
    let len = doc.paragraph(para).map_or(0, Paragraph::logical_len);
    match dice.below(17) {
        0..=4 => {
            let op = DocOp::InsertText {
                para,
                offset: 0,
                text: "word ".repeat(1 + dice.below(8)),
                props: RunProps::default(),
            };
            change(doc, vec![op]);
            "type"
        }
        5 | 6 => {
            let end = dice.below(len + 1);
            let op = DocOp::DeleteRange {
                para,
                start: 0,
                end,
            };
            change(doc, vec![op]);
            "delete text"
        }
        7 => {
            let new_id = doc.alloc_node_id();
            let op = DocOp::SplitParagraph {
                para,
                offset: 0,
                new_id,
                apply_next_style: false,
            };
            change(doc, vec![op]);
            "split"
        }
        8 => {
            add_paragraph(doc, dice, with, section, block);
            "insert paragraph"
        }
        9 => {
            let op = DocOp::DeleteParagraph {
                section_idx: section,
                block_idx: block,
            };
            change(doc, vec![op]);
            "delete paragraph"
        }
        10 => {
            let delta = RunProps {
                size: Some(HalfPt(16 + 2 * dice.below(16) as u16)),
                ..RunProps::default()
            };
            let op = DocOp::FormatRange {
                para,
                start: 0,
                end: len,
                delta,
            };
            change(doc, vec![op]);
            "format"
        }
        11 => {
            let _ = doc.undo();
            "undo"
        }
        12 => {
            let item = if dice.below(2) == 0 {
                InlineKind::PageBreak
            } else {
                InlineKind::ColumnBreak
            };
            let op = DocOp::InsertInline {
                para,
                offset: 0,
                item,
                props: RunProps::default(),
            };
            change(doc, vec![op]);
            "break"
        }
        13 if with & (NOTES | NOTES_BY_PAGE) != 0 => {
            add_note(doc, dice, false);
            "add footnote"
        }
        13 if with & ENDNOTES != 0 => {
            add_note(doc, dice, true);
            "add endnote"
        }
        14 if with & OBJECTS != 0 => {
            let ids: Vec<u32> = doc.floats.keys().copied().collect();
            if let Some(id) = ids.get(dice.below(ids.len())) {
                let mut float = doc.floats[id].clone();
                float.y_offset = Twip(dice.below(1500) as i32);
                let op = DocOp::UpsertFloat {
                    float,
                    owned_paragraphs: Vec::new(),
                    owned_tables: Vec::new(),
                };
                change(doc, vec![op]);
            }
            "move object"
        }
        15 => {
            // In a header, a note, a box or a cell.
            let ids: Vec<NodeId> = doc.paragraphs.keys().copied().collect();
            let op = DocOp::InsertText {
                para: ids[dice.below(ids.len())],
                offset: 0,
                text: "other ".repeat(1 + dice.below(20)),
                props: RunProps::default(),
            };
            change(doc, vec![op]);
            "type somewhere else"
        }
        16 => {
            let mut props = doc.sections[section].props.clone();
            props.margin_bottom = Twip(600 + 100 * dice.below(5) as i32);
            let op = DocOp::SetSectionProps {
                section_idx: section,
                props,
            };
            change(doc, vec![op]);
            "margins"
        }
        _ => "nothing",
    }
}

fn assert_same(inc: &LayoutSnapshot, full: &LayoutSnapshot, what: &str) {
    let first = inc.pages.iter().zip(&full.pages).position(|(a, b)| a != b);
    if let Some(n) = first {
        let words = |s: &LayoutSnapshot| {
            let lines = s.pages[n].lines.iter();
            lines
                .map(|l| format!("{} {} {:?}", l.y.0, l.line.line_index, l.line.para_id))
                .collect::<Vec<_>>()
        };
        panic!(
            "page {n} of {} is different after {what}\n{:#?}\n{:#?}",
            full.pages.len(),
            words(inc),
            words(full)
        );
    }
    assert_eq!(inc.pages.len(), full.pages.len(), "pages after {what}");
}

fn try_many(with: u32, seeds: std::ops::Range<u64>) {
    for seed in seeds {
        let mut dice = Dice(seed * 7_919 + 13 + u64::from(with) * 104_729);
        let mut doc = build(&mut dice, with);
        let mut engine = LayoutEngine::deterministic();
        engine.layout_incremental(&doc).unwrap();
        for step in 0..30 {
            let what = edit(&mut doc, &mut dice, with);
            let inc = engine.layout_incremental(&doc).unwrap();
            let full = LayoutEngine::deterministic().layout_full(&doc).unwrap();
            let what = format!("{what} (features {with}, seed {seed}, step {step})");
            assert_same(&inc, &full, &what);
        }
    }
}

macro_rules! same_result {
    ($($name:ident: $with:expr;)*) => {$(
        #[test]
        fn $name() {
            try_many($with, 1..5);
        }
    )*};
}

same_result! {
    same_with_plain_text: 0;
    same_with_lists_and_headings_kept_together: LISTS | KEEP;
    same_with_tables: TABLES | LISTS;
    same_with_headers: MARGINS;
    same_with_the_number_of_pages: TOTAL | TABLES;
    same_with_footnotes: NOTES;
    same_with_footnotes_numbered_by_page: NOTES_BY_PAGE | MARGINS;
    same_with_endnotes: ENDNOTES | SECTIONS;
    same_with_objects: OBJECTS;
    same_with_objects_and_tables: OBJECTS | TABLES | NOTES;
    same_with_columns: COLUMNS;
    same_with_columns_and_notes: COLUMNS | NOTES | KEEP;
    same_with_sections: SECTIONS;
    same_with_sections_and_columns: SECTIONS | COLUMNS | LISTS;
    same_with_line_numbers: LINE_NUMBERS | SECTIONS;
    same_with_everything: 4095 & !NOTES_BY_PAGE;
    same_with_everything_and_notes_by_page: 4095;
}

fn long(paragraphs: usize, with: u32) -> Document {
    let mut doc = build(&mut Dice(5), with);
    let mut ops = Vec::new();
    for n in 0..paragraphs {
        let id = doc.alloc_node_id();
        let words = format!("Paragraph {n}: {}", TEXT.repeat(1 + n % 4));
        ops.push(DocOp::InsertParagraph {
            section_idx: 0,
            block_idx: n + 2,
            paragraph: Paragraph::with_text(id, words, ParagraphProps::default()),
        });
    }
    change(&mut doc, ops);
    doc
}

/// How many pages are not the ones of the layout before.
fn made_again(before: &LayoutSnapshot, after: &LayoutSnapshot) -> usize {
    let known = |page| before.pages.iter().any(|old| Arc::ptr_eq(old, page));
    after.pages.iter().filter(|page| !known(page)).count()
}

/// Typing makes a few pages again, wherever the caret is and whatever else is in the document.
#[test]
fn typing_makes_few_pages_again() {
    for with in [
        0,
        MARGINS | TABLES,
        TOTAL | TABLES | LISTS,
        NOTES | OBJECTS,
        ENDNOTES | LINE_NUMBERS,
        COLUMNS | TABLES,
    ] {
        let mut doc = long(300, with);
        let mut engine = LayoutEngine::deterministic();
        let mut before = engine.layout_incremental(&doc).unwrap();
        assert!(before.pages.len() > 100, "{}", before.pages.len());
        let ids = doc.ordered_paragraph_ids();
        for n in [40, ids.len() / 2, ids.len() - 40] {
            let op = DocOp::InsertText {
                para: ids[n],
                offset: 3,
                text: "x".into(),
                props: RunProps::default(),
            };
            change(&mut doc, vec![op]);
            let after = engine.layout_incremental(&doc).unwrap();
            let new = made_again(&before, &after);
            assert!(new <= 12, "{new} pages for a letter (features {with})");
            assert!(new >= 1);
            before = after;
        }
    }
}

#[test]
fn nothing_is_made_again_without_a_change() {
    let doc = long(60, 4095);
    let mut engine = LayoutEngine::deterministic();
    let first = engine.layout_incremental(&doc).unwrap();
    let second = engine.layout_incremental(&doc).unwrap();
    assert_eq!(made_again(&first, &second), 0);
}

/// Another view or another font size of a style must show at once.
#[test]
fn formats_of_the_whole_document_are_seen() {
    let mut doc = build(&mut Dice(3), 4095);
    let mut engine = LayoutEngine::deterministic();
    engine.layout_incremental(&doc).unwrap();
    let mut style = doc.styles.styles["Normal"].clone();
    style.rpr.size = Some(HalfPt(40));
    let style = Box::new(style);
    change(&mut doc, vec![DocOp::UpsertStyle { style }]);
    let inc = engine.layout_incremental(&doc).unwrap();
    let full = LayoutEngine::deterministic().layout_full(&doc).unwrap();
    assert_same(&inc, &full, "a new font size");
    doc.show_field_codes = true;
    doc.markup_mode = MarkupDisplayMode::Original;
    let inc = engine.layout_incremental(&doc).unwrap();
    let full = LayoutEngine::deterministic().layout_full(&doc).unwrap();
    assert_same(&inc, &full, "another view");
}

/// The word count and the misspelled words are those of the whole document after each key.
#[test]
fn counts_and_misspelled_words_stay_right() {
    let doc = build(&mut Dice(9), TABLES | NOTES);
    let mut ctrl = AppController::new(doc, LayoutEngine::deterministic());
    ctrl.use_system_clipboard = false;
    let ids = ctrl.doc.ordered_paragraph_ids();
    let mut dice = Dice(77);
    for n in 0..40 {
        let at = ids[dice.below(ids.len())];
        ctrl.doc.selection = Selection::caret(DocPos::body(at, 0));
        let text = ["wrongg ", "right ", "x", "\u{4E2D}\u{6587}"][n % 4].to_string();
        ctrl.handle_event(UiEvent::TextInput {
            text,
            timestamp_ms: n as u64 * 5_000,
        });
        if n == 20 {
            ctrl.spell_checker.add_custom_word("wrongg");
            ctrl.refresh_spellcheck();
        }
        assert_eq!(ctrl.stats, kata_review::compute_stats(&ctrl.doc));
        let caret = ctrl.doc.selection.head;
        let caret = Some((caret.paragraph, caret.byte_offset));
        let all = ctrl.spell_checker.check_document_fast(&ctrl.doc, caret);
        assert_eq!(ctrl.spell_issues, all);
    }
    assert!(ctrl.spell_issues.iter().all(|i| i.word != "wrongg"));
}
