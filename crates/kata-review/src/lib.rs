#![forbid(unsafe_code)]

pub mod citations;
pub mod compare;
pub mod fields;
mod formula;
pub mod grammar;
mod hunspell;
mod known;
pub mod merge;
pub mod search;
pub mod spellcheck;
pub mod thesaurus;

use kata_model::{Block, Document, Paragraph, RevisionKind};
pub use known::KnownText;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use compare::{CompareOptions, combine_documents, compare_documents, compare_with};
pub use fields::{
    FieldSource, TocEntry, generate_toc_entries, marked_text, update_document_fields, update_fields,
};
pub use grammar::{GrammarIssue, GrammarRule, check_grammar};
pub use merge::{
    ADDRESS_FORMAT, Merged, Question, check_merge, merge_apart, merge_document, merge_questions,
    preview_merge,
};
pub use search::{
    FindOptions, SearchMatch, find_all_with_options, replace_all, word_wildcard_to_regex,
};
pub use spellcheck::{SpellChecker, SpellIssue};
pub use thesaurus::{Meaning, has_thesaurus, synonyms};

#[derive(Debug, Error)]
pub enum ReviewError {
    #[error("invalid search regex: {0}")]
    InvalidRegex(#[from] regex::Error),
    #[error("model error: {0}")]
    Model(String),
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentStats {
    pub paragraphs: usize,
    pub words: usize,
    pub chars_with_spaces: usize,
    pub chars_no_spaces: usize,
}

/// Computes live word, character, and paragraph statistics (excluding tracked deletions,
/// counting CJK ideographs individually like Word, with optional footnote inclusion — `TC-REV-007`).
pub fn compute_stats(doc: &Document) -> DocumentStats {
    compute_stats_with_options(doc, false)
}

pub fn compute_stats_with_options(doc: &Document, include_footnotes: bool) -> DocumentStats {
    compute_stats_known(doc, include_footnotes, &mut known::ByParagraph::default())
}

fn compute_stats_known(
    doc: &Document,
    include_footnotes: bool,
    known: &mut known::ByParagraph<DocumentStats>,
) -> DocumentStats {
    let mut stats = DocumentStats::default();
    for blk in doc.sections.iter().flat_map(|s| &s.blocks) {
        accumulate_block_stats(doc, *blk, &mut stats, known);
    }
    if include_footnotes {
        for note in doc.footnotes.values().chain(doc.endnotes.values()) {
            for blk in &note.blocks {
                accumulate_block_stats(doc, *blk, &mut stats, known);
            }
        }
    }
    stats
}

fn accumulate_block_stats(
    doc: &Document,
    blk: Block,
    stats: &mut DocumentStats,
    known: &mut known::ByParagraph<DocumentStats>,
) {
    match blk {
        Block::Paragraph(pid) => {
            if let Some(p) = doc.paragraphs.shared(&pid) {
                let own = known.of(p, paragraph_stats);
                stats.paragraphs += own.paragraphs;
                stats.words += own.words;
                stats.chars_with_spaces += own.chars_with_spaces;
                stats.chars_no_spaces += own.chars_no_spaces;
            }
        }
        Block::Table(tid) => {
            if let Some(tbl) = doc.tables.get(&tid) {
                for cell in tbl.rows.iter().flat_map(|r| &r.cells) {
                    for cblk in &cell.blocks {
                        accumulate_block_stats(doc, *cblk, stats, known);
                    }
                }
            }
        }
    }
}

fn paragraph_stats(p: &Paragraph) -> DocumentStats {
    let mut visible = String::new();
    for run in &p.runs {
        // Tracked deletions are not counted (`TC-REV-007`)
        let revision = run.revision.as_ref();
        if revision.is_some_and(|r| r.kind == RevisionKind::Delete) {
            continue;
        }
        if let Some(t) = run.content.as_text() {
            visible.push_str(t);
        }
    }
    DocumentStats {
        paragraphs: 1,
        words: count_words_word_style(&visible),
        chars_with_spaces: visible.chars().count(),
        chars_no_spaces: visible.chars().filter(|c| !c.is_whitespace()).count(),
    }
}

fn count_words_word_style(text: &str) -> usize {
    let mut words = 0_usize;
    let mut in_latin_word = false;
    for ch in text.chars() {
        if is_cjk_ideograph(ch) {
            if in_latin_word {
                words += 1;
                in_latin_word = false;
            }
            words += 1;
        } else if ch.is_whitespace() {
            if in_latin_word {
                words += 1;
                in_latin_word = false;
            }
        } else {
            in_latin_word = true;
        }
    }
    if in_latin_word {
        words += 1;
    }
    words
}

fn is_cjk_ideograph(ch: char) -> bool {
    matches!(
        ch as u32,
        0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0x3040..=0x30FF | 0xAC00..=0xD7AF
    )
}

/// Convenience literal/regex search wrapper preserving backward compatibility.
pub fn find_all(
    doc: &Document,
    query: &str,
    case_sensitive: bool,
    use_regex: bool,
) -> Result<Vec<SearchMatch>, ReviewError> {
    find_all_with_options(
        doc,
        query,
        &FindOptions {
            case_sensitive,
            use_regex,
            ..FindOptions::default()
        },
    )
}
