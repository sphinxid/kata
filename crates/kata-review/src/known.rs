//! Results of the paragraphs that are still the same, so that a key press in a long document does
//! not go through all of its text again.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use kata_model::style::StyleRegistry;
use kata_model::table_style::TableStyleDef;
use kata_model::{Document, Paragraph};
use kata_primitives::NodeId;

use crate::spellcheck::{SpellChecker, SpellIssue};
use crate::{DocumentStats, compute_stats_known};

#[derive(Clone, Debug)]
pub(crate) struct ByParagraph<T>(HashMap<NodeId, (Arc<Paragraph>, T)>);

impl<T> Default for ByParagraph<T> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}

impl<T> ByParagraph<T> {
    pub fn of(&mut self, paragraph: &Arc<Paragraph>, make: impl FnOnce(&Paragraph) -> T) -> &T {
        let known = self.0.get(&paragraph.id);
        if !known.is_some_and(|(source, _)| Arc::ptr_eq(source, paragraph)) {
            let new = (Arc::clone(paragraph), make(paragraph));
            self.0.insert(paragraph.id, new);
        }
        &self.0[&paragraph.id].1
    }

    /// Forgets deleted paragraphs once there are many.
    fn tidy(&mut self, doc: &Document) {
        if self.0.len() > 2 * doc.paragraphs.len() + 1_000 {
            self.0.clear();
        }
    }
}

/// What was found out about each paragraph.
#[derive(Clone, Debug, Default)]
pub struct KnownText {
    counts: ByParagraph<DocumentStats>,
    issues: ByParagraph<Vec<SpellIssue>>,
    /// What the languages and the words that are right depend on.
    checked_with: Option<(u64, StyleRegistry, BTreeMap<String, TableStyleDef>)>,
}

impl KnownText {
    /// Same as [`crate::compute_stats`].
    pub fn stats(&mut self, doc: &Document) -> DocumentStats {
        self.counts.tidy(doc);
        compute_stats_known(doc, false, &mut self.counts)
    }

    /// Same as [`SpellChecker::check_document_fast`].
    pub fn check(
        &mut self,
        checker: &SpellChecker,
        doc: &Document,
        caret: Option<(NodeId, usize)>,
    ) -> Vec<SpellIssue> {
        self.issues.tidy(doc);
        let fits = self.checked_with.as_ref().is_some_and(|(words, a, b)| {
            *words == checker.version() && *a == doc.styles && *b == doc.table_styles
        });
        if !fits {
            self.issues = ByParagraph::default();
            let tables = doc.table_styles.clone();
            self.checked_with = Some((checker.version(), doc.styles.clone(), tables));
        }
        let mut out = Vec::new();
        for (id, paragraph) in doc.paragraphs.iter_shared() {
            if caret.is_some_and(|(at, _)| at == *id) {
                // The word that is being typed is left out.
                out.extend(checker.check_paragraph(doc, paragraph, caret));
            } else {
                let make = |p: &Paragraph| checker.check_paragraph(doc, p, None);
                out.extend_from_slice(self.issues.of(paragraph, make));
            }
        }
        out
    }
}
