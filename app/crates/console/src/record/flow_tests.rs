use super::*;
use crate::test_support::fixture;
use serde_json::{Value, json};

fn snapshot(name: &str) -> Snapshot {
    serde_json::from_str(&fixture(name)).expect("a snapshot fixture")
}

fn thinking_with(change: impl FnOnce(&mut Value)) -> Snapshot {
    let mut object: Value = serde_json::from_str(&fixture("snapshot-thinking.json")).expect("json");
    change(&mut object);
    serde_json::from_value(object).expect("a snapshot")
}

fn a_move(value: Value) -> Move {
    serde_json::from_value(value).expect("a move")
}

fn thought(text: &str) -> Thought {
    serde_json::from_value(
        json!({"text": text, "created": "2026-11-08T18:00:00+00:00", "actor": "console"}),
    )
    .expect("a thought")
}

/// Five moves: ideas, task, task, rest, ideas.
fn moves() -> Vec<Move> {
    vec![
        a_move(
            json!({"id": "m1", "kind": "ideas", "cost_usd": 0.10, "outcome": "proposed",
            "ideas": [{"id": "i1", "case": "a"}, {"id": "i2", "case": "b"}]}),
        ),
        a_move(
            json!({"id": "m2", "kind": "task", "cost_usd": 0.25, "outcome": "u-1 passed", "units": ["u-1"]}),
        ),
        a_move(
            json!({"id": "m3", "kind": "task", "cost_usd": 0.50, "outcome": "u-2 failed", "units": ["u-2"]}),
        ),
        a_move(json!({"id": "m4", "kind": "rest", "cost_usd": 0.05, "outcome": "rested"})),
        a_move(json!({"id": "m5", "kind": "ideas", "cost_usd": 0.20, "outcome": "proposed"})),
    ]
}

/// Log rows holding `lines` without a hole from `start`, each 100 bytes long.
fn log(lines: &[Value], start: u64) -> Vec<HistoryEntry> {
    lines
        .iter()
        .enumerate()
        .map(|(i, line)| HistoryEntry {
            offset: start + 100 * i as u64,
            bytes: 100,
            line: line.as_object().cloned(),
            ..HistoryEntry::default()
        })
        .collect()
}

fn ids(groups: &[MoveGroup]) -> Vec<Vec<&str>> {
    groups
        .iter()
        .map(|g| g.moves.iter().map(|m| m.id.as_str()).collect())
        .collect()
}

#[test]
fn two_thoughts_make_three_groups_with_their_headlines() {
    let placement = FlowPlacement {
        moves_before: [(1, 1), (2, 4)].into(),
        recorded: 5,
        ticks: [(1, 3)].into(),
    };
    let groups = move_groups(
        &[thought("go"), thought("again")],
        &moves(),
        Some(&placement),
    );
    assert_eq!(
        groups.iter().map(|g| g.id.as_str()).collect::<Vec<_>>(),
        ["g0", "g1", "g2"]
    );
    assert_eq!(
        ids(&groups),
        vec![vec!["m1"], vec!["m2", "m3", "m4"], vec!["m5"]]
    );
    assert_eq!(groups[0].headline(), "2 ideas");
    assert_eq!(groups[1].headline(), "rested");
    assert!((groups[1].cost_usd - 0.80).abs() < 1e-9);
    assert_eq!(groups[1].summary(), "Worked 3 ticks · 3 moves · $0.80");
    assert_eq!(
        groups[0].summary(),
        "1 move · $0.10",
        "without the log's ticks"
    );
}

#[test]
fn a_group_without_moves_is_left_out() {
    let placement = FlowPlacement {
        moves_before: [(1, 1), (2, 1)].into(),
        recorded: 5,
        ticks: Default::default(),
    };
    let groups = move_groups(
        &[thought("go"), thought("again")],
        &moves(),
        Some(&placement),
    );
    assert_eq!(
        groups.iter().map(|g| g.id.as_str()).collect::<Vec<_>>(),
        ["g0", "g2"]
    );
    assert!(move_groups(&[thought("go")], &[], Some(&placement)).is_empty());
}

