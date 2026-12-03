//! A reply as rendered markdown (S27, S41, S47, S49, S54,
//! S56): the rules that the app's markdown view of a seat reply and of a flow reply follows, pure
//! and tested here. Raw HTML shows as text (`shown_source`); a stream draws a code block or a
//! table only when it is complete (`streamed`); only an `http` or `https` link opens
//! (`link_opens`); a code block has its header words and its accessible label; and the words of
//! a copy.
//!
//! The kit's markdown drops raw HTML, so `shown_source` escapes the `<` that would open a tag
//! outside code. Copy copies the source as written, never this form.

/// The toast after Copy on a reply (S41), and when the copy cannot be made.
pub const REPLY_COPIED: &str = "Reply copied";
pub const REPLY_NOT_COPIED: &str = "Reply failed to copy";
/// The toast after Copy on a code block (S49).
pub const CODE_COPIED: &str = "Code copied";
/// The code block's header without a language.
pub const CODE: &str = "Code";

/// What the stream holds that is not complete yet: it shows as a plain placeholder (S27).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pending {
    Code,
    Table,
}

/// The part of a streamed reply that draws now, and what waits under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Streamed {
    /// The source to draw (raw HTML as text): the text up to a code block or a table that is
    /// still arriving.
    pub shown: String,
    pub pending: Option<Pending>,
}

/// A streamed reply so far (S26, S27): prose and inline code draw as they arrive; a code fence
/// that is still open, or a table that the stream is still inside (its block has no blank line
/// after it yet), is cut off and waits as `pending`.
pub fn streamed(text: &str) -> Streamed {
    let (cut, pending) = match open_fence(text) {
        Some(start) => (start, Some(Pending::Code)),
        None => match open_table(text) {
            Some(start) => (start, Some(Pending::Table)),
            None => (text.len(), None),
        },
    };
    Streamed {
        shown: shown_source(&text[..cut]),
        pending,
    }
}

/// The lines of `text` with the byte offset where each starts, the newline kept.
pub(super) fn lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut at = 0;
    text.split_inclusive('\n').map(move |line| {
        let start = at;
        at += line.len();
        (start, line)
    })
}

/// A fence line: up to three spaces, then three or more backticks or tildes. Its character and
/// its length.
fn fence(line: &str) -> Option<(char, usize)> {
    let body = line.trim_end_matches(['\n', '\r']);
    let indent = body.len() - body.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let rest = &body[indent..];
    let mark = rest.chars().next().filter(|c| *c == '`' || *c == '~')?;
    let count = rest.chars().take_while(|c| *c == mark).count();
    // A backtick fence's info string holds no backtick.
    let info = &rest[count..];
    (count >= 3 && !(mark == '`' && info.contains('`'))).then_some((mark, count))
}

/// Whether `line` closes a fence of `mark` that opened with `count` characters.
fn closes(line: &str, mark: char, count: usize) -> bool {
    fence(line).is_some_and(|(m, n)| {
        let body = line.trim();
        m == mark && n >= count && body.chars().all(|c| c == mark)
    })
}

/// Where a code fence that is still open at the end starts; `None` when every fence closed.
fn open_fence(text: &str) -> Option<usize> {
    let mut open: Option<(usize, char, usize)> = None;
    for (start, line) in lines(text) {
        match open {
            Some((_, mark, count)) if closes(line, mark, count) => open = None,
            Some(_) => {}
            None => open = fence(line).map(|(mark, count)| (start, mark, count)),
        }
    }
    open.map(|(start, _, _)| start)
}

/// A GFM table's delimiter row: cells of dashes with an optional colon at each end, and at least
/// one pipe.
pub(super) fn delimiter_row(line: &str) -> bool {
    let body = line.trim();
    if !body.contains('|') || !body.contains('-') {
        return false;
    }
    body.trim_matches('|').split('|').all(|cell| {
        let cell = cell.trim().trim_start_matches(':').trim_end_matches(':');
        !cell.is_empty() && cell.chars().all(|c| c == '-')
    })
}

/// Where a table that the stream is still inside starts: in the last block (after the last blank
/// line and the last code fence), the first line that starts with a pipe, or the line above a
/// delimiter row.
fn open_table(text: &str) -> Option<usize> {
    let all: Vec<(usize, &str)> = lines(text).collect();
    let (mut from, mut fenced) = (0, None);
    for (i, (_, line)) in all.iter().enumerate() {
        match fenced {
            Some((mark, count)) => {
                if closes(line, mark, count) {
                    fenced = None;
                }
                from = i + 1;
            }
            None => {
                fenced = fence(line);
                if fenced.is_some() || line.trim().is_empty() {
                    from = i + 1;
                }
            }
        }
    }
    let block = &all[from..];
    let piped = block.iter().find(|(_, l)| l.trim_start().starts_with('|'));
    let header = block
        .iter()
        .position(|(_, l)| delimiter_row(l))
        .and_then(|i| i.checked_sub(1).map(|h| block[h]));
    [piped.copied(), header]
        .into_iter()
        .flatten()
        .map(|(start, _)| start)
        .min()
}

/// The source that the kit draws (S47): every `<` that could open raw HTML outside code is
/// escaped, so the tag shows as text. Fenced and indented code, inline code spans, an escaped
/// `<` and an autolink (`<https://…>`, `<name@example.org>`) stay as written.
pub fn shown_source(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for (_, line, code) in classified(text) {
        if code || line.trim().is_empty() {
            out.push_str(line);
        } else {
            out.push_str(&escape_line(line));
        }
    }
    out
}

