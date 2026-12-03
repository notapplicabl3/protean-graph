//! The live Steer: the app in Chat mode against the dry brain and its lobby, which lists
//! `aemorph_steer` and answers each keeper call from its scripted keeper (`protean lobby --dry`: no
//! model call; a steer adds one line `Steer: <the words>` to the instructions). Start the fixture
//! first: `scripts/dry-brain.sh think` writes the root to `reports/dry-root.txt`. The test builds a
//! `Runtime` over `State` on that root, pumps the drivers and the window's timer in real time and
//! selects Chat. Through the app's own presses it makes an aemorph with the sheet and waits until
//! the keeper is idle. Then it opens the field of Steer with the press in the head of the
//! Instructions section, writes the words, presses the field's `Steer`, and waits again. The
//! instructions changed, and the log has one steer row with the words. No thought is sent, so the
//! fixture's script is not used up.

use console::BrainRoot;
use console::chat_key::ChatHome;
use console::lobby::{
    AEMORPH_KEEPER_CAPABILITY, AEMORPH_STEER_CAPABILITY, AEMORPHS_CAPABILITY, CHAT_CAPABILITY,
    CHAT_HOME_CAPABILITY, CHAT_THREADS_CAPABILITY, HomePage, SteerPhase,
};
use console::models::aemorph::{KEEPER, STEER};
use console::modes::AppMode;
use protean_rune::{Route, SIZE, State, views};
use rune::{Env, Runtime, TextEdit};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(60);
const STEP: Duration = Duration::from_millis(50);
const WORDS: &str = "Answer with Socratic questions, one at a time.";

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

/// A press on the element keyed `key`, as the pointer presses it.
fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(STEP.as_secs_f64());
}

#[test]
#[ignore = "needs the dry brain and its lobby with Steer: scripts/dry-brain.sh think"]
fn live_aemorph_steer() {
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
            AEMORPH_STEER_CAPABILITY,
        ]
        .iter()
        .all(|c| rt.state.lobby.supports(c))
    });
    assert!(
        served.is_some(),
        "no lobby that lists the chat home, aemorphs, aemorph_keeper and aemorph_steer in 60 s"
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

    // New aemorph through its sheet, and its page once its keeper is idle.
    rt.update(|s, tx| s.open_new_aemorph(tx));
    rt.update(|s, tx| {
        s.aemorphs.page.name = TextEdit::new("Live steer");
        s.aemorphs.page.about = TextEdit::new("Answer short questions about the dry brain.");
        s.submit_start_aemorph(tx);
    });
    let made = pump_until(&mut rt, |rt| {
        idle_page(rt).is_some_and(|id| {
            !rt.state.lobby.threads_loading(&ChatHome::Aemorph(id))
                && rt.find("aemorph-steer").is_some()
        })
    });
    let id = idle_page(&rt).unwrap_or_else(|| {
        panic!(
            "no idle page of a new aemorph in 60 s: {:?}",
            rt.state.lobby.home_page()
        )
    });
    println!("aemorph {id} idle after {made:?}");
    let before = rt
        .state
        .lobby
        .aemorph_page(&id)
        .expect("its page")
        .instructions
        .clone();
    println!("instructions before: {before:?}");

    // The press in the head of the Instructions opens the field; the words; the field's Steer.
    press(&mut rt, "aemorph-steer");
    assert!(
        matches!(rt.state.lobby.steer_phase(&id), SteerPhase::Open { .. }),
        "the field of Steer opened"
    );
    let typed = id.clone();
    rt.update(move |s, _| *s.aemorphs.page.steer_field_mut(&typed) = TextEdit::new(WORDS));
    rt.frame(STEP.as_secs_f64());
    press(&mut rt, "aemorph-steer-send");
    let sent = pump_until(&mut rt, |rt| {
        rt.state.lobby.steer_phase(&id) == SteerPhase::Closed
    });
    assert!(sent.is_some(), "the lobby did not take the steer in 60 s");
    assert!(
        rt.state.aemorphs.page.steer_words(&id).is_empty(),
        "the field closed and its words went"
    );

    // The keeper of the steer ends: the new instructions and one steer row with the words.
    let steered = pump_until(&mut rt, |rt| {
        let logged = rt
            .state
            .lobby
            .aemorph_page(&id)
            .is_some_and(|a| !a.is_updating() && a.log.iter().any(|r| r.kind == STEER));
        logged && !rt.state.lobby.aemorph_updating(&id)
    });
    assert!(steered.is_some(), "no steer row in 60 s");
    let page = rt.state.lobby.aemorph_page(&id).expect("its page").clone();
    println!("instructions after: {:?}", page.instructions);
    assert_ne!(page.instructions, before, "the instructions changed");
    assert!(
        page.instructions.contains(&format!("Steer: {WORDS}")),
        "the scripted keeper's line: {}",
        page.instructions
    );
    let rows: Vec<_> = page.log.iter().filter(|r| r.kind == STEER).collect();
    println!("steer rows: {rows:?}");
    assert_eq!(rows.len(), 1, "one steer row");
    assert_eq!(rows[0].who, KEEPER);
    assert_eq!(rows[0].steer.as_deref(), Some(WORDS), "with the words");
    assert_eq!(rows[0].changes().len(), 1, "it changed the instructions");
    assert_eq!(page.log[0].kind, STEER, "at the top of Changes");
    // The page draws it: the row with the words, at the top of Changes.
    rt.frame(STEP.as_secs_f64());
    assert!(
        rt.find("aemorph-change-steer").is_some(),
        "the row shows its words"
    );
}
