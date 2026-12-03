//! The scenes of the beat and of an order to a connector, driven through `rune::Runtime`: what
//! each draws, the presses of a held order and of a stopped order, and the window of an older
//! brain.

use super::*;
use crate::scenes::tests::{click, keys, runtime};
use crate::state::Dialog;
use console::{Effect, Press};
use rune::Runtime;

fn has(rt: &Runtime<State>, key: &str) -> bool {
    keys(rt).iter().any(|k| k == key)
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key}"))
        .rect
}

fn words(rt: &Runtime<State>, key: &str) -> String {
    let e = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key}"));
    e.text.or(e.label).unwrap_or_default()
}

/// The presses that the session queued for the wire.
fn sent(rt: &Runtime<State>) -> Vec<Press> {
    rt.state
        .queued
        .iter()
        .filter_map(|e| match e {
            Effect::Send { press, .. } => Some(press.press().clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_held_order_lists_its_rows_its_limits_and_the_words_above_approve() {
    let mut rt = runtime(order_held);
    for key in [
        "held-row-0",
        "held-row-1",
        "held-row-2",
        "held-row-3",
        "held-row-4",
        "held-order-limits",
        "held-order-note",
    ] {
        assert!(has(&rt, key), "the held order shows {key}");
    }
    assert!(!has(&rt, "held-row-5"), "one line for each row of the wire");
    assert!(
        rect(&rt, "held-row-0")[1] < rect(&rt, "held-row-4")[1],
        "the connector's order"
    );
    assert_eq!(
        words(&rt, "held-order-note"),
        "No request reaches the factory connector before you approve. The auto mode does not \
         release an order."
    );
    assert!(
        rect(&rt, "held-order-note")[1] < rect(&rt, "press-approve")[1],
        "the words sit above Approve"
    );
    assert_eq!(words(&rt, "status-destination"), "Go to approval →");
    click(&mut rt, "press-approve");
    assert_eq!(
        rt.state.dialog,
        Dialog::Closed,
        "Approve has no confirmation"
    );
    assert_eq!(sent(&rt), [Press::Approve]);
}

#[test]
fn a_held_fix_order_shows_its_one_unit() {
    let rt = runtime(order_held_fix);
    assert!(has(&rt, "held-u-1") && has(&rt, "held-row-3"));
}

#[test]
fn the_order_in_flight_is_one_block_above_the_current_card() {
    let rt = runtime(order_flight);
    for key in [
        "order-block",
        "order-state",
        "order-facts",
        "order-spend",
        "order-question-0",
        "order-summary",
    ] {
        assert!(has(&rt, key), "the block shows {key}");
    }
    assert!(rect(&rt, "order-block")[1] < rect(&rt, "current")[1]);
    assert_eq!(
        words(&rt, "order-spend"),
        "$2.40 of $100 · 5 of 150 agents · 11 of 480 minutes"
    );
    assert_eq!(
        words(&rt, "order-facts"),
        "Step: work · Units: 2 done, 1 running, 1 waiting"
    );
    assert!(!has(&rt, "order-unreachable"));
    // Without the `connectors` capability nothing of an order shows.
    fn bare(s: &mut State) {
        order_flight(s);
        let mut snapshot = s.session.snapshot().cloned().unwrap_or_default();
        snapshot.capabilities.retain(|c| c != "connectors");
        attach(s, snapshot, &[]);
    }
    let rt = runtime(bare);
    assert!(!has(&rt, "order-block"));
    assert!(has(&rt, "current"));
}

#[test]
fn the_spend_details_say_that_the_connectors_orders_are_booked_and_not_counted() {
    // Finding 5: the total holds `ceilings.connectors_usd`, and a line says why.
    let mut rt = runtime(order_flight);
    click(&mut rt, "spend");
    assert_eq!(
        words(&rt, "spend-connectors"),
        "Connector orders $2.40 · booked, not counted"
    );
    assert!(
        rect(&rt, "spend-reader")[1] < rect(&rt, "spend-connectors")[1],
        "under the reader's line, in its form"
    );
    // No order yet, or a brain without the figure: no line.
    let mut rt = runtime(order_held);
    click(&mut rt, "spend");
    assert!(has(&rt, "spend-total") && !has(&rt, "spend-connectors"));
}

#[test]
fn the_shipped_order_opens_its_report_as_unverified() {
    let rt = runtime(order_shipped);
    assert!(has(&rt, "move-body-m1") && has(&rt, "move-unverified"));
    assert!(!has(&rt, "order-block"), "no order is in flight");
}

#[test]
fn the_reply_shows_its_unit_and_answer_and_the_events_say_both_in_words() {
    let rt = runtime(reply_move);
    assert!(has(&rt, "move-body-m2"));
    let lines: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| e.key.as_deref() == Some("event-line"))
        .filter_map(|e| e.text)
        .collect();
    assert!(
        lines.contains(&"u-1 asks the thinker: Which port should the server listen on?".into()),
        "{lines:?}"
    );
    assert!(
        lines.contains(
            &"The thinker replies to u-1: Use port 8080, the port the operator's proxy forwards to."
                .into()
        ),
        "{lines:?}"
    );
}

#[test]
fn a_units_question_shows_in_the_flow_and_in_the_plan() {
    let rt = runtime(unit_question);
    assert!(has(&rt, "unit-question-u-1"));
    assert!(!has(&rt, "unit-question-u-2"));
    assert!(has(&rt, "context-plan-0-question"));
}

#[test]
fn a_stopped_order_takes_yes_or_no_and_its_yes_confirms_first() {
    let mut rt = runtime(order_stopped);
    assert!(has(&rt, "order-block") && has(&rt, "answer-effect"));
    assert_eq!(words(&rt, "answer-q1-yes"), "Yes, extend the order");
    assert_eq!(words(&rt, "answer-q1-no"), "No, cancel the order");
    click(&mut rt, "answer-q1-yes");
    assert!(
        matches!(&rt.state.dialog, Dialog::Confirm(c) if c.confirm_label == "Answer yes"
            && c.title == "Extend the factory order?"),
        "the yes spends at the factory: it confirms first"
    );
    assert!(sent(&rt).is_empty(), "nothing goes before Confirm");
    click(&mut rt, "dialog-cancel");
    click(&mut rt, "answer-q1-no");
    assert_eq!(
        sent(&rt),
        [Press::Answer {
            id: "q1".into(),
            text: "no".into()
        }]
    );
}

#[test]
fn the_graph_of_a_brain_with_a_connector_draws_its_six_nodes_and_lights_the_connectors_node() {
    let rt = runtime(graph_connectors);
    for name in [
        "thinker",
        "worker",
        "connectors",
        "grader",
        "gate",
        "describer",
    ] {
        assert!(has(&rt, &format!("node-{name}")), "the graph shows {name}");
    }
    assert!(!has(&rt, "node-cortex") && !has(&rt, "node-budget"));
    assert!(has(&rt, "edge-worker") && has(&rt, "edge-connectors"));
    assert_eq!(
        words(&rt, "graph-caption"),
        "factory · ord-20261117-120000-dry1 · intake"
    );
}

#[test]
fn a_beat_band_names_its_phases_and_what_triage_found() {
    let rt = runtime(ticks_beat);
    assert!(has(&rt, "band-0-walk") && has(&rt, "band-2-walk"));
    assert_eq!(
        words(&rt, "band-2-walk"),
        "open · schedule · thinker · close"
    );
    assert_eq!(
        words(&rt, "band-2-triggers"),
        "Triggers: u-1 asked a question."
    );
    assert!(
        !has(&rt, "band-1-triggers"),
        "triage found nothing at tick 1"
    );
}

#[test]
fn a_stale_tip_question_with_no_context_shows_the_brains_text_whole_and_no_moved_branch() {
    // The brain at `d1a5fda` parks a session whose order in flight goes to a connector that is
    // not on, on a `stale_tip` question with no context keys (`connectors.stranded_text`).
    const TEXT: &str = "Order ord-20261117-120000-dry1 goes to the connector factory, which is not \
        on: the operator profile has no entry connectors.factory. The session does not wait for \
        the order. To continue the order, turn the connector on again (its folder and the profile \
        entry connectors.factory), then resume the session. Or close the session. A close cannot \
        cancel the order at the service, so the service can continue to work on the order.";
    fn stranded(s: &mut State) {
        live_on(s, ORDER_INTAKE, &[]);
        let mut snapshot = s.session.snapshot().cloned().unwrap_or_default();
        snapshot.questions.push(console::models::Question {
            id: "q1".into(),
            asker: "runtime".into(),
            reason: "stale_tip".into(),
            text: TEXT.into(),
            ..Default::default()
        });
        attach(s, snapshot, &[]);
    }
    let rt = runtime(stranded);
    let q = rt
        .state
        .session
        .snapshot()
        .and_then(|s| s.open_question("q1"))
        .expect("the open question");
    assert!(q.context.is_empty(), "no context keys");
    assert_eq!(words(&rt, "question-asker"), "Runtime · stale tip · q1");
    assert_eq!(words(&rt, "question-text"), TEXT, "the brain's text, whole");
    assert!(
        has(&rt, "answer-q1-input") && has(&rt, "answer-q1-send"),
        "a text answer, as for any question that is not yes or no"
    );
    assert!(!has(&rt, "answer-q1-yes") && !has(&rt, "answer-effect"));
    let said: Vec<String> = rt
        .elements()
        .into_iter()
        .flat_map(|e| [e.text, e.label])
        .flatten()
        .filter(|w| {
            let w = w.to_lowercase();
            w.contains("moved") || w.contains("task/") || w.contains("the tip")
        })
        .collect();
    assert!(said.is_empty(), "no word of a moved branch: {said:?}");
    let notice = console::record::notices::Notice::question(q, "t");
    assert_eq!(notice.body, format!("q1 (runtime): {TEXT}"));
}

/// C7: the brain of before the connectors (capability `factory`, the move kind `factory`, the
/// order's `step`, `counts` and `lanes`, the node `factory`), kept as one fixture.
const OLDER: &str = include_str!("../../console/fixtures/snapshot-older-brain.json");

#[test]
fn an_older_brain_draws_its_window_with_the_unknown_kinds_as_plain_text() {
    fn older(s: &mut State) {
        live_on(s, OLDER, &[]);
        open_moves(s, "g0", &["m1"]);
    }
    let rt = runtime(older);
    assert!(has(&rt, "move-m1") && has(&rt, "current"));
    let headlines: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| e.key.as_deref() == Some("move-headline"))
        .filter_map(|e| e.text)
        .collect();
    assert!(
        headlines.contains(
            &"ord-20261117-120000-dry1: work, 2 of 4 units done, 1 question open, $2.40".into()
        ),
        "the unknown move kind shows the brain's outcome as plain text: {headlines:?}"
    );
    assert!(
        !has(&rt, "move-body-m1"),
        "a kind that the app does not know opens no body"
    );
    assert!(
        !has(&rt, "order-block"),
        "no order block without the connectors capability"
    );
    fn older_graph(s: &mut State) {
        live_on(s, OLDER, &[]);
        s.show_graph(true);
    }
    let rt = runtime(older_graph);
    assert!(has(&rt, "node-thinker") && has(&rt, "node-worker"));
    assert!(!has(&rt, "node-factory") && !has(&rt, "node-connectors"));
}