/// Each line of `text` with the byte offset where it starts, and whether it is code: a fence's
/// lines (the fence lines too) or an indented code block's. A blank line is not code. The math
/// pass (`record::math`) reads the lines as this does, so a formula is never found in code.
pub(super) fn classified(text: &str) -> Vec<(usize, &str, bool)> {
    let mut out = Vec::new();
    let mut fenced: Option<(char, usize)> = None;
    let (mut blank_before, mut in_indented, mut after_list) = (true, false, false);
    for (start, line) in lines(text) {
        if let Some((mark, count)) = fenced {
            if closes(line, mark, count) {
                fenced = None;
            }
            out.push((start, line, true));
            continue;
        }
        if let Some(open) = fence(line) {
            fenced = Some(open);
            out.push((start, line, true));
            continue;
        }
        if line.trim().is_empty() {
            // A blank line keeps an indented code block open.
            out.push((start, line, false));
            blank_before = true;
            continue;
        }
        let indented = line.starts_with('\t') || line.starts_with("    ");
        // Indented code starts after a blank line that does not end a list item's paragraph,
        // and goes on while its lines stay indented.
        in_indented = indented && (in_indented || (blank_before && !after_list));
        out.push((start, line, in_indented));
        if !in_indented && !indented {
            after_list = list_item(line);
        }
        blank_before = false;
    }
    out
}

/// A list item's first line: up to three spaces, then `-`, `*` or `+`, or one to nine digits and
/// `.` or `)`, then a space.
fn list_item(line: &str) -> bool {
    let body = line.trim_start_matches(' ');
    if line.len() - body.len() > 3 {
        return false;
    }
    let digits = body.chars().take_while(char::is_ascii_digit).count();
    let rest = if digits > 0 && digits <= 9 {
        body[digits..]
            .strip_prefix('.')
            .or_else(|| body[digits..].strip_prefix(')'))
    } else {
        body.strip_prefix(['-', '*', '+'])
    };
    rest.is_some_and(|r| r.starts_with([' ', '\t']) || r.trim().is_empty())
}

/// One line outside code: each `<` that opens a tag, a comment or a declaration gets a
/// backslash; inline code spans, an escaped `<` and autolinks stay.
fn escape_line(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len() + 4);
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'\\' && i + 1 < bytes.len() {
            // An escaped character stays as written, `\<` included.
            let next = line[i + 1..].chars().next().map_or(1, char::len_utf8);
            out.push_str(&line[i..i + 1 + next]);
            i += 1 + next;
            continue;
        }
        if c == b'`' {
            let run = bytes[i..].iter().take_while(|b| **b == b'`').count();
            let close = find_run(&bytes[i + run..], run).map(|at| i + run + at + run);
            let end = close.unwrap_or(i + run);
            out.push_str(&line[i..end]);
            i = end;
            continue;
        }
        if c == b'<' {
            if let Some(end) = autolink(&line[i..]) {
                out.push_str(&line[i..i + end]);
                i += end;
                continue;
            }
            let opens = bytes
                .get(i + 1)
                .is_some_and(|n| n.is_ascii_alphabetic() || matches!(n, b'/' | b'!' | b'?'));
            if opens {
                out.push('\\');
            }
        }
        let width = line[i..].chars().next().map_or(1, char::len_utf8);
        out.push_str(&line[i..i + width]);
        i += width;
    }
    out
}

/// Where a run of exactly `run` backticks starts in `bytes`.
pub(super) fn find_run(bytes: &[u8], run: usize) -> Option<usize> {
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            let n = bytes[i..].iter().take_while(|b| **b == b'`').count();
            if n == run {
                return Some(i);
            }
            i += n;
        } else {
            i += 1;
        }
    }
    None
}

/// The length of a CommonMark autolink at the start of `text` (`<scheme:…>` or `<a@b.c>`).
fn autolink(text: &str) -> Option<usize> {
    let end = text.find('>')?;
    let inner = &text[1..end];
    if inner.is_empty() || inner.contains(|c: char| c.is_whitespace() || c == '<') {
        return None;
    }
    let uri = inner.split_once(':').is_some_and(|(scheme, _)| {
        (2..=32).contains(&scheme.len())
            && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
    });
    let email = inner
        .split_once('@')
        .is_some_and(|(local, domain)| !local.is_empty() && domain.contains('.'));
    (uri || email).then_some(end + 1)
}

/// Only an `http` or `https` link with a host opens, in the default browser, on a press (S56).
/// Any other scheme shows as text and opens nothing.
pub fn link_opens(url: &str) -> bool {
    let Some((scheme, rest)) = url.trim().split_once("://") else {
        return false;
    };
    let web = scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https");
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    web && !host.is_empty() && !url.contains(|c: char| c.is_whitespace() || c.is_control())
}

/// The tooltip of a link that opens: its full URL, and where it opens (S56, S57).
pub fn link_help(url: &str) -> Option<String> {
    link_opens(url).then(|| format!("Opens in your browser: {url}"))
}

/// The words at the leading end of a code block's header (S48): its language as the fence
/// names it, else `Code`.
pub fn code_header(language: Option<&str>) -> String {
    match language.map(str::trim).filter(|l| !l.is_empty()) {
        Some(language) => language.to_string(),
        None => CODE.to_string(),
    }
}

/// A code block's accessible label (S54): `rust code, 12 lines`; without a language,
/// `Code, 3 lines`.
pub fn code_label(language: Option<&str>, source: &str) -> String {
    let n = source.lines().count().max(1);
    let count = format!("{n} {}", if n == 1 { "line" } else { "lines" });
    match language.map(str::trim).filter(|l| !l.is_empty()) {
        Some(language) => format!("{language} code, {count}"),
        None => format!("{CODE}, {count}"),
    }
}

#[cfg(test)]
#[path = "rendered_tests.rs"]
mod tests;
