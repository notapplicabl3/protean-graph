//! The live chat: the app against the dry brain
//! and its lobby, whose chat seat is scripted (`protean lobby --dry`: one fixed reply with one
//! fixed thought, no model call). Start the fixture first: `scripts/dry-brain.sh think` writes
//! the root to `reports/dry-root.txt`. The test builds a `Runtime` over `State` on that root,
//! pumps the drivers in real time, opens the Chat tab, sends one question, waits for a seat turn
//! that proposes a thought, presses "Send as a thought", and sees the thought in the flow.

use console::BrainRoot;
use protean_rune::{SIZE, State, views};
use rune::{Env, Key, KeyEvent, Mods, Runtime};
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

/// The newest seat turn of the transcript that proposes a thought: its place and the thought.
fn proposed(rt: &Runtime<State>) -> Option<(usize, String)> {
    let chat = rt.state.lobby.chat_state(&key(rt))?;
    if chat.is_asking() || chat.reply_index().is_some() {
        return None;
    }
    let turns = chat.turns();
    let (at, turn) = turns
        .iter()
        .enumerate()
        .rev()
        .find(|(_, t)| !t.is_operator())?;
    Some((at, turn.proposed()?.to_string()))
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
fn the_app_chats_with_the_dry_seat_and_sends_its_thought() {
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

    let attached = pump_until(&mut rt, |rt| {
        rt.state.session.snapshot().is_some()
            && rt.state.lobby.supports(console::lobby::CHAT_CAPABILITY)
            && has_key(rt, "tool-chat")
    });
    assert!(
        attached.is_some(),
        "no live session with a lobby that lists chat in 60 s"
    );
    click(&mut rt, "tool-chat");
    let opened = pump_until(&mut rt, |rt| {
        rt.state
            .lobby
            .chat_state(&key(rt))
            .is_some_and(|c| c.log().is_some())
    });
    assert!(
        opened.is_some(),
        "the transcript was not read:\n{}",
        excerpt(&rt)
    );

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
    assert!(
        has_key(&rt, "chat-waiting"),
        "the question waits:\n{}",
        excerpt(&rt)
    );
    let answered = pump_until(&mut rt, |rt| proposed(rt).is_some());
    let (at, thought) = proposed(&rt).unwrap_or_default();
    println!("the seat's turn {at} proposes: {thought}\n{}", excerpt(&rt));
    assert!(
        answered.is_some(),
        "no seat turn that proposes a thought:\n{}",
        excerpt(&rt)
    );

    click(&mut rt, &format!("chat-send-thought-{at}"));
    let sent = pump_until(&mut rt, |rt| {
        has_key(rt, &format!("chat-sent-{at}"))
            && rt.elements().into_iter().any(|e| {
                e.path.contains("flow-column") && e.text.as_deref() == Some(thought.as_str())
            })
    });
    println!(
        "attached {attached:?}, read {opened:?}, answered {answered:?}, in the flow {sent:?}\n{}",
        excerpt(&rt)
    );
    assert!(
        sent.is_some(),
        "the thought did not show as sent and in the flow:\n{}",
        excerpt(&rt)
    );
}
