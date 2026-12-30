//! Equations: their parts as Office stores them, the two ways to write them in a line, and how
//! they are edited in place.

mod change;
mod edit;
mod latex;
mod letters;
mod symbols;
mod unicode;

use serde::{Deserialize, Serialize};

pub use change::MathChange;
pub use edit::{MathCursor, MathEditor, Step as MathStep};
pub use letters::{plain_letter, shaped_letter};
pub use symbols::{large_operator, symbol, symbol_sets};

/// A row of an equation (`<m:oMath>`, or one part of a structure in it).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MathExpr {
    pub nodes: Vec<MathNode>,
}

/// How an equation is written as a line of text.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LinearFormat {
    /// `(a+b)/c`, as Word does it unless told otherwise.
    #[default]
    Unicode,
    /// `\frac{a+b}{c}`
    Latex,
}

/// Where an equation with a line of its own is.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MathAlign {
    /// Several lines are aligned with each other, and all of them are centered.
    #[default]
    CenterGroup,
    Center,
    Left,
    Right,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FracKind {
    #[default]
    Bar,
    /// With a slanted line.
    Skewed,
    /// In one line.
    Linear,
    /// One over the other without a line.
    NoBar,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Letters {
    #[default]
    Roman,
    Script,
    Fraktur,
    DoubleStruck,
    Sans,
    Mono,
}

/// How letters look that are not simply those of an equation.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MathLook {
    /// Words between the formulas, with the font of the text and spaces that count.
    pub normal: bool,
    pub bold: bool,
    /// Not italic, like the names of functions.
    pub upright: bool,
    pub letters: Letters,
}

impl MathLook {
    /// Names of functions.
    pub const UPRIGHT: Self = Self {
        normal: false,
        bold: false,
        upright: true,
        letters: Letters::Roman,
    };
    pub const NORMAL: Self = Self {
        normal: true,
        ..Self::UPRIGHT
    };
}

/// A part of an equation.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MathNode {
    /// Letters, digits and signs (`<m:r>`).
    Run(String),
    Styled {
        text: String,
        look: MathLook,
    },
    /// `<m:f>`
    Frac {
        num: MathExpr,
        den: MathExpr,
        kind: FracKind,
    },
    /// `<m:rad>`
    Radical {
        degree: Option<MathExpr>,
        body: MathExpr,
    },
    /// `<m:sSub>`, `<m:sSup>` or `<m:sSubSup>`
    Script {
        base: MathExpr,
        sub: Option<MathExpr>,
        sup: Option<MathExpr>,
    },
    /// Both in front of the base (`<m:sPre>`).
    Prescript {
        sub: MathExpr,
        sup: MathExpr,
        body: MathExpr,
    },
    /// Integrals, sums and the like (`<m:nary>`).
    Nary {
        op: String,
        lower: Option<MathExpr>,
        upper: Option<MathExpr>,
        body: MathExpr,
        /// The limits are above and below instead of at the side.
        around: bool,
    },
    /// `<m:m>`; brackets around it are a `Delim`.
    Matrix {
        rows: Vec<Vec<MathExpr>>,
    },
    /// Lines under each other (`<m:eqArr>`). They are aligned at every second `&` in them.
    Lines(Vec<MathExpr>),
    /// Brackets that grow with what is in them (`<m:d>`).
    Delim {
        open: String,
        close: String,
        /// Stands between the parts.
        separator: String,
        parts: Vec<MathExpr>,
    },
    /// `<m:func>`
    Func {
        name: MathExpr,
        arg: MathExpr,
    },
    /// `<m:acc>`; the mark is a combining character.
    Accent {
        mark: String,
        body: MathExpr,
    },
    /// A line over or under everything (`<m:bar>`).
    Bar {
        over: bool,
        body: MathExpr,
    },
    /// A brace or arrow over or under everything (`<m:groupChr>`).
    Brace {
        mark: String,
        over: bool,
        body: MathExpr,
    },
    /// Something above or below (`<m:limUpp>`, `<m:limLow>`).
    Limit {
        base: MathExpr,
        limit: MathExpr,
        over: bool,
    },
    /// With a frame (`<m:borderBox>`).
    Boxed(MathExpr),
    /// An equation with its number at the end of the line.
    Numbered {
        body: MathExpr,
        number: MathExpr,
    },
}

