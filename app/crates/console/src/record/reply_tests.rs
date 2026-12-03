//! The thinker's reply under each group of moves, from the fixture `snapshot-replies.json` (two
//! groups placed by the log `stream-replies.ndjson`: an ideas move and an explore, then a task
//! and an ask), with the record's fields changed where a case needs it.

use super::*;
use crate::models::HistoryEntry;
use crate::record::flow::{FlowPlacement, move_groups};
use crate::test_support::fixture;
use serde_json::Value;

fn replies_with(change: impl FnOnce(&mut Value)) -> Snapshot {
    let mut object: Value =
        serde_json::from_str(&fixture("snapshot-replies.json")).expect("the fixture");
    change(&mut object);
    serde_json::from_value(object).expect("a snapshot")
}

fn replies() -> Snapshot {
    replies_with(|_| {})
}

/// The log's rows, without a hole from byte 0.
fn rows() -> Vec<HistoryEntry> {
    let mut offset = 0;
    fixture("stream-replies.ndjson")
        .lines()
        .map(|line| {
            let entry = HistoryEntry {
                offset,
                bytes: line.len() as u64 + 1,
                line: serde_json::from_str(line).ok(),
                raw: None,
                omitted: None,
            };
            offset += entry.bytes;
            entry
        })
        .collect()
}

/// The flow's groups of `snapshot`, placed by the log.
fn groups(snapshot: &Snapshot) -> Vec<MoveGroup> {
    let placement = FlowPlacement::from_log(&rows(), &snapshot.moves).expect("a placement");
    move_groups(&snapshot.thoughts, &snapshot.moves, Some(&placement))
}

/// The reply of each group on a page that does not run and waits on the operator (q1 is open).
fn shown(snapshot: &Snapshot, live: bool) -> Vec<Option<GroupReply>> {
    let groups = groups(snapshot);
    let last = groups.len() - 1;
    groups
        .iter()
        .enumerate()
        .map(|(i, g)| GroupReply::of(g, snapshot, i == last, false, true, live))
        .collect()
}

#[test]
fn each_group_has_one_reply_from_the_standing_of_its_last_move() {
    let snapshot = replies();
    let groups = groups(&snapshot);
    let ids: Vec<Vec<&str>> = groups
        .iter()
        .map(|g| g.moves.iter().map(|m| m.id.as_str()).collect())
        .collect();
    assert_eq!(
        ids,
        [vec!["m1", "m2"], vec!["m3", "m4"]],
        "the log places the thought"
    );
    let [first, second] = &shown(&snapshot, true)[..] else {
        panic!("two groups")
    };
    let first = first.as_ref().expect("the first group's reply");
    assert_eq!(first.group, "g0");
    assert_eq!(first.text, snapshot.moves[1].carries.standing.trim());
    assert!(first.text.contains("```sh") && first.text.contains("- only the README"));
    assert_eq!(first.pointer, None, "an explore points nowhere");
    let second = second.as_ref().expect("the second group's reply");
    assert_eq!(second.group, "g1");
    assert_eq!(
        second.text,
        "A task wrote `hello.txt` and the grader passed **u-1**. One choice is open: should the \
         greeting name the project?"
    );
    // Copy copies the markdown source.
    assert_eq!(second.copy_text(), second.text);
    assert_eq!(first.copy_text(), first.text);
}

#[test]
fn the_newest_group_takes_the_thoughts_standing_when_its_last_move_has_none() {
    let snapshot = replies_with(|s| s["moves"][3]["standing"] = Value::from(""));
    let reply = shown(&snapshot, true).pop().flatten().expect("a reply");
    assert_eq!(reply.text, snapshot.thought.as_ref().unwrap().standing);
    // With no words in either, the newest group has no reply.
    let silent = replies_with(|s| {
        s["moves"][3]["standing"] = Value::from("  ");
        s["thought"]["standing"] = Value::from("");
    });
    assert_eq!(shown(&silent, true).pop().flatten(), None);
}

