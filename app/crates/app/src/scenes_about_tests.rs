//! The question chats driven through `rune::Runtime`: the gate on `chat_about`, the three ways to
//! open and close the panel, its open state for each chat, the line and the empty state, two
//! composers that never send to each other and stream at one time, the dot, the Chat sidebar
//! that lists no question chat, a draft with no panel, the side composer with no attach press,
//! and the divider that drags the width in its bounds while the column is never covered.

use super::*;
use crate::menus::{self, ABOUT_ITEM, ABOUT_KEY};
use crate::scenes::modes::{SORTING, mode_chat};
use crate::scenes::tests::{click, find, keys, runtime, settle};
use console::chat_key::ChatKey;
use console::lobby::LobbyEffect;
use console::models::files::FILES_CAPABILITY;
use console::record::about as words;
use console::record::panel::SidePanel;
use rune::{Key, KeyEvent, Mods, Runtime};

fn has(rt: &Runtime<State>, key: &str) -> bool {
    keys(rt).iter().any(|k| k == key)
}

/// The element keyed `key`: its label, else its text, and its help.
fn read(rt: &Runtime<State>, key: &str) -> (String, String) {
    let e = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key}"));
    (
        e.label.or(e.text).unwrap_or_default(),
        e.help.unwrap_or_default(),
    )
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .map(|e| e.rect)
        .unwrap_or_else(|| panic!("no element keyed {key}"))
}

/// The Chat page on the lecture's chat over a lobby that serves question chats; the panel closed.
fn served_page(s: &mut State) {
    home_over(s, &served());
    open_over(s, LECTURE);
    s.lobby_queued.clear();
}

/// The same with the lobby's `files` too: the chat's composer takes files.
fn served_files(s: &mut State) {
    let mut capabilities = served();
    capabilities.push(FILES_CAPABILITY);
    home_over(s, &capabilities);
    open_over(s, LECTURE);
    s.lobby_queued.clear();
}

/// Each read that the state asked for lands, with the fixture's question chats.
fn land(rt: &mut Runtime<State>) {
    rt.update(|s, _| answer(s, &about_index()));
    settle(rt);
}

/// ⌥⌘0 through the window's key handler: whether it took the key.
fn option_command_0(rt: &mut Runtime<State>) -> bool {
    let ev = KeyEvent {
        key: Key::Command('0'),
        mods: Mods {
            cmd: true,
            logo: true,
            alt: true,
            ..Mods::default()
        },
    };
    let mut took = false;
    rt.update(|s, tx| took = crate::keys::on_key(s, &ev, tx));
    settle(rt);
    took
}

/// The placeholder of the field inside the element keyed `key`, as assistive technology reads it.
fn placeholder(rt: &Runtime<State>, key: &str) -> String {
    fn first(v: &serde_json::Value) -> Option<String> {
        if let Some(words) = v["placeholder"].as_str() {
            return Some(words.to_string());
        }
        v["children"].as_array()?.iter().find_map(first)
    }
    let tree = rt.accessibility_json();
    find(&tree, key).and_then(first).unwrap_or_default()
}

fn item(rt: &Runtime<State>) -> Option<menus::Item> {
    menus::find(&menus::entries(&rt.state), ABOUT_ITEM)
}

fn type_in(rt: &mut Runtime<State>, words: &str) {
    for c in words.chars() {
        rt.key(KeyEvent {
            key: Key::Text(c.to_string()),
            mods: Mods::default(),
        });
    }
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    settle(rt);
}

