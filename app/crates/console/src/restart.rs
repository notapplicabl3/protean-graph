//! Restart session: one press beside Stop. It confirms first, because the resume
//! spends. Then it stops the run, waits until the session's brain is gone, and resumes the
//! session through the lobby. `Restart::apply` is the one transition; `follow` reads the session
//! and the lobby after each pump and feeds it, and it performs no IO.
//!
//! The press goes through `Session::press` and `Session::confirm` as `Press::Restart`: its
//! confirmation clears as a Stop, and the session holds this state. A refused stop or a refused
//! resume shows its words and ends the sequence; nothing more goes out after it.

use crate::controls::PressId;
use crate::lobby::{Launching, Lobby, LobbyEffect, LobbyOp, LobbyOutcome, LobbyPhase, LobbyStep};
use crate::session::{Phase, Session};
use std::time::{Duration, Instant};

/// How long the brain may take to exit after it took the Stop. Past it no resume goes.
pub const EXIT_WAIT: Duration = Duration::from_secs(60);

/// Where a restart is.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Restart {
    #[default]
    Idle,
    /// The Stop went out as `stop`; no answer yet.
    Stopping { task: String, stop: PressId },
    /// The brain took the Stop. The resume waits until no brain serves the session, in the
    /// session's view and in the lobby's index. `since` is when the wait began.
    Exiting {
        task: String,
        since: Option<Instant>,
    },
    /// The lobby's resume is asked for; `resume` is its press once it went out.
    Resuming {
        task: String,
        resume: Option<PressId>,
    },
    /// The sequence ended without a resume that the lobby took, in the brain's or the lobby's
    /// words.
    Failed { task: String, reason: String },
}

/// What happened, fed back into `apply`.
#[derive(Clone, Debug, PartialEq)]
pub enum RestartEvent {
    /// The operator confirmed, and the Stop went out.
    StopSent { task: String, stop: PressId },
    /// The brain answered the Stop: `Err` holds its words.
    StopAnswered {
        stop: PressId,
        result: Result<(), String>,
    },
    /// The time now, for the wait.
    Tick { now: Instant },
    /// No brain serves the session now, and the lobby lists it as not live.
    Gone,
    /// The brain is gone, and no lobby answers to resume the session.
    NoLobby(String),
    /// The resume went out, or why it did not.
    ResumeSent(Result<PressId, String>),
    /// The lobby answered the resume: `Err` holds its words.
    ResumeAnswered {
        resume: PressId,
        result: Result<(), String>,
    },
}

/// The IO a restart asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum RestartEffect {
    /// `Lobby::resume` of `task`; feed `ResumeSent` back.
    Resume { task: String },
}

impl Restart {
    /// Whether a restart is on its way: a new one cannot start.
    pub fn is_busy(&self) -> bool {
        !matches!(self, Restart::Idle | Restart::Failed { .. })
    }

    /// The one transition. It performs no IO.
    pub fn apply(&mut self, event: RestartEvent) -> Vec<RestartEffect> {
        let next = match (&*self, event) {
            (Restart::Idle | Restart::Failed { .. }, RestartEvent::StopSent { task, stop }) => {
                Restart::Stopping { task, stop }
            }
            (Restart::Stopping { task, stop }, RestartEvent::StopAnswered { stop: id, result })
                if *stop == id =>
            {
                let task = task.clone();
                match result {
                    Ok(()) => Restart::Exiting { task, since: None },
                    Err(reason) => Restart::Failed { task, reason },
                }
            }
            (Restart::Exiting { task, since }, RestartEvent::Tick { now }) => match since {
                None => Restart::Exiting {
                    task: task.clone(),
                    since: Some(now),
                },
                Some(since) if now.saturating_duration_since(*since) > EXIT_WAIT => {
                    Restart::Failed {
                        task: task.clone(),
                        reason: format!(
                            "The brain did not exit in {} s. No resume went.",
                            EXIT_WAIT.as_secs()
                        ),
                    }
                }
                Some(_) => return Vec::new(),
            },
            (Restart::Exiting { task, .. }, RestartEvent::Gone) => {
                let task = task.clone();
                *self = Restart::Resuming {
                    task: task.clone(),
                    resume: None,
                };
                return vec![RestartEffect::Resume { task }];
            }
            (Restart::Exiting { task, .. }, RestartEvent::NoLobby(why)) => Restart::Failed {
                task: task.clone(),
                reason: format!("The run stopped, but no lobby answers to resume it: {why}"),
            },
            (Restart::Resuming { task, resume: None }, RestartEvent::ResumeSent(sent)) => {
                let task = task.clone();
                match sent {
                    Ok(id) => Restart::Resuming {
                        task,
                        resume: Some(id),
                    },
                    Err(reason) => Restart::Failed {
                        task,
                        reason: format!("Not resumed: {reason}"),
                    },
                }
            }
            (
                Restart::Resuming {
                    task,
                    resume: Some(sent),
                },
                RestartEvent::ResumeAnswered { resume, result },
            ) if *sent == resume => match result {
                Ok(()) => Restart::Idle,
                Err(reason) => Restart::Failed {
                    task: task.clone(),
                    reason,
                },
            },
            _ => return Vec::new(),
        };
        *self = next;
        Vec::new()
    }
}

