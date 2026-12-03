//! The scenes of the two modes, Build and Chat, from the fixture `chat-home-threads.json` (eleven
//! chats of the chat home, four archived, written to the contract's keys),
//! `chat-home-files.json` (one chat's own files), the thinking session, and the library's own
//! presses with the lobby's answers applied in place: no lobby, no brain, no request. As every
//! scene, each sets the phase and its drivers never start.

use super::{SCENE_NOW, live};
use crate::route::Route;
use crate::state::State;
use console::attach::{Composer, Payload};
use console::chat_key::{ChatHome, ChatKey, FileStore, ThreadId};
use console::lobby::{
    CHAT_CAPABILITY, CHAT_HOME_CAPABILITY, CHAT_STREAM_CAPABILITY, CHAT_THREADS_CAPABILITY,
    ChatStreamEvent, FilesEffect, FilesEvent, LobbyEffect, LobbyEvent, LobbyStep, MetaPress,
};
use console::models::chat::{ThreadIndex, ThreadMeta};
use console::models::files::FILES_CAPABILITY;
use console::models::{ChatLog, ChatTurn, FileEntry, FileIndex};
use std::time::Instant;

const THREADS: &str = include_str!("../../console/fixtures/chat-home-threads.json");
const FILES: &str = include_str!("../../console/fixtures/chat-home-files.json");
const LIMITS: &str = include_str!("../../console/fixtures/files-limits.json");

/// The chat whose reply streams while another chat is open.
pub const SORTING: &str = "c4a1d0e9b8f70001";
/// The chat of the Parseval check: a display formula and a code block.
pub const FOURIER: &str = "c4a1d0e9b8f70002";
/// The chat with a reply that the operator has not seen.
pub const LEMMA: &str = "c4a1d0e9b8f70003";
/// The chat that the mode's scene shows.
pub const LECTURE: &str = "c4a1d0e9b8f70004";
/// The chat with files: two on its sent question, two on its composer.
pub const UNITS: &str = "c4a1d0e9b8f70005";

/// Each capability of the chat home. The lobby lists `files` only in `chat-page-files`: the attach
/// parts belong to the scenes of files.
pub const HOME: &[&str] = &[
    CHAT_CAPABILITY,
    CHAT_STREAM_CAPABILITY,
    CHAT_THREADS_CAPABILITY,
    CHAT_HOME_CAPABILITY,
];

/// The fixture's list of the chat home.
pub fn home_index() -> ThreadIndex {
    serde_json::from_str(THREADS).unwrap_or_default()
}

/// A chat of the chat home.
pub fn home_key(id: &str) -> ChatKey {
    ChatKey {
        home: ChatHome::Home,
        thread: ThreadId::parse(id).unwrap_or_else(ThreadId::main),
    }
}

/// The lobby's index lists `capabilities` too, and the file limits that it asked for land.
fn serve_home(s: &mut State, capabilities: &[&str]) {
    let mut index = s.lobby.index().cloned().unwrap_or_default();
    index
        .capabilities
        .extend(capabilities.iter().map(|c| c.to_string()));
    let effects = s.lobby.apply(LobbyEvent::Index {
        index,
        now: Instant::now(),
    });
    for effect in effects {
        if let LobbyEffect::Files(FilesEffect::List {
            store: None,
            ticket,
        }) = effect
        {
            s.lobby.apply(LobbyEvent::Files(FilesEvent::Listed {
                store: None,
                ticket,
                result: Ok(files(LIMITS)),
            }));
        }
    }
}

/// The live session in Build, then the Chat page over a lobby that lists `capabilities`: the
/// page asked for its list.
fn chat_mode(s: &mut State, capabilities: &[&str]) {
    live(s);
    serve_home(s, capabilities);
    s.lobby_queued.clear();
    s.open(Route::Chat);
}

