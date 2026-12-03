//! Plain text drawn as paragraphs (the instructions of an aemorph): one empty line or more starts
//! a new paragraph, and a single line break inside a paragraph stays a line break. No markdown is
//! read. A line that holds only spaces and tabs is empty, as in the markdown of the memory, so the
//! two texts of one page part their paragraphs by one rule. Pure and tested here; the app draws
//! each paragraph as its own text and gives a copy the selection as Rune reads it
//! (`El::selection_copy`), so a copy gives the text as it is stored.

use super::math_copy::Selected;
use std::ops::Range;

/// The paragraphs of `text`, in order, as byte ranges: each run of lines that are not empty, from
/// the first byte of its first line to the end of its last line, without that line's end (`\n` or
/// `\r\n`). The line breaks inside a paragraph stay as they are stored. None for a text with no
/// line that is not empty.
pub fn paragraphs(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut open: Option<Range<usize>> = None;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let start = at;
        at += line.len();
        let body = line.strip_suffix('\n').unwrap_or(line);
        let body = body.strip_suffix('\r').unwrap_or(body);
        if body.trim_matches([' ', '\t']).is_empty() {
            out.extend(open.take());
            continue;
        }
        let end = start + body.len();
        open = Some(match open {
            Some(paragraph) => paragraph.start..end,
            None => start..end,
        });
    }
    out.extend(open);
    out
}

/// What copying a selection over the paragraphs of `text` gives: the stored text from the first
/// selected byte to the last, with the empty lines between two paragraphs as stored; the whole
/// stored text when the selection holds each paragraph whole. `paragraphs` are those of
/// [`paragraphs`]; `selected` are the selection's texts in tree order, one for each paragraph.
/// `None` when the selection holds nothing or does not match the paragraphs: copy the drawn
/// text.
pub fn selection_copy(
    text: &str,
    paragraphs: &[Range<usize>],
    selected: &[Selected],
) -> Option<String> {
    if paragraphs.is_empty()
        || selected.len() != paragraphs.len()
        || selected
            .iter()
            .zip(paragraphs)
            .any(|(s, p)| s.len != p.len() || s.range.end > s.len)
    {
        return None;
    }
    if selected.iter().all(|s| s.range == (0..s.len)) {
        return Some(text.to_string());
    }
    let mut held = selected
        .iter()
        .zip(paragraphs)
        .filter(|(s, _)| !s.range.is_empty());
    let (first, first_at) = held.next()?;
    let start = first_at.start + first.range.start;
    let end = match held.next_back() {
        Some((last, last_at)) => last_at.start + last.range.end,
        None => first_at.start + first.range.end,
    };
    text.get(start..end).map(str::to_string)
}

#[cfg(test)]
#[path = "paragraphs_tests.rs"]
mod tests;
