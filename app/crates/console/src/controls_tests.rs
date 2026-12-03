use super::*;
use crate::models::{Held, Question};

fn live() -> Snapshot {
    Snapshot {
        task: "task-1".into(),
        live: true,
        mode_text: "auto".into(),
        ceilings: Some(Ceilings {
            max_usd: 25.0,
            max_ticks: 100,
            allowance_usd: Some(25.8),
            ..Ceilings::default()
        }),
        ..Snapshot::default()
    }
}

fn question(id: &str, reason: &str) -> Question {
    Question {
        id: id.into(),
        reason: reason.into(),
        ..Question::default()
    }
}

fn answer(id: &str, text: &str) -> Press {
    Press::Answer {
        id: id.into(),
        text: text.into(),
    }
}

#[test]
fn enabled_mirrors_the_brains_409_cases() {
    let mut s = live();
    assert!(enabled(&s, &Press::Pause));
    assert!(!enabled(&s, &Press::Resume), "resume while not paused");
    s.paused = true;
    assert!(!enabled(&s, &Press::Pause), "pause while paused");
    assert!(enabled(&s, &Press::Resume));

    let s = live();
    assert!(
        !enabled(&s, &Press::Mode(Mode::Auto)),
        "the mode already in force"
    );
    assert!(enabled(&s, &Press::Mode(Mode::Hold)));
    assert!(!enabled(&s, &Press::Approve), "approve with nothing held");
    let mut held = live();
    held.held = Some(Held {
        kind: "plan".into(),
        ..Held::default()
    });
    assert!(enabled(&held, &Press::Approve));
    held.held = Some(Held {
        kind: "plan".into(),
        approved: true,
        ..Held::default()
    });
    assert_eq!(
        refusal(&held, &Press::Approve).as_deref(),
        Some("the held plan () is already approved")
    );

    let mut q = live();
    q.questions = vec![
        question("q1", "question"),
        question("q2", "cap_hit"),
        question("q3", "unknown_spend"),
        question("q4", "no_progress"),
        question("q5", "reader_cap"),
    ];
    assert!(enabled(&q, &answer("q1", "any words")));
    assert!(!enabled(&q, &answer("q9", "yes")), "no such open question");
    assert!(
        !enabled(&q, &answer("q2", "yes")),
        "a cap hit takes no answer"
    );
    assert!(
        !enabled(&q, &answer("q3", "no")),
        "unknown spend takes only yes"
    );
    assert!(enabled(&q, &answer("q3", "Yes.")));
    assert!(
        !enabled(&q, &answer("q4", "maybe")),
        "no progress takes only yes"
    );
    assert!(enabled(&q, &answer("q4", "yes, go on")));
    assert!(enabled(&q, &answer("q5", "NO")));
    assert!(
        !enabled(&q, &answer("q5", "later")),
        "a reader cap takes yes or no"
    );
    let mut answered = q.clone();
    answered.questions[0].status = "answered".into();
    assert!(
        !enabled(&answered, &answer("q1", "words")),
        "an answer to a question that is not open"
    );

    let s = live();
    assert!(enabled(
        &s,
        &Press::Think {
            text: "a thought".into(),
            decide: false,
            files: Vec::new(),
        }
    ));
    assert!(
        !enabled(
            &s,
            &Press::Think {
                text: "  \n".into(),
                decide: false,
                files: Vec::new(),
            }
        ),
        "an empty think is a 400"
    );
    let long = "x".repeat(TEXT_LIMIT + 1);
    assert!(
        !enabled(
            &s,
            &Press::Think {
                text: long,
                decide: false,
                files: Vec::new(),
            }
        ),
        "over the text bound is a 413"
    );
    assert!(enabled(&s, &Press::Extend { usd: 5.0, ticks: 0 }));
    assert!(enabled(&s, &Press::Extend { usd: 0.0, ticks: 3 }));
    assert!(!enabled(&s, &Press::Extend { usd: 0.0, ticks: 0 }));
    assert!(!enabled(
        &s,
        &Press::Extend {
            usd: f64::NAN,
            ticks: 1
        }
    ));
    assert!(!enabled(
        &s,
        &Press::Extend {
            usd: -1.0,
            ticks: 1
        }
    ));
}

#[test]
fn a_closed_or_offline_session_enables_nothing() {
    let presses = [
        Press::Pause,
        Press::Stop,
        Press::Close,
        Press::Mode(Mode::Hold),
        Press::Extend { usd: 1.0, ticks: 0 },
        Press::Think {
            text: "t".into(),
            decide: false,
            files: Vec::new(),
        },
    ];
    let mut closed = live();
    closed.terminal = Some("stopped".into());
    closed.stop_reason = Some("closed".into());
    let mut offline = live();
    offline.live = false;
    for press in &presses {
        assert_eq!(
            refusal(&closed, press).as_deref(),
            Some("the session is closed (closed)"),
            "{press:?}"
        );
        assert!(!enabled(&offline, press), "{press:?}");
    }
    // A ceiling stop on a live brain still takes an extend.
    let mut ceiling = live();
    ceiling.terminal = Some("stopped".into());
    ceiling.stop_reason = Some("max_usd: 25.0".into());
    assert!(enabled(&ceiling, &Press::Extend { usd: 5.0, ticks: 0 }));
}

