use super::*;
use crate::models::Snapshot;
use crate::test_support::fixture;
use serde_json::json;

fn snapshot(name: &str) -> Snapshot {
    serde_json::from_str(&fixture(name)).expect("a snapshot fixture")
}

fn figures(pairs: &[(&str, f64)]) -> Figures {
    pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect()
}

#[test]
fn the_held_order_reads_its_connector_rows_and_limits() {
    let s = snapshot("snapshot-order-held.json");
    assert!(s.supports(CONNECTORS) && s.supports(BEAT));
    let held = s.held.as_ref().expect("a held order");
    assert_eq!(
        (held.kind.as_str(), held.move_id.as_deref()),
        ("order", Some("m1"))
    );
    assert_eq!(held.label(), "order (m1)");
    assert_eq!(held.order.connector, "factory");
    let rows = &held.order.rows;
    assert_eq!(
        rows.iter().map(|r| r.label.as_str()).collect::<Vec<_>>(),
        ["Goal", "Done test", "Returns", "Decide alone", "Notes"]
    );
    assert_eq!(rows[2].text, "report");
    assert!(rows[0].text.starts_with("Read every file"));
    assert_eq!(
        held.order.limits,
        figures(&[
            ("max_usd", 100.0),
            ("max_agents", 150.0),
            ("max_minutes", 480.0)
        ])
    );
    assert!(held.units.is_empty(), "a report order has no unit");
    // The move says its connector; nothing else of the order is on it yet. The row `Returns`
    // above is the connector's own word: the move carries no key of one connector.
    let m = &s.moves[0];
    assert_eq!((m.kind.as_str(), m.outcome.as_str()), ("connect", "held"));
    assert_eq!(m.carries.connector.as_deref(), Some("factory"));
    let raw: serde_json::Value =
        serde_json::from_str(&fixture("snapshot-order-held.json")).expect("a snapshot fixture");
    assert_eq!(raw["moves"][0].get("returns"), None);
    assert_eq!(
        (m.carries.order.as_deref(), m.carries.unit.as_deref()),
        (None, None)
    );
    assert!(s.order.is_none(), "no order is in flight while it is held");
}

#[test]
fn the_held_fix_order_carries_its_one_unit() {
    let s = snapshot("snapshot-fix-held.json");
    let held = s.held.as_ref().expect("a held order");
    assert_eq!(held.order.rows[2].text, "fix");
    assert_eq!(held.units.len(), 1);
    assert_eq!(held.units[0].id, "u-1");
    assert_eq!(held.units[0].predicates[1].kind, "command");
    assert_eq!(s.moves[0].carries.unit.as_deref(), Some("u-1"));
}

#[test]
fn the_order_in_flight_reads_its_state_spend_limits_and_questions() {
    let intake = snapshot("snapshot-order-intake.json")
        .order
        .expect("an order in flight");
    assert_eq!(
        (intake.connector.as_str(), intake.move_id.as_str()),
        ("factory", "m1")
    );
    assert_eq!(intake.id.as_deref(), Some("ord-20261117-120000-dry1"));
    assert_eq!(intake.state, "intake");
    assert_eq!(
        intake.rows,
        [OrderRow {
            label: "Step".into(),
            text: "intake".into()
        }]
    );
    assert_eq!(intake.spend.get("cost_usd"), Some(&0.0));
    assert!(intake.questions.is_empty());
    assert!(!intake.unreachable());

    let work = snapshot("snapshot-order-question.json")
        .order
        .expect("an order in flight");
    assert_eq!(work.state, "work");
    assert_eq!(work.rows[1].label, "Units");
    assert_eq!(work.rows[1].text, "2 done, 1 running, 1 waiting");
    assert_eq!(
        work.spend,
        figures(&[("cost_usd", 2.4), ("agents", 5.0), ("minutes", 11.0)])
    );
    assert_eq!(work.limits.get("max_agents"), Some(&150.0));
    let q = &work.questions[0];
    assert_eq!(q.id, "q1");
    assert_eq!(q.question, "Does the scan cover the tests folder too?");
    assert_eq!(q.options, ["yes", "no"]);
    assert_eq!(
        (q.suggested.as_deref(), q.reversible, q.reply.as_deref()),
        (Some("no"), Some(true), None)
    );
    let replied = snapshot("snapshot-order-reply.json")
        .order
        .expect("an order in flight");
    assert_eq!(
        replied.questions[0].reply.as_deref(),
        Some("No. Leave the tests folder out of the scan.")
    );

    // Pending: approved, the submit not confirmed; no id, no row, no spend yet.
    let pending = snapshot("snapshot-fix-pending.json")
        .order
        .expect("an order in flight");
    assert_eq!(pending.state, "pending");
    assert_eq!(pending.id, None);
    assert!(pending.rows.is_empty() && pending.spend.is_empty());
    assert_eq!(pending.limits.get("max_usd"), Some(&100.0));
    assert!(snapshot("snapshot-fix-passed.json").order.is_none());
}

