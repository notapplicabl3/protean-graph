//! The headless scenes (`--scene NAME`): each loads fixture data from `crates/console/fixtures/`
//! and sets the phase without a brain, a lobby or a request, so the app renders headless. A
//! scene's state never starts its drivers, and its clock is fixed at 2026-10-18 09:05:00 UTC.
//!
//! An attached session needs a console endpoint, and only a console file read gives one. The
//! scenes read theirs from `fixtures/scene-root/`, whose token is a fixture's, never a brain's.

use crate::route::{Route, thought_of};
use crate::state::{Hour, LogSegment, State, Tool};
use console::lobby::{LobbyEffect, LobbyEvent};
use console::models::{ChatLog, HistoryEntry, HistoryPage, HistorySource};
use console::record::panel::SidePanelTab;
use console::session::Attempt;
use console::{
    BrainRoot, ConsoleLookup, Effect, Lobby, SessionEvent, SessionIndex, SessionSummary, Snapshot,
    StreamLine,
};
use std::path::{Path, PathBuf};
use std::time::Instant;

const THINKING: &str = include_str!("../../console/fixtures/snapshot-thinking.json");
const QUESTIONS: &str = include_str!("../../console/fixtures/snapshot-questions.json");
const LOBBY_HOME: &str = include_str!("../../console/fixtures/lobby-home.json");
const STREAM: &str = include_str!("../../console/fixtures/stream-think.ndjson");
const HELD: &str = include_str!("../../console/fixtures/snapshot-held.json");
const EXTRAS: &str = include_str!("../../console/fixtures/scene-extras.json");
const TICKS: &str = include_str!("../../console/fixtures/stream-ticks.ndjson");
const MEMORY: &str = include_str!("../../console/fixtures/record/lobby-memory.json");
const CHAT: &str = include_str!("../../console/fixtures/chat-log.json");

/// The scenes of the question chats on the Chat page.
#[path = "scenes_about.rs"]
pub mod about;
/// The scenes of the documents of an aemorph: the section, its empty line, a removal's
/// confirmation.
#[path = "scenes_aemorph_documents.rs"]
pub mod aemorph_documents;
/// The scenes of the aemorph page: the sheet, the texts, the log, the keeper.
#[path = "scenes_aemorph_page.rs"]
pub mod aemorph_page;
/// The scenes of Steer: the field, and a steer in the change log.
#[path = "scenes_aemorph_steer.rs"]
pub mod aemorph_steer;
/// The scenes of the aemorphs in Chat mode.
#[path = "scenes_aemorphs.rs"]
pub mod aemorphs;
/// The scenes of the conversation: the flow's replies, the chat's markdown, stream and actions.
#[path = "scenes_conversation.rs"]
pub mod conversation;
/// The scenes of the operator's files.
#[path = "scenes_files.rs"]
mod files;
/// The scenes of math in a reply.
#[path = "scenes_math.rs"]
pub mod math;
/// The scenes of math inside a line.
#[path = "scenes_math_inline.rs"]
pub mod math_inline;
/// The scenes of the Build and Chat modes.
#[path = "scenes_modes.rs"]
pub mod modes;
/// The scenes of the beat and of an order to a connector.
#[path = "scenes_order.rs"]
mod order;
/// The scenes of a session's title, pin and archive mark.
#[path = "scenes_sidebar.rs"]
pub mod sidebar;
/// The scenes of the chat threads.
#[path = "scenes_threads.rs"]
pub mod threads;

/// The scenes' clock: 2026-10-18 09:05:00 UTC, a zone at UTC.
pub const SCENE_NOW: (f64, i32) = (1_792_314_300.0, 0);