#[test]
fn stop_close_extend_and_an_unknown_spend_yes_need_a_confirmation() {
    let mut s = live();
    s.questions = vec![question("q1", "unknown_spend"), question("q2", "question")];
    assert!(confirmation(&Press::Stop, &s).is_some());
    assert!(confirmation(&Press::Close, &s).is_some());
    let extend = confirmation(&Press::Extend { usd: 5.0, ticks: 2 }, &s).expect("extend confirms");
    assert_eq!(
        extend.message,
        "Extend adds $5.00 and 2 ticks. The ceiling becomes $30.80 (from $25.80) and 102 ticks (from 100). \
         There is no upper wall. A per-call cap never widens."
    );
    assert!(confirmation(&answer("q1", "yes"), &s).is_some());
    for press in [
        answer("q2", "yes"),
        Press::Pause,
        Press::Resume,
        Press::Approve,
        Press::Mode(Mode::Hold),
        Press::Think {
            text: "t".into(),
            decide: true,
            files: Vec::new(),
        },
    ] {
        assert!(confirmation(&press, &s).is_none(), "{press:?}");
    }
}

#[test]
fn only_confirm_turns_a_money_press_into_a_cleared_one() {
    let s = live();
    let Ok(Checked::Confirm(c)) = check(&s, Press::Stop) else {
        panic!("stop must ask for a confirmation")
    };
    assert_eq!(c.press(), &Press::Stop);
    let cleared = confirm(&s, c).expect("the confirmed stop");
    assert_eq!(cleared.press(), &Press::Stop);
    // A press with no confirmation is ready at once.
    let Ok(Checked::Ready(ready)) = check(&s, Press::Mode(Mode::Hold)) else {
        panic!("mode needs no confirmation")
    };
    assert_eq!(ready.press(), &Press::Mode(Mode::Hold));
    // A refused press never comes back cleared.
    assert_eq!(check(&s, Press::Resume), Err("not paused".to_string()));
    // A confirmation the snapshot no longer allows is refused at confirm.
    let c = confirmation(&Press::Stop, &s).expect("a stop confirmation");
    let mut ended = s.clone();
    ended.live = false;
    assert!(confirm(&ended, c).is_err());
}

#[test]
fn each_press_sends_its_contract_body() {
    assert_eq!(Press::Pause.body(), serde_json::json!({}));
    assert_eq!(Press::Stop.path(), "/stop");
    assert_eq!(
        Press::Mode(Mode::Hold).body(),
        serde_json::json!({ "mode": "hold" })
    );
    assert_eq!(
        Press::Extend { usd: 1.5, ticks: 0 }.body(),
        serde_json::json!({ "usd": 1.5 })
    );
    assert_eq!(
        Press::Extend { usd: 0.0, ticks: 5 }.body(),
        serde_json::json!({ "ticks": 5 })
    );
    assert_eq!(
        Press::Think {
            text: "t".into(),
            decide: false,
            files: Vec::new(),
        }
        .body(),
        serde_json::json!({ "text": "t" })
    );
    assert_eq!(
        Press::Think {
            text: "t".into(),
            decide: true,
            files: Vec::new(),
        }
        .body(),
        serde_json::json!({ "text": "t", "decide": true })
    );
    assert_eq!(
        answer("q1", "yes").body(),
        serde_json::json!({ "id": "q1", "text": "yes" })
    );
}

#[test]
fn the_longest_allowed_text_stays_under_the_64_kib_body_bound() {
    // A control character takes six bytes escaped, the most any character takes.
    let text = "\u{1}".repeat(TEXT_LIMIT);
    let press = Press::Answer {
        id: "q".repeat(64),
        text,
    };
    assert!(serde_json::to_vec(&press.body()).expect("a body").len() <= 64 * 1024);
}

#[test]
fn pause_and_resume_conflict_and_answers_conflict_by_question() {
    assert!(Press::Pause.conflicts(&Press::Resume));
    assert!(answer("q1", "a").conflicts(&answer("q1", "b")));
    assert!(!answer("q1", "a").conflicts(&answer("q2", "a")));
    assert!(!Press::Stop.conflicts(&Press::Close));
    assert!(is_yes("Yes!") && is_yes("  yes, continue") && !is_yes("yesterday") && !is_yes(""));
    assert!(is_no("No.") && !is_no("not"));
}

