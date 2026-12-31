use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use kata_model::{Document, Paragraph, RevisionKind};
use kata_primitives::NodeId;
use serde::{Deserialize, Serialize};

use crate::hunspell::{self, Dictionary};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpellIssue {
    pub paragraph: NodeId,
    pub start: usize,
    pub end: usize,
    pub word: String,
    pub lang: String,
    pub suggestions: Vec<String>,
}

/// What was found for a language, `None` if it has no dictionary here.
type ByLanguage = BTreeMap<String, Option<Arc<Dictionary>>>;

/// Multi-language pure-Rust spellchecker with per-run language routing and custom dictionary (`TC-REV-005`).
#[derive(Clone, Debug)]
pub struct SpellChecker {
    dictionaries: BTreeMap<String, HashSet<String>>,
    custom_words: HashSet<String>,
    /// Dictionaries installed on this computer, by language, read when first needed. `None`: only
    /// the small built-in lists are used.
    installed: Option<Arc<Mutex<ByLanguage>>>,
    /// Another number for each set of words.
    version: u64,
}

fn new_version() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed)
}

impl Default for SpellChecker {
    fn default() -> Self {
        Self::with_builtin_dictionaries()
    }
}

impl SpellChecker {
    pub fn with_builtin_dictionaries() -> Self {
        let en_words: HashSet<String> = [
            "a",
            "about",
            "academic",
            "accept",
            "across",
            "active",
            "add",
            "after",
            "all",
            "also",
            "an",
            "and",
            "annual",
            "any",
            "architected",
            "are",
            "as",
            "at",
            "be",
            "because",
            "been",
            "before",
            "below",
            "bold",
            "book",
            "both",
            "business",
            "but",
            "by",
            "california",
            "can",
            "cell",
            "chapter",
            "classical",
            "code",
            "color",
            "comment",
            "computer",
            "confidential",
            "consider",
            "content",
            "create",
            "data",
            "dear",
            "default",
            "delete",
            "delivered",
            "deployment",
            "deployments",
            "design",
            "deterministic",
            "do",
            "document",
            "documents",
            "dollar",
            "done",
            "draft",
            "dropped",
            "edit",
            "editor",
            "education",
            "engine",
            "engineer",
            "english",
            "enterprise",
            "equation",
            "example",
            "executive",
            "experience",
            "export",
            "fast",
            "feature",
            "file",
            "files",
            "financial",
            "find",
            "first",
            "font",
            "footer",
            "footnote",
            "for",
            "format",
            "formatting",
            "formulation",
            "fox",
            "francisco",
            "from",
            "full",
            "gaussian",
            "good",
            "grew",
            "handling",
            "has",
            "have",
            "header",
            "heading",
            "hello",
            "highlight",
            "highlights",
            "infrastructure",
            "integral",
            "interoperability",
            "key",
            "latency",
            "layout",
            "loss",
            "lossless",
            "mathematical",
            "meeting",
            "metric",
            "metrics",
            "ms",
            "natively",
            "net",
            "numbers",
            "operation",
            "operations",
            "over",
            "page",
            "pagination",
            "paper",
            "prepared",
            "principal",
            "pure",
            "quarterly",
            "recurring",
            "regional",
            "rendered",
            "rendering",
            "report",
            "retention",
            "revenue",
            "rust",
            "san",
            "science",
            "seat",
            "seats",
            "strategy",
            "summarize",
            "summarizes",
            "summary",
            "system",
            "systems",
            "table",
            "template",
            "templates",
            "university",
            "update",
            "verify",
            "while",
            "with",
            "year",
            "zero",
            "help",
            "here",
            "how",
            "if",
            "image",
            "in",
            "insert",
            "into",
            "is",
            "it",
            "italic",
            "its",
            "jumps",
            "just",
            "kata",
            "keep",
            "language",
            "last",
            "layout",
            "lazy",
            "left",
            "line",
            "lines",
            "list",
            "make",
            "many",
            "margin",
            "markdown",
            "merge",
            "mode",
            "model",
            "more",
            "most",
            "multi",
            "new",
            "next",
            "no",
            "normal",
            "not",
            "note",
            "now",
            "number",
            "of",
            "on",
            "one",
            "only",
            "open",
            "or",
            "other",
            "our",
            "out",
            "over",
            "page",
            "pages",
            "paragraph",
            "paragraphs",
            "paste",
            "pdf",
            "print",
            "processor",
            "project",
            "pure",
            "quick",
            "read",
            "ready",
            "receive",
            "received",
            "redo",
            "render",
            "replace",
            "report",
            "review",
            "ribbon",
            "right",
            "row",
            "rows",
            "run",
            "runs",
            "rust",
            "safe",
            "same",
            "sample",
            "save",
            "search",
            "second",
            "section",
            "see",
            "select",
            "set",
            "should",
            "show",
            "simple",
            "size",
            "so",
            "some",
            "source",
            "space",
            "spell",
            "spellcheck",
            "split",
            "start",
            "state",
            "style",
            "styles",
            "such",
            "support",
            "system",
            "tab",
            "table",
            "tables",
            "test",
            "testing",
            "text",
            "than",
            "that",
            "the",
            "their",
            "them",
            "theme",
            "then",
            "there",
            "these",
            "they",
            "this",
            "three",
            "through",
            "time",
            "title",
            "to",
            "track",
            "two",
            "type",
            "underline",
            "undo",
            "up",
            "use",
            "user",
            "users",
            "using",
            "valid",
            "value",
            "vector",
            "very",
            "view",
            "was",
            "we",
            "well",
            "were",
            "what",
            "when",
            "where",
            "which",
            "while",
            "who",
            "will",
            "with",
            "word",
            "words",
            "work",
            "world",
            "write",
            "written",
            "you",
            "your",
            "zero",
        ]
        .into_iter()
        .map(String::from)
        .collect();

        let fr_words: HashSet<String> = [
            "accueil",
            "avec",
            "bien",
            "bonjour",
            "bonsoir",
            "ce",
            "cette",
            "chapitre",
            "comme",
            "commentaire",
            "dans",
            "de",
            "des",
            "document",
            "du",
            "en",
            "est",
            "et",
            "fichier",
            "format",
            "français",
            "il",
            "image",
            "insertion",
            "je",
            "la",
            "le",
            "les",
            "ligne",
            "liste",
            "mais",
            "merci",
            "mise",
            "mode",
            "monde",
            "mot",
            "mots",
            "ne",
            "nom",
            "nous",
            "nouveau",
            "page",
            "pages",
            "par",
            "paragraphe",
            "pas",
            "plus",
            "police",
            "pour",
            "projet",
            "que",
            "qui",
            "recherche",
            "remplacer",
            "ruban",
            "salut",
            "sans",
            "section",
            "seul",
            "style",
            "styles",
            "sur",
            "tableau",
            "texte",
            "titre",
            "tout",
            "un",
            "une",
            "vous",
        ]
        .into_iter()
        .map(String::from)
        .collect();

        let mut dictionaries = BTreeMap::new();
        dictionaries.insert("en-US".to_string(), en_words);
        dictionaries.insert("fr-FR".to_string(), fr_words);

        Self {
            dictionaries,
            custom_words: HashSet::new(),
            installed: None,
            version: new_version(),
        }
    }

