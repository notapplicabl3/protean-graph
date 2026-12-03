use super::*;
use crate::test_support::fixture;

#[test]
fn the_thinking_fixture_decodes_every_part() {
    let snapshot: Snapshot =
        serde_json::from_str(&fixture("snapshot-thinking.json")).expect("a snapshot");
    assert_eq!(snapshot.task, "task-20261018T090000");
    assert_eq!(snapshot.mode(), Some(Mode::Auto));
    let record = snapshot.thought.as_ref().expect("the thought record");
    assert_eq!(record.open.len(), 2);
    assert_eq!(record.decided[0].think, 2);
    let ceilings = snapshot.ceilings.as_ref().expect("the ceilings");
    // `extra_ticks` is absent on this record: it reads as zero.
    assert_eq!(
        (
            ceilings.max_usd,
            ceilings.extra_ticks,
            ceilings.allowance_usd
        ),
        (25.0, 0, Some(25.8))
    );
    assert_eq!(ceilings.counted_usd, None);
    assert_eq!(snapshot.units[0].predicates[1].kind, "exit_code");
    assert_eq!(snapshot.moves.len(), 4);
    assert_eq!(
        snapshot.moves[0].ideas[2].case_line,
        "No greeting: the README already says what the workspace is."
    );
    assert_eq!(
        snapshot.moves[1].branch.as_deref(),
        Some("explore/task-20261018T090000/1")
    );
    assert_eq!(snapshot.questions[0].status, "open");
    assert_eq!(snapshot.thoughts.len(), 2);
    assert!(snapshot.held.is_none());
    assert!(snapshot.doing.is_none());
    assert_eq!(snapshot.log_bytes, 2048);
}

#[test]
fn the_held_fixture_names_what_approve_releases() {
    let snapshot: Snapshot =
        serde_json::from_str(&fixture("snapshot-held.json")).expect("a snapshot");
    let held = snapshot.held.as_ref().expect("something held");
    assert_eq!(held.label(), "plan (u-1, u-2)");
    assert_eq!(snapshot.mode(), Some(Mode::Hold));
    // No `project` on this older record.
    assert_eq!(snapshot.project, "");
    let retry = Held {
        kind: "retry".into(),
        unit: Some("u-1".into()),
        attempt: Some(2),
        ..Held::default()
    };
    assert_eq!(retry.label(), "retry of u-1 (attempt 2)");
    let explore = Held {
        kind: "explore".into(),
        move_id: Some("m2".into()),
        ..Held::default()
    };
    assert_eq!(explore.label(), "explore (m2)");
}

#[test]
fn a_field_that_is_null_or_of_another_type_reads_as_its_default() {
    let text = r#"{"task": "t", "tick": "seven", "paused": null, "held": 5, "units": {"x": 1},
                   "ceilings": {"max_usd": 10, "max_ticks": 30, "allowance_usd": "lots"},
                   "questions": [{"id": "q1", "reason": "cap_hit"}], "brand_new_field": {"a": 1},
                   "doing": {"call": "c2", "seat": "worker"}}"#;
    let snapshot: Snapshot = serde_json::from_str(text).expect("a lenient snapshot");
    assert_eq!((snapshot.tick, snapshot.paused), (0, false));
    assert!(snapshot.held.is_none());
    assert!(snapshot.units.is_empty());
    let ceilings = snapshot.ceilings.as_ref().expect("the ceilings");
    assert_eq!((ceilings.max_usd, ceilings.allowance_usd), (10.0, None));
    assert_eq!(ceilings.dollar_ceiling(), 10.0);
    // A question without a status is open; a call without an attempt is the first.
    assert!(snapshot.open_question("q1").is_some());
    assert_eq!(snapshot.doing.as_ref().map(|d| d.attempt), Some(1));
    // An absent mode is `auto`; an unknown one is no mode.
    assert_eq!(snapshot.mode(), Some(Mode::Auto));
    let odd: Snapshot = serde_json::from_str(r#"{"mode": "turbo"}"#).expect("a snapshot");
    assert_eq!(odd.mode(), None);
}

#[test]
fn an_event_keeps_every_field_beside_ts_and_event() {
    let event: Event =
        serde_json::from_str(r#"{"ts": "2026-10-18T09:00:00+00:00", "event": "pause", "actor": "console", "live": true}"#)
            .expect("an event");
    assert_eq!(event.event, "pause");
    assert_eq!(event.ts.as_deref(), Some("2026-10-18T09:00:00+00:00"));
    assert_eq!(event.field("actor"), Some(&Value::from("console")));
    assert!(event.field("event").is_none());
}

#[test]
fn the_lobby_index_fixture_decodes() {
    let index: SessionIndex =
        serde_json::from_str(&fixture("lobby-sessions.json")).expect("an index");
    assert_eq!(index.current.as_deref(), Some("task-20261023T020000"));
    assert_eq!(index.sessions.len(), 3);
    assert_eq!(index.live_task(), Some("task-20261023T020000"));
    let parked = &index.sessions[1];
    assert_eq!(
        (
            parked.terminal.as_deref(),
            parked.pid,
            parked.held.as_deref()
        ),
        (Some("interrupted"), None, None)
    );
    assert_eq!(
        index.sessions[0].held.as_deref(),
        Some("task t-2 (2 units)")
    );
    assert!(index.capabilities.is_empty());
}

#[test]
fn closed_means_closed_abandoned_or_done() {
    let snapshot = |terminal: Option<&str>, reason: Option<&str>| Snapshot {
        terminal: terminal.map(str::to_string),
        stop_reason: reason.map(str::to_string),
        ..Snapshot::default()
    };
    assert!(snapshot(Some("stopped"), Some("closed")).is_closed());
    assert!(snapshot(Some("stopped"), Some("abandoned")).is_closed());
    assert!(snapshot(Some("done"), None).is_closed());
    assert!(!snapshot(Some("stopped"), Some("max_usd: 25.0")).is_closed());
    assert!(!snapshot(Some("interrupted"), Some("signal")).is_closed());
}

#[test]
fn accepted_and_landed_read_leniently() {
    let snapshot: Snapshot = serde_json::from_value(serde_json::json!({
        "task": "t",
        "accepted": "abc1234",
        "landed": {"branch": "protean/t", "tip": "abc1234", "repo": "/r", "when": 5}
    }))
    .expect("a snapshot");
    assert_eq!(snapshot.accepted_tip(), Some("abc1234"));
    let landed = snapshot.landed.expect("a landing");
    assert_eq!((landed.tip.as_str(), landed.when.as_str()), ("abc1234", ""));
    for (accepted, landed) in [
        (serde_json::json!(null), serde_json::json!(null)),
        (serde_json::json!(""), serde_json::json!("protean/t")),
        (serde_json::json!(7), serde_json::json!([1])),
    ] {
        let snapshot: Snapshot = serde_json::from_value(
            serde_json::json!({"task": "t", "accepted": accepted, "landed": landed}),
        )
        .expect("a snapshot");
        assert_eq!(snapshot.accepted_tip(), None);
        assert_eq!(snapshot.landed, None);
    }
    // An older brain names neither.
    let old: Snapshot = serde_json::from_str(r#"{"task": "t"}"#).expect("a snapshot");
    assert_eq!((old.accepted, old.landed), (None, None));
}
