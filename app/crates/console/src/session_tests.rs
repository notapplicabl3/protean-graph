use super::*;
use crate::brain::{BrainRoot, ConsoleEndpoint};
use crate::controls::PressOutcome;
use crate::models::{Ceilings, Held, Mode};
use crate::test_support::{dead_pid, live_pid, temp_root, write_console};

fn snapshot(task: &str) -> Snapshot {
    Snapshot {
        task: task.into(),
        live: true,
        mode_text: "auto".into(),
        ceilings: Some(Ceilings {
            max_usd: 25.0,
            max_ticks: 100,
            ..Ceilings::default()
        }),
        ..Snapshot::default()
    }
}

fn endpoint() -> ConsoleEndpoint {
    ConsoleEndpoint::for_tests(4242, live_pid() as i32, "task-1", "secret-token")
}

fn log(name: &str) -> StreamLine {
    StreamLine::Log(Event {
        ts: None,
        event: name.into(),
        fields: Default::default(),
    })
}

/// A session attached to stream `stream` with `first` as its first snapshot.
fn attached(first: Snapshot) -> (Session, Attempt) {
    let root = BrainRoot::at("/brains/a");
    let (mut session, effects) = Session::new(&root);
    let [Effect::ReadConsoleFile { read }] = effects[..] else {
        panic!("the first effect reads the file")
    };
    let now = Instant::now();
    let effects = session.apply(SessionEvent::ConsoleRead {
        read,
        lookup: ConsoleLookup::Live(endpoint()),
        now,
    });
    let [Effect::OpenStream { stream, .. }] = effects[..] else {
        panic!("a live file opens the stream")
    };
    assert!(matches!(
        session.phase(),
        Phase::Connecting {
            attempt: 0,
            step: Connect::Opening { .. }
        }
    ));
    let effects = session.apply(SessionEvent::Line {
        stream,
        line: StreamLine::Snapshot(Box::new(first)),
    });
    assert!(effects.is_empty());
    assert!(matches!(session.phase(), Phase::Attached { .. }));
    (session, stream)
}

fn fetches(effects: &[Effect]) -> Vec<Attempt> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::FetchSnapshot { ticket, .. } => Some(*ticket),
            _ => None,
        })
        .collect()
}

#[test]
fn a_snapshot_line_replaces_the_state_whole() {
    let mut first = snapshot("task-1");
    first.held = Some(Held {
        kind: "plan".into(),
        ..Held::default()
    });
    first.stop_reason = Some("max_usd: 25.0".into());
    first.tick = 4;
    let (mut session, stream) = attached(first);
    assert!(session.snapshot().and_then(|s| s.held.as_ref()).is_some());
    let mut second = snapshot("task-1");
    second.tick = 5;
    session.apply(SessionEvent::Line {
        stream,
        line: StreamLine::Snapshot(Box::new(second.clone())),
    });
    let shown = session.snapshot().expect("a snapshot");
    // Present before and absent after: gone. Nothing is merged.
    assert!(shown.held.is_none());
    assert!(shown.stop_reason.is_none());
    assert_eq!(shown, &second);
}

#[test]
fn two_log_events_in_one_burst_schedule_one_fetch_snapshot() {
    let (mut session, stream) = attached(snapshot("task-1"));
    let mut effects = session.apply(SessionEvent::Line {
        stream,
        line: log("think"),
    });
    effects.extend(session.apply(SessionEvent::Line {
        stream,
        line: log("thought"),
    }));
    let tickets = fetches(&effects);
    assert_eq!(tickets.len(), 1, "{effects:?}");
    assert_eq!(session.events().len(), 2);
    // The fetch lands; the burst asked for one more, and only one.
    let effects = session.apply(SessionEvent::Fetched {
        ticket: tickets[0],
        result: Ok(Box::new(snapshot("task-1"))),
    });
    assert_eq!(fetches(&effects).len(), 1);
}

