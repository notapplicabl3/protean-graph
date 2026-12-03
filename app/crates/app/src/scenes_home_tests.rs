//! Home's Workspace and Last session card driven through `rune::Runtime`: the chosen folder goes
//! out in the start, and the card shows the library's reading of a fixture memory and nothing for
//! Scratch.

use super::tests::{click, keys, runtime, settle};
use super::*;
use crate::state::memory_value;
use console::lobby::LobbyEffect;
use console::record::last_session::LastSession;
use rune::{FileDialogKind, Key, KeyEvent, Mods, Runtime};

fn has(rt: &Runtime<State>, key: &str) -> bool {
    keys(rt).iter().any(|k| k == key)
}

/// The texts drawn under the element keyed `key`, in order, without a list item's marker.
fn texts_under(rt: &Runtime<State>, key: &str) -> Vec<String> {
    let part = format!("/{key}/");
    rt.elements()
        .into_iter()
        .filter(|e| e.path.contains(&part))
        .filter_map(|e| e.text)
        .filter(|t| t != "•")
        .collect()
}

fn text_of(rt: &Runtime<State>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .and_then(|e| e.text)
}

/// The memory asks the lobby has queued, by project.
fn memory_asks(rt: &Runtime<State>) -> Vec<String> {
    rt.state
        .lobby_queued
        .iter()
        .filter_map(|e| match e {
            LobbyEffect::FetchMemory { project } => Some(project.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn home_sends_the_chosen_workspace_in_the_start() {
    let mut rt = runtime(home);
    assert_eq!(rt.state.workspace_label(), "Default workspace");
    click(&mut rt, "home-workspace-trigger");
    click(
        &mut rt,
        "home-workspace-content/listbox/home-workspace-scroll-area/scroll/rows/option1",
    );
    let (kind, _) = rt.file_dialog().expect("the directory dialog is open");
    assert_eq!(kind, FileDialogKind::Folder);
    let folder = PathBuf::from("/work/clone");
    rt.resolve_file_dialog(Some(folder.clone()))
        .expect("answer");
    settle(&mut rt);
    assert_eq!(rt.state.home.workspace, Some(folder));
    assert_eq!(rt.state.workspace_label(), "clone");
    click(&mut rt, "composer");
    for c in "Map the menu".chars() {
        rt.key(KeyEvent {
            key: Key::Text(c.to_string()),
            mods: Mods::default(),
        });
    }
    settle(&mut rt);
    click(&mut rt, "start");
    let sent: Vec<_> = rt
        .state
        .lobby_queued
        .iter()
        .filter_map(|e| match e {
            LobbyEffect::Start { request, .. } => Some(request.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(sent.len(), 1, "one start goes out");
    assert_eq!(sent[0].workspace.as_deref(), Some("/work/clone"));
    assert_eq!(sent[0].thought, "Map the menu");
    // Default workspace sends none again.
    rt.state
        .pick_workspace("Default workspace", &mut rune::Tx::default());
    assert_eq!(rt.state.home.workspace, None);
}

/// Home with a lobby that lists `memory`.
fn home_with_memory(s: &mut State) {
    home(s);
    let mut index = home_index();
    index.capabilities.push("memory".to_string());
    s.lobby = lobby_with(index);
}

#[test]
fn the_last_session_card_shows_the_librarys_text_and_nothing_for_scratch() {
    let mut rt = runtime(home_with_memory);
    assert!(!has(&rt, "last-session"), "Scratch shows no card");
    assert!(memory_asks(&rt).is_empty(), "Scratch asks for nothing");
    click(&mut rt, "project-row-protean-mac");
    assert_eq!(
        memory_asks(&rt),
        ["protean-mac"],
        "the project's memory is asked once"
    );
    click(&mut rt, "project-row-protean-mac");
    assert_eq!(
        memory_asks(&rt).len(),
        1,
        "the same project asks no second time"
    );
    let index = memory();
    let values: Vec<_> = index.sessions.iter().map(memory_value).collect();
    let reading = LastSession::new(&values, SCENE_NOW.0).expect("a reading");
    rt.update(move |s, _| {
        s.lobby.apply(LobbyEvent::Memory {
            project: "protean-mac".to_string(),
            result: Ok(index),
        });
    });
    settle(&mut rt);
    assert!(has(&rt, "last-session"), "the card shows");
    assert_eq!(
        text_of(&rt, "last-session-title").as_deref(),
        Some(LastSession::title("protean-mac").as_str())
    );
    let plain: Vec<String> = reading.blocks.iter().map(|b| b.plain.clone()).collect();
    assert_eq!(texts_under(&rt, "last-session-blocks"), plain);
    assert_eq!(
        text_of(&rt, "last-session-meta"),
        Some(reading.meta.clone())
    );
    // The head closes the body and keeps the head.
    click(&mut rt, "last-session-head");
    assert!(has(&rt, "last-session") && !has(&rt, "last-session-blocks"));
    click(&mut rt, "last-session-head");
    assert!(has(&rt, "last-session-blocks"), "open again");
    click(&mut rt, "project-row-scratch");
    assert!(!has(&rt, "last-session"), "Scratch shows no card");
}
