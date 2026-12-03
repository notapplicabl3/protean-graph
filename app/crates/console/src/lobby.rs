//! The root's lobby as state: the latest session index, whether a lobby answers, and a start or
//! a resume on its way to a live console. `Lobby::apply` folds the lobby driver's events in and
//! performs no IO. `group_by_project` is the sidebar's order.
//!
//! The reads on request (documents, history pages, a project's memory, the projects) live in
//! `lobby_reads.rs`; Land, the press with its confirmation, in `lobby_land.rs`; the chat seat,
//! each conversation's `ChatPhase`, in `lobby_chat.rs`; the threads of each home in
//! `lobby_threads.rs`; the question chats about a chat in `lobby_about.rs`; the aemorphs, their
//! chats and their menu in `lobby_aemorph.rs` and `lobby_aemorph_meta.rs`, their two starts in
//! `lobby_aemorph_start.rs`, their texts, log and keeper in `lobby_aemorph_keeper.rs`, and Steer in
//! `lobby_aemorph_steer.rs`; the Chat page of the
//! chat home in `lobby_home.rs`; the operator's files and each composer's attach draft in
//! `lobby_files.rs`, a thought with files, its send and the brain's answer to it, in
//! `lobby_files_think.rs`, and the documents of an aemorph in `lobby_aemorph_documents.rs`; the
//! sidebar's order in `lobby_order.rs`.

use crate::attach::{Composer, DraftEvent};
use crate::chat_key::{ChatHome, ChatKey};
use crate::controls::{PressId, TEXT_LIMIT};
use crate::models::chat::{ThreadIndex, ThreadMeta};
use crate::models::{
    ChatAnswer, ChatLog, HistoryCursor, HistoryPage, HistorySource, Landed, Launched, MemoryEntry,
    MemoryIndex, ProjectEntry, ProjectIndex, SessionIndex, Snapshot,
};
use crate::reads::{DocumentKey, DocumentState, Documents, Generation};
use crate::wire::{BrainError, StartRequest};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

#[path = "lobby_about.rs"]
mod about;
#[path = "lobby_aemorph.rs"]
mod aemorph;
#[path = "lobby_aemorph_keeper.rs"]
mod aemorph_keeper;
#[path = "lobby_aemorph_meta.rs"]
mod aemorph_meta;
#[path = "lobby_aemorph_start.rs"]
mod aemorph_start;
#[path = "lobby_aemorph_steer.rs"]
mod aemorph_steer;
#[path = "lobby_chat.rs"]
mod chat;
#[path = "lobby_files.rs"]
mod files;
#[path = "lobby_home.rs"]
mod home;
#[path = "lobby_land.rs"]
mod land;
#[path = "lobby_meta.rs"]
pub mod meta;
#[path = "lobby_order.rs"]
mod order;
#[path = "lobby_reads.rs"]
mod reads;
#[path = "lobby_threads.rs"]
pub mod threads;

pub use about::CHAT_ABOUT_CAPABILITY;
pub use aemorph::{
    AEMORPHS_CAPABILITY, AemorphEffect, AemorphEvent, AemorphGroup, AemorphRow, ChatPlace,
    FoundChat,
};
pub use aemorph_keeper::{
    AEMORPH_FROM_CAPABILITY, AEMORPH_KEEPER_CAPABILITY, EditPhase, KeeperNotice, POLL_SECONDS,
};
pub use aemorph_start::{SheetPhase, StartFrom, StartSheet, Started, proposed_name};
pub use aemorph_steer::{AEMORPH_STEER_CAPABILITY, SteerPhase};
pub use chat::{
    CHAT_CAPABILITY, CHAT_STREAM_CAPABILITY, CHAT_WEB_CAPABILITY, Chat, ChatOutcome, ChatPhase,
    ChatRefusal, ChatStreamEvent, StreamEnd, ThoughtKey, ThoughtSend, follow_thoughts,
    proposed_thought, send_thought, stream_events, thought_refusal,
};
pub use files::{
    AEMORPH_DOCUMENTS_CAPABILITY, DocumentRemoval, DocumentRow, DocumentsSection, FILES_BRANCH,
    FilesEffect, FilesEvent, FilesNotice, RemoveConfirmation, file_document, follow_attach,
    is_operator_file, send_think,
};
pub use home::HomePage;
pub use land::{LAND_CAPABILITY, LandConfirmation, LandOutcome, LandStep, landed_line};
pub use meta::{META_CAPABILITY, MetaItem, MetaNotice, MetaPress, SidebarList};
pub use order::{SCRATCH_PROJECT, SidebarGroup, group_by_project, project_of, wire_time};
pub use threads::{CHAT_HOME_CAPABILITY, CHAT_THREADS_CAPABILITY, NewChat, ThreadList, ThreadRow};

