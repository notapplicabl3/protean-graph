//! The sheet of New aemorph: its two forms and their gates, its refusals in the lobby's words, the
//! create and the create with `from`, the place after a start and after a move, and a move that
//! failed.

use super::super::aemorph::tests::{land, lobby as plain_lobby};
use super::super::aemorph_keeper::tests::keeper;
use super::*;
use crate::attach::Composer;
use crate::lobby::{
    AEMORPH_KEEPER_CAPABILITY, AEMORPHS_CAPABILITY, AemorphEvent, HomePage, LobbyEvent,
};
use crate::models::SessionIndex;
use std::time::Instant;

const LECTURE: &str = "c4a1d0e9b8f70004";
const MADE: &str = "ae0c3b2d1f400010";

fn lecture() -> ChatKey {
    ChatKey {
        home: ChatHome::Home,
        thread: ThreadId::parse(LECTURE).expect("a thread id"),
    }
}

/// The new aemorph as the lobby answers a start: `updating`, with its start entry.
fn made(moved: Option<&str>) -> Aemorph {
    serde_json::from_value(serde_json::json!({
        "id": MADE, "name": "Lecture notes", "pinned": false, "archived": false,
        "created": "2026-10-18T09:04:00+00:00", "last": "2026-10-18T09:04:00+00:00",
        "chats": if moved.is_some() { 1 } else { 0 }, "state": "updating",
        "about": "The lecture.", "instructions": "The lecture.", "memory": "",
        "bounds": {"instructions": 6000, "memory": 12000}, "keeper_usd": 0.0,
        "log": [{"n": 1, "when": "2026-10-18T09:04:00+00:00", "who": "operator", "kind": "start",
                 "chat": moved, "changed": ["instructions"]}],
        "moved": moved,
    }))
    .expect("a new aemorph")
}

fn sent(step: LobbyStep) -> (PressId, AemorphEffect) {
    match step {
        LobbyStep::Sent { id, effects } => match effects.as_slice() {
            [LobbyEffect::Aemorphs(effect)] => (id, effect.clone()),
            other => panic!("one create: {other:?}"),
        },
        LobbyStep::NotSent(why) => panic!("not sent: {why}"),
    }
}

fn answer(lobby: &mut Lobby, id: PressId, result: Result<Aemorph, BrainError>) -> Vec<LobbyEffect> {
    lobby.apply(LobbyEvent::Aemorphs(AemorphEvent::Created { id, result }))
}

#[test]
fn the_sheet_needs_the_keeper_and_a_start_from_a_chat_also_needs_aemorph_from() {
    let mut before = plain_lobby(true);
    let effects = before.follow_aemorphs();
    land(&mut before, effects);
    assert_eq!(before.open_start_sheet(StartFrom::Scratch), None);
    assert!(before.start_sheet().is_none());
    assert!(!before.can_start_from(&lecture()));
    // The keeper with no `aemorph_from`: from scratch only.
    let mut kept = Lobby::new();
    let capabilities = [
        "chat",
        "chat_threads",
        "chat_home",
        AEMORPHS_CAPABILITY,
        AEMORPH_KEEPER_CAPABILITY,
    ];
    kept.apply(LobbyEvent::Index {
        index: SessionIndex {
            capabilities: capabilities.iter().map(|c| c.to_string()).collect(),
            ..SessionIndex::default()
        },
        now: Instant::now(),
    });
    let effects = kept.follow_aemorphs();
    land(&mut kept, effects);
    assert!(!kept.can_start_from(&lecture()));
    assert_eq!(
        kept.open_start_sheet(StartFrom::Chat(lecture().thread)),
        None
    );
    assert_eq!(
        kept.open_start_sheet(StartFrom::Scratch),
        Some(String::new())
    );
    // With both: a chat of the chat home with a turn; never a chat of an aemorph or a draft.
    let lobby = keeper();
    assert!(lobby.can_start_from(&lecture()));
    let draft = ChatKey {
        home: ChatHome::Home,
        thread: ThreadId::parse("c4a1d0e9b8f7ffff").unwrap(),
    };
    assert!(!lobby.can_start_from(&draft));
    let of_aemorph = ChatKey::aemorph("ae0c3b2d1f400001", lecture().thread);
    assert!(!lobby.can_start_from(&of_aemorph));
}

