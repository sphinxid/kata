//! Equations edited where they are: the cursor goes into fractions and roots, and what is typed
//! turns into them.

use kata_io::ClipboardBundle;
use kata_layout::math::INVITATION;
use kata_layout::{DrawCommand, LaidOutMathBox, MathLayouter, MathPlace};
use kata_model::{
    DocOp, DocPos, InlineKind, LinearFormat, MathAlign, MathChange, MathCursor, MathEditor,
    MathExpr, MathLook, MathNode, MathStep, Run, RunProps, Selection, Transaction,
};
use kata_primitives::{Color, HalfPt, NodeId, PointTwip, Twip};

use crate::controller::{AppController, Modifiers, RibbonTab, UiKey};
use crate::theme::WordPalette;
use kata_render::UiDrawCmd;

/// The equation the cursor is in.
#[derive(Clone, Debug)]
pub struct EquationEdit {
    pub para: NodeId,
    pub offset: usize,
    pub cursor: MathCursor,
    /// The selection of the document while it is edited. If that is another one, the user went
    /// elsewhere.
    selection: Selection,
}

/// How equations are typed.
#[derive(Clone, Debug, Default)]
pub struct EquationTyping {
    pub format: LinearFormat,
    /// Words instead of letters of a formula.
    pub words: bool,
    /// What was copied in an equation.
    copied: Option<(String, MathExpr)>,
}

/// Equations ready to use: name and LaTeX.
pub(crate) const EQUATIONS: &[(&str, &str)] = &[
    ("Area of Circle", r"A = \pi r^2"),
    (
        "Binomial Theorem",
        r"(x+a)^n = \sum_{k=0}^{n} {\binom{n}{k} x^k a^{n-k}}",
    ),
    (
        "Expansion of a Sum",
        r"(1+x)^n = 1 + \frac{nx}{1!} + \frac{n(n-1)x^2}{2!} + \cdots",
    ),
    (
        "Fourier Series",
        r"f(x) = a_0 + \sum_{n=1}^{\infty} {\left( a_n \cos \frac{n\pi x}{L} + b_n \sin \frac{n\pi x}{L} \right)}",
    ),
    ("Pythagorean Theorem", r"a^2 + b^2 = c^2"),
    (
        "Quadratic Formula",
        r"x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}",
    ),
    (
        "Taylor Expansion",
        r"e^x = 1 + \frac{x}{1!} + \frac{x^2}{2!} + \frac{x^3}{3!} + \cdots, \quad -\infty < x < \infty",
    ),
    (
        "Trig Identity 1",
        r"\sin \alpha \pm \sin \beta = 2 \sin{\frac{1}{2}(\alpha \pm \beta)} \cos{\frac{1}{2}(\alpha \mp \beta)}",
    ),
    (
        "Trig Identity 2",
        r"\cos \alpha + \cos \beta = 2 \cos{\frac{1}{2}(\alpha + \beta)} \cos{\frac{1}{2}(\alpha - \beta)}",
    ),
];

/// A kind of structure with the sections of its gallery.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Structures {
    Fractions,
    Scripts,
    Radicals,
    Integrals,
    LargeOperators,
    Brackets,
    Functions,
    Accents,
    Limits,
    Operators,
    Matrices,
}

type Templates = &'static [(&'static str, &'static [(&'static str, &'static str)])];

