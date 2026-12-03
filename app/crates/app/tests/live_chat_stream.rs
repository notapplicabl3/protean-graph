//! The streamed chat: the app against the dry
//! brain and its lobby, whose chat seat is scripted (`protean lobby --dry`: one fixed reply in
//! delta lines 50 ms apart, then its `done` line; no model call). Start the fixture first:
//! `scripts/dry-brain.sh think` writes the root to `reports/dry-root.txt`. The test builds a
//! `Runtime` over `State` on that root, pumps the drivers in real time, opens the Chat tab, asks
//! one question with the stream, sees the reply grow in two steps or more before its end, and
//! sees the final reply equal to the seat's turn in the transcript that the lobby wrote.

use console::BrainRoot;
use console::lobby::{CHAT_CAPABILITY, CHAT_STREAM_CAPABILITY, ChatPhase};
use protean_rune::{SIZE, State, views};
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(60);
const STEP: Duration = Duration::from_millis(50);
/// Shorter than the dry seat's 50 ms between two deltas, so each one is seen on its own.
const FINE: Duration = Duration::from_millis(10);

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

fn click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(STEP.as_secs_f64());
}

/// The session the page shows.
fn task(rt: &Runtime<State>) -> String {
    rt.state.page_task().unwrap_or_default()
}

/// The conversation that the Chat tab shows: the open thread, or the session's `main`.
fn key(rt: &Runtime<State>) -> console::chat_key::ChatKey {
    rt.state
        .chat_key()
        .unwrap_or_else(|| console::chat_key::ChatKey::main(&task(rt)))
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
#[ignore = "needs the dry brain and its scripted chat: scripts/dry-brain.sh think"]
fn the_app_streams_the_dry_seats_reply_and_ends_on_the_transcripts_turn() {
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
                && has_key(rt, "tool-chat")
        },
    );
    assert!(
        attached.is_some(),
        "no live session with a lobby that lists chat and chat_stream in 60 s"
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
    for c in "What did the session deliver so far?".chars() {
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

    // Each text that the reply showed while it streamed, in order, and the reply of `done`.
    let mut grown: Vec<String> = Vec::new();
    let mut done: Option<String> = None;
    let ended = pump_until(
        &mut rt,
        FINE,
        |rt| {
            let Some(chat) = rt.state.lobby.chat_state(&key(rt)) else {
                return;
            };
            if let Some((_, text)) = chat.streaming()
                && grown.last().map(String::as_str) != Some(text)
            {
                grown.push(text.to_string());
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
    println!(
        "attached {attached:?}, read {opened:?}, ended {ended:?}\nthe reply grew: {grown:?}\ndone: \
         {done:?}\n{}",
        excerpt(&rt)
    );
    assert!(ended.is_some(), "the stream did not end:\n{}", excerpt(&rt));
    assert!(
        grown.len() >= 2,
        "two deltas or more before the end: {grown:?}"
    );
    for pair in grown.windows(2) {
        assert!(
            pair[1].starts_with(&pair[0]),
            "each delta adds to the text: {grown:?}"
        );
    }
    let chat = rt.state.lobby.chat_state(&key(&rt)).expect("the chat");
    let logged = chat
        .log()
        .and_then(|l| l.turns.iter().rev().find(|t| !t.is_operator()))
        .and_then(|t| t.text.clone());
    assert!(logged.is_some(), "the transcript holds the seat's turn");
    assert_eq!(
        done, logged,
        "the final reply equals the seat's turn in the transcript"
    );
    assert!(
        logged
            .as_deref()
            .is_some_and(|t| grown.iter().all(|g| t.starts_with(g.as_str()))),
        "the deltas joined are a prefix of the final reply"
    );
    assert!(chat.cut().is_none(), "the stream ended with its last line");
}
