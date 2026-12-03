//! One session console as an explicit state machine. `Phase` is the connection's mode, one
//! variant per mode, each with only the data valid in it. `apply` is the one transition: it takes
//! an event and returns the IO to do as `Effect`s, and it performs none of it. The driver (or the
//! app) carries the effects out and feeds the results back as events.
//!
//! The rules: a snapshot line replaces the state whole. A non-transcript line asks for one
//! coalesced `GET /snapshot`, and a fetch that started before a newer stream snapshot is
//! discarded. Transcript lines go to a bounded buffer. When the stream ends, the console file is
//! read again: gone, or its pid dead, is `Ended` with the last snapshot kept; still live is
//! `Reconnecting`, with a bounded delay and a gap marker in the events. `NoBrain` and `Ended`
//! look for a console file, and attach by themselves when one appears.
//!
//! The presses live in `session_presses.rs` (with Restart session's state, `restart.rs`); the
//! reads on request (a document through `/file`,
//! a history page through `/history`) in `session_reads.rs`.

use crate::brain::{BrainRoot, ConsoleEndpoint, ConsoleLookup};
use crate::controls::{Answered, Cleared, Confirmation, Pending, Press, PressId};
use crate::models::{Event, HistoryCursor, HistoryPage, HistorySource, Snapshot};
use crate::reads::{DocumentKey, DocumentState, Documents, Generation};
use crate::restart::Restart;
use crate::wire::{BrainError, StreamLine};
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

#[path = "session_presses.rs"]
mod presses;
#[path = "session_reads.rs"]
mod reads;

/// How many items `events` keeps; the oldest go first.
pub const EVENT_CAPACITY: usize = 10_000;
/// How many lines `transcript` keeps; the oldest go first.
pub const TRANSCRIPT_CAPACITY: usize = 2_000;

/// A fencing token: the state that started a request keeps it, and the answer carries it back.
/// An answer whose attempt the state no longer holds changes nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Attempt(pub u32);

/// The waits between reconnect attempts, and the no-brain poll.
#[derive(Clone, Debug, PartialEq)]
pub struct Timing {
    /// The delay before each reconnect attempt; the last one repeats.
    pub backoff: Vec<Duration>,
    /// How often `NoBrain` and `Ended` read the console file.
    pub poll: Duration,
}

impl Default for Timing {
    fn default() -> Timing {
        let ms = Duration::from_millis;
        Timing {
            backoff: vec![ms(100), ms(250), ms(500), ms(1000), ms(2000)],
            poll: ms(1000),
        }
    }
}

impl Timing {
    /// The delay before reconnect `attempt` (from 1).
    pub fn delay(&self, attempt: u32) -> Duration {
        let index = (attempt.max(1) as usize - 1).min(self.backoff.len().saturating_sub(1));
        self.backoff
            .get(index)
            .copied()
            .unwrap_or(Duration::from_secs(1))
    }
}

/// The connection's mode.
#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    /// No live brain serves the session that `state/current` names. The session reads the
    /// console file on a poll and attaches when one appears.
    NoBrain {
        task: Option<String>,
        resume_command: String,
        reason: String,
        wait: Wait,
    },
    /// Reading the console file, or opening the stream. `attempt` is 0 for a first attach, and the
    /// reconnect attempt otherwise.
    Connecting { attempt: u32, step: Connect },
    /// The stream is open and its first snapshot landed.
    Attached {
        endpoint: ConsoleEndpoint,
        stream: Attempt,
        snapshots: u64,
        fetch: Fetch,
    },
    /// The stream dropped while the brain lives. A reconnect starts at `due`. Every press is off.
    Reconnecting { attempt: u32, due: Instant },
    /// The run ended: no live brain serves the session. The last snapshot stays. The session
    /// reads the console file on a poll and attaches again when one appears (a resume).
    Ended {
        task: Option<String>,
        resume_command: String,
        wait: Wait,
    },
}