#[test]
fn a_fetch_that_started_before_a_newer_stream_snapshot_is_discarded() {
    let (mut session, stream) = attached(snapshot("task-1"));
    let effects = session.apply(SessionEvent::Line {
        stream,
        line: log("pause"),
    });
    let ticket = fetches(&effects)[0];
    let mut newer = snapshot("task-1");
    newer.tick = 9;
    session.apply(SessionEvent::Line {
        stream,
        line: StreamLine::Snapshot(Box::new(newer.clone())),
    });
    let mut older = snapshot("task-1");
    older.tick = 8;
    session.apply(SessionEvent::Fetched {
        ticket,
        result: Ok(Box::new(older)),
    });
    assert_eq!(session.snapshot(), Some(&newer));
    // A fetch with no newer stream snapshot lands.
    let effects = session.apply(SessionEvent::Line {
        stream,
        line: log("resume"),
    });
    let ticket = fetches(&effects)[0];
    let mut fresh = snapshot("task-1");
    fresh.tick = 10;
    session.apply(SessionEvent::Fetched {
        ticket,
        result: Ok(Box::new(fresh.clone())),
    });
    assert_eq!(session.snapshot(), Some(&fresh));
}

#[test]
fn a_failed_fetch_leaves_the_snapshot_and_says_why() {
    let (mut session, stream) = attached(snapshot("task-1"));
    let before = session.snapshot().cloned();
    let ticket = fetches(&session.apply(SessionEvent::Line {
        stream,
        line: log("pause"),
    }))[0];
    let error = BrainError::Refused {
        status: 409,
        error: "the run is ending".into(),
    };
    session.apply(SessionEvent::Fetched {
        ticket,
        result: Err(error),
    });
    assert_eq!(session.snapshot().cloned(), before);
    assert_eq!(session.refresh_error(), Some("409: the run is ending"));
}

#[test]
fn a_stream_end_with_a_dead_pid_gives_ended() {
    let dir = temp_root("session-dead");
    write_console(
        &dir,
        "task-1",
        "127.0.0.1",
        4242,
        dead_pid(),
        "secret-token",
    );
    let lookup = BrainRoot::at(&dir).lookup_console();
    assert!(matches!(lookup, ConsoleLookup::Dead { .. }), "{lookup:?}");
    let mut last = snapshot("task-1");
    last.terminal = Some("interrupted".into());
    let (mut session, stream) = attached(last.clone());
    let now = Instant::now();
    let effects = session.apply(SessionEvent::StreamEnded {
        stream,
        reason: "EOF".into(),
        lookup,
        now,
    });
    assert!(
        matches!(session.phase(), Phase::Ended { task: Some(t), .. } if t == "task-1"),
        "{:?}",
        session.phase()
    );
    assert_eq!(effects, vec![Effect::WakeAt(now + Timing::default().poll)]);
    // The last snapshot stays, and the drawer says the run ended.
    assert_eq!(session.snapshot(), Some(&last));
    assert!(
        matches!(session.events().back(), Some(EventItem::Ended(text)) if text.contains("task-1"))
    );
    assert!(!session.can_press(&Press::Pause));
}

#[test]
fn a_stream_end_with_a_live_pid_gives_reconnecting_and_a_gap_marker() {
    let dir = temp_root("session-live");
    write_console(
        &dir,
        "task-1",
        "127.0.0.1",
        4242,
        live_pid(),
        "secret-token",
    );
    let lookup = BrainRoot::at(&dir).lookup_console();
    assert!(matches!(lookup, ConsoleLookup::Live(_)), "{lookup:?}");
    let (mut session, stream) = attached(snapshot("task-1"));
    let now = Instant::now();
    let effects = session.apply(SessionEvent::StreamEnded {
        stream,
        reason: "reset".into(),
        lookup,
        now,
    });
    let due = now + Duration::from_millis(100);
    assert_eq!(session.phase(), &Phase::Reconnecting { attempt: 1, due });
    assert_eq!(effects, vec![Effect::WakeAt(due)]);
    assert!(
        matches!(session.events().back(), Some(EventItem::Gap(text)) if text.contains("reset"))
    );
    assert!(
        !session.can_press(&Press::Pause),
        "every press is off while reconnecting"
    );
    // An early wake does nothing; the due wake reads the file again.
    assert!(session.apply(SessionEvent::Wake { now }).is_empty());
    let effects = session.apply(SessionEvent::Wake { now: due });
    let [Effect::ReadConsoleFile { read }] = effects[..] else {
        panic!("the due wake reads the file: {effects:?}")
    };
    // The brain still lives: the stream opens again, and its snapshot attaches.
    let lookup = BrainRoot::at(&dir).lookup_console();
    let effects = session.apply(SessionEvent::ConsoleRead {
        read,
        lookup,
        now: due,
    });
    let [Effect::OpenStream { stream: again, .. }] = effects[..] else {
        panic!("reopen: {effects:?}")
    };
    assert!(matches!(
        session.phase(),
        Phase::Connecting { attempt: 1, .. }
    ));
    // A line from the old stream changes nothing.
    session.apply(SessionEvent::Line {
        stream,
        line: log("late"),
    });
    assert_eq!(session.events().len(), 1);
    session.apply(SessionEvent::Line {
        stream: again,
        line: StreamLine::Snapshot(Box::new(snapshot("task-1"))),
    });
    assert!(matches!(session.phase(), Phase::Attached { .. }));
}

