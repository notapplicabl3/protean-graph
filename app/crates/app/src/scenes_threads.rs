//! The scenes of the chat threads, from the fixture `chat-threads.json` (a session's seven threads,
//! written to the contract's keys), the thinking session and the library's own presses with the
//! lobby's answers applied in place: no lobby, no brain. As every scene, each sets the phase and
//! its drivers never start.

use super::conversation::answered_log;
use super::{SCENE_NOW, live, read_chat};
use crate::state::State;
use console::chat_key::{ChatHome, ChatKey, ThreadId};
use console::lobby::{
    CHAT_CAPABILITY, CHAT_STREAM_CAPABILITY, CHAT_THREADS_CAPABILITY, LobbyEffect, LobbyEvent,
    LobbyStep, MetaPress,
};
use console::models::chat::{ThreadIndex, ThreadMeta};
use console::record::panel::SidePanelTab;
use std::time::Instant;

const THREADS: &str = include_str!("../../console/fixtures/chat-threads.json");

/// The thread whose question waits for its reply.
pub const RETRY: &str = "9a8b7c6d5e4f3a21";
/// The thread with a reply that the operator has not seen.
pub const TEST_LOG: &str = "5d4c3b2a1f0e9d81";
/// The thread whose last exchange failed.
pub const SLOW: &str = "3e2d1c0b9a8f7e61";
/// The pinned thread.
pub const NOTE: &str = "7c1e0a9b2d4f6e81";

/// The fixture's list: seven threads, one pinned, two archived.
pub fn thread_index() -> ThreadIndex {
    serde_json::from_str(THREADS).unwrap_or_default()
}

/// The page's session home.
fn home(s: &State) -> Option<ChatHome> {
    s.page_task().map(ChatHome::Session)
}

/// A thread of the page's session.
pub fn thread(s: &State, id: &str) -> Option<ChatKey> {
    let task = s.page_task()?;
    Some(ChatKey::session(&task, ThreadId::parse(id)?))
}

/// The lobby's index lists `capabilities` too.
fn serve(s: &mut State, capabilities: &[&str]) {
    let mut index = s.lobby.index().cloned().unwrap_or_default();
    index
        .capabilities
        .extend(capabilities.iter().map(|c| c.to_string()));
    s.lobby.apply(LobbyEvent::Index {
        index,
        now: Instant::now(),
    });
}

/// The list read that the tab asked for lands with `list`. Nothing else goes out.
fn land_list(s: &mut State, list: ThreadIndex) {
    let asked = s.lobby_queued.iter().find_map(|e| match e {
        LobbyEffect::FetchThreads { home, ticket } => Some((home.clone(), *ticket)),
        _ => None,
    });
    if let Some((home, ticket)) = asked {
        s.lobby.apply(LobbyEvent::ThreadsRead {
            home,
            ticket,
            result: Ok(list),
        });
    }
    s.lobby_queued.clear();
}

/// The live session on the Chat tab of a lobby that lists `chat_threads`, over the fixture's
/// list. The latest list says that the test log's thread has a new reply since the one before,
/// so its row has the dot. The thread `main` is open, over the answered transcript.
fn threads_over(s: &mut State) {
    live(s);
    serve(
        s,
        &[
            CHAT_CAPABILITY,
            CHAT_STREAM_CAPABILITY,
            CHAT_THREADS_CAPABILITY,
        ],
    );
    s.toggle_panel(SidePanelTab::Chat);
    let mut before = thread_index();
    for row in &mut before.threads {
        if row.id == TEST_LOG {
            row.turns -= 1;
        }
    }
    land_list(s, before);
    let Some(home) = home(s) else { return };
    let effects = s.lobby.open_tab(&home, SCENE_NOW.0);
    s.lobby_queued.extend(effects);
    land_list(s, thread_index());
    let main = ChatKey::main(home.task().unwrap_or_default());
    let effects = s.lobby.open_thread(&main);
    s.lobby_queued.extend(effects);
    read_chat(s, answered_log());
    s.chat.shown = s.chat_key();
}

/// The header of the Chat tab over the open thread: its title with the chevron, New chat and
/// the menu. The list is closed.
pub fn chat_threads(s: &mut State) {
    threads_over(s);
}

/// The list open under the title: the Pinned group, then four threads by their last activity
/// (one streams, one is unread, one failed, the open one with its two cues), the Archived row.
pub fn chat_threads_open(s: &mut State) {
    threads_over(s);
    s.chat.threads.list_open = true;
}

/// New chat before the first send: the draft's title, the empty transcript with its scope
/// line, the composer with the focus. No row, and no call.
pub fn chat_thread_draft(s: &mut State) {
    threads_over(s);
    let Some(home) = home(s) else { return };
    if let Some(made) = s.lobby.new_chat(&home, true, SCENE_NOW.0) {
        s.chat.draft_mut(made.key()).focused = true;
    }
    s.chat.shown = s.chat_key();
}

/// The lobby answered an Archive of the failed thread: the notice "Chat archived" with Undo.
pub fn chat_thread_archived(s: &mut State) {
    threads_over(s);
    let Some(key) = thread(s, SLOW) else { return };
    if let LobbyStep::Sent { id, .. } = s.lobby.thread_press(&key, MetaPress::Archive) {
        s.lobby.apply(LobbyEvent::ThreadMetaSet {
            id,
            key,
            result: Ok(ThreadMeta {
                title: "List the slow tests".to_string(),
                title_source: "first_line".to_string(),
                pinned: false,
                archived: true,
            }),
        });
    }
    s.lobby_queued.clear();
}

/// A lobby that lists `chat` and `chat_stream` and not `chat_threads`: the Chat tab of before,
/// with no header and no list.
pub fn chat_threads_unserved(s: &mut State) {
    live(s);
    serve(s, &[CHAT_CAPABILITY, CHAT_STREAM_CAPABILITY]);
    s.toggle_panel(SidePanelTab::Chat);
    read_chat(s, answered_log());
}

#[cfg(test)]
#[path = "scenes_threads_tests.rs"]
mod tests;
