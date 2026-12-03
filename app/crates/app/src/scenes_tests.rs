//! The app driven through `rune::Runtime`, as a person would: presses on keyed elements, keys
//! typed into the focused field, and the state and the trees read back.

use super::*;
use crate::state::Dialog;
use crate::views;
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::Value;

pub(super) fn runtime(scene: fn(&mut State)) -> Runtime<State> {
    runtime_at(scene, crate::SIZE)
}

pub(super) fn runtime_at(scene: fn(&mut State), size: (f32, f32)) -> Runtime<State> {
    let mut state = State::unresolved();
    scene(&mut state);
    let env = Env {
        system_dark: true,
        scale: 2.0,
    };
    let mut rt = Runtime::new(state, views::view, size, env);
    rt.frame(0.0);
    settle(&mut rt);
    rt
}

/// The bottom edge of the element keyed `key`, in window points.
pub(super) fn bottom(rt: &Runtime<State>, key: &str) -> f32 {
    let e = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key}"));
    e.rect[1] + e.rect[3]
}

pub(super) fn settle(rt: &mut Runtime<State>) {
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
}

pub(super) fn click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

pub(super) fn keys(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.key).collect()
}

pub(super) fn find<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    if v["key"] == key {
        return Some(v);
    }
    v["children"].as_array()?.iter().find_map(|c| find(c, key))
}

pub(super) fn disabled(rt: &Runtime<State>, key: &str) -> bool {
    let tree = rt.accessibility_json();
    let node = find(&tree, key).unwrap_or_else(|| panic!("no node keyed {key}"));
    node["states"]
        .as_array()
        .is_some_and(|s| s.iter().any(|x| x == "disabled"))
}

/// The open run menu (`views::run`), top to bottom: each item's label, and "—" for a separator.
pub(super) fn run_menu(rt: &Runtime<State>) -> Vec<String> {
    let elements = rt.elements();
    let menu = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("run-menu-menu"))
        .map(|e| e.rect)
        .expect("the run menu is open");
    let inside = |r: [f32; 4]| {
        r[0] >= menu[0] - 0.5
            && r[1] >= menu[1] - 0.5
            && r[0] + r[2] <= menu[0] + menu[2] + 0.5
            && r[1] + r[3] <= menu[1] + menu[3] + 0.5
    };
    elements
        .iter()
        .filter(|e| inside(e.rect))
        .filter_map(|e| {
            let key = e.key.as_deref()?;
            if key.starts_with("run-menu-item") {
                e.label.clone()
            } else if key
                .strip_prefix("sep")
                .is_some_and(|n| n.parse::<u32>().is_ok())
            {
                Some("—".to_string())
            } else {
                None
            }
        })
        .collect()
}

/// The key of the open run menu's item `label`.
pub(super) fn run_item(rt: &Runtime<State>, label: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("run-menu-item"))
                && e.label.as_deref() == Some(label)
        })
        .and_then(|e| e.key)
        .unwrap_or_else(|| panic!("the run menu has no item {label}"))
}

/// Opens More, where Stop and End session live.
pub(super) fn open_more(rt: &mut Runtime<State>) {
    click(rt, "more");
    assert!(
        keys(rt).iter().any(|k| k == "press-stop"),
        "More shows Stop"
    );
}

#[test]
fn stop_opens_its_confirmation_and_nothing_is_pending_until_confirm() {
    let mut rt = runtime(live);
    open_more(&mut rt);
    assert!(!disabled(&rt, "press-stop"), "the live scene can stop");
    click(&mut rt, "press-stop");
    assert!(
        matches!(&rt.state.dialog, Dialog::Confirm(c) if c.confirm_label == "Stop"),
        "Stop opens its confirmation"
    );
    assert!(keys(&rt).iter().any(|k| k == "dialog-confirm"));
    assert!(
        rt.state.session.pending().is_empty(),
        "nothing is pending before Confirm"
    );
    click(&mut rt, "dialog-confirm");
    assert_eq!(rt.state.dialog, Dialog::Closed);
    let pending: Vec<&str> = rt
        .state
        .session
        .pending()
        .iter()
        .map(|p| p.press.operation())
        .collect();
    assert_eq!(pending, ["stop"], "Confirm sends the stop");
}

