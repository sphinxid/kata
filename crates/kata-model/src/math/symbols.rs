//! Names and characters of the symbols in equations.

use std::collections::HashMap;
use std::sync::LazyLock;

/// A set of symbols as shown together. `-` stands for one without a name.
struct Set {
    title: &'static str,
    /// Name and character by turns.
    list: &'static str,
}

const SETS: &[Set] = &[
    Set {
        title: "Basic Math",
        list: "pm ± infty ∞ - = neq ≠ sim ~ times × div ÷ - ! propto ∝ - < ll ≪ - > gg ≫ le ≤ ge ≥ \
               mp ∓ cong ≅ approx ≈ equiv ≡ forall ∀ complement ∁ partial ∂ surd √ - ∛ - ∜ cup ∪ \
               cap ∩ emptyset ∅ - % degree ° - ℉ - ℃ Delta Δ nabla ∇ exists ∃ nexists ∄ in ∈ ni ∋ \
               leftarrow ← uparrow ↑ rightarrow → downarrow ↓ leftrightarrow ↔ therefore ∴ - + - − \
               neg ¬ alpha α beta β gamma γ delta δ varepsilon ε epsilon ϵ theta θ vartheta ϑ mu μ \
               pi π rho ρ sigma σ tau τ varphi φ omega ω ast ∗ bullet ∙ vdots ⋮ cdots ⋯ - ⋰ ddots ⋱ \
               aleph ℵ beth ℶ blacksquare ∎",
    },
    Set {
        title: "Lowercase Greek Letters",
        list: "alpha α beta β gamma γ delta δ varepsilon ε epsilon ϵ zeta ζ eta η theta θ \
               vartheta ϑ iota ι kappa κ lambda λ mu μ nu ν xi ξ - ο pi π varpi ϖ rho ρ varrho ϱ \
               sigma σ varsigma ς tau τ upsilon υ varphi φ phi ϕ chi χ psi ψ omega ω",
    },
    Set {
        title: "Uppercase Greek Letters",
        list: "- Α - Β Gamma Γ Delta Δ - Ε - Ζ - Η Theta Θ - Ι - Κ Lambda Λ - Μ - Ν Xi Ξ - Ο Pi Π \
               - Ρ Sigma Σ - Τ Upsilon Υ Phi Φ - Χ Psi Ψ Omega Ω",
    },
    Set {
        title: "Letter-Like Symbols",
        list: "forall ∀ complement ∁ doubleC ℂ partial ∂ eth ð - ℇ - Ϝ Finv Ⅎ - ℊ - ℋ - ℌ hbar ℏ \
               - ℩ imath ı jmath ȷ - ϰ - ℒ ell ℓ doubleN ℕ wp ℘ doubleQ ℚ - ℛ Re ℜ Im ℑ doubleR ℝ \
               doubleZ ℤ - ℧ - Å - ℬ - ℰ exists ∃ nexists ∄ - ℱ - ℳ - ℴ aleph ℵ beth ℶ gimel ℷ \
               daleth ℸ",
    },
    Set {
        title: "Common Binary Operators",
        list: "- + - − div ÷ times × pm ± mp ∓ propto ∝ - / ast ∗ circ ∘ bullet ∙ cdot ⋅ cap ∩ cup ∪ \
               uplus ⊎ sqcap ⊓ sqcup ⊔ wedge ∧ vee ∨",
    },
    Set {
        title: "Common Relational Operators",
        list: "- = neq ≠ - < - > le ≤ ge ≥ nless ≮ nleq ≰ ngtr ≯ ngeq ≱ equiv ≡ sim ∼ simeq ≃ \
               approx ≈ cong ≅ nequiv ≢ nsimeq ≄ napprox ≉ ncong ≇ propto ∝ ll ≪ gg ≫ in ∈ ni ∋ \
               notin ∉ subset ⊂ supset ⊃ subseteq ⊆ supseteq ⊇ prec ≺ succ ≻ preceq ≼ succeq ≽ \
               sqsubset ⊏ sqsupset ⊐ sqsubseteq ⊑ sqsupseteq ⊒ parallel ∥ perp ⊥ vdash ⊢ dashv ⊣ \
               bowtie ⋈ asymp ≍",
    },
    Set {
        title: "Basic N-ary Operators",
        list: "sum ∑ int ∫ iint ∬ iiint ∭ oint ∮ oiint ∯ oiiint ∰ - ∱ - ∲ - ∳ prod ∏ coprod ∐ \
               bigcup ⋃ bigcap ⋂ bigvee ⋁ bigwedge ⋀ bigodot ⨀ bigotimes ⨂ bigoplus ⨁ biguplus ⨄",
    },
    Set {
        title: "Advanced Binary Operators",
        list: "dotplus ∔ - ∸ setminus ∖ Cap ⋒ Cup ⋓ boxminus ⊟ boxtimes ⊠ boxdot ⊡ boxplus ⊞ \
               divideontimes ⋇ ltimes ⋉ rtimes ⋊ leftthreetimes ⋋ rightthreetimes ⋌ curlywedge ⋏ \
               curlyvee ⋎ circleddash ⊝ intercal ⊺ oplus ⊕ ominus ⊖ otimes ⊗ oslash ⊘ odot ⊙ \
               circledast ⊛ circledcirc ⊚ dagger † ddagger ‡ star ⋆ diamond ⋄ wr ≀ amalg ⨿",
    },
    Set {
        title: "Advanced Relational Operators",
        list: "because ∵ leqq ≦ geqq ≧ lesssim ≲ gtrsim ≳ lessdot ⋖ gtrdot ⋗ lessgtr ≶ gtrless ≷ \
               lesseqgtr ⋚ gtreqless ⋛ doteqdot ≑ fallingdotseq ≒ risingdotseq ≓ backsim ∽ \
               approxeq ≊ backsimeq ⋍ preccurlyeq ≼ succcurlyeq ≽ curlyeqprec ⋞ curlyeqsucc ⋟ \
               precsim ≾ succsim ≿ eqcirc ≖ circeq ≗ triangleeq ≜ bumpeq ≏ Bumpeq ≎ between ≬ \
               pitchfork ⋔ vDash ⊨ Vdash ⊩ Vvdash ⊪ Subset ⋐ Supset ⋑ vartriangleleft ⊲ \
               vartriangleright ⊳ trianglelefteq ⊴ trianglerighteq ⊵ models ⊧ doteq ≐ lll ⋘ ggg ⋙",
    },
    Set {
        title: "Arrows",
        list: "leftarrow ← rightarrow → uparrow ↑ downarrow ↓ leftrightarrow ↔ updownarrow ↕ \
               Leftarrow ⇐ Rightarrow ⇒ Uparrow ⇑ Downarrow ⇓ Leftrightarrow ⇔ Updownarrow ⇕ \
               longleftarrow ⟵ longrightarrow ⟶ longleftrightarrow ⟷ Longleftarrow ⟸ \
               Longrightarrow ⟹ Longleftrightarrow ⟺ nearrow ↗ nwarrow ↖ searrow ↘ swarrow ↙ \
               nleftarrow ↚ nrightarrow ↛ nleftrightarrow ↮ nLeftarrow ⇍ nRightarrow ⇏ \
               nLeftrightarrow ⇎ dashleftarrow ⇠ dashrightarrow ⇢ mapsto ↦ longmapsto ⟼ \
               hookleftarrow ↩ hookrightarrow ↪ looparrowleft ↫ looparrowright ↬ \
               leftharpoonup ↼ leftharpoondown ↽ rightharpoonup ⇀ rightharpoondown ⇁ \
               upharpoonleft ↿ upharpoonright ↾ downharpoonleft ⇃ downharpoonright ⇂ \
               leftrightharpoons ⇋ rightleftharpoons ⇌ leftleftarrows ⇇ rightrightarrows ⇉ \
               upuparrows ⇈ downdownarrows ⇊ leftrightarrows ⇆ rightleftarrows ⇄ Lsh ↰ Rsh ↱ \
               leftsquigarrow ⇜ rightsquigarrow ⇝ twoheadleftarrow ↞ twoheadrightarrow ↠ \
               leftarrowtail ↢ rightarrowtail ↣ Lleftarrow ⇚ Rrightarrow ⇛ curvearrowleft ↶ \
               curvearrowright ↷ circlearrowleft ↺ circlearrowright ↻ multimap ⊸",
    },
    Set {
        title: "Negated Relations",
        list: "neq ≠ nless ≮ ngtr ≯ nleq ≰ ngeq ≱ nequiv ≢ nsim ≁ nsimeq ≄ napprox ≉ ncong ≇ \
               - ≭ lneqq ≨ gneqq ≩ nprec ⊀ nsucc ⊁ npreceq ⋠ nsucceq ⋡ notin ∉ - ∌ nsubset ⊄ \
               nsupset ⊅ nsubseteq ⊈ nsupseteq ⊉ subsetneq ⊊ supsetneq ⊋ - ⋢ - ⋣ lnsim ⋦ gnsim ⋧ \
               precnsim ⋨ succnsim ⋩ ntriangleleft ⋪ ntriangleright ⋫ ntrianglelefteq ⋬ \
               ntrianglerighteq ⋭ nmid ∤ nparallel ∦ nvdash ⊬ nvDash ⊭ nVdash ⊮ nVDash ⊯ nexists ∄",
    },
    Set {
        title: "Scripts",
        list: "- 𝒜 - ℬ - 𝒞 - 𝒟 - ℰ - ℱ - 𝒢 - ℋ - ℐ - 𝒥 - 𝒦 - ℒ - ℳ - 𝒩 - 𝒪 - 𝒫 - 𝒬 - ℛ - 𝒮 - 𝒯 \
               - 𝒰 - 𝒱 - 𝒲 - 𝒳 - 𝒴 - 𝒵",
    },
    Set {
        title: "Frakturs",
        list: "- 𝔄 - 𝔅 - ℭ - 𝔇 - 𝔈 - 𝔉 - 𝔊 - ℌ - ℑ - 𝔍 - 𝔎 - 𝔏 - 𝔐 - 𝔑 - 𝔒 - 𝔓 - 𝔔 - ℜ - 𝔖 - 𝔗 \
               - 𝔘 - 𝔙 - 𝔚 - 𝔛 - 𝔜 - ℨ",
    },
    Set {
        title: "Double-Struck",
        list: "- 𝔸 - 𝔹 - ℂ - 𝔻 - 𝔼 - 𝔽 - 𝔾 - ℍ - 𝕀 - 𝕁 - 𝕂 - 𝕃 - 𝕄 - ℕ - 𝕆 - ℙ - ℚ - ℝ - 𝕊 - 𝕋 \
               - 𝕌 - 𝕍 - 𝕎 - 𝕏 - 𝕐 - ℤ",
    },
    Set {
        title: "Geometry",
        list: "- ∟ angle ∠ measuredangle ∡ sphericalangle ∢ - ⊾ - ⊿ - ⋕ perp ⊥ nmid ∤ parallel ∥ \
               nparallel ∦ - ∶ - ∷ therefore ∴ because ∵ blacksquare ∎",
    },
];

