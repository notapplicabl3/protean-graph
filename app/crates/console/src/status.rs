//! The one reading of a session's state, ported from the Swift app's `SessionStatus`: what the
//! brain does, what holds it, and whose action comes next. It gives one primary `Kind` by
//! precedence, its words and its tint. A lobby row and a live snapshot read the same way,
//! through `Facts`. The words are the Swift app's. Nothing is read from a field that is absent.

use crate::models::{Doing, Held, SessionSummary, Snapshot};
use crate::session::Phase;

/// The colour family of a status, for the sidebar dot, the Home line and the band.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    Live,
    Warning,
    Critical,
    Grey,
}

/// The primary state, by precedence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    NoBrain,
    Starting,
    Thinking,
    Working {
        unit: String,
        attempt: i64,
    },
    Exploring {
        move_id: Option<String>,
    },
    Checking {
        unit: Option<String>,
    },
    /// The describer writes the summary of what the session delivered.
    Describing,
    /// The brain publishes `doing: null` and nothing waits: no model call runs now.
    BetweenCalls,
    WaitingPick {
        count: i64,
    },
    WaitingThought,
    WaitingAnswer {
        count: i64,
    },
    WaitingApproval {
        label: String,
    },
    RetryHeld {
        unit: String,
        attempt: i64,
    },
    Retrying {
        unit: String,
        attempt: i64,
    },
    /// The operator released a held retry, and its worker call has not opened yet.
    RetryQueued {
        unit: String,
        attempt: i64,
    },
    /// A call is in flight that the record does not name.
    Busy,
    Paused,
    Ceiling {
        reason: String,
    },
    Parked,
    Ended,
    Abandoned,
    Stopped {
        reason: String,
    },
    BrainGone,
    Reconnecting {
        attempt: u32,
    },
    Unknown,
}

/// How the client holds the session: the session phase without its data.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Link {
    /// No stream: a record that the lobby gives.
    #[default]
    Idle,
    Attaching,
    Attached,
    Reconnecting(u32),
    NoBrain,
}

impl Link {
    /// The link of a session console in `phase`. An ended run counts as no brain: its last
    /// snapshot says how it ended.
    pub fn of(phase: &Phase) -> Link {
        match phase {
            Phase::NoBrain { .. } | Phase::Ended { .. } => Link::NoBrain,
            Phase::Connecting { attempt: 0, .. } => Link::Attaching,
            Phase::Connecting { attempt, .. } | Phase::Reconnecting { attempt, .. } => {
                Link::Reconnecting(*attempt)
            }
            Phase::Attached { .. } => Link::Attached,
        }
    }
}

/// The facts the reading uses, so that a lobby row and a snapshot read the same way.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub link: Link,
    pub live: bool,
    pub terminal: Option<String>,
    pub stop_reason: Option<String>,
    pub paused: bool,
    pub awaiting_thought: bool,
    /// The kind of the latest move.
    pub last_move_kind: Option<String>,
    /// How many ideas the latest ideas move offered; 0 with none.
    pub last_ideas: i64,
    pub open_questions: i64,
    /// The held work that waits for Approve; `None` when nothing is held or it is approved.
    pub held: Option<Held>,
    /// A lobby row's held label, read only while `held` is `None`.
    pub held_label: Option<String>,
    pub doing: Option<Doing>,
    /// A call that only the stream shows. This client does not read one, so it is false.
    pub call_in_flight: bool,
    /// The id of an explore move whose outcome is `pending` or `running`.
    pub explore_move: Option<String>,
    pub starting: bool,
    /// There is a record (a snapshot or a lobby row). False only when nothing is known.
    pub has_record: bool,
    /// The brain publishes `doing`, null or not: a null is its word that no call runs.
    pub doing_known: bool,
    /// A held retry that the operator approved and whose call has not opened.
    pub released_retry: Option<Held>,
    /// A lobby row's approved held label, read only while `released_retry` is `None`.
    pub released_label: Option<String>,
}

