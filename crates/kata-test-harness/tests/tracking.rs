//! Tracked changes of paragraphs, rows and objects, and how they are shown and settled.

use kata_layout::LayoutEngine;
use kata_model::{
    Alignment, Block, ChangePart, DocOp, DocPos, Document, MarkupDisplayMode, Paragraph,
    ParagraphProps, RevisionKind, RunProps, Selection, ToggleProp, Transaction,
};
use kata_primitives::NodeId;

/// Paragraphs with their style, alignment, text and formatting.
type Look = Vec<(Option<String>, Option<Alignment>, String, String)>;

fn document(texts: &[&str]) -> Document {
    let mut doc = Document::new_empty();
    let mut ids = Vec::new();
    for text in texts {
        let id = doc.alloc_node_id();
        let p = Paragraph::with_text(id, *text, ParagraphProps::default());
        doc.paragraphs.insert(id, p);
        ids.push(id);
    }
    doc.paragraphs.remove(&NodeId(1));
    doc.sections[0].blocks = ids.iter().map(|id| Block::Paragraph(*id)).collect();
    doc.selection = Selection::caret(DocPos::body(ids[0], 0));
    doc.track_author = "Ann".into();
    doc
}

fn look(doc: &Document) -> Look {
    let ids = doc.all_editable_paragraph_ids();
    ids.iter()
        .map(|id| {
            let p = doc.paragraph(*id).unwrap();
            let runs = p.runs.iter().map(|r| (r.logical_len(), r.props.bold));
            let runs: Vec<_> = runs.collect();
            let (style, side) = (p.props.style_id.clone(), p.props.alignment);
            (style, side, p.plain_text(), format!("{runs:?}"))
        })
        .collect()
}

fn texts(doc: &Document) -> Vec<String> {
    look(doc).into_iter().map(|l| l.2).collect()
}

fn apply(doc: &mut Document, ops: Vec<DocOp>) {
    let mut tx = Transaction::new("Edit", ops);
    tx.date = "2026-01-02T03:04:05Z".into();
    doc.apply(tx).unwrap();
}

fn reopened(doc: &Document) -> Document {
    let bytes = kata_ooxml::write_docx_bytes(doc).unwrap();
    kata_ooxml::read_docx_bytes(&bytes).unwrap()
}

fn on_page(doc: &Document) -> Vec<String> {
    let snapshot = LayoutEngine::deterministic().layout_full(doc).unwrap();
    let lines = snapshot.pages.iter().flat_map(|p| &p.lines);
    let text = |l: &kata_layout::PlacedLine| {
        let spans = l.line.spans.iter().map(|s| s.text.clone());
        spans.collect::<String>().trim().to_string()
    };
    lines.map(text).collect()
}

#[test]
fn a_new_paragraph_is_a_change() {
    let mut doc = document(&["one two", "three"]);
    let before = look(&doc);
    doc.track_changes = true;
    let p = doc.first_paragraph_id();
    let new_id = doc.alloc_node_id();
    let split = DocOp::SplitParagraph {
        para: p,
        offset: 3,
        new_id,
        apply_next_style: true,
    };
    apply(&mut doc, vec![split]);
    let changes = doc.changes();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].parts, [ChangePart::Mark(p)]);
    let mut back = reopened(&doc);
    assert_eq!(texts(&back), ["one", " two", "three"]);
    assert_eq!(back.changes().len(), 1);
    back.reject_revisions(None).unwrap();
    assert_eq!(look(&back), before);
    // Taking one's own paragraph back leaves no trace.
    apply(&mut doc, vec![DocOp::MergeParagraphWithNext { para: p }]);
    assert_eq!(look(&doc), before);
    assert_eq!(doc.changes().len(), 0);
}

