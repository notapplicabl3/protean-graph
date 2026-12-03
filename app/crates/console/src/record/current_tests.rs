use super::*;
use crate::status::Facts;
use crate::test_support::fixture;
use serde_json::{Value, json};

fn thinking_with(change: impl FnOnce(&mut Value)) -> Snapshot {
    let mut object: Value = serde_json::from_str(&fixture("snapshot-thinking.json")).expect("json");
    change(&mut object);
    serde_json::from_value(object).expect("a snapshot")
}

fn thinking() -> Snapshot {
    thinking_with(|_| {})
}

fn status_at(s: &Snapshot, link: Link) -> Status {
    Status::of(&Facts::of_snapshot(Some(s), link))
}

fn status(s: &Snapshot) -> Status {
    status_at(s, Link::Attached)
}

fn live(s: &Snapshot, selection: Option<&str>) -> Destination {
    Destination::new(Some(s), &status(s), PageMode::Live, selection)
}

fn push(o: &mut Value, key: &str, item: Value) {
    o[key].as_array_mut().expect("a list").push(item);
}

fn question2() -> Value {
    json!({"id": "q2", "asker": "director", "text": "Which file name?", "reason": "question",
        "created": "2026-10-18T09:03:00+00:00", "status": "open"})
}

fn ask2() -> Value {
    json!({"id": "m5", "kind": "ask", "line": "Which file name?", "cost_usd": 0.1, "outcome": "asked", "question": "q2"})
}

fn ideas5() -> Value {
    json!({"id": "m5", "kind": "ideas", "line": "two names", "cost_usd": 0.2, "outcome": "proposed",
        "ideas": [{"id": "i1", "case": "hello.txt", "serves": "o2"}, {"id": "i2", "case": "greeting.txt", "serves": "o2"}]})
}

fn q(id: &str, move_id: Option<&str>) -> CurrentRequest {
    CurrentRequest::Question {
        id: id.into(),
        move_id: move_id.map(str::to_string),
    }
}

#[test]
fn an_open_question_is_the_current_request_with_its_ask_move() {
    let s = thinking();
    let flow = live(&s, None);
    assert_eq!(flow.requests, vec![q("q1", Some("m4"))]);
    assert_eq!(flow.selected, Some(q("q1", Some("m4"))));
    assert_eq!(
        (flow.label.as_str(), flow.needed, flow.ready),
        ("Go to question", 1, false)
    );
}

#[test]
fn the_requests_follow_the_status_precedence() {
    let s = thinking_with(|o| {
        o["paused"] = json!(true);
        push(o, "questions", question2());
        push(o, "moves", ideas5());
        o["awaiting_thought"] = json!(true);
        o["held"] = json!({"kind": "explore", "approved": false, "thoughts": 2, "move": "m2", "brief": "b"});
    });
    let flow = live(&s, None);
    let ids: Vec<String> = flow.requests.iter().map(CurrentRequest::id).collect();
    assert_eq!(
        ids,
        [
            "resume",
            "question:q1",
            "question:q2",
            "approval:2:m2",
            "pick:m5"
        ]
    );
    assert_eq!((flow.needed, flow.label.as_str()), (5, "Go to responses"));
    // A spending limit comes first, and an ended session lists nothing after it.
    let limit = thinking_with(|o| {
        o["questions"] = json!([]);
        o["terminal"] = json!("stopped");
        o["stop_reason"] = json!("max_usd");
    });
    let l = live(&limit, None);
    assert_eq!(
        l.requests,
        vec![CurrentRequest::Extend {
            reason: "max_usd".into()
        }]
    );
    assert_eq!(l.label, "Go to spending limit");
    assert_eq!(
        CurrentRequest::Extend {
            reason: String::new()
        }
        .short(),
        "Spending limit"
    );
}

#[test]
fn a_pick_and_an_approval_each_name_their_destination() {
    let pick = thinking_with(|o| {
        o["questions"] = json!([]);
        push(o, "moves", ideas5());
        o["awaiting_thought"] = json!(true);
    });
    let p = live(&pick, None);
    assert_eq!(
        p.requests,
        vec![CurrentRequest::Pick {
            move_id: "m5".into()
        }]
    );
    assert_eq!(p.label, "Go to choice");
    let held = thinking_with(|o| {
        o["questions"] = json!([]);
        o["held"] = json!({"kind": "plan", "approved": false, "thoughts": 3, "units": [{"id": "u-2", "intent": "x"}]});
    });
    let h = live(&held, None);
    assert_eq!(
        h.requests
            .iter()
            .map(CurrentRequest::id)
            .collect::<Vec<_>>(),
        ["approval:3:u-2"]
    );
    assert_eq!(h.label, "Go to approval");
}

