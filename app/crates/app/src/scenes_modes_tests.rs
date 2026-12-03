//! The two modes driven through `rune::Runtime`: the switch, ⌘1 and ⌘2 and the View menu; each
//! mode keeps its draft and its scroll place; the Chat sidebar's search and marks; New chat as a
//! draft; the page of a lobby without `chat_home`; and no session part on the Chat page.

use super::*;
use crate::menus::{self, Entry};
use crate::route::Route;
use crate::scenes::live;
use crate::scenes::tests::{click, keys, runtime, runtime_at, settle};
use crate::state::{FLOW, TRANSCRIPT};
use console::chat_key::{ChatHome, FileStore};
use console::lobby::{FilesEffect, LobbyEffect};
use console::modes::AppMode;
use console::record::modes as words;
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

/// The help of the element keyed `key`.
fn help(rt: &Runtime<State>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .and_then(|e| e.help)
        .unwrap_or_default()
}

/// A key through the window's key handler, as the app registers it.
fn window_key(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    let ev = KeyEvent { key, mods };
    rt.update(move |s, tx| {
        crate::keys::on_key(s, &ev, tx);
    });
    settle(rt);
}

fn command(rt: &mut Runtime<State>, c: char) {
    let mods = Mods {
        cmd: true,
        logo: true,
        ..Mods::default()
    };
    window_key(rt, Key::Command(c), mods);
}

/// The chats that the Chat sidebar lists, in their order.
fn rows(rt: &Runtime<State>) -> Vec<String> {
    keys(rt)
        .into_iter()
        .filter_map(|k| {
            let id = k.strip_prefix("chat-thread-")?.strip_suffix("-row")?;
            Some(id.to_string())
        })
        .collect()
}

fn item(rt: &Runtime<State>, id: &str) -> menus::Item {
    menus::find(&menus::entries(&rt.state), id).unwrap_or_else(|| panic!("no menu item {id}"))
}

/// The vertical place of the element keyed `key`.
fn top(rt: &Runtime<State>, key: &str) -> f32 {
    rt.find(key)
        .unwrap_or_else(|| panic!("no element keyed {key}"))
        .1
}

#[test]
fn command_1_and_command_2_select_the_modes() {
    let mut rt = runtime(live);
    assert_eq!(rt.state.mode(), AppMode::Build);
    command(&mut rt, '2');
    assert_eq!(rt.state.mode(), AppMode::Chat);
    assert_eq!(rt.state.route, Route::Chat);
    assert!(has(&rt, "chat-search") && !has(&rt, "new-session"));
    command(&mut rt, '1');
    assert_eq!(rt.state.mode(), AppMode::Build);
    assert_eq!(rt.state.route, Route::Live, "Build's item comes back");
    assert!(has(&rt, "new-session") && !has(&rt, "chat-search"));
    // ⌘1 with another modifier is not the key of a mode.
    let shifted = Mods {
        cmd: true,
        logo: true,
        shift: true,
        ..Mods::default()
    };
    window_key(&mut rt, Key::Command('2'), shifted);
    assert_eq!(rt.state.mode(), AppMode::Build);
}

#[test]
fn the_segments_and_the_view_menu_select_the_modes_with_their_keys_in_view() {
    let mut rt = runtime(live);
    for mode in AppMode::ALL {
        let key = format!("mode-{}", mode.name());
        assert_eq!(label(&rt, &key), words::label(mode));
        assert_eq!(
            help(&rt, &key),
            words::tooltip(mode),
            "the tooltip has the key"
        );
    }
    let (build, chat) = (item(&rt, "view-mode-build"), item(&rt, "view-mode-chat"));
    assert_eq!((build.key, chat.key), (Some("cmd+1"), Some("cmd+2")));
    assert!(build.checked && !chat.checked);
    click(&mut rt, "mode-chat");
    assert_eq!(rt.state.mode(), AppMode::Chat);
    assert!(item(&rt, "view-mode-chat").checked && !item(&rt, "view-mode-build").checked);
    let action = item(&rt, "view-mode-build").action;
    rt.update(action);
    settle(&mut rt);
    assert_eq!(rt.state.mode(), AppMode::Build);
    // No other item has the two keys.
    let taken: Vec<&str> = menus::entries(&rt.state)
        .iter()
        .filter_map(|e| match e {
            Entry::Item(i) if matches!(i.key, Some("cmd+1") | Some("cmd+2")) => Some(i.id),
            _ => None,
        })
        .collect();
    assert_eq!(taken, ["view-mode-build", "view-mode-chat"]);
}