impl Structures {
    pub const ALL: [Self; 11] = [
        Self::Fractions,
        Self::Scripts,
        Self::Radicals,
        Self::Integrals,
        Self::LargeOperators,
        Self::Brackets,
        Self::Functions,
        Self::Accents,
        Self::Limits,
        Self::Operators,
        Self::Matrices,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Fractions => "Fraction",
            Self::Scripts => "Script",
            Self::Radicals => "Radical",
            Self::Integrals => "Integral",
            Self::LargeOperators => "Large Operator",
            Self::Brackets => "Bracket",
            Self::Functions => "Function",
            Self::Accents => "Accent",
            Self::Limits => "Limit and Log",
            Self::Operators => "Operator",
            Self::Matrices => "Matrix",
        }
    }

    /// What is in the gallery: titles, and name and LaTeX of each structure.
    pub(crate) fn templates(self) -> Templates {
        match self {
            Self::Fractions => &[
                (
                    "Fraction",
                    &[
                        ("Stacked Fraction", r"\frac{}{}"),
                        ("Skewed Fraction", r"\sfrac{}{}"),
                        ("Linear Fraction", "linear"),
                    ],
                ),
                (
                    "Common Fraction",
                    &[
                        ("dy over dx", r"\frac{dy}{dx}"),
                        ("cap delta y over cap delta x", r"\frac{\Delta y}{\Delta x}"),
                        ("partial y over partial x", r"\frac{\partial y}{\partial x}"),
                        ("delta y over delta x", r"\frac{\delta y}{\delta x}"),
                        ("pi over 2", r"\frac{\pi}{2}"),
                    ],
                ),
            ],
            Self::Scripts => &[
                (
                    "Subscripts and Superscripts",
                    &[
                        ("Superscript", r"{}^{}"),
                        ("Subscript", r"{}_{}"),
                        ("Subscript-Superscript", r"{}_{}^{}"),
                        ("Left Subscript-Superscript", r"{}_{}^{}{}"),
                    ],
                ),
                (
                    "Common Subscripts and Superscripts",
                    &[
                        ("x sub y squared", r"x_{y^2}"),
                        ("e to the minus i omega t", r"e^{-i\omega t}"),
                        ("x squared", r"x^2"),
                        ("Y left superscript n, left subscript 1", r"{}_{1}^{n}Y"),
                    ],
                ),
            ],
            Self::Radicals => &[
                (
                    "Radicals",
                    &[
                        ("Square Root", r"\sqrt{}"),
                        ("Radical with Degree", r"\sqrt[]{}"),
                        ("Square Root with Degree", r"\sqrt[2]{}"),
                        ("Cubic Root", r"\sqrt[3]{}"),
                    ],
                ),
                (
                    "Common Radicals",
                    &[
                        ("Quadratic formula", r"\frac{-b \pm \sqrt{b^2-4ac}}{2a}"),
                        ("Square root of a squared plus b squared", r"\sqrt{a^2+b^2}"),
                    ],
                ),
            ],
            Self::Integrals => &[
                (
                    "Integrals",
                    &[
                        ("Integral", r"\int "),
                        ("Integral with Limits", r"\int_{}^{}"),
                        ("Integral with Stacked Limits", r"\int\limits_{}^{}"),
                        ("Double Integral", r"\iint "),
                        ("Double Integral with Limits", r"\iint_{}^{}"),
                        ("Double Integral with Stacked Limits", r"\iint\limits_{}^{}"),
                        ("Triple Integral", r"\iiint "),
                        ("Triple Integral with Limits", r"\iiint_{}^{}"),
                        (
                            "Triple Integral with Stacked Limits",
                            r"\iiint\limits_{}^{}",
                        ),
                    ],
                ),
                (
                    "Contour Integrals",
                    &[
                        ("Contour Integral", r"\oint "),
                        ("Contour Integral with Limits", r"\oint_{}^{}"),
                        (
                            "Contour Integral with Stacked Limits",
                            r"\oint\limits_{}^{}",
                        ),
                        ("Surface Integral", r"\oiint "),
                        ("Surface Integral with Limits", r"\oiint_{}^{}"),
                        (
                            "Surface Integral with Stacked Limits",
                            r"\oiint\limits_{}^{}",
                        ),
                        ("Volume Integral", r"\oiiint "),
                        ("Volume Integral with Limits", r"\oiiint_{}^{}"),
                        (
                            "Volume Integral with Stacked Limits",
                            r"\oiiint\limits_{}^{}",
                        ),
                    ],
                ),
                (
                    "Differentials",
                    &[
                        ("Differential x", r"dx"),
                        ("Differential y", r"dy"),
                        ("Differential theta", r"d\theta"),
                    ],
                ),
            ],
            Self::LargeOperators => &[
                (
                    "Summations",
                    &[
                        ("Summation", r"\sum "),
                        ("Summation with Limits", r"\sum_{}^{}"),
                        (
                            "Summation with Subscript/Superscript Limits",
                            r"\sum\nolimits_{}^{}",
                        ),
                        ("Summation with Lower Limit", r"\sum_{}"),
                        ("Summation with Subscript Lower Limit", r"\sum\nolimits_{}"),
                    ],
                ),
                (
                    "Products and Co-Products",
                    &[
                        ("Product", r"\prod "),
                        ("Product with Limits", r"\prod_{}^{}"),
                        (
                            "Product with Subscript/Superscript Limits",
                            r"\prod\nolimits_{}^{}",
                        ),
                        ("Product with Lower Limit", r"\prod_{}"),
                        ("Product with Subscript Lower Limit", r"\prod\nolimits_{}"),
                        ("Co-Product", r"\coprod "),
                        ("Co-Product with Limits", r"\coprod_{}^{}"),
                        (
                            "Co-Product with Subscript/Superscript Limits",
                            r"\coprod\nolimits_{}^{}",
                        ),
                        ("Co-Product with Lower Limit", r"\coprod_{}"),
                        (
                            "Co-Product with Subscript Lower Limit",
                            r"\coprod\nolimits_{}",
                        ),
                    ],
                ),
                (
                    "Unions and Intersections",
                    &[
                        ("Union", r"\bigcup "),
                        ("Union with Limits", r"\bigcup_{}^{}"),
                        (
                            "Union with Subscript/Superscript Limits",
                            r"\bigcup\nolimits_{}^{}",
                        ),
                        ("Union with Lower Limit", r"\bigcup_{}"),
                        ("Union with Subscript Lower Limit", r"\bigcup\nolimits_{}"),
                        ("Intersection", r"\bigcap "),
                        ("Intersection with Limits", r"\bigcap_{}^{}"),
                        (
                            "Intersection with Subscript/Superscript Limits",
                            r"\bigcap\nolimits_{}^{}",
                        ),
                        ("Intersection with Lower Limit", r"\bigcap_{}"),
                        (
                            "Intersection with Subscript Lower Limit",
                            r"\bigcap\nolimits_{}",
                        ),
                    ],
                ),
                (
                    "Other Large Operators",
                    &[
                        ("Logical Or", r"\bigvee "),
                        ("Logical Or with Limits", r"\bigvee_{}^{}"),
                        ("Logical Or with Lower Limit", r"\bigvee_{}"),
                        ("Logical And", r"\bigwedge "),
                        ("Logical And with Limits", r"\bigwedge_{}^{}"),
                        ("Logical And with Lower Limit", r"\bigwedge_{}"),
                    ],
                ),
                (
                    "Common Large Operators",
                    &[
                        ("Summation over k of n choose k", r"\sum_{k}{\binom{n}{k}}"),
                        ("Summation from i equal 0 to n", r"\sum_{i=0}^{n}{}"),
                        (
                            "Summation with two lines of limits",
                            r"\sum_{\substack{0 \le i \le m \\ 0 < j < n}}{P(i,j)}",
                        ),
                        ("Product example", r"\prod_{k=1}^{n}{A_k}"),
                        ("Union example", r"\bigcup_{n=1}^{m}{(X_n \cap Y_n)}"),
                    ],
                ),
            ],
            Self::Brackets => &[
                (
                    "Brackets",
                    &[
                        ("Parentheses", r"\left(\right)"),
                        ("Brackets", r"\left[\right]"),
                        ("Braces", r"\left\{\right\}"),
                        ("Angle Brackets", r"\left\langle\right\rangle"),
                        ("Floor", r"\left\lfloor\right\rfloor"),
                        ("Ceiling", r"\left\lceil\right\rceil"),
                        ("Absolute Value", r"\left|\right|"),
                        ("Norm", r"\left\|\right\|"),
                        ("Left Brackets", r"\left[\right["),
                        ("Right Brackets", r"\left]\right]"),
                        ("Right-to-Left Brackets", r"\left]\right["),
                        ("Double Brackets", r"\left⟦\right⟧"),
                    ],
                ),
                (
                    "Brackets with Separators",
                    &[
                        ("Parentheses with Separator", r"\left(\middle|\right)"),
                        ("Braces with Separator", r"\left\{\middle|\right\}"),
                        (
                            "Angle Brackets with Separator",
                            r"\left\langle\middle|\right\rangle",
                        ),
                        (
                            "Angle Brackets with Two Separators",
                            r"\left\langle\middle|\middle|\right\rangle",
                        ),
                    ],
                ),
                (
                    "Single Brackets",
                    &[
                        ("Left Parenthesis", r"\left(\right."),
                        ("Right Parenthesis", r"\left.\right)"),
                        ("Left Bracket", r"\left[\right."),
                        ("Right Bracket", r"\left.\right]"),
                        ("Left Brace", r"\left\{\right."),
                        ("Right Brace", r"\left.\right\}"),
                        ("Left Angle Bracket", r"\left\langle\right."),
                        ("Right Angle Bracket", r"\left.\right\rangle"),
                        ("Left Floor", r"\left\lfloor\right."),
                        ("Right Floor", r"\left.\right\rfloor"),
                        ("Left Ceiling", r"\left\lceil\right."),
                        ("Right Ceiling", r"\left.\right\rceil"),
                        ("Left Bar", r"\left|\right."),
                        ("Right Bar", r"\left.\right|"),
                        ("Left Double Bar", r"\left\|\right."),
                        ("Right Double Bar", r"\left.\right\|"),
                    ],
                ),
                (
                    "Cases and Stacks",
                    &[
                        ("Cases (Two Conditions)", r"\begin{cases} \\ \\ \end{cases}"),
                        (
                            "Cases (Three Conditions)",
                            r"\begin{cases} \\ \\ \\ \end{cases}",
                        ),
                        ("Stack Object", r"\genfrac{}{}{0pt}{}{}{}"),
                        ("Stack Object in Parentheses", r"\binom{}{}"),
                    ],
                ),
                (
                    "Common Brackets",
                    &[
                        (
                            "Cases Example",
                            r"f(x) = \begin{cases} -x, & x < 0 \\ x, & x \ge 0 \end{cases}",
                        ),
                        ("Binomial Coefficient", r"\binom{n}{k}"),
                        (
                            "Binomial Coefficient with Angle Brackets",
                            r"\left\langle \genfrac{}{}{0pt}{}{n}{k} \right\rangle",
                        ),
                    ],
                ),
            ],
            Self::Functions => &[
                (
                    "Trigonometric Functions",
                    &[
                        ("Sine Function", r"\sin "),
                        ("Cosine Function", r"\cos "),
                        ("Tangent Function", r"\tan "),
                        ("Cosecant Function", r"\csc "),
                        ("Secant Function", r"\sec "),
                        ("Cotangent Function", r"\cot "),
                    ],
                ),
                (
                    "Inverse Functions",
                    &[
                        ("Inverse Sine Function", r"\sin^{-1} "),
                        ("Inverse Cosine Function", r"\cos^{-1} "),
                        ("Inverse Tangent Function", r"\tan^{-1} "),
                        ("Inverse Cosecant Function", r"\csc^{-1} "),
                        ("Inverse Secant Function", r"\sec^{-1} "),
                        ("Inverse Cotangent Function", r"\cot^{-1} "),
                    ],
                ),
                (
                    "Hyperbolic Functions",
                    &[
                        ("Hyperbolic Sine Function", r"\sinh "),
                        ("Hyperbolic Cosine Function", r"\cosh "),
                        ("Hyperbolic Tangent Function", r"\tanh "),
                        ("Hyperbolic Cosecant Function", r"\csch "),
                        ("Hyperbolic Secant Function", r"\sech "),
                        ("Hyperbolic Cotangent Function", r"\coth "),
                    ],
                ),
                (
                    "Inverse Hyperbolic Functions",
                    &[
                        ("Inverse Hyperbolic Sine Function", r"\sinh^{-1} "),
                        ("Inverse Hyperbolic Cosine Function", r"\cosh^{-1} "),
                        ("Inverse Hyperbolic Tangent Function", r"\tanh^{-1} "),
                        ("Inverse Hyperbolic Cosecant Function", r"\csch^{-1} "),
                        ("Inverse Hyperbolic Secant Function", r"\sech^{-1} "),
                        ("Inverse Hyperbolic Cotangent Function", r"\coth^{-1} "),
                    ],
                ),
                (
                    "Common Functions",
                    &[
                        ("Sine theta", r"\sin \theta"),
                        ("Cos 2x", r"\cos{2x}"),
                        (
                            "Tangent formula",
                            r"\tan \theta = \frac{\sin \theta}{\cos \theta}",
                        ),
                    ],
                ),
            ],
            Self::Accents => &[
                (
                    "Accents",
                    &[
                        ("Dot", r"\dot{}"),
                        ("Double Dot", r"\ddot{}"),
                        ("Triple Dot", r"\dddot{}"),
                        ("Hat", r"\hat{}"),
                        ("Check", r"\check{}"),
                        ("Acute", r"\acute{}"),
                        ("Grave", r"\grave{}"),
                        ("Breve", r"\breve{}"),
                        ("Tilde", r"\tilde{}"),
                        ("Bar", r"\bar{}"),
                        ("Rightwards Arrow Above", r"\vec{}"),
                        ("Leftwards Arrow Above", r"\overleftarrow{}"),
                        ("Right-Left Arrow Above", r"\overleftrightarrow{}"),
                        ("Rightwards Harpoon Above", r"\overrightharpoon{}"),
                        ("Leftwards Harpoon Above", r"\overleftharpoon{}"),
                        ("Grouping Character Above", r"\overbrace{}"),
                        ("Grouping Character Below", r"\underbrace{}"),
                        ("Text Above a Brace", r"\overbrace{}^{}"),
                        ("Text Below a Brace", r"\underbrace{}_{}"),
                    ],
                ),
                (
                    "Boxed Formulas",
                    &[
                        ("Boxed Formula", r"\boxed{}"),
                        ("Boxed Formula Example", r"\boxed{a^2 = b^2 + c^2}"),
                    ],
                ),
                (
                    "Overbars and Underbars",
                    &[("Overbar", r"\overline{}"), ("Underbar", r"\underline{}")],
                ),
                (
                    "Common Accent Objects",
                    &[
                        ("Vector A", r"\overline{A}"),
                        ("ABC with Overbar", r"\overline{ABC}"),
                        ("x XOR y with Overbar", r"\overline{x \oplus y}"),
                    ],
                ),
            ],
            Self::Limits => &[
                (
                    "Functions",
                    &[
                        ("Logarithm to a Base", r"\log_{}{}"),
                        ("Logarithm", r"\log "),
                        ("Limit", r"\lim_{}{}"),
                        ("Minimum", r"\min_{}{}"),
                        ("Maximum", r"\max_{}{}"),
                        ("Natural Logarithm", r"\ln "),
                    ],
                ),
                (
                    "Common Functions",
                    &[
                        (
                            "Limit Example",
                            r"\lim_{n \to \infty}{\left(1 + \frac{1}{n}\right)^n}",
                        ),
                        ("Maximum Example", r"\max_{0 \le x \le 1}{x e^{-x^2}}"),
                    ],
                ),
            ],
            Self::Operators => &[
                (
                    "Basic Operators",
                    &[
                        ("Colon Equal", r"≔"),
                        ("Equal Equal", r"=="),
                        ("Plus Equal", r"+="),
                        ("Minus Equal", r"-="),
                        ("Equal to by Definition", r"≝"),
                        ("Measured By", r"≞"),
                        ("Delta Equal To", r"\triangleeq"),
                    ],
                ),
                (
                    "Operator Structures",
                    &[
                        ("Leftwards Arrow with Text Above", r"\overset{}{\leftarrow}"),
                        ("Rightwards Arrow with Text Above", r"\overset{}{\to}"),
                        (
                            "Leftwards Arrow with Text Below",
                            r"\underset{}{\leftarrow}",
                        ),
                        ("Rightwards Arrow with Text Below", r"\underset{}{\to}"),
                        (
                            "Leftwards Double Arrow with Text Above",
                            r"\overset{}{\Leftarrow}",
                        ),
                        (
                            "Rightwards Double Arrow with Text Above",
                            r"\overset{}{\Rightarrow}",
                        ),
                        (
                            "Left-Right Arrow with Text Above",
                            r"\overset{}{\leftrightarrow}",
                        ),
                        (
                            "Left-Right Double Arrow with Text Above",
                            r"\overset{}{\Leftrightarrow}",
                        ),
                    ],
                ),
                (
                    "Common Operator Structures",
                    &[
                        ("Yields", r"\overset{\text{yields}}{\to}"),
                        ("Delta Yields", r"\overset{\Delta}{\to}"),
                    ],
                ),
            ],
            Self::Matrices => &[
                (
                    "Empty Matrices",
                    &[
                        ("1x2 Empty Matrix", r"\begin{matrix} & \end{matrix}"),
                        ("2x1 Empty Matrix", r"\begin{matrix} \\ \\ \end{matrix}"),
                        ("1x3 Empty Matrix", r"\begin{matrix} & & \end{matrix}"),
                        ("3x1 Empty Matrix", r"\begin{matrix} \\ \\ \\ \end{matrix}"),
                        ("2x2 Empty Matrix", r"\begin{matrix} & \\ & \end{matrix}"),
                        (
                            "2x3 Empty Matrix",
                            r"\begin{matrix} & & \\ & & \end{matrix}",
                        ),
                        (
                            "3x2 Empty Matrix",
                            r"\begin{matrix} & \\ & \\ & \end{matrix}",
                        ),
                        (
                            "3x3 Empty Matrix",
                            r"\begin{matrix} & & \\ & & \\ & & \end{matrix}",
                        ),
                    ],
                ),
                (
                    "Dots",
                    &[
                        ("Baseline Dots", r"\ldots"),
                        ("Midline Dots", r"\cdots"),
                        ("Vertical Dots", r"\vdots"),
                        ("Diagonal Dots", r"\ddots"),
                    ],
                ),
                (
                    "Identity Matrices",
                    &[
                        (
                            "2x2 Identity Matrix with Zeros",
                            r"\begin{matrix} 1 & 0 \\ 0 & 1 \end{matrix}",
                        ),
                        (
                            "2x2 Identity Matrix",
                            r"\begin{matrix} 1 & \\ & 1 \end{matrix}",
                        ),
                        (
                            "3x3 Identity Matrix with Zeros",
                            r"\begin{matrix} 1 & 0 & 0 \\ 0 & 1 & 0 \\ 0 & 0 & 1 \end{matrix}",
                        ),
                        (
                            "3x3 Identity Matrix",
                            r"\begin{matrix} 1 & & \\ & 1 & \\ & & 1 \end{matrix}",
                        ),
                    ],
                ),
                (
                    "Matrices with Brackets",
                    &[
                        (
                            "2x2 Matrix in Parentheses",
                            r"\begin{pmatrix} & \\ & \end{pmatrix}",
                        ),
                        (
                            "2x2 Matrix in Brackets",
                            r"\begin{bmatrix} & \\ & \end{bmatrix}",
                        ),
                        (
                            "2x2 Matrix in Bars",
                            r"\begin{vmatrix} & \\ & \end{vmatrix}",
                        ),
                        (
                            "2x2 Matrix in Double Bars",
                            r"\begin{Vmatrix} & \\ & \end{Vmatrix}",
                        ),
                    ],
                ),
                (
                    "Sparse Matrices",
                    &[
                        (
                            "Sparse Matrix in Parentheses",
                            r"\begin{pmatrix} & \cdots & \\ \vdots & \ddots & \vdots \\ & \cdots & \end{pmatrix}",
                        ),
                        (
                            "Sparse Matrix in Brackets",
                            r"\begin{bmatrix} & \cdots & \\ \vdots & \ddots & \vdots \\ & \cdots & \end{bmatrix}",
                        ),
                    ],
                ),
            ],
        }
    }

    /// The structure with this number in the gallery.
    pub(crate) fn template(self, n: usize) -> Option<MathExpr> {
        let sections = self.templates().iter();
        let (name, latex) = sections.flat_map(|(_, items)| *items).nth(n)?;
        Some(match *name {
            "Linear Fraction" => MathExpr::new(vec![MathNode::Frac {
                num: MathExpr::default(),
                den: MathExpr::default(),
                kind: kata_model::FracKind::Linear,
            }]),
            _ => MathExpr::parse_linear(latex),
        })
    }
}

