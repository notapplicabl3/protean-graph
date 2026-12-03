//! An aemorph on the wire (`~/protean/docs/console-api.md` § Aemorphs, the capability
//! `aemorphs`): one entry of `GET /aemorphs`, one aemorph as `GET /aemorph` and `POST /aemorphs`
//! give it, and the answer of `POST /aemorph/meta`; with the capability `aemorph_keeper`, a row of
//! the log and one entry whole (`GET /aemorph/log`); with `aemorph_steer`, the operator's words of
//! a steer on its row and its entry. Read leniently, as `models.rs` reads the others: a field that
//! is absent, null or of another type reads as its default.

use super::{lenient, lenient_object};
use serde::Deserialize;

/// The `state` of an aemorph while its keeper writes (leg B2 of the brain).
pub const UPDATING: &str = "updating";

/// One aemorph of `GET /aemorphs`: its name, its marks, its times, how many chats hold a turn,
/// and its state.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct AemorphSummary {
    #[serde(deserialize_with = "lenient")]
    pub id: String,
    #[serde(deserialize_with = "lenient")]
    pub name: String,
    #[serde(deserialize_with = "lenient")]
    pub pinned: bool,
    #[serde(deserialize_with = "lenient")]
    pub archived: bool,
    /// UTC, ISO seconds: when it was made.
    #[serde(deserialize_with = "lenient")]
    pub created: String,
    /// The `when` of the newest turn of any of its chats, else `created`.
    #[serde(deserialize_with = "lenient")]
    pub last: String,
    /// How many of its chats hold a turn.
    #[serde(deserialize_with = "lenient")]
    pub chats: i64,
    /// `idle` or `updating`.
    #[serde(deserialize_with = "lenient")]
    pub state: String,
}

impl AemorphSummary {
    /// Its keeper writes its texts now.
    pub fn is_updating(&self) -> bool {
        self.state == UPDATING
    }
}

/// `GET /aemorphs`: each aemorph, the last activity first.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct AemorphIndex {
    #[serde(deserialize_with = "lenient")]
    pub aemorphs: Vec<AemorphSummary>,
}

/// The bounds in characters of the two texts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct AemorphBounds {
    #[serde(deserialize_with = "lenient")]
    pub instructions: i64,
    #[serde(deserialize_with = "lenient")]
    pub memory: i64,
}

/// One aemorph, as `GET /aemorph` and `POST /aemorphs` give it: the keys of the list, then the
/// text of its creation, its two texts and their bounds. With the capability `aemorph_keeper`,
/// also what the keeper spent and the last 100 rows of its log, newest first; a start from a chat
/// adds the chat that moved.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Aemorph {
    #[serde(deserialize_with = "lenient")]
    pub id: String,
    #[serde(deserialize_with = "lenient")]
    pub name: String,
    #[serde(deserialize_with = "lenient")]
    pub pinned: bool,
    #[serde(deserialize_with = "lenient")]
    pub archived: bool,
    #[serde(deserialize_with = "lenient")]
    pub created: String,
    #[serde(deserialize_with = "lenient")]
    pub last: String,
    #[serde(deserialize_with = "lenient")]
    pub chats: i64,
    #[serde(deserialize_with = "lenient")]
    pub state: String,
    /// The text that the creation sent; `None` when it is not a string.
    #[serde(deserialize_with = "lenient")]
    pub about: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub instructions: String,
    #[serde(deserialize_with = "lenient")]
    pub memory: String,
    /// `None` when the answer has no object here.
    #[serde(deserialize_with = "lenient_object")]
    pub bounds: Option<AemorphBounds>,
    /// The sum of the cost of each log entry: what the keeper spent on the aemorph. `None` from a
    /// lobby without `aemorph_keeper`.
    #[serde(deserialize_with = "lenient")]
    pub keeper_usd: Option<f64>,
    /// The last 100 rows of the log, newest first.
    #[serde(deserialize_with = "lenient")]
    pub log: Vec<AemorphLogRow>,
    /// The chat that a start from a chat moved into the aemorph.
    #[serde(deserialize_with = "lenient")]
    pub moved: Option<String>,
}

impl Aemorph {
    /// Its keeper writes its texts now.
    pub fn is_updating(&self) -> bool {
        self.state == UPDATING
    }

    /// The text `text` as the lobby holds it.
    pub fn text(&self, text: AemorphText) -> &str {
        match text {
            AemorphText::Instructions => &self.instructions,
            AemorphText::Memory => &self.memory,
        }
    }

    /// The bound in characters of `text`; `None` when the answer names none.
    pub fn bound(&self, text: AemorphText) -> Option<i64> {
        let bounds = self.bounds?;
        let bound = match text {
            AemorphText::Instructions => bounds.instructions,
            AemorphText::Memory => bounds.memory,
        };
        (bound > 0).then_some(bound)
    }