/// How long an accepted launch may take to show its session live in the index.
pub const LAUNCH_TIMEOUT: Duration = Duration::from_secs(60);

/// Whether a lobby answers.
#[derive(Clone, Debug, PartialEq)]
pub enum LobbyPhase {
    /// No poll has answered yet.
    Searching,
    /// No lobby to talk to, and why. The last index stays readable.
    Absent(String),
    Attached,
}

/// The two presses the lobby takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LobbyOp {
    Start,
    Resume,
}

/// A start or a resume, from the press to a live console.
#[derive(Clone, Debug, PartialEq)]
pub enum Launching {
    Idle,
    /// The press went out; no answer yet.
    Sending {
        id: PressId,
        op: LobbyOp,
        current_before: Option<String>,
    },
    /// The lobby took it; the index does not list the session live yet. `task` is `None` when
    /// the lobby's own wait ran out before it could name one.
    Coming {
        op: LobbyOp,
        task: Option<String>,
        since: Instant,
        current_before: Option<String>,
        log: Option<String>,
    },
}

/// How the lobby answered the latest press.
#[derive(Clone, Debug, PartialEq)]
pub enum LobbyOutcome {
    /// `200`: the child started. For a start, `thought` is the text sent, so the app clears
    /// exactly that draft.
    Launched {
        op: LobbyOp,
        task: Option<String>,
        thought: Option<String>,
    },
    /// A `4xx` or `5xx`, in the lobby's own words.
    Refused(String),
    /// No answer came back.
    NoAnswer(String),
    /// No request was made: the lobby file is missing, stale or refused.
    NoLobby(String),
    /// The lobby took it, but no live console appeared in time.
    NoConsole { op: LobbyOp, log: Option<String> },
}

/// What the lobby driver reports.
#[derive(Clone, Debug, PartialEq)]
pub enum LobbyEvent {
    Index {
        index: SessionIndex,
        now: Instant,
    },
    /// No lobby answers, and why.
    Absent {
        reason: String,
        now: Instant,
    },
    /// The answer to a start or a resume.
    Answered {
        id: PressId,
        result: Result<Launched, BrainError>,
        now: Instant,
    },
    /// The answer to `FetchRecord`.
    Record {
        task: String,
        result: Result<Box<Snapshot>, BrainError>,
    },
    /// The answer to `FetchHistory`.
    History {
        task: String,
        source: HistorySource,
        result: Result<HistoryPage, BrainError>,
    },
    /// The answer to `FetchDocument`.
    Document {
        key: DocumentKey,
        generation: Generation,
        state: DocumentState,
    },
    /// The answer to `FetchMemory`.
    Memory {
        project: String,
        result: Result<MemoryIndex, BrainError>,
    },
    /// The answer to `FetchProjects`.
    Projects {
        result: Result<ProjectIndex, BrainError>,
    },
    /// The answer to `Land`. `Ok(None)` is a `200` whose body names no landing.
    Landed {
        id: PressId,
        task: String,
        result: Result<Option<Landed>, BrainError>,
    },
    /// The answer to `Chat`.
    Chatted {
        id: PressId,
        key: ChatKey,
        result: Result<ChatAnswer, BrainError>,
    },
    /// The answer to `FetchChat`.
    ChatRead {
        key: ChatKey,
        ticket: u64,
        result: Result<ChatLog, BrainError>,
    },
    /// The answer to `FetchThreads`.
    ThreadsRead {
        home: ChatHome,
        ticket: u64,
        result: Result<ThreadIndex, BrainError>,
    },
    /// The answer to `ThreadMeta`.
    ThreadMetaSet {
        id: PressId,
        key: ChatKey,
        result: Result<ThreadMeta, BrainError>,
    },
    /// A line of `ChatStream`'s answer, or its end.
    ChatStream(ChatStreamEvent),
    /// The answer to a `Files` effect.
    Files(FilesEvent),
    /// The answer to `Meta`.
    MetaSet {
        id: PressId,
        task: String,
        result: Result<crate::models::meta::SessionMeta, BrainError>,
    },
    /// The answer to an `Aemorphs` effect.
    Aemorphs(AemorphEvent),
}

