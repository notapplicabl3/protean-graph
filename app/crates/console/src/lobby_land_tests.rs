use super::*;
use crate::lobby::{Launching, LobbyEvent};
use crate::models::{SessionIndex, SessionSummary, Snapshot};
use crate::wire::StartRequest;
use std::time::Instant;

const ACCEPTED: &str = "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678";

/// A lobby attached with an index that lists `capabilities` and one session, `task-1`.
fn lobby(capabilities: &[&str], live: bool) -> Lobby {
    let mut lobby = Lobby::new();
    lobby.apply(LobbyEvent::Index {
        index: SessionIndex {
            current: Some("task-1".into()),
            sessions: vec![SessionSummary {
                task: "task-1".into(),
                live,
                ..SessionSummary::default()
            }],
            capabilities: capabilities.iter().map(|c| c.to_string()).collect(),
        },
        now: Instant::now(),
    });
    lobby
}

fn record(accepted: Option<&str>, landed: Option<&str>) -> Snapshot {
    Snapshot {
        task: "task-1".into(),
        project: "protean".into(),
        accepted: accepted.map(str::to_string),
        landed: landed.map(|tip| Landed {
            branch: "protean/task-1".into(),
            tip: tip.into(),
            repo: "/home/x/protean".into(),
            when: "2026-11-09T10:00:00+00:00".into(),
        }),
        ..Snapshot::default()
    }
}

fn with_record(mut lobby: Lobby, record: Snapshot) -> Lobby {
    lobby.apply(LobbyEvent::Record {
        task: record.task.clone(),
        result: Ok(Box::new(record)),
    });
    lobby
}

fn ready() -> Lobby {
    with_record(lobby(&["land"], false), record(Some(ACCEPTED), None))
}

#[test]
fn land_needs_the_confirm_step() {
    let mut lobby = ready();
    assert_eq!(lobby.land_refusal("task-1"), None);
    let LandStep::Confirm(confirmation) = lobby.land("task-1") else {
        panic!("a land asks first")
    };
    assert_eq!(confirmation.task(), "task-1");
    assert_eq!(
        confirmation.title,
        "Push the accepted work to protean as protean/task-1?"
    );
    assert_eq!(
        confirmation.message,
        "The brain never touches main; you merge the branch yourself."
    );
    assert_eq!(confirmation.confirm_label, "Land");
    assert_eq!(lobby.land_confirmation(), Some(&confirmation));
    assert!(!lobby.is_landing("task-1"), "the press sent nothing");
    // A cancelled confirmation can no longer send.
    lobby.cancel_land();
    assert_eq!(
        lobby.confirm_land(confirmation),
        LobbyStep::NotSent("that confirmation is no longer open".into())
    );
    assert!(!lobby.is_landing("task-1"));
    // Confirmed, it sends exactly one land.
    let LandStep::Confirm(confirmation) = lobby.land("task-1") else {
        panic!("a land asks first")
    };
    let LobbyStep::Sent { id, effects } = lobby.confirm_land(confirmation.clone()) else {
        panic!("the confirmed land goes")
    };
    assert_eq!(
        effects,
        vec![LobbyEffect::Land {
            id,
            task: "task-1".into()
        }]
    );
    assert!(lobby.is_landing("task-1"));
    assert_eq!(
        lobby.land_refusal("task-1").as_deref(),
        Some("a land of task-1 is already waiting for its answer")
    );
    // The same confirmation cannot send twice.
    assert!(matches!(
        lobby.confirm_land(confirmation),
        LobbyStep::NotSent(_)
    ));
}

