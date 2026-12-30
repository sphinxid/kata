//! One line of text being typed in a dialog, with a cursor and a selection.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use crate::controller::{Modifiers, UiKey};

/// The text fields that have a cursor of their own.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FieldId {
    FileName,
    FolderName,
    PrintCopies,
    PrintPages,
    /// A field of a dialog.
    Form(&'static str),
    /// A line of a field with several lines.
    Line(&'static str, usize),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextField {
    text: String,
    cursor: usize,
    /// Where the selection started; the same as `cursor` when nothing is selected.
    anchor: usize,
    /// Whether line breaks can be typed.
    lines: bool,
}

impl TextField {
    /// The cursor is at the end.
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        let end = text.len();
        Self {
            text,
            cursor: end,
            anchor: end,
            lines: false,
        }
    }

    /// A field with several lines.
    pub fn with_lines(text: impl Into<String>) -> Self {
        Self {
            lines: true,
            ..Self::new(text)
        }
    }

    pub fn has_lines(&self) -> bool {
        self.lines
    }

    /// Where a line starts, and its text.
    pub fn line(&self, n: usize) -> (usize, &str) {
        let mut start = 0;
        for (at, line) in self.text.split('\n').enumerate() {
            if at == n {
                return (start, line);
            }
            start += line.len() + 1;
        }
        (self.text.len(), "")
    }

    /// The same place in the line above or below, by letters.
    fn beside_line(&self, down: bool) -> usize {
        let n = self.text[..self.cursor].matches('\n').count();
        let (start, _) = self.line(n);
        let letters = self.text[start..self.cursor].graphemes(true).count();
        let to = match (n, down) {
            (0, false) => return 0,
            (n, false) => n - 1,
            (n, true) if n == self.text.matches('\n').count() => return self.text.len(),
            (n, true) => n + 1,
        };
        let (start, line) = self.line(to);
        start
            + line
                .graphemes(true)
                .take(letters)
                .map(str::len)
                .sum::<usize>()
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn selection(&self) -> Range<usize> {
        self.cursor.min(self.anchor)..self.cursor.max(self.anchor)
    }

    pub fn selected_text(&self) -> &str {
        &self.text[self.selection()]
    }

    pub fn select_all(&mut self) {
        self.select(0..self.text.len());
    }

    pub fn select(&mut self, range: Range<usize>) {
        self.anchor = self.floor(range.start);
        self.cursor = self.floor(range.end);
    }

    /// Selects a file name without its extension, so that typing keeps the extension.
    pub fn select_stem(&mut self) {
        let stem = std::path::Path::new(&self.text).file_stem();
        let end = stem.map_or(self.text.len(), |s| s.to_string_lossy().len());
        self.select(0..end);
    }

    pub fn select_word_at(&mut self, at: usize) {
        let word = self
            .text
            .split_word_bound_indices()
            .find(|(start, word)| at < start + word.len());
        match word {
            Some((start, word)) => self.select(start..start + word.len()),
            None => self.select_all(),
        }
    }

    pub fn place_cursor(&mut self, at: usize, extend: bool) {
        self.cursor = self.floor(at);
        if !extend {
            self.anchor = self.cursor;
        }
    }

    /// Types text in place of the selection. Line breaks and other control characters are left out.
    pub fn insert(&mut self, text: &str) {
        let kept = |c: &char| !c.is_control() || (self.lines && *c == '\n');
        let text: String = text.chars().filter(kept).collect();
        let selected = self.selection();
        self.text.replace_range(selected.clone(), &text);
        self.place_cursor(selected.start + text.len(), false);
    }

    /// Handles a key that edits text or moves the cursor. Returns `false` for all other keys.
    pub fn press(&mut self, key: UiKey, mods: Modifiers) -> bool {
        let selected = self.selection();
        let whole_words = mods.primary() || mods.alt;
        match key {
            UiKey::Char('a' | 'A') if mods.primary() => self.select_all(),
            UiKey::Char(c) if !mods.primary() && !mods.alt => {
                self.insert(c.encode_utf8(&mut [0; 4]));
            }
            UiKey::Space if !mods.primary() && !mods.alt => self.insert(" "),
            UiKey::Backspace | UiKey::Delete => {
                if selected.is_empty() {
                    let other = match (key, whole_words) {
                        (UiKey::Backspace, false) => self.before(self.cursor),
                        (UiKey::Backspace, true) => self.word_before(self.cursor),
                        (_, false) => self.after(self.cursor),
                        (_, true) => self.word_after(self.cursor),
                    };
                    self.anchor = other;
                }
                self.insert("");
            }
            UiKey::Left if !selected.is_empty() && !mods.shift && !whole_words => {
                self.place_cursor(selected.start, false);
            }
            UiKey::Right if !selected.is_empty() && !mods.shift && !whole_words => {
                self.place_cursor(selected.end, false);
            }
            UiKey::Left if whole_words => {
                self.place_cursor(self.word_before(self.cursor), mods.shift);
            }
            UiKey::Right if whole_words => {
                self.place_cursor(self.word_after(self.cursor), mods.shift);
            }
            UiKey::Enter if self.lines => self.insert("\n"),
            UiKey::Up | UiKey::Down if self.lines => {
                self.place_cursor(self.beside_line(key == UiKey::Down), mods.shift);
            }
            UiKey::Home | UiKey::End if self.lines && !mods.primary() => {
                let n = self.text[..self.cursor].matches('\n').count();
                let (start, line) = self.line(n);
                let at = if key == UiKey::Home {
                    start
                } else {
                    start + line.len()
                };
                self.place_cursor(at, mods.shift);
            }
            UiKey::Left => self.place_cursor(self.before(self.cursor), mods.shift),
            UiKey::Right => self.place_cursor(self.after(self.cursor), mods.shift),
            UiKey::Home => self.place_cursor(0, mods.shift),
            UiKey::End => self.place_cursor(self.text.len(), mods.shift),
            _ => return false,
        }
        true
    }

    fn floor(&self, at: usize) -> usize {
        let mut at = at.min(self.text.len());
        while !self.text.is_char_boundary(at) {
            at -= 1;
        }
        at
    }

    fn before(&self, at: usize) -> usize {
        let last = self.text[..at].graphemes(true).next_back();
        at - last.map_or(0, str::len)
    }

    fn after(&self, at: usize) -> usize {
        let next = self.text[at..].graphemes(true).next();
        at + next.map_or(0, str::len)
    }

    fn word_before(&self, at: usize) -> usize {
        let mut words = self.text[..at].split_word_bound_indices().rev();
        words
            .find(|(_, w)| w.chars().any(char::is_alphanumeric))
            .map_or(0, |(start, _)| start)
    }

    fn word_after(&self, at: usize) -> usize {
        let mut words = self.text[at..].split_word_bound_indices();
        words
            .find(|(_, w)| w.chars().any(char::is_alphanumeric))
            .map_or(self.text.len(), |(start, w)| at + start + w.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Modifiers = Modifiers {
        ctrl: false,
        shift: false,
        alt: false,
        meta: false,
    };

    #[test]
    fn typing_replaces_the_name_but_not_the_extension() {
        let mut field = TextField::new("Document1.docx");
        field.select_stem();
        assert_eq!(field.selected_text(), "Document1");
        field.insert("Bericht für\nMärz");
        assert_eq!(field.text(), "Bericht fürMärz.docx");
        assert!(field.press(UiKey::Backspace, PLAIN));
        assert_eq!(field.text(), "Bericht fürMär.docx");
        assert!(!field.press(UiKey::Enter, PLAIN));
    }

    #[test]
    fn the_cursor_moves_by_letters_and_words() {
        let shift = Modifiers {
            shift: true,
            ..PLAIN
        };
        let ctrl = Modifiers {
            ctrl: true,
            ..PLAIN
        };
        let mut field = TextField::new("one e\u{301}te two");
        field.press(UiKey::Left, ctrl);
        assert_eq!(field.cursor(), "one e\u{301}te ".len());
        field.press(UiKey::Left, ctrl);
        field.press(UiKey::Right, shift);
        assert_eq!(
            field.selected_text(),
            "e\u{301}",
            "an accent stays with its letter"
        );
        field.press(UiKey::Delete, PLAIN);
        assert_eq!(field.text(), "one te two");
        field.press(UiKey::Home, PLAIN);
        field.press(UiKey::Delete, ctrl);
        assert_eq!(field.text(), " te two");
        field.press(UiKey::Char('a'), ctrl);
        field.press(UiKey::Char('x'), PLAIN);
        assert_eq!(field.text(), "x");
        field.select_word_at(0);
        assert_eq!(field.selected_text(), "x");
        field.press(UiKey::Delete, PLAIN);
        for key in [UiKey::Left, UiKey::Right, UiKey::Backspace, UiKey::Delete] {
            assert!(field.press(key, ctrl) && field.text().is_empty());
        }
    }

    #[test]
    fn lines_can_be_typed() {
        let mut field = TextField::with_lines("Ann\r\nMain Street");
        field.select_all();
        field.insert("Ann\r\nMain Street");
        field.press(UiKey::Enter, PLAIN);
        field.insert("Rome");
        assert_eq!(field.text(), "Ann\nMain Street\nRome");
        field.press(UiKey::Up, PLAIN);
        field.insert("*");
        field.press(UiKey::Up, PLAIN);
        field.press(UiKey::Home, PLAIN);
        field.insert("*");
        assert_eq!(field.text(), "*Ann\nMain* Street\nRome");
        assert_eq!(field.line(1), (5, "Main* Street"));
    }
}