/// The IO a lobby transition asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum LobbyEffect {
    Start {
        id: PressId,
        request: StartRequest,
    },
    Resume {
        id: PressId,
        task: String,
    },
    /// `GET /session?task=`.
    FetchRecord {
        task: String,
    },
    /// `GET /history?task=`: one page.
    FetchHistory {
        task: String,
        source: HistorySource,
        cursor: HistoryCursor,
        limit: Option<u16>,
    },
    /// Poll `/sessions` now, not at the next interval.
    Repoll,
    /// `GET /file?task=&branch=&path=`.
    FetchDocument {
        key: DocumentKey,
        generation: Generation,
    },
    /// `GET /memory?project=`.
    FetchMemory {
        project: String,
    },
    /// `GET /projects`.
    FetchProjects,
    /// `POST /land`: only `Lobby::confirm_land` asks for it.
    Land {
        id: PressId,
        task: String,
    },
    /// `POST /chat`: only an operator's press asks for it (`Lobby::chat`, `Lobby::retry_chat`).
    /// `files` are the ids of the session's files that the question names.
    Chat {
        id: PressId,
        key: ChatKey,
        text: String,
        files: Vec<String>,
    },
    /// `POST /chat` with `"stream": true` (capability `chat_stream`), as `Chat` is asked for.
    ChatStream {
        id: PressId,
        key: ChatKey,
        text: String,
        files: Vec<String>,
    },
    /// `GET /chat?task=&thread=`.
    FetchChat {
        key: ChatKey,
        ticket: u64,
    },
    /// `GET /chat/threads?task=` (capability `chat_threads`).
    FetchThreads {
        home: ChatHome,
        ticket: u64,
    },
    /// `POST /chat/thread/meta`: only `Lobby::thread_press` asks for it.
    ThreadMeta {
        id: PressId,
        key: ChatKey,
        change: crate::wire::MetaChange,
    },
    /// The operator's files: a list, a read from disk, an upload, a removal, bytes, a copy.
    Files(FilesEffect),
    /// `POST /session/meta`: only `Lobby::meta_press` asks for it.
    Meta {
        id: PressId,
        task: String,
        change: crate::wire::MetaChange,
    },
    /// The aemorph routes: the list, one aemorph, a creation, a meta write.
    Aemorphs(AemorphEffect),
}

/// What a lobby press did at once.
#[derive(Clone, Debug, PartialEq)]
pub enum LobbyStep {
    Sent {
        id: PressId,
        effects: Vec<LobbyEffect>,
    },
    NotSent(String),
}

