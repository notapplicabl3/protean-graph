//! What the operator must act on now, ported from the Swift app's `SessionFlow.swift`: the
//! current requests in the status precedence, the request the operator chose, the status row's
//! destination words, the Ready line, which ideas still take a Pick, the words for the work under
//! way, when work may move on screen, and an open topic's move. Presentation only.

use std::collections::HashMap;

use crate::models::{Move, OpenItem, Snapshot};
use crate::record::flow::{first_line, held_identity, picks};
use crate::record::order;
use crate::record::unit_headline;
use crate::session::Phase;
use crate::status::{Kind, Link, Status};

/// One thing the session waits on the operator for.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum CurrentRequest {
    /// A spending-limit stop that waits for Extend.
    Extend { reason: String },
    /// The session is paused.
    Resume,
    /// One open question, with the ask move that asked it when the record names one.
    Question { id: String, move_id: Option<String> },
    /// Held work that waits for Approve (`held_identity`) and what it releases.
    Approval { identity: String, label: String },
    /// The latest ideas move, while a thought is awaited and none of its ideas was picked.
    Pick { move_id: String },
    /// A thought is awaited and nothing else.
    Thought,
}

impl CurrentRequest {
    /// The identity the window keeps across redraws: `question:q1`, `approval:3:u-1`, `pick:m5`.
    pub fn id(&self) -> String {
        match self {
            CurrentRequest::Extend { .. } => "extend".to_string(),
            CurrentRequest::Resume => "resume".to_string(),
            CurrentRequest::Question { id, .. } => format!("question:{id}"),
            CurrentRequest::Approval { identity, .. } => format!("approval:{identity}"),
            CurrentRequest::Pick { move_id } => format!("pick:{move_id}"),
            CurrentRequest::Thought => "thought".to_string(),
        }
    }

    /// The chooser's short name.
    pub fn short(&self) -> String {
        match self {
            CurrentRequest::Extend { .. } => "Spending limit".to_string(),
            CurrentRequest::Resume => "Paused".to_string(),
            CurrentRequest::Question { id, .. } => format!("Question {id}"),
            CurrentRequest::Approval { .. } => "Approval".to_string(),
            CurrentRequest::Pick { move_id } => format!("Choice on {move_id}"),
            CurrentRequest::Thought => "New thought".to_string(),
        }
    }

    /// Every wait the snapshot holds, in the status precedence: a spending limit, a pause, each
    /// open question in the record's order, held work, then the pick or the thought wait.
    pub fn all(snapshot: &Snapshot) -> Vec<CurrentRequest> {
        let s = snapshot;
        let mut requests = Vec::new();
        if s.live && s.terminal.as_deref() == Some("stopped") && !s.is_closed() {
            requests.push(CurrentRequest::Extend {
                reason: s.stop_reason.clone().unwrap_or_default(),
            });
        }
        if s.terminal.is_some() {
            return requests;
        }
        if s.paused {
            requests.push(CurrentRequest::Resume);
        }
        for q in s.questions.iter().filter(|q| q.status == "open") {
            // A reply's `question` names a question of the open order, never the session's.
            let asked = s
                .moves
                .iter()
                .rev()
                .find(|m| m.kind != "reply" && m.question.as_deref() == Some(q.id.as_str()));
            requests.push(CurrentRequest::Question {
                id: q.id.clone(),
                move_id: asked.map(|m| m.id.clone()),
            });
        }
        if let Some(held) = s.held.as_ref().filter(|h| !h.approved) {
            requests.push(CurrentRequest::Approval {
                identity: held_identity(held),
                label: held.label(),
            });
        }
        if s.awaiting_thought {
            match s.moves.last().filter(|m| PickGate::is_current(m, s)) {
                Some(last) => requests.push(CurrentRequest::Pick {
                    move_id: last.id.clone(),
                }),
                None => requests.push(CurrentRequest::Thought),
            }
        }
        requests
    }
}

/// The request the operator chose to answer first, by session: a redraw, a reader opened and
/// closed, or a segment switch never changes it, and no session sees another's choice.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RequestSelection {
    chosen: HashMap<String, String>,
}

impl RequestSelection {
    pub fn selected(&self, session: &str) -> Option<&str> {
        self.chosen.get(session).map(String::as_str)
    }

    pub fn select(&mut self, id: &str, session: &str) {
        self.chosen.insert(session.to_string(), id.to_string());
    }
}

/// What a session page offers: the live layout, the same layout kept while the connection
/// recovers (sends off), or a read-only record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageMode {
    /// The console is attached to this session and the brain still drives it.
    Live,
    /// The console holds this session's last live snapshot and reconnects.
    Recovering,
    /// An ended, closed, parked or undriven session, or another one.
    Record,
}

impl PageMode {
    /// The mode of the page for `task`, from the console's snapshot and phase.
    pub fn of(task: &str, console: Option<&Snapshot>, phase: &Phase) -> PageMode {
        let drivable = console.is_some_and(|s| {
            s.task == task
                && s.live
                && !s.is_closed()
                && s.terminal.as_deref() != Some("interrupted")
        });
        match (drivable, Link::of(phase)) {
            (true, Link::Attached) => PageMode::Live,
            (true, Link::Reconnecting(_)) => PageMode::Recovering,
            _ => PageMode::Record,
        }
    }
}

