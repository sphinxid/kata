//! Which paragraphs belong to a table of contents, a table of figures or an index. As in Word,
//! their style tells.

use crate::{Document, InlineKind, Paragraph, RevisionKind};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ContentsLine {
    /// Line of a table of contents, with its level from 1.
    Heading(u8),
    /// Line of a table of figures.
    Caption,
    Index,
    /// The title above a table of contents.
    Title,
}

impl ContentsLine {
    /// Whether both can be part of the same list.
    pub fn same_list(self, other: Self) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }
}

impl Document {
    pub fn contents_line(&self, p: &Paragraph) -> Option<ContentsLine> {
        let id = p.props.style_id.as_deref()?;
        // The id depends on the language of Word, the name does not.
        let name = self.styles.styles.get(id).map_or(id, |s| s.name.as_str());
        let name = name.to_lowercase().replace(' ', "");
        let level = |prefix: &str| {
            let level = name.strip_prefix(prefix)?.parse::<u8>().ok()?;
            (1..=9).contains(&level).then_some(level)
        };
        match name.as_str() {
            "tocheading" => Some(ContentsLine::Title),
            "tableoffigures" => Some(ContentsLine::Caption),
            _ => level("toc")
                .map(ContentsLine::Heading)
                .or_else(|| level("index").map(|_| ContentsLine::Index)),
        }
    }

    /// Heading level from 1, from the style or its outline level.
    pub fn heading_level(&self, p: &Paragraph) -> Option<u8> {
        let level = self.resolve_paragraph_props(p.id)?.outline_level;
        let by_name = || {
            let id = p.props.style_id.as_deref()?;
            let level = id.strip_prefix("Heading")?.parse::<u8>().ok()?;
            (1..=9).contains(&level).then_some(level)
        };
        level.filter(|l| *l < 9).map(|l| l + 1).or_else(by_name)
    }
}

impl Paragraph {
    /// The text a reader sees: fields with their result, without deleted text.
    pub fn visible_text(&self) -> String {
        let mut out = String::new();
        for run in &self.runs {
            let deleted = |r: &crate::RunRevision| r.kind == RevisionKind::Delete;
            if run.revision.as_ref().is_some_and(deleted) {
                continue;
            }
            match &run.content {
                InlineKind::Text(text) => out.push_str(text),
                InlineKind::Field { cached_result, .. } => out.push_str(cached_result),
                InlineKind::Tab | InlineKind::SoftBreak => out.push(' '),
                _ => {}
            }
        }
        out
    }
}
