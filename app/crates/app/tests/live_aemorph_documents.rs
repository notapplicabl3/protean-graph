//! The live documents of an aemorph: the app in Chat mode against the dry brain and its lobby,
//! which lists `aemorph_documents` and keeps the documents of each aemorph in its folder
//! (`protean lobby --dry`: no model call). Start the fixture first: `scripts/dry-brain.sh think`
//! writes the root to `reports/dry-root.txt`. The test builds a `Runtime` over `State` on that
//! root, pumps the drivers and the window's timer in real time and selects Chat. Through the
//! app's own presses it makes an aemorph with the sheet and waits until the keeper is idle. Then
//! it adds one small text file as the file dialog's answer adds it (`State::attach_paths` with the
//! section's composer), and the page shows its row. Then it presses the row's Remove and the
//! confirmation's Remove: the row goes, and a read of its own (`GET /files?aemorph=`) lists no
//! document. No thought is sent and no chat is asked, so the fixture's script is not used up.

use console::attach::Composer;
use console::chat_key::{ChatHome, FileStore};
use console::lobby::{
    AEMORPH_DOCUMENTS_CAPABILITY, AEMORPH_KEEPER_CAPABILITY, AEMORPHS_CAPABILITY, CHAT_CAPABILITY,
    CHAT_HOME_CAPABILITY, CHAT_THREADS_CAPABILITY, HomePage,
};
use console::models::files::FILES_CAPABILITY;
use console::modes::AppMode;
use console::{BrainRoot, LobbyClient};
use protean_rune::state::Dialog;
use protean_rune::{Route, SIZE, State, views};
use rune::{Env, Runtime, TextEdit};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(60);
const STEP: Duration = Duration::from_millis(50);
const NAME: &str = "live-notes.md";
const TEXT: &str = "# Notes\n\nThe dry brain answers from a script.\n";

fn reports() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reports")
}

/// Pumps the drivers, runs the window's timer and draws a frame every 50 ms until `done`, for 60 s
/// at most.
fn pump_until(rt: &mut Runtime<State>, done: impl Fn(&Runtime<State>) -> bool) -> Option<Duration> {
    let start = Instant::now();
    while start.elapsed() < LIMIT {
        rt.update_if(|s, tx| s.pump(tx));
        rt.update_if(|s, tx| {
            let clock = tx.clock();
            s.tick(clock, tx)
        });
        rt.frame(STEP.as_secs_f64());
        if done(rt) {
            return Some(start.elapsed());
        }
        std::thread::sleep(STEP);
    }
    None
}

/// The aemorph whose page shows, once its keeper is idle.
fn idle_page(rt: &Runtime<State>) -> Option<String> {
    let HomePage::Aemorph(id) = rt.state.lobby.home_page() else {
        return None;
    };
    let page = rt.state.lobby.aemorph_page(&id)?;
    (!page.is_updating() && !rt.state.lobby.aemorph_updating(&id)).then_some(id)
}

/// A press on the element keyed `key`, as the pointer presses it, then the frames of a second so
/// that a dialog that opens stands still before the next press.
fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

/// The key of the row of the document named `name` on the page of `id`, once it shows.
fn row_of(rt: &Runtime<State>, id: &str, name: &str) -> Option<String> {
    let section = rt.state.lobby.documents_section(id)?;
    let file = section.rows.iter().find_map(|r| match r {
        console::lobby::DocumentRow::Kept { file, .. } if file.name == name => {
            Some(file.id.clone())
        }
        _ => None,
    })?;
    let key = format!("aemorph-document-{file}");
    rt.find(&key).is_some().then_some(key)
}

