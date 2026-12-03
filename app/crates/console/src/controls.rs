//! The control rules. A press is enabled only when the latest snapshot allows it: the rules
//! mirror the brain's `400`, `409` and `413` cases, and the brain still enforces every one. A
//! money press (Stop, Restart, Close, Extend, and a `yes` to an `unknown_spend` or an
//! `order_stopped` question) needs a confirmation. The wire sends only a `Cleared` press, and
//! only `check` and `confirm` make one, so no path sends a press that skips either rule.

use crate::models::{Ceilings, Event, Mode, Question, Snapshot};
use serde_json::{Map, Value, json};

/// The longest text the brain takes for a thought or an answer, in characters (its `413`).
pub const TEXT_LIMIT: usize = 8000;

/// One operation the operator can press.
#[derive(Clone, Debug, PartialEq)]
pub enum Press {
    Pause,
    /// Un-pauses the run. The lobby's resume of a parked session is `Lobby::resume`.
    Resume,
    Stop,
    /// Restart session: Stop, then the lobby's resume once the brain is gone. It always
    /// confirms first, because the resume spends; its confirmation clears as a Stop, so the wire
    /// never sees it. `restart.rs` follows the rest.
    Restart,
    /// Ends the session for good. The record stays readable.
    Close,
    Approve,
    Mode(Mode),
    /// Adds dollars, ticks, or both to the ceilings.
    Extend {
        usd: f64,
        ticks: u64,
    },
    /// One thought. With `decide`, it is also the operator's decision. `files` are the ids of
    /// the session's files that it names; the body has `files` only when the list is not empty.
    Think {
        text: String,
        decide: bool,
        files: Vec<String>,
    },
    /// Answers one open question.
    Answer {
        id: String,
        text: String,
    },
}

impl Press {
    /// The operation's name, as its path names it.
    pub fn operation(&self) -> &'static str {
        match self {
            Press::Pause => "pause",
            Press::Resume => "resume",
            Press::Stop => "stop",
            Press::Restart => "restart",
            Press::Close => "close",
            Press::Approve => "approve",
            Press::Mode(_) => "mode",
            Press::Extend { .. } => "extend",
            Press::Think { .. } => "think",
            Press::Answer { .. } => "answer",
        }
    }

    /// Whether a pending `self` keeps `other` from being sent: the same operation (Pause and
    /// Resume count as one button), or an answer to the same question.
    pub fn conflicts(&self, other: &Press) -> bool {
        match (self, other) {
            (Press::Answer { id: a, .. }, Press::Answer { id: b, .. }) => a == b,
            (Press::Pause | Press::Resume, Press::Pause | Press::Resume) => true,
            (Press::Stop | Press::Restart, Press::Stop | Press::Restart) => true,
            _ => self.operation() == other.operation(),
        }
    }

    pub(crate) fn path(&self) -> String {
        format!("/{}", self.operation())
    }

    /// The one JSON object the operation sends on `snapshot`: an Approve names the move of the
    /// held item when it has one (`{"move": "m1"}`), so the brain refuses it (`409`) when another
    /// move holds now; with no move it is `{}`.
    pub(crate) fn body_on(&self, snapshot: &Snapshot) -> Value {
        let held_move = snapshot
            .held
            .as_ref()
            .and_then(|h| h.move_id.as_deref())
            .filter(|m| !m.is_empty());
        match (self, held_move) {
            (Press::Approve, Some(m)) => json!({ "move": m }),
            _ => self.body(),
        }
    }

    /// The one JSON object the operation sends.
    pub(crate) fn body(&self) -> Value {
        match self {
            Press::Pause
            | Press::Resume
            | Press::Stop
            | Press::Restart
            | Press::Close
            | Press::Approve => json!({}),
            Press::Mode(mode) => json!({ "mode": mode.as_str() }),
            Press::Extend { usd, ticks } => {
                let mut body = Map::new();
                if *usd > 0.0 {
                    body.insert("usd".into(), json!(usd));
                }
                if *ticks > 0 {
                    body.insert("ticks".into(), json!(ticks));
                }
                Value::Object(body)
            }
            Press::Think {
                text,
                decide,
                files,
            } => {
                let mut body = Map::new();
                body.insert("text".into(), json!(text));
                if *decide {
                    body.insert("decide".into(), json!(true));
                }
                if !files.is_empty() {
                    body.insert("files".into(), json!(files));
                }
                Value::Object(body)
            }
            Press::Answer { id, text } => json!({ "id": id, "text": text }),
        }
    }
}

