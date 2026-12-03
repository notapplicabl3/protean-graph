//! An order of any connector on the session page (`~/protean/docs/console-api.md` § Connectors):
//! the held order's card (its rows, its limits, its one unit), the order in flight as one block,
//! the `connect` move's body, and the `order` events in words. What only one connector has comes
//! from the wire as rows, so no rule here is for one connector. Nothing of it shows unless the
//! snapshot lists the `connectors` capability. Presentation only: nothing here sends a request.

use serde_json::{Map, Value};

use crate::models::beat::{CONNECTORS, Figures, Order, OrderAnswer, OrderRow};
use crate::models::{Held, HeldUnit, Move, Snapshot};
use crate::record::chat::cap_text;
use crate::record::readouts::SpendLevel;
use crate::record::{text, usd};

/// The snapshot lists the `connectors` capability.
pub fn serves(snapshot: &Snapshot) -> bool {
    snapshot.supports(CONNECTORS)
}

/// `the <name> connector` for the connector `<name>`; `the connector` when the wire names none.
pub fn the_connector(name: &str) -> String {
    match name.trim() {
        "" => "the connector".to_string(),
        name => format!("the {name} connector"),
    }
}

/// `The <name> connector`: `the_connector` at the start of a sentence.
pub fn the_connector_starts(name: &str) -> String {
    format!("T{}", &the_connector(name)[1..])
}

/// A connector's name at the start of a title, its first letter in upper case; `None` when the
/// wire names none.
fn title_name(name: &str) -> Option<String> {
    let name = name.trim();
    let mut chars = name.chars();
    let first = chars.next()?;
    Some(format!("{}{}", first.to_uppercase(), chars.as_str()))
}

/// The words above Approve on a held order of `connector`.
pub fn hold_words(connector: &str) -> String {
    format!(
        "No request reaches {} before you approve. The auto mode does not release an order.",
        the_connector(connector)
    )
}

/// A count as the order's lines write it: `150`, or `11.5` when it is not whole.
pub fn count_text(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e12 {
        format!("{}", value as i64)
    } else {
        format!("{value:.1}")
    }
}

/// A figure in dollars: its key ends with `usd` (`max_usd`, `cost_usd`).
fn dollars(key: &str) -> bool {
    key == "usd" || key.ends_with("_usd")
}

/// What a figure counts: `max_agents` and `agents` count `agents`.
fn noun(key: &str) -> String {
    key.strip_prefix("max_").unwrap_or(key).replace('_', " ")
}

/// The keys of `figures` in the order that a line names them: the dollars first, then the others
/// in name order.
fn ordered(figures: &Figures) -> Vec<(&String, f64)> {
    let (money, others): (Vec<_>, Vec<_>) = figures
        .iter()
        .map(|(key, value)| (key, *value))
        .partition(|(key, _)| dollars(key));
    money.into_iter().chain(others).collect()
}

