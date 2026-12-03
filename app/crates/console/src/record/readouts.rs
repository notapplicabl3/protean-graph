//! The session page's readouts, ported from the Swift app's `RecordReadouts.swift`,
//! `Readouts.swift` and `AllowanceText`: Spend's lines (the counted spend against the allowance,
//! the total, the reader, the connectors' orders, the allowance's parts and the accrual), the
//! ticks text, the elapsed call time, and the Connection segment's lines. Presentation only.

use crate::models::{Ceilings, Snapshot};
use crate::record::clock;
use crate::record::usd;
use crate::session::Phase;

/// The spend every allowance comparison reads: `counted_usd` when the brain publishes it (the
/// reader's spend is left out), else the booked total from an older brain.
pub fn counted_spend(snapshot: &Snapshot) -> f64 {
    snapshot
        .ceilings
        .as_ref()
        .and_then(|c| c.counted_usd)
        .unwrap_or(snapshot.cost_usd)
}

/// The session's spend figures under one definition: the counted spend against the allowance,
/// and the booked total (the reader included) apart. An estimate counts unless its seat is the
/// reader's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpendFigures {
    pub counted_usd: f64,
    /// The booked total, the reader included (`cost_usd`).
    pub total_usd: f64,
    /// What the reader spent of its own budget; `None` from a brain that publishes none.
    pub reader_usd: Option<f64>,
    pub allowance_usd: Option<f64>,
    /// The call in flight, priced; `None` with none.
    pub estimate_usd: Option<f64>,
    pub estimate_seat: Option<String>,
    /// Some live usage was left out: the figure is only a lower bound.
    pub estimate_partial: bool,
}

impl SpendFigures {
    pub fn of(snapshot: &Snapshot) -> SpendFigures {
        let ceilings = snapshot.ceilings.as_ref();
        SpendFigures {
            counted_usd: counted_spend(snapshot),
            total_usd: snapshot.cost_usd,
            reader_usd: ceilings.and_then(|c| c.reader_usd),
            allowance_usd: ceilings.and_then(|c| c.allowance_usd),
            ..SpendFigures::default()
        }
    }

    /// The estimate that counts toward the allowance: none for a reader call.
    pub fn counted_estimate_usd(&self) -> Option<f64> {
        if self.estimate_seat.as_deref() == Some("reader") {
            None
        } else {
            self.estimate_usd
        }
    }

    pub fn counted_with_estimate_usd(&self) -> f64 {
        self.counted_usd + self.counted_estimate_usd().unwrap_or(0.0)
    }

    /// The counted spend, with its estimate, as a part of the allowance; `None` without an
    /// allowance above zero.
    pub fn fraction_of_allowance(&self) -> Option<f64> {
        self.allowance_usd
            .filter(|a| *a > 0.0)
            .map(|a| self.counted_with_estimate_usd() / a)
    }

    /// `$6.42* of $27.10`: the counted figure.
    pub fn text(&self) -> SpendText {
        SpendText::new(
            self.counted_usd,
            self.counted_estimate_usd(),
            self.allowance_usd,
            self.estimate_partial && self.estimate_seat.as_deref() != Some("reader"),
        )
    }

    /// `$1.60 total`, with a star while an estimate is in it.
    pub fn total_text(&self) -> String {
        format!(
            "{}{}{} total",
            if self.estimate_partial { "≥ " } else { "" },
            usd(self.total_usd + self.estimate_usd.unwrap_or(0.0)),
            if self.estimate_usd.is_none() && !self.estimate_partial {
                ""
            } else {
                "*"
            }
        )
    }
}

/// The spent figure and the allowance as text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpendText {
    /// `$6.42*`, or `$6.40` with no estimate.
    pub spent: String,
    /// `$27.10`; `None` when the ceilings carry no `allowance_usd`.
    pub allowance: Option<String>,
}

impl SpendText {
    pub fn new(
        cost: f64,
        estimate: Option<f64>,
        allowance: Option<f64>,
        partial: bool,
    ) -> SpendText {
        SpendText {
            spent: format!(
                "{}{}{}",
                if partial { "≥ " } else { "" },
                usd(cost + estimate.unwrap_or(0.0)),
                if estimate.is_none() && !partial {
                    ""
                } else {
                    "*"
                }
            ),
            allowance: allowance.map(usd),
        }
    }

    /// `$6.42* of $27.10`, or `Allowance unavailable`.
    pub fn text(&self) -> String {
        match &self.allowance {
            Some(a) => format!("{} of {a}", self.spent),
            None => "Allowance unavailable".to_string(),
        }
    }
}

