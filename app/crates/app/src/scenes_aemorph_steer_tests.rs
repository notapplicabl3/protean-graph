//! Steer driven through `rune::Runtime`: the gate (no press, no menu item, no request), the field
//! with its label, line and presses, the send press off for an empty text, a long text and an
//! updating aemorph, a refusal that keeps the field and its words, one press that sends once, the
//! answer that closes the field and the read again until `idle`, `Steer…` in the menu, Edit and
//! Steer not open at one time, the steer row in its three cases, the opened change with `Your
//! words`, and an archived aemorph with neither part.

use super::*;
use crate::scenes::aemorph_page::{aemorph_page_full, calculus_page};
use crate::scenes::aemorphs::{OLD, aemorph_index};
use crate::scenes::tests::{click, disabled, keys, runtime, settle};
use crate::state::MenuPlace;
use console::lobby::{AemorphEffect, AemorphEvent, LobbyEffect, SteerPhase};
use console::models::aemorph::{AemorphLogRow, AemorphMeta, AemorphText};
use console::record::aemorph_keeper::UPDATING;
use console::record::aemorph_steer::{
    DID_NOT_UPDATE, EDIT_WAITS, EMPTY, FIELD_LABEL, LINE, NO_CHANGE, STEER_ITEM, YOUR_WORDS,
    over_bound,
};
use console::wire::BrainError;
use rune::{Runtime, TextEdit};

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

/// Each text that shows now.
fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

/// Whether an element inside the element keyed `key` has the focus.
fn focused_in(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|e| e.focused && e.path.split('/').any(|part| part == key))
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

/// The steers among `effects`: their press, aemorph and words.
fn steers(effects: &[LobbyEffect]) -> Vec<(console::PressId, String, String)> {
    effects
        .iter()
        .filter_map(|e| match e {
            LobbyEffect::Aemorphs(AemorphEffect::Steer { id, aemorph, text }) => {
                Some((*id, aemorph.clone(), text.clone()))
            }
            _ => None,
        })
        .collect()
}

/// The words in the field of Steer of `id` become `words`.
fn type_steer(rt: &mut Runtime<State>, id: &str, words: &str) {
    let (id, words) = (id.to_string(), words.to_string());
    rt.update(move |s, _| s.aemorphs.page.steer_field_mut(&id).text = words);
    settle(rt);
}

/// The page of `id` is read again, and the read lands as `page`.
fn read_again(rt: &mut Runtime<State>, id: &str, page: Aemorph) {
    let effects = rt.state.lobby.open_aemorph_page(id);
    let ticket = effects.iter().find_map(|e| match e {
        LobbyEffect::Aemorphs(AemorphEffect::Read { ticket, .. }) => Some(*ticket),
        _ => None,
    });
    land(
        rt,
        LobbyEvent::Aemorphs(AemorphEvent::Read {
            aemorph: id.into(),
            ticket: ticket.expect("a read"),
            result: Ok(page),
        }),
    );
}

/// The Thesis notes of `aemorph-steered`, updating.
fn thesis_updating() -> Aemorph {
    let (mut page, _) = steered();
    page.state = "updating".into();
    page
}

#[test]
fn a_lobby_without_aemorph_steer_draws_no_steer_and_sends_none() {
    let mut rt = runtime(aemorph_page_full);
    assert!(!rt.state.lobby.serves_steer());
    for gone in ["aemorph-steer", "aemorph-steer-box", "aemorph-change-steer"] {
        assert!(!has(&rt, gone), "{gone}");
    }
    click(&mut rt, "aemorph-page-menu");
    assert!(texts(&rt).iter().any(|t| t == "Rename"), "the menu is open");
    assert!(
        !texts(&rt).iter().any(|t| t == STEER_ITEM),
        "no Steer… in the page's menu"
    );
    rt.update(|s, _| {
        s.close_aemorph_menu();
        s.toggle_aemorph_menu(CALCULUS, MenuPlace::Row(None));
    });
    settle(&mut rt);
    assert!(
        !texts(&rt).iter().any(|t| t == STEER_ITEM),
        "no Steer… in the row's menu"
    );
    // No path sends a steer.
    queued(&mut rt);
    rt.update(|s, tx| {
        s.close_aemorph_menu();
        s.steer_from_menu(CALCULUS, tx);
        *s.aemorphs.page.steer_field_mut(CALCULUS) = TextEdit::new("Shorter answers.");
        s.send_steer(CALCULUS, tx);
    });
    settle(&mut rt);
    assert!(steers(&queued(&mut rt)).is_empty(), "no request");
    assert!(!has(&rt, "aemorph-steer-box"));
}