/// A poll that waits for its time, or reads the console file now.
#[derive(Clone, Debug, PartialEq)]
pub enum Wait {
    Due(Instant),
    Reading(Attempt),
}

/// The two steps of a connect.
#[derive(Clone, Debug, PartialEq)]
pub enum Connect {
    /// The console file is being read.
    Reading(Attempt),
    /// The stream is opening; no snapshot has landed on it yet.
    Opening {
        endpoint: ConsoleEndpoint,
        stream: Attempt,
    },
}

/// The one `GET /snapshot` at a time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fetch {
    Idle,
    /// `seen` is the stream's snapshot count when the fetch started. `again` asks for one more
    /// fetch when this one lands.
    InFlight {
        ticket: Attempt,
        seen: u64,
        again: bool,
    },
}

/// One item of the events drawer. The transcript never appears here.
#[derive(Clone, Debug, PartialEq)]
pub enum EventItem {
    Event(Event),
    /// A stream line that is not one the client reads, as its text.
    Raw(String),
    /// The stream dropped: events between the two snapshots are not shown.
    Gap(String),
    /// The run ended: no live brain serves the session.
    Ended(String),
}

/// What happened, fed back into `apply`.
#[derive(Clone, Debug, PartialEq)]
pub enum SessionEvent {
    /// The answer to `Effect::ReadConsoleFile`.
    ConsoleRead {
        read: Attempt,
        lookup: ConsoleLookup,
        now: Instant,
    },
    /// One line of the stream `stream`.
    Line { stream: Attempt, line: StreamLine },
    /// The stream `stream` ended or did not open. `lookup` is the console file read after it.
    StreamEnded {
        stream: Attempt,
        reason: String,
        lookup: ConsoleLookup,
        now: Instant,
    },
    /// The answer to `Effect::FetchSnapshot`.
    Fetched {
        ticket: Attempt,
        result: Result<Box<Snapshot>, BrainError>,
    },
    /// The answer to `Effect::Send`.
    PressAnswered {
        id: PressId,
        result: Result<Event, BrainError>,
    },
    /// A timer from `Effect::WakeAt` came due.
    Wake { now: Instant },
    /// The answer to `Effect::FetchDocument`.
    Document {
        key: DocumentKey,
        generation: Generation,
        state: DocumentState,
    },
    /// The answer to `Effect::FetchHistory`.
    History {
        ticket: Attempt,
        source: HistorySource,
        result: Result<HistoryPage, BrainError>,
    },
}

/// The IO a transition asks for.
#[derive(Debug, PartialEq)]
pub enum Effect {
    /// Read `state/current`, its `console.json` and the pid; answer with `ConsoleRead`.
    ReadConsoleFile { read: Attempt },
    /// Open `GET /stream`; answer with `Line` for each line, then `StreamEnded`.
    OpenStream {
        endpoint: ConsoleEndpoint,
        stream: Attempt,
    },
    /// `GET /snapshot`; answer with `Fetched`.
    FetchSnapshot {
        endpoint: ConsoleEndpoint,
        ticket: Attempt,
    },
    /// Send one cleared press; answer with `PressAnswered`.
    Send {
        endpoint: ConsoleEndpoint,
        id: PressId,
        press: Cleared,
    },
    /// Feed `Wake` back at this time.
    WakeAt(Instant),
    /// `GET /file?branch=&path=` for `key`; answer with `Document`.
    FetchDocument {
        endpoint: ConsoleEndpoint,
        key: DocumentKey,
        generation: Generation,
    },
    /// `GET /history?source=`; answer with `History`.
    FetchHistory {
        endpoint: ConsoleEndpoint,
        ticket: Attempt,
        source: HistorySource,
        cursor: HistoryCursor,
        limit: Option<u16>,
    },
}

/// What a press did at once.
#[derive(Debug, PartialEq)]
pub enum PressStep {
    /// The press goes out with these effects; its answer arrives as `PressAnswered`.
    Sent { id: PressId, effects: Vec<Effect> },
    /// Nothing was sent: the operator must confirm first.
    Confirm(Confirmation),
    /// Nothing was sent, and why.
    NotSent(String),
}

