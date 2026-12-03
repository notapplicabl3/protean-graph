//! The live aemorph page: the app in Chat mode against the dry brain and its lobby, which lists
//! `aemorph_keeper` and `aemorph_from`, answers each chat from its scripted seat and each keeper
//! call from its scripted keeper (`protean lobby --dry`: no model call). Start the fixture first:
//! `scripts/dry-brain.sh think` writes the root to `reports/dry-root.txt`. The test builds a
//! `Runtime` over `State` on that root, pumps the drivers and the window's timer in real time and
//! selects Chat. Through the app's own presses it makes an aemorph with the sheet, waits until the
//! keeper is idle, sends one question in a new chat of it, and waits again. Then the page shows
//! the memory with one pointer as a link, the log holds the two start rows and one refresh row,
//! and the chat shows the line under its reply. Last, it makes a second aemorph from a chat of the
//! chat home, and the chat is under it and not in the loose list. No thought is sent, so the
//! fixture's script is not used up.

use console::chat_key::{ChatHome, ChatKey};
use console::lobby::{
    AEMORPH_FROM_CAPABILITY, AEMORPH_KEEPER_CAPABILITY, AEMORPHS_CAPABILITY, CHAT_CAPABILITY,
    CHAT_HOME_CAPABILITY, CHAT_THREADS_CAPABILITY, ChatPhase, HomePage,
};
use console::models::aemorph::{KEEPER, REFRESH, START};
use console::modes::AppMode;
use console::{BrainRoot, LobbyClient};
use protean_rune::{Route, SIZE, State, views};
use rune::{Env, Runtime, TextEdit};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(60);
const STEP: Duration = Duration::from_millis(50);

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

fn client(root: &BrainRoot) -> LobbyClient {
    LobbyClient::new(root.lobby_endpoint().expect("the lobby's endpoint file"))
}

/// The ids of the threads of `home`, as the lobby lists them now: a read of its own.
fn listed(root: &BrainRoot, home: &ChatHome) -> Vec<String> {
    let index = client(root).fetch_threads(home).expect("GET /chat/threads");
    index.threads.into_iter().map(|t| t.id).collect()
}

/// The aemorph whose page shows, once its keeper is idle.
fn idle_page(rt: &Runtime<State>) -> Option<String> {
    let HomePage::Aemorph(id) = rt.state.lobby.home_page() else {
        return None;
    };
    let page = rt.state.lobby.aemorph_page(&id)?;
    (!page.is_updating() && !rt.state.lobby.aemorph_updating(&id)).then_some(id)
}