#[test]
fn the_field_has_its_label_its_line_its_count_and_its_presses() {
    let rt = runtime(aemorph_steer);
    assert!(has(&rt, "aemorph-steer-field"));
    assert_eq!(words(&rt, "aemorph-steer-label"), FIELD_LABEL);
    assert_eq!(words(&rt, "aemorph-steer-line"), LINE);
    assert_eq!(words(&rt, "aemorph-steer-send"), "Steer");
    assert_eq!(words(&rt, "aemorph-steer-cancel"), "Cancel");
    let chars = STEER_WORDS.chars().count();
    assert_eq!(
        words(&rt, "aemorph-steer-count"),
        format!("{chars} / 8,000")
    );
    assert!(!disabled(&rt, "aemorph-steer-send"));
    assert!(!has(&rt, "aemorph-steer"), "the head's press gives way");
    assert!(
        focused_in(&rt, "aemorph-steer-field"),
        "the cursor is in it"
    );
    // The field is under the head of the Instructions, over their text.
    let top = |key: &str| rt.find(key).map(|(_, y)| y).unwrap_or(f32::MAX);
    assert!(top("aemorph-steer-field") < top("aemorph-instructions-text"));
    assert!(top("aemorph-instructions-edit") < top("aemorph-steer-field"));
    // Words in the field hold Edit back.
    assert!(disabled(&rt, "aemorph-instructions-edit"));
    assert_eq!(
        rt.state
            .lobby
            .edit_steer_refusal(CALCULUS, STEER_WORDS)
            .as_deref(),
        Some(EDIT_WAITS)
    );
}

#[test]
fn the_head_press_opens_the_field_and_cancel_closes_it_and_sends_nothing() {
    let mut rt = runtime(aemorph_steered);
    assert!(has(&rt, "aemorph-steer") && !has(&rt, "aemorph-steer-box"));
    assert!(!disabled(&rt, "aemorph-steer"));
    click(&mut rt, "aemorph-steer");
    assert!(has(&rt, "aemorph-steer-field"));
    assert!(focused_in(&rt, "aemorph-steer-field"));
    type_steer(&mut rt, THESIS, "Shorter answers.");
    queued(&mut rt);
    click(&mut rt, "aemorph-steer-cancel");
    assert!(!has(&rt, "aemorph-steer-box") && has(&rt, "aemorph-steer"));
    assert!(steers(&queued(&mut rt)).is_empty(), "Cancel sends nothing");
    assert!(
        rt.state.aemorphs.page.steer_words(THESIS).is_empty(),
        "its words go"
    );
}

#[test]
fn steer_is_off_for_an_empty_text_a_long_text_and_an_updating_aemorph() {
    let mut rt = runtime(aemorph_steered);
    click(&mut rt, "aemorph-steer");
    assert!(disabled(&rt, "aemorph-steer-send"), "an empty field");
    assert_eq!(
        rt.state.lobby.steer_refusal(THESIS, "").as_deref(),
        Some(EMPTY)
    );
    type_steer(&mut rt, THESIS, &"x".repeat(8001));
    assert!(disabled(&rt, "aemorph-steer-send"), "over the bound");
    assert_eq!(words(&rt, "aemorph-steer-count"), "8,001 / 8,000");
    assert_eq!(words(&rt, "aemorph-steer-note"), over_bound());
    type_steer(&mut rt, THESIS, &"x".repeat(8000));
    assert!(!disabled(&rt, "aemorph-steer-send"), "at the bound");
    assert!(!has(&rt, "aemorph-steer-note"));
    type_steer(&mut rt, THESIS, "Shorter answers.");
    assert!(!disabled(&rt, "aemorph-steer-send"));
    read_again(&mut rt, THESIS, thesis_updating());
    assert!(disabled(&rt, "aemorph-steer-send"), "while it updates");
    assert_eq!(words(&rt, "aemorph-steer-note"), UPDATING);
    assert!(has(&rt, "aemorph-steer-field"), "the field stays");
    assert_eq!(
        rt.state.aemorphs.page.steer_words(THESIS),
        "Shorter answers."
    );
}