/// One scene: its name and what it sets.
pub type Scene = (&'static str, fn(&mut State));

/// The scenes, by name.
pub const SCENES: &[Scene] = &[
    ("no-brain", no_brain),
    ("home", home),
    ("live", live),
    ("question", question),
    ("ended", ended),
    ("record", record),
    ("panel-documents", panel_documents),
    ("panel-context", panel_context),
    ("panel-chat", panel_chat),
    ("logs-ticks", logs_ticks),
    ("graph", graph),
    ("spend", spend),
    ("more", more),
    ("held", held),
    ("search", search),
    ("settings", settings),
    ("home-project", home_project),
    ("chat-turns", chat_turns),
    ("chat-waiting", chat_waiting),
    ("chat-spent", chat_spent),
    ("chat-unserved", chat_unserved),
    ("chat-record", chat_record),
    ("order-held", order::order_held),
    ("order-held-fix", order::order_held_fix),
    ("order-flight", order::order_flight),
    ("order-shipped", order::order_shipped),
    ("reply-move", order::reply_move),
    ("unit-question", order::unit_question),
    ("order-stopped", order::order_stopped),
    ("graph-connectors", order::graph_connectors),
    ("ticks-beat", order::ticks_beat),
    ("attach-home", files::attach_home),
    ("attach-thought", files::attach_thought),
    ("attach-chat", files::attach_chat),
    ("attach-drop", files::attach_drop),
    ("documents-files", files::documents_files),
    ("sidebar-pinned", sidebar::sidebar_pinned),
    ("sidebar-menu", sidebar::sidebar_menu),
    ("sidebar-rename", sidebar::sidebar_rename),
    ("sidebar-archived", sidebar::sidebar_archived),
    ("search-archived", sidebar::search_archived),
    ("flow-replies", conversation::flow_replies),
    ("flow-running", conversation::flow_running),
    ("flow-earlier", conversation::flow_earlier),
    ("flow-earlier-open", conversation::flow_earlier_open),
    ("flow-answer", conversation::flow_answer),
    ("chat-markdown", conversation::chat_markdown),
    ("chat-streaming", conversation::chat_streaming),
    ("chat-cut", conversation::chat_cut),
    ("chat-actions", conversation::chat_actions),
    ("chat-web-searching", conversation::chat_web_searching),
    ("chat-threads", threads::chat_threads),
    ("chat-threads-open", threads::chat_threads_open),
    ("chat-thread-draft", threads::chat_thread_draft),
    ("chat-thread-archived", threads::chat_thread_archived),
    ("chat-threads-unserved", threads::chat_threads_unserved),
    ("chat-math", math::chat_math),
    ("chat-math-broken", math::chat_math_broken),
    ("chat-math-streaming", math::chat_math_streaming),
    ("chat-math-wide", math::chat_math_wide),
    ("flow-math", math::flow_math),
    ("chat-math-inline", math_inline::chat_math_inline),
    ("chat-math-inline-wide", math_inline::chat_math_inline_wide),
    (
        "chat-math-inline-streaming",
        math_inline::chat_math_inline_streaming,
    ),
    ("flow-math-inline", math_inline::flow_math_inline),
    ("mode-build", modes::mode_build),
    ("mode-chat", modes::mode_chat),
    ("chat-page-empty", modes::chat_page_empty),
    ("chat-page-math", modes::chat_page_math),
    ("chat-page-files", modes::chat_page_files),
    ("chat-page-unserved", modes::chat_page_unserved),
    ("chat-page-context", modes::chat_page_context),
    ("chat-page-cut", modes::chat_page_cut),
    ("chat-sidebar-search", modes::chat_sidebar_search),
    ("chat-sidebar-archived", modes::chat_sidebar_archived),
    ("chat-about-open", about::chat_about_open),
    ("chat-about-empty", about::chat_about_empty),
    ("chat-about-list", about::chat_about_list),
    ("chat-about-dot", about::chat_about_dot),
    ("aemorph-sidebar", aemorphs::aemorph_sidebar),
    ("aemorph-chat", aemorphs::aemorph_chat),
    ("aemorph-draft", aemorphs::aemorph_draft),
    ("aemorph-page", aemorphs::aemorph_page),
    ("aemorph-archived", aemorphs::aemorph_archived),
    ("aemorph-search", aemorphs::aemorph_search),
    ("aemorph-new", aemorph_page::aemorph_new),
    ("aemorph-from-chat", aemorph_page::aemorph_from_chat),
    ("aemorph-page-full", aemorph_page::aemorph_page_full),
    ("aemorph-editing", aemorph_page::aemorph_editing),
    ("aemorph-updating", aemorph_page::aemorph_updating),
    ("aemorph-change", aemorph_page::aemorph_change),
    ("aemorph-chat-updated", aemorph_page::aemorph_chat_updated),
    ("aemorph-empty-group", aemorph_page::aemorph_empty_group),
    ("aemorph-steer", aemorph_steer::aemorph_steer),
    ("aemorph-steered", aemorph_steer::aemorph_steered),
    ("aemorph-documents", aemorph_documents::aemorph_documents),
    (
        "aemorph-documents-empty",
        aemorph_documents::aemorph_documents_empty,
    ),
    (
        "aemorph-document-remove",
        aemorph_documents::aemorph_document_remove,
    ),
];

/// The scenes' own brain root: two console files, nothing else.
pub fn scene_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../console/fixtures/scene-root")
}