/// The limits: `$100 · 150 agents · 480 minutes` (`max_usd`, `max_agents`, `max_minutes`); `None`
/// when the brain gives none.
pub fn limits_line(limits: &Figures) -> Option<String> {
    let parts: Vec<String> = ordered(limits)
        .into_iter()
        .map(|(key, value)| {
            if dollars(key) {
                cap_text(value)
            } else {
                format!("{} {}", count_text(value), noun(key))
            }
        })
        .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// A held order's card: its connector, its rows, its limits, and its one unit.
#[derive(Clone, Debug, PartialEq)]
pub struct HeldOrderCard {
    pub move_id: String,
    /// The order's connector, as the wire names it.
    pub connector: String,
    /// What the order asks for, as its connector shows it, in their order.
    pub rows: Vec<OrderRow>,
    /// `Limits: $100 · 150 agents · 480 minutes`; `None` when the brain gives none.
    pub limits: Option<String>,
    /// The order's one unit, as a held plan's unit, when it has one.
    pub unit: Option<HeldUnit>,
    /// `hold_words`.
    pub note: String,
}

impl HeldOrderCard {
    pub fn of(held: &Held) -> HeldOrderCard {
        HeldOrderCard {
            move_id: held.move_id.clone().unwrap_or_else(|| "?".to_string()),
            connector: held.order.connector.clone(),
            rows: held.order.rows.clone(),
            limits: limits_line(&held.order.limits).map(|l| format!("Limits: {l}")),
            unit: held.units.first().cloned(),
            note: hold_words(&held.order.connector),
        }
    }
}

/// The spend of an order against its limits, in the "spent of limit" form, at the 80% level of
/// `SpendLevel`.
#[derive(Clone, Debug, PartialEq)]
pub struct LimitSpend {
    /// `$2.40 of $100 · 5 of 150 agents · 11 of 480 minutes`; from 80% of a limit, its part adds
    /// what is left: `$82.00 of $100 · $18.00 left`. A limit whose figure the spend does not give
    /// shows alone: `limit 400 words`.
    pub text: String,
    /// The highest level of the parts; `Normal` without a limit that the spend pairs.
    pub level: SpendLevel,
}

/// The spend figure that a limit limits: `max_usd` limits `cost_usd`, and every other `max_<x>`
/// (a `*_usd` one too) limits `<x>`.
fn spent_key(limit: &str) -> String {
    match limit {
        "max_usd" => "cost_usd".to_string(),
        other => other.strip_prefix("max_").unwrap_or(other).to_string(),
    }
}

impl LimitSpend {
    /// Each limit beside the spend figure that it limits (`spent_key`), only when the spend gives
    /// that figure; else the limit alone. A spend figure with no limit follows as an amount.
    pub fn new(spend: &Figures, limits: &Figures) -> LimitSpend {
        if spend.is_empty() {
            let text = match limits_line(limits) {
                Some(l) => format!("Nothing spent yet · limits {l}"),
                None => "Nothing spent yet".to_string(),
            };
            return LimitSpend {
                text,
                level: SpendLevel::Normal,
            };
        }
        let amount = |key: &str, v: f64| {
            if dollars(key) {
                usd(v)
            } else {
                format!("{} {}", count_text(v), noun(key))
            }
        };
        let mut highest: Option<f64> = None;
        let mut parts = Vec::new();
        for (key, limit) in ordered(limits) {
            let Some(spent) = spend.get(&spent_key(key)).copied() else {
                let alone = if dollars(key) {
                    cap_text(limit)
                } else {
                    format!("{} {}", count_text(limit), noun(key))
                };
                parts.push(format!("limit {alone}"));
                continue;
            };
            if limit <= 0.0 {
                parts.push(amount(key, spent));
                continue;
            }
            let fraction = spent / limit;
            highest = Some(highest.map_or(fraction, |h| h.max(fraction)));
            let mut said = if dollars(key) {
                format!("{} of {}", usd(spent), cap_text(limit))
            } else {
                format!(
                    "{} of {} {}",
                    count_text(spent),
                    count_text(limit),
                    noun(key)
                )
            };
            if SpendLevel::of(Some(fraction)) != SpendLevel::Normal {
                said.push_str(&format!(
                    " · {} left",
                    amount(key, (limit - spent).max(0.0))
                ));
            }
            parts.push(said);
        }
        let limited: Vec<String> = limits.keys().map(|k| spent_key(k)).collect();
        for (key, spent) in ordered(spend) {
            if !limited.contains(key) {
                parts.push(amount(key, spent));
            }
        }
        LimitSpend {
            text: parts.join(" · "),
            level: SpendLevel::of(highest),
        }
    }

    /// The line shows in the warning hue from 80% of a limit.
    pub fn warns(&self) -> bool {
        self.level != SpendLevel::Normal
    }
}

/// The block's line under a question of the order while it waits.
pub const THINKER_ANSWERS: &str = "It waits for the thinker's answer. The thinker answers it, \
                                   not you.";

/// The block's line when the service did not answer the last request: `The <name> connector
/// does not answer.`
pub fn unreachable_words(connector: &str) -> String {
    format!("{} does not answer.", the_connector_starts(connector))
}

/// One open question of the order, as the block shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderAsk {
    pub id: String,
    pub question: String,
    /// `Options: yes, no · suggested: no`; `None` without options.
    pub options: Option<String>,
    /// `THINKER_ANSWERS` while it waits; `The thinker replied: <reply>` once it did.
    pub status: String,
    pub replied: bool,
}