impl AppController {
    fn math_at(&self, para: NodeId, offset: usize) -> Option<(usize, &Run)> {
        let mut at = 0;
        for (n, run) in self.doc.paragraph(para)?.runs.iter().enumerate() {
            if at == offset && matches!(run.content, InlineKind::Math { .. }) {
                return Some((n, run));
            }
            if at > offset {
                break;
            }
            at += run.logical_len();
        }
        None
    }

    /// The equation the cursor is in, if it is in one.
    pub fn equation(&self) -> Option<(&EquationEdit, &MathExpr)> {
        let edit = self.equation.as_ref()?;
        if edit.selection != self.doc.selection {
            return None;
        }
        match &self.math_at(edit.para, edit.offset)?.1.content {
            InlineKind::Math { expr, .. } => Some((edit, expr)),
            _ => None,
        }
    }

    /// The equation the cursor is in or next to, or that is selected.
    pub(crate) fn equation_here(&self) -> Option<(NodeId, usize)> {
        if let Some((edit, _)) = self.equation() {
            return Some((edit.para, edit.offset));
        }
        let (from, to) = offsets(self.doc.selection);
        let para = self.doc.selection.head.paragraph;
        if self.doc.selection.anchor.paragraph != para || to > from + 1 {
            return None;
        }
        let places = [Some(from), from.checked_sub(1).filter(|_| from == to)];
        let mut places = places.into_iter().flatten();
        let at = places.find(|at| self.math_at(para, *at).is_some())?;
        Some((para, at))
    }

