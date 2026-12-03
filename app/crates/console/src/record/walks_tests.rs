use super::*;
use serde_json::json;

fn event(line: Value) -> Event {
    serde_json::from_value(line).expect("an event")
}

fn numbered(lines: Vec<Value>) -> Vec<(u64, Event)> {
    lines
        .into_iter()
        .enumerate()
        .map(|(i, l)| (i as u64, event(l)))
        .collect()
}

fn snapshot(moves: Value, units: Value, fired: Option<Value>) -> Snapshot {
    let mut object = json!({"task": "t", "tick": 5, "moves": moves, "units": units});
    if let Some(fired) = fired {
        object["fired"] = fired;
    }
    serde_json::from_value(object).expect("a snapshot")
}

const WALKED_WORKER: [&str; 12] = [
    "repair", "block", "budget", "release", "pick", "hold", "worker", "grader", "gate", "ref",
    "block", "save",
];

#[test]
fn two_walks_at_one_recorded_tick_are_two_bands_and_the_cut_one_is_named() {
    let events = numbered(vec![
        json!({"event": "start"}),
        json!({"event": "launch", "call": "c4", "seat": "director", "tick": 4, "walk": "w4a"}),
        json!({"event": "call", "id": "c4", "seat": "director", "tick": 4, "walk": "w4a", "charge_usd": 0.4}),
        json!({"event": "ideas", "move": "m3"}),
        json!({"event": "call", "id": "c5", "seat": "director", "tick": 4, "walk": "w4b", "charge_usd": 0.3}),
        json!({"event": "rest", "move": "m4"}),
        json!({"event": "fired", "tick": 4, "walk": "w4b", "fire": [{"node": "rest", "move": "m4"}],
            "walked": ["repair", "director", "rest", "memory", "block", "save"]}),
        json!({"event": "call", "id": "c6", "seat": "worker", "tick": 5, "walk": "w5"}),
    ]);
    let bands = TickBand::bands(&events, 60);
    assert_eq!(
        bands.iter().map(|b| b.key.clone()).collect::<Vec<_>>(),
        [
            BandKey::Walk("w4a".into()),
            BandKey::Walk("w4b".into()),
            BandKey::Walk("w5".into())
        ]
    );
    assert_eq!(
        bands.iter().map(TickBand::label).collect::<Vec<_>>(),
        ["T4·1", "T4·2", "T5"]
    );
    assert_eq!(bands[0].title(), "Walk 1 at recorded tick 4");
    assert_eq!(bands[2].title(), "Walk at recorded tick 5");
    assert!(bands[0].is_cut && !bands[1].is_cut && !bands[2].is_cut);
    assert_eq!(bands[0].note(), Some("Ended before its tick was counted"));
    // The start line before any tick joins the first band after it.
    assert_eq!(
        bands[0]
            .items
            .iter()
            .map(|i| i.event.event.as_str())
            .collect::<Vec<_>>(),
        ["start", "call", "ideas"]
    );
    assert_eq!(bands[0].items[1].node, GraphNode::Cortex);
    assert_eq!(bands[0].items[0].node, GraphNode::Runtime);
    assert!((bands[0].charged() - 0.4).abs() < 1e-9);
    assert_eq!(
        bands[1].fired.as_ref().map(Fired::set_text).as_deref(),
        Some("rest m4 → memory")
    );
    assert_eq!(
        TickBand::bands(&events, 1).len(),
        1,
        "windowed to the last band"
    );
}

#[test]
fn the_describer_lines_join_their_walk_and_make_no_band() {
    let events = numbered(vec![
        json!({"event": "launch", "call": "c5", "seat": "director", "tick": 4, "walk": "w4"}),
        json!({"event": "call", "id": "c5", "seat": "director", "tick": 4, "walk": "w4"}),
        json!({"event": "ideas", "move": "m3"}),
        json!({"event": "described", "tick": 4, "walk": "w4", "cost_usd": 0.12}),
        json!({"event": "fired", "tick": 4, "walk": "w4", "fire": [{"node": "console", "move": "m3"}], "walked": []}),
        json!({"event": "call", "id": "c6", "seat": "director", "tick": 5, "walk": "w5"}),
        json!({"event": "describe_failed", "tick": 5, "walk": "w5", "reason": "no_heads"}),
        json!({"event": "fired", "tick": 5, "walk": "w5", "fire": [], "walked": []}),
    ]);
    let bands = TickBand::bands(&events, 60);
    assert_eq!(
        bands.iter().map(|b| b.tick).collect::<Vec<_>>(),
        [Some(4), Some(5)]
    );
    assert!(
        bands
            .iter()
            .all(|b| b.fired.is_some() && !b.shares_tick && !b.is_cut && b.ordinal == 1)
    );
    assert_eq!(
        bands[0]
            .items
            .iter()
            .map(|i| i.event.event.as_str())
            .collect::<Vec<_>>(),
        ["call", "ideas", "described"]
    );
    assert_eq!(
        bands[0].items[2].node,
        GraphNode::Runtime,
        "a describer line lights nothing"
    );
    // Without walks: by tick, and a launch or a fired line keys and draws nothing.
    let older = numbered(vec![
        json!({"event": "call", "seat": "director", "tick": 1}),
        json!({"event": "launch", "call": "c2", "seat": "worker", "tick": 2}),
        json!({"event": "fired", "tick": 2, "fire": []}),
        json!({"event": "verdict", "unit": "u-1"}),
    ]);
    let bands = TickBand::bands(&older, 60);
    assert_eq!(
        bands.iter().map(TickBand::label).collect::<Vec<_>>(),
        ["T1"]
    );
    assert_eq!(bands[0].title(), "Tick 1");
    assert_eq!(bands[0].items.len(), 2);
}

