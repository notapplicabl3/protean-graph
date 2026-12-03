//! The live chat threads: the app against
//! the dry brain and its lobby, which lists `chat_threads` and answers each chat from its
//! scripted seat (`protean lobby --dry`: no model call). Start the fixture first:
//! `scripts/dry-brain.sh think` writes the root to `reports/dry-root.txt`. The test builds a
//! `Runtime` over `State` on that root, pumps the drivers in real time and opens the Chat tab.
//! Through the app's own presses it starts a new chat and sends its first question, starts a
//! second chat and asks there, reads the list, renames the first chat and archives the second.
//! After each step it reads the lobby back with a second client: the list, each transcript, each
//! title and mark. No thought is sent, so the fixture's script is not used up.

use console::chat_key::{ChatHome, ChatKey};
use console::lobby::{
    CHAT_CAPABILITY, CHAT_STREAM_CAPABILITY, CHAT_THREADS_CAPABILITY, ChatPhase, ChatRefusal,
    MetaItem, NewChat,
};
use console::models::chat::ThreadSummary;
use console::record::panel::SidePanelTab;
use console::{BrainRoot, LobbyClient};
use protean_rune::{SIZE, State, views};
use rune::{Env, Runtime};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(60);
const STEP: Duration = Duration::from_millis(50);
const TITLE: &str = "Live threads check";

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

/// The lobby's list of the session's threads now: a read of its own, not the app's.
fn listed(root: &BrainRoot, task: &str) -> Vec<ThreadSummary> {
    let endpoint = root.lobby_endpoint().expect("the lobby's endpoint file");
    LobbyClient::new(endpoint)
        .fetch_threads(&ChatHome::Session(task.to_string()))
        .expect("GET /chat/threads")
        .threads
}

fn listed_one(root: &BrainRoot, key: &ChatKey) -> ThreadSummary {
    let task = key.task().expect("a session thread");
    listed(root, task)
        .into_iter()
        .find(|t| t.id == key.thread.as_str())
        .unwrap_or_else(|| panic!("/chat/threads does not list {}", key.thread))
}

/// The texts of one thread's transcript, as the lobby serves it.
fn transcript(root: &BrainRoot, key: &ChatKey) -> Vec<String> {
    let endpoint = root.lobby_endpoint().expect("the lobby's endpoint file");
    LobbyClient::new(endpoint)
        .fetch_chat(key)
        .expect("GET /chat")
        .turns
        .into_iter()
        .filter_map(|t| t.text)
        .collect()
}

/// New chat through the app: a draft with a new id, and no call.
fn new_chat(rt: &mut Runtime<State>) -> ChatKey {
    rt.update(|s, tx| s.new_chat(tx));
    rt.frame(STEP.as_secs_f64());
    let key = rt.state.chat_key().expect("the tab");
    assert!(!key.thread.is_main(), "a new id");
    assert!(rt.state.lobby.is_draft(&key), "a draft, with no row");
    key
}

/// One question in `key` through the composer, then the pump until its answer is read back.
fn ask(rt: &mut Runtime<State>, key: &ChatKey, text: &str) {
    rt.state.chat.draft_mut(key).text = text.to_string();
    let owned = key.clone();
    rt.update(move |s, tx| s.send_chat(&owned, tx));
    let answered = pump_until(rt, |rt| {
        rt.state.lobby.chat_state(key).is_some_and(|c| {
            *c.phase() == ChatPhase::Idle && c.log().is_some_and(|l| l.turns.len() >= 2)
        }) && rt.state.lobby.thread_summary(key).is_some()
    });
    assert!(
        answered.is_some(),
        "no answer in {} and no row in 60 s",
        key.thread
    );
}

/// One item of the thread's menu through the app, then the pump until its write is answered.
fn item(rt: &mut Runtime<State>, key: &ChatKey, item: MetaItem) {
    let owned = key.clone();
    rt.update(move |s, tx| s.thread_item(&owned, item, tx));
    let answered = pump_until(rt, |rt| !rt.state.lobby.is_thread_pending(key));
    assert!(answered.is_some(), "no answer to {} in 60 s", item.label());
}

