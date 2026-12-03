//! The beat's and the connectors' wire (`~/protean/docs/console-api.md` § Snapshot, § The beat,
//! § The worker's question, § Connectors): the order in flight, what waits for `approve` (`held`
//! with its units, and a held order's rows and limits), what a `reply` and a `connect` move
//! carry, the node registry (`graph.nodes`, `graph.beat`) and what triage found
//! (`fired.triggers`). An order of any connector reads the same way: the parts that only one
//! connector has arrive as rows. Read leniently, as `models.rs` reads the others: a field that is
//! absent, null or of another type reads as its default, and an unknown key is ignored.

use std::collections::BTreeMap;

use super::{Predicate, lenient};
use serde::Deserialize;
use serde::de::Deserializer;
use serde_json::{Map, Value};

/// The capability of a brain with at least one connector on.
pub const CONNECTORS: &str = "connectors";
/// The capability of a brain that walks the beat: the phase names, `graph.beat`, the triggers, a
/// unit's question and the `reply` move.
pub const BEAT: &str = "beat";

/// An order's figures by name: its limits (`max_usd`, and one key for each other limit of its
/// connector) or its spend (`cost_usd`, and the service's other figures). A value that is not a
/// number is left out.
pub type Figures = BTreeMap<String, f64>;

/// Reads `Figures` leniently: an object's numbers; anything else is empty.
fn figures<'de, D>(deserializer: D) -> Result<Figures, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(match Value::deserialize(deserializer)? {
        Value::Object(fields) => fields
            .into_iter()
            .filter_map(|(key, value)| value.as_f64().map(|n| (key, n)))
            .collect(),
        _ => Figures::new(),
    })
}

/// `ceilings.connectors_usd`: the connectors' cost figure for the session's orders, the
/// services' own estimate, booked in `cost_usd` and never counted against the allowance. It
/// reads leniently by itself (absent, null or not a number is `None`), so its field in
/// `Ceilings` takes no attribute.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Booked(pub Option<f64>);

impl<'de> Deserialize<'de> for Booked {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Booked, D::Error> {
        Ok(Booked(Value::deserialize(deserializer)?.as_f64()))
    }
}

/// One row of an order, which its connector builds: a short label and one line of text.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct OrderRow {
    #[serde(deserialize_with = "lenient")]
    pub label: String,
    #[serde(deserialize_with = "lenient")]
    pub text: String,
}

/// One open question of the order, which the thinker answers (never the operator).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct OrderQuestion {
    #[serde(deserialize_with = "lenient")]
    pub id: String,
    #[serde(deserialize_with = "lenient")]
    pub question: String,
    #[serde(deserialize_with = "lenient")]
    pub context: String,
    #[serde(deserialize_with = "lenient")]
    pub options: Vec<String>,
    #[serde(deserialize_with = "lenient")]
    pub suggested: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub reversible: Option<bool>,
    #[serde(deserialize_with = "lenient")]
    pub default: Option<String>,
    /// The thinker's answer once it gave one; `None` while it waits.
    #[serde(deserialize_with = "lenient")]
    pub reply: Option<String>,
}

/// The snapshot's `order`: the order in flight as the brain last read it, of any connector.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Order {
    /// The name of the order's connector.
    #[serde(deserialize_with = "lenient")]
    pub connector: String,
    /// The `connect` move of the order.
    #[serde(rename = "move", deserialize_with = "lenient")]
    pub move_id: String,
    /// The service's id of the order; `None` before the submit is confirmed.
    #[serde(deserialize_with = "lenient")]
    pub id: Option<String>,
    /// The service's word for its state, or the brain's stage (`pending`).
    #[serde(deserialize_with = "lenient")]
    pub state: String,
    /// How the order goes, as its connector shows it, in their order.
    #[serde(deserialize_with = "lenient")]
    pub rows: Vec<OrderRow>,
    /// `cost_usd`, and the service's other figures; empty before the submit.
    #[serde(deserialize_with = "figures")]
    pub spend: Figures,
    /// The config's ceilings, which the submit carried.
    #[serde(deserialize_with = "figures")]
    pub limits: Figures,
    #[serde(deserialize_with = "lenient")]
    pub questions: Vec<OrderQuestion>,
    /// The service's own summary; `""` when it gave none.
    #[serde(deserialize_with = "lenient")]
    pub summary: String,
    /// Whether the service answered the last request; `None` when the brain does not say.
    #[serde(deserialize_with = "lenient")]
    pub reachable: Option<bool>,
}

impl Order {
    /// The service did not answer the last request. An absent `reachable` claims nothing.
    pub fn unreachable(&self) -> bool {
        self.reachable == Some(false)
    }
}

/// A plan's unit while it is held.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct HeldUnit {
    #[serde(deserialize_with = "lenient")]
    pub id: String,
    #[serde(deserialize_with = "lenient")]
    pub intent: String,
    #[serde(deserialize_with = "lenient")]
    pub summary: String,
    #[serde(deserialize_with = "lenient")]
    pub needs: Vec<String>,
    #[serde(deserialize_with = "lenient")]
    pub predicates: Vec<Predicate>,
}

/// What waits for `approve`: in `hold`, a plan, a retry or an explore; in either mode, an order.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Held {
    /// `plan`, `retry`, `explore` or `order`.
    #[serde(deserialize_with = "lenient")]
    pub kind: String,
    #[serde(deserialize_with = "lenient")]
    pub approved: bool,
    /// How many thoughts the session had when it was held.
    #[serde(deserialize_with = "lenient")]
    pub thoughts: i64,
    #[serde(deserialize_with = "lenient")]
    pub units: Vec<HeldUnit>,
    #[serde(deserialize_with = "lenient")]
    pub unit: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub attempt: Option<i64>,
    /// An explore's or an order's move id.
    #[serde(rename = "move", deserialize_with = "lenient")]
    pub move_id: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub brief: Option<String>,
    #[serde(flatten)]
    pub order: HeldOrder,
}

