//! A reply as rendered markdown: raw HTML as text, a stream's unfinished code block or table, the
//! links that open, a code block's header and label, the copy words.

use super::*;

#[test]
fn raw_html_shows_as_text_and_code_stays_as_written() {
    assert_eq!(
        shown_source("Use <b>bold</b> and <!-- a note -->."),
        r"Use \<b>bold\</b> and \<!-- a note -->."
    );
    // An HTML block at the start of a line becomes a paragraph of its text.
    assert_eq!(
        shown_source("<div>\nhi\n</div>\n"),
        "\\<div>\nhi\n\\</div>\n"
    );
    // A comparison, an escaped `<` and autolinks stay.
    for kept in [
        "a < b and 3<4",
        r"an escaped \<b>",
        "see <https://example.com/a?b=c> or <name@example.org>",
    ] {
        assert_eq!(shown_source(kept), kept);
    }
    // Inline code, a fence and an indented block keep their `<`.
    let code = "Run `<cmd>` now.\n\n```html\n<p>hi</p>\n```\n\n    <pre>indented</pre>\n\nThen <i>this</i>.";
    assert_eq!(
        shown_source(code),
        "Run `<cmd>` now.\n\n```html\n<p>hi</p>\n```\n\n    <pre>indented</pre>\n\nThen \\<i>this\\</i>."
    );
    // A list item's indented paragraph is prose, not code.
    assert_eq!(
        shown_source("- one\n\n    <b>two</b>"),
        "- one\n\n    \\<b>two\\</b>"
    );
    // Text with no `<` and characters of any width pass whole.
    assert_eq!(shown_source("Ça va — ✓ ok"), "Ça va — ✓ ok");
}

#[test]
fn a_stream_shows_prose_as_it_comes_and_waits_on_an_open_code_block_or_table() {
    let prose = streamed("The plan has **two** parts and `one");
    assert_eq!(prose.shown, "The plan has **two** parts and `one");
    assert_eq!(prose.pending, None);
    // An open fence: the text before it shows, and the block waits.
    let code = streamed("Run this:\n\n```rust\nfn main() {\n");
    assert_eq!(code.shown, "Run this:\n\n");
    assert_eq!(code.pending, Some(Pending::Code));
    // Once the fence closes, the block shows.
    let closed = streamed("Run this:\n\n```rust\nfn main() {}\n```\n");
    assert_eq!(closed.shown, "Run this:\n\n```rust\nfn main() {}\n```\n");
    assert_eq!(closed.pending, None);
    // A table that the stream is still inside waits, header and all.
    let table = streamed("Two units:\n\n| unit | status |\n|---|---|\n| u-1 | passed |\n");
    assert_eq!(table.shown, "Two units:\n\n");
    assert_eq!(table.pending, Some(Pending::Table));
    let header = streamed("Two units:\n\nunit | status\n--- | ---\n");
    assert_eq!(header.shown, "Two units:\n\n");
    assert_eq!(header.pending, Some(Pending::Table));
    // A blank line after it ends the table: it shows.
    let done = streamed("| unit | status |\n|---|---|\n| u-1 | passed |\n\nThat is all");
    assert!(done.shown.starts_with("| unit"));
    assert_eq!(done.pending, None);
    // A pipe inside a closed fence is no table.
    let fenced = streamed("```\n| a | b |\n```\n");
    assert_eq!(fenced.pending, None);
    // Raw HTML in the part that shows is text.
    assert_eq!(streamed("A <b>").shown, r"A \<b>");
}

#[test]
fn only_http_and_https_links_open() {
    for opens in [
        "https://example.com",
        "http://example.com/a?b=c#d",
        "HTTPS://Example.com/",
    ] {
        assert!(link_opens(opens), "{opens}");
    }
    for stays in [
        "file:///etc/passwd",
        "javascript:alert(1)",
        "mailto:a@b.c",
        "ftp://example.com",
        "x-protean://open",
        "https://",
        "/relative/path",
        "https://example.com/a b",
        "",
    ] {
        assert!(!link_opens(stays), "{stays}");
    }
    assert_eq!(
        link_help("https://example.com/a").as_deref(),
        Some("Opens in your browser: https://example.com/a")
    );
    assert_eq!(link_help("file:///x"), None);
}

#[test]
fn a_code_block_has_its_header_words_and_its_label() {
    assert_eq!(code_header(Some("rust")), "rust");
    assert_eq!(code_header(None), "Code");
    assert_eq!(code_header(Some(" ")), "Code");
    assert_eq!(
        code_label(Some("rust"), "fn a() {}\nfn b() {}\n"),
        "rust code, 2 lines"
    );
    assert_eq!(code_label(Some("sh"), "ls"), "sh code, 1 line");
    assert_eq!(code_label(None, "a\nb\nc"), "Code, 3 lines");
    assert_eq!(code_label(None, ""), "Code, 1 line");
}

#[test]
fn the_copy_words_name_what_was_copied() {
    assert_eq!(REPLY_COPIED, "Reply copied");
    assert_eq!(REPLY_NOT_COPIED, "Reply failed to copy");
    assert_eq!(CODE_COPIED, "Code copied");
}
