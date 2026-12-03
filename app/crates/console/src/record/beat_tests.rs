use super::*;
use crate::models::Event;
use crate::record::flow::{MoveBody, MoveHeader, MoveLine, has_body};
use crate::record::walks::{Firing, TickBand};
use crate::test_support::fixture;
use serde_json::json;

fn snapshot(name: &str) -> Snapshot {
    serde_json::from_str(&fixture(name)).expect("a snapshot fixture")
}

/// The captured log of the question scenario, numbered as the stream numbers its events.
fn beat_log() -> Vec<(u64, Event)> {
    fixture("stream-beat.ndjson")
        .lines()
        .enumerate()
        .map(|(i, line)| (i as u64, serde_json::from_str(line).expect("an event")))
        .collect()
}

fn fired(walked: &[&str], triggers: &[&str]) -> Fired {
    Fired {
        tick: 1,
        fire: vec![Firing {
            node: "connectors".into(),
            move_id: Some("m1".into()),
            unit: None,
        }],
        walked: walked.iter().map(|w| w.to_string()).collect(),
        walk: Some("w1".into()),
        triggers: triggers.iter().map(|t| t.to_string()).collect(),
    }
}

#[test]
fn a_units_open_question_is_one_line_that_waits_for_the_thinker() {
    let s = snapshot("snapshot-unit-question.json");
    assert_eq!(
        unit_question(&s.units[0]).as_deref(),
        Some(
            "Asks the thinker: Which port should the server listen on? It waits for the \
             thinker's reply."
        )
    );
    assert_eq!(unit_question(&s.units[1]), None);
    let replied = snapshot("snapshot-unit-reply.json");
    assert!(replied.units.iter().all(|u| unit_question(u).is_none()));
    let mut bare = s.units[0].clone();
    bare.question = Some("Which port".into());
    assert!(
        unit_question(&bare).is_some_and(|q| q.contains("Which port. It waits")),
        "a stop closes a question with none"
    );
    bare.question = Some("  ".into());
    assert_eq!(unit_question(&bare), None);
}

#[test]
fn a_reply_to_a_unit_shows_the_unit_and_the_answer_whole() {
    let s = snapshot("snapshot-unit-reply.json");
    let line = MoveLine::of(&s.moves[1], &s, true);
    assert_eq!(
        (line.glyph, line.headline.as_str(), line.cost.as_str()),
        ("↩", "reply to u-1", "$0.10")
    );
    assert!(line.has_body && has_body(&s.moves[1]));
    assert_eq!(MoveHeader::of(&s.moves[1]).kind, "Reply");
    let Some(MoveBody::Reply(body)) = line.body else {
        panic!("a reply body")
    };
    assert_eq!(body.to, ReplyTo::Unit("u-1".into()));
    assert_eq!(
        body.unit_line.as_deref(),
        Some("Write config.txt with the server's host, then port.txt with the port it listens on.")
    );
    assert_eq!(
        body.answer,
        "Use port 8080, the port the operator's proxy forwards to."
    );
    assert_eq!(body.why, None);
}

#[test]
fn a_reply_to_the_orders_question_shows_its_id_the_answer_and_the_reason() {
    let s = snapshot("snapshot-order-reply.json");
    let line = MoveLine::of(&s.moves[1], &s, true);
    assert_eq!(line.headline, "reply to q1");
    let Some(MoveBody::Reply(body)) = line.body else {
        panic!("a reply body")
    };
    assert_eq!(body.to, ReplyTo::Question("q1".into()));
    assert_eq!(body.unit_line, None);
    assert_eq!(body.answer, "No. Leave the tests folder out of the scan.");
    assert_eq!(
        body.why.as_deref(),
        Some("The thought asks about the notes of the project, not about its tests."),
        "the reason that the order's move keeps beside the same answer"
    );
    // The move's own reason wins when it has one.
    let mut own = s.moves[1].clone();
    own.carries.why = Some("Its own reason.".into());
    assert_eq!(
        ReplyBody::of(&own, &s).why.as_deref(),
        Some("Its own reason.")
    );
    let mut none = s.moves[1].clone();
    none.question = None;
    assert_eq!(ReplyBody::of(&none, &s).to, ReplyTo::Unknown);
    assert_eq!(
        reply_headline(&none),
        "reply q1: No. Leave the tests folder out of the scan."
    );
}

