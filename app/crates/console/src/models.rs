//! The snapshot and its parts, the lobby's session index, and the events on the stream. Every
//! read is lenient: an unknown field is ignored, and a field that is absent, null or of another
//! type reads as its default (`None` for an `Option`). So a snapshot from a newer or an older
//! brain still decodes. The field names follow the contract's § Snapshot and § The lobby.

use crate::document::Artifacts;
use serde::Deserialize;
use serde::de::{DeserializeOwned, Deserializer};
use serde_json::{Map, Value};

/// The chat seat's turn, transcript and answer.
#[path = "models_chat.rs"]
pub mod chat;
pub use chat::{ChatAnswer, ChatLog, ChatTurn};
#[path = "models_beat.rs"]
pub mod beat;
pub use beat::{Held, HeldUnit};
#[path = "models_files.rs"]
pub mod files;
pub use files::{FileEntry, FileIndex, Thought};
#[path = "models_aemorph.rs"]
pub mod aemorph;
#[path = "models_meta.rs"]
pub mod meta;

/// Reads one field leniently: absent, null or of another type gives the default.
pub(crate) fn lenient<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned + Default,
{
    let value = Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// Reads one object field leniently: only a JSON object gives `Some` (serde would read a list
/// into a struct too).
pub(crate) fn lenient_object<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    match Value::deserialize(deserializer)? {
        value @ Value::Object(_) => Ok(serde_json::from_value(value).ok()),
        _ => Ok(None),
    }
}

/// `auto` or `hold`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    Auto,
    Hold,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Auto => "auto",
            Mode::Hold => "hold",
        }
    }

    pub fn parse(text: &str) -> Option<Mode> {
        match text {
            "auto" => Some(Mode::Auto),
            "hold" => Some(Mode::Hold),
            _ => None,
        }
    }
}

/// The session as the brain publishes it. The only source of the app's state.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Snapshot {
    #[serde(deserialize_with = "lenient")]
    pub task: String,
    /// The thought record; `None` from a brain that publishes none.
    #[serde(deserialize_with = "lenient")]
    pub thought: Option<ThoughtRecord>,
    #[serde(deserialize_with = "lenient")]
    pub workspace: String,
    /// The repo the workspace is a clone of; `_root` when none was named.
    #[serde(deserialize_with = "lenient")]
    pub project: String,
    #[serde(deserialize_with = "lenient")]
    pub live: bool,
    #[serde(deserialize_with = "lenient")]
    pub tick: i64,
    /// `None` while running; `stopped`, `interrupted`; `done` only on a record of runs 1-6.
    #[serde(deserialize_with = "lenient")]
    pub terminal: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub stop_reason: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub paused: bool,
    /// `auto` or `hold` as the brain wrote it. `Snapshot::mode` reads it.
    #[serde(rename = "mode", deserialize_with = "lenient")]
    pub mode_text: String,
    #[serde(deserialize_with = "lenient")]
    pub held: Option<Held>,
    #[serde(deserialize_with = "lenient")]
    pub awaiting_thought: bool,
    /// The model call in flight; `None` when none is, and on an older record.
    #[serde(deserialize_with = "lenient")]
    pub doing: Option<Doing>,
    /// The latest tick's firing set, as raw JSON for display.
    #[serde(deserialize_with = "lenient")]
    pub fired: Value,
    /// The node registry, as raw JSON for display.
    #[serde(deserialize_with = "lenient")]
    pub graph: Value,
    #[serde(deserialize_with = "lenient")]
    pub cost_usd: f64,
    #[serde(deserialize_with = "lenient")]
    pub ceilings: Option<Ceilings>,
    /// Per seat token prices, as raw JSON for display.
    #[serde(deserialize_with = "lenient")]
    pub prices: Value,
    #[serde(deserialize_with = "lenient")]
    pub units: Vec<Unit>,
    #[serde(deserialize_with = "lenient")]
    pub moves: Vec<Move>,
    /// The documents the session's branches committed: each branch, its tip, its changed paths.
    /// `None` from a brain that publishes none. `GET /file` serves exactly these paths.
    #[serde(deserialize_with = "lenient_object")]
    pub artifacts: Option<Artifacts>,
    /// The running summary of what the session delivered, as raw JSON for display.
    #[serde(deserialize_with = "lenient")]
    pub delivered: Value,
    /// The tip of `task/<task>` at the latest integration: the session's accepted work. `None`
    /// before the first integrated unit, and from a brain that does not publish it.
    #[serde(deserialize_with = "lenient")]
    pub accepted: Option<String>,
    /// The latest landing of the accepted work in the project's repository (the lobby's
    /// `POST /land`). `None` before the first landing, and from an older brain.
    #[serde(deserialize_with = "lenient_object")]
    pub landed: Option<Landed>,
    /// The open questions.
    #[serde(deserialize_with = "lenient")]
    pub questions: Vec<Question>,
    /// The operator's thoughts, in order.
    #[serde(deserialize_with = "lenient")]
    pub thoughts: Vec<Thought>,
    #[serde(deserialize_with = "lenient_object")]
    pub order: Option<beat::Order>,
    /// What the brain serves beyond the frozen contract. A string the client does not know is kept
    /// and never acted on.
    #[serde(deserialize_with = "lenient")]
    pub capabilities: Vec<String>,
    #[serde(deserialize_with = "lenient")]
    pub log_bytes: u64,
    #[serde(deserialize_with = "lenient")]
    pub transcript_bytes: u64,
}