/// Other names of symbols, and those of characters that are in no set.
const MORE: &str = "ne ≠ leq ≤ geq ≥ to → gets ← land ∧ lor ∨ lnot ¬ ldots … dots … prime ′ \
                    dprime ″ varnothing ∅ owns ∋ iff ⇔ implies ⇒ mid ∣ colon : lbrace { rbrace } \
                    lbrack [ rbrack ] vert | Vert ‖ langle ⟨ rangle ⟩ lceil ⌈ rceil ⌉ lfloor ⌊ \
                    rfloor ⌋ quad \u{2003} thinsp \u{2009} medsp \u{205f} thicksp \u{2005} \
                    ensp \u{2002} emsp \u{2003} hairsp \u{200a} zwsp \u{200b} nbsp \u{a0} \
                    inc ∆ Box □ clubsuit ♣ diamondsuit ♦ heartsuit ♥ spadesuit ♠ bigcirc ○ \
                    triangle △ top ⊤ bot ⊥ checkmark ✓ pounds £ euro € backslash \\ S § P ¶ copyright ©";

/// Names that stand for how something is built when typing in the Unicode format.
const BUILDING: &[(&str, char)] = &[
    ("sqrt", '√'),
    ("cbrt", '∛'),
    ("qdrt", '∜'),
    ("matrix", '■'),
    ("eqarray", '█'),
    ("of", '▒'),
    ("naryand", '▒'),
    ("funcapply", '\u{2061}'),
    ("below", '┬'),
    ("above", '┴'),
    ("over", '/'),
    ("atop", '¦'),
    ("ldiv", '∕'),
    ("sdiv", '⁄'),
    ("rect", '▭'),
    ("open", '├'),
    ("close", '┤'),
    ("begin", '〖'),
    ("end", '〗'),
    ("overbar", '¯'),
    ("underbar", '▁'),
    ("overbrace", '⏞'),
    ("underbrace", '⏟'),
    ("overparen", '⏜'),
    ("underparen", '⏝'),
    ("overbracket", '⎴'),
    ("underbracket", '⎵'),
    ("hat", '\u{302}'),
    ("check", '\u{30c}'),
    ("tilde", '\u{303}'),
    ("acute", '\u{301}'),
    ("grave", '\u{300}'),
    ("dot", '\u{307}'),
    ("ddot", '\u{308}'),
    ("dddot", '\u{20db}'),
    ("breve", '\u{306}'),
    ("bar", '\u{305}'),
    ("vec", '\u{20d7}'),
    ("hvec", '\u{20d1}'),
    ("tvec", '\u{20e1}'),
    ("lvec", '\u{20d6}'),
];

