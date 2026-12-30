//! Editing an equation in place: a cursor that goes into its parts, and text that turns into
//! structures while it is typed.

use super::symbols::typed_symbol;
use super::{LinearFormat, MathExpr, MathLook, MathNode, build, symbol};

/// A place in an equation. Letters and structures count as one step each.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MathCursor {
    /// From the outside: the structure in its row, and the row in it.
    pub path: Vec<(usize, usize)>,
    pub at: usize,
    /// The other end of the selection, in the same row.
    pub anchor: usize,
}

impl MathCursor {
    pub fn range(&self) -> std::ops::Range<usize> {
        self.at.min(self.anchor)..self.at.max(self.anchor)
    }

    fn go(&mut self, at: usize, extend: bool) {
        self.at = at;
        if !extend {
            self.anchor = at;
        }
    }
}

/// Where a movement led.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Inside,
    /// Out of the equation, in front of it.
    Before,
    After,
}

impl MathExpr {
    /// How many places to the right there are.
    pub fn units(&self) -> usize {
        self.nodes.iter().map(units_of).sum()
    }

    /// Letters one by one.
    fn split(&mut self) {
        let mut out = Vec::with_capacity(self.nodes.len());
        for node in std::mem::take(&mut self.nodes) {
            match node {
                MathNode::Run(text) => {
                    out.extend(text.chars().map(|c| MathNode::Run(c.to_string())));
                }
                MathNode::Styled { text, look } => {
                    let one = |c: char| MathNode::Styled {
                        text: c.to_string(),
                        look,
                    };
                    out.extend(text.chars().map(one));
                }
                other => out.push(other),
            }
        }
        self.nodes = out;
    }

    fn node_at(&self, unit: usize) -> Option<&MathNode> {
        let mut before = 0;
        self.nodes.iter().find(|n| {
            before += units_of(n);
            before > unit
        })
    }

    /// The row a cursor is in.
    pub fn row_at(&self, path: &[(usize, usize)]) -> Option<&Self> {
        let Some(((unit, slot), rest)) = path.split_first() else {
            return Some(self);
        };
        let slots = self.node_at(*unit)?.slots();
        slots.get(*slot)?.row_at(rest)
    }

    /// The same for changing it; letters are divided on the way.
    fn row_mut(&mut self, path: &[(usize, usize)]) -> Option<&mut Self> {
        self.split();
        let Some(((unit, slot), rest)) = path.split_first() else {
            return Some(self);
        };
        let node = self.nodes.get_mut(*unit)?;
        let mut slots = node.slots_mut();
        if *slot >= slots.len() {
            return None;
        }
        slots.swap_remove(*slot).row_mut(rest)
    }

    /// The first part that waits for something to be typed.
    fn first_empty(&self) -> Option<Vec<(usize, usize)>> {
        let mut unit = 0;
        for node in &self.nodes {
            for (n, slot) in node.slots().into_iter().enumerate() {
                let inside = if slot.is_empty() {
                    Some(Vec::new())
                } else {
                    slot.first_empty()
                };
                if let Some(mut path) = inside {
                    path.insert(0, (unit, n));
                    return Some(path);
                }
            }
            unit += units_of(node);
        }
        None
    }
}

fn units_of(node: &MathNode) -> usize {
    match node {
        MathNode::Run(text) | MathNode::Styled { text, .. } => text.chars().count(),
        _ => 1,
    }
}

/// Signs after which what stands before them is finished.
fn finishes(c: char) -> bool {
    "+-−=<>≤≥≠±×÷·⋅,;:)]}→".contains(c)
}

/// An equation while it is edited.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MathEditor {
    pub expr: MathExpr,
    pub cursor: MathCursor,
}

impl MathEditor {
    pub fn new(expr: MathExpr, cursor: MathCursor) -> Self {
        let mut own = Self { expr, cursor };
        own.repair();
        own
    }

    /// At the end of the equation.
    pub fn at_end(expr: MathExpr) -> Self {
        let at = expr.units();
        let cursor = MathCursor {
            path: Vec::new(),
            at,
            anchor: at,
        };
        Self { expr, cursor }
    }

