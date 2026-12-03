//! Steer of an aemorph: the gate, the field with its send press off for an empty text, a long text
//! and an updating aemorph, one press that sends once, the answer that closes the field and starts
//! the read again until `idle`, a refusal that keeps the field with the lobby's words, Edit and
//! Steer that are not open at one time, and an archived aemorph with no Steer.

use super::super::aemorph::tests::{CALCULUS, OLD, land};
use super::super::aemorph_keeper::tests::{keeper, page};
use super::*;
use crate::lobby::{AemorphEvent, LobbyEvent, POLL_SECONDS};
use crate::models::SessionIndex;
use crate::models::aemorph::UPDATING as UPDATING_STATE;
use std::time::Instant;

const WORDS: &str = "Answer with Socratic questions.";

/// The keeper's lobby, with `aemorph_steer` too when `steer`.
fn lobby(steer: bool) -> Lobby {
    let mut lobby = keeper();
    if steer {
        let mut index: SessionIndex = lobby.index().cloned().unwrap_or_default();
        index.capabilities.push(AEMORPH_STEER_CAPABILITY.into());
        let effects = lobby.apply(LobbyEvent::Index {
            index,
            now: Instant::now(),
        });
        land(&mut lobby, effects);
    }
    lobby
}

/// Each read of an aemorph in `effects` lands as `read`.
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

/// A steering lobby with the page of Calculus II open and read as `read`.
fn on_page(read: &Aemorph) -> Lobby {
    let mut lobby = lobby(true);
    let effects = lobby.open_aemorph_page(CALCULUS);
    reads_land(&mut lobby, &effects, read);
    lobby
}

fn updating(mut read: Aemorph) -> Aemorph {
    read.state = UPDATING_STATE.into();
    read
}

/// The words of the text fields: none is open.
const NO_DRAFTS: &[(AemorphText, &str)] = &[];

/// The steer press, which must go: its press id.
fn sent(lobby: &mut Lobby, words: &str) -> PressId {
    match lobby.send_steer(CALCULUS, words) {
        LobbyStep::Sent { id, .. } => id,
        other => panic!("the steer goes: {other:?}"),
    }
}

#[test]
fn a_lobby_without_aemorph_steer_offers_no_steer_and_sends_nothing() {
    let mut lobby = lobby(false);
    let effects = lobby.open_aemorph_page(CALCULUS);
    reads_land(&mut lobby, &effects, &page());
    assert!(lobby.serves_keeper() && !lobby.serves_steer());
    assert!(!lobby.steer_offered(CALCULUS));
    assert_eq!(
        lobby.open_steer(CALCULUS, NO_DRAFTS),
        Err("This lobby does not take a steer.".into())
    );
    assert_eq!(lobby.steer_phase(CALCULUS), SteerPhase::Closed);
    assert!(matches!(
        lobby.send_steer(CALCULUS, WORDS),
        LobbyStep::NotSent(_)
    ));
    // Edit is as before: the field of Steer cannot hold it back.
    assert_eq!(lobby.edit_steer_refusal(CALCULUS, WORDS), None);
    assert!(
        lobby
            .start_edit_beside_steer(CALCULUS, AemorphText::Instructions, WORDS)
            .is_some()
    );
}

#[test]
fn the_field_opens_and_its_press_is_off_for_an_empty_a_long_text_and_an_updating_aemorph() {
    let mut lobby = on_page(&page());
    assert!(lobby.serves_steer() && lobby.steer_offered(CALCULUS));
    assert_eq!(lobby.open_steer(CALCULUS, NO_DRAFTS), Ok(()));
    assert_eq!(
        lobby.steer_phase(CALCULUS),
        SteerPhase::Open { refusal: None }
    );
    assert_eq!(
        lobby.steer_refusal(CALCULUS, "").as_deref(),
        Some(words::EMPTY)
    );
    assert_eq!(
        lobby.steer_refusal(CALCULUS, " \n ").as_deref(),
        Some(words::EMPTY)
    );
    assert_eq!(lobby.steer_refusal(CALCULUS, &"x".repeat(8000)), None);
    assert_eq!(
        lobby.steer_refusal(CALCULUS, &"x".repeat(8001)),
        Some(words::over_bound())
    );
    assert_eq!(lobby.steer_refusal(CALCULUS, WORDS), None);
    // The aemorph updates: the press is off with the updating words, and the field stays.
    let effects = lobby.open_aemorph_page(CALCULUS);
    reads_land(&mut lobby, &effects, &updating(page()));
    assert_eq!(
        lobby.steer_refusal(CALCULUS, WORDS).as_deref(),
        Some(UPDATING)
    );
    assert!(matches!(
        lobby.send_steer(CALCULUS, WORDS),
        LobbyStep::NotSent(why) if why == UPDATING
    ));
    assert_eq!(
        lobby.steer_phase(CALCULUS),
        SteerPhase::Open { refusal: None }
    );
    // Cancel closes it and sends nothing.
    lobby.cancel_steer(CALCULUS);
    assert_eq!(lobby.steer_phase(CALCULUS), SteerPhase::Closed);
}