#[test]
fn the_switch_shows_in_every_state_and_the_heading_names_the_list() {
    for (name, scene) in crate::scenes::SCENES {
        let rt = runtime(*scene);
        assert!(has(&rt, "mode-switch"), "{name} shows the switch");
    }
    let build = runtime(mode_build);
    assert_eq!(label(&build, "sidebar-heading"), "Sessions, 4 sessions");
    let chat = runtime(mode_chat);
    assert_eq!(label(&chat, "sidebar-heading"), "Chats, 7 chats");
    // Settings keeps the mode, and the sidebar's foot is the same in both.
    let mut rt = runtime(mode_chat);
    click(&mut rt, "settings-gear");
    assert_eq!(rt.state.route, Route::Settings);
    assert_eq!(rt.state.mode(), AppMode::Chat);
    assert!(has(&rt, "chat-search") && has(&rt, "settings-gear") && has(&rt, "guide-button"));
    command(&mut rt, '2');
    assert_eq!(
        rt.state.route,
        Route::Chat,
        "the mode's key brings its page back"
    );
}

#[test]
fn a_change_of_mode_keeps_a_draft_and_a_scroll_place_in_each_mode() {
    let mut rt = runtime_at(chat_page_math, (720.0, 520.0));
    let chat = rt.state.chat_key().expect("the Chat page's chat");
    // In Chat: the reader scrolls the transcript up and types a draft.
    rt.update_if(|_, tx| {
        tx.scroll_to_y(TRANSCRIPT, 0.0);
        true
    });
    settle(&mut rt);
    assert!(!rt.state.chat.at_bottom(&chat));
    let chat_top = top(&rt, "chat-turn-0");
    rt.state.chat.draft_mut(&chat).text = "A question for later".to_string();
    // In Build: the reader scrolls the flow and types a thought.
    command(&mut rt, '1');
    assert_eq!(rt.state.route, Route::Live);
    rt.update_if(|_, tx| {
        tx.scroll_to_y(FLOW, 90.0);
        true
    });
    settle(&mut rt);
    let flow_top = top(&rt, "seed");
    rt.state.think.text = "A thought for later".to_string();
    rt.state.session.draft = "A thought for later".to_string();
    // Chat again: its draft and its place.
    command(&mut rt, '2');
    assert_eq!(rt.state.chat_key(), Some(chat.clone()));
    assert_eq!(rt.state.chat.draft(&chat).text, "A question for later");
    let again = top(&rt, "chat-turn-0");
    assert!((again - chat_top).abs() < 2.0, "{chat_top} then {again}");
    // Build again: its draft and its place.
    command(&mut rt, '1');
    assert_eq!(rt.state.think.text, "A thought for later");
    let again = top(&rt, "seed");
    assert!((again - flow_top).abs() < 2.0, "{flow_top} then {again}");
}

