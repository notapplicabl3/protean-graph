//! The chat threads driven through `rune::Runtime`: the header and its presses, the list with
//! its groups and one mark for each row, a row's press and the arrows with Return, a draft that
//! sends nothing, the notice with Undo, the tab of before without `chat_threads`, and each
//! thread's own draft and scroll place.

use super::*;
use crate::scenes::tests::{click, disabled, keys, runtime, runtime_at, settle};
use crate::state::TRANSCRIPT;
use console::lobby::LobbyEffect;
use rune::{Key, KeyEvent, Mods, Runtime};

fn has(rt: &Runtime<State>, key: &str) -> bool {
    keys(rt).iter().any(|k| k == key)
}

/// The label, else the text, of the element keyed `key`.
fn label(rt: &Runtime<State>, key: &str) -> String {
    let e = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key}"));
    e.label.or(e.text).unwrap_or_default()
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt);
}

fn open(rt: &Runtime<State>) -> String {
    rt.state.chat_key().expect("the tab").thread.to_string()
}

/// The transcript reads that the state asked the lobby for, by thread.
fn reads(rt: &Runtime<State>) -> Vec<String> {
    rt.state
        .lobby_queued
        .iter()
        .filter_map(|e| match e {
            LobbyEffect::FetchChat { key, .. } => Some(key.thread.to_string()),
            _ => None,
        })
        .collect()
}

#[test]
fn the_header_names_the_open_thread_and_holds_new_chat_and_the_menu() {
    let rt = runtime(chat_threads);
    assert_eq!(open(&rt), "main");
    assert_eq!(
        label(&rt, "chat-thread-title"),
        "What the first explore found"
    );
    assert!(has(&rt, "chat-new") && has(&rt, "chat-thread-menu"));
    assert!(!has(&rt, "chat-thread-list"), "the list is closed");
    // The open thread's turns show under it.
    assert!(has(&rt, "chat-turn-7"));
    assert!(
        has(&rt, "chat-thread-main"),
        "the transcript is keyed by its thread"
    );
}

#[test]
fn the_title_opens_the_list_and_never_renames() {
    let mut rt = runtime(chat_threads);
    click(&mut rt, "chat-thread-title");
    assert!(rt.state.chat.threads.list_open);
    assert!(has(&rt, "chat-thread-list"));
    assert!(
        rt.state.chat.threads.renaming.is_none(),
        "a press on a title never renames"
    );
    // Escape closes it, and the panel stays.
    press(&mut rt, Key::Escape);
    assert!(!rt.state.chat.threads.list_open);
    assert!(has(&rt, "panel-chat"));
}

#[test]
fn the_list_has_its_groups_and_one_mark_of_its_own_shape_for_each_row() {
    let rt = runtime(chat_threads_open);
    for group in ["chat-threads-group-pinned", "chat-threads-group-recent"] {
        assert!(has(&rt, group), "{group}");
    }
    let rows: Vec<String> = keys(&rt)
        .into_iter()
        .filter(|k| k.starts_with("chat-thread-") && k.ends_with("-row"))
        .collect();
    assert_eq!(
        rows,
        [
            format!("chat-thread-{NOTE}-row"),
            format!("chat-thread-{RETRY}-row"),
            "chat-thread-main-row".to_string(),
            format!("chat-thread-{TEST_LOG}-row"),
            format!("chat-thread-{SLOW}-row"),
        ]
    );
    assert_eq!(
        label(&rt, &format!("chat-thread-{RETRY}-mark")),
        "A reply streams"
    );
    assert_eq!(
        label(&rt, &format!("chat-thread-{TEST_LOG}-mark")),
        "Unread reply"
    );
    assert_eq!(label(&rt, &format!("chat-thread-{SLOW}-mark")), "Error");
    assert!(
        !has(&rt, "chat-thread-main-mark"),
        "an idle row has no mark"
    );
    assert!(!has(&rt, &format!("chat-thread-{NOTE}-mark")));
    // A row says its title, its time and its mark.
    assert_eq!(
        label(&rt, &format!("chat-thread-{TEST_LOG}-row")),
        "Summarize the test log, 08:51, Unread reply"
    );
    // The Archived row at the foot opens the two archived threads.
    assert!(has(&rt, "chat-threads-archived"));
    assert!(!has(&rt, "chat-threads-archived-list"));
}