    /// Whether the cursor is in an equation or exactly one is selected.
    pub(crate) fn in_equation(&self) -> bool {
        self.equation().is_some()
            || (!self.doc.selection.is_collapsed() && self.equation_here().is_some())
    }

    pub(crate) fn enter_equation(&mut self, para: NodeId, offset: usize, cursor: MathCursor) {
        let selection = Selection::caret(DocPos::body(para, offset + 1));
        self.doc.selection = selection;
        if self.text_object().is_none() {
            self.deselect_object();
        }
        self.equation = Some(EquationEdit {
            para,
            offset,
            cursor,
            selection,
        });
        self.active_tab = RibbonTab::Equation;
        self.preferred_caret_x = None;
    }

    /// Puts the cursor before or behind the equation.
    pub(crate) fn leave_equation(&mut self, after: bool) {
        if let Some(edit) = self.equation.take() {
            let at = edit.offset + usize::from(after);
            self.doc.selection = Selection::caret(DocPos::body(edit.para, at));
            if self.active_tab == RibbonTab::Equation {
                self.active_tab = RibbonTab::Home;
            }
        }
    }

    fn editor(&self) -> Option<MathEditor> {
        let (edit, expr) = self.equation()?;
        Some(MathEditor::new(expr.clone(), edit.cursor.clone()))
    }

    /// Goes on in an equation next to the cursor, or in a new one.
    fn editor_or_new(&mut self) -> Option<MathEditor> {
        if self.equation().is_none() {
            self.new_equation(&MathExpr::default());
        }
        self.editor()
    }

    /// Replaces the run of an equation. Everything else in the paragraph stays where it is.
    fn change_equation_run(
        &mut self,
        label: &str,
        (para, offset): (NodeId, usize),
        coalesce_ms: Option<u64>,
        change: impl FnOnce(&mut Run),
    ) {
        let Some((n, _)) = self.math_at(para, offset) else {
            return;
        };
        let Some(p) = self.doc.paragraph(para) else {
            return;
        };
        let mut runs = p.runs.clone();
        change(&mut runs[n]);
        if runs == p.runs {
            return;
        }
        let selection = self.doc.selection;
        let ops = vec![DocOp::ReplaceRuns { para, runs }];
        let mut tx = Transaction::new(label, ops).with_selections(selection, selection);
        if let Some(ms) = coalesce_ms {
            tx = tx.with_coalesce(kata_model::CoalesceKey::Typing { para }, ms);
        }
        self.commit_tx(tx);
    }

    /// Writes back what an editor did.
    fn keep(&mut self, label: &str, editor: MathEditor, coalesce_ms: Option<u64>) {
        let Some(edit) = &mut self.equation else {
            return;
        };
        edit.cursor = editor.cursor;
        let place = (edit.para, edit.offset);
        self.change_equation_run(label, place, coalesce_ms, |run| {
            if let InlineKind::Math { expr, .. } = &mut run.content {
                *expr = editor.expr;
            }
        });
    }