#[test]
fn the_log_places_each_think_after_the_moves_recorded_before_it() {
    let rows = log(
        &[
            json!({"event": "start"}),
            json!({"event": "call", "tick": 0}),
            json!({"event": "ideas", "move": "m1"}),
            json!({"event": "thought", "move": "m1"}),
            json!({"event": "think", "index": 1, "text": "go"}),
            json!({"event": "call", "tick": 1}),
            json!({"event": "thought", "move": "m2"}),
            json!({"event": "call", "tick": 2}),
            json!({"event": "thought", "move": "m3"}),
            json!({"event": "fired", "tick": 2}),
            json!({"event": "think", "index": 2, "text": "again"}),
        ],
        0,
    );
    let placement = FlowPlacement::from_log(&rows, &moves()).expect("a log from byte 0");
    assert_eq!(placement.moves_before, [(1, 1), (2, 3)].into());
    assert_eq!(placement.recorded, 3);
    assert_eq!(placement.ticks, [(0, 1), (1, 2)].into());
    let groups = move_groups(
        &[thought("go"), thought("again")],
        &moves(),
        Some(&placement),
    );
    assert_eq!(
        ids(&groups),
        vec![vec!["m1"], vec!["m2", "m3"], vec!["m4", "m5"]]
    );
    assert_eq!(groups[1].ticks, Some(2));
}

#[test]
fn the_fixture_log_places_both_thoughts_after_the_ideas() {
    let s = snapshot("snapshot-thinking.json");
    let mut offset = 0u64;
    let mut rows = Vec::new();
    for line in fixture("stream-think.ndjson").lines() {
        let value: Value = serde_json::from_str(line).expect("a log line");
        let bytes = line.len() as u64 + 1;
        rows.push(HistoryEntry {
            offset,
            bytes,
            line: value.as_object().cloned(),
            ..HistoryEntry::default()
        });
        offset += bytes;
    }
    // The rows come in any order; the placement reads them by offset.
    rows.reverse();
    let placement = FlowPlacement::from_log(&rows, &s.moves).expect("a log from byte 0");
    assert_eq!(placement.moves_before, [(1, 1), (2, 1)].into());
    assert_eq!(placement.recorded, 2, "m2's rows came after the thoughts");
    let groups = move_groups(&s.thoughts, &s.moves, Some(&placement));
    assert_eq!(ids(&groups), vec![vec!["m1"], vec!["m2", "m3", "m4"]]);
    assert_eq!(groups[1].id, "g2");
    assert_eq!(groups[1].summary(), "3 moves · $1.40");
    assert_eq!(
        groups[1].headline(),
        "Should the greeting name the project?"
    );
}

#[test]
fn a_log_not_held_from_byte_0_places_nothing_and_the_moves_form_one_group() {
    let rows = log(&[json!({"event": "think", "index": 1})], 400);
    assert_eq!(FlowPlacement::from_log(&rows, &moves()), None);
    assert_eq!(FlowPlacement::from_log(&[], &moves()), None);
    let groups = move_groups(&[thought("go")], &moves(), None);
    assert_eq!(
        groups.iter().map(|g| g.id.as_str()).collect::<Vec<_>>(),
        ["g1"]
    );
    assert_eq!((groups[0].moves.len(), groups[0].ticks), (5, None));
    // A hole stops the reading: the think after it is not placed.
    let mut holed = log(
        &[
            json!({"event": "ideas", "move": "m1"}),
            json!({"event": "think", "index": 1}),
        ],
        0,
    );
    holed[1].offset = 150;
    let placement = FlowPlacement::from_log(&holed, &moves()).expect("byte 0 is held");
    assert!(placement.moves_before.is_empty() && placement.recorded == 1);
}

#[test]
fn the_newest_group_opens_only_while_the_session_runs_and_nothing_waits() {
    assert!(group_default_open(true, true, false));
    assert!(!group_default_open(true, true, true));
    assert!(!group_default_open(true, false, false));
    assert!(!group_default_open(false, true, false));
}