#[test]
fn work_goes_to_current_work_and_a_record_lists_no_request() {
    let working = thinking_with(|o| {
        o["questions"] = json!([]);
        o["doing"] =
            json!({"call": "c9", "seat": "worker", "unit": "u-1", "attempt": 1, "tick": 4});
    });
    let w = live(&working, None);
    assert!(w.requests.is_empty() && !w.ready);
    assert_eq!(w.label, "Go to current work");
    let s = thinking();
    let record = Destination::new(Some(&s), &status_at(&s, Link::Idle), PageMode::Record, None);
    assert!(record.requests.is_empty(), "a record offered a request");
    assert_eq!(record.label, "Go to latest activity");
    let recovering = Destination::new(
        Some(&s),
        &status_at(&s, Link::Reconnecting(1)),
        PageMode::Recovering,
        Some("question:q1"),
    );
    assert_eq!(
        recovering.selected.map(|r| r.id()),
        Some("question:q1".to_string())
    );
    assert_eq!(recovering.label, "Go to last known request");
}

#[test]
fn a_selected_request_stays_until_it_closes_and_never_crosses_sessions() {
    let two = thinking_with(|o| {
        push(o, "questions", question2());
        push(o, "moves", ask2());
    });
    let mut store = RequestSelection::default();
    store.select("question:q2", &two.task);
    let first = live(&two, store.selected(&two.task));
    assert_eq!(first.selected, Some(q("q2", Some("m5"))));
    assert_eq!((first.label.as_str(), first.needed), ("Go to responses", 2));
    assert_eq!(
        live(&two, store.selected(&two.task)).selected,
        first.selected
    );
    assert_eq!(store.selected("task-other"), None);
    let one = thinking();
    let after = live(&one, store.selected(&one.task));
    assert_eq!(
        after.selected,
        Some(q("q1", Some("m4"))),
        "q2 closed: the first request is current"
    );
}

#[test]
fn ready_is_only_a_thought_wait_alone_on_a_live_page() {
    let rest = json!({"id": "m5", "kind": "rest", "line": "done for now", "cost_usd": 0.1, "outcome": "rested"});
    let s = thinking_with(|o| {
        o["questions"] = json!([]);
        push(o, "moves", rest.clone());
        o["awaiting_thought"] = json!(true);
    });
    let flow = live(&s, None);
    assert!(flow.ready && flow.requests == [CurrentRequest::Thought] && flow.needed == 0);
    assert_eq!(
        flow.ready_line,
        Some("No question or choice waits. Add a new thought to continue.")
    );
    assert_eq!(flow.label, "Go to latest result");
    let recovering = Destination::new(
        Some(&s),
        &status_at(&s, Link::Reconnecting(2)),
        PageMode::Recovering,
        None,
    );
    assert!(!recovering.ready && recovering.ready_line.is_none());
    let with_question = thinking_with(|o| {
        push(o, "moves", rest);
        o["awaiting_thought"] = json!(true);
    });
    assert!(
        !live(&with_question, None).ready,
        "ready while a question waits"
    );
    let between = thinking_with(|o| o["questions"] = json!([]));
    assert!(!live(&between, None).ready, "ready between calls");
}

#[test]
fn only_the_latest_ideas_move_while_a_thought_is_awaited_offers_pick() {
    let waiting = thinking_with(|o| {
        o["questions"] = json!([]);
        push(o, "moves", ideas5());
        o["awaiting_thought"] = json!(true);
    });
    let (m1, m5) = (&waiting.moves[0], &waiting.moves[4]);
    assert!(PickGate::offers_pick(m5, &waiting, true));
    assert!(
        !PickGate::offers_pick(m1, &waiting, true),
        "an older ideas move offered Pick"
    );
    assert!(
        !PickGate::offers_pick(m5, &waiting, false),
        "a record offered Pick"
    );
    assert!(!PickGate::flow_shows_ideas(m5, &waiting, true));
    assert!(PickGate::flow_shows_ideas(m1, &waiting, true));
    let busy = thinking_with(|o| push(o, "moves", ideas5()));
    assert!(!PickGate::offers_pick(&busy.moves[4], &busy, true));
    let picked = thinking_with(|o| {
        o["awaiting_thought"] = json!(true);
        let first = o["moves"][0].clone();
        o["moves"] = json!([first]);
    });
    assert!(
        !PickGate::offers_pick(&picked.moves[0], &picked, true),
        "a picked move offered Pick"
    );
}

