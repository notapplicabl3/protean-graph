//! The scenes of the operator's files, from fixtures (`crates/console/fixtures/files-*.json`, the
//! thinking session, the chat transcript) and the library's own presses with their answers
//! applied in place: no lobby, no brain, no file read, no dialog and no clipboard. As every
//! scene, each sets the phase and its drivers never start.

use super::{
    attach as attach_session, chat_log, fresh, home_index, index_with_live, lobby_with, read_chat,
    serve_chat, stream_lines, thinking,
};
use crate::route::Route;
use crate::state::State;
use console::attach::{Composer, Payload, ReadFailure};
use console::chat_key::FileStore;
use console::lobby::{CHAT_STREAM_CAPABILITY, FilesEffect, FilesEvent, LobbyEffect, LobbyEvent};
use console::models::files::FILES_CAPABILITY;
use console::models::{FileEntry, FileIndex};
use console::record::panel::SidePanelTab;
use std::time::Instant;

const LIMITS: &str = include_str!("../../console/fixtures/files-limits.json");
const LIST: &str = include_str!("../../console/fixtures/files-list.json");
const NEAR: &str = include_str!("../../console/fixtures/files-near-limit.json");

fn list(json: &str) -> FileIndex {
    serde_json::from_str(json).unwrap_or_default()
}

/// The lobby's index lists `files` too, and its limits land: the answer that the index asked.
fn serve_files(s: &mut State) {
    let mut index = s.lobby.index().cloned().unwrap_or_default();
    index.capabilities.push(FILES_CAPABILITY.to_string());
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
                result: Ok(list(LIMITS)),
            }));
        }
    }
}

/// Each read of a session's list in `effects` lands with `json`.
fn land_lists(s: &mut State, effects: Vec<LobbyEffect>, json: &str) {
    for effect in effects {
        if let LobbyEffect::Files(FilesEffect::List {
            store: Some(store),
            ticket,
        }) = effect
        {
            s.lobby.apply(LobbyEvent::Files(FilesEvent::Listed {
                store: Some(store),
                ticket,
                result: Ok(list(json)),
            }));
        }
    }
}

/// The session's list, read as the page asks for it (or as an open tab asked), lands with `json`.
fn read_files(s: &mut State, task: &str, json: &str) {
    let mut asked = std::mem::take(&mut s.lobby_queued);
    asked.extend(s.lobby.open_files(&FileStore::session(task)));
    land_lists(s, asked, json);
}

/// The uploads in `effects`, answered with the files of `kept`, by name. The read of the list
/// that each answer asks lands with the scene's list.
fn answer(s: &mut State, effects: Vec<LobbyEffect>, kept: &[FileEntry]) {
    for effect in effects {
        if let LobbyEffect::Files(FilesEffect::Upload {
            composer,
            local,
            name,
            ..
        }) = effect
            && let Some(file) = kept.iter().find(|f| f.name == name)
        {
            let asked = s.lobby.apply(LobbyEvent::Files(FilesEvent::Uploaded {
                composer,
                local,
                result: Ok(file.clone()),
            }));
            land_lists(s, asked, LIST);
        }
    }
}

/// A file attached to `composer`: its bytes added, and the lobby's answer with `file`.
fn attached(s: &mut State, composer: &Composer, file: &FileEntry) {
    let bytes = Payload(vec![0u8; file.bytes as usize].into());
    let snapshot = s.session.snapshot().cloned();
    let effects = s
        .lobby
        .attach_bytes(composer, &file.name, bytes, snapshot.as_ref())
        .unwrap_or_default();
    answer(s, effects, std::slice::from_ref(file));
}

/// A file from disk that is still read: its read never answers.
fn loading(s: &mut State, composer: &Composer, path: &str) {
    let snapshot = s.session.snapshot().cloned();
    let _ = s
        .lobby
        .attach_paths(composer, &[path.into()], snapshot.as_ref());
}

/// A file from disk that the read found larger than the limit.
fn too_large(s: &mut State, composer: &Composer, path: &str) {
    let snapshot = s.session.snapshot().cloned();
    let effects = s
        .lobby
        .attach_paths(composer, &[path.into()], snapshot.as_ref())
        .unwrap_or_default();
    for effect in effects {
        if let LobbyEffect::Files(FilesEffect::Read {
            composer, local, ..
        }) = effect
        {
            s.lobby.apply(LobbyEvent::Files(FilesEvent::Read {
                composer,
                local,
                result: Err(ReadFailure::Larger(41_943_040)),
            }));
        }
    }
}

