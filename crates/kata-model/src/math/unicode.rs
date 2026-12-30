//! Equations in the format in which Word lets one type them: `(a+b)/c`, `x^2`, `√(1+x)`.

use super::symbols::{is_function, typed_symbol};
use super::{
    FracKind, MAX_DEPTH, MathExpr, MathLook, MathNode, large_operator, partners, shaped_letter,
};

const OPENING: &[(char, char)] = &[
    ('(', ')'),
    ('[', ']'),
    ('{', '}'),
    ('⟨', '⟩'),
    ('⌈', '⌉'),
    ('⌊', '⌋'),
    ('├', '┤'),
    ('〖', '〗'),
];

/// Marks that stand behind what they are put over or under.
fn is_accent(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{337}' | '\u{339}'..='\u{36f}' | '\u{20d0}'..='\u{20ff}')
}

const OVER: &[char] = &['⏞', '⏜', '⎴', '¯'];
const UNDER: &[char] = &['⏟', '⏝', '⎵', '▁'];
const FRACTIONS: &[(char, FracKind)] = &[
    ('/', FracKind::Bar),
    ('⁄', FracKind::Skewed),
    ('∕', FracKind::Linear),
    ('¦', FracKind::NoBar),
];

/// Signs of the format itself. As letters they need a backslash.
const SPECIAL: &str = "/⁄∕¦^_\\√∛∜■█▒\u{2061}┬┴├┤〖〗▭⏞⏟⏜⏝⎴⎵¯▁\"#&@";

pub(super) fn parse(input: &str) -> MathExpr {
    // Names first: `\alpha` is one letter from here on.
    let mut letters: Vec<(char, bool)> = Vec::new();
    let source: Vec<char> = input.chars().collect();
    let mut at = 0;
    while at < source.len() {
        let c = source[at];
        at += 1;
        if c != '\\' {
            letters.push((c, false));
            continue;
        }
        let name: String = source[at..]
            .iter()
            .take_while(|c| c.is_ascii_alphabetic())
            .collect();
        if name.is_empty() {
            if let Some(c) = source.get(at) {
                letters.push((*c, true));
                at += 1;
            }
            continue;
        }
        at += name.len();
        if let Some(symbol) = typed_symbol(&name) {
            letters.extend(symbol.chars().map(|c| (c, false)));
            at += usize::from(source.get(at) == Some(&' '));
        } else {
            letters.push(('\\', true));
            letters.extend(name.chars().map(|c| (c, false)));
        }
    }
    let chars: Vec<char> = letters.iter().map(|(c, _)| *c).collect();
    let literal: Vec<bool> = letters.iter().map(|(_, l)| *l).collect();
    let closing = partners(&chars, OPENING, |n| literal[n]);
    let mut p = Parser {
        chars,
        literal,
        closing,
        at: 0,
        depth: 0,
    };
    let mut out = p.row(p.chars.len(), &[]);
    out.tidy();
    out
}

struct Parser {
    chars: Vec<char>,
    /// Letters that do not have their meaning in the format.
    literal: Vec<bool>,
    closing: Vec<Option<usize>>,
    at: usize,
    depth: usize,
}

impl Parser {
    /// The sign at the current place, if it has a meaning.
    fn sign(&self) -> Option<char> {
        let sign = !self.literal.get(self.at)?;
        self.chars.get(self.at).copied().filter(|_| sign)
    }

    fn eat(&mut self, c: char) -> bool {
        let is = self.sign() == Some(c);
        self.at += usize::from(is);
        is
    }

    fn row(&mut self, end: usize, stops: &[char]) -> MathExpr {
        self.depth += 1;
        let mut nodes = Vec::new();
        while self.at < end {
            let sign = self.sign();
            if sign.is_some_and(|c| stops.contains(&c)) {
                break;
            }
            if sign == Some(' ') {
                self.at += 1;
                continue;
            }
            if sign == Some('#') && self.depth == 1 {
                self.at += 1;
                let number = self.row(end, &[]);
                let body = MathExpr::new(std::mem::take(&mut nodes));
                nodes.push(MathNode::Numbered { body, number });
                break;
            }
            let before = self.at;
            nodes.extend(self.fraction(end));
            if self.at == before {
                nodes.push(MathNode::Run(self.chars[self.at].to_string()));
                self.at += 1;
            }
        }
        self.depth -= 1;
        MathExpr::new(nodes)
    }

