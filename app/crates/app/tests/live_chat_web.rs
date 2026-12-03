//! The chat seat's web calls: the app against
//! the dry brain and its lobby, whose chat seat is scripted (`protean lobby --dry`: no model call,
//! no network). With `chat_web`, the dry seat answers a streamed question that starts with `web:`
//! with two tool lines, a search of the rest of the text and a read of `https://example.com/`,
//! then its delta lines and its `done` line. Start the fixture first: `scripts/dry-brain.sh think`
//! writes the root to `reports/dry-root.txt`. The test builds a `Runtime` over `State` on that
//! root, pumps the drivers in real time, opens the Chat tab, asks one question, and sees the
//! waiting row say the two statuses in order, then the reply, which equals the seat's turn in the
//! transcript that the lobby wrote.

use console::BrainRoot;
use console::lobby::{CHAT_CAPABILITY, CHAT_STREAM_CAPABILITY, CHAT_WEB_CAPABILITY, ChatPhase};
use console::record::chat::ANSWERING;
use protean_rune::{SIZE, State, views};
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(60);
const STEP: Duration = Duration::from_millis(50);
/// Shorter than the dry seat's 50 ms between two lines, so each one is seen on its own.
const FINE: Duration = Duration::from_millis(10);
const QUESTION: &str = "web: the newest Rust release";
const SEARCHING: &str = "Searching the web: the newest Rust release";
const READING: &str = "Reading example.com";

fn reports() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reports")
}

/// Pumps the drivers and draws a frame every `step` until `done`, for 60 s at most. `each` sees
/// the state after each pump.
fn pump_until(
    rt: &mut Runtime<State>,
    step: Duration,
    mut each: impl FnMut(&Runtime<State>),
    done: impl Fn(&Runtime<State>) -> bool,
) -> Option<Duration> {
    let start = Instant::now();
    while start.elapsed() < LIMIT {
        rt.update_if(|s, tx| s.pump(tx));
        rt.frame(step.as_secs_f64());
        each(rt);
        if done(rt) {
            return Some(start.elapsed());
        }
        std::thread::sleep(step);
    }
    None
}

fn has_key(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

/// The text that the element keyed `key` draws, when it shows.
fn drawn(rt: &Runtime<State>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .and_then(|e| e.text)
}

fn click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(STEP.as_secs_f64());
}

/// The conversation that the Chat tab shows: the open thread, or the session's `main`.
fn key(rt: &Runtime<State>) -> console::chat_key::ChatKey {
    rt.state.chat_key().unwrap_or_else(|| {
        console::chat_key::ChatKey::main(&rt.state.page_task().unwrap_or_default())
    })
}

/// The keyed texts of the Chat tab, as report lines.
fn excerpt(rt: &Runtime<State>) -> String {
    rt.elements()
        .into_iter()
        .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("chat-")))
        .filter_map(|e| Some(format!("    {}: {}", e.key?, e.text.or(e.label)?)))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