impl Facts {
    /// The facts of a snapshot under `link`; with no snapshot, the link alone.
    ///
    /// The contract always publishes `doing` (null when no call runs), and the models read an
    /// absent key and a null alike, so `doing_known` is true for every snapshot.
    pub fn of_snapshot(snapshot: Option<&Snapshot>, link: Link) -> Facts {
        let Some(s) = snapshot else {
            return Facts {
                link,
                ..Facts::default()
            };
        };
        let explore =
            s.moves.iter().rev().find(|m| {
                m.kind == "explore" && (m.outcome == "pending" || m.outcome == "running")
            });
        // A console stamps every snapshot live; once the client lost the brain, that is no
        // evidence of a live brain.
        let live = s.live && link != Link::NoBrain;
        // A record without a stream, with no live brain and no end: the brain is gone.
        let gone = link == Link::Idle && !s.live && s.terminal.is_none();
        Facts {
            link: if gone { Link::NoBrain } else { link },
            live,
            terminal: s.terminal.clone(),
            stop_reason: s.stop_reason.clone(),
            paused: s.paused,
            awaiting_thought: s.awaiting_thought,
            last_move_kind: s.moves.last().map(|m| m.kind.clone()),
            last_ideas: s
                .moves
                .iter()
                .rev()
                .find(|m| m.kind == "ideas")
                .map_or(0, |m| m.ideas.len() as i64),
            open_questions: s.questions.iter().filter(|q| q.status == "open").count() as i64,
            held: s.held.clone().filter(|h| !h.approved),
            held_label: None,
            doing: s.doing.clone(),
            call_in_flight: false,
            explore_move: explore.map(|m| m.id.clone()),
            starting: false,
            has_record: true,
            doing_known: true,
            released_retry: s.held.clone().filter(|h| h.approved && h.kind == "retry"),
            released_label: None,
        }
    }

    /// The facts of one lobby row. No stream, so no call is confirmed here. A row with no live
    /// brain and no end is a brain that died during the session: its `doing` is no activity.
    pub fn of_summary(row: &SessionSummary) -> Facts {
        let gone = !row.live && row.terminal.is_none();
        let approved = row.held_approved == Some(true);
        let link = if gone {
            Link::NoBrain
        } else if row.live {
            Link::Attached
        } else {
            Link::Idle
        };
        Facts {
            link,
            live: row.live,
            terminal: row.terminal.clone(),
            stop_reason: row.stop_reason.clone(),
            paused: row.paused,
            awaiting_thought: row.awaiting_thought,
            last_move_kind: row.last_move.clone(),
            last_ideas: row.last_ideas,
            open_questions: row.open_questions,
            held: None,
            held_label: if approved { None } else { row.held.clone() },
            doing: if row.live { row.doing.clone() } else { None },
            call_in_flight: false,
            explore_move: None,
            starting: false,
            has_record: true,
            doing_known: true,
            released_retry: None,
            released_label: if approved { row.held.clone() } else { None },
        }
    }
}

/// A session's status: its kind, its label (four words at most), the line that explains it with
/// every other wait after "; also ", and its tint.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub kind: Kind,
    pub label: String,
    pub explanation: String,
    pub tint: Tint,
}

/// One wait that holds: the kind it is when it is primary, and its label.
struct Wait {
    kind: Kind,
    label: &'static str,
}

impl Status {
    /// The status of a lobby row.
    pub fn of_summary(row: &SessionSummary) -> Status {
        Status::of(&Facts::of_summary(row))
    }

    /// The status of a session console: its latest snapshot under its phase.
    pub fn of_snapshot(snapshot: Option<&Snapshot>, phase: &Phase) -> Status {
        Status::of(&Facts::of_snapshot(snapshot, Link::of(phase)))
    }

    /// A start on its way to a live console.
    pub fn starting() -> Status {
        Status::of(&Facts {
            starting: true,
            ..Facts::default()
        })
    }

    pub fn of(f: &Facts) -> Status {
        let waits = waits(f);
        let kind = primary(f, &waits);
        let (label, explanation, tint) = words(&kind, f);
        let secondary: Vec<&str> = if actionable(&kind) {
            waits
                .iter()
                .filter(|w| w.kind != kind)
                .map(|w| w.label)
                .collect()
        } else {
            Vec::new()
        };
        Status {
            explanation: append(&secondary, &explanation),
            kind,
            label,
            tint,
        }
    }
}

