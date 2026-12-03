//! The chat seat: the lobby's `POST /chat`
//! asks one question of a session's seat, live or ended, and `GET /chat` reads one thread's
//! transcript. Each call spends, so only the operator's press sends one: Return, Send or Try
//! again. Each conversation (a `ChatKey`: a home and a thread) is one `ChatPhase` under the
//! lobby's one `apply`, which performs no IO, so a reply streams in one thread while another
//! shows. A transcript read replaces the turns whole: the app owns no truth. `chat_refusal`
//! mirrors what the app can know, and the lobby still checks every one.
//!
//! A reply's proposed thought goes to the live session through `Session::press`, once
//! (`lobby_chat_thought.rs`).
//!
//! With the capability `chat_stream` the reply streams: `lobby_chat_stream.rs` holds its events,
//! the cut stream, and the actions on a turn (Copy, Ask again, Edit).

use super::{Lobby, LobbyEffect, LobbyPhase, LobbyStep};
use crate::attach::{Composer, DraftEvent};
use crate::chat_key::ChatKey;
use crate::controls::{PressId, TEXT_LIMIT};
use crate::models::chat::ToolCall;
use crate::models::{ChatAnswer, ChatLog, ChatTurn};
use crate::record::chat::{ANSWERING, cap_text};
use crate::record::usd;
use crate::wire::BrainError;
use std::collections::HashMap;

#[path = "lobby_chat_stream.rs"]
mod stream;
pub use stream::{ChatStreamEvent, StreamEnd, stream_events};
#[path = "lobby_chat_thought.rs"]
mod thought;
pub use thought::{
    ThoughtKey, ThoughtSend, follow_thoughts, proposed_thought, send_thought, thought_refusal,
};

/// The capability string of the chat routes.
pub const CHAT_CAPABILITY: &str = "chat";
/// The lobby's `POST /chat` takes `stream` and `files`.
pub const CHAT_STREAM_CAPABILITY: &str = "chat_stream";
/// The chat seat can search the web and read a page: a stream carries its `tool` lines.
pub const CHAT_WEB_CAPABILITY: &str = "chat_web";

/// The prefix of the lobby's `502` words: `chat seat: <reason>`.
const SEAT_PREFIX: &str = "chat seat: ";

/// The call floor: the lobby refuses a question when the cap less the spend is under it
/// (`~/protean/src/protean/graph/chat.py`, `prepare`; `runner.py` `CALL_FLOOR_USD`).
const CALL_FLOOR_USD: f64 = 0.50;

/// Where one conversation is (R7 to R11). Each phase past `Idle` keeps the question's words
/// and `files`, the ids that it carried, so that its turn shows them until the transcript does.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum ChatPhase {
    /// No question waits.
    #[default]
    Idle,
    /// A question is on its way: its press, its words, and when it went (seconds since the
    /// epoch). No text has come back. `tool`: the seat's last tool call, from a lobby that lists
    /// `chat_web`; the waiting row says what it does.
    Asking {
        id: PressId,
        text: String,
        files: Vec<String>,
        since: f64,
        tool: Option<ToolCall>,
    },
    /// The reply streams (capability `chat_stream`): the text so far, from the first delta to
    /// the last line (S24 to S28).
    Streaming {
        id: PressId,
        text: String,
        files: Vec<String>,
        since: f64,
        reply: String,
    },
    /// The lobby answered, or the call failed, and the transcript is read again. Until that read
    /// lands, the exchange shows from the question and what came back: the reply, or a failed
    /// seat turn. `spend` is the answer's, when it names one.
    Reading {
        text: String,
        files: Vec<String>,
        reply: ChatTurn,
        spend: Option<(f64, Option<f64>)>,
    },
    /// The stream ended with no last line (S35): the text so far and why. The transcript is read
    /// again; when it holds the seat's turn for the question, the phase ends.
    Cut {
        text: String,
        files: Vec<String>,
        reply: String,
        reason: String,
    },
}

