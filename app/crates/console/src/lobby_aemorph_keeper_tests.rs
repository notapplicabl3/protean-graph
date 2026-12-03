//! The keeper's part of the aemorph page: the gate, the read of the page, the two texts with Edit,
//! Save, Cancel, the bound and the updating words, a `409` that keeps the field, the read again
//! while updating and its stop at idle, the opened change and the restore, the line under a reply,
//! the pointers, and the empty group.

use super::super::aemorph::tests::{
    CALCULUS, SPANISH, aemorph_list, chat_of, land, lobby as plain_lobby,
};
use super::*;
use crate::lobby::{AEMORPHS_CAPABILITY, LobbyEvent};
use crate::models::aemorph::AemorphIndex;
use crate::models::{ChatLog, ChatTurn, SessionIndex};
use crate::test_support::fixture;
use std::time::Instant;

const RATIO: &str = "c8e1a2b3d4f50001";
const RADIUS: &str = "c8e1a2b3d4f50002";

/// A lobby that lists the keeper and a start from a chat, after Chat mode showed.
pub(in crate::lobby) fn keeper() -> Lobby {
    let mut lobby = Lobby::new();
    let capabilities = [
        "chat",
        "chat_stream",
        "chat_threads",
        "chat_home",
        "chat_about",
        AEMORPHS_CAPABILITY,
        AEMORPH_KEEPER_CAPABILITY,
        AEMORPH_FROM_CAPABILITY,
    ];
    lobby.apply(LobbyEvent::Index {
        index: SessionIndex {
            capabilities: capabilities.iter().map(|c| c.to_string()).collect(),
            ..SessionIndex::default()
        },
        now: Instant::now(),
    });
    let effects = lobby.follow_aemorphs();
    land(&mut lobby, effects);
    lobby
}

/// The page of the keeper's fixture: Calculus II with six rows of its log.
pub(in crate::lobby) fn page() -> Aemorph {
    serde_json::from_str(&fixture("aemorph-keeper.json")).expect("the page fixture")
}

/// A transcript of `turns` exchanges' messages, the page served from line 1.
fn transcript(turns: usize, first_line: i64) -> ChatLog {
    let turns = (0..turns)
        .map(|i| match i % 2 {
            0 => ChatTurn::operator("A question?"),
            _ => ChatTurn {
                who: "seat".into(),
                text: Some("An answer.".into()),
                ..ChatTurn::default()
            },
        })
        .collect();
    ChatLog {
        turns,
        first_line: Some(first_line),
        ..ChatLog::default()
    }
}

/// Each read of an aemorph in `effects` lands with `read`, each read of a chat with four turns
/// from line 1; the rest as `land` answers it.
fn answer(lobby: &mut Lobby, effects: Vec<LobbyEffect>, read: &Aemorph) {
    let mut rest = Vec::new();
    for effect in effects {
        let event = match effect {
            LobbyEffect::Aemorphs(AemorphEffect::Read { aemorph, ticket }) => {
                LobbyEvent::Aemorphs(AemorphEvent::Read {
                    aemorph,
                    ticket,
                    result: Ok(read.clone()),
                })
            }
            LobbyEffect::FetchChat { key, ticket } => LobbyEvent::ChatRead {
                key,
                ticket,
                result: Ok(transcript(4, 1)),
            },
            other => {
                rest.push(other);
                continue;
            }
        };
        rest.extend(lobby.apply(event));
    }
    land(lobby, rest);
}

/// The keeper's lobby with the page of Calculus II open and read as `read`.
fn on_page(read: &Aemorph) -> Lobby {
    let mut lobby = keeper();
    let effects = lobby.open_aemorph_page(CALCULUS);
    answer(&mut lobby, effects, read);
    lobby
}

fn reads(effects: &[LobbyEffect]) -> Vec<String> {
    effects
        .iter()
        .filter_map(|e| match e {
            LobbyEffect::Aemorphs(AemorphEffect::Read { aemorph, .. }) => Some(aemorph.clone()),
            LobbyEffect::Aemorphs(AemorphEffect::List { .. }) => Some("list".into()),
            _ => None,
        })
        .collect()
}

fn updating(mut read: Aemorph) -> Aemorph {
    read.state = UPDATING.into();
    read
}