#[test]
fn activity_words_name_the_unit_the_brief_and_the_reader_and_invent_nothing() {
    let words = |doing: Value, extra: Option<Value>| {
        let s = thinking_with(|o| {
            o["questions"] = json!([]);
            o["doing"] = doing;
            if let Some(m) = extra {
                push(o, "moves", m);
            }
        });
        ActivityWords::new(&status(&s), Some(&s))
    };
    let unit = words(json!({"seat": "worker", "unit": "u-1", "attempt": 1}), None);
    assert_eq!(unit.title, "Working on u-1");
    assert_eq!(
        unit.detail.as_deref(),
        Some("Adds a hello.txt that greets a newcomer.")
    );
    let unknown = words(json!({"seat": "worker", "unit": "u-9", "attempt": 1}), None);
    assert_eq!(unknown.detail.as_deref(), Some("Worker; attempt 1."));
    let explore = words(
        json!({"seat": "worker", "attempt": 1}),
        Some(
            json!({"id": "m5", "kind": "explore", "line": "Try i2", "outcome": "running",
            "brief": "Try i2: draft the README section.\nMore."}),
        ),
    );
    assert_eq!(explore.title, "Exploring m5");
    assert_eq!(
        explore.detail.as_deref(),
        Some("Try i2: draft the README section.")
    );
    let reader = words(json!({"seat": "reader", "unit": "u-1"}), None);
    assert_eq!(reader.title, "Checking");
    assert_eq!(
        reader.detail.as_deref(),
        Some("u-1 · Adds a hello.txt that greets a newcomer.")
    );
    let thinker = words(json!({"seat": "director"}), None);
    assert_eq!(
        (thinker.title.as_str(), thinker.detail.as_deref()),
        ("Thinking", Some("The thinker is choosing the next move."))
    );
}

#[test]
fn the_run_face_is_in_colour_only_for_a_live_attached_session() {
    let face = |change: &dyn Fn(&mut Value), attached: bool| {
        let s = thinking_with(|o| change(o));
        RunFace::of(Some(&s), attached)
    };
    let none = |_: &mut Value| {};
    assert_eq!(face(&none, true), RunFace::Running);
    assert_eq!(
        face(&|o| o["paused"] = json!(true), true),
        RunFace::Paused,
        "a paused session keeps its colours"
    );
    assert_eq!(face(&none, false), RunFace::Still, "a record is still");
    assert_eq!(face(&|o| o["live"] = json!(false), true), RunFace::Still);
    assert_eq!(
        face(&|o| o["terminal"] = json!("stopped"), true),
        RunFace::Still
    );
    assert_eq!(RunFace::of(None, true), RunFace::Still);
    assert!(RunFace::Running.coloured() && RunFace::Paused.coloured());
    assert!(!RunFace::Still.coloured());
    // The breath is the Swift app's: 2.4 seconds, down to 55% of the colour.
    assert_eq!((RunFace::BREATH_PERIOD, RunFace::BREATH_FLOOR), (2.4, 0.55));
}

#[test]
fn a_session_runs_through_the_gap_between_two_calls() {
    let call = json!({"call": "c9", "seat": "worker", "unit": "u-1", "attempt": 1, "tick": 4});
    let running = |change: &dyn Fn(&mut Value), link: Link, attached: bool| {
        let s = thinking_with(|o| {
            o["questions"] = json!([]);
            change(o);
        });
        WorkMotion::running(&status_at(&s, link), attached)
    };
    let named = |o: &mut Value| o["doing"] = call.clone();
    let between = |o: &mut Value| o["doing"] = Value::Null;
    assert!(running(&named, Link::Attached, true));
    assert!(
        running(&between, Link::Attached, true),
        "the gap between two calls read as a stop"
    );
    assert!(!running(&between, Link::Attached, false), "a record ran");
    assert!(!running(&between, Link::Reconnecting(1), true));
    assert!(!running(
        &|o| {
            o["doing"] = Value::Null;
            o["paused"] = json!(true);
        },
        Link::Attached,
        true
    ));
    assert!(!running(
        &|o| {
            o["doing"] = Value::Null;
            o["awaiting_thought"] = json!(true);
        },
        Link::Attached,
        true
    ));
    assert!(!running(
        &|o| {
            o["doing"] = Value::Null;
            o["questions"] = json!([question2()]);
        },
        Link::Attached,
        true
    ));
}

