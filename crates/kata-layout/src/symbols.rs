//! Characters of the symbol fonts of Windows. Text stores only their place in the font, so without
//! that font they are drawn as the same signs of Unicode.

/// The signs of the font Symbol from 0x21 to 0x7E and from 0xA0 to 0xFE.
const SYMBOL: [&str; 2] = [
    "!∀#∃%&∋()∗+,−./0123456789:;<=>?≅ΑΒΧΔΕΦΓΗΙϑΚΛΜΝΟΠΘΡΣΤΥςΩΞΨΖ[∴]⊥_‾αβχδεφγηιϕκλμνοπθρστυϖωξψζ{|}∼",
    "€ϒ′≤⁄∞ƒ♣♦♥♠↔←↑→↓°±″≥×∝∂•÷≠≡≈…⏐⎯↵ℵℑℜ℘⊗⊕∅∩∪⊃⊇⊄⊂⊆∈∉∠∇®©™∏√⋅¬∧∨⇔⇐⇑⇒⇓◊〈®©™∑⎛⎜⎝⎡⎢⎣⎧⎨⎩⎪\u{F0F0}〉∫⌠⎮⌡⎞⎟⎠⎤⎥⎦⎫⎬⎭",
];

const WINGDINGS: [&str; 2] = [
    "✏✂✁👓🕭🕮🕯☎✆✉🖃📪📫📬📭📁📂📄🗏🗐🗄⌛🖮🖰🖲🖳🖴💾🖬✇✍🖎✌👌👍👎☜☞☝☟🖐☺😐☹💣☠🏳🏱✈☼💧❄🕆✞🕈✠✡☪☯ॐ☸♈♉♊♋♌♍♎♏♐♑♒♓🙰🙵●❍■□❐❑❒⬧⧫◆❖⬥⌧⍓⌘❀✿❝❞",
    "·○🞆🞈◉◎🔿▪□✦✦★✶✴✹✵⯐⌖⟡⌑⯑✪✰🕐🕑🕒🕓🕔🕕🕖🕗🕘🕙🕚🕛⮰⮱⮲⮳⮴⮵⮶⮷🙪🙫🙕🙔🙗🙖🙐🙑🙒🙓⌫⌦⮘➢⮙⮛⮈➲⮉⮋←→↑↓↖↗↙↘🡸➔🡹🡻🡼🡽🡿🡾⇦⇨⇧⇩⬄⇳⬀⬁⬃⬂▭▫✗✓☒☑",
];

/// The numbers in circles and the ornaments of Wingdings from 0x80 to 0x9F.
const WINGDINGS_NUMBERS: &str = "⓪①②③④⑤⑥⑦⑧⑨⑩⓿❶❷❸❹❺❻❼❽❾❿🙢🙠🙡🙣🙞🙜🙝🙟·•";

const OTHERS: [(&str, &[(u8, char)]); 3] = [
    (
        "wingdings 2",
        &[
            (0x4F, '✗'),
            (0x50, '✓'),
            (0x51, '☒'),
            (0x52, '☑'),
            (0x53, '☒'),
            (0x54, '☒'),
            (0x97, '●'),
            (0x98, '●'),
            (0xA2, '■'),
            (0xA3, '□'),
            (0xAE, '◆'),
        ],
    ),
    (
        "wingdings 3",
        &[
            (0x70, '▲'),
            (0x71, '▼'),
            (0x74, '◀'),
            (0x75, '▶'),
            (0x7C, '◀'),
            (0x7D, '▶'),
            (0x7E, '◀'),
        ],
    ),
    (
        "webdings",
        &[
            (0x33, '◀'),
            (0x34, '▶'),
            (0x35, '▲'),
            (0x36, '▼'),
            (0x59, '♥'),
            (0x61, '✓'),
            (0x63, '□'),
            (0x67, '■'),
            (0x6E, '●'),
            (0x72, '✗'),
        ],
    ),
];

/// Whether `family` is a font that has signs in the places of letters.
pub(crate) fn has_signs(family: &str) -> bool {
    let name = family.trim().to_lowercase();
    matches!(name.as_str(), "symbol" | "wingdings") || OTHERS.iter().any(|(f, _)| *f == name)
}

/// The sign that `c` stands for in `family`, if it is known.
pub(crate) fn in_unicode(family: &str, c: char) -> Option<char> {
    let place = match c as u32 {
        n @ 0x21..=0xFF => n,
        n @ 0xF021..=0xF0FF => n - 0xF000,
        _ => return None,
    };
    let place = u8::try_from(place).ok()?;
    let name = family.trim().to_lowercase();
    let find = |[low, high]: [&str; 2]| match place {
        0x21..=0x7E => low.chars().nth(usize::from(place - 0x21)),
        0xA0.. => high.chars().nth(usize::from(place - 0xA0)),
        _ => None,
    };
    match name.as_str() {
        "symbol" => find(SYMBOL),
        "wingdings" if (0x80..0xA0).contains(&place) => {
            WINGDINGS_NUMBERS.chars().nth(usize::from(place - 0x80))
        }
        "wingdings" => find(WINGDINGS),
        _ => {
            let (_, signs) = OTHERS.iter().find(|(f, _)| *f == name)?;
            let found = signs.iter().find(|(n, _)| *n == place)?;
            Some(found.1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_are_in_their_places() {
        for (family, code, sign) in [
            ("Symbol", '\u{F061}', 'α'),
            ("Symbol", '\u{F06D}', 'μ'),
            ("Symbol", '\u{F07A}', 'ζ'),
            ("Symbol", '\u{F0B7}', '•'),
            ("Symbol", '\u{F0D2}', '®'),
            ("Symbol", '\u{F0E2}', '®'),
            ("Symbol", '\u{F0E5}', '∑'),
            ("Symbol", '\u{F0F2}', '∫'),
            ("Symbol", '\u{F0FE}', '⎭'),
            ("Symbol", 'p', 'π'),
            ("Wingdings", '\u{F04A}', '☺'),
            ("Wingdings", '\u{F06C}', '●'),
            ("Wingdings", '\u{F07E}', '❞'),
            ("Wingdings", '\u{F08C}', '❶'),
            ("wingdings", '\u{F0A7}', '▪'),
            ("Wingdings", '\u{F0D8}', '➢'),
            ("Wingdings", '\u{F0E0}', '→'),
            ("Wingdings", '\u{F0FC}', '✓'),
            ("Wingdings", '\u{F0FE}', '☑'),
            ("Wingdings 2", '\u{F050}', '✓'),
        ] {
            assert_eq!(in_unicode(family, code), Some(sign), "{family} {code:?}");
        }
        assert_eq!(in_unicode("Arial", 'a'), None);
        assert_eq!(in_unicode("Symbol", ' '), None);
        assert!(has_signs("Webdings") && !has_signs("Times New Roman"));
    }
}