/// Each read of an aemorph in `effects` lands as `read`; nothing else lands.
fn reads_land(lobby: &mut Lobby, effects: &[LobbyEffect], read: &Aemorph) {
    for effect in effects {
        if let LobbyEffect::Aemorphs(AemorphEffect::Read { aemorph, ticket }) = effect {
            lobby.apply(LobbyEvent::Aemorphs(AemorphEvent::Read {
                aemorph: aemorph.clone(),
                ticket: *ticket,
                result: Ok(read.clone()),
            }));
        }
    }
}

#[test]
fn a_lobby_without_the_keeper_has_no_edit_no_log_no_line_and_no_read_again() {
    let mut lobby = plain_lobby(true);
    let effects = lobby.follow_aemorphs();
    land(&mut lobby, effects);
    assert!(lobby.serves_aemorphs() && !lobby.serves_keeper());
    assert!(!lobby.serves_aemorph_from());
    let first = lobby.open_aemorph_page(CALCULUS);
    answer(&mut lobby, first, &updating(page()));
    assert!(
        lobby.open_aemorph_page(CALCULUS).is_empty(),
        "read once, as in leg C2"
    );
    assert!(lobby.edit_refusal(CALCULUS).is_some());
    assert_eq!(lobby.start_edit(CALCULUS, AemorphText::Memory), None);
    assert!(lobby.poll_aemorphs(0.0).is_empty() && lobby.poll_aemorphs(10.0).is_empty());
    assert_eq!(lobby.poll_due(), None);
    assert!(!lobby.writing_first(CALCULUS));
    assert!(lobby.open_change(CALCULUS, 6).is_empty());
    assert_eq!(lobby.change_line(&chat_of(CALCULUS, RATIO), 3), None);
    assert!(!lobby.aemorph_group("").offers_new);
    assert!(
        !lobby.aemorph_updating(CALCULUS),
        "the list's state, as in leg C2"
    );
}

#[test]
fn with_the_keeper_the_page_is_read_each_time_it_opens() {
    let mut lobby = on_page(&page());
    assert!(lobby.serves_keeper() && lobby.serves_aemorph_from());
    assert_eq!(lobby.aemorph_page(CALCULUS).map(|a| a.log.len()), Some(6));
    assert_eq!(reads(&lobby.open_aemorph_page(CALCULUS)), [CALCULUS]);
    assert_eq!(reads(&lobby.open_aemorph_page(CALCULUS)), [CALCULUS]);
}

#[test]
fn edit_gives_the_text_save_sends_the_value_and_cancel_sends_nothing() {
    let mut lobby = on_page(&page());
    assert_eq!(
        lobby.edit_phase(CALCULUS, AemorphText::Memory),
        EditPhase::Shown
    );
    let now = lobby
        .start_edit(CALCULUS, AemorphText::Memory)
        .expect("Edit");
    assert_eq!(now, page().memory);
    assert_eq!(
        lobby.edit_phase(CALCULUS, AemorphText::Memory),
        EditPhase::Editing { refusal: None }
    );
    assert_eq!(
        lobby.edit_phase(CALCULUS, AemorphText::Instructions),
        EditPhase::Shown
    );
    lobby.cancel_edit(CALCULUS, AemorphText::Memory);
    assert_eq!(
        lobby.edit_phase(CALCULUS, AemorphText::Memory),
        EditPhase::Shown
    );
    lobby.start_edit(CALCULUS, AemorphText::Memory);
    let LobbyStep::Sent { id, effects } =
        lobby.save_text(CALCULUS, AemorphText::Memory, "Focus: series.")
    else {
        panic!("Save goes");
    };
    assert_eq!(
        effects,
        [LobbyEffect::Aemorphs(AemorphEffect::Text {
            id,
            aemorph: CALCULUS.into(),
            text: AemorphText::Memory,
            value: "Focus: series.".into(),
        })]
    );
    assert_eq!(
        lobby.edit_phase(CALCULUS, AemorphText::Memory),
        EditPhase::Saving { id }
    );
    assert!(
        lobby
            .save_refusal(CALCULUS, AemorphText::Memory, "x")
            .is_some(),
        "once"
    );
    let mut saved = page();
    saved.memory = "Focus: series.".into();
    lobby.apply(LobbyEvent::Aemorphs(AemorphEvent::TextSet {
        id,
        aemorph: CALCULUS.into(),
        text: AemorphText::Memory,
        result: Ok(saved),
    }));
    assert_eq!(
        lobby.edit_phase(CALCULUS, AemorphText::Memory),
        EditPhase::Shown
    );
    assert_eq!(
        lobby.aemorph_page(CALCULUS).map(|a| a.memory.as_str()),
        Some("Focus: series.")
    );
}