#[test]
fn an_older_group_from_before_the_field_has_no_reply_and_a_running_group_has_none_yet() {
    // A record from before the field: no `standing` on any move.
    let old = replies_with(|s| {
        for m in s["moves"].as_array_mut().unwrap() {
            m.as_object_mut().unwrap().remove("standing");
        }
    });
    let before = shown(&old, true);
    assert_eq!(before[0], None, "the older group draws as before");
    assert_eq!(
        before[1].as_ref().map(|r| r.text.as_str()),
        old.thought.as_ref().map(|t| t.standing.as_str()),
        "the newest group still takes the thought's standing"
    );
    // While the newest group's work runs (the rule that holds it open), it has no reply.
    let snapshot = replies();
    let groups = groups(&snapshot);
    assert_eq!(
        GroupReply::of(&groups[1], &snapshot, true, true, false, true),
        None
    );
    // The same run on a page that waits on the operator, or that runs no more, shows it.
    assert!(GroupReply::of(&groups[1], &snapshot, true, true, true, true).is_some());
    assert!(GroupReply::of(&groups[1], &snapshot, true, false, false, true).is_some());
    // An older group keeps its reply while the newest one runs.
    assert!(GroupReply::of(&groups[0], &snapshot, false, true, false, true).is_some());
}

#[test]
fn an_open_ask_points_to_the_current_card_and_a_current_ideas_move_to_the_choice() {
    let snapshot = replies();
    let reply = shown(&snapshot, true).pop().flatten().expect("a reply");
    assert_eq!(reply.pointer, Some(ReplyPointer::Answer));
    assert_eq!(
        reply.pointer.as_ref().map(ReplyPointer::words),
        Some("Open: answer it in the current card.")
    );
    // Once the question is answered, the reply ends with its words.
    let answered = replies_with(|s| {
        s["questions"][0]["status"] = Value::from("answered");
        s["questions"][0]["answer"] = Value::from("Yes, name it.");
    });
    assert_eq!(
        shown(&answered, true).pop().flatten().unwrap().pointer,
        None
    );
    // An ideas move that waits for a pick: the last move of the session, and a thought awaited.
    let choosing = replies_with(|s| {
        let moves = s["moves"].as_array_mut().unwrap();
        let ideas = moves[0].clone();
        moves.push(serde_json::json!({
            "id": "m5", "kind": "ideas", "line": "two ways to name the project",
            "cost_usd": 0.2, "outcome": "proposed", "standing": "Two ways to name it are open.",
            "ideas": ideas["ideas"].clone()
        }));
        s["awaiting_thought"] = Value::from(true);
        s["questions"][0]["status"] = Value::from("answered");
    });
    let reply = shown(&choosing, true).pop().flatten().expect("a reply");
    assert_eq!(
        reply.pointer,
        Some(ReplyPointer::Choice {
            move_id: "m5".into()
        })
    );
    assert_eq!(
        reply.pointer.as_ref().map(ReplyPointer::words),
        Some("Current choice · Go to choice")
    );
    // A page with no live controls takes no pick: no pointer.
    let record = shown(&choosing, false).pop().flatten().expect("a reply");
    assert_eq!(record.pointer, None);
}

#[test]
fn the_seeds_files_come_from_thought_files_and_a_record_from_before_has_none() {
    let snapshot = replies();
    assert_eq!(seed_files(&snapshot), ["f1"]);
    let old = replies_with(|s| {
        s["thought"].as_object_mut().unwrap().remove("files");
    });
    assert!(seed_files(&old).is_empty());
    // A value of another shape reads as none.
    let odd = replies_with(|s| s["thought"]["files"] = Value::from("f1"));
    assert!(seed_files(&odd).is_empty());
    // The chips are the rule of a thought's sent chips: joined with the session's list.
    let list: crate::models::FileIndex =
        serde_json::from_str(&fixture("files-list.json")).expect("the list");
    let chips = crate::record::files::sent_chips(seed_files(&snapshot), Some(&list));
    assert!(
        matches!(&chips[..], [crate::record::files::SentChip::Listed(f)] if f.name == "brief.pdf"),
        "{chips:?}"
    );
}

/// One move of `kind` whose `standing` is `standing`.
fn step(id: &str, kind: &str, standing: &str) -> Move {
    serde_json::from_value(serde_json::json!({
        "id": id, "kind": kind, "line": format!("the line of {id}"), "cost_usd": 0.1,
        "outcome": "", "standing": standing
    }))
    .expect("a move")
}