    /// Inserts an equation and puts the cursor into it. Selected text becomes one.
    pub(crate) fn new_equation(&mut self, expr: &MathExpr) {
        self.leave_equation(true);
        let selection = self.doc.selection;
        let mut expr = expr.clone();
        if expr.is_empty() && selection.anchor.paragraph == selection.head.paragraph {
            let (from, to) = offsets(selection);
            let text = self.doc.paragraph(selection.head.paragraph);
            let text = text.map(kata_model::Paragraph::plain_text);
            if let Some(text) = text.and_then(|t| t.get(from..to).map(str::to_string)) {
                expr = MathExpr::parse_as(&text, format_of(&text, self.math_typing.format));
            }
        }
        let (mut ops, para, offset) = self.delete_selection_ops(selection);
        let alone = self.doc.paragraph(para).is_none_or(|p| {
            let (from, to) = offsets(selection);
            let same = selection.anchor.paragraph == selection.head.paragraph;
            p.logical_len() == if same { to - from } else { 0 }
        });
        let props = self.doc.paragraph(para);
        let props = props.map(|p| p.run_props_at(offset)).unwrap_or_default();
        ops.push(DocOp::InsertInline {
            para,
            offset,
            item: InlineKind::Math {
                expr: expr.clone(),
                display: alone,
                align: MathAlign::default(),
            },
            props,
        });
        let after = Selection::caret(DocPos::body(para, offset + 1));
        let tx = Transaction::new("Insert Equation", ops).with_selections(selection, after);
        let steps = self.edits_made;
        self.commit_tx(tx);
        if self.edits_made != steps {
            self.enter_equation(para, offset, MathEditor::at_end(expr).cursor);
        }
    }

    /// Inserts a structure or symbols at the cursor, in a new equation if it is in none.
    pub(crate) fn insert_in_equation(&mut self, label: &str, new: &MathExpr) {
        if let Some(mut editor) = self.editor_or_new() {
            editor.insert(new);
            self.keep(label, editor, None);
        }
    }

    pub(crate) fn insert_structure(&mut self, kind: Structures, n: usize) {
        if let Some(new) = kind.template(n) {
            self.insert_in_equation(kind.name(), &new);
        }
    }

    pub(crate) fn insert_ready_equation(&mut self, n: usize) {
        if let Some((_, latex)) = EQUATIONS.get(n) {
            let expr = MathExpr::parse_linear(latex);
            if self.equation().is_some_and(|(_, own)| own.is_empty()) {
                self.insert_in_equation("Insert Equation", &expr);
            } else {
                self.new_equation(&expr);
            }
        }
    }

    pub(crate) fn math_format(&mut self, format: LinearFormat) {
        self.math_typing.format = format;
        self.say(match format {
            LinearFormat::Unicode => "Equations are typed as (a+b)/c, x^2 and \\sqrt(x)",
            LinearFormat::Latex => "Equations are typed as \\frac{a+b}{c}, x^2 and \\sqrt{x}",
        });
    }

    /// Between the usual form and a line of text, for one equation or all of them.
    pub(crate) fn convert_equations(&mut self, linear: bool, all: bool) {
        let format = self.math_typing.format;
        if !all {
            if let Some(mut editor) = self.editor() {
                editor.convert(format, linear, false);
                self.keep("Convert Equation", editor, None);
            } else if let Some((para, offset)) = self.equation_here() {
                self.enter_equation(para, offset, MathCursor::default());
                self.convert_equations(linear, false);
            } else {
                self.say("Put the cursor in an equation first");
            }
            return;
        }
        let mut ops = Vec::new();
        let mut count = 0;
        for (id, p) in &self.doc.paragraphs {
            let mut runs = p.runs.clone();
            for run in &mut runs {
                if let InlineKind::Math { expr, .. } = &mut run.content {
                    let mut editor = MathEditor::at_end(std::mem::take(expr));
                    editor.convert(format, linear, true);
                    *expr = editor.expr;
                    count += 1;
                }
            }
            if runs != p.runs {
                ops.push(DocOp::ReplaceRuns { para: *id, runs });
            }
        }
        if count == 0 {
            self.say("There are no equations in this document");
            return;
        }
        if !ops.is_empty() {
            let selection = self.doc.selection;
            let tx = Transaction::new("Convert Equations", ops);
            self.commit_tx(tx.with_selections(selection, selection));
        }
        if let Some(editor) = self.editor()
            && let Some(edit) = &mut self.equation
        {
            edit.cursor = editor.cursor;
        }
    }

    /// Words instead of formula letters, for the selection or what is typed next.
    pub(crate) fn toggle_math_words(&mut self) {
        let Some(mut editor) = self.editor_or_new() else {
            return;
        };
        if editor.has_selection() {
            let on = editor.look() != Some(MathLook::NORMAL);
            editor.set_look(on.then_some(MathLook::NORMAL));
            self.keep("Normal Text", editor, None);
        } else {
            self.math_typing.words = !self.math_typing.words;
        }
    }

    /// Bold or italic in an equation. `false` if there is no cursor in one.
    pub(crate) fn toggle_math_look(&mut self, bold: bool) -> bool {
        let Some(mut editor) = self.editor() else {
            return false;
        };
        if !editor.has_selection() {
            editor.select_all();
        }
        let mut look = editor.look().unwrap_or_default();
        if bold {
            look.bold = !look.bold;
        } else {
            look.upright = !look.upright;
        }
        editor.set_look((look != MathLook::default()).then_some(look));
        self.keep(if bold { "Bold" } else { "Italic" }, editor, None);
        true
    }

    pub(crate) fn set_equation_display(&mut self, on: bool) {
        let Some((para, offset)) = self.equation_here() else {
            self.say("Put the cursor in an equation first");
            return;
        };
        let Some(p) = self.doc.paragraph(para) else {
            return;
        };
        let Some((n, _)) = self.math_at(para, offset) else {
            return;
        };
        let mut runs = p.runs.clone();
        if let InlineKind::Math { display, .. } = &mut runs[n].content {
            *display = on;
        }
        let ends = |run: Option<&Run>| {
            run.is_none_or(|r| {
                matches!(
                    r.content,
                    InlineKind::SoftBreak | InlineKind::PageBreak | InlineKind::ColumnBreak
                )
            })
        };
        // Only in a line of its own there is room for it.
        let mut place = offset;
        if on {
            let props = runs[n].props.clone();
            if !ends(runs.get(n + 1)) {
                runs.insert(n + 1, Run::soft_break(props.clone()));
            }
            if n > 0 && !ends(runs.get(n - 1)) {
                runs.insert(n, Run::soft_break(props));
                place += 1;
            }
        }
        let cursor = self.equation().map(|(e, _)| e.cursor.clone());
        let before = self.doc.selection;
        let after = Selection::caret(DocPos::body(para, place + 1));
        let ops = vec![DocOp::ReplaceRuns { para, runs }];
        let label = if on {
            "Change to Display"
        } else {
            "Change to Inline"
        };
        self.commit_tx(Transaction::new(label, ops).with_selections(before, after));
        if let Some(cursor) = cursor {
            self.enter_equation(para, place, cursor);
        }
    }

    pub(crate) fn equation_is_display(&self) -> bool {
        let place = self.equation_here();
        let run = place.and_then(|(para, at)| self.math_at(para, at));
        run.is_some_and(|(_, r)| matches!(r.content, InlineKind::Math { display: true, .. }))
    }

    pub(crate) fn align_equation(&mut self, new: MathAlign) {
        if self.equation_here().is_none() {
            self.say("Put the cursor in an equation first");
            return;
        }
        if !self.equation_is_display() {
            self.set_equation_display(true);
        }
        let Some(place) = self.equation_here() else {
            return;
        };
        self.change_equation_run("Justify Equation", place, None, |run| {
            if let InlineKind::Math { align, .. } = &mut run.content {
                *align = new;
            }
        });
    }