/// A fixture snapshot.
pub fn snapshot(json: &str) -> Snapshot {
    serde_json::from_str(json).unwrap_or_default()
}

/// The thinking session's snapshot.
pub fn thinking() -> Snapshot {
    snapshot(THINKING)
}

/// The held session's snapshot with three open questions and one answered.
pub fn questions() -> Snapshot {
    snapshot(QUESTIONS)
}

/// The thinking session with the scene extras: its documents by branch, the delivered summary
/// and the latest tick's firing set.
pub fn delivered() -> Snapshot {
    let mut value: serde_json::Value = serde_json::from_str(THINKING).unwrap_or_default();
    let extras: serde_json::Value = serde_json::from_str(EXTRAS).unwrap_or_default();
    if let (Some(base), Some(extra)) = (value.as_object_mut(), extras.as_object()) {
        for (key, part) in extra {
            base.insert(key.clone(), part.clone());
        }
    }
    serde_json::from_value(value).unwrap_or_default()
}

/// A plan held for Approve in hold mode, with no question open.
pub fn held_plan() -> Snapshot {
    snapshot(HELD)
}

/// The tick stream's lines: walks at four ticks, one cut before its tick was counted.
pub fn tick_lines() -> Vec<StreamLine> {
    TICKS.lines().map(StreamLine::decode).collect()
}

/// Home's index: four sessions, none live.
pub fn home_index() -> SessionIndex {
    serde_json::from_str(LOBBY_HOME).unwrap_or_default()
}

/// The stream fixture's lines, without its transcript line.
pub fn stream_lines() -> Vec<StreamLine> {
    STREAM
        .lines()
        .map(StreamLine::decode)
        .filter(|l| !matches!(l, StreamLine::Transcript(_)))
        .collect()
}

/// A fresh scene: the root that names no saved path, no IO, the hour fixed.
fn fresh(s: &mut State) {
    let root = BrainRoot::resolve_in(None, None, Path::new("/home/operator"));
    *s = State::new(root);
    s.queued.clear();
    s.scene = true;
    s.hour = Hour::Pinned(9);
    s.pinned = Some(SCENE_NOW);
}

/// A new session on the state's root, and the attempt of its first console read.
fn new_session(s: &mut State) -> console::session::Attempt {
    let (session, effects) = console::Session::new(&s.root);
    s.session = session;
    effects
        .iter()
        .find_map(|e| match e {
            Effect::ReadConsoleFile { read } => Some(*read),
            _ => None,
        })
        .unwrap_or_default()
}

/// The session for a task whose console file is gone: no brain.
fn gone(s: &mut State, task: &str) {
    let read = new_session(s);
    s.session.apply(SessionEvent::ConsoleRead {
        read,
        lookup: ConsoleLookup::Missing {
            task: task.to_string(),
        },
        now: Instant::now(),
    });
}

/// Attaches the session to `snapshot` through the scene root's console file, then feeds it
/// `lines` as stream lines. No request goes out: the effects are dropped.
pub fn attach(s: &mut State, snapshot: Snapshot, lines: &[StreamLine]) {
    attach_stream(s, snapshot, lines);
}

/// `attach`, and the stream attempt it attached on (`None` when the console file was not usable).
fn attach_stream(s: &mut State, snapshot: Snapshot, lines: &[StreamLine]) -> Option<Attempt> {
    let read = new_session(s);
    let task = snapshot.task.clone();
    let lookup = match BrainRoot::at(scene_root()).console_endpoint(&task) {
        Ok(endpoint) => ConsoleLookup::Live(endpoint),
        Err(error) => ConsoleLookup::Invalid {
            task,
            reason: error.to_string(),
        },
    };
    let opened = s.session.apply(SessionEvent::ConsoleRead {
        read,
        lookup,
        now: Instant::now(),
    });
    let stream = opened.iter().find_map(|e| match e {
        Effect::OpenStream { stream, .. } => Some(*stream),
        _ => None,
    })?;
    let mut feed = vec![StreamLine::Snapshot(Box::new(snapshot))];
    feed.extend(lines.iter().cloned());
    for line in feed {
        s.apply_session(SessionEvent::Line { stream, line });
    }
    s.queued.clear();
    Some(stream)
}

