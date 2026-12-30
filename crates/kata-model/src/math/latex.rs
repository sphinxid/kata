//! Equations in LaTeX.

use super::symbols::{ACCENTS, FUNCTIONS, GROUP_MARKS, is_function, name_of};
use super::{
    FracKind, Letters, MAX_DEPTH, MathExpr, MathLook, MathNode, large_operator, partners, symbol,
};

const FENCES: &[(&str, &str, &str)] = &[
    ("matrix", "", ""),
    ("smallmatrix", "", ""),
    ("array", "", ""),
    ("pmatrix", "(", ")"),
    ("bmatrix", "[", "]"),
    ("Bmatrix", "{", "}"),
    ("vmatrix", "|", "|"),
    ("Vmatrix", "‖", "‖"),
];

/// Environments that are lines under each other.
const LINES: &[&str] = &[
    "aligned",
    "align",
    "align*",
    "gathered",
    "gather",
    "gather*",
    "split",
    "eqnarray",
    "cases",
    "equation",
    "equation*",
];

const OPERATORS: &[(&str, &str)] = &[
    ("int", "∫"),
    ("iint", "∬"),
    ("iiint", "∭"),
    ("oint", "∮"),
    ("oiint", "∯"),
    ("oiiint", "∰"),
    ("sum", "∑"),
    ("prod", "∏"),
    ("coprod", "∐"),
    ("bigcup", "⋃"),
    ("bigcap", "⋂"),
    ("bigvee", "⋁"),
    ("bigwedge", "⋀"),
    ("bigodot", "⨀"),
    ("bigotimes", "⨂"),
    ("bigoplus", "⨁"),
    ("biguplus", "⨄"),
];

const LOOKS: &[(&str, MathLook)] = &[
    ("mathrm", look(Letters::Roman, false, true)),
    ("mathbf", look(Letters::Roman, true, true)),
    ("boldsymbol", look(Letters::Roman, true, false)),
    ("mathbb", look(Letters::DoubleStruck, false, false)),
    ("mathcal", look(Letters::Script, false, false)),
    ("mathscr", look(Letters::Script, false, false)),
    ("mathfrak", look(Letters::Fraktur, false, false)),
    ("mathsf", look(Letters::Sans, false, false)),
    ("mathtt", look(Letters::Mono, false, false)),
    ("text", MathLook::NORMAL),
    ("textrm", MathLook::NORMAL),
    ("mbox", MathLook::NORMAL),
    (
        "textbf",
        MathLook {
            bold: true,
            ..MathLook::NORMAL
        },
    ),
];

const fn look(letters: Letters, bold: bool, upright: bool) -> MathLook {
    MathLook {
        normal: false,
        bold,
        upright,
        letters,
    }
}

const SPACES: &[(char, char)] = &[
    (',', '\u{2009}'),
    (':', '\u{205f}'),
    ('>', '\u{205f}'),
    (';', '\u{2005}'),
    (' ', ' '),
];

pub(super) fn parse(input: &str) -> MathExpr {
    let chars: Vec<char> = input.chars().collect();
    let literal = |n: usize| n > 0 && chars[n - 1] == '\\' && (n < 2 || chars[n - 2] != '\\');
    // A bracket after `\left` belongs to that.
    let fence = |n: usize| {
        let before: String = chars[..n].iter().rev().take(7).collect();
        let before = before.trim_start();
        before.starts_with("tfel\\")
            || before.starts_with("thgir\\")
            || before.starts_with("elddim\\")
    };
    // Together, so that a round bracket cannot end beyond the braces it is in.
    let round = partners(&chars, &[('(', ')'), ('{', '}')], |n| {
        literal(n) || fence(n)
    });
    let mut p = Parser {
        chars,
        round,
        at: 0,
        depth: 0,
    };
    let mut out = p.row(&[]);
    out.tidy();
    out
}

struct Parser {
    chars: Vec<char>,
    /// Where each round bracket is closed.
    round: Vec<Option<usize>>,
    at: usize,
    depth: usize,
}

/// What ends a row.
#[derive(Copy, Clone, PartialEq, Eq)]
enum Stop {
    Char(char),
    /// `&`
    Cell,
    /// `\\`
    Line,
    /// `\end`, `\right` and `\middle`
    Word(&'static str),
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn skip_spaces(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.at += 1;
        }
    }

    fn eat(&mut self, c: char) -> bool {
        self.skip_spaces();
        let is = self.peek() == Some(c);
        self.at += usize::from(is);
        is
    }

