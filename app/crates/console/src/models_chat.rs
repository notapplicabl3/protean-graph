//! The chat seat's wire: one turn of a
//! session's chat, the transcript that `GET /chat` serves, the answer of `POST /chat`, and the
//! lines of a streamed answer (`~/protean/docs/console-api.md` § Chat, the stream). Read
//! leniently, as `models.rs` reads the others: a field that is absent, null or of another type
//! reads as its default. With the capability `chat_threads`: one thread of `GET /chat/threads`,
//! and the answer of `POST /chat/thread/meta`. With `chat_web`: one tool call of the seat.

use super::lenient;
use serde::Deserialize;

/// The `who` of the operator's turn.
pub const OPERATOR: &str = "operator";
/// The `who` of the seat's turn.
pub const SEAT: &str = "seat";

/// One turn of a session's chat, as the transcript wrote it. An operator turn has `think` and
/// `cost_usd` null. A failed seat turn has `text` null, its reason in `error`, and the cost that
/// the call spent.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ChatTurn {
    /// UTC, ISO seconds.
    #[serde(deserialize_with = "lenient")]
    pub when: String,
    /// `operator` or `seat`.
    #[serde(deserialize_with = "lenient")]
    pub who: String,
    /// The words; `None` on a failed seat turn.
    #[serde(deserialize_with = "lenient")]
    pub text: Option<String>,
    /// The thought that the seat proposes; `None` when it proposes none.
    #[serde(deserialize_with = "lenient")]
    pub think: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub cost_usd: Option<f64>,
    /// Why a seat turn has no answer (`timed_out`, `no_receipt`, `cap_hit`, `refused`, `shape`,
    /// `interrupted`); `None` on every other turn.
    #[serde(deserialize_with = "lenient")]
    pub error: Option<String>,
    /// The ids of the files that an operator turn names; empty on every other turn.
    #[serde(deserialize_with = "lenient")]
    pub files: Vec<String>,
    /// The tool calls of a seat turn (capability `chat_web`); empty when it made none. Nothing
    /// draws them yet.
    #[serde(deserialize_with = "lenient")]
    pub tools: Vec<ToolCall>,
}

/// The `name` of the seat's web search and of its page read (capability `chat_web`).
pub const WEB_SEARCH: &str = "WebSearch";
pub const WEB_FETCH: &str = "WebFetch";

/// One tool call of the chat seat (capability `chat_web`): the body of a stream's `tool` line,
/// and one entry of a seat turn's `tools`. A search names its `query`, a page read its `url`.
/// Another `name`, or a call without its `query` or `url`, is a call with no detail.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ToolCall {
    #[serde(deserialize_with = "lenient")]
    pub name: String,
    #[serde(deserialize_with = "lenient")]
    pub query: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub url: Option<String>,
}

impl ChatTurn {
    /// The operator's words.
    pub fn operator(text: &str) -> ChatTurn {
        ChatTurn {
            who: OPERATOR.to_string(),
            text: Some(text.to_string()),
            ..ChatTurn::default()
        }
    }

    /// The operator wrote it. Any other `who` draws as the seat's.
    pub fn is_operator(&self) -> bool {
        self.who == OPERATOR
    }

    /// A seat turn with no answer: it names an error, or its text is null (the lobby's own test).
    pub fn failed(&self) -> bool {
        !self.is_operator() && (self.error.is_some() || self.text.is_none())
    }

    /// The thought that the seat proposes, when it has words.
    pub fn proposed(&self) -> Option<&str> {
        if self.is_operator() || self.failed() {
            return None;
        }
        self.think.as_deref().filter(|t| !t.trim().is_empty())
    }
}

/// `GET /chat?task=`: the last 200 turns, oldest first, what the chat spent and its cap, and how
/// near the chat is to the bound of the seat's message.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ChatLog {
    #[serde(deserialize_with = "lenient")]
    pub turns: Vec<ChatTurn>,
    /// The sum of the transcript's costs: failed calls are in it.
    #[serde(deserialize_with = "lenient")]
    pub chat_usd: f64,
    /// The cap for the session; `None` when the lobby names none.
    #[serde(deserialize_with = "lenient")]
    pub chat_max_usd: Option<f64>,
    /// The most turns of the chat that the seat's message carries. `None`, as the two counts
    /// after it, from a lobby that gives no count.
    #[serde(deserialize_with = "lenient")]
    pub context_turns: Option<i64>,
    /// How many more turns the chat takes before its oldest turn leaves the seat's message.
    #[serde(deserialize_with = "lenient")]
    pub context_left: Option<i64>,
    /// How many turns the seat's next message leaves out.
    #[serde(deserialize_with = "lenient")]
    pub context_cut: Option<i64>,
    /// In a chat of an aemorph (capability `aemorph_keeper`): the 1-based line, in the chat's
    /// transcript, of the first turn that the page serves. Turn `i` of the page is line
    /// `first_line + i`. `None` from any other chat.
    #[serde(deserialize_with = "lenient")]
    pub first_line: Option<i64>,
}

/// `POST /chat`'s `200`: the seat's reply and what it proposes, the call's cost, and the chat's
/// sum after the call with its cap.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ChatAnswer {
    #[serde(deserialize_with = "lenient")]
    pub reply: String,
    #[serde(deserialize_with = "lenient")]
    pub think: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub cost_usd: Option<f64>,
    #[serde(deserialize_with = "lenient")]
    pub chat_usd: f64,
    #[serde(deserialize_with = "lenient")]
    pub chat_max_usd: Option<f64>,
    /// The title that the seat wrote in its first reply (capability `chat_threads`).
    #[serde(deserialize_with = "lenient")]
    pub title: Option<String>,
    /// The seat turn's tool calls (capability `chat_web`); empty when it made none.
    #[serde(deserialize_with = "lenient")]
    pub tools: Vec<ToolCall>,
}