    /// Goes to a place that exists after the equation changed.
    pub fn repair(&mut self) {
        while self.expr.row_at(&self.cursor.path).is_none() {
            let (unit, _) = self.cursor.path.pop().unwrap_or_default();
            self.cursor.go(unit + 1, false);
        }
        let units = self.row().units();
        self.cursor.at = self.cursor.at.min(units);
        self.cursor.anchor = self.cursor.anchor.min(units);
    }

    fn row(&self) -> &MathExpr {
        self.expr.row_at(&self.cursor.path).unwrap_or(&self.expr)
    }

    /// The row to be changed. Its letters are divided until `finish`.
    fn row_mut(&mut self) -> &mut MathExpr {
        if self.expr.row_at(&self.cursor.path).is_none() {
            self.cursor = MathCursor::default();
        }
        let path = self.cursor.path.clone();
        if path.is_empty() {
            self.expr.split();
            return &mut self.expr;
        }
        self.expr.row_mut(&path).expect("the path was checked")
    }

    fn finish(&mut self) {
        self.expr.tidy();
        self.repair();
    }

    /// The structure around the cursor.
    pub(super) fn around(&self) -> Option<&MathNode> {
        let ((unit, _), outer) = self.cursor.path.split_last()?;
        self.expr.row_at(outer)?.node_at(*unit)
    }

    /// Changes the structure around the cursor, which may have to go elsewhere then.
    pub(super) fn with_around<R>(&mut self, change: impl FnOnce(&mut MathNode) -> R) -> Option<R> {
        let ((unit, _), outer) = self.cursor.path.split_last()?;
        let outer = outer.to_vec();
        let node = self.expr.row_mut(&outer)?.nodes.get_mut(*unit)?;
        let out = change(node);
        self.expr.tidy();
        Some(out)
    }

    /// Puts the cursor behind what is different from another state of the equation, as after undo.
    pub fn go_to_change(&mut self, other: &MathExpr) {
        self.cursor = MathCursor::default();
        let (mut row, mut other) = (&self.expr, other);
        loop {
            let (mut new, mut old) = (row.clone(), other.clone());
            new.split();
            old.split();
            let (new, old) = (new.nodes, old.nodes);
            let same = |(a, b): &(&MathNode, &MathNode)| a == b;
            let front = new.iter().zip(&old).take_while(same).count();
            let room = new.len().min(old.len()) - front;
            let back = new.iter().rev().zip(old.iter().rev());
            let back = back.take(room).take_while(same).count();
            self.cursor.go(new.len() - back, false);
            // Inside a structure that is still the same one
            if new.len() != old.len() || front + back + 1 != new.len() {
                return;
            }
            let (Some(a), Some(b)) = (row.node_at(front), other.node_at(front)) else {
                return;
            };
            let (a, b) = (a.slots(), b.slots());
            let mut changed = a.iter().zip(&b).enumerate().filter(|(_, (a, b))| a != b);
            let (Some((slot, (x, y))), None) = (changed.next(), changed.next()) else {
                return;
            };
            if a.len() != b.len() {
                return;
            }
            self.cursor.path.push((front, slot));
            (row, other) = (x, y);
        }
    }

    pub fn has_selection(&self) -> bool {
        self.cursor.at != self.cursor.anchor
    }

    pub fn selected(&self) -> MathExpr {
        let mut row = self.row().clone();
        row.split();
        let mut out = MathExpr::new(row.nodes[self.cursor.range()].to_vec());
        out.tidy();
        out
    }