/// Why Restart session cannot go now; `None` when it can: the session allows a Stop and no
/// restart is on its way, and a lobby answers to take the resume.
pub fn refusal(session: &Session, lobby: &Lobby) -> Option<String> {
    session
        .press_refusal(&crate::controls::Press::Restart)
        .or_else(|| lobby_refusal(lobby))
}

/// The lobby's part of `refusal`.
pub fn lobby_refusal(lobby: &Lobby) -> Option<String> {
    if lobby.phase() != &LobbyPhase::Attached {
        return Some("No lobby answers: the resume needs one.".to_string());
    }
    lobby
        .is_starting()
        .then(|| "A session is still coming up.".to_string())
}

/// After each pump: the wait, the gone brain, the resume and its answer, read from the session
/// and the lobby. The lobby's effects of a resume that went out come back to run.
pub fn follow(session: &mut Session, lobby: &mut Lobby, now: Instant) -> Vec<LobbyEffect> {
    match session.restart().clone() {
        Restart::Exiting { task, .. } => {
            session.restart_apply(RestartEvent::Tick { now });
            if !matches!(session.restart(), Restart::Exiting { .. }) {
                return Vec::new();
            }
            let gone = matches!(session.phase(), Phase::Ended { .. } | Phase::NoBrain { .. });
            if !gone {
                return Vec::new();
            }
            let event = match lobby.phase() {
                LobbyPhase::Searching => return Vec::new(),
                LobbyPhase::Absent(why) => RestartEvent::NoLobby(why.clone()),
                LobbyPhase::Attached => {
                    // An index older than the brain's exit still lists it live: wait for the next.
                    let listed_live = lobby
                        .index()
                        .and_then(|i| i.sessions.iter().find(|s| s.task == task))
                        .is_some_and(|s| s.live);
                    if listed_live {
                        return Vec::new();
                    }
                    RestartEvent::Gone
                }
            };
            let mut out = Vec::new();
            for effect in session.restart_apply(event) {
                let RestartEffect::Resume { task } = effect;
                let sent = match lobby.resume(&task) {
                    LobbyStep::Sent { id, effects } => {
                        out.extend(effects);
                        Ok(id)
                    }
                    LobbyStep::NotSent(why) => Err(why),
                };
                session.restart_apply(RestartEvent::ResumeSent(sent));
            }
            out
        }
        Restart::Resuming {
            resume: Some(resume),
            ..
        } => {
            if matches!(lobby.launching(), Launching::Sending { id, .. } if *id == resume) {
                return Vec::new();
            }
            let result = match lobby.last_outcome() {
                Some(LobbyOutcome::Launched {
                    op: LobbyOp::Resume,
                    ..
                }) => Ok(()),
                Some(LobbyOutcome::Refused(error)) => Err(format!("Not resumed: {error}")),
                Some(LobbyOutcome::NoAnswer(why)) => {
                    Err(format!("No answer from the lobby: {why}"))
                }
                Some(LobbyOutcome::NoLobby(why)) => Err(format!("Not resumed: no lobby: {why}")),
                _ => Err("Not resumed: the lobby gave no answer.".to_string()),
            };
            session.restart_apply(RestartEvent::ResumeAnswered { resume, result });
            Vec::new()
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
#[path = "restart_tests.rs"]
mod tests;
