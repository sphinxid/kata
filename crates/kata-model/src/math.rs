use serde::{Deserialize, Serialize};

/// Office Math Markup Language (OMML, `<m:oMath>`) expression tree (`TC-OBJ-005`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MathExpr {
    pub nodes: Vec<MathNode>,
}

impl MathExpr {
    pub fn new(nodes: Vec<MathNode>) -> Self {
        Self { nodes }
    }

    /// Parses a LaTeX-style linear math string into a structured OMML AST.
    ///
    /// Supports:
    /// - `\frac{num}{den}` (fractions)
    /// - `\sqrt{body}` and `\sqrt[deg]{body}` (radicals)
    /// - `\int_{low}^{high} body`, `\sum_{low}^{high} body`, `\prod_{low}^{high} body` (n-ary operators)
    /// - `\matrix{a & b \\ c & d}` (matrices)
    /// - `base^{sup}`, `base_{sub}`, `base_{sub}^{sup}` (scripts)
    /// - `(...)`, `[...]` (delimiters)
    pub fn parse_linear(input: &str) -> Self {
        let mut p = LinearParser::new(input);
        Self {
            nodes: p.parse_until(&[]),
        }
    }

    /// Converts the expression back into readable linear text (for plain-text extraction / search / Markdown).
    pub fn to_linear(&self) -> String {
        let mut out = String::new();
        for n in &self.nodes {
            n.write_linear(&mut out);
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}

/// Structured OMML math AST node (`<m:r>`, `<m:f>`, `<m:rad>`, `<m:sSup>`, `<m:sSub>`, `<m:sSubSup>`, `<m:nary>`, `<m:m>`, `<m:d>`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MathNode {
    /// Math text run (`<m:r><m:t>...</m:t></m:r>`).
    Run(String),
    /// Fraction (`<m:f><m:num>...</m:num><m:den>...</m:den></m:f>`).
    Frac { num: MathExpr, den: MathExpr },
    /// Radical / nth root (`<m:rad><m:deg>...</m:deg><m:e>...</m:e></m:rad>`).
    Radical {
        degree: Option<MathExpr>,
        body: MathExpr,
    },
    /// Base with optional subscript and/or superscript (`<m:sSub>`, `<m:sSup>`, `<m:sSubSup>`).
    Script {
        base: Box<MathNode>,
        sub: Option<MathExpr>,
        sup: Option<MathExpr>,
    },
    /// N-ary operator with lower/upper limits (`<m:nary>`), e.g., `∫`, `∑`, `∏`.
    Nary {
        op: String,
        lower: Option<MathExpr>,
        upper: Option<MathExpr>,
        body: MathExpr,
    },
    /// Matrix (`<m:m><m:mr><m:e>...</m:e></m:mr></m:m>`).
    Matrix { rows: Vec<Vec<MathExpr>> },
    /// Delimited expression (`<m:d>`), e.g., `(...)` or `[...]`.
    Delim {
        open: String,
        close: String,
        body: MathExpr,
    },
}

impl MathNode {
    fn write_linear(&self, out: &mut String) {
        match self {
            Self::Run(s) => out.push_str(s),
            Self::Frac { num, den } => {
                out.push_str("\\frac{");
                out.push_str(&num.to_linear());
                out.push_str("}{");
                out.push_str(&den.to_linear());
                out.push('}');
            }
            Self::Radical { degree, body } => {
                out.push_str("\\sqrt");
                if let Some(d) = degree {
                    out.push('[');
                    out.push_str(&d.to_linear());
                    out.push(']');
                }
                out.push('{');
                out.push_str(&body.to_linear());
                out.push('}');
            }
            Self::Script { base, sub, sup } => {
                base.write_linear(out);
                if let Some(s) = sub {
                    out.push_str("_{");
                    out.push_str(&s.to_linear());
                    out.push('}');
                }
                if let Some(s) = sup {
                    out.push_str("^{");
                    out.push_str(&s.to_linear());
                    out.push('}');
                }
            }
            Self::Nary {
                op,
                lower,
                upper,
                body,
            } => {
                match op.as_str() {
                    "∫" => out.push_str("\\int"),
                    "∑" => out.push_str("\\sum"),
                    "∏" => out.push_str("\\prod"),
                    other => out.push_str(other),
                }
                if let Some(l) = lower {
                    out.push_str("_{");
                    out.push_str(&l.to_linear());
                    out.push('}');
                }
                if let Some(u) = upper {
                    out.push_str("^{");
                    out.push_str(&u.to_linear());
                    out.push('}');
                }
                if !body.is_empty() {
                    out.push(' ');
                    out.push_str(&body.to_linear());
                }
            }
            Self::Matrix { rows } => {
                out.push_str("\\matrix{");
                for (ri, row) in rows.iter().enumerate() {
                    if ri > 0 {
                        out.push_str(" \\\\ ");
                    }
                    for (ci, cell) in row.iter().enumerate() {
                        if ci > 0 {
                            out.push_str(" & ");
                        }
                        out.push_str(&cell.to_linear());
                    }
                }
                out.push('}');
            }
            Self::Delim { open, close, body } => {
                out.push_str(open);
                out.push_str(&body.to_linear());
                out.push_str(close);
            }
        }
    }
}

struct LinearParser<'a> {
    chars: Vec<char>,
    pos: usize,
    _src: &'a str,
}

