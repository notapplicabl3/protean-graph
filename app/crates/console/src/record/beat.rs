//! The beat on the session page (`~/protean/docs/console-api.md` § The beat, § The worker's
//! question): a unit's open question, the `reply` move's body, what triage found in words, a
//! walk's phases with the step's nodes between them, and the `worker_question`, `reply` and
//! `order` events in words. Presentation only: nothing here sends a request.

use serde_json::{Map, Value};

use crate::models::beat::{BEAT, PHASES, Registry, Trigger};
use crate::models::{Move, Snapshot, Unit};
use crate::record::order::{cancels, order_event_words};
use crate::record::walks::Fired;
use crate::record::{text, unit_headline};

/// A unit's open question as one line, with the words that it waits for the thinker's reply;
/// `None` when no question is open.
pub fn unit_question(unit: &Unit) -> Option<String> {
    let question = unit.question.as_deref()?.trim();
    if question.is_empty() {
        return None;
    }
    let stop = if question.ends_with(['?', '.', '!']) {
        ""
    } else {
        "."
    };
    Some(format!(
        "Asks the thinker: {question}{stop} It waits for the thinker's reply."
    ))
}

/// What a `reply` move answers: a unit's worker, or a question of the open order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplyTo {
    Unit(String),
    Question(String),
    /// A reply that names neither.
    Unknown,
}

/// A `reply` move's body: what it answers, the answer whole, and the reason when the record has
/// one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplyBody {
    pub to: ReplyTo,
    /// The unit's line, for a reply to a unit that the snapshot has.
    pub unit_line: Option<String>,
    pub answer: String,
    /// The reason of a reply to the order's question: the move's own, else the one that the
    /// newest order's move before the reply keeps beside the same answer.
    pub why: Option<String>,
}

impl ReplyBody {
    pub fn of(m: &Move, snapshot: &Snapshot) -> ReplyBody {
        let to = match (&m.carries.unit, &m.question) {
            (Some(unit), _) => ReplyTo::Unit(unit.clone()),
            (None, Some(q)) => ReplyTo::Question(q.clone()),
            (None, None) => ReplyTo::Unknown,
        };
        let unit_line = match &to {
            ReplyTo::Unit(id) => snapshot
                .units
                .iter()
                .find(|u| &u.id == id)
                .map(|u| unit_headline(&u.summary, &u.intent))
                .filter(|l| !l.is_empty()),
            _ => None,
        };
        // Question ids belong to each order: only the newest order before the reply holds its
        // reason.
        let kept = || match &to {
            ReplyTo::Question(q) => {
                let before = snapshot
                    .moves
                    .iter()
                    .position(|o| o.id == m.id)
                    .unwrap_or(snapshot.moves.len());
                snapshot.moves[..before]
                    .iter()
                    .rev()
                    .find(|o| o.kind == "connect" && !cancels(o))?
                    .carries
                    .answers
                    .iter()
                    .find(|a| &a.question == q)
                    .and_then(|a| a.why.clone())
            }
            _ => None,
        };
        ReplyBody {
            unit_line,
            answer: m.carries.answer.clone().unwrap_or_default(),
            why: m
                .carries
                .why
                .clone()
                .or_else(kept)
                .filter(|w| !w.trim().is_empty()),
            to,
        }
    }
}

/// A reply's headline: `reply to u-1`, `reply to q1`; the move's line for one that names neither.
pub fn reply_headline(m: &Move) -> String {
    match (&m.carries.unit, &m.question) {
        (Some(unit), _) => format!("reply to {unit}"),
        (None, Some(q)) => format!("reply to {q}"),
        (None, None) if !m.line.is_empty() => m.line.clone(),
        (None, None) => "reply".to_string(),
    }
}

