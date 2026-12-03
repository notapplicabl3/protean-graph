use super::*;
use crate::brain::{BrainRoot, ConsoleEndpoint, ConsoleLookup};
use crate::controls::Press;
use crate::lobby::LobbyEvent;
use crate::models::{Event, Launched, SessionIndex, SessionSummary, Snapshot};
use crate::session::{Attempt, Effect, PressStep, SessionEvent};
use crate::test_support::live_pid;
use crate::wire::{BrainError, StreamLine};

const TASK: &str = "task-1";

/// A session attached to a live brain on `TASK`, and its stream.
fn attached() -> (Session, Attempt) {
    let (mut session, effects) = Session::new(&BrainRoot::at("/brains/a"));
    let [Effect::ReadConsoleFile { read }] = effects[..] else {
        panic!("the first effect reads the file")
    };
    let endpoint = ConsoleEndpoint::for_tests(4242, live_pid() as i32, TASK, "secret-token");
    let effects = session.apply(SessionEvent::ConsoleRead {
        read,
        lookup: ConsoleLookup::Live(endpoint),
        now: Instant::now(),
    });
    let [Effect::OpenStream { stream, .. }] = effects[..] else {
        panic!("a live file opens the stream")
    };
    let snapshot = Snapshot {
        task: TASK.into(),
        live: true,
        mode_text: "auto".into(),
        ..Snapshot::default()
    };
    session.apply(SessionEvent::Line {
        stream,
        line: StreamLine::Snapshot(Box::new(snapshot)),
    });
    assert!(matches!(session.phase(), Phase::Attached { .. }));
    (session, stream)
}

/// The lobby's index with `TASK`, live or not.
fn index(live: bool) -> SessionIndex {
    SessionIndex {
        current: Some(TASK.into()),
        sessions: vec![SessionSummary {
            task: TASK.into(),
            live,
            ..SessionSummary::default()
        }],
        capabilities: Vec::new(),
    }
}

fn lobby(live: bool) -> Lobby {
    let mut lobby = Lobby::new();
    lobby.apply(LobbyEvent::Index {
        index: index(live),
        now: Instant::now(),
    });
    lobby
}

/// Press Restart and confirm it: the one Stop that goes out, and its press.
fn confirmed(session: &mut Session) -> (PressId, Vec<Effect>) {
    let PressStep::Confirm(confirmation) = session.press(Press::Restart) else {
        panic!("Restart confirms first")
    };
    let PressStep::Sent { id, effects } = session.confirm(confirmation) else {
        panic!("the confirmed Restart sends")
    };
    (id, effects)
}

fn stop_taken(session: &mut Session, stop: PressId) {
    session.apply(SessionEvent::PressAnswered {
        id: stop,
        result: Ok(Event {
            ts: None,
            event: "stop".into(),
            fields: Default::default(),
        }),
    });
}

/// The brain exits: the stream ends and its console file is gone.
fn brain_gone(session: &mut Session, stream: Attempt) {
    session.apply(SessionEvent::StreamEnded {
        stream,
        reason: "the stream ended".into(),
        lookup: ConsoleLookup::Missing { task: TASK.into() },
        now: Instant::now(),
    });
    assert!(matches!(session.phase(), Phase::Ended { .. }));
}

#[test]
fn restart_stops_first_then_resumes_through_the_lobby_behind_one_confirmation() {
    let now = Instant::now();
    let (mut session, stream) = attached();
    let mut lobby = lobby(true);
    assert_eq!(refusal(&session, &lobby), None);
    // The press opens one confirmation and sends nothing; it says the resume spends.
    let PressStep::Confirm(confirmation) = session.press(Press::Restart) else {
        panic!("Restart confirms first")
    };
    assert!(
        confirmation.message.contains("spends"),
        "{}",
        confirmation.message
    );
    assert_eq!(session.restart(), &Restart::Idle);
    assert!(follow(&mut session, &mut lobby, now).is_empty());
    // Confirm: the Stop goes out on the wire, and nothing else.
    let PressStep::Sent { id: stop, effects } = session.confirm(confirmation) else {
        panic!("the confirmed Restart sends")
    };
    let [Effect::Send { press, .. }] = &effects[..] else {
        panic!("one press goes out: {effects:?}")
    };
    assert_eq!(press.press(), &Press::Stop, "the wire sees a Stop");
    assert_eq!(
        session.restart(),
        &Restart::Stopping {
            task: TASK.into(),
            stop
        }
    );
    // No second restart, and no Stop, while this one is on its way.
    assert!(session.press_refusal(&Press::Restart).is_some());
    assert!(session.press_refusal(&Press::Stop).is_some());
    assert!(
        follow(&mut session, &mut lobby, now).is_empty(),
        "no resume before the stop's answer"
    );
    // The brain takes the Stop; it still serves, so no resume yet.
    stop_taken(&mut session, stop);
    assert!(matches!(session.restart(), Restart::Exiting { .. }));
    assert!(follow(&mut session, &mut lobby, now).is_empty());
    // The brain is gone, but the lobby's index still lists it live: no resume yet.
    brain_gone(&mut session, stream);
    assert!(follow(&mut session, &mut lobby, now).is_empty());
    // The next index lists it not live: the resume goes, once.
    lobby.apply(LobbyEvent::Index {
        index: index(false),
        now,
    });
    let effects = follow(&mut session, &mut lobby, now);
    let [LobbyEffect::Resume { id: resume, task }] = &effects[..] else {
        panic!("one resume goes out: {effects:?}")
    };
    assert_eq!(task, TASK);
    let resume = *resume;
    assert_eq!(
        session.restart(),
        &Restart::Resuming {
            task: TASK.into(),
            resume: Some(resume)
        }
    );
    assert!(
        follow(&mut session, &mut lobby, now).is_empty(),
        "one resume only"
    );
    // The lobby takes it: the restart is done.
    lobby.apply(LobbyEvent::Answered {
        id: resume,
        result: Ok(Launched {
            task: Some(TASK.into()),
            pid: Some(7),
            log: None,
        }),
        now,
    });
    assert!(follow(&mut session, &mut lobby, now).is_empty());
    assert_eq!(session.restart(), &Restart::Idle);
}