/// The status row's destination and the current card's subject: the requests that wait, the one
/// selected (the window's choice while it still waits, else the first), how many responses are
/// needed, the words of the "Go to" control, and Ready. While an order is in flight and nothing
/// else leads, the control goes to the order's block above the current card, and its words name
/// the order's connector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Destination {
    pub requests: Vec<CurrentRequest>,
    pub selected: Option<CurrentRequest>,
    /// Requests that need the operator's response: every request but the plain thought wait.
    pub needed: usize,
    pub label: String,
    /// Only a thought wait with nothing else, on a live page.
    pub ready: bool,
    pub ready_line: Option<&'static str>,
}

impl Destination {
    pub const READY_TEXT: &'static str =
        "No question or choice waits. Add a new thought to continue.";

    /// A record lists no request; a recovering page keeps the last known ones.
    pub fn new(
        snapshot: Option<&Snapshot>,
        status: &Status,
        mode: PageMode,
        selection: Option<&str>,
    ) -> Destination {
        let requests = match (mode, snapshot) {
            (PageMode::Record, _) | (_, None) => Vec::new(),
            (_, Some(s)) => CurrentRequest::all(s),
        };
        let selected = requests
            .iter()
            .find(|r| Some(r.id().as_str()) == selection)
            .or(requests.first())
            .cloned();
        let responses: Vec<&CurrentRequest> = requests
            .iter()
            .filter(|r| **r != CurrentRequest::Thought)
            .collect();
        let ready = mode == PageMode::Live && requests == [CurrentRequest::Thought];
        // `Go to <name> order`, with the connector's name from the wire.
        let order = snapshot
            .filter(|s| order::serves(s))
            .and_then(|s| s.order.as_ref())
            .map(|o| match o.connector.trim() {
                "" => "Go to order".to_string(),
                name => format!("Go to {name} order"),
            });
        let label = match mode {
            PageMode::Record => "Go to latest activity",
            PageMode::Recovering if requests.is_empty() => "Go to last known state",
            PageMode::Recovering => "Go to last known request",
            PageMode::Live => match responses.as_slice() {
                [_, _, ..] => "Go to responses",
                [only] => match only {
                    CurrentRequest::Extend { .. } => "Go to spending limit",
                    CurrentRequest::Resume => "Go to Resume",
                    CurrentRequest::Question { .. } => "Go to question",
                    CurrentRequest::Approval { .. } => "Go to approval",
                    CurrentRequest::Pick { .. } => "Go to choice",
                    CurrentRequest::Thought => "Go to latest result",
                },
                [] if ready => "Go to latest result",
                [] if moves(&status.kind) => "Go to current work",
                [] if order.is_some() => order.as_deref().unwrap_or_default(),
                [] => "Go to latest activity",
            },
        };
        Destination {
            needed: responses.len(),
            requests,
            selected,
            label: label.to_string(),
            ready,
            ready_line: ready.then_some(Destination::READY_TEXT),
        }
    }
}

/// The working kinds: work that moves on screen while the brain names its call.
pub fn moves(kind: &Kind) -> bool {
    matches!(
        kind,
        Kind::Thinking
            | Kind::Working { .. }
            | Kind::Exploring { .. }
            | Kind::Checking { .. }
            | Kind::Describing
            | Kind::Retrying { .. }
            | Kind::Busy
    )
}

/// Which ideas still take a Pick: only the newest move, an ideas move, while the brain awaits a
/// thought and none of its ideas has an acknowledged pick.
pub struct PickGate;

impl PickGate {
    pub fn is_current(m: &Move, snapshot: &Snapshot) -> bool {
        m.kind == "ideas"
            && snapshot.awaiting_thought
            && snapshot.moves.last().is_some_and(|last| last.id == m.id)
            && snapshot.terminal.is_none()
            && picks(snapshot, m).is_empty()
    }

    /// A Pick is offered only on a page with live controls.
    pub fn offers_pick(m: &Move, snapshot: &Snapshot, live: bool) -> bool {
        live && Self::is_current(m, snapshot)
    }

    /// Whether the flow lists this ideas move's ideas: the current choice shows in full only in
    /// the current card, so on a live page the flow keeps only its link.
    pub fn flow_shows_ideas(m: &Move, snapshot: &Snapshot, live: bool) -> bool {
        !Self::offers_pick(m, snapshot, live)
    }
}

/// The current card's words for the work under way: the status label as the title and, as the
/// detail, what the record says the call works on (a unit's headline, an explore's brief, the
/// unit the reader checks), else the status's own explanation. Nothing is inferred.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityWords {
    pub title: String,
    pub detail: Option<String>,
}

