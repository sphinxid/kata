//! The dialogs for spelling and grammar, and for words of similar meaning.

use kata_model::{DocOp, DocPos, RevisionKind, Selection, Transaction};
use kata_primitives::NodeId;

use crate::controller::AppController;
use crate::form::{Form, Key};

use super::FormKind;

/// Something to correct.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Mistake {
    para: NodeId,
    start: usize,
    end: usize,
    title: &'static str,
    word: String,
    better: Vec<String>,
    /// Language, for words that are not in the dictionary
    lang: Option<String>,
}

/// Where the dialog is in the document, and what it does not ask about again.
#[derive(Clone, Debug, Default)]
pub(crate) struct ProofState {
    from: (usize, usize),
    ignored: Vec<String>,
    now: Option<Mistake>,
    corrected: usize,
}

impl AppController {
    fn next_mistake(&self) -> Option<Mistake> {
        let ids = self.doc.all_editable_paragraph_ids();
        let place = |para: NodeId| ids.iter().position(|id| *id == para);
        let mut best: Option<((usize, usize), Mistake)> = None;
        let mut offer = |mistake: Mistake| {
            let Some(at) = place(mistake.para).map(|p| (p, mistake.start)) else {
                return;
            };
            let known = self.proof.ignored.contains(&mistake.word);
            if at >= self.proof.from && !known && best.as_ref().is_none_or(|b| at < b.0) {
                best = Some((at, mistake));
            }
        };
        for issue in self.spell_checker.check_document_fast(&self.doc, None) {
            offer(Mistake {
                para: issue.paragraph,
                start: issue.start,
                end: issue.end,
                title: "Not in the dictionary:",
                word: issue.word,
                better: Vec::new(),
                lang: Some(issue.lang),
            });
        }
        if !self.settings.skip_grammar {
            for issue in kata_review::check_grammar(&self.doc) {
                let text = self
                    .doc
                    .paragraph(issue.paragraph)
                    .map(kata_model::Paragraph::plain_text);
                let word = text.as_deref().and_then(|t| t.get(issue.start..issue.end));
                offer(Mistake {
                    para: issue.paragraph,
                    start: issue.start,
                    end: issue.end,
                    title: issue.rule.title(),
                    word: word.unwrap_or("").to_string(),
                    better: vec![issue.better],
                    lang: None,
                });
            }
        }
        let mut found = best?.1;
        if let Some(lang) = &found.lang {
            found.better = self.spell_checker.suggest(&found.word, lang, 8);
        }
        Some(found)
    }

    pub(super) fn proofing_form(&mut self) -> Form {
        if !matches!(self.form.as_ref().map(|f| f.kind), Some(FormKind::Proofing)) {
            self.proof = ProofState::default();
        }
        self.show_mistake()
    }

    /// Selects the next mistake and asks what to do about it.
    fn show_mistake(&mut self) -> Form {
        let mut f = Form::new(FormKind::Proofing, "Spelling and Grammar", 460.0);
        self.proof.now = self.next_mistake();
        let check = !self.settings.skip_grammar;
        let Some(mistake) = self.proof.now.clone() else {
            f.title("The check is complete");
            f.note(match self.proof.corrected {
                0 => "Nothing was corrected.".to_string(),
                n => format!("{n} correction(s) were made."),
            });
            f.check("grammar", "Check grammar too", 12, Some(check));
            return f;
        };
        self.go_to(DocPos::body(mistake.para, mistake.end));
        self.doc.selection = Selection {
            anchor: DocPos::body(mistake.para, mistake.start),
            head: DocPos::body(mistake.para, mistake.end),
        };
        f.title(mistake.title);
        f.note(self.words_around(&mistake));
        let first = mistake.better.first().cloned();
        let shown = mistake.better.iter().map(|b| shown_word(b));
        let shown: Vec<String> = shown.collect();
        let at = (!shown.is_empty()).then_some(0);
        f.list("better", "Suggestions:", 12, 5, shown, at);
        f.text("with", "Change to:", 12, first.unwrap_or(mistake.word));
        f.button("ignore", "Ignore Once", 4);
        f.button("ignore_all", "Ignore All", 4);
        f.button("add", "Add to Dictionary", 4);
        f.enable("add", mistake.lang.is_some());
        f.button("all", "Change All", 4);
        f.check("grammar", "Check grammar too", 6, Some(check));
        f.ok = "Change";
        f.focus = Some("with");
        f
    }

