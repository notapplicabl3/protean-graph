//! A session's title, pin and archive mark driven through `rune::Runtime`, as a person would: the
//! row's menu on a secondary press and under More, Rename in place with Return and Escape,
//! Archive with no confirmation and Undo once, the File menu's three items, the title in the
//! title bar and the menu-bar item, and every scene of before with no part of `meta`.

use super::*;
use crate::menus::{self, Entry};
use crate::scenes::tests::{click, keys, runtime, settle};
use crate::scenes::{SCENES, live};
use crate::state::Dialog;
use console::lobby::{LobbyEffect, MetaPress};
use console::wire::MetaChange;
use rune::{Key, KeyEvent, Mods, Runtime};

fn has(rt: &Runtime<State>, key: &str) -> bool {
    keys(rt).iter().any(|k| k == key)
}

/// The labels of the open menu of `task`'s row, in their order.
fn menu_items(rt: &Runtime<State>, task: &str) -> Vec<String> {
    let prefix = format!("row-menu-{task}-item");
    rt.elements()
        .into_iter()
        .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with(&prefix)))
        .filter_map(|e| e.label)
        .collect()
}

/// The meta writes that the state asked the lobby for, in their order.
fn sent(rt: &Runtime<State>) -> Vec<(String, MetaChange)> {
    rt.state
        .lobby_queued
        .iter()
        .filter_map(|e| match e {
            LobbyEffect::Meta { task, change, .. } => Some((task.clone(), change.clone())),
            _ => None,
        })
        .collect()
}

/// The lobby answers the write of `task` that waits, with `meta`.
fn answer(rt: &mut Runtime<State>, task: &str, meta: SessionMeta) {
    let id = rt.state.lobby_queued.iter().rev().find_map(|e| match e {
        LobbyEffect::Meta { id, task: t, .. } if t == task => Some(*id),
        _ => None,
    });
    let id = id.expect("a write of the session waits");
    let task = task.to_string();
    rt.update(move |s, tx| {
        s.apply_lobby(LobbyEvent::MetaSet {
            id,
            task: task.clone(),
            result: Ok(meta.clone()),
        });
        s.settle(tx);
    });
    settle(rt);
}

fn press_key(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt);
}

/// Presses the element whose text or label is `words`.
fn click_words(rt: &mut Runtime<State>, words: &str) {
    let e = rt
        .elements()
        .into_iter()
        .rev()
        .find(|e| e.text.as_deref() == Some(words) || e.label.as_deref() == Some(words))
        .unwrap_or_else(|| panic!("nothing reads {words}"));
    let (x, y) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

#[test]
fn each_new_scene_draws_its_parts() {
    let rt = runtime(sidebar_pinned);
    for key in ["pinned-group", "archived-row", &format!("row-more-{LIVE}")] {
        assert!(has(&rt, key), "sidebar-pinned draws {key}");
    }
    assert_eq!(rt.state.route.title(&rt.state), "Hello file in one line");
    let rt = runtime(sidebar_menu);
    assert_eq!(menu_items(&rt, VIEWER), ["Rename", "Pin", "Archive"]);
    let rt = runtime(sidebar_rename);
    assert_eq!(rt.state.shell.rows.renaming.as_deref(), Some(TICKS));
    let field = &rt.state.shell.rows.rename;
    assert_eq!(field.text, "Tick band drift");
    assert_eq!(
        (field.anchor, field.focus),
        (0, field.text.len()),
        "all selected"
    );
    assert!(field.focused);
    let rt = runtime(sidebar_archived);
    assert!(has(&rt, "archived-notice") && has(&rt, "archived-panel"));
    let rows = keys(&rt)
        .into_iter()
        .filter(|k| k.starts_with("archived-result-"))
        .count();
    assert_eq!(rows, 2, "the panel lists two sessions");
    let rt = runtime(search_archived);
    let marks = keys(&rt).into_iter().filter(|k| k == "result-mark").count();
    assert_eq!(marks, 2, "two archived results carry the mark");
    assert!(
        has(&rt, "search-result-task-20261017T110000"),
        "a standing match"
    );
}

#[test]
fn the_scenes_of_before_show_no_part_of_meta() {
    let new = [
        "sidebar-pinned",
        "sidebar-menu",
        "sidebar-rename",
        "sidebar-archived",
        "search-archived",
    ];
    for (name, scene) in SCENES.iter().filter(|(n, _)| !new.contains(n)) {
        let rt = runtime(*scene);
        assert!(!rt.state.lobby.serves_meta(), "{name} lists no meta");
        for key in keys(&rt) {
            assert!(
                !key.starts_with("row-more-")
                    && !key.starts_with("row-menu-")
                    && !["pinned-group", "archived-row", "archived-notice"].contains(&key.as_str()),
                "{name} draws {key}"
            );
        }
    }
}

#[test]
fn a_secondary_press_opens_the_rows_menu_and_its_item_goes_through_the_library() {
    let mut rt = runtime(sidebar_pinned);
    let (x, y) = rt.find(&format!("session-{VIEWER}")).expect("the row");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt);
    let menu = rt.state.shell.rows.menu.clone().expect("a menu");
    assert_eq!(menu.task, VIEWER);
    assert!(menu.at.is_some(), "at the point of the press");
    assert_eq!(menu_items(&rt, VIEWER), ["Rename", "Pin", "Archive"]);
    click(&mut rt, &format!("row-menu-{VIEWER}-item1"));
    assert!(
        rt.state.shell.rows.menu.is_none(),
        "an item closes the menu"
    );
    assert_eq!(
        sent(&rt),
        [(
            VIEWER.to_string(),
            MetaChange {
                pinned: Some(true),
                ..MetaChange::default()
            }
        )]
    );
    assert!(rt.state.lobby.is_meta_pending(VIEWER));
    let pinned = |rt: &Runtime<State>| -> Vec<String> {
        let list = rt.state.lobby.sidebar_list();
        list.pinned.iter().map(|s| s.task.clone()).collect()
    };
    assert_eq!(
        pinned(&rt),
        [TICKS, LIVE],
        "nothing moves before the answer"
    );
    answer(
        &mut rt,
        VIEWER,
        SessionMeta {
            title: None,
            pinned: true,
            archived: false,
        },
    );
    assert_eq!(
        pinned(&rt),
        [TICKS, VIEWER, LIVE],
        "the lobby's answer moves it"
    );
    // A pinned row's menu offers Unpin where Pin was.
    rt.update(|s, _| s.toggle_row_menu(VIEWER));
    settle(&mut rt);
    assert_eq!(menu_items(&rt, VIEWER), ["Rename", "Unpin", "Archive"]);
}

