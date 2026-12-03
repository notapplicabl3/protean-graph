//! Math in a reply: the pass that
//! reads LaTeX math in a reply before the markdown parser does, pure and tested here. The parser
//! takes a backslash before punctuation as an escape (`\(` shows as `(`, `\\` as `\`), so the pass
//! takes each formula out first, with its source as the reply wrote it.
//!
//! - Display math, `\[ … \]` and `$$ … $$`, becomes an image of its own
//!   (`![$$…$$](protean-math-0:<n>)`). The kit lifts an image out of its paragraph into a block,
//!   and the app draws the formula in that place.
//! - Inline math, `\( … \)` and `$ … $`, becomes a code span that holds the formula as written.
//!   `Prepared::set_inline` gives each inline formula that the app draws to the kit as an image
//!   that stays in its line (`![<source>](inline:protean-math-0:<n>)`), and the kit sets the app's
//!   picture on the text's baseline. A formula that the engine refuses, that is wider than its
//!   line or than `INLINE_MOST`, or that sits in a table stays the code span. Its line is the
//!   column less the indent of the lists and block quotes that hold its paragraph
//!   (`Prepared::fits`; the nesting of each line comes from `math_nesting.rs`).
//! - A single `$` pair is math only by Pandoc's rule: no space inside either edge, no digit after
//!   the closer, both on one line. One guard more: a body that starts with a digit and holds no
//!   letter and no backslash is a price. So "$5 and $10" stays text.
//! - Code holds no math: a fence, an indented block, an inline code span.
//! - While a reply streams, a display formula whose closer has not come yet is `Open`: the app
//!   shows its source until it closes. A complete reply has no `Open` formula: an opener with no
//!   closer is text.
//! - An opener or a closer that is not part of a formula (`\(`, `\)`, `\[`, `\]`) gets a second
//!   backslash, so the screen shows it with its backslash. So an inline span that a stream has
//!   not closed shows as its source, `\(\frac{2+6}`.
//! - A formula does not cross a blank line or a line of code.

use super::rendered::{classified, delimiter_row, find_run};
use std::ops::Range;

#[path = "math_nesting.rs"]
mod nesting;

/// The widest and the tallest inline formula, in points, that is set in its line. At twice the
/// scale its raster stays inside 1,024 pixels a side, where Rune keeps an image on a shared atlas
/// page, so an inline formula never needs tiles.
pub const INLINE_MOST: f32 = 512.0;

/// The start of an image source that the kit keeps in its line (`Markdown::inline_images`).
const INLINE: &str = "inline:";

/// How much narrower each list makes the lines of its items, in points: the column of its
/// markers. It mirrors the kit's markdown style (`MarkdownStyle::from_kit`, `list_indent: 32.0`,
/// with no `list_nested_indent`), which the app's reply style keeps. The kit keeps the value
/// private, so the app's test measures it in a drawn reply.
pub const LIST_INDENT: f32 = 32.0;
/// The width of a block quote's rule, in points: the kit's `quote: QuoteLook { width: 2.0, .. }`.
pub const QUOTE_RULE: f32 = 2.0;
/// The room between a block quote's rule and its text, in points: the kit's
/// `quote: QuoteLook { pad: 12.0, .. }`.
pub const QUOTE_PAD: f32 = 12.0;
/// How much narrower each block quote makes the lines inside it, in points.
pub const QUOTE_INSET: f32 = QUOTE_RULE + QUOTE_PAD;

/// Whether an inline formula drawn `width` by `height` points is set in a line of a column
/// `column` points wide: it fits the column, and neither side passes `INLINE_MOST`. Else its
/// source shows in the code style. A formula in a list item or a block quote has a narrower line:
/// `Prepared::fits` takes the indent of its block off the column first.
pub fn fits_inline(width: f32, height: f32, column: f32) -> bool {
    let room = if column.is_finite() {
        column.min(INLINE_MOST)
    } else {
        INLINE_MOST
    };
    width.is_finite() && height.is_finite() && width <= room && height <= INLINE_MOST
}

/// The blocks that hold a paragraph: how many lists and how many block quotes, at any depth.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Nesting {
    pub lists: usize,
    pub quotes: usize,
}