#[test]
#[ignore = "needs the dry brain and its lobby with the keeper: scripts/dry-brain.sh think"]
fn live_aemorph_page() {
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
            AEMORPH_FROM_CAPABILITY,
        ]
        .iter()
        .all(|c| rt.state.lobby.supports(c))
    });
    assert!(
        served.is_some(),
        "no lobby that lists the chat home, aemorphs, aemorph_keeper and aemorph_from in 60 s"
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

    // New aemorph through its sheet: the name, what it is about, Create aemorph.
    rt.update(|s, tx| s.open_new_aemorph(tx));
    rt.update(|s, tx| {
        s.aemorphs.page.name = TextEdit::new("Live page");
        s.aemorphs.page.about = TextEdit::new("Answer short questions about the dry brain.");
        s.submit_start_aemorph(tx);
    });
    // Its page shows once its keeper is idle and its list of chats landed.
    let made = pump_until(&mut rt, |rt| {
        idle_page(rt).is_some_and(|id| !rt.state.lobby.threads_loading(&ChatHome::Aemorph(id)))
    });
    let id = idle_page(&rt).unwrap_or_else(|| {
        panic!(
            "no idle page of a new aemorph in 60 s: {:?}",
            rt.state.lobby.home_page()
        )
    });
    println!("aemorph {id} idle after {made:?}");
    assert!(
        rt.state.aemorphs.open.is_open(&id),
        "it opens in the sidebar"
    );
    let page = rt.state.lobby.aemorph_page(&id).expect("its page").clone();
    let starts = page.log.iter().filter(|r| r.kind == START).count();
    assert_eq!(
        starts, 2,
        "the operator's start and the keeper's: {:?}",
        page.log
    );
    assert!(
        page.instructions.starts_with("About: "),
        "the keeper wrote the first instructions: {}",
        page.instructions
    );

    // One question in a new chat of it, from the page's composer.
    let question = id.clone();
    rt.update(move |s, tx| {
        *s.aemorphs.draft_mut(&question) = TextEdit::new("What can you do?");
        s.send_page_chat(&question, tx);
    });
    let chat: ChatKey = match rt.state.lobby.home_page() {
        HomePage::Conversation(key) | HomePage::Draft(key) => key,
        other => panic!("the page's composer opened no chat: {other:?}"),
    };
    assert_eq!(chat.home, ChatHome::Aemorph(id.clone()));
    let refreshed = pump_until(&mut rt, |rt| {
        let answered = rt.state.lobby.chat_state(&chat).is_some_and(|c| {
            *c.phase() == ChatPhase::Idle && c.log().is_some_and(|l| l.turns.len() >= 2)
        });
        let logged = rt.state.lobby.aemorph_page(&id).is_some_and(|a| {
            !a.is_updating() && a.log.iter().any(|r| r.who == KEEPER && r.kind == REFRESH)
        });
        answered && logged && rt.state.lobby.thread_summary(&chat).is_some()
    });
    assert!(refreshed.is_some(), "no answer and no refresh row in 60 s");
    let page = rt.state.lobby.aemorph_page(&id).expect("its page").clone();
    let refreshes = page.log.iter().filter(|r| r.kind == REFRESH).count();
    let starts = page.log.iter().filter(|r| r.kind == START).count();
    println!(
        "log: {starts} start rows, {refreshes} refresh row; memory: {:?}",
        page.memory
    );
    assert_eq!((starts, refreshes), (2, 1));

    // The chat shows the line under its reply.
    let line = rt
        .state
        .lobby
        .change_line(&chat, 1)
        .expect("the line under the reply");
    println!("line under the reply: {}", line.words);
    assert_eq!(line.words, "Aemorph updated: memory");

    // The page: the memory with one pointer as a link with the chat's title.
    let opened = id.clone();
    rt.update(move |s, tx| s.open_aemorph(&opened, tx));
    let linked = pump_until(&mut rt, |rt| {
        let pointers = rt.state.lobby.memory_pointers(&id);
        pointers.len() == 1 && pointers.iter().all(|(_, title)| title.is_some())
    });
    let pointers = rt.state.lobby.memory_pointers(&id);
    println!("pointers: {pointers:?}");
    assert!(
        linked.is_some(),
        "the memory has no pointer as a link: {pointers:?}"
    );
    assert_eq!(pointers[0].0.chat, chat.thread.as_str());
    assert!(
        rt.state
            .lobby
            .memory_markdown(&id)
            .contains("](aemorph-pointer:"),
        "the drawn memory holds the link"
    );

    // A chat of the chat home with one exchange, then an aemorph from it.
    rt.update(|s, tx| s.new_home_chat(tx));
    let home_chat: ChatKey = match rt.state.lobby.home_page() {
        HomePage::Draft(key) if key.home == ChatHome::Home => key,
        other => panic!("New chat opened no draft of the chat home: {other:?}"),
    };
    let sent = home_chat.clone();
    rt.update(move |s, tx| {
        s.chat.draft_mut(&sent).text = "Where do the notes go?".to_string();
        s.send_chat(&sent, tx);
    });
    let answered = pump_until(&mut rt, |rt| {
        rt.state.lobby.chat_state(&home_chat).is_some_and(|c| {
            *c.phase() == ChatPhase::Idle && c.log().is_some_and(|l| l.turns.len() >= 2)
        }) && rt.state.lobby.can_start_from(&home_chat)
    });
    assert!(answered.is_some(), "no answer in the chat home in 60 s");
    let from = home_chat.clone();
    rt.update(move |s, tx| s.start_aemorph_from(&from, tx));
    rt.update(|s, tx| {
        s.aemorphs.page.about = TextEdit::new("The notes of the dry brain.");
        s.submit_start_aemorph(tx);
    });
    let moved = pump_until(&mut rt, |rt| match rt.state.lobby.home_page() {
        HomePage::Conversation(key) => {
            matches!(key.home, ChatHome::Aemorph(_)) && key.thread == home_chat.thread
        }
        _ => false,
    });
    assert!(
        moved.is_some(),
        "the chat did not show under a new aemorph in 60 s"
    );
    let HomePage::Conversation(under) = rt.state.lobby.home_page() else {
        panic!("no chat shows");
    };
    let ChatHome::Aemorph(second) = under.home.clone() else {
        panic!("the chat is not in an aemorph");
    };
    println!("aemorph {second} holds {}", under.thread);
    assert!(rt.state.aemorphs.open.is_open(&second));
    let chats = listed(&root, &under.home);
    assert!(chats.contains(&home_chat.thread.to_string()), "{chats:?}");
    assert!(
        !listed(&root, &ChatHome::Home).contains(&home_chat.thread.to_string()),
        "the chat home's list does not hold the moved chat"
    );
    let loose = rt.state.lobby.thread_list(&ChatHome::Home);
    assert!(
        loose
            .shown()
            .chain(&loose.archived)
            .all(|r| r.key.thread != home_chat.thread),
        "the chat is not among the loose chats"
    );
}