#[test]
fn one_press_sends_once_and_a_refusal_keeps_the_field_and_its_words() {
    let mut rt = runtime(aemorph_steer);
    queued(&mut rt);
    click(&mut rt, "aemorph-steer-send");
    let sent = steers(&queued(&mut rt));
    let [(id, aemorph, text)] = &sent[..] else {
        panic!("one steer: {sent:?}");
    };
    assert_eq!((aemorph.as_str(), text.as_str()), (CALCULUS, STEER_WORDS));
    assert!(disabled(&rt, "aemorph-steer-send"), "on its way");
    assert!(disabled(&rt, "aemorph-steer-cancel"));
    click(&mut rt, "aemorph-steer-send");
    rt.update(|s, tx| s.send_steer(CALCULUS, tx));
    assert!(
        steers(&queued(&mut rt)).is_empty(),
        "a second press sends nothing"
    );
    let said = "text is longer than 8000 characters";
    land(
        &mut rt,
        LobbyEvent::Aemorphs(AemorphEvent::Steered {
            id: *id,
            aemorph: CALCULUS.into(),
            result: Err(BrainError::Refused {
                status: 400,
                error: said.into(),
            }),
        }),
    );
    assert!(has(&rt, "aemorph-steer-field"), "the field stays");
    assert_eq!(
        rt.state.aemorphs.page.steer_words(CALCULUS),
        STEER_WORDS,
        "with its words"
    );
    assert_eq!(words(&rt, "aemorph-steer-note"), said, "the lobby's words");
    assert!(!disabled(&rt, "aemorph-steer-send"), "it can go again");
}

#[test]
fn after_the_answer_the_field_closes_and_the_aemorph_is_read_again_until_idle() {
    let mut rt = runtime(aemorph_steer);
    queued(&mut rt);
    click(&mut rt, "aemorph-steer-send");
    let sent = steers(&queued(&mut rt));
    let [(id, ..)] = &sent[..] else {
        panic!("one steer: {sent:?}");
    };
    let mut answer = calculus_page();
    answer.state = "updating".into();
    land(
        &mut rt,
        LobbyEvent::Aemorphs(AemorphEvent::Steered {
            id: *id,
            aemorph: CALCULUS.into(),
            result: Ok(answer),
        }),
    );
    assert!(!has(&rt, "aemorph-steer-box"), "the field closes");
    assert!(rt.state.aemorphs.page.steer_words(CALCULUS).is_empty());
    assert!(has(&rt, "aemorph-page-updating"), "the page marks it");
    assert!(has(&rt, "aemorph-updating"), "the sidebar's row marks it");
    // The window's timer: within two ticks of the poll, the page is read again.
    let mut effects = queued(&mut rt);
    rt.update(|s, tx| s.tick_aemorphs(10.0, tx));
    effects.extend(queued(&mut rt));
    rt.update(|s, tx| s.tick_aemorphs(12.5, tx));
    effects.extend(queued(&mut rt));
    let ticket = effects.iter().rev().find_map(|e| match e {
        LobbyEffect::Aemorphs(AemorphEffect::Read { aemorph, ticket }) if aemorph == CALCULUS => {
            Some(*ticket)
        }
        _ => None,
    });
    // The keeper ends: the new instructions and the steer row at the top of Changes.
    let mut done = calculus_page();
    done.instructions = "Ask Socratic questions, one at a time. Write no LaTeX.".into();
    let mut row: AemorphLogRow = done.log[0].clone();
    row.n = 7;
    row.kind = "steer".into();
    row.chat = None;
    row.turn = None;
    row.steer = Some(STEER_WORDS.into());
    row.changed = vec!["instructions".into()];
    row.why = Some("Added two rules: Socratic questions, and no LaTeX.".into());
    done.log.insert(0, row);
    land(
        &mut rt,
        LobbyEvent::Aemorphs(AemorphEvent::Read {
            aemorph: CALCULUS.into(),
            ticket: ticket.expect("the page is read again"),
            result: Ok(done),
        }),
    );
    let list = effects.iter().find_map(|e| match e {
        LobbyEffect::Aemorphs(AemorphEffect::List { ticket }) => Some(*ticket),
        _ => None,
    });
    if let Some(ticket) = list {
        land(
            &mut rt,
            LobbyEvent::Aemorphs(AemorphEvent::Listed {
                ticket,
                result: Ok(aemorph_index()),
            }),
        );
    }
    assert!(!rt.state.lobby.aemorph_updating(CALCULUS));
    assert_eq!(
        texts_in(&rt, "aemorph-instructions-text"),
        "Ask Socratic questions, one at a time. Write no LaTeX."
    );
    let first = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("aemorph-change-row"))
        .and_then(|e| e.label)
        .unwrap_or_default();
    assert!(
        first.contains("Steer, Instructions, “Answer with Socratic"),
        "the new row is at the top: {first}"
    );
    queued(&mut rt);
    rt.update(|s, tx| s.tick_aemorphs(20.0, tx));
    assert!(queued(&mut rt).is_empty(), "no more reads");
    assert_eq!(rt.state.lobby.poll_due(), None);
    assert!(!has(&rt, "aemorph-page-updating"));
}