#[test]
#[ignore = "needs the dry brain and its lobby with the documents: scripts/dry-brain.sh think"]
fn live_aemorph_documents() {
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

    let served = pump_until(&mut rt, |rt| {
        [
            CHAT_CAPABILITY,
            CHAT_THREADS_CAPABILITY,
            CHAT_HOME_CAPABILITY,
            AEMORPHS_CAPABILITY,
            AEMORPH_KEEPER_CAPABILITY,
            FILES_CAPABILITY,
            AEMORPH_DOCUMENTS_CAPABILITY,
        ]
        .iter()
        .all(|c| rt.state.lobby.supports(c))
            && rt.state.lobby.file_limits().is_some()
    });
    assert!(
        served.is_some(),
        "no lobby that lists aemorphs, the keeper, files and aemorph_documents in 60 s"
    );
    rt.update(|s, tx| s.set_mode(AppMode::Chat, tx));
    assert_eq!(rt.state.route, Route::Chat);
    let loaded = pump_until(&mut rt, |rt| {
        !matches!(
            rt.state.lobby.home_page(),
            HomePage::Loading | HomePage::NoLobby
        ) && !rt.state.lobby.aemorphs_loading()
    });
    assert!(loaded.is_some(), "Chat mode did not load in 60 s");

    // New aemorph through its sheet, and its page once its keeper is idle and its documents read.
    rt.update(|s, tx| s.open_new_aemorph(tx));
    rt.update(|s, tx| {
        s.aemorphs.page.name = TextEdit::new("Live documents");
        s.aemorphs.page.about = TextEdit::new("Answer short questions about my notes.");
        s.submit_start_aemorph(tx);
    });
    let made = pump_until(&mut rt, |rt| {
        idle_page(rt).is_some_and(|id| {
            !rt.state
                .lobby
                .threads_loading(&ChatHome::Aemorph(id.clone()))
                && rt
                    .state
                    .lobby
                    .documents_section(&id)
                    .is_some_and(|s| s.count == Some(0))
                && rt.find("aemorph-documents-add").is_some()
        })
    });
    let id = idle_page(&rt).unwrap_or_else(|| {
        panic!(
            "no idle page of a new aemorph with its documents in 60 s: {:?}",
            rt.state.lobby.home_page()
        )
    });
    println!("aemorph {id} idle, its documents read, after {made:?}");
    assert!(
        rt.find("aemorph-documents-empty").is_some(),
        "the empty line"
    );

    // One small text file, as the file dialog's answer gives it to the section.
    let dir = std::env::temp_dir().join(format!("live-aemorph-documents-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a scratch folder");
    let path = dir.join(NAME);
    std::fs::write(&path, TEXT).expect("the file");
    let composer = Composer::AemorphDocuments(id.clone());
    let added = path.clone();
    rt.update(move |s, tx| s.attach_paths(&composer, std::slice::from_ref(&added), tx));
    let shown = pump_until(&mut rt, |rt| row_of(rt, &id, NAME).is_some());
    let row = row_of(&rt, &id, NAME).unwrap_or_else(|| {
        panic!(
            "no row of {NAME} in 60 s: {:?}",
            rt.state.lobby.documents_section(&id)
        )
    });
    println!("{row} shows after {shown:?}");
    let client = LobbyClient::new(root.lobby_endpoint().expect("the lobby's endpoint file"));
    let store = FileStore::AemorphDocuments(id.clone());
    let kept = client.files(Some(&store)).expect("GET /files?aemorph=");
    println!("the lobby lists {:?}", kept.files);
    assert_eq!(kept.files.len(), 1, "the lobby keeps one document");
    assert_eq!(kept.files[0].name, NAME);
    assert_eq!(kept.files[0].bytes, TEXT.len() as u64);
    assert_eq!(kept.files[0].kind_text, "text");

    // Remove through the confirmation: the row's press, then the dialog's Remove.
    let file = kept.files[0].id.clone();
    press(&mut rt, &format!("aemorph-document-remove-{file}"));
    assert!(
        matches!(rt.state.dialog, Dialog::RemoveDocument(_)),
        "the confirmation opened"
    );
    assert_eq!(
        client.files(Some(&store)).map(|l| l.files.len()).ok(),
        Some(1),
        "no removal before the yes"
    );
    press(&mut rt, "dialog-confirm");
    let gone = pump_until(&mut rt, |rt| {
        rt.find(&row).is_none() && !rt.state.lobby.is_removing(&store, &file)
    });
    assert!(gone.is_some(), "the row did not go in 60 s");
    println!("the row went after {gone:?}");
    let after = client.files(Some(&store)).expect("GET /files?aemorph=");
    println!("the lobby lists {:?}", after.files);
    assert!(after.files.is_empty(), "GET /files?aemorph= is empty");
    rt.frame(STEP.as_secs_f64());
    assert!(
        rt.find("aemorph-documents-empty").is_some(),
        "the empty line again"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