    /// Adds a number at the end of the line, one higher than the last one.
    pub(crate) fn number_equation(&mut self) {
        let Some((para, offset)) = self.equation_here() else {
            self.say("Put the cursor in an equation first");
            return;
        };
        if self.equation().is_none() {
            self.enter_equation(para, offset, MathCursor::default());
        }
        let Some(mut editor) = self.editor() else {
            return;
        };
        if matches!(editor.expr.nodes.as_slice(), [MathNode::Numbered { .. }]) {
            self.say("The equation has a number already");
            return;
        }
        let number = self.next_equation_number();
        let number = MathNode::fenced("(", MathExpr::text(number.to_string()), ")");
        editor.expr = MathExpr::new(vec![MathNode::Numbered {
            body: editor.expr,
            number: MathExpr::new(vec![number]),
        }]);
        editor.cursor = MathCursor {
            path: vec![(0, 1), (0, 0)],
            ..MathCursor::default()
        };
        editor.end(false);
        // A number is only at the margin if the equation has the line for itself.
        self.set_equation_display(true);
        self.keep("Equation Number", editor, None);
    }

    fn next_equation_number(&self) -> usize {
        let runs = self.doc.paragraphs.values().flat_map(|p| &p.runs);
        let numbers = runs.filter_map(|r| match &r.content {
            InlineKind::Math { expr, .. } => match expr.nodes.as_slice() {
                [MathNode::Numbered { number, .. }] => {
                    let digits = number.letters();
                    let digits: String = digits.chars().filter(char::is_ascii_digit).collect();
                    digits.parse::<usize>().ok()
                }
                _ => None,
            },
            _ => None,
        });
        numbers.max().unwrap_or(0) + 1
    }

    /// Undo or redo, after which the cursor is where something changed.
    pub(crate) fn step_in_history(&mut self, step: fn(&mut kata_model::Document) -> bool) -> bool {
        let before = self
            .equation()
            .map(|(edit, expr)| (edit.clone(), expr.clone()));
        if !step(&mut self.doc) {
            return false;
        }
        self.dirty_since_save = true;
        self.relayout();
        if let Some((edit, old)) = before
            && let Some(InlineKind::Math { expr, .. }) = self
                .math_at(edit.para, edit.offset)
                .map(|(_, r)| &r.content)
        {
            let mut editor = MathEditor::at_end(expr.clone());
            editor.go_to_change(&old);
            self.enter_equation(edit.para, edit.offset, editor.cursor);
        }
        true
    }

    /// What fits the structure with the cursor, for the menu.
    pub(crate) fn structure_changes(&self) -> Vec<(&'static str, MathChange)> {
        self.editor().map(|e| e.changes()).unwrap_or_default()
    }

    pub(crate) fn change_structure(&mut self, change: MathChange) {
        let Some(mut editor) = self.editor() else {
            self.say("Put the cursor in a part of an equation first");
            return;
        };
        if editor.change(change) {
            self.keep("Change Structure", editor, None);
        } else {
            self.say("This does not fit the part of the equation with the cursor");
        }
    }

    pub(crate) fn equation_latex(&self) -> String {
        let place = self.equation_here();
        let run = place.and_then(|(para, at)| self.math_at(para, at));
        match run.map(|(_, r)| &r.content) {
            Some(InlineKind::Math { expr, .. }) => expr.to_linear(),
            _ => String::new(),
        }
    }

    pub(crate) fn set_equation_latex(&mut self, latex: &str) {
        let expr = MathExpr::parse_linear(latex);
        if let Some((para, offset)) = self.equation_here() {
            self.enter_equation(para, offset, MathCursor::default());
            self.keep("Edit Equation", MathEditor::at_end(expr), None);
        } else {
            self.new_equation(&expr);
        }
    }

    /// Types into the equation with the cursor. `false` if there is none.
    pub(crate) fn type_in_equation(&mut self, text: &str, timestamp_ms: u64) -> bool {
        let Some(mut editor) = self.editor() else {
            return false;
        };
        let look = self.math_typing.words.then_some(MathLook::NORMAL);
        let before = editor.expr.depth();
        for c in text.chars().filter(|c| !c.is_control()) {
            editor.type_char(c, look, self.math_typing.format);
        }
        // Building something is a step of its own to undo.
        let plain = text.chars().all(char::is_alphanumeric) && editor.expr.depth() == before;
        self.keep("Type Equation", editor, plain.then_some(timestamp_ms));
        true
    }

    /// Keys while the cursor is in an equation. `false`: they do what they always do.
    pub(crate) fn press_in_equation(&mut self, key: UiKey, mods: Modifiers) -> bool {
        let Some(mut editor) = self.editor() else {
            return self.key_into_equation(key, mods);
        };
        let extend = mods.shift;
        if mods.primary() {
            match key {
                UiKey::Char('a' | 'A') => {
                    editor.select_all();
                    self.keep("", editor, None);
                }
                _ => return false,
            }
            return true;
        }
        if mods.alt {
            return false;
        }
        let step = match key {
            UiKey::Left => editor.left(extend),
            UiKey::Right => editor.right(extend),
            UiKey::Tab if !extend => editor.next_part(),
            UiKey::Tab => {
                editor.home(false);
                editor.left(false)
            }
            UiKey::Home => {
                editor.home(extend);
                MathStep::Inside
            }
            UiKey::End => {
                editor.end(extend);
                MathStep::Inside
            }
            UiKey::Up | UiKey::Down => {
                if self.equation_up_down(key == UiKey::Up, extend) {
                    return true;
                }
                // To the line above or below the equation
                self.leave_equation(false);
                return false;
            }
            UiKey::Escape => {
                self.leave_equation(true);
                return true;
            }
            UiKey::Backspace | UiKey::Delete => {
                if editor.delete(key == UiKey::Delete) {
                    self.keep("Delete in Equation", editor, None);
                } else {
                    self.remove_equation();
                }
                return true;
            }
            UiKey::Space => {
                self.type_in_equation(" ", 0);
                return true;
            }
            UiKey::Enter => return self.enter_in_equation(editor, mods),
            _ => return false,
        };
        match step {
            MathStep::Inside => self.keep("", editor, None),
            MathStep::Before => self.leave_equation(false),
            MathStep::After => self.leave_equation(true),
        }
        true
    }

    /// Left and right go into an equation that is next to the cursor.
    fn key_into_equation(&mut self, key: UiKey, mods: Modifiers) -> bool {
        let head = self.doc.selection.head;
        if !self.doc.selection.is_collapsed() || mods != Modifiers::default() {
            return false;
        }
        let at = match key {
            UiKey::Right => Some(head.byte_offset),
            UiKey::Left => head.byte_offset.checked_sub(1),
            _ => None,
        };
        let Some(at) = at else {
            return false;
        };
        let Some((_, run)) = self.math_at(head.paragraph, at) else {
            return false;
        };
        let InlineKind::Math { expr, .. } = &run.content else {
            return false;
        };
        let cursor = if key == UiKey::Left {
            MathEditor::at_end(expr.clone()).cursor
        } else {
            MathCursor::default()
        };
        self.enter_equation(head.paragraph, at, cursor);
        true
    }

    fn enter_in_equation(&mut self, mut editor: MathEditor, mods: Modifiers) -> bool {
        // `E=mc^2#(1)` and Enter: a number at the margin
        let marked = editor.cursor.path.is_empty()
            && editor
                .expr
                .nodes
                .iter()
                .any(|n| matches!(n, MathNode::Run(t) if t.contains('#')));
        if marked {
            editor.convert(LinearFormat::Unicode, false, true);
            self.set_equation_display(true);
            self.keep("Equation Number", editor, None);
            return true;
        }
        // Another line where there are lines
        if editor.change(MathChange::InsertRow { after: true }) {
            self.keep("Insert Line", editor, None);
            return true;
        }
        if mods.shift {
            let lines = vec![editor.expr, MathExpr::default()];
            editor.expr = MathExpr::new(vec![MathNode::Lines(lines)]);
            editor.cursor = MathCursor {
                path: vec![(0, 1)],
                ..MathCursor::default()
            };
            self.keep("New Line in Equation", editor, None);
            return true;
        }
        // A new paragraph behind it
        self.leave_equation(true);
        false
    }