impl Nesting {
    /// How much narrower the paragraph's lines are than the column, in points.
    pub fn indent(self) -> f32 {
        self.lists as f32 * LIST_INDENT + self.quotes as f32 * QUOTE_INSET
    }
}

/// The tooltip on a display formula that the app could not draw: its source shows in its place.
pub const NOT_DRAWN: &str = "The app could not draw this formula, so it shows the source.";
/// The tooltip on a display formula that is still arriving.
pub const ARRIVING: &str = "This formula is not complete yet. It shows when it is complete.";

/// The place of a formula.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Closed `\[ … \]` or `$$ … $$`: set math in a row of its own.
    Display,
    /// A display formula that the stream has not closed yet.
    Open,
    /// `\( … \)` or `$ … $`, inside a line.
    Inline,
}

/// How a formula is marked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delimiter {
    /// `\[ … \]`
    Brackets,
    /// `$$ … $$`
    Dollars,
    /// `\( … \)`
    Parens,
    /// `$ … $`
    Dollar,
}

impl Delimiter {
    pub fn opener(self) -> &'static str {
        match self {
            Delimiter::Brackets => "\\[",
            Delimiter::Dollars => "$$",
            Delimiter::Parens => "\\(",
            Delimiter::Dollar => "$",
        }
    }

    pub fn closer(self) -> &'static str {
        match self {
            Delimiter::Brackets => "\\]",
            Delimiter::Dollars => "$$",
            Delimiter::Parens => "\\)",
            Delimiter::Dollar => "$",
        }
    }
}

/// One formula of a reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Formula {
    pub kind: Kind,
    pub delimiter: Delimiter,
    /// The LaTeX between the delimiters, as the reply wrote it: what the engine reads. A line
    /// after the first loses the quote marks (`>`) that its block quote gives it.
    pub source: String,
    /// The formula with its delimiters (an `Open` one without its closer): what shows when the
    /// formula is not drawn.
    pub written: String,
}

/// A reply after the math pass: the markdown that the kit reads, and the formulas.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prepared {
    /// The reply with each display formula as an image of its own, and each inline formula as a
    /// code span of its written form. Everything else is as the reply wrote it, but for the
    /// second backslash before an opener or a closer that is not part of a formula.
    pub markdown: String,
    /// Every formula in the order of the reply. A display image names its index.
    pub formulas: Vec<Formula>,
    /// The scheme of this reply's image sources: `protean-math-0`, or the first
    /// `protean-math-<k>` that the reply does not hold, so no image of the reply's own is a formula.
    scheme: String,
    /// Where each inline formula's code span is in `markdown`, in order.
    spans: Vec<InlineSpan>,
}

/// An inline formula's code span in the markdown.
#[derive(Clone, Debug, PartialEq, Eq)]
struct InlineSpan {
    at: Range<usize>,
    /// The formula's index.
    n: usize,
    /// The kit can set it in its line: it is not in a table, whose cells draw an image's alt text.
    settable: bool,
    /// The lists and quotes that hold its paragraph.
    nesting: Nesting,
}

impl Prepared {
    /// The image source of formula `n`.
    pub fn src(&self, n: usize) -> String {
        format!("{}:{n}", self.scheme)
    }

    /// The image source of inline formula `n`, which the kit keeps in its line.
    pub fn inline_src(&self, n: usize) -> String {
        format!("{INLINE}{}:{n}", self.scheme)
    }

    /// The inline formula that an image source names, with its index, when this pass made it.
    pub fn inline(&self, src: &str) -> Option<(usize, &Formula)> {
        let n: usize = src
            .strip_prefix(INLINE)?
            .strip_prefix(self.scheme.as_str())?
            .strip_prefix(':')?
            .parse()
            .ok()?;
        self.formulas
            .get(n)
            .filter(|f| f.kind == Kind::Inline)
            .map(|f| (n, f))
    }

    /// The lists and block quotes that hold the paragraph of inline formula `n`.
    pub fn nesting(&self, n: usize) -> Nesting {
        self.spans
            .iter()
            .find(|span| span.n == n)
            .map(|span| span.nesting)
            .unwrap_or_default()
    }

