//! Copy of a selection over formulas set in their lines: each formula that the selection holds
//! comes back with its delimiters, in its place; one at an edge of the selection stays out; the
//! padding that copying skips stays skipped; a selection with no formula copies the drawn text.

use super::*;

/// "The mean is \(\frac{a+b}{2}\), and $x^2$ too." as the kit draws it.
fn mean() -> SetText {
    let content = "The mean is , and  too.".to_string();
    SetText {
        content,
        uncopied: Vec::new(),
        formulas: vec![
            (12, "\\(\\frac{a+b}{2}\\)".to_string()),
            (18, "$x^2$".to_string()),
        ],
    }
}

fn piece<'a>(t: &SetText, range: Range<usize>, text: &'a str) -> Selected<'a> {
    Selected {
        len: t.content.len(),
        range,
        text,
    }
}

#[test]
fn a_selection_of_the_whole_text_copies_each_formula_as_written() {
    let t = mean();
    let all = piece(&t, 0..t.content.len(), "The mean is , and  too.");
    assert_eq!(
        selection_copy(std::slice::from_ref(&t), &[all], "The mean is , and  too.").as_deref(),
        Some("The mean is \\(\\frac{a+b}{2}\\), and $x^2$ too.")
    );
}

#[test]
fn a_formula_at_an_edge_of_the_selection_stays_out() {
    let t = mean();
    // "is , and" holds the fraction and not the square, which sits at its end.
    let part = piece(&t, 9..17, "is , and");
    assert_eq!(
        selection_copy(std::slice::from_ref(&t), &[part], "is , and").as_deref(),
        Some("is \\(\\frac{a+b}{2}\\), and")
    );
    // "The mean is " ends where the fraction starts: no formula, the drawn text.
    let before = piece(&t, 0..12, "The mean is ");
    assert_eq!(
        selection_copy(std::slice::from_ref(&t), &[before], "The mean is "),
        None
    );
    // ", and" starts where the fraction ends.
    let after = piece(&t, 12..17, ", and");
    assert_eq!(selection_copy(&[t], &[after], ", and"), None);
}

#[test]
fn a_formula_at_the_start_or_the_end_of_its_text_is_held_by_a_selection_to_that_edge() {
    let t = SetText {
        content: " is a square".to_string(),
        uncopied: Vec::new(),
        formulas: vec![(0, "$x^2$".to_string()), (12, "\\(y\\)".to_string())],
    };
    let all = piece(&t, 0..12, " is a square");
    assert_eq!(
        selection_copy(std::slice::from_ref(&t), &[all], " is a square").as_deref(),
        Some("$x^2$ is a square\\(y\\)")
    );
    let tail = piece(&t, 6..12, "square");
    assert_eq!(
        selection_copy(&[t], &[tail], "square").as_deref(),
        Some("square\\(y\\)")
    );
}

#[test]
fn texts_join_as_drawn_and_only_a_text_that_matches_gets_its_formulas() {
    let t = mean();
    let heading = "A heading";
    let pieces = [
        Selected {
            len: heading.len(),
            range: 2..heading.len(),
            text: "heading",
        },
        piece(&t, 0..8, "The mean"),
    ];
    // No formula in the parts: the drawn text.
    assert_eq!(
        selection_copy(std::slice::from_ref(&t), &pieces, "heading\nThe mean"),
        None
    );
    let pieces = [
        pieces[0].clone(),
        piece(&t, 0..t.content.len(), "The mean is , and  too."),
    ];
    assert_eq!(
        selection_copy(
            std::slice::from_ref(&t),
            &pieces,
            "heading\nThe mean is , and  too."
        )
        .as_deref(),
        Some("heading\nThe mean is \\(\\frac{a+b}{2}\\), and $x^2$ too.")
    );
    // A text of the same length whose part differs is not the formula's text.
    let other = "The mean of , and  two.";
    let wrong = Selected {
        len: other.len(),
        range: 0..other.len(),
        text: other,
    };
    assert_eq!(selection_copy(&[t], &[wrong], other), None);
}

#[test]
fn the_padding_that_copying_skips_stays_skipped() {
    // "Run `ls` then $x$." drawn with inline code's padding around `ls`.
    let pad = '\u{202f}';
    let content = format!("Run {pad}ls{pad} then .");
    let open = 4..4 + pad.len_utf8();
    let close = open.end + 2..open.end + 2 + pad.len_utf8();
    let at = content.len() - 1;
    let t = SetText {
        content: content.clone(),
        uncopied: vec![open, close],
        formulas: vec![(at, "$x$".to_string())],
    };
    let drawn = "Run ls then .";
    let all = piece(&t, 0..content.len(), drawn);
    assert_eq!(
        selection_copy(&[t], &[all], drawn).as_deref(),
        Some("Run ls then $x$.")
    );
}

#[test]
fn a_part_that_is_not_in_the_drawn_text_copies_the_drawn_text() {
    let t = mean();
    let all = piece(&t, 0..t.content.len(), "The mean is , and  too.");
    assert_eq!(
        selection_copy(
            std::slice::from_ref(&t),
            std::slice::from_ref(&all),
            "something else"
        ),
        None
    );
    assert_eq!(selection_copy(&[], &[all], "The mean is , and  too."), None);
    // Nothing panics on ranges past the text.
    let past = Selected {
        len: t.content.len(),
        range: 3..400,
        text: "x",
    };
    assert_eq!(selection_copy(&[t], &[past], "x"), None);
}