#[test]
fn joined_paragraphs_stay_until_that_is_accepted() {
    let mut doc = document(&["one", "two", "three"]);
    doc.track_changes = true;
    let ids = doc.all_editable_paragraph_ids();
    let all = |para, end| DocOp::DeleteRange {
        para,
        start: 0,
        end,
    };
    // From the middle of the first paragraph into the third one
    let ops = vec![
        DocOp::DeleteRange {
            para: ids[0],
            start: 1,
            end: 3,
        },
        all(ids[1], 3),
        all(ids[2], 2),
        DocOp::MergeParagraphWithNext { para: ids[1] },
        DocOp::MergeParagraphWithNext { para: ids[0] },
    ];
    apply(&mut doc, ops);
    assert_eq!(texts(&doc), ["one", "two", "three"]);
    // It is one change to the reader.
    assert_eq!(doc.changes().len(), 1);
    assert_eq!(on_page(&doc), ["one", "two", "three"]);
    doc.markup_mode = MarkupDisplayMode::NoMarkup;
    // A paragraph that is gone completely takes no room.
    assert_eq!(on_page(&doc), ["o", "ree"]);
    assert_eq!(texts(&doc.without_changes(true)), ["oree"]);
    assert_eq!(texts(&doc.without_changes(false)), ["one", "two", "three"]);
    doc.undo().unwrap();
    assert_eq!(doc.changes().len(), 0);
    doc.redo().unwrap();
    assert_eq!(doc.changes().len(), 1);
}

#[test]
fn the_format_of_a_paragraph_is_a_change() {
    let mut doc = document(&["one", "two"]);
    doc.track_changes = true;
    let p = doc.first_paragraph_id();
    let set = |alignment, style: Option<&str>| DocOp::SetParagraphProps {
        para: p,
        props: ParagraphProps {
            alignment,
            style_id: style.map(Into::into),
            ..ParagraphProps::default()
        },
    };
    apply(
        &mut doc,
        vec![set(Some(Alignment::Center), Some("Heading1"))],
    );
    apply(
        &mut doc,
        vec![set(Some(Alignment::Right), Some("Heading1"))],
    );
    assert_eq!(doc.changes().len(), 1);
    let mut back = reopened(&doc);
    let changes = back.changes();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].kind, RevisionKind::FormatChange);
    assert_eq!(changes[0].meta.author, "Ann");
    assert_eq!(changes[0].meta.timestamp, "2026-01-02T03:04:05Z");
    let first = back.first_paragraph_id();
    let now = back.paragraph(first).unwrap().props.clone();
    assert_eq!(now.alignment, Some(Alignment::Right));
    assert_eq!(now.style_id.as_deref(), Some("Heading1"));
    back.reject_revisions(None).unwrap();
    let old = back.paragraph(first).unwrap().props.clone();
    assert_eq!((old.alignment, old.style_id), (None, None));
    // Back to how it was is no change.
    apply(&mut doc, vec![set(None, None)]);
    assert_eq!(doc.changes().len(), 0);
}

#[test]
fn rows_and_tables_are_changes() {
    let mut doc = document(&["before", "after"]);
    let table_id = doc.insert_table_grid(0, 1, 2, 2, Vec::new()).unwrap();
    for (n, id) in doc.all_editable_paragraph_ids()[1..5]
        .to_vec()
        .into_iter()
        .enumerate()
    {
        let insert = DocOp::InsertText {
            para: id,
            offset: 0,
            text: format!("c{n}"),
            props: RunProps::default(),
        };
        apply(&mut doc, vec![insert]);
    }
    let before = look(&doc);
    doc.track_changes = true;
    let old = doc.tables[&table_id].clone();
    let mut new = old.clone();
    let mut added = Vec::new();
    new.insert_rows(1, 1, 0, |_| {
        let id = doc.alloc_node_id();
        added.push(Paragraph::new(id, ParagraphProps::default()));
        id
    });
    let gone = new.remove_rows(2..3);
    let replace = DocOp::ReplaceTable {
        table_id,
        table: new,
        upsert_paragraphs: added,
        remove_paragraphs: gone,
    };
    apply(&mut doc, vec![replace]);
    let kinds = |doc: &Document| -> Vec<RevisionKind> {
        let rows = &doc.tables.values().next().unwrap().rows;
        rows.iter()
            .filter_map(|r| r.revision.as_ref())
            .map(|r| r.kind)
            .collect()
    };
    assert_eq!(kinds(&doc), [RevisionKind::Delete, RevisionKind::Insert]);
    let mut back = reopened(&doc);
    assert_eq!(kinds(&back), [RevisionKind::Delete, RevisionKind::Insert]);
    assert_eq!(back.changes().len(), 2, "{:?}", back.changes());
    let mut same = back.clone();
    back.reject_revisions(None).unwrap();
    assert_eq!(look(&back), before);
    same.accept_revisions(None).unwrap();
    assert_eq!(texts(&same), ["before", "c0", "c1", "", "", "after"]);
    assert_eq!(same.changes().len(), 0);

    // A whole table
    apply(
        &mut doc,
        vec![DocOp::DeleteTable {
            section_idx: 0,
            block_idx: 1,
        }],
    );
    assert_eq!(doc.tables.len(), 1);
    let gone = doc.without_changes(true);
    assert_eq!(
        (texts(&gone), gone.tables.len()),
        (vec!["before".into(), "after".into()], 0)
    );
    doc.markup_mode = MarkupDisplayMode::NoMarkup;
    assert_eq!(on_page(&doc), ["before", "after"]);
}