/// The root's lobby.
#[derive(Clone, Debug)]
pub struct Lobby {
    phase: LobbyPhase,
    index: Option<SessionIndex>,
    launching: Launching,
    last_outcome: Option<LobbyOutcome>,
    /// The thought of the start in flight, until its answer.
    sending_thought: Option<String>,
    records: HashMap<String, Result<Snapshot, String>>,
    /// The latest page of each session's log and transcript.
    pages: HashMap<(String, HistorySource), Result<HistoryPage, String>>,
    presses: u64,
    launch_timeout: Duration,
    /// The documents fetched through `/file`; dropped when the lobby goes away.
    documents: Documents,
    /// Each project's earlier sessions, oldest first, as `/memory` last listed them.
    memories: HashMap<String, Vec<MemoryEntry>>,
    memories_asked: HashSet<String>,
    projects: Option<Result<Vec<ProjectEntry>, String>>,
    projects_asked: bool,
    /// The Land confirmation waiting for the operator.
    land_confirmation: Option<LandConfirmation>,
    /// The sessions with a land sent and not yet answered, and its press.
    landing: HashMap<String, PressId>,
    /// Each session's latest land answer.
    lands: HashMap<String, LandOutcome>,
    /// Each conversation's chat, once the tab or a press touched it.
    chats: HashMap<ChatKey, Chat>,
    /// Each home's threads: the list, the open thread, the marks, the meta presses.
    threads: threads::Threads,
    /// The limits, each session's files, each composer's attach draft.
    files: files::Files,
    /// The title, pin and archive writes on their way, and Undo's session.
    meta: meta::Meta,
    /// The aemorphs: their list, the place of the Chat page, their menu presses.
    aemorphs: aemorph::Aemorphs,
}

impl Default for Lobby {
    fn default() -> Lobby {
        Lobby::new()
    }
}

impl Lobby {
    pub fn new() -> Lobby {
        Lobby {
            phase: LobbyPhase::Searching,
            index: None,
            launching: Launching::Idle,
            last_outcome: None,
            sending_thought: None,
            records: HashMap::new(),
            pages: HashMap::new(),
            presses: 0,
            launch_timeout: LAUNCH_TIMEOUT,
            documents: Documents::default(),
            memories: HashMap::new(),
            memories_asked: HashSet::new(),
            projects: None,
            projects_asked: false,
            land_confirmation: None,
            landing: HashMap::new(),
            lands: HashMap::new(),
            chats: HashMap::new(),
            threads: threads::Threads::default(),
            files: files::Files::default(),
            meta: meta::Meta::default(),
            aemorphs: aemorph::Aemorphs::default(),
        }
    }

    pub fn with_launch_timeout(mut self, timeout: Duration) -> Lobby {
        self.launch_timeout = timeout;
        self
    }

    pub fn phase(&self) -> &LobbyPhase {
        &self.phase
    }

    /// The latest `/sessions`. It stays when the lobby goes away.
    pub fn index(&self) -> Option<&SessionIndex> {
        self.index.as_ref()
    }

    pub fn launching(&self) -> &Launching {
        &self.launching
    }

    /// From a press until the index lists its session live, or the launch fails.
    pub fn is_starting(&self) -> bool {
        self.launching != Launching::Idle
    }

    pub fn last_outcome(&self) -> Option<&LobbyOutcome> {
        self.last_outcome.as_ref()
    }

    /// One session's record, as `/session` gave it, or why it could not be read.
    pub fn record(&self, task: &str) -> Option<&Result<Snapshot, String>> {
        self.records.get(task)
    }

    /// One page of a session's log, as `/history` gave it, or why it could not be read.
    pub fn page(&self, task: &str) -> Option<&Result<HistoryPage, String>> {
        self.history_page(task, HistorySource::Log)
    }

