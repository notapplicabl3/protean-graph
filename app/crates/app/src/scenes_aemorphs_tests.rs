//! The aemorphs of Chat mode driven through `rune::Runtime`: the gate, the group and its order,
//! the open state of each aemorph across a restart, a chat that shows only under its aemorph, the
//! three paths to a new chat and its first send, the draft's name line, the page's frame, Rename,
//! Pin and Archive with Undo, the search row, the three keys, the closed composer of a chat of an
//! archived aemorph, and the question chats of a chat of an aemorph.

use super::*;
use crate::scenes::modes::{chat_page_empty, mode_chat};
use crate::scenes::tests::{click, find, keys, runtime, settle};
use crate::settings;
use console::lobby::{ChatPlace, HomePage, LobbyEffect, MetaItem};
use console::modes::AppMode;
use console::record::aemorph as words;
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};

fn has(rt: &Runtime<State>, key: &str) -> bool {
    keys(rt).iter().any(|k| k == key)
}

/// A runtime over a state that a test made.
fn runtime_of(state: State) -> Runtime<State> {
    let env = rune::Env {
        system_dark: true,
        scale: 2.0,
    };
    let mut rt = Runtime::new(state, crate::views::view, crate::SIZE, env);
    rt.frame(0.0);
    settle(&mut rt);
    rt
}

/// The states of the node keyed `key`, as assistive technology reads them.
fn states(rt: &Runtime<State>, key: &str) -> Vec<String> {
    let tree = rt.accessibility_json();
    let node = find(&tree, key).unwrap_or_else(|| panic!("no node keyed {key}"));
    let states = node["states"].as_array().cloned().unwrap_or_default();
    states
        .iter()
        .filter_map(|s| s.as_str().map(str::to_string))
        .collect()
}

