//! The live title, pin and archive mark: the
//! app against the dry brain and its lobby (`protean lobby --dry` serves `POST /session/meta` on
//! its root and lists `meta`). Start the fixture first: `scripts/dry-brain.sh think` writes the
//! root to `reports/dry-root.txt`. The test builds a `Runtime` over `State` on that root and
//! pumps the drivers in real time. Through the app's own presses it renames the current session,
//! pins it, archives it and unarchives it; after each press it reads the value back from
//! `/sessions` with a second client. Then it removes the title and the pin. No model is called.

use console::lobby::{META_CAPABILITY, MetaItem};
use console::{BrainRoot, LobbyClient, SessionSummary};
use protean_rune::{SIZE, State, views};
use rune::{Env, Runtime};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(60);
const STEP: Duration = Duration::from_millis(50);
const TITLE: &str = "Live meta check";

fn reports() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reports")
}

/// Pumps the drivers and draws a frame every 50 ms until `done`, for 60 s at most.
fn pump_until(rt: &mut Runtime<State>, done: impl Fn(&Runtime<State>) -> bool) -> Option<Duration> {
    let start = Instant::now();
    while start.elapsed() < LIMIT {
        rt.update_if(|s, tx| s.pump(tx));
        rt.frame(STEP.as_secs_f64());
        if done(rt) {
            return Some(start.elapsed());
        }
        std::thread::sleep(STEP);
    }
    None
}

/// The session `task` as the lobby's `/sessions` lists it now: a read of its own, not the app's.
fn read_back(root: &BrainRoot, task: &str) -> SessionSummary {
    let endpoint = root.lobby_endpoint().expect("the lobby's endpoint file");
    let index = LobbyClient::new(endpoint)
        .sessions()
        .expect("GET /sessions");
    index
        .sessions
        .into_iter()
        .find(|s| s.task == task)
        .unwrap_or_else(|| panic!("/sessions does not list {task}"))
}

/// The app's press of `item` on `task`, then the pump until no write of it waits.
fn press(rt: &mut Runtime<State>, task: &str, item: MetaItem) {
    let owned = task.to_string();
    rt.update(move |s, tx| s.meta_item(&owned, item, tx));
    let answered = pump_until(rt, |rt| !rt.state.lobby.is_meta_pending(task));
    assert!(answered.is_some(), "no answer to {} in 60 s", item.label());
}

/// Rename through the field: the text, then Return's commit.
fn rename(rt: &mut Runtime<State>, task: &str, text: &str) {
    press(rt, task, MetaItem::Rename);
    assert_eq!(rt.state.shell.rows.renaming.as_deref(), Some(task));
    let text = text.to_string();
    rt.update(move |s, tx| {
        s.shell.rows.rename = rune::TextEdit::new(text.clone());
        s.commit_rename(tx);
    });
    let answered = pump_until(rt, |rt| !rt.state.lobby.is_meta_pending(task));
    assert!(answered.is_some(), "no answer to the rename in 60 s");
}

#[test]
#[ignore = "needs the dry brain and its lobby: scripts/dry-brain.sh think"]
fn the_app_renames_pins_archives_and_unarchives_a_session_on_the_dry_lobby() {
    let root_file = reports().join("dry-root.txt");
    let root = std::fs::read_to_string(&root_file).unwrap_or_else(|e| {
        panic!(
            "{}: {e}; start scripts/dry-brain.sh think",
            root_file.display()
        )
    });
    let root = BrainRoot::at(root.trim());
    let mut state = State::new(root.clone());
    state.start(Arc::new(|| {}));
    let env = Env {
        system_dark: true,
        scale: 2.0,
    };
    let mut rt = Runtime::new(state, views::view, SIZE, env);
    rt.frame(0.0);

    let listed = pump_until(&mut rt, |rt| {
        rt.state.lobby.supports(META_CAPABILITY)
            && rt
                .state
                .lobby
                .index()
                .is_some_and(|i| !i.sessions.is_empty())
    });
    assert!(
        listed.is_some(),
        "no lobby that lists meta and a session in 60 s"
    );
    let task = {
        let index = rt.state.lobby.index().expect("an index");
        index
            .current
            .clone()
            .unwrap_or_else(|| index.sessions[0].task.clone())
    };
    let before = read_back(&root, &task);
    println!(
        "{task}: title {:?}, pinned {}, archived {}",
        before.title, before.pinned, before.archived
    );

    rename(&mut rt, &task, TITLE);
    assert_eq!(read_back(&root, &task).title.as_deref(), Some(TITLE));
    if !read_back(&root, &task).pinned {
        press(&mut rt, &task, MetaItem::Pin);
    }
    assert!(read_back(&root, &task).pinned, "pinned on /sessions");
    press(&mut rt, &task, MetaItem::Archive);
    let archived = read_back(&root, &task);
    assert!(archived.archived, "archived on /sessions");
    assert_eq!(
        archived.title.as_deref(),
        Some(TITLE),
        "a key left out keeps its value"
    );
    assert!(
        rt.state.lobby.archived_notice().is_some(),
        "the notice Session archived shows"
    );
    rt.update(|s, tx| s.undo_archive(tx));
    let undone = pump_until(&mut rt, |rt| !rt.state.lobby.is_meta_pending(&task));
    assert!(undone.is_some(), "no answer to Undo in 60 s");
    let back = read_back(&root, &task);
    assert!(!back.archived, "unarchived on /sessions");
    assert!(back.pinned && back.title.as_deref() == Some(TITLE));

    // The session as it was: no title of this test, and its pin as before.
    rename(&mut rt, &task, before.title.as_deref().unwrap_or_default());
    if !before.pinned {
        press(&mut rt, &task, MetaItem::Unpin);
    }
    let after = read_back(&root, &task);
    println!(
        "{task} after: title {:?}, pinned {}, archived {}",
        after.title, after.pinned, after.archived
    );
    assert_eq!(
        (after.title, after.pinned, after.archived),
        (before.title, before.pinned, before.archived)
    );
}