/// The warning level of the counted spend against the allowance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpendLevel {
    Normal,
    /// At or past 80% of the allowance.
    Near,
    /// At or past the allowance.
    Over,
}

impl SpendLevel {
    pub fn of(fraction: Option<f64>) -> SpendLevel {
        match fraction {
            Some(f) if f >= 1.0 => SpendLevel::Over,
            Some(f) if f >= 0.8 => SpendLevel::Near,
            _ => SpendLevel::Normal,
        }
    }
}

/// The Spend button and its lines. Every comparison with the allowance reads the counted spend;
/// the total, the reader and the connectors' orders are their own lines, never compared with it.
#[derive(Clone, Debug, PartialEq)]
pub struct SpendDetails {
    /// `$6.42* of $27.10`, or `$6.42*` without an allowance.
    pub headline: String,
    /// `Counted $6.42* of the $27.10 allowance`, or `Counted $6.42* · allowance unavailable`.
    pub counted: String,
    /// `Total $7.10* · the reader included`.
    pub total: String,
    /// `Reader $0.68 of $7.00 · booked, not counted`; `None` without the reader's budget.
    pub reader: Option<String>,
    /// `Connector orders $2.40 · booked, not counted`: the connectors' cost figure, which the
    /// total holds; `None` while it is not above zero, and from a brain that gives none.
    pub connectors: Option<String>,
    /// The allowance's parts and the accrual (`AllowanceText`); `None` without an allowance.
    pub parts: Option<String>,
    pub active: Option<String>,
    pub fraction: Option<f64>,
    pub level: SpendLevel,
    /// The call in flight is in the figures as an estimate (the star).
    pub estimated: bool,
}

impl SpendDetails {
    pub fn new(figures: &SpendFigures, ceilings: Option<&Ceilings>) -> SpendDetails {
        let text = figures.text();
        let total = figures.total_text();
        let allowance = ceilings.and_then(AllowanceText::of);
        let fraction = figures.fraction_of_allowance();
        SpendDetails {
            headline: match &text.allowance {
                Some(a) => format!("{} of {a}", text.spent),
                None => text.spent.clone(),
            },
            counted: match &text.allowance {
                Some(a) => format!("Counted {} of the {a} allowance", text.spent),
                None => format!("Counted {} · allowance unavailable", text.spent),
            },
            total: format!(
                "Total {} · the reader included",
                total.strip_suffix(" total").unwrap_or(&total)
            ),
            reader: ceilings.and_then(|c| c.reader_max_usd).map(|max| {
                format!(
                    "Reader {} of {} · booked, not counted",
                    usd(figures.reader_usd.unwrap_or(0.0)),
                    usd(max)
                )
            }),
            connectors: ceilings
                .and_then(|c| c.connectors_usd.0)
                .filter(|v| *v > 0.0)
                .map(|v| format!("Connector orders {} · booked, not counted", usd(v))),
            parts: allowance.as_ref().map(|a| a.parts.clone()),
            active: allowance.map(|a| a.active),
            fraction,
            level: SpendLevel::of(fraction),
            estimated: figures.estimate_usd.is_some(),
        }
    }

    /// The details of a snapshot with no call in flight.
    pub fn of(snapshot: &Snapshot) -> SpendDetails {
        SpendDetails::new(&SpendFigures::of(snapshot), snapshot.ceilings.as_ref())
    }
}

/// The allowance's parts as the wire states them: the base is `max_usd` less `extra_usd`, the
/// extensions `extra_usd`, the accrual `accrued_usd`, the allowance `allowance_usd`; nothing is
/// summed or accrued here. `None` without an `allowance_usd`.
#[derive(Clone, Debug, PartialEq)]
pub struct AllowanceText {
    pub base_usd: f64,
    /// `Base $25.00 · Extensions $0.00 · Accrued $0.80 · Allowance $25.80`.
    pub parts: String,
    /// `Active time 2m 24s · thinking, working and checking accrue; waiting for you never does`.
    pub active: String,
    /// `Reader $0.50 of $7.00 · booked, never counted toward the allowance`; `None` from a brain
    /// before the reader's own budget.
    pub reader: Option<String>,
}