#[test]
fn one_press_sends_once_and_a_second_press_on_its_way_sends_nothing() {
    let mut lobby = on_page(&page());
    lobby
        .open_steer(CALCULUS, NO_DRAFTS)
        .expect("the field opens");
    let LobbyStep::Sent { id, effects } = lobby.send_steer(CALCULUS, WORDS) else {
        panic!("the steer goes");
    };
    assert_eq!(
        effects,
        [LobbyEffect::Aemorphs(AemorphEffect::Steer {
            id,
            aemorph: CALCULUS.into(),
            text: WORDS.into(),
        })]
    );
    assert_eq!(lobby.steer_phase(CALCULUS), SteerPhase::Sending { id });
    assert_eq!(
        lobby.send_steer(CALCULUS, WORDS),
        LobbyStep::NotSent(words::SENDING.into()),
        "once"
    );
    // Cancel waits for the answer while the words are on their way.
    lobby.cancel_steer(CALCULUS);
    assert_eq!(lobby.steer_phase(CALCULUS), SteerPhase::Sending { id });
}

#[test]
fn after_the_answer_the_field_closes_and_the_aemorph_is_read_again_until_idle() {
    let mut lobby = on_page(&page());
    lobby
        .open_steer(CALCULUS, NO_DRAFTS)
        .expect("the field opens");
    // A read of the page is on its way, with the page of before.
    let older = lobby.open_aemorph_page(CALCULUS);
    let id = sent(&mut lobby, WORDS);
    let effects = lobby.apply(LobbyEvent::Aemorphs(AemorphEvent::Steered {
        id,
        aemorph: CALCULUS.into(),
        result: Ok(updating(page())),
    }));
    assert!(effects.is_empty(), "{effects:?}");
    assert_eq!(lobby.steer_phase(CALCULUS), SteerPhase::Closed);
    assert_eq!(lobby.take_steered(), [CALCULUS]);
    assert!(lobby.take_steered().is_empty(), "once");
    assert!(lobby.aemorph_updating(CALCULUS));
    assert!(
        lobby
            .aemorph_summary(CALCULUS)
            .is_some_and(|a| a.is_updating()),
        "the sidebar's row marks it"
    );
    reads_land(&mut lobby, &older, &page());
    assert!(
        lobby.aemorph_updating(CALCULUS),
        "the older read is dropped"
    );
    // The read again: the first tick sets the time, the next one reads.
    assert!(lobby.poll_aemorphs(100.0).is_empty());
    let effects = lobby.poll_aemorphs(100.0 + POLL_SECONDS);
    assert!(
        effects.iter().any(|e| matches!(
            e,
            LobbyEffect::Aemorphs(AemorphEffect::Read { aemorph, .. }) if aemorph == CALCULUS
        )),
        "{effects:?}"
    );
    // The keeper ends: the page shows the new instructions and the new row at its top.
    let mut done = page();
    done.instructions = "Ask Socratic questions, one at a time.".into();
    let mut row = done.log[0].clone();
    row.n = 7;
    row.kind = "steer".into();
    row.steer = Some(WORDS.into());
    row.changed = vec!["instructions".into()];
    done.log.insert(0, row);
    reads_land(&mut lobby, &effects, &done);
    let effects = lobby.read_aemorphs();
    land(&mut lobby, effects);
    assert!(!lobby.aemorph_updating(CALCULUS));
    let shown = lobby.aemorph_page(CALCULUS).expect("the page");
    assert_eq!(shown.instructions, "Ask Socratic questions, one at a time.");
    assert!(shown.log[0].is_steer());
    assert!(lobby.poll_aemorphs(110.0).is_empty());
    assert_eq!(lobby.poll_due(), None, "no more reads");
}

