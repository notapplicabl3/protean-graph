//! The operator's files driven through `rune::Runtime`, as a person would: what each scene of
//! the files draws, the attach menu with the file dialog and the clipboard, a drop, a chip's
//! remove, the Send rule, the sent chips, the Documents tab with its removal and Save a copy.
//! The dialog and the clipboard are the runtime's own; no test reaches a lobby or a brain.

use super::*;
use crate::scenes::modes::chat_page_files;
use crate::scenes::tests::{click, disabled, keys, run_item, run_menu, runtime, settle};
use crate::scenes::{SCENES, chat_turns, home, live, panel_documents};
use crate::state::Dialog;
use console::attach::{Composer, FilePhase};
use console::chat_key::ChatKey;
use console::lobby::{FilesEffect, LobbyEffect};
use console::{DocumentState, Effect, Press};
use rune::{ClipboardContent, ClipboardImage, FileDialogKind, Runtime};
use std::path::PathBuf;
use std::sync::Arc;

fn has(rt: &Runtime<State>, key: &str) -> bool {
    keys(rt).iter().any(|k| k == key)
}

/// `scene` with the brand's images, as a window has them: a test that builds the state alone
/// draws no mark.
fn branded(scene: fn(&mut State)) -> Runtime<State> {
    let mut rt = runtime(scene);
    rt.update(|s, _| s.brand = Some(crate::brand::Brand::load(Arc::new(|| {}))));
    settle(&mut rt);
    rt
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key}"))
        .rect
}

/// What is drawn inside the element keyed `key`: each element's role and key, in its order.
fn inside(rt: &Runtime<State>, key: &str) -> Vec<(&'static str, String)> {
    let r = rect(rt, key);
    rt.elements()
        .into_iter()
        .filter(|e| {
            e.key.as_deref() != Some(key)
                && e.rect[0] >= r[0] - 0.5
                && e.rect[1] >= r[1] - 0.5
                && e.rect[0] + e.rect[2] <= r[0] + r[2] + 0.5
                && e.rect[1] + e.rect[3] <= r[1] + r[3] + 0.5
        })
        .map(|e| (e.role, e.key.unwrap_or_default()))
        .collect()
}

/// The keyboard shortcut that a menu item shows.
fn shortcut(rt: &Runtime<State>, key: &str) -> String {
    let tree = rt.accessibility_json();
    let node = crate::scenes::tests::find(&tree, key).unwrap_or_else(|| panic!("no {key}"));
    node["shortcut"].as_str().unwrap_or_default().to_string()
}

fn words(rt: &Runtime<State>, key: &str) -> String {
    let e = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key}"));
    e.text.or(e.label).unwrap_or_default()
}

