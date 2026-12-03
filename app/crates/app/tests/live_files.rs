//! The live files: the app against the dry
//! brain and its lobby (`protean lobby --dry` serves the `/files` routes on its root). Start the
//! fixture first: `scripts/dry-brain.sh think` writes the root to `reports/dry-root.txt`. The test
//! builds a `Runtime` over `State` on that root and pumps the drivers in real time. It uploads a
//! small text file to the session, reads the list back, reads the bytes back and compares them,
//! sends a thought that names the file, sees the thought with its file in the flow, and removes
//! the file. No model is called.

use console::BrainRoot;
use console::attach::{Composer, FilePhase};
use console::lobby::file_document;
use console::models::FileEntry;
use console::record::panel::SidePanelTab;
use console::{DocumentState, Press};
use protean_rune::state::Dialog;
use protean_rune::{SIZE, State, views};
use rune::{Env, Runtime, TextEdit};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(60);
const STEP: Duration = Duration::from_millis(50);
const BYTES: &[u8] = b"The site visit is on Tuesday.\nBring the survey.\n";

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

fn has_key(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn task(rt: &Runtime<State>) -> String {
    rt.state.page_task().unwrap_or_default()
}

/// The thought composer's draft as words, for a failure.
fn draft(rt: &Runtime<State>) -> String {
    format!(
        "{:?}",
        rt.state
            .lobby
            .draft(&Composer::Thought(task(rt)))
            .map(|d| d.files().to_vec())
    )
}

/// The attached file of the thought composer, once the lobby keeps it.
fn attached(rt: &Runtime<State>) -> Option<FileEntry> {
    let draft = rt.state.lobby.draft(&Composer::Thought(task(rt)))?;
    draft.files().iter().find_map(|f| match &f.phase {
        FilePhase::Attached(file) => Some(file.clone()),
        _ => None,
    })
}

#[test]
#[ignore = "needs the dry brain and its lobby with the files routes: scripts/dry-brain.sh think"]
fn the_app_gives_the_dry_session_a_file_and_names_it_in_a_thought() {
    let root_file = reports().join("dry-root.txt");
    let root = std::fs::read_to_string(&root_file).unwrap_or_else(|e| {
        panic!(
            "{}: {e}; start scripts/dry-brain.sh think",
            root_file.display()
        )
    });
    let mut state = State::new(BrainRoot::at(root.trim()));
    state.start(Arc::new(|| {}));
    let env = Env {
        system_dark: true,
        scale: 2.0,
    };
    let mut rt = Runtime::new(state, views::view, SIZE, env);
    rt.frame(0.0);

    let ready = pump_until(&mut rt, |rt| {
        let composer = Composer::Thought(task(rt));
        rt.state.session.snapshot().is_some()
            && rt.state.attach_shown(&composer)
            && rt.state.attach_refusal(&composer).is_none()
            && !has_key(rt, "think-attach")
            && has_key(rt, "run-indicator")
    });
    assert!(
        ready.is_some(),
        "no live session whose lobby and console list files, with the limits, in 60 s"
    );

    // Upload: the file is read and sent on a driver thread.
    let scratch = std::env::temp_dir().join(format!("protean-live-files-{}", std::process::id()));
    std::fs::create_dir_all(&scratch).expect("a scratch folder");
    let path = scratch.join("visit notes.txt");
    std::fs::write(&path, BYTES).expect("a scratch file");
    let dropped = path.clone();
    rt.update(move |s, tx| {
        let composer = Composer::Thought(s.page_task().unwrap_or_default());
        s.attach_paths(&composer, std::slice::from_ref(&dropped), tx);
    });
    let uploaded = pump_until(&mut rt, |rt| attached(rt).is_some());
    assert!(
        uploaded.is_some(),
        "the file was not attached: {}",
        draft(&rt)
    );
    let file = attached(&rt).expect("the attached file");
    assert_eq!(
        (file.name.as_str(), file.bytes),
        ("visit notes.txt", BYTES.len() as u64)
    );

    // The list, read back.
    rt.update(|s, _| s.toggle_panel(SidePanelTab::Documents));
    let id = file.id.clone();
    let listed = pump_until(&mut rt, |rt| {
        rt.state
            .lobby
            .file_list(&console::chat_key::FileStore::session(&task(rt)))
            .is_some_and(|l| l.file(&id).is_some())
    });
    assert!(listed.is_some(), "the session's list does not name {id}");

    // The bytes, read back by the path of a document, equal the file's.
    let opened = file.clone();
    rt.update(move |s, _| s.open_added(&opened));
    let document = file_document(&file);
    let read = pump_until(&mut rt, |rt| {
        matches!(
            rt.state.document_state(&task(rt), &document),
            DocumentState::Ready(_)
        )
    });
    assert!(read.is_some(), "the bytes did not come back");
    let DocumentState::Ready(bytes) = rt.state.document_state(&task(&rt), &document) else {
        panic!("the bytes")
    };
    assert_eq!(&bytes[..], BYTES, "the bytes read back are the bytes sent");

    // A thought that names the file: the brain keeps the id on the thought, and the flow shows it.
    let before = rt.state.session.snapshot().map_or(0, |s| s.thoughts.len());
    rt.update(|s, tx| {
        s.think = TextEdit::new("Use the visit notes for the plan.");
        s.send_think(tx);
    });
    let sent =
        rt.state.session.pending().iter().any(
            |p| matches!(&p.press, Press::Think { files, .. } if files == &vec![file.id.clone()]),
        );
    assert!(sent, "the thought carries the file's id: {}", draft(&rt));
    let id = file.id.clone();
    let shown = pump_until(&mut rt, |rt| {
        let thoughts = rt.state.session.snapshot().map(|s| s.thoughts.clone());
        let named = thoughts.as_ref().and_then(|t| {
            t.iter()
                .enumerate()
                .skip(before)
                .find(|(_, t)| t.files.contains(&id))
                .map(|(i, _)| i + 1)
        });
        named.is_some_and(|n| has_key(rt, &format!("thought-{n}-files")))
    });
    assert!(
        shown.is_some(),
        "the thought with its file is not in the flow: {:?}",
        rt.state.session.snapshot().map(|s| s.thoughts.clone())
    );
    assert!(
        rt.state
            .lobby
            .draft(&Composer::Thought(task(&rt)))
            .is_some_and(|d| d.is_empty()),
        "the draft cleared when the brain took the thought"
    );

    // The removal: it confirms first, then the list no longer has the file.
    let asked = file.clone();
    rt.update(move |s, tx| s.ask_remove_file(&asked, tx));
    assert!(matches!(rt.state.dialog, Dialog::RemoveFile(_)));
    rt.update(|s, tx| s.confirm(tx));
    let id = file.id.clone();
    let removed = pump_until(&mut rt, |rt| {
        rt.state
            .lobby
            .file_list(&console::chat_key::FileStore::session(&task(rt)))
            .is_some_and(|l| l.file(&id).is_none())
    });
    println!(
        "ready {ready:?}, uploaded {uploaded:?}, listed {listed:?}, read {read:?}, in the flow \
         {shown:?}, removed {removed:?}"
    );
    assert!(
        removed.is_some(),
        "the file is still listed after its removal"
    );
    let _ = std::fs::remove_dir_all(&scratch);
}