#[test]
fn new_chat_is_a_draft_with_one_line_and_no_row_until_the_first_send() {
    let mut rt = runtime(mode_chat);
    let before = rows(&rt);
    rt.state.lobby_queued.clear();
    click(&mut rt, "chat-home-new");
    let draft = rt.state.chat_key().expect("the draft");
    assert!(rt.state.lobby.is_draft(&draft));
    assert!(
        rt.state.chat.draft(&draft).focused,
        "the composer has the focus"
    );
    assert_eq!(label(&rt, "chat-draft-line"), words::DRAFT_LINE);
    assert_eq!(label(&rt, "chat-page-title"), "New chat");
    assert!(!has(&rt, "chat-page-menu"), "a draft has no menu");
    assert_eq!(rows(&rt), before, "no row for the draft");
    assert!(rt.state.lobby_queued.is_empty(), "no call");
    // New chat again on the empty draft keeps it; ⌘N in Chat is New chat.
    command(&mut rt, 'n');
    assert_eq!(rt.state.chat_key(), Some(draft.clone()));
    assert!(rt.state.lobby_queued.is_empty());
    // The first send names the draft's id, with no task: the row comes from the exchange.
    rt.state.chat.draft_mut(&draft).text = "Plan a reading list".to_string();
    rt.update(|s, tx| {
        let key = s.chat_key().expect("the draft");
        s.send_chat(&key, tx)
    });
    settle(&mut rt);
    let sent = rt.state.lobby_queued.iter().any(|e| {
        matches!(e, LobbyEffect::ChatStream { key, .. }
            if *key == draft && key.task().is_none())
    });
    assert!(sent, "{:?}", rt.state.lobby_queued);
    assert!(rows(&rt).contains(&draft.thread.to_string()));
    // ⌘N in Build is New session, as before.
    command(&mut rt, '1');
    command(&mut rt, 'n');
    assert_eq!(rt.state.route, Route::Home);
    assert!(rt.state.home.draft.focused);
}

#[test]
fn a_first_run_with_no_chat_opens_the_draft() {
    let rt = runtime(chat_page_empty);
    let page = rt.state.lobby.home_page();
    assert!(matches!(page, console::lobby::HomePage::Draft(_)));
    assert!(has(&rt, "chat-composer") && has(&rt, "chat-draft-line"));
    assert!(label(&rt, "chat-home-new").contains("New chat"));
}

#[test]
fn a_lobby_without_the_chat_home_gets_the_page_that_says_so_and_no_composer() {
    let mut rt = runtime(chat_page_unserved);
    assert_eq!(label(&rt, "chat-page-unserved"), words::UNSERVED);
    for gone in ["chat-composer", "chat-send", "chat-page-menu"] {
        assert!(!has(&rt, gone), "{gone}");
    }
    assert!(rows(&rt).is_empty(), "no chat row");
    assert!(has(&rt, "mode-chat"), "the Chat segment stays");
    let asked = rt.state.lobby_queued.iter().any(|e| {
        matches!(
            e,
            LobbyEffect::FetchThreads {
                home: ChatHome::Home,
                ..
            }
        ) || matches!(e, LobbyEffect::FetchChat { key, .. } if key.task().is_none())
    });
    assert!(!asked, "no home call: {:?}", rt.state.lobby_queued);
    // The segment works, and New chat changes nothing there.
    command(&mut rt, '1');
    command(&mut rt, '2');
    assert_eq!(rt.state.route, Route::Chat);
    click(&mut rt, "chat-home-new");
    assert!(has(&rt, "chat-page-unserved"));
}

#[test]
fn a_stream_in_a_chat_that_is_not_open_marks_its_row() {
    let rt = runtime(mode_chat);
    assert_eq!(
        label(&rt, &format!("chat-thread-{SORTING}-mark")),
        "A reply streams"
    );
    assert_eq!(
        label(&rt, &format!("chat-thread-{LEMMA}-mark")),
        "Unread reply"
    );
    // The operator asks in the open chat, then opens another: the first one's row streams.
    let mut rt = runtime(chat_page_math);
    let fourier = rt.state.chat_key().expect("the open chat");
    rt.state.chat.draft_mut(&fourier).text = "And for x³?".to_string();
    rt.update(|s, tx| s.send_chat(&fourier.clone(), tx));
    settle(&mut rt);
    click(&mut rt, &format!("chat-thread-{LECTURE}-row"));
    assert_eq!(rt.state.chat_key(), Some(home_key(LECTURE)));
    assert_eq!(
        label(&rt, &format!("chat-thread-{FOURIER}-mark")),
        "A reply streams"
    );
}

/// The element keyed `key` whose path holds `inside`.
fn element(rt: &Runtime<State>, inside: &str, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.path.contains(inside) && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no {key} in {inside}"))
}