impl ChatAnswer {
    /// The reply as the seat's turn, before the transcript is read again: no time yet.
    pub fn turn(&self) -> ChatTurn {
        ChatTurn {
            who: SEAT.to_string(),
            text: Some(self.reply.clone()),
            think: self.think.clone(),
            cost_usd: self.cost_usd,
            tools: self.tools.clone(),
            ..ChatTurn::default()
        }
    }
}

/// The body of a streamed chat's `failed` line: the plain call's error (`chat seat: <reason>`, or
/// `chat transcript: <why>` with `chat_usd` null), what the call spent, the chat's sum and cap.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ChatFailed {
    #[serde(deserialize_with = "lenient")]
    pub error: String,
    #[serde(deserialize_with = "lenient")]
    pub cost_usd: Option<f64>,
    #[serde(deserialize_with = "lenient")]
    pub chat_usd: Option<f64>,
    #[serde(deserialize_with = "lenient")]
    pub chat_max_usd: Option<f64>,
}

/// The `state` of a listed thread.
pub const ASKING: &str = "asking";
pub const FAILED: &str = "failed";

/// One thread of `GET /chat/threads` (capability `chat_threads`): a thread that has a turn.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ThreadSummary {
    #[serde(deserialize_with = "lenient")]
    pub id: String,
    /// The operator's title, else the first line of the first question.
    #[serde(deserialize_with = "lenient")]
    pub title: String,
    /// `seat`, `first_line` or `operator`.
    #[serde(deserialize_with = "lenient")]
    pub title_source: String,
    /// The `when` of the first and of the last turn.
    #[serde(deserialize_with = "lenient")]
    pub created: String,
    #[serde(deserialize_with = "lenient")]
    pub last: String,
    #[serde(deserialize_with = "lenient")]
    pub turns: i64,
    #[serde(deserialize_with = "lenient")]
    pub pinned: bool,
    #[serde(deserialize_with = "lenient")]
    pub archived: bool,
    #[serde(deserialize_with = "lenient")]
    pub chat_usd: f64,
    /// `idle`, `asking` or `failed`.
    #[serde(deserialize_with = "lenient")]
    pub state: String,
}

impl ThreadSummary {
    pub fn is_asking(&self) -> bool {
        self.state == ASKING
    }

    pub fn is_failed(&self) -> bool {
        self.state == FAILED
    }
}

/// `GET /chat/threads`: each thread with a turn, the last activity first, and the cap of one chat
/// of the list's home.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ThreadIndex {
    #[serde(deserialize_with = "lenient")]
    pub threads: Vec<ThreadSummary>,
    /// The cap of one chat of this list: of a question chat for the question chats of a chat,
    /// else of a chat. `None` from a lobby that gives none.
    #[serde(deserialize_with = "lenient")]
    pub chat_max_usd: Option<f64>,
}

/// `POST /chat/thread/meta`'s `200`: the `meta` object, the four values after the write.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ThreadMeta {
    #[serde(deserialize_with = "lenient")]
    pub title: String,
    #[serde(deserialize_with = "lenient")]
    pub title_source: String,
    #[serde(deserialize_with = "lenient")]
    pub pinned: bool,
    #[serde(deserialize_with = "lenient")]
    pub archived: bool,
}

/// One line of a streamed `POST /chat` (`"stream": true`, capability `chat_stream`).
#[derive(Clone, Debug, PartialEq)]
pub enum ChatLine {
    /// `{"delta": "…"}`: the next characters of the reply.
    Delta(String),
    /// `{"restart": true}`: the seat started a new message; the text so far goes.
    Restart,
    /// `{"done": {…}}`: the last line, the body of the plain call. Its reply is the truth.
    Done(ChatAnswer),
    /// `{"failed": {…}}`: the last line of a call that gave no answer.
    Failed(ChatFailed),
    /// `{"tool": {…}}`: the seat calls a tool before its reply has text (capability `chat_web`).
    Tool(ToolCall),
    /// A line of another shape, kept as its text and never acted on.
    Other(String),
}

impl ChatLine {
    /// Reads one line leniently: an object with a `delta` string, `restart` true, a `done` object,
    /// a `failed` object or a `tool` object; anything else is `Other`.
    pub fn decode(line: &str) -> ChatLine {
        let Ok(serde_json::Value::Object(mut object)) = serde_json::from_str(line) else {
            return ChatLine::Other(line.to_string());
        };
        if let Some(serde_json::Value::String(delta)) = object.remove("delta") {
            return ChatLine::Delta(delta);
        }
        if object.get("restart") == Some(&serde_json::Value::Bool(true)) {
            return ChatLine::Restart;
        }
        let read = |value: Option<serde_json::Value>| value.filter(serde_json::Value::is_object);
        if let Some(done) = read(object.remove("done")) {
            return ChatLine::Done(serde_json::from_value(done).unwrap_or_default());
        }
        if let Some(failed) = read(object.remove("failed")) {
            return ChatLine::Failed(serde_json::from_value(failed).unwrap_or_default());
        }
        if let Some(tool) = read(object.remove("tool")) {
            return ChatLine::Tool(serde_json::from_value(tool).unwrap_or_default());
        }
        ChatLine::Other(line.to_string())
    }

    /// The stream's last line: `done` or `failed`.
    pub fn is_last(&self) -> bool {
        matches!(self, ChatLine::Done(_) | ChatLine::Failed(_))
    }
}

#[cfg(test)]
#[path = "models_chat_tests.rs"]
mod tests;