    /// Tells whether words were added since.
    pub(crate) fn version(&self) -> u64 {
        self.version
    }

    /// Checks with the dictionaries of this computer. Text in a language without one is then
    /// not checked, because the built-in lists know too few words.
    pub fn use_installed_dictionaries(&mut self) {
        self.version = new_version();
        self.installed = Some(Arc::default());
    }

    fn installed(&self, lang: &str) -> Option<Arc<Dictionary>> {
        let known = self.installed.as_ref()?;
        let mut known = known.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(found) = known.get(lang) {
            return found.clone();
        }
        let found = hunspell::find_installed(lang).map(Arc::new);
        known.insert(lang.to_string(), found.clone());
        found
    }

    pub fn add_dictionary_words<I>(&mut self, lang: &str, words: I)
    where
        I: IntoIterator<Item = String>,
    {
        self.version = new_version();
        let entry = self.dictionaries.entry(lang.to_string()).or_default();
        for w in words {
            let lw = w.trim().to_lowercase();
            if !lw.is_empty() {
                entry.insert(lw);
            }
        }
    }

    pub fn add_custom_word(&mut self, word: &str) {
        self.version = new_version();
        self.custom_words.insert(word.trim().to_lowercase());
    }

    pub fn add_language_word(&mut self, lang: &str, word: &str) {
        self.version = new_version();
        self.dictionaries
            .entry(lang.to_string())
            .or_default()
            .insert(word.trim().to_lowercase());
    }