/// The questions that the state asked the lobby to send, with their conversations.
fn asked(rt: &Runtime<State>) -> Vec<(ChatKey, String)> {
    rt.state
        .lobby_queued
        .iter()
        .filter_map(|e| match e {
            LobbyEffect::ChatStream { key, text, .. } | LobbyEffect::Chat { key, text, .. } => {
                Some((key.clone(), text.clone()))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn a_lobby_without_chat_about_shows_no_press_no_menu_item_and_no_key() {
    let mut rt = runtime(mode_chat);
    assert!(rt.state.lobby.home_page().key().is_some(), "a chat shows");
    assert!(!has(&rt, "chat-page-about"), "no press");
    assert!(item(&rt).is_none(), "no menu item");
    assert!(!option_command_0(&mut rt), "the key does nothing");
    assert!(!has(&rt, "chat-about"), "no panel");
    // With `chat_about`, each of the three is there.
    let rt = runtime(served_page);
    assert!(has(&rt, "chat-page-about"));
    let item = item(&rt).expect("the item");
    assert_eq!(
        (item.title.as_str(), item.key, item.enabled),
        ("Show Question Chats", Some(ABOUT_KEY), true)
    );
    // No other item of the menus has the key.
    let taken = menus::entries(&rt.state)
        .iter()
        .filter(|e| matches!(e, menus::Entry::Item(i) if i.key == Some(ABOUT_KEY)))
        .count();
    assert_eq!(taken, 1);
}

#[test]
fn the_panel_opens_and_closes_by_the_press_the_menu_item_and_the_key() {
    let mut rt = runtime(served_page);
    let (_, help) = read(&rt, "chat-page-about");
    assert_eq!(help, words::press_help(false, false));
    assert!(help.ends_with(words::KEY), "the tooltip has the key");
    click(&mut rt, "chat-page-about");
    land(&mut rt);
    assert!(has(&rt, "chat-about") && has(&rt, "about-composer"));
    assert_eq!(item(&rt).expect("the item").title, "Hide Question Chats");
    assert_eq!(
        read(&rt, "chat-page-about").1,
        words::press_help(true, false)
    );
    click(&mut rt, "chat-page-about");
    assert!(!has(&rt, "chat-about"), "the press closes it");
    let action = item(&rt).expect("the item").action;
    rt.update(action);
    settle(&mut rt);
    assert!(has(&rt, "chat-about"), "the menu item opens it");
    rt.update(action);
    settle(&mut rt);
    assert!(!has(&rt, "chat-about"), "the menu item closes it");
    assert!(option_command_0(&mut rt));
    assert!(has(&rt, "chat-about"), "the key opens it");
    assert!(option_command_0(&mut rt));
    assert!(!has(&rt, "chat-about"), "the key closes it");
}

#[test]
fn the_open_state_stays_for_each_chat() {
    let mut rt = runtime(served_page);
    click(&mut rt, "chat-page-about");
    land(&mut rt);
    assert!(has(&rt, "chat-about"));
    // Another chat of the sidebar: its panel is closed.
    click(&mut rt, &format!("chat-thread-{SORTING}-row"));
    land(&mut rt);
    assert!(!has(&rt, "chat-about"), "the panel is the lecture's");
    assert!(has(&rt, "chat-page-about"));
    // Back to the lecture: its panel is open again, on the same question chat.
    click(&mut rt, &format!("chat-thread-{LECTURE}-row"));
    land(&mut rt);
    assert!(has(&rt, "chat-about"));
    assert_eq!(
        read(&rt, "about-thread-title").0,
        "Which point is the hardest"
    );
}

#[test]
fn the_panel_says_what_it_reads_and_its_empty_state() {
    let rt = runtime(chat_about_empty);
    assert_eq!(
        read(&rt, "about-subject").0,
        "Questions about: Fourier series check"
    );
    assert_eq!(read(&rt, "about-empty-line").0, words::EMPTY);
    let rt = runtime(chat_about_open);
    assert_eq!(
        read(&rt, "about-subject").0,
        "Questions about: Summarize the lecture notes"
    );
    assert!(has(&rt, "about-turn-3"), "the two exchanges show");
    assert!(!has(&rt, "about-empty-line"));
}

#[test]
fn a_send_from_one_composer_never_goes_to_the_other() {
    let mut rt = runtime(chat_about_open);
    let side = rt
        .state
        .lobby
        .open_key(&ChatHome::about(&home_key(LECTURE)));
    let main = home_key(LECTURE);
    rt.state.lobby_queued.clear();
    click(&mut rt, "about-composer");
    type_in(&mut rt, "Why is the third point hard?");
    assert_eq!(
        asked(&rt),
        [(side.clone(), "Why is the third point hard?".to_string())]
    );
    assert!(
        rt.state.chat.draft(&main).text.is_empty(),
        "the chat's field is empty"
    );
    rt.state.lobby_queued.clear();
    click(&mut rt, "chat-composer");
    type_in(&mut rt, "Add a fourth point.");
    assert_eq!(
        asked(&rt),
        [(main.clone(), "Add a fourth point.".to_string())]
    );
    assert!(rt.state.chat.draft(&side).text.is_empty());
    // Each composer's own words.
    assert_eq!(placeholder(&rt, "about-composer"), words::PLACEHOLDER);
    assert_eq!(
        placeholder(&rt, "chat-composer"),
        console::record::modes::PLACEHOLDER
    );
    // No control of the panel sends to the chat: no thought row, no press of the chat's.
    for gone in ["about-send-thought-1", "chat-send-thought-1"] {
        assert!(!has(&rt, gone), "{gone}");
    }
}

#[test]
fn both_composers_can_ask_while_the_other_streams() {
    let mut rt = runtime(chat_about_open);
    let side = rt
        .state
        .lobby
        .open_key(&ChatHome::about(&home_key(LECTURE)));
    click(&mut rt, "chat-composer");
    type_in(&mut rt, "Add a fourth point.");
    click(&mut rt, "about-composer");
    type_in(&mut rt, "Why is the third point hard?");
    let main = home_key(LECTURE);
    let streaming = |key: &ChatKey| {
        rt.state
            .lobby
            .chat_state(key)
            .is_some_and(|c| c.is_asking())
    };
    assert!(
        streaming(&main) && streaming(&side),
        "both wait at one time"
    );
    assert!(has(&rt, "chat-waiting") && has(&rt, "about-waiting"));
}

#[test]
fn a_reply_that_lands_while_the_panel_is_closed_puts_a_dot_on_the_press() {
    let mut rt = runtime(chat_about_dot);
    assert!(has(&rt, "chat-page-about-dot"));
    let (label, help) = read(&rt, "chat-page-about");
    assert!(label.contains(words::UNREAD), "{label}");
    assert_eq!(help, words::press_help(false, true));
    click(&mut rt, "chat-page-about");
    land(&mut rt);
    assert!(
        !has(&rt, "chat-page-about-dot"),
        "the panel shows the reply"
    );
    assert!(!rt.state.lobby.about_unread(&home_key(LECTURE)));
    // A chat with no unread question chat has no dot.
    let rt = runtime(chat_about_open);
    assert!(!has(&rt, "chat-page-about-dot"));
}

#[test]
fn the_chat_sidebar_lists_no_question_chat() {
    let rt = runtime(chat_about_list);
    let rows: Vec<String> = keys(&rt)
        .into_iter()
        .filter(|k| k.ends_with("-row") && k.contains("-thread-"))
        .collect();
    let questions = about_index();
    for listed in &questions.threads {
        assert!(
            !rows.contains(&format!("chat-thread-{}-row", listed.id)),
            "{} is in the sidebar",
            listed.id
        );
    }
    // The panel's list holds them, the archived one under its row.
    for listed in &questions.threads {
        assert!(rows.contains(&format!("about-thread-{}-row", listed.id)));
    }
    assert!(rows.contains(&format!("chat-thread-{LECTURE}-row")));
}

#[test]
fn a_draft_chat_has_no_press_and_no_panel() {
    let mut rt = runtime(chat_about_open);
    click(&mut rt, "chat-home-new");
    let draft = rt.state.chat_key().expect("the draft");
    assert!(rt.state.lobby.is_draft(&draft));
    assert!(!has(&rt, "chat-page-about") && !has(&rt, "chat-about"));
    assert!(!item(&rt).expect("the item").enabled, "the item is off");
    assert!(!option_command_0(&mut rt));
    assert!(!rt.state.chat.about.is_open(&draft));
}

#[test]
fn the_side_composer_has_no_attach_press_and_the_chats_has() {
    let mut rt = runtime(served_files);
    click(&mut rt, "chat-page-about");
    land(&mut rt);
    assert!(has(&rt, "about-composer"));
    let attach: Vec<[f32; 4]> = rt
        .elements()
        .into_iter()
        .filter(|e| e.key.as_deref() == Some("chat-attach"))
        .map(|e| e.rect)
        .collect();
    assert_eq!(attach.len(), 1, "one attach press: the chat's");
    let panel = rect(&rt, "chat-about");
    assert!(attach[0][0] < panel[0], "the press is in the column");
    assert!(
        !keys(&rt)
            .iter()
            .any(|k| k.starts_with("about-") && k.contains("attach"))
    );
}

#[test]
fn the_divider_drags_the_width_in_its_bounds_and_nothing_covers_the_column() {
    let mut rt = runtime(chat_about_open);
    let column = rect(&rt, "chat-page");
    let panel = rect(&rt, "chat-about");
    assert!(
        column[0] + column[2] <= panel[0],
        "the column ends where the panel starts"
    );
    assert_eq!(panel[2], SidePanel::DEFAULT_WIDTH as f32);
    let drag = |rt: &mut Runtime<State>, by: f32| {
        let (x, y) = rt.find("chat-about-divider").expect("the divider");
        rt.pointer_down(x, y);
        rt.pointer_move(x + by / 2.0, y);
        rt.pointer_move(x + by, y);
        rt.pointer_up(x + by, y);
        settle(rt);
    };
    // A drag to the left makes the panel wider.
    drag(&mut rt, -40.0);
    assert_eq!(rt.state.chat.about.width(), 460.0);
    assert_eq!(rect(&rt, "chat-about")[2], 460.0);
    // Past the most width, the width stops there; in this pane the column keeps its least width.
    drag(&mut rt, -400.0);
    assert_eq!(rt.state.chat.about.width(), SidePanel::MAX_WIDTH);
    let (column, panel) = (rect(&rt, "chat-page"), rect(&rt, "chat-about"));
    assert!(
        column[0] + column[2] <= panel[0],
        "nothing covers the column"
    );
    assert!(
        column[2] >= SidePanel::COLUMN_MIN as f32 - 1.0,
        "{column:?}"
    );
    // A drag to the right stops at the least width.
    drag(&mut rt, 600.0);
    assert_eq!(rt.state.chat.about.width(), SidePanel::MIN_WIDTH);
    assert_eq!(rect(&rt, "chat-about")[2], SidePanel::MIN_WIDTH as f32);
}

#[test]
fn each_control_of_the_question_chats_has_its_element() {
    let (open, dot) = (runtime(chat_about_open), runtime(chat_about_dot));
    for control in crate::views::chat_about::CONTROLS {
        assert!(
            has(&open, control) || has(&dot, control),
            "{control} is in no scene of the question chats"
        );
    }
    assert!(item(&open).is_some_and(|i| i.id == ABOUT_ITEM));
}

#[test]
fn the_side_composer_stands_on_the_same_foot_as_the_page_composer() {
    let rt = runtime(chat_about_open);
    let (page, side) = (
        rect(&rt, "chat-composer-row"),
        rect(&rt, "about-composer-row"),
    );
    let foot = |r: [f32; 4]| r[1] + r[3];
    assert!(
        (foot(page) - foot(side)).abs() < 0.5,
        "the feet of the two composers align: the page's at {}, the side panel's at {}",
        foot(page),
        foot(side)
    );
}