#[test]
fn save_over_the_bound_is_off_with_the_reason() {
    let mut lobby = on_page(&page());
    lobby.start_edit(CALCULUS, AemorphText::Instructions);
    let at = "x".repeat(6000);
    assert_eq!(
        lobby.save_refusal(CALCULUS, AemorphText::Instructions, &at),
        None
    );
    let over = "x".repeat(6001);
    let why = words::over_bound(AemorphText::Instructions, 6000);
    assert_eq!(
        lobby.save_refusal(CALCULUS, AemorphText::Instructions, &over),
        Some(why.clone())
    );
    assert_eq!(
        lobby.save_text(CALCULUS, AemorphText::Instructions, &over),
        LobbyStep::NotSent(why)
    );
}

#[test]
fn while_the_aemorph_updates_edit_and_save_are_off_with_the_updating_words() {
    let mut lobby = on_page(&page());
    lobby.start_edit(CALCULUS, AemorphText::Memory);
    let effects = lobby.open_aemorph_page(CALCULUS);
    answer(&mut lobby, effects, &updating(page()));
    assert!(lobby.aemorph_updating(CALCULUS));
    assert_eq!(
        lobby.edit_refusal(CALCULUS).as_deref(),
        Some(words::UPDATING)
    );
    assert_eq!(
        lobby
            .save_refusal(CALCULUS, AemorphText::Memory, "x")
            .as_deref(),
        Some(words::UPDATING)
    );
    assert_eq!(lobby.start_edit(CALCULUS, AemorphText::Instructions), None);
    assert_eq!(
        lobby.edit_phase(CALCULUS, AemorphText::Memory),
        EditPhase::Editing { refusal: None },
        "the field stays"
    );
    assert_eq!(
        lobby.restore_refusal(CALCULUS).as_deref(),
        Some(words::UPDATING)
    );
}

#[test]
fn a_409_keeps_the_field_with_the_updating_words_until_a_read_says_idle() {
    let mut lobby = on_page(&page());
    lobby.start_edit(CALCULUS, AemorphText::Memory);
    let LobbyStep::Sent { id, .. } = lobby.save_text(CALCULUS, AemorphText::Memory, "Draft.")
    else {
        panic!("Save goes");
    };
    lobby.apply(LobbyEvent::Aemorphs(AemorphEvent::TextSet {
        id,
        aemorph: CALCULUS.into(),
        text: AemorphText::Memory,
        result: Err(BrainError::Refused {
            status: 409,
            error: format!("aemorph {CALCULUS} is updating"),
        }),
    }));
    assert_eq!(
        lobby.edit_phase(CALCULUS, AemorphText::Memory),
        EditPhase::Editing {
            refusal: Some(words::UPDATING.into())
        },
        "the field and its draft stay"
    );
    assert!(lobby.aemorph_updating(CALCULUS), "the reads again begin");
    let effects = lobby.open_aemorph_page(CALCULUS);
    answer(&mut lobby, effects, &page());
    assert!(!lobby.aemorph_updating(CALCULUS));
    assert_eq!(
        lobby.edit_phase(CALCULUS, AemorphText::Memory),
        EditPhase::Editing { refusal: None }
    );
    // Another refusal is the lobby's words.
    let LobbyStep::Sent { id, .. } = lobby.save_text(CALCULUS, AemorphText::Memory, "Draft.")
    else {
        panic!("Save goes");
    };
    let refused = "value is longer than 12000 characters, the bound of the memory";
    lobby.apply(LobbyEvent::Aemorphs(AemorphEvent::TextSet {
        id,
        aemorph: CALCULUS.into(),
        text: AemorphText::Memory,
        result: Err(BrainError::Refused {
            status: 400,
            error: refused.into(),
        }),
    }));
    assert_eq!(
        lobby.edit_phase(CALCULUS, AemorphText::Memory),
        EditPhase::Editing {
            refusal: Some(refused.into())
        }
    );
}