#[test]
fn from_scratch_the_sheet_sends_the_name_and_the_text_and_the_new_page_shows() {
    let mut lobby = keeper();
    assert_eq!(
        lobby.open_start_sheet(StartFrom::Scratch),
        Some(String::new())
    );
    let sheet = lobby.start_sheet().expect("open");
    assert_eq!(
        (sheet.from.clone(), sheet.phase.clone()),
        (StartFrom::Scratch, SheetPhase::Open)
    );
    assert_eq!(
        lobby.sheet_refusal("", "The lecture."),
        Some("The name must have 1 to 50 characters.".to_string())
    );
    assert_eq!(
        lobby.sheet_refusal("Notes", "  "),
        Some("Say what the aemorph is about.".to_string())
    );
    assert_eq!(lobby.sheet_refusal(" Lecture notes ", "The lecture."), None);
    let (id, effect) = sent(lobby.submit_start_sheet(" Lecture notes ", "The lecture."));
    assert_eq!(
        effect,
        AemorphEffect::Create {
            id,
            name: "Lecture notes".into(),
            about: "The lecture.".into()
        }
    );
    assert_eq!(
        lobby.start_sheet().map(|s| s.phase.clone()),
        Some(SheetPhase::Sending(id))
    );
    assert!(
        lobby.sheet_refusal("Other", "Text").is_some(),
        "one at a time"
    );
    let effects = answer(&mut lobby, id, Ok(made(None)));
    let its_chats = ChatHome::Aemorph(MADE.into());
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, LobbyEffect::FetchThreads { home, .. } if *home == its_chats)),
        "its list of chats is read at once, for its page's composer"
    );
    assert!(lobby.start_sheet().is_none(), "the sheet closes");
    assert_eq!(
        lobby.chat_place(),
        ChatPlace::Page(MADE.into()),
        "its page shows"
    );
    assert!(lobby.aemorph_summary(MADE).is_some(), "the list has it");
    assert!(
        lobby.writing_first(MADE),
        "its keeper writes the first instructions"
    );
    assert_eq!(
        lobby.take_started(),
        Some(Started {
            aemorph: MADE.into(),
            moved: None
        })
    );
    assert_eq!(lobby.take_started(), None);
}

#[test]
fn a_refusal_keeps_the_sheet_open_with_the_lobbys_words() {
    let mut lobby = keeper();
    lobby.open_start_sheet(StartFrom::Scratch);
    let (id, _) = sent(lobby.submit_start_sheet("Notes", "Text"));
    answer(
        &mut lobby,
        id,
        Err(BrainError::Refused {
            status: 400,
            error: "about is longer than 8000 characters".into(),
        }),
    );
    let sheet = lobby.start_sheet().expect("the sheet stays");
    assert_eq!(sheet.phase, SheetPhase::Open);
    assert_eq!(
        sheet.refusal.as_deref(),
        Some("about is longer than 8000 characters")
    );
    assert_eq!(lobby.chat_place(), ChatPlace::Home, "no page opened");
    assert_eq!(lobby.take_started(), None);
    // The sheet sends again; its refusal clears.
    let (id, _) = sent(lobby.submit_start_sheet("Notes", "Short."));
    assert_eq!(lobby.start_sheet().and_then(|s| s.refusal.clone()), None);
    answer(&mut lobby, id, Err(BrainError::Transport("closed".into())));
    assert_eq!(
        lobby
            .start_sheet()
            .and_then(|s| s.refusal.clone())
            .as_deref(),
        Some("no answer: closed")
    );
    lobby.close_start_sheet();
    assert!(lobby.start_sheet().is_none());
}

#[test]
fn from_a_chat_the_sheet_proposes_its_title_and_the_chat_moves_under_the_new_aemorph() {
    let mut lobby = keeper();
    let name = lobby.open_start_sheet(StartFrom::Chat(lecture().thread));
    assert_eq!(name.as_deref(), Some("Summarize the lecture notes"));
    let (id, effect) = sent(lobby.submit_start_sheet("Lecture notes", "The lecture."));
    assert_eq!(
        effect,
        AemorphEffect::CreateFrom {
            id,
            name: "Lecture notes".into(),
            about: "The lecture.".into(),
            from: lecture().thread,
        }
    );
    let effects = answer(&mut lobby, id, Ok(made(Some(LECTURE))));
    let home = ChatHome::Aemorph(MADE.into());
    let lists: Vec<&ChatHome> = effects
        .iter()
        .filter_map(|e| match e {
            LobbyEffect::FetchThreads { home, .. } => Some(home),
            _ => None,
        })
        .collect();
    assert!(
        lists.contains(&&ChatHome::Home) && lists.contains(&&home),
        "{lists:?}"
    );
    let loose = lobby.thread_list(&ChatHome::Home);
    assert!(
        loose
            .shown()
            .chain(&loose.archived)
            .all(|r| r.key != lecture()),
        "the loose list no longer has it"
    );
    let moved = ChatKey::aemorph(MADE, lecture().thread);
    assert_eq!(lobby.chat_place(), ChatPlace::Chat(MADE.into()));
    assert_eq!(
        lobby.open_key(&home),
        moved,
        "the moved chat is selected under it"
    );
    assert_eq!(
        lobby.take_started(),
        Some(Started {
            aemorph: MADE.into(),
            moved: Some(moved)
        })
    );
    // Its list lands: the moved chat is its row, open.
    land(&mut lobby, effects);
}