    /// Its entry in the list's form.
    pub fn summary(&self) -> AemorphSummary {
        AemorphSummary {
            id: self.id.clone(),
            name: self.name.clone(),
            pinned: self.pinned,
            archived: self.archived,
            created: self.created.clone(),
            last: self.last.clone(),
            chats: self.chats,
            state: self.state.clone(),
        }
    }
}

/// `POST /aemorph/meta`'s `200`: the `meta` object, the three values after the write.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct AemorphMeta {
    #[serde(deserialize_with = "lenient")]
    pub name: String,
    #[serde(deserialize_with = "lenient")]
    pub pinned: bool,
    #[serde(deserialize_with = "lenient")]
    pub archived: bool,
}

/// One of the two texts of an aemorph, as the wire names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AemorphText {
    Instructions,
    Memory,
}

impl AemorphText {
    /// The two, in the log's order.
    pub const BOTH: [AemorphText; 2] = [AemorphText::Instructions, AemorphText::Memory];

    /// Its name on the wire: `instructions` or `memory`.
    pub fn wire(self) -> &'static str {
        match self {
            AemorphText::Instructions => "instructions",
            AemorphText::Memory => "memory",
        }
    }

    /// The text that the wire names `name`.
    pub fn parse(name: &str) -> Option<AemorphText> {
        AemorphText::BOTH.into_iter().find(|t| t.wire() == name)
    }
}

/// The `who` of an entry that the keeper wrote.
pub const KEEPER: &str = "keeper";
/// The `kind` of a keeper call after an exchange.
pub const REFRESH: &str = "refresh";
/// The `kind` of the entries of a creation.
pub const START: &str = "start";
/// The `kind` of a keeper call that the operator's words started (capability `aemorph_steer`).
pub const STEER: &str = "steer";

/// One row of the log, as `GET /aemorph` gives it in `log`: every key of an entry but its texts.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct AemorphLogRow {
    /// Its 1-based line in the log.
    #[serde(deserialize_with = "lenient")]
    pub n: i64,
    /// UTC, ISO seconds.
    #[serde(deserialize_with = "lenient")]
    pub when: String,
    /// `keeper` or `operator`.
    #[serde(deserialize_with = "lenient")]
    pub who: String,
    /// `start`, `refresh`, `edit`, `restore`, or with `aemorph_steer` `steer`.
    #[serde(deserialize_with = "lenient")]
    pub kind: String,
    /// The chat of a refresh, or the chat that a start from a chat moved.
    #[serde(deserialize_with = "lenient")]
    pub chat: Option<String>,
    /// The 1-based line of the seat's turn of a refresh, in its chat's transcript.
    #[serde(deserialize_with = "lenient")]
    pub turn: Option<i64>,
    #[serde(deserialize_with = "lenient")]
    pub why: Option<String>,
    /// What a keeper call spent; `None` for the operator.
    #[serde(deserialize_with = "lenient")]
    pub cost_usd: Option<f64>,
    /// The texts that the entry changed, by their wire names.
    #[serde(deserialize_with = "lenient")]
    pub changed: Vec<String>,
    /// Why a keeper call changed nothing: `timed_out`, `no_receipt`, `cap_hit`, `refused`,
    /// `shape` or `interrupted`.
    #[serde(deserialize_with = "lenient")]
    pub error: Option<String>,
    /// The texts that the keeper sent over their bound.
    #[serde(deserialize_with = "lenient")]
    pub refused: Vec<String>,
    /// The operator's words of a steer (capability `aemorph_steer`); `None` on each other row.
    #[serde(deserialize_with = "lenient")]
    pub steer: Option<String>,
}

impl AemorphLogRow {
    /// The keeper call of a steer: the operator's words changed the aemorph.
    pub fn is_steer(&self) -> bool {
        self.kind == STEER
    }

    /// The texts that it changed, in the order instructions, memory; an unknown name is skipped.
    pub fn changes(&self) -> Vec<AemorphText> {
        AemorphText::BOTH
            .into_iter()
            .filter(|t| self.changed.iter().any(|c| c == t.wire()))
            .collect()
    }

    /// The keeper wrote it.
    pub fn by_keeper(&self) -> bool {
        self.who == KEEPER
    }
}

/// The two texts of an entry, before or after it: `None` for a text that it did not change.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct AemorphTexts {
    #[serde(deserialize_with = "lenient")]
    pub instructions: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub memory: Option<String>,
}

impl AemorphTexts {
    pub fn get(&self, text: AemorphText) -> Option<&str> {
        match text {
            AemorphText::Instructions => self.instructions.as_deref(),
            AemorphText::Memory => self.memory.as_deref(),
        }
    }
}

/// One entry of the log whole, as `GET /aemorph/log` gives it in `entry`: its row, and the text
/// of before and of after for each text that it changed.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct AemorphEntry {
    #[serde(flatten)]
    pub row: AemorphLogRow,
    #[serde(deserialize_with = "lenient")]
    pub before: AemorphTexts,
    #[serde(deserialize_with = "lenient")]
    pub after: AemorphTexts,
}

#[cfg(test)]
#[path = "models_aemorph_tests.rs"]
mod tests;