/// A lobby that answered with `index`.
pub fn lobby_with(index: SessionIndex) -> Lobby {
    let mut lobby = Lobby::new();
    lobby.apply(LobbyEvent::Index {
        index,
        now: Instant::now(),
    });
    lobby
}

/// A lobby row for a live snapshot.
pub fn live_row(snapshot: &Snapshot) -> SessionSummary {
    SessionSummary {
        task: snapshot.task.clone(),
        thought: thought_of(snapshot),
        project: snapshot.project.clone(),
        workspace: snapshot.workspace.clone(),
        created: "2026-10-24T09:00:00+00:00".to_string(),
        tick: snapshot.tick,
        cost_usd: snapshot.cost_usd,
        paused: snapshot.paused,
        mode_text: snapshot.mode_text.clone(),
        awaiting_thought: snapshot.awaiting_thought,
        open_questions: snapshot
            .questions
            .iter()
            .filter(|q| q.status == "open")
            .count() as i64,
        held: snapshot.held.as_ref().map(|h| h.label()),
        held_approved: snapshot.held.as_ref().map(|h| h.approved),
        moves: snapshot.moves.len() as i64,
        last_move: snapshot.moves.last().map(|m| m.kind.clone()),
        doing: snapshot.doing.clone(),
        standing: snapshot
            .thought
            .as_ref()
            .map(|t| t.standing.clone())
            .unwrap_or_default(),
        live: true,
        pid: Some(4242),
        ..SessionSummary::default()
    }
}

/// Home's index with `snapshot`'s session live and current.
pub fn index_with_live(snapshot: &Snapshot) -> SessionIndex {
    let mut index = home_index();
    index.sessions.retain(|r| r.task != snapshot.task);
    index.sessions.insert(0, live_row(snapshot));
    index.current = Some(snapshot.task.clone());
    index
}

/// No brain serves the session that `state/current` names, and no lobby answers.
pub fn no_brain(s: &mut State) {
    fresh(s);
    gone(s, "task-20261022T180000");
    s.lobby.apply(LobbyEvent::Absent {
        reason: "no lobby.json: run protean lobby".to_string(),
        now: Instant::now(),
    });
    s.route = Route::Live;
}

/// Home with a lobby index and no live session.
pub fn home(s: &mut State) {
    fresh(s);
    let index = home_index();
    let current = index.current.clone().unwrap_or_default();
    gone(s, &current);
    s.lobby = lobby_with(index);
    s.route = Route::Home;
}

/// The thinking session attached, with the stream fixture's events.
pub fn live(s: &mut State) {
    fresh(s);
    let snapshot = thinking();
    s.lobby = lobby_with(index_with_live(&snapshot));
    attach(s, snapshot, &stream_lines());
    s.route = Route::Live;
}

/// The live session after its run ended: the last snapshot and the events stay, under the
/// notice with the resume command. The stream ended and the console file is gone.
pub fn ended(s: &mut State) {
    fresh(s);
    let snapshot = thinking();
    let task = snapshot.task.clone();
    let mut index = index_with_live(&snapshot);
    for row in &mut index.sessions {
        if row.task == task {
            row.live = false;
            row.pid = None;
            row.terminal = Some("interrupted".to_string());
        }
    }
    s.lobby = lobby_with(index);
    if let Some(stream) = attach_stream(s, snapshot, &stream_lines()) {
        s.session.apply(SessionEvent::StreamEnded {
            stream,
            reason: "the brain closed the stream".to_string(),
            lookup: ConsoleLookup::Missing { task },
            now: Instant::now(),
        });
    }
    s.route = Route::Live;
}

/// A held session with three open questions.
pub fn question(s: &mut State) {
    fresh(s);
    let snapshot = questions();
    s.lobby = lobby_with(index_with_live(&snapshot));
    let lines: Vec<StreamLine> = stream_lines().into_iter().take(4).collect();
    attach(s, snapshot, &lines);
    s.route = Route::Live;
}