    fn words_around(&self, mistake: &Mistake) -> String {
        let text = self
            .doc
            .paragraph(mistake.para)
            .map(kata_model::Paragraph::plain_text);
        let text = text.unwrap_or_default();
        let before: String = {
            let chars = text
                .get(..mistake.start)
                .unwrap_or("")
                .chars()
                .rev()
                .take(45);
            let back: Vec<char> = chars.collect();
            back.into_iter().rev().collect()
        };
        let after: String = text
            .get(mistake.end..)
            .unwrap_or("")
            .chars()
            .take(45)
            .collect();
        let start = if before.len() < mistake.start {
            "\u{2026}"
        } else {
            ""
        };
        let word = shown_word(&mistake.word);
        format!("{start}{before}[{word}]{after}").replace(char::is_control, " ")
    }

    pub(super) fn proofing_changed(&mut self, f: &mut Form, key: Key) {
        match key {
            "better" => {
                let n = f.chosen("better");
                let better = self.proof.now.as_ref().map(|m| &m.better);
                if let Some(word) = better.and_then(|b| b.get(n?)).cloned() {
                    f.set_text("with", word);
                }
            }
            "grammar" => {
                self.settings.skip_grammar = !f.is_on("grammar");
                self.save_settings();
                *f = self.show_mistake();
            }
            _ => {}
        }
    }

    pub(super) fn press_in_proofing(&mut self, key: Key) {
        let Some(mistake) = self.proof.now.clone() else {
            return;
        };
        match key {
            "ignore" => self.skip(&mistake, mistake.end),
            "ignore_all" => self.proof.ignored.push(mistake.word),
            "add" => self.learn_word(&mistake.word),
            _ => {
                let with = self.form.as_ref().map(|f| f.text_of("with").to_string());
                self.change_everywhere(&mistake, &with.unwrap_or_default());
            }
        }
        self.form = Some(self.show_mistake_again());
    }

    fn show_mistake_again(&mut self) -> Form {
        self.refresh_spellcheck();
        self.show_mistake()
    }

    fn skip(&mut self, mistake: &Mistake, to: usize) {
        let ids = self.doc.all_editable_paragraph_ids();
        if let Some(n) = ids.iter().position(|id| *id == mistake.para) {
            self.proof.from = (n, to);
        }
    }

    pub(super) fn apply_proofing(&mut self, f: &Form) -> Result<(), String> {
        let Some(mistake) = self.proof.now.clone() else {
            return Ok(());
        };
        let with = f.text_of("with").to_string();
        if with == mistake.word {
            return Err("Write or choose what it should be, or ignore it".into());
        }
        let edits = self.edits_made;
        self.correct(&[(mistake.para, mistake.start, mistake.end)], &with);
        if self.edits_made == edits {
            return Err(self.status_message.clone().unwrap_or_default());
        }
        self.proof.corrected += 1;
        // The new word may be a mistake together with its neighbors, but not by itself.
        self.skip(&mistake, mistake.start);
        self.proof.ignored.push(with);
        self.form = Some(self.show_mistake_again());
        Ok(())
    }

    fn change_everywhere(&mut self, mistake: &Mistake, with: &str) {
        let all = self.spell_checker.check_document_fast(&self.doc, None);
        let mut places: Vec<_> = all
            .iter()
            .filter(|i| i.word == mistake.word)
            .map(|i| (i.paragraph, i.start, i.end))
            .collect();
        if mistake.lang.is_none() {
            let all = kata_review::check_grammar(&self.doc).into_iter();
            let text = |i: &kata_review::GrammarIssue| {
                let text = self
                    .doc
                    .paragraph(i.paragraph)
                    .map(kata_model::Paragraph::plain_text);
                text.and_then(|t| t.get(i.start..i.end).map(str::to_owned))
            };
            places = all
                .filter(|i| text(i).as_deref() == Some(&*mistake.word))
                .map(|i| (i.paragraph, i.start, i.end))
                .collect();
        }
        self.proof.corrected += places.len();
        self.correct(&places, with);
    }

    /// Replaces words and keeps their formats, as one step.
    fn correct(&mut self, places: &[(NodeId, usize, usize)], with: &str) {
        let mut places = places.to_vec();
        places.sort_by_key(|p| std::cmp::Reverse((p.0, p.1)));
        let mut ops = Vec::new();
        for (para, start, end) in places {
            let mut at = 0;
            let run = self.doc.paragraph(para).and_then(|p| {
                p.runs.iter().find(|r| {
                    at += r.logical_len();
                    let gone = r.revision.as_ref();
                    start < at && gone.is_none_or(|r| r.kind != RevisionKind::Delete)
                })
            });
            let props = run.map(|r| r.props.clone()).unwrap_or_default();
            // The new word goes behind the old one, which may only be marked as deleted.
            if !with.is_empty() {
                ops.push(DocOp::InsertText {
                    para,
                    offset: end,
                    text: with.to_string(),
                    props,
                });
            }
            ops.push(DocOp::DeleteRange { para, start, end });
        }
        if !ops.is_empty() {
            self.commit_tx(Transaction::new("Correct", ops));
        }
    }