impl<'a> LinearParser<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            chars: src.chars().collect(),
            pos: 0,
            _src: src,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    fn skip_ws(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.pos += 1;
        }
    }

    fn parse_until(&mut self, stops: &[char]) -> Vec<MathNode> {
        let mut nodes = Vec::new();
        while let Some(c) = self.peek() {
            if stops.contains(&c) {
                break;
            }
            if c.is_whitespace() {
                self.pos += 1;
                continue;
            }
            if let Some(atom) = self.parse_scripted_atom() {
                nodes.push(atom);
            }
        }
        nodes
    }

    fn parse_scripted_atom(&mut self) -> Option<MathNode> {
        let mut atom = self.parse_atom()?;
        // Attach any trailing subscripts / superscripts (`_` and `^`)
        let mut sub: Option<MathExpr> = None;
        let mut sup: Option<MathExpr> = None;
        loop {
            self.skip_ws();
            match self.peek() {
                Some('_') if sub.is_none() => {
                    self.pos += 1;
                    sub = Some(self.parse_script_arg());
                }
                Some('^') if sup.is_none() => {
                    self.pos += 1;
                    sup = Some(self.parse_script_arg());
                }
                _ => break,
            }
        }
        if sub.is_some() || sup.is_some() {
            atom = MathNode::Script {
                base: Box::new(atom),
                sub,
                sup,
            };
        }
        Some(atom)
    }

    fn parse_group(&mut self) -> MathExpr {
        self.skip_ws();
        if self.peek() == Some('{') {
            self.pos += 1;
            let nodes = self.parse_until(&['}']);
            if self.peek() == Some('}') {
                self.pos += 1;
            }
            MathExpr::new(nodes)
        } else if let Some(atom) = self.parse_atom() {
            MathExpr::new(vec![atom])
        } else {
            MathExpr::default()
        }
    }

    fn parse_script_arg(&mut self) -> MathExpr {
        self.skip_ws();
        if self.peek() == Some('{') {
            self.parse_group()
        } else if let Some(ch) = self.next() {
            MathExpr::new(vec![MathNode::Run(ch.to_string())])
        } else {
            MathExpr::default()
        }
    }

    fn parse_atom(&mut self) -> Option<MathNode> {
        self.skip_ws();
        let ch = self.peek()?;
        match ch {
            '\\' => {
                self.pos += 1;
                let mut cmd = String::new();
                while let Some(c) = self.peek() {
                    if c.is_ascii_alphabetic() {
                        cmd.push(c);
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                if cmd.is_empty() {
                    let sym = self.next()?;
                    return Some(MathNode::Run(sym.to_string()));
                }
                match cmd.as_str() {
                    "frac" => {
                        let num = self.parse_group();
                        let den = self.parse_group();
                        Some(MathNode::Frac { num, den })
                    }
                    "sqrt" => {
                        self.skip_ws();
                        let degree = if self.peek() == Some('[') {
                            self.pos += 1;
                            let deg = MathExpr::new(self.parse_until(&[']']));
                            if self.peek() == Some(']') {
                                self.pos += 1;
                            }
                            Some(deg)
                        } else {
                            None
                        };
                        let body = self.parse_group();
                        Some(MathNode::Radical { degree, body })
                    }
                    "int" | "sum" | "prod" => {
                        let op = match cmd.as_str() {
                            "int" => "∫",
                            "sum" => "∑",
                            _ => "∏",
                        }
                        .to_string();
                        let mut lower = None;
                        let mut upper = None;
                        loop {
                            self.skip_ws();
                            match self.peek() {
                                Some('_') if lower.is_none() => {
                                    self.pos += 1;
                                    lower = Some(self.parse_script_arg());
                                }
                                Some('^') if upper.is_none() => {
                                    self.pos += 1;
                                    upper = Some(self.parse_script_arg());
                                }
                                _ => break,
                            }
                        }
                        self.skip_ws();
                        let body = if self.peek() == Some('{') {
                            self.parse_group()
                        } else if let Some(b) = self.parse_scripted_atom() {
                            MathExpr::new(vec![b])
                        } else {
                            MathExpr::default()
                        };
                        Some(MathNode::Nary {
                            op,
                            lower,
                            upper,
                            body,
                        })
                    }
                    "matrix" => {
                        self.skip_ws();
                        let mut rows: Vec<Vec<MathExpr>> = Vec::new();
                        if self.peek() == Some('{') {
                            self.pos += 1;
                            let mut cur_row: Vec<MathExpr> = Vec::new();
                            let mut cur_cell: Vec<MathNode> = Vec::new();
                            while let Some(c) = self.peek() {
                                if c == '}' {
                                    self.pos += 1;
                                    break;
                                }
                                if c == '&' {
                                    self.pos += 1;
                                    cur_row.push(MathExpr::new(std::mem::take(&mut cur_cell)));
                                } else if c == '\\' && self.chars.get(self.pos + 1) == Some(&'\\') {
                                    self.pos += 2;
                                    cur_row.push(MathExpr::new(std::mem::take(&mut cur_cell)));
                                    rows.push(std::mem::take(&mut cur_row));
                                } else if c.is_whitespace() {
                                    self.pos += 1;
                                } else if let Some(atom) = self.parse_atom() {
                                    cur_cell.push(atom);
                                } else {
                                    self.pos += 1;
                                }
                            }
                            if !cur_cell.is_empty() || !cur_row.is_empty() {
                                cur_row.push(MathExpr::new(cur_cell));
                                rows.push(cur_row);
                            }
                        }
                        Some(MathNode::Matrix { rows })
                    }
                    "alpha" => Some(MathNode::Run("α".into())),
                    "beta" => Some(MathNode::Run("β".into())),
                    "gamma" => Some(MathNode::Run("γ".into())),
                    "delta" => Some(MathNode::Run("δ".into())),
                    "pi" => Some(MathNode::Run("π".into())),
                    "theta" => Some(MathNode::Run("θ".into())),
                    "infty" => Some(MathNode::Run("∞".into())),
                    "pm" => Some(MathNode::Run("±".into())),
                    "times" => Some(MathNode::Run("×".into())),
                    "cdot" => Some(MathNode::Run("·".into())),
                    "le" => Some(MathNode::Run("≤".into())),
                    "ge" => Some(MathNode::Run("≥".into())),
                    "neq" => Some(MathNode::Run("≠".into())),
                    other => Some(MathNode::Run(other.to_string())),
                }
            }
            '(' => {
                self.pos += 1;
                let inner = MathExpr::new(self.parse_until(&[')']));
                if self.peek() == Some(')') {
                    self.pos += 1;
                }
                Some(MathNode::Delim {
                    open: "(".into(),
                    close: ")".into(),
                    body: inner,
                })
            }
            '{' => {
                let g = self.parse_group();
                if g.nodes.len() == 1 {
                    g.nodes.into_iter().next()
                } else {
                    Some(MathNode::Delim {
                        open: String::new(),
                        close: String::new(),
                        body: g,
                    })
                }
            }
            _ => {
                self.pos += 1;
                Some(MathNode::Run(ch.to_string()))
            }
        }
    }
}