impl Snapshot {
    /// The mode in force; `None` when the brain wrote a value this client does not know.
    pub fn mode(&self) -> Option<Mode> {
        if self.mode_text.is_empty() {
            return Some(Mode::Auto);
        }
        Mode::parse(&self.mode_text)
    }

    /// The brain refuses every operation: the operator closed it, it was abandoned, or it is a
    /// record of runs 1-6 that ended `done`.
    pub fn is_closed(&self) -> bool {
        self.terminal.as_deref() == Some("done")
            || matches!(
                self.stop_reason.as_deref(),
                Some("abandoned") | Some("closed")
            )
    }

    /// The open question with this id.
    pub fn open_question(&self, id: &str) -> Option<&Question> {
        self.questions
            .iter()
            .find(|q| q.id == id && q.status == "open")
    }

    /// Whether the brain lists this capability.
    pub fn supports(&self, capability: &str) -> bool {
        self.capabilities.iter().any(|c| c == capability)
    }

    /// The commit a landing pushes: `accepted`, when it names one.
    pub fn accepted_tip(&self) -> Option<&str> {
        self.accepted.as_deref().filter(|tip| !tip.is_empty())
    }
}

/// One landing: the branch the lobby pushed into the project's repository. The same object is
/// the snapshot's `landed` and the answer to `POST /land`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Landed {
    /// `protean/<task>`.
    #[serde(deserialize_with = "lenient")]
    pub branch: String,
    /// The commit that the push sent.
    #[serde(deserialize_with = "lenient")]
    pub tip: String,
    /// The absolute path of the project's repository.
    #[serde(deserialize_with = "lenient")]
    pub repo: String,
    /// UTC, ISO seconds.
    #[serde(deserialize_with = "lenient")]
    pub when: String,
}

/// The thought record: the seed, where it stands, what is open, what was decided, the seed's files.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ThoughtRecord {
    #[serde(deserialize_with = "lenient")]
    pub thought: String,
    #[serde(deserialize_with = "lenient")]
    pub standing: String,
    #[serde(deserialize_with = "lenient")]
    pub open: Vec<OpenItem>,
    #[serde(deserialize_with = "lenient")]
    pub decided: Vec<Decision>,
    #[serde(deserialize_with = "lenient")]
    pub files: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct OpenItem {
    #[serde(deserialize_with = "lenient")]
    pub id: String,
    #[serde(deserialize_with = "lenient")]
    pub line: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Decision {
    #[serde(deserialize_with = "lenient")]
    pub text: String,
    #[serde(deserialize_with = "lenient")]
    pub created: String,
    #[serde(deserialize_with = "lenient")]
    pub think: i64,
}

/// The ceilings in force; a brain before the allowance gives only `max_usd` and `max_ticks`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Ceilings {
    #[serde(deserialize_with = "lenient")]
    pub max_usd: f64,
    #[serde(deserialize_with = "lenient")]
    pub max_ticks: i64,
    #[serde(deserialize_with = "lenient")]
    pub extra_usd: f64,
    #[serde(deserialize_with = "lenient")]
    pub extra_ticks: i64,
    #[serde(deserialize_with = "lenient")]
    pub accrued_usd: Option<f64>,
    #[serde(deserialize_with = "lenient")]
    pub allowance_usd: Option<f64>,
    #[serde(deserialize_with = "lenient")]
    pub counted_usd: Option<f64>,
    #[serde(deserialize_with = "lenient")]
    pub active_seconds: Option<f64>,
    #[serde(deserialize_with = "lenient")]
    pub director_call_usd: Option<f64>,
    #[serde(deserialize_with = "lenient")]
    pub worker_call_usd: Option<f64>,
    #[serde(deserialize_with = "lenient")]
    pub reader_call_usd: Option<f64>,
    #[serde(deserialize_with = "lenient")]
    pub reader_max_usd: Option<f64>,
    #[serde(deserialize_with = "lenient")]
    pub reader_usd: Option<f64>,
    #[serde(deserialize_with = "lenient")]
    pub describer_call_usd: Option<f64>,
    #[serde(deserialize_with = "lenient")]
    pub describer_max_usd: Option<f64>,
    #[serde(deserialize_with = "lenient")]
    pub describer_usd: Option<f64>,
    pub connectors_usd: beat::Booked,
}