#[test]
fn work_moves_only_for_a_named_call_while_attached() {
    let call = json!({"call": "c9", "seat": "worker", "unit": "u-1", "attempt": 1, "tick": 4});
    let working = |change: &dyn Fn(&mut Value), link: Link, attached: bool| {
        let s = thinking_with(|o| {
            o["questions"] = json!([]);
            o["doing"] = call.clone();
            change(o);
        });
        WorkMotion::working(&status_at(&s, link), Some(&s), attached, false)
    };
    let none = |_: &mut Value| {};
    assert!(working(&none, Link::Attached, true));
    assert!(!working(&none, Link::Attached, false), "a record moved");
    assert!(
        !working(&none, Link::Reconnecting(1), true),
        "a reconnect moved"
    );
    assert!(
        !working(&|o| o["paused"] = json!(true), Link::Attached, true),
        "a pause moved"
    );
    assert!(!working(
        &|o| o["awaiting_thought"] = json!(true),
        Link::Attached,
        true
    ));
    assert!(!working(
        &|o| o["held"] = json!({"kind": "explore", "thoughts": 1, "move": "m2"}),
        Link::Attached,
        true
    ));
    assert!(!working(
        &|o| o["questions"] = json!([question2()]),
        Link::Attached,
        true
    ));
    assert!(!working(
        &|o| {
            o["terminal"] = json!("stopped");
            o["stop_reason"] = json!("closed");
        },
        Link::Attached,
        true
    ));
    assert!(
        !working(&|o| o["doing"] = Value::Null, Link::Attached, true),
        "between calls moved"
    );
    assert!(WorkMotion::animates(true, true, false, true));
    assert!(!WorkMotion::animates(true, false, false, true));
    assert!(!WorkMotion::animates(true, true, true, true));
    assert!(!WorkMotion::animates(true, true, false, false));
    assert!(!WorkMotion::animates(false, true, false, true));
}

#[test]
fn the_working_dot_blinks_from_full_and_never_vanishes() {
    assert_eq!(WorkMotion::dot_opacity(0.0), 1.0);
    for step in 0..=220 {
        let value = WorkMotion::dot_opacity(f64::from(step) / 100.0);
        assert!((WorkMotion::DOT_FLOOR - 1e-9..=1.0 + 1e-9).contains(&value));
    }
    assert!(
        (WorkMotion::dot_opacity(WorkMotion::DOT_PERIOD / 2.0) - WorkMotion::DOT_FLOOR).abs()
            < 1e-9
    );
}

#[test]
fn an_open_topic_jumps_to_the_newest_move_that_serves_it_by_its_whole_id() {
    let s = thinking_with(|o| push(o, "moves", ideas5()));
    let topics = s.thought.clone().expect("a record").open;
    assert_eq!(topic_target(&topics[0], &s).as_deref(), Some("m1"));
    assert_eq!(topic_target(&topics[1], &s).as_deref(), Some("m5"));
    assert_eq!(topic_target(&topics[1], &thinking()), None);
    let near = thinking_with(|o| {
        o["moves"] =
            json!([{"id": "m1", "kind": "ideas", "ideas": [{"id": "i1", "serves": "o10"}]}]);
    });
    assert_eq!(topic_target(&topics[0], &near), None, "o1 matched o10");
    let list = thinking_with(|o| {
        o["moves"] =
            json!([{"id": "m1", "kind": "ideas", "ideas": [{"id": "i1", "serves": "o2, o1"}]}]);
    });
    assert_eq!(topic_target(&topics[0], &list).as_deref(), Some("m1"));
}

#[test]
fn the_status_row_goes_to_the_order_while_nothing_else_leads() {
    let s: Snapshot =
        serde_json::from_str(&fixture("snapshot-order-intake.json")).expect("a snapshot");
    let mut between = s.clone();
    between.doing = None;
    let d = live(&between, None);
    assert_eq!(
        d.label, "Go to factory order",
        "the connector's name from the wire"
    );
    assert_eq!(d.needed, 0);
    let mut nameless = between.clone();
    if let Some(order) = nameless.order.as_mut() {
        order.connector.clear();
    }
    assert_eq!(live(&nameless, None).label, "Go to order");
    let mut bare = between.clone();
    bare.capabilities.retain(|c| c != "connectors");
    assert_eq!(
        live(&bare, None).label,
        "Go to latest activity",
        "no connectors capability"
    );
    // Work under way still leads.
    let thinking: Snapshot =
        serde_json::from_str(&fixture("snapshot-order-question.json")).expect("a snapshot");
    assert_eq!(live(&thinking, None).label, "Go to current work");
}

#[test]
fn a_reply_to_the_orders_question_is_never_the_move_that_asked_a_session_question() {
    // The order's questions and the session's are numbered apart: both can be `q1`.
    let s: Snapshot =
        serde_json::from_str(&fixture("snapshot-order-stopped.json")).expect("a snapshot");
    assert_eq!(s.moves[1].kind, "reply");
    assert_eq!(s.moves[1].question.as_deref(), Some("q1"));
    assert_eq!(
        CurrentRequest::all(&s),
        [q("q1", None)],
        "the runtime's order_stopped question names no move"
    );
}