#[test]
fn reconnect_delays_are_bounded() {
    let timing = Timing::default();
    let delays: Vec<u64> = (1..=8)
        .map(|a| timing.delay(a).as_millis() as u64)
        .collect();
    assert_eq!(delays, vec![100, 250, 500, 1000, 2000, 2000, 2000, 2000]);
}

#[test]
fn no_brain_attaches_by_itself_when_a_console_json_appears() {
    let dir = temp_root("session-nobrain");
    let root = BrainRoot::at(&dir);
    std::fs::write(dir.join("state/current"), "task-1").expect("state/current");
    let (mut session, effects) = Session::new(&root);
    let [Effect::ReadConsoleFile { read }] = effects[..] else {
        panic!("read first")
    };
    let now = Instant::now();
    let effects = session.apply(SessionEvent::ConsoleRead {
        read,
        lookup: root.lookup_console(),
        now,
    });
    let Phase::NoBrain {
        task,
        resume_command,
        reason,
        ..
    } = session.phase()
    else {
        panic!("no console file: no brain, {:?}", session.phase())
    };
    assert_eq!(task.as_deref(), Some("task-1"));
    assert_eq!(
        resume_command,
        &format!("protean --brain {} resume", dir.display())
    );
    assert_eq!(reason, "console.json is missing");
    let due = now + Timing::default().poll;
    assert_eq!(effects, vec![Effect::WakeAt(due)]);
    // A console file appears; the next poll attaches.
    write_console(
        &dir,
        "task-1",
        "127.0.0.1",
        4242,
        live_pid(),
        "secret-token",
    );
    let effects = session.apply(SessionEvent::Wake { now: due });
    let [Effect::ReadConsoleFile { read }] = effects[..] else {
        panic!("the poll reads the file")
    };
    // A second wake while the read is in flight starts nothing.
    assert!(session.apply(SessionEvent::Wake { now: due }).is_empty());
    let effects = session.apply(SessionEvent::ConsoleRead {
        read,
        lookup: root.lookup_console(),
        now: due,
    });
    assert!(
        matches!(effects[..], [Effect::OpenStream { .. }]),
        "{effects:?}"
    );
}

#[test]
fn transcript_lines_go_to_a_bounded_buffer_and_ask_for_no_fetch() {
    let (mut session, stream) = attached(snapshot("task-1"));
    for n in 0..TRANSCRIPT_CAPACITY + 5 {
        let line = StreamLine::Transcript(
            serde_json::json!({ "event": "transcript", "line": n.to_string() }),
        );
        assert!(
            session
                .apply(SessionEvent::Line { stream, line })
                .is_empty()
        );
    }
    assert_eq!(session.transcript().len(), TRANSCRIPT_CAPACITY);
    assert_eq!(session.transcript_dropped(), 5);
    assert_eq!(
        session
            .transcript()
            .front()
            .and_then(|v| v["line"].as_str()),
        Some("5")
    );
    assert!(session.events().is_empty());
}

#[test]
fn the_events_buffer_is_bounded() {
    let (mut session, stream) = attached(snapshot("task-1"));
    for _ in 0..EVENT_CAPACITY + 3 {
        session.apply(SessionEvent::Line {
            stream,
            line: log("think"),
        });
    }
    assert_eq!(session.events().len(), EVENT_CAPACITY);
    assert_eq!(session.events_dropped(), 3);
}