/// One question and one reply of the seat, at the two times (UTC) of 2026-10-18.
pub(super) fn exchange(question: &str, reply: &str, asked: &str, replied: &str) -> Vec<ChatTurn> {
    vec![
        ChatTurn {
            when: format!("2026-10-18T{asked}+00:00"),
            ..ChatTurn::operator(question)
        },
        ChatTurn {
            when: format!("2026-10-18T{replied}+00:00"),
            who: "seat".to_string(),
            text: Some(reply.to_string()),
            cost_usd: Some(0.06),
            ..ChatTurn::default()
        },
    ]
}

pub(super) fn transcript(turns: Vec<ChatTurn>, spent: f64) -> ChatLog {
    ChatLog {
        turns,
        chat_usd: spent,
        chat_max_usd: Some(3.0),
        ..ChatLog::default()
    }
}

/// The lecture's transcript with the lobby's three counts of the seat's context. The counts are
/// the lobby's own, from the whole chat: the scene sets them and draws the two newest messages.
fn counted(left: i64, cut: i64) -> ChatLog {
    ChatLog {
        context_turns: Some(50),
        context_left: Some(left),
        context_cut: Some(cut),
        ..transcript_of(LECTURE)
    }
}

/// The chat `id` opens as a press on its row opens it, and its read lands with `log`.
fn open_with(s: &mut State, id: &str, log: ChatLog) {
    for effect in s.lobby.open_thread(&home_key(id)) {
        match effect {
            LobbyEffect::FetchChat { key, ticket } => {
                let more = s.lobby.apply(LobbyEvent::ChatRead {
                    key,
                    ticket,
                    result: Ok(log.clone()),
                });
                s.lobby_queued.extend(more);
            }
            other => s.lobby_queued.push(other),
        }
    }
    answer_reads(s, &home_index());
    s.chat.shown = s.chat_key();
}

/// Each chat's transcript in these scenes, by id; a chat with none reads as empty.
pub(super) fn transcript_of(id: &str) -> ChatLog {
    match id {
        SORTING => transcript(
            exchange(
                "Compare insertion sort and merge sort for a short list.",
                "For a short list, insertion sort is often faster: it has less overhead.",
                "08:58:10",
                "08:58:40",
            ),
            0.04,
        ),
        LECTURE => transcript(
            exchange(
                "Summarize the lecture notes in three points.",
                LECTURE_REPLY,
                "08:30:00",
                "08:30:20",
            ),
            0.05,
        ),
        FOURIER => transcript(
            exchange(
                "Check the Fourier series of x² on [−π, π], and test the coefficients with \
                 Parseval.",
                FOURIER_REPLY,
                "08:42:10",
                "08:42:31",
            ),
            0.06,
        ),
        UNITS => {
            let mut turns = exchange(
                "Convert the table in the notes to metric units, and check the plot.",
                "The table has six rows. Each length is now in metres, and each mass in \
                 kilograms. The plot agrees with the new table.",
                "08:20:00",
                "08:20:30",
            );
            turns[0].files = vec!["f1".to_string(), "f2".to_string()];
            turns[0].when = "2026-10-14T16:02:10+00:00".to_string();
            turns[1].when = "2026-10-14T16:02:40+00:00".to_string();
            transcript(turns, 0.07)
        }
        _ => transcript(Vec::new(), 0.0),
    }
}

/// Each read that the state asked for lands, as the driver would answer it: the chat home's list
/// with `list`, each transcript with the chat's own. A read that an answer asks lands too.
fn answer_reads(s: &mut State, list: &ThreadIndex) {
    for _ in 0..8 {
        let effects = std::mem::take(&mut s.lobby_queued);
        if effects.is_empty() {
            return;
        }
        for effect in effects {
            let event = match effect {
                LobbyEffect::FetchThreads { home, ticket } => LobbyEvent::ThreadsRead {
                    home,
                    ticket,
                    result: Ok(list.clone()),
                },
                LobbyEffect::FetchChat { key, ticket } => LobbyEvent::ChatRead {
                    result: Ok(transcript_of(key.thread.as_str())),
                    key,
                    ticket,
                },
                _ => continue,
            };
            let more = s.lobby.apply(event);
            s.lobby_queued.extend(more);
        }
    }
}