    /// Whether inline formula `n`, drawn `width` by `height` points, is set in its line in a
    /// column `column` points wide: `fits_inline` in the column less the indent of the lists and
    /// quotes that hold its paragraph.
    pub fn fits(&self, n: usize, width: f32, height: f32, column: f32) -> bool {
        fits_inline(width, height, column - self.nesting(n).indent())
    }

    /// The markdown that the kit reads when the app sets inline formulas in their lines: each
    /// inline formula that `set` answers `true` for becomes an image in its line, its alt text the
    /// formula's source (`![\frac{a}{b}](inline:protean-math-0:3)`); any other stays the code span
    /// of its written form. `set` hears only a formula outside a table, in order.
    pub fn set_inline(&self, mut set: impl FnMut(usize, &Formula) -> bool) -> String {
        let mut out = String::with_capacity(self.markdown.len() + 16);
        let mut copied = 0;
        for span in &self.spans {
            let Some(formula) = self.formulas.get(span.n) else {
                continue;
            };
            if !span.settable || !set(span.n, formula) {
                continue;
            }
            out.push_str(&self.markdown[copied..span.at.start]);
            let label = escaped(&one_line(formula.source.trim()));
            out.push_str(&format!("![{label}]({})", self.inline_src(span.n)));
            copied = span.at.end;
        }
        out.push_str(&self.markdown[copied..]);
        out
    }

    /// The display formula that an image source names, with its index, when this pass made it.
    pub fn display(&self, src: &str) -> Option<(usize, &Formula)> {
        let n: usize = src
            .strip_prefix(self.scheme.as_str())?
            .strip_prefix(':')?
            .parse()
            .ok()?;
        self.formulas
            .get(n)
            .filter(|f| f.kind != Kind::Inline)
            .map(|f| (n, f))
    }
}

/// The math pass over `text`. `streaming`: the reply is still arriving, so a display formula at
/// its end with no closer yet is `Open`.
pub fn prepare(text: &str, streaming: bool) -> Prepared {
    let scheme = (0..)
        .map(|k| format!("protean-math-{k}"))
        .find(|s| !text.contains(s.as_str()))
        .unwrap_or_default();
    let mut out = Prepared {
        markdown: String::with_capacity(text.len() + 16),
        formulas: Vec::new(),
        scheme,
        spans: Vec::new(),
    };
    let lines = classified(text);
    let nested = nesting::nestings(&lines);
    let mut i = 0;
    while i < lines.len() {
        let (start, line, code) = lines[i];
        if code || line.trim().is_empty() {
            out.markdown.push_str(line);
            i += 1;
            continue;
        }
        // A run of text lines with no blank line in it: no formula leaves its run.
        let mut j = i;
        while j < lines.len() && !lines[j].2 && !lines[j].1.trim().is_empty() {
            j += 1;
        }
        let end = lines.get(j).map_or(text.len(), |l| l.0);
        scan(
            &text[start..end],
            streaming && j == lines.len(),
            &nested[i..j],
            &mut out,
        );
        i = j;
    }
    out
}

/// A formula found in a run: its byte range in the run, and the formula.
struct Found {
    start: usize,
    end: usize,
    formula: Formula,
}