#[ignore = "needs the dry brain and its scripted chat with chat_web: scripts/dry-brain.sh think"]
fn the_waiting_row_says_the_dry_seats_search_and_page_read_then_the_reply_shows() {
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

    let attached = pump_until(
        &mut rt,
        STEP,
        |_| {},
        |rt| {
            rt.state.session.snapshot().is_some()
                && rt.state.lobby.supports(CHAT_CAPABILITY)
                && rt.state.lobby.supports(CHAT_STREAM_CAPABILITY)
                && rt.state.lobby.supports(CHAT_WEB_CAPABILITY)
                && has_key(rt, "tool-chat")
        },
    );
    assert!(
        attached.is_some(),
        "no live session with a lobby that lists chat, chat_stream and chat_web in 60 s"
    );
    // The toolbar's trailing slot animates to its width after the attach, and a click during
    // that motion misses its press (`live_dry.rs`): wait until More is inside the window and the
    // Chat press keeps its place for one step.
    let last = std::cell::Cell::new(None);
    let settled = pump_until(
        &mut rt,
        STEP,
        |_| {},
        |rt| {
            let here = rt.find("tool-chat");
            let still = here.is_some() && last.replace(here) == here;
            still && rt.find("more").is_some_and(|(x, _)| x < SIZE.0)
        },
    );
    assert!(
        settled.is_some(),
        "the toolbar did not come to rest in 60 s"
    );
    click(&mut rt, "tool-chat");
    let opened = pump_until(
        &mut rt,
        STEP,
        |_| {},
        |rt| {
            rt.state
                .lobby
                .chat_state(&key(rt))
                .is_some_and(|c| c.log().is_some() && !c.is_reading())
        },
    );
    assert!(
        opened.is_some(),
        "the transcript was not read:\n{}",
        excerpt(&rt)
    );
    let before = rt
        .state
        .lobby
        .chat_state(&key(&rt))
        .and_then(|c| c.log())
        .map_or(0, |l| l.turns.len());

    // One question: the operator's press is the go, and the dry seat spends nothing.
    click(&mut rt, "chat-composer");
    for c in QUESTION.chars() {
        rt.key(KeyEvent {
            key: Key::Text(c.to_string()),
            mods: Mods::default(),
        });
    }
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(STEP.as_secs_f64());

    // What the chat showed, in order: each new status of the waiting row, then the reply's text.
    let mut seen: Vec<String> = Vec::new();
    let mut done: Option<String> = None;
    let ended = pump_until(
        &mut rt,
        FINE,
        |rt| {
            let Some(chat) = rt.state.lobby.chat_state(&key(rt)) else {
                return;
            };
            let shown = match drawn(rt, "chat-waiting-words") {
                Some(words) if words != ANSWERING => Some(format!("status: {words}")),
                _ => chat.streaming().map(|_| "text".to_string()),
            };
            if let Some(shown) = shown
                && seen.last() != Some(&shown)
            {
                seen.push(shown);
            }
            if let ChatPhase::Reading { reply, .. } = chat.phase()
                && done.is_none()
            {
                done = reply.text.clone();
            }
        },
        |rt| {
            rt.state.lobby.chat_state(&key(rt)).is_some_and(|c| {
                c.phase() == &ChatPhase::Idle
                    && !c.is_reading()
                    && c.log().is_some_and(|l| l.turns.len() > before)
            })
        },
    );
    let chat = rt.state.lobby.chat_state(&key(&rt)).expect("the chat");
    let seat = chat
        .log()
        .and_then(|l| l.turns.iter().rev().find(|t| !t.is_operator()).cloned());
    println!(
        "attached {attached:?}, read {opened:?}, ended {ended:?}\nseen: {seen:?}\ndone: {done:?}\n\
         the seat turn's tools: {:?}\n{}",
        seat.as_ref().map(|t| &t.tools),
        excerpt(&rt)
    );
    assert!(ended.is_some(), "the stream did not end:\n{}", excerpt(&rt));
    let statuses: Vec<&str> = seen
        .iter()
        .filter_map(|s| s.strip_prefix("status: "))
        .collect();
    assert_eq!(
        statuses,
        [SEARCHING, READING],
        "the two statuses, in order: {seen:?}"
    );
    let first_text = seen.iter().position(|s| s == "text");
    assert!(
        first_text.is_some_and(|at| at == 2),
        "the reply's text comes after the two statuses: {seen:?}"
    );
    let logged = seat.and_then(|t| t.text);
    assert!(logged.is_some(), "the transcript holds the seat's turn");
    assert_eq!(
        done, logged,
        "the final reply equals the seat's turn in the transcript"
    );
    assert!(chat.cut().is_none(), "the stream ended with its last line");
    assert!(!has_key(&rt, "chat-waiting"), "no waiting row at the end");
}
