//! Markdown split into blocks, as the Swift app's document reader splits a summary
//! (`DocumentText.markdown`): headings, paragraphs, list items, code, quotes and rules. Each block
//! keeps its own markdown for the kit's Markdown view, and a plain reading without the inline
//! marks. A table or an HTML line reads as a paragraph.

/// What one block is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockKind {
    /// `#` to `######`.
    Heading(u8),
    Paragraph,
    /// `ordinal` counts from 1 in its list; `depth` is 1 at the left edge.
    ListItem {
        ordered: bool,
        ordinal: u32,
        depth: u32,
    },
    /// A fenced block, with the language its fence names.
    Code {
        language: Option<String>,
    },
    Quote,
    Rule,
}

/// One block of a markdown text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: BlockKind,
    /// The block's markdown without its block marks (`## `, `- `, `> `); inline marks stay.
    pub text: String,
    /// What a reader sees: `text` without its inline marks, its lines joined by one space. A code
    /// block keeps its lines.
    pub plain: String,
}

impl Block {
    /// One plain paragraph of `text`, read as it is (a standing, which is not markdown).
    pub fn paragraph(text: &str) -> Block {
        Block {
            kind: BlockKind::Paragraph,
            text: text.to_string(),
            plain: text.to_string(),
        }
    }
}

/// The open block while lines join it.
enum Open {
    None,
    Paragraph(Vec<String>),
    Quote(Vec<String>),
    Item(BlockKind, Vec<String>),
}

/// The blocks of `markdown`, in order. A blank text has none.
pub fn blocks(markdown: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut open = Open::None;
    // At each depth of the current list: whether it is ordered, and the items counted so far.
    let mut ordinals: Vec<(bool, u32)> = Vec::new();
    let mut lines = markdown.lines();
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if let Some((fence, language)) = fence(line) {
            close(&mut open, &mut out);
            ordinals.clear();
            let mut body = Vec::new();
            for next in lines.by_ref() {
                if next.trim_start().starts_with(fence) {
                    break;
                }
                body.push(next);
            }
            let text = body.join("\n");
            out.push(Block {
                kind: BlockKind::Code { language },
                plain: text.clone(),
                text,
            });
        } else if trimmed.is_empty() {
            close(&mut open, &mut out);
        } else if let Some((level, text)) = heading(trimmed) {
            close(&mut open, &mut out);
            ordinals.clear();
            out.push(block(BlockKind::Heading(level), &[text.to_string()]));
        } else if is_rule(trimmed) {
            close(&mut open, &mut out);
            ordinals.clear();
            out.push(Block {
                kind: BlockKind::Rule,
                text: String::new(),
                plain: String::new(),
            });
        } else if let Some((ordered, indent, text)) = list_item(line) {
            close(&mut open, &mut out);
            let depth = indent / 2 + 1;
            ordinals.truncate(depth);
            ordinals.resize(depth, (ordered, 0));
            // Another marker type starts another list.
            if ordinals[depth - 1].0 != ordered {
                ordinals[depth - 1] = (ordered, 0);
            }
            ordinals[depth - 1].1 += 1;
            let kind = BlockKind::ListItem {
                ordered,
                ordinal: ordinals[depth - 1].1,
                depth: depth as u32,
            };
            open = Open::Item(kind, vec![text.to_string()]);
        } else if let Some(text) = trimmed.strip_prefix('>') {
            let text = text.strip_prefix(' ').unwrap_or(text).to_string();
            match &mut open {
                Open::Quote(lines) => lines.push(text),
                _ => {
                    close(&mut open, &mut out);
                    ordinals.clear();
                    open = Open::Quote(vec![text]);
                }
            }
        } else {
            match &mut open {
                Open::Paragraph(lines) | Open::Quote(lines) | Open::Item(_, lines) => {
                    lines.push(trimmed.to_string());
                }
                Open::None => {
                    ordinals.clear();
                    open = Open::Paragraph(vec![trimmed.to_string()]);
                }
            }
        }
    }
    close(&mut open, &mut out);
    out
}

fn close(open: &mut Open, out: &mut Vec<Block>) {
    match std::mem::replace(open, Open::None) {
        Open::None => {}
        Open::Paragraph(lines) => out.push(block(BlockKind::Paragraph, &lines)),
        Open::Quote(lines) => out.push(block(BlockKind::Quote, &lines)),
        Open::Item(kind, lines) => out.push(block(kind, &lines)),
    }
}

fn block(kind: BlockKind, lines: &[String]) -> Block {
    Block {
        kind,
        text: lines.join("\n"),
        plain: plain(&lines.join(" ")),
    }
}