/// One session console's state.
#[derive(Debug)]
pub struct Session {
    phase: Phase,
    snapshot: Option<Snapshot>,
    /// How many snapshots replaced the state: a higher count is a newer snapshot.
    snapshot_count: u64,
    events: VecDeque<EventItem>,
    events_dropped: u64,
    transcript: VecDeque<Value>,
    transcript_dropped: u64,
    /// The think composer's text. Only the brain's `200` for a think that sent exactly this text
    /// clears it.
    pub draft: String,
    pending: Vec<Pending>,
    last_answer: Option<Answered>,
    confirmation: Option<Confirmation>,
    extend_awaits_snapshot: bool,
    refresh_error: Option<String>,
    connection_error: Option<String>,
    resume_command: String,
    timing: Timing,
    seq: u32,
    presses: u64,
    /// The documents fetched through `/file`, until the session detaches.
    documents: Documents,
    /// The latest history page of each source, until the session detaches.
    history: HashMap<HistorySource, Result<HistoryPage, String>>,
    /// The ticket of the history request in flight for each source.
    history_wanted: HashMap<HistorySource, Attempt>,
    /// Restart session, from its confirmed Stop to the lobby's answer to its resume.
    restart: Restart,
}

impl Session {
    /// A session for `root`, and the effects that start it.
    pub fn new(root: &BrainRoot) -> (Session, Vec<Effect>) {
        Session::with_timing(root, Timing::default())
    }

    pub fn with_timing(root: &BrainRoot, timing: Timing) -> (Session, Vec<Effect>) {
        let read = Attempt(1);
        let session = Session {
            phase: Phase::Connecting {
                attempt: 0,
                step: Connect::Reading(read),
            },
            snapshot: None,
            snapshot_count: 0,
            events: VecDeque::new(),
            events_dropped: 0,
            transcript: VecDeque::new(),
            transcript_dropped: 0,
            draft: String::new(),
            pending: Vec::new(),
            last_answer: None,
            confirmation: None,
            extend_awaits_snapshot: false,
            refresh_error: None,
            connection_error: None,
            resume_command: root.resume_command(),
            timing,
            seq: read.0,
            presses: 0,
            documents: Documents::default(),
            history: HashMap::new(),
            history_wanted: HashMap::new(),
            restart: Restart::Idle,
        };
        (session, vec![Effect::ReadConsoleFile { read }])
    }

    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    /// The latest snapshot, the only state shown. It stays when the run ends.
    pub fn snapshot(&self) -> Option<&Snapshot> {
        self.snapshot.as_ref()
    }

    /// How many snapshots this session took, from the stream or a fetch: one with a higher count
    /// came later.
    pub fn snapshot_count(&self) -> u64 {
        self.snapshot_count
    }

    pub fn events(&self) -> &VecDeque<EventItem> {
        &self.events
    }

    /// Items removed, oldest first, to keep `events` within `EVENT_CAPACITY`.
    pub fn events_dropped(&self) -> u64 {
        self.events_dropped
    }

    /// The editor's transcript lines, whole.
    pub fn transcript(&self) -> &VecDeque<Value> {
        &self.transcript
    }

    pub fn transcript_dropped(&self) -> u64 {
        self.transcript_dropped
    }

    /// Presses sent and not yet answered.
    pub fn pending(&self) -> &[Pending] {
        &self.pending
    }

    /// The brain's answer to the latest press of the current session.
    pub fn last_answer(&self) -> Option<&Answered> {
        self.last_answer.as_ref()
    }

    /// The confirmation waiting for the operator, if any.
    pub fn confirmation(&self) -> Option<&Confirmation> {
        self.confirmation.as_ref()
    }

