//! The nesting of each line: list items, block quotes, both, lazy lines, the end of a list, a
//! list that may not interrupt a paragraph, code and thematic breaks.

use super::*;
use crate::record::rendered::classified;

/// The (lists, quotes) of each line of `text`.
fn of(text: &str) -> Vec<(usize, usize)> {
    nestings(&classified(text))
        .into_iter()
        .map(|n| (n.lists, n.quotes))
        .collect()
}

#[test]
fn a_list_item_holds_its_lines_and_a_nested_list_holds_its_own() {
    assert_eq!(
        of("- a\n  - b\n    - c\n- d"),
        [(1, 0), (2, 0), (3, 0), (1, 0)]
    );
    assert_eq!(of("* a\n+ b\n1. c\n10) d"), [(1, 0); 4]);
    // An ordered item's text starts after its number: "10) " is four columns.
    assert_eq!(of("10) a\n    - b"), [(1, 0), (2, 0)]);
    // A paragraph after a blank line in the item stays in it, and so does the blank line; a
    // paragraph at the margin ends the list.
    assert_eq!(
        of("- a\n\n  b\n\nc"),
        [(1, 0), (1, 0), (1, 0), (1, 0), (0, 0)]
    );
    // A tab counts to the next stop of four.
    assert_eq!(of("-\ta\n\tb"), [(1, 0), (1, 0)]);
    // An empty item holds the indented line after it.
    assert_eq!(of("-\n  a"), [(1, 0), (1, 0)]);
}

#[test]
fn a_block_quote_holds_its_lines_and_its_lazy_lines() {
    assert_eq!(of("> a\n> b"), [(0, 1), (0, 1)]);
    assert_eq!(of(">> a\n> > b"), [(0, 2), (0, 2)]);
    // A lazy line continues the quote's paragraph; a blank line ends the quote.
    assert_eq!(of("> a\nb\n\nc"), [(0, 1), (0, 1), (0, 0), (0, 0)]);
    // A list item's lazy line stays in the item.
    assert_eq!(of("- a\nb"), [(1, 0), (1, 0)]);
    // A quote in a list item, and a list in a quote.
    assert_eq!(of("- a\n  > q"), [(1, 0), (1, 1)]);
    assert_eq!(of("> - a\n>   - b\n> c"), [(1, 1), (2, 1), (2, 1)]);
}

#[test]
fn a_list_interrupts_a_paragraph_only_as_commonmark_allows() {
    // A bullet and a 1 interrupt a paragraph; another number and an empty item do not.
    assert_eq!(of("Text\n- a"), [(0, 0), (1, 0)]);
    assert_eq!(of("Text\n1. a"), [(0, 0), (1, 0)]);
    assert_eq!(of("Text\n2. a"), [(0, 0), (0, 0)]);
    assert_eq!(of("Text\n-"), [(0, 0), (0, 0)]);
    assert_eq!(of("- a\n  2. b"), [(1, 0), (1, 0)]);
    // Not a mark: no space after it, a decimal, a thematic break.
    assert_eq!(of("-a\n1.5 b\n- - -\n***"), [(0, 0); 4]);
    // A thematic break or a heading is never a lazy line.
    assert_eq!(of("> a\n---"), [(0, 1), (0, 0)]);
    assert_eq!(of("- a\n# Head"), [(1, 0), (0, 0)]);
}

#[test]
fn code_opens_no_block_and_keeps_the_blocks_that_it_continues() {
    let text = "- a\n\n  ```\n  - not an item\n  ```\n\n  after\n```\nx\n```";
    assert_eq!(
        of(text),
        [
            (1, 0),
            (1, 0),
            (1, 0),
            (1, 0),
            (1, 0),
            (1, 0),
            (1, 0),
            (0, 0),
            (0, 0),
            (0, 0),
        ]
    );
}
