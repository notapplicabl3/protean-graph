use super::*;
use crate::status::{Facts, Link};
use crate::test_support::fixture;
use serde_json::{Value, json};

fn event(line: &str) -> Event {
    serde_json::from_str(line).expect("an event")
}

fn thinking_with(change: impl FnOnce(&mut Value)) -> Snapshot {
    let mut object: Value = serde_json::from_str(&fixture("snapshot-thinking.json")).expect("json");
    change(&mut object);
    serde_json::from_value(object).expect("a snapshot")
}

fn status(s: &Snapshot) -> Status {
    Status::of(&Facts::of_snapshot(Some(s), Link::Attached))
}

#[test]
fn each_event_kind_lights_its_node_and_the_walk_lights_nothing() {
    use GraphNode::*;
    let table: [(&str, Vec<GraphNode>); 38] = [
        (r#"{"event": "start"}"#, vec![Runtime]),
        (r#"{"event": "call", "seat": "director"}"#, vec![Cortex]),
        (r#"{"event": "call", "seat": "worker"}"#, vec![Worker]),
        (r#"{"event": "call", "seat": "reader"}"#, vec![Reader, Gate]),
        (r#"{"event": "director", "reply": "ideas"}"#, vec![Cortex]),
        (r#"{"event": "ideas", "move": "m1"}"#, vec![Cortex]),
        (r#"{"event": "explore", "stage": "launch"}"#, vec![Worker]),
        (r#"{"event": "rest", "move": "m3"}"#, vec![Cortex]),
        (r#"{"event": "thought", "move": "m1"}"#, vec![Cortex]),
        (r#"{"event": "no_progress"}"#, vec![Runtime]),
        (r#"{"event": "verdict", "unit": "u-1"}"#, vec![Grader]),
        (r#"{"event": "integrated", "unit": "u-1"}"#, vec![Grader]),
        (r#"{"event": "branch_admitted"}"#, vec![Gate, Reader]),
        (r#"{"event": "branch_refused"}"#, vec![Gate, Reader]),
        (r#"{"event": "branch_accepted"}"#, vec![Grader]),
        (r#"{"event": "weakening"}"#, vec![Gate, Reader]),
        (r#"{"event": "blocked"}"#, vec![Runtime]),
        (r#"{"event": "ceiling", "seat": "worker"}"#, vec![Budget]),
        (r#"{"event": "stopped", "reason": "ticks"}"#, vec![Budget]),
        (
            r#"{"event": "interrupted", "seat": "worker"}"#,
            vec![Worker],
        ),
        (r#"{"event": "interrupted"}"#, vec![Budget]),
        (
            r#"{"event": "question", "asker": "director"}"#,
            vec![Cortex],
        ),
        (
            r#"{"event": "question", "asker": "runtime"}"#,
            vec![Questions],
        ),
        (
            r#"{"event": "answer", "asker": "runtime"}"#,
            vec![Questions],
        ),
        (r#"{"event": "pause"}"#, vec![Runtime]),
        (r#"{"event": "close"}"#, vec![Runtime]),
        (r#"{"event": "think", "index": 1}"#, vec![Cortex]),
        (r#"{"event": "extend", "usd": 1.5}"#, vec![Budget]),
        (r#"{"event": "delivered", "id": "q1"}"#, vec![Cortex]),
        (
            r#"{"event": "runtime_answer", "id": "q2"}"#,
            vec![Questions],
        ),
        (r#"{"event": "parked"}"#, vec![Questions]),
        (r#"{"event": "held", "kind": "explore"}"#, vec![Runtime]),
        (r#"{"event": "memory"}"#, vec![Runtime]),
        (r#"{"event": "launch", "call": "c5"}"#, vec![]),
        (r#"{"event": "fired", "tick": 4}"#, vec![]),
        (r#"{"event": "described", "tick": 4}"#, vec![]),
        (r#"{"event": "call", "seat": "oracle"}"#, vec![]),
        (r#"{"event": "not_in_the_contract"}"#, vec![]),
    ];
    for (line, path) in table {
        let e = event(line);
        assert_eq!(GraphNode::lit_path(&e), path, "{line}");
        assert_eq!(GraphNode::lit(&e), path.first().copied(), "{line}");
    }
    assert_eq!(GraphNode::ALL.len(), 8);
    assert_eq!(
        GraphNode::ALL.iter().map(|n| n.name()).collect::<Vec<_>>(),
        [
            "cortex",
            "worker",
            "reader",
            "budget",
            "gate",
            "grader",
            "runtime",
            "questions"
        ]
    );
}

#[test]
fn a_transcript_line_lights_the_worker_and_a_snapshot_lights_none() {
    let transcript =
        StreamLine::decode(r#"{"event": "transcript", "seat": "worker", "line": "{}"}"#);
    assert_eq!(GraphNode::lit_by_line(&transcript), Some(GraphNode::Worker));
    let snapshot = StreamLine::decode(r#"{"snapshot": {"task": "t"}}"#);
    assert_eq!(GraphNode::lit_by_line(&snapshot), None);
    let verdict = StreamLine::decode(r#"{"event": "verdict", "unit": "u-1"}"#);
    assert_eq!(GraphNode::lit_by_line(&verdict), Some(GraphNode::Grader));
    assert_eq!(
        GraphNode::lit_by_line(&StreamLine::decode("not json")),
        None
    );
}

#[test]
fn each_node_reads_its_status_words_from_the_snapshot() {
    let s = thinking_with(|_| {});
    let st = status(&s);
    let of = |node| NodeStatus::of(node, Some(&s), &st);
    assert_eq!(
        (
            of(GraphNode::Cortex).glyph,
            of(GraphNode::Cortex).label.as_str()
        ),
        ("?", "asking")
    );
    assert_eq!(of(GraphNode::Grader).label, "passing");
    assert_eq!(of(GraphNode::Budget).label, "within ceilings");
    assert!(
        of(GraphNode::Gate).idle && of(GraphNode::Questions).idle && of(GraphNode::Worker).idle
    );
    let runtime = of(GraphNode::Runtime);
    assert_eq!(runtime.label, "Waiting for your answer");
    assert_eq!(
        (runtime.glyph, runtime.tint),
        ("?", NodeTint::Status(Tint::Warning))
    );
    assert_eq!(
        node_stats(GraphNode::Budget, Some(&s), &st),
        ["$1.60/$25.80", "ticks 4/100"]
    );
    assert_eq!(
        node_stats(GraphNode::Grader, Some(&s), &st),
        ["1/1 passed", "0 failed"]
    );
    assert_eq!(
        node_stats(GraphNode::Cortex, Some(&s), &st),
        ["1 unit", "2 thoughts"]
    );
    assert_eq!(
        NodeStatus::of(GraphNode::Cortex, None, &st),
        NodeStatus::idle()
    );
    assert_eq!(node_stats(GraphNode::Runtime, None, &st), ["–"]);

    let stopped = thinking_with(|o| {
        o["questions"] =
            json!([{"id": "q2", "asker": "runtime", "reason": "cap_hit", "status": "open"}]);
        o["terminal"] = json!("stopped");
        o["stop_reason"] = json!("max_usd");
        o["held"] = json!({"kind": "plan", "approved": false, "units": []});
        o["units"][0]["status"] = json!("failed");
    });
    let st = status(&stopped);
    let of = |node| NodeStatus::of(node, Some(&stopped), &st);
    assert_eq!(
        (
            of(GraphNode::Budget).glyph,
            of(GraphNode::Budget).label.as_str()
        ),
        ("■", "ceiling")
    );
    assert_eq!(of(GraphNode::Gate).label, "holding");
    assert_eq!(of(GraphNode::Grader).label, "a unit failed");
    assert_eq!(of(GraphNode::Questions).label, "1 open");
    assert!(
        of(GraphNode::Cortex).idle,
        "a runtime question is not the cortex's"
    );
    assert_eq!(of(GraphNode::Runtime).glyph, "◆");
}

fn beat_snapshot(name: &str) -> Snapshot {
    serde_json::from_str(&fixture(name)).expect("a snapshot fixture")
}

#[test]
fn the_registry_gives_six_nodes_with_the_connectors_node_and_an_older_snapshot_the_built_in_list() {
    let s = beat_snapshot("snapshot-order-intake.json");
    let shown = shown_nodes(Some(&s));
    assert_eq!(
        shown.iter().map(|n| n.name.as_str()).collect::<Vec<_>>(),
        [
            "thinker",
            "worker",
            "connectors",
            "grader",
            "gate",
            "describer"
        ]
    );
    assert_eq!(shown[0].node, GraphNode::Cortex, "the thinker is the hub");
    assert_eq!(
        shown
            .iter()
            .filter(|n| n.from_hub)
            .map(|n| n.node)
            .collect::<Vec<_>>(),
        [GraphNode::Worker, GraphNode::Connectors],
        "the thinker's move fires the worker and the connectors node"
    );
    // A brain with no connector on: five nodes, though its registry names six.
    let five = beat_snapshot("snapshot-unit-question.json");
    assert_eq!(
        shown_nodes(Some(&five))
            .iter()
            .map(|n| n.name.as_str())
            .collect::<Vec<_>>(),
        ["thinker", "worker", "grader", "gate", "describer"]
    );
    // An older brain names a node `factory`, which this app does not draw: five nodes too.
    let older = beat_snapshot("snapshot-older-brain.json");
    assert_eq!(
        shown_nodes(Some(&older))
            .iter()
            .map(|n| n.name.as_str())
            .collect::<Vec<_>>(),
        ["thinker", "worker", "grader", "gate", "describer"]
    );
    // No `graph`: the built-in list, with lines to the worker and the reader.
    let old = thinking_with(|_| {});
    let built_in = shown_nodes(Some(&old));
    assert_eq!(
        built_in.iter().map(|n| n.node).collect::<Vec<_>>(),
        GraphNode::ALL
    );
    assert_eq!(
        built_in.iter().map(|n| n.name.as_str()).collect::<Vec<_>>(),
        [
            "cortex",
            "worker",
            "reader",
            "budget",
            "gate",
            "grader",
            "runtime",
            "questions"
        ]
    );
    assert_eq!(shown_nodes(None).len(), 8);
}

#[test]
fn the_connectors_node_is_lit_while_an_order_is_open_and_its_beat_runs() {
    let intake = beat_snapshot("snapshot-order-intake.json");
    assert!(
        connectors_lit(&intake),
        "an open order whose beat walked the connectors node"
    );
    assert_eq!(
        order_caption(&intake).as_deref(),
        Some("factory · ord-20261117-120000-dry1 · intake"),
        "the order's connector, from the wire"
    );
    let answering = beat_snapshot("snapshot-order-question.json");
    assert!(
        !connectors_lit(&answering),
        "the thinker's beat: the connectors node is not walked"
    );
    assert!(
        !connectors_lit(&beat_snapshot("snapshot-order-shipped.json")),
        "no open order"
    );
    let mut bare = intake.clone();
    bare.capabilities.retain(|c| c != "connectors");
    assert!(!connectors_lit(&bare), "no connectors capability");
    // An event lights the first node of its path that the graph shows.
    let shown = shown_nodes(Some(&intake));
    let reader = event(r#"{"event": "call", "seat": "reader"}"#);
    assert_eq!(
        GraphNode::lit_among(&reader, &shown),
        Some(GraphNode::Gate),
        "the reader is the gate's seat"
    );
    let ceiling = event(r#"{"event": "ceiling", "seat": "worker"}"#);
    assert_eq!(GraphNode::lit_among(&ceiling, &shown), None);
    let order = event(r#"{"event": "order", "stage": "step"}"#);
    assert_eq!(
        GraphNode::lit_among(&order, &shown),
        Some(GraphNode::Connectors)
    );
    let asked = event(r#"{"event": "worker_question", "unit": "u-1"}"#);
    assert_eq!(GraphNode::lit(&asked), Some(GraphNode::Worker));
    let reply = event(r#"{"event": "reply", "unit": "u-1"}"#);
    assert_eq!(GraphNode::lit(&reply), Some(GraphNode::Cortex));
    assert_eq!(
        GraphNode::lit_among(&reader, &shown_nodes(Some(&thinking_with(|_| {})))),
        Some(GraphNode::Reader)
    );
}

#[test]
fn the_connectors_node_and_the_describer_read_their_status_and_stats() {
    let held = beat_snapshot("snapshot-order-held.json");
    let st = status(&held);
    let connectors = NodeStatus::of(GraphNode::Connectors, Some(&held), &st);
    assert_eq!(
        (connectors.glyph, connectors.label.as_str()),
        ("⏸", "order held")
    );
    let describer = NodeStatus::of(GraphNode::Describer, Some(&held), &st);
    assert_eq!(
        describer.label, "writing",
        "the describer's call is in flight"
    );
    let work = beat_snapshot("snapshot-order-question.json");
    let st = status(&work);
    assert_eq!(
        NodeStatus::of(GraphNode::Connectors, Some(&work), &st).label,
        "work"
    );
    assert_eq!(
        node_stats(GraphNode::Connectors, Some(&work), &st),
        [
            "$2.40 of $100 · 5 of 150 agents · 11 of 480 minutes",
            "1 question"
        ]
    );
    assert_eq!(
        node_stats(GraphNode::Describer, Some(&work), &st),
        ["$0.10/$5.00"]
    );
    let mut gone = work.clone();
    if let Some(order) = gone.order.as_mut() {
        order.reachable = Some(false);
    }
    assert_eq!(
        NodeStatus::of(GraphNode::Connectors, Some(&gone), &status(&gone)).label,
        "no answer"
    );
    let mut bare = work.clone();
    bare.capabilities.retain(|c| c != "connectors");
    assert!(NodeStatus::of(GraphNode::Connectors, Some(&bare), &status(&bare)).idle);
    assert_eq!(
        node_stats(GraphNode::Connectors, Some(&bare), &status(&bare)),
        ["no order"]
    );
}

#[test]
fn the_connectors_stat_shows_a_limit_alone_when_the_spend_has_no_figure_for_it() {
    // Finding 1, in the Graph: the order of the brain's second connector (its test tree only)
    // has the limit `max_words` and a spend with `cost_usd` alone.
    let mut s = beat_snapshot("snapshot-order-intake.json");
    let order = s.order.as_mut().expect("an order");
    order.connector = "oneshot".into();
    order.spend = [("cost_usd".to_string(), 0.05)].into_iter().collect();
    order.limits = [
        ("max_usd".to_string(), 1.5),
        ("max_words".to_string(), 400.0),
    ]
    .into_iter()
    .collect();
    assert_eq!(
        node_stats(GraphNode::Connectors, Some(&s), &status(&s)),
        ["$0.05 of $1.50 · limit 400 words", "0 questions"]
    );
}