/// A fence line (three or more backticks or tildes) and the language it names.
fn fence(line: &str) -> Option<(&'static str, Option<String>)> {
    let trimmed = line.trim_start();
    let mark = if trimmed.starts_with("```") {
        "```"
    } else if trimmed.starts_with("~~~") {
        "~~~"
    } else {
        return None;
    };
    let language = trimmed
        .trim_start_matches(mark.as_bytes()[0] as char)
        .trim();
    Some((mark, (!language.is_empty()).then(|| language.to_string())))
}

/// `## Title` as `(2, "Title")`; trailing `#` marks are not part of the title.
fn heading(trimmed: &str) -> Option<(u8, &str)> {
    let level = trimmed.bytes().take_while(|&c| c == b'#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let rest = &trimmed[level..];
    if !rest.is_empty() && !rest.starts_with(' ') {
        return None;
    }
    let title = rest.trim().trim_end_matches('#').trim_end();
    Some((level as u8, title))
}

/// Three or more `-`, `*` or `_` and nothing else but spaces.
fn is_rule(trimmed: &str) -> bool {
    let marks: Vec<char> = trimmed.chars().filter(|c| *c != ' ').collect();
    marks.len() >= 3 && ['-', '*', '_'].iter().any(|m| marks.iter().all(|c| c == m))
}

/// `- text`, `* text`, `+ text` or `1. text`: whether it is ordered, its indent and its text.
fn list_item(line: &str) -> Option<(bool, usize, &str)> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    let rest = &line[indent..];
    if let Some(text) = ["- ", "* ", "+ "].iter().find_map(|m| rest.strip_prefix(m)) {
        return Some((false, indent, text.trim()));
    }
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if (1..=9).contains(&digits) {
        let after = &rest[digits..];
        if let Some(text) = after
            .strip_prefix(". ")
            .or_else(|| after.strip_prefix(") "))
        {
            return Some((true, indent, text.trim()));
        }
    }
    None
}

/// `text` without its inline marks: emphasis, code spans, links and images, escapes.
pub fn plain(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '\\' if chars.get(i + 1).is_some_and(char::is_ascii_punctuation) => {
                out.push(chars[i + 1]);
                i += 2;
            }
            '`' => {
                let n = run(&chars, i, '`');
                match find_run(&chars, i + n, '`', n) {
                    Some(end) => {
                        let inner: String = chars[i + n..end].iter().collect();
                        out.push_str(inner.trim());
                        i = end + n;
                    }
                    None => {
                        out.extend(&chars[i..i + n]);
                        i += n;
                    }
                }
            }
            '*' | '_' => {
                let n = run(&chars, i, c);
                let before = i.checked_sub(1).map(|j| chars[j]);
                let after = chars.get(i + n).copied();
                let space = |x: Option<char>| x.is_none_or(char::is_whitespace);
                let word = |x: Option<char>| x.is_some_and(char::is_alphanumeric);
                // A lone mark between spaces is text, and so is an underscore inside a word.
                let literal =
                    (space(before) && space(after)) || (c == '_' && word(before) && word(after));
                if literal {
                    out.extend(&chars[i..i + n]);
                }
                i += n;
            }
            '!' if chars.get(i + 1) == Some(&'[') => match link(&chars, i + 1) {
                Some((label, end)) => {
                    out.push_str(&plain(&label));
                    i = end;
                }
                None => {
                    out.push(c);
                    i += 1;
                }
            },
            '[' => match link(&chars, i) {
                Some((label, end)) => {
                    out.push_str(&plain(&label));
                    i = end;
                }
                None => {
                    out.push(c);
                    i += 1;
                }
            },
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

fn run(chars: &[char], from: usize, c: char) -> usize {
    chars[from..].iter().take_while(|&&x| x == c).count()
}

/// The start of the next run of exactly `n` marks at or after `from`.
fn find_run(chars: &[char], from: usize, c: char, n: usize) -> Option<usize> {
    let mut i = from;
    while i < chars.len() {
        if chars[i] == c {
            let len = run(chars, i, c);
            if len == n {
                return Some(i);
            }
            i += len;
        } else {
            i += 1;
        }
    }
    None
}

/// `[label](target)` from the `[` at `open`: the label and the index after the `)`.
fn link(chars: &[char], open: usize) -> Option<(String, usize)> {
    let mut depth = 0;
    let mut close = None;
    for (j, &c) in chars.iter().enumerate().skip(open) {
        match c {
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(j);
                    break;
                }
            }
            _ => {}
        }
    }
    let close = close?;
    if chars.get(close + 1) != Some(&'(') {
        return None;
    }
    let end = chars[close + 2..].iter().position(|&c| c == ')')? + close + 2;
    Some((chars[open + 1..close].iter().collect(), end + 1))
}

#[cfg(test)]
#[path = "markdown_tests.rs"]
mod tests;