    /// Puts something in place of the selection. The cursor goes to its first empty part, where
    /// what was selected goes too, or behind it.
    pub fn insert(&mut self, new: &MathExpr) {
        let range = self.cursor.range();
        let selected = self.selected();
        let mut new = new.clone();
        new.split();
        let mut empty = new.first_empty();
        if !selected.is_empty()
            && let Some(path) = &empty
        {
            if let Some(slot) = new.row_mut(path) {
                *slot = selected;
            }
            empty = new.first_empty();
        }
        let long = new.nodes.len();
        self.row_mut().nodes.splice(range.clone(), new.nodes);
        if let Some(mut path) = empty {
            path[0].0 += range.start;
            self.cursor.path.extend(path);
            self.cursor.go(0, false);
        } else {
            self.cursor.go(range.start + long, false);
        }
        self.finish();
    }

    /// Types a letter. Text before it may become a structure, as in Word.
    pub fn type_char(&mut self, c: char, look: Option<MathLook>, format: LinearFormat) {
        if self.has_selection() {
            self.remove_selection();
        }
        if let Some(look) = look {
            self.insert(&MathExpr::new(vec![MathNode::Styled {
                text: c.to_string(),
                look,
            }]));
            return;
        }
        let named = !c.is_ascii_alphabetic() && self.name_symbol(format);
        if c == ' ' {
            if named || self.build_before(format) {
                return;
            }
            // At the end of a part, a second space leaves it.
            let end = self.cursor.at == self.row().units();
            if !self.cursor.path.is_empty() && end && self.cursor.at > 0 {
                self.right(false);
                return;
            }
        } else if finishes(c) && format == LinearFormat::Unicode {
            let mut row = self.row().clone();
            row.split();
            let before = self.cursor.at.checked_sub(1).map(|n| &row.nodes[n]);
            let open = |t: &str| "^_/([{".contains(t);
            if !before.is_none_or(|n| matches!(n, MathNode::Run(t) if open(t))) {
                self.build_before(format);
            }
        }
        self.insert(&MathExpr::text(c));
    }

    /// Turns `\alpha` before the cursor into its symbol.
    fn name_symbol(&mut self, format: LinearFormat) -> bool {
        let at = self.cursor.at;
        let row = self.row_mut();
        let letter = |n: &MathNode| match n {
            MathNode::Run(t) => t.chars().next(),
            _ => None,
        };
        let mut from = at;
        while from > 0 && letter(&row.nodes[from - 1]).is_some_and(|c| c.is_ascii_alphabetic()) {
            from -= 1;
        }
        let starts = from > 0 && letter(&row.nodes[from - 1]) == Some('\\');
        let name: String = row.nodes[from..at].iter().filter_map(letter).collect();
        let found = match format {
            LinearFormat::Unicode => typed_symbol(&name),
            LinearFormat::Latex => symbol(&name).map(str::to_string),
        };
        if starts && let Some(found) = found {
            let new = MathNode::Run(found);
            row.nodes.splice(from - 1..at, [new]);
            self.cursor.go(from, false);
            self.finish();
            return true;
        }
        self.finish();
        false
    }

    /// Builds what stands before the cursor, up to the last space or open bracket.
    fn build_before(&mut self, format: LinearFormat) -> bool {
        let mut row = self.row().clone();
        row.split();
        let at = self.cursor.at;
        let mut open = 0_usize;
        let mut from = at;
        while from > 0 {
            if let MathNode::Run(t) = &row.nodes[from - 1] {
                match t.as_str() {
                    ")" | "]" | "}" => open += 1,
                    "(" | "[" | "{" | " " if open == 0 => break,
                    "(" | "[" | "{" => open -= 1,
                    _ => {}
                }
            }
            from -= 1;
        }
        let mut before = MathExpr::new(row.nodes[from..at].to_vec());
        let long = before.nodes.len();
        before.tidy();
        let mut source = before.nodes.clone();
        if let Some(MathNode::Run(last)) = source.last_mut() {
            // The space says that the name of a function is finished.
            last.push(' ');
        }
        let mut new = MathExpr::new(build(&source, format));
        new.tidy();
        if new == before || new.is_empty() || format == LinearFormat::Latex && new.is_linear() {
            return false;
        }
        new.split();
        let count = new.nodes.len();
        // An empty part at the end is what comes next.
        let last = MathExpr::new(new.nodes.last().cloned().into_iter().collect());
        let next = last.first_empty();
        self.row_mut().nodes.splice(from..from + long, new.nodes);
        if let Some(mut path) = next {
            path[0].0 = from + count - 1;
            self.cursor.path.extend(path);
            self.cursor.go(0, false);
        } else {
            self.cursor.go(from + count, false);
        }
        self.finish();
        true
    }

