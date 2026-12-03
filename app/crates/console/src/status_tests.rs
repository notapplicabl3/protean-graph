use super::*;
use crate::models::{Move, Question, SessionIndex};
use crate::session::{Connect, Wait as Poll};
use crate::test_support::fixture;
use std::time::Instant;

fn snapshot(name: &str) -> Snapshot {
    serde_json::from_str(&fixture(name)).expect("a snapshot fixture")
}

fn rows() -> Vec<SessionSummary> {
    let index: SessionIndex =
        serde_json::from_str(&fixture("lobby-sessions.json")).expect("the lobby fixture");
    index.sessions
}

fn live() -> Snapshot {
    Snapshot {
        task: "task-1".into(),
        live: true,
        mode_text: "auto".into(),
        ..Snapshot::default()
    }
}

fn attached(s: &Snapshot) -> Status {
    Status::of(&Facts::of_snapshot(Some(s), Link::Attached))
}

#[test]
fn lobby_rows_read_their_wait_their_park_and_their_end() {
    let rows = rows();
    let held = Status::of_summary(&rows[0]);
    assert_eq!(held.kind, Kind::WaitingAnswer { count: 1 });
    assert_eq!(
        held.explanation,
        "1 open question needs your answer; also waiting for approval."
    );
    assert_eq!(held.tint, Tint::Warning);
    let parked = Status::of_summary(&rows[1]);
    assert_eq!(
        (parked.label.as_str(), parked.tint),
        ("Parked", Tint::Grey),
        "an interrupted record without a brain is parked, paused or not"
    );
    assert_eq!(parked.explanation, "Resume this session to continue.");
    assert_eq!(Status::of_summary(&rows[2]).kind, Kind::Ended);
}

#[test]
fn a_lobby_row_without_a_brain_or_an_end_is_a_brain_gone() {
    let row = SessionSummary {
        task: "t".into(),
        live: false,
        terminal: None,
        doing: Some(Doing {
            seat: "worker".into(),
            unit: Some("u-1".into()),
            ..Doing::default()
        }),
        ..SessionSummary::default()
    };
    let status = Status::of_summary(&row);
    assert_eq!(
        (status.kind, status.tint),
        (Kind::BrainGone, Tint::Critical)
    );
}

#[test]
fn a_held_retry_on_a_row_waits_and_an_approved_one_is_queued() {
    let mut row = SessionSummary {
        task: "t".into(),
        live: true,
        held: Some("retry of u-1 (attempt 2)".into()),
        ..SessionSummary::default()
    };
    assert_eq!(
        Status::of_summary(&row).kind,
        Kind::RetryHeld {
            unit: "u-1".into(),
            attempt: 2
        }
    );
    row.held_approved = Some(true);
    let queued = Status::of_summary(&row);
    assert_eq!(
        queued.explanation,
        "Retry of u-1, attempt 2, has been released."
    );
}

#[test]
fn the_fixture_snapshots_read_a_question_and_a_held_plan() {
    let thinking = attached(&snapshot("snapshot-thinking.json"));
    assert_eq!(thinking.kind, Kind::WaitingAnswer { count: 1 });
    let held = attached(&snapshot("snapshot-held.json"));
    assert_eq!(held.label, "Waiting for approval");
    assert_eq!(held.explanation, "Held: plan (u-1, u-2).");
}

#[test]
fn paused_names_the_call_that_finishes_and_lists_the_other_waits() {
    let mut s = live();
    s.paused = true;
    s.doing = Some(Doing {
        seat: "director".into(),
        ..Doing::default()
    });
    s.questions = vec![Question {
        id: "q1".into(),
        ..Question::default()
    }];
    let status = attached(&s);
    assert_eq!(status.kind, Kind::Paused);
    assert_eq!(
        status.explanation,
        "Resume to let the session continue. The thinker call is finishing; also waiting for your answer."
    );
}

#[test]
fn doing_names_the_work_by_its_seat() {
    let mut s = live();
    s.doing = Some(Doing {
        seat: "worker".into(),
        unit: Some("u-2".into()),
        attempt: 2,
        ..Doing::default()
    });
    assert_eq!(attached(&s).label, "Retrying u-2");
    s.doing = Some(Doing {
        seat: "worker".into(),
        ..Doing::default()
    });
    s.moves = vec![Move {
        id: "m2".into(),
        kind: "explore".into(),
        outcome: "running".into(),
        ..Move::default()
    }];
    assert_eq!(attached(&s).label, "Exploring m2");
    s.doing = None;
    s.moves.clear();
    assert_eq!(
        attached(&s).kind,
        Kind::BetweenCalls,
        "a live session with nothing waiting and no call is between calls"
    );
}

#[test]
fn a_stop_while_the_brain_lives_is_a_ceiling_and_after_it_is_a_stop() {
    let mut s = live();
    s.terminal = Some("stopped".into());
    s.stop_reason = Some("ceiling".into());
    let ceiling = attached(&s);
    assert_eq!(ceiling.label, "Spending limit");
    assert_eq!(ceiling.explanation, "ceiling. Extend to continue.");
    let after = Status::of(&Facts::of_snapshot(Some(&s), Link::NoBrain));
    assert_eq!(
        after.kind,
        Kind::Stopped {
            reason: "ceiling".into()
        }
    );
}

#[test]
fn the_phase_reads_as_no_brain_brain_gone_or_reconnecting() {
    let now = Instant::now();
    let no_brain = Phase::NoBrain {
        task: None,
        resume_command: "protean resume".into(),
        reason: "state/current names no session".into(),
        wait: Poll::Due(now),
    };
    assert_eq!(
        Status::of_snapshot(None, &no_brain).label,
        "No brain connected"
    );
    let ended = Phase::Ended {
        task: Some("task-1".into()),
        resume_command: "protean resume".into(),
        wait: Poll::Due(now),
    };
    assert_eq!(
        Status::of_snapshot(Some(&live()), &ended).kind,
        Kind::BrainGone,
        "a run that ended with no terminal lost its brain"
    );
    let mut s = live();
    s.paused = true;
    let reconnecting = Phase::Reconnecting {
        attempt: 2,
        due: now,
    };
    let status = Status::of_snapshot(Some(&s), &reconnecting);
    assert_eq!(status.kind, Kind::Reconnecting { attempt: 2 });
    assert_eq!(
        status.explanation, "Waiting for a fresh snapshot; controls are unavailable.",
        "a reconnect lists no waits"
    );
    let connecting = Phase::Connecting {
        attempt: 0,
        step: Connect::Reading(crate::session::Attempt(1)),
    };
    assert_eq!(Link::of(&connecting), Link::Attaching);
}

#[test]
fn an_ideas_move_awaits_a_pick_and_a_start_reads_starting() {
    let mut s = live();
    s.awaiting_thought = true;
    s.moves = vec![Move {
        id: "m1".into(),
        kind: "ideas".into(),
        ideas: vec![Default::default(), Default::default()],
        ..Move::default()
    }];
    assert_eq!(attached(&s).kind, Kind::WaitingPick { count: 2 });
    s.moves[0].kind = "rest".into();
    assert_eq!(attached(&s).kind, Kind::WaitingThought);
    assert_eq!(Status::starting().label, "Starting");
}