/// Limit for structures in structures, so that text from elsewhere cannot exhaust the stack.
const MAX_DEPTH: usize = 48;

impl MathExpr {
    pub fn new(nodes: Vec<MathNode>) -> Self {
        Self { nodes }
    }

    pub fn text(text: impl Into<String>) -> Self {
        let text = text.into();
        if text.is_empty() {
            Self::default()
        } else {
            Self::new(vec![MathNode::Run(text)])
        }
    }

    pub fn upright(text: impl Into<String>) -> Self {
        Self::new(vec![MathNode::Styled {
            text: text.into(),
            look: MathLook::UPRIGHT,
        }])
    }

    /// Reads LaTeX as in `\frac{a+b}{c} = \sqrt{x^2}`.
    pub fn parse_linear(input: &str) -> Self {
        latex::parse(input)
    }

    /// The equation in LaTeX.
    pub fn to_linear(&self) -> String {
        latex::write(self)
    }

    pub fn parse_as(input: &str, format: LinearFormat) -> Self {
        match format {
            LinearFormat::Unicode => unicode::parse(input),
            LinearFormat::Latex => latex::parse(input),
        }
    }

    pub fn write_as(&self, format: LinearFormat) -> String {
        match format {
            LinearFormat::Unicode => unicode::write(self),
            LinearFormat::Latex => latex::write(self),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Whether it is only text, as after changing it to one line.
    pub fn is_linear(&self) -> bool {
        let text = |n: &MathNode| matches!(n, MathNode::Run(_) | MathNode::Styled { .. });
        self.nodes.iter().all(text)
    }

    /// Joins neighbouring letters of the same look, here and in everything inside.
    pub fn tidy(&mut self) {
        let mut out: Vec<MathNode> = Vec::with_capacity(self.nodes.len());
        for mut node in std::mem::take(&mut self.nodes) {
            for slot in node.slots_mut() {
                slot.tidy();
            }
            match (out.last_mut(), node) {
                (_, MathNode::Run(text) | MathNode::Styled { text, .. }) if text.is_empty() => {}
                (Some(MathNode::Run(before)), MathNode::Run(text)) => before.push_str(&text),
                (
                    Some(MathNode::Styled { text: before, look }),
                    MathNode::Styled { text, look: new },
                ) if *look == new => before.push_str(&text),
                (_, node) => out.push(node),
            }
        }
        self.nodes = out;
    }

    /// The deepest structure in it; `0` for text only.
    pub fn depth(&self) -> usize {
        let deep = |n: &MathNode| {
            let inside = n.slots().into_iter().map(Self::depth).max();
            inside.map_or(0, |d| d + 1)
        };
        self.nodes.iter().map(deep).max().unwrap_or(0)
    }

    /// Everything that can be read in it, for searching and counting.
    pub fn letters(&self) -> String {
        let mut out = String::new();
        for node in &self.nodes {
            match node {
                MathNode::Run(text) | MathNode::Styled { text, .. } => out.push_str(text),
                other => {
                    for slot in other.slots() {
                        out.push_str(&slot.letters());
                    }
                }
            }
        }
        out
    }
}

impl MathNode {
    /// Brackets around one part.
    pub fn fenced(open: &str, body: MathExpr, close: &str) -> Self {
        Self::Delim {
            open: open.to_string(),
            close: close.to_string(),
            separator: "|".to_string(),
            parts: vec![body],
        }
    }

    pub fn frac(num: MathExpr, den: MathExpr) -> Self {
        Self::Frac {
            num,
            den,
            kind: FracKind::Bar,
        }
    }

    /// The rows in it, in the order the cursor goes through them.
    pub fn slots(&self) -> Vec<&MathExpr> {
        match self {
            Self::Run(_) | Self::Styled { .. } => Vec::new(),
            Self::Frac { num, den, .. } => vec![num, den],
            Self::Radical { degree, body } => degree.iter().chain([body]).collect(),
            Self::Script { base, sub, sup } => [base].into_iter().chain(sub).chain(sup).collect(),
            Self::Prescript { sub, sup, body } => vec![sub, sup, body],
            Self::Nary {
                lower, upper, body, ..
            } => lower.iter().chain(upper).chain([body]).collect(),
            Self::Matrix { rows } => rows.iter().flatten().collect(),
            Self::Lines(lines) => lines.iter().collect(),
            Self::Delim { parts, .. } => parts.iter().collect(),
            Self::Func { name, arg } => vec![name, arg],
            Self::Accent { body, .. } | Self::Bar { body, .. } | Self::Brace { body, .. } => {
                vec![body]
            }
            Self::Limit { base, limit, .. } => vec![base, limit],
            Self::Boxed(body) => vec![body],
            Self::Numbered { body, number } => vec![body, number],
        }
    }

    pub fn slots_mut(&mut self) -> Vec<&mut MathExpr> {
        match self {
            Self::Run(_) | Self::Styled { .. } => Vec::new(),
            Self::Frac { num, den, .. } => vec![num, den],
            Self::Radical { degree, body } => degree.iter_mut().chain([body]).collect(),
            Self::Script { base, sub, sup } => [base].into_iter().chain(sub).chain(sup).collect(),
            Self::Prescript { sub, sup, body } => vec![sub, sup, body],
            Self::Nary {
                lower, upper, body, ..
            } => lower.iter_mut().chain(upper).chain([body]).collect(),
            Self::Matrix { rows } => rows.iter_mut().flatten().collect(),
            Self::Lines(lines) => lines.iter_mut().collect(),
            Self::Delim { parts, .. } => parts.iter_mut().collect(),
            Self::Func { name, arg } => vec![name, arg],
            Self::Accent { body, .. } | Self::Bar { body, .. } | Self::Brace { body, .. } => {
                vec![body]
            }
            Self::Limit { base, limit, .. } => vec![base, limit],
            Self::Boxed(body) => vec![body],
            Self::Numbered { body, number } => vec![body, number],
        }
    }
}

/// A stand-in for parts that are finished already while the text around them is parsed.
const FIRST_STAND_IN: u32 = 0xe000;
const LAST_STAND_IN: u32 = 0xf8ff;

/// Builds structures out of the letters of a row that may have some structures already.
pub(crate) fn build(nodes: &[MathNode], format: LinearFormat) -> Vec<MathNode> {
    let mut parts = Vec::new();
    let mut text = String::new();
    for node in nodes {
        match node {
            MathNode::Run(t) => text.push_str(t),
            other => {
                let Some(c) = char::from_u32(FIRST_STAND_IN + parts.len() as u32)
                    .filter(|c| *c as u32 <= LAST_STAND_IN)
                else {
                    return nodes.to_vec();
                };
                parts.push(other.clone());
                text.push(c);
            }
        }
    }
    let mut out = MathExpr::parse_as(&text, format);
    put_back(&mut out, &parts);
    out.tidy();
    out.nodes
}

fn put_back(expr: &mut MathExpr, parts: &[MathNode]) {
    let mut out = Vec::new();
    for mut node in std::mem::take(&mut expr.nodes) {
        if let MathNode::Run(text) = &node {
            let mut plain = String::new();
            for c in text.chars() {
                let part = (c as u32)
                    .checked_sub(FIRST_STAND_IN)
                    .and_then(|n| parts.get(n as usize));
                if let Some(part) = part {
                    out.push(MathNode::Run(std::mem::take(&mut plain)));
                    out.push(part.clone());
                } else {
                    plain.push(c);
                }
            }
            out.push(MathNode::Run(plain));
        } else {
            for slot in node.slots_mut() {
                put_back(slot, parts);
            }
            out.push(node);
        }
    }
    expr.nodes = out;
}

/// The place of the bracket that closes each opening one. Those without a partner are letters.
fn partners(
    chars: &[char],
    pairs: &[(char, char)],
    is_literal: impl Fn(usize) -> bool,
) -> Vec<Option<usize>> {
    let mut found = vec![None; chars.len()];
    let mut open: Vec<(usize, char)> = Vec::new();
    for (n, c) in chars.iter().enumerate() {
        if is_literal(n) {
            continue;
        }
        if let Some((_, close)) = pairs.iter().find(|(o, _)| o == c) {
            open.push((n, *close));
        } else if pairs.iter().any(|(_, close)| close == c)
            && let Some(at) = open.iter().rposition(|(_, close)| close == c)
        {
            // What was opened later and not closed has no partner.
            found[open[at].0] = Some(n);
            open.truncate(at);
        }
    }
    found
}
