//! The pointers in the memory of an aemorph (rule A12; the
//! ruling "a pointer in the memory is written `[[<chat id>#<line>]]`"): where each pointer is, the
//! memory as markdown with a pointer as a link whose words are its chat's title, and the link's
//! address, which no browser opens. Pure: which pointer is a link is the caller's rule
//! (`Lobby::memory_pointers`).

use crate::chat_key::is_aemorph_id;

/// The scheme of a pointer's link: a press on it opens its chat in the app, never a browser.
pub const SCHEME: &str = "aemorph-pointer:";

/// One pointer of a text: its chat, its 1-based line in the chat's transcript, and the byte
/// range of `[[<chat>#<line>]]` in the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pointer {
    pub chat: String,
    pub line: i64,
    pub start: usize,
    pub end: usize,
}

/// Each pointer of `text`, in order: `[[`, a chat id (a thread id that is not `main`), `#`, a
/// line of ASCII digits that is 1 or more, `]]`. Another text in double brackets is no pointer.
pub fn pointers(text: &str) -> Vec<Pointer> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(open) = text[from..].find("[[").map(|at| from + at) {
        let inner = open + 2;
        let Some(close) = text[inner..].find("]]").map(|at| inner + at) else {
            break;
        };
        match parse(&text[inner..close]) {
            Some((chat, line)) => {
                found.push(Pointer {
                    chat,
                    line,
                    start: open,
                    end: close + 2,
                });
                from = close + 2;
            }
            None => from = inner,
        }
    }
    found
}

/// `<chat>#<line>` as a pointer's chat and line.
fn parse(inner: &str) -> Option<(String, i64)> {
    let (chat, line) = inner.split_once('#')?;
    if !is_aemorph_id(chat) || line.is_empty() || !line.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let line: i64 = line.parse().ok()?;
    (line >= 1).then(|| (chat.to_string(), line))
}

/// The address of the link of a pointer.
pub fn url(chat: &str, line: i64) -> String {
    format!("{SCHEME}{chat}#{line}")
}

/// The chat and the line of a pointer's link; `None` for any other address.
pub fn parse_url(url: &str) -> Option<(String, i64)> {
    parse(url.strip_prefix(SCHEME)?)
}

/// `text` as markdown: each pointer that `title` gives words for becomes a link with those words;
/// any other pointer stays as its plain text.
pub fn linked(text: &str, title: impl Fn(&Pointer) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for pointer in pointers(text) {
        out.push_str(&text[at..pointer.start]);
        match title(&pointer) {
            Some(words) => {
                out.push('[');
                out.push_str(&escape(&words));
                out.push_str("](");
                out.push_str(&url(&pointer.chat, pointer.line));
                out.push(')');
            }
            None => out.push_str(&text[pointer.start..pointer.end]),
        }
        at = pointer.end;
    }
    out.push_str(&text[at..]);
    out
}

/// The words of a link, with each character that markdown reads as a mark escaped.
fn escape(words: &str) -> String {
    let mut out = String::with_capacity(words.len());
    for c in words.chars() {
        if matches!(
            c,
            '\\' | '[' | ']' | '(' | ')' | '*' | '_' | '`' | '<' | '>' | '!' | '$' | '~'
        ) {
            out.push('\\');
        }
        out.push(if c == '\n' { ' ' } else { c });
    }
    out
}

#[cfg(test)]
#[path = "pointers_tests.rs"]
mod tests;