impl ActivityWords {
    pub fn new(status: &Status, snapshot: Option<&Snapshot>) -> ActivityWords {
        let headline = |unit: &str| {
            snapshot
                .and_then(|s| s.units.iter().find(|u| u.id == unit))
                .map(|u| unit_headline(&u.summary, &u.intent))
                .filter(|h| !h.is_empty())
        };
        let explanation = status.explanation.clone();
        let detail = match &status.kind {
            Kind::Working { unit, .. } | Kind::Retrying { unit, .. } => {
                Some(headline(unit).unwrap_or(explanation))
            }
            Kind::Exploring { move_id } => {
                let brief = move_id
                    .as_ref()
                    .and_then(|id| snapshot.and_then(|s| s.moves.iter().find(|m| &m.id == id)))
                    .map(|m| first_line(m.brief.as_deref().unwrap_or(&m.line)))
                    .filter(|b| !b.is_empty());
                Some(brief.unwrap_or(explanation))
            }
            Kind::Checking { unit } => Some(
                unit.as_ref()
                    .and_then(|u| headline(u).map(|line| format!("{u} · {line}")))
                    .unwrap_or(explanation),
            ),
            _ => (!explanation.is_empty()).then_some(explanation),
        };
        ActivityWords {
            title: status.label.clone(),
            detail,
        }
    }
}

/// The face of the run indicator at the composer's leading end (`RunIndicator.face` in the
/// Swift app): the mark in its colours while the session is live, in the supporting ink
/// otherwise. It breathes only while `WorkMotion::working`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunFace {
    Running,
    Paused,
    /// Not attached, not live, or ended.
    Still,
}

impl RunFace {
    /// The breath's cycle in seconds, and the least share of the colour it reaches (`MarkPulse`).
    pub const BREATH_PERIOD: f32 = 2.4;
    pub const BREATH_FLOOR: f32 = 0.55;

    pub fn of(snapshot: Option<&Snapshot>, attached: bool) -> RunFace {
        match snapshot {
            Some(s) if attached && s.live && s.terminal.is_none() => {
                if s.paused {
                    RunFace::Paused
                } else {
                    RunFace::Running
                }
            }
            _ => RunFace::Still,
        }
    }

    /// A live face shows the mark's colours.
    pub fn coloured(self) -> bool {
        self != RunFace::Still
    }
}

/// When work may move on screen: the status dot, the mark, the graph.
pub struct WorkMotion;

impl WorkMotion {
    /// The dot's cycle in seconds, and the least opacity it reaches.
    pub const DOT_PERIOD: f64 = 1.1;
    pub const DOT_FLOOR: f64 = 0.25;

    /// Work: a working kind whose call the snapshot names, only while the page is attached. A
    /// call that only the stream shows counts when no snapshot publishes `doing`. Any wait, a
    /// pause, a reconnect, a lost brain, an end or a record is not work.
    pub fn working(
        status: &Status,
        snapshot: Option<&Snapshot>,
        attached: bool,
        call_in_flight: bool,
    ) -> bool {
        if !attached {
            return false;
        }
        let named = snapshot.is_some_and(|s| s.doing.is_some());
        if moves(&status.kind) && named {
            return true;
        }
        // The models read an absent `doing` as null, so every snapshot publishes it.
        let doing_published = snapshot.is_some();
        status.kind == Kind::Busy && call_in_flight && !doing_published
    }

    /// The session runs: work, or the short gap between two calls, while the page is attached.
    /// What stays open while the session runs follows this and not `working`: the brain names
    /// no call between two calls, so `working` goes false and true again at each of them.
    pub fn running(status: &Status, attached: bool) -> bool {
        attached
            && (moves(&status.kind)
                || matches!(status.kind, Kind::BetweenCalls | Kind::RetryQueued { .. }))
    }

    /// The motion also needs the key window, the app's Motion setting and Reduce Motion off.
    pub fn animates(
        working: bool,
        window_key: bool,
        reduce_motion: bool,
        preference: bool,
    ) -> bool {
        working && window_key && !reduce_motion && preference
    }

    /// The working dot's opacity `elapsed` seconds into its blink: from full down to the floor
    /// and back, eased, so the dot never vanishes.
    pub fn dot_opacity(elapsed: f64) -> f64 {
        let phase = elapsed.max(0.0) % Self::DOT_PERIOD / Self::DOT_PERIOD;
        let dip = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * phase).cos();
        1.0 - (1.0 - Self::DOT_FLOOR) * dip
    }
}

/// An open topic's place in the session: the newest ideas move with an idea whose `serves` names
/// the topic's id (ids compared whole, never a prefix). `None` when the wire links it to none.
pub fn topic_target(item: &OpenItem, snapshot: &Snapshot) -> Option<String> {
    snapshot
        .moves
        .iter()
        .rev()
        .find(|m| {
            m.kind == "ideas"
                && m.ideas.iter().any(|idea| {
                    idea.serves
                        .split(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_'))
                        .any(|id| id == item.id)
                })
        })
        .map(|m| m.id.clone())
}

#[cfg(test)]
#[path = "current_tests.rs"]
mod tests;