#[test]
fn the_aemorph_is_read_again_while_it_updates_and_no_more_at_idle() {
    let mut lobby = on_page(&updating(page()));
    assert!(
        lobby.poll_aemorphs(100.0).is_empty(),
        "the first call sets the time"
    );
    assert_eq!(lobby.poll_due(), Some(100.0 + POLL_SECONDS));
    assert!(lobby.poll_aemorphs(101.0).is_empty(), "not due yet");
    let effects = lobby.poll_aemorphs(102.0);
    // The read is the newest state: the list took it, so the list is read again with the page.
    assert_eq!(reads(&effects), ["list", CALCULUS]);
    assert_eq!(lobby.poll_due(), Some(104.0));
    reads_land(&mut lobby, &effects, &updating(page()));
    // The list says so too: it is read again with the page.
    let mut list = aemorph_list();
    list.aemorphs[0].state = UPDATING.into();
    let effects = lobby.read_aemorphs();
    land_list(&mut lobby, effects, &list);
    assert_eq!(reads(&lobby.poll_aemorphs(104.0)), ["list", CALCULUS]);
    // The keeper ends: both say idle, and the reads stop.
    let effects = lobby.read_aemorphs();
    land_list(&mut lobby, effects, &aemorph_list());
    let effects = lobby.open_aemorph_page(CALCULUS);
    answer(&mut lobby, effects, &page());
    assert!(!lobby.aemorph_updating(CALCULUS));
    assert!(lobby.poll_aemorphs(106.0).is_empty());
    assert_eq!(lobby.poll_due(), None, "no more reads");
    assert!(lobby.poll_aemorphs(200.0).is_empty());
}

/// The list read in `effects` lands as `list`.
fn land_list(
    lobby: &mut Lobby,
    effects: Vec<LobbyEffect>,
    list: &AemorphIndex,
) -> Vec<LobbyEffect> {
    let mut more = Vec::new();
    for effect in effects {
        if let LobbyEffect::Aemorphs(AemorphEffect::List { ticket }) = effect {
            more.extend(lobby.apply(LobbyEvent::Aemorphs(AemorphEvent::Listed {
                ticket,
                result: Ok(list.clone()),
            })));
        }
    }
    more
}

#[test]
fn the_poll_asks_no_read_of_an_aemorph_while_one_is_on_its_way() {
    let mut lobby = on_page(&updating(page()));
    assert!(
        lobby.poll_aemorphs(100.0).is_empty(),
        "the first call sets the time"
    );
    let first = lobby.poll_aemorphs(102.0);
    assert_eq!(reads(&first), ["list", CALCULUS]);
    // No answer yet: the next tick asks no second read of the page, as of the list.
    let second = lobby.poll_aemorphs(104.0);
    assert!(reads(&second).is_empty(), "{second:?}");
    assert_eq!(lobby.poll_due(), Some(106.0), "the poll goes on");
    // The read lands: the next tick reads again.
    reads_land(&mut lobby, &first, &updating(page()));
    assert_eq!(reads(&lobby.poll_aemorphs(106.0)), [CALCULUS]);
}

#[test]
fn a_read_on_its_way_when_a_save_or_a_restore_answers_is_dropped_when_it_lands() {
    let mut lobby = on_page(&page());
    // A read of the page is on its way, with the text of before.
    let older = lobby.open_aemorph_page(CALCULUS);
    lobby.start_edit(CALCULUS, AemorphText::Memory);
    let LobbyStep::Sent { id, .. } =
        lobby.save_text(CALCULUS, AemorphText::Memory, "Focus: series.")
    else {
        panic!("Save goes");
    };
    let mut saved = page();
    saved.memory = "Focus: series.".into();
    lobby.apply(LobbyEvent::Aemorphs(AemorphEvent::TextSet {
        id,
        aemorph: CALCULUS.into(),
        text: AemorphText::Memory,
        result: Ok(saved.clone()),
    }));
    reads_land(&mut lobby, &older, &page());
    assert_eq!(
        lobby.aemorph_page(CALCULUS).map(|a| a.memory.as_str()),
        Some("Focus: series."),
        "the page holds the saved text"
    );
    // The same for a restore.
    let older = lobby.open_aemorph_page(CALCULUS);
    let LobbyStep::Sent { id, .. } = lobby.restore_text(CALCULUS, 6, AemorphText::Memory) else {
        panic!("the restore goes");
    };
    let mut put_back = saved.clone();
    put_back.memory = "Focus: power series before the final exam.\n".into();
    lobby.apply(LobbyEvent::Aemorphs(AemorphEvent::Restored {
        id,
        aemorph: CALCULUS.into(),
        text: AemorphText::Memory,
        result: Ok(put_back),
    }));
    reads_land(&mut lobby, &older, &saved);
    assert_eq!(
        lobby.aemorph_page(CALCULUS).map(|a| a.memory.as_str()),
        Some("Focus: power series before the final exam.\n"),
        "the page holds the restored text"
    );
    // A read asked after the answer lands as before.
    let newer = lobby.open_aemorph_page(CALCULUS);
    reads_land(&mut lobby, &newer, &saved);
    assert_eq!(
        lobby.aemorph_page(CALCULUS).map(|a| a.memory.as_str()),
        Some("Focus: series.")
    );
}