#[test]
fn steer_in_the_menu_opens_the_page_with_the_field_and_the_cursor_in_it() {
    // From the row of Calculus II while the page of Thesis notes shows.
    let mut rt = runtime(aemorph_steered);
    rt.update(|s, _| s.toggle_aemorph_menu(CALCULUS, MenuPlace::Row(None)));
    settle(&mut rt);
    queued(&mut rt);
    press_text(&mut rt, STEER_ITEM);
    assert_eq!(
        rt.state.lobby.chat_place(),
        console::lobby::ChatPlace::Page(CALCULUS.into())
    );
    // Its page is read, and the read lands.
    let effects = queued(&mut rt);
    let ticket = effects.iter().rev().find_map(|e| match e {
        LobbyEffect::Aemorphs(AemorphEffect::Read { aemorph, ticket }) if aemorph == CALCULUS => {
            Some(*ticket)
        }
        _ => None,
    });
    land(
        &mut rt,
        LobbyEvent::Aemorphs(AemorphEvent::Read {
            aemorph: CALCULUS.into(),
            ticket: ticket.expect("its page is read"),
            result: Ok(calculus_page()),
        }),
    );
    assert!(matches!(
        rt.state.lobby.steer_phase(CALCULUS),
        SteerPhase::Open { .. }
    ));
    assert!(has(&rt, "aemorph-steer-field"));
    assert!(
        focused_in(&rt, "aemorph-steer-field"),
        "the cursor is in it"
    );
    // From the page's own menu.
    let mut rt = runtime(aemorph_steered);
    click(&mut rt, "aemorph-page-menu");
    press_text(&mut rt, STEER_ITEM);
    assert!(has(&rt, "aemorph-steer-field"));
    assert!(rt.state.aemorphs.menu.is_none(), "the menu closes");
}

#[test]
fn edit_and_steer_are_not_open_at_one_time() {
    let mut rt = runtime(aemorph_steered);
    // An edit with no change gives way to Steer.
    click(&mut rt, "aemorph-instructions-edit");
    assert!(has(&rt, "aemorph-instructions-field"));
    assert!(!disabled(&rt, "aemorph-steer"));
    click(&mut rt, "aemorph-steer");
    assert!(!has(&rt, "aemorph-instructions-field"), "the edit closes");
    assert!(has(&rt, "aemorph-steer-field"));
    // Words in the field of Steer hold both Edits back.
    type_steer(&mut rt, THESIS, "Shorter answers.");
    assert!(disabled(&rt, "aemorph-instructions-edit"));
    assert!(disabled(&rt, "aemorph-memory-edit"));
    click(&mut rt, "aemorph-instructions-edit");
    assert!(!has(&rt, "aemorph-instructions-field"));
    // An empty field of Steer gives way to Edit.
    type_steer(&mut rt, THESIS, "");
    assert!(!disabled(&rt, "aemorph-memory-edit"));
    click(&mut rt, "aemorph-memory-edit");
    assert!(has(&rt, "aemorph-memory-field"));
    assert!(!has(&rt, "aemorph-steer-box"), "the field of Steer closes");
    // An edit with a change holds Steer back, with the reason.
    rt.update(|s, _| {
        s.aemorphs.page.field_mut(THESIS, AemorphText::Memory).text = "Focus: my own words.".into()
    });
    settle(&mut rt);
    assert!(disabled(&rt, "aemorph-steer"));
    assert_eq!(
        rt.state.steer_open_refusal(THESIS).as_deref(),
        Some("Save or cancel your edit of the memory first.")
    );
    rt.update(|s, tx| s.open_steer(THESIS, tx));
    settle(&mut rt);
    assert!(!has(&rt, "aemorph-steer-box"));
    assert!(has(&rt, "aemorph-memory-field"), "the edit keeps its words");
}