    pub fn right(&mut self, extend: bool) -> Step {
        let at = self.cursor.at;
        if !extend && self.has_selection() {
            self.cursor.go(self.cursor.range().end, false);
            return Step::Inside;
        }
        if at < self.row().units() {
            let into = self
                .row()
                .node_at(at)
                .is_some_and(|n| !n.slots().is_empty());
            if into && !extend {
                self.cursor.path.push((at, 0));
                self.cursor.go(0, false);
            } else {
                self.cursor.go(at + 1, extend);
            }
            return Step::Inside;
        }
        let slots = self.around().map_or(0, |n| n.slots().len());
        let Some((unit, slot)) = self.cursor.path.pop() else {
            return Step::After;
        };
        if slot + 1 < slots && !extend {
            self.cursor.path.push((unit, slot + 1));
            self.cursor.go(0, false);
        } else {
            self.cursor.go(unit + 1, false);
            if extend {
                self.cursor.anchor = unit;
            }
        }
        Step::Inside
    }

    pub fn left(&mut self, extend: bool) -> Step {
        let at = self.cursor.at;
        if !extend && self.has_selection() {
            self.cursor.go(self.cursor.range().start, false);
            return Step::Inside;
        }
        if at > 0 {
            let slots = self.row().node_at(at - 1).map_or(0, |n| n.slots().len());
            if slots > 0 && !extend {
                self.cursor.path.push((at - 1, slots - 1));
                self.cursor.go(self.row().units(), false);
            } else {
                self.cursor.go(at - 1, extend);
            }
            return Step::Inside;
        }
        let Some((unit, slot)) = self.cursor.path.pop() else {
            return Step::Before;
        };
        if slot > 0 && !extend {
            self.cursor.path.push((unit, slot - 1));
            self.cursor.go(self.row().units(), false);
        } else {
            self.cursor.go(unit, false);
            if extend {
                self.cursor.anchor = unit + 1;
            }
        }
        Step::Inside
    }

    pub fn home(&mut self, extend: bool) {
        self.cursor.go(0, extend);
    }

    pub fn end(&mut self, extend: bool) {
        self.cursor.go(self.row().units(), extend);
    }

    /// To the next part that is still empty, or the next part at all.
    pub fn next_part(&mut self) -> Step {
        let row = self.row().units();
        self.cursor.go(row, false);
        self.right(false)
    }

    /// Everything in the row; if it is selected already, the row around it.
    pub fn select_all(&mut self) {
        let units = self.row().units();
        if self.cursor.range() == (0..units)
            && let Some((unit, _)) = self.cursor.path.pop()
        {
            self.cursor.at = unit + 1;
            self.cursor.anchor = unit;
            return;
        }
        self.cursor.anchor = 0;
        self.cursor.at = units;
    }

    /// The letters of a word or number at the cursor.
    pub fn select_word(&mut self) {
        let mut row = self.row().clone();
        row.split();
        let same = |n: usize| match &row.nodes[n] {
            MathNode::Run(t) | MathNode::Styled { text: t, .. } => {
                t.chars().all(char::is_alphanumeric)
            }
            _ => false,
        };
        let (mut from, mut to) = (self.cursor.at, self.cursor.at);
        while from > 0 && same(from - 1) {
            from -= 1;
        }
        while to < row.nodes.len() && same(to) {
            to += 1;
        }
        if from == to && to < row.nodes.len() {
            to += 1;
        }
        self.cursor.anchor = from;
        self.cursor.at = to;
    }

    pub fn remove_selection(&mut self) {
        let range = self.cursor.range();
        self.row_mut().nodes.drain(range.clone());
        self.cursor.go(range.start, false);
        self.finish();
    }