    /// The name after a backslash at the current place.
    fn word_here(&self) -> Option<String> {
        if self.peek() != Some('\\') {
            return None;
        }
        let rest = &self.chars[self.at + 1..];
        let word: String = rest
            .iter()
            .take_while(|c| c.is_ascii_alphabetic())
            .collect();
        (!word.is_empty()).then_some(word)
    }

    fn stops(&self, stops: &[Stop]) -> bool {
        let Some(c) = self.peek() else {
            return true;
        };
        stops.iter().any(|stop| match stop {
            Stop::Char(s) => *s == c,
            Stop::Cell => c == '&',
            Stop::Line => c == '\\' && self.chars.get(self.at + 1) == Some(&'\\'),
            Stop::Word(w) => self.word_here().is_some_and(|here| here == *w),
        })
    }

    fn row(&mut self, stops: &[Stop]) -> MathExpr {
        self.depth += 1;
        let mut nodes = Vec::new();
        let mut number = None;
        loop {
            self.skip_spaces();
            if self.stops(stops) {
                break;
            }
            if self.word_here().as_deref() == Some("tag") {
                self.at += 4;
                number = Some(self.argument());
                continue;
            }
            // Always goes on by a character at least.
            let before = self.at;
            nodes.extend(self.scripted());
            if self.at == before {
                self.at += 1;
            }
        }
        self.depth -= 1;
        if let Some(number) = number {
            let number = MathExpr::new(vec![MathNode::fenced("(", number, ")")]);
            let body = MathExpr::new(nodes);
            nodes = vec![MathNode::Numbered { body, number }];
        }
        MathExpr::new(nodes)
    }

    /// What is in braces, or the next single thing.
    fn argument(&mut self) -> MathExpr {
        self.skip_spaces();
        if self.depth > MAX_DEPTH {
            self.at += 1;
            return MathExpr::default();
        }
        match self.peek() {
            Some('{') => {
                self.at += 1;
                let row = self.row(&[Stop::Char('}')]);
                self.eat('}');
                row
            }
            Some('\\') => {
                self.depth += 1;
                let nodes = self.atom();
                self.depth -= 1;
                MathExpr::new(nodes)
            }
            Some('}' | '&') | None => MathExpr::default(),
            Some(c) => {
                self.at += 1;
                MathExpr::text(c)
            }
        }
    }

    /// The text in braces as it is.
    fn words(&mut self) -> String {
        if !self.eat('{') {
            let c = self.peek();
            self.at += usize::from(c.is_some());
            return c.map(String::from).unwrap_or_default();
        }
        let mut deep = 0;
        let mut out = String::new();
        while let Some(c) = self.peek() {
            self.at += 1;
            match c {
                '{' => deep += 1,
                '}' if deep == 0 => break,
                '}' => deep -= 1,
                '\\' if self.peek().is_some_and(|c| !c.is_ascii_alphanumeric()) => {
                    out.extend(self.peek());
                    self.at += 1;
                }
                _ => out.push(c),
            }
        }
        out
    }

    /// `_` and `^` in either order.
    fn scripts(&mut self) -> (Option<MathExpr>, Option<MathExpr>) {
        let (mut sub, mut sup) = (None, None);
        loop {
            self.skip_spaces();
            match self.peek() {
                Some('_') if sub.is_none() => {
                    self.at += 1;
                    sub = Some(self.argument());
                }
                Some('^') if sup.is_none() => {
                    self.at += 1;
                    sup = Some(self.argument());
                }
                _ => return (sub, sup),
            }
        }
    }

    fn scripted(&mut self) -> Vec<MathNode> {
        let mut nodes = self.atom();
        if nodes.len() == 1 && matches!(nodes[0], MathNode::Nary { .. } | MathNode::Func { .. }) {
            return nodes;
        }
        // Under a brace is its text.
        let mark = match nodes.last() {
            Some(MathNode::Brace { over, .. }) => Some(*over),
            _ => None,
        };
        let (mut sub, mut sup) = self.scripts();
        if let Some(over) = mark
            && let Some(limit) = if over { sup.take() } else { sub.take() }
        {
            nodes = vec![MathNode::Limit {
                base: MathExpr::new(nodes),
                limit,
                over,
            }];
        }
        if sub.is_none() && sup.is_none() {
            return nodes;
        }
        if nodes.is_empty()
            && let (Some(sub), Some(sup)) = (&sub, &sup)
        {
            // `{}_a^b X`: in front
            self.skip_spaces();
            if self.peek().is_some_and(|c| c.is_alphanumeric() || c == '{') {
                let body = self.argument();
                return vec![MathNode::Prescript {
                    sub: sub.clone(),
                    sup: sup.clone(),
                    body,
                }];
            }
        }
        vec![MathNode::Script {
            base: MathExpr::new(nodes),
            sub,
            sup,
        }]
    }

