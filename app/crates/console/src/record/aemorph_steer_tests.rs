//! The words and rules of Steer: the bound of the words, the rows that the log shows with a
//! steer, and a steer row in each of its three cases (a change, no change, a failure).

use super::*;
use crate::models::aemorph::Aemorph;

const STEERED: &str = include_str!("../../fixtures/aemorph-steer.json");
const KEEPER_PAGE: &str = include_str!("../../fixtures/aemorph-keeper.json");
/// The scenes' clock: 2026-10-18 09:05:00 UTC.
const NOW: f64 = 1_792_314_300.0;

/// The page of Thesis notes after a steer: four rows, the steer at the top.
fn steered() -> Aemorph {
    let whole: serde_json::Value = serde_json::from_str(STEERED).expect("the fixture reads");
    serde_json::from_value(whole["page"].clone()).expect("a page")
}

/// A steer row whose keeper changed nothing.
fn no_change() -> AemorphLogRow {
    serde_json::from_str(
        r#"{"n": 8, "when": "2026-10-18T09:03:00+00:00", "who": "keeper", "kind": "steer",
            "why": "The instructions ask for short answers already.", "cost_usd": 0.006,
            "changed": [], "error": null, "refused": [], "steer": "Use short answers."}"#,
    )
    .expect("a row")
}

/// A steer row whose keeper failed.
fn failed() -> AemorphLogRow {
    serde_json::from_str(
        r#"{"n": 9, "when": "2026-10-18T09:04:00+00:00", "who": "keeper", "kind": "steer",
            "why": null, "cost_usd": 0.5, "changed": [], "error": "timed_out", "refused": [],
            "steer": "From now on this is about HW7."}"#,
    )
    .expect("a row")
}

#[test]
fn the_words_hold_1_to_8000_characters_and_the_count_shows_the_bound() {
    assert_eq!(BOUND, 8000);
    assert!(empty("") && empty("  \n\t"));
    assert!(!empty("Stop using LaTeX."));
    assert!(!over(&"x".repeat(8000)));
    assert!(over(&"x".repeat(8001)));
    assert!(!over(&"ü".repeat(8000)), "characters, not bytes");
    assert_eq!(count(&"x".repeat(120)), "120 / 8,000");
    assert_eq!(count(&"x".repeat(8001)), "8,001 / 8,000");
    assert_eq!(
        over_bound(),
        "The words are longer than 8,000 characters. Make them shorter to send them."
    );
    assert_eq!(
        edit_open(AemorphText::Memory),
        "Save or cancel your edit of the memory first."
    );
    assert_eq!(
        edit_on_its_way(AemorphText::Instructions),
        "Your edit of the instructions is on its way."
    );
}

#[test]
fn a_steer_row_shows_by_default_in_each_case_when_the_lobby_steers() {
    let mut rows = steered().log;
    rows.insert(0, failed());
    rows.insert(1, no_change());
    let shown: Vec<i64> = shown_rows(&rows, false, None, true)
        .iter()
        .map(|r| r.n)
        .collect();
    assert_eq!(
        shown,
        [9, 8, 4, 3, 2, 1],
        "each steer row, the failed one too"
    );
    assert_eq!(hidden(&rows, true), 0);
    // Without the capability: the rule of before, which hides a row with no change.
    let before: Vec<i64> = shown_rows(&rows, false, None, false)
        .iter()
        .map(|r| r.n)
        .collect();
    assert_eq!(before, [4, 3, 2, 1]);
    assert_eq!(hidden(&rows, false), 2);
    // The rows of before keep their rule with the capability: a run with no change hides.
    let keeper: Aemorph = serde_json::from_str(KEEPER_PAGE).expect("the keeper fixture");
    for steer in [false, true] {
        let shown: Vec<i64> = shown_rows(&keeper.log, false, None, steer)
            .iter()
            .map(|r| r.n)
            .collect();
        assert_eq!(shown, [6, 3, 2, 1]);
        assert_eq!(hidden(&keeper.log, steer), 2);
        assert_eq!(
            shown_rows(&keeper.log, true, None, steer).len(),
            6,
            "Show all runs"
        );
    }
}

#[test]
fn a_steer_row_says_steer_its_words_on_one_line_and_the_keepers_why() {
    let row = steered().log[0].clone();
    assert_eq!(
        quoted(&row),
        "“Answer with Socratic questions. Ask one question at a time and wait for my answer.”"
    );
    assert_eq!(what(&row).as_deref(), Some("Instructions"));
    assert_eq!(
        outcome(&row),
        "Added a rule: ask Socratic questions, one at a time."
    );
    let label = row_label(&row, NOW, 0);
    assert_eq!(
        label,
        "09:02, Steer, Instructions, “Answer with Socratic questions. Ask one question at a time \
         and wait for my answer.”, Added a rule: ask Socratic questions, one at a time., $0.01"
    );
    // Words with line breaks show on one line.
    let mut lines = row.clone();
    lines.steer = Some("Stop using LaTeX.\n\n  Use plain words.\n".into());
    assert_eq!(quoted(&lines), "“Stop using LaTeX. Use plain words.”");
    // Each other row keeps its label of before.
    let keeper: Aemorph = serde_json::from_str(KEEPER_PAGE).expect("the keeper fixture");
    for r in &keeper.log {
        assert_eq!(row_label(r, NOW, 0), keeper_label(r, NOW, 0));
    }
}

#[test]
fn a_steer_row_with_no_change_or_a_failure_says_so() {
    let nothing = no_change();
    assert_eq!(what(&nothing), None);
    assert_eq!(
        outcome(&nothing),
        "No change. The instructions ask for short answers already."
    );
    let mut bare = no_change();
    bare.why = None;
    assert_eq!(outcome(&bare), NO_CHANGE);
    let broke = failed();
    assert_eq!(what(&broke), None);
    assert_eq!(
        outcome(&broke),
        "The aemorph did not update. The keeper did not answer in time."
    );
    assert!(row_label(&broke, NOW, 0).starts_with(
        "09:04, Steer, “From now on this is about HW7.”, The aemorph did not update."
    ));
    assert!(row_label(&broke, NOW, 0).ends_with("$0.50"));
}
