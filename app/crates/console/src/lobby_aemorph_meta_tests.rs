//! The menu of an aemorph: its items, Rename, Pin and Archive through `POST /aemorph/meta`, the
//! notice "Aemorph archived" with Undo, a refusal in the lobby's words, and a creation.

use super::super::aemorph::tests::{self as aemorphs, CALCULUS, OLD, served};
use super::*;
use crate::lobby::{AemorphEvent, ChatPlace, LobbyEvent};
use crate::models::aemorph::AemorphSummary;

fn sent(step: LobbyStep) -> (PressId, AemorphChange) {
    match step {
        LobbyStep::Sent { id, effects } => match effects.as_slice() {
            [LobbyEffect::Aemorphs(AemorphEffect::Meta { change, .. })] => (id, change.clone()),
            other => panic!("one meta write: {other:?}"),
        },
        LobbyStep::NotSent(why) => panic!("not sent: {why}"),
    }
}

/// The lobby's answer to the write `id` of the aemorph `aemorph`: its three values after it.
fn answer(lobby: &mut Lobby, id: PressId, aemorph: &str, meta: AemorphMeta) -> Vec<LobbyEffect> {
    lobby.apply(LobbyEvent::Aemorphs(AemorphEvent::MetaSet {
        id,
        aemorph: aemorph.to_string(),
        result: Ok(meta),
    }))
}

fn summary<'a>(lobby: &'a Lobby, id: &str) -> &'a AemorphSummary {
    lobby.aemorph_summary(id).expect("listed")
}

#[test]
fn the_items_are_rename_pin_and_archive_and_unarchive_for_an_archived_one() {
    let lobby = served();
    assert_eq!(
        lobby.aemorph_items(CALCULUS),
        [MetaItem::Rename, MetaItem::Pin, MetaItem::Archive]
    );
    assert_eq!(
        lobby.aemorph_items("ae0c3b2d1f400003"),
        [MetaItem::Rename, MetaItem::Unpin, MetaItem::Archive]
    );
    assert_eq!(lobby.aemorph_items(OLD), [MetaItem::Unarchive]);
    assert!(
        lobby.aemorph_items("ae0c3b2d1f400009").is_empty(),
        "not listed"
    );
    assert!(aemorphs::lobby(false).aemorph_items(CALCULUS).is_empty());
}

#[test]
fn rename_sends_the_name_and_its_answer_shows_at_once() {
    let mut lobby = served();
    assert!(lobby.aemorph_renames(CALCULUS, "Calculus 2"));
    assert!(
        !lobby.aemorph_renames(CALCULUS, "  Calculus II "),
        "the same name"
    );
    let (id, change) =
        sent(lobby.aemorph_press(CALCULUS, MetaPress::Rename(" Calculus 2 ".into())));
    assert_eq!(change.name.as_deref(), Some("Calculus 2"));
    assert_eq!((change.pinned, change.archived), (None, None));
    assert!(lobby.is_aemorph_pending(CALCULUS));
    assert!(
        lobby
            .aemorph_refusal(CALCULUS, &MetaPress::Pin)
            .is_some_and(|why| why.contains("already waiting")),
        "one write at a time"
    );
    let meta = AemorphMeta {
        name: "Calculus 2".into(),
        ..AemorphMeta::default()
    };
    let effects = answer(&mut lobby, id, CALCULUS, meta);
    assert_eq!(summary(&lobby, CALCULUS).name, "Calculus 2");
    assert_eq!(lobby.aemorph_name(CALCULUS), "Calculus 2");
    assert!(!lobby.is_aemorph_pending(CALCULUS));
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, LobbyEffect::Aemorphs(AemorphEffect::List { .. }))),
        "the list is read again"
    );
    // An empty name and a name over 50 characters do not go.
    for bad in ["   ", &"a".repeat(51)] {
        let step = lobby.aemorph_press(CALCULUS, MetaPress::Rename(bad.to_string()));
        assert_eq!(
            step,
            LobbyStep::NotSent(crate::record::aemorph::NAME_REFUSED.to_string())
        );
    }
}

#[test]
fn pin_puts_the_aemorph_at_the_top_of_the_group() {
    let mut lobby = served();
    let (id, change) = sent(lobby.aemorph_press(CALCULUS, MetaPress::Pin));
    assert_eq!(change.pinned, Some(true));
    let meta = AemorphMeta {
        name: "Calculus II".into(),
        pinned: true,
        archived: false,
    };
    answer(&mut lobby, id, CALCULUS, meta);
    let group = lobby.aemorph_group("");
    let first: Vec<&str> = group.rows.iter().map(|r| r.id.as_str()).take(2).collect();
    // Two pinned aemorphs: the newer activity first.
    assert_eq!(first, [CALCULUS, "ae0c3b2d1f400003"]);
}