/// The record of an ended session and one page of its log.
pub fn record(s: &mut State) {
    fresh(s);
    let mut lobby = lobby_with(home_index());
    let mut snapshot = thinking();
    snapshot.live = false;
    snapshot.terminal = Some("stopped".to_string());
    snapshot.stop_reason = Some("closed".to_string());
    snapshot.questions.clear();
    let task = snapshot.task.clone();
    let mut offset = 0;
    let lines = STREAM
        .lines()
        .map(|line| {
            let entry = HistoryEntry {
                offset,
                bytes: line.len() as u64 + 1,
                line: serde_json::from_str(line).ok(),
                raw: None,
                omitted: None,
            };
            offset += entry.bytes;
            entry
        })
        .filter(|e| {
            e.line
                .as_ref()
                .and_then(|l| l.get("event"))
                .is_some_and(|v| v != "transcript")
        })
        .collect();
    lobby.apply(LobbyEvent::Record {
        task: task.clone(),
        result: Ok(Box::new(snapshot)),
    });
    lobby.apply(LobbyEvent::History {
        task: task.clone(),
        source: HistorySource::Log,
        result: Ok(HistoryPage {
            task: task.clone(),
            source: "log".to_string(),
            size: offset,
            from: 0,
            to: offset,
            lines,
            ..HistoryPage::default()
        }),
    });
    s.lobby = lobby;
    gone(s, "task-20261022T180000");
    s.route = Route::Record(task);
}

/// The live scene with the scene extras.
fn live_delivered(s: &mut State) {
    fresh(s);
    let snapshot = delivered();
    s.lobby = lobby_with(index_with_live(&snapshot));
    attach(s, snapshot, &stream_lines());
    s.route = Route::Live;
}

/// The side panel on Documents: the session's files by branch.
pub fn panel_documents(s: &mut State) {
    live_delivered(s);
    s.toggle_panel(SidePanelTab::Documents);
}

/// The side panel on Context: the delivered summary and its receipt.
pub fn panel_context(s: &mut State) {
    live_delivered(s);
    s.toggle_panel(SidePanelTab::Context);
}

/// The side panel on Chat, served, before the first question: the scope line and the composer.
pub fn panel_chat(s: &mut State) {
    live(s);
    serve_chat(s);
    s.toggle_panel(SidePanelTab::Chat);
    read_chat(
        s,
        ChatLog {
            chat_max_usd: Some(3.0),
            ..ChatLog::default()
        },
    );
}

/// The chat fixture: four exchanges, the last one a failed call, $0.64 of $3.
pub fn chat_log() -> ChatLog {
    serde_json::from_str(CHAT).unwrap_or_default()
}

/// The lobby's index lists `chat` too.
pub fn serve_chat(s: &mut State) {
    let mut index = s.lobby.index().cloned().unwrap_or_default();
    index
        .capabilities
        .push(console::lobby::CHAT_CAPABILITY.to_string());
    s.lobby.apply(LobbyEvent::Index {
        index,
        now: Instant::now(),
    });
}

/// The transcript read that the open tab asked for lands with `log`. Nothing else goes out.
pub fn read_chat(s: &mut State, log: ChatLog) {
    let asked = s.lobby_queued.iter().find_map(|e| match e {
        LobbyEffect::FetchChat { key, ticket } => Some((key.clone(), *ticket)),
        _ => None,
    });
    if let Some((key, ticket)) = asked {
        s.lobby.apply(LobbyEvent::ChatRead {
            key,
            ticket,
            result: Ok(log),
        });
    }
    s.lobby_queued.clear();
}

/// The Chat tab over the fixture's transcript: a reply with its meta line, a proposed thought
/// with its press, one the brain took at 09:00:05, a failed call with Try again, the spend line.
pub fn chat_turns(s: &mut State) {
    live(s);
    serve_chat(s);
    s.toggle_panel(SidePanelTab::Chat);
    read_chat(s, chat_log());
    let Some(key) = s.chat_key() else { return };
    let turn = s
        .lobby
        .chat_state(&key)
        .map(|c| c.turns())
        .and_then(|turns| turns.get(5).cloned());
    let Some(turn) = turn else { return };
    if console::lobby::send_thought(&mut s.lobby, &mut s.session, &key, &turn).is_err() {
        return;
    }
    let Some(id) = s.session.pending().last().map(|p| p.id) else {
        return;
    };
    s.apply_session(SessionEvent::PressAnswered {
        id,
        result: Ok(console::Event {
            ts: Some("2026-10-18T09:00:05+00:00".to_string()),
            event: "think".to_string(),
            ..console::Event::default()
        }),
    });
    s.seen_answer = Some(id);
    s.queued.clear();
}

/// A question on its way for 14 s: the operator's turn and the waiting row with its time.
pub fn chat_waiting(s: &mut State) {
    live(s);
    serve_chat(s);
    s.toggle_panel(SidePanelTab::Chat);
    read_chat(s, chat_log());
    if let Some(key) = s.chat_key() {
        let _ = s.lobby.chat(
            &key,
            "Which unit failed first, and why?",
            SCENE_NOW.0 - 14.0,
        );
    }
    s.lobby_queued.clear();
}

