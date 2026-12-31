//! The parts of a `.doc` file: where its text is, and which formats belong to it.

use std::collections::BTreeMap;

use super::bytes::{Places, i16_at, u8_at, u16_at, u32_at};
use super::format::{Change, changes};
use super::older::{Older, Span};
use super::stream;

/// Lists in the table stream, by their place at the start of the file.
#[derive(Copy, Clone)]
pub(super) enum Table {
    Styles = 1,
    FootnoteRefs = 2,
    FootnoteText = 3,
    CommentRefs = 4,
    CommentText = 5,
    Sections = 6,
    Headers = 11,
    Characters = 12,
    Paragraphs = 13,
    Fonts = 15,
    BookmarkNames = 21,
    BookmarkStarts = 22,
    BookmarkEnds = 23,
    Settings = 31,
    Pieces = 33,
    CommentAuthors = 36,
    CommentMarkNames = 37,
    Objects = 40,
    HeaderObjects = 41,
    CommentMarkStarts = 42,
    CommentMarkEnds = 43,
    EndnoteRefs = 46,
    EndnoteText = 47,
    Drawings = 50,
    ChangeAuthors = 51,
    BoxText = 56,
    HeaderBoxText = 58,
    Lists = 73,
    ListUses = 74,
    CommentDates = 112,
}

/// A stretch of text that is stored in one place.
struct Piece {
    start: usize,
    end: usize,
    /// First byte in the main stream.
    at: usize,
    /// One byte for each character.
    narrow: bool,
    prm: u16,
}

/// Formats for a range of bytes of the text.
struct Formatted<'a> {
    from: u32,
    to: u32,
    style: u16,
    changes: &'a [u8],
}

/// A stretch of text in one format.
pub(super) struct Run<'a> {
    pub start: usize,
    pub end: usize,
    pub changes: &'a [u8],
    /// What a quick save put on top.
    pub later: Vec<Change<'a>>,
}

/// A paragraph with its mark.
pub(super) struct Para<'a> {
    pub start: usize,
    /// After the mark
    pub end: usize,
    pub style: u16,
    pub changes: &'a [u8],
    pub later: Vec<Change<'a>>,
}

pub(super) struct File<'a> {
    pub main: &'a [u8],
    pub table: &'a [u8],
    /// Pictures and similar
    pub data: &'a [u8],
    /// The text of all parts, one after the other.
    pub text: Vec<u16>,
    pieces: Vec<Piece>,
    quick: Vec<&'a [u8]>,
    characters: Vec<Formatted<'a>>,
    paragraphs: Vec<Formatted<'a>>,
    /// How to read text of one byte a letter, by the first byte of each stretch.
    scripts: &'a [(u32, &'static encoding_rs::Encoding)],
}

/// The parts of the text, in the order in which they are stored.
#[derive(Copy, Clone, PartialEq, Eq)]
pub(super) enum Part {
    Body = 0,
    Footnotes = 1,
    Headers = 2,
    Comments = 4,
    Endnotes = 5,
    Boxes = 6,
    HeaderBoxes = 7,
}

impl<'a> File<'a> {
    /// `None` if there is no text that this can read, as in files from before Word 97.
    pub fn read(streams: &'a BTreeMap<String, Vec<u8>>) -> Option<Self> {
        let main = stream(streams, "WordDocument")?;
        if u16_at(main, 0)? != 0xA5EC || u16_at(main, 2)? < 0x00C1 {
            return None;
        }
        let flags = u16_at(main, 0x0A)?;
        let name = if flags & 0x0200 == 0 {
            "0Table"
        } else {
            "1Table"
        };
        let mut file = Self {
            main,
            table: stream(streams, name)?,
            data: stream(streams, "Data").unwrap_or(&[]),
            text: Vec::new(),
            pieces: Vec::new(),
            quick: Vec::new(),
            characters: Vec::new(),
            paragraphs: Vec::new(),
            scripts: &[],
        };
        file.read_pieces()?;
        file.characters = file.formats(Table::Characters, false);
        file.paragraphs = file.formats(Table::Paragraphs, true);
        Some(file)
    }

    /// A file from before Word 97, after its translation.
    pub fn of_older(older: &'a Older) -> Option<Self> {
        let formats = |spans: &[Span]| {
            let format = |s: &Span| Formatted {
                from: s.from,
                to: s.to,
                style: s.style,
                changes: &older.codes[s.codes.clone()],
            };
            spans.iter().map(format).collect()
        };
        let mut file = Self {
            main: &older.main,
            table: &older.table,
            data: &older.data,
            text: Vec::new(),
            pieces: Vec::new(),
            quick: Vec::new(),
            characters: formats(&older.characters),
            paragraphs: formats(&older.paragraphs),
            scripts: &older.scripts,
        };
        file.read_pieces()?;
        Some(file)
    }