/// The chat `id` opens as a press on its row opens it, with its transcript.
pub(super) fn open_over(s: &mut State, id: &str) {
    let key = home_key(id);
    let effects = s.lobby.open_thread(&key);
    s.lobby_queued.extend(effects);
    answer_reads(s, &home_index());
    s.chat.shown = s.chat_key();
}

/// The Chat page over the fixture's list. The latest list says that the lemma's chat has a new
/// reply since the one before, so its row has the dot. The sorting chat asks a second question,
/// and its reply streams; the caller opens another chat.
pub(super) fn home_over(s: &mut State, capabilities: &[&str]) {
    chat_mode(s, capabilities);
    let mut before = home_index();
    for row in &mut before.threads {
        if row.id == LEMMA {
            row.turns -= 2;
        }
    }
    answer_reads(s, &before);
    let effects = s.lobby.open_tab(&ChatHome::Home, SCENE_NOW.0);
    s.lobby_queued.extend(effects);
    answer_reads(s, &home_index());
    open_over(s, SORTING);
    let key = home_key(SORTING);
    let asked = s
        .lobby
        .chat(&key, "And for a long list?", SCENE_NOW.0 - 4.0);
    if let LobbyStep::Sent { id, .. } = asked {
        s.lobby
            .apply(LobbyEvent::ChatStream(ChatStreamEvent::Delta {
                id,
                key,
                text: "For a long list, merge sort wins: it runs in".to_string(),
            }));
    }
    s.lobby_queued.clear();
}

/// The lecture's reply: a short list in markdown.
const LECTURE_REPLY: &str = "The notes cover three topics:\n\n1. **Series** and when they \
converge.\n2. The ratio test, with two examples.\n3. Power series and their radius.\n\nThe last \
example is the one to practise first.";

/// Chat mode: the Chat page over one conversation, the switch on Chat, one chat in the list whose
/// reply streams and one with an unread reply.
pub fn mode_chat(s: &mut State) {
    home_over(s, HOME);
    open_over(s, LECTURE);
}

/// A chat near the cutoff: over the composer, the line that says how many messages are left
/// before the seat stops reading the oldest ones.
pub fn chat_page_context(s: &mut State) {
    home_over(s, HOME);
    open_with(s, LECTURE, counted(8, 0));
}

/// A chat past the cutoff: the line says how many messages the seat does not read.
pub fn chat_page_cut(s: &mut State) {
    home_over(s, HOME);
    open_with(s, LECTURE, counted(0, 12));
}

/// Build mode: the live session's page, the switch on Build, the heading "Sessions" over the
/// sessions. The lobby serves the chat home too.
pub fn mode_build(s: &mut State) {
    live(s);
    serve_home(s, HOME);
    s.lobby_queued.clear();
}

/// New chat before the first send: the line, the composer with the focus, New chat selected, and
/// no row for the draft.
pub fn chat_page_empty(s: &mut State) {
    home_over(s, HOME);
    let (now, _) = s.now();
    if let Some(made) = s.lobby.new_chat(&ChatHome::Home, true, now) {
        s.chat.draft_mut(made.key()).focused = true;
    }
    s.chat.shown = s.chat_key();
    s.lobby_queued.clear();
}

/// The Parseval check: a display formula and a code block in the reply.
pub const FOURIER_REPLY: &str = "The function is even, so each \\(b_n = 0\\). Parseval's identity \
ties the coefficients to the energy of the function:\n\n\\[ \\frac{1}{\\pi} \\int_{-\\pi}^{\\pi} \
f(x)^2 \\, dx = \\frac{a_0^2}{2} + \\sum_{n=1}^{\\infty} \\left( a_n^2 + b_n^2 \\right) \\]\n\n\
Both sides equal \\(2\\pi^4/5\\), so the coefficients pass. A short numeric check:\n\n```python\n\
import numpy as np\nx = np.linspace(-np.pi, np.pi, 200001)\nlhs = np.trapezoid(x**4, x) / np.pi\n\
n = np.arange(1, 100001)\nrhs = (2*np.pi**2/3)**2 / 2 + np.sum(16 / n**4)\n\
print(lhs, rhs)  # both near 38.9636\n```";