#[test]
fn each_move_line_has_a_glyph_a_headline_a_cost_and_a_body() {
    let all = moves();
    assert_eq!(headline(&all[1]), "u-1 passed");
    assert_eq!(group_headline(&all[1]), "Task · u-1 passed");
    assert_eq!(headline(&all[3]), "rested");
    let explore = a_move(
        json!({"id": "m6", "kind": "explore", "cost_usd": 0.3, "outcome": "landed",
        "line": "x", "brief": "Read the parser\nand say why"}),
    );
    assert_eq!(headline(&explore), "explore: Read the parser");
    assert_eq!(glyph(&explore, &[]), "◇");
    assert_eq!(glyph(&all[0], &[]), "∘");
    assert_eq!(glyph(&all[3], &[]), "·");
    assert!(!has_body(&all[3]) && has_body(&explore));

    let s = snapshot("snapshot-thinking.json");
    let task = MoveLine::of(&s.moves[2], &s, true);
    assert_eq!(
        (task.glyph, task.headline.as_str(), task.cost.as_str()),
        ("✓", "u-1 passed", "$0.70")
    );
    match task.body {
        Some(MoveBody::Task { units, dropped, .. }) => {
            assert_eq!(
                units.iter().map(|u| u.id.as_str()).collect::<Vec<_>>(),
                ["u-1"]
            );
            assert!(!dropped);
        }
        other => panic!("a task body: {other:?}"),
    }
    let explore = MoveLine::of(&s.moves[1], &s, true);
    assert_eq!(explore.unverified, Some(UNVERIFIED));
    let Some(MoveBody::Explore {
        outcome, report, ..
    }) = explore.body
    else {
        panic!("an explore body");
    };
    assert_eq!(outcome, "landed");
    assert!(report.is_some_and(|r| r.starts_with("Drafted the greeting")));
    let ask = MoveLine::of(&s.moves[3], &s, true);
    let Some(MoveBody::Ask { question, .. }) = ask.body else {
        panic!("an ask body");
    };
    assert_eq!(question.map(|q| q.id), Some("q1".to_string()));
    let rest = MoveLine::of(&all[3], &s, true);
    assert!(!rest.has_body && rest.body.is_none() && rest.unverified.is_none());
}

#[test]
fn a_current_choice_links_to_the_card_and_history_keeps_its_ideas() {
    let waiting = thinking_with(|o| {
        o["questions"] = json!([]);
        o["awaiting_thought"] = json!(true);
        o["moves"]
            .as_array_mut()
            .expect("moves")
            .push(json!({"id": "m5", "kind": "ideas",
            "line": "two names", "cost_usd": 0.2, "outcome": "proposed",
            "ideas": [{"id": "i1", "case": "hello.txt"}, {"id": "i2", "case": "greeting.txt"}]}));
    });
    let current = MoveLine::of(&waiting.moves[4], &waiting, true);
    assert_eq!(
        current.body,
        Some(MoveBody::Ideas {
            current: true,
            note: None,
            ideas: vec![],
            picks: vec![]
        })
    );
    let record = MoveLine::of(&waiting.moves[4], &waiting, false);
    let Some(MoveBody::Ideas {
        current,
        note,
        ideas,
        ..
    }) = record.body
    else {
        panic!("an ideas body");
    };
    assert!(!current && ideas.len() == 2);
    assert_eq!(note, Some(EARLIER_OPTIONS));
    let older = MoveLine::of(&waiting.moves[0], &waiting, true);
    let Some(MoveBody::Ideas { note, picks, .. }) = older.body else {
        panic!("an ideas body");
    };
    assert_eq!(note, None, "a picked move is not an earlier option");
    assert_eq!(picks.len(), 1);
}