    /// The one transition. It performs no IO.
    pub fn apply(&mut self, event: LobbyEvent) -> Vec<LobbyEffect> {
        match event {
            LobbyEvent::Index { index, now } => {
                let again = self.phase != LobbyPhase::Attached;
                self.phase = LobbyPhase::Attached;
                self.settle(&index, now);
                self.index = Some(index);
                // A lobby that is attached again reads the chats that it left unread.
                let mut effects = if again {
                    let mut effects = self.read_threads_again();
                    effects.extend(self.read_aemorphs_again());
                    effects.extend(self.read_chats_again());
                    effects
                } else {
                    Vec::new()
                };
                effects.extend(self.follow_limits());
                effects
            }
            LobbyEvent::Absent { reason, now } => {
                self.phase = LobbyPhase::Absent(reason);
                self.expire(now);
                // No lobby to read from: the documents go, and the answers in flight with them.
                self.documents.clear();
                self.land_confirmation = None;
                Vec::new()
            }
            LobbyEvent::Answered { id, result, now } => self.answered(id, result, now),
            LobbyEvent::Record { task, result } => {
                self.records
                    .insert(task, result.map(|s| *s).map_err(|e| e.to_string()));
                Vec::new()
            }
            LobbyEvent::History {
                task,
                source,
                result,
            } => {
                self.pages
                    .insert((task, source), result.map_err(|e| e.to_string()));
                Vec::new()
            }
            LobbyEvent::Document {
                key,
                generation,
                state,
            } => {
                self.documents.answer(key, generation, state);
                Vec::new()
            }
            LobbyEvent::Memory { project, result } => self.memory_fetched(project, result),
            LobbyEvent::Projects { result } => self.projects_fetched(result),
            LobbyEvent::Landed { id, task, result } => self.land_answered(id, task, result),
            LobbyEvent::Chatted { id, key, result } => self.chat_answered(id, key, result),
            LobbyEvent::ChatRead {
                key,
                ticket,
                result,
            } => self.chat_fetched(key, ticket, result),
            LobbyEvent::ThreadsRead {
                home,
                ticket,
                result,
            } => self.threads_fetched(home, ticket, result),
            LobbyEvent::ThreadMetaSet { id, key, result } => {
                self.thread_meta_answered(id, key, result)
            }
            LobbyEvent::ChatStream(event) => self.chat_streamed(event),
            LobbyEvent::Files(event) => self.files_apply(event),
            LobbyEvent::MetaSet { id, task, result } => self.meta_answered(id, task, result),
            LobbyEvent::Aemorphs(event) => self.aemorphs_apply(event),
        }
    }

    fn answered(
        &mut self,
        id: PressId,
        result: Result<Launched, BrainError>,
        now: Instant,
    ) -> Vec<LobbyEffect> {
        let Launching::Sending {
            id: sent,
            op,
            current_before,
        } = &self.launching
        else {
            return Vec::new();
        };
        if *sent != id {
            return Vec::new();
        }
        let (op, current_before) = (*op, current_before.clone());
        let thought = self.sending_thought.take();
        if op == LobbyOp::Start {
            self.home_answered(id, result.is_ok());
        }
        match result {
            Ok(launched) => {
                self.last_outcome = Some(LobbyOutcome::Launched {
                    op,
                    task: launched.task.clone(),
                    thought,
                });
                self.launching = Launching::Coming {
                    op,
                    task: launched.task,
                    since: now,
                    current_before,
                    log: launched.log,
                };
                vec![LobbyEffect::Repoll]
            }
            Err(error) => {
                self.last_outcome = Some(match error {
                    BrainError::Refused { error, .. } => LobbyOutcome::Refused(error),
                    BrainError::Endpoint(error) => LobbyOutcome::NoLobby(error.to_string()),
                    other => LobbyOutcome::NoAnswer(other.to_string()),
                });
                self.launching = Launching::Idle;
                Vec::new()
            }
        }
    }

    /// A launch settles when the index lists its session live; an unnamed one settles on a new
    /// live `current`.
    fn settle(&mut self, index: &SessionIndex, now: Instant) {
        let Launching::Coming {
            task,
            current_before,
            ..
        } = &self.launching
        else {
            return;
        };
        let arrived = match task {
            Some(task) => index.sessions.iter().any(|s| s.task == *task && s.live),
            None => {
                let current = index.current.as_ref();
                current != current_before.as_ref()
                    && current
                        .is_some_and(|c| index.sessions.iter().any(|s| s.task == *c && s.live))
            }
        };
        if arrived {
            self.launching = Launching::Idle;
        } else {
            self.expire(now);
        }
    }