fn pairs(list: &'static str) -> impl Iterator<Item = (&'static str, &'static str)> {
    // Not `split_whitespace`: some of the characters are spaces.
    let mut words = list.split([' ', '\n']).filter(|w| !w.is_empty());
    std::iter::from_fn(move || Some((words.next()?, words.next()?)))
}

/// All sets of symbols: title, and name and character of each. A name can be empty.
pub fn symbol_sets() -> impl Iterator<Item = (&'static str, Vec<(&'static str, &'static str)>)> {
    SETS.iter().map(|set| {
        let named = pairs(set.list).map(|(name, c)| (if name == "-" { "" } else { name }, c));
        (set.title, named.collect())
    })
}

static BY_NAME: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
    let sets = SETS.iter().flat_map(|s| pairs(s.list));
    let mut all: HashMap<_, _> = sets.filter(|(name, _)| *name != "-").collect();
    all.extend(pairs(MORE));
    // `~` looks like a letter in a set for quick use only.
    all.insert("sim", "∼");
    all
});

static BY_CHAR: LazyLock<HashMap<char, &'static str>> = LazyLock::new(|| {
    let mut all = HashMap::new();
    let sets = SETS.iter().flat_map(|s| pairs(s.list));
    for (name, c) in pairs(MORE).chain(sets) {
        let c = c.chars().next().unwrap_or(' ');
        // The names of Word that LaTeX does not know are only read.
        if name != "-" && !c.is_ascii() && !name.starts_with("double") && name != "degree" {
            all.insert(c, name);
        }
    }
    all.insert('≠', "neq");
    all.insert('→', "to");
    all.insert('∅', "emptyset");
    all.insert('⊥', "perp");
    all
});