    fn atom(&mut self) -> Vec<MathNode> {
        self.skip_spaces();
        let Some(c) = self.peek() else {
            return Vec::new();
        };
        match c {
            '\\' => self.command(),
            '(' if self.depth < MAX_DEPTH && self.round[self.at].is_some() => {
                self.at += 1;
                let body = self.row(&[Stop::Char(')')]);
                self.eat(')');
                vec![MathNode::fenced("(", body, ")")]
            }
            '{' => {
                if self.depth > MAX_DEPTH {
                    self.at += 1;
                    return Vec::new();
                }
                self.argument().nodes
            }
            '}' | '^' | '_' => {
                self.at += usize::from(c == '}');
                Vec::new()
            }
            '~' => {
                self.at += 1;
                vec![MathNode::Run("\u{a0}".into())]
            }
            '\'' => {
                self.at += 1;
                vec![MathNode::Run("′".into())]
            }
            _ if c.is_ascii_digit() => {
                // A whole number is one thing for what follows it.
                let from = self.at;
                while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                    self.at += 1;
                }
                vec![MathNode::Run(self.chars[from..self.at].iter().collect())]
            }
            _ => {
                self.at += 1;
                vec![MathNode::Run(c.to_string())]
            }
        }
    }

    fn command(&mut self) -> Vec<MathNode> {
        let Some(word) = self.word_here() else {
            self.at += 1;
            let c = self.peek().unwrap_or('\\');
            self.at += 1;
            let space = SPACES.iter().find(|(s, _)| *s == c).map(|(_, c)| *c);
            return match (c, space) {
                ('!' | '\\', _) => Vec::new(),
                ('|', _) => vec![MathNode::Run("‖".into())],
                (_, space) => vec![MathNode::Run(space.unwrap_or(c).to_string())],
            };
        };
        self.at += 1 + word.len();
        if self.depth > MAX_DEPTH {
            return Vec::new();
        }
        let frac = |p: &mut Self, kind| {
            let num = p.argument();
            let den = p.argument();
            MathNode::Frac { num, den, kind }
        };
        let one = |node| vec![node];
        match word.as_str() {
            "frac" | "dfrac" | "tfrac" | "cfrac" => one(frac(self, FracKind::Bar)),
            "sfrac" | "nicefrac" => one(frac(self, FracKind::Skewed)),
            "genfrac" => {
                let sizes = [(); 4].map(|()| self.words());
                let kind = if sizes[2].starts_with('0') {
                    FracKind::NoBar
                } else {
                    FracKind::Bar
                };
                one(frac(self, kind))
            }
            "binom" | "dbinom" | "tbinom" => {
                let stack = frac(self, FracKind::NoBar);
                one(MathNode::fenced("(", MathExpr::new(vec![stack]), ")"))
            }
            "sqrt" => {
                let degree = self.eat('[').then(|| {
                    let degree = self.row(&[Stop::Char(']')]);
                    self.eat(']');
                    degree
                });
                let body = self.argument();
                one(MathNode::Radical { degree, body })
            }
            "overline" | "underline" => one(MathNode::Bar {
                over: word == "overline",
                body: self.argument(),
            }),
            "boxed" | "fbox" => one(MathNode::Boxed(self.argument())),
            "stackrel" | "overset" | "underset" => {
                let limit = self.argument();
                let base = self.argument();
                let over = word != "underset";
                one(MathNode::Limit { base, limit, over })
            }
            "substack" => {
                self.eat('{');
                let lines = self.lines("");
                self.eat('}');
                one(MathNode::Lines(lines))
            }
            "left" => one(self.fences()),
            "begin" => self.environment(),
            "right" | "middle" => {
                self.bracket();
                Vec::new()
            }
            "end" => {
                self.words();
                Vec::new()
            }
            "atop" | "limits" | "nolimits" | "displaystyle" | "textstyle" | "scriptstyle"
            | "nonumber" | "notag" => Vec::new(),
            "big" | "Big" | "bigg" | "Bigg" | "bigl" | "bigr" | "Bigl" | "Bigr" => {
                let bracket = self.bracket();
                one(MathNode::Run(bracket))
            }
            "operatorname" => {
                let name = MathExpr::upright(self.words());
                one(self.function(name, false))
            }
            "qquad" => one(MathNode::Run("\u{2003}\u{2003}".into())),
            "not" => {
                let what = self.argument().letters();
                let whole = match what.as_str() {
                    "=" => "≠".to_string(),
                    "∈" => "∉".to_string(),
                    other => format!("{other}\u{338}"),
                };
                one(MathNode::Run(whole))
            }
            name => {
                if let Some((_, op)) = OPERATORS.iter().find(|(n, _)| *n == name) {
                    return one(self.operator(op));
                }
                if let Some((_, look)) = LOOKS.iter().find(|(n, _)| *n == name) {
                    let text = if look.normal {
                        self.words()
                    } else {
                        self.argument().letters()
                    };
                    return one(MathNode::Styled { text, look: *look });
                }
                if let Some((_, mark)) = ACCENTS.iter().find(|(n, _)| *n == name) {
                    let (mark, body) = ((*mark).to_string(), self.argument());
                    return one(MathNode::Accent { mark, body });
                }
                if let Some((_, mark, over)) = GROUP_MARKS.iter().find(|(n, ..)| *n == name) {
                    return one(MathNode::Brace {
                        mark: mark.to_string(),
                        over: *over,
                        body: self.argument(),
                    });
                }
                if let Some((_, open, close)) = FENCES.iter().find(|(n, ..)| *n == name)
                    && self.eat('{')
                {
                    let rows = self.cells("");
                    self.eat('}');
                    return one(fenced_matrix(rows, open, close));
                }
                if let Some(under) = is_function(name) {
                    return one(self.function(MathExpr::upright(name), under));
                }
                let text = symbol(name).map_or_else(|| format!("\\{name}"), str::to_string);
                one(MathNode::Run(text))
            }
        }
    }

    fn operator(&mut self, op: &str) -> MathNode {
        let mut around = op.chars().next().and_then(large_operator) == Some(true);
        self.skip_spaces();
        match self.word_here().as_deref() {
            Some("limits") => {
                around = true;
                self.at += 7;
            }
            Some("nolimits") => {
                around = false;
                self.at += 9;
            }
            _ => {}
        }
        let (lower, upper) = self.scripts();
        MathNode::Nary {
            op: op.to_string(),
            lower,
            upper,
            body: self.operand(),
            around,
        }
    }

    /// What an operator or function is applied to: the next thing, if there is one.
    fn operand(&mut self) -> MathExpr {
        self.skip_spaces();
        let ends = |c: char| "&})]=+-<>,;_^|/".contains(c);
        let ends_word = |w: &str| ["right", "middle", "end", "tag"].contains(&w);
        if self.peek().is_none_or(ends)
            || self.word_here().is_some_and(|w| ends_word(&w))
            || self.stops(&[Stop::Line])
        {
            return MathExpr::default();
        }
        self.depth += 1;
        let nodes = if self.depth > MAX_DEPTH {
            Vec::new()
        } else {
            self.scripted()
        };
        self.depth -= 1;
        MathExpr::new(nodes)
    }

    fn function(&mut self, name: MathExpr, under: bool) -> MathNode {
        let (sub, sup) = self.scripts();
        let name = match (sub, sup) {
            (None, None) => name,
            (Some(limit), None) if under => MathExpr::new(vec![MathNode::Limit {
                base: name,
                limit,
                over: false,
            }]),
            (sub, sup) => MathExpr::new(vec![MathNode::Script {
                base: name,
                sub,
                sup,
            }]),
        };
        let arg = self.operand();
        MathNode::Func { name, arg }
    }

    /// A bracket after `\left` and the like. `.` is none.
    fn bracket(&mut self) -> String {
        self.skip_spaces();
        if let Some(word) = self.word_here() {
            self.at += 1 + word.len();
            return match word.as_str() {
                "lvert" | "rvert" => "|".to_string(),
                "lVert" | "rVert" => "‖".to_string(),
                _ => symbol(&word).unwrap_or_default().to_string(),
            };
        }
        let escaped = self.peek() == Some('\\');
        self.at += usize::from(escaped);
        let c = self.peek();
        self.at += usize::from(c.is_some());
        match c {
            None | Some('.') => String::new(),
            Some('|') if escaped => "‖".to_string(),
            Some('<') => "⟨".to_string(),
            Some('>') => "⟩".to_string(),
            Some(c) => c.to_string(),
        }
    }

    fn fences(&mut self) -> MathNode {
        let open = self.bracket();
        let mut parts = Vec::new();
        let mut separator = "|".to_string();
        loop {
            parts.push(self.row(&[
                Stop::Word("right"),
                Stop::Word("middle"),
                Stop::Word("end"),
                Stop::Line,
                Stop::Char('}'),
            ]));
            if self.word_here().as_deref() != Some("middle") {
                break;
            }
            self.at += 7;
            separator = self.bracket();
        }
        let close = if self.word_here().as_deref() == Some("right") {
            self.at += 6;
            self.bracket()
        } else {
            String::new()
        };
        MathNode::Delim {
            open,
            close,
            separator,
            parts,
        }
    }

    fn cells(&mut self, end: &str) -> Vec<Vec<MathExpr>> {
        let stops = [
            Stop::Cell,
            Stop::Line,
            if end.is_empty() {
                Stop::Char('}')
            } else {
                Stop::Word("end")
            },
        ];
        let mut rows = vec![Vec::new()];
        loop {
            let cell = self.row(&stops);
            if let Some(row) = rows.last_mut() {
                row.push(cell);
            }
            match self.peek() {
                Some('&') => self.at += 1,
                Some('\\') if self.stops(&[Stop::Line]) => {
                    self.at += 2;
                    rows.push(Vec::new());
                }
                _ => break,
            }
        }
        // Nothing after the last `\\`
        if rows.len() > 1
            && rows
                .last()
                .is_some_and(|r| matches!(r.as_slice(), [only] if only.is_empty()))
        {
            rows.pop();
        }
        rows
    }

    fn lines(&mut self, end: &str) -> Vec<MathExpr> {
        let joined = self.cells(end).into_iter().map(|cells| {
            let mut nodes = Vec::new();
            for (n, cell) in cells.into_iter().enumerate() {
                if n > 0 {
                    nodes.push(MathNode::Run("&".into()));
                }
                nodes.extend(cell.nodes);
            }
            MathExpr::new(nodes)
        });
        joined.collect()
    }

    fn environment(&mut self) -> Vec<MathNode> {
        let name = self.words();
        if name == "array" {
            // Which columns there are
            self.skip_spaces();
            if self.peek() == Some('{') {
                self.words();
            }
        }
        let node = if let Some((_, open, close)) = FENCES.iter().find(|(n, ..)| *n == name) {
            fenced_matrix(self.cells(&name), open, close)
        } else if name == "cases" {
            // Both columns begin at the left, with a gap between them.
            let lines = self.cells(&name).into_iter().map(|cells| {
                let mut nodes = Vec::new();
                for (n, cell) in cells.into_iter().enumerate() {
                    nodes.push(MathNode::Run(if n == 0 { "&" } else { "&&" }.into()));
                    nodes.extend(cell.nodes);
                }
                MathExpr::new(nodes)
            });
            let lines = MathNode::Lines(lines.collect());
            MathNode::fenced("{", MathExpr::new(vec![lines]), "")
        } else if LINES.contains(&name.as_str()) {
            let mut lines = self.lines(&name);
            if lines.len() == 1 && name.starts_with("equation") {
                if self.word_here().as_deref() == Some("end") {
                    self.at += 4;
                    self.words();
                }
                return lines.remove(0).nodes;
            }
            MathNode::Lines(lines)
        } else {
            return Vec::new();
        };
        if self.word_here().as_deref() == Some("end") {
            self.at += 4;
            self.words();
        }
        vec![node]
    }
}