#[test]
fn a_chat_rows_title_keeps_the_rows_width_while_its_more_press_does_not_show() {
    let mut rt = runtime(mode_chat);
    let row = format!("chat-thread-{SORTING}");
    let option = element(&rt, &row, &format!("{row}-row")).rect;
    let outer = element(&rt, &row, &row).rect;
    let more = element(&rt, &row, "chat-thread-row-more");
    let mark = element(&rt, &row, &format!("{row}-mark"));
    // The row is not open: its More keeps no room, so the face reaches the row's end and the
    // title takes all of it but the time and the mark. More sits over the mark, hidden.
    assert_eq!(
        option[0] + option[2],
        outer[0] + outer[2],
        "{option:?} {outer:?}"
    );
    let centre = |r: [f32; 4]| r[0] + r[2] / 2.0;
    assert!(
        (centre(more.rect) - centre(mark.rect)).abs() < 1.0,
        "{more:?} {mark:?}"
    );
    assert_eq!((more.opacity, mark.opacity), (0.0, 1.0));
    let title = rt
        .elements()
        .into_iter()
        .find(|e| e.path.contains(&row) && e.text.as_deref() == Some("Compare two sorting methods"))
        .expect("the title");
    let time = rt
        .elements()
        .into_iter()
        .find(|e| e.path.contains(&row) && e.text.as_deref() == Some("now"))
        .expect("the time");
    assert!(
        title.rect[0] + title.rect[2] < time.rect[0],
        "the time shows after the title"
    );
    assert!(
        time.rect[0] + time.rect[2] < mark.rect[0],
        "the mark shows after the time"
    );
    // Under the pointer, More shows in the mark's place, and the mark gives way.
    rt.pointer_move(centre(option), option[1] + option[3] / 2.0);
    settle(&mut rt);
    let more = element(&rt, &row, "chat-thread-row-more");
    let mark = element(&rt, &row, &format!("{row}-mark"));
    assert_eq!((more.opacity, mark.opacity), (1.0, 0.0));
    // The open row keeps More in its own place after the face, with the mark beside it.
    let open = format!("chat-thread-{LECTURE}");
    let face = element(&rt, &open, &format!("{open}-row")).rect;
    let more = element(&rt, &open, "chat-thread-row-more");
    assert!(face[0] + face[2] <= more.rect[0], "{face:?} {more:?}");
    assert_eq!(more.opacity, 1.0);
}

#[test]
fn the_search_field_keeps_the_chats_whose_title_holds_its_words() {
    let mut rt = runtime(mode_chat);
    assert_eq!(rows(&rt).len(), 7);
    click(&mut rt, "chat-search");
    for c in "LECTURE".chars() {
        rt.key(KeyEvent {
            key: Key::Text(c.to_string()),
            mods: Mods::default(),
        });
    }
    settle(&mut rt);
    assert_eq!(rows(&rt), [LECTURE]);
    assert_eq!(label(&rt, "sidebar-heading"), "Chats, 1 chat");
    let rt = runtime(chat_sidebar_search);
    assert_eq!(rows(&rt).len(), 4, "the four titles that hold \"the\"");
    let mut rt = runtime(mode_chat);
    rt.update(|s, _| s.modes.search = rune::TextEdit::new("no such words"));
    settle(&mut rt);
    assert!(rows(&rt).is_empty());
    assert_eq!(label(&rt, "chat-home-empty"), words::NO_MATCH);
}

#[test]
fn the_archived_row_shows_the_archived_chats_and_the_notice_has_undo() {
    let rt = runtime(chat_sidebar_archived);
    assert!(has(&rt, "chat-thread-notice"), "Chat archived, with Undo");
    assert!(has(&rt, "chat-home-archived-list"));
    assert_eq!(label(&rt, "sidebar-heading"), "Chats, 6 chats");
    let mut rt = runtime(mode_chat);
    assert!(!has(&rt, "chat-home-archived-list"));
    click(&mut rt, "chat-home-archived");
    assert!(has(&rt, "chat-home-archived-list"));
    assert!(
        !rt.state.chat.threads.archived_open,
        "the Chat tab's list keeps its own"
    );
}