/// The element keyed `key` whose path holds `inside`.
fn element(rt: &Runtime<State>, inside: &str, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.path.contains(inside) && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no {key} in {inside}"))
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

/// A press in the middle of the element keyed `key` inside `inside`.
fn press_in(rt: &mut Runtime<State>, inside: &str, key: &str) {
    let rect = element(rt, inside, key).rect;
    let (x, y) = (rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn arrow(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt);
}

/// The paths of the focused elements.
fn focused(rt: &Runtime<State>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| e.focused)
        .map(|e| e.path)
        .collect()
}

/// ⌘N through the window's key handler.
fn command_n(rt: &mut Runtime<State>) {
    let ev = KeyEvent {
        key: Key::Command('n'),
        mods: Mods {
            cmd: true,
            logo: true,
            ..Mods::default()
        },
    };
    rt.update(move |s, tx| {
        crate::keys::on_key(s, &ev, tx);
    });
    settle(rt);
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

/// The vertical places of the aemorphs' rows, top to bottom, by id.
fn order(rt: &Runtime<State>) -> Vec<String> {
    let mut rows: Vec<(f32, String)> = rt
        .elements()
        .into_iter()
        .filter_map(|e| {
            let key = e.key?;
            let id = key
                .strip_prefix("aemorph-")?
                .strip_suffix("-row")?
                .to_string();
            (id.len() == 16).then_some((e.rect[1], id))
        })
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|(_, id)| id).collect()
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

/// The meta writes of aemorphs that the state asked for.
fn writes(rt: &Runtime<State>) -> Vec<(String, console::wire::AemorphChange)> {
    rt.state
        .lobby_queued
        .iter()
        .filter_map(|e| match e {
            LobbyEffect::Aemorphs(AemorphEffect::Meta {
                aemorph, change, ..
            }) => Some((aemorph.clone(), change.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_lobby_without_aemorphs_shows_no_group_and_asks_for_none() {
    let rt = runtime(mode_chat);
    for key in [
        "chat-threads-group-aemorphs",
        "aemorph-row",
        "aemorph-found",
    ] {
        assert!(!has(&rt, key), "{key}");
    }
    assert!(
        !rt.state
            .lobby_queued
            .iter()
            .any(|e| matches!(e, LobbyEffect::Aemorphs(_))),
        "no read of aemorphs"
    );
    assert_eq!(rt.state.lobby.chat_place(), ChatPlace::Home);
}

#[test]
fn the_group_sits_between_pinned_and_the_loose_chats_with_a_pinned_aemorph_at_its_top() {
    let rt = runtime(aemorph_sidebar);
    let y = |key: &str| rt.find(key).unwrap_or_else(|| panic!("{key}")).1;
    let pinned = y("chat-threads-group-pinned");
    let group = y("chat-threads-group-aemorphs");
    let recent = y("chat-threads-group-recent");
    assert!(
        pinned < group && group < recent,
        "{pinned} {group} {recent}"
    );
    assert_eq!(order(&rt), [THESIS, CALCULUS, SPANISH]);
    assert!(y(&format!("aemorph-{SPANISH}-row")) < recent);
    // Each aemorph row has the symbol's disclosure mark; a chat row has none.
    let row = element(&rt, &format!("aemorph-{CALCULUS}-row"), "aemorph-row");
    assert!(
        row.label
            .as_deref()
            .is_some_and(|l| l.contains("Calculus II, aemorph"))
    );
    assert!(
        !rt.elements()
            .iter()
            .any(|e| e.path.contains(&format!("chat-thread-{RATIO}"))
                && e.key.as_deref() == Some("aemorph-disclosure")),
        "a chat row has no disclosure mark"
    );
}

#[test]
fn a_chat_of_an_aemorph_shows_only_under_its_aemorph() {
    let rt = runtime(aemorph_sidebar);
    let rows: Vec<ElementInfo> = rt
        .elements()
        .into_iter()
        .filter(|e| e.key.as_deref() == Some(&format!("chat-thread-{RATIO}-row")))
        .collect();
    assert_eq!(rows.len(), 1, "one row");
    assert!(rows[0].path.contains(&format!("aemorph-{CALCULUS}")));
    // The chat home's list holds none of them.
    let home = rt.state.lobby.thread_list(&ChatHome::Home);
    assert!(home.shown().all(|r| r.key.home == ChatHome::Home));
    // Spanish B1 is closed: its chats do not show.
    assert!(!has(&rt, "chat-thread-c8e1a2b3d4f50004-row"));
}

#[test]
fn the_mark_opens_and_closes_an_aemorph_and_the_modes_file_keeps_it_across_a_restart() {
    let folder = std::env::temp_dir().join(format!("protean-rune-aemorphs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let mut state = State::unresolved();
    aemorph_sidebar(&mut state);
    state.shell.folder = Some(folder.clone());
    let mut rt = runtime_of(state);
    let spanish = format!("aemorph-{SPANISH}-row");
    press_in(&mut rt, &spanish, "aemorph-disclosure");
    assert!(rt.state.aemorphs.open.is_open(SPANISH));
    assert!(
        has(&rt, "chat-thread-c8e1a2b3d4f50004-row"),
        "its chats show"
    );
    assert_eq!(
        rt.state.lobby.chat_place(),
        ChatPlace::Home,
        "the mark opens no page"
    );
    press_in(
        &mut rt,
        &format!("aemorph-{CALCULUS}-row"),
        "aemorph-disclosure",
    );
    assert!(!rt.state.aemorphs.open.is_open(CALCULUS));
    assert!(!has(&rt, &format!("chat-thread-{RATIO}-row")));
    let text = std::fs::read_to_string(folder.join(settings::MODES_FILE)).expect("the file");
    assert!(text.contains(&format!("open {SPANISH}\n")), "{text}");
    assert!(!text.contains(CALCULUS), "{text}");
    // The next launch opens the same aemorphs.
    let next = State::unresolved().with_prefs(Some(folder.clone()));
    assert!(next.aemorphs.open.is_open(SPANISH));
    assert!(!next.aemorphs.open.is_open(CALCULUS));
    assert_eq!(next.mode(), AppMode::Chat);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_press_on_the_name_opens_the_page_and_a_chat_row_opens_the_chat_under_its_aemorph() {
    let mut rt = runtime(aemorph_sidebar);
    press_in(&mut rt, &format!("aemorph-{SPANISH}-row"), "aemorph-row");
    assert_eq!(
        rt.state.lobby.home_page(),
        HomePage::Aemorph(SPANISH.into())
    );
    assert!(has(&rt, "aemorph-page"));
    assert!(
        !rt.state.aemorphs.open.is_open(SPANISH),
        "the name opens no chats"
    );
    click(&mut rt, &format!("chat-thread-{RATIO}-row"));
    assert_eq!(
        rt.state.lobby.home_page(),
        HomePage::Conversation(chat_of(CALCULUS, RATIO))
    );
    assert_eq!(rt.state.route, Route::Chat);
}

#[test]
fn the_title_bar_of_a_chat_names_its_aemorph_and_opens_its_page() {
    let mut rt = runtime(aemorph_chat);
    assert_eq!(label(&rt, "chat-page-title"), "Ratio test practice");
    assert_eq!(label(&rt, "chat-page-aemorph"), words::crumb("Calculus II"));
    let selected = element(
        &rt,
        &format!("chat-thread-{RATIO}"),
        &format!("chat-thread-{RATIO}-row"),
    );
    assert!(selected.path.contains(&format!("aemorph-{CALCULUS}")));
    click(&mut rt, "chat-page-aemorph");
    assert_eq!(
        rt.state.lobby.home_page(),
        HomePage::Aemorph(CALCULUS.into())
    );
    // A chat of the chat home has its title alone.
    let rt = runtime(aemorph_sidebar);
    assert!(!has(&rt, "chat-page-aemorph"));
}

#[test]
fn new_chat_in_an_aemorph_has_three_paths_and_its_first_send_names_the_aemorph() {
    let home = ChatHome::Aemorph(CALCULUS.to_string());
    let drafted = |rt: &Runtime<State>| match rt.state.lobby.home_page() {
        HomePage::Draft(key) if key.home == home => Some(key),
        _ => None,
    };
    // One: the press on the aemorph's row.
    let mut rt = runtime(aemorph_sidebar);
    press_in(
        &mut rt,
        &format!("aemorph-{CALCULUS}-row"),
        "aemorph-new-chat",
    );
    let key = drafted(&rt).expect("a draft of Calculus II");
    assert_eq!(
        label(&rt, "aemorph-new-chat"),
        words::new_chat("Thesis notes"),
        "each press has its label"
    );
    // Its first send names the aemorph and the new thread.
    rt.state.lobby_queued.clear();
    type_in(&mut rt, "Start with series.");
    assert_eq!(
        asked(&rt),
        [(key.clone(), "Start with series.".to_string())]
    );
    assert_eq!(key.home.wire(), [("aemorph", CALCULUS.to_string())]);
    // Two: the composer of the aemorph's page.
    let mut rt = runtime(aemorph_page);
    rt.state.lobby_queued.clear();
    click(&mut rt, "aemorph-page-composer");
    type_in(&mut rt, "What is a power series?");
    let sent = asked(&rt);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0.home, home);
    assert_eq!(sent[0].1, "What is a power series?");
    assert_eq!(
        rt.state.lobby.chat_place(),
        ChatPlace::Chat(CALCULUS.into())
    );
    assert!(rt.state.aemorphs.draft(CALCULUS).text.is_empty());
    // Three: ⌘N while the selection is in the aemorph: its page, or one of its chats.
    let mut rt = runtime(aemorph_page);
    command_n(&mut rt);
    assert!(drafted(&rt).is_some(), "⌘N on its page");
    let mut rt = runtime(aemorph_chat);
    command_n(&mut rt);
    assert!(drafted(&rt).is_some(), "⌘N on one of its chats");
    // ⌘N on a chat of the chat home is a new chat of the chat home.
    let mut rt = runtime(aemorph_sidebar);
    command_n(&mut rt);
    assert!(matches!(
        rt.state.lobby.home_page(),
        HomePage::Draft(key) if key.home == ChatHome::Home
    ));
}

#[test]
fn the_draft_shows_the_aemorphs_name_over_its_composer() {
    let rt = runtime(aemorph_draft);
    assert!(has(&rt, "aemorph-draft-name"));
    assert_eq!(
        label(&rt, "aemorph-draft-name"),
        words::draft_name_help("Calculus II")
    );
    let line = rt.find("aemorph-draft-name").expect("the line").1;
    let composer = rt.find("chat-composer").expect("the composer").1;
    assert!(line < composer, "over the composer");
    assert!(has(&rt, "aemorph-draft-line"));
    assert_eq!(label(&rt, "chat-page-title"), "New chat");
    // New chat in the sidebar is the chat home's: it shows selected for a draft of the chat home
    // only.
    let home = runtime(chat_page_empty);
    assert!(
        states(&home, "chat-home-new")
            .iter()
            .any(|s| s == "selected")
    );
    assert!(!states(&rt, "chat-home-new").iter().any(|s| s == "selected"));
    // A chat that has its first question has no name line.
    let rt = runtime(aemorph_chat);
    assert!(!has(&rt, "aemorph-draft-name"));
}

#[test]
fn the_page_has_its_frame_and_a_press_on_a_chat_opens_it() {
    let mut rt = runtime(aemorph_page);
    assert_eq!(label(&rt, "aemorph-page-title"), "Calculus II");
    for key in [
        "aemorph-page-menu",
        "aemorph-page-composer",
        "aemorph-page-chats",
    ] {
        assert!(has(&rt, key), "{key}");
    }
    let chats: Vec<String> = keys(&rt)
        .into_iter()
        .filter(|k| k.starts_with("aemorph-page-chat-"))
        .collect();
    assert_eq!(chats.len(), 3, "the chats that show, not the archived one");
    // The composer is under the title bar and over the chats; no section of leg C3 shows.
    let composer = rt.find("aemorph-page-composer").expect("composer").1;
    assert!(composer < rt.find("aemorph-page-chats").expect("chats").1);
    for gone in ["Instructions", "Memory", "Changes"] {
        assert!(
            !rt.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some(gone))
        );
    }
    click(&mut rt, &format!("aemorph-page-chat-{FINAL}"));
    assert_eq!(
        rt.state.lobby.home_page(),
        HomePage::Conversation(chat_of(CALCULUS, FINAL))
    );
}

#[test]
fn rename_pin_and_archive_go_from_the_rows_menu_and_the_pages_and_undo_unarchives() {
    let mut rt = runtime(aemorph_sidebar);
    rt.state.lobby_queued.clear();
    // Pin from the row's menu.
    let calculus = format!("aemorph-{CALCULUS}-row");
    press_in(&mut rt, &calculus, "aemorph-row-more");
    assert!(rt.state.aemorphs.menu.is_some(), "the row's menu opens");
    assert_eq!(
        rt.state.lobby.aemorph_items(CALCULUS),
        [MetaItem::Rename, MetaItem::Pin, MetaItem::Archive]
    );
    click(&mut rt, &format!("aemorph-row-more-items-{CALCULUS}-item1"));
    assert!(rt.state.aemorphs.menu.is_none(), "an item closes the menu");
    let sent = writes(&rt);
    assert_eq!(sent.len(), 1);
    assert_eq!(
        (sent[0].0.as_str(), sent[0].1.pinned),
        (CALCULUS, Some(true))
    );
    // Rename in place: the field in the row, Return sends the name.
    let mut rt = runtime(aemorph_sidebar);
    rt.state.lobby_queued.clear();
    rt.update(|s, tx| s.aemorph_item(CALCULUS, MetaItem::Rename, tx));
    settle(&mut rt);
    let field = element(&rt, &calculus, "aemorph-rename");
    assert!(field.focused);
    // The name is selected: the typing takes its place.
    type_in(&mut rt, "Calculus 2");
    let sent = writes(&rt);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1.name.as_deref(), Some("Calculus 2"));
    assert!(!has(&rt, "aemorph-rename"), "the field closes");
    // Archive from the page's menu: no dialog; the notice with Undo after the answer.
    let mut rt = runtime(aemorph_page);
    rt.state.lobby_queued.clear();
    click(&mut rt, "aemorph-page-menu");
    assert!(rt.state.aemorphs.menu.is_some(), "the page's menu opens");
    rt.update(|s, tx| s.aemorph_item(CALCULUS, MetaItem::Archive, tx));
    settle(&mut rt);
    assert!(matches!(rt.state.dialog, crate::state::Dialog::Closed));
    let effect = rt.state.lobby_queued.iter().find_map(|e| match e {
        LobbyEffect::Aemorphs(AemorphEffect::Meta { id, change, .. }) => {
            Some((*id, change.clone()))
        }
        _ => None,
    });
    let (id, change) = effect.expect("the archive goes");
    assert_eq!(change.archived, Some(true));
    rt.update(move |s, _| {
        s.lobby.apply(LobbyEvent::Aemorphs(AemorphEvent::MetaSet {
            id,
            aemorph: CALCULUS.to_string(),
            result: Ok(AemorphMeta {
                name: "Calculus II".into(),
                pinned: false,
                archived: true,
            }),
        }));
    });
    settle(&mut rt);
    assert!(has(&rt, "aemorph-notice"));
    assert_eq!(label(&rt, "aemorph-notice-region"), words::AEMORPH_ARCHIVED);
    assert!(
        !order(&rt).contains(&CALCULUS.to_string()),
        "not in the group"
    );
    let group = rt.state.lobby.aemorph_group("");
    assert!(
        group.archived.iter().any(|r| r.id == CALCULUS),
        "under Archived"
    );
    assert_eq!(
        rt.state.lobby.page_closed(CALCULUS).as_deref(),
        Some(words::PAGE_CLOSED)
    );
    rt.state.lobby_queued.clear();
    rt.update(|s, tx| s.undo_aemorph_archive(tx));
    settle(&mut rt);
    let sent = writes(&rt);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1.archived, Some(false));
    assert!(!has(&rt, "aemorph-notice"));
}

#[test]
fn a_search_finds_a_chat_of_an_aemorph_and_its_row_names_the_aemorph() {
    let mut rt = runtime(aemorph_search);
    let found = element(&rt, &format!("aemorph-found-{FINAL}"), "aemorph-found");
    let label = found.label.unwrap_or_default();
    assert!(
        label.starts_with("Plan for the final exam, in Calculus II"),
        "{label}"
    );
    assert!(order(&rt).is_empty(), "no aemorph row during a search");
    assert!(has(&rt, "chat-threads-group-aemorphs"));
    press_in(&mut rt, &format!("aemorph-found-{FINAL}"), "aemorph-found");
    assert_eq!(
        rt.state.lobby.home_page(),
        HomePage::Conversation(chat_of(CALCULUS, FINAL))
    );
    assert!(
        rt.state.aemorphs.open.is_open(CALCULUS),
        "its aemorph opens"
    );
}

#[test]
fn right_opens_then_moves_to_the_first_chat_left_moves_back_and_closes_and_return_opens() {
    let mut rt = runtime(aemorph_sidebar);
    let spanish = format!("aemorph-{SPANISH}-row");
    // A press focuses the row (and opens the page); then the keys.
    press_in(&mut rt, &spanish, "aemorph-row");
    assert!(
        focused(&rt).iter().any(|p| p.contains(&spanish)),
        "{:?}",
        focused(&rt)
    );
    arrow(&mut rt, Key::Right);
    assert!(rt.state.aemorphs.open.is_open(SPANISH), "Right opens it");
    assert!(
        focused(&rt).iter().any(|p| p.contains(&spanish)),
        "the focus stays"
    );
    arrow(&mut rt, Key::Right);
    let first = "chat-thread-c8e1a2b3d4f50004";
    assert!(
        focused(&rt).iter().any(|p| p.contains(first)),
        "Right moves to its first chat: {:?}",
        focused(&rt)
    );
    arrow(&mut rt, Key::Down);
    arrow(&mut rt, Key::Left);
    assert!(
        focused(&rt).iter().any(|p| p.contains(&spanish)),
        "Left moves from its second chat to the aemorph: {:?}",
        focused(&rt)
    );
    assert!(rt.state.aemorphs.open.is_open(SPANISH));
    arrow(&mut rt, Key::Left);
    assert!(!rt.state.aemorphs.open.is_open(SPANISH), "Left closes it");
    // Return opens the row: the page moves to a chat, and Return on the aemorph's row opens its
    // page again.
    rt.update(|s, tx| s.open_thread(&chat_of(CALCULUS, RATIO), tx));
    settle(&mut rt);
    assert!(focused(&rt).iter().any(|p| p.contains(&spanish)));
    arrow(&mut rt, Key::Enter);
    assert_eq!(
        rt.state.lobby.home_page(),
        HomePage::Aemorph(SPANISH.into())
    );
}

#[test]
fn a_chat_of_an_archived_aemorph_has_its_composer_closed_with_the_reason() {
    let rt = runtime(aemorph_archived);
    assert_eq!(label(&rt, "chat-reason"), words::ARCHIVED_CLOSED);
    let key = chat_of(OLD, GARDEN);
    assert!(rt.state.lobby.chat_refusal(&key, "More?").is_some());
    assert!(has(&rt, "aemorph-notice"));
    // The aemorph is under the Archived row, with its chats.
    let row = element(&rt, &format!("aemorph-{OLD}-row"), "aemorph-row");
    assert!(row.path.contains("chat-home-archived-list"), "{}", row.path);
    assert!(has(&rt, &format!("chat-thread-{GARDEN}-row")));
}

#[test]
fn a_chat_of_an_aemorph_has_question_chats() {
    let mut rt = runtime(aemorph_chat);
    assert!(has(&rt, "chat-page-about"));
    rt.state.lobby_queued.clear();
    click(&mut rt, "chat-page-about");
    let home = ChatHome::about(&chat_of(CALCULUS, RATIO));
    assert_eq!(rt.state.about_shown(), Some(home.clone()));
    assert!(
        rt.state
            .lobby_queued
            .iter()
            .any(|e| matches!(e, LobbyEffect::FetchThreads { home: asked, .. } if *asked == home))
    );
    assert_eq!(
        home.wire(),
        [
            ("aemorph", CALCULUS.to_string()),
            ("about", RATIO.to_string())
        ]
    );
    // A draft of an aemorph has none.
    let rt = runtime(aemorph_draft);
    assert!(!has(&rt, "chat-page-about"));
}

#[test]
fn each_control_of_the_aemorphs_has_its_element() {
    let scenes = [
        runtime(aemorph_sidebar),
        runtime(aemorph_chat),
        runtime(aemorph_draft),
        runtime(aemorph_page),
        runtime(aemorph_archived),
        runtime(aemorph_search),
    ];
    let mut renaming = runtime(aemorph_sidebar);
    renaming.update(|s, _| s.start_aemorph_rename(CALCULUS));
    settle(&mut renaming);
    for control in crate::views::aemorphs::CONTROLS {
        assert!(
            scenes.iter().chain([&renaming]).any(|rt| has(rt, control)),
            "{control} is in no scene of the aemorphs"
        );
    }
}

#[test]
fn the_time_of_an_aemorphs_row_gives_way_to_its_two_presses_under_the_pointer() {
    // The operator, 2026-12-01: under the pointer, New chat was drawn over the time of the row
    // ("21:3+0"). The two presses sit over the time and the mark's place, so both give way, as
    // the mark of a chat row gives way to its More.
    let mut rt = runtime(aemorph_sidebar);
    let row = format!("aemorph-{SPANISH}-row");
    let time = |rt: &Runtime<State>| {
        rt.elements()
            .into_iter()
            .find(|e| e.path.contains(&row) && e.text.as_deref() == Some("Thu"))
            .expect("the time of the row")
    };
    let (new, more) = (
        element(&rt, &row, "aemorph-new-chat"),
        element(&rt, &row, "aemorph-row-more"),
    );
    assert_eq!(
        (new.opacity, more.opacity, time(&rt).opacity),
        (0.0, 0.0, 1.0)
    );
    // The presses lie over the time: that is why it must give way.
    let shown = time(&rt).rect;
    assert!(
        new.rect[0] < shown[0] + shown[2],
        "{:?} {shown:?}",
        new.rect
    );
    let face = element(&rt, &row, "aemorph-row").rect;
    rt.pointer_move(face[0] + face[2] / 2.0, face[1] + face[3] / 2.0);
    settle(&mut rt);
    let (new, more) = (
        element(&rt, &row, "aemorph-new-chat"),
        element(&rt, &row, "aemorph-row-more"),
    );
    assert_eq!(
        (new.opacity, more.opacity, time(&rt).opacity),
        (1.0, 1.0, 0.0)
    );
}

/// The text `words` in the row keyed `row`.
fn text_in(rt: &Runtime<State>, row: &str, words: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.path.contains(row) && e.text.as_deref() == Some(words))
        .unwrap_or_else(|| panic!("no {words} in {row}"))
}

/// The right edge of an element.
fn end(e: &ElementInfo) -> f32 {
    e.rect[0] + e.rect[2]
}

#[test]
fn a_selected_aemorphs_row_keeps_no_room_for_its_presses_and_its_time_lines_up() {
    // The operator, 2026-12-01: "some of the spacing stuff here looks weird". The selected row
    // kept New chat and More in its flow: its time ended at 139, 42 points left of each other
    // time (181), and its face at 162. A6: the presses show on hover.
    let mut rt = runtime(aemorph_page);
    let selected = format!("aemorph-{CALCULUS}-row");
    let other = format!("aemorph-{SPANISH}-row");
    assert_eq!(
        end(&text_in(&rt, &selected, "08:55")),
        end(&text_in(&rt, &other, "Thu")),
        "the selected row's time ends where each other time ends"
    );
    assert_eq!(
        end(&element(&rt, &selected, "aemorph-row")),
        end(&element(&rt, &other, "aemorph-row")),
        "its face reaches the row's end"
    );
    let shown = |rt: &Runtime<State>| {
        (
            element(rt, &selected, "aemorph-new-chat").opacity,
            element(rt, &selected, "aemorph-row-more").opacity,
            text_in(rt, &selected, "08:55").opacity,
        )
    };
    assert_eq!(shown(&rt), (0.0, 0.0, 1.0), "at rest, a row as each other");
    // Under the pointer the presses show over the time, which gives way.
    let face = element(&rt, &selected, "aemorph-row").rect;
    rt.pointer_move(face[0] + face[2] / 2.0, face[1] + face[3] / 2.0);
    settle(&mut rt);
    assert_eq!(shown(&rt), (1.0, 1.0, 0.0));
    // A press on More under the pointer opens the row's menu; both presses stay while it is
    // open, also with the pointer away.
    press_in(&mut rt, &selected, "aemorph-row-more");
    assert!(rt.state.aemorphs.menu.is_some(), "the row's menu opens");
    rt.pointer_move(600.0, 640.0);
    settle(&mut rt);
    assert_eq!(shown(&rt), (1.0, 1.0, 0.0), "while its menu is open");
    rt.update(|s, _| s.close_aemorph_menu());
    settle(&mut rt);
    assert_eq!(shown(&rt), (0.0, 0.0, 1.0));
    // A press on New chat under the pointer starts a chat in the aemorph.
    press_in(&mut rt, &selected, "aemorph-new-chat");
    assert!(matches!(
        rt.state.lobby.home_page(),
        HomePage::Draft(key) if key.home == ChatHome::Aemorph(CALCULUS.into())
    ));
}

#[test]
fn the_keyboard_focus_in_an_aemorphs_row_shows_its_two_presses() {
    // A6: the presses of a row show with the keyboard focus in it, as under the pointer; the
    // keyboard starts a new chat in it with ⌘N.
    let mut rt = runtime(aemorph_sidebar);
    let spanish = format!("aemorph-{SPANISH}-row");
    // A press selects the row and focuses it; then the pointer leaves, and the arrows move the
    // focus away and back.
    press_in(&mut rt, &spanish, "aemorph-row");
    rt.pointer_move(600.0, 640.0);
    settle(&mut rt);
    let shown = |rt: &Runtime<State>| {
        (
            element(rt, &spanish, "aemorph-new-chat").opacity,
            element(rt, &spanish, "aemorph-row-more").opacity,
            text_in(rt, &spanish, "Thu").opacity,
        )
    };
    assert_eq!(shown(&rt), (0.0, 0.0, 1.0), "a pointer's focus shows none");
    arrow(&mut rt, Key::Up);
    assert!(!focused(&rt).iter().any(|p| p.contains(&spanish)));
    arrow(&mut rt, Key::Down);
    assert!(
        focused(&rt).iter().any(|p| p.contains(&spanish)),
        "{:?}",
        focused(&rt)
    );
    assert_eq!(shown(&rt), (1.0, 1.0, 0.0), "the keyboard focus shows both");
    command_n(&mut rt);
    assert!(matches!(
        rt.state.lobby.home_page(),
        HomePage::Draft(key) if key.home == ChatHome::Aemorph(SPANISH.into())
    ));
}