/// How the lobby answered the latest question.
#[derive(Clone, Debug, PartialEq)]
pub enum ChatOutcome {
    /// `200`: the reply.
    Answered(ChatAnswer),
    /// The call ran and gave no answer: the seat's `502`, no answer at all, or a body that is not
    /// the contract's. The transcript holds the failed turn that the lobby wrote.
    Failed(String),
    /// A stream ended with no last line, and why. The lobby writes the turn when its call ends.
    Cut(String),
    /// A `4xx`, or a `5xx` that is not the seat's, in the lobby's own words: no turn was
    /// written, and `text` returns to the composer.
    Refused {
        status: u16,
        error: String,
        text: String,
    },
    /// No request was made: the lobby file is missing, stale or refused. `text` returns to the
    /// composer.
    NoLobby { error: String, text: String },
}

impl ChatOutcome {
    /// The one line above the composer for an outcome that no turn shows (R41); `None` for the
    /// others, whose turn says it.
    pub fn words(&self) -> Option<String> {
        match self {
            ChatOutcome::Refused { error, .. } => Some(format!("Not sent: {error}")),
            ChatOutcome::NoLobby { error, .. } => Some(format!("Not sent: no lobby: {error}")),
            _ => None,
        }
    }

    /// The question that no turn holds: it goes back to the composer.
    pub fn unsent(&self) -> Option<&str> {
        match self {
            ChatOutcome::Refused { text, .. } | ChatOutcome::NoLobby { text, .. } => Some(text),
            _ => None,
        }
    }
}

/// Why a question cannot go now, in the words of R32 and R10.
#[derive(Clone, Debug, PartialEq)]
pub enum ChatRefusal {
    /// The lobby does not list `chat`.
    NotServed,
    /// No lobby answers.
    Gone,
    /// The cap less the spend is under the call floor. `thread`: the cap is one thread's
    /// (capability `chat_threads`), so New chat can still ask.
    Spent {
        spent: f64,
        cap: f64,
        thread: bool,
    },
    /// The thread is archived: the lobby refuses a send (`409 "thread is archived"`).
    Archived,
    /// The chat that a question chat asks about is archived (`409 "chat <id> is archived"`).
    ChatArchived,
    /// The aemorph of the chat is archived (`409 "aemorph <id> is archived"`).
    AemorphArchived,
    /// A question waits for its answer.
    Answering,
    /// A file of the chat's draft is read or sent (S12).
    FilesLoading,
    Empty,
    TooLong,
}

impl ChatRefusal {
    pub fn words(&self) -> String {
        match self {
            ChatRefusal::NotServed => "This brain does not serve chat.".to_string(),
            ChatRefusal::Gone => "The lobby is gone. Chat returns when it answers.".to_string(),
            ChatRefusal::Spent {
                spent,
                cap,
                thread: false,
            } => format!(
                "This session's chat budget is spent ({} of {}).",
                usd(*spent),
                cap_text(*cap)
            ),
            ChatRefusal::Spent { spent, cap, .. } => format!(
                "This chat's budget is spent ({} of {}). New chat has its own budget.",
                usd(*spent),
                cap_text(*cap)
            ),
            ChatRefusal::Archived => crate::record::threads::ARCHIVED_CLOSED.to_string(),
            ChatRefusal::ChatArchived => crate::record::about::CHAT_ARCHIVED.to_string(),
            ChatRefusal::AemorphArchived => crate::record::aemorph::ARCHIVED_CLOSED.to_string(),
            ChatRefusal::Answering => ANSWERING.to_string(),
            ChatRefusal::FilesLoading => crate::record::files::FILES_LOADING.to_string(),
            ChatRefusal::Empty => "The question is empty.".to_string(),
            ChatRefusal::TooLong => {
                format!("The question is longer than {TEXT_LIMIT} characters.")
            }
        }
    }