#[test]
fn a_pick_shows_you_sent_only_on_an_exact_acknowledgement() {
    let s = snapshot("snapshot-thinking.json");
    let ideas = &s.moves[0];
    let found = picks(&s, ideas);
    assert_eq!(
        found.iter().map(|p| p.idea.id.as_str()).collect::<Vec<_>>(),
        ["i1"]
    );
    assert_eq!(
        found[0].line(),
        "You sent: “Go with m1/i1: A hello.txt at the root says hello in one line.”"
    );
    assert!(picks(&s, &s.moves[1]).is_empty());
    let near = thinking_with(|o| {
        o["thoughts"] = json!([
            {"text": "go with m1/i1: A hello.txt at the root says hello in one line."},
            {"text": "Go with m1/i1: A hello.txt at the root says hello in one line"},
            {"text": "Go with i1: A hello.txt at the root says hello in one line."},
            {"text": "Go with m1/i1:  A hello.txt at the root says hello in one line."}
        ]);
    });
    assert!(
        picks(&near, &near.moves[0]).is_empty(),
        "a near match counted"
    );
    let two = thinking_with(|o| {
        o["thoughts"] = json!([
            {"text": "Go with m1/i2: A greeting section closes the README."},
            {"text": "use tabs"},
            {"text": "Go with m1/i1: A hello.txt at the root says hello in one line."}
        ]);
    });
    let order: Vec<String> = picks(&two, &two.moves[0])
        .into_iter()
        .map(|p| p.idea.id)
        .collect();
    assert_eq!(order, ["i2", "i1"]);
    // A request id names the pick by its identity: another move's id never counts.
    let text = "Go with m1/i1: A hello.txt at the root says hello in one line.";
    let hex = "0123456789abcdef0123456789abcdef";
    let named = thinking_with(|o| {
        o["thoughts"] = json!([{"text": text, "request_id": format!("pick-{hex}-m1-i1")}]);
    });
    assert_eq!(picks(&named, &named.moves[0]).len(), 1);
    let other = thinking_with(|o| {
        o["thoughts"] = json!([{"text": text, "request_id": format!("pick-{hex}-m9-i1")}]);
    });
    assert!(picks(&other, &other.moves[0]).is_empty());
}

#[test]
fn every_explore_header_carries_unverified_and_kinds_read_in_sentence_case() {
    let s = snapshot("snapshot-thinking.json");
    let mut all = s.moves.clone();
    all.push(a_move(
        json!({"id": "m7", "kind": "rest", "cost_usd": 0.1, "outcome": "rested"}),
    ));
    all.push(a_move(
        json!({"id": "m8", "kind": "something new", "outcome": "?"}),
    ));
    let headers: Vec<MoveHeader> = all.iter().map(MoveHeader::of).collect();
    assert_eq!(
        headers.iter().map(|h| h.kind.as_str()).collect::<Vec<_>>(),
        ["Ideas", "Explore", "Task", "Ask", "Rest", "something new"]
    );
    assert!(
        headers
            .iter()
            .all(|h| (h.kind == "Explore") == h.unverified.is_some())
    );
    assert_eq!(headers[0].cost, "$0.20");
    assert_eq!(headers[2].outcome, "u-1 passed");
}

#[test]
fn a_held_proposal_names_its_target_and_its_identity() {
    let held = snapshot("snapshot-held.json").held.expect("a held plan");
    let plan = HeldProposal::of(&held);
    assert_eq!(plan.approve_label, "Approve plan · 2 units");
    assert_eq!(plan.releases, "plan (u-1, u-2)");
    assert_eq!(held_identity(&held), "0:u-1,u-2");
    let retry: Held = serde_json::from_value(
        json!({"kind": "retry", "thoughts": 1, "unit": "u-3", "attempt": 2}),
    )
    .expect("a retry");
    assert_eq!(
        HeldProposal::of(&retry).approve_label,
        "Approve retry of u-3 (attempt 2)"
    );
    assert_eq!(held_identity(&retry), "1:u-3");
    let explore: Held = serde_json::from_value(
        json!({"kind": "explore", "thoughts": 2, "move": "m2", "brief": "b"}),
    )
    .expect("an explore");
    assert_eq!(
        HeldProposal::of(&explore).body,
        HeldBody::Explore {
            move_id: "m2".into(),
            brief: "b".into()
        }
    );
    assert_eq!(held_identity(&explore), "2:m2");
}
