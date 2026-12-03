use super::*;
use crate::status::Kind;
use crate::test_support::fixture;
use serde_json::{Value, json};

const TASK: &str = "task-20261018T090000";

fn thinking_object() -> Value {
    serde_json::from_str(&fixture("snapshot-thinking.json")).expect("json")
}

fn decode(object: &Value) -> Snapshot {
    serde_json::from_value(object.clone()).expect("a snapshot")
}

fn thinking_with(change: impl FnOnce(&mut Value)) -> Snapshot {
    let mut object = thinking_object();
    change(&mut object);
    decode(&object)
}

fn facts(f: Facts) -> Status {
    Status::of(&Facts {
        has_record: true,
        ..f
    })
}

fn titles(notices: &[Notice]) -> Vec<&str> {
    notices.iter().map(|n| n.title.as_str()).collect()
}

#[test]
fn a_first_sight_and_another_session_earn_nothing() {
    let now = decode(&thinking_object());
    assert!(
        Notice::between(None, &now).is_empty(),
        "a first sight told what already stood"
    );
    let other = thinking_with(|o| o["task"] = json!("task-20261018T100000"));
    assert!(Notice::between(Some(&other), &now).is_empty());
    assert!(Notice::between(Some(&now), &now).is_empty());
}

#[test]
fn starting_to_wait_reads_the_pick_words_after_ideas_and_the_thought_words_after_a_rest() {
    let before = decode(&thinking_object());
    let mut object = thinking_object();
    object["awaiting_thought"] = json!(true);
    object["moves"] = json!([object["moves"][0].clone()]);
    let after_ideas = Notice::between(Some(&before), &decode(&object));
    let pick = facts(Facts {
        awaiting_thought: true,
        last_move_kind: Some("ideas".into()),
        last_ideas: 3,
        ..Facts::default()
    });
    assert_eq!(pick.kind, Kind::WaitingPick { count: 3 });
    assert_eq!(titles(&after_ideas), [pick.label.as_str()]);
    assert_eq!(after_ideas[0].id, format!("{TASK}-thought-m1"));
    assert_eq!(
        after_ideas[0].body,
        format!("{} 3 ideas are on the record.", pick.explanation)
    );
    assert_eq!(after_ideas[0].kind, NoticeKind::Thought);
    assert_eq!(
        after_ideas[0].route,
        NoticeRoute::Flow {
            move_id: Some("m1".into())
        }
    );

    object["moves"].as_array_mut().expect("moves").push(
        json!({"id": "m5", "kind": "rest", "line": "rests", "cost_usd": 0.1, "outcome": "rested"}),
    );
    let after_rest = Notice::between(Some(&before), &decode(&object));
    let thought = facts(Facts {
        awaiting_thought: true,
        last_move_kind: Some("rest".into()),
        ..Facts::default()
    });
    assert_eq!(thought.kind, Kind::WaitingThought);
    assert_eq!(titles(&after_rest), [thought.label.as_str()]);
    assert_eq!(after_rest[0].body, thought.explanation);
    let waiting = decode(&object);
    assert!(
        Notice::between(Some(&waiting), &waiting).is_empty(),
        "told twice"
    );
}

#[test]
fn an_explore_report_and_a_unit_verdict_are_told_once_with_their_words() {
    let before = thinking_with(|o| {
        o["moves"][1].as_object_mut().expect("m2").remove("report");
        o["moves"][1]["outcome"] = json!("launched");
        o["units"][0]["status"] = json!("pending");
    });
    let after = decode(&thinking_object());
    let notices = Notice::between(Some(&before), &after);
    assert_eq!(
        titles(&notices),
        ["Explore m2 landed, unverified", "u-1 passed"]
    );
    assert_eq!(notices[0].id, format!("{TASK}-explore-m2"));
    assert!(
        notices[0]
            .body
            .starts_with("Drafted the greeting in notes/hello-draft.md.")
    );
    assert_eq!(
        notices[0].route,
        NoticeRoute::Flow {
            move_id: Some("m2".into())
        }
    );
    assert_eq!(notices[1].id, format!("{TASK}-verdict-u-1-passed-1"));
    assert_eq!(notices[1].body, "Adds a hello.txt that greets a newcomer.");
    assert_eq!(notices[1].route, NoticeRoute::Session { question: None });
    assert!(Notice::between(Some(&after), &after).is_empty());
    let blocked = thinking_with(|o| o["units"][0]["status"] = json!("blocked"));
    let told = Notice::between(Some(&after), &blocked);
    assert_eq!(titles(&told), ["u-1 blocked"]);
    assert_eq!(told[0].id, format!("{TASK}-verdict-u-1-blocked-1"));
}