#[test]
fn the_reply_and_connect_moves_read_what_they_carry() {
    let s = snapshot("snapshot-order-reply.json");
    let order = &s.moves[0];
    assert_eq!(
        order.carries.answers,
        [OrderAnswer {
            question: "q1".into(),
            text: "No. Leave the tests folder out of the scan.".into(),
            why: Some(
                "The thought asks about the notes of the project, not about its tests.".into()
            ),
        }]
    );
    let reply = &s.moves[1];
    assert_eq!(reply.kind, "reply");
    assert_eq!(reply.question.as_deref(), Some("q1"));
    assert_eq!(
        reply.carries.answer.as_deref(),
        Some("No. Leave the tests folder out of the scan.")
    );
    assert_eq!(
        (reply.carries.unit.as_deref(), reply.carries.why.as_deref()),
        (None, None)
    );

    let shipped = snapshot("snapshot-order-shipped.json");
    let m = &shipped.moves[0];
    assert_eq!(m.branch.as_deref(), Some("order/task-20261122T194619/1"));
    assert!(
        m.unverified
            && m.report
                .as_deref()
                .is_some_and(|r| r.contains("One finding"))
    );
    assert_eq!(m.carries.order.as_deref(), Some("ord-20261117-120000-dry1"));

    let unit = snapshot("snapshot-unit-reply.json");
    let reply = &unit.moves[1];
    assert_eq!(reply.carries.unit.as_deref(), Some("u-1"));
    assert_eq!(
        reply.carries.answer.as_deref(),
        Some("Use port 8080, the port the operator's proxy forwards to.")
    );
    assert_eq!(reply.question, None);
}

#[test]
fn a_units_question_reads_until_the_reply_clears_it() {
    let asked = snapshot("snapshot-unit-question.json");
    assert_eq!(
        asked.units[0].question.as_deref(),
        Some("Which port should the server listen on?")
    );
    assert_eq!(asked.units[1].question, None);
    assert!(asked.supports(BEAT) && !asked.supports(CONNECTORS));
    let replied = snapshot("snapshot-unit-reply.json");
    assert_eq!(replied.units[0].question, None);
}

#[test]
fn the_registry_and_the_triggers_read_from_the_snapshot() {
    let s = snapshot("snapshot-order-held.json");
    let registry = Registry::of(&s.graph);
    assert_eq!(
        registry
            .nodes
            .iter()
            .map(|n| n.id.as_str())
            .collect::<Vec<_>>(),
        [
            "thinker",
            "worker",
            "connectors",
            "grader",
            "gate",
            "describer"
        ]
    );
    let connectors = &registry.nodes[2];
    assert_eq!(
        (
            connectors.fired_by.as_str(),
            connectors.queued,
            connectors.brings.len()
        ),
        ("thinker", true, 2)
    );
    assert!(registry.nodes[5].always);
    assert_eq!(registry.nodes[4].within, ["thinker"]);
    assert_eq!(
        registry
            .beat
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        PHASES
    );
    assert_eq!(registry.beat[1].steps, ["triage", "pick", "hold"]);
    assert!(
        registry.beat[2].steps.is_empty(),
        "step runs the fired nodes"
    );

    let fired = snapshot("snapshot-order-question.json").fired;
    let fields = fired.as_object().expect("a firing set");
    assert_eq!(Trigger::list(fields), ["order q1"]);
    assert_eq!(
        Trigger::parse("order q1"),
        Trigger {
            kind: "order".into(),
            on: "q1".into()
        }
    );
    assert_eq!(Trigger::parse("thought").on, "");
}