#[test]
fn more_opens_the_menu_under_it_and_a_lobby_without_meta_has_none() {
    let mut rt = runtime(sidebar_pinned);
    click(&mut rt, &format!("row-more-{LIVE}"));
    let menu = rt.state.shell.rows.menu.clone().expect("a menu");
    assert_eq!((menu.task.as_str(), menu.at), (LIVE, None));
    assert_eq!(menu_items(&rt, LIVE), ["Rename", "Unpin", "Archive"]);
    press_key(&mut rt, Key::Escape);
    assert!(rt.state.shell.rows.menu.is_none(), "Escape closes it");
    let mut old = runtime(live);
    let task = old.state.page_task().expect("a page");
    let (x, y) = old.find(&format!("session-{task}")).expect("the row");
    old.secondary_down(x, y);
    old.secondary_up(x, y);
    settle(&mut old);
    assert!(old.state.shell.rows.menu.is_none());
}

#[test]
fn rename_in_place_saves_on_return_and_cancels_on_escape() {
    let mut rt = runtime(sidebar_rename);
    assert!(has(&rt, "rename"), "the row holds the field");
    for c in "Tick drift".chars() {
        rt.key(KeyEvent {
            key: Key::Text(c.to_string()),
            mods: Mods::default(),
        });
    }
    settle(&mut rt);
    assert_eq!(
        rt.state.shell.rows.rename.text, "Tick drift",
        "typing replaces the title"
    );
    press_key(&mut rt, Key::Enter);
    assert_eq!(rt.state.shell.rows.renaming, None, "Return ends the rename");
    assert_eq!(
        sent(&rt),
        [(
            TICKS.to_string(),
            MetaChange {
                title: Some("Tick drift".into()),
                ..MetaChange::default()
            }
        )]
    );
    let title = |rt: &Runtime<State>| {
        let index = rt.state.lobby.index().expect("an index");
        let row = index
            .sessions
            .iter()
            .find(|s| s.task == TICKS)
            .expect("listed");
        rt.state.lobby.title_of(row)
    };
    assert_eq!(
        title(&rt),
        "Tick band drift",
        "pending: the title of before"
    );
    answer(
        &mut rt,
        TICKS,
        SessionMeta {
            title: Some("Tick drift".into()),
            pinned: true,
            archived: false,
        },
    );
    assert_eq!(title(&rt), "Tick drift");
    // Escape sends nothing.
    let mut rt = runtime(sidebar_rename);
    press_key(&mut rt, Key::Text("x".into()));
    press_key(&mut rt, Key::Escape);
    assert_eq!(rt.state.shell.rows.renaming, None);
    assert!(!has(&rt, "rename"));
    assert!(sent(&rt).is_empty());
    // Return on the same title sends nothing; a title too long keeps the field and says why.
    let mut rt = runtime(sidebar_rename);
    press_key(&mut rt, Key::Enter);
    assert!(sent(&rt).is_empty() && rt.state.shell.rows.renaming.is_none());
    let mut rt = runtime(sidebar_rename);
    let long = "y".repeat(121);
    rt.update(move |s, _| s.shell.rows.rename.text = long.clone());
    press_key(&mut rt, Key::Enter);
    assert!(sent(&rt).is_empty());
    assert_eq!(rt.state.shell.rows.renaming.as_deref(), Some(TICKS));
    let toast = rt.state.toasts.items().last().expect("a toast");
    assert_eq!(
        (toast.title.as_str(), toast.line.as_deref()),
        (
            "Rename not sent",
            Some("the title is longer than 120 characters")
        )
    );
}

