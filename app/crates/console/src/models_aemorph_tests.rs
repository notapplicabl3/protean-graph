//! Each model of the aemorph routes reads the contract's keys, and reads leniently: a field that
//! is absent, null or of another type reads as its default.

use super::*;

const LIST: &str = include_str!("../fixtures/aemorphs.json");
const ONE: &str = include_str!("../fixtures/aemorph.json");

#[test]
fn the_list_reads_each_aemorph_with_its_marks_times_count_and_state() {
    let index: AemorphIndex = serde_json::from_str(LIST).expect("the fixture reads");
    assert_eq!(index.aemorphs.len(), 4);
    let first = &index.aemorphs[0];
    assert_eq!(first.id, "ae0c3b2d1f400001");
    assert_eq!(first.name, "Calculus II");
    assert!(!first.pinned && !first.archived && !first.is_updating());
    assert_eq!(first.created, "2026-10-01T09:00:00+00:00");
    assert_eq!(first.last, "2026-10-18T08:55:00+00:00");
    assert_eq!(first.chats, 4);
    assert!(index.aemorphs[2].pinned);
    assert!(index.aemorphs[3].archived);
}

#[test]
fn one_aemorph_reads_its_texts_and_bounds_and_its_summary() {
    let aemorph: Aemorph = serde_json::from_str(ONE).expect("the fixture reads");
    assert_eq!(aemorph.name, "Calculus II");
    assert!(
        aemorph
            .about
            .as_deref()
            .is_some_and(|a| a.starts_with("Help me"))
    );
    assert!(aemorph.memory.contains("c8e1a2b3d4f50001 line 3"));
    assert_eq!(
        aemorph.bounds,
        Some(AemorphBounds {
            instructions: 6000,
            memory: 12000
        })
    );
    let summary = aemorph.summary();
    assert_eq!(summary.id, aemorph.id);
    assert_eq!(summary.chats, 4);
    assert!(summary.is_updating(), "the keeper writes");
}