/// The earlier replies of one group of `moves`, on the fixture's page, the group not the newest.
fn earlier_of(moves: Vec<Move>) -> Vec<EarlierReply> {
    let group = MoveGroup::new(0, moves, None);
    GroupReply::of(&group, &replies(), false, false, true, true)
        .expect("a reply")
        .earlier
}

#[test]
fn earlier_replies_are_the_standings_before_the_last_move_oldest_first() {
    let earlier = earlier_of(vec![
        step("m1", "explore", "A"),
        // m2 left the standing as it was: one entry for the two, the later move's.
        step("m2", "task", " A "),
        step("m3", "task", "B"),
        // A move with no words adds no entry.
        step("m4", "rest", "  "),
        step("m5", "task", "C"),
        // The move before the last left the reply's standing: no entry, the reply shows it.
        step("m6", "task", "D"),
        step("m7", "ask", "D"),
    ]);
    let got: Vec<(&str, &str, &str)> = earlier
        .iter()
        .map(|e| (e.move_id.as_str(), e.headline.as_str(), e.text.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            ("m2", "the line of m2", "A"),
            ("m3", "the line of m3", "B"),
            ("m5", "the line of m5", "C"),
        ]
    );
    // The headline is the flow's (`flow::headline`): a task with no outcome gives its line, an
    // explore names its brief.
    let explore = earlier_of(vec![step("m1", "explore", "A"), step("m2", "task", "B")]);
    assert_eq!(explore[0].headline, "explore: the line of m1");
}

#[test]
fn a_group_of_one_move_has_no_earlier_reply() {
    assert!(earlier_of(vec![step("m1", "task", "A")]).is_empty());
    // Two moves that left one standing: none either.
    assert!(earlier_of(vec![step("m1", "task", "A"), step("m2", "task", "A")]).is_empty());
}

#[test]
fn each_group_of_the_fixture_has_the_standing_of_its_first_move_as_its_earlier_reply() {
    let snapshot = replies();
    let [first, second] = &shown(&snapshot, true)[..] else {
        panic!("two groups")
    };
    let first = &first.as_ref().expect("a reply").earlier;
    let second = &second.as_ref().expect("a reply").earlier;
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].move_id, "m1");
    assert_eq!(first[0].headline, "2 ideas");
    assert_eq!(
        first[0].text,
        "The workspace holds only a README. Three ways to greet a newcomer are open."
    );
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].move_id, "m3");
    assert_eq!(second[0].headline, "u-1 passed");
    // The newest group whose last move has no standing takes the thought's: the earlier replies
    // compare with that text.
    let fallback = replies_with(|s| {
        s["moves"][3]["standing"] = Value::from("");
        s["moves"][2]["standing"] = s["thought"]["standing"].clone();
    });
    let reply = shown(&fallback, true).pop().flatten().expect("a reply");
    assert!(reply.earlier.is_empty(), "{:?}", reply.earlier);
    assert_eq!(super::earlier_line(2), "Earlier replies (2)");
}

/// The fixture with q1 answered, and `then` moves after the ask.
fn answered(answer: &str, then: &[(&str, &str)]) -> Snapshot {
    replies_with(|s| {
        s["questions"][0]["status"] = Value::from("answered");
        s["questions"][0]["answer"] = Value::from(answer);
        s["moves"][3]["outcome"] = Value::from("answered");
        let moves = s["moves"].as_array_mut().unwrap();
        for (id, standing) in then {
            moves.push(serde_json::json!({
                "id": id, "kind": "task", "line": "u-2: Names the project in the greeting.",
                "cost_usd": 0.3, "outcome": "u-2 passed", "standing": standing
            }));
        }
    })
}

/// The flow's groups of `snapshot`, placed by the log, as `(id, the moves' ids)`.
fn parts(snapshot: &Snapshot) -> Vec<(String, Vec<String>)> {
    let placement = FlowPlacement::from_log(&rows(), &snapshot.moves).expect("a placement");
    flow_groups(snapshot, Some(&placement))
        .into_iter()
        .map(|g| (g.id, g.moves.into_iter().map(|m| m.id).collect()))
        .collect()
}

fn ids(list: &[(&str, &[&str])]) -> Vec<(String, Vec<String>)> {
    list.iter()
        .map(|(id, moves)| {
            (
                id.to_string(),
                moves.iter().map(|m| m.to_string()).collect(),
            )
        })
        .collect()
}

