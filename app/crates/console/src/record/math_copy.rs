//! Copy of a drag selection over formulas set in their lines (`record::math`): the kit draws an
//! inline formula as a picture in its text, and its copy skips the picture. This rule puts the
//! formula back as the reply wrote it, delimiters included, where the selection holds it. Pure
//! and tested here; the app gives it the texts as the kit draws them and the selection as Rune
//! reads it (`El::selection_copy`).
//!
//! A selection holds a formula when it holds the text on both sides of it, or the start or the
//! end of its text where the formula sits there. A selection that holds no formula copies the
//! text as drawn.

use std::ops::Range;

/// A text that the kit draws with formulas set in its line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SetText {
    /// The text as drawn: each formula's alt text cut out.
    pub content: String,
    /// The bytes of `content` that copying skips (the padding of inline code).
    pub uncopied: Vec<Range<usize>>,
    /// Each formula, in order: the byte of `content` that it sits before, and its written form.
    pub formulas: Vec<(usize, String)>,
}

impl SetText {
    /// Bytes `range` of the content as copying takes them: without the bytes it skips.
    fn copied(&self, range: Range<usize>) -> Option<String> {
        let mut out = String::new();
        let mut at = range.start;
        for skip in self
            .uncopied
            .iter()
            .filter(|r| r.end > range.start && r.start < range.end)
        {
            if skip.start > at {
                out.push_str(self.content.get(at..skip.start)?);
            }
            at = at.max(skip.end);
        }
        if at < range.end {
            out.push_str(self.content.get(at..range.end)?);
        }
        Some(out)
    }
}

/// One text of a selection, as Rune gives it: the length of its content in bytes, its selected
/// bytes (empty when none are), and the selected part as copying takes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selected<'a> {
    pub len: usize,
    pub range: Range<usize>,
    pub text: &'a str,
}

/// What copying the selection gives: `drawn` (the texts as copying joins them) with each formula
/// that the selection holds put back in its place as written. `texts` are the texts with set
/// formulas, in the order of the reply; `selected` are the selection's texts in tree order. A
/// selected text is one of `texts` when its length and its selected part match, in order. `None`
/// when the selection holds no formula, or when a part does not match: copy the drawn text.
pub fn selection_copy(texts: &[SetText], selected: &[Selected], drawn: &str) -> Option<String> {
    let mut out = String::with_capacity(drawn.len() + 32);
    let (mut at, mut next, mut put) = (0, 0, false);
    for piece in selected.iter().filter(|s| !s.range.is_empty()) {
        // The piece starts where the last one ended, or after the newline or tab between them.
        let rest = drawn.get(at..)?;
        let start = if rest.starts_with(piece.text) {
            at
        } else if rest.starts_with(['\n', '\t']) && rest[1..].starts_with(piece.text) {
            at + 1
        } else {
            return None;
        };
        out.push_str(&drawn[at..start]);
        at = start + piece.text.len();
        let found = texts.get(next..).and_then(|rest| {
            rest.iter().position(|t| {
                t.content.len() == piece.len
                    && t.copied(piece.range.clone()).as_deref() == Some(piece.text)
            })
        });
        let Some(k) = found else {
            out.push_str(piece.text);
            continue;
        };
        next += k + 1;
        let text = &texts[next - 1];
        let (a, b) = (piece.range.start, piece.range.end.min(text.content.len()));
        let mut from = a;
        for (byte, written) in &text.formulas {
            let p = *byte;
            let left = p > a || (p == 0 && a == 0);
            let right = p < b || (p == text.content.len() && b == text.content.len());
            if !(left && right) || p < from {
                continue;
            }
            out.push_str(&text.copied(from..p)?);
            out.push_str(written);
            from = p;
            put = true;
        }
        out.push_str(&text.copied(from..b)?);
    }
    out.push_str(drawn.get(at..)?);
    put.then_some(out)
}

#[cfg(test)]
#[path = "math_copy_tests.rs"]
mod tests;