/// Each read of an aemorph in `effects` fails with `error`.
fn reads_fail(lobby: &mut Lobby, effects: &[LobbyEffect], error: &BrainError) {
    for effect in effects {
        if let LobbyEffect::Aemorphs(AemorphEffect::Read { aemorph, ticket }) = effect {
            lobby.apply(LobbyEvent::Aemorphs(AemorphEvent::Read {
                aemorph: aemorph.clone(),
                ticket: *ticket,
                result: Err(error.clone()),
            }));
        }
    }
}

#[test]
fn a_failed_read_keeps_the_last_page_and_its_field_and_says_why_beside_it() {
    let mut lobby = on_page(&page());
    lobby.start_edit(CALCULUS, AemorphText::Memory);
    let effects = lobby.open_aemorph_page(CALCULUS);
    let refused = BrainError::Refused {
        status: 500,
        error: "aemorph texts: the file cannot be read".into(),
    };
    reads_fail(&mut lobby, &effects, &refused);
    let kept = lobby.aemorph_page(CALCULUS).expect("the last page stays");
    assert_eq!((kept.memory.clone(), kept.log.len()), (page().memory, 6));
    assert_eq!(
        lobby.edit_phase(CALCULUS, AemorphText::Memory),
        EditPhase::Editing { refusal: None },
        "the open field stays"
    );
    assert_eq!(lobby.edit_refusal(CALCULUS), None, "Edit stays on");
    assert_eq!(
        lobby.aemorph_read_error(CALCULUS),
        Some("aemorph texts: the file cannot be read"),
        "the lobby's words, beside the page"
    );
    // The next good read removes the words.
    let effects = lobby.open_aemorph_page(CALCULUS);
    reads_land(&mut lobby, &effects, &page());
    assert_eq!(lobby.aemorph_read_error(CALCULUS), None);
    // With no page read yet, the error is the page, as before.
    let mut fresh = keeper();
    let effects = fresh.open_aemorph_page(CALCULUS);
    reads_fail(
        &mut fresh,
        &effects,
        &BrainError::Transport("closed".into()),
    );
    assert_eq!(
        fresh.aemorph_read(CALCULUS),
        Some(&Err("no answer: closed".to_string()))
    );
    assert_eq!(fresh.aemorph_read_error(CALCULUS), None);
}

#[test]
fn a_list_that_says_idle_reads_again_a_page_that_says_updating() {
    let mut lobby = on_page(&updating(page()));
    let effects = lobby.read_aemorphs();
    let more = land_list(&mut lobby, effects, &aemorph_list());
    assert_eq!(reads(&more), [CALCULUS], "its newest log");
}

#[test]
fn a_row_opens_its_change_which_is_read_once_and_a_second_press_closes_it() {
    let mut lobby = on_page(&page());
    let effects = lobby.toggle_change(CALCULUS, 6);
    let [LobbyEffect::Aemorphs(AemorphEffect::Entry { entry, ticket, .. })] = effects[..] else {
        panic!("one read of the entry: {effects:?}");
    };
    assert_eq!(entry, 6);
    assert_eq!(lobby.opened_change(CALCULUS), Some(6));
    assert_eq!(lobby.opened_change(SPANISH), None);
    assert!(lobby.change_entry(CALCULUS, 6).is_none(), "on its way");
    let whole: serde_json::Value = serde_json::from_str(&fixture("aemorph-entry.json")).unwrap();
    let read: AemorphEntry = serde_json::from_value(whole["entry"].clone()).unwrap();
    lobby.apply(LobbyEvent::Aemorphs(AemorphEvent::EntryRead {
        aemorph: CALCULUS.into(),
        entry: 6,
        ticket,
        result: Ok(read.clone()),
    }));
    assert_eq!(lobby.change_entry(CALCULUS, 6), Some(&Ok(read)));
    assert!(lobby.toggle_change(CALCULUS, 6).is_empty());
    assert_eq!(lobby.opened_change(CALCULUS), None, "closed");
    assert!(lobby.open_change(CALCULUS, 6).is_empty(), "read once");
    assert_eq!(lobby.opened_change(CALCULUS), Some(6));
}