    fn remove_equation(&mut self) {
        let Some(edit) = self.equation.take() else {
            return;
        };
        let (para, start) = (edit.para, edit.offset);
        let ops = vec![DocOp::DeleteRange {
            para,
            start,
            end: start + 1,
        }];
        let after = Selection::caret(DocPos::body(para, start));
        let tx = Transaction::new("Delete Equation", ops);
        self.commit_tx(tx.with_selections(self.doc.selection, after));
    }

    /// What is selected in an equation, for the clipboard.
    pub(crate) fn copy_from_equation(&mut self, cut: bool) -> bool {
        let Some(mut editor) = self.editor() else {
            return false;
        };
        let selected = editor.selected();
        if selected.is_empty() {
            return true;
        }
        let text = selected.write_as(self.math_typing.format);
        self.store_clipboard(ClipboardBundle::from_plain_text(&text));
        self.math_typing.copied = Some((text, selected));
        if cut {
            editor.remove_selection();
            self.keep("Cut", editor, None);
        }
        true
    }

    /// Puts text into the equation with the cursor.
    pub(crate) fn paste_in_equation(&mut self, text: &str) -> bool {
        if self.equation().is_none() {
            return false;
        }
        let new = match &self.math_typing.copied {
            Some((own, expr)) if own == text => expr.clone(),
            _ => MathExpr::parse_as(text.trim(), format_of(text, self.math_typing.format)),
        };
        self.insert_in_equation("Paste", &new);
        true
    }

    /// Where an equation is on its page: the start of its baseline, and its layout.
    fn equation_box(
        &self,
        para: NodeId,
        offset: usize,
    ) -> Option<(usize, PointTwip, &LaidOutMathBox)> {
        self.layout.pages.iter().find_map(|page| {
            let found = page.equations().find(|e| e.0 == para && e.1 == offset);
            found.map(|(_, _, at, math)| (page.page_index, at, math))
        })
    }

    fn equation_up_down(&mut self, up: bool, extend: bool) -> bool {
        let Some((edit, _)) = self.equation() else {
            return false;
        };
        let cursor = edit.cursor.clone();
        let Some((_, _, math)) = self.equation_box(edit.para, edit.offset) else {
            return false;
        };
        let Some((x, top, bottom)) = math.cursor_at(&cursor.path, cursor.at) else {
            return false;
        };
        let middle = Twip(i32::midpoint(top.0, bottom.0));
        let rows = math.rows.iter().filter(|r| {
            let y = r.baseline - Twip((r.ascent.0 - r.descent.0) / 2);
            let far = if up { middle - y } else { y - middle };
            far.0 > (bottom.0 - top.0) / 4
                && (r.path != cursor.path || r.start != 0 || cursor.path.is_empty())
        });
        let near = |r: &&kata_layout::MathRow| {
            let y = r.baseline - Twip((r.ascent.0 - r.descent.0) / 2);
            let (from, to) = (
                r.places.first().copied().unwrap_or_default(),
                r.places.last().copied().unwrap_or_default(),
            );
            let aside = (from.0 - x.0).max(x.0 - to.0).max(0);
            (y.0 - middle.0).abs() + aside * 4
        };
        // The row around it only if there is nothing else, so that a fraction is not left.
        let outer = |r: &&kata_layout::MathRow| {
            r.path.len() < cursor.path.len() && cursor.path.starts_with(&r.path)
        };
        let (around, others): (Vec<_>, Vec<_>) = rows.partition(outer);
        let of = if others.is_empty() { around } else { others };
        let Some(row) = of.into_iter().min_by_key(near) else {
            return false;
        };
        let place = row.places.iter().enumerate();
        let Some((n, _)) = place.min_by_key(|(_, p)| (p.0 - x.0).abs()) else {
            return false;
        };
        let (path, at) = (row.path.clone(), row.start + n);
        let anchor = if extend && path == cursor.path {
            cursor.anchor
        } else {
            at
        };
        if let Some(edit) = &mut self.equation {
            edit.cursor = MathCursor { path, at, anchor };
        }
        true
    }

    /// A press on an equation. `false` if there is none at this point.
    pub(crate) fn press_on_equation(
        &mut self,
        page: usize,
        at: PointTwip,
        clicks: u8,
        extend: bool,
    ) -> bool {
        let margin = Twip(30);
        let found = self.layout.pages.get(page).and_then(|p| {
            p.equations().find_map(|(para, offset, origin, math)| {
                let (x, y) = (at.x - origin.x, at.y - origin.y);
                let inside = x >= -margin
                    && x <= math.width + margin
                    && y >= -math.ascent
                    && y <= math.descent;
                let place = math.place_near(x, y).filter(|_| inside)?;
                Some((para, offset, place.0.to_vec(), place.1))
            })
        });
        let Some((para, offset, path, at)) = found else {
            return false;
        };
        let old = self.equation().filter(|(e, _)| {
            extend && (e.para, e.offset) == (para, offset) && e.cursor.path == path
        });
        let anchor = old.map_or(at, |(e, _)| e.cursor.anchor);
        self.enter_equation(para, offset, MathCursor { path, at, anchor });
        if clicks > 1
            && let Some(mut editor) = self.editor()
        {
            if clicks == 2 {
                editor.select_word();
            } else {
                editor.select_all();
            }
            self.keep("", editor, None);
        }
        true
    }

    /// Whether the point is on the equation with the cursor.
    pub(crate) fn equation_covers(&self, page: usize, at: PointTwip) -> bool {
        let Some((edit, _)) = self.equation() else {
            return false;
        };
        let found = self.equation_box(edit.para, edit.offset);
        found.is_some_and(|(on, origin, math)| {
            let (x, y) = (at.x - origin.x, at.y - origin.y);
            on == page && x.0 >= 0 && x <= math.width && y >= -math.ascent && y <= math.descent
        })
    }

    /// Dragging in an equation selects in the row where it began.
    pub(crate) fn drag_in_equation(&mut self, x: f32, y: f32) {
        let Some((_, at)) = self.page_point(x, y) else {
            return;
        };
        let Some((edit, _)) = self.equation() else {
            return;
        };
        let path = edit.cursor.path.clone();
        let Some((_, origin, math)) = self.equation_box(edit.para, edit.offset) else {
            return;
        };
        let rows = math.rows.iter().filter(|r| r.path == path);
        let far = |r: &&kata_layout::MathRow| (r.baseline.0 + origin.y.0 - at.y.0).abs();
        let Some(row) = rows.min_by_key(far) else {
            return;
        };
        let places = row.places.iter().enumerate();
        let near = places.min_by_key(|(_, p)| (p.0 + origin.x.0 - at.x.0).abs());
        let new = near.map_or(0, |(n, _)| row.start + n);
        if let Some(edit) = &mut self.equation {
            edit.cursor.at = new;
        }
    }