/// Why the brain would refuse `press` now; `None` when the snapshot allows it.
pub fn refusal(snapshot: &Snapshot, press: &Press) -> Option<String> {
    if snapshot.is_closed() {
        return Some(format!(
            "the session is closed ({})",
            closed_reason(snapshot)
        ));
    }
    if !snapshot.live {
        return Some("no live brain serves the session".to_string());
    }
    match press {
        Press::Pause if snapshot.paused => Some("already paused".to_string()),
        Press::Resume if !snapshot.paused => Some("not paused".to_string()),
        Press::Pause | Press::Resume | Press::Stop | Press::Restart | Press::Close => None,
        Press::Approve => match &snapshot.held {
            None => Some("nothing is held".to_string()),
            Some(held) if held.approved => {
                Some(format!("the held {} is already approved", held.label()))
            }
            Some(_) => None,
        },
        Press::Mode(mode) => match snapshot.mode() {
            Some(current) if current == *mode => Some(format!("already {}", mode.as_str())),
            Some(_) => None,
            None => Some("the brain names a mode this client does not know".to_string()),
        },
        Press::Extend { usd, ticks } => {
            if snapshot.ceilings.is_none() {
                Some("the snapshot names no ceilings".to_string())
            } else if !usd.is_finite() || *usd < 0.0 {
                Some("usd must be a finite number of dollars, zero or more".to_string())
            } else if *usd == 0.0 && *ticks == 0 {
                Some("extend needs usd or ticks above zero".to_string())
            } else {
                None
            }
        }
        Press::Think { text, .. } => text_refusal("text", text),
        Press::Answer { id, text } => answer_refusal(snapshot, id, text),
    }
}

/// Whether the brain would take `press` now, from the latest snapshot.
pub fn enabled(snapshot: &Snapshot, press: &Press) -> bool {
    refusal(snapshot, press).is_none()
}

fn closed_reason(snapshot: &Snapshot) -> String {
    snapshot
        .stop_reason
        .clone()
        .or_else(|| snapshot.terminal.clone())
        .unwrap_or_default()
}

fn text_refusal(key: &str, text: &str) -> Option<String> {
    if text.trim().is_empty() {
        Some(format!("{key} must be a non-empty string"))
    } else if text.chars().count() > TEXT_LIMIT {
        Some(format!("{key} is longer than {TEXT_LIMIT} characters"))
    } else {
        None
    }
}

fn answer_refusal(snapshot: &Snapshot, id: &str, text: &str) -> Option<String> {
    let Some(question) = snapshot.open_question(id) else {
        return Some(format!("no open question {id}"));
    };
    if let Some(why) = text_refusal("text", text) {
        return Some(why);
    }
    match question.reason.as_str() {
        "cap_hit" => Some(format!(
            "{id} is a cap hit: extend releases it, stop ends the run"
        )),
        "unknown_spend" if !is_yes(text) => Some(format!(
            "{id} holds paid work under unknown spend: only yes continues it"
        )),
        "no_progress" if !is_yes(text) => Some(format!(
            "{id} holds the thinker on no progress: only yes calls it again"
        )),
        "reader_cap" if !(is_yes(text) || is_no(text)) => Some(format!(
            "{id} holds a reader check at its cap: only yes or no answers it"
        )),
        "order_stopped" if !(is_yes(text) || is_no(text)) => Some(format!(
            "{id} holds an order that a limit stopped: only yes or no answers it"
        )),
        _ => None,
    }
}

/// The two presses of a question that takes only yes or no, with the words of each and a line
/// that says what each does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YesNo {
    pub yes: &'static str,
    pub no: &'static str,
    /// What the two presses do, when their words do not say it.
    pub effect: Option<&'static str>,
}

