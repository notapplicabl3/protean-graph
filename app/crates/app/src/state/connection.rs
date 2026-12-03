//! The times the Connection segment shows (`record::readouts::ConnectionFacts`): when the latest
//! snapshot landed, when the console attached to the session and when its stream reopened, the
//! latest stream line, and the latest failure, which stays after recovery as a record. The
//! pump notes each session event here, on the wall clock.

use console::record::readouts::{ConnectionFacts, Failure, FailureSource, Health};
use console::session::Phase;
use console::{Session, SessionEvent, StreamLine};
use std::time::Instant;

/// The connection's times, in seconds since the epoch.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Times {
    pub last_snapshot_at: Option<f64>,
    pub attached_at: Option<f64>,
    pub reattached_at: Option<f64>,
    pub last_line_at: Option<f64>,
    pub last_failure: Option<Failure>,
    /// The session the console attached to last, and whether it is attached now.
    attached_task: Option<String>,
    attached: bool,
}

impl Times {
    /// One session event at `now`.
    pub(crate) fn note(&mut self, event: &SessionEvent, now: f64) {
        match event {
            SessionEvent::Line { line, .. } => {
                self.last_line_at = Some(now);
                if matches!(line, StreamLine::Snapshot(_)) {
                    self.last_snapshot_at = Some(now);
                }
            }
            SessionEvent::Fetched { result: Ok(_), .. } => self.last_snapshot_at = Some(now),
            SessionEvent::Fetched { result: Err(e), .. } => {
                self.fail(FailureSource::Refresh, e.to_string(), now)
            }
            SessionEvent::StreamEnded { reason, .. } => {
                self.fail(FailureSource::Stream, reason.clone(), now)
            }
            _ => {}
        }
    }

    fn fail(&mut self, source: FailureSource, reason: String, now: f64) {
        self.last_failure = Some(Failure {
            source,
            reason,
            at: now,
        });
    }

    /// After the events: an attach to a new session starts "since attach"; a reattach to the
    /// same one is the stream reopening.
    pub(crate) fn follow(&mut self, session: &Session, now: f64) {
        let attached = matches!(session.phase(), Phase::Attached { .. });
        if attached && !self.attached {
            let task = session.snapshot().map(|s| s.task.clone());
            if task.is_some() && task == self.attached_task {
                self.reattached_at = Some(now);
            } else {
                self.attached_at = Some(now);
                self.reattached_at = None;
                self.attached_task = task;
            }
        }
        self.attached = attached;
    }

    /// The facts for the Connection segment of `session` at `now`.
    pub fn facts(&self, session: &Session, now: f64) -> ConnectionFacts {
        let next_retry_at = match session.phase() {
            Phase::Reconnecting { due, .. } => {
                Some(now + due.saturating_duration_since(Instant::now()).as_secs_f64())
            }
            _ => None,
        };
        ConnectionFacts {
            health: Health::of(
                session.phase(),
                session.refresh_error(),
                session.connection_error(),
            ),
            last_snapshot_at: self.last_snapshot_at,
            attached_at: self.attached_at,
            reattached_at: self.reattached_at,
            last_failure: self.last_failure.clone(),
            next_retry_at,
        }
    }
}
