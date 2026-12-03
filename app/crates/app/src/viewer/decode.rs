//! The bytes to a body, off the main thread: one thread per opened document reads a local file
//! (bounded, regular files only), lets the library decide the kind, and decodes. An image
//! decodes on the image cache's worker and this thread waits for it; a PDF's thread stays as
//! the document's render thread (`pages`).

use super::{Body, Chunks, Grid, Phase, ViewedDocument, pages};
use console::document::{Document, DocumentKind, FILE_BOUND, Sheet, Text, byte_text};
use rune::ImageCache;
use std::io::Read;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

/// The lines in one run of a text: a run is the unit a long text builds by. A run is shaped
/// whole in the frame it comes near the screen: 120 lines took 9 to 10 ms there, 40 lines take
/// about 4 ms.
pub const RUN_LINES: usize = 40;
/// The fewest lines in a markdown section: a section ends at the first block boundary after
/// this many lines (or at the end of the file).
pub const SECTION_LINES: usize = 40;
/// A sheet column's width bounds, and the points per character of its widest cell.
const COLUMN_MIN: f32 = 56.0;
const COLUMN_MAX: f32 = 280.0;
const POINTS_PER_CHAR: f32 = 7.0;
/// A column's padding, both sides together.
const COLUMN_PAD: f32 = 16.0;
/// The rows a column's width reads; the rest take the same width.
const WIDTH_ROWS: usize = 200;

/// Where the bytes come from.
pub(crate) enum Source {
    Bytes(Arc<[u8]>),
    File(PathBuf),
}

/// Decodes `source` into `doc` on a new thread. A thread that cannot start leaves words.
pub(crate) fn spawn(doc: ViewedDocument, cache: Arc<ImageCache>, source: Source) {
    let failed = doc.clone();
    let started = std::thread::Builder::new()
        .name("protean-viewer".into())
        .spawn(move || {
            let bytes = match source {
                Source::Bytes(bytes) => bytes,
                Source::File(path) => match read_local(&path) {
                    Ok(bytes) => bytes.into(),
                    Err(words) => {
                        doc.land(Phase::Failed { kind: None, words });
                        return;
                    }
                },
            };
            decode(doc, &cache, bytes);
        });
    if let Err(error) = started {
        failed.land(Phase::Failed {
            kind: None,
            words: format!("The viewer could not start a thread: {error}"),
        });
    }
}