fn fenced_matrix(rows: Vec<Vec<MathExpr>>, open: &str, close: &str) -> MathNode {
    let matrix = MathNode::Matrix { rows };
    if open.is_empty() && close.is_empty() {
        matrix
    } else {
        MathNode::fenced(open, MathExpr::new(vec![matrix]), close)
    }
}

pub(super) fn write(expr: &MathExpr) -> String {
    let mut w = Writer::default();
    w.row(expr);
    w.out.trim_end().to_string()
}

#[derive(Default)]
struct Writer {
    out: String,
    /// The last thing was the name of a command: a letter must not follow directly.
    after_name: bool,
    /// In lines that are aligned at `&`.
    aligned: bool,
}

impl Writer {
    fn push(&mut self, text: &str) {
        if self.after_name && text.starts_with(|c: char| c.is_ascii_alphabetic()) {
            self.out.push(' ');
        }
        if !text.is_empty() {
            self.out.push_str(text);
            self.after_name = false;
        }
    }

    fn name(&mut self, name: &str) {
        self.out.push('\\');
        self.out.push_str(name);
        self.after_name = true;
    }

    fn row(&mut self, expr: &MathExpr) {
        for (n, node) in expr.nodes.iter().enumerate() {
            let before = n.checked_sub(1).map(|n| &expr.nodes[n]);
            // The operand of these is read up to the next thing.
            if let Some(MathNode::Nary { body, .. } | MathNode::Func { arg: body, .. }) = before
                && body.is_empty()
            {
                self.push("{}");
            }
            self.node(node);
        }
    }

