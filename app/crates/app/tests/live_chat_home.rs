//! The live chat home: the app in Chat mode against the dry brain and its lobby, which lists
//! `chat_home` and answers each chat from its scripted seat (`protean lobby --dry`: no model
//! call). Start the fixture first:
//! `scripts/dry-brain.sh think` writes the root to `reports/dry-root.txt`. The test builds a
//! `Runtime` over `State` on that root, pumps the drivers in real time and selects Chat. Through
//! the app's own presses it sends a first question in a new chat (the scripted title arrives),
//! reads the list with no task, starts a second chat, uploads a file to it and asks with it,
//! renames the first chat and archives the second. After each step it reads the lobby back with a
//! second client. No thought is sent, so the fixture's script is not used up.

use console::attach::{Composer, FilePhase};
use console::chat_key::{ChatHome, ChatKey, FileStore};
use console::lobby::{
    CHAT_CAPABILITY, CHAT_HOME_CAPABILITY, CHAT_STREAM_CAPABILITY, CHAT_THREADS_CAPABILITY,
    ChatPhase, ChatRefusal, HomePage, MetaItem,
};
use console::models::FileEntry;
use console::models::chat::ThreadSummary;
use console::models::files::FILES_CAPABILITY;
use console::modes::AppMode;
use console::{BrainRoot, LobbyClient};
use protean_rune::{Route, SIZE, State, views};
use rune::{Env, Runtime};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(60);
const STEP: Duration = Duration::from_millis(50);
const TITLE: &str = "Live chat home check";
/// The dry seat's title of a thread's first reply (console-api § Chat, `protean lobby --dry`).
const SCRIPTED_TITLE: &str = "The scripted chat seat";
const BYTES: &[u8] = b"Three rows: 12 in, 3 ft, 5 lb.\n";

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

fn client(root: &BrainRoot) -> LobbyClient {
    LobbyClient::new(root.lobby_endpoint().expect("the lobby's endpoint file"))
}

/// The lobby's list of the chat home now (`GET /chat/threads` with no task): a read of its own.
fn listed(root: &BrainRoot) -> Vec<ThreadSummary> {
    client(root)
        .fetch_threads(&ChatHome::Home)
        .expect("GET /chat/threads")
        .threads
}

fn listed_one(root: &BrainRoot, key: &ChatKey) -> ThreadSummary {
    listed(root)
        .into_iter()
        .find(|t| t.id == key.thread.as_str())
        .unwrap_or_else(|| panic!("/chat/threads does not list {}", key.thread))
}

/// The texts of one chat's transcript, as the lobby serves it.
fn transcript(root: &BrainRoot, key: &ChatKey) -> Vec<String> {
    client(root)
        .fetch_chat(key)
        .expect("GET /chat")
        .turns
        .into_iter()
        .filter_map(|t| t.text)
        .collect()
}