/// Finds the formulas of one run and writes the run, with each formula replaced, to `out`.
/// `at_end`: the run ends the text of a reply that is still arriving. `nested`: the lists and
/// quotes that hold each line of the run.
fn scan(run: &str, at_end: bool, nested: &[Nesting], out: &mut Prepared) {
    let bytes = run.as_bytes();
    // A run with a table's delimiter row holds a table (in a block quote too).
    let table = run
        .lines()
        .any(|line| delimiter_row(line.trim_start().trim_start_matches(['>', ' ', '\t'])));
    let (mut i, mut copied) = (0, 0);
    while i < bytes.len() {
        let found = match bytes[i] {
            b'\\' => {
                let n = bytes[i..].iter().take_while(|b| **b == b'\\').count();
                if n % 2 == 0 {
                    // Pairs of backslashes are text.
                    i += n;
                    continue;
                }
                let at = i + n - 1;
                let found = match bytes.get(at + 1) {
                    Some(b'[') => display(run, at, Delimiter::Brackets, at_end),
                    Some(b'(') => parens(run, at),
                    _ => None,
                };
                if found.is_none() {
                    // An opener or a closer that is not part of a formula gets a second
                    // backslash, so the parser shows it as the reply wrote it, not as `(`.
                    if matches!(bytes.get(at + 1), Some(b'(' | b')' | b'[' | b']')) {
                        out.markdown.push_str(&run[copied..at]);
                        out.markdown.push('\\');
                        copied = at;
                    }
                    // An escaped character is text, so `\$` opens nothing.
                    i = at + 1 + run[at + 1..].chars().next().map_or(0, char::len_utf8);
                }
                found
            }
            b'`' => {
                // A code span closes on its own line; a run of backticks with no closer is text.
                let n = bytes[i..].iter().take_while(|b| **b == b'`').count();
                let line_end = run[i..].find('\n').map_or(run.len(), |k| i + k);
                i = match find_run(&bytes[i + n..line_end], n) {
                    Some(at) => i + n + at + n,
                    None => i + n,
                };
                None
            }
            b'$' if bytes.get(i + 1) == Some(&b'$') => {
                let found = display(run, i, Delimiter::Dollars, at_end);
                if found.is_none() {
                    i += 2;
                }
                found
            }
            b'$' => {
                let found = dollar(run, i);
                if found.is_none() {
                    i += 1;
                }
                found
            }
            _ => {
                i += run[i..].chars().next().map_or(1, char::len_utf8);
                None
            }
        };
        if let Some(found) = found {
            out.markdown.push_str(&run[copied..found.start]);
            // The nesting of the line where the formula starts.
            let line = run[..found.start].matches('\n').count();
            let place = nested.get(line).copied().unwrap_or_default();
            emit(found.formula, !table, place, out);
            i = found.end;
            copied = i;
        }
    }
    out.markdown.push_str(&run[copied..]);
}

/// Writes one formula in the markdown and keeps it. `settable`: an inline formula is outside a
/// table. `nesting`: the lists and quotes that hold its line.
fn emit(formula: Formula, settable: bool, nesting: Nesting, out: &mut Prepared) {
    let n = out.formulas.len();
    match formula.kind {
        Kind::Display | Kind::Open => {
            let alt = escaped(&one_line(&formula.written));
            out.markdown.push_str(&format!("![{alt}]({})", out.src(n)));
        }
        Kind::Inline => {
            let start = out.markdown.len();
            out.markdown
                .push_str(&code_span(&one_line(&formula.written)));
            out.spans.push(InlineSpan {
                at: start..out.markdown.len(),
                n,
                settable,
                nesting,
            });
        }
    }
    out.formulas.push(formula);
}

/// Whether the byte at `at` has an even number of backslashes before it: it is not escaped.
fn unescaped(bytes: &[u8], at: usize) -> bool {
    bytes[..at]
        .iter()
        .rev()
        .take_while(|b| **b == b'\\')
        .count()
        % 2
        == 0
}

/// Where the closer `close` that ends a formula opened at `from` starts in `run`, before `limit`.
/// A backslash closer must not be escaped; a dollar closer must not follow a backslash.
fn closer(run: &str, from: usize, limit: usize, close: &str) -> Option<usize> {
    let bytes = run.as_bytes();
    let mut k = from;
    while let Some(at) = run[k..limit].find(close).map(|a| k + a) {
        if unescaped(bytes, at) {
            return Some(at);
        }
        k = at + 1;
    }
    None
}

/// A display formula that opens at `at` with `delimiter`. With no closer in the run, it is
/// `Open` when the run ends a stream, else no formula.
fn display(run: &str, at: usize, delimiter: Delimiter, at_end: bool) -> Option<Found> {
    let body = at + delimiter.opener().len();
    let depth = quote_depth(run, at);
    match closer(run, body, run.len(), delimiter.closer()) {
        Some(close) => {
            let source = unquoted(&run[body..close], depth);
            if source.trim().is_empty() {
                return None;
            }
            let written = format!("{}{source}{}", delimiter.opener(), delimiter.closer());
            Some(Found {
                start: at,
                end: close + delimiter.closer().len(),
                formula: Formula {
                    kind: Kind::Display,
                    delimiter,
                    source,
                    written,
                },
            })
        }
        None if at_end => {
            let source = unquoted(&run[body..], depth);
            let written = format!("{}{source}", delimiter.opener());
            Some(Found {
                start: at,
                end: run.len(),
                formula: Formula {
                    kind: Kind::Open,
                    delimiter,
                    source,
                    written,
                },
            })
        }
        None => None,
    }
}

