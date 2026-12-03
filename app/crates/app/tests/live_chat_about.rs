//! The live question chats: the app in Chat mode against the dry brain and its lobby, which lists
//! `chat_about` and answers each chat from its scripted seat (`protean lobby --dry`: no model
//! call). Start the fixture first:
//! `scripts/dry-brain.sh think` writes the root to `reports/dry-root.txt`. The test builds a
//! `Runtime` over `State` on that root, pumps the drivers in real time and selects Chat. Through
//! the app's own presses it sends one question in a new chat of the chat home, opens the side
//! panel of its question chats, and sends one question in a new question chat. Then it reads the
//! lobby back with a second client: the chat still has two turns, the question chat has two, and
//! the chat home's list does not hold the question chat. No thought is sent, so the fixture's
//! script is not used up.

use console::chat_key::{ChatHome, ChatKey};
use console::lobby::{
    CHAT_ABOUT_CAPABILITY, CHAT_CAPABILITY, CHAT_HOME_CAPABILITY, CHAT_STREAM_CAPABILITY,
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

/// How many turns the lobby holds for `key` now.
fn turns(root: &BrainRoot, key: &ChatKey) -> usize {
    client(root).fetch_chat(key).expect("GET /chat").turns.len()
}

/// One question in `key` through its composer, then the pump until its answer is read back and
/// its home's list holds it.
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

#[test]
#[ignore = "needs the dry brain and its lobby with chat_about: scripts/dry-brain.sh think"]
fn live_chat_about() {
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
            CHAT_ABOUT_CAPABILITY,
        ]
        .iter()
        .all(|c| rt.state.lobby.supports(c))
    });
    assert!(
        served.is_some(),
        "no lobby that lists chat, chat_stream, chat_threads, chat_home and chat_about in 60 s"
    );

    // ⌘2, as the window's key handler takes it.
    rt.update(|s, tx| s.set_mode(AppMode::Chat, tx));
    assert_eq!(rt.state.route, Route::Chat);
    let loaded = pump_until(&mut rt, |rt| {
        !matches!(rt.state.lobby.home_page(), HomePage::Loading)
    });
    assert!(
        loaded.is_some(),
        "the chat home's list did not load in 60 s"
    );

    // One question in a new chat of the chat home. A draft has no question chats.
    rt.update(|s, tx| s.new_home_chat(tx));
    rt.frame(STEP.as_secs_f64());
    let chat = match rt.state.lobby.home_page() {
        HomePage::Draft(key) => key,
        other => panic!("New chat opened no draft: {other:?}"),
    };
    assert_eq!(rt.state.about_chat(), None, "a draft has no question chats");
    ask(&mut rt, &chat, "What can you do?");
    assert_eq!(turns(&root, &chat), 2);
    assert_eq!(rt.state.about_chat(), Some(chat.clone()));

    // The panel opens through the title bar's press, and its list is read.
    let home = ChatHome::about(&chat);
    rt.update(|s, tx| {
        assert!(s.toggle_about(tx), "the press opens the panel");
    });
    assert_eq!(rt.state.about_shown(), Some(home.clone()));
    let listed_once = pump_until(&mut rt, |rt| !rt.state.lobby.threads_loading(&home));
    assert!(
        listed_once.is_some(),
        "the question chats did not load in 60 s"
    );
    assert!(
        listed(&root, &home).is_empty(),
        "a new chat has no question chat"
    );

    // One question in a new question chat: it goes to the question chat, and not to the chat.
    let question = rt.state.lobby.open_key(&home);
    assert!(
        rt.state.lobby.is_draft(&question),
        "{question:?} is a draft"
    );
    ask(&mut rt, &question, "What did I ask in this chat?");
    let (chat_turns, question_turns) = (turns(&root, &chat), turns(&root, &question));
    println!(
        "chat {}: {chat_turns} turns; question chat {}: {question_turns} turns",
        chat.thread, question.thread
    );
    assert_eq!(chat_turns, 2, "the question chat added nothing to the chat");
    assert_eq!(question_turns, 2);
    let questions = listed(&root, &home);
    println!("question chats of the chat: {questions:?}");
    assert_eq!(questions, [question.thread.to_string()]);
    assert!(
        !listed(&root, &ChatHome::Home).contains(&question.thread.to_string()),
        "the chat home's list holds no question chat"
    );
    let rows = rt.state.lobby.thread_list(&ChatHome::Home);
    assert!(
        rows.shown().all(|r| r.key.home == ChatHome::Home),
        "the Chat sidebar lists no question chat"
    );
}