/// The yes and no of a question that takes only those (`unknown_spend`, `reader_cap`,
/// `order_stopped`); `None` for a question that takes text.
pub fn yes_no(question: &Question) -> Option<YesNo> {
    match question.reason.as_str() {
        "unknown_spend" | "reader_cap" => Some(YesNo {
            yes: "Yes",
            no: "No",
            effect: None,
        }),
        "order_stopped" => Some(YesNo {
            yes: "Yes, extend the order",
            no: "No, cancel the order",
            effect: Some(
                "Yes extends the order once more by the configured limits. No cancels the order \
                 and its open questions.",
            ),
        }),
        _ => None,
    }
}

/// The brain's own reading of an answer: its first word is `yes`, in any case, trailing
/// punctuation aside.
pub fn is_yes(text: &str) -> bool {
    first_word(text) == Some("yes".to_string())
}

/// The first word is `no`, in any case, trailing punctuation aside.
pub fn is_no(text: &str) -> bool {
    first_word(text) == Some("no".to_string())
}

fn first_word(text: &str) -> Option<String> {
    let word = text.split_whitespace().next()?;
    Some(
        word.trim_end_matches(['.', ',', ';', ':', '!'])
            .to_lowercase(),
    )
}

/// What the operator must confirm before a money press goes out. Nothing is sent until the
/// confirmation is passed to `confirm`.
#[derive(Clone, Debug, PartialEq)]
pub struct Confirmation {
    press: Press,
    pub title: String,
    pub message: String,
    pub confirm_label: String,
}

impl Confirmation {
    /// The press this confirmation guards.
    pub fn press(&self) -> &Press {
        &self.press
    }
}

/// The confirmation `press` needs: Stop, Restart, Close and Extend always, and an answer `yes`
/// to an `unknown_spend` or an `order_stopped` question. `None` for every other press.
pub fn confirmation(press: &Press, snapshot: &Snapshot) -> Option<Confirmation> {
    let (title, message, label) = match press {
        Press::Stop => (
            "Stop the run?".to_string(),
            "The call in flight is booked, the session saves and the brain exits. `protean resume`, \
             in a terminal, continues it."
                .to_string(),
            "Stop",
        ),
        Press::Restart => (
            "Restart the run?".to_string(),
            "The call in flight is booked, the session saves and the brain exits. Then the lobby \
             resumes the session, and the brain spends again."
                .to_string(),
            "Restart",
        ),
        Press::Close => (
            "End this session for good?".to_string(),
            "Open questions close, held work is dropped and the brain exits. The record stays \
             readable, but nothing runs again: `protean resume` refuses it."
                .to_string(),
            "End session",
        ),
        Press::Extend { usd, ticks } => {
            ("Extend the ceiling?".to_string(), extend_message(*usd, *ticks, snapshot.ceilings.as_ref()), "Extend")
        }
        Press::Answer { id, text } => {
            let reason = snapshot.open_question(id).map(|q| q.reason.as_str());
            if reason == Some("order_stopped") && is_yes(text) {
                // The connector's name comes from the order in flight on the wire.
                let name = snapshot.order.as_ref().map_or("", |o| o.connector.trim());
                return Some(Confirmation {
                    press: press.clone(),
                    title: match name {
                        "" => "Extend the order?".to_string(),
                        name => format!("Extend the {name} order?"),
                    },
                    message: format!(
                        "Answering yes to {id} extends the stopped order once more by the \
                         configured limits. {} then spends more on the order.",
                        crate::record::order::the_connector_starts(name)
                    ),
                    confirm_label: "Answer yes".to_string(),
                });
            }
            if !(reason == Some("unknown_spend") && is_yes(text)) {
                return None;
            }
            (
                "Continue under unknown spend?".to_string(),
                format!(
                    "Answering yes to {id} releases paid work while the spend of a call that left no \
                     receipt is unknown. Its reserved cap is already charged."
                ),
                "Answer yes",
            )
        }
        _ => return None,
    };
    Some(Confirmation {
        press: press.clone(),
        title,
        message,
        confirm_label: label.to_string(),
    })
}