impl Held {
    /// What Approve releases: `plan (u-1, u-2)`, `retry of u-1 (attempt 2)` or `explore (m2)`.
    pub fn label(&self) -> String {
        let or_unknown = |s: &Option<String>| s.clone().unwrap_or_else(|| "?".to_string());
        match self.kind.as_str() {
            "plan" => {
                let ids: Vec<&str> = self.units.iter().map(|u| u.id.as_str()).collect();
                format!("plan ({})", ids.join(", "))
            }
            "retry" => {
                let attempt = self
                    .attempt
                    .map(|a| a.to_string())
                    .unwrap_or_else(|| "?".to_string());
                format!("retry of {} (attempt {attempt})", or_unknown(&self.unit))
            }
            "explore" | "order" => format!("{} ({})", self.kind, or_unknown(&self.move_id)),
            other => other.to_string(),
        }
    }
}

/// What a held order adds to `held` (kind `order`): its connector, the rows that say what it
/// asks for, and the config's limits. Its move is `held.move`, and the order's one unit, when it
/// has one, is in `held.units`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct HeldOrder {
    #[serde(deserialize_with = "lenient")]
    pub connector: String,
    #[serde(deserialize_with = "lenient")]
    pub rows: Vec<OrderRow>,
    #[serde(deserialize_with = "figures")]
    pub limits: Figures,
}

/// One answer that the thinker gave alone to a question of the order.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct OrderAnswer {
    #[serde(deserialize_with = "lenient")]
    pub question: String,
    #[serde(deserialize_with = "lenient")]
    pub text: String,
    #[serde(deserialize_with = "lenient")]
    pub why: Option<String>,
}

/// The pointers that a `reply` and a `connect` move carry beside the others of `Move`: a reply's
/// `unit` (or an order's one unit) and `answer`; an order's connector, its id, and the `answers`
/// that the thinker gave alone. A reply to the order's question has that id in `Move::question`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct MoveCarries {
    #[serde(deserialize_with = "lenient")]
    pub unit: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub answer: Option<String>,
    /// The reason of a reply to the order's question, when the move carries one.
    #[serde(deserialize_with = "lenient")]
    pub why: Option<String>,
    /// The connector that a `connect` move names.
    #[serde(deserialize_with = "lenient")]
    pub connector: Option<String>,
    /// The service's id of the order.
    #[serde(deserialize_with = "lenient")]
    pub order: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub answers: Vec<OrderAnswer>,
    /// The thought's standing as this move left it (`moves[].standing`): the flow draws it as the
    /// reply under the move's group. Empty on a record from before the field.
    #[serde(deserialize_with = "lenient")]
    pub standing: String,
}

/// One node of the registry (`graph.nodes`), in declaration order.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct RegistryNode {
    #[serde(deserialize_with = "lenient")]
    pub id: String,
    #[serde(deserialize_with = "lenient")]
    pub name: String,
    /// `runtime` or `thinker`.
    #[serde(deserialize_with = "lenient")]
    pub fired_by: String,
    #[serde(deserialize_with = "lenient")]
    pub always: bool,
    #[serde(deserialize_with = "lenient")]
    pub after: Vec<String>,
    #[serde(deserialize_with = "lenient")]
    pub before: Vec<String>,
    #[serde(deserialize_with = "lenient")]
    pub brings: Vec<String>,
    #[serde(deserialize_with = "lenient")]
    pub within: Vec<String>,
    #[serde(deserialize_with = "lenient")]
    pub queued: bool,
    #[serde(deserialize_with = "lenient")]
    pub seats: Vec<String>,
}

/// One phase of the beat (`graph.beat`) with its steps in order.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct BeatPhase {
    #[serde(deserialize_with = "lenient")]
    pub name: String,
    #[serde(deserialize_with = "lenient")]
    pub steps: Vec<String>,
}

/// The node registry as data (the snapshot's `graph`): its nodes and the beat's phases. Both are
/// empty on a record from before the beat.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Registry {
    #[serde(deserialize_with = "lenient")]
    pub nodes: Vec<RegistryNode>,
    #[serde(deserialize_with = "lenient")]
    pub beat: Vec<BeatPhase>,
}

impl Registry {
    /// The registry of a snapshot's raw `graph`; empty when it is absent or not an object.
    pub fn of(graph: &Value) -> Registry {
        if graph.is_object() {
            serde_json::from_value(graph.clone()).unwrap_or_default()
        } else {
            Registry::default()
        }
    }
}

/// The phases of every beat, in their fixed order, when the snapshot does not list them.
pub const PHASES: [&str; 4] = ["open", "schedule", "step", "close"];

/// One thing triage found (`fired.triggers`): `question u-1` is the kind `question` on `u-1`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Trigger {
    pub kind: String,
    pub on: String,
}

impl Trigger {
    /// `question u-1` as its kind and its id; a line with no space is a kind alone.
    pub fn parse(line: &str) -> Trigger {
        let line = line.trim();
        match line.split_once(' ') {
            Some((kind, on)) => Trigger {
                kind: kind.to_string(),
                on: on.trim().to_string(),
            },
            None => Trigger {
                kind: line.to_string(),
                on: String::new(),
            },
        }
    }

    /// The triggers of a firing set's fields (the snapshot's `fired` or a `fired` event); empty
    /// on a record from before the field.
    pub fn list(fields: &Map<String, Value>) -> Vec<String> {
        match fields.get("triggers") {
            Some(Value::Array(items)) => items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect(),
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
#[path = "models_beat_tests.rs"]
mod tests;