/// The thinking session live with `files` in its capabilities and in the lobby's, and the
/// first thought naming two files of the list.
fn live_with_files(s: &mut State) -> String {
    fresh(s);
    let mut snapshot = thinking();
    snapshot.capabilities.push(FILES_CAPABILITY.to_string());
    if let Some(first) = snapshot.thoughts.first_mut() {
        first.files = vec!["f1".to_string(), "f3".to_string()];
    }
    let task = snapshot.task.clone();
    s.lobby = lobby_with(index_with_live(&snapshot));
    attach_session(s, snapshot, &stream_lines());
    s.route = Route::Live;
    serve_files(s);
    read_files(s, &task, LIST);
    task
}

fn file_of(json: &str, id: &str) -> FileEntry {
    list(json).file(id).cloned().unwrap_or_default()
}

/// Home's composer with an attached file, one still loading, and one refused with its reason.
pub fn attach_home(s: &mut State) {
    fresh(s);
    let index = home_index();
    s.lobby = lobby_with(index);
    s.route = Route::Home;
    serve_files(s);
    let staged = FileEntry {
        id: "s1".into(),
        ..file_of(LIST, "f1")
    };
    attached(s, &Composer::Home, &staged);
    loading(s, &Composer::Home, "/home/operator/Desktop/site survey.pdf");
    too_large(s, &Composer::Home, "/home/operator/Movies/walkthrough.mov");
    s.home.draft = rune::TextEdit::new("Read the brief and the survey, then plan the first visit.");
    s.lobby_queued.clear();
}

/// The session's composer with two chips, and a sent thought in the flow with its two chips.
pub fn attach_thought(s: &mut State) {
    let task = live_with_files(s);
    let composer = Composer::Thought(task);
    attached(s, &composer, &file_of(LIST, "f2"));
    attached(
        s,
        &composer,
        &FileEntry {
            id: "f5".into(),
            name: "survey notes 2026-10-17.md".into(),
            bytes: 18_204,
            kind_text: "text".into(),
            ..FileEntry::default()
        },
    );
    s.think = rune::TextEdit::new("Compare the screen with the brief.");
    s.session.draft = s.think.text.clone();
    s.lobby_queued.clear();
}

/// The chat's composer with a file of the kind `other` and its note, and a sent turn with a
/// chip. The lobby lists `chat_stream`: only then does a question take files.
pub fn attach_chat(s: &mut State) {
    let task = live_with_files(s);
    serve_chat(s);
    let mut index = s.lobby.index().cloned().unwrap_or_default();
    index.capabilities.push(CHAT_STREAM_CAPABILITY.to_string());
    s.lobby.apply(LobbyEvent::Index {
        index,
        now: Instant::now(),
    });
    s.toggle_panel(SidePanelTab::Chat);
    let mut log = chat_log();
    // The last question ("What is still open?") named the screen.
    if let Some(asked) = log.turns.iter_mut().rev().find(|t| t.is_operator()) {
        asked.files = vec!["f2".to_string()];
    }
    read_chat(s, log);
    let key = console::chat_key::ChatKey::main(&task);
    attached(s, &Composer::Chat(key.clone()), &file_of(LIST, "f4"));
    *s.chat.draft_mut(&key) = rune::TextEdit::new("Can you read the model file?");
    s.lobby_queued.clear();
}

/// A drag with files over the session's page: the composer's highlight and its words.
pub fn attach_drop(s: &mut State) {
    let task = live_with_files(s);
    s.drop_hover(&Composer::Thought(task), true);
    s.lobby_queued.clear();
}

/// The Documents tab with its two groups, and the capacity line near its limit.
pub fn documents_files(s: &mut State) {
    fresh(s);
    let mut snapshot = super::delivered();
    snapshot.capabilities.push(FILES_CAPABILITY.to_string());
    let task = snapshot.task.clone();
    s.lobby = lobby_with(index_with_live(&snapshot));
    attach_session(s, snapshot, &stream_lines());
    s.route = Route::Live;
    serve_files(s);
    s.toggle_panel(SidePanelTab::Documents);
    read_files(s, &task, NEAR);
    s.lobby_queued.clear();
}

#[cfg(test)]
#[path = "scenes_files_tests.rs"]
mod tests;
