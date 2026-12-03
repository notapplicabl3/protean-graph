//! The live dry run: the app against `protean dry deps --serve` and its lobby, with
//! no window. Start the fixture first: `scripts/dry-brain.sh deps` writes the root to
//! `reports/dry-root.txt`. The test builds a `Runtime` over `State` on that root, pumps the
//! drivers in real time, reads the task id in More's run details, opens Logs on Events, presses
//! Resume, and writes what it saw to `reports/live-dry.md`.

use console::BrainRoot;
use protean_rune::{SIZE, State, views};
use rune::{Env, Runtime};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(30);
const STEP: Duration = Duration::from_millis(50);

fn reports() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reports")
}

/// Pumps the drivers and draws a frame every 50 ms until `done`, for 30 s at most.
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

/// Every text the tree shows, with its key and whether it sits in the events drawer.
fn texts(rt: &Runtime<State>) -> Vec<(String, String, bool)> {
    rt.elements()
        .into_iter()
        .filter_map(|e| {
            let text = e.text?;
            let drawer = e.path.contains("/events");
            Some((e.key.unwrap_or_default(), text, drawer))
        })
        .collect()
}

fn says_paused(rt: &Runtime<State>) -> bool {
    texts(rt)
        .iter()
        .any(|(_, t, drawer)| !drawer && t.to_lowercase().contains("paused"))
}

fn has_text(rt: &Runtime<State>, needle: &str) -> bool {
    texts(rt).iter().any(|(_, t, _)| t.contains(needle))
}

fn event_rows(rt: &Runtime<State>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter_map(|e| e.key)
        .filter(|k| k.starts_with("event-") && k[6..].chars().all(|c| c.is_ascii_digit()))
        .collect()
}

fn has_key(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

/// The keyed texts outside the drawer, and the newest drawer rows, as report lines.
fn excerpt(rt: &Runtime<State>) -> String {
    let mut lines = Vec::new();
    let all = texts(rt);
    for (key, text, drawer) in &all {
        if !drawer && !key.is_empty() {
            lines.push(format!("    {key}: {text}"));
        }
    }
    let rows: Vec<&(String, String, bool)> = all.iter().filter(|(_, _, d)| *d).collect();
    let skip = rows.len().saturating_sub(12);
    for (key, text, _) in rows.into_iter().skip(skip) {
        lines.push(format!("    drawer {key}: {text}"));
    }
    lines.join("\n")
}

fn click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(STEP.as_secs_f64());
}

#[test]
#[ignore = "needs the dry brain: scripts/dry-brain.sh deps"]
fn the_app_attaches_to_the_dry_brain_resumes_it_and_lists_it() {
    let root_file = reports().join("dry-root.txt");
    let root = std::fs::read_to_string(&root_file).unwrap_or_else(|e| {
        panic!(
            "{}: {e}; start scripts/dry-brain.sh deps",
            root_file.display()
        )
    });
    let root = root.trim().to_string();
    let mut state = State::new(BrainRoot::at(&root));
    state.start(Arc::new(|| {}));
    let env = Env {
        system_dark: true,
        scale: 2.0,
    };
    let mut rt = Runtime::new(state, views::view, SIZE, env);
    rt.frame(0.0);
    let began = Instant::now();

    let attached = pump_until(&mut rt, |rt| {
        rt.state.session.snapshot().is_some() && says_paused(rt) && has_key(rt, "press-resume")
    });
    let task = rt
        .state
        .session
        .snapshot()
        .map(|s| s.task.clone())
        .unwrap_or_default();
    // The toolbar's trailing slot animates to its width after the attach, and a click during
    // that motion misses More: wait until the press is inside the window.
    let settled = pump_until(&mut rt, |rt| {
        rt.find("more").is_some_and(|(x, _)| x < SIZE.0)
    });
    assert!(
        settled.is_some(),
        "the toolbar did not come to rest in 30 s"
    );
    // The session page names its task in More's run details; Logs shows the events.
    click(&mut rt, "more");
    rt.frame(STEP.as_secs_f64());
    let named = !task.is_empty() && has_text(&rt, &task);
    click(&mut rt, "more-logs");
    rt.frame(STEP.as_secs_f64());
    let before = excerpt(&rt);
    let rows_before = event_rows(&rt).len();
    assert!(
        attached.is_some() && named,
        "no attach with the task and `paused` in 30 s:\n{before}"
    );

    click(&mut rt, "press-resume");
    let resumed = pump_until(&mut rt, |rt| {
        event_rows(rt).len() > rows_before && !says_paused(rt)
    });
    let after = excerpt(&rt);
    let rows_after = event_rows(&rt).len();
    let resume_row = texts(&rt)
        .iter()
        .any(|(k, t, d)| *d && k == "event-name" && t == "resume");
    let paused_anywhere = texts(&rt)
        .iter()
        .any(|(_, t, _)| t.to_lowercase().contains("paused"));

    let sidebar_key = format!("session-{task}");
    let listed = pump_until(&mut rt, |rt| has_key(rt, &sidebar_key));
    let sidebar = rt
        .elements()
        .into_iter()
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("session-") || k == "lobby-phase")
        })
        .map(|e| {
            format!(
                "    {}: {}",
                e.key.unwrap_or_default(),
                e.help.or(e.label).unwrap_or_default()
            )
        })
        .collect::<Vec<_>>()
        .join("\n");

    let ms = |d: Option<Duration>| {
        d.map_or("not reached in 30 s".to_string(), |d| {
            format!("{} ms", d.as_millis())
        })
    };
    let report = format!(
        "# Live dry run\n\n\
         Written by `cargo test -p protean-rune --test live_dry -- --ignored` against `scripts/dry-brain.sh deps`.\n\n\
         - root: `{root}`\n- task: `{task}`\n\
         - attached with the task id (More ▸ Run details) and `paused` in the tree: {}\n\
         - Resume pressed (`press-resume`); a new event row in Logs ▸ Events and no `paused` outside it: {}\n\
         - event rows: {rows_before} before Resume, {rows_after} after; a `resume` row: {resume_row}\n\
         - `paused` anywhere in the tree after Resume, Logs ▸ Events included: {paused_anywhere}\n\
         - the lobby sidebar lists `{sidebar_key}`: {}\n\
         - the whole run, attach to the listed row: {} ms\n\n\
         ## Tree before Resume (keyed texts; the newest Events rows)\n\n```text\n{before}\n```\n\n\
         ## Tree after Resume\n\n```text\n{after}\n```\n\n\
         ## Sidebar rows (key: status words)\n\n```text\n{sidebar}\n```\n",
        ms(attached),
        ms(resumed),
        ms(listed),
        began.elapsed().as_millis(),
    );
    std::fs::write(reports().join("live-dry.md"), &report).expect("write reports/live-dry.md");
    println!("{report}");
    assert!(
        resumed.is_some(),
        "no new event row without `paused` in 30 s:\n{after}"
    );
    assert!(
        listed.is_some(),
        "the sidebar does not list {sidebar_key}:\n{sidebar}"
    );
}