    fn group(&mut self, expr: &MathExpr) {
        self.push("{");
        self.row(expr);
        self.push("}");
    }

    fn text(&mut self, text: &str) {
        for c in text.chars() {
            match c {
                '&' if self.aligned => self.push(" & "),
                '&' | '%' | '#' | '{' | '}' | '_' | '$' => {
                    self.push("\\");
                    self.push(&c.to_string());
                }
                '\\' => self.name("backslash"),
                '^' => self.push("\\hat{}"),
                '~' => self.name("sim"),
                '‖' => self.push("\\|"),
                '′' => self.push("'"),
                '\u{a0}' => self.push("~"),
                ' ' => self.push("\\ "),
                _ => {
                    if let Some((s, _)) = SPACES.iter().find(|(_, s)| *s == c) {
                        self.push(&format!("\\{s}"));
                    } else if let Some((name, _)) =
                        OPERATORS.iter().find(|(_, op)| op.starts_with(c))
                    {
                        self.name(name);
                    } else if let Some(name) = name_of(c) {
                        self.name(name);
                    } else {
                        self.push(&c.to_string());
                    }
                }
            }
        }
    }

    fn scripts(&mut self, sub: Option<&MathExpr>, sup: Option<&MathExpr>) {
        for (sign, script) in [("_", sub), ("^", sup)] {
            if let Some(script) = script {
                self.push(sign);
                self.group(script);
            }
        }
    }