#[test]
fn the_restore_press_sends_its_call_and_its_answer_shows_the_text_and_its_result() {
    let mut lobby = on_page(&page());
    let LobbyStep::Sent { id, effects } = lobby.restore_text(CALCULUS, 6, AemorphText::Memory)
    else {
        panic!("the restore goes, with no dialog");
    };
    assert_eq!(
        effects,
        [LobbyEffect::Aemorphs(AemorphEffect::Restore {
            id,
            aemorph: CALCULUS.into(),
            entry: 6,
            text: AemorphText::Memory,
        })]
    );
    assert!(lobby.restore_refusal(CALCULUS).is_some(), "one at a time");
    let mut put_back = page();
    put_back.memory = "Focus: power series before the final exam.\n".into();
    let mut row = put_back.log[0].clone();
    row.n = 7;
    row.who = "operator".into();
    row.kind = "restore".into();
    put_back.log.insert(0, row);
    lobby.apply(LobbyEvent::Aemorphs(AemorphEvent::Restored {
        id,
        aemorph: CALCULUS.into(),
        text: AemorphText::Memory,
        result: Ok(put_back),
    }));
    let shown = lobby.aemorph_page(CALCULUS).expect("the page");
    assert_eq!(shown.memory, "Focus: power series before the final exam.\n");
    assert_eq!(shown.log[0].n, 7, "the new row is at the top");
    assert_eq!(
        lobby.take_keeper_notices(),
        [KeeperNotice {
            title: "Memory restored".into(),
            line: None
        }]
    );
    assert_eq!(
        lobby.take_restored(),
        Some((CALCULUS.to_string(), AemorphText::Memory))
    );
    assert_eq!(lobby.take_restored(), None);
    // A refusal says why in the lobby's words.
    let LobbyStep::Sent { id, .. } = lobby.restore_text(CALCULUS, 3, AemorphText::Instructions)
    else {
        panic!("the restore goes");
    };
    lobby.apply(LobbyEvent::Aemorphs(AemorphEvent::Restored {
        id,
        aemorph: CALCULUS.into(),
        text: AemorphText::Instructions,
        result: Err(BrainError::Refused {
            status: 400,
            error: "entry 3 did not change the instructions".into(),
        }),
    }));
    let notices = lobby.take_keeper_notices();
    assert_eq!(
        notices[0].line.as_deref(),
        Some("entry 3 did not change the instructions")
    );
}

/// The keeper's lobby on the chat `id` of Calculus II, its transcript of four turns read.
fn on_chat(id: &str, read: &Aemorph) -> (Lobby, ChatKey) {
    let mut lobby = keeper();
    let key = chat_of(CALCULUS, id);
    let effects = lobby.open_thread(&key);
    answer(&mut lobby, effects, read);
    let effects = lobby.follow_aemorphs();
    answer(&mut lobby, effects, read);
    (lobby, key)
}

#[test]
fn the_line_under_a_reply_says_the_change_the_failure_or_nothing() {
    let (lobby, ratio) = on_chat(RATIO, &page());
    assert_eq!(lobby.chat_place(), ChatPlace::Chat(CALCULUS.into()));
    assert!(lobby.aemorph_page(CALCULUS).is_some(), "read for its log");
    let line = lobby
        .change_line(&ratio, 3)
        .expect("the second reply's line");
    assert_eq!(line.words, "Aemorph updated: memory");
    assert_eq!(line.entry, 6);
    assert_eq!(
        lobby.change_line(&ratio, 1),
        None,
        "the keeper changed nothing"
    );
    assert_eq!(lobby.change_line(&ratio, 2), None, "a question has no line");
    let (lobby, radius) = on_chat(RADIUS, &page());
    let failed = lobby
        .change_line(&radius, 1)
        .expect("the failed keeper's line");
    assert_eq!(
        (failed.words.as_str(), failed.entry),
        (words::DID_NOT_UPDATE, 4)
    );
    // While the newest reply waits for its keeper, no row names it: nothing shows.
    let mut waiting = updating(page());
    waiting.log.remove(0);
    let (lobby, ratio) = on_chat(RATIO, &waiting);
    assert_eq!(lobby.change_line(&ratio, 3), None);
}