/// Every wait that holds, in precedence order: a ceiling, paused, questions, held work, the
/// thought or pick wait.
fn waits(f: &Facts) -> Vec<Wait> {
    let mut waits = Vec::new();
    if let Some(reason) = ceiling_reason(f) {
        waits.push(Wait {
            kind: Kind::Ceiling { reason },
            label: "Spending limit",
        });
    }
    if f.paused {
        waits.push(Wait {
            kind: Kind::Paused,
            label: "Paused",
        });
    }
    if f.open_questions > 0 {
        waits.push(Wait {
            kind: Kind::WaitingAnswer {
                count: f.open_questions,
            },
            label: "Waiting for your answer",
        });
    }
    if f.held.is_none()
        && let Some(label) = f.held_label.as_deref().filter(|l| !l.is_empty())
    {
        waits.push(match retry_parts(label) {
            Some((unit, attempt)) => Wait {
                kind: Kind::RetryHeld { unit, attempt },
                label: "Retry held",
            },
            None => Wait {
                kind: Kind::WaitingApproval {
                    label: label.to_string(),
                },
                label: "Waiting for approval",
            },
        });
    }
    if let Some(held) = f.held.as_ref().filter(|h| !h.approved) {
        waits.push(if held.kind == "retry" {
            Wait {
                kind: Kind::RetryHeld {
                    unit: held.unit.clone().unwrap_or_else(|| "?".to_string()),
                    attempt: held.attempt.unwrap_or(0),
                },
                label: "Retry held",
            }
        } else {
            Wait {
                kind: Kind::WaitingApproval {
                    label: held.label(),
                },
                label: "Waiting for approval",
            }
        });
    }
    if f.awaiting_thought {
        waits.push(if f.last_move_kind.as_deref() == Some("ideas") {
            Wait {
                kind: Kind::WaitingPick {
                    count: f.last_ideas,
                },
                label: "Waiting for your pick",
            }
        } else {
            Wait {
                kind: Kind::WaitingThought,
                label: "Waiting for your thought",
            }
        });
    }
    waits
}

/// `retry of u-N (attempt k)` as `(u-N, k)`; `None` for any other held label.
fn retry_parts(label: &str) -> Option<(String, i64)> {
    let rest = label.strip_prefix("retry of ")?;
    let unit = rest.split_whitespace().next().unwrap_or("?").to_string();
    let digits: String = label
        .split_whitespace()
        .last()
        .unwrap_or("")
        .chars()
        .filter(char::is_ascii_digit)
        .collect();
    Some((unit, digits.parse().unwrap_or(0)))
}

/// A ceiling: stopped while a brain lives for it (it waits for extend), never the operator's
/// own close or an abandonment.
fn ceiling_reason(f: &Facts) -> Option<String> {
    (f.terminal.as_deref() == Some("stopped") && f.live && !closed_or_abandoned(f))
        .then(|| f.stop_reason.clone().unwrap_or_default())
}

fn closed_or_abandoned(f: &Facts) -> bool {
    matches!(f.stop_reason.as_deref(), Some("closed") | Some("abandoned"))
}