#[test]
fn cancel_closes_the_confirmation_and_nothing_is_pending() {
    let mut rt = runtime(live);
    open_more(&mut rt);
    click(&mut rt, "press-stop");
    assert!(matches!(rt.state.dialog, Dialog::Confirm(_)));
    click(&mut rt, "dialog-cancel");
    assert_eq!(rt.state.dialog, Dialog::Closed);
    assert!(rt.state.session.confirmation().is_none());
    assert!(rt.state.session.pending().is_empty());
    assert!(!keys(&rt).iter().any(|k| k == "dialog-confirm"));
}

#[test]
fn a_press_that_cannot_go_opens_no_dialog() {
    fn closed(s: &mut State) {
        live(s);
        let mut snapshot = thinking();
        snapshot.terminal = Some("stopped".into());
        snapshot.stop_reason = Some("closed".into());
        attach(s, snapshot, &[]);
    }
    let mut rt = runtime(closed);
    open_more(&mut rt);
    let refusal = rt.state.session.press_refusal(&console::Press::Stop);
    assert!(refusal.is_some(), "a closed session refuses Stop");
    assert!(disabled(&rt, "press-stop"));
    let help = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("press-stop"))
        .and_then(|e| e.help);
    assert!(
        help.is_some_and(|h| h.contains(refusal.as_deref().unwrap_or("?"))),
        "the refusal is the tooltip"
    );
    click(&mut rt, "press-stop");
    assert_eq!(rt.state.dialog, Dialog::Closed);
    assert!(rt.state.session.pending().is_empty());
}

#[test]
fn the_question_scene_shows_one_card_per_open_question() {
    // The current card answers one request at a time; its chooser lists each open question,
    // and choosing one shows that question's card with its answer controls.
    let mut rt = runtime(question);
    let mut open: Vec<String> = questions()
        .questions
        .iter()
        .filter(|q| q.status == "open")
        .map(|q| q.id.clone())
        .collect();
    open.sort();
    assert_eq!(open.len(), 3);
    let mut listed: Vec<String> = keys(&rt)
        .into_iter()
        .filter_map(|k| k.strip_prefix("request-question:").map(str::to_string))
        .collect();
    listed.sort();
    assert_eq!(
        listed, open,
        "one chooser entry per open question, none for q0"
    );
    let cards = |rt: &Runtime<State>| -> Vec<String> {
        keys(rt)
            .into_iter()
            .filter(|k| k.starts_with("question-") && k[9..].starts_with('q'))
            .collect()
    };
    let mut shown = Vec::new();
    for id in &open {
        click(&mut rt, &format!("request-question:{id}"));
        assert_eq!(
            cards(&rt),
            [format!("question-{id}")],
            "the chosen question's card"
        );
        shown.push(id.clone());
        let k = keys(&rt);
        match id.as_str() {
            "q1" => assert!(
                k.iter().any(|x| x == "answer-q1-input") && k.iter().any(|x| x == "answer-q1-send")
            ),
            "q2" => assert!(
                k.iter().any(|x| x == "answer-q2-yes") && k.iter().any(|x| x == "answer-q2-no")
            ),
            _ => assert!(k.iter().any(|x| x == "answer-q3-yes")),
        }
    }
    assert_eq!(shown, open, "one card per open question");
}