#[test]
fn a_pointer_is_a_link_with_its_chats_title_and_two_kinds_stay_plain() {
    let mut read = page();
    read.memory =
        format!("- one [[{RATIO}#2]]\n- gone [[c8e1a2b3d4f5000f#1]]\n- old [[{RADIUS}#1]]\n");
    let mut lobby = on_page(&read);
    // The chats that the pointers name are read once, as the page shows.
    let effects = lobby.follow_aemorphs();
    let fetched: Vec<String> = effects
        .iter()
        .filter_map(|e| match e {
            LobbyEffect::FetchChat { key, .. } => Some(key.thread.to_string()),
            _ => None,
        })
        .collect();
    assert_eq!(
        fetched,
        [RATIO, RADIUS],
        "the listed chats, not the gone one"
    );
    for effect in effects {
        if let LobbyEffect::FetchChat { key, ticket } = effect {
            let first = if key.thread.as_str() == RADIUS { 3 } else { 1 };
            lobby.apply(LobbyEvent::ChatRead {
                key,
                ticket,
                result: Ok(transcript(4, first)),
            });
        }
    }
    let shown: Vec<Option<String>> = lobby
        .memory_pointers(CALCULUS)
        .into_iter()
        .map(|(_, title)| title)
        .collect();
    assert_eq!(
        shown,
        [Some("Ratio test practice".to_string()), None, None],
        "a link, a chat that the aemorph does not list, a line before the page"
    );
    let markdown = lobby.memory_markdown(CALCULUS);
    assert!(markdown.contains(&format!("[Ratio test practice](aemorph-pointer:{RATIO}#2)")));
    assert!(markdown.contains("[[c8e1a2b3d4f5000f#1]]"));
    assert!(markdown.contains(&format!("[[{RADIUS}#1]]")));
    // The press: line 2 is turn 1 of a page from line 1; line 4 of a page from line 3 is turn 1.
    assert_eq!(lobby.pointer_index(&chat_of(CALCULUS, RATIO), 2), Some(1));
    assert_eq!(lobby.pointer_index(&chat_of(CALCULUS, RADIUS), 4), Some(1));
    assert_eq!(lobby.pointer_index(&chat_of(CALCULUS, RADIUS), 2), None);
    assert_eq!(lobby.pointer_index(&chat_of(CALCULUS, RATIO), 9), None);
}

#[test]
fn an_exchange_in_a_chat_of_an_aemorph_reads_its_log_with_the_keeper() {
    let mut lobby = keeper();
    let effects = lobby.renew_threads(&ChatHome::Aemorph(CALCULUS.into()));
    assert!(reads(&effects).contains(&CALCULUS.to_string()));
    let mut before = plain_lobby(true);
    let effects = before.renew_threads(&ChatHome::Aemorph(CALCULUS.into()));
    assert!(
        !reads(&effects).contains(&CALCULUS.to_string()),
        "leg C2 reads no page"
    );
}

#[test]
fn the_empty_group_offers_new_aemorph_only_with_the_keeper_and_no_search() {
    let mut lobby = keeper();
    assert!(!lobby.aemorph_group("").offers_new, "the group has rows");
    let effects = lobby.read_aemorphs();
    land_list(&mut lobby, effects, &AemorphIndex::default());
    let group = lobby.aemorph_group("");
    assert!(group.offers_new && group.shows() && !group.has_rows());
    assert!(
        !lobby.aemorph_group("plan").offers_new,
        "not during a search"
    );
    let mut before = plain_lobby(true);
    let effects = before.read_aemorphs();
    land_list(&mut before, effects, &AemorphIndex::default());
    assert!(
        !before.aemorph_group("").shows(),
        "leg C2 hides the empty group"
    );
}