/// The chat spent its $3 cap: the budget reason above the closed composer, the line in the
/// warning hue.
pub fn chat_spent(s: &mut State) {
    live(s);
    serve_chat(s);
    s.toggle_panel(SidePanelTab::Chat);
    read_chat(
        s,
        ChatLog {
            chat_usd: 3.0,
            ..chat_log()
        },
    );
}

/// A lobby that does not list `chat`: the scope line, and the reason above the closed composer.
/// No read is asked for.
pub fn chat_unserved(s: &mut State) {
    live(s);
    s.toggle_panel(SidePanelTab::Chat);
}

/// The record of an ended session on Chat: its transcript, and each proposed thought's press off
/// with its reason.
pub fn chat_record(s: &mut State) {
    record(s);
    serve_chat(s);
    s.toggle_panel(SidePanelTab::Chat);
    read_chat(s, chat_log());
}

/// Logs open on Ticks, over the tick stream, with the walk at tick 3 open.
pub fn logs_ticks(s: &mut State) {
    fresh(s);
    let snapshot = delivered();
    let task = snapshot.task.clone();
    s.lobby = lobby_with(index_with_live(&snapshot));
    attach(s, snapshot, &tick_lines());
    s.route = Route::Live;
    s.page.logs_open = true;
    s.page.log_segment = LogSegment::Ticks;
    s.page.toggle_band(&task, "walk:w3");
}

/// More ▸ Graph: the graph in the whole pane.
pub fn graph(s: &mut State) {
    live(s);
    s.show_graph(true);
}

/// Spend's popover open over the foot.
pub fn spend(s: &mut State) {
    live(s);
    s.page.tool = Some(Tool::Spend);
}

/// More's popover open under the toolbar.
pub fn more(s: &mut State) {
    live(s);
    s.page.tool = Some(Tool::More);
}

/// Held work in the current card with Approve.
pub fn held(s: &mut State) {
    fresh(s);
    let snapshot = held_plan();
    s.lobby = lobby_with(index_with_live(&snapshot));
    attach(
        s,
        snapshot,
        &stream_lines().into_iter().take(4).collect::<Vec<_>>(),
    );
    s.route = Route::Live;
}

/// Home with the sidebar's Search panel open on a query.
pub fn search(s: &mut State) {
    home(s);
    s.toggle_search();
    s.shell.query = rune::TextEdit::new("protean");
    s.shell.query.focused = true;
}

/// The memory fixture: three earlier sessions on `protean-mac`, oldest first.
pub fn memory() -> console::models::MemoryIndex {
    serde_json::from_str(MEMORY).unwrap_or_default()
}

/// Home with a named project, a chosen workspace and the project's Last session card, from a
/// lobby that lists `memory`.
pub fn home_project(s: &mut State) {
    fresh(s);
    let mut index = home_index();
    index.capabilities.push("memory".to_string());
    let current = index.current.clone().unwrap_or_default();
    gone(s, &current);
    s.lobby = lobby_with(index);
    s.route = Route::Home;
    let memory = memory();
    s.home.project = Some(memory.project.clone());
    s.home.memory_asked = Some(memory.project.clone());
    s.home.workspace = Some(PathBuf::from("/home/operator/clones/viewer-spike"));
    s.lobby.apply(LobbyEvent::Memory {
        project: memory.project.clone(),
        result: Ok(memory),
    });
}

/// The Settings page over Home's lobby, one notice kind off. The lobby process saw the lobby
/// answer; the scene's root has no lobby program.
pub fn settings(s: &mut State) {
    home(s);
    s.open_settings();
    s.process
        .apply(console::lobby_process::ProcessEvent::Looked {
            answer: Ok(()),
            now: Instant::now(),
        });
    s.shell
        .prefs
        .notices
        .set_enabled(false, console::record::notices::NoticeKind::Explore);
}

#[cfg(test)]
#[path = "scenes_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "scenes_page_tests.rs"]
mod page_tests;

#[cfg(test)]
#[path = "scenes_shell_tests.rs"]
mod shell_tests;

#[cfg(test)]
#[path = "scenes_home_tests.rs"]
mod home_tests;

#[cfg(test)]
#[path = "scenes_chat_tests.rs"]
mod chat_tests;

#[cfg(test)]
#[path = "scenes_conversation_tests.rs"]
mod conversation_tests;