    /// Adds a word to the user's dictionary, for all documents.
    pub(crate) fn learn_word(&mut self, word: &str) {
        self.spell_checker.add_custom_word(word);
        let word = word.to_string();
        if !self.settings.own_words.contains(&word) {
            self.settings.own_words.push(word);
            self.save_settings();
        }
        self.refresh_spellcheck();
    }

    // ------------------------------------------------------------------------------ Thesaurus

    pub(super) fn thesaurus_form(&mut self) -> Form {
        if self.doc.selection.is_collapsed() {
            self.run_word_command(crate::commands::WordCommand::SelectWord);
        }
        let words = self.marked_words();
        let word: String = words
            .trim()
            .trim_matches(|c: char| !c.is_alphanumeric())
            .chars()
            .take(60)
            .collect();
        let mut f = Form::new(FormKind::Thesaurus, "Thesaurus", 440.0);
        f.text("word", "Look for:", 9, word);
        f.button("look", "Look Up", 3);
        f.list("meanings", "Meanings:", 6, 9, Vec::<String>::new(), None);
        f.list("words", "Replace with:", 6, 9, Vec::<String>::new(), None);
        f.ok = "Insert";
        self.look_up_word(&mut f);
        f
    }

    fn look_up_word(&self, f: &mut Form) {
        let found = self.meanings(f);
        let names: Vec<String> = found.iter().map(|m| m.name.clone()).collect();
        let any = !names.is_empty();
        f.set_options("meanings", names, any.then_some(0));
        let words = found.into_iter().next().map(|m| m.words);
        f.set_options("words", words.unwrap_or_default(), any.then_some(0));
        let word = f.text_of("word").trim();
        let lang = self.active_resolved_run_props().lang;
        f.error = if word.is_empty() {
            Some("Type a word to find others with a similar meaning".into())
        } else if !kata_review::has_thesaurus(&lang) {
            let what = "The language of the text has no thesaurus here";
            Some(format!("{what} ({lang}). English is used."))
        } else {
            (!any).then(|| format!("No words like \"{word}\" are known"))
        };
    }

    fn meanings(&self, f: &Form) -> Vec<kata_review::Meaning> {
        let lang = self.active_resolved_run_props().lang;
        let lang = if kata_review::has_thesaurus(&lang) {
            &lang
        } else {
            "en-US"
        };
        kata_review::synonyms(f.text_of("word"), lang)
    }

    pub(super) fn thesaurus_changed(&self, f: &mut Form, key: Key) {
        if key == "word" {
            self.look_up_word(f);
            return;
        }
        // From now on "Look Up" and "Insert" are about the chosen word.
        if let Some(part) = f.part_mut("word") {
            part.changed = false;
        }
        if key == "meanings"
            && let Some(n) = f.chosen("meanings")
            && let Some(meaning) = self.meanings(f).into_iter().nth(n)
        {
            f.set_options("words", meaning.words, Some(0));
        }
    }

    pub(super) fn press_in_thesaurus(&self, f: &mut Form) {
        // The chosen word is looked up next, as in a dictionary.
        if let Some(word) = f.chosen_text("words").map(str::to_owned)
            && !f.was_changed("word")
        {
            f.set_text("word", word);
        }
        self.look_up_word(f);
        if let Some(part) = f.part_mut("word") {
            part.changed = false;
        }
    }

    pub(super) fn apply_thesaurus(&mut self, f: &Form) -> Result<(), String> {
        let word = f.chosen_text("words").map(str::to_owned);
        // The Enter key after typing a word is not meant to put another one into the text.
        let Some(word) = word.filter(|_| !f.was_changed("word")) else {
            return Err("Choose a word from the list first".into());
        };
        let old = self.marked_words();
        let word = if old.trim().starts_with(char::is_uppercase) {
            let mut chars = word.chars();
            let first = chars.next().map(|c| c.to_uppercase().to_string());
            first.unwrap_or_default() + chars.as_str()
        } else {
            word
        };
        let sel = self.doc.selection;
        if sel.is_collapsed() {
            self.insert_text(&word);
        } else if sel.anchor.paragraph == sel.head.paragraph {
            let (a, b) = (sel.anchor.byte_offset, sel.head.byte_offset);
            // The space after a word stays.
            let end = a.min(b) + old.trim_end().len();
            self.correct(&[(sel.head.paragraph, a.min(b), end)], &word);
        } else {
            return Err("Select a single word".into());
        }
        Ok(())
    }
}

/// A correction as a list can show it.
fn shown_word(word: &str) -> String {
    match word {
        "" => "(delete)".into(),
        w if w.trim().is_empty() => {
            format!("({} space{})", w.len(), if w.len() > 1 { "s" } else { "" })
        }
        w => w.to_string(),
    }
}