#[test]
fn archive_opens_no_dialog_and_undo_unarchives_it_once() {
    let mut lobby = served();
    lobby.open_aemorph_page(CALCULUS);
    let (id, change) = sent(lobby.aemorph_press(CALCULUS, MetaPress::Archive));
    assert_eq!(change.archived, Some(true));
    assert_eq!(
        lobby.archived_aemorph(),
        None,
        "no notice before the answer"
    );
    let meta = AemorphMeta {
        name: "Calculus II".into(),
        pinned: false,
        archived: true,
    };
    answer(&mut lobby, id, CALCULUS, meta);
    assert_eq!(lobby.archived_aemorph(), Some(CALCULUS));
    let group = lobby.aemorph_group("");
    assert!(group.rows.iter().all(|r| r.id != CALCULUS));
    assert!(
        group.archived.iter().any(|r| r.id == CALCULUS),
        "under Archived"
    );
    // Its page stays, and its chats are read with their composers closed.
    assert_eq!(lobby.chat_place(), ChatPlace::Page(CALCULUS.into()));
    // Undo: one Unarchive, and the notice goes.
    let (id, change) = sent(lobby.undo_aemorph_archive());
    assert_eq!(change.archived, Some(false));
    assert_eq!(lobby.archived_aemorph(), None);
    answer(
        &mut lobby,
        id,
        CALCULUS,
        AemorphMeta {
            name: "Calculus II".into(),
            ..AemorphMeta::default()
        },
    );
    assert!(!summary(&lobby, CALCULUS).archived);
    assert!(matches!(
        lobby.undo_aemorph_archive(),
        LobbyStep::NotSent(_)
    ));
    // The close of the notice ends Undo.
    let (id, _) = sent(lobby.aemorph_press(CALCULUS, MetaPress::Archive));
    answer(
        &mut lobby,
        id,
        CALCULUS,
        AemorphMeta {
            archived: true,
            ..AemorphMeta::default()
        },
    );
    lobby.dismiss_aemorph_archived();
    assert_eq!(lobby.archived_aemorph(), None);
}

#[test]
fn a_refusal_changes_nothing_and_says_why_in_the_lobbys_words() {
    let mut lobby = served();
    let (id, _) = sent(lobby.aemorph_press(CALCULUS, MetaPress::Archive));
    let effects = lobby.apply(LobbyEvent::Aemorphs(AemorphEvent::MetaSet {
        id,
        aemorph: CALCULUS.into(),
        result: Err(BrainError::Refused {
            status: 404,
            error: "no aemorph ae0c3b2d1f400001".into(),
        }),
    }));
    assert!(effects.is_empty());
    assert!(!summary(&lobby, CALCULUS).archived);
    assert_eq!(lobby.archived_aemorph(), None);
    let notices = lobby.take_aemorph_notices();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].title, "Archive: refused");
    assert_eq!(
        notices[0].line.as_deref(),
        Some("no aemorph ae0c3b2d1f400001")
    );
    assert!(lobby.take_aemorph_notices().is_empty(), "once");
}

#[test]
fn a_creation_sends_the_name_and_the_text_and_its_aemorph_joins_the_list() {
    let mut lobby = served();
    assert!(lobby.create_refusal("", "Help me.").is_some());
    assert!(lobby.create_refusal("Notes", "   ").is_some());
    let step = lobby.create_aemorph(" Physics ", "Help me with mechanics.");
    let LobbyStep::Sent { id, effects } = step else {
        panic!("the creation goes");
    };
    assert_eq!(
        effects,
        [LobbyEffect::Aemorphs(AemorphEffect::Create {
            id,
            name: "Physics".into(),
            about: "Help me with mechanics.".into(),
        })]
    );
    assert!(
        lobby.create_refusal("More", "Text").is_some(),
        "one at a time"
    );
    let made = Aemorph {
        id: "ae0c3b2d1f400010".into(),
        name: "Physics".into(),
        created: "2026-10-18T09:04:00+00:00".into(),
        last: "2026-10-18T09:04:00+00:00".into(),
        ..Aemorph::default()
    };
    let effects = lobby.apply(LobbyEvent::Aemorphs(AemorphEvent::Created {
        id,
        result: Ok(made.clone()),
    }));
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, LobbyEffect::Aemorphs(AemorphEffect::List { .. })))
    );
    assert_eq!(lobby.aemorph_name("ae0c3b2d1f400010"), "Physics");
    assert_eq!(lobby.take_created(), Some(Ok(made)));
    assert_eq!(lobby.take_created(), None);
    assert!(
        aemorphs::lobby(false)
            .create_refusal("Notes", "Text")
            .is_some()
    );
}
