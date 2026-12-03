//! The diff rule: a line added, a line removed, a word changed inside a line, no change, a change
//! of a line end alone, and a text past the table's bound.

use super::*;

/// The marked parts of one side, as text.
fn marked(lines: &[Line]) -> Vec<String> {
    lines
        .iter()
        .flat_map(|l| &l.runs)
        .filter(|r| r.marked)
        .map(|r| r.text.clone())
        .collect()
}

fn texts(lines: &[Line]) -> Vec<String> {
    lines.iter().map(Line::text).collect()
}

#[test]
fn no_change_marks_nothing_and_keeps_each_line() {
    let text = "Focus: series.\n- the ratio test\n- the root test";
    let found = diff(text, text);
    assert!(!found.changed());
    assert_eq!(texts(&found.before), texts(&found.after));
    assert_eq!(texts(&found.before).join("\n"), text);
    assert!(marked(&found.before).is_empty() && marked(&found.after).is_empty());
    assert!(!diff("", "").changed());
}

#[test]
fn a_line_added_is_marked_whole_on_the_side_of_after() {
    let found = diff("one\ntwo\nfour", "one\ntwo\nthree\nfour");
    assert!(found.changed());
    assert_eq!(texts(&found.before), ["one", "two", "four"]);
    assert_eq!(texts(&found.after), ["one", "two", "three", "four"]);
    assert!(marked(&found.before).is_empty(), "nothing was removed");
    assert_eq!(marked(&found.after), ["three"]);
    let (text, marks) = joined(&found.after);
    assert_eq!(text, "one\ntwo\nthree\nfour");
    assert_eq!(marks, [(8, 13)]);
    assert_eq!(&text[8..13], "three");
}

#[test]
fn a_line_removed_is_marked_whole_on_the_side_of_before() {
    let found = diff("one\ntwo\nthree", "one\nthree");
    assert_eq!(marked(&found.before), ["two"]);
    assert!(marked(&found.after).is_empty(), "nothing was added");
    assert_eq!(texts(&found.after), ["one", "three"]);
    // From an empty text and to one.
    assert_eq!(marked(&diff("", "new line").after), ["new line"]);
    assert_eq!(marked(&diff("old line", "").before), ["old line"]);
}

#[test]
fn a_word_changed_inside_a_line_marks_only_that_word_on_each_side() {
    let found = diff(
        "Focus: power series before the exam.\n- keep",
        "Focus: power series before the final exam.\n- keep",
    );
    assert!(marked(&found.before).is_empty(), "no word went");
    assert_eq!(marked(&found.after), ["final "]);
    assert_eq!(
        found.after[0].text(),
        "Focus: power series before the final exam."
    );
    let swapped = diff("Use the ratio test.", "Use the root test.");
    assert_eq!(marked(&swapped.before), ["ratio"]);
    assert_eq!(marked(&swapped.after), ["root"]);
    assert_eq!(swapped.before[0].text(), "Use the ratio test.");
    assert_eq!(swapped.after[0].text(), "Use the root test.");
    // The second line of each side is the same: never marked.
    assert!(!found.before[1].marked() && !found.after[1].marked());
}

#[test]
fn removed_and_added_lines_pair_in_order_and_the_rest_is_whole() {
    let found = diff("a\nb one\nc one\nz", "a\nb two\nz");
    assert_eq!(marked(&found.before), ["one", "c one"]);
    assert_eq!(marked(&found.after), ["two"]);
}

/// The marked parts of one side as the view draws them.
fn drawn_marks(lines: &[Line]) -> Vec<String> {
    let (text, marks) = joined(lines);
    marks
        .iter()
        .map(|(a, b)| text[*a..*b].to_string())
        .collect()
}

#[test]
fn a_line_break_that_is_the_only_change_is_marked_and_shows() {
    // The break at the end went: the side of before marks it, and the view shows its mark.
    let found = diff("a\n", "a");
    assert!(found.changed(), "the two texts differ");
    assert_eq!(drawn_marks(&found.before), ["↵"]);
    assert!(drawn_marks(&found.after).is_empty(), "nothing was added");
    assert_eq!(joined(&found.after).0, "a");
    // The break came: the side of after marks it.
    let found = diff("a", "a\n");
    assert!(found.changed());
    assert!(drawn_marks(&found.before).is_empty());
    assert_eq!(drawn_marks(&found.after), ["↵"]);
    // An empty line that came is a break alone: it shows its mark too.
    let found = diff("a\nb", "a\n\nb");
    assert!(found.changed());
    assert_eq!(drawn_marks(&found.after), ["↵"]);
    assert_eq!(joined(&found.after).0, "a\n↵\nb");
}

#[test]
fn a_carriage_return_that_is_the_only_change_is_marked_and_shows() {
    let found = diff("a\r\nb", "a\nb");
    assert!(found.changed(), "the two texts differ");
    // Only the return went: the break stays, unmarked, on both sides.
    assert_eq!(joined(&found.before), ("a␍\nb".to_string(), vec![(1, 4)]));
    assert_eq!(joined(&found.after), ("a\nb".to_string(), Vec::new()));
}

#[test]
fn two_equal_texts_have_no_mark_whatever_their_line_ends() {
    for text in ["a\n", "a\r\nb\r\n", "a\n\n", "\n", "one\ntwo", "a\rb"] {
        let found = diff(text, text);
        assert!(!found.changed(), "{text:?}");
        assert!(drawn_marks(&found.before).is_empty() && drawn_marks(&found.after).is_empty());
    }
    // The view draws a text as before: no final break, and no return before a break.
    assert_eq!(joined(&diff("a\r\nb\r\n", "a\r\nb\r\n").before).0, "a\nb");
}

#[test]
fn a_text_past_the_table_bound_marks_its_changed_part_whole() {
    let long: Vec<String> = (0..1_200).map(|i| format!("line {i}")).collect();
    let before = long.join("\n");
    let mut changed = long.clone();
    changed.reverse();
    let after = changed.join("\n");
    let found = diff(&before, &after);
    assert!(found.changed());
    assert_eq!(found.before.len(), 1_200);
    assert!(found.before.iter().all(Line::marked));
    // One long line with many words is marked whole, not matched word by word.
    let words_a = vec!["x"; 1_100].join(" ");
    let words_b = vec!["y"; 1_100].join(" ");
    let one = diff(&words_a, &words_b);
    assert_eq!(marked(&one.before), [words_a]);
    assert_eq!(marked(&one.after), [words_b]);
}