    pub fn is_valid_word(&self, word: &str, lang: &str) -> bool {
        // Skip non-Latin script words (Arabic, CJK, Korean, Japanese, Devanagari, Thai, Hebrew, etc.)
        // when no dedicated dictionary for that script is installed, avoiding false red squiggles.
        if word.chars().any(|c| (c as u32) >= 0x0590) && !self.dictionaries.contains_key(lang)
            || (word.chars().any(|c| (c as u32) >= 0x0590)
                && (lang.starts_with("en") || lang.starts_with("fr")))
        {
            return true;
        }
        // Ignore ALL-CAPS acronyms (standard Microsoft Word proofing rule)
        if word.len() >= 2
            && word
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        {
            return true;
        }
        let lower = word.to_lowercase();
        if lower.len() <= 1 || lower.chars().all(|c| c.is_ascii_digit()) {
            return true;
        }
        if self.custom_words.contains(&lower) {
            return true;
        }
        if self.installed.is_some() {
            return self.installed(lang).is_none_or(|d| d.contains(word));
        }
        let Some(dict) = self
            .dictionaries
            .get(lang)
            .or_else(|| self.dictionaries.get("en-US"))
        else {
            return false;
        };
        if dict.contains(&lower) {
            return true;
        }
        // Basic English inflectional suffix fallback (`-s`, `-es`, `-ed`, `-ing`, `-ly`)
        if lang.starts_with("en") {
            for suffix in ["ing", "ed", "es", "ly", "s"] {
                if let Some(stem) = lower.strip_suffix(suffix)
                    && stem.len() >= 3
                    && (dict.contains(stem) || dict.contains(&format!("{stem}e")))
                {
                    return true;
                }
            }
        }
        false
    }

    pub fn suggest(&self, word: &str, lang: &str, limit: usize) -> Vec<String> {
        let lower = word.to_lowercase();
        let target_chars: Vec<char> = lower.chars().collect();
        let target_len = target_chars.len();
        if target_len == 0 || limit == 0 {
            return Vec::new();
        }
        let found = self.installed(lang);
        let mut close = Vec::new();
        let mut words: Vec<&String> = Vec::new();
        if let Some(found) = &found {
            close = found.near(word);
            words.extend(found.listed());
        } else if self.installed.is_some() {
            return Vec::new();
        } else if let Some(dict) = self
            .dictionaries
            .get(lang)
            .or_else(|| self.dictionaries.get("en-US"))
        {
            words.extend(dict);
        }
        let mut cand_chars: Vec<char> = Vec::with_capacity(32);
        let mut prev2 = Vec::with_capacity(36);
        let mut prev1 = Vec::with_capacity(36);
        let mut curr = Vec::with_capacity(36);
        let mut scored: Vec<(usize, &String)> = Vec::new();
        for cand in words {
            // Fast UTF-8 byte-length rejection (every ASCII char is 1 byte; generous bound for UTF-8)
            if cand.len().abs_diff(lower.len()) > 4 {
                continue;
            }
            cand_chars.clear();
            cand_chars.extend(cand.chars());
            if cand_chars.len().abs_diff(target_len) > 2 {
                continue;
            }
            let d = damerau_levenshtein_bounded(
                &target_chars,
                &cand_chars,
                2,
                &mut prev2,
                &mut prev1,
                &mut curr,
            );
            if d <= 2 && !close.contains(cand) {
                scored.push((d, cand));
            }
        }
        scored.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));
        // Most typing mistakes leave the first letter right.
        let first = |s: &String| s.to_lowercase().chars().next() != target_chars.first().copied();
        close.sort_by_key(first);
        scored.sort_by_key(|(d, s)| (*d, first(s)));
        close.extend(scored.into_iter().map(|(_, s)| s.clone()));
        // "Teh" becomes "The".
        let mut letters = word.chars();
        if letters.next().is_some_and(char::is_uppercase) && letters.all(char::is_lowercase) {
            for better in &mut close {
                let mut rest = better.chars();
                if let Some(c) = rest.next().filter(|c| c.is_lowercase()) {
                    *better = c.to_uppercase().chain(rest).collect();
                }
            }
            let mut known = HashSet::new();
            close.retain(|w| known.insert(w.clone()));
        }
        close.truncate(limit);
        close
    }

    /// Fast O(1)-per-word live spellcheck used during interactive typing: does NOT compute
    /// edit-distance suggestions eagerly (suggestions are computed lazily on right-click) and
    /// skips the active word currently under `active_caret` so partial words don't flash red.
    pub fn check_document_fast(
        &self,
        doc: &Document,
        active_caret: Option<(NodeId, usize)>,
    ) -> Vec<SpellIssue> {
        self.check_document_impl(doc, false, active_caret)
    }

    /// Checks every visible run in every paragraph using each run's resolved language tag (`TC-REV-005`).
    pub fn check_document(&self, doc: &Document) -> Vec<SpellIssue> {
        self.check_document_impl(doc, true, None)
    }

    fn check_text(
        &self,
        text: &str,
        lang: &str,
        starts: &[(usize, usize)],
        paragraph: NodeId,
        caret: Option<(NodeId, usize)>,
    ) -> Vec<SpellIssue> {
        // Position in the paragraph of a character of the text
        let place = |at: usize| {
            let run = starts.iter().rev().find(|(start, _)| *start <= at);
            run.map_or(at, |(start, offset)| offset + at - start)
        };
        let mut out = Vec::new();
        let mut check = |from: usize, to: usize| {
            let (start, end) = (place(from), place(to - 1) + 1);
            let word = &text[from..to];
            let is_typed = caret.is_some_and(|(p, at)| p == paragraph && start <= at && at <= end);
            if !is_typed && !self.is_valid_word(word, lang) {
                out.push(SpellIssue {
                    paragraph,
                    start,
                    end,
                    word: word.to_string(),
                    lang: lang.to_string(),
                    suggestions: Vec::new(),
                });
            }
        };
        let mut start = None;
        let mut chars = text.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            // As in "don't"
            let joins = matches!(c, '\'' | '\u{2019}')
                && chars.peek().is_some_and(|(_, next)| next.is_alphabetic());
            if c.is_alphabetic() || (start.is_some() && joins) {
                start.get_or_insert(i);
            } else if let Some(from) = start.take() {
                check(from, i);
            }
        }
        if let Some(from) = start {
            check(from, text.len());
        }
        out
    }

    /// Checks the words of one paragraph.
    pub(crate) fn check_paragraph(
        &self,
        doc: &Document,
        para: &Paragraph,
        active_caret: Option<(NodeId, usize)>,
    ) -> Vec<SpellIssue> {
        let pid = para.id;
        let mut issues = Vec::new();
        let mut text = String::new();
        // Runs in the same language are read as one text, so that a word with a bold letter
        // stays one word. `starts` says where each run is in the text and the paragraph.
        let mut starts: Vec<(usize, usize)> = Vec::new();
        let mut lang = String::new();
        text.clear();
        let mut offset = 0_usize;
        for run in &para.runs {
            let at = offset;
            offset += run.logical_len();
            if run
                .revision
                .as_ref()
                .is_some_and(|r| r.kind == RevisionKind::Delete)
            {
                continue;
            }
            let Some(part) = run.content.as_text() else {
                text.push('\u{1}');
                continue;
            };
            let run_lang = doc
                .resolve_run_props(pid, &run.props)
                .map_or_else(|| "en-US".to_string(), |r| r.lang);
            if run_lang != lang {
                let found = self.check_text(&text, &lang, &starts, pid, active_caret);
                issues.extend(found);
                text.clear();
                starts.clear();
                lang = run_lang;
            }
            starts.push((text.len(), at));
            text.push_str(part);
        }
        issues.extend(self.check_text(&text, &lang, &starts, pid, active_caret));
        issues
    }

    fn check_document_impl(
        &self,
        doc: &Document,
        with_suggestions: bool,
        active_caret: Option<(NodeId, usize)>,
    ) -> Vec<SpellIssue> {
        let mut issues = Vec::new();
        for para in doc.paragraphs.values() {
            issues.extend(self.check_paragraph(doc, para, active_caret));
        }
        if with_suggestions {
            for issue in &mut issues {
                issue.suggestions = self.suggest(&issue.word, &issue.lang, 5);
            }
        }
        issues
    }
}