    /// Text of one byte a letter. `at` is where it is in the main stream.
    fn letters(&self, at: usize, bytes: &[u8]) -> Vec<u16> {
        if self.scripts.is_empty() {
            return super::decode_cp1252(bytes).encode_utf16().collect();
        }
        let mut out = Vec::with_capacity(bytes.len());
        for (n, byte) in bytes.iter().enumerate() {
            let place = (at + n) as u32;
            let script = self.scripts.partition_point(|(from, _)| *from <= place);
            let script = self.scripts.get(script.saturating_sub(1));
            let letter =
                script.map(|(_, s)| s.decode_without_bom_handling(std::slice::from_ref(byte)).0);
            // Each byte has to stay one letter, or all places after it would be wrong.
            let unit = letter.and_then(|l| l.encode_utf16().next());
            out.push(unit.unwrap_or(0x20));
        }
        out
    }

    pub fn list(&self, which: Table) -> &'a [u8] {
        let at = 0x9A + which as usize * 8;
        let known = usize::from(u16_at(self.main, 0x98).unwrap_or(0));
        if which as usize >= known.max(74) {
            return &[];
        }
        let place = u32_at(self.main, at).zip(u32_at(self.main, at + 4));
        let (from, len) = place.map_or((0, 0), |(a, b)| (a as usize, b as usize));
        self.table
            .get(from..from.saturating_add(len))
            .unwrap_or(&[])
    }

    /// Where a list starts, for those that go on after their end.
    pub fn after(&self, which: Table) -> &'a [u8] {
        let from = u32_at(self.main, 0x9A + which as usize * 8).unwrap_or(0) as usize;
        self.table.get(from..).unwrap_or(&[])
    }

    /// First and last place of a part in the text.
    pub fn part(&self, part: Part) -> (usize, usize) {
        let len = |n: usize| u32_at(self.main, 0x4C + n * 4).unwrap_or(0) as usize;
        if (0..8).all(|n| len(n) == 0) {
            // Some programs do not write how long the parts are: then all is the text itself.
            let end = if part as usize == 0 {
                self.text.len()
            } else {
                0
            };
            return (0, end);
        }
        let start: usize = (0..part as usize).map(len).sum();
        let end = (start + len(part as usize)).min(self.text.len());
        (start.min(end), end)
    }

    fn read_pieces(&mut self) -> Option<()> {
        let list = self.list(Table::Pieces);
        let mut at = 0;
        while u8_at(list, at)? == 1 {
            let size = usize::from(u16_at(list, at + 1)?);
            self.quick.push(list.get(at + 3..at + 3 + size)?);
            at += 3 + size;
        }
        if u8_at(list, at)? != 2 {
            return None;
        }
        let size = u32_at(list, at + 1)? as usize;
        let pieces = Places::read(list.get(at + 5..(at + 5).checked_add(size)?)?, 8);
        for n in 0..pieces.len() {
            let (start, end) = (pieces.at[n], pieces.at[n + 1]);
            let place = u32_at(pieces.record(n), 2)?;
            if end <= start || start != self.text.len() {
                continue;
            }
            let narrow = place & 0x4000_0000 != 0;
            let place = (place & 0x3FFF_FFFF) as usize;
            let at = if narrow { place / 2 } else { place };
            let count = end - start;
            let bytes = if narrow { count } else { count.checked_mul(2)? };
            let bytes = self.main.get(at..at.checked_add(bytes)?)?;
            if narrow {
                let letters = self.letters(at, bytes);
                self.text.extend(letters);
            } else {
                let units = bytes.as_chunks::<2>().0.iter();
                self.text.extend(units.map(|c| u16::from_le_bytes(*c)));
            }
            self.pieces.push(Piece {
                start,
                end,
                at,
                narrow,
                prm: u16_at(pieces.record(n), 6)?,
            });
        }
        (!self.pieces.is_empty()).then_some(())
    }

    fn formats(&self, which: Table, paragraphs: bool) -> Vec<Formatted<'a>> {
        let list = Places::read(self.list(which), 4);
        let mut out = Vec::new();
        for n in 0..list.len() {
            let page = u32_at(list.record(n), 0).unwrap_or(0) as usize & 0x003F_FFFF;
            let page = self.main.get(page * 512..page * 512 + 512);
            let Some(page) = page else {
                continue;
            };
            let count = usize::from(page[511]);
            for i in 0..count {
                let ends = u32_at(page, i * 4).zip(u32_at(page, i * 4 + 4));
                let Some((from, to)) = ends else {
                    break;
                };
                let size = if paragraphs { 13 } else { 1 };
                let at = (count + 1) * 4 + i * size;
                let at = usize::from(u8_at(page, at).unwrap_or(0)) * 2;
                let (mut style, mut changes): (u16, &[u8]) = (0, &[]);
                if at != 0 && paragraphs {
                    let first = usize::from(page[at]);
                    let (from, len) = if first == 0 {
                        let words = page.get(at + 1).copied().unwrap_or(0);
                        (at + 2, usize::from(words) * 2)
                    } else {
                        (at + 1, first * 2 - 1)
                    };
                    let all = page.get(from..(from + len).min(511)).unwrap_or(&[]);
                    style = u16_at(all, 0).unwrap_or(0);
                    changes = all.get(2..).unwrap_or(&[]);
                } else if at != 0 {
                    let len = usize::from(page[at]);
                    changes = page.get(at + 1..(at + 1 + len).min(511)).unwrap_or(&[]);
                }
                out.push(Formatted {
                    from,
                    to,
                    style,
                    changes,
                });
            }
        }
        out.sort_by_key(|f| f.from);
        out
    }

    fn later(&self, piece: &Piece) -> Vec<Change<'a>> {
        if piece.prm & 1 == 1 {
            let list = self.quick.get(usize::from(piece.prm >> 1));
            return list.map(|l| changes(l).collect()).unwrap_or_default();
        }
        Vec::new()
    }

    /// The runs between two places of the text.
    pub fn runs(&self, start: usize, end: usize) -> Vec<Run<'a>> {
        let mut out = Vec::new();
        let first = self.pieces.partition_point(|p| p.end <= start);
        for piece in &self.pieces[first..] {
            if piece.start >= end {
                break;
            }
            let width = if piece.narrow { 1 } else { 2 };
            let (mut at, to) = (piece.start.max(start), piece.end.min(end));
            while at < to {
                let byte = (piece.at + (at - piece.start) * width) as u32;
                let n = self.characters.partition_point(|f| f.to <= byte);
                let known = self.characters.get(n);
                let (changes, until) = match known {
                    Some(f) if f.from <= byte => (f.changes, f.to),
                    Some(f) => (&[][..], f.from),
                    None => (&[][..], u32::MAX),
                };
                let left = (until - byte) as usize;
                let next = to.min(at + left.div_ceil(width).max(1));
                out.push(Run {
                    start: at,
                    end: next,
                    changes,
                    later: self.later(piece),
                });
                at = next;
            }
        }
        out
    }

    /// The paragraphs between two places. `breaks` are the ends of sections, which end a paragraph
    /// too.
    pub fn paras(&self, start: usize, end: usize, breaks: &[usize]) -> Vec<Para<'a>> {
        let mut out = Vec::new();
        let mut from = start;
        for at in start..end {
            let ends = match self.text[at] {
                0x0D | 0x07 => true,
                0x0C => breaks.contains(&(at + 1)),
                _ => false,
            };
            if !ends && at + 1 < end {
                continue;
            }
            let piece = self.pieces.partition_point(|p| p.end <= at);
            let (mut style, mut changes, mut later): (_, &[u8], _) = (0, &[], Vec::new());
            if let Some(piece) = self.pieces.get(piece).filter(|p| p.start <= at) {
                let width = if piece.narrow { 1 } else { 2 };
                let byte = (piece.at + (at - piece.start) * width) as u32;
                let n = self.paragraphs.partition_point(|f| f.to <= byte);
                if let Some(f) = self.paragraphs.get(n).filter(|f| f.from <= byte) {
                    (style, changes) = (f.style, f.changes);
                }
                later = self.later(piece);
            }
            out.push(Para {
                start: from,
                end: at + 1,
                style,
                changes: self.long(changes),
                later,
            });
            from = at + 1;
        }
        out
    }

    /// Formats that are too long for their place are in the data stream.
    fn long(&self, list: &'a [u8]) -> &'a [u8] {
        let place = match u16_at(list, 0) {
            Some(0x6646 | 0x6645) => u32_at(list, 2),
            _ => None,
        };
        let found = place.and_then(|at| {
            let size = usize::try_from(i16_at(self.data, at as usize)?).ok()?;
            self.data.get(at as usize + 2..at as usize + 2 + size)
        });
        found.unwrap_or(list)
    }
}