    /// Why the latest `GET /snapshot` failed: the snapshot shown can be older than the brain's
    /// state. `None` once a snapshot lands.
    pub fn refresh_error(&self) -> Option<&str> {
        self.refresh_error.as_deref()
    }

    /// Why the stream dropped or could not open, while a reconnect is due or in progress: the
    /// brain's own `error` text on a refusal, else the transport's words. `None` once a stream is
    /// attached, and once the run is known to have ended.
    pub fn connection_error(&self) -> Option<&str> {
        self.connection_error.as_deref()
    }

    fn next_attempt(&mut self) -> Attempt {
        self.seq = self.seq.wrapping_add(1);
        Attempt(self.seq)
    }

    // The transitions.

    /// The one transition. It performs no IO.
    pub fn apply(&mut self, event: SessionEvent) -> Vec<Effect> {
        match event {
            SessionEvent::ConsoleRead { read, lookup, now } => self.console_read(read, lookup, now),
            SessionEvent::Line { stream, line } => self.line(stream, line),
            SessionEvent::StreamEnded {
                stream,
                reason,
                lookup,
                now,
            } => self.stream_ended(stream, &reason, lookup, now),
            SessionEvent::Fetched { ticket, result } => self.fetched(ticket, result),
            SessionEvent::PressAnswered { id, result } => self.press_answered(id, result),
            SessionEvent::Wake { now } => self.wake(now),
            SessionEvent::Document {
                key,
                generation,
                state,
            } => {
                self.documents.answer(key, generation, state);
                Vec::new()
            }
            SessionEvent::History {
                ticket,
                source,
                result,
            } => self.history_fetched(ticket, source, result),
        }
    }

    fn console_read(&mut self, read: Attempt, lookup: ConsoleLookup, now: Instant) -> Vec<Effect> {
        let attempt = match &self.phase {
            Phase::Connecting {
                attempt,
                step: Connect::Reading(a),
            } if *a == read => *attempt,
            Phase::NoBrain {
                wait: Wait::Reading(a),
                ..
            }
            | Phase::Ended {
                wait: Wait::Reading(a),
                ..
            } if *a == read => 0,
            _ => return Vec::new(),
        };
        match lookup {
            ConsoleLookup::Live(endpoint) => {
                let stream = self.next_attempt();
                self.phase = Phase::Connecting {
                    attempt,
                    step: Connect::Opening {
                        endpoint: endpoint.clone(),
                        stream,
                    },
                };
                vec![Effect::OpenStream { endpoint, stream }]
            }
            lookup => {
                let (task, reason) = gone(&lookup);
                // A reconnect found the brain gone: the run ended.
                if attempt > 0 && self.snapshot.is_some() {
                    self.push_event(EventItem::Ended(ended_text(
                        task.as_deref(),
                        self.snapshot.as_ref(),
                    )));
                }
                self.enter_gone(task, reason, now)
            }
        }
    }

    /// No live brain: `Ended` once the session had a snapshot, `NoBrain` before.
    fn enter_gone(&mut self, task: Option<String>, reason: String, now: Instant) -> Vec<Effect> {
        let due = now + self.timing.poll;
        let resume_command = self.resume_command.clone();
        self.confirmation = None;
        self.connection_error = None;
        self.drop_reads();
        self.phase = if self.snapshot.is_some() {
            Phase::Ended {
                task,
                resume_command,
                wait: Wait::Due(due),
            }
        } else {
            Phase::NoBrain {
                task,
                resume_command,
                reason,
                wait: Wait::Due(due),
            }
        };
        vec![Effect::WakeAt(due)]
    }