impl Ceilings {
    /// The session's dollar ceiling: the allowance when the brain publishes one, else `max_usd`.
    pub fn dollar_ceiling(&self) -> f64 {
        self.allowance_usd.unwrap_or(self.max_usd)
    }
}

/// The model call in flight, as the brain's own record names it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct Doing {
    #[serde(deserialize_with = "lenient")]
    pub call: String,
    /// `director` (the thinker), `worker`, `reader` or `describer`.
    #[serde(deserialize_with = "lenient")]
    pub seat: String,
    #[serde(deserialize_with = "lenient")]
    pub unit: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub attempt: i64,
    #[serde(deserialize_with = "lenient")]
    pub tick: i64,
    #[serde(deserialize_with = "lenient")]
    pub since: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub walk: Option<String>,
}

impl Default for Doing {
    /// An attempt the brain does not name is the first.
    fn default() -> Doing {
        Doing {
            call: String::new(),
            seat: String::new(),
            unit: None,
            attempt: 1,
            tick: 0,
            since: None,
            walk: None,
        }
    }
}

/// One predicate of a unit.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Predicate {
    #[serde(deserialize_with = "lenient")]
    pub kind: String,
    #[serde(deserialize_with = "lenient")]
    pub args: Value,
    /// `Some(false)` only on a delivery-only predicate; absent means retained.
    #[serde(deserialize_with = "lenient")]
    pub retain: Option<bool>,
    #[serde(deserialize_with = "lenient")]
    pub parents: Option<Vec<String>>,
    #[serde(deserialize_with = "lenient")]
    pub children: Option<Vec<String>>,
    #[serde(deserialize_with = "lenient")]
    pub protected: Option<Vec<String>>,
}

/// One unit of the Tasks list.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Unit {
    #[serde(deserialize_with = "lenient")]
    pub id: String,
    #[serde(deserialize_with = "lenient")]
    pub intent: String,
    /// One plain sentence for the operator; `""` when the brain gave none.
    #[serde(deserialize_with = "lenient")]
    pub summary: String,
    #[serde(deserialize_with = "lenient")]
    pub status: String,
    #[serde(deserialize_with = "lenient")]
    pub attempts: i64,
    #[serde(deserialize_with = "lenient")]
    pub needs: Vec<String>,
    #[serde(deserialize_with = "lenient")]
    pub integrated: bool,
    #[serde(deserialize_with = "lenient")]
    pub predicates: Vec<Predicate>,
    #[serde(deserialize_with = "lenient")]
    pub question: Option<String>,
}

/// One question. The snapshot carries the open ones.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct Question {
    #[serde(deserialize_with = "lenient")]
    pub id: String,
    /// `director` (the thinker) or `runtime`.
    #[serde(deserialize_with = "lenient")]
    pub asker: String,
    /// `question` for the thinker; `invalid_plan`, `no_progress`, `stale_tip`, `cap_hit`,
    /// `unknown_spend`, `reader_cap` or `order_stopped` for the runtime.
    #[serde(deserialize_with = "lenient")]
    pub reason: String,
    #[serde(deserialize_with = "lenient")]
    pub text: String,
    #[serde(deserialize_with = "lenient")]
    pub created: String,
    #[serde(deserialize_with = "lenient")]
    pub status: String,
    #[serde(deserialize_with = "lenient")]
    pub answer: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub actor: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub disposition: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub context: Map<String, Value>,
}

impl Default for Question {
    /// A question without a status is open.
    fn default() -> Question {
        Question {
            id: String::new(),
            asker: String::new(),
            reason: String::new(),
            text: String::new(),
            created: String::new(),
            status: "open".to_string(),
            answer: None,
            actor: None,
            disposition: None,
            context: Map::new(),
        }
    }
}