#[test]
fn a_press_on_a_row_opens_its_thread_and_clears_its_dot() {
    let mut rt = runtime(chat_threads_open);
    rt.state.lobby_queued.clear();
    click(&mut rt, &format!("chat-thread-{TEST_LOG}-row"));
    assert_eq!(open(&rt), TEST_LOG);
    assert!(!rt.state.chat.threads.list_open, "the list closes");
    assert_eq!(reads(&rt), [TEST_LOG], "its transcript is read");
    let key = thread(&rt.state, TEST_LOG).expect("a key");
    assert_eq!(rt.state.lobby.thread_mark(&key), None, "the dot cleared");
    assert!(has(&rt, &format!("chat-thread-{TEST_LOG}")));
}

#[test]
fn in_the_list_the_arrows_move_and_return_opens() {
    let mut rt = runtime(chat_threads_open);
    rt.state.lobby_queued.clear();
    let focused = |rt: &Runtime<State>| -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter(|e| e.focused)
            .filter_map(|e| e.key)
            .collect()
    };
    // The open list holds the focus, on the open row.
    assert_eq!(focused(&rt), ["chat-thread-main-row"]);
    press(&mut rt, Key::Down);
    assert_eq!(focused(&rt), [format!("chat-thread-{TEST_LOG}-row")]);
    press(&mut rt, Key::Enter);
    assert_eq!(
        open(&rt),
        TEST_LOG,
        "Down moved to the next row, Return opened it"
    );
}

#[test]
fn new_chat_opens_a_draft_that_reads_and_sends_nothing() {
    let mut rt = runtime(chat_threads);
    rt.state.lobby_queued.clear();
    click(&mut rt, "chat-new");
    let draft = rt.state.chat_key().expect("the tab");
    assert_ne!(draft.thread.to_string(), "main");
    assert!(rt.state.lobby.is_draft(&draft));
    assert_eq!(label(&rt, "chat-thread-title"), "New chat");
    assert!(
        rt.state.chat.draft(&draft).focused,
        "the composer has the focus"
    );
    assert!(
        rt.state.lobby_queued.is_empty(),
        "no call: {:?}",
        rt.state.lobby_queued
    );
    assert!(has(&rt, "chat-scope"), "the empty state");
    // New chat again on the empty draft only keeps the focus.
    click(&mut rt, "chat-new");
    assert_eq!(rt.state.chat_key(), Some(draft.clone()));
    assert!(rt.state.lobby_queued.is_empty());
}

#[test]
fn the_draft_scene_has_no_row_for_its_draft_and_asked_for_nothing() {
    let rt = runtime(chat_thread_draft);
    let draft = rt.state.chat_key().expect("the tab");
    assert!(rt.state.lobby.is_draft(&draft));
    assert!(reads(&rt).is_empty());
    let home = console::chat_key::ChatHome::Session(rt.state.page_task().unwrap());
    let list = rt.state.lobby.thread_list(&home);
    assert!(list.shown().all(|r| r.key != draft));
    assert!(disabled(&rt, "chat-thread-menu"));
}

#[test]
fn the_notice_says_chat_archived_and_undo_unarchives() {
    let mut rt = runtime(chat_thread_archived);
    assert!(has(&rt, "chat-thread-notice"));
    let (x, y) = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some("Undo"))
        .map(|e| (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0))
        .expect("the Undo press");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    let undone = rt.state.lobby_queued.iter().any(|e| {
        matches!(e, LobbyEffect::ThreadMeta { key, change, .. }
            if key.thread.as_str() == SLOW && change.archived == Some(false))
    });
    assert!(undone, "{:?}", rt.state.lobby_queued);
}