    /// The composer closes: the field and Send are off, and the reason shows above the field
    /// (R31 to R33). During a wait the field stays open and only Send is refused (R10).
    pub fn closes(&self) -> bool {
        matches!(
            self,
            ChatRefusal::NotServed
                | ChatRefusal::Gone
                | ChatRefusal::Spent { .. }
                | ChatRefusal::Archived
                | ChatRefusal::ChatArchived
                | ChatRefusal::AemorphArchived
        )
    }
}

/// One conversation: its phase, the transcript as last read, the latest outcome, and the state
/// of each proposed thought that the operator pressed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chat {
    phase: ChatPhase,
    log: Option<ChatLog>,
    /// Why the latest read of the transcript failed; cleared by the next one that lands.
    read_error: Option<String>,
    /// The read of the transcript on its way: an older read that lands after it is dropped.
    asked: Option<u64>,
    last: Option<(PressId, ChatOutcome)>,
    thoughts: HashMap<ThoughtKey, ThoughtSend>,
}

impl Chat {
    pub fn phase(&self) -> &ChatPhase {
        &self.phase
    }

    /// The transcript as `GET /chat` last gave it.
    pub fn log(&self) -> Option<&ChatLog> {
        self.log.as_ref()
    }

    pub fn read_error(&self) -> Option<&str> {
        self.read_error.as_deref()
    }

    /// A read of the transcript is on its way.
    pub fn is_reading(&self) -> bool {
        self.asked.is_some()
    }

    /// The latest question's outcome, and its press.
    pub fn last_outcome(&self) -> Option<(PressId, &ChatOutcome)> {
        self.last.as_ref().map(|(id, outcome)| (*id, outcome))
    }

    pub fn thought(&self, key: &ThoughtKey) -> Option<&ThoughtSend> {
        self.thoughts.get(key)
    }

    /// A question waits for its answer, or its reply streams: Send is refused (R10).
    pub fn is_asking(&self) -> bool {
        matches!(
            self.phase,
            ChatPhase::Asking { .. } | ChatPhase::Streaming { .. }
        )
    }

    /// When the question on its way went, for the waiting row.
    pub fn waiting_since(&self) -> Option<f64> {
        match &self.phase {
            ChatPhase::Asking { since, .. } => Some(*since),
            _ => None,
        }
    }

    /// The turns to draw: the transcript as last read, then the exchange on its way (R7). The
    /// lobby writes the operator's turn before its call, so a transcript read during the wait
    /// may hold it already: it shows once.
    pub fn turns(&self) -> Vec<ChatTurn> {
        let mut turns = self.logged().to_vec();
        turns.extend(self.tail());
        turns
    }

    /// The transcript's turns as last read.
    fn logged(&self) -> &[ChatTurn] {
        self.log.as_ref().map_or(&[], |l| &l.turns[..])
    }

    /// The turns of the exchange on its way, after the transcript's: the question, unless the
    /// transcript holds it as its last turn, then what came back so far.
    fn tail(&self) -> Vec<ChatTurn> {
        let (text, files, reply) = match &self.phase {
            ChatPhase::Idle => return Vec::new(),
            ChatPhase::Asking { text, files, .. } => (text, files, None),
            ChatPhase::Streaming {
                text, files, reply, ..
            }
            | ChatPhase::Cut {
                text, files, reply, ..
            } => (text, files, Some(stream::seat_turn(reply))),
            ChatPhase::Reading {
                text, files, reply, ..
            } => (text, files, Some(reply.clone())),
        };
        let held = self
            .logged()
            .last()
            .is_some_and(|t| t.is_operator() && t.text.as_deref() == Some(text.as_str()));
        let mut tail = Vec::new();
        if !held {
            let files = files.clone();
            tail.push(ChatTurn {
                files,
                ..ChatTurn::operator(text)
            });
        }
        tail.extend(reply);
        tail
    }

    /// Where the reply that just came back sits in `turns`, until the transcript is read again.
    pub fn reply_index(&self) -> Option<usize> {
        matches!(self.phase, ChatPhase::Reading { .. }).then(|| self.turns().len() - 1)
    }

