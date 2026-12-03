//! The remembered state of the two modes through the settings folder's `modes` file: the mode and
//! each mode's open item survive a round trip, a draft keeps the chat of before, a missing file
//! is the default, and a write that fails says so once.

use super::*;
use crate::scenes::modes::{HOME, LECTURE, SORTING, home_index, mode_chat};
use console::chat_key::ChatHome;
use console::lobby::{LobbyEffect, LobbyEvent};
use console::models::{SessionIndex, SessionSummary};
use rune::{Env, Runtime};
use std::path::PathBuf;
use std::time::Instant;

const TASK: &str = "task-20261020T090000";

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("protean-rune-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn runtime(state: State) -> Runtime<State> {
    let env = Env {
        system_dark: true,
        scale: 2.0,
    };
    let mut rt = Runtime::new(state, crate::views::view, crate::SIZE, env);
    rt.frame(0.0);
    rt
}

/// The chat home's first list lands in a lobby that serves it: the chat that it opens.
fn first_home_list(s: &mut State) -> String {
    s.lobby.apply(LobbyEvent::Index {
        index: SessionIndex {
            current: None,
            sessions: Vec::<SessionSummary>::new(),
            capabilities: HOME.iter().map(|c| c.to_string()).collect(),
        },
        now: Instant::now(),
    });
    let effects = s.lobby.open_tab(&ChatHome::Home, 1_792_314_300.0);
    let ticket = effects.iter().find_map(|e| match e {
        LobbyEffect::FetchThreads { ticket, .. } => Some(*ticket),
        _ => None,
    });
    s.lobby.apply(LobbyEvent::ThreadsRead {
        home: ChatHome::Home,
        ticket: ticket.expect("one list read"),
        result: Ok(home_index()),
    });
    s.lobby.open_key(&ChatHome::Home).thread.to_string()
}

fn file_text(folder: &std::path::Path) -> String {
    std::fs::read_to_string(folder.join(settings::MODES_FILE)).expect("the modes file")
}

#[test]
fn the_mode_and_each_modes_item_survive_a_round_trip_through_the_settings_file() {
    let folder = scratch("modes-round-trip");
    // Chat mode with the lecture's chat open; Build's item is the record of one session.
    let mut state = State::unresolved();
    mode_chat(&mut state);
    state.shell.folder = Some(folder.clone());
    state.modes.build = Route::Record(TASK.to_string());
    let mut rt = runtime(state);
    rt.update(|s, tx| s.follow_modes(tx));
    assert_eq!(
        file_text(&folder),
        format!("mode chat\nbuild record {TASK}\nchat {LECTURE}\n")
    );
    // The next launch opens Chat, keeps Build's record, and asks for it.
    let mut next = State::unresolved().with_prefs(Some(folder.clone()));
    assert_eq!(next.mode(), AppMode::Chat);
    assert_eq!(next.route, Route::Chat);
    assert_eq!(next.modes.build, Route::Record(TASK.to_string()));
    // The chat home's first list opens the remembered chat, not the latest one.
    assert_eq!(first_home_list(&mut next), LECTURE);
    assert_ne!(
        LECTURE, SORTING,
        "the latest chat of the fixture is another one"
    );
    // Back in Build, the record shows, and the file says so; nothing else changed in it.
    let mut rt = runtime(next);
    rt.update(|s, tx| s.set_mode(AppMode::Build, tx));
    assert_eq!(rt.state.route, Route::Record(TASK.to_string()));
    assert_eq!(
        file_text(&folder),
        format!("mode build\nbuild record {TASK}\nchat {LECTURE}\n")
    );
    let again = State::unresolved().with_prefs(Some(folder.clone()));
    assert_eq!(again.mode(), AppMode::Build);
    assert_eq!(again.route, Route::Record(TASK.to_string()));
    assert!(
        again
            .lobby_queued
            .iter()
            .any(|e| matches!(e, LobbyEffect::FetchRecord { task } if task == TASK)),
        "the record is asked for when the lobby driver starts"
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn each_build_item_reads_back_as_its_route() {
    for route in [Route::Home, Route::Live, Route::Record(TASK.to_string())] {
        assert_eq!(build_route(&build_item(&route)), route);
    }
    assert_eq!(build_item(&Route::Settings), BuildItem::Live);
    assert_eq!(build_item(&Route::Chat), BuildItem::Live);
}

#[test]
fn a_draft_and_a_list_on_its_way_keep_the_chat_of_before() {
    let folder = scratch("modes-draft");
    std::fs::create_dir_all(&folder).expect("a scratch folder");
    std::fs::write(
        folder.join(settings::MODES_FILE),
        format!("mode chat\nbuild live\nchat {LECTURE}\n"),
    )
    .expect("a modes file");
    let mut state = State::unresolved().with_prefs(Some(folder.clone()));
    // Before the home's list lands, the chat of before stays.
    assert_eq!(
        state.remembered().chat.map(|t| t.to_string()),
        Some(LECTURE.to_string())
    );
    assert_eq!(first_home_list(&mut state), LECTURE);
    // A new chat is a draft with no row: the file keeps the chat that has one.
    let made = state.lobby.new_chat(&ChatHome::Home, true, 1_792_314_301.0);
    assert!(made.is_some_and(|m| m.key().thread.as_str() != LECTURE));
    assert_eq!(
        state.remembered().chat.map(|t| t.to_string()),
        Some(LECTURE.to_string())
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_launch_with_no_file_is_build_on_the_live_page_and_writes_nothing() {
    let folder = scratch("modes-none");
    std::fs::create_dir_all(&folder).expect("a scratch folder");
    let state = State::unresolved().with_prefs(Some(folder.clone()));
    assert_eq!(state.mode(), AppMode::Build);
    assert_eq!(state.route, Route::Live);
    let mut rt = runtime(state);
    rt.update(|s, tx| s.follow_modes(tx));
    assert!(
        !folder.join(settings::MODES_FILE).exists(),
        "nothing changed: nothing is written"
    );
    rt.update(|s, tx| s.set_mode(AppMode::Chat, tx));
    assert_eq!(file_text(&folder), "mode chat\nbuild live\n");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_write_that_fails_is_said_once() {
    let folder = scratch("modes-unwritable");
    std::fs::create_dir_all(&folder).expect("a scratch folder");
    let blocked = folder.join("a-file");
    std::fs::write(&blocked, b"not a folder").expect("a file");
    let mut state = State::unresolved();
    state.shell.folder = Some(blocked.join("settings"));
    let mut rt = runtime(state);
    rt.update(|s, tx| s.set_mode(AppMode::Chat, tx));
    rt.update(|s, tx| s.set_mode(AppMode::Build, tx));
    let toasts: Vec<&str> = rt
        .state
        .toasts
        .items()
        .iter()
        .map(|t| t.title.as_str())
        .collect();
    assert_eq!(toasts, ["The mode was not remembered"]);
    assert_eq!(
        rt.state.mode(),
        AppMode::Build,
        "the mode changes all the same"
    );
    let _ = std::fs::remove_dir_all(&folder);
}
