//! The aemorph page of leg C3 driven through `rune::Runtime`: the gate, the sheet's two forms
//! with their presses, refusals and creates, the place after a start and after a move, the chat
//! menu's item, the two texts with Edit, Save, Cancel, the count, the bound and the updating
//! words, a `409` that keeps the draft, the pointer as a link and its press, the log with Show all
//! runs, an opened change and its restore, the line under a reply, the read again while updating,
//! the updating mark and the empty group.

use super::*;
use crate::menus;
use crate::scenes::aemorphs::{aemorph_page as c2_page, aemorph_sidebar};
use crate::scenes::tests::{click, disabled, keys, runtime, settle};
use console::lobby::{ChatPlace, HomePage};
use console::models::aemorph::AemorphLogRow;
use console::record::aemorph::{CREATE_AND_MOVE, FROM_CHAT};
use console::record::aemorph_keeper::{DID_NOT_UPDATE, UPDATING};
use console::wire::BrainError;
use rune::{Key, KeyEvent, Mods, Runtime};

fn has(rt: &Runtime<State>, key: &str) -> bool {
    keys(rt).iter().any(|k| k == key)
}

fn count(rt: &Runtime<State>, key: &str) -> usize {
    keys(rt).iter().filter(|k| *k == key).count()
}

/// The text, else the label, of the first element keyed `key`.
fn words(rt: &Runtime<State>, key: &str) -> String {
    let e = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key}"));
    e.text.or(e.label).unwrap_or_default()
}

/// The texts of the elements inside the element keyed `key`, in their order, joined by a space.
fn texts_in(rt: &Runtime<State>, key: &str) -> String {
    let texts: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| e.path.split('/').any(|part| part == key))
        .filter_map(|e| e.text)
        .collect();
    texts.join(" ")
}