#[test]
fn each_trigger_reads_in_words() {
    for (line, words) in [
        ("question u-1", "u-1 asked a question"),
        ("failed u-2", "u-2 failed for good"),
        ("blocked u-3", "u-3 is blocked"),
        ("explore m2", "explore m2 ended"),
        ("thought 3", "thought 3 landed"),
        ("answer q1", "you answered q1"),
        ("order q1", "the order asked q1"),
        ("order m1", "the order of m1 ended"),
        ("brand_new x", "brand_new x"),
    ] {
        assert_eq!(trigger_words(line), words, "{line}");
    }
    assert_eq!(
        triggers_text(&["question u-1".into(), "thought 2".into()]).as_deref(),
        Some("Triggers: u-1 asked a question; thought 2 landed.")
    );
    assert_eq!(triggers_text(&[]), None);
}

#[test]
fn an_order_trigger_names_a_move_only_for_m_and_digits_and_every_other_id_is_a_question() {
    // Finding 3: only the brain's move ids have a fixed form; a question id is the service's.
    for (line, words) in [
        ("order m1", "the order of m1 ended"),
        ("order m12", "the order of m12 ended"),
        ("order a1", "the order asked a1"),
        ("order x-3", "the order asked x-3"),
        ("order main", "the order asked main"),
        ("order m", "the order asked m"),
        ("order m1a", "the order asked m1a"),
        ("order 7", "the order asked 7"),
    ] {
        assert_eq!(trigger_words(line), words, "{line}");
    }
}

/// A snapshot whose moves are `moves`, on the `connectors` brain of the reply fixture.
fn with_moves(moves: Value) -> Snapshot {
    let mut object: Value =
        serde_json::from_str(&fixture("snapshot-order-reply.json")).expect("json");
    object["moves"] = moves;
    serde_json::from_value(object).expect("a snapshot")
}

#[test]
fn a_reply_reads_its_reason_from_the_newest_order_before_it() {
    // Finding 6: question ids belong to each order, so a second order can ask `q1` again.
    let order = |id: &str, why: Value| {
        let answers = if why.is_null() {
            json!([])
        } else {
            json!([{"question": "q1", "text": "No.", "why": why}])
        };
        json!({"id": id, "kind": "connect", "line": "connect oneshot order: Is it done?",
            "outcome": "replied", "connector": "oneshot", "answers": answers})
    };
    let reply = |id: &str| {
        json!({"id": id, "kind": "reply", "line": "reply q1: No.", "outcome": "replied",
            "question": "q1", "answer": "No."})
    };
    let s = with_moves(json!([
        order("m1", json!("The reason of the first order.")),
        reply("m2"),
        order("m3", json!("The reason of the second order.")),
        reply("m4"),
        order("m5", Value::Null),
        reply("m6"),
    ]));
    let why = |n: usize| ReplyBody::of(&s.moves[n], &s).why;
    assert_eq!(why(1).as_deref(), Some("The reason of the first order."));
    assert_eq!(why(3).as_deref(), Some("The reason of the second order."));
    assert_eq!(
        why(5),
        None,
        "the newest order kept no reason: no reason of an earlier order"
    );
    // A cancel between the order and the reply is not an order: the order's reason stays.
    let cancel = json!({"id": "m2", "kind": "connect", "line": "connect oneshot cancel",
        "outcome": "queued", "connector": "oneshot"});
    let s = with_moves(json!([
        order("m1", json!("Its reason.")),
        cancel,
        reply("m3")
    ]));
    assert_eq!(
        ReplyBody::of(&s.moves[2], &s).why.as_deref(),
        Some("Its reason.")
    );
}