#[test]
fn archive_asks_nothing_and_undo_on_the_notice_unarchives_once() {
    let mut rt = runtime(sidebar_pinned);
    rt.update(|s, _| s.toggle_row_menu(VIEWER));
    settle(&mut rt);
    click(&mut rt, &format!("row-menu-{VIEWER}-item2"));
    assert_eq!(rt.state.dialog, Dialog::Closed, "no confirmation");
    assert_eq!(sent(&rt).last().map(|(_, c)| c.archived), Some(Some(true)));
    assert!(
        !has(&rt, "archived-notice"),
        "the notice waits for the answer"
    );
    answer(
        &mut rt,
        VIEWER,
        SessionMeta {
            archived: true,
            ..SessionMeta::default()
        },
    );
    assert!(has(&rt, "archived-notice"), "Session archived shows");
    assert!(!has(&rt, &format!("session-{VIEWER}")), "in no group");
    rt.state.lobby_queued.clear();
    click_words(&mut rt, "Undo");
    assert_eq!(
        sent(&rt),
        [(
            VIEWER.to_string(),
            MetaChange {
                archived: Some(false),
                ..MetaChange::default()
            }
        )]
    );
    assert!(!has(&rt, "archived-notice"), "one Undo");
    rt.update(|s, tx| s.undo_archive(tx));
    assert_eq!(sent(&rt).len(), 1, "a second Undo sends nothing");
    answer(&mut rt, VIEWER, SessionMeta::default());
    assert!(has(&rt, &format!("session-{VIEWER}")), "back in its group");
    // The notice's close drops the Undo.
    let mut rt = runtime(sidebar_archived);
    click_words(&mut rt, "Close");
    assert!(!has(&rt, "archived-notice"));
    assert!(rt.state.lobby.archived_notice().is_none());
}

#[test]
fn the_archived_panel_opens_a_session_and_unarchives_one() {
    let mut rt = runtime(sidebar_archived);
    rt.state.lobby_queued.clear();
    click(&mut rt, &format!("archived-unarchive-{LEDGER}"));
    assert_eq!(sent(&rt).len(), 1);
    assert!(
        rt.state.lobby.archived_notice().is_none(),
        "the Undo's session went back"
    );
    let reader = "task-20261020T090000";
    click(&mut rt, &format!("archived-open-{reader}"));
    assert_eq!(rt.state.route, Route::Record(reader.to_string()));
    assert!(!rt.state.shell.rows.archived_open, "a row closes the panel");
    // The mode switch and the heading at the sidebar's head put the row under the list's fold: a
    // person scrolls the list to it first.
    rt.update(|_, tx| tx.scroll_into_view("archived-row"));
    settle(&mut rt);
    click(&mut rt, "archived-row");
    assert!(has(&rt, "archived-panel"));
    // Escape through the window's key handler, as the app registers it.
    let escape = KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    };
    rt.update(move |s, tx| {
        crate::keys::on_key(s, &escape, tx);
    });
    settle(&mut rt);
    assert!(!rt.state.shell.rows.archived_open, "Escape closes it");
    assert!(!has(&rt, "archived-panel"));
}