/// The character with this name.
pub fn symbol(name: &str) -> Option<&'static str> {
    BY_NAME.get(name).copied()
}

pub(super) fn name_of(symbol: char) -> Option<&'static str> {
    BY_CHAR.get(&symbol).copied()
}

/// What `\name` stands for when an equation is typed in the Unicode format.
pub(super) fn typed_symbol(name: &str) -> Option<String> {
    let building = BUILDING.iter().find(|(n, _)| *n == name);
    building
        .map(|(_, c)| c.to_string())
        .or_else(|| symbol(name).map(str::to_string))
}

/// Functions with upright names. `true`: something under the name belongs to it.
pub(super) const FUNCTIONS: &[(&str, bool)] = &[
    ("sin", false),
    ("cos", false),
    ("tan", false),
    ("csc", false),
    ("sec", false),
    ("cot", false),
    ("sinh", false),
    ("cosh", false),
    ("tanh", false),
    ("csch", false),
    ("sech", false),
    ("coth", false),
    ("arcsin", false),
    ("arccos", false),
    ("arctan", false),
    ("arccsc", false),
    ("arcsec", false),
    ("arccot", false),
    ("log", false),
    ("ln", false),
    ("lg", false),
    ("exp", false),
    ("arg", false),
    ("deg", false),
    ("dim", false),
    ("ker", false),
    ("hom", false),
    ("lim", true),
    ("limsup", true),
    ("liminf", true),
    ("max", true),
    ("min", true),
    ("sup", true),
    ("inf", true),
    ("det", true),
    ("gcd", true),
    ("Pr", true),
];