/// One thing triage found, in words: `question u-1` is `u-1 asked a question`. A kind this app
/// does not know stays as the brain wrote it.
pub fn trigger_words(line: &str) -> String {
    let Trigger { kind, on } = Trigger::parse(line);
    match kind.as_str() {
        "question" => format!("{on} asked a question"),
        "failed" => format!("{on} failed for good"),
        "blocked" => format!("{on} is blocked"),
        "explore" => format!("explore {on} ended"),
        "thought" => format!("thought {on} landed"),
        "answer" => format!("you answered {on}"),
        "order" if is_move_id(&on) => format!("the order of {on} ended"),
        "order" if !on.is_empty() => format!("the order asked {on}"),
        _ => line.trim().to_string(),
    }
}

/// The brain's move id has one form, `m` and digits (`m1`, `m12`); every other id of an order's
/// trigger is a question of that order, whose id its service gives.
fn is_move_id(id: &str) -> bool {
    id.strip_prefix('m')
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// `Triggers: u-1 asked a question.`; `None` when triage found nothing.
pub fn triggers_text(triggers: &[String]) -> Option<String> {
    if triggers.is_empty() {
        return None;
    }
    let words: Vec<String> = triggers.iter().map(|t| trigger_words(t)).collect();
    Some(format!("Triggers: {}.", words.join("; ")))
}

/// One part of a walk: a phase of the beat, or the nodes that the step phase ran.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WalkPart {
    Phase(String),
    Nodes(Vec<String>),
}

/// A beat's walk as phases with the step's nodes between them, and what triage found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BeatWalk {
    pub parts: Vec<WalkPart>,
    /// `Triggers: …`; `None` when triage found nothing.
    pub triggers: Option<String>,
}

impl BeatWalk {
    /// The walk of `fired` on `snapshot`'s session. `None` without the `beat` capability: a
    /// record with the old names draws as before.
    pub fn of(fired: &Fired, snapshot: &Snapshot) -> Option<BeatWalk> {
        if !snapshot.supports(BEAT) {
            return None;
        }
        let listed: Vec<String> = Registry::of(&snapshot.graph)
            .beat
            .into_iter()
            .map(|p| p.name)
            .filter(|n| !n.is_empty())
            .collect();
        let phases: Vec<String> = if listed.is_empty() {
            PHASES.iter().map(|p| p.to_string()).collect()
        } else {
            listed
        };
        let mut parts: Vec<WalkPart> = Vec::new();
        for name in &fired.walked {
            if phases.contains(name) {
                parts.push(WalkPart::Phase(name.clone()));
            } else if let Some(WalkPart::Nodes(nodes)) = parts.last_mut() {
                nodes.push(name.clone());
            } else {
                parts.push(WalkPart::Nodes(vec![name.clone()]));
            }
        }
        Some(BeatWalk {
            parts,
            triggers: triggers_text(&fired.triggers),
        })
    }

    /// `open · schedule · worker → grader → gate · close`.
    pub fn text(&self) -> String {
        self.parts
            .iter()
            .map(|part| match part {
                WalkPart::Phase(name) => name.clone(),
                WalkPart::Nodes(nodes) => nodes.join(" → "),
            })
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

/// A `worker_question`, a `reply` or an `order` event in words; `None` for every other event.
pub fn event_words(name: &str, fields: &Map<String, Value>) -> Option<String> {
    let get = |key: &str| text(fields, key).filter(|v| !v.is_empty());
    match name {
        "worker_question" => Some(format!(
            "{} asks the thinker: {}",
            get("unit").unwrap_or("A unit"),
            get("question").unwrap_or("–")
        )),
        "reply" => {
            let to = get("unit")
                .or_else(|| get("question"))
                .unwrap_or("a question");
            let mut words = format!(
                "The thinker replies to {to}: {}",
                get("answer").unwrap_or("–")
            );
            if let Some(why) = get("why") {
                words.push_str(&format!(" Why: {why}"));
            }
            Some(words)
        }
        "order" => Some(order_event_words(fields)),
        _ => None,
    }
}

#[cfg(test)]
#[path = "beat_tests.rs"]
mod tests;