/// The precedence; the first match wins.
fn primary(f: &Facts, waits: &[Wait]) -> Kind {
    if f.starting {
        return Kind::Starting;
    }
    match f.stop_reason.as_deref() {
        Some("closed") => return Kind::Ended,
        Some("abandoned") => return Kind::Abandoned,
        _ => {}
    }
    let terminal = f.terminal.as_deref();
    if terminal == Some("interrupted") && !f.live {
        return Kind::Parked;
    }
    if matches!(terminal, Some("stopped") | Some("done")) {
        return match ceiling_reason(f) {
            Some(reason) => Kind::Ceiling { reason },
            None => Kind::Stopped {
                reason: f.stop_reason.clone().unwrap_or_default(),
            },
        };
    }
    // A session that never reached an end and has no brain: its kept `doing` claims nothing.
    if f.link == Link::NoBrain && f.has_record && terminal.is_none() {
        return Kind::BrainGone;
    }
    if let Link::Reconnecting(attempt) = f.link {
        return Kind::Reconnecting { attempt };
    }
    if !f.has_record {
        return Kind::NoBrain;
    }
    if let Some(wait) = waits.first() {
        return wait.kind.clone();
    }
    if let Some(doing) = &f.doing {
        return match doing.seat.as_str() {
            "worker" => match &doing.unit {
                Some(unit) if doing.attempt >= 2 => Kind::Retrying {
                    unit: unit.clone(),
                    attempt: doing.attempt,
                },
                Some(unit) => Kind::Working {
                    unit: unit.clone(),
                    attempt: doing.attempt,
                },
                None => Kind::Exploring {
                    move_id: f.explore_move.clone(),
                },
            },
            "reader" => Kind::Checking {
                unit: doing.unit.clone(),
            },
            "director" => Kind::Thinking,
            "describer" => Kind::Describing,
            _ => Kind::Busy,
        };
    }
    if let Some(retry) = &f.released_retry {
        return Kind::RetryQueued {
            unit: retry.unit.clone().unwrap_or_else(|| "?".to_string()),
            attempt: retry.attempt.unwrap_or(0),
        };
    }
    if let Some((unit, attempt)) = f.released_label.as_deref().and_then(retry_parts) {
        return Kind::RetryQueued { unit, attempt };
    }
    if f.call_in_flight {
        return Kind::Busy;
    }
    // Between calls only on the brain's own word that no call is in flight.
    if f.doing_known && f.live {
        return Kind::BetweenCalls;
    }
    Kind::Unknown
}

/// Kinds that the operator can act on: only these list their other waits.
fn actionable(kind: &Kind) -> bool {
    !matches!(
        kind,
        Kind::NoBrain
            | Kind::Starting
            | Kind::Parked
            | Kind::Ended
            | Kind::Abandoned
            | Kind::Stopped { .. }
            | Kind::BrainGone
            | Kind::Reconnecting { .. }
    )
}

fn attempt_text(attempt: i64) -> String {
    if attempt > 0 {
        attempt.to_string()
    } else {
        "?".to_string()
    }
}