/// The order in flight as one block on the session page.
#[derive(Clone, Debug, PartialEq)]
pub struct OrderBlock {
    /// `<Name> order ord-…`; `<Name> order of m1` before the submit is confirmed. The
    /// connector's name comes from the wire; `Order ord-…` when it names none.
    pub title: String,
    /// What the order returns: `Returns a document` or `Returns a branch for u-1`; `None` when
    /// the snapshot does not have the order's move.
    pub returns: Option<String>,
    /// The state in words.
    pub state: String,
    /// The order's rows in their order, each `Label: text`: `Step: work`, `Units: 2 done`.
    pub rows: Vec<String>,
    pub spend: LimitSpend,
    pub questions: Vec<OrderAsk>,
    /// The service's own summary; `None` when it gave none.
    pub summary: Option<String>,
    /// `unreachable_words` when the service did not answer the last request.
    pub unreachable: Option<String>,
}

impl OrderBlock {
    /// The block while the snapshot has an `order`; `None` without one, and without the
    /// `connectors` capability.
    pub fn of(snapshot: &Snapshot) -> Option<OrderBlock> {
        let order = snapshot.order.as_ref().filter(|_| serves(snapshot))?;
        let m = snapshot.moves.iter().find(|m| m.id == order.move_id);
        let of = match &order.id {
            Some(id) if !id.is_empty() => id.clone(),
            _ => format!("of {}", order.move_id),
        };
        Some(OrderBlock {
            title: match title_name(&order.connector) {
                Some(name) => format!("{name} order {of}"),
                None => format!("Order {of}"),
            },
            returns: m.map(|m| format!("Returns {}", returns_words(m))),
            state: state_words(order),
            rows: order.rows.iter().map(row_words).collect(),
            spend: LimitSpend::new(&order.spend, &order.limits),
            questions: order
                .questions
                .iter()
                .map(|q| OrderAsk {
                    id: q.id.clone(),
                    question: q.question.clone(),
                    options: (!q.options.is_empty()).then(|| {
                        let mut words = format!("Options: {}", q.options.join(", "));
                        if let Some(s) = q.suggested.as_ref().filter(|s| !s.is_empty()) {
                            words.push_str(&format!(" · suggested: {s}"));
                        }
                        words
                    }),
                    status: match &q.reply {
                        Some(reply) => format!("The thinker replied: {reply}"),
                        None => THINKER_ANSWERS.to_string(),
                    },
                    replied: q.reply.is_some(),
                })
                .collect(),
            summary: Some(order.summary.trim().to_string()).filter(|s| !s.is_empty()),
            unreachable: order
                .unreachable()
                .then(|| unreachable_words(&order.connector)),
        })
    }
}

/// A row in words: `Step: work`; the text alone when the row has no label.
pub fn row_words(row: &OrderRow) -> String {
    match row.label.trim() {
        "" => row.text.clone(),
        label => format!("{label}: {}", row.text),
    }
}

/// The order's state in words. Before the submit is confirmed the order has no id (the wire's
/// signal), whatever its state word. Every state word is the service's own, as it gave it.
pub fn state_words(order: &Order) -> String {
    let who = the_connector_starts(&order.connector);
    if order.id.as_deref().is_none_or(str::is_empty) {
        return format!("Approved. {who} has not confirmed the submit yet.");
    }
    match order.state.as_str() {
        "" => format!("{who} gives no state."),
        word => format!("{who} gives the state {word}."),
    }
}

/// What an order returns: `a branch for u-1` when it has a unit, else `a document`. The move
/// carries no word of the connector for it.
fn returns_words(m: &Move) -> String {
    match &m.carries.unit {
        Some(unit) => format!("a branch for {unit}"),
        None => "a document".to_string(),
    }
}

/// A `connect` move that cancels the open order: its line is `connect <name> cancel`, where an
/// order's is `connect <name> order: <task>` (the brain's one line of a move).
pub fn cancels(m: &Move) -> bool {
    m.kind == "connect"
        && m.line
            .strip_prefix("connect ")
            .and_then(|rest| rest.strip_suffix("cancel"))
            .is_some_and(|name| !name.contains(" order: "))
}

/// A `connect` move's body: the task of its order, what it returns, its outcome line, the
/// order's id and branch, each answer that the thinker gave alone, and the report.
#[derive(Clone, Debug, PartialEq)]
pub struct ConnectBody {
    /// The task of the order: the move's line after `connect <name> order: `; the line whole for
    /// a cancel.
    pub task: String,
    /// `a document`, `a branch for u-1`; `None` for a cancel.
    pub returns: Option<String>,
    /// The brain's one line of the order's state; `–` when it gave none.
    pub outcome: String,
    pub order: Option<String>,
    pub branch: Option<String>,
    pub answers: Vec<OrderAnswer>,
    /// The report's excerpt, as the move keeps it.
    pub report: Option<String>,
}