/// Zero-allocation (buffer-reusing) bounded optimal-string-alignment distance with early exit.
fn damerau_levenshtein_bounded(
    av: &[char],
    bv: &[char],
    max_dist: usize,
    prev2: &mut Vec<usize>,
    prev1: &mut Vec<usize>,
    curr: &mut Vec<usize>,
) -> usize {
    let n = av.len();
    let m = bv.len();
    if n.abs_diff(m) > max_dist {
        return max_dist + 1;
    }
    if n == 0 {
        return m;
    }
    if m == 0 {
        return n;
    }
    prev2.clear();
    prev2.resize(m + 1, 0);
    prev1.clear();
    prev1.extend(0..=m);
    curr.clear();
    curr.resize(m + 1, 0);

    for i in 1..=n {
        curr[0] = i;
        let mut row_min = curr[0];
        let a_cur = av[i - 1];
        for j in 1..=m {
            let cost = usize::from(a_cur != bv[j - 1]);
            let mut val = (prev1[j] + 1).min(curr[j - 1] + 1).min(prev1[j - 1] + cost);
            if i > 1 && j > 1 && a_cur == bv[j - 2] && av[i - 2] == bv[j - 1] {
                val = val.min(prev2[j - 2] + 1);
            }
            curr[j] = val;
            if val < row_min {
                row_min = val;
            }
        }
        if row_min > max_dist {
            return max_dist + 1;
        }
        std::mem::swap(prev2, prev1);
        std::mem::swap(prev1, curr);
    }
    prev1[m]
}