#[test]
fn log_rows_make_bands_identified_by_their_offsets() {
    let rows: Vec<HistoryEntry> = [
        json!({"event": "call", "seat": "worker", "tick": 3, "walk": "w3"}),
        json!({"event": "verdict", "unit": "u-1", "tick": 3}),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, line)| HistoryEntry {
        offset: 100 * i as u64,
        bytes: 100,
        line: line.as_object().cloned(),
        ..HistoryEntry::default()
    })
    .chain([HistoryEntry {
        offset: 200,
        bytes: 9,
        raw: Some("not json".into()),
        ..HistoryEntry::default()
    }])
    .collect();
    let bands = TickBand::from_log(&rows, 60);
    assert_eq!(bands.len(), 1);
    assert_eq!(
        bands[0].items.iter().map(|i| i.id).collect::<Vec<_>>(),
        [0, 100]
    );
    assert_eq!(bands[0].items[1].node, GraphNode::Grader);
}

#[test]
fn a_fired_line_reads_its_set_and_a_launch_its_call() {
    let fired = Fired::of(&event(json!({"event": "fired", "tick": 4,
        "fire": [{"node": "worker", "move": "m3", "unit": "u-1"}], "walked": WALKED_WORKER})))
    .expect("a fired line");
    assert_eq!(
        fired.event_text(),
        "fired tick 4 · worker u-1 → grader → gate → ref"
    );
    let cut = Fired {
        tick: 6,
        fire: vec![Firing {
            node: "worker".into(),
            move_id: Some("m3".into()),
            unit: Some("u-2".into()),
        }],
        walked: ["repair", "hold", "worker", "grader"]
            .map(String::from)
            .to_vec(),
        walk: None,
        triggers: Vec::new(),
    };
    assert_eq!(cut.set_text(), "worker u-2 → grader");
    let empty =
        Fired::of(&event(json!({"event": "fired", "tick": 3, "fire": []}))).expect("a fired line");
    assert_eq!(empty.event_text(), "fired tick 3 · none");
    assert_eq!(
        Fired::of(&event(json!({"event": "fired", "tick": "4"}))),
        None
    );
    assert_eq!(
        Fired::of(&event(json!({"event": "fired", "tick": 1e300}))),
        None
    );
    let launch = Launch::of(&event(
        json!({"event": "launch", "call": "c5", "seat": "worker", "unit": "u-1",
        "attempt": 1, "tick": 4}),
    ))
    .expect("a launch");
    assert_eq!(launch.text(), "launch c5 · worker · u-1 · attempt 1");
    let thinker = Launch::of(&event(
        json!({"event": "launch", "call": "c6", "seat": "director",
        "unit": null, "attempt": 1e300, "tick": 5}),
    ))
    .expect("a launch");
    assert_eq!(
        (thinker.attempt, thinker.text().as_str()),
        (1, "launch c6 · director · attempt 1")
    );
}

#[test]
fn the_snapshot_line_names_the_set_or_the_queued_worker() {
    let worker = json!({"tick": 4, "fire": [{"node": "worker", "move": "m3", "unit": "u-1"}], "walked": WALKED_WORKER});
    assert_eq!(
        firing_line(&snapshot(json!([]), json!([]), Some(worker))).as_deref(),
        Some("tick 4 · fired: worker u-1 → grader → gate → ref")
    );
    assert_eq!(firing_line(&snapshot(json!([]), json!([]), None)), None);
    assert_eq!(
        firing_line(&snapshot(json!([]), json!([]), Some(Value::Null))),
        None
    );
    assert_eq!(
        firing_line(&snapshot(json!([]), json!([]), Some(json!({})))),
        None
    );
    let empty = json!({"tick": 3, "fire": [], "walked": []});
    let task = json!([{"id": "m3", "kind": "task", "outcome": "u-1 pending", "units": ["u-1"]}]);
    let pending = json!([{"id": "u-1", "status": "pending"}]);
    assert_eq!(
        firing_line(&snapshot(task.clone(), pending, Some(empty.clone()))).as_deref(),
        Some("tick 3 · queued: worker m3")
    );
    let passed = json!([{"id": "u-1", "status": "passed"}]);
    assert_eq!(
        firing_line(&snapshot(task, passed, Some(empty.clone()))).as_deref(),
        Some("tick 3 · fired: none")
    );
    let explore = json!([{"id": "m2", "kind": "explore", "outcome": "pending"}]);
    assert_eq!(
        firing_line(&snapshot(explore, json!([]), Some(empty))).as_deref(),
        Some("tick 3 · queued: worker m2")
    );
}