#[test]
fn the_home_start_waits_for_text() {
    let mut rt = runtime(home);
    assert!(
        disabled(&rt, "start"),
        "Start is off with an empty composer"
    );
    click(&mut rt, "composer");
    for c in "Why do the bands drift?".chars() {
        rt.key(KeyEvent {
            key: Key::Text(c.to_string()),
            mods: Mods::default(),
        });
    }
    settle(&mut rt);
    assert_eq!(rt.state.home.draft.text, "Why do the bands drift?");
    assert!(
        !disabled(&rt, "start"),
        "Start is on once the composer has text"
    );
}

#[test]
fn every_scene_builds_its_page() {
    for (name, scene) in SCENES {
        let rt = runtime(*scene);
        let k = keys(&rt);
        let page = match *name {
            "no-brain" => "no-brain",
            "home" | "search" | "home-project" | "attach-home" => "home",
            "settings" => "settings-page",
            "record" | "chat-record" => "record",
            "mode-chat" | "chat-sidebar-search" | "chat-sidebar-archived" => "chat-page",
            "aemorph-page"
            | "aemorph-page-full"
            | "aemorph-editing"
            | "aemorph-updating"
            | "aemorph-change"
            | "aemorph-steer"
            | "aemorph-steered"
            | "aemorph-documents"
            | "aemorph-documents-empty"
            | "aemorph-document-remove" => "aemorph-page",
            name if name.starts_with("aemorph-") => "chat-page",
            name if name.starts_with("chat-page-") || name.starts_with("chat-about-") => {
                "chat-page"
            }
            _ => "session",
        };
        assert!(k.iter().any(|x| x == page), "{name} shows {page}");
        assert!(k.iter().any(|x| x == "sidebar"), "{name} shows the sidebar");
    }
}

#[test]
fn the_ended_scene_keeps_the_last_snapshot_under_the_notice() {
    let mut rt = runtime(ended);
    let k = keys(&rt);
    for key in [
        "flow",
        "seed",
        "current",
        "status-row",
        "ended-notice",
        "resume-command",
    ] {
        assert!(k.iter().any(|x| x == key), "the ended page shows {key}");
    }
    assert!(
        !k.iter().any(|x| x == "no-brain"),
        "the ended page is not the bare no-brain page"
    );
    // The events stay: Logs shows them under the flow.
    open_more(&mut rt);
    click(&mut rt, "more-logs");
    let k = keys(&rt);
    assert!(k.iter().any(|x| x == "events"), "Logs shows the events");
    assert!(
        k.iter()
            .any(|x| x.starts_with("event-") && x[6..].chars().all(|c| c.is_ascii_digit())),
        "the events since attach stay after the end"
    );
}

/// Home with a draft of twelve lines.
fn home_with_a_long_draft(s: &mut State) {
    home(s);
    s.home.draft = rune::TextEdit::new("line\n".repeat(11) + "line");
}

#[test]
fn home_scrolls_to_the_lines_under_a_long_draft_at_the_minimum_window() {
    let size = (720.0, 520.0);
    let mut rt = runtime_at(home_with_a_long_draft, size);
    assert!(
        bottom(&rt, "current-line") > size.1,
        "the draft pushes the current-session line under the window"
    );
    // Over the page's margin, beside the composer: the composer's own text scrolls under the pointer.
    rt.wheel(250.0, 300.0, -600.0);
    settle(&mut rt);
    assert!(
        bottom(&rt, "current-line") <= size.1,
        "a scroll brings the current-session line into the window: its bottom is {}",
        bottom(&rt, "current-line")
    );
    assert!(bottom(&rt, "seed-row") <= size.1);
}