    fn fraction(&mut self, end: usize) -> Vec<MathNode> {
        let mut nodes = self.operand(end);
        for _ in 0..MAX_DEPTH {
            if self.at >= end {
                break;
            }
            let sign = self.sign();
            let Some((_, kind)) = FRACTIONS.iter().find(|(c, _)| Some(*c) == sign) else {
                break;
            };
            if nodes.is_empty() {
                break;
            }
            self.at += 1;
            let den = self.operand(end);
            nodes = vec![MathNode::Frac {
                num: bare(nodes),
                den: bare(den),
                kind: *kind,
            }];
        }
        nodes
    }

    /// Letters and digits next to each other, or one other thing, with what belongs to it.
    fn operand(&mut self, end: usize) -> Vec<MathNode> {
        let mut out: Vec<MathNode> = Vec::new();
        if matches!(self.sign(), Some('_' | '^')) && self.at < end {
            // In front of what they belong to
            let before = self.at;
            if let (Some(sub), Some(sup)) = self.scripts(end) {
                while self.at < end && self.sign() == Some(' ') {
                    self.at += 1;
                }
                let body = if self.at < end && is_letter(self.chars[self.at]) {
                    self.letters(end)
                } else if self.at < end && self.closing[self.at].is_some() {
                    self.group()
                } else {
                    Vec::new()
                };
                let body = bare(body);
                return vec![MathNode::Prescript { sub, sup, body }];
            }
            self.at = before;
        }
        while self.at < end {
            let c = self.chars[self.at];
            let plain = is_letter(c) || c == '.' && self.is_decimal();
            if !plain && !out.is_empty() {
                break;
            }
            if plain
                && let Some(name) = self.function_name(end)
                && out.is_empty()
            {
                return vec![self.function(name, end)];
            }
            let before = self.at;
            let mut part = if plain {
                self.letters(end)
            } else {
                self.single(end)
            };
            if self.at == before {
                break;
            }
            let script = self.scripts(end);
            if script.0.is_some() || script.1.is_some() {
                let base = MathExpr::new(part.pop().into_iter().collect());
                let nary = match base.nodes.as_slice() {
                    [MathNode::Run(t)] => t.chars().next().and_then(large_operator),
                    _ => None,
                };
                if let (Some(around), Some(MathNode::Run(op))) = (nary, base.nodes.first()) {
                    return vec![self.nary(op.clone(), script, around, end)];
                }
                part.push(MathNode::Script {
                    base: bare(base.nodes),
                    sub: script.0,
                    sup: script.1,
                });
            } else if let [MathNode::Run(t)] = part.as_slice()
                && let Some(around) = t.chars().next().and_then(large_operator)
            {
                let op = t.clone();
                return vec![self.nary(op, (None, None), around, end)];
            }
            out.extend(part);
            if !plain {
                break;
            }
        }
        out
    }

    fn is_decimal(&self) -> bool {
        let digit = |n: usize| self.chars.get(n).is_some_and(char::is_ascii_digit);
        self.at > 0 && digit(self.at - 1) && digit(self.at + 1)
    }

    /// Letters up to one that has an exponent or the like.
    fn letters(&mut self, end: usize) -> Vec<MathNode> {
        let from = self.at;
        while self.at < end {
            let c = self.chars[self.at];
            if !(is_letter(c) || c == '.' && self.is_decimal()) {
                break;
            }
            self.at += 1;
        }
        let mut words: Vec<char> = self.chars[from..self.at].to_vec();
        // Only the last letter, or the last number, is the base of what follows.
        let follows = self
            .sign()
            .is_some_and(|c| "^_┬┴".contains(c) || is_accent(c));
        if !follows {
            return run(words);
        }
        let mut last = words.len() - 1;
        if words[last].is_ascii_digit() {
            while last > 0 && (words[last - 1].is_ascii_digit() || words[last - 1] == '.') {
                last -= 1;
            }
        }
        let base = words.split_off(last);
        let mut out = run(words);
        out.extend(self.decorated(run(base), end));
        out
    }