#[test]
fn a_move_that_failed_keeps_the_sheet_and_the_chat_in_its_place() {
    let mut lobby = keeper();
    lobby.open_start_sheet(StartFrom::Chat(lecture().thread));
    let (id, _) = sent(lobby.submit_start_sheet("Lecture notes", "The lecture."));
    let words = format!(
        "chat {LECTURE} did not move: the digests of its files differ after the rename; it is back in its place"
    );
    answer(
        &mut lobby,
        id,
        Err(BrainError::Refused {
            status: 500,
            error: words.clone(),
        }),
    );
    assert_eq!(
        lobby.start_sheet().and_then(|s| s.refusal.clone()),
        Some(words)
    );
    assert!(
        lobby.thread_summary(&lecture()).is_some(),
        "the chat is in its place"
    );
    assert_eq!(lobby.chat_place(), ChatPlace::Home);
}

#[test]
fn a_chat_whose_question_waits_cannot_start_an_aemorph() {
    let mut lobby = keeper();
    lobby.open_start_sheet(StartFrom::Chat(lecture().thread));
    let LobbyStep::Sent { .. } = lobby.chat(&lecture(), "One more question?", 0.0) else {
        panic!("the question goes");
    };
    assert_eq!(
        lobby
            .sheet_refusal("Lecture notes", "The lecture.")
            .as_deref(),
        Some("A question in this chat waits for its answer.")
    );
}

#[test]
fn a_long_title_is_cut_after_a_word_to_fifty_characters() {
    assert_eq!(proposed_name("  Plan the week  "), "Plan the week");
    let long =
        "Compare the convergence tests for series with positive terms and with alternating signs";
    let name = proposed_name(long);
    assert!(name.chars().count() <= 50, "{name}");
    assert_eq!(name, "Compare the convergence tests for series with…");
}

/// The lists that a move reads land as the lobby gives them after the move: the chat home's
/// without the moved chat, the new aemorph's with it.
fn lists_after_the_move(lobby: &mut Lobby, effects: Vec<LobbyEffect>) {
    let home: crate::models::chat::ThreadIndex =
        serde_json::from_str(&crate::test_support::fixture("chat-home-threads.json")).unwrap();
    let (moved, rest): (Vec<_>, Vec<_>) = home.threads.into_iter().partition(|t| t.id == LECTURE);
    for effect in effects {
        if let LobbyEffect::FetchThreads { home, ticket } = effect {
            let threads = match &home {
                ChatHome::Home => rest.clone(),
                ChatHome::Aemorph(id) if id == MADE => moved.clone(),
                _ => continue,
            };
            lobby.apply(LobbyEvent::ThreadsRead {
                home,
                ticket,
                result: Ok(crate::models::chat::ThreadIndex {
                    threads,
                    ..Default::default()
                }),
            });
        }
    }
}

/// The question that `step` sends: its conversation.
fn asked(step: LobbyStep) -> ChatKey {
    let LobbyStep::Sent { effects, .. } = step else {
        panic!("the question goes");
    };
    effects
        .into_iter()
        .find_map(|e| match e {
            LobbyEffect::Chat { key, .. } | LobbyEffect::ChatStream { key, .. } => Some(key),
            _ => None,
        })
        .expect("one question")
}

#[test]
fn a_move_that_lands_after_the_sheet_closed_is_applied_and_the_page_follows_the_chat() {
    let mut lobby = keeper();
    let effects = lobby.open_thread(&lecture());
    land(&mut lobby, effects);
    assert_eq!(lobby.home_page(), HomePage::Conversation(lecture()));
    lobby.open_start_sheet(StartFrom::Chat(lecture().thread));
    let (id, _) = sent(lobby.submit_start_sheet("Lecture notes", "The lecture."));
    // Cancel while Create and move is on its way; then the lobby's answer lands.
    lobby.close_start_sheet();
    let effects = answer(&mut lobby, id, Ok(made(Some(LECTURE))));
    assert!(lobby.start_sheet().is_none(), "the sheet stays closed");
    let moved = ChatKey::aemorph(MADE, lecture().thread);
    let loose = lobby.thread_list(&ChatHome::Home);
    assert!(
        loose
            .shown()
            .chain(&loose.archived)
            .all(|r| r.key != lecture()),
        "the loose list no longer has it"
    );
    lists_after_the_move(&mut lobby, effects);
    let under = lobby.thread_list(&ChatHome::Aemorph(MADE.into()));
    assert!(
        under.shown().any(|r| r.key == moved),
        "the chat is under the aemorph"
    );
    assert!(
        lobby.aemorph_summary(MADE).is_some(),
        "the list has the aemorph"
    );
    // The page shows the same chat at its new key.
    assert_eq!(lobby.chat_place(), ChatPlace::Chat(MADE.into()));
    assert_eq!(lobby.home_page(), HomePage::Conversation(moved.clone()));
    // A send from its composer names the aemorph and the thread.
    let key = asked(lobby.chat(&moved, "One more question?", 0.0));
    assert_eq!(key.home.wire(), [("aemorph", MADE.to_string())]);
    assert_eq!(key.wire_thread(), Some(LECTURE));
}