/// A local file's bytes: a regular file only (a folder, a pipe or a device is refused before it
/// opens), read through any link, at most `FILE_BOUND` bytes.
pub(crate) fn read_local(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let words = |e: std::io::Error| format!("The file could not be read: {e}.");
    let resolved = std::fs::canonicalize(path).map_err(words)?;
    let meta = std::fs::metadata(&resolved).map_err(words)?;
    if !meta.is_file() {
        return Err(
            "This is not a regular file. The viewer opens files, not folders, pipes or devices."
                .to_string(),
        );
    }
    let file = std::fs::File::open(&resolved).map_err(words)?;
    let mut bytes = Vec::new();
    file.take(FILE_BOUND as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(words)?;
    if bytes.len() > FILE_BOUND {
        return Err(format!(
            "The file is larger than the viewer's limit of 24 MiB ({}).",
            byte_text(meta.len() as usize)
        ));
    }
    Ok(bytes)
}

/// Decides the kind and lands the body (or the reason it has none).
fn decode(doc: ViewedDocument, cache: &ImageCache, bytes: Arc<[u8]>) {
    let kind = DocumentKind::of(&doc.path, &bytes);
    let body = match Document::read(&doc.path, &bytes) {
        Document::Pdf => return pages::run(doc, &bytes),
        Document::Image { .. } => {
            let image = cache.load(bytes.clone());
            match image.wait() {
                Ok(size) => Body::Image {
                    image: image.clone(),
                    size,
                },
                Err(_) => {
                    let words = format!(
                        "{} starts as an image, but this viewer cannot decode it.",
                        doc.title
                    );
                    return doc.land(Phase::Failed {
                        kind: Some(kind),
                        words,
                    });
                }
            }
        }
        Document::Markdown(text) => {
            let (sections, links) = sections(&text.text);
            Body::Markdown(Chunks {
                sections,
                links,
                ..chunks(text)
            })
        }
        Document::Text(text) => Body::Text(chunks(text)),
        Document::Sheet(Ok(book)) => Body::Sheet(book.sheets.into_iter().map(grid).collect()),
        Document::Sheet(Err(why)) => {
            return doc.land(Phase::Failed {
                kind: Some(kind),
                words: sentence(&why),
            });
        }
        Document::Binary { bytes } => Body::Binary { bytes },
    };
    doc.land(Phase::Ready {
        kind,
        body: Arc::new(body),
    });
}

/// The text cut into runs of `RUN_LINES` whole lines; each run keeps its line ends.
pub(crate) fn chunks(text: Text) -> Chunks {
    let mut runs = Vec::new();
    let (mut start, mut lines) = (0, 0);
    for (at, _) in text.text.match_indices('\n') {
        lines += 1;
        if lines == RUN_LINES {
            runs.push(start..at + 1);
            (start, lines) = (at + 1, 0);
        }
    }
    if start < text.text.len() || runs.is_empty() {
        runs.push(start..text.text.len());
    }
    Chunks {
        text,
        runs,
        sections: Vec::new(),
        links: String::new(),
    }
}

/// Markdown cut into sections of at least `SECTION_LINES` lines, and its link definitions. A
/// section ends only where a top-level block starts at the first column: before a heading, or
/// after a blank line before a line that starts no list item and no indented block. Never
/// inside a fenced code block, an HTML comment block, or a `pre`, `script`, `style` or `textarea`
/// block. A line that starts with a tab starts no section: a tab is four columns, so the line
/// belongs to the block above it. The sections cover the text once, in order.
pub(crate) fn sections(text: &str) -> (Vec<Range<usize>>, String) {
    let (mut ranges, mut links) = (Vec::new(), String::new());
    let (mut start, mut at, mut lines) = (0, 0, 0);
    let mut fence: Option<(char, usize)> = None;
    // The HTML block that holds the cut, as the mark that ends it.
    let mut html: Option<HtmlEnd> = None;
    let mut blank_before = true;
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        let rest = body.trim_start_matches(' ');
        let indent = body.len() - rest.len();
        if let Some((mark, length)) = fence {
            if indent <= 3 && fence_of(rest).is_some_and(|(m, n)| m == mark && n >= length) {
                let after = rest.trim_start_matches(mark);
                if after.trim().is_empty() {
                    fence = None;
                }
            }
        } else if let Some(end) = html {
            if end.is_in(body) {
                html = None;
            }
        } else {
            let starts = indent == 0
                && !rest.starts_with('\t')
                && (is_heading(rest) || (blank_before && !rest.is_empty() && !is_list_item(rest)));
            if starts && lines >= SECTION_LINES {
                ranges.push(start..at);
                (start, lines) = (at, 0);
            }
            if indent <= 3 {
                fence = fence_of(rest);
                if is_link_definition(rest) {
                    links.push_str(rest);
                    links.push('\n');
                }
            }
            // An HTML block starts only at the start of a line, at most three spaces in.
            if indent <= 3 && fence.is_none() {
                html = HtmlEnd::opened_by(rest);
            }
        }
        blank_before = body.trim().is_empty();
        lines += 1;
        at += line.len();
    }
    if start < text.len() || ranges.is_empty() {
        ranges.push(start..text.len());
    }
    (ranges, links)
}

/// A section's markdown with the file's link definitions before it. A definition is no block,
/// so the section's first block stays first. After the words, a fence that the section leaves
/// open would show the definitions as lines of code.
pub(crate) fn section_source(words: &str, links: &str) -> String {
    if links.is_empty() {
        words.to_string()
    } else {
        format!("{links}\n{words}")
    }
}

/// What ends an HTML block that a blank line does not end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HtmlEnd {
    /// `<!--` ends at `-->`.
    Comment,
    /// `<pre`, `<script`, `<style` or `<textarea` ends at one of their closing tags.
    Tag,
}