    /// Accents behind it and limits above or below it.
    fn decorated(&mut self, mut nodes: Vec<MathNode>, end: usize) -> Vec<MathNode> {
        for _ in 0..MAX_DEPTH {
            let Some(c) = self.sign().filter(|_| self.at < end) else {
                break;
            };
            if is_accent(c) {
                self.at += 1;
                nodes = vec![MathNode::Accent {
                    mark: c.to_string(),
                    body: bare(nodes),
                }];
            } else if c == '┬' || c == '┴' {
                self.at += 1;
                let limit = bare(self.operand(end));
                nodes = vec![MathNode::Limit {
                    base: bare(nodes),
                    limit,
                    over: c == '┴',
                }];
            } else {
                break;
            }
        }
        nodes
    }

    fn scripts(&mut self, end: usize) -> (Option<MathExpr>, Option<MathExpr>) {
        let (mut sub, mut sup) = (None, None);
        while self.at < end {
            let slot = match self.sign() {
                Some('_') if sub.is_none() => &mut sub,
                Some('^') if sup.is_none() => &mut sup,
                _ => break,
            };
            self.at += 1;
            // A sign in front, as in `10^-3`
            let mut nodes = Vec::new();
            if self.at < end && matches!(self.chars[self.at], '-' | '−' | '+' | '±') {
                nodes.push(MathNode::Run(self.chars[self.at].to_string()));
                self.at += 1;
            }
            if self.depth <= MAX_DEPTH {
                self.depth += 1;
                let more = if self.at < end
                    && !is_letter(self.chars[self.at])
                    && self.closing[self.at].is_none()
                {
                    self.single(end)
                } else if self.at < end && self.closing[self.at].is_some() {
                    self.group()
                } else {
                    self.letters(end)
                };
                self.depth -= 1;
                nodes.extend(if nodes.is_empty() {
                    bare(more).nodes
                } else {
                    more
                });
            }
            *slot = Some(MathExpr::new(nodes));
        }
        (sub, sup)
    }

    fn nary(
        &mut self,
        op: String,
        (lower, upper): (Option<MathExpr>, Option<MathExpr>),
        around: bool,
        end: usize,
    ) -> MathNode {
        while self.at < end && self.sign() == Some(' ') {
            self.at += 1;
        }
        self.eat('▒');
        let next = self.chars.get(self.at).copied().filter(|_| self.at < end);
        let starts = next.is_some_and(|c| {
            is_letter(c) || self.closing[self.at].is_some() || "√∛∜■█".contains(c)
        });
        let body = if starts && self.depth <= MAX_DEPTH {
            self.depth += 1;
            let nodes = self.fraction(end);
            self.depth -= 1;
            match nodes.as_slice() {
                // These only hold it together.
                [MathNode::Delim { open, .. }] if open.is_empty() => bare(nodes),
                _ => MathExpr::new(nodes),
            }
        } else {
            MathExpr::default()
        };
        MathNode::Nary {
            op,
            lower,
            upper,
            body,
            around,
        }
    }

    /// The name of a function if the letters here are one and something follows.
    fn function_name(&self, end: usize) -> Option<String> {
        let rest = &self.chars[self.at..end];
        let word: String = rest.iter().take_while(|c| is_letter(**c)).collect();
        is_function(&word)?;
        let next = self.at + word.chars().count();
        let next = self.chars.get(next).filter(|_| next < end)?;
        " \u{2061}(^_┬".contains(*next).then_some(word)
    }