    fn line(&mut self, stream: Attempt, line: StreamLine) -> Vec<Effect> {
        match &self.phase {
            Phase::Connecting {
                step:
                    Connect::Opening {
                        endpoint,
                        stream: s,
                    },
                ..
            } if *s == stream => {
                let endpoint = endpoint.clone();
                match line {
                    StreamLine::Snapshot(snapshot) => {
                        self.replace(*snapshot);
                        self.connection_error = None;
                        self.phase = Phase::Attached {
                            endpoint,
                            stream,
                            snapshots: 1,
                            fetch: Fetch::Idle,
                        };
                    }
                    other => self.record(other),
                }
                Vec::new()
            }
            Phase::Attached { stream: s, .. } if *s == stream => match line {
                StreamLine::Snapshot(snapshot) => {
                    self.replace(*snapshot);
                    if let Phase::Attached { snapshots, .. } = &mut self.phase {
                        *snapshots += 1;
                    }
                    Vec::new()
                }
                StreamLine::Transcript(value) => {
                    self.push_transcript(value);
                    Vec::new()
                }
                other => {
                    self.record(other);
                    self.request_fetch()
                }
            },
            _ => Vec::new(),
        }
    }

    /// A non-snapshot line into the drawers.
    fn record(&mut self, line: StreamLine) {
        match line {
            StreamLine::Snapshot(_) => {}
            StreamLine::Log(event) => self.push_event(EventItem::Event(event)),
            StreamLine::Raw(text) => self.push_event(EventItem::Raw(text)),
            StreamLine::Transcript(value) => self.push_transcript(value),
        }
    }

    /// One `GET /snapshot`, coalesced: while one is in flight, the next waits for it.
    fn request_fetch(&mut self) -> Vec<Effect> {
        let ticket = Attempt(self.seq.wrapping_add(1));
        let Phase::Attached {
            endpoint,
            snapshots,
            fetch,
            ..
        } = &mut self.phase
        else {
            return Vec::new();
        };
        match fetch {
            Fetch::InFlight { again, .. } => {
                *again = true;
                Vec::new()
            }
            Fetch::Idle => {
                *fetch = Fetch::InFlight {
                    ticket,
                    seen: *snapshots,
                    again: false,
                };
                let endpoint = endpoint.clone();
                self.seq = ticket.0;
                vec![Effect::FetchSnapshot { endpoint, ticket }]
            }
        }
    }

    fn fetched(
        &mut self,
        ticket: Attempt,
        result: Result<Box<Snapshot>, BrainError>,
    ) -> Vec<Effect> {
        let Phase::Attached {
            snapshots, fetch, ..
        } = &mut self.phase
        else {
            return Vec::new();
        };
        let Fetch::InFlight {
            ticket: t,
            seen,
            again,
        } = *fetch
        else {
            return Vec::new();
        };
        if t != ticket {
            return Vec::new();
        }
        let current = *snapshots;
        *fetch = Fetch::Idle;
        match result {
            // A fetch that started before a newer stream snapshot is older than the state.
            // Its answer, a snapshot or an error, says nothing about the state shown now.
            Ok(_) | Err(_) if seen != current => {}
            Ok(snapshot) => self.replace(*snapshot),
            Err(error) => self.refresh_error = Some(error.to_string()),
        }
        if again {
            self.request_fetch()
        } else {
            Vec::new()
        }
    }

    fn stream_ended(
        &mut self,
        stream: Attempt,
        reason: &str,
        lookup: ConsoleLookup,
        now: Instant,
    ) -> Vec<Effect> {
        let (attempt, was_attached) = match &self.phase {
            Phase::Connecting {
                attempt,
                step: Connect::Opening { stream: s, .. },
            } if *s == stream => (*attempt, false),
            Phase::Attached { stream: s, .. } if *s == stream => (0, true),
            _ => return Vec::new(),
        };
        match lookup {
            ConsoleLookup::Live(_) => {
                let attempt = attempt + 1;
                let due = now + self.timing.delay(attempt);
                self.confirmation = None;
                self.connection_error = Some(reason.to_string());
                self.forget_reads_in_flight();
                // One marker per drop: a reopen that fails again adds none.
                if was_attached {
                    self.push_event(EventItem::Gap(format!(
                        "the stream dropped ({reason}); reconnecting. Events between the two snapshots are not shown."
                    )));
                }
                self.phase = Phase::Reconnecting { attempt, due };
                vec![Effect::WakeAt(due)]
            }
            lookup => {
                let (task, why) = gone(&lookup);
                // The run ended while attached or during a reconnect; one marker for it.
                if self.snapshot.is_some() && (was_attached || attempt > 0) {
                    self.push_event(EventItem::Ended(ended_text(
                        task.as_deref(),
                        self.snapshot.as_ref(),
                    )));
                }
                self.enter_gone(task, why, now)
            }
        }
    }