#[test]
fn an_end_and_a_stop_are_told_in_their_status_words_and_a_ceiling_tells_nothing() {
    let running = decode(&thinking_object());
    let ended = thinking_with(|o| {
        o["terminal"] = json!("stopped");
        o["stop_reason"] = json!("closed");
    });
    let notices = Notice::between(Some(&running), &ended);
    assert_eq!(titles(&notices), ["Ended"]);
    assert_eq!(
        notices[0].body,
        "You ended this session; its record remains readable."
    );
    assert_eq!(notices[0].id, format!("{TASK}-ended"));
    assert_eq!(
        (notices[0].kind, notices[0].route.clone()),
        (NoticeKind::Ended, NoticeRoute::Window)
    );
    assert!(Notice::between(Some(&ended), &ended).is_empty());

    let abandoned = thinking_with(|o| {
        o["terminal"] = json!("stopped");
        o["stop_reason"] = json!("abandoned");
    });
    let gave_up = Notice::between(Some(&running), &abandoned);
    assert_eq!(titles(&gave_up), ["Abandoned"]);
    assert_eq!(gave_up[0].id, format!("{TASK}-stopped-abandoned"));

    let crashed = thinking_with(|o| {
        o["live"] = json!(false);
        o["terminal"] = json!("stopped");
        o["stop_reason"] = json!("worker crashed");
    });
    let stopped = Notice::between(Some(&running), &crashed);
    assert_eq!(titles(&stopped), ["Stopped"]);
    assert_eq!(stopped[0].body, "worker crashed");
    let silent = thinking_with(|o| {
        o["live"] = json!(false);
        o["terminal"] = json!("stopped");
        o["stop_reason"] = Value::Null;
    });
    let told = Notice::between(Some(&running), &silent);
    assert_eq!(
        told.iter().map(|n| n.body.as_str()).collect::<Vec<_>>(),
        ["The brain supplied no reason."]
    );

    let ceiling = thinking_with(|o| {
        o["terminal"] = json!("stopped");
        o["stop_reason"] = json!("max_ticks");
    });
    assert!(
        Notice::between(Some(&running), &ceiling).is_empty(),
        "a ceiling wait told an end"
    );
}

#[test]
fn a_new_document_is_told_once_per_path_and_routed_to_its_explore() {
    let s = decode(&thinking_object());
    let doc = |branch: &str, path: &str, tip: &str| CommittedDocument {
        branch: branch.into(),
        path: path.into(),
        tip: tip.into(),
    };
    let task_branch = "task/task-20261018T090000";
    let explore_branch = "explore/task-20261018T090000/1";
    let one = [doc(task_branch, "hello.txt", "t1")];
    let two = [
        doc(task_branch, "hello.txt", "t2"),
        doc(task_branch, "notes/greet.md", "t2"),
    ];
    let told = Notice::documents(TASK, Some(&one), Some(&two), &s.moves);
    // A new tip of a known path is no new document.
    assert_eq!(titles(&told), ["Document committed"]);
    assert_eq!(told[0].body, format!("notes/greet.md on {task_branch}"));
    assert_eq!(
        told[0].id,
        format!("{TASK}-document-{task_branch}-notes/greet.md-t2")
    );
    assert_eq!(told[0].route, NoticeRoute::Flow { move_id: None });
    let explored = [doc(explore_branch, "notes/a.md", "e1")];
    let routed = Notice::documents(TASK, Some(&one), Some(&explored), &s.moves);
    assert_eq!(
        routed[0].route,
        NoticeRoute::Flow {
            move_id: Some("m2".into())
        }
    );
    assert!(Notice::documents(TASK, None, Some(&two), &s.moves).is_empty());
    assert!(Notice::documents(TASK, Some(&two), None, &s.moves).is_empty());
    assert!(Notice::documents(TASK, Some(&two), Some(&two), &s.moves).is_empty());
}

#[test]
fn the_app_posts_read_the_status_words() {
    let s = thinking_with(|o| {
        o["questions"] = json!([
            {"id": "q1", "asker": "director", "reason": "question", "text": "Which greeting?"},
            {"id": "q2", "asker": "runtime", "reason": "cap_hit", "text": ""}
        ]);
    });
    let asked = Notice::question(&s.questions[0], &s.task);
    assert_eq!(asked.title, "Waiting for your answer");
    assert_eq!(asked.body, "q1 (director): Which greeting?");
    assert_eq!(
        asked.route,
        NoticeRoute::Session {
            question: Some("q1".into())
        }
    );
    assert_eq!(
        Notice::question(&s.questions[1], &s.task).body,
        "q2 (runtime): cap_hit"
    );

    let plan: Snapshot = serde_json::from_str(&fixture("snapshot-held.json")).expect("a snapshot");
    let held = Notice::held(plan.held.as_ref().expect("held"), &plan.task, 1);
    assert_eq!(
        (held.title.as_str(), held.body.as_str()),
        ("Waiting for approval", "Held: plan (u-1, u-2).")
    );
    assert_eq!(held.id, "task-20261011T130000-held-1");
    let ceiling = Notice::ceiling(&thinking_with(|o| o["stop_reason"] = json!("max_ticks")), 2);
    assert_eq!(ceiling.title, "Spending limit");
    assert_eq!(ceiling.body, "max_ticks. Extend to continue.");
    let gone = Notice::brain_gone("task-x", "Why: no console.", 3);
    assert_eq!(gone.title, "Brain gone");
    assert_eq!(
        gone.body,
        "The session's brain disappeared; showing its last snapshot. Why: no console."
    );
    assert_eq!(
        (gone.kind, gone.route),
        (NoticeKind::BrainGone, NoticeRoute::Window)
    );
}