/// A reply with a display formula and a code block, on the Chat page.
pub fn chat_page_math(s: &mut State) {
    home_over(s, HOME);
    open_over(s, FOURIER);
}

fn files(json: &str) -> FileIndex {
    serde_json::from_str(json).unwrap_or_default()
}

/// The chat's own list lands, so its sent chips have their names.
fn land_store(s: &mut State, store: &FileStore) {
    for effect in s.lobby.follow_files(store) {
        if let LobbyEffect::Files(FilesEffect::List {
            store: Some(store),
            ticket,
        }) = effect
        {
            s.lobby.apply(LobbyEvent::Files(FilesEvent::Listed {
                store: Some(store),
                ticket,
                result: Ok(files(FILES)),
            }));
        }
    }
}

/// A file on the chat's composer: its bytes added, and the lobby's answer with `file`.
fn attached(s: &mut State, composer: &Composer, file: FileEntry) {
    let bytes = Payload(vec![0u8; file.bytes as usize].into());
    let effects = s
        .lobby
        .attach_bytes(composer, &file.name, bytes, None)
        .unwrap_or_default();
    for effect in effects {
        if let LobbyEffect::Files(FilesEffect::Upload {
            composer, local, ..
        }) = effect
        {
            s.lobby.apply(LobbyEvent::Files(FilesEvent::Uploaded {
                composer,
                local,
                result: Ok(file.clone()),
            }));
        }
    }
}

/// A chat with files: its sent question names two files of its own store, and two more are on
/// the composer, with the draft's words.
pub fn chat_page_files(s: &mut State) {
    let mut capabilities = HOME.to_vec();
    capabilities.push(FILES_CAPABILITY);
    home_over(s, &capabilities);
    open_over(s, UNITS);
    let key = home_key(UNITS);
    land_store(s, &FileStore::of(&key));
    let composer = Composer::Chat(key.clone());
    for (id, name, bytes, kind) in [
        ("f3", "units.csv", 12_288, "text"),
        ("f4", "scan.jpg", 412_004, "image"),
    ] {
        let file = FileEntry {
            id: id.into(),
            name: name.into(),
            bytes,
            kind_text: kind.into(),
            ..FileEntry::default()
        };
        attached(s, &composer, file);
    }
    *s.chat.draft_mut(&key) = rune::TextEdit::new("Add the two new rows from the scan.");
    s.lobby_queued.clear();
}

/// A lobby that lists `chat`, `chat_stream` and `chat_threads` and not `chat_home`: the Chat
/// segment works, the page says in two sentences why it has no chat, and no composer shows.
pub fn chat_page_unserved(s: &mut State) {
    let unserved = [
        CHAT_CAPABILITY,
        CHAT_STREAM_CAPABILITY,
        CHAT_THREADS_CAPABILITY,
    ];
    chat_mode(s, &unserved);
    s.lobby_queued.clear();
}

/// The search field filters the list by a title.
pub fn chat_sidebar_search(s: &mut State) {
    mode_chat(s);
    let mut field = rune::TextEdit::new("the");
    field.focused = true;
    s.modes.search = field;
}

/// The lobby answered an Archive of a chat: the notice "Chat archived" with Undo, and the
/// Archived row open on the five archived chats.
pub fn chat_sidebar_archived(s: &mut State) {
    mode_chat(s);
    let key = home_key("c4a1d0e9b8f70006");
    if let LobbyStep::Sent { id, .. } = s.lobby.thread_press(&key, MetaPress::Archive) {
        s.lobby.apply(LobbyEvent::ThreadMetaSet {
            id,
            key,
            result: Ok(ThreadMeta {
                title: "Name ideas for a study app".to_string(),
                title_source: "operator".to_string(),
                pinned: false,
                archived: true,
            }),
        });
    }
    s.chat.threads.home_archived_open = true;
    s.lobby_queued.clear();
}

#[cfg(test)]
#[path = "scenes_modes_tests.rs"]
mod tests;