/// One option of an ideas move.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Idea {
    #[serde(deserialize_with = "lenient")]
    pub id: String,
    #[serde(rename = "case", deserialize_with = "lenient")]
    pub case_line: String,
    #[serde(deserialize_with = "lenient")]
    pub cost: String,
    #[serde(deserialize_with = "lenient")]
    pub serves: String,
}

/// One move, as the brain recorded it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Move {
    #[serde(deserialize_with = "lenient")]
    pub id: String,
    /// `ideas`, `explore`, `task`, `ask`, `rest`, `reply` or `connect`.
    #[serde(deserialize_with = "lenient")]
    pub kind: String,
    #[serde(deserialize_with = "lenient")]
    pub line: String,
    #[serde(deserialize_with = "lenient")]
    pub cost_usd: f64,
    /// The brain's word, verbatim.
    #[serde(deserialize_with = "lenient")]
    pub outcome: String,
    #[serde(deserialize_with = "lenient")]
    pub branch: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub units: Vec<String>,
    #[serde(deserialize_with = "lenient")]
    pub question: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub ideas: Vec<Idea>,
    #[serde(deserialize_with = "lenient")]
    pub brief: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub report: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub unverified: bool,
    #[serde(flatten)]
    pub carries: beat::MoveCarries,
}

/// One event line of the log: `ts`, `event`, and every other field as given.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Event {
    #[serde(default, deserialize_with = "lenient")]
    pub ts: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub event: String,
    #[serde(flatten)]
    pub fields: Map<String, Value>,
}

impl Event {
    /// One field as given.
    pub fn field(&self, name: &str) -> Option<&Value> {
        self.fields.get(name)
    }
}

/// One session as `GET /sessions` lists it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct SessionSummary {
    #[serde(deserialize_with = "lenient")]
    pub task: String,
    /// The seed thought.
    #[serde(deserialize_with = "lenient")]
    pub thought: String,
    #[serde(deserialize_with = "lenient")]
    pub project: String,
    #[serde(deserialize_with = "lenient")]
    pub workspace: String,
    #[serde(deserialize_with = "lenient")]
    pub created: String,
    #[serde(deserialize_with = "lenient")]
    pub tick: i64,
    #[serde(deserialize_with = "lenient")]
    pub cost_usd: f64,
    #[serde(deserialize_with = "lenient")]
    pub terminal: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub stop_reason: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub paused: bool,
    #[serde(rename = "mode", deserialize_with = "lenient")]
    pub mode_text: String,
    #[serde(deserialize_with = "lenient")]
    pub awaiting_thought: bool,
    #[serde(deserialize_with = "lenient")]
    pub open_questions: i64,
    /// The held progression in a few words; `None` when nothing is held.
    #[serde(deserialize_with = "lenient")]
    pub held: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub held_approved: Option<bool>,
    #[serde(deserialize_with = "lenient")]
    pub moves: i64,
    #[serde(deserialize_with = "lenient")]
    pub last_move: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub last_ideas: i64,
    #[serde(deserialize_with = "lenient")]
    pub doing: Option<Doing>,
    #[serde(deserialize_with = "lenient")]
    pub standing: String,
    /// The operator's title (`None` with none), pin and archive mark: the capability `meta`.
    #[serde(deserialize_with = "lenient")]
    pub title: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub pinned: bool,
    #[serde(deserialize_with = "lenient")]
    pub archived: bool,
    /// A brain drives it now.
    #[serde(deserialize_with = "lenient")]
    pub live: bool,
    #[serde(deserialize_with = "lenient")]
    pub pid: Option<i64>,
}

impl SessionSummary {
    /// The brain refuses every operation on it.
    pub fn is_closed(&self) -> bool {
        self.terminal.as_deref() == Some("done")
            || matches!(
                self.stop_reason.as_deref(),
                Some("abandoned") | Some("closed")
            )
    }
}

/// `GET /sessions`: the session `state/current` names, and every session, newest first.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct SessionIndex {
    #[serde(deserialize_with = "lenient")]
    pub current: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub sessions: Vec<SessionSummary>,
    #[serde(deserialize_with = "lenient")]
    pub capabilities: Vec<String>,
}

impl SessionIndex {
    /// The live session, if one is listed. The lobby refuses a start while one is.
    pub fn live_task(&self) -> Option<&str> {
        self.sessions
            .iter()
            .find(|s| s.live)
            .map(|s| s.task.as_str())
    }

