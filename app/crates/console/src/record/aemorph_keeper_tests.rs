//! The words and rules of the aemorph page of leg C3: the count and the bound, the rows of the
//! log and the default list, the line under a reply for a change, an error and no change.

use super::*;

const KEEPER_PAGE: &str = include_str!("../../fixtures/aemorph-keeper.json");
/// The scenes' clock: 2026-10-18 09:05:00 UTC.
const NOW: f64 = 1_792_314_300.0;

fn page() -> Aemorph {
    serde_json::from_str(KEEPER_PAGE).expect("the fixture reads")
}

fn row(n: i64) -> AemorphLogRow {
    page().log.into_iter().find(|r| r.n == n).expect("a row")
}

#[test]
fn the_count_holds_the_characters_against_the_bound_with_commas() {
    assert_eq!(count(&"x".repeat(4210), 6000), "4,210 / 6,000");
    assert_eq!(count("", 12000), "0 / 12,000");
    assert_eq!(
        count("ü".repeat(3).as_str(), 6000),
        "3 / 6,000",
        "characters, not bytes"
    );
    assert_eq!(thousands(1_234_567), "1,234,567");
    assert_eq!(thousands(999), "999");
    assert!(!over(&"x".repeat(6000), 6000));
    assert!(over(&"x".repeat(6001), 6000));
    assert_eq!(
        over_bound(AemorphText::Memory, 12000),
        "The memory is longer than 12,000 characters. Make the text shorter to save it."
    );
}

#[test]
fn a_row_says_when_who_what_why_and_the_cost() {
    let refresh = row(6);
    assert_eq!(when(&refresh, NOW, 0), "08:55");
    assert_eq!(who(&refresh), "Keeper");
    assert_eq!(what(&refresh), "Memory");
    assert_eq!(
        why_line(&refresh),
        "Added the divergent series 2^n/n^2 and the day of the exam."
    );
    assert_eq!(cost(&refresh).as_deref(), Some("$0.01"));
    let edit = row(3);
    assert_eq!(who(&edit), "You");
    assert_eq!(why_line(&edit), "You edited the memory.");
    assert_eq!(cost(&edit), None);
    assert_eq!(
        why_line(&row(1)),
        "You started the aemorph with what it is about."
    );
    assert_eq!(
        why_line(&row(4)),
        "The keeper's answer did not have the expected shape."
    );
    assert_eq!(what(&row(5)), "No change");
    let both = AemorphLogRow {
        changed: vec!["memory".into(), "instructions".into()],
        ..row(6)
    };
    assert_eq!(what(&both), "Instructions and memory");
    let label = row_label(&refresh, NOW, 0);
    assert!(label.starts_with("08:55, Keeper, Memory, Added") && label.ends_with("$0.01"));
    assert_eq!(spend(0.038), "The keeper spent $0.04 on this aemorph.");
}

#[test]
fn the_log_shows_the_changes_by_default_and_each_run_on_show_all() {
    let rows = page().log;
    let shown: Vec<i64> = shown_rows(&rows, false, None).iter().map(|r| r.n).collect();
    assert_eq!(
        shown,
        [6, 3, 2, 1],
        "newest first, the runs with no change left out"
    );
    assert_eq!(hidden(&rows), 2);
    let all: Vec<i64> = shown_rows(&rows, true, None).iter().map(|r| r.n).collect();
    assert_eq!(all, [6, 5, 4, 3, 2, 1]);
    let opened: Vec<i64> = shown_rows(&rows, false, Some(4))
        .iter()
        .map(|r| r.n)
        .collect();
    assert_eq!(opened, [6, 4, 3, 2, 1], "the opened change shows always");
}

#[test]
fn the_line_under_a_reply_names_the_change_or_the_failure_and_no_change_has_none() {
    let rows = page().log;
    let changed = keeper_row(&rows, "c8e1a2b3d4f50001", 4).expect("the row of turn 4");
    assert_eq!(
        change_line(changed),
        Some(ChangeLine {
            words: "Aemorph updated: memory".into(),
            entry: 6,
            failed: false
        })
    );
    let nothing = keeper_row(&rows, "c8e1a2b3d4f50001", 2).expect("the row of turn 2");
    assert_eq!(change_line(nothing), None);
    let failed = keeper_row(&rows, "c8e1a2b3d4f50002", 2).expect("the failed row");
    assert_eq!(
        change_line(failed),
        Some(ChangeLine {
            words: DID_NOT_UPDATE.into(),
            entry: 4,
            failed: true
        })
    );
    assert!(
        keeper_row(&rows, "c8e1a2b3d4f50001", 3).is_none(),
        "no row of that turn"
    );
    assert_eq!(
        updated_line(&[AemorphText::Instructions, AemorphText::Memory]),
        "Aemorph updated: instructions and memory"
    );
    assert_eq!(
        updated_line(&[AemorphText::Instructions]),
        "Aemorph updated: instructions"
    );
}

#[test]
fn a_new_aemorph_writes_its_instructions_while_it_has_only_its_start_entries() {
    let mut fresh = page();
    fresh.state = "updating".into();
    assert!(!writing_first(&fresh), "a refresh is in the log");
    fresh.log.retain(|r| r.kind == START);
    assert!(writing_first(&fresh));
    fresh.state = "idle".into();
    assert!(!writing_first(&fresh));
    assert_eq!(
        restore_label(AemorphText::Memory),
        "Restore the memory of before this change"
    );
    assert_eq!(restored(AemorphText::Instructions), "Instructions restored");
}