fn help(rt: &Runtime<State>, key: &str) -> String {
    let tree = rt.accessibility_json();
    let node = crate::scenes::tests::find(&tree, key).unwrap_or_else(|| panic!("no {key}"));
    node["help"]
        .as_str()
        .or_else(|| node["description"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// The files effects that the state queued for the lobby driver.
fn files_effects(rt: &Runtime<State>) -> Vec<FilesEffect> {
    rt.state
        .lobby_queued
        .iter()
        .filter_map(|e| match e {
            LobbyEffect::Files(effect) => Some(effect.clone()),
            _ => None,
        })
        .collect()
}

fn task(rt: &Runtime<State>) -> String {
    rt.state.page_task().expect("a session page")
}

#[test]
fn with_no_files_capability_no_composer_has_an_attach_press() {
    for (name, scene) in SCENES {
        if name.starts_with("attach-") || *name == "documents-files" || *name == "chat-page-files" {
            continue;
        }
        let rt = runtime(*scene);
        for key in keys(&rt) {
            assert!(
                !key.ends_with("-attach") && !key.contains("-chip") && key != "added-group",
                "{name} draws {key} with no files capability"
            );
        }
    }
    // The lobby lists `files`, and an older brain does not: the thought composer has no press.
    let mut rt = runtime(live);
    let mut index = rt.state.lobby.index().cloned().expect("an index");
    index.capabilities.push("files".into());
    rt.update(move |s, _| {
        s.lobby.apply(console::lobby::LobbyEvent::Index {
            index: index.clone(),
            now: std::time::Instant::now(),
        });
    });
    settle(&mut rt);
    let mark = help(&rt, "run-indicator");
    assert!(
        !mark.contains("Add a file") && !mark.contains("up to"),
        "{mark}"
    );
    click(&mut rt, "run-indicator");
    assert_eq!(
        run_menu(&rt),
        ["Pause", "Stop…", "Restart…", "—", "End session…"],
        "the session's console lists no files: the menu has no file item (S67)"
    );
    assert!(!has(&rt, "think-attach"));
}

/// The operator, 2026-11-22: "remove the attachment button and just have it appear when you
/// click on the logo"; then, 2026-11-27: "fix how this looks". The thought bar has no paperclip.
/// The mark opens the run menu: Add a file… and Paste from clipboard, a separator, the run's
/// presses, a separator, End session… last (G2, G41, S66). The mark's help gives the limits,
/// because a menu item has no tooltip of its own. Home keeps its paperclip.
#[test]
fn the_thought_bar_has_no_paperclip_and_the_run_menu_holds_the_file_items_first() {
    for scene in [attach_thought, attach_drop, attach_chat] {
        let mut rt = runtime(scene);
        assert!(!has(&rt, "think-attach"), "the thought bar has a paperclip");
        assert!(!has(&rt, "run-menu-menu"), "the menu shows before a press");
        let mark = help(&rt, "run-indicator");
        assert!(
            mark.contains(
                "Add a file, Paste from clipboard, Pause or Resume, Stop, Restart and End session"
            ),
            "the mark's help names the menu's parts: {mark}"
        );
        assert!(
            mark.contains("up to 20 files · 25.2 MB each · 104.9 MB together"),
            "the mark's help gives the limits: {mark}"
        );
        click(&mut rt, "run-indicator");
        assert_eq!(
            run_menu(&rt),
            [
                "Add a file…",
                "Paste from clipboard",
                "—",
                "Pause",
                "Stop…",
                "Restart…",
                "—",
                "End session…"
            ]
        );
        assert_eq!(run_item(&rt, "Add a file…"), "run-menu-item0");
        assert_eq!(run_item(&rt, "End session…"), "run-menu-item7");
        assert_eq!(shortcut(&rt, "run-menu-item1"), "⇧⌘V");
        assert_eq!(shortcut(&rt, "run-menu-item3"), "⇧⌘P");
        for item in [0, 1, 3, 4, 5, 7] {
            let key = format!("run-menu-item{item}");
            assert!(!disabled(&rt, &key), "{key} is off");
            assert_eq!(help(&rt, &key), "", "{key} can go: it has no description");
            let [x, y, w, h] = rect(&rt, &key);
            assert!(
                x >= 0.0 && y >= 0.0 && x + w <= crate::SIZE.0 && y + h <= crate::SIZE.1,
                "{key} at {:?} is not whole in the window",
                [x, y, w, h]
            );
        }
    }
    assert!(
        has(&runtime(attach_home), "home-attach"),
        "Home keeps its press"
    );
}

/// An item that cannot go now is off, and its description gives the reason; an item that can go
/// has none.
#[test]
fn the_run_menus_items_are_off_with_the_reason_when_the_lobby_is_gone() {
    let mut rt = runtime(attach_thought);
    rt.update(|s, _| {
        s.lobby.apply(console::lobby::LobbyEvent::Absent {
            reason: "connection refused".into(),
            now: std::time::Instant::now(),
        });
    });
    settle(&mut rt);
    click(&mut rt, "run-indicator");
    for label in ["Add a file…", "Paste from clipboard"] {
        let key = run_item(&rt, label);
        assert!(disabled(&rt, &key), "{label} is on with no lobby");
        assert!(
            help(&rt, &key).contains("The lobby is gone"),
            "{label} does not say why: {}",
            help(&rt, &key)
        );
    }
    let restart = run_item(&rt, "Restart…");
    assert!(disabled(&rt, &restart));
    assert_eq!(
        help(&rt, &restart),
        "No lobby answers: the resume needs one."
    );
    for label in ["Pause", "Stop…", "End session…"] {
        let key = run_item(&rt, label);
        assert!(!disabled(&rt, &key), "{label} needs no lobby");
        assert_eq!(help(&rt, &key), "", "{label} can go: no description");
    }
    // A pick of an off item does nothing.
    let key = run_item(&rt, "Add a file…");
    click(&mut rt, &key);
    assert!(rt.file_dialog().is_none(), "an off item opens no dialog");
}

#[test]
fn every_files_scene_draws_its_parts() {
    type Case = (fn(&mut State), &'static [&'static str]);
    let cases: [Case; 5] = [
        (
            attach_home,
            &[
                "home-attach",
                "home-chips",
                "home-chip-1",
                "home-chip-2",
                "home-chip-3",
                "home-chip-line",
                "home-chip-status",
            ],
        ),
        (
            attach_thought,
            &[
                "think-chips",
                "think-chip-1",
                "think-chip-2",
                "thought-1-files",
                "thought-1-file-0",
                "thought-1-file-1",
            ],
        ),
        (
            attach_chat,
            &[
                "chat-attach",
                "chat-chips",
                "chat-chip-line",
                "chat-turn-6-files",
                "chat-turn-6-file-0",
            ],
        ),
        (attach_drop, &["think-drop"]),
        (
            documents_files,
            &[
                "added-group",
                "added-head",
                "added-add",
                "added-capacity",
                "added-row-0",
                "added-remove-0",
                "made-head",
                "document-list",
            ],
        ),
    ];
    for (scene, wanted) in cases {
        let rt = runtime(scene);
        for key in wanted {
            assert!(has(&rt, key), "the scene draws {key}");
        }
    }
}

#[test]
fn the_chips_show_a_loading_file_and_a_refusal_whole_and_start_waits() {
    let rt = runtime(attach_home);
    assert_eq!(
        words(&rt, "home-chip-line"),
        "walkthrough.mov is larger than 25.2 MB."
    );
    assert_eq!(words(&rt, "home-chip-status"), "Loading 1 file");
    assert!(disabled(&rt, "start"), "Start waits for the files");
    assert_eq!(help(&rt, "start"), "Files are still loading");
    assert_eq!(
        words(&rt, "home-chip-remove-1"),
        "Remove brief.pdf",
        "the remove button names its file"
    );
    assert!(
        help(&rt, "home-attach").contains("up to 20 files · 25.2 MB each"),
        "the attach press gives the limits"
    );
}

#[test]
fn the_run_menus_add_a_file_adds_a_file_through_the_dialog() {
    let mut rt = runtime(attach_thought);
    click(&mut rt, "run-indicator");
    assert!(has(&rt, "run-menu-menu"), "the menu opens");
    let key = run_item(&rt, "Add a file…");
    click(&mut rt, &key);
    assert!(!has(&rt, "run-menu-menu"), "the menu closes at the pick");
    assert_eq!(rt.state.page.tool, None);
    let (kind, options) = rt.file_dialog().expect("the file dialog is open");
    assert_eq!(
        (kind, options.title.as_str()),
        (FileDialogKind::Open, "Add a File")
    );
    let path = PathBuf::from("/fixture/plan.pdf");
    rt.resolve_file_dialog(Some(path.clone())).expect("answer");
    settle(&mut rt);
    let reads: Vec<PathBuf> = files_effects(&rt)
        .into_iter()
        .filter_map(|e| match e {
            FilesEffect::Read { path, limit, .. } => {
                assert_eq!(limit, 25_165_824, "the read stops at the lobby's limit");
                Some(path)
            }
            _ => None,
        })
        .collect();
    assert_eq!(reads, [path], "the file is read on a driver thread");
    assert!(has(&rt, "think-chip-3"), "its chip shows while it loads");
}

#[test]
fn paste_from_clipboard_attaches_an_image_and_the_files() {
    let clipboard = rune::clipboard::memory();
    let mut rt = runtime(attach_thought);
    rt.use_clipboard(&clipboard);
    let png = [
        &b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"[..],
        &[0, 0, 0, 2, 0, 0, 0, 3],
        &[0; 16],
    ]
    .concat();
    let image = ClipboardImage::from_png(png.clone()).expect("a PNG");
    clipboard.set_content(ClipboardContent::new("").with_image(image));
    click(&mut rt, "run-indicator");
    let key = run_item(&rt, "Paste from clipboard");
    click(&mut rt, &key);
    assert!(!has(&rt, "run-menu-menu"), "the menu closes at the pick");
    settle(&mut rt);
    let uploads: Vec<(String, usize)> = files_effects(&rt)
        .into_iter()
        .filter_map(|e| match e {
            FilesEffect::Upload { name, bytes, .. } => Some((name, bytes.0.len())),
            _ => None,
        })
        .collect();
    assert_eq!(
        uploads,
        [("Pasted image 09.05.00.png".to_string(), png.len())]
    );
    // Files on the clipboard are read from disk.
    rt.state.lobby_queued.clear();
    clipboard
        .set_content(ClipboardContent::default().with_files([PathBuf::from("/fixture/a.txt")]));
    let composer = Composer::Thought(task(&rt));
    rt.update(move |s, tx| s.paste_files(composer.clone(), tx));
    settle(&mut rt);
    assert!(
        files_effects(&rt)
            .iter()
            .any(|e| matches!(e, FilesEffect::Read { path, .. } if path.ends_with("a.txt")))
    );
    // Nothing to paste: a toast says so, and nothing is sent.
    rt.state.lobby_queued.clear();
    clipboard.set_text("only words");
    let composer = Composer::Thought(task(&rt));
    rt.update(move |s, tx| s.paste_files(composer.clone(), tx));
    settle(&mut rt);
    assert!(files_effects(&rt).is_empty());
    assert!(
        rt.state
            .toasts
            .items()
            .iter()
            .any(|t| t.line.as_deref() == Some("The clipboard holds no image and no file."))
    );
}

#[test]
fn a_drop_attaches_to_the_page_composer_and_to_the_chat_over_the_chat_panel() {
    let mut rt = runtime(attach_chat);
    let task = task(&rt);
    let [x, y, w, h] = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("flow"))
        .expect("the flow")
        .rect;
    rt.drop_files(
        vec![PathBuf::from("/fixture/one.txt")],
        Some((x + w / 2.0, y + h / 2.0)),
    );
    settle(&mut rt);
    let [cx, cy, cw, ch] = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("chat-transcript"))
        .expect("the transcript")
        .rect;
    rt.drop_files(
        vec![PathBuf::from("/fixture/two.txt")],
        Some((cx + cw / 2.0, cy + ch / 2.0)),
    );
    settle(&mut rt);
    let composers: Vec<(Composer, String)> = files_effects(&rt)
        .into_iter()
        .filter_map(|e| match e {
            FilesEffect::Read { composer, path, .. } => {
                Some((composer, path.display().to_string()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        composers,
        [
            (
                Composer::Thought(task.clone()),
                "/fixture/one.txt".to_string()
            ),
            (
                Composer::Chat(ChatKey::main(&task)),
                "/fixture/two.txt".to_string()
            ),
        ]
    );
}

#[test]
fn the_drop_words_show_only_while_a_drag_is_over() {
    let mut rt = runtime(attach_drop);
    assert_eq!(words(&rt, "think-drop-words"), "Drop files here");
    let composer = Composer::Thought(task(&rt));
    rt.update(move |s, _| s.drop_hover(&composer, false));
    settle(&mut rt);
    assert!(!has(&rt, "think-drop"), "the words go with the drag");
}

#[test]
fn a_chip_goes_with_its_remove_and_the_last_returns_the_focus_to_the_field() {
    let mut rt = runtime(attach_thought);
    rt.state.think.focused = false;
    click(&mut rt, "think-chip-remove-1");
    assert!(!has(&rt, "think-chip-1"));
    assert!(!rt.state.think.focused, "a chip is left");
    click(&mut rt, "think-chip-remove-2");
    assert!(!has(&rt, "think-chips"));
    assert!(
        rt.state.think.focused,
        "the last chip returns the focus to the field"
    );
}

#[test]
fn send_carries_the_ids_of_the_attached_files() {
    let mut rt = runtime(attach_thought);
    click(&mut rt, "press-send");
    let sent: Vec<Vec<String>> = rt
        .state
        .queued
        .iter()
        .filter_map(|e| match e {
            Effect::Send { press, .. } => match press.press() {
                Press::Think { files, .. } => Some(files.clone()),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(sent, [vec!["f2".to_string(), "f5".to_string()]]);
    assert_eq!(
        rt.state
            .lobby
            .draft(&Composer::Thought(task(&rt)))
            .map(|d| d.ids()),
        Some(vec!["f2".to_string(), "f5".to_string()]),
        "the chips stay until the brain takes the thought"
    );
}

#[test]
fn a_disabled_chat_composer_turns_off_its_attach_press_and_its_remove_buttons() {
    let mut rt = branded(attach_chat);
    assert!(!disabled(&rt, "chat-attach"));
    assert!(
        inside(&rt, "chat-attach")
            .iter()
            .any(|(_, key)| key == "chat-attach-mark"),
        "the press that can go shows the mark's colours"
    );
    let task = task(&rt);
    // The chat budget is spent: the composer closes.
    let log = console::models::ChatLog {
        chat_usd: 3.0,
        ..crate::scenes::chat_log()
    };
    rt.update(move |s, _| {
        let effects = s.lobby.open_chat(&ChatKey::main(&task));
        if let [LobbyEffect::FetchChat { ticket, .. }] = effects[..] {
            s.lobby.apply(console::lobby::LobbyEvent::ChatRead {
                key: ChatKey::main(&task),
                ticket,
                result: Ok(log.clone()),
            });
        }
    });
    settle(&mut rt);
    assert!(disabled(&rt, "chat-attach"), "the attach press is off");
    let drawn = inside(&rt, "chat-attach");
    assert!(
        drawn.iter().any(|(_, key)| key == "mark-plain")
            && !drawn.iter().any(|(_, key)| key == "chat-attach-mark"),
        "an off press shows the mark in the plain ink only: {drawn:?}"
    );
    let refusal = rt
        .state
        .attach_refusal(&Composer::Chat(ChatKey::main(
            &rt.state.page_task().expect("a session page"),
        )))
        .expect("the composer is closed");
    assert_eq!(
        help(&rt, "chat-attach"),
        refusal,
        "its help gives the reason"
    );
    click(&mut rt, "chat-attach");
    assert!(
        !has(&rt, "chat-attach-menu-menu"),
        "an off press opens no menu"
    );
    let remove = keys(&rt)
        .into_iter()
        .find(|k| k.starts_with("chat-chip-remove-"))
        .expect("a remove button");
    assert!(disabled(&rt, &remove), "the remove button is off");
}

/// The operator, 2026-11-27: "replace the paperclip icon with the protean icon on chat as well".
/// In the Chat tab and on the Chat page the attach press is the Protean mark at the composer's
/// leading end, where the run indicator sits in the thought composer; its menu is the same.
/// Home keeps its paperclip: it has no mark inside it.
#[test]
fn the_chat_attach_press_is_the_mark_and_its_menu_adds_a_file() {
    for scene in [attach_chat, chat_page_files] {
        let rt = branded(scene);
        let drawn = inside(&rt, "chat-attach");
        assert!(
            !drawn.iter().any(|(role, _)| *role == "icon"),
            "the chat's attach press draws an icon: {drawn:?}"
        );
        assert!(
            drawn.iter().any(|(_, key)| key == "chat-attach-mark"),
            "the chat's attach press has no mark: {drawn:?}"
        );
        let [_, _, w, h] = rect(&rt, "chat-attach");
        assert_eq!((w, h), (26.0, 26.0), "the mark sits in the face's circle");
        assert_eq!(words(&rt, "chat-attach"), "Attach files");
        assert!(
            help(&rt, "chat-attach").contains("up to 20 files · 25.2 MB each"),
            "the press gives the limits"
        );
    }
    // The mark sits on the field's baseline row as the run indicator does: the same space under
    // it and the same space to the field.
    let rt = runtime(attach_chat);
    let (chat, chat_row, chat_field) = (
        rect(&rt, "chat-attach"),
        rect(&rt, "chat-composer-row"),
        rect(&rt, "chat-composer"),
    );
    let (run, think_row, think_field) = (
        rect(&rt, "run-indicator"),
        rect(&rt, "think-row"),
        rect(&rt, "composer"),
    );
    assert_eq!(
        (
            chat_row[1] + chat_row[3] - (chat[1] + chat[3]),
            chat_field[0] - (chat[0] + chat[2]),
            chat[0] - chat_row[0],
        ),
        (
            think_row[1] + think_row[3] - (run[1] + run[3]),
            think_field[0] - (run[0] + run[2]),
            run[0] - think_row[0],
        )
    );
    // Home keeps its paperclip.
    let home = runtime(attach_home);
    assert!(
        inside(&home, "home-attach")
            .iter()
            .any(|(role, _)| *role == "icon"),
        "Home's press is the paperclip"
    );
    // The menu adds a file to the chat's composer.
    let mut rt = runtime(attach_chat);
    let task = task(&rt);
    click(&mut rt, "chat-attach");
    let items: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("chat-attach-menu-item"))
        })
        .filter_map(|e| e.label)
        .collect();
    assert_eq!(items, ["Add a file…", "Paste from clipboard"]);
    click(&mut rt, "chat-attach-menu-item0");
    assert!(
        !has(&rt, "chat-attach-menu-menu"),
        "the menu closes at the pick"
    );
    let (kind, _) = rt.file_dialog().expect("the file dialog is open");
    assert_eq!(kind, FileDialogKind::Open);
    rt.resolve_file_dialog(Some(PathBuf::from("/fixture/model.step")))
        .expect("answer");
    settle(&mut rt);
    let reads: Vec<(Composer, PathBuf)> = files_effects(&rt)
        .into_iter()
        .filter_map(|e| match e {
            FilesEffect::Read { composer, path, .. } => Some((composer, path)),
            _ => None,
        })
        .collect();
    assert_eq!(
        reads,
        [(
            Composer::Chat(ChatKey::main(&task)),
            PathBuf::from("/fixture/model.step")
        )]
    );
}

#[test]
fn without_chat_stream_the_chat_composer_has_no_attach_press_and_takes_no_drop() {
    let mut rt = runtime(attach_chat);
    let task = task(&rt);
    // The lobby answers again without `chat_stream`: its `POST /chat` reads no `files`.
    let mut index = rt.state.lobby.index().cloned().expect("an index");
    index.capabilities.retain(|c| c != "chat_stream");
    rt.update(move |s, _| {
        s.lobby.apply(console::lobby::LobbyEvent::Index {
            index: index.clone(),
            now: std::time::Instant::now(),
        });
    });
    settle(&mut rt);
    assert!(!has(&rt, "chat-attach"), "the chat composer has no press");
    assert!(!has(&rt, "chat-chips"), "nor chips");
    click(&mut rt, "run-indicator");
    assert_eq!(
        run_item(&rt, "Add a file…"),
        "run-menu-item0",
        "the thought composer keeps its file items"
    );
    click(&mut rt, "run-indicator");
    rt.state.lobby_queued.clear();
    let [x, y, w, h] = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("chat-transcript"))
        .expect("the transcript")
        .rect;
    rt.drop_files(
        vec![PathBuf::from("/fixture/two.txt")],
        Some((x + w / 2.0, y + h / 2.0)),
    );
    settle(&mut rt);
    assert!(
        !files_effects(&rt).iter().any(|e| matches!(
            e,
            FilesEffect::Read { composer, .. } if *composer == Composer::Chat(ChatKey::main(&task))
        )),
        "the chat's composer takes no drop"
    );
}

#[test]
fn a_sent_chip_opens_its_file_in_the_panels_reader() {
    let mut rt = runtime(attach_thought);
    assert_eq!(words(&rt, "thought-1-file-0"), "brief.pdf, PDF · 482.1 KB");
    click(&mut rt, "thought-1-file-0");
    let task = task(&rt);
    let document = rt.state.page.document(&task).cloned().expect("the reader");
    assert!(console::lobby::is_operator_file(&document));
    assert_eq!(document.path, "brief.pdf");
    assert!(
        files_effects(&rt)
            .iter()
            .any(|e| matches!(e, FilesEffect::Content { key, .. } if key.tip == "f1")),
        "the bytes are asked through the lobby"
    );
}

#[test]
fn a_removed_file_shows_as_removed_on_the_sent_turn() {
    let mut rt = runtime(attach_thought);
    let task = task(&rt);
    rt.update(move |s, _| {
        let effects = s
            .lobby
            .open_files(&console::chat_key::FileStore::session(&task));
        let [LobbyEffect::Files(FilesEffect::List { ticket, .. })] = effects[..] else {
            panic!("one list read: {effects:?}")
        };
        s.lobby.apply(console::lobby::LobbyEvent::Files(
            console::lobby::FilesEvent::Listed {
                store: Some(console::chat_key::FileStore::session(&task)),
                ticket,
                result: Ok(console::models::FileIndex::default()),
            },
        ));
    });
    settle(&mut rt);
    assert_eq!(words(&rt, "thought-1-file-0"), "f1, Removed");
}

#[test]
fn the_documents_tab_lists_the_added_files_and_a_removal_confirms_first() {
    let mut rt = runtime(documents_files);
    assert_eq!(
        words(&rt, "added-capacity"),
        "6 of 20 files · 89.1 MB of 104.9 MB"
    );
    click(&mut rt, "added-remove-0");
    let Dialog::RemoveFile(confirmation) = &rt.state.dialog else {
        panic!("the removal confirms first")
    };
    assert_eq!(confirmation.title, "Remove brief.pdf?");
    assert!(
        !files_effects(&rt)
            .iter()
            .any(|e| matches!(e, FilesEffect::Remove { .. })),
        "nothing goes before Confirm"
    );
    click(&mut rt, "dialog-confirm");
    assert!(
        files_effects(&rt)
            .iter()
            .any(|e| matches!(e, FilesEffect::Remove { id, .. } if id == "f1"))
    );
    assert!(
        disabled(&rt, "added-remove-0"),
        "its press waits for the answer"
    );
}

#[test]
fn save_a_copy_asks_the_save_dialog_and_writes_the_readers_bytes_off_the_main_thread() {
    let mut rt = runtime(documents_files);
    click(&mut rt, "added-row-1");
    let task = task(&rt);
    let key = files_effects(&rt)
        .into_iter()
        .find_map(|e| match e {
            FilesEffect::Content { key, generation } => Some((key, generation)),
            _ => None,
        })
        .expect("the bytes are asked");
    assert!(disabled(&rt, "doc-save-copy"), "no bytes yet");
    rt.update(move |s, tx| {
        s.apply_lobby(console::lobby::LobbyEvent::Document {
            key: key.0.clone(),
            generation: key.1,
            state: DocumentState::Ready(b"# Notes\n".to_vec().into()),
        });
        s.settle(tx);
    });
    settle(&mut rt);
    assert!(!disabled(&rt, "doc-save-copy"));
    assert_eq!(words(&rt, "reader-title"), "notes.md");
    click(&mut rt, "doc-save-copy");
    let (kind, options) = rt.file_dialog().expect("the save dialog");
    assert_eq!(kind, FileDialogKind::Save);
    assert_eq!(options.file_name.as_deref(), Some("notes.md"));
    let chosen = PathBuf::from("/fixture/copy of notes.md");
    rt.resolve_file_dialog(Some(chosen.clone()))
        .expect("answer");
    settle(&mut rt);
    let saved: Vec<(PathBuf, Vec<u8>)> = files_effects(&rt)
        .into_iter()
        .filter_map(|e| match e {
            FilesEffect::Save { path, bytes } => Some((path, bytes.0.to_vec())),
            _ => None,
        })
        .collect();
    assert_eq!(saved, [(chosen, b"# Notes\n".to_vec())]);
    assert_eq!(rt.state.page_task().as_deref(), Some(task.as_str()));
}

#[test]
fn the_file_menu_attaches_to_the_pages_composer() {
    let entries = |rt: &Runtime<State>| crate::menus::entries(&rt.state);
    let home_rt = runtime(home);
    let add = crate::menus::find(&entries(&home_rt), "file-add-file").expect("the item");
    assert!(!add.enabled, "a lobby with no files: off");
    let paste = crate::menus::find(&entries(&home_rt), "file-paste-files").expect("the item");
    assert_eq!(paste.key, Some("cmd+shift+v"));
    let mut rt = runtime(attach_thought);
    let add = crate::menus::find(&entries(&rt), "file-add-file").expect("the item");
    assert!(add.enabled);
    rt.update(move |s, tx| (add.action)(s, tx));
    settle(&mut rt);
    assert_eq!(
        rt.file_dialog().map(|(kind, _)| kind),
        Some(FileDialogKind::Open)
    );
    rt.resolve_file_dialog(None).expect("a cancel");
    settle(&mut rt);
    let rt = runtime(attach_home);
    assert_eq!(rt.state.page_composer(), Some(Composer::Home));
    let documents = runtime(panel_documents);
    assert!(
        !has(&documents, "added-group"),
        "no files capability, one list"
    );
    let chat = runtime(chat_turns);
    assert!(!has(&chat, "chat-attach"));
}

#[test]
fn a_refused_chip_is_marked_invalid() {
    let rt = runtime(attach_home);
    let draft = rt.state.lobby.draft(&Composer::Home).expect("the draft");
    let refused = draft
        .files()
        .iter()
        .find(|f| matches!(f.phase, FilePhase::Refused(_)))
        .expect("a refused file");
    let tree = rt.accessibility_json();
    let node = crate::scenes::tests::find(&tree, &format!("home-chip-{}", refused.local))
        .expect("its chip");
    assert!(
        node["states"]
            .as_array()
            .is_some_and(|s| s.iter().any(|x| x == "invalid")),
        "{node}"
    );
}

/// The kit's menu cuts a label that is wider than the menu. At the kit's default width the
/// attach menu showed "Paste from clip…": the menu of Home and of the chat is wide enough for
/// its longest label and its key.
#[test]
fn the_attach_menu_of_home_and_of_the_chat_is_wide_enough_for_paste_from_clipboard() {
    for (scene, press) in [
        (attach_home as fn(&mut State), "home-attach"),
        (attach_chat, "chat-attach"),
    ] {
        let mut rt = runtime(scene);
        click(&mut rt, press);
        let item = format!("{press}-menu-item1");
        let row = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(item.as_str()))
            .unwrap_or_else(|| panic!("no {item}"));
        assert!(
            row.rect[2] >= 230.0,
            "{item} is {} points wide: the label is cut",
            row.rect[2]
        );
    }
}

/// The first element whose path ends with `tail`.
fn rect_at(rt: &Runtime<State>, tail: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.path.ends_with(tail))
        .unwrap_or_else(|| panic!("no element at {tail}"))
        .rect
}

#[test]
fn the_mark_of_a_composer_sits_as_far_from_the_text_as_from_the_capsules_edge() {
    // The operator, 2026-11-30: the space between the mark and the text is the space between
    // the mark and the capsule's left side. The thought bar's run indicator and the chat
    // composer's attach press have one placement. The mark is the face inside its press.
    let cases = [
        (
            attach_thought as fn(&mut State),
            "think-row",
            "run-indicator",
        ),
        (chat_page_files, "chat-composer-row", "chat-attach"),
    ];
    for (scene, row, press) in cases {
        let rt = runtime(scene);
        let edge = rect_at(&rt, &format!("/{row}"))[0];
        let mark = rect_at(&rt, &format!("/{press}/#0"));
        let text = rect_at(&rt, "/scroll/input")[0];
        let (from_edge, to_text) = (mark[0] - edge, text - (mark[0] + mark[2]));
        assert_eq!((mark[2], from_edge, to_text), (18.0, 10.0, 10.0), "{row}");
    }
}