#[test]
fn an_order_stopped_question_takes_only_yes_or_no_and_its_yes_confirms_first() {
    let mut s = live();
    s.questions = vec![question("q1", "order_stopped")];
    assert!(enabled(&s, &answer("q1", "yes")));
    assert!(enabled(&s, &answer("q1", "No.")));
    assert_eq!(
        refusal(&s, &answer("q1", "extend it")).as_deref(),
        Some("q1 holds an order that a limit stopped: only yes or no answers it")
    );
    // A yes spends at the connector: it confirms first, as a yes to unknown spend does.
    let Ok(Checked::Confirm(c)) = check(&s, answer("q1", "yes")) else {
        panic!("a yes to order_stopped must ask for a confirmation")
    };
    assert_eq!(
        c.title, "Extend the order?",
        "no order on the wire names its connector"
    );
    assert_eq!(c.confirm_label, "Answer yes");
    assert!(c.message.contains("once more by the configured limits"));
    assert!(
        c.message
            .contains("The connector then spends more on the order.")
    );
    // The order in flight names its connector, and the words name it too.
    let mut named = s.clone();
    named.order = Some(crate::models::beat::Order {
        connector: "factory".into(),
        ..Default::default()
    });
    let Ok(Checked::Confirm(n)) = check(&named, answer("q1", "yes")) else {
        panic!("a yes to order_stopped must ask for a confirmation")
    };
    assert_eq!(n.title, "Extend the factory order?");
    assert!(
        n.message
            .contains("The factory connector then spends more on the order.")
    );
    let cleared = confirm(&s, c).expect("the confirmed yes");
    assert_eq!(cleared.press(), &answer("q1", "yes"));
    // A no cancels and spends nothing: it goes at once.
    assert!(matches!(
        check(&s, answer("q1", "no")),
        Ok(Checked::Ready(_))
    ));
    // The two presses say the effect.
    let words = yes_no(&s.questions[0]).expect("yes and no");
    assert_eq!(
        (words.yes, words.no),
        ("Yes, extend the order", "No, cancel the order")
    );
    assert!(words.effect.is_some_and(|e| {
        e.contains("Yes extends the order once more by the configured limits")
            && e.contains("No cancels the order")
    }));
    assert_eq!(
        yes_no(&question("q2", "reader_cap")),
        Some(YesNo {
            yes: "Yes",
            no: "No",
            effect: None
        })
    );
    assert!(yes_no(&question("q3", "unknown_spend")).is_some());
    assert_eq!(yes_no(&question("q4", "question")), None);
}

#[test]
fn approve_sends_the_held_move_when_the_held_item_has_one_and_an_empty_body_when_not() {
    use crate::brain::ConsoleEndpoint;
    use crate::test_support::{FakeServer, live_pid};
    use crate::wire::{BrainError, ConsoleClient};
    let landed = r#"{"ok": true, "event": {"ts": "2026-11-18T06:00:00+00:00", "event": "approve", "kind": "order", "move": "m1"}}"#;
    let server = FakeServer::json(200, landed);
    let client = ConsoleClient::new(ConsoleEndpoint::for_tests(
        server.port,
        live_pid() as i32,
        "task-1",
        "tok-approve",
    ));
    let mut order = live();
    order.held = Some(Held {
        kind: "order".into(),
        move_id: Some("m1".into()),
        ..Held::default()
    });
    let mut plan = live();
    plan.held = Some(Held {
        kind: "plan".into(),
        ..Held::default()
    });
    for s in [&order, &plan] {
        let Ok(Checked::Ready(approve)) = check(s, Press::Approve) else {
            panic!("approve needs no confirmation")
        };
        client.send(&approve).expect("the event");
    }
    let bodies: Vec<Value> = server
        .requests()
        .iter()
        .map(|r| {
            assert_eq!((r.method.as_str(), r.path.as_str()), ("POST", "/approve"));
            serde_json::from_slice(&r.body).expect("json")
        })
        .collect();
    assert_eq!(bodies, [json!({"move": "m1"}), json!({})]);
    // A newer brain refuses an id that is not the held item's move: the brain's words stand.
    let refused = FakeServer::json(
        409,
        r#"{"ok": false, "error": "approve names m1, and the held progression came from m2"}"#,
    );
    let client = ConsoleClient::new(ConsoleEndpoint::for_tests(
        refused.port,
        live_pid() as i32,
        "task-1",
        "tok-approve",
    ));
    let Ok(Checked::Ready(approve)) = check(&order, Press::Approve) else {
        panic!("approve")
    };
    assert_eq!(
        client.send(&approve),
        Err(BrainError::Refused {
            status: 409,
            error: "approve names m1, and the held progression came from m2".into()
        })
    );
}