#[test]
fn restart_sits_beside_stop_confirms_once_and_sends_only_the_stop() {
    let mut rt = runtime(live);
    open_more(&mut rt);
    assert!(
        !disabled(&rt, "press-restart"),
        "a live session with a lobby can restart"
    );
    let rect = |rt: &Runtime<State>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .map(|e| e.rect)
            .unwrap_or_else(|| panic!("no element keyed {key}"))
    };
    let (stop, restart) = (rect(&rt, "press-stop"), rect(&rt, "press-restart"));
    assert!(
        (stop[1] - restart[1]).abs() < 1.0 && restart[0] > stop[0],
        "Restart is beside Stop, after it: {stop:?} {restart:?}"
    );
    click(&mut rt, "press-restart");
    assert!(
        matches!(&rt.state.dialog, Dialog::Confirm(c) if c.confirm_label == "Restart"),
        "Restart opens its confirmation"
    );
    assert!(
        rt.state.session.pending().is_empty(),
        "nothing before Confirm"
    );
    click(&mut rt, "dialog-confirm");
    let pending: Vec<&str> = rt
        .state
        .session
        .pending()
        .iter()
        .map(|p| p.press.operation())
        .collect();
    assert_eq!(
        pending,
        ["stop"],
        "Confirm sends the stop, and only the stop"
    );
    assert!(matches!(
        rt.state.session.restart(),
        console::restart::Restart::Stopping { .. }
    ));
    assert!(
        !rt.state
            .lobby_queued
            .iter()
            .any(|e| matches!(e, console::lobby::LobbyEffect::Resume { .. })),
        "no resume before the brain is gone"
    );
}

#[test]
fn restart_is_off_with_the_reason_while_no_lobby_answers() {
    fn no_lobby(s: &mut State) {
        live(s);
        s.lobby.apply(console::LobbyEvent::Absent {
            reason: "no lobby.json: run protean lobby".into(),
            now: std::time::Instant::now(),
        });
    }
    let mut rt = runtime(no_lobby);
    open_more(&mut rt);
    assert!(!disabled(&rt, "press-stop"), "Stop needs no lobby");
    assert!(disabled(&rt, "press-restart"));
    let help = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("press-restart"))
        .and_then(|e| e.help);
    assert!(
        help.is_some_and(|h| h.contains("No lobby answers")),
        "the reason is the tooltip"
    );
    click(&mut rt, "press-restart");
    assert_eq!(rt.state.dialog, Dialog::Closed);
}

#[test]
fn the_run_indicator_holds_restart_between_stop_and_end_session() {
    let mut rt = runtime(live);
    click(&mut rt, "run-indicator");
    assert_eq!(
        run_menu(&rt),
        ["Pause", "Stop…", "Restart…", "—", "End session…"]
    );
    assert_eq!(run_item(&rt, "Restart…"), "run-menu-item2");
    assert!(!disabled(&rt, "run-menu-item2"));
}

/// A pick in the run menu closes it and goes through `State::press`: Pause goes at once, and
/// Stop…, Restart… and End session… open their confirmation and send nothing.
#[test]
fn a_pick_in_the_run_menu_goes_through_the_session_and_closes_the_menu() {
    let mut rt = runtime(live);
    click(&mut rt, "run-indicator");
    let key = run_item(&rt, "Pause");
    click(&mut rt, &key);
    assert!(
        !keys(&rt).iter().any(|k| k == "run-menu-menu"),
        "a pick closes the menu"
    );
    assert_eq!(rt.state.page.tool, None);
    let pending: Vec<&str> = rt
        .state
        .session
        .pending()
        .iter()
        .map(|p| p.press.operation())
        .collect();
    assert_eq!(pending, ["pause"], "the pause goes through the session");
    for (label, confirm) in [
        ("Stop…", "Stop"),
        ("Restart…", "Restart"),
        ("End session…", "End session"),
    ] {
        click(&mut rt, "run-indicator");
        let key = run_item(&rt, label);
        click(&mut rt, &key);
        assert!(
            matches!(&rt.state.dialog, Dialog::Confirm(c) if c.confirm_label == confirm),
            "{label} opens its confirmation: {:?}",
            rt.state.dialog
        );
        assert!(!keys(&rt).iter().any(|k| k == "run-menu-menu"));
        click(&mut rt, "dialog-cancel");
        assert_eq!(rt.state.session.pending().len(), 1, "{label} sent nothing");
    }
}