impl AllowanceText {
    pub fn of(c: &Ceilings) -> Option<AllowanceText> {
        let allowance = c.allowance_usd?;
        let base_usd = c.max_usd - c.extra_usd;
        Some(AllowanceText {
            base_usd,
            parts: format!(
                "Base {} · Extensions {} · Accrued {} · Allowance {}",
                usd(base_usd),
                usd(c.extra_usd),
                c.accrued_usd.map_or("–".to_string(), usd),
                usd(allowance)
            ),
            active: format!(
                "Active time {} · thinking, working and checking accrue; waiting for you never does",
                c.active_seconds.map_or("–".to_string(), clock::duration)
            ),
            reader: c.reader_max_usd.map(|max| {
                format!(
                    "Reader {} of {} · booked, never counted toward the allowance",
                    usd(c.reader_usd.unwrap_or(0.0)),
                    usd(max)
                )
            }),
        })
    }
}

/// The ticks readout: `3 ticks completed / 30 limit`, from `tick` and `max_ticks`; the count
/// alone without ceilings. Never a percentage.
pub fn ticks_text(tick: i64, max_ticks: Option<i64>) -> String {
    let done = format!(
        "{tick} {} completed",
        if tick == 1 { "tick" } else { "ticks" }
    );
    match max_ticks {
        Some(max) => format!("{done} / {max} limit"),
        None => done,
    }
}

/// The snapshot's ticks readout.
pub fn snapshot_ticks(snapshot: &Snapshot) -> String {
    ticks_text(
        snapshot.tick,
        snapshot.ceilings.as_ref().map(|c| c.max_ticks),
    )
}

/// How long the call in flight has run, from `doing.since`: `None` when the start is missing or
/// unreadable, or later than `now` by more than five seconds (a clock that cannot be trusted).
pub fn call_elapsed(since: Option<&str>, now: f64) -> Option<f64> {
    const SKEW: f64 = 5.0;
    let start = clock::unix(since?)?;
    let seconds = now - start;
    (seconds >= -SKEW).then_some(seconds.max(0.0))
}

/// `2m 14s`; `None` when `call_elapsed` is.
pub fn call_text(since: Option<&str>, now: f64) -> Option<String> {
    call_elapsed(since, now).map(clock::duration)
}

/// The connection's health, read from the session's phase and errors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Health {
    /// Not attached yet, no snapshot confirmed.
    NotAttached,
    /// Attached; the latest snapshot request worked.
    Live,
    /// Attached, but the latest `GET /snapshot` failed: the snapshot shown can be older.
    RefreshFailed { reason: String },
    /// The stream is lost and the client retries; the last snapshot stays.
    Reconnecting { attempt: u32, reason: String },
    /// No live brain serves the session; the last snapshot is a record.
    Disconnected { reason: String },
}

impl Health {
    /// The health of a session console in `phase`, with its `refresh_error` and
    /// `connection_error`.
    pub fn of(
        phase: &Phase,
        refresh_error: Option<&str>,
        connection_error: Option<&str>,
    ) -> Health {
        match phase {
            Phase::Attached { .. } => match refresh_error {
                Some(reason) => Health::RefreshFailed {
                    reason: reason.to_string(),
                },
                None => Health::Live,
            },
            Phase::Connecting { attempt: 0, .. } => Health::NotAttached,
            Phase::Connecting { attempt, .. } | Phase::Reconnecting { attempt, .. } => {
                Health::Reconnecting {
                    attempt: *attempt,
                    reason: connection_error.unwrap_or("the stream dropped").to_string(),
                }
            }
            Phase::NoBrain { reason, .. } => Health::Disconnected {
                reason: reason.clone(),
            },
            Phase::Ended { .. } => Health::Disconnected {
                reason: "the run ended".to_string(),
            },
        }
    }
}

/// Where a failure came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureSource {
    /// The stream ended or did not open.
    Stream,
    /// A `GET /snapshot` failed or did not decode.
    Refresh,
}

/// The latest failure, kept after recovery as a record.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub source: FailureSource,
    pub reason: String,
    /// Seconds since the Unix epoch.
    pub at: f64,
}

/// The connection as facts. Every time is in seconds since the Unix epoch.
#[derive(Clone, Debug, PartialEq)]
pub struct ConnectionFacts {
    pub health: Health,
    /// When the latest snapshot was applied.
    pub last_snapshot_at: Option<f64>,
    /// When the console attached to this session: the start of "since attach".
    pub attached_at: Option<f64>,
    /// When the stream last reopened to the same session.
    pub reattached_at: Option<f64>,
    pub last_failure: Option<Failure>,
    /// When the next reconnect attempt is due.
    pub next_retry_at: Option<f64>,
}

impl Default for ConnectionFacts {
    fn default() -> ConnectionFacts {
        ConnectionFacts {
            health: Health::NotAttached,
            last_snapshot_at: None,
            attached_at: None,
            reattached_at: None,
            last_failure: None,
            next_retry_at: None,
        }
    }
}