#[test]
fn a_refused_press_leaves_the_snapshot_and_keeps_the_brains_words() {
    let (mut session, _) = attached(snapshot("task-1"));
    let before = session.snapshot().cloned();
    let PressStep::Sent { id, effects } = session.press(Press::Pause) else {
        panic!("pause is enabled")
    };
    assert!(matches!(effects[..], [Effect::Send { .. }]));
    assert!(
        !session.can_press(&Press::Resume),
        "the one Pause/Resume button waits for its answer"
    );
    let error = BrainError::Refused {
        status: 409,
        error: "already paused".into(),
    };
    let effects = session.apply(SessionEvent::PressAnswered {
        id,
        result: Err(error),
    });
    assert!(effects.is_empty());
    assert_eq!(session.snapshot().cloned(), before);
    let answered = session.last_answer().expect("an answer");
    assert_eq!(
        answered.outcome,
        PressOutcome::Refused("already paused".into())
    );
    assert!(session.pending().is_empty());
}

#[test]
fn the_draft_clears_only_on_that_thinks_200() {
    let (mut session, _) = attached(snapshot("task-1"));
    session.draft = "first thought".into();
    let PressStep::Sent { id, .. } = session.press(Press::Think {
        text: session.draft.clone(),
        decide: false,
        files: Vec::new(),
    }) else {
        panic!("think is enabled")
    };
    // A refusal keeps the draft.
    let refused = Err(BrainError::Refused {
        status: 413,
        error: "text is longer than 8000 characters".into(),
    });
    session.apply(SessionEvent::PressAnswered {
        id,
        result: refused,
    });
    assert_eq!(session.draft, "first thought");
    let PressStep::Sent { id, .. } = session.press(Press::Think {
        text: "first thought".into(),
        decide: false,
        files: Vec::new(),
    }) else {
        panic!("think is enabled again")
    };
    // The operator edits the draft while the think is on its way: the 200 keeps the edit.
    session.draft = "first thought, edited".into();
    let effects = session.apply(SessionEvent::PressAnswered {
        id,
        result: Ok(Event::default()),
    });
    assert_eq!(session.draft, "first thought, edited");
    assert_eq!(
        fetches(&effects).len(),
        1,
        "a landed press asks for the snapshot that shows it"
    );
    let PressStep::Sent { id, .. } = session.press(Press::Think {
        text: session.draft.clone(),
        decide: false,
        files: Vec::new(),
    }) else {
        panic!("think")
    };
    session.apply(SessionEvent::PressAnswered {
        id,
        result: Ok(Event::default()),
    });
    assert_eq!(session.draft, "");
}

#[test]
fn an_answer_for_another_session_is_dropped() {
    let (mut session, stream) = attached(snapshot("task-1"));
    let PressStep::Sent { id, .. } = session.press(Press::Mode(Mode::Hold)) else {
        panic!("mode is enabled")
    };
    session.apply(SessionEvent::Line {
        stream,
        line: StreamLine::Snapshot(Box::new(snapshot("task-2"))),
    });
    session.apply(SessionEvent::PressAnswered {
        id,
        result: Ok(Event::default()),
    });
    assert!(session.last_answer().is_none());
    assert!(session.pending().is_empty());
}

#[test]
fn a_stale_extend_confirmation_closes_when_an_extension_changes_the_ceilings() {
    let (mut session, stream) = attached(snapshot("task-1"));
    let PressStep::Confirm(confirmation) = session.press(Press::Extend { usd: 5.0, ticks: 0 })
    else {
        panic!("extend confirms")
    };
    // Accrual alone keeps it open.
    let mut accrued = snapshot("task-1");
    accrued.ceilings.as_mut().expect("ceilings").accrued_usd = Some(0.4);
    session.apply(SessionEvent::Line {
        stream,
        line: StreamLine::Snapshot(Box::new(accrued)),
    });
    assert_eq!(session.confirmation(), Some(&confirmation));
    let mut extended = snapshot("task-1");
    extended.ceilings.as_mut().expect("ceilings").max_usd = 30.0;
    session.apply(SessionEvent::Line {
        stream,
        line: StreamLine::Snapshot(Box::new(extended)),
    });
    assert!(session.confirmation().is_none());
    assert_eq!(
        session.confirm(confirmation),
        PressStep::NotSent("that confirmation is no longer open".into())
    );
}