/// An inline formula `\( … \)` that opens at `at`. With no closer, the opener is text.
fn parens(run: &str, at: usize) -> Option<Found> {
    let body = at + 2;
    let close = closer(run, body, run.len(), "\\)")?;
    let source = unquoted(&run[body..close], quote_depth(run, at));
    if source.trim().is_empty() {
        return None;
    }
    Some(inline(at, close + 2, Delimiter::Parens, source))
}

/// An inline formula `$ … $` that opens at `at`, by Pandoc's rule and the price guard.
fn dollar(run: &str, at: usize) -> Option<Found> {
    let bytes = run.as_bytes();
    let body = at + 1;
    if run[body..].chars().next().is_none_or(char::is_whitespace) {
        return None;
    }
    let line_end = run[at..].find('\n').map_or(run.len(), |k| at + k);
    let close = closer(run, body, line_end, "$")?;
    let source = &run[body..close];
    let before_close = source.chars().next_back();
    let after_close = bytes.get(close + 1);
    if before_close.is_none_or(char::is_whitespace) || after_close.is_some_and(u8::is_ascii_digit) {
        return None;
    }
    let price = source.starts_with(|c: char| c.is_ascii_digit())
        && !source.contains(|c: char| c.is_ascii_alphabetic() || c == '\\');
    if price {
        return None;
    }
    Some(inline(at, close + 1, Delimiter::Dollar, source.to_string()))
}

fn inline(start: usize, end: usize, delimiter: Delimiter, source: String) -> Found {
    let written = format!("{}{source}{}", delimiter.opener(), delimiter.closer());
    Found {
        start,
        end,
        formula: Formula {
            kind: Kind::Inline,
            delimiter,
            source,
            written,
        },
    }
}

/// How many block quotes hold the line where `at` is: the `>` marks before it, when only marks
/// and spaces come before it on its line.
fn quote_depth(run: &str, at: usize) -> usize {
    let line_start = run[..at].rfind('\n').map_or(0, |k| k + 1);
    let lead = &run[line_start..at];
    let marks = lead.chars().filter(|c| *c == '>').count();
    let only_marks = lead.chars().all(|c| c == '>' || c == ' ' || c == '\t');
    if only_marks { marks } else { 0 }
}

/// `body` with up to `depth` quote marks (`>`, with the space after it) taken from the start of
/// each line after the first.
fn unquoted(body: &str, depth: usize) -> String {
    if depth == 0 || !body.contains('\n') {
        return body.to_string();
    }
    let mut out = String::with_capacity(body.len());
    for (k, line) in body.split_inclusive('\n').enumerate() {
        let mut rest = line;
        if k > 0 {
            for _ in 0..depth {
                let trimmed = rest.trim_start_matches([' ', '\t']);
                match trimmed.strip_prefix('>') {
                    Some(after) => rest = after.strip_prefix(' ').unwrap_or(after),
                    None => break,
                }
            }
        }
        out.push_str(rest);
    }
    out
}

/// `text` on one line: each run of white space that holds a line break becomes one space.
fn one_line(text: &str) -> String {
    if !text.contains('\n') {
        return text.to_string();
    }
    let parts: Vec<&str> = text.split('\n').collect();
    let last = parts.len() - 1;
    parts
        .iter()
        .enumerate()
        .map(|(k, part)| {
            let part = part.trim_end_matches('\r');
            let part = if k > 0 { part.trim_start() } else { part };
            if k < last { part.trim_end() } else { part }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `text` with a backslash before each ASCII punctuation character, so that the markdown parser
/// reads it as written: an image's alt text.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for c in text.chars() {
        if c.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// A code span that shows `text` as written: a backtick run longer than any inside it, and a
/// space inside each edge when the text starts or ends with a backtick.
fn code_span(text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest + 1);
    let pad = if text.starts_with('`') || text.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{fence}{pad}{text}{pad}{fence}")
}

#[cfg(test)]
#[path = "math_tests.rs"]
mod tests;