    /// Whether the lobby lists this capability (`history`, `memory`, `projects`, `land`).
    pub fn supports(&self, capability: &str) -> bool {
        self.capabilities.iter().any(|c| c == capability)
    }
}

/// Which file a history page reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HistorySource {
    Log,
    Transcript,
}

impl HistorySource {
    pub fn as_str(self) -> &'static str {
        match self {
            HistorySource::Log => "log",
            HistorySource::Transcript => "transcript",
        }
    }
}

/// Where a history page starts or ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryCursor {
    /// The newest page, which ends at `size`.
    Newest,
    /// The page that ends at this byte offset.
    Before(u64),
    /// The page that starts at this byte offset.
    After(u64),
}

/// One bounded page of a session's log or transcript.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct HistoryPage {
    #[serde(deserialize_with = "lenient")]
    pub task: String,
    #[serde(deserialize_with = "lenient")]
    pub source: String,
    #[serde(deserialize_with = "lenient")]
    pub size: u64,
    #[serde(deserialize_with = "lenient")]
    pub from: u64,
    #[serde(deserialize_with = "lenient")]
    pub to: u64,
    #[serde(deserialize_with = "lenient")]
    pub older: bool,
    #[serde(deserialize_with = "lenient")]
    pub newer: bool,
    #[serde(deserialize_with = "lenient")]
    pub lines: Vec<HistoryEntry>,
}

/// One row of a history page: a JSON object as `line`, any other row as `raw`, or an omitted
/// line with its true length.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct HistoryEntry {
    #[serde(deserialize_with = "lenient")]
    pub offset: u64,
    #[serde(deserialize_with = "lenient")]
    pub bytes: u64,
    #[serde(deserialize_with = "lenient")]
    pub line: Option<Map<String, Value>>,
    #[serde(deserialize_with = "lenient")]
    pub raw: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub omitted: Option<String>,
}

/// The lobby's answer to a start or a resume.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Launched {
    /// The session the child serves; `None` when the lobby's own wait ran out first.
    #[serde(deserialize_with = "lenient")]
    pub task: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub pid: Option<i64>,
    /// The child's launch log.
    #[serde(deserialize_with = "lenient")]
    pub log: Option<String>,
}

/// One line of the brain's memory of a project: one earlier session at a rest, a close or a park.
/// A line from before 2026-11-08 has no `hold`, `delivered`, `tick` or `cost_usd`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct MemoryEntry {
    #[serde(deserialize_with = "lenient")]
    pub session: String,
    /// UTC, ISO seconds.
    #[serde(deserialize_with = "lenient")]
    pub when: String,
    /// `rest`, `close` or `park`.
    #[serde(deserialize_with = "lenient")]
    pub event: String,
    /// What a park waited on (`question`, `held`, `thought`, `ceiling`, `stop`).
    #[serde(deserialize_with = "lenient")]
    pub hold: Option<String>,
    /// The session's seed thought.
    #[serde(deserialize_with = "lenient")]
    pub thought: String,
    #[serde(deserialize_with = "lenient")]
    pub standing: String,
    /// The open lines.
    #[serde(deserialize_with = "lenient")]
    pub open: Vec<String>,
    /// The texts of the operator's decisions.
    #[serde(deserialize_with = "lenient")]
    pub decided: Vec<String>,
    /// The text of the session's last delivered summary (markdown).
    #[serde(deserialize_with = "lenient")]
    pub delivered: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub tick: Option<i64>,
    #[serde(deserialize_with = "lenient")]
    pub cost_usd: Option<f64>,
}

/// `GET /memory?project=`: the latest line of each earlier session on the project, oldest first.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct MemoryIndex {
    #[serde(deserialize_with = "lenient")]
    pub project: String,
    #[serde(deserialize_with = "lenient")]
    pub sessions: Vec<MemoryEntry>,
}

/// One project of the operator profile's registry, as `GET /projects` lists it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ProjectEntry {
    #[serde(deserialize_with = "lenient")]
    pub name: String,
    /// The repository's path as the profile writes it.
    #[serde(deserialize_with = "lenient")]
    pub repo: String,
    /// How many sessions on the root have this project.
    #[serde(deserialize_with = "lenient")]
    pub sessions: i64,
}

/// `GET /projects`: the registry, sorted by name.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ProjectIndex {
    #[serde(deserialize_with = "lenient")]
    pub projects: Vec<ProjectEntry>,
}

#[cfg(test)]
#[path = "models_tests.rs"]
mod tests;