    fn bracket(&mut self, bracket: &str) {
        match bracket {
            "" => self.push("."),
            "{" | "}" => self.push(&format!("\\{bracket}")),
            "‖" => self.push("\\|"),
            _ => self.text(bracket),
        }
    }

    fn cells(&mut self, rows: &[Vec<MathExpr>]) {
        for (n, row) in rows.iter().enumerate() {
            if n > 0 {
                self.push(" \\\\ ");
            }
            for (n, cell) in row.iter().enumerate() {
                if n > 0 {
                    self.push(" & ");
                }
                self.row(cell);
            }
        }
    }

    fn environment(&mut self, name: &str, write: impl FnOnce(&mut Self)) {
        self.push(&format!("\\begin{{{name}}} "));
        let outer = std::mem::replace(&mut self.aligned, !name.ends_with("matrix"));
        write(self);
        self.aligned = outer;
        self.push(&format!(" \\end{{{name}}}"));
    }

    fn lines(&mut self, name: &str, lines: &[MathExpr]) {
        self.environment(name, |w| {
            for (n, line) in lines.iter().enumerate() {
                if n > 0 {
                    w.push(" \\\\ ");
                }
                w.row(line);
            }
        });
    }

    /// What an operator or function is applied to.
    fn operand(&mut self, body: &MathExpr) {
        match body.nodes.as_slice() {
            [] => {}
            _ => self.group(body),
        }
    }

    fn function(&mut self, name: &MathExpr) {
        match name.nodes.as_slice() {
            [MathNode::Styled { text, .. } | MathNode::Run(text)] => {
                if FUNCTIONS.iter().any(|(n, _)| n == text) {
                    self.name(text);
                } else {
                    self.push(&format!("\\operatorname{{{text}}}"));
                }
            }
            [
                MathNode::Limit {
                    base,
                    limit,
                    over: false,
                },
            ] => {
                self.function(base);
                self.scripts(Some(limit), None);
            }
            [MathNode::Script { base, sub, sup }] => {
                self.function(base);
                self.scripts(sub.as_ref(), sup.as_ref());
            }
            _ => {
                self.push("\\operatorname{");
                self.push(&name.letters());
                self.push("}");
            }
        }
    }