#[test]
fn a_reopen_that_fails_again_backs_off_and_adds_no_second_gap_marker() {
    let (mut session, stream) = attached(snapshot("task-1"));
    let live = || ConsoleLookup::Live(endpoint());
    let now = Instant::now();
    session.apply(SessionEvent::StreamEnded {
        stream,
        reason: "reset".into(),
        lookup: live(),
        now,
    });
    let mut due = now + Duration::from_millis(100);
    for (attempt, delay) in [(2, 250), (3, 500)] {
        let effects = session.apply(SessionEvent::Wake { now: due });
        let [Effect::ReadConsoleFile { read }] = effects[..] else {
            panic!("read: {effects:?}")
        };
        let effects = session.apply(SessionEvent::ConsoleRead {
            read,
            lookup: live(),
            now: due,
        });
        let [Effect::OpenStream { stream, .. }] = effects[..] else {
            panic!("reopen: {effects:?}")
        };
        session.apply(SessionEvent::StreamEnded {
            stream,
            reason: "refused".into(),
            lookup: live(),
            now: due,
        });
        due += Duration::from_millis(delay);
        assert_eq!(session.phase(), &Phase::Reconnecting { attempt, due });
    }
    assert_eq!(session.events().len(), 1, "{:?}", session.events());
    // The brain is gone at the next reopen: the run ended, one marker.
    let effects = session.apply(SessionEvent::Wake { now: due });
    let [Effect::ReadConsoleFile { read }] = effects[..] else {
        panic!("read")
    };
    let lookup = ConsoleLookup::Missing {
        task: "task-1".into(),
    };
    session.apply(SessionEvent::ConsoleRead {
        read,
        lookup,
        now: due,
    });
    assert!(matches!(session.phase(), Phase::Ended { .. }));
    assert!(matches!(session.events().back(), Some(EventItem::Ended(_))));
    assert_eq!(session.events().len(), 2);
}

#[test]
fn a_stale_failed_fetch_does_not_mark_the_current_snapshot_as_old() {
    let (mut session, stream) = attached(snapshot("task-1"));
    let ticket = fetches(&session.apply(SessionEvent::Line {
        stream,
        line: log("pause"),
    }))[0];
    let mut newer = snapshot("task-1");
    newer.tick = 9;
    session.apply(SessionEvent::Line {
        stream,
        line: StreamLine::Snapshot(Box::new(newer.clone())),
    });
    session.apply(SessionEvent::Fetched {
        ticket,
        result: Err(BrainError::Transport("reset".into())),
    });
    assert_eq!(session.snapshot(), Some(&newer));
    assert_eq!(
        session.refresh_error(),
        None,
        "a fetch older than the stream's snapshot says nothing about it"
    );
}

#[test]
fn a_dropped_stream_names_its_reason_until_the_next_attach() {
    let dir = temp_root("session-reason");
    write_console(
        &dir,
        "task-1",
        "127.0.0.1",
        4242,
        live_pid(),
        "secret-token",
    );
    let lookup = BrainRoot::at(&dir).lookup_console();
    let (mut session, stream) = attached(snapshot("task-1"));
    assert_eq!(session.connection_error(), None);
    let now = Instant::now();
    session.apply(SessionEvent::StreamEnded {
        stream,
        reason: "401: bad token".into(),
        lookup: lookup.clone(),
        now,
    });
    assert_eq!(session.connection_error(), Some("401: bad token"));
    // The due wake reads the file again, the stream opens, and the first snapshot clears it.
    let effects = session.apply(SessionEvent::Wake {
        now: now + Duration::from_millis(100),
    });
    let [Effect::ReadConsoleFile { read }] = effects[..] else {
        panic!("the due wake reads the console file: {effects:?}")
    };
    let effects = session.apply(SessionEvent::ConsoleRead { read, lookup, now });
    let [Effect::OpenStream { stream, .. }] = effects[..] else {
        panic!("a live file opens the stream: {effects:?}")
    };
    assert_eq!(
        session.connection_error(),
        Some("401: bad token"),
        "the reason stays while the stream opens"
    );
    session.apply(SessionEvent::Line {
        stream,
        line: StreamLine::Snapshot(Box::new(snapshot("task-1"))),
    });
    assert_eq!(session.connection_error(), None);
}