#[test]
fn a_move_after_the_sheet_closed_leaves_the_page_where_it_is_when_it_shows_another_chat() {
    let mut lobby = keeper();
    let other = ChatKey {
        home: ChatHome::Home,
        thread: ThreadId::parse("c4a1d0e9b8f70001").unwrap(),
    };
    lobby.open_start_sheet(StartFrom::Chat(lecture().thread));
    let (id, _) = sent(lobby.submit_start_sheet("Lecture notes", "The lecture."));
    lobby.close_start_sheet();
    let effects = lobby.open_thread(&other);
    land(&mut lobby, effects);
    answer(&mut lobby, id, Ok(made(Some(LECTURE))));
    assert_eq!(lobby.chat_place(), ChatPlace::Home, "the page stays");
    assert_eq!(lobby.home_page(), HomePage::Conversation(other));
    assert_eq!(
        lobby.open_key(&ChatHome::Aemorph(MADE.into())),
        ChatKey::aemorph(MADE, lecture().thread),
        "the moved chat is the open chat of its aemorph"
    );
    assert!(
        lobby.thread_summary(&lecture()).is_none(),
        "not in the chat home"
    );
}

/// The lobby lists `files` too, and its limits landed.
fn with_files(lobby: &mut Lobby) {
    let mut index = lobby.index().cloned().unwrap_or_default();
    index.capabilities.push("files".to_string());
    let effects = lobby.apply(LobbyEvent::Index {
        index,
        now: Instant::now(),
    });
    for effect in effects {
        if let LobbyEffect::Files(crate::lobby::FilesEffect::List {
            store: None,
            ticket,
        }) = effect
        {
            let limits = crate::test_support::fixture("files-limits.json");
            lobby.apply(LobbyEvent::Files(crate::lobby::FilesEvent::Listed {
                store: None,
                ticket,
                result: Ok(serde_json::from_str(&limits).expect("limits")),
            }));
        }
    }
}

/// A file added to `composer`, and its upload's effect.
fn add_file(lobby: &mut Lobby, composer: &Composer, name: &str) -> (Composer, u64) {
    let bytes = crate::attach::Payload(vec![7u8; 5].into());
    let effects = lobby
        .attach_bytes(composer, name, bytes, None)
        .expect("the file goes");
    effects
        .into_iter()
        .find_map(|e| match e {
            LobbyEffect::Files(crate::lobby::FilesEffect::Upload {
                composer, local, ..
            }) => Some((composer, local)),
            _ => None,
        })
        .expect("its upload")
}

fn uploaded(lobby: &mut Lobby, (composer, local): (Composer, u64), id: &str) {
    lobby.apply(LobbyEvent::Files(crate::lobby::FilesEvent::Uploaded {
        composer,
        local,
        result: Ok(crate::models::FileEntry {
            id: id.into(),
            name: format!("{id}.pdf"),
            bytes: 5,
            ..crate::models::FileEntry::default()
        }),
    }));
}

#[test]
fn the_files_on_the_moved_chats_composer_go_with_it_whether_or_not_the_sheet_is_open() {
    for cancelled in [false, true] {
        let mut lobby = keeper();
        with_files(&mut lobby);
        let old = Composer::Chat(lecture());
        let upload = add_file(&mut lobby, &old, "notes.pdf");
        uploaded(&mut lobby, upload, "f9");
        // A second file is on its way when the move lands.
        let waiting = add_file(&mut lobby, &old, "scan.pdf");
        assert_eq!(lobby.draft_ids(&old), ["f9"]);
        lobby.open_start_sheet(StartFrom::Chat(lecture().thread));
        let (id, _) = sent(lobby.submit_start_sheet("Lecture notes", "The lecture."));
        if cancelled {
            lobby.close_start_sheet();
        }
        answer(&mut lobby, id, Ok(made(Some(LECTURE))));
        let new = Composer::Chat(ChatKey::aemorph(MADE, lecture().thread));
        assert_eq!(lobby.draft_ids(&new), ["f9"], "cancelled: {cancelled}");
        assert!(lobby.draft(&old).is_none(), "the old key has none");
        // The answer of the file on its way finds the draft at its new key.
        uploaded(&mut lobby, waiting, "f10");
        assert_eq!(lobby.draft_ids(&new), ["f9", "f10"]);
        assert!(lobby.draft(&old).is_none());
    }
}