#[test]
#[ignore = "needs the dry brain and its lobby with chat_threads: scripts/dry-brain.sh think"]
fn the_app_makes_two_threads_lists_them_renames_one_and_archives_one_on_the_dry_lobby() {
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

    let attached = pump_until(&mut rt, |rt| {
        rt.state.session.snapshot().is_some()
            && [
                CHAT_CAPABILITY,
                CHAT_STREAM_CAPABILITY,
                CHAT_THREADS_CAPABILITY,
            ]
            .iter()
            .all(|c| rt.state.lobby.supports(c))
            && has_key(rt, "tool-chat")
    });
    assert!(
        attached.is_some(),
        "no live session with a lobby that lists chat, chat_stream and chat_threads in 60 s"
    );
    // The toolbar's Chat press, as its handler makes it.
    rt.update(|s, _| s.toggle_panel(SidePanelTab::Chat));
    let shown = pump_until(&mut rt, |rt| rt.state.chat_task().is_some());
    assert!(shown.is_some(), "the Chat tab did not show in 60 s");
    let task = rt.state.chat_task().expect("the Chat tab shows");
    let home = ChatHome::Session(task.clone());
    let loaded = pump_until(&mut rt, |rt| !rt.state.lobby.threads_loading(&home));
    assert!(loaded.is_some(), "the list of threads did not load in 60 s");
    assert!(has_key(&rt, "chat-thread-title") && has_key(&rt, "chat-new"));
    let before = listed(&root, &task).len();
    println!("{task}: {before} threads before");

    // A session with no chat opens `main`, empty: New chat only moves the focus there. Its first
    // question is the session's first chat, as before threads.
    let main = rt.state.chat_key().expect("the tab");
    if before == 0 {
        assert!(main.thread.is_main() && rt.state.lobby.is_draft(&main));
        rt.update(|s, tx| s.new_chat(tx));
        assert_eq!(
            rt.state.chat_key(),
            Some(main.clone()),
            "an empty draft stays"
        );
    }
    ask(&mut rt, &main, "What does main know?");

    // A first send in a new thread: no call before it, and the send carries the new id.
    let first = new_chat(&mut rt);
    assert!(
        listed(&root, &task)
            .iter()
            .all(|t| t.id != first.thread.as_str()),
        "the draft wrote nothing"
    );
    ask(&mut rt, &first, "What does the first thread know?");
    let row = listed_one(&root, &first);
    println!(
        "first: {} ({} turns, {})",
        row.title, row.turns, row.title_source
    );
    assert_eq!(row.turns, 2);

    // A second thread: its own transcript, apart from the first.
    let second = new_chat(&mut rt);
    assert_ne!(second, first);
    ask(&mut rt, &second, "And what does the second thread know?");
    let (one, two) = (transcript(&root, &first), transcript(&root, &second));
    println!("first transcript: {one:?}\nsecond transcript: {two:?}");
    assert!(one.iter().any(|t| t == "What does the first thread know?"));
    assert!(
        !one.iter()
            .any(|t| t == "And what does the second thread know?")
    );
    assert!(
        two.iter()
            .any(|t| t == "And what does the second thread know?")
    );
    assert!(!two.iter().any(|t| t == "What does the first thread know?"));

    // The list: both threads, the second open, as the lobby lists them.
    let list = rt.state.lobby.thread_list(&home);
    let shown: Vec<&ChatKey> = list.shown().map(|r| &r.key).collect();
    assert!(
        shown.contains(&&first) && shown.contains(&&second),
        "{shown:?}"
    );
    assert!(list.shown().any(|r| r.key == second && r.open));
    assert_eq!(listed(&root, &task).len(), before.max(1) + 2);

    // A rename of the first thread, through the field.
    item(&mut rt, &first, MetaItem::Rename);
    assert_eq!(rt.state.chat.threads.renaming.as_ref(), Some(&first));
    rt.update(|s, tx| {
        s.chat.threads.rename = rune::TextEdit::new(TITLE);
        s.commit_thread_rename(tx);
    });
    let renamed = pump_until(&mut rt, |rt| !rt.state.lobby.is_thread_pending(&first));
    assert!(renamed.is_some(), "no answer to the rename in 60 s");
    let row = listed_one(&root, &first);
    assert_eq!(
        (row.title.as_str(), row.title_source.as_str()),
        (TITLE, "operator")
    );

    // An archive of the second thread: the notice, the closed composer, the next thread open.
    item(&mut rt, &second, MetaItem::Archive);
    assert!(
        listed_one(&root, &second).archived,
        "archived on /chat/threads"
    );
    assert_eq!(rt.state.lobby.archived_thread(), Some(&second));
    assert_eq!(
        rt.state.lobby.composer_refusal(&second),
        Some(ChatRefusal::Archived)
    );
    assert_ne!(
        rt.state.chat_key(),
        Some(second.clone()),
        "the next thread opens"
    );
    // New chat after the archive is a draft again, with nothing sent.
    if let Some(NewChat::Opened(draft)) = rt.state.lobby.new_chat(&home, true, 0.0) {
        assert!(rt.state.lobby.is_draft(&draft));
    }
    println!(
        "after: {:?}",
        listed(&root, &task)
            .iter()
            .map(|t| (t.id.clone(), t.title.clone(), t.archived))
            .collect::<Vec<_>>()
    );
}
