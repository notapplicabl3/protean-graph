//! The lists and block quotes that hold each line of a reply, as CommonMark nests them: the kit's
//! markdown parser follows CommonMark. The math pass gives each inline formula the nesting of the
//! line where it starts, so the formula must fit the line of its list item or quote, which is
//! narrower than the column.
//!
//! A line continues an open block quote with its `>` mark, and an open list item with the item's
//! indent (a blank line continues an item too). A line that continues neither, opens no block
//! and follows a paragraph line is a lazy line: it stays in the paragraph, in all its blocks.
//! A list item interrupts a paragraph only when it is a bullet or starts at 1, and it is not
//! empty. A tab counts to the next stop of four columns.

use super::Nesting;

/// An open block that holds the lines after it.
#[derive(Clone, Copy, Debug)]
enum Block {
    Quote,
    /// A list item: a line continues it when it has `indent` spaces or more.
    Item {
        indent: usize,
    },
}

/// The nesting of each of `lines` (`(start, line, code)`, as the math pass reads them).
pub(super) fn nestings(lines: &[(usize, &str, bool)]) -> Vec<Nesting> {
    let mut open: Vec<Block> = Vec::new();
    // The last line was a paragraph's text, which a lazy line continues.
    let mut paragraph = false;
    let mut out = Vec::with_capacity(lines.len());
    for &(_, line, code) in lines {
        let line = expanded(line.trim_end_matches(['\n', '\r']));
        let mut rest = line.as_str();
        let mut matched = 0;
        for block in &open {
            match *block {
                Block::Quote => match quote_mark(rest) {
                    Some(after) => rest = after,
                    None => break,
                },
                Block::Item { indent } => {
                    if rest.trim().is_empty() {
                        rest = "";
                    } else if spaces(rest) >= indent {
                        rest = &rest[indent..];
                    } else {
                        break;
                    }
                }
            }
            matched += 1;
        }
        if code || rest.trim().is_empty() {
            // Code opens no block, and a blank line closes each quote that it does not mark.
            open.truncate(matched);
            paragraph = false;
            out.push(nesting(&open));
            continue;
        }
        let mut opened = Vec::new();
        loop {
            if let Some(after) = quote_mark(rest) {
                opened.push(Block::Quote);
                rest = after;
                continue;
            }
            if thematic_break(rest) {
                break;
            }
            let Some(item) = list_mark(rest) else {
                break;
            };
            let inside = matched == open.len() && opened.is_empty();
            if paragraph && inside && (!item.interrupts) {
                break;
            }
            opened.push(Block::Item {
                indent: item.indent,
            });
            rest = item.rest;
        }
        let lazy = opened.is_empty() && matched < open.len() && paragraph && !block_start(rest);
        if !lazy {
            open.truncate(matched);
            open.extend(opened);
        }
        paragraph = !rest.trim().is_empty() && !block_start(rest);
        out.push(nesting(&open));
    }
    out
}

fn nesting(open: &[Block]) -> Nesting {
    open.iter()
        .fold(Nesting::default(), |n, block| match block {
            Block::Quote => Nesting {
                quotes: n.quotes + 1,
                ..n
            },
            Block::Item { .. } => Nesting {
                lists: n.lists + 1,
                ..n
            },
        })
}

/// `line` with each tab as the spaces to the next stop of four columns.
fn expanded(line: &str) -> String {
    if !line.contains('\t') {
        return line.to_string();
    }
    let mut out = String::with_capacity(line.len() + 8);
    let mut column = 0;
    for c in line.chars() {
        if c == '\t' {
            let n = 4 - column % 4;
            out.extend(std::iter::repeat_n(' ', n));
            column += n;
        } else {
            out.push(c);
            column += 1;
        }
    }
    out
}

/// The spaces at the start of `text`.
fn spaces(text: &str) -> usize {
    text.len() - text.trim_start_matches(' ').len()
}

/// The text after a block quote's mark: up to three spaces, `>`, and one space after it.
fn quote_mark(text: &str) -> Option<&str> {
    let lead = spaces(text);
    if lead > 3 {
        return None;
    }
    let after = text[lead..].strip_prefix('>')?;
    Some(after.strip_prefix(' ').unwrap_or(after))
}

/// A list item's mark at the start of a line.
struct ItemMark<'a> {
    /// Where the item's text starts: the columns that a later line needs to stay in it.
    indent: usize,
    /// The text after the mark.
    rest: &'a str,
    /// It may interrupt a paragraph: a bullet or a number 1, with text after it.
    interrupts: bool,
}

/// A list item's mark: up to three spaces, then `-`, `+` or `*`, or one to nine digits and `.`
/// or `)`, then the end of the line or a space.
fn list_mark(text: &str) -> Option<ItemMark<'_>> {
    let lead = spaces(text);
    if lead > 3 {
        return None;
    }
    let body = &text[lead..];
    let digits = body.bytes().take_while(u8::is_ascii_digit).count();
    let (mark, first) = if digits > 0 {
        if digits > 9 || !matches!(body.as_bytes().get(digits), Some(b'.' | b')')) {
            return None;
        }
        (digits + 1, body[..digits].parse::<u64>().ok() == Some(1))
    } else if body.starts_with(['-', '+', '*']) {
        (1, true)
    } else {
        return None;
    };
    let after = &body[mark..];
    if after.trim().is_empty() {
        // An empty item: its text would start one space after the mark.
        return Some(ItemMark {
            indent: lead + mark + 1,
            rest: "",
            interrupts: false,
        });
    }
    let gap = spaces(after);
    if gap == 0 {
        return None;
    }
    // Five spaces or more: the item's text is code that starts one space after the mark.
    let gap = if gap > 4 { 1 } else { gap };
    Some(ItemMark {
        indent: lead + mark + gap,
        rest: &after[gap..],
        interrupts: first,
    })
}

/// A thematic break: up to three spaces, then three or more of one of `-`, `*` and `_`, with
/// only spaces between them.
fn thematic_break(text: &str) -> bool {
    if spaces(text) > 3 {
        return false;
    }
    let body = text.trim();
    let Some(mark) = body.chars().next().filter(|c| matches!(c, '-' | '*' | '_')) else {
        return false;
    };
    body.chars().all(|c| c == mark || c == ' ') && body.chars().filter(|c| *c == mark).count() >= 3
}

/// A line that starts a block of its own, so it never continues a paragraph: a thematic break
/// or a heading.
fn block_start(text: &str) -> bool {
    if thematic_break(text) {
        return true;
    }
    let lead = spaces(text);
    let body = &text[lead..];
    let hashes = body.bytes().take_while(|b| *b == b'#').count();
    lead <= 3 && (1..=6).contains(&hashes) && body[hashes..].chars().next().is_none_or(|c| c == ' ')
}

#[cfg(test)]
#[path = "math_nesting_tests.rs"]
mod tests;