#[test]
fn the_file_menu_has_the_three_items_of_the_page_session() {
    let item = |rt: &Runtime<State>, id: &str| {
        menus::find(&menus::entries(&rt.state), id).unwrap_or_else(|| panic!("no item {id}"))
    };
    let mut rt = runtime(sidebar_pinned);
    let faces: Vec<(String, bool)> = [
        "file-rename-session",
        "file-pin-session",
        "file-archive-session",
    ]
    .iter()
    .map(|id| (item(&rt, id).title, item(&rt, id).enabled))
    .collect();
    assert_eq!(
        faces,
        [
            ("Rename Session…".to_string(), true),
            ("Unpin Session".to_string(), true),
            ("Archive Session".to_string(), true),
        ]
    );
    let file: Vec<&str> = menus::entries(&rt.state)
        .iter()
        .filter_map(|e| match e {
            Entry::Item(i) if i.menu == "File" => Some(i.id),
            _ => None,
        })
        .collect();
    assert_eq!(
        &file[file.len() - 3..],
        [
            "file-rename-session",
            "file-pin-session",
            "file-archive-session"
        ],
        "Rename, Pin, Archive, in the menu's order"
    );
    let pin = item(&rt, "file-pin-session").action;
    rt.update(pin);
    settle(&mut rt);
    assert_eq!(
        sent(&rt).last().map(|(t, c)| (t.as_str(), c.pinned)),
        Some((LIVE, Some(false)))
    );
    assert!(
        !item(&rt, "file-archive-session").enabled,
        "off while a change waits"
    );
    let rename = item(&rt, "file-rename-session").action;
    let mut rt = runtime(sidebar_pinned);
    rt.update(|s, _| s.sidebar.toggle());
    rt.update(rename);
    settle(&mut rt);
    assert_eq!(rt.state.shell.rows.renaming.as_deref(), Some(LIVE));
    assert!(
        rt.state.sidebar.is_open(),
        "Rename shows the sidebar for its field"
    );
    // Without meta the three items are off.
    let old = runtime(live);
    for id in [
        "file-rename-session",
        "file-pin-session",
        "file-archive-session",
    ] {
        assert!(!item(&old, id).enabled, "{id} is off without meta");
    }
}

#[test]
fn the_title_shows_in_the_title_bar_and_the_menu_bar_item() {
    let rt = runtime(sidebar_pinned);
    assert_eq!(rt.state.route.title(&rt.state), "Hello file in one line");
    let face = rt.state.bar_face();
    assert_eq!(
        face.lines.first().map(String::as_str),
        Some("Hello file in one line")
    );
    // The record of a renamed session: its title.
    let mut rt = runtime(sidebar_pinned);
    rt.update(|s, _| s.open(Route::Record(TICKS.into())));
    let mut record = thinking();
    record.task = TICKS.into();
    rt.update(move |s, _| {
        s.apply_lobby(LobbyEvent::Record {
            task: TICKS.into(),
            result: Ok(Box::new(record.clone())),
        });
    });
    settle(&mut rt);
    assert_eq!(rt.state.route.title(&rt.state), "Tick band drift");
    // Without meta: the seed's first line, and the menu-bar face of before.
    let old = runtime(live);
    assert_eq!(old.state.route.title(&old.state), "dry scenario: think");
    let before = crate::menu_bar::face(old.state.session.snapshot(), old.state.session.phase());
    assert_eq!(old.state.bar_face(), before);
}

#[test]
fn a_refused_press_says_why_and_changes_nothing() {
    let mut rt = runtime(sidebar_pinned);
    rt.update(|s, tx| s.meta_press(VIEWER, MetaPress::Archive, tx));
    let id = rt.state.lobby_queued.iter().find_map(|e| match e {
        LobbyEffect::Meta { id, .. } => Some(*id),
        _ => None,
    });
    let id = id.expect("sent");
    rt.update(move |s, tx| {
        s.apply_lobby(LobbyEvent::MetaSet {
            id,
            task: VIEWER.into(),
            result: Err(console::BrainError::Refused {
                status: 404,
                error: format!("no session {VIEWER}"),
            }),
        });
        s.settle(tx);
    });
    settle(&mut rt);
    assert!(has(&rt, &format!("session-{VIEWER}")), "still in its group");
    let toast = rt.state.toasts.items().last().expect("a toast");
    assert_eq!(toast.title, "Archive: refused");
    assert_eq!(
        toast.line.as_deref(),
        Some(format!("no session {VIEWER}").as_str())
    );
    // The lobby gone: the press is refused before a send.
    rt.update(|s, _| {
        s.lobby.apply(LobbyEvent::Absent {
            reason: "the lobby (pid 9) is gone".into(),
            now: std::time::Instant::now(),
        });
    });
    rt.state.lobby_queued.clear();
    rt.update(|s, tx| s.meta_press(VIEWER, MetaPress::Pin, tx));
    assert!(sent(&rt).is_empty());
    let toast = rt.state.toasts.items().last().expect("a toast");
    assert_eq!(
        (toast.title.as_str(), toast.line.as_deref()),
        ("Pin not sent", Some("no lobby is attached"))
    );
}