#[test]
fn a_refusal_keeps_the_field_with_the_lobbys_words() {
    for (status, said, shown) in [
        (
            400,
            "text must be a non-empty string",
            "text must be a non-empty string",
        ),
        (
            409,
            "aemorph ae0c3b2d1f400001 is archived",
            "aemorph ae0c3b2d1f400001 is archived",
        ),
        (409, "aemorph ae0c3b2d1f400001 is updating", UPDATING),
    ] {
        let mut lobby = on_page(&page());
        lobby
            .open_steer(CALCULUS, NO_DRAFTS)
            .expect("the field opens");
        let id = sent(&mut lobby, WORDS);
        let effects = lobby.apply(LobbyEvent::Aemorphs(AemorphEvent::Steered {
            id,
            aemorph: CALCULUS.into(),
            result: Err(BrainError::Refused {
                status,
                error: said.into(),
            }),
        }));
        assert!(effects.is_empty(), "a refusal changed nothing");
        assert_eq!(
            lobby.steer_phase(CALCULUS),
            SteerPhase::Open {
                refusal: Some(shown.into())
            },
            "{said}"
        );
        assert!(lobby.take_steered().is_empty(), "the words stay");
    }
    // An updating refusal starts the reads again, and is gone once a read says idle.
    let mut lobby = on_page(&page());
    lobby
        .open_steer(CALCULUS, NO_DRAFTS)
        .expect("the field opens");
    let id = sent(&mut lobby, WORDS);
    lobby.apply(LobbyEvent::Aemorphs(AemorphEvent::Steered {
        id,
        aemorph: CALCULUS.into(),
        result: Err(BrainError::Refused {
            status: 409,
            error: format!("aemorph {CALCULUS} is updating"),
        }),
    }));
    assert!(lobby.aemorph_updating(CALCULUS));
    let effects = lobby.open_aemorph_page(CALCULUS);
    reads_land(&mut lobby, &effects, &page());
    assert_eq!(
        lobby.steer_phase(CALCULUS),
        SteerPhase::Open { refusal: None }
    );
    // No answer at all, or a `500` of the read after the call was registered: the steer may
    // have landed, so the aemorph is read again.
    for error in [
        BrainError::Transport("connection refused".into()),
        BrainError::Refused {
            status: 500,
            error: "aemorph texts: the file cannot be read".into(),
        },
    ] {
        let id = sent(&mut lobby, WORDS);
        let effects = lobby.apply(LobbyEvent::Aemorphs(AemorphEvent::Steered {
            id,
            aemorph: CALCULUS.into(),
            result: Err(error),
        }));
        assert!(matches!(
            &effects[..],
            [LobbyEffect::Aemorphs(AemorphEffect::Read { aemorph, .. })] if aemorph == CALCULUS
        ));
        assert!(matches!(
            lobby.steer_phase(CALCULUS),
            SteerPhase::Open { refusal: Some(_) }
        ));
        reads_land(&mut lobby, &effects, &page());
    }
}

#[test]
fn edit_and_steer_are_not_open_at_one_time() {
    let mut lobby = on_page(&page());
    let now = page().instructions;
    // An edit with no change closes when Steer opens.
    lobby
        .start_edit_beside_steer(CALCULUS, AemorphText::Instructions, "")
        .expect("Edit");
    let drafts = [(AemorphText::Instructions, now.as_str())];
    assert_eq!(lobby.open_steer(CALCULUS, &drafts), Ok(()));
    assert_eq!(
        lobby.edit_phase(CALCULUS, AemorphText::Instructions),
        EditPhase::Shown
    );
    assert!(matches!(
        lobby.steer_phase(CALCULUS),
        SteerPhase::Open { .. }
    ));
    // A field of Steer with no words closes when Edit opens.
    assert_eq!(lobby.edit_steer_refusal(CALCULUS, "  "), None);
    lobby
        .start_edit_beside_steer(CALCULUS, AemorphText::Memory, "  ")
        .expect("Edit");
    assert_eq!(lobby.steer_phase(CALCULUS), SteerPhase::Closed);
    // An edit with a change holds Steer back, with the reason.
    let drafts = [(AemorphText::Memory, "Focus: my own words.")];
    let why = words::edit_open(AemorphText::Memory);
    assert_eq!(
        lobby.steer_open_refusal(CALCULUS, &drafts),
        Some(why.clone())
    );
    assert_eq!(lobby.open_steer(CALCULUS, &drafts), Err(why));
    assert_eq!(lobby.steer_phase(CALCULUS), SteerPhase::Closed);
    assert!(matches!(
        lobby.edit_phase(CALCULUS, AemorphText::Memory),
        EditPhase::Editing { .. }
    ));
    // An edit on its way holds it back too.
    lobby.save_text(CALCULUS, AemorphText::Memory, "Focus: my own words.");
    assert_eq!(
        lobby.steer_open_refusal(CALCULUS, &drafts),
        Some(words::edit_on_its_way(AemorphText::Memory))
    );
    // Words in the field of Steer hold Edit back, with the reason.
    let mut lobby = on_page(&page());
    lobby
        .open_steer(CALCULUS, NO_DRAFTS)
        .expect("the field opens");
    assert_eq!(
        lobby.edit_steer_refusal(CALCULUS, WORDS).as_deref(),
        Some(words::EDIT_WAITS)
    );
    assert_eq!(
        lobby.start_edit_beside_steer(CALCULUS, AemorphText::Instructions, WORDS),
        None
    );
    assert_eq!(
        lobby.edit_phase(CALCULUS, AemorphText::Instructions),
        EditPhase::Shown
    );
    assert!(matches!(
        lobby.steer_phase(CALCULUS),
        SteerPhase::Open { .. }
    ));
    // And words on their way.
    sent(&mut lobby, WORDS);
    assert_eq!(
        lobby.edit_steer_refusal(CALCULUS, "").as_deref(),
        Some(words::SENDING)
    );
}

#[test]
fn an_archived_aemorph_has_no_steer() {
    let mut lobby = lobby(true);
    assert!(lobby.serves_steer());
    assert!(!lobby.steer_offered(OLD));
    assert!(lobby.open_steer(OLD, NO_DRAFTS).is_err());
    assert_eq!(lobby.steer_phase(OLD), SteerPhase::Closed);
    assert!(matches!(
        lobby.send_steer(OLD, WORDS),
        LobbyStep::NotSent(_)
    ));
    // An aemorph that the lobby does not list has none either.
    assert!(!lobby.steer_offered("ae0c3b2d1f40ffff"));
}