#[test]
fn a_refusal_sends_nothing_in_the_lobbys_words() {
    let refusal = |lobby: &mut Lobby| {
        let why = lobby.land_refusal("task-1");
        assert_eq!(
            lobby.land("task-1"),
            LandStep::NotSent(why.clone().unwrap_or_default())
        );
        assert_eq!(lobby.land_confirmation(), None);
        why
    };
    let mut old = with_record(lobby(&[], false), record(Some(ACCEPTED), None));
    assert_eq!(refusal(&mut old).as_deref(), Some("this lobby cannot land"));
    let mut unread = lobby(&["land"], false);
    assert_eq!(
        refusal(&mut unread).as_deref(),
        Some("the record of task-1 is not read yet")
    );
    let mut live = with_record(lobby(&["land"], true), record(Some(ACCEPTED), None));
    assert_eq!(
        refusal(&mut live).as_deref(),
        Some("session task-1 is live: stop or close it first")
    );
    let mut nothing = with_record(lobby(&["land"], false), record(None, None));
    assert_eq!(
        refusal(&mut nothing).as_deref(),
        Some("session task-1 has no accepted work")
    );
    // Landed at this tip, also when the record names the tip short.
    for tip in [ACCEPTED, &ACCEPTED[..7]] {
        let mut landed = with_record(lobby(&["land"], false), record(Some(ACCEPTED), Some(tip)));
        assert_eq!(
            refusal(&mut landed),
            Some(format!("session task-1 is already landed at {ACCEPTED}"))
        );
    }
    // Landed at an older tip: the new accepted work can land.
    let moved = with_record(
        lobby(&["land"], false),
        record(Some(ACCEPTED), Some("0ld71p0")),
    );
    assert_eq!(moved.land_refusal("task-1"), None);
    // A session coming up, and a lobby that went away.
    let mut starting = ready();
    let LobbyStep::Sent { .. } = starting.start(StartRequest {
        thought: "t".into(),
        ..StartRequest::default()
    }) else {
        panic!("a start goes")
    };
    assert!(matches!(starting.launching(), Launching::Sending { .. }));
    assert_eq!(
        refusal(&mut starting).as_deref(),
        Some("a session is still coming up")
    );
    let mut gone = ready();
    gone.apply(LobbyEvent::Absent {
        reason: "the lobby (pid 9) is gone".into(),
        now: Instant::now(),
    });
    assert_eq!(refusal(&mut gone).as_deref(), Some("no lobby is attached"));
}

#[test]
fn a_confirmation_checks_again_before_it_sends() {
    let mut lobby = ready();
    let LandStep::Confirm(confirmation) = lobby.land("task-1") else {
        panic!("a land asks first")
    };
    // The record moved while the confirmation was open: the session is live again.
    lobby.apply(LobbyEvent::Record {
        task: "task-1".into(),
        result: Ok(Box::new(Snapshot {
            live: true,
            ..record(Some(ACCEPTED), None)
        })),
    });
    assert_eq!(
        lobby.confirm_land(confirmation),
        LobbyStep::NotSent("session task-1 is live: stop or close it first".into())
    );
    assert!(!lobby.is_landing("task-1"));
}

#[test]
fn the_answer_is_said_in_the_lobbys_words_and_reads_the_record_again() {
    let mut lobby = ready();
    let send = |lobby: &mut Lobby| {
        let LandStep::Confirm(confirmation) = lobby.land("task-1") else {
            panic!("a land asks first")
        };
        let LobbyStep::Sent { id, .. } = lobby.confirm_land(confirmation) else {
            panic!("the confirmed land goes")
        };
        id
    };
    let id = send(&mut lobby);
    let landed = Landed {
        branch: "protean/task-1".into(),
        tip: ACCEPTED.into(),
        repo: "/r".into(),
        when: "2026-11-09T12:00:00+00:00".into(),
    };
    // An answer to another press changes nothing.
    assert!(
        lobby
            .apply(LobbyEvent::Landed {
                id: PressId(id.0 + 100),
                task: "task-1".into(),
                result: Ok(None),
            })
            .is_empty()
    );
    let effects = lobby.apply(LobbyEvent::Landed {
        id,
        task: "task-1".into(),
        result: Ok(Some(landed.clone())),
    });
    assert_eq!(
        effects,
        vec![
            LobbyEffect::FetchRecord {
                task: "task-1".into()
            },
            LobbyEffect::Repoll
        ]
    );
    assert!(!lobby.is_landing("task-1"));
    let outcome = lobby.land_outcome("task-1").expect("an outcome");
    assert_eq!(
        outcome.words("task-1"),
        "Landed as protean/task-1 at a1b2c3d, 2026-11-09T12:00:00+00:00"
    );
    let id = send(&mut lobby);
    lobby.apply(LobbyEvent::Landed {
        id,
        task: "task-1".into(),
        result: Err(BrainError::Refused {
            status: 409,
            error: "git refused the push: protean/task-1 is checked out in the repository".into(),
        }),
    });
    assert_eq!(
        lobby
            .land_outcome("task-1")
            .map(|o| o.words("task-1"))
            .as_deref(),
        Some("Not landed: git refused the push: protean/task-1 is checked out in the repository")
    );
    let words = |outcome: LandOutcome| outcome.words("task-1");
    assert_eq!(
        words(LandOutcome::Refused {
            status: 500,
            error: "landing not verified: x".into()
        }),
        "The lobby answered: landing not verified: x"
    );
    assert_eq!(
        words(LandOutcome::NoAnswer("no answer: timed out".into())),
        "No answer from the lobby: no answer: timed out"
    );
    assert_eq!(
        words(LandOutcome::Landed(None)),
        "Landed as protean/task-1."
    );
}
