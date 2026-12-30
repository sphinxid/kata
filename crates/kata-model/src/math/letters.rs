//! Letters of equations in other shapes. Unicode has them as characters of their own.

use super::{Letters, MathLook};

/// Letters that were in Unicode before the block of mathematical letters was made.
const OLDER: &[(char, char)] = &[
    ('\u{1d455}', 'ℎ'),
    ('\u{1d49d}', 'ℬ'),
    ('\u{1d4a0}', 'ℰ'),
    ('\u{1d4a1}', 'ℱ'),
    ('\u{1d4a3}', 'ℋ'),
    ('\u{1d4a4}', 'ℐ'),
    ('\u{1d4a7}', 'ℒ'),
    ('\u{1d4a8}', 'ℳ'),
    ('\u{1d4ad}', 'ℛ'),
    ('\u{1d4ba}', 'ℯ'),
    ('\u{1d4bc}', 'ℊ'),
    ('\u{1d4c4}', 'ℴ'),
    ('\u{1d506}', 'ℭ'),
    ('\u{1d50b}', 'ℌ'),
    ('\u{1d50c}', 'ℑ'),
    ('\u{1d515}', 'ℜ'),
    ('\u{1d51d}', 'ℨ'),
    ('\u{1d53a}', 'ℂ'),
    ('\u{1d53f}', 'ℍ'),
    ('\u{1d545}', 'ℕ'),
    ('\u{1d547}', 'ℙ'),
    ('\u{1d548}', 'ℚ'),
    ('\u{1d549}', 'ℝ'),
    ('\u{1d551}', 'ℤ'),
];

/// First of the 52 letters of each kind.
const KINDS: &[(u32, Letters, bool, bool)] = &[
    // start, letters, bold, italic
    (0x1d400, Letters::Roman, true, false),
    (0x1d434, Letters::Roman, false, true),
    (0x1d468, Letters::Roman, true, true),
    (0x1d49c, Letters::Script, false, false),
    (0x1d4d0, Letters::Script, true, false),
    (0x1d504, Letters::Fraktur, false, false),
    (0x1d538, Letters::DoubleStruck, false, false),
    (0x1d56c, Letters::Fraktur, true, false),
    (0x1d5a0, Letters::Sans, false, false),
    (0x1d5d4, Letters::Sans, true, false),
    (0x1d670, Letters::Mono, false, false),
];

/// First digit of each kind.
const DIGITS: &[(u32, Letters, bool)] = &[
    (0x1d7ce, Letters::Roman, true),
    (0x1d7d8, Letters::DoubleStruck, false),
    (0x1d7e2, Letters::Sans, false),
    (0x1d7ec, Letters::Sans, true),
    (0x1d7f6, Letters::Mono, false),
];

/// The character of Unicode for a letter with this look, if there is one.
pub fn shaped_letter(c: char, look: MathLook) -> Option<char> {
    if look.normal {
        return None;
    }
    if c.is_ascii_digit() {
        let start = DIGITS
            .iter()
            .find(|(_, l, bold)| *l == look.letters && *bold == look.bold)?
            .0;
        return char::from_u32(start + (c as u32 - '0' as u32));
    }
    let place = match c {
        'A'..='Z' => c as u32 - 'A' as u32,
        'a'..='z' => c as u32 - 'a' as u32 + 26,
        _ => return None,
    };
    let italic = look.letters == Letters::Roman && !look.upright;
    let kinds = || KINDS.iter().filter(|k| k.1 == look.letters);
    let start = kinds()
        .find(|k| k.2 == look.bold && k.3 == italic)
        .or_else(|| kinds().find(|_| look.letters != Letters::Roman))?
        .0;
    let new = char::from_u32(start + place)?;
    let older = OLDER.iter().find(|(gap, _)| *gap == new);
    Some(older.map_or(new, |(_, c)| *c))
}

/// The plain letter and look of a character that is a letter in another shape.
pub fn plain_letter(c: char) -> Option<(char, MathLook)> {
    if c.is_ascii() {
        return None;
    }
    let new = OLDER.iter().find(|(_, old)| *old == c).map_or(c, |o| o.0) as u32;
    for (start, letters, bold) in DIGITS {
        if (*start..start + 10).contains(&new) {
            let look = MathLook {
                letters: *letters,
                bold: *bold,
                upright: true,
                normal: false,
            };
            return Some((char::from_u32('0' as u32 + new - start)?, look));
        }
    }
    let (start, letters, bold, italic) = KINDS.iter().find(|k| (k.0..k.0 + 52).contains(&new))?;
    let place = new - start;
    let first = if place < 26 {
        'A' as u32
    } else {
        'a' as u32 - 26
    };
    let look = MathLook {
        letters: *letters,
        bold: *bold,
        upright: *letters == Letters::Roman && !italic,
        normal: false,
    };
    Some((char::from_u32(first + place)?, look))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_come_back() {
        for (_, letters, bold, italic) in KINDS {
            let look = MathLook {
                letters: *letters,
                bold: *bold,
                upright: *letters == Letters::Roman && !italic,
                normal: false,
            };
            for c in ('A'..='Z').chain('a'..='z') {
                let shaped = shaped_letter(c, look).unwrap();
                assert_eq!(plain_letter(shaped), Some((c, look)), "{c} {shaped}");
            }
        }
    }
}