#[test]
fn a_field_of_another_shape_reads_as_its_default() {
    let odd: AemorphSummary = serde_json::from_str(
        r#"{"id": 7, "name": null, "pinned": "yes", "archived": 1, "chats": "4", "state": [], "extra": true}"#,
    )
    .expect("a summary reads");
    assert_eq!(odd, AemorphSummary::default());
    let bare: Aemorph =
        serde_json::from_str(r#"{"name": "Notes", "about": 3, "bounds": [1, 2]}"#).expect("reads");
    assert_eq!(bare.name, "Notes");
    assert_eq!(bare.about, None, "an about that is not a string is none");
    assert_eq!(bare.bounds, None, "bounds that are not an object are none");
    assert!(bare.instructions.is_empty() && bare.memory.is_empty());
    let index: AemorphIndex = serde_json::from_str(r#"{"aemorphs": {"a": 1}}"#).expect("reads");
    assert!(index.aemorphs.is_empty());
}

#[test]
fn the_meta_answer_reads_leniently() {
    let meta: AemorphMeta =
        serde_json::from_str(r#"{"name": "Calculus 2", "pinned": true, "archived": false}"#)
            .expect("an answer reads");
    assert_eq!(
        meta,
        AemorphMeta {
            name: "Calculus 2".into(),
            pinned: true,
            archived: false,
        }
    );
    let odd: AemorphMeta =
        serde_json::from_str(r#"{"name": null, "pinned": 1, "x": 2}"#).expect("reads");
    assert_eq!(odd, AemorphMeta::default());
}

const KEEPER_PAGE: &str = include_str!("../fixtures/aemorph-keeper.json");
const ENTRY: &str = include_str!("../fixtures/aemorph-entry.json");

#[test]
fn an_aemorph_of_the_keeper_reads_its_spend_its_log_and_each_row() {
    let page: Aemorph = serde_json::from_str(KEEPER_PAGE).expect("the fixture reads");
    assert_eq!(page.keeper_usd, Some(0.038));
    assert_eq!(page.log.len(), 6);
    let newest = &page.log[0];
    assert_eq!(newest.n, 6);
    assert!(newest.by_keeper());
    assert_eq!(newest.kind, REFRESH);
    assert_eq!(newest.chat.as_deref(), Some("c8e1a2b3d4f50001"));
    assert_eq!(newest.turn, Some(4));
    assert_eq!(newest.changes(), [AemorphText::Memory]);
    assert_eq!(page.log[2].error.as_deref(), Some("shape"));
    assert_eq!(page.log[3].cost_usd, None);
    assert_eq!(page.text(AemorphText::Memory), page.memory);
    assert_eq!(page.bound(AemorphText::Instructions), Some(6000));
    assert!(!page.is_updating());
    // A lobby without the keeper: no spend, no log, no chat that moved.
    let before: Aemorph = serde_json::from_str(ONE).expect("the fixture reads");
    assert_eq!(
        (before.keeper_usd, before.log.len(), before.moved),
        (None, 0, None)
    );
}

#[test]
fn a_log_row_and_an_entry_read_leniently() {
    let row: AemorphLogRow = serde_json::from_str(
        r#"{"n": "6", "who": 3, "kind": null, "changed": ["memory", "colour", 7], "refused": "memory", "turn": 2.5}"#,
    )
    .expect("a row of other types reads");
    assert_eq!(row.n, 0);
    assert_eq!(row.who, "");
    assert!(row.changed.is_empty(), "a list with a number reads as none");
    assert!(row.refused.is_empty());
    assert_eq!(row.turn, None);
    let named: AemorphLogRow =
        serde_json::from_str(r#"{"changed": ["memory", "colour", "instructions"]}"#).unwrap();
    assert_eq!(
        named.changes(),
        [AemorphText::Instructions, AemorphText::Memory],
        "an unknown name is skipped"
    );
    let answer: serde_json::Value = serde_json::from_str(ENTRY).expect("the entry fixture");
    let entry: AemorphEntry = serde_json::from_value(answer["entry"].clone()).expect("an entry");
    assert_eq!(entry.row.n, 6);
    assert_eq!(entry.before.get(AemorphText::Instructions), None);
    assert!(entry.before.get(AemorphText::Memory).is_some());
    let odd: AemorphEntry =
        serde_json::from_str(r#"{"n": 2, "before": "x", "after": {"memory": 4}}"#).unwrap();
    assert_eq!(odd.row.n, 2);
    assert_eq!(odd.before, AemorphTexts::default());
    assert_eq!(odd.after.memory, None);
    assert_eq!(AemorphText::parse("memory"), Some(AemorphText::Memory));
    assert_eq!(AemorphText::parse("notes"), None);
}

const STEERED: &str = include_str!("../fixtures/aemorph-steer.json");

#[test]
fn a_row_and_an_entry_read_the_words_of_a_steer_and_each_other_row_has_none() {
    let answer: serde_json::Value = serde_json::from_str(STEERED).expect("the steer fixture");
    let page: Aemorph = serde_json::from_value(answer["page"].clone()).expect("a page");
    let steer = &page.log[0];
    assert!(steer.is_steer() && steer.by_keeper());
    assert_eq!(steer.kind, STEER);
    assert_eq!(
        steer.steer.as_deref(),
        Some("Answer with Socratic questions. Ask one question at a time and wait for my answer.")
    );
    assert_eq!(steer.changes(), [AemorphText::Instructions]);
    // Each other row has no `steer` key: it reads as none.
    assert!(
        page.log[1..]
            .iter()
            .all(|r| r.steer.is_none() && !r.is_steer())
    );
    let keeper: Aemorph = serde_json::from_str(KEEPER_PAGE).expect("the keeper fixture");
    assert!(keeper.log.iter().all(|r| r.steer.is_none()));
    // The entry whole carries the words with its row, and its two texts.
    let entry: AemorphEntry = serde_json::from_value(answer["entry"].clone()).expect("an entry");
    assert_eq!(entry.row.steer, steer.steer);
    assert!(entry.row.is_steer());
    assert!(
        entry
            .after
            .get(AemorphText::Instructions)
            .is_some_and(|i| i.ends_with("one at a time."))
    );
    // Leniently: words that are not a string read as none.
    for odd in [
        r#"{"kind": "steer", "steer": 4}"#,
        r#"{"kind": "steer", "steer": null}"#,
    ] {
        let row: AemorphLogRow = serde_json::from_str(odd).expect("a row reads");
        assert!(row.is_steer() && row.steer.is_none(), "{odd}");
    }
    let odd: AemorphEntry =
        serde_json::from_str(r#"{"n": 7, "kind": "steer", "steer": ["a"], "before": {}}"#)
            .expect("an entry reads");
    assert_eq!((odd.row.n, odd.row.steer), (7, None));
}