    /// Backspace, or Delete if `forward`. A structure is selected first. Returns `false` if there
    /// is nothing to delete in the whole equation.
    pub fn delete(&mut self, forward: bool) -> bool {
        if self.has_selection() {
            self.remove_selection();
            return true;
        }
        let at = self.cursor.at;
        let units = self.row().units();
        let next = if forward {
            (at < units).then_some(at)
        } else {
            at.checked_sub(1)
        };
        if let Some(unit) = next {
            let node = self.row().node_at(unit);
            let letter = node.is_none_or(|n| n.slots().is_empty());
            self.cursor.anchor = if forward { unit } else { unit + 1 };
            self.cursor.at = if forward { unit + 1 } else { unit };
            if letter {
                self.remove_selection();
            }
            return true;
        }
        // Out of a part: the structure around it
        let empty = |n: &MathNode| n.slots().iter().all(|s| s.is_empty());
        let nothing = self.around().is_some_and(empty);
        let Some((unit, _)) = self.cursor.path.pop() else {
            return !self.expr.is_empty();
        };
        self.cursor.anchor = unit;
        self.cursor.at = unit + 1;
        if nothing {
            self.remove_selection();
        }
        true
    }

    /// Gives the selection a look, or takes it away with `None`.
    pub fn set_look(&mut self, look: Option<MathLook>) {
        let range = self.cursor.range();
        let row = self.row_mut();
        for node in &mut row.nodes[range] {
            look_like(node, look);
        }
        self.finish();
    }

    /// The look of the letter before the cursor or at the start of the selection.
    pub fn look(&self) -> Option<MathLook> {
        let range = self.cursor.range();
        let unit = if self.has_selection() {
            range.start
        } else {
            range.start.checked_sub(1)?
        };
        match letters_in(self.row().node_at(unit)?)? {
            MathNode::Styled { look, .. } => Some(*look),
            _ => None,
        }
    }

    /// Writes the equation, or the selection, as a line of text, or builds it out of one.
    pub fn convert(&mut self, format: LinearFormat, linear: bool, all: bool) {
        let whole = all || !self.has_selection();
        if whole {
            self.cursor = MathCursor::default();
            self.cursor.at = self.expr.units();
        }
        let old = self.selected();
        let new = if linear {
            MathExpr::text(old.write_as(format))
        } else {
            let mut new = MathExpr::new(build(&old.nodes, format));
            new.tidy();
            new
        };
        let range = self.cursor.range();
        let count = new.units();
        let mut new = new;
        new.split();
        self.row_mut().nodes.splice(range.clone(), new.nodes);
        self.cursor.go(range.start + count, false);
        self.finish();
    }
}

fn look_like(node: &mut MathNode, look: Option<MathLook>) {
    if let MathNode::Run(text) | MathNode::Styled { text, .. } = node {
        let text = std::mem::take(text);
        *node = match look {
            Some(look) => MathNode::Styled { text, look },
            None => MathNode::Run(text),
        };
        return;
    }
    for part in node.slots_mut() {
        for node in &mut part.nodes {
            look_like(node, look);
        }
        part.tidy();
    }
}