    /// What the chat spent and its cap: the latest answer's until the transcript is read again,
    /// else the transcript's.
    pub fn spend(&self) -> Option<(f64, Option<f64>)> {
        if let ChatPhase::Reading {
            spend: Some(spend), ..
        } = &self.phase
        {
            return Some(*spend);
        }
        self.log.as_ref().map(|l| (l.chat_usd, l.chat_max_usd))
    }

    /// The last seat turn of `turns` when it failed or was cut, and its question (R39): where it
    /// sits, and the words of the nearest operator turn before it. `None` when the last seat turn
    /// has an answer, or the failed turn has no question: a failure that a reply followed is not
    /// tried again.
    pub fn retry(&self) -> Option<(usize, String)> {
        let turns = self.turns();
        let at = turns.iter().rposition(|t| !t.is_operator())?;
        // A reply whose stream was cut is tried again as a failed one is (S35).
        if !turns[at].failed() && self.cut().map(|(i, _)| i) != Some(at) {
            return None;
        }
        let text = turns[..at]
            .iter()
            .rev()
            .find(|t| t.is_operator())
            .and_then(|t| t.text.clone())
            .filter(|t| !t.trim().is_empty())?;
        Some((at, text))
    }
}

impl Lobby {
    /// One conversation, once the tab or a press touched it.
    pub fn chat_state(&self, key: &ChatKey) -> Option<&Chat> {
        self.chats.get(key)
    }

    fn chat_mut(&mut self, key: &ChatKey) -> &mut Chat {
        self.chats.entry(key.clone()).or_default()
    }

    /// The reasons that close the composer (R32, R36): the lobby does not list `chat`, no lobby
    /// answers, the aemorph of the chat is archived, the chat that a question chat asks about is
    /// archived, the thread is archived, or the cap less the spend is under the call floor, where
    /// the lobby refuses. A lobby that went away is judged by its last index.
    pub fn composer_refusal(&self, key: &ChatKey) -> Option<ChatRefusal> {
        // A thread other than a session's `main` needs a lobby that serves threads.
        if self.index.is_some() && (!self.supports(CHAT_CAPABILITY) || !self.reaches(key)) {
            return Some(ChatRefusal::NotServed);
        }
        if self.phase != LobbyPhase::Attached {
            return Some(ChatRefusal::Gone);
        }
        if self.aemorph_archived(key) {
            return Some(ChatRefusal::AemorphArchived);
        }
        if self.about_archived(key) {
            return Some(ChatRefusal::ChatArchived);
        }
        if self.is_archived(key) {
            return Some(ChatRefusal::Archived);
        }
        let spend = self.chats.get(key).and_then(Chat::spend);
        if let Some((spent, Some(cap))) = spend
            && cap - spent < CALL_FLOOR_USD
        {
            let thread = self.serves_threads();
            return Some(ChatRefusal::Spent { spent, cap, thread });
        }
        None
    }

    /// Why a question of `text` to the conversation `key` cannot go now; `None` when it can. The
    /// composer's reasons first, then a question on its way in this thread, then the text.
    pub fn chat_refusal(&self, key: &ChatKey, text: &str) -> Option<ChatRefusal> {
        if let Some(why) = self.composer_refusal(key) {
            return Some(why);
        }
        if self.chats.get(key).is_some_and(Chat::is_asking) {
            return Some(ChatRefusal::Answering);
        }
        let composer = Composer::Chat(key.clone());
        if self.attach_shown(&composer, None) && self.draft_refusal(&composer).is_some() {
            return Some(ChatRefusal::FilesLoading);
        }
        if text.trim().is_empty() {
            return Some(ChatRefusal::Empty);
        }
        if text.chars().count() > TEXT_LIMIT {
            return Some(ChatRefusal::TooLong);
        }
        None
    }

