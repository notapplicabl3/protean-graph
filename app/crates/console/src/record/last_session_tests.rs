use super::*;
use crate::record::markdown::BlockKind;
use crate::test_support::fixture;
use serde_json::json;

/// 2026-11-08 12:00:00 UTC: the fixture's lines are all from earlier days.
const NOW: f64 = 1_794_139_200.0;

fn lines() -> Vec<Value> {
    let index: Value = serde_json::from_str(&fixture("record/lobby-memory.json")).expect("json");
    index["sessions"].as_array().expect("sessions").clone()
}

#[test]
fn no_lines_is_no_reading_and_the_newest_line_is_read() {
    assert_eq!(LastSession::new(&[], NOW), None);
    let all = lines();
    let reading = LastSession::new(&all, NOW).expect("a reading");
    assert_eq!(reading.line.session, "task-20261107T150000");
    let parked = LastSession::new(&all[..2], NOW).expect("a reading");
    assert_eq!(parked.line.session, "task-20261106T090000");
    assert_eq!(
        LastSession::title("protean-mac"),
        "Last session on protean-mac"
    );
}

#[test]
fn the_delivered_summary_is_read_as_markdown_and_else_the_standing_as_it_is() {
    let all = lines();
    let delivered = LastSession::new(&all, NOW).expect("a reading");
    assert!(delivered.text_is_delivered);
    assert!(
        delivered
            .text
            .starts_with("## Delivered\n\n- The lobby serves `/memory`.")
    );
    assert_eq!(
        delivered
            .blocks
            .iter()
            .map(|b| b.plain.as_str())
            .collect::<Vec<_>>(),
        [
            "Delivered",
            "The lobby serves /memory.",
            "Home shows the newest line.",
            "Open",
            "The live check."
        ]
    );
    assert_eq!(delivered.blocks[0].kind, BlockKind::Heading(2));
    assert_eq!(
        delivered.blocks[1].kind,
        BlockKind::ListItem {
            ordered: false,
            ordinal: 1,
            depth: 1
        }
    );

    let standing = LastSession::new(&all[..2], NOW).expect("a reading");
    assert!(!standing.text_is_delivered);
    assert_eq!(
        standing.text,
        "The page bound waits on the operator's answer."
    );
    assert_eq!(standing.blocks, vec![Block::paragraph(&standing.text)]);

    let blank = json!({"session": "s", "when": "", "event": "rest", "standing": "Rests here.", "delivered": "  \n"});
    let fallback = LastSession::new(&[blank], NOW).expect("a reading");
    assert!(!fallback.text_is_delivered && fallback.text == "Rests here.");
    let empty = json!({"session": "s", "event": "rest", "standing": " ", "delivered": null});
    let nothing = LastSession::new(&[empty], NOW).expect("a reading");
    assert!(nothing.blocks.is_empty() && !nothing.text_is_delivered);
    assert_eq!(nothing.meta, "Rested · --:--:--");
}

#[test]
fn each_event_and_hold_has_its_words() {
    let cases = [
        ("rest", None, "Rested"),
        ("close", None, "Closed"),
        ("park", Some("question"), "Parked on a question"),
        ("park", Some("stop"), "Parked, stopped by you"),
        ("park", Some("held"), "Parked, waiting for approval"),
        ("park", Some("thought"), "Parked, waiting for your thought"),
        ("park", Some("ceiling"), "Parked at the spending limit"),
        ("park", None, "Parked"),
        ("park", Some("later"), "Parked"),
        ("rest", Some("question"), "Rested"),
        ("pause", None, "Ended"),
    ];
    for (event, hold, words) in cases {
        assert_eq!(ending(event, hold), words, "{event} / {hold:?}");
        let line = json!({"session": "s", "when": "2026-11-08T10:00:00+00:00", "event": event,
            "hold": hold, "standing": "x"});
        let reading = LastSession::new(&[line], NOW).expect("a reading");
        assert_eq!(reading.meta, format!("{words} · 10:00:00"));
    }
}

#[test]
fn the_meta_line_has_the_spend_and_the_ticks_only_when_the_line_has_them() {
    let all = lines();
    let closed = LastSession::new(&all, NOW).expect("a reading");
    assert_eq!(closed.when.compact, "Nov 7 15:42:10");
    assert_eq!(closed.meta, "Closed · Nov 7 15:42:10 · $1.25 · 7 ticks");
    let parked = LastSession::new(&all[..2], NOW).expect("a reading");
    assert_eq!(
        parked.meta,
        "Parked on a question · Nov 6 09:01:00 · $0.50 · 3 ticks"
    );
    let older = LastSession::new(&all[..1], NOW).expect("a reading");
    assert_eq!(older.meta, "Rested · Oct 22 18:30:00");
    let one = json!({"session": "s", "when": "2026-11-08T11:00:00+00:00", "event": "park",
        "hold": "stop", "tick": 1, "cost_usd": 0});
    assert_eq!(
        LastSession::new(&[one], NOW).expect("a reading").meta,
        "Parked, stopped by you · 11:00:00 · $0.00 · 1 tick"
    );
    // Lenient: a value of the wrong type reads as absent.
    let odd = json!({"session": "s", "tick": "x", "cost_usd": "y", "hold": 1, "event": "park"});
    let reading = LastSession::new(&[odd], NOW).expect("a reading");
    assert_eq!(
        (reading.ending.as_str(), reading.meta.as_str()),
        ("Parked", "Parked · --:--:--")
    );
    assert_eq!(
        MemoryLine::from_value(&json!("not an object")),
        MemoryLine::default()
    );
}

#[test]
fn a_scratch_project_names_no_project_and_a_named_one_is_trimmed() {
    assert_eq!(project_name(""), None);
    assert_eq!(project_name("   "), None);
    assert_eq!(project_name("_root"), None);
    assert_eq!(project_name(" _root "), None);
    assert_eq!(project_name(" protean-mac "), Some("protean-mac"));
}