    /// Past the timeout a launch is a failure the operator sees.
    fn expire(&mut self, now: Instant) {
        if let Launching::Coming { op, since, log, .. } = &self.launching
            && now.saturating_duration_since(*since) > self.launch_timeout
        {
            self.last_outcome = Some(LobbyOutcome::NoConsole {
                op: *op,
                log: log.clone(),
            });
            self.launching = Launching::Idle;
        }
    }

    /// Why a start of `thought` cannot go now; `None` when it can: a lobby answers, the
    /// thought has text, no launch is on its way, and no session is live (the lobby refuses a
    /// second one).
    pub fn start_refusal(&self, thought: &str) -> Option<String> {
        if let Some(why) = self.press_refusal() {
            return Some(why);
        }
        if thought.trim().is_empty() {
            return Some("the thought is empty".to_string());
        }
        if thought.chars().count() > TEXT_LIMIT {
            return Some(format!(
                "the thought is longer than {TEXT_LIMIT} characters"
            ));
        }
        self.draft_refusal(&Composer::Home).map(str::to_string)
    }

    /// Why a resume of `task` cannot go now; `None` when it can.
    pub fn resume_refusal(&self, task: &str) -> Option<String> {
        if let Some(why) = self.press_refusal() {
            return Some(why);
        }
        let listed = self
            .index
            .as_ref()
            .and_then(|i| i.sessions.iter().find(|s| s.task == task));
        match listed {
            None => Some(format!("no session {task}")),
            Some(summary) if summary.is_closed() => Some(format!("{task} is closed")),
            Some(_) => None,
        }
    }

    fn press_refusal(&self) -> Option<String> {
        if self.phase != LobbyPhase::Attached {
            return Some("no lobby is attached".to_string());
        }
        if self.is_starting() {
            return Some("a session is still coming up".to_string());
        }
        let live = self.index.as_ref().and_then(|i| i.live_task());
        live.map(|task| format!("a brain is live: {task}"))
    }

    /// `POST /start`. The operator's press is the go. It takes the staged ids of Home's draft
    /// as `files`, and the draft clears only when the lobby takes the start.
    pub fn start(&mut self, mut request: StartRequest) -> LobbyStep {
        if let Some(why) = self.start_refusal(&request.thought) {
            return LobbyStep::NotSent(why);
        }
        let id = self.begin(LobbyOp::Start);
        if request.files.is_empty() {
            request.files = self.draft_ids(&Composer::Home);
        }
        if !request.files.is_empty() {
            self.draft_apply(&Composer::Home, DraftEvent::Sent { press: id });
        }
        self.sending_thought = Some(request.thought.clone());
        LobbyStep::Sent {
            id,
            effects: vec![LobbyEffect::Start { id, request }],
        }
    }

    /// `POST /resume`.
    pub fn resume(&mut self, task: &str) -> LobbyStep {
        if let Some(why) = self.resume_refusal(task) {
            return LobbyStep::NotSent(why);
        }
        let id = self.begin(LobbyOp::Resume);
        LobbyStep::Sent {
            id,
            effects: vec![LobbyEffect::Resume {
                id,
                task: task.to_string(),
            }],
        }
    }

    fn begin(&mut self, op: LobbyOp) -> PressId {
        self.presses += 1;
        let id = PressId(self.presses);
        let current_before = self.index.as_ref().and_then(|i| i.current.clone());
        self.launching = Launching::Sending {
            id,
            op,
            current_before,
        };
        id
    }

    /// The record page of one session: its snapshot, and one page of its log when the lobby
    /// serves history.
    pub fn open_record(&self, task: &str) -> Vec<LobbyEffect> {
        let mut effects = vec![LobbyEffect::FetchRecord {
            task: task.to_string(),
        }];
        if self
            .index
            .as_ref()
            .is_some_and(|i| i.capabilities.iter().any(|c| c == "history"))
        {
            effects.push(LobbyEffect::FetchHistory {
                task: task.to_string(),
                source: HistorySource::Log,
                cursor: HistoryCursor::Newest,
                limit: None,
            });
        }
        effects
    }
}

#[cfg(test)]
#[path = "lobby_tests.rs"]
mod tests;