#[test]
fn the_chat_page_holds_no_session_part_and_sends_with_no_task() {
    let mut rt = runtime(mode_chat);
    assert_eq!(rt.state.page_task(), None);
    for gone in [
        "page-tools",
        "side-panel",
        "status-row",
        "foot",
        "flow",
        "new-session",
        "search-row",
        "home-row",
        "projects-row",
        "documents-row",
    ] {
        assert!(!has(&rt, gone), "{gone} shows on the Chat page");
    }
    for id in [
        "run-pause-resume",
        "run-approve",
        "run-stop",
        "run-close",
        "view-documents",
        "view-logs",
        "file-rename-session",
    ] {
        assert!(!item(&rt, id).enabled, "{id} is on in Chat");
    }
    // ⇧⌘Y and Escape act on no session page.
    let logs = rt.state.page.logs_open;
    let shift = Mods {
        cmd: true,
        logo: true,
        shift: true,
        ..Mods::default()
    };
    window_key(&mut rt, Key::Command('y'), shift);
    assert_eq!(rt.state.page.logs_open, logs);
    // A question goes to the chat home: a thread, no task.
    let key = rt.state.chat_key().expect("the chat");
    assert_eq!(key.home, ChatHome::Home);
    rt.state.lobby_queued.clear();
    let typed = key.clone();
    rt.update(move |s, _| s.chat.draft_mut(&typed).text = "One more point?".to_string());
    settle(&mut rt);
    click(&mut rt, "chat-send");
    let calls: Vec<_> = rt
        .state
        .lobby_queued
        .iter()
        .filter_map(|e| match e {
            LobbyEffect::ChatStream { key, .. } | LobbyEffect::Chat { key, .. } => Some((
                key.task().map(str::to_string),
                key.wire_thread().map(str::to_string),
            )),
            _ => None,
        })
        .collect();
    assert_eq!(calls, [(None, Some(LECTURE.to_string()))]);
    // In Build, the Chat tab of a session sends with its task, as before.
    let tab = runtime(crate::scenes::threads::chat_threads);
    let key = tab.state.chat_key().expect("the tab");
    assert_eq!(key.home, ChatHome::Session(tab.state.page_task().unwrap()));
}

#[test]
fn a_reply_of_the_chat_home_has_no_thought_row() {
    let mut rt = runtime(mode_chat);
    let key = rt.state.chat_key().expect("the chat");
    let mut log = rt
        .state
        .lobby
        .chat_state(&key)
        .and_then(|c| c.log().cloned())
        .expect("a transcript");
    log.turns[1].think = Some("Start a session on the notes.".to_string());
    rt.update(move |s, _| {
        // The transcript is read again, and the read lands with a reply that has a thought.
        let ticket = s.lobby.open_chat(&key).iter().find_map(|e| match e {
            LobbyEffect::FetchChat { ticket, .. } => Some(*ticket),
            _ => None,
        });
        s.lobby.apply(console::lobby::LobbyEvent::ChatRead {
            key: key.clone(),
            ticket: ticket.expect("a read"),
            result: Ok(log.clone()),
        });
    });
    settle(&mut rt);
    let shown = rt.state.chat_key().and_then(|k| {
        let state = rt.state.lobby.chat_state(&k)?;
        state.turn(1)?.think
    });
    assert!(shown.is_some(), "the turn holds a thought");
    for gone in ["chat-thought-1", "chat-send-thought-1", "chat-think-1"] {
        assert!(!has(&rt, gone), "{gone}");
    }
}