/// A small generator, so that a failure can be repeated.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963);
        ((self.0 >> 33) % sides.max(1) as u64) as usize
    }
}

fn random_step(doc: &mut Document, dice: &mut Dice) -> DocOp {
    let ids = doc.all_editable_paragraph_ids();
    let at = dice.roll(ids.len());
    let para = ids[at];
    let len = doc.paragraph(para).unwrap().logical_len();
    let (a, b) = (dice.roll(len + 1), dice.roll(len + 1));
    let (start, end) = (a.min(b), a.max(b));
    match dice.roll(7) {
        0 | 1 => DocOp::InsertText {
            para,
            offset: a,
            text: "xyz"[..=dice.roll(3)].into(),
            props: RunProps::default(),
        },
        2 if start < end => DocOp::DeleteRange { para, start, end },
        3 if at + 1 < ids.len() => DocOp::MergeParagraphWithNext { para },
        4 => DocOp::SetParagraphProps {
            para,
            props: ParagraphProps {
                alignment: Some([Alignment::Center, Alignment::Right][dice.roll(2)]),
                ..ParagraphProps::default()
            },
        },
        5 if start < end => DocOp::FormatRange {
            para,
            start,
            end,
            delta: RunProps {
                bold: ToggleProp::ToggleOn,
                ..RunProps::default()
            },
        },
        _ => DocOp::SplitParagraph {
            para,
            offset: a,
            new_id: doc.alloc_node_id(),
            apply_next_style: false,
        },
    }
}

#[test]
fn rejecting_everything_gives_the_document_from_before() {
    for seed in 0..300 {
        let mut dice = Dice(seed * 7919 + 13);
        let mut doc = document(&["alpha beta", "gamma", "", "delta epsilon"]);
        let before = look(&doc);
        doc.track_changes = true;
        let mut states = vec![look(&doc)];
        for step in 0..12 {
            if step == 6 {
                doc.track_author = "Bob".into();
            }
            let op = random_step(&mut doc, &mut dice);
            apply(&mut doc, vec![op]);
            states.push(look(&doc));
        }
        let rejected = doc.without_changes(false);
        assert_eq!(look(&rejected), before, "seed {seed}");
        assert!(rejected.changes().is_empty(), "seed {seed}");
        assert!(
            doc.without_changes(true).changes().is_empty(),
            "seed {seed}"
        );
        // The same is true for the file.
        let back = reopened(&doc);
        assert_eq!(texts(&back), texts(&doc), "seed {seed}");
        let whole = |d: &Document| {
            let changes = d.changes().into_iter();
            changes
                .map(|c| (c.kind, c.meta.author, c.parts.len()))
                .collect::<Vec<_>>()
        };
        assert_eq!(whole(&back), whole(&doc), "seed {seed}");
        let accepted = (
            texts(&back.without_changes(true)),
            texts(&doc.without_changes(true)),
        );
        assert_eq!(accepted.0, accepted.1, "seed {seed}");
        assert_eq!(look(&back.without_changes(false)), before, "seed {seed}");
        while let Some(state) = states.pop() {
            assert_eq!(look(&doc), state, "seed {seed}");
            doc.undo().unwrap();
        }
    }
}

fn random_edits(doc: &mut Document, dice: &mut Dice, steps: usize) {
    doc.track_changes = false;
    for _ in 0..steps {
        let op = random_step(doc, dice);
        apply(doc, vec![op]);
    }
}