#[test]
fn an_older_snapshot_with_none_of_the_keys_reads_their_defaults() {
    for name in [
        "snapshot-thinking.json",
        "snapshot-held.json",
        "snapshot-questions.json",
    ] {
        let s = snapshot(name);
        assert!(s.order.is_none(), "{name}");
        assert!(!s.supports(CONNECTORS) && !s.supports(BEAT), "{name}");
        assert!(s.units.iter().all(|u| u.question.is_none()), "{name}");
        assert!(
            s.moves.iter().all(|m| m.carries == MoveCarries::default()),
            "{name}"
        );
        assert!(
            s.held
                .as_ref()
                .is_none_or(|h| h.order == HeldOrder::default()),
            "{name}"
        );
        assert_eq!(Registry::of(&s.graph), Registry::default(), "{name}");
        let fired = s.fired.as_object().cloned().unwrap_or_default();
        assert!(Trigger::list(&fired).is_empty(), "{name}");
    }
}

#[test]
fn every_new_read_is_lenient() {
    let s: Snapshot = serde_json::from_value(json!({
        "order": [1, 2],
        "units": [{"id": "u-1", "question": 7}],
        "moves": [{"id": "m1", "kind": "reply", "unit": 3, "answer": null, "answers": "x",
                   "brand_new": true}],
        "held": {"kind": "order", "connector": 7, "rows": "not a list", "limits": [1]},
        "graph": {"nodes": "x", "beat": [{"name": 1, "steps": "y"}]}
    }))
    .expect("a lenient snapshot");
    assert!(s.order.is_none(), "a list is no order");
    assert_eq!(s.units[0].question, None);
    assert_eq!(s.moves[0].carries, MoveCarries::default());
    let held = s.held.expect("a held order");
    assert_eq!(held.order, HeldOrder::default());
    let registry = Registry::of(&s.graph);
    assert!(registry.nodes.is_empty());
    assert_eq!(registry.beat, [BeatPhase::default()]);
    assert_eq!(Registry::of(&json!("not a graph")), Registry::default());
    let order: Order = serde_json::from_value(json!({"id": null, "spend": {"cost_usd": "a",
        "agents": 3}, "limits": "x", "rows": [{"label": 1, "text": "t"}], "reachable": false,
        "questions": [{"id": "q1", "options": "yes"}], "x": 1}))
    .expect("a lenient order");
    assert!(order.unreachable() && order.id.is_none());
    assert_eq!(
        order.spend,
        figures(&[("agents", 3.0)]),
        "a figure that is not a number is left out"
    );
    assert!(order.limits.is_empty());
    assert_eq!(
        order.rows,
        [OrderRow {
            label: String::new(),
            text: "t".into()
        }]
    );
    assert!(order.questions[0].options.is_empty());
    let unknown: Order = serde_json::from_value(json!({})).expect("an empty order");
    assert!(!unknown.unreachable(), "an absent reachable claims nothing");
}

#[test]
fn an_older_brain_with_the_factory_keys_reads_without_a_connector() {
    // C7: a snapshot of a brain from before the connectors (capability `factory`, the move kind
    // `factory`, the order's `step`, `counts` and `lanes`, the node `factory`) still reads.
    let s = snapshot("snapshot-older-brain.json");
    assert!(s.supports("factory") && !s.supports(CONNECTORS));
    let order = s.order.as_ref().expect("the old order reads leniently");
    assert_eq!((order.connector.as_str(), order.rows.len()), ("", 0));
    assert_eq!(order.state, "work");
    assert_eq!(order.spend.get("cost_usd"), Some(&2.4));
    assert_eq!(s.moves[0].kind, "factory");
    assert_eq!(s.moves[0].carries.connector, None);
    let ids: Vec<String> = Registry::of(&s.graph)
        .nodes
        .into_iter()
        .map(|n| n.id)
        .collect();
    assert!(ids.contains(&"factory".to_string()) && !ids.contains(&"connectors".to_string()));
}