#[test]
fn an_answered_ask_ends_its_group_and_its_answer_comes_between_the_two_parts() {
    let snapshot = answered(
        "Yes: name the project.",
        &[
            ("m5", "A task names the project."),
            ("m6", "The greeting names it."),
        ],
    );
    assert_eq!(
        parts(&snapshot),
        ids(&[
            ("g0", &["m1", "m2"]),
            ("g1", &["m3", "m4"]),
            ("g1-m4", &["m5", "m6"]),
        ])
    );
    let placement = FlowPlacement::from_log(&rows(), &snapshot.moves).expect("a placement");
    let groups = flow_groups(&snapshot, Some(&placement));
    // The first part's reply is the ask move's standing: the thinker's question in its words,
    // with no pointer, because the question is answered.
    let reply = GroupReply::of(&groups[1], &snapshot, false, false, false, true).expect("a reply");
    assert_eq!(reply.group, "g1");
    assert_eq!(reply.text, snapshot.moves[3].carries.standing.trim());
    assert_eq!(reply.pointer, None);
    // The answer follows the first part, and only it.
    let answers: Vec<Option<Answer>> = groups.iter().map(|g| Answer::after(g, &snapshot)).collect();
    assert_eq!(
        answers,
        [
            None,
            Some(Answer {
                move_id: "m4".into(),
                question: "q1".into(),
                text: "Yes: name the project.".into(),
            }),
            None,
        ]
    );
    // The later part is the newest group: its reply is its last move's standing, and its earlier
    // reply is m5's.
    let newest = GroupReply::of(&groups[2], &snapshot, true, false, false, true).expect("a reply");
    assert_eq!(newest.group, "g1-m4");
    assert_eq!(newest.text, "The greeting names it.");
    assert_eq!(newest.earlier.len(), 1);
    // While the later part's work runs, it holds open with no reply; the first part keeps its.
    assert_eq!(
        GroupReply::of(&groups[2], &snapshot, true, true, false, true),
        None
    );
    assert!(GroupReply::of(&groups[1], &snapshot, false, true, false, true).is_some());
}

#[test]
fn a_part_of_a_cut_group_has_no_tick_count_and_a_whole_group_keeps_its_count() {
    let snapshot = answered("Yes: name the project.", &[("m5", "A task names it.")]);
    let placement = FlowPlacement::from_log(&rows(), &snapshot.moves).expect("a placement");
    let groups = flow_groups(&snapshot, Some(&placement));
    let summaries: Vec<String> = groups.iter().map(MoveGroup::summary).collect();
    assert_eq!(
        summaries,
        [
            "Worked 2 ticks · 2 moves · $0.80",
            "2 moves · $0.80",
            "1 move · $0.30"
        ]
    );
    // The same moves with the question open: one group after the thought, with the log's count.
    let open = replies_with(|s| {
        s["moves"].as_array_mut().unwrap().push(serde_json::json!({
            "id": "m5", "kind": "task", "cost_usd": 0.3, "standing": "A task names it."
        }));
    });
    let placement = FlowPlacement::from_log(&rows(), &open.moves).expect("a placement");
    let whole: Vec<String> = flow_groups(&open, Some(&placement))
        .iter()
        .map(MoveGroup::summary)
        .collect();
    assert_eq!(
        whole,
        [
            "Worked 2 ticks · 2 moves · $0.80",
            "Worked 2 ticks · 3 moves · $1.10"
        ]
    );
}

#[test]
fn an_answered_ask_that_is_the_last_move_gives_the_group_then_the_answer_and_no_empty_group() {
    let snapshot = answered("Yes: name the project.", &[]);
    assert_eq!(
        parts(&snapshot),
        ids(&[("g0", &["m1", "m2"]), ("g1", &["m3", "m4"])])
    );
    let placement = FlowPlacement::from_log(&rows(), &snapshot.moves).expect("a placement");
    let groups = flow_groups(&snapshot, Some(&placement));
    assert_eq!(
        Answer::after(&groups[1], &snapshot).map(|a| a.text),
        Some("Yes: name the project.".to_string())
    );
    // Nothing is cut, so the group keeps the log's tick count.
    assert_eq!(groups[1].ticks, Some(2));
    // The groups are the groups of `move_groups`, whole.
    assert_eq!(groups, self::groups(&snapshot));
}