#[test]
fn a_steer_row_shows_in_each_of_its_three_cases() {
    let mut rt = runtime(aemorph_steered);
    // A change: Steer, what it changed, the words on one line, the keeper's why.
    let row = texts_in(&rt, "aemorph-change-4");
    assert!(
        row.contains("Steer Instructions “Answer with Socratic questions."),
        "{row}"
    );
    assert!(
        row.contains("Added a rule: ask Socratic questions"),
        "{row}"
    );
    assert_eq!(count(&rt, "aemorph-change-steer"), 1);
    // No change and a failure show by default too, and say so.
    let (mut page, _) = steered();
    let mut nothing = page.log[0].clone();
    nothing.n = 5;
    nothing.changed.clear();
    nothing.why = Some("The instructions say this already.".into());
    nothing.steer = Some("Keep my terms.".into());
    let mut failed = nothing.clone();
    failed.n = 6;
    failed.why = None;
    failed.error = Some("timed_out".into());
    failed.steer = Some("From now on this is about HW7.".into());
    page.log.insert(0, nothing);
    page.log.insert(0, failed);
    read_again(&mut rt, THESIS, page);
    assert_eq!(count(&rt, "aemorph-change-steer"), 3);
    let quiet = texts_in(&rt, "aemorph-change-5");
    assert!(
        quiet.contains(&format!("{NO_CHANGE} The instructions say this already.")),
        "{quiet}"
    );
    let broke = texts_in(&rt, "aemorph-change-6");
    assert!(
        broke.contains("“From now on this is about HW7.”"),
        "{broke}"
    );
    assert!(broke.contains(DID_NOT_UPDATE), "{broke}");
    assert!(
        !has(&rt, "aemorph-changes-all"),
        "no run is hidden: each row of no change is a steer"
    );
}

#[test]
fn the_opened_steer_shows_your_words_whole_over_the_two_texts_and_its_restore() {
    let rt = runtime(aemorph_steered);
    assert!(has(&rt, "aemorph-change-open"));
    assert_eq!(
        texts_in(&rt, "aemorph-change-words"),
        format!(
            "{YOUR_WORDS} Answer with Socratic questions. Ask one question at a time and wait \
             for my answer."
        )
    );
    assert!(words(&rt, "aemorph-change-restore-instructions").contains("Restore the instructions"));
    let top = |key: &str| rt.find(key).map(|(_, y)| y).unwrap_or(f32::MAX);
    assert!(top("aemorph-change-restore-instructions") < top("aemorph-change-words"));
    assert!(top("aemorph-change-words") < top("aemorph-change-instructions-before"));
    assert!(top("aemorph-change-instructions-before") < top("aemorph-change-instructions-after"));
}

#[test]
fn an_archived_aemorph_has_neither_the_press_nor_the_menu_item() {
    let mut rt = runtime(aemorph_steered);
    assert!(has(&rt, "aemorph-steer"));
    // Archive from the page's menu: the lobby's answer marks it archived.
    click(&mut rt, "aemorph-page-menu");
    queued(&mut rt);
    press_text(&mut rt, "Archive");
    let effects = queued(&mut rt);
    let id = effects
        .iter()
        .find_map(|e| match e {
            LobbyEffect::Aemorphs(AemorphEffect::Meta { id, .. }) => Some(*id),
            _ => None,
        })
        .expect("the archive goes");
    let meta = AemorphMeta {
        name: "Thesis notes".into(),
        pinned: true,
        archived: true,
    };
    land(
        &mut rt,
        LobbyEvent::Aemorphs(AemorphEvent::MetaSet {
            id,
            aemorph: THESIS.into(),
            result: Ok(meta),
        }),
    );
    assert!(!rt.state.lobby.steer_offered(THESIS));
    assert!(!has(&rt, "aemorph-steer"), "no press");
    click(&mut rt, "aemorph-page-menu");
    assert!(texts(&rt).iter().any(|t| t == "Unarchive"));
    assert!(!texts(&rt).iter().any(|t| t == STEER_ITEM), "no menu item");
    // The archived aemorph of the fixtures has none either.
    assert!(!rt.state.lobby.steer_offered(OLD));
    rt.update(|s, tx| s.steer_from_menu(OLD, tx));
    assert!(steers(&queued(&mut rt)).is_empty());
}

#[test]
fn each_control_of_steer_has_its_element_in_a_scene() {
    let scenes = [runtime(aemorph_steer), runtime(aemorph_steered)];
    for control in crate::views::aemorph_steer::CONTROLS {
        assert!(
            scenes.iter().any(|rt| has(rt, control)),
            "{control} is in no scene of Steer"
        );
    }
}