    fn function(&mut self, word: String, end: usize) -> MathNode {
        let under = is_function(&word) == Some(true);
        self.at += word.chars().count();
        let mut name = self.decorated(MathExpr::upright(word).nodes, end);
        let (sub, sup) = self.scripts(end);
        name = match (sub, sup) {
            (None, None) => name,
            (Some(limit), None) if under => vec![MathNode::Limit {
                base: MathExpr::new(name),
                limit,
                over: false,
            }],
            (sub, sup) => vec![MathNode::Script {
                base: MathExpr::new(name),
                sub,
                sup,
            }],
        };
        while self.at < end && matches!(self.sign(), Some(' ' | '\u{2061}')) {
            self.at += 1;
        }
        let next = self.chars.get(self.at).copied().filter(|_| self.at < end);
        let starts =
            next.is_some_and(|c| is_letter(c) || self.closing[self.at].is_some() || c == '√');
        let arg = if starts && self.depth <= MAX_DEPTH {
            self.depth += 1;
            let nodes = self.fraction(end);
            self.depth -= 1;
            match nodes.as_slice() {
                [MathNode::Delim { open, .. }] if open.is_empty() => bare(nodes),
                _ => MathExpr::new(nodes),
            }
        } else {
            MathExpr::default()
        };
        MathNode::Func {
            name: MathExpr::new(name),
            arg,
        }
    }

    /// What is in the brackets that begin here.
    fn group(&mut self) -> Vec<MathNode> {
        let open = self.chars[self.at];
        let Some(end) = self.closing[self.at].filter(|_| self.depth <= MAX_DEPTH) else {
            self.at += 1;
            return run(vec![open]);
        };
        self.at += 1;
        let mut parts = vec![self.row(end, &['│', '∣'])];
        let separator = self.sign().filter(|_| self.at < end).unwrap_or('|');
        while self.at < end {
            self.at += 1;
            parts.push(self.row(end, &['│', '∣']));
        }
        let mut close = self.chars[end];
        self.at = end + 1;
        // `├]…┤[`: any brackets, or none
        let (mut open, mut parts) = (open, parts);
        if open == '〖' {
            open = '\0';
            close = '\0';
        } else if open == '├' {
            open = take_first(&mut parts).unwrap_or('\0');
            close = self
                .chars
                .get(self.at)
                .copied()
                .filter(|c| ")]}⟩⌉⌋([{⟨⌈⌊|‖".contains(*c))
                .unwrap_or('\0');
            self.at += usize::from(close != '\0');
        }
        let bracket = |c: char| {
            if c == '\0' {
                String::new()
            } else {
                c.to_string()
            }
        };
        let separator = if separator == '│' { '|' } else { separator };
        vec![MathNode::Delim {
            open: bracket(open),
            close: bracket(close),
            separator: separator.to_string(),
            parts,
        }]
    }

    /// Cells in brackets, divided by `&` and `@`.
    fn cells(&mut self) -> Option<Vec<Vec<MathExpr>>> {
        if self.sign() != Some('(') {
            return None;
        }
        let end = self.closing[self.at]?;
        self.at += 1;
        let mut rows = vec![Vec::new()];
        loop {
            let cell = self.row(end, &['&', '@']);
            if let Some(row) = rows.last_mut() {
                row.push(cell);
            }
            match self.sign().filter(|_| self.at < end) {
                Some('@') => rows.push(Vec::new()),
                Some('&') => {}
                _ => break,
            }
            self.at += 1;
        }
        self.at = end + 1;
        Some(rows)
    }

    fn single(&mut self, end: usize) -> Vec<MathNode> {
        let c = self.chars[self.at];
        if self.literal[self.at] {
            self.at += 1;
            return run(vec![c]);
        }
        if self.depth > MAX_DEPTH {
            self.at += 1;
            return run(vec![c]);
        }
        self.depth += 1;
        let nodes = self.structure(c, end);
        self.depth -= 1;
        self.decorated(nodes, end)
    }