#[test]
fn an_open_a_superseded_an_unnamed_and_an_empty_answer_cut_nothing() {
    let then = [("m5", "A task names it.")];
    let whole = ids(&[("g0", &["m1", "m2"]), ("g1", &["m3", "m4", "m5"])]);
    // An open question.
    let open = replies_with(|s| {
        s["moves"].as_array_mut().unwrap().push(serde_json::json!({
            "id": "m5", "kind": "task", "cost_usd": 0.3, "standing": "A task names it."
        }));
    });
    // A question that a thought superseded, with the words of an answer all the same.
    let superseded = {
        let mut s = answered("Yes.", &then);
        s.questions[0].status = "superseded".to_string();
        s
    };
    // An answered question that no move names: the ask names none, or a question that the
    // record does not hold.
    let unnamed = {
        let mut s = answered("Yes.", &then);
        s.moves[3].question = None;
        s
    };
    let missing = {
        let mut s = answered("Yes.", &then);
        s.moves[3].question = Some("q9".to_string());
        s
    };
    // An answer with no words.
    let empty = answered("  ", &then);
    for (case, snapshot) in [
        ("open", &open),
        ("superseded", &superseded),
        ("unnamed", &unnamed),
        ("missing", &missing),
        ("empty", &empty),
    ] {
        assert_eq!(parts(snapshot), whole, "{case}");
        let placement = FlowPlacement::from_log(&rows(), &snapshot.moves).expect("a placement");
        assert!(
            flow_groups(snapshot, Some(&placement))
                .iter()
                .all(|g| Answer::after(g, snapshot).is_none()),
            "{case}: no answer"
        );
    }
    // Only an ask move has an answer: a task that names the question has none.
    let mut task = answered("Yes.", &then);
    task.moves[3].kind = "task".to_string();
    assert_eq!(Answer::of(&task.moves[3], &task), None);
    assert_eq!(super::YOU_ANSWERED, "You answered");
}

#[test]
fn a_flow_with_no_answered_ask_has_the_groups_of_before() {
    for snapshot in [
        replies(),
        replies_with(|s| s["questions"] = Value::from(Vec::<Value>::new())),
    ] {
        let placement = FlowPlacement::from_log(&rows(), &snapshot.moves).expect("a placement");
        assert_eq!(
            flow_groups(&snapshot, Some(&placement)),
            move_groups(&snapshot.thoughts, &snapshot.moves, Some(&placement))
        );
        assert_eq!(
            flow_groups(&snapshot, None),
            move_groups(&snapshot.thoughts, &snapshot.moves, None)
        );
    }
}

/// Two answered asks in one group: three parts, each later id names the ask before it.
#[test]
fn two_answered_asks_cut_a_group_in_three() {
    let mut snapshot = answered("Yes.", &[("m5", "A task names it.")]);
    let ask = serde_json::json!({
        "id": "m6", "kind": "ask", "line": "Bold?", "cost_usd": 0.1, "outcome": "answered",
        "standing": "Should the name be bold?", "question": "q2"
    });
    snapshot
        .moves
        .push(serde_json::from_value(ask).expect("a move"));
    snapshot.moves.push(step("m7", "task", "The name is bold."));
    let mut q2 = snapshot.questions[0].clone();
    q2.id = "q2".to_string();
    q2.answer = Some("Yes, bold.".to_string());
    snapshot.questions.push(q2);
    assert_eq!(
        parts(&snapshot),
        ids(&[
            ("g0", &["m1", "m2"]),
            ("g1", &["m3", "m4"]),
            ("g1-m4", &["m5", "m6"]),
            ("g1-m6", &["m7"]),
        ])
    );
}

/// The flow's groups of `snapshot`, placed by the log.
fn flow(snapshot: &Snapshot) -> Vec<MoveGroup> {
    let placement = FlowPlacement::from_log(&rows(), &snapshot.moves).expect("a placement");
    flow_groups(snapshot, Some(&placement))
}