/// New chat through the sidebar's press: a draft with a new id, and no call.
fn new_chat(rt: &mut Runtime<State>) -> ChatKey {
    rt.update(|s, tx| s.new_home_chat(tx));
    rt.frame(STEP.as_secs_f64());
    let HomePage::Draft(key) = rt.state.lobby.home_page() else {
        panic!("New chat opened no draft: {:?}", rt.state.lobby.home_page());
    };
    assert_eq!(key.home, ChatHome::Home);
    assert!(
        rt.state.chat.draft(&key).focused,
        "the composer has the focus"
    );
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

/// One item of the chat's menu through the app, then the pump until its write is answered.
fn item(rt: &mut Runtime<State>, key: &ChatKey, item: MetaItem) {
    let owned = key.clone();
    rt.update(move |s, tx| s.thread_item(&owned, item, tx));
    let answered = pump_until(rt, |rt| !rt.state.lobby.is_thread_pending(key));
    assert!(answered.is_some(), "no answer to {} in 60 s", item.label());
}

/// The attached file of the chat's composer, once the lobby keeps it.
fn attached(rt: &Runtime<State>, key: &ChatKey) -> Option<FileEntry> {
    let draft = rt.state.lobby.draft(&Composer::Chat(key.clone()))?;
    draft.files().iter().find_map(|f| match &f.phase {
        FilePhase::Attached(file) => Some(file.clone()),
        _ => None,
    })
}

#[test]
#[ignore = "needs the dry brain and its lobby with chat_home: scripts/dry-brain.sh think"]
fn the_app_makes_two_chats_in_chat_mode_uploads_renames_and_archives_on_the_dry_lobby() {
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
            CHAT_STREAM_CAPABILITY,
            CHAT_THREADS_CAPABILITY,
            CHAT_HOME_CAPABILITY,
            FILES_CAPABILITY,
        ]
        .iter()
        .all(|c| rt.state.lobby.supports(c))
            && rt.state.lobby.file_limits().is_some()
    });
    assert!(
        served.is_some(),
        "no lobby that lists chat, chat_stream, chat_threads, chat_home and files in 60 s"
    );
    let session = rt.state.lobby.index().and_then(|i| i.current.clone());

    // ⌘2, as the window's key handler takes it.
    rt.update(|s, tx| s.set_mode(AppMode::Chat, tx));
    assert_eq!(
        (rt.state.mode(), &rt.state.route),
        (AppMode::Chat, &Route::Chat)
    );
    let loaded = pump_until(&mut rt, |rt| {
        !matches!(rt.state.lobby.home_page(), HomePage::Loading)
    });
    assert!(
        loaded.is_some(),
        "the chat home's list did not load in 60 s"
    );
    let before = listed(&root).len();
    println!("the chat home: {before} chats before");

    // A first send in a new chat: no call before it, the send carries the new id and no task,
    // and the scripted title arrives.
    let first = if before == 0 {
        // A first run with no chat opens the draft.
        match rt.state.lobby.home_page() {
            HomePage::Draft(key) => key,
            other => panic!("a first run opens a draft: {other:?}"),
        }
    } else {
        new_chat(&mut rt)
    };
    assert!(
        listed(&root).iter().all(|t| t.id != first.thread.as_str()),
        "the draft wrote nothing"
    );
    ask(&mut rt, &first, "What can you do?");
    let row = listed_one(&root, &first);
    println!(
        "first: {} ({} turns, {})",
        row.title, row.turns, row.title_source
    );
    assert_eq!(
        (row.title.as_str(), row.title_source.as_str(), row.turns),
        (SCRIPTED_TITLE, "seat", 2)
    );
    assert_eq!(rt.state.lobby.thread_title(&first), SCRIPTED_TITLE);
    assert_eq!(rt.state.route.title(&rt.state), SCRIPTED_TITLE);

    // The list with no task holds the chat; the session's list does not.
    assert_eq!(listed(&root).len(), before + 1);
    if let Some(task) = &session {
        let theirs = client(&root)
            .fetch_threads(&ChatHome::Session(task.clone()))
            .expect("the session's threads");
        assert!(
            theirs.threads.iter().all(|t| t.id != first.thread.as_str()),
            "a chat of the chat home is in no session"
        );
    }

    // A second chat: its own transcript, apart from the first.
    let second = new_chat(&mut rt);
    assert_ne!(second, first);
    ask(&mut rt, &second, "And what is a chat home?");
    let (one, two) = (transcript(&root, &first), transcript(&root, &second));
    println!("first transcript: {one:?}\nsecond transcript: {two:?}");
    assert!(one.iter().any(|t| t == "What can you do?"));
    assert!(!one.iter().any(|t| t == "And what is a chat home?"));
    assert!(two.iter().any(|t| t == "And what is a chat home?"));
    assert!(!two.iter().any(|t| t == "What can you do?"));
    assert_eq!(listed(&root).len(), before + 2);

    // An upload to the second chat: its own store, then a question that names the file.
    let scratch = std::env::temp_dir().join(format!("protean-live-home-{}", std::process::id()));
    std::fs::create_dir_all(&scratch).expect("a scratch folder");
    let path = scratch.join("units.txt");
    std::fs::write(&path, BYTES).expect("a scratch file");
    let (dropped, composer) = (path.clone(), Composer::Chat(second.clone()));
    rt.update(move |s, tx| s.attach_paths(&composer, std::slice::from_ref(&dropped), tx));
    let uploaded = pump_until(&mut rt, |rt| attached(rt, &second).is_some());
    assert!(uploaded.is_some(), "the file was not attached in 60 s");
    let file = attached(&rt, &second).expect("the attached file");
    let store = FileStore::of(&second);
    let theirs = client(&root)
        .files(Some(&store))
        .expect("GET /files?thread=");
    assert!(theirs.file(&file.id).is_some(), "the chat's store has it");
    let others = client(&root)
        .files(Some(&FileStore::of(&first)))
        .expect("the first chat's files");
    assert!(others.files.is_empty(), "a file of one chat is in no other");
    ask(&mut rt, &second, "Read the units file.");
    let named = client(&root)
        .fetch_chat(&second)
        .expect("GET /chat")
        .turns
        .iter()
        .any(|t| t.files.contains(&file.id));
    assert!(named, "the question names {}", file.id);
    let _ = std::fs::remove_dir_all(&scratch);

    // A rename of the first chat, through the field of its row.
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

    // An archive of the second chat: the notice, the closed composer, the next chat open.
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
        "the next chat opens"
    );
    println!(
        "after: {:?}",
        listed(&root)
            .iter()
            .map(|t| (t.id.clone(), t.title.clone(), t.archived))
            .collect::<Vec<_>>()
    );
}
