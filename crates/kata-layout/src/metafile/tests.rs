//! Small pictures, made call by call.

use kata_model::{ImageCrop, ObjectTransform};
use kata_primitives::{RectTwip, Twip};

use super::{is_enhanced, is_metafile, metafile_commands, metafile_size, picture_bytes};
use crate::display::DrawCommand;
use crate::fonts::FontDatabase;

fn words(all: &[i32]) -> Vec<u8> {
    all.iter().flat_map(|v| (*v as i16).to_le_bytes()).collect()
}

fn call(out: &mut Vec<u8>, kind: u16, rest: &[u8]) {
    out.extend((3 + rest.len() as u32 / 2).to_le_bytes());
    out.extend(kind.to_le_bytes());
    out.extend(rest);
}

/// An inch wide and half an inch high: a red box and a word.
fn old_kind() -> Vec<u8> {
    let mut b = 0x9AC6_CDD7_u32.to_le_bytes().to_vec();
    b.extend(words(&[0, 0, 0, 1440, 720, 1440, 0, 0, 0]));
    b.extend(words(&[1, 9, 0x300, 0, 0, 4, 0, 0, 0]));
    call(&mut b, 0x0102, &words(&[1]));
    call(&mut b, 0x020B, &words(&[0, 0]));
    call(&mut b, 0x020C, &words(&[720, 1440]));
    call(&mut b, 0x02FC, &words(&[0, 255, 0, 0]));
    call(&mut b, 0x012D, &words(&[0]));
    call(&mut b, 0x041B, &words(&[360, 720, 0, 0]));
    let mut text = words(&[4]);
    text.extend(b"Word");
    text.extend(words(&[400, 100]));
    call(&mut b, 0x0521, &text);
    call(&mut b, 0, &[]);
    b
}

/// The same box as an enhanced file.
fn new_kind() -> Vec<u8> {
    let record = |kind: u32, rest: &[i32]| -> Vec<u8> {
        let mut out = kind.to_le_bytes().to_vec();
        out.extend((8 + rest.len() as u32 * 4).to_le_bytes());
        out.extend(rest.iter().flat_map(|v| v.to_le_bytes()));
        out
    };
    let head = [
        0,
        0,
        100,
        50,
        0,
        0,
        2540,
        1270,
        0x464D_4520,
        0x1_0000,
        0,
        5,
        1,
        0,
        0,
        0,
        100,
        50,
        25,
        13,
    ];
    let mut b = record(1, &head);
    b.extend(record(39, &[1, 0, 255, 0]));
    b.extend(record(37, &[1]));
    b.extend(record(43, &[0, 0, 50, 25]));
    b.extend(record(14, &[0, 0, 20]));
    b
}

fn drawn(bytes: &[u8]) -> Vec<DrawCommand> {
    let rect = RectTwip::new(Twip(100), Twip(200), Twip(2880), Twip(1440));
    let fonts = FontDatabase::deterministic();
    let (crop, turn) = (ImageCrop::default(), ObjectTransform::default());
    metafile_commands(bytes, "a.wmf", &fonts, rect, crop, turn)
}

fn filled(commands: &[DrawCommand]) -> usize {
    let is_filled = |c: &&DrawCommand| {
        matches!(
            c,
            DrawCommand::DrawPath { stroke: None, .. } | DrawCommand::FillRect { .. }
        )
    };
    commands.iter().filter(is_filled).count()
}

#[test]
fn both_kinds_are_known_and_tell_their_size() {
    let (old, new) = (old_kind(), new_kind());
    assert!(is_metafile(&old) && !is_enhanced(&old));
    assert!(is_metafile(&new) && is_enhanced(&new));
    assert_eq!(metafile_size(&old), Some((Twip(1440), Twip(720))));
    assert_eq!(metafile_size(&new), Some((Twip(1440), Twip(720))));
    assert!(!is_metafile(b"\x89PNG\r\n\x1a\n and so on"));
}

#[test]
fn boxes_and_words_are_drawn() {
    let commands = drawn(&old_kind());
    assert_eq!(filled(&commands), 1);
    let is_word =
        |c: &DrawCommand| matches!(c, DrawCommand::DrawGlyphRun { text, .. } if text == "Word");
    assert!(commands.iter().any(is_word), "{commands:?}");
    assert_eq!(filled(&drawn(&new_kind())), 1);
}

#[test]
fn what_is_pushed_is_popped() {
    for bytes in [old_kind(), new_kind()] {
        for len in 0..bytes.len() {
            let mut open = 0;
            for c in drawn(&bytes[..len]) {
                match c {
                    DrawCommand::PushClip(_) | DrawCommand::PushClipPath(_) => open += 1,
                    DrawCommand::PopClip => open -= 1,
                    _ => {}
                }
                assert!(open >= 0);
            }
            assert_eq!(open, 0);
        }
    }
}

#[test]
fn a_file_without_such_a_bitmap_gives_none() {
    let old = old_kind();
    assert!(picture_bytes("a.wmf#3c", &old).is_none());
    assert_eq!(picture_bytes("a.wmf", &old).unwrap().len(), old.len());
}