    fn wake(&mut self, now: Instant) -> Vec<Effect> {
        let read = Attempt(self.seq.wrapping_add(1));
        match &mut self.phase {
            Phase::Reconnecting { attempt, due } if now >= *due => {
                let attempt = *attempt;
                self.phase = Phase::Connecting {
                    attempt,
                    step: Connect::Reading(read),
                };
            }
            Phase::NoBrain { wait, .. } | Phase::Ended { wait, .. } => match wait {
                Wait::Due(due) if now >= *due => *wait = Wait::Reading(read),
                _ => return Vec::new(),
            },
            _ => return Vec::new(),
        }
        self.seq = read.0;
        vec![Effect::ReadConsoleFile { read }]
    }

    /// The one place state changes: a snapshot replaces the last one whole.
    fn replace(&mut self, fresh: Snapshot) {
        if let Some(previous) = &self.snapshot
            && previous.task != fresh.task
        {
            // Another session: the drawers and the press records start fresh.
            self.events.clear();
            self.events_dropped = 0;
            self.transcript.clear();
            self.transcript_dropped = 0;
            self.last_answer = None;
            self.confirmation = None;
            self.drop_reads();
        }
        // An open Extend confirmation states figures from the old ceilings. It closes when an
        // extension changed them; accrual alone does not close it.
        if let Some(Press::Extend { .. }) = self.confirmation.as_ref().map(|c| c.press())
            && extension_parts(self.snapshot.as_ref()) != extension_parts(Some(&fresh))
        {
            self.confirmation = None;
        }
        self.extend_awaits_snapshot = false;
        self.refresh_error = None;
        self.snapshot = Some(fresh);
        self.snapshot_count += 1;
    }

    fn push_event(&mut self, item: EventItem) {
        self.events.push_back(item);
        while self.events.len() > EVENT_CAPACITY {
            self.events.pop_front();
            self.events_dropped += 1;
        }
    }

    fn push_transcript(&mut self, line: Value) {
        self.transcript.push_back(line);
        while self.transcript.len() > TRANSCRIPT_CAPACITY {
            self.transcript.pop_front();
            self.transcript_dropped += 1;
        }
    }
}

/// The task and the reason a lookup that found no live brain gives.
fn gone(lookup: &ConsoleLookup) -> (Option<String>, String) {
    match lookup {
        ConsoleLookup::NoTask => (None, "state/current names no session".to_string()),
        ConsoleLookup::Missing { task } => {
            (Some(task.clone()), "console.json is missing".to_string())
        }
        ConsoleLookup::Dead { task, pid } => {
            (Some(task.clone()), format!("the brain (pid {pid}) is gone"))
        }
        ConsoleLookup::Invalid { task, reason } => (Some(task.clone()), reason.clone()),
        ConsoleLookup::Live(endpoint) => (
            Some(endpoint.task.clone()),
            "a live brain serves it".to_string(),
        ),
    }
}

fn ended_text(task: Option<&str>, snapshot: Option<&Snapshot>) -> String {
    let name = task
        .or(snapshot.map(|s| s.task.as_str()))
        .unwrap_or("the session");
    format!("the run ended: no live brain serves {name}")
}

/// The ceiling parts only an extension changes.
fn extension_parts(snapshot: Option<&Snapshot>) -> Option<(f64, f64, i64, i64)> {
    let c = snapshot?.ceilings.as_ref()?;
    Some((c.max_usd, c.extra_usd, c.max_ticks, c.extra_ticks))
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