#[test]
fn the_files_of_a_chat_are_its_own_and_a_sent_chip_does_not_open() {
    let mut rt = runtime(chat_page_files);
    let key = rt.state.chat_key().expect("the chat");
    assert!(has(&rt, "chat-attach") && has(&rt, "chat-chips"));
    assert_eq!(label(&rt, "chat-turn-0-file-0"), "notes.pdf, PDF · 1.2 MB");
    let route = rt.state.route.clone();
    click(&mut rt, "chat-turn-0-file-0");
    assert_eq!(rt.state.route, route, "a press opens nothing");
    assert!(!has(&rt, "side-panel") && !has(&rt, "doc-reader"));
    // A file added to the chat goes to its own store: a thread of the chat home, no session.
    rt.state.lobby_queued.clear();
    let composer = console::attach::Composer::Chat(key.clone());
    rt.update(move |s, tx| {
        let bytes = console::attach::Payload(vec![1u8; 8].into());
        let result = s.lobby.attach_bytes(&composer, "more.txt", bytes, None);
        if let Ok(effects) = result {
            s.lobby_queued.extend(effects);
        }
        s.follow_files(tx);
    });
    let stores: Vec<FileStore> = rt
        .state
        .lobby_queued
        .iter()
        .filter_map(|e| match e {
            LobbyEffect::Files(FilesEffect::Upload { composer, .. }) => composer.store(),
            _ => None,
        })
        .collect();
    assert_eq!(stores, [FileStore::of(&key)]);
    assert_eq!(stores[0].task(), None);
}

#[test]
fn a_session_route_from_chat_mode_is_build_and_a_home_chat_is_chat() {
    let mut rt = runtime(mode_chat);
    rt.update(|s, _| s.open(Route::Live));
    assert_eq!(rt.state.mode(), AppMode::Build);
    rt.update(|s, tx| s.open_thread(&home_key(FOURIER), tx));
    settle(&mut rt);
    assert_eq!(rt.state.mode(), AppMode::Chat);
    assert_eq!(rt.state.route, Route::Chat);
    assert_eq!(rt.state.chat_key(), Some(home_key(FOURIER)));
}

#[test]
fn each_modes_control_has_its_element() {
    let chat = runtime(mode_chat);
    let archived = runtime(chat_sidebar_archived);
    let build = runtime(mode_build);
    for control in crate::views::modes::CONTROLS {
        let shown = [&chat, &archived, &build].iter().any(|rt| has(rt, control));
        assert!(shown, "{control} has no element in the mode scenes");
    }
}

#[test]
fn in_the_chat_sidebar_the_arrows_move_and_return_opens() {
    let mut rt = runtime(mode_chat);
    click(&mut rt, &format!("chat-thread-{LECTURE}-row"));
    let focused = |rt: &Runtime<State>| -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter(|e| e.focused)
            .filter_map(|e| e.key)
            .collect()
    };
    assert_eq!(focused(&rt), [format!("chat-thread-{LECTURE}-row")]);
    for key in [Key::Down, Key::Enter] {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        settle(&mut rt);
    }
    assert_eq!(
        rt.state.chat_key(),
        Some(home_key(LEMMA)),
        "Down moved to the next row, Return opened it"
    );
    assert!(
        !has(&rt, &format!("chat-thread-{LEMMA}-mark")),
        "its dot went"
    );
}

#[test]
fn a_chat_near_the_cutoff_says_how_many_messages_are_left_over_the_composer() {
    let rt = runtime(chat_page_context);
    assert_eq!(
        label(&rt, "chat-context"),
        "8 messages left until the cutoff. After it, the seat reads only the last 50 messages."
    );
    // The line sits in the foot, over the composer.
    assert!(top(&rt, "chat-context") < top(&rt, "chat-composer"));
    assert!(has(&rt, "chat-send"), "the composer stays open");
}

#[test]
fn a_chat_past_the_cutoff_says_how_many_messages_are_cut_off() {
    let rt = runtime(chat_page_cut);
    assert_eq!(
        label(&rt, "chat-context"),
        "12 messages are cut off. The seat reads only the last 50 messages."
    );
    assert!(has(&rt, "chat-send"), "the composer stays open");
}

#[test]
fn a_chat_far_from_the_cutoff_and_a_lobby_with_no_count_show_no_context_line() {
    // The fixture's transcripts carry no count, as a lobby from before the counts gives none.
    assert!(!has(&runtime(mode_chat), "chat-context"));
    assert!(!has(&runtime(chat_page_math), "chat-context"));
}
