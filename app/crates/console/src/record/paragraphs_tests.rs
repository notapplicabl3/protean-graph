use super::*;

/// The paragraphs of `text` as the texts that the app draws.
fn drawn(text: &str) -> Vec<&str> {
    paragraphs(text).into_iter().map(|r| &text[r]).collect()
}

/// The selection of bytes `ranges` (one for each paragraph) of the paragraphs of `text`.
fn copy(text: &str, ranges: &[Range<usize>]) -> Option<String> {
    let parts = paragraphs(text);
    let selected: Vec<Selected> = parts
        .iter()
        .zip(ranges)
        .map(|(p, r)| Selected {
            len: p.len(),
            range: r.clone(),
            text: &text[p.start + r.start..p.start + r.end],
        })
        .collect();
    selection_copy(text, &parts, &selected)
}

#[test]
fn an_empty_line_starts_a_paragraph_and_a_single_line_break_stays_in_one() {
    assert_eq!(
        drawn("Help with series.\nGive an example first.\n\nAsk one question at a time."),
        [
            "Help with series.\nGive an example first.",
            "Ask one question at a time."
        ]
    );
    // One text with no empty line is one paragraph, with its line break.
    assert_eq!(drawn("One line.\nTwo lines."), ["One line.\nTwo lines."]);
}

#[test]
fn more_empty_lines_and_lines_of_spaces_part_two_paragraphs_once() {
    assert_eq!(drawn("A.\n\n\n\nB."), ["A.", "B."]);
    assert_eq!(drawn("A.\n  \t\nB."), ["A.", "B."]);
    // The empty lines at the start and at the end start no paragraph.
    assert_eq!(drawn("\n\nA.\n\n"), ["A."]);
    assert!(drawn("\n \n\t\n").is_empty());
    assert!(drawn("").is_empty());
}

#[test]
fn a_paragraph_keeps_its_carriage_returns_inside_and_drops_its_line_end() {
    let text = "A.\r\nB.\r\n\r\nC.\r\n";
    assert_eq!(drawn(text), ["A.\r\nB.", "C."]);
}

#[test]
fn no_markdown_is_read() {
    let text = "# Not a heading\n- not a list\n\n**not bold**";
    assert_eq!(
        drawn(text),
        ["# Not a heading\n- not a list", "**not bold**"]
    );
}

#[test]
fn a_copy_of_each_paragraph_whole_gives_the_text_as_it_is_stored() {
    let text = "\nA first line.\nA second line.\n\n \n\nThe last.\n";
    let parts = paragraphs(text);
    let whole: Vec<Range<usize>> = parts.iter().map(|p| 0..p.len()).collect();
    assert_eq!(copy(text, &whole).as_deref(), Some(text));
}

#[test]
fn a_copy_across_two_paragraphs_keeps_the_empty_lines_between_them() {
    let text = "Alpha beta.\n\n\nGamma delta.";
    // From "beta." to "Gamma".
    assert_eq!(
        copy(text, &[6..11, 0..5]).as_deref(),
        Some("beta.\n\n\nGamma")
    );
    // A part of one paragraph.
    assert_eq!(copy(text, &[0..5, 0..0]).as_deref(), Some("Alpha"));
    assert_eq!(copy(text, &[0..0, 6..12]).as_deref(), Some("delta."));
}

#[test]
fn a_selection_that_does_not_match_the_paragraphs_copies_the_drawn_text() {
    let text = "A.\n\nB.";
    let parts = paragraphs(text);
    // Nothing selected.
    assert_eq!(copy(text, &[0..0, 0..0]), None);
    // A text of another length.
    let other = [Selected {
        len: 9,
        range: 0..2,
        text: "A.",
    }];
    assert_eq!(selection_copy(text, &parts, &other), None);
    // One text too few.
    let one = [Selected {
        len: 2,
        range: 0..2,
        text: "A.",
    }];
    assert_eq!(selection_copy(text, &parts, &one), None);
}