    fn node(&mut self, node: &MathNode) {
        match node {
            MathNode::Run(text) => self.text(text),
            MathNode::Styled { text, look } => {
                let name = LOOKS.iter().find(|(_, l)| l == look).map(|(n, _)| *n);
                let name = name.unwrap_or(if look.bold { "mathbf" } else { "mathrm" });
                self.push(&format!("\\{name}{{"));
                if look.normal {
                    self.push(&text.replace(['{', '}'], ""));
                } else {
                    self.text(text);
                }
                self.push("}");
            }
            MathNode::Frac { num, den, kind } => {
                match kind {
                    FracKind::Bar => self.push("\\frac"),
                    FracKind::Skewed => self.push("\\sfrac"),
                    FracKind::NoBar => {
                        self.push("\\genfrac{}{}{0pt}{}");
                    }
                    FracKind::Linear => {
                        self.group(num);
                        self.push("/");
                        self.group(den);
                        return;
                    }
                }
                self.group(num);
                self.group(den);
            }
            MathNode::Radical { degree, body } => {
                self.push("\\sqrt");
                if let Some(degree) = degree {
                    self.push("[");
                    self.row(degree);
                    self.push("]");
                }
                self.group(body);
            }
            MathNode::Script { base, sub, sup } => {
                let single = match base.nodes.as_slice() {
                    [MathNode::Run(t)] => {
                        t.chars().count() == 1 || t.chars().all(|c| c.is_ascii_digit())
                    }
                    [
                        MathNode::Nary { .. }
                        | MathNode::Func { .. }
                        | MathNode::Script { .. }
                        | MathNode::Brace { .. },
                    ]
                    | [] => false,
                    [_] => true,
                    _ => false,
                };
                if single {
                    self.row(base);
                } else {
                    self.group(base);
                }
                self.scripts(sub.as_ref(), sup.as_ref());
            }
            MathNode::Prescript { sub, sup, body } => {
                self.push("{}");
                self.scripts(Some(sub), Some(sup));
                self.group(body);
            }
            MathNode::Nary {
                op,
                lower,
                upper,
                body,
                around,
            } => {
                self.text(op);
                let usual = op.chars().next().and_then(large_operator).unwrap_or(false);
                if *around != usual {
                    self.name(if *around { "limits" } else { "nolimits" });
                }
                self.scripts(lower.as_ref(), upper.as_ref());
                self.operand(body);
            }
            MathNode::Matrix { rows } => self.environment("matrix", |w| w.cells(rows)),
            MathNode::Lines(lines) => self.lines("aligned", lines),
            MathNode::Delim {
                open,
                close,
                separator,
                parts,
            } => self.fences(open, close, separator, parts),
            MathNode::Func { name, arg } => {
                self.function(name);
                self.operand(arg);
            }
            MathNode::Accent { mark, body } => {
                let wide = body.letters().chars().count() > 1;
                let mut names = ACCENTS.iter().filter(|(_, m)| m == mark).map(|(n, _)| *n);
                let first = names.next().unwrap_or("hat");
                let name = if wide { names.next() } else { None };
                self.push(&format!("\\{}", name.unwrap_or(first)));
                self.group(body);
            }
            MathNode::Bar { over, body } => {
                self.push(if *over { "\\overline" } else { "\\underline" });
                self.group(body);
            }
            MathNode::Brace { mark, over, body } => {
                let name = GROUP_MARKS.iter().find(|(_, m, _)| mark.starts_with(*m));
                if let Some((name, ..)) = name {
                    self.push(&format!("\\{name}"));
                } else {
                    self.push(if *over { "\\overset{" } else { "\\underset{" });
                    self.text(mark);
                    self.push("}");
                }
                self.group(body);
            }
            MathNode::Limit { base, limit, over } => match base.nodes.as_slice() {
                [MathNode::Brace { over: at, mark, .. }]
                    if at == over && GROUP_MARKS.iter().any(|(_, m, _)| mark.starts_with(*m)) =>
                {
                    self.row(base);
                    self.push(if *over { "^" } else { "_" });
                    self.group(limit);
                }
                _ => {
                    self.push(if *over { "\\overset" } else { "\\underset" });
                    self.group(limit);
                    self.group(base);
                }
            },
            MathNode::Boxed(body) => {
                self.push("\\boxed");
                self.group(body);
            }
            MathNode::Numbered { body, number } => {
                self.row(body);
                self.push(" \\tag");
                match number.nodes.as_slice() {
                    [MathNode::Delim { open, parts, .. }] if open == "(" && parts.len() == 1 => {
                        self.group(&parts[0]);
                    }
                    _ => self.group(number),
                }
            }
        }
    }

    fn fences(&mut self, open: &str, close: &str, separator: &str, parts: &[MathExpr]) {
        if let [body] = parts {
            match body.nodes.as_slice() {
                [MathNode::Matrix { rows }] => {
                    let known = FENCES.iter().find(|(_, o, c)| *o == open && *c == close);
                    if let Some((name, ..)) = known.filter(|_| !open.is_empty()) {
                        self.environment(name, |w| w.cells(rows));
                        return;
                    }
                }
                [MathNode::Lines(lines)] if open == "{" && close.is_empty() => {
                    if let Some(rows) = lines.iter().map(cases).collect::<Option<Vec<_>>>() {
                        self.environment("cases", |w| w.cells(&rows));
                        return;
                    }
                }
                [
                    MathNode::Frac {
                        num,
                        den,
                        kind: FracKind::NoBar,
                    },
                ] if open == "(" && close == ")" => {
                    self.push("\\binom");
                    self.group(num);
                    self.group(den);
                    return;
                }
                nodes if open == "(" && close == ")" && !has_tall(nodes) => {
                    self.push("(");
                    self.row(body);
                    self.push(")");
                    return;
                }
                _ => {}
            }
        }
        self.push("\\left");
        self.bracket(open);
        for (n, part) in parts.iter().enumerate() {
            if n > 0 {
                self.push("\\middle");
                self.bracket(separator);
            }
            self.row(part);
        }
        self.push("\\right");
        self.bracket(close);
    }
}