    fn structure(&mut self, c: char, end: usize) -> Vec<MathNode> {
        if self.closing[self.at].is_some() {
            return self.group();
        }
        let start = self.at;
        self.at += 1;
        match c {
            '√' | '∛' | '∜' => {
                let degree = match c {
                    '∛' => Some(MathExpr::text("3")),
                    '∜' => Some(MathExpr::text("4")),
                    _ => None,
                };
                if degree.is_none()
                    && let Some(rows) = self.with_and(end)
                {
                    let [degree, body] = rows;
                    return vec![MathNode::Radical {
                        degree: Some(degree),
                        body,
                    }];
                }
                let body = bare(self.operand(end));
                vec![MathNode::Radical { degree, body }]
            }
            '■' => match self.cells() {
                Some(rows) => vec![MathNode::Matrix { rows }],
                None => run(vec![c]),
            },
            '█' => match self.cells() {
                Some(rows) => {
                    let line = |cells: Vec<MathExpr>| {
                        let mut nodes = Vec::new();
                        for (n, cell) in cells.into_iter().enumerate() {
                            if n > 0 {
                                nodes.push(MathNode::Run("&".into()));
                            }
                            nodes.extend(cell.nodes);
                        }
                        MathExpr::new(nodes)
                    };
                    vec![MathNode::Lines(rows.into_iter().map(line).collect())]
                }
                None => run(vec![c]),
            },
            '▭' => vec![MathNode::Boxed(bare(self.operand(end)))],
            '"' => {
                let rest = &self.chars[self.at..end];
                let Some(long) = rest.iter().position(|c| *c == '"') else {
                    return run(vec![c]);
                };
                let text = rest[..long].iter().collect();
                self.at += long + 1;
                let look = MathLook::NORMAL;
                vec![MathNode::Styled { text, look }]
            }
            _ if OVER.contains(&c) || UNDER.contains(&c) => {
                let brackets = self.closing.get(self.at).copied().flatten();
                let body = if brackets.is_some() && self.at < end {
                    bare(self.group())
                } else {
                    bare(self.operand(end))
                };
                let over = OVER.contains(&c);
                if c == '¯' || c == '▁' {
                    vec![MathNode::Bar { over, body }]
                } else {
                    let mark = c.to_string();
                    vec![MathNode::Brace { mark, over, body }]
                }
            }
            '|' | '‖' => {
                // Up to the next one: an absolute value
                let rest = &self.chars[self.at..end];
                let Some(long) = rest.iter().position(|n| *n == c).filter(|n| *n > 0) else {
                    return run(vec![c]);
                };
                let to = self.at + long;
                let inside = self.closing[self.at..to]
                    .iter()
                    .flatten()
                    .all(|close| *close < to);
                if !inside {
                    return run(vec![c]);
                }
                let body = self.row(to, &[]);
                self.at = to + 1;
                let c = c.to_string();
                vec![MathNode::fenced(&c, body, &c)]
            }
            '^' | '_' | '/' | '⁄' | '∕' | '¦' if self.at == start + 1 => run(vec![c]),
            _ => run(vec![c]),
        }
    }

    /// `(3&x)`: two parts in brackets.
    fn with_and(&mut self, end: usize) -> Option<[MathExpr; 2]> {
        let before = self.at;
        let close = self.closing.get(self.at).copied().flatten()?;
        if close >= end || !self.chars[self.at..close].contains(&'&') {
            return None;
        }
        let rows = self.cells();
        let row = rows.and_then(|mut rows| (rows.len() == 1).then(|| rows.remove(0)));
        let parts = row.and_then(|r| <[MathExpr; 2]>::try_from(r).ok());
        if parts.is_none() {
            self.at = before;
        }
        parts
    }
}

fn take_first(parts: &mut [MathExpr]) -> Option<char> {
    let first = parts.first_mut()?;
    let MathNode::Run(text) = first.nodes.first_mut()? else {
        return None;
    };
    let c = text.chars().next()?;
    if !"([{⟨⌈⌊|‖)]}⟩⌉⌋".contains(c) {
        return None;
    }
    text.remove(0);
    if text.is_empty() {
        first.nodes.remove(0);
    }
    Some(c)
}

fn is_letter(c: char) -> bool {
    c.is_alphanumeric()
        || matches!(
            c,
            '∞' | '′' | '″' | '∂' | '∇' | '∆' | '°' | '\u{e000}'..='\u{f8ff}'
        )
}

