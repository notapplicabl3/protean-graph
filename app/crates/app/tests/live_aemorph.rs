//! The live aemorph: the app in Chat mode against the dry brain and its lobby, which lists
//! `aemorphs` and answers each chat from its scripted seat (`protean lobby --dry`: no model
//! call). Start the fixture first:
//! `scripts/dry-brain.sh think` writes the root to `reports/dry-root.txt`. The test makes one
//! aemorph through the wire call (`POST /aemorphs`), then builds a `Runtime` over `State` on that
//! root, pumps the drivers in real time and selects Chat. Through the app's own presses it starts
//! a new chat in the aemorph and sends one question in it. Then it reads the lobby back with a
//! second client: the aemorph lists the chat with two turns, and the chat home's list does not
//! hold it; and the app's sidebar lists the aemorph with that chat under it. No thought is sent,
//! so the fixture's script is not used up.

use console::chat_key::{ChatHome, ChatKey};
use console::lobby::{
    AEMORPHS_CAPABILITY, CHAT_CAPABILITY, CHAT_HOME_CAPABILITY, CHAT_STREAM_CAPABILITY,
    CHAT_THREADS_CAPABILITY, ChatPhase, HomePage,
};
use console::modes::AppMode;
use console::{BrainRoot, LobbyClient};
use protean_rune::{Route, SIZE, State, views};
use rune::{Env, Runtime};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(60);
const STEP: Duration = Duration::from_millis(50);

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

/// The ids of the threads of `home`, as the lobby lists them now: a read of its own.
fn listed(root: &BrainRoot, home: &ChatHome) -> Vec<String> {
    let index = client(root).fetch_threads(home).expect("GET /chat/threads");
    index.threads.into_iter().map(|t| t.id).collect()
}

#[test]
#[ignore = "needs the dry brain and its lobby with aemorphs: scripts/dry-brain.sh think"]
fn live_aemorph() {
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
            AEMORPHS_CAPABILITY,
        ]
        .iter()
        .all(|c| rt.state.lobby.supports(c))
    });
    assert!(
        served.is_some(),
        "no lobby that lists chat, chat_stream, chat_threads, chat_home and aemorphs in 60 s"
    );

    // One aemorph through the wire call: New aemorph is leg C3's sheet.
    let made = client(&root)
        .create_aemorph("Live check", "Answer short questions about the dry brain.")
        .expect("POST /aemorphs");
    let id = made.id.clone();
    println!("aemorph {id}: {}", made.name);
    let home = ChatHome::Aemorph(id.clone());

    // ⌘2, as the window's key handler takes it: the list of aemorphs and its chats are read.
    rt.update(|s, tx| s.set_mode(AppMode::Chat, tx));
    assert_eq!(rt.state.route, Route::Chat);
    let loaded = pump_until(&mut rt, |rt| {
        !matches!(rt.state.lobby.home_page(), HomePage::Loading)
            && rt.state.lobby.aemorph_summary(&id).is_some()
            && !rt.state.lobby.threads_loading(&home)
    });
    assert!(
        loaded.is_some(),
        "the aemorph and its chats did not load in 60 s"
    );

    // A new chat in the aemorph, as the press on its row starts it, and one question in it.
    rt.update(|s, tx| s.new_aemorph_chat(&id, tx));
    rt.frame(STEP.as_secs_f64());
    let chat: ChatKey = match rt.state.lobby.home_page() {
        HomePage::Draft(key) if key.home == home => key,
        other => panic!("New chat in the aemorph opened no draft of it: {other:?}"),
    };
    rt.state.chat.draft_mut(&chat).text = "What can you do?".to_string();
    let sent = chat.clone();
    rt.update(move |s, tx| s.send_chat(&sent, tx));
    let answered = pump_until(&mut rt, |rt| {
        rt.state.lobby.chat_state(&chat).is_some_and(|c| {
            *c.phase() == ChatPhase::Idle && c.log().is_some_and(|l| l.turns.len() >= 2)
        }) && rt.state.lobby.thread_summary(&chat).is_some()
    });
    assert!(
        answered.is_some(),
        "no answer in {} and no row in 60 s",
        chat.thread
    );

    // The lobby: the chat is the aemorph's, with two turns, and not the chat home's.
    let turns = client(&root)
        .fetch_chat(&chat)
        .expect("GET /chat")
        .turns
        .len();
    let chats = listed(&root, &home);
    println!(
        "chats of the aemorph: {chats:?}; chat {}: {turns} turns",
        chat.thread
    );
    assert_eq!(turns, 2);
    assert_eq!(chats, [chat.thread.to_string()]);
    assert!(
        !listed(&root, &ChatHome::Home).contains(&chat.thread.to_string()),
        "the chat home's list does not hold the chat of the aemorph"
    );

    // The sidebar: the aemorph with that chat under it, and no row of it among the loose chats.
    let group = rt.state.lobby.aemorph_group("");
    let row = group
        .rows
        .iter()
        .find(|r| r.id == id)
        .expect("the sidebar lists the aemorph");
    assert_eq!(row.name, "Live check");
    assert!(
        row.chats.iter().any(|c| c.key == chat),
        "the chat is under its aemorph"
    );
    assert!(rt.state.aemorphs.open.is_open(&id), "the aemorph is open");
    let loose = rt.state.lobby.thread_list(&ChatHome::Home);
    assert!(
        loose.shown().chain(&loose.archived).all(|r| r.key != chat),
        "the chat is not among the loose chats"
    );
}