#[test]
fn the_menu_renames_in_place_with_the_title_selected() {
    let mut rt = runtime(chat_threads);
    click(&mut rt, "chat-thread-menu");
    let rename = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some("Rename"))
        .map(|e| (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0))
        .expect("the Rename item");
    rt.pointer_down(rename.0, rename.1);
    rt.pointer_up(rename.0, rename.1);
    settle(&mut rt);
    assert!(has(&rt, "chat-thread-rename"));
    for c in "Grader".chars() {
        rt.key(KeyEvent {
            key: Key::Text(c.to_string()),
            mods: Mods::default(),
        });
    }
    press(&mut rt, Key::Enter);
    let renamed = rt.state.lobby_queued.iter().any(|e| {
        matches!(e, LobbyEffect::ThreadMeta { key, change, .. }
            if key.thread.is_main() && change.title.as_deref() == Some("Grader"))
    });
    assert!(renamed, "{:?}", rt.state.lobby_queued);
    assert!(!has(&rt, "chat-thread-rename"));
}

#[test]
fn without_chat_threads_the_tab_is_the_tab_of_before() {
    let rt = runtime(chat_threads_unserved);
    for gone in [
        "chat-threads-head",
        "chat-new",
        "chat-thread-title",
        "chat-thread-menu",
    ] {
        assert!(!has(&rt, gone), "{gone}");
    }
    assert_eq!(open(&rt), "main");
    assert!(has(&rt, "chat-turn-7"));
    assert_eq!(label(&rt, "chat-spend"), "$0.64 of $3 chat");
}

#[test]
fn each_thread_keeps_its_draft_and_its_scroll_place() {
    let mut rt = runtime_at(chat_threads, (720.0, 520.0));
    let main = rt.state.chat_key().expect("the tab");
    // The reader scrolls the transcript of main up, and types a draft.
    rt.update_if(|_, tx| {
        tx.scroll_to_y(TRANSCRIPT, 0.0);
        true
    });
    settle(&mut rt);
    assert!(!rt.state.chat.at_bottom(&main));
    let top = rt.find("chat-turn-0").expect("the first turn shows").1;
    rt.state.chat.draft_mut(&main).text = "A question for later".to_string();
    // Another thread opens: its own empty draft, its own transcript at its end.
    let other = thread(&rt.state, NOTE).expect("a key");
    rt.update_if(|s, tx| {
        s.open_thread(&other, tx);
        true
    });
    settle(&mut rt);
    assert_eq!(rt.state.chat.draft(&other).text, "");
    assert!(has(&rt, &format!("chat-thread-{NOTE}")));
    // main again: its draft, and the place where the reader left it.
    let back = main.clone();
    rt.update_if(|s, tx| {
        s.open_thread(&back, tx);
        true
    });
    settle(&mut rt);
    assert_eq!(rt.state.chat.draft(&main).text, "A question for later");
    assert!(!rt.state.chat.at_bottom(&main));
    let again = rt
        .find("chat-turn-0")
        .expect("the first turn shows again")
        .1;
    assert!(
        (again - top).abs() < 2.0,
        "the place holds: {top} then {again}"
    );
}

#[test]
fn each_thread_control_has_its_element() {
    let open = runtime(chat_threads_open);
    let archived = runtime(chat_thread_archived);
    let mut renaming = runtime(chat_threads);
    renaming.update_if(|s, _| {
        if let Some(key) = s.chat_key() {
            s.start_thread_rename(&key);
        }
        true
    });
    settle(&mut renaming);
    for control in crate::views::panel::THREAD_CONTROLS {
        let shown = [&open, &archived, &renaming]
            .iter()
            .any(|rt| has(rt, control));
        assert!(shown, "{control} has no element in the thread scenes");
    }
}