fn run(chars: Vec<char>) -> Vec<MathNode> {
    if chars.is_empty() {
        Vec::new()
    } else {
        vec![MathNode::Run(chars.into_iter().collect())]
    }
}

/// Without brackets that only held it together.
fn bare(mut nodes: Vec<MathNode>) -> MathExpr {
    if let [
        MathNode::Delim {
            open, close, parts, ..
        },
    ] = nodes.as_mut_slice()
        && parts.len() == 1
        && (open == "(" && close == ")" || open.is_empty() && close.is_empty())
    {
        return parts.remove(0);
    }
    MathExpr::new(nodes)
}

pub(super) fn write(expr: &MathExpr) -> String {
    let mut out = String::new();
    row(expr, &mut out);
    out.trim_end().to_string()
}

fn row(expr: &MathExpr, out: &mut String) {
    let mut nodes = expr.nodes.iter().peekable();
    while let Some(n) = nodes.next() {
        node(n, out);
        // What stands directly behind a structure would become part of it.
        let ends = !matches!(n, MathNode::Run(_) | MathNode::Styled { .. });
        let letter = |t: &str| t.starts_with(|c: char| is_letter(c) || "(^_".contains(c));
        let next = match nodes.peek() {
            Some(MathNode::Run(t) | MathNode::Styled { text: t, .. }) => letter(t),
            Some(_) => true,
            None => false,
        };
        let open = matches!(n, MathNode::Nary { body, .. } | MathNode::Func { arg: body, .. } if body.is_empty());
        if ends && next && !open {
            out.push(' ');
        }
        // `ab` in front of a base would go along with it, but not into it.
        if !ends
            && let Some(MathNode::Frac { .. }) = nodes.peek()
            && out.ends_with(is_letter)
        {
            out.push(' ');
        }
    }
}

fn text(text: &str, out: &mut String) {
    for c in text.chars() {
        if c == ' ' || SPECIAL.contains(c) && c != '&' {
            out.push('\\');
        }
        out.push(c);
    }
}

fn is_single(expr: &MathExpr) -> bool {
    match expr.nodes.as_slice() {
        [MathNode::Run(t)] => !t.is_empty() && t.chars().all(is_letter),
        _ => false,
    }
}

/// As a part of a structure: in brackets that go away again if it has to be held together.
fn part(expr: &MathExpr, out: &mut String) {
    if is_single(expr) {
        row(expr, out);
    } else {
        out.push('(');
        row(expr, out);
        out.push(')');
    }
}

/// What an operator or function is applied to, where round brackets would stay.
fn operand(expr: &MathExpr, out: &mut String) {
    let simple = match expr.nodes.as_slice() {
        [] => return,
        [MathNode::Run(t)] => t.chars().all(is_letter),
        [
            MathNode::Frac { .. }
            | MathNode::Script { .. }
            | MathNode::Radical { .. }
            | MathNode::Delim { .. },
        ] => true,
        _ => false,
    };
    if simple {
        row(expr, out);
    } else {
        out.push('〖');
        row(expr, out);
        out.push('〗');
    }
}

fn cells(rows: &[Vec<MathExpr>], out: &mut String) {
    out.push('(');
    for (n, cells) in rows.iter().enumerate() {
        if n > 0 {
            out.push('@');
        }
        for (n, cell) in cells.iter().enumerate() {
            if n > 0 {
                out.push('&');
            }
            row(cell, out);
        }
    }
    out.push(')');
}

fn scripts(sub: Option<&MathExpr>, sup: Option<&MathExpr>, out: &mut String) {
    for (sign, script) in [('_', sub), ('^', sup)] {
        if let Some(script) = script {
            out.push(sign);
            part(script, out);
        }
    }
}