impl HtmlEnd {
    const TAGS: [&'static str; 4] = ["pre", "script", "style", "textarea"];

    /// The block that `rest` (a line without its indent) opens and does not close itself.
    fn opened_by(rest: &str) -> Option<HtmlEnd> {
        if let Some(after) = rest.strip_prefix("<!--") {
            return (!after.contains("-->")).then_some(HtmlEnd::Comment);
        }
        let lower = rest.to_ascii_lowercase();
        let after = lower.strip_prefix('<')?;
        let opens = Self::TAGS.iter().any(|tag| {
            after
                .strip_prefix(tag)
                .is_some_and(|end| end.is_empty() || end.starts_with([' ', '\t', '>']))
        });
        (opens && !HtmlEnd::Tag.is_in(rest)).then_some(HtmlEnd::Tag)
    }

    /// True when `line` holds the mark that ends the block.
    fn is_in(self, line: &str) -> bool {
        match self {
            HtmlEnd::Comment => line.contains("-->"),
            HtmlEnd::Tag => {
                let lower = line.to_ascii_lowercase();
                Self::TAGS
                    .iter()
                    .any(|tag| lower.contains(&format!("</{tag}>")))
            }
        }
    }
}

/// An opening or closing code fence: its character and its length (three or more). A backtick
/// fence has no backtick after its run: "```a``` words" is inline code.
fn fence_of(rest: &str) -> Option<(char, usize)> {
    let mark = rest.chars().next().filter(|c| *c == '`' || *c == '~')?;
    let length = rest.chars().take_while(|c| *c == mark).count();
    let inline = mark == '`' && rest[length..].contains('`');
    (length >= 3 && !inline).then_some((mark, length))
}

/// An ATX heading: one to six `#`, then a space, a tab or the line's end.
fn is_heading(rest: &str) -> bool {
    let marks = rest.chars().take_while(|c| *c == '#').count();
    (1..=6).contains(&marks)
        && rest[marks..]
            .chars()
            .next()
            .is_none_or(|c| c == ' ' || c == '\t')
}

/// A list item's start: `-`, `*` or `+`, or digits then `.` or `)`, then a space or the end.
fn is_list_item(rest: &str) -> bool {
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    let marker = match rest[digits..].chars().next() {
        Some('-' | '*' | '+') if digits == 0 => 1,
        Some('.' | ')') if (1..=9).contains(&digits) => digits + 1,
        _ => return false,
    };
    rest[marker..]
        .chars()
        .next()
        .is_none_or(|c| c == ' ' || c == '\t')
}

/// A link reference definition alone on its line: `[name]: destination`, then at most a title
/// in quotes or parentheses. A footnote (`[^name]:`) is not one.
fn is_link_definition(rest: &str) -> bool {
    let Some(inner) = rest.strip_prefix('[').filter(|r| !r.starts_with('^')) else {
        return false;
    };
    let Some((name, after)) = inner.split_once("]:") else {
        return false;
    };
    let mut words = after.trim().splitn(2, char::is_whitespace);
    let destination = words.next().unwrap_or("");
    let title = words.next().unwrap_or("").trim();
    let quoted = title.is_empty()
        || [('"', '"'), ('\'', '\''), ('(', ')')]
            .iter()
            .any(|(a, b)| title.len() >= 2 && title.starts_with(*a) && title.ends_with(*b));
    !name.trim().is_empty() && !name.contains(['[', ']']) && !destination.is_empty() && quoted
}

/// A sheet with each column as wide as its widest cell in the first rows, within bounds.
pub(crate) fn grid(sheet: Sheet) -> Grid {
    let mut widths = vec![COLUMN_MIN; sheet.columns()];
    for row in sheet.rows.iter().take(WIDTH_ROWS) {
        for (column, cell) in row.iter().enumerate() {
            let longest = cell.lines().map(|l| l.chars().count()).max().unwrap_or(0);
            let width =
                (longest as f32 * POINTS_PER_CHAR + COLUMN_PAD).clamp(COLUMN_MIN, COLUMN_MAX);
            widths[column] = widths[column].max(width);
        }
    }
    Grid { sheet, widths }
}

/// The library's words as a sentence: a capital first, a full stop last.
fn sentence(words: &str) -> String {
    let mut chars = words.chars();
    let mut out: String = match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    };
    if !out.ends_with('.') {
        out.push('.');
    }
    out
}