impl ConnectBody {
    pub fn of(m: &Move) -> ConnectBody {
        let task = m
            .line
            .strip_prefix("connect ")
            .and_then(|rest| rest.split_once(" order: "))
            .map_or(m.line.as_str(), |(_, task)| task);
        ConnectBody {
            task: task.to_string(),
            returns: (!cancels(m)).then(|| returns_words(m)),
            outcome: if m.outcome.is_empty() {
                "–".to_string()
            } else {
                m.outcome.clone()
            },
            order: m.carries.order.clone(),
            branch: m.branch.clone(),
            answers: m.carries.answers.clone(),
            report: m.report.clone(),
        }
    }
}

/// A `connect` move's connector in a closed group's line: `<Name>`; `Order` when the move names
/// none.
pub fn move_title(m: &Move) -> String {
    title_name(m.carries.connector.as_deref().unwrap_or("")).unwrap_or_else(|| "Order".to_string())
}

/// An answer that the thinker gave alone: `q1: No. Leave the tests folder out. Why: …`.
pub fn answer_line(answer: &OrderAnswer) -> String {
    match answer.why.as_ref().filter(|w| !w.trim().is_empty()) {
        Some(why) => format!("{}: {} Why: {why}", answer.question, answer.text),
        None => format!("{}: {}", answer.question, answer.text),
    }
}

/// The help of the UNVERIFIED label on a `connect` move with a report.
pub const REPORT_UNVERIFIED: &str = "Nothing grades the document that the connector returned: it \
                                     is unverified";

/// An `order` event in words, by its `stage`, with its connector's name.
pub fn order_event_words(fields: &Map<String, Value>) -> String {
    let get = |key: &str| text(fields, key).filter(|v| !v.is_empty());
    let order = match (get("order"), get("move")) {
        (Some(id), _) => format!("Order {id}"),
        (None, Some(m)) => format!("The order of {m}"),
        (None, None) => "The order".to_string(),
    };
    let connector = get("connector").unwrap_or("");
    let (to, who) = (the_connector(connector), the_connector_starts(connector));
    let or_dash = |key: &str| get(key).unwrap_or("–").to_string();
    match get("stage").unwrap_or("") {
        "held" => format!("{order} is held. It waits for your approve."),
        "submitted" if fields.get("adopted") == Some(&Value::Bool(true)) => {
            format!("{order} is at {to}. The brain found it there again.")
        }
        "submitted" => format!("{order} went to {to}."),
        "step" => format!("{order} is at the state {}.", or_dash("state")),
        "question" => format!("{who} asks {}: {}", or_dash("question"), or_dash("text")),
        "answered" => format!(
            "{} has an answer from {}: {}",
            or_dash("question"),
            or_dash("by"),
            or_dash("text")
        ),
        "alarm" => format!(
            "{who} raised the alarm {}: {}",
            or_dash("alarm"),
            or_dash("detail")
        ),
        "stopped" => format!("{order} stopped at a limit: {}", or_dash("reason")),
        "extended" if fields.get("refused").is_some_and(|r| !r.is_null()) => format!(
            "{order} has no new limits. {who} refused the extension: {}",
            or_dash("refused")
        ),
        "extended" => {
            // The config's ceilings, one key for each limit: the event's numbers but its `seq`.
            let limits: Figures = fields
                .iter()
                .filter(|(key, _)| key.as_str() != "seq")
                .filter_map(|(key, value)| value.as_f64().map(|n| (key.clone(), n)))
                .collect();
            match limits_line(&limits) {
                Some(l) => format!("{order} has new limits: {l}."),
                None => format!("{order} has new limits."),
            }
        }
        "shipped" => format!("{order} shipped."),
        "ended" => {
            let mut words = format!("{order} ended: {}", or_dash("end"));
            if let Some(reason) = get("reason") {
                words.push_str(&format!(", {reason}"));
            }
            if let Some(branch) = get("branch") {
                words.push_str(&format!(" · {branch}"));
            }
            words
        }
        "unreachable" => format!("{who} does not answer: {}", or_dash("error")),
        "" => format!("{order} changed."),
        other => format!("{order}: {other}"),
    }
}

#[cfg(test)]
#[path = "order_tests.rs"]
mod tests;