fn extend_message(usd: f64, ticks: u64, ceilings: Option<&Ceilings>) -> String {
    let mut adds = Vec::new();
    let mut becomes = Vec::new();
    if usd > 0.0 {
        adds.push(format!("${usd:.2}"));
        if let Some(c) = ceilings {
            let ceiling = c.dollar_ceiling();
            becomes.push(format!("${:.2} (from ${ceiling:.2})", ceiling + usd));
        }
    }
    if ticks > 0 {
        adds.push(format!("{ticks} tick{}", if ticks == 1 { "" } else { "s" }));
        if let Some(c) = ceilings {
            becomes.push(format!(
                "{} ticks (from {})",
                c.max_ticks.saturating_add_unsigned(ticks),
                c.max_ticks
            ));
        }
    }
    let mut message = format!("Extend adds {}.", adds.join(" and "));
    if !becomes.is_empty() {
        message.push_str(&format!(" The ceiling becomes {}.", becomes.join(" and ")));
    }
    message.push_str(" There is no upper wall. A per-call cap never widens.");
    message
}

/// A press that passed the rules: enabled on the snapshot, and confirmed when it needs a
/// confirmation, with the body it sends, from that snapshot. Only `check` and `confirm` make
/// one.
#[derive(Debug, PartialEq)]
pub struct Cleared {
    press: Press,
    body: Value,
}

impl Cleared {
    fn new(press: Press, snapshot: &Snapshot) -> Cleared {
        Cleared {
            body: press.body_on(snapshot),
            press,
        }
    }

    pub fn press(&self) -> &Press {
        &self.press
    }

    /// The one JSON object the press sends.
    pub(crate) fn body(&self) -> &Value {
        &self.body
    }
}

/// The result of `check`.
#[derive(Debug, PartialEq)]
pub enum Checked {
    /// The press can go now.
    Ready(Cleared),
    /// The press needs the operator's confirmation first. Nothing is sent.
    Confirm(Confirmation),
}

/// Checks `press` against the snapshot. A press that needs a confirmation comes back as one;
/// only `confirm` turns it into a press that can go.
pub fn check(snapshot: &Snapshot, press: Press) -> Result<Checked, String> {
    if let Some(why) = refusal(snapshot, &press) {
        return Err(why);
    }
    Ok(match confirmation(&press, snapshot) {
        Some(confirmation) => Checked::Confirm(confirmation),
        None => Checked::Ready(Cleared::new(press, snapshot)),
    })
}

/// The operator confirmed: the press can go, if the snapshot still allows it. A confirmed
/// Restart goes as the Stop it starts with.
pub fn confirm(snapshot: &Snapshot, confirmation: Confirmation) -> Result<Cleared, String> {
    if let Some(why) = refusal(snapshot, &confirmation.press) {
        return Err(why);
    }
    let press = match confirmation.press {
        Press::Restart => Press::Stop,
        press => press,
    };
    Ok(Cleared::new(press, snapshot))
}

/// A press identity, from send to answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PressId(pub u64);

/// A press sent and not yet answered. It counts only for the session it was sent for.
#[derive(Clone, Debug, PartialEq)]
pub struct Pending {
    pub id: PressId,
    pub press: Press,
    pub session: String,
}

/// How the brain answered a press. A press changes no state of the client's own: state comes
/// from the next snapshot.
#[derive(Clone, Debug, PartialEq)]
pub enum PressOutcome {
    /// `200`, with the event the brain logged.
    Landed(Event),
    /// A `4xx` or `5xx`, in the brain's own words. Nothing landed.
    Refused(String),
    /// No answer came back. The press may or may not have landed.
    NoAnswer(String),
}

/// The answer to one press.
#[derive(Clone, Debug, PartialEq)]
pub struct Answered {
    pub id: PressId,
    pub press: Press,
    pub outcome: PressOutcome,
}

#[cfg(test)]
#[path = "controls_tests.rs"]
mod tests;