#[test]
fn a_refused_stop_ends_the_sequence_in_the_brains_words_and_no_resume_goes() {
    let now = Instant::now();
    let (mut session, stream) = attached();
    let mut lobby = lobby(true);
    let (stop, _) = confirmed(&mut session);
    session.apply(SessionEvent::PressAnswered {
        id: stop,
        result: Err(BrainError::Refused {
            status: 409,
            error: "the session is closed".into(),
        }),
    });
    assert_eq!(
        session.restart(),
        &Restart::Failed {
            task: TASK.into(),
            reason: "Not stopped: the session is closed".into()
        }
    );
    // Even when the brain goes and the lobby lists it not live, nothing goes out.
    brain_gone(&mut session, stream);
    lobby.apply(LobbyEvent::Index {
        index: index(false),
        now,
    });
    assert!(follow(&mut session, &mut lobby, now).is_empty());
    assert!(!session.restart().is_busy());
}

#[test]
fn a_refused_resume_ends_the_sequence_in_the_lobbys_words() {
    let now = Instant::now();
    let (mut session, stream) = attached();
    let mut lobby = lobby(true);
    let (stop, _) = confirmed(&mut session);
    stop_taken(&mut session, stop);
    brain_gone(&mut session, stream);
    lobby.apply(LobbyEvent::Index {
        index: index(false),
        now,
    });
    let effects = follow(&mut session, &mut lobby, now);
    let [LobbyEffect::Resume { id, .. }] = effects[..] else {
        panic!("the resume goes out")
    };
    lobby.apply(LobbyEvent::Answered {
        id,
        result: Err(BrainError::Refused {
            status: 409,
            error: "a brain is live: task-2".into(),
        }),
        now,
    });
    follow(&mut session, &mut lobby, now);
    assert_eq!(
        session.restart(),
        &Restart::Failed {
            task: TASK.into(),
            reason: "Not resumed: a brain is live: task-2".into()
        }
    );
}

#[test]
fn no_lobby_refuses_the_press_and_a_lobby_gone_after_the_stop_ends_it() {
    let now = Instant::now();
    let (mut session, stream) = attached();
    let mut absent = Lobby::new();
    absent.apply(LobbyEvent::Absent {
        reason: "no lobby.json: run protean lobby".into(),
        now,
    });
    assert_eq!(
        refusal(&session, &absent).as_deref(),
        Some("No lobby answers: the resume needs one.")
    );
    // The lobby goes away between the confirmation and the brain's exit.
    let (stop, _) = confirmed(&mut session);
    stop_taken(&mut session, stop);
    brain_gone(&mut session, stream);
    assert!(follow(&mut session, &mut absent, now).is_empty());
    assert!(
        matches!(session.restart(), Restart::Failed { reason, .. } if reason.contains("no lobby answers")),
        "{:?}",
        session.restart()
    );
}

#[test]
fn a_brain_that_does_not_exit_in_time_gets_no_resume_later() {
    let now = Instant::now();
    let (mut session, stream) = attached();
    let mut lobby = lobby(true);
    let (stop, _) = confirmed(&mut session);
    stop_taken(&mut session, stop);
    assert!(follow(&mut session, &mut lobby, now).is_empty());
    let late = now + EXIT_WAIT + Duration::from_secs(1);
    assert!(follow(&mut session, &mut lobby, late).is_empty());
    assert!(matches!(session.restart(), Restart::Failed { .. }));
    // The brain ends much later: no resume goes.
    brain_gone(&mut session, stream);
    lobby.apply(LobbyEvent::Index {
        index: index(false),
        now: late,
    });
    assert!(follow(&mut session, &mut lobby, late).is_empty());
}