    /// Return, Send: one question to the seat in the conversation `key`. The operator's press is
    /// the go: it spends. `now` is seconds since the epoch, for the waiting row. It takes the ids
    /// of the conversation's attached files, and the draft clears only when the lobby takes the
    /// question. The first send of a new thread carries its new id, and so makes the thread.
    pub fn chat(&mut self, key: &ChatKey, text: &str, now: f64) -> LobbyStep {
        let files = self.draft_ids(&Composer::Chat(key.clone()));
        self.ask(key, text, files, true, now)
    }

    fn ask(
        &mut self,
        key: &ChatKey,
        text: &str,
        files: Vec<String>,
        draft: bool,
        now: f64,
    ) -> LobbyStep {
        if let Some(why) = self.chat_refusal(key, text) {
            return LobbyStep::NotSent(why.words());
        }
        let files = self.question_files(files);
        self.presses += 1;
        let id = PressId(self.presses);
        self.chat_mut(key).phase = ChatPhase::Asking {
            id,
            text: text.to_string(),
            files: files.clone(),
            since: now,
            tool: None,
        };
        if draft && !files.is_empty() {
            self.draft_apply(&Composer::Chat(key.clone()), DraftEvent::Sent { press: id });
        }
        LobbyStep::Sent {
            id,
            effects: vec![self.question(id, key, text, files)],
        }
    }

    /// The tab opened on the conversation `key`: one read of its transcript, while a lobby
    /// answers and lists `chat`. A read already on its way is not asked again, and a draft
    /// that New chat made has no transcript to read.
    pub fn open_chat(&mut self, key: &ChatKey) -> Vec<LobbyEffect> {
        if self.chats.get(key).is_some_and(Chat::is_reading) || self.is_new_thread(key) {
            return Vec::new();
        }
        self.read_chat(key)
    }

    /// The tab is open on `key`: its transcript is read once, when nothing read it yet (the
    /// lobby came back, or started to list `chat`). A draft of New chat is not read.
    pub fn follow_chat(&mut self, key: &ChatKey) -> Vec<LobbyEffect> {
        let read = self
            .chats
            .get(key)
            .is_some_and(|c| c.log.is_some() || c.read_error.is_some() || c.is_reading());
        if read || self.is_new_thread(key) {
            return Vec::new();
        }
        self.read_chat(key)
    }

    /// The lobby is attached again: each chat that shows an exchange from its own copy with no
    /// read on its way, or whose last read failed, is read once. The lobby can hold a turn that
    /// the app does not show: an `interrupted` one, with its cost.
    pub(super) fn read_chats_again(&mut self) -> Vec<LobbyEffect> {
        let mut keys: Vec<ChatKey> = self
            .chats
            .iter()
            .filter(|(_, c)| {
                !c.is_reading()
                    && (matches!(c.phase, ChatPhase::Reading { .. } | ChatPhase::Cut { .. })
                        || c.read_error.is_some())
            })
            .map(|(key, _)| key.clone())
            .collect();
        keys.sort();
        keys.iter().flat_map(|key| self.read_chat(key)).collect()
    }

    /// A new read of the transcript; nothing when no lobby that lists `chat` answers, or when
    /// the key names a thread other than `main` and the lobby does not list `chat_threads`.
    fn read_chat(&mut self, key: &ChatKey) -> Vec<LobbyEffect> {
        if self.phase != LobbyPhase::Attached
            || !self.supports(CHAT_CAPABILITY)
            || !self.reaches(key)
        {
            return Vec::new();
        }
        self.presses += 1;
        let ticket = self.presses;
        self.chat_mut(key).asked = Some(ticket);
        vec![LobbyEffect::FetchChat {
            key: key.clone(),
            ticket,
        }]
    }