#[test]
fn a_part_that_an_answer_cuts_from_an_opened_group_takes_its_choice() {
    use std::collections::{HashMap, HashSet};
    // A group with an open ask and one more move: one group after the thought.
    let open = replies_with(|s| {
        s["moves"].as_array_mut().unwrap().push(serde_json::json!({
            "id": "m5", "kind": "task", "cost_usd": 0.3, "standing": "A task names it."
        }));
    });
    let before = flow(&open);
    let seen: HashSet<String> = before.iter().map(|g| g.id.clone()).collect();
    // The operator opened that group, and its earlier replies.
    let mut chosen: HashMap<String, bool> = HashMap::from([("g1".to_string(), true)]);
    let earlier: HashSet<String> = HashSet::from(["g1".to_string()]);
    assert!(
        cut_choices(
            &before,
            |id| seen.contains(id),
            |id| chosen.get(id).copied()
        )
        .is_empty()
    );
    // The answer lands: the part after the ask is new, and it takes the choice of g1.
    let after = flow(&answered("Yes.", &[("m5", "A task names it.")]));
    let ids: Vec<&str> = after.iter().map(|g| g.id.as_str()).collect();
    assert_eq!(ids, ["g0", "g1", "g1-m4"]);
    let taken = cut_choices(&after, |id| seen.contains(id), |id| chosen.get(id).copied());
    assert_eq!(taken, [("g1-m4".to_string(), true)], "both parts are open");
    let replies = cut_choices(
        &after,
        |id| seen.contains(id),
        |id| earlier.contains(id).then_some(true),
    );
    assert_eq!(
        replies,
        [("g1-m4".to_string(), true)],
        "and their earlier replies"
    );
    // A closed group gives a closed part, and a group with no choice gives none.
    chosen.insert("g1".to_string(), false);
    let closed = cut_choices(&after, |id| seen.contains(id), |id| chosen.get(id).copied());
    assert_eq!(closed, [("g1-m4".to_string(), false)]);
    assert!(cut_choices(&after, |id| seen.contains(id), |_| None).is_empty());
    // Once the page showed the part, it takes nothing more: a choice on g1 holds for g1 alone.
    let all: HashSet<String> = after.iter().map(|g| g.id.clone()).collect();
    assert!(cut_choices(&after, |id| all.contains(id), |id| chosen.get(id).copied()).is_empty());
    // A part with its own choice keeps it.
    chosen.insert("g1-m4".to_string(), true);
    assert!(cut_choices(&after, |id| seen.contains(id), |id| chosen.get(id).copied()).is_empty());
}

#[test]
fn a_part_cut_from_a_part_takes_the_choice_of_that_part() {
    use std::collections::HashSet;
    // Two answered asks: g1, g1-m4 and g1-m6. Before the second answer, the page showed g1 and
    // g1-m4, and the operator closed g1-m4 and left g1 open.
    let mut snapshot = answered("Yes.", &[("m5", "A task names it.")]);
    let ask = serde_json::json!({
        "id": "m6", "kind": "ask", "line": "Bold?", "cost_usd": 0.1, "outcome": "answered",
        "standing": "Should the name be bold?", "question": "q2"
    });
    snapshot
        .moves
        .push(serde_json::from_value(ask).expect("a move"));
    snapshot.moves.push(step("m7", "task", "The name is bold."));
    let mut q2 = snapshot.questions[0].clone();
    q2.id = "q2".to_string();
    q2.answer = Some("Yes, bold.".to_string());
    snapshot.questions.push(q2);
    let seen: HashSet<&str> = HashSet::from(["g0", "g1", "g1-m4"]);
    let own = |id: &str| match id {
        "g1" => Some(true),
        "g1-m4" => Some(false),
        _ => None,
    };
    let taken = cut_choices(&flow(&snapshot), |id| seen.contains(id), own);
    assert_eq!(
        taken,
        [("g1-m6".to_string(), false)],
        "the part that held m7"
    );
    // Both parts new at once: each takes through the part before it.
    let first: HashSet<&str> = HashSet::from(["g0", "g1"]);
    let taken = cut_choices(
        &flow(&snapshot),
        |id| first.contains(id),
        |id| (id == "g1").then_some(true),
    );
    assert_eq!(
        taken,
        [("g1-m4".to_string(), true), ("g1-m6".to_string(), true)]
    );
}