/// The first letters in it.
fn letters_in(node: &MathNode) -> Option<&MathNode> {
    if matches!(node, MathNode::Run(_) | MathNode::Styled { .. }) {
        return Some(node);
    }
    let parts = node.slots().into_iter();
    parts.flat_map(|p| &p.nodes).find_map(letters_in)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_puts_the_cursor_at_the_change() {
        let go = |now: &str, before: &str| {
            let mut e = MathEditor::at_end(MathExpr::parse_linear(now));
            e.go_to_change(&MathExpr::parse_linear(before));
            (e.cursor.path, e.cursor.at)
        };
        assert_eq!(go("ab", "a"), (vec![], 2));
        assert_eq!(go("abc", "ac"), (vec![], 2));
        assert_eq!(go(r"x\frac{ab}{c}", r"x\frac{a}{c}"), (vec![(1, 0)], 2));
        assert_eq!(go("x", r"x\frac{ab}{c}"), (vec![], 1));
    }

    fn typed(text: &str, format: LinearFormat) -> MathEditor {
        let mut e = MathEditor::default();
        for c in text.chars() {
            e.type_char(c, None, format);
        }
        e
    }

    #[test]
    fn text_becomes_an_equation_while_it_is_typed() {
        let e = typed("E=mc^2 +a/b ", LinearFormat::Unicode);
        assert_eq!(e.expr.to_linear(), r"E=mc^{2}+\frac{a}{b}");
        let e = typed("x=(-b±\\sqrt(b^2-4ac))/2a ", LinearFormat::Unicode);
        assert_eq!(
            e.expr.to_linear(),
            r"x=\frac{-b\pm\sqrt{b^{2}-4ac}}{2a}",
            "{:?}",
            e.expr
        );
        let e = typed(r"\alpha +\beta =", LinearFormat::Unicode);
        assert_eq!(e.expr, MathExpr::text("α+β="));
        let e = typed(r"\frac{a b}{2} ", LinearFormat::Latex);
        assert_eq!(e.expr.to_linear(), r"\frac{ab}{2}");
        // The cursor goes where something is missing.
        let mut e = typed(r"\sum_(k=1)^n ", LinearFormat::Unicode);
        assert_eq!(e.cursor.path, [(0, 2)]);
        e.type_char('k', None, LinearFormat::Unicode);
        assert_eq!(e.expr.to_linear(), r"\sum_{k=1}^{n}{k}");
        let e = typed("sin x ", LinearFormat::Unicode);
        assert_eq!(e.expr.to_linear(), r"\sin{x}");
    }

    #[test]
    fn the_cursor_goes_through_all_parts() {
        let expr = MathExpr::parse_linear(r"a\frac{b}{cd}e");
        let mut e = MathEditor::new(expr, MathCursor::default());
        let mut places = vec![e.cursor.clone()];
        while e.right(false) == Step::Inside {
            places.push(e.cursor.clone());
        }
        assert_eq!(places.len(), 2 + 2 + 3 + 2);
        for place in places.iter().rev().skip(1) {
            assert_eq!(e.left(false), Step::Inside);
            assert_eq!(e.cursor, *place);
        }
        assert_eq!(e.left(false), Step::Before);
    }

    #[test]
    fn deleting_selects_a_structure_first() {
        let expr = MathExpr::parse_linear(r"a\frac{b}{c}");
        let mut e = MathEditor::at_end(expr);
        assert!(e.delete(false));
        assert!(e.has_selection());
        assert!(e.delete(false));
        assert_eq!(e.expr, MathExpr::text("a"));
        assert!(e.delete(false));
        assert!(!e.delete(false), "nothing is left");
        // Out of an empty part, the structure goes at once if there is nothing in it.
        e.insert(&MathExpr::new(vec![MathNode::frac(
            MathExpr::default(),
            MathExpr::default(),
        )]));
        assert_eq!(e.cursor.path, [(0, 0)]);
        e.delete(false);
        assert!(e.expr.is_empty());
    }

    #[test]
    fn the_selection_goes_into_what_is_inserted() {
        let mut e = typed("a+b", LinearFormat::Unicode);
        e.select_all();
        e.insert(&MathExpr::new(vec![MathNode::frac(
            MathExpr::default(),
            MathExpr::default(),
        )]));
        assert_eq!(e.expr.to_linear(), r"\frac{a+b}{}");
        assert_eq!(e.cursor.path, [(0, 1)]);
    }

    #[test]
    fn one_line_and_back() {
        let source = MathExpr::parse_linear(r"x = \frac{-b \pm \sqrt{b^2-4ac}}{2a}");
        for format in [LinearFormat::Unicode, LinearFormat::Latex] {
            let mut e = MathEditor::at_end(source.clone());
            e.convert(format, true, true);
            assert!(e.expr.is_linear());
            e.convert(format, false, true);
            assert_eq!(e.expr, source, "{format:?}");
        }
    }
}