    /// The answer to a question: its outcome is kept, the exchange shows from it, and the
    /// transcript is read again, and the thread list of its home. An answer to a question that
    /// no longer waits changes nothing. A reply that lands in a thread that is not open is
    /// unread.
    pub(super) fn chat_answered(
        &mut self,
        id: PressId,
        key: ChatKey,
        result: Result<ChatAnswer, BrainError>,
    ) -> Vec<LobbyEffect> {
        let chat = self.chat_mut(&key);
        // A streamed question ends here too, from its first delta on.
        let (ChatPhase::Asking {
            id: sent,
            text,
            files,
            ..
        }
        | ChatPhase::Streaming {
            id: sent,
            text,
            files,
            ..
        }) = &chat.phase
        else {
            return Vec::new();
        };
        if *sent != id {
            return Vec::new();
        }
        let (text, files) = (text.clone(), files.clone());
        let failed = |error: String| ChatTurn {
            who: crate::models::chat::SEAT.to_string(),
            error: Some(error),
            ..ChatTurn::default()
        };
        let (phase, outcome) = match result {
            Ok(answer) => (
                ChatPhase::Reading {
                    text,
                    files,
                    reply: answer.turn(),
                    spend: Some((answer.chat_usd, answer.chat_max_usd)),
                },
                ChatOutcome::Answered(answer),
            ),
            Err(BrainError::Refused { status, error }) if refused(status, &error) => (
                ChatPhase::Idle,
                ChatOutcome::Refused {
                    status,
                    error,
                    text,
                },
            ),
            Err(BrainError::Endpoint(error)) => (
                ChatPhase::Idle,
                ChatOutcome::NoLobby {
                    error: error.to_string(),
                    text,
                },
            ),
            Err(BrainError::Refused { error, .. }) => {
                let reason = error
                    .strip_prefix(SEAT_PREFIX)
                    .unwrap_or(&error)
                    .to_string();
                (
                    ChatPhase::Reading {
                        text,
                        files,
                        reply: failed(reason),
                        spend: None,
                    },
                    ChatOutcome::Failed(error),
                )
            }
            Err(other) => {
                let error = format!("the lobby gave no answer ({other})");
                (
                    ChatPhase::Reading {
                        text,
                        files,
                        reply: failed(error.clone()),
                        spend: None,
                    },
                    ChatOutcome::Failed(error),
                )
            }
        };
        // The lobby wrote a turn with the files, unless it refused the question.
        let taken = outcome.unsent().is_none();
        let answered = matches!(outcome, ChatOutcome::Answered(_));
        chat.phase = phase;
        chat.last = Some((id, outcome));
        let event = if taken {
            DraftEvent::Accepted { press: id }
        } else {
            DraftEvent::Declined { press: id }
        };
        let mut effects = self.draft_apply(&Composer::Chat(key.clone()), event);
        if answered {
            self.mark_unread(&key);
        }
        effects.extend(self.read_chat(&key));
        effects.extend(self.renew_threads(&key.home));
        effects
    }

    /// A read of the transcript landed: it replaces the turns whole and ends the exchange's
    /// own copy. A failed read keeps the turns shown and says why. An older read changes
    /// nothing.
    pub(super) fn chat_fetched(
        &mut self,
        key: ChatKey,
        ticket: u64,
        result: Result<ChatLog, BrainError>,
    ) -> Vec<LobbyEffect> {
        let chat = self.chat_mut(&key);
        if chat.asked != Some(ticket) {
            return Vec::new();
        }
        chat.asked = None;
        match result {
            Ok(log) => {
                chat.log = Some(log);
                chat.read_error = None;
                // A cut reply ends when the transcript holds the seat's turn for its question.
                if matches!(chat.phase, ChatPhase::Reading { .. }) || chat.cut_answered() {
                    chat.phase = ChatPhase::Idle;
                }
            }
            Err(error) => chat.read_error = Some(error.to_string()),
        }
        Vec::new()
    }
}

/// The lobby wrote no turn for this answer: a `4xx`, or a `5xx` that is not the seat's `502`
/// (its own files failed: `config:`, `operator profile:`, `chat prompt:`, `chat transcript:`, a
/// record that names another id).
fn refused(status: u16, error: &str) -> bool {
    (400..500).contains(&status)
        || ((500..600).contains(&status) && !error.starts_with(SEAT_PREFIX))
}

#[cfg(test)]
#[path = "lobby_chat_tests.rs"]
mod tests;