/// The label, the explanation and the tint of a kind.
fn words(kind: &Kind, f: &Facts) -> (String, String, Tint) {
    let w =
        |label: &str, explanation: &str, tint| (label.to_string(), explanation.to_string(), tint);
    match kind {
        Kind::NoBrain => w(
            "No brain connected",
            "The lobby is unavailable; your draft stays here.",
            Tint::Grey,
        ),
        Kind::Starting => w(
            "Starting",
            "Start requested; waiting for the session console.",
            Tint::Grey,
        ),
        Kind::Thinking => w(
            "Thinking",
            "The thinker is choosing the next move.",
            Tint::Live,
        ),
        Kind::Working { unit, attempt } => (
            format!("Working on {unit}"),
            format!("Worker; attempt {attempt}."),
            Tint::Live,
        ),
        Kind::Exploring { move_id } => (
            move_id
                .as_ref()
                .map_or("Working".to_string(), |m| format!("Exploring {m}")),
            "A worker is trying this possibility in a clone.".to_string(),
            Tint::Live,
        ),
        Kind::Checking { unit } => (
            "Checking".to_string(),
            unit.as_ref()
                .map_or("The reader is checking.".to_string(), |u| {
                    format!("The reader is checking {u}.")
                }),
            Tint::Live,
        ),
        Kind::Describing => w(
            "Writing the summary",
            "The describer is writing what the session delivered.",
            Tint::Live,
        ),
        Kind::BetweenCalls => w("Between calls", "No model call is active now.", Tint::Live),
        Kind::WaitingPick { .. } => w(
            "Waiting for your pick",
            "Choose an idea or redirect with a thought.",
            Tint::Warning,
        ),
        Kind::WaitingThought => w(
            "Waiting for your thought",
            "Nothing further to pursue until your next thought.",
            Tint::Warning,
        ),
        Kind::WaitingAnswer { count } => (
            "Waiting for your answer".to_string(),
            if *count == 1 {
                "1 open question needs your answer.".to_string()
            } else {
                format!("{count} open questions need your answer.")
            },
            Tint::Warning,
        ),
        Kind::WaitingApproval { label } => (
            "Waiting for approval".to_string(),
            format!("Held: {label}."),
            Tint::Warning,
        ),
        Kind::RetryHeld { unit, attempt } => (
            "Retry held".to_string(),
            format!(
                "{unit} failed; approve attempt {} or redirect.",
                attempt_text(*attempt)
            ),
            Tint::Warning,
        ),
        Kind::Retrying { unit, attempt } => (
            format!("Retrying {unit}"),
            format!("Attempt {attempt} is running; the previous attempt failed."),
            Tint::Live,
        ),
        Kind::RetryQueued { unit, attempt } => (
            "Retry queued".to_string(),
            format!(
                "Retry of {unit}, attempt {}, has been released.",
                attempt_text(*attempt)
            ),
            Tint::Live,
        ),
        Kind::Busy => w(
            "Working",
            "A model call is in flight; the record does not name it.",
            Tint::Live,
        ),
        Kind::Paused => {
            let finishing = match &f.doing {
                Some(doing) => format!(" {} is finishing.", call_name(doing, f)),
                None if f.call_in_flight => " Current call is finishing.".to_string(),
                None => String::new(),
            };
            (
                "Paused".to_string(),
                format!("Resume to let the session continue.{finishing}"),
                Tint::Grey,
            )
        }
        Kind::Ceiling { reason } => (
            "Spending limit".to_string(),
            format!(
                "{}. Extend to continue.",
                if reason.is_empty() {
                    "The brain supplied no reason"
                } else {
                    reason
                }
            ),
            Tint::Warning,
        ),
        Kind::Parked => w("Parked", "Resume this session to continue.", Tint::Grey),
        Kind::Ended => w(
            "Ended",
            "You ended this session; its record remains readable.",
            Tint::Grey,
        ),
        Kind::Abandoned => w(
            "Abandoned",
            "This session was abandoned; its record remains readable.",
            Tint::Grey,
        ),
        Kind::Stopped { reason } => (
            "Stopped".to_string(),
            if reason.is_empty() {
                "The brain supplied no reason.".to_string()
            } else {
                reason.clone()
            },
            Tint::Grey,
        ),
        Kind::BrainGone => w(
            "Brain gone",
            "The session's brain disappeared; showing its last snapshot.",
            Tint::Critical,
        ),
        Kind::Reconnecting { .. } => w(
            "Reconnecting",
            "Waiting for a fresh snapshot; controls are unavailable.",
            Tint::Warning,
        ),
        Kind::Unknown => w(
            "Status unavailable",
            "The available record does not identify current activity.",
            Tint::Grey,
        ),
    }
}

/// The call that `doing` names, in words. It never invents a unit or a move.
fn call_name(doing: &Doing, f: &Facts) -> String {
    match doing.seat.as_str() {
        "worker" => match (&doing.unit, &f.explore_move) {
            (Some(unit), _) => format!("The worker call on {unit}"),
            (None, Some(m)) => format!("The explore call for {m}"),
            (None, None) => "The worker call".to_string(),
        },
        "director" => "The thinker call".to_string(),
        "reader" => doing
            .unit
            .as_ref()
            .map_or("The reader call".to_string(), |u| {
                format!("The reader call on {u}")
            }),
        "describer" => "The describer call".to_string(),
        _ => "The current call".to_string(),
    }
}

/// `explanation` with each other wait after "; also ", its first letter in lower case, and the
/// full stop kept at the end.
fn append(secondary: &[&str], explanation: &str) -> String {
    if secondary.is_empty() {
        return explanation.to_string();
    }
    let base = explanation.strip_suffix('.').unwrap_or(explanation);
    let also: Vec<String> = secondary
        .iter()
        .map(|label| {
            let mut chars = label.chars();
            match chars.next() {
                Some(first) => first.to_lowercase().chain(chars).collect(),
                None => String::new(),
            }
        })
        .collect();
    format!("{base}; also {}.", also.join(", "))
}

#[cfg(test)]
#[path = "status_tests.rs"]
mod tests;