#[test]
fn comparing_gives_both_versions_back() {
    for seed in 0..300 {
        let mut dice = Dice(seed * 104_729 + 5);
        let mut old = document(&[
            "alpha beta gamma",
            "one two three",
            "",
            "delta epsilon",
            "zeta",
        ]);
        random_edits(&mut old, &mut dice, 3);
        let mut new = old.clone();
        random_edits(&mut new, &mut dice, 10);
        let compared = kata_review::compare_documents(&old, &new, "Ann");
        compared.assert_invariants();
        assert_eq!(
            look(&compared.without_changes(false)),
            look(&old),
            "seed {seed}"
        );
        let accepted = compared.without_changes(true);
        assert_eq!(look(&accepted), look(&new), "seed {seed}");
        assert_eq!(
            kata_review::compare_documents(&old, &old, "Ann").changes(),
            []
        );
    }
}

#[test]
fn comparing_finds_moved_places_tables_and_notes() {
    let mut old = document(&["Title", "The quick brown fox", "Second line", "End"]);
    let table = old.insert_table_grid(0, 2, 3, 2, Vec::new()).unwrap();
    let cells: Vec<NodeId> = old.all_editable_paragraph_ids()[2..8].to_vec();
    for (n, id) in cells.iter().enumerate() {
        let text = format!("cell {n}");
        let props = RunProps::default();
        apply(
            &mut old,
            vec![DocOp::InsertText {
                para: *id,
                offset: 0,
                text,
                props,
            }],
        );
    }
    let mut new = old.clone();
    let ids = new.all_editable_paragraph_ids();
    let props = RunProps::default();
    let first = Paragraph::with_text(
        new.alloc_node_id(),
        "A new start",
        ParagraphProps::default(),
    );
    let mut changed = new.tables[&table].clone();
    let gone = changed.remove_rows(1..2);
    apply(
        &mut new,
        vec![
            DocOp::InsertText {
                para: ids[1],
                offset: 19,
                text: " jumps".into(),
                props: props.clone(),
            },
            DocOp::InsertText {
                para: cells[5],
                offset: 6,
                text: " changed".into(),
                props,
            },
            DocOp::ReplaceTable {
                table_id: table,
                table: changed,
                upsert_paragraphs: Vec::new(),
                remove_paragraphs: gone,
            },
            DocOp::InsertParagraph {
                section_idx: 0,
                block_idx: 0,
                paragraph: first,
            },
        ],
    );
    let compared = kata_review::compare_documents(&old, &new, "Ann");
    compared.assert_invariants();
    let kinds: Vec<_> = compared.changes().iter().map(|c| c.kind).collect();
    let (insert, delete) = (RevisionKind::Insert, RevisionKind::Delete);
    assert_eq!(
        kinds,
        [insert, insert, delete, insert],
        "{:#?}",
        compared.changes()
    );
    assert_eq!(texts(&compared.without_changes(true)), texts(&new));
    assert_eq!(texts(&compared.without_changes(false)), texts(&old));
}

#[test]
fn combining_keeps_the_changes_of_both() {
    let base = document(&["The quick brown fox jumps", "Second", "Third"]);
    let edit = |author: &str, ops: &dyn Fn(&[NodeId]) -> Vec<DocOp>| {
        let mut copy = base.clone();
        copy.track_author = author.into();
        copy.track_changes = true;
        let ids = copy.all_editable_paragraph_ids();
        apply(&mut copy, ops(&ids));
        copy
    };
    let insert = |para, offset, text: &str| DocOp::InsertText {
        para,
        offset,
        text: text.into(),
        props: RunProps::default(),
    };
    let ann = edit("Ann", &|ids| {
        let del = DocOp::DeleteRange {
            para: ids[0],
            start: 4,
            end: 10,
        };
        vec![insert(ids[2], 5, " too"), insert(ids[0], 25, " high"), del]
    });
    let bob = edit("Bob", &|ids| {
        let del = DocOp::DeleteRange {
            para: ids[1],
            start: 0,
            end: 6,
        };
        vec![insert(ids[2], 5, " too"), insert(ids[0], 25, " today"), del]
    });
    let options = kata_review::CompareOptions::default();
    let both = kata_review::combine_documents((&ann, "Ann"), (&bob, "Bob"), &options);
    both.assert_invariants();
    let accepted = texts(&both.without_changes(true));
    // What both wrote is there once.
    assert_eq!(
        accepted,
        ["The brown fox jumps high today", "", "Third too"]
    );
    assert_eq!(texts(&both.without_changes(false)), texts(&base));
    let people: Vec<String> = both.changes().into_iter().map(|c| c.meta.author).collect();
    assert_eq!(people, ["Ann", "Ann", "Bob", "Bob", "Ann"]);
}