    /// Boxes for parts without anything in them, and the cursor or selection in an equation.
    pub(crate) fn draw_equation_aids(
        &self,
        out: &mut Vec<UiDrawCmd>,
        page: &kata_layout::LayoutPage,
        (px, py): (f32, f32),
        pal: WordPalette,
    ) {
        let dpi = self.effective_dpi();
        let edit = self.equation().map(|(e, _)| e);
        for (para, offset, origin, math) in page.equations() {
            let on = |x: Twip, y: Twip| {
                let (x, y) = (origin.x + x, origin.y + y);
                (px + x.to_px_f32(dpi), py + y.to_px_f32(dpi))
            };
            let own = edit.filter(|e| (e.para, e.offset) == (para, offset));
            if own.is_some() {
                let pad = 4.0;
                let (x, y) = on(Twip::ZERO, -math.ascent);
                let (x1, y1) = on(math.width, math.descent);
                out.push(UiDrawCmd::StrokeRect {
                    x: x - pad,
                    y: y - pad / 2.0,
                    w: x1 - x + pad * 2.0,
                    h: y1 - y + pad,
                    width: 1.0,
                    color: pal.border,
                });
            }
            for row in math.rows.iter().filter(|r| r.empty) {
                let start = row.places.first().copied().unwrap_or_default();
                let (x, top) = on(start, row.baseline - row.ascent);
                let (_, base) = on(start, row.baseline);
                if row.path.is_empty() {
                    let size = Twip(row.ascent.0 * 100 / 72).to_px_f32(dpi);
                    out.push(UiDrawCmd::Text {
                        font_id: self.fonts().resolve_font("Liberation Sans", false, false),
                        font_size_px: size,
                        x,
                        baseline_y: base,
                        color: pal.text_muted,
                        text: INVITATION.to_string(),
                    });
                } else {
                    let h = base - top;
                    out.push(UiDrawCmd::StrokeRect {
                        x: x + h * 0.08,
                        y: top + h * 0.12,
                        w: h * 0.52,
                        h: h * 0.84,
                        width: 1.0,
                        color: pal.text_muted,
                    });
                }
            }
            let Some(edit) = own else {
                continue;
            };
            let cursor = &edit.cursor;
            if cursor.at == cursor.anchor {
                if let Some((x, top, low)) = math.cursor_at(&cursor.path, cursor.at)
                    && self.caret_visible
                {
                    let ((x, y), (_, y1)) = (on(x, top), on(x, low));
                    out.push(UiDrawCmd::FillRect {
                        x: x - 0.8,
                        y,
                        w: 1.6,
                        h: (y1 - y).max(8.0),
                        color: pal.text,
                    });
                }
                continue;
            }
            // Each line of the row that has a part of the selection
            let range = cursor.range();
            for row in math.rows.iter().filter(|r| r.path == cursor.path) {
                let last = row.start + row.places.len() - 1;
                let (from, to) = (range.start.max(row.start), range.end.min(last));
                if from >= to {
                    continue;
                }
                // As high as what is selected, such as a fraction
                let inner = math.rows.iter().filter(|r| {
                    r.path.len() > row.path.len()
                        && r.path.starts_with(&row.path)
                        && (from..to).contains(&r.path[row.path.len()].0)
                });
                let rows = || inner.clone().chain([row]);
                let top = rows()
                    .map(|r| r.baseline - r.ascent)
                    .min()
                    .unwrap_or_default();
                let low = rows()
                    .map(|r| r.baseline + r.descent)
                    .max()
                    .unwrap_or_default();
                let (x, y) = on(row.places[from - row.start], top);
                let (x1, y1) = on(row.places[to - row.start], low);
                out.push(UiDrawCmd::FillRect {
                    x,
                    y,
                    w: (x1 - x).max(3.0),
                    h: y1 - y,
                    color: pal.selection_bg,
                });
            }
        }
    }
}

/// Start and end of a selection in one paragraph.
fn offsets(selection: Selection) -> (usize, usize) {
    let (a, b) = (selection.anchor.byte_offset, selection.head.byte_offset);
    (a.min(b), a.max(b))
}

/// An equation in the middle of a cell of a gallery, below `top`, smaller if it does not fit.
/// Parts without anything in them are boxes.
pub(crate) fn picture(
    ctrl: &AppController,
    expr: &MathExpr,
    size: u16,
    (cell, top): ((f32, f32), f32),
) -> Vec<DrawCommand> {
    let px = |v: f32| (v * 15.0) as i32;
    let room = (px(cell.0 - 8.0), px(cell.1 - top - 6.0));
    let fonts = ctrl.fonts();
    let mut props = ctrl.doc.styles.resolve_run_props(
        &kata_model::ParagraphProps::default(),
        &RunProps::default(),
        None,
        &ctrl.doc.theme,
    );
    props.color = Color::rgb(0x33, 0x33, 0x33);
    let mut lay_out = |size: u16| {
        props.size = HalfPt(size);
        let font = fonts.resolve_font(&props.font_family, false, false);
        let place = MathPlace {
            display: true,
            room: None,
        };
        MathLayouter::layout(expr, fonts, font, &props, place)
    };
    let mut math = lay_out(size);
    let fits = |full: Twip, room: i32| f64::from(room) / f64::from(full.0.max(1));
    let scale = fits(math.width, room.0).min(fits(math.total_height(), room.1));
    if scale < 1.0 {
        math = lay_out(((f64::from(size) * scale) as u16).max(8));
    }
    let x = Twip((px(cell.0) - math.width.0) / 2);
    let y = Twip(px(top) + (px(cell.1 - top) - math.total_height().0) / 2) + math.ascent;
    let mut out = Vec::new();
    kata_layout::math::translate_commands(&math.commands, x, y, &mut out);
    let color = Color::rgb(0x80, 0x80, 0x80);
    for row in math.rows.iter().filter(|r| r.empty) {
        let (left, high) = (x + row.places[0], row.ascent.0);
        let (x0, x1) = (left + Twip(high / 12), left + Twip(high * 7 / 12));
        let (y0, y1) = (y + row.baseline - row.ascent, y + row.baseline);
        for (x0, y0, x1, y1) in [
            (x0, y0, x1, y0),
            (x1, y0, x1, y1),
            (x0, y1, x1, y1),
            (x0, y0, x0, y1),
        ] {
            out.push(DrawCommand::StrokeLine {
                x0,
                y0,
                x1,
                y1,
                width: Twip(10),
                dashed: false,
                dotted: false,
                color,
            });
        }
    }
    out
}

/// Text with commands of LaTeX that the other format does not have is LaTeX.
fn format_of(text: &str, usual: LinearFormat) -> LinearFormat {
    let commands = [
        "\\frac{", "\\begin{", "\\left", "\\sqrt{", "\\sqrt[", "^{", "_{", "\\text{",
    ];
    if commands.iter().any(|c| text.contains(c)) {
        LinearFormat::Latex
    } else {
        usual
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_structures_can_be_built() {
        for kind in Structures::ALL {
            let mut n = 0;
            for (title, items) in kind.templates() {
                for (name, _) in *items {
                    let expr = kind.template(n).unwrap();
                    assert!(!expr.is_empty(), "{title}: {name}");
                    assert!(!expr.letters().contains('\\'), "{title}: {name}: {expr:?}");
                    n += 1;
                }
            }
            assert!(kind.template(n).is_none());
        }
        let slots = |kind: Structures, n| kind.template(n).unwrap().nodes[0].slots().len();
        assert_eq!([1, 3].map(|n| slots(Structures::Matrices, n)), [2, 3]);
        for (name, latex) in EQUATIONS {
            let expr = MathExpr::parse_linear(latex);
            assert!(!expr.letters().contains('\\'), "{name}: {expr:?}");
        }
    }
}
