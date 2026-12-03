use super::*;
use serde_json::json;

fn fields(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

#[test]
fn the_clock_is_the_wire_times_hours_minutes_and_seconds() {
    assert_eq!(clock(Some("2026-10-18T09:00:02+00:00")), "09:00:02");
    assert_eq!(clock(Some("bad")), "");
    assert_eq!(clock(None), "");
}

#[test]
fn a_row_says_the_most_telling_field_in_one_line() {
    let think = fields(json!({"ts": "t", "event": "think", "text": "first\nsecond", "index": 1}));
    assert_eq!(summary(&think), "first");
    let other = fields(json!({"ts": "t", "event": "x", "a": 1, "b": true, "c": [1]}));
    assert_eq!(summary(&other), "a 1 · b true");
    assert_eq!(summary(&Map::new()), "");
}

#[test]
fn a_worker_question_a_reply_and_an_order_event_read_in_words() {
    let asked = fields(json!({"unit": "u-1", "question": "Which port?\nsecond", "attempt": 1}));
    assert_eq!(
        line("worker_question", &asked),
        "u-1 asks the thinker: Which port?"
    );
    let reply = fields(json!({"move": "m2", "unit": "u-1", "answer": "Use 8080."}));
    assert_eq!(
        line("reply", &reply),
        "The thinker replies to u-1: Use 8080."
    );
    let order = fields(json!({"stage": "step", "order": "ord-1", "state": "work"}));
    assert_eq!(line("order", &order), "Order ord-1 is at the state work.");
    let other = fields(json!({"unit": "u-1", "verdict": "passed"}));
    assert_eq!(
        line("verdict", &other),
        summary(&other),
        "every other event keeps its summary"
    );
}