#[test]
fn the_kind_table_and_the_switch_set() {
    let table = [
        (NoticeKind::Question, "Questions", true),
        (NoticeKind::Ceiling, "Ceiling stops", true),
        (NoticeKind::Held, "Held for approve", true),
        (NoticeKind::Thought, "Waiting for a thought", true),
        (NoticeKind::Explore, "Explores landed", false),
        (NoticeKind::Verdict, "Unit verdicts", false),
        (NoticeKind::Document, "Documents committed", false),
        (NoticeKind::Ended, "Session ended or stopped", true),
        (NoticeKind::BrainGone, "Brain gone", true),
        (NoticeKind::Landed, "Work landed", false),
    ];
    assert_eq!(table.map(|t| t.0), NoticeKind::ALL);
    for (kind, label, sound) in table {
        assert_eq!((kind.label(), kind.sound()), (label, sound), "{kind:?}");
        assert_eq!(NoticeKind::parse(kind.name()), Some(kind));
    }
    let mut settings = NoticeSettings::default();
    assert!(NoticeKind::ALL.iter().all(|k| settings.enabled(*k)));
    settings.set_enabled(false, NoticeKind::Verdict);
    settings.set_enabled(false, NoticeKind::Document);
    assert_eq!(
        NoticeKind::ALL
            .iter()
            .filter(|k| !settings.enabled(**k))
            .count(),
        2
    );
    settings.set_enabled(true, NoticeKind::Verdict);
    assert_eq!(settings.disabled, ["document".to_string()].into());
    assert!(Notice::approve_permitted(
        Some("h"),
        Some("A"),
        Some("h"),
        "A"
    ));
    assert!(!Notice::approve_permitted(
        Some("h"),
        Some("A"),
        Some("h"),
        "B"
    ));
    assert!(!Notice::approve_permitted(Some("h"), None, Some("h"), "A"));
    assert_eq!(first_line("\n  \nfirst\nmore", "none"), "first");
}

#[test]
fn the_ten_kinds_sit_in_three_titled_groups_each_once() {
    use NoticeKind::*;
    let table: [(NoticeGroup, &str, &[NoticeKind]); 3] = [
        (
            NoticeGroup::NeedsYou,
            "Needs you",
            &[Question, Held, Thought, Ceiling],
        ),
        (
            NoticeGroup::Progress,
            "Progress",
            &[Explore, Verdict, Document, Landed],
        ),
        (NoticeGroup::Session, "Session", &[Ended, BrainGone]),
    ];
    assert_eq!(table.map(|t| t.0), NoticeGroup::ALL, "the groups' order");
    for (group, title, kinds) in table {
        assert_eq!(group.title(), title);
        assert_eq!(group.kinds(), kinds, "{title} holds its kinds in order");
        for kind in kinds {
            assert_eq!(kind.group(), group, "{kind:?} is in {title}");
        }
    }
    let mut grouped: Vec<NoticeKind> = NoticeGroup::ALL
        .iter()
        .flat_map(|g| g.kinds().iter().copied())
        .collect();
    grouped.sort();
    assert_eq!(grouped, NoticeKind::ALL, "each of the ten kinds once");
    let names: Vec<&str> = NoticeGroup::ALL.iter().map(|g| g.name()).collect();
    assert_eq!(names, ["needs-you", "progress", "session"]);
}

#[test]
fn the_master_switch_off_enables_no_kind_and_each_kind_keeps_its_own_choice() {
    let mut settings = NoticeSettings::default();
    assert!(settings.master, "the master is on by default");
    settings.set_enabled(false, NoticeKind::Verdict);
    settings.set_master(false);
    assert!(!settings.master);
    for kind in NoticeKind::ALL {
        assert!(
            !settings.enabled(kind),
            "{kind:?} posts with the master off"
        );
        assert_eq!(
            settings.chosen(kind),
            kind != NoticeKind::Verdict,
            "{kind:?} keeps its own choice"
        );
    }
    // A kind's own choice can change while the master is off; it shows when the master is on.
    settings.set_enabled(false, NoticeKind::Explore);
    settings.set_enabled(true, NoticeKind::Verdict);
    assert!(NoticeKind::ALL.iter().all(|k| !settings.enabled(*k)));
    settings.set_master(true);
    for kind in NoticeKind::ALL {
        assert_eq!(
            settings.enabled(kind),
            kind != NoticeKind::Explore,
            "{kind:?} with the master back on"
        );
        assert_eq!(settings.enabled(kind), settings.chosen(kind));
    }
    assert_eq!(settings.disabled, ["explore".to_string()].into());
    assert_eq!(first_line("   ", "none"), "none");
    assert_eq!(first_line(&"x".repeat(200), "none").chars().count(), 140);
}