#[test]
fn a_walk_with_the_phase_names_draws_as_phases_with_the_steps_nodes_between_them() {
    let s = snapshot("snapshot-order-intake.json");
    let walk = BeatWalk::of(
        &fired(&["open", "schedule", "connectors", "close"], &[]),
        &s,
    )
    .expect("a beat walk");
    assert_eq!(
        walk.parts,
        [
            WalkPart::Phase("open".into()),
            WalkPart::Phase("schedule".into()),
            WalkPart::Nodes(vec!["connectors".into()]),
            WalkPart::Phase("close".into()),
        ]
    );
    assert_eq!(walk.text(), "open · schedule · connectors · close");
    assert_eq!(walk.triggers, None);
    let fix = BeatWalk::of(
        &fired(
            &["open", "schedule", "connectors", "grader", "gate", "close"],
            &["order q1"],
        ),
        &s,
    )
    .expect("a beat walk");
    assert_eq!(
        fix.text(),
        "open · schedule · connectors → grader → gate · close"
    );
    assert_eq!(
        fix.triggers.as_deref(),
        Some("Triggers: the order asked q1.")
    );
    // A beat that a step ends stops there.
    let held = BeatWalk::of(&fired(&["open", "schedule"], &[]), &s).expect("a beat walk");
    assert_eq!(held.text(), "open · schedule");
}

#[test]
fn the_captured_log_draws_each_band_with_its_phases_and_an_old_record_draws_as_before() {
    let s = snapshot("snapshot-unit-rest.json");
    let bands = TickBand::bands(&beat_log(), 60);
    let walks: Vec<String> = bands
        .iter()
        .filter_map(|b| b.fired.as_ref())
        .filter_map(|f| BeatWalk::of(f, &s))
        .map(|w| w.text())
        .collect();
    assert_eq!(
        walks,
        [
            "open · schedule · thinker · close",
            "open · schedule · worker · close",
            "open · schedule · thinker · close",
            "open · schedule · worker → grader → gate · close",
            "open · schedule · worker → grader → gate · close",
            "open · schedule · thinker · close",
        ],
        "the captured log runs to the rest's beat, tick 5"
    );
    let t2 = bands
        .iter()
        .find(|b| b.tick == Some(2))
        .and_then(|b| b.fired.as_ref())
        .expect("the band of tick 2");
    assert_eq!(t2.triggers, ["question u-1"]);
    assert_eq!(
        BeatWalk::of(t2, &s).and_then(|w| w.triggers).as_deref(),
        Some("Triggers: u-1 asked a question.")
    );
    // A record from an older brain names the old registry and lists no `beat`: no walk line.
    let old: Snapshot =
        serde_json::from_str(&fixture("snapshot-thinking.json")).expect("a snapshot");
    let old_fired = Fired {
        walked: ["repair", "director", "console", "block", "save"]
            .map(String::from)
            .to_vec(),
        ..fired(&[], &[])
    };
    assert_eq!(BeatWalk::of(&old_fired, &old), None);
}

#[test]
fn the_worker_question_and_the_reply_events_read_in_words() {
    let log = beat_log();
    let words = |name: &str| {
        log.iter()
            .find(|(_, e)| e.event == name)
            .and_then(|(_, e)| event_words(&e.event, &e.fields))
    };
    assert_eq!(
        words("worker_question").as_deref(),
        Some("u-1 asks the thinker: Which port should the server listen on?")
    );
    assert_eq!(
        words("reply").as_deref(),
        Some(
            "The thinker replies to u-1: Use port 8080, the port the operator's proxy forwards to."
        )
    );
    let order_reply = json!({"move": "m2", "unit": null, "question": "q1", "answer": "No.",
        "why": "The tests hold old notes on purpose."});
    assert_eq!(
        event_words("reply", order_reply.as_object().expect("fields")).as_deref(),
        Some("The thinker replies to q1: No. Why: The tests hold old notes on purpose.")
    );
    let order = json!({"stage": "shipped", "order": "ord-1"});
    assert_eq!(
        event_words("order", order.as_object().expect("fields")).as_deref(),
        Some("Order ord-1 shipped.")
    );
    assert_eq!(
        words("verdict"),
        None,
        "every other event keeps its summary"
    );
}