fn node(node: &MathNode, out: &mut String) {
    match node {
        MathNode::Run(t) => text(t, out),
        MathNode::Styled { text: t, look } if look.normal => {
            out.push('"');
            out.push_str(&t.replace('"', "”"));
            out.push('"');
        }
        MathNode::Styled { text: t, look } => {
            out.extend(t.chars().map(|c| shaped_letter(c, *look).unwrap_or(c)));
        }
        MathNode::Frac { num, den, kind } => {
            part(num, out);
            let sign = FRACTIONS.iter().find(|(_, k)| k == kind);
            out.push(sign.map_or('/', |(c, _)| *c));
            part(den, out);
        }
        MathNode::Radical { degree, body } => {
            out.push('√');
            if let Some(degree) = degree {
                cells(&[vec![degree.clone(), body.clone()]], out);
            } else {
                part(body, out);
            }
        }
        MathNode::Script { base, sub, sup } => {
            let one = |t: &str| t.chars().count() == 1 || t.chars().all(|c| c.is_ascii_digit());
            match base.nodes.as_slice() {
                [MathNode::Run(t)] if one(t) => row(base, out),
                [MathNode::Accent { .. } | MathNode::Styled { .. }] => row(base, out),
                [MathNode::Delim { open, .. }] if open != "(" => row(base, out),
                _ => {
                    out.push('(');
                    row(base, out);
                    out.push(')');
                }
            }
            scripts(sub.as_ref(), sup.as_ref(), out);
        }
        MathNode::Prescript { sub, sup, body } => {
            scripts(Some(sub), Some(sup), out);
            out.push(' ');
            part(body, out);
        }
        MathNode::Nary {
            op,
            lower,
            upper,
            body,
            ..
        } => {
            out.push_str(op);
            scripts(lower.as_ref(), upper.as_ref(), out);
            out.push('▒');
            operand(body, out);
        }
        MathNode::Matrix { rows } => {
            out.push('■');
            cells(rows, out);
        }
        MathNode::Lines(lines) => {
            out.push('█');
            let lines: Vec<_> = lines.iter().map(|l| vec![l.clone()]).collect();
            cells(&lines, out);
        }
        MathNode::Delim {
            open,
            close,
            separator,
            parts,
        } => {
            let usual = OPENING
                .iter()
                .any(|(o, c)| open.starts_with(*o) && close.starts_with(*c));
            if !usual && open == close && (open == "|" || open == "‖") && parts.len() == 1 {
                out.push_str(open);
                row(&parts[0], out);
                out.push_str(close);
                return;
            }
            if !usual {
                out.push('├');
            }
            out.push_str(open);
            for (n, p) in parts.iter().enumerate() {
                if n > 0 {
                    out.push_str(if separator == "|" { "│" } else { separator });
                }
                row(p, out);
            }
            if !usual {
                out.push('┤');
            }
            out.push_str(close);
        }
        MathNode::Func { name, arg } => {
            match name.nodes.as_slice() {
                [
                    MathNode::Limit {
                        base,
                        limit,
                        over: false,
                    },
                ] => {
                    out.push_str(&base.letters());
                    out.push('┬');
                    part(limit, out);
                }
                [MathNode::Script { base, sub, sup }] => {
                    out.push_str(&base.letters());
                    scripts(sub.as_ref(), sup.as_ref(), out);
                }
                _ => out.push_str(&name.letters()),
            }
            out.push('\u{2061}');
            operand(arg, out);
        }
        MathNode::Accent { mark, body } => {
            let one = matches!(body.nodes.as_slice(), [MathNode::Run(t)] if t.chars().count() == 1);
            if one {
                row(body, out);
            } else {
                out.push('(');
                row(body, out);
                out.push(')');
            }
            out.push_str(mark);
        }
        MathNode::Bar { over, body } => {
            out.push(if *over { '¯' } else { '▁' });
            part(body, out);
        }
        MathNode::Brace { mark, body, .. } => {
            out.push_str(mark);
            part(body, out);
        }
        MathNode::Limit { base, limit, over } => {
            match base.nodes.as_slice() {
                [MathNode::Brace { .. }] => row(base, out),
                [MathNode::Run(t)] if t.chars().count() == 1 => row(base, out),
                _ => {
                    out.push('(');
                    row(base, out);
                    out.push(')');
                }
            }
            out.push(if *over { '┴' } else { '┬' });
            part(limit, out);
        }
        MathNode::Boxed(body) => {
            out.push('▭');
            part(body, out);
        }
        MathNode::Numbered { body, number } => {
            row(body, out);
            out.push('#');
            row(number, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn latex(unicode: &str) -> String {
        parse(unicode).to_linear()
    }

    #[test]
    fn typed_equations_are_built() {
        for (typed, built) in [
            ("a/b", r"\frac{a}{b}"),
            ("(a+b)/c", r"\frac{a+b}{c}"),
            ("x^2/y_i", r"\frac{x^{2}}{y_{i}}"),
            ("E=mc^2", r"E=mc^{2}"),
            ("x^2 y", r"x^{2}y"),
            ("10^-3", r"10^{-3}"),
            (r"\alpha+\beta", r"\alpha+\beta"),
            (r"\sqrt(x+1)", r"\sqrt{x+1}"),
            (r"√(3&x)", r"\sqrt[3]{x}"),
            (r"\sum_(k=0)^n x^k", r"\sum_{k=0}^{n}{x^{k}}"),
            (r"\int_0^1▒〖f(x)dx〗", r"\int_{0}^{1}{f(x)dx}"),
            ("[1/2]", r"\left[\frac{1}{2}\right]"),
            (
                r"\matrix(a&b@c&d)",
                r"\begin{matrix} a & b \\ c & d \end{matrix}",
            ),
            ("sin x", r"\sin{x}"),
            ("sin^2 x", r"\sin^{2}{x}"),
            (r"lim_(x\to 0) f", r"\lim_{x\to0}{f}"),
            (r"x\hat", r"\hat{x}"),
            ("|x|", r"\left|x\right|"),
            ("E=m#(1)", r"E=m \tag{1}"),
            ("n¦k", r"\genfrac{}{}{0pt}{}{n}{k}"),
            (r#""if "x"#, r"\text{if }x"),
        ] {
            assert_eq!(latex(typed), built, "{typed}");
        }
    }

    #[test]
    fn written_text_is_read_the_same() {
        for source in [
            r"\frac{a+b}{c} + \sqrt[3]{x^2 + 1}",
            r"\int_{0}^{\infty} e^{-x^2} dx = \frac{\sqrt{\pi}}{2}",
            r"\sum_{k=0}^n \binom{n}{k} x^k a^{n-k}",
            r"\lim_{x \to 0} \frac{\sin x}{x} = 1",
            r"\sin^{-1} \theta + \log_2 8",
            r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}",
            r"f(x) = \begin{cases} x, & x \ge 0 \\ -x, & x < 0 \end{cases}",
            r"\begin{aligned} a &= b \\ &= c + d \end{aligned}",
            r"\hat{x} + \vec{v} + \overline{ab} + \underbrace{a+b}_{n}",
            r"\left[ \frac{1}{2} \right)",
            r"E = mc^2 \tag{1}",
            r"\boxed{x_i^2} + \left|y\right|",
            r"x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}",
            r"(a+b)^2 = a^2 + 2ab + b^2",
        ] {
            let expr = MathExpr::parse_linear(source);
            let written = write(&expr);
            assert_eq!(parse(&written), expr, "{source} became {written}");
        }
    }

    #[test]
    fn broken_text_is_no_problem() {
        for text in [
            "/", "a/", "^", "x^", "_^_", "(", ")(", "√", "■(", "■(a&", "├", "├(┤", "\\", "\"a",
            "|", "||", "a/b/c/", "#", "#(", "sin", "sin ", "∑_", "∑^▒", "〖〗", "¯", "x┬", "((((",
        ] {
            let _ = write(&parse(text));
        }
        assert!(parse(&"(".repeat(50_000)).depth() < 100);
        assert!(parse(&("(".repeat(5000) + &")".repeat(5000))).depth() < 100);
        let _ = parse(&"√".repeat(50_000));
        let _ = parse(&"x^".repeat(50_000));
        let _ = parse(&"a/".repeat(5_000));
    }
}