/// How the connection comes back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recovery {
    NotNeeded,
    /// The client retries by itself.
    Automatic,
    /// No brain to retry against: the client attaches once a console appears.
    WaitingForBrain,
}

impl ConnectionFacts {
    pub fn recovery(&self) -> Recovery {
        match self.health {
            Health::NotAttached | Health::Live => Recovery::NotNeeded,
            Health::RefreshFailed { .. } | Health::Reconnecting { .. } => Recovery::Automatic,
            Health::Disconnected { .. } => Recovery::WaitingForBrain,
        }
    }
}

/// One labelled line of the Connection segment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectionLine {
    pub label: &'static str,
    pub value: String,
}

/// The Connection segment: the headline, the lines, and what the logs' rows cover. A live socket
/// is never shown as proof of progress.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectionText {
    pub headline: String,
    pub lines: Vec<ConnectionLine>,
    /// `Since attach at 14:03:07`, `Not attached`, or a record's words.
    pub coverage: String,
}

impl ConnectionText {
    /// `historical`: a record from the lobby, which never attaches. `offset` is the local zone's
    /// offset from UTC in seconds, for the clock times.
    pub fn new(
        facts: &ConnectionFacts,
        last_line_at: Option<f64>,
        historical: bool,
        now: f64,
        offset: i32,
    ) -> ConnectionText {
        if historical {
            return ConnectionText {
                headline: "Read-only record from the lobby: no stream is attached.".to_string(),
                lines: Vec::new(),
                coverage:
                    "No stream for a record: the rows show what this window received while attached"
                        .to_string(),
            };
        }
        let at = |t: f64| clock::clock_at(t, offset);
        let ago = |t: f64| clock::ago(t, now);
        let headline = match &facts.health {
            Health::NotAttached => "Not attached.".to_string(),
            Health::Live => "Live: the latest snapshot request worked.".to_string(),
            Health::RefreshFailed { reason } => sentence(&format!(
                "Refresh failed: the snapshot shown can be older than the brain's. {reason}"
            )),
            Health::Reconnecting { attempt, reason } => {
                sentence(&format!("Reconnecting, attempt {attempt}: {reason}"))
            }
            Health::Disconnected { reason } => sentence(&format!("Disconnected: {reason}")),
        };
        let mut lines = Vec::new();
        let mut line =
            |label: &'static str, value: String| lines.push(ConnectionLine { label, value });
        line(
            "Last snapshot",
            facts.last_snapshot_at.map_or("None yet".to_string(), |t| {
                format!("{} · {}", at(t), ago(t))
            }),
        );
        if let Some(t) = facts.attached_at {
            line("Attached", at(t));
        }
        if let Some(t) = facts.reattached_at {
            line(
                "Stream reopened",
                format!("{} · events between are not shown", at(t)),
            );
        }
        if let Some(t) = last_line_at {
            line(
                "Last stream line",
                format!("{} · {} · a line is no proof of progress", at(t), ago(t)),
            );
        }
        if let Some(f) = &facts.last_failure {
            let source = match f.source {
                FailureSource::Stream => "stream",
                FailureSource::Refresh => "refresh",
            };
            line(
                "Last failure",
                format!("{source} at {}: {}", at(f.at), f.reason),
            );
        }
        if let Some(t) = facts.next_retry_at {
            let wait = (t - now).max(0.0);
            line(
                "Next retry",
                if wait < 0.5 {
                    "now".to_string()
                } else {
                    format!("in {}", clock::duration(wait))
                },
            );
        }
        match facts.recovery() {
            Recovery::NotNeeded => {}
            Recovery::Automatic => line(
                "Recovery",
                "Automatic: the client retries by itself".to_string(),
            ),
            Recovery::WaitingForBrain => line(
                "Recovery",
                "Waiting for a brain: the window attaches when a console appears".to_string(),
            ),
        }
        ConnectionText {
            headline,
            lines,
            coverage: facts.attached_at.map_or("Not attached".to_string(), |t| {
                format!("Since attach at {}", at(t))
            }),
        }
    }
}

/// `text` with a full stop at its end, unless it ends with one already, or with `!` or `?`.
fn sentence(text: &str) -> String {
    if text.is_empty() || text.ends_with(['.', '!', '?']) {
        text.to_string()
    } else {
        format!("{text}.")
    }
}

#[cfg(test)]
#[path = "readouts_tests.rs"]
mod tests;