pub(super) fn is_function(name: &str) -> Option<bool> {
    let found = FUNCTIONS.iter().find(|(n, _)| *n == name);
    found.map(|(_, under)| *under)
}

/// Whether this is a large operator with limits, and whether they are above and below it.
pub fn large_operator(c: char) -> Option<bool> {
    match c {
        '∑' | '∏' | '∐' | '⋃' | '⋂' | '⋁' | '⋀' | '⨀' | '⨂' | '⨁' | '⨄' => {
            Some(true)
        }
        '∫' | '∬' | '∭' | '∮' | '∯' | '∰' | '∱' | '∲' | '∳' => Some(false),
        _ => None,
    }
}

/// Accents: the name in LaTeX and the character put over what is under it.
pub(super) const ACCENTS: &[(&str, &str)] = &[
    ("hat", "\u{302}"),
    ("widehat", "\u{302}"),
    ("check", "\u{30c}"),
    ("tilde", "\u{303}"),
    ("widetilde", "\u{303}"),
    ("acute", "\u{301}"),
    ("grave", "\u{300}"),
    ("dot", "\u{307}"),
    ("ddot", "\u{308}"),
    ("dddot", "\u{20db}"),
    ("breve", "\u{306}"),
    ("bar", "\u{305}"),
    ("vec", "\u{20d7}"),
    ("overrightarrow", "\u{20d7}"),
    ("overleftarrow", "\u{20d6}"),
    ("overleftrightarrow", "\u{20e1}"),
    ("overrightharpoon", "\u{20d1}"),
    ("overleftharpoon", "\u{20d0}"),
];

/// Marks over or under a whole expression: name in LaTeX, character, whether it is above.
pub(super) const GROUP_MARKS: &[(&str, char, bool)] = &[
    ("overbrace", '⏞', true),
    ("underbrace", '⏟', false),
    ("overparen", '⏜', true),
    ("underparen", '⏝', false),
    ("overbracket", '⎴', true),
    ("underbracket", '⎵', false),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_symbol_is_one_character() {
        let mut count = 0;
        for (title, symbols) in symbol_sets() {
            for (name, c) in symbols {
                assert_eq!(c.chars().count(), 1, "{title}: {name} {c}");
                assert!(
                    name.chars().all(|c| c.is_ascii_alphabetic()),
                    "{title}: {name}"
                );
                count += 1;
            }
        }
        assert!(count > 450, "{count}");
        assert_eq!(symbol("alpha"), Some("α"));
        assert_eq!(symbol("quad"), Some("\u{2003}"));
        assert_eq!(name_of('≤'), Some("le"));
    }
}