/// The columns of a line in the form that `cases` gets.
fn cases(line: &MathExpr) -> Option<Vec<MathExpr>> {
    let mut cells: Vec<MathExpr> = Vec::new();
    for node in &line.nodes {
        let MathNode::Run(text) = node else {
            cells.last_mut()?.nodes.push(node.clone());
            continue;
        };
        for (n, part) in text.split("&&").enumerate() {
            if n == 0 && cells.is_empty() {
                cells.push(MathExpr::text(part.strip_prefix('&')?));
            } else if n > 0 {
                cells.push(MathExpr::text(part));
            } else {
                cells.last_mut()?.nodes.extend(MathExpr::text(part).nodes);
            }
        }
    }
    let marked = |c: &MathExpr| {
        let marks = |n: &MathNode| matches!(n, MathNode::Run(t) if t.contains('&'));
        c.nodes.iter().any(marks)
    };
    (!cells.is_empty() && !cells.iter().any(marked)).then_some(cells)
}

/// Whether round brackets have to grow around this, or would be matched wrongly.
fn has_tall(nodes: &[MathNode]) -> bool {
    nodes.iter().any(|n| match n {
        MathNode::Run(t) => t.contains(['(', ')']),
        MathNode::Styled { .. } | MathNode::Script { .. } => false,
        _ => true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same(latex: &str) {
        let expr = parse(latex);
        let written = write(&expr);
        assert_eq!(parse(&written), expr, "{latex} became {written}");
    }

    #[test]
    fn written_latex_is_read_the_same() {
        for latex in [
            r"\frac{a+b}{c} + \sqrt[3]{x^2 + 1}",
            r"\int_{0}^{\infty} e^{-x^2} dx = \frac{\sqrt{\pi}}{2}",
            r"\sum_{k=0}^n \binom{n}{k} x^k a^{n-k}",
            r"\lim_{x \to 0} \frac{\sin x}{x} = 1",
            r"\sin^{-1} \theta + \log_2 8",
            r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}",
            r"\matrix{a & b \\ c & d}",
            r"f(x) = \begin{cases} x, & x \ge 0 \\ -x, & x < 0 \end{cases}",
            r"\begin{aligned} a &= b \\ &= c + d \end{aligned}",
            r"\hat{x} + \vec{v} + \overline{ab} + \underbrace{a+b}_{n}",
            r"\left[ \frac{1}{2} \middle| x \right)",
            r"\mathbb{R} \ne \mathrm{d} \text{if so}",
            r"E = mc^2 \tag{1}",
            r"{}_a^b X",
            r"\iint\limits_D f",
            r"[0, 1) \cup \{ 2 \} \| 50\%",
            r"\operatorname{erf} x",
            r"\boxed{x_i^2}",
            r"((a+b)(c)",
            r"\alpha b \beta 2",
        ] {
            same(latex);
        }
    }

    #[test]
    fn functions_and_operators_take_their_operand() {
        let expr = parse(r"\lim_{x \to 0} \sin x");
        let [MathNode::Func { name, arg }] = expr.nodes.as_slice() else {
            panic!("{expr:?}");
        };
        assert!(matches!(
            name.nodes[..],
            [MathNode::Limit { over: false, .. }]
        ));
        assert!(matches!(arg.nodes[..], [MathNode::Func { .. }]));
        let expr = parse(r"\int_0^1 x dx");
        assert!(
            matches!(&expr.nodes[..], [MathNode::Nary { body, around: false, .. }, MathNode::Run(rest)]
                if *body == MathExpr::text("x") && rest == "dx")
        );
    }

    #[test]
    fn broken_text_is_no_problem() {
        for text in [
            r"\frac{",
            r"\left(",
            r"}}}{{{",
            r"\begin{matrix} a & ",
            r"^_^",
            r"\",
            r"\end{x}",
            "((((((((",
            r"\sqrt[",
            r"a^",
            r"_",
            r"\tag",
            r"\begin{cases}",
            r"\middle|",
            "&&&",
            r"\\\\",
        ] {
            let expr = parse(text);
            let _ = write(&expr);
        }
        let deep = r"\frac{".repeat(20_000) + "x";
        assert!(parse(&deep).depth() <= MAX_DEPTH + 2);
        assert!(parse(&"(".repeat(50_000)).depth() <= MAX_DEPTH + 2);
        assert!(parse(&("(".repeat(5000) + &")".repeat(5000))).depth() <= MAX_DEPTH + 2);
    }
}