/// A press on the element whose text is `text`.
fn press_text(rt: &mut Runtime<State>, text: &str) {
    let (x, y) = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some(text))
        .map(|e| (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0))
        .unwrap_or_else(|| panic!("no element with the text {text}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

/// The lobby's answer `event` lands as the pump lands it.
fn land(rt: &mut Runtime<State>, event: LobbyEvent) {
    rt.update(move |s, tx| {
        s.apply_lobby(event);
        s.settle(tx);
    });
    settle(rt);
}

/// The effects that the presses queued, and none after.
fn queued(rt: &mut Runtime<State>) -> Vec<LobbyEffect> {
    std::mem::take(&mut rt.state.lobby_queued)
}

fn type_text(rt: &mut Runtime<State>, words: &str) {
    for c in words.chars() {
        rt.key(KeyEvent {
            key: Key::Text(c.to_string()),
            mods: Mods::default(),
        });
    }
    settle(rt);
}

#[test]
fn a_lobby_without_the_keeper_draws_leg_c2s_app() {
    for scene in [c2_page, aemorph_sidebar] {
        let rt = runtime(scene);
        for gone in [
            "aemorph-group-new",
            "aemorph-instructions",
            "aemorph-memory",
            "aemorph-changes",
            "aemorph-keeper-spend",
            "aemorph-updating",
            "aemorph-page-updating",
        ] {
            assert!(!has(&rt, gone), "{gone}");
        }
        assert!(menus::find(&menus::entries(&rt.state), menus::NEW_AEMORPH_ITEM).is_none());
    }
    let mut rt = runtime(c2_page);
    click(&mut rt, "aemorph-page-chat-c8e1a2b3d4f50001");
    assert!(!has(&rt, "aemorph-chat-change"), "no line under a reply");
}

#[test]
fn new_aemorph_opens_the_sheet_from_the_head_the_file_menu_and_the_empty_row() {
    let mut rt = runtime(aemorph_empty_group);
    assert!(has(&rt, "aemorph-empty-new") && has(&rt, "aemorph-group-new"));
    click(&mut rt, "aemorph-empty-new");
    assert_eq!(rt.state.dialog, Dialog::StartAemorph);
    assert!(has(&rt, "aemorph-sheet-name") && !has(&rt, "aemorph-sheet-move"));
    click(&mut rt, "dialog-cancel");
    assert_eq!(rt.state.dialog, Dialog::Closed);
    assert!(rt.state.lobby.start_sheet().is_none());
    click(&mut rt, "aemorph-group-new");
    assert_eq!(rt.state.dialog, Dialog::StartAemorph);
    rt.update(|s, _| s.cancel());
    let item = menus::find(&menus::entries(&rt.state), menus::NEW_AEMORPH_ITEM)
        .expect("File > New Aemorph…");
    assert!(item.enabled && item.menu == "File");
    rt.update(move |s, tx| (item.action)(s, tx));
    settle(&mut rt);
    assert_eq!(rt.state.dialog, Dialog::StartAemorph);
}

#[test]
fn the_sheet_from_scratch_creates_and_the_new_page_shows() {
    let mut rt = runtime(aemorph_empty_group);
    click(&mut rt, "aemorph-group-new");
    assert!(disabled(&rt, "aemorph-sheet-create"), "no name yet");
    type_text(&mut rt, "Physics");
    rt.update(|s, _| s.aemorphs.page.about = rune::TextEdit::new(PHYSICS_ABOUT));
    settle(&mut rt);
    assert!(!disabled(&rt, "aemorph-sheet-create"));
    queued(&mut rt);
    click(&mut rt, "aemorph-sheet-create");
    let effects = queued(&mut rt);
    let [LobbyEffect::Aemorphs(AemorphEffect::Create { id, name, about })] = &effects[..] else {
        panic!("one create: {effects:?}");
    };
    assert_eq!((name.as_str(), about.as_str()), ("Physics", PHYSICS_ABOUT));
    let mut made = calculus_page();
    made.id = PHYSICS.into();
    made.name = "Physics".into();
    land(
        &mut rt,
        LobbyEvent::Aemorphs(AemorphEvent::Created {
            id: *id,
            result: Ok(made),
        }),
    );
    assert_eq!(rt.state.dialog, Dialog::Closed);
    assert_eq!(
        rt.state.lobby.home_page(),
        HomePage::Aemorph(PHYSICS.into())
    );
    assert!(
        rt.state.aemorphs.open.is_open(PHYSICS),
        "open in the sidebar"
    );
    assert!(has(&rt, "aemorph-page") && has(&rt, "aemorph-instructions"));
}

#[test]
fn a_refusal_shows_in_the_sheet_in_the_lobbys_words_and_the_sheet_stays() {
    let mut rt = runtime(aemorph_new);
    queued(&mut rt);
    click(&mut rt, "aemorph-sheet-create");
    let effects = queued(&mut rt);
    let [LobbyEffect::Aemorphs(AemorphEffect::Create { id, .. })] = &effects[..] else {
        panic!("one create: {effects:?}");
    };
    assert!(
        disabled(&rt, "aemorph-sheet-create"),
        "once, while it is on its way"
    );
    land(
        &mut rt,
        LobbyEvent::Aemorphs(AemorphEvent::Created {
            id: *id,
            result: Err(BrainError::Refused {
                status: 400,
                error: "name must be a string of 1 to 50 characters".into(),
            }),
        }),
    );
    assert_eq!(rt.state.dialog, Dialog::StartAemorph);
    assert_eq!(
        words(&rt, "aemorph-sheet-refusal"),
        "name must be a string of 1 to 50 characters"
    );
    assert_eq!(
        rt.state.aemorphs.page.name.text, "Physics",
        "the fields stay"
    );
}

#[test]
fn make_an_aemorph_from_this_chat_is_in_the_chats_menu_and_the_moved_chat_shows_under_it() {
    let mut rt = runtime(aemorph_empty_group);
    click(&mut rt, "chat-page-menu");
    press_text(&mut rt, FROM_CHAT);
    assert_eq!(rt.state.dialog, Dialog::StartAemorph);
    assert!(has(&rt, "aemorph-sheet-move"));
    assert_eq!(words(&rt, "aemorph-sheet-create"), CREATE_AND_MOVE);
    assert_eq!(
        rt.state.aemorphs.page.name.text,
        "Summarize the lecture notes"
    );
    rt.update(|s, _| s.aemorphs.page.about = rune::TextEdit::new("The lectures."));
    settle(&mut rt);
    queued(&mut rt);
    click(&mut rt, "aemorph-sheet-create");
    let effects = queued(&mut rt);
    let [LobbyEffect::Aemorphs(AemorphEffect::CreateFrom { id, from, .. })] = &effects[..] else {
        panic!("one create from a chat: {effects:?}");
    };
    assert_eq!(from.as_str(), LECTURE);
    let mut made = calculus_page();
    made.id = PHYSICS.into();
    made.name = "Summarize the lecture notes".into();
    made.moved = Some(LECTURE.into());
    land(
        &mut rt,
        LobbyEvent::Aemorphs(AemorphEvent::Created {
            id: *id,
            result: Ok(made),
        }),
    );
    let moved = ChatKey::aemorph(PHYSICS, ThreadId::parse(LECTURE).unwrap());
    assert_eq!(rt.state.lobby.chat_place(), ChatPlace::Chat(PHYSICS.into()));
    assert_eq!(
        rt.state.lobby.open_key(&ChatHome::Aemorph(PHYSICS.into())),
        moved
    );
    assert!(rt.state.aemorphs.open.is_open(PHYSICS));
    let loose = rt.state.lobby.thread_list(&ChatHome::Home);
    assert!(loose.shown().all(|r| r.key.thread.as_str() != LECTURE));
    // A chat of an aemorph has no such item.
    let mut rt = runtime(aemorph_chat_updated);
    click(&mut rt, "chat-page-menu");
    assert!(
        rt.elements()
            .iter()
            .all(|e| e.text.as_deref() != Some(FROM_CHAT)),
        "only a chat of the chat home"
    );
}

#[test]
fn the_page_shows_both_texts_the_pointers_as_links_the_log_and_the_spend() {
    let rt = runtime(aemorph_page_full);
    for key in [
        "aemorph-instructions",
        "aemorph-memory",
        "aemorph-page-chats",
        "aemorph-changes",
        "aemorph-keeper-spend",
    ] {
        assert!(has(&rt, key), "{key}");
    }
    // The order of A10: Instructions, Memory, Chats, Changes.
    let top = |key: &str| rt.find(key).map(|(_, y)| y).unwrap_or(f32::MAX);
    assert!(top("aemorph-instructions") < top("aemorph-memory"));
    assert!(top("aemorph-memory") < top("aemorph-page-chats"));
    assert!(top("aemorph-page-chats") < top("aemorph-changes"));
    assert_eq!(count(&rt, "aemorph-change-row"), 4, "the four changes");
    assert_eq!(
        words(&rt, "aemorph-keeper-spend"),
        "The keeper spent $0.04 on this aemorph."
    );
    let links: Vec<Option<String>> = rt
        .state
        .lobby
        .memory_pointers(CALCULUS)
        .into_iter()
        .map(|(_, title)| title)
        .collect();
    assert_eq!(
        links,
        [
            Some("Ratio test practice".to_string()),
            Some("Ratio test practice".to_string()),
            Some("Radius of convergence".to_string())
        ]
    );
}

#[test]
fn a_pointers_press_opens_its_chat_at_its_message() {
    let mut rt = runtime(aemorph_page_full);
    let url = console::record::pointers::url(RATIO, 4);
    rt.update(move |s, tx| s.open_pointer(CALCULUS, &url, tx));
    settle(&mut rt);
    let key = chat_of(CALCULUS, RATIO);
    assert_eq!(
        rt.state.lobby.home_page(),
        HomePage::Conversation(key.clone())
    );
    assert!(
        rt.state.aemorphs.page.goto.is_none(),
        "the transcript was read: it scrolled"
    );
    assert!(has(&rt, "chat-turn-3"), "the message of line 4 is turn 3");
    assert_eq!(rt.state.lobby.pointer_index(&key, 4), Some(3));
}

#[test]
fn edit_gives_a_field_with_the_count_and_cancel_and_save_close_it() {
    let mut rt = runtime(aemorph_page_full);
    click(&mut rt, "aemorph-memory-edit");
    assert!(has(&rt, "aemorph-memory-field"));
    let chars = calculus_page().memory.chars().count();
    assert_eq!(
        words(&rt, "aemorph-memory-count"),
        format!("{chars} / 12,000")
    );
    assert!(
        !has(&rt, "aemorph-memory-edit"),
        "Edit gives way to Save and Cancel"
    );
    click(&mut rt, "aemorph-memory-cancel");
    assert!(!has(&rt, "aemorph-memory-field"));
    assert!(queued(&mut rt).is_empty(), "Cancel sends nothing");
    click(&mut rt, "aemorph-memory-edit");
    rt.update(|s, _| {
        s.aemorphs
            .page
            .field_mut(CALCULUS, AemorphText::Memory)
            .text = "Focus: series.".into()
    });
    settle(&mut rt);
    click(&mut rt, "aemorph-memory-save");
    let effects = queued(&mut rt);
    let [
        LobbyEffect::Aemorphs(AemorphEffect::Text {
            id, text, value, ..
        }),
    ] = &effects[..]
    else {
        panic!("one save: {effects:?}");
    };
    assert_eq!(
        (*text, value.as_str()),
        (AemorphText::Memory, "Focus: series.")
    );
    let mut saved = calculus_page();
    saved.memory = "Focus: series.".into();
    land(
        &mut rt,
        LobbyEvent::Aemorphs(AemorphEvent::TextSet {
            id: *id,
            aemorph: CALCULUS.into(),
            text: AemorphText::Memory,
            result: Ok(saved),
        }),
    );
    assert!(!has(&rt, "aemorph-memory-field"));
    assert_eq!(texts_in(&rt, "aemorph-memory-text"), "Focus: series.");
}

#[test]
fn over_the_bound_save_is_off_with_the_reason_and_near_it_the_count_shows() {
    let mut rt = runtime(aemorph_editing);
    let near = near_bound().chars().count();
    assert!((11_800..=12_000).contains(&near));
    assert!(words(&rt, "aemorph-memory-count").ends_with("/ 12,000"));
    assert!(!disabled(&rt, "aemorph-memory-save"), "under the bound");
    rt.update(|s, _| {
        s.aemorphs
            .page
            .field_mut(CALCULUS, AemorphText::Memory)
            .text = "x".repeat(12_001)
    });
    settle(&mut rt);
    assert_eq!(words(&rt, "aemorph-memory-count"), "12,001 / 12,000");
    assert!(disabled(&rt, "aemorph-memory-save"));
    assert_eq!(
        words(&rt, "aemorph-memory-note"),
        "The memory is longer than 12,000 characters. Make the text shorter to save it."
    );
}

#[test]
fn a_409_keeps_the_draft_with_the_updating_words() {
    let mut rt = runtime(aemorph_editing);
    click(&mut rt, "aemorph-memory-save");
    let effects = queued(&mut rt);
    let [LobbyEffect::Aemorphs(AemorphEffect::Text { id, .. })] = &effects[..] else {
        panic!("one save: {effects:?}");
    };
    land(
        &mut rt,
        LobbyEvent::Aemorphs(AemorphEvent::TextSet {
            id: *id,
            aemorph: CALCULUS.into(),
            text: AemorphText::Memory,
            result: Err(BrainError::Refused {
                status: 409,
                error: format!("aemorph {CALCULUS} is updating"),
            }),
        }),
    );
    assert!(has(&rt, "aemorph-memory-field"), "the field stays");
    assert_eq!(
        rt.state
            .aemorphs
            .page
            .field(CALCULUS, AemorphText::Memory)
            .text,
        near_bound(),
        "with its draft"
    );
    assert_eq!(words(&rt, "aemorph-memory-note"), UPDATING);
    assert!(disabled(&rt, "aemorph-memory-save"));
}

/// The page of Calculus II is read again, and the read lands with `result`.
fn read_again(rt: &mut Runtime<State>, result: Result<Aemorph, BrainError>) {
    let effects = rt.state.lobby.open_aemorph_page(CALCULUS);
    let ticket = effects.iter().find_map(|e| match e {
        LobbyEffect::Aemorphs(AemorphEffect::Read { ticket, .. }) => Some(*ticket),
        _ => None,
    });
    land(
        rt,
        LobbyEvent::Aemorphs(AemorphEvent::Read {
            aemorph: CALCULUS.into(),
            ticket: ticket.expect("a read"),
            result,
        }),
    );
}

#[test]
fn a_failed_read_keeps_the_texts_the_log_and_an_open_field_and_says_why_in_one_line() {
    let mut rt = runtime(aemorph_page_full);
    click(&mut rt, "aemorph-memory-edit");
    let draft = "Focus: series, and my own words.";
    rt.update(move |s, _| {
        s.aemorphs
            .page
            .field_mut(CALCULUS, AemorphText::Memory)
            .text = draft.into()
    });
    settle(&mut rt);
    let refused = BrainError::Refused {
        status: 500,
        error: "aemorph texts: the file cannot be read".into(),
    };
    read_again(&mut rt, Err(refused));
    assert_eq!(
        texts_in(&rt, "aemorph-instructions-text"),
        texts_in(&runtime(aemorph_page_full), "aemorph-instructions-text"),
        "the instructions still show"
    );
    assert!(has(&rt, "aemorph-memory-field"), "the open field stays");
    assert_eq!(
        rt.state
            .aemorphs
            .page
            .field(CALCULUS, AemorphText::Memory)
            .text,
        draft,
        "with its words"
    );
    assert_eq!(count(&rt, "aemorph-change-row"), 4, "the log still shows");
    assert_eq!(
        words(&rt, "aemorph-page-read-error"),
        "The aemorph could not be read again: aemorph texts: the file cannot be read"
    );
    let top = |key: &str| rt.find(key).map(|(_, y)| y).unwrap_or(f32::MAX);
    assert!(
        top("aemorph-page-read-error") < top("aemorph-instructions"),
        "the line is at the top of the sections"
    );
    // The next good read removes the line.
    read_again(&mut rt, Ok(calculus_page()));
    assert!(!has(&rt, "aemorph-page-read-error"));
    assert!(has(&rt, "aemorph-memory-field"));
}

#[test]
fn a_new_aemorph_while_its_keeper_writes_says_so_and_edit_is_off() {
    let rt = runtime(aemorph_updating);
    assert_eq!(
        rt.state.lobby.home_page(),
        HomePage::Aemorph(PHYSICS.into())
    );
    assert!(
        has(&rt, "aemorph-page-updating"),
        "the mark beside the name"
    );
    assert!(has(&rt, "aemorph-updating"), "the mark at its row's end");
    assert_eq!(
        texts_in(&rt, "aemorph-instructions-text"),
        "Writing the instructions…"
    );
    assert!(disabled(&rt, "aemorph-instructions-edit"));
    assert!(disabled(&rt, "aemorph-memory-edit"));
    assert_eq!(words(&rt, "aemorph-instructions-updating"), UPDATING);
}

#[test]
fn the_aemorph_is_read_again_while_it_updates_and_no_more_at_idle() {
    let mut rt = runtime(aemorph_updating);
    queued(&mut rt);
    rt.update(|s, tx| s.tick_aemorphs(10.0, tx));
    assert!(queued(&mut rt).is_empty(), "the first tick sets the time");
    rt.update(|s, tx| s.tick_aemorphs(12.5, tx));
    let effects = queued(&mut rt);
    let read = effects.iter().find_map(|e| match e {
        LobbyEffect::Aemorphs(AemorphEffect::Read { aemorph, ticket }) if aemorph == PHYSICS => {
            Some(*ticket)
        }
        _ => None,
    });
    let ticket = read.expect("the page is read again");
    let mut idle = calculus_page();
    idle.id = PHYSICS.into();
    land(
        &mut rt,
        LobbyEvent::Aemorphs(AemorphEvent::Read {
            aemorph: PHYSICS.into(),
            ticket,
            result: Ok(idle),
        }),
    );
    let list = effects.iter().find_map(|e| match e {
        LobbyEffect::Aemorphs(AemorphEffect::List { ticket }) => Some(*ticket),
        _ => None,
    });
    if let Some(ticket) = list {
        let mut index = aemorph_index();
        let mut made = calculus_page().summary();
        made.id = PHYSICS.into();
        index.aemorphs.insert(0, made);
        land(
            &mut rt,
            LobbyEvent::Aemorphs(AemorphEvent::Listed {
                ticket,
                result: Ok(index),
            }),
        );
    }
    assert!(!rt.state.lobby.aemorph_updating(PHYSICS));
    queued(&mut rt);
    rt.update(|s, tx| s.tick_aemorphs(20.0, tx));
    assert!(queued(&mut rt).is_empty(), "no more reads");
    assert_eq!(rt.state.lobby.poll_due(), None);
    assert!(!has(&rt, "aemorph-page-updating"));
}

#[test]
fn show_all_runs_shows_each_row_and_a_row_opens_its_change() {
    let mut rt = runtime(aemorph_page_full);
    click(&mut rt, "aemorph-changes-all");
    assert_eq!(count(&rt, "aemorph-change-row"), 6, "each run");
    click(&mut rt, "aemorph-changes-all");
    assert_eq!(count(&rt, "aemorph-change-row"), 4);
    queued(&mut rt);
    click(&mut rt, "aemorph-change-row");
    let effects = queued(&mut rt);
    assert!(
        matches!(
            &effects[..],
            [LobbyEffect::Aemorphs(AemorphEffect::Entry { entry: 6, .. })]
        ),
        "{effects:?}"
    );
    assert!(has(&rt, "aemorph-change-open"));
    assert_eq!(rt.state.lobby.opened_change(CALCULUS), Some(6));
}

#[test]
fn an_opened_change_marks_its_parts_and_its_restore_goes_with_no_dialog() {
    let mut rt = runtime(aemorph_change);
    assert!(has(&rt, "aemorph-change-memory-before") && has(&rt, "aemorph-change-memory-after"));
    assert!(words(&rt, "aemorph-change-restore-memory").contains("Restore the memory"));
    queued(&mut rt);
    click(&mut rt, "aemorph-change-restore-memory");
    assert_eq!(rt.state.dialog, Dialog::Closed, "no dialog");
    let effects = queued(&mut rt);
    let [
        LobbyEffect::Aemorphs(AemorphEffect::Restore {
            id,
            aemorph,
            entry,
            text,
        }),
    ] = &effects[..]
    else {
        panic!("one restore: {effects:?}");
    };
    assert_eq!(
        (aemorph.as_str(), *entry, *text),
        (THESIS, 3, AemorphText::Memory)
    );
    let (mut page, _) = super::thesis();
    page.memory = "Focus: the outline of chapter 2.\n".into();
    let mut row: AemorphLogRow = page.log[0].clone();
    row.n = 4;
    row.who = "operator".into();
    row.kind = "restore".into();
    row.why = Some("Put back the memory as it was before entry 3.".into());
    page.log.insert(0, row);
    land(
        &mut rt,
        LobbyEvent::Aemorphs(AemorphEvent::Restored {
            id: *id,
            aemorph: THESIS.into(),
            text: AemorphText::Memory,
            result: Ok(page),
        }),
    );
    assert_eq!(
        texts_in(&rt, "aemorph-memory-text"),
        "Focus: the outline of chapter 2."
    );
    assert!(
        rt.state
            .toasts
            .items()
            .iter()
            .any(|t| t.title == "Memory restored"),
        "the result"
    );
    let first = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("aemorph-change-row"))
        .and_then(|e| e.label)
        .unwrap_or_default();
    assert!(
        first.contains("Put back the memory"),
        "the new row is at the top: {first}"
    );
}

#[test]
fn the_line_under_a_reply_says_the_change_and_opens_it_and_a_failure_says_so() {
    let mut rt = runtime(aemorph_chat_updated);
    assert_eq!(
        count(&rt, "aemorph-chat-change"),
        1,
        "the first reply changed nothing"
    );
    assert!(rt.find("aemorph-chat-change").is_some());
    let line = rt
        .elements()
        .into_iter()
        .filter(|e| e.path.contains("aemorph-chat-change"))
        .filter_map(|e| e.text)
        .collect::<Vec<_>>();
    assert!(
        line.iter().any(|t| t == "Aemorph updated: memory"),
        "{line:?}"
    );
    queued(&mut rt);
    click(&mut rt, "aemorph-chat-show-change");
    assert_eq!(
        rt.state.lobby.home_page(),
        HomePage::Aemorph(CALCULUS.into())
    );
    assert_eq!(rt.state.lobby.opened_change(CALCULUS), Some(6));
    // A keeper that failed for that turn: the line says that the aemorph did not update.
    let mut rt = runtime(aemorph_chat_updated);
    let mut failed = calculus_page();
    failed.log[0].changed.clear();
    failed.log[0].error = Some("timed_out".into());
    let effects = rt.state.lobby.open_aemorph_page(CALCULUS);
    let ticket = effects.iter().find_map(|e| match e {
        LobbyEffect::Aemorphs(AemorphEffect::Read { ticket, .. }) => Some(*ticket),
        _ => None,
    });
    rt.state
        .lobby
        .apply(LobbyEvent::Aemorphs(AemorphEvent::Read {
            aemorph: CALCULUS.into(),
            ticket: ticket.expect("a read"),
            result: Ok(failed),
        }));
    let key = chat_of(CALCULUS, RATIO);
    rt.update(move |s, tx| s.open_thread(&key, tx));
    settle(&mut rt);
    let texts: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(texts.iter().any(|t| t == DID_NOT_UPDATE), "{texts:?}");
}

#[test]
fn each_control_of_leg_c3_has_its_element_in_a_scene() {
    let scenes = [
        runtime(aemorph_new),
        runtime(aemorph_from_chat),
        runtime(aemorph_page_full),
        runtime(aemorph_editing),
        runtime(aemorph_updating),
        runtime(aemorph_change),
        runtime(aemorph_chat_updated),
        runtime(aemorph_empty_group),
    ];
    for control in crate::views::aemorph_log::CONTROLS {
        assert!(
            scenes.iter().any(|rt| has(rt, control)),
            "{control} is in no scene of the aemorph page"
        );
    }
}

/// The lecture's chat as the chat home has it, and as the new aemorph `PHYSICS` has it after the
/// move.
fn lecture_keys() -> (ChatKey, ChatKey) {
    let thread = ThreadId::parse(LECTURE).expect("a thread id");
    (
        ChatKey {
            home: ChatHome::Home,
            thread: thread.clone(),
        },
        ChatKey::aemorph(PHYSICS, thread),
    )
}

/// The lobby's answer of a start from the lecture's chat: the new aemorph, with `moved`.
fn moved_into_physics() -> Aemorph {
    let mut made = calculus_page();
    made.id = PHYSICS.into();
    made.name = "Summarize the lecture notes".into();
    made.moved = Some(LECTURE.into());
    made
}

/// Create and move on the sheet from the lecture's chat: the press of the create on its way.
fn create_and_move(rt: &mut Runtime<State>) -> console::PressId {
    queued(rt);
    click(rt, "aemorph-sheet-create");
    let effects = queued(rt);
    match &effects[..] {
        [LobbyEffect::Aemorphs(AemorphEffect::CreateFrom { id, .. })] => *id,
        other => panic!("one create from a chat: {other:?}"),
    }
}

/// The reads of the lists that a move asks land as the lobby gives them after it: the chat home's
/// without the lecture's chat, the new aemorph's with it.
fn lists_after_the_move(rt: &mut Runtime<State>) {
    rt.update(|s, tx| {
        let (moved, rest): (Vec<_>, Vec<_>) = super::short_home()
            .threads
            .into_iter()
            .partition(|t| t.id == LECTURE);
        for effect in std::mem::take(&mut s.lobby_queued) {
            if let LobbyEffect::FetchThreads { home, ticket } = effect {
                let threads = match &home {
                    ChatHome::Home => rest.clone(),
                    ChatHome::Aemorph(id) if id == PHYSICS => moved.clone(),
                    _ => continue,
                };
                let result = Ok(ThreadIndex {
                    threads,
                    ..ThreadIndex::default()
                });
                s.apply_lobby(LobbyEvent::ThreadsRead {
                    home,
                    ticket,
                    result,
                });
            }
        }
        s.settle(tx);
    });
    settle(rt);
}

/// The conversations that the queued questions name.
fn questions(rt: &mut Runtime<State>) -> Vec<ChatKey> {
    queued(rt)
        .into_iter()
        .filter_map(|e| match e {
            LobbyEffect::Chat { key, .. } | LobbyEffect::ChatStream { key, .. } => Some(key),
            _ => None,
        })
        .collect()
}

#[test]
fn create_and_move_then_cancel_the_move_still_lands_and_the_page_follows_the_chat() {
    let mut rt = runtime(aemorph_from_chat);
    let (old, moved) = lecture_keys();
    assert_eq!(rt.state.lobby.home_page(), HomePage::Conversation(old));
    let id = create_and_move(&mut rt);
    // Cancel while the create is on its way: the sheet closes.
    click(&mut rt, "dialog-cancel");
    assert_eq!(rt.state.dialog, Dialog::Closed);
    land(
        &mut rt,
        LobbyEvent::Aemorphs(AemorphEvent::Created {
            id,
            result: Ok(moved_into_physics()),
        }),
    );
    assert_eq!(rt.state.dialog, Dialog::Closed, "no sheet comes back");
    lists_after_the_move(&mut rt);
    // The chat is under the aemorph and not in the loose list.
    assert_eq!(
        rt.state.lobby.open_key(&ChatHome::Aemorph(PHYSICS.into())),
        moved
    );
    let under = rt
        .state
        .lobby
        .thread_list(&ChatHome::Aemorph(PHYSICS.into()));
    assert!(under.shown().any(|r| r.key == moved));
    let loose = rt.state.lobby.thread_list(&ChatHome::Home);
    assert!(
        loose
            .shown()
            .chain(&loose.archived)
            .all(|r| r.key.thread.as_str() != LECTURE)
    );
    assert!(
        rt.state.aemorphs.open.is_open(PHYSICS),
        "open in the sidebar"
    );
    // The page shows it at its new key.
    assert_eq!(
        rt.state.lobby.home_page(),
        HomePage::Conversation(moved.clone())
    );
    assert_eq!(rt.state.chat_key(), Some(moved.clone()));
    // A send from its composer names the aemorph and the thread.
    queued(&mut rt);
    click(&mut rt, "chat-composer");
    type_text(&mut rt, "One more question?");
    click(&mut rt, "chat-send");
    let sent = questions(&mut rt);
    assert_eq!(sent, std::slice::from_ref(&moved));
    assert_eq!(sent[0].home.wire(), [("aemorph", PHYSICS.to_string())]);
    assert_eq!(sent[0].wire_thread(), Some(LECTURE));
}

/// The lobby lists `files` too, with its limits; the lecture's composer has words, the focus,
/// and one file that the lobby keeps.
fn draft_on_lecture(s: &mut State) {
    let (old, _) = lecture_keys();
    let mut index = s.lobby.index().cloned().unwrap_or_default();
    index
        .capabilities
        .push(console::models::files::FILES_CAPABILITY.to_string());
    let now = std::time::Instant::now();
    for effect in s.lobby.apply(LobbyEvent::Index { index, now }) {
        if let LobbyEffect::Files(console::lobby::FilesEffect::List {
            store: None,
            ticket,
        }) = effect
        {
            let limits = include_str!("../../console/fixtures/files-limits.json");
            s.lobby
                .apply(LobbyEvent::Files(console::lobby::FilesEvent::Listed {
                    store: None,
                    ticket,
                    result: Ok(serde_json::from_str(limits).unwrap_or_default()),
                }));
        }
    }
    let composer = console::attach::Composer::Chat(old.clone());
    let bytes = console::attach::Payload(vec![7u8; 5].into());
    let effects = s
        .lobby
        .attach_bytes(&composer, "notes.pdf", bytes, None)
        .unwrap_or_default();
    for effect in effects {
        if let LobbyEffect::Files(console::lobby::FilesEffect::Upload {
            composer, local, ..
        }) = effect
        {
            let file = console::models::FileEntry {
                id: "f9".into(),
                name: "notes.pdf".into(),
                bytes: 5,
                ..console::models::FileEntry::default()
            };
            s.lobby
                .apply(LobbyEvent::Files(console::lobby::FilesEvent::Uploaded {
                    composer,
                    local,
                    result: Ok(file),
                }));
        }
    }
    let mut words = rune::TextEdit::new("And the third lecture?");
    words.focused = true;
    *s.chat.draft_mut(&old) = words;
}

#[test]
fn the_unsent_words_and_files_of_the_moved_chat_go_with_it_whether_or_not_the_sheet_is_open() {
    for cancelled in [false, true] {
        let mut rt = runtime(aemorph_from_chat);
        rt.update(|s, _| draft_on_lecture(s));
        settle(&mut rt);
        let (old, moved) = lecture_keys();
        let (old_files, moved_files) = (
            console::attach::Composer::Chat(old.clone()),
            console::attach::Composer::Chat(moved.clone()),
        );
        assert_eq!(rt.state.lobby.draft_ids(&old_files), ["f9"]);
        let id = create_and_move(&mut rt);
        if cancelled {
            click(&mut rt, "dialog-cancel");
        }
        let focused = rt.state.chat.draft(&old).focused;
        land(
            &mut rt,
            LobbyEvent::Aemorphs(AemorphEvent::Created {
                id,
                result: Ok(moved_into_physics()),
            }),
        );
        lists_after_the_move(&mut rt);
        let draft = rt.state.chat.draft(&moved);
        assert_eq!(
            draft.text, "And the third lecture?",
            "cancelled: {cancelled}"
        );
        assert_eq!(
            draft.focused,
            focused || !cancelled,
            "its focus goes with it"
        );
        assert_eq!(rt.state.lobby.draft_ids(&moved_files), ["f9"]);
        assert!(
            rt.state.chat.draft(&old).text.is_empty(),
            "the old key has none"
        );
        assert!(rt.state.lobby.draft(&old_files).is_none());
        // The page shows the moved chat with its words and its chip.
        assert!(has(&rt, "chat-composer"));
    }
}
