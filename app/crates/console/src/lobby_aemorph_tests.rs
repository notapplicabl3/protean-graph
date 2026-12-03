//! The aemorphs of Chat mode: the gate, the reads (when Chat mode shows, after an answer, when
//! the list lands), the place of the Chat page, the order of the sidebar group and the place of a
//! pinned aemorph, a chat that shows only under its aemorph, the search, the closed composer of
//! an archived aemorph, and the question chats of a chat of an aemorph.

use super::*;
use crate::chat_key::ThreadId;
use crate::lobby::{ChatRefusal, ChatStreamEvent, HomePage, LobbyEvent, LobbyStep, StreamEnd};
use crate::models::chat::ThreadIndex;
use crate::models::{ChatAnswer, SessionIndex};
use crate::record::threads::MarkKind;
use crate::test_support::fixture;
use std::time::Instant;

/// 2026-10-18 09:05:00 UTC.
const NOW: f64 = 1_792_314_300.0;
const HOME: &[&str] = &["chat", "chat_stream", "chat_threads", "chat_home"];
pub(in crate::lobby) const CALCULUS: &str = "ae0c3b2d1f400001";
pub(in crate::lobby) const SPANISH: &str = "ae0c3b2d1f400002";
pub(in crate::lobby) const THESIS: &str = "ae0c3b2d1f400003";
pub(in crate::lobby) const OLD: &str = "ae0c3b2d1f400004";
const RATIO: &str = "c8e1a2b3d4f50001";
const FINAL: &str = "c8e1a2b3d4f50003";
const QUIZ: &str = "c8e1a2b3d4f50009";
const LECTURE: &str = "c4a1d0e9b8f70004";

fn thread(id: &str) -> ThreadId {
    ThreadId::parse(id).expect("a thread id")
}

pub(in crate::lobby) fn chat_of(aemorph: &str, id: &str) -> ChatKey {
    ChatKey::aemorph(aemorph, thread(id))
}

fn home_chat(id: &str) -> ChatKey {
    ChatKey {
        home: ChatHome::Home,
        thread: thread(id),
    }
}

fn capabilities(aemorphs: bool) -> Vec<&'static str> {
    let mut all = HOME.to_vec();
    if aemorphs {
        all.extend(["chat_about", AEMORPHS_CAPABILITY]);
    }
    all
}

pub(in crate::lobby) fn lobby(aemorphs: bool) -> Lobby {
    let mut lobby = Lobby::new();
    lobby.apply(LobbyEvent::Index {
        index: SessionIndex {
            capabilities: capabilities(aemorphs)
                .iter()
                .map(|c| c.to_string())
                .collect(),
            ..SessionIndex::default()
        },
        now: Instant::now(),
    });
    lobby
}

pub(in crate::lobby) fn aemorph_list() -> AemorphIndex {
    serde_json::from_str(&fixture("aemorphs.json")).expect("the list fixture")
}

/// The chats of `aemorph` in the fixture.
fn chats(aemorph: &str) -> ThreadIndex {
    let all: HashMap<String, ThreadIndex> =
        serde_json::from_str(&fixture("aemorph-chats.json")).expect("the chats fixture");
    all.get(aemorph).cloned().unwrap_or_default()
}

/// Each read in `effects` lands from the fixtures, and each read that a landing asks for too.
pub(in crate::lobby) fn land(lobby: &mut Lobby, mut effects: Vec<LobbyEffect>) {
    for _ in 0..8 {
        let mut next = Vec::new();
        for effect in effects {
            let event = match effect {
                LobbyEffect::Aemorphs(AemorphEffect::List { ticket }) => {
                    LobbyEvent::Aemorphs(AemorphEvent::Listed {
                        ticket,
                        result: Ok(aemorph_list()),
                    })
                }
                LobbyEffect::FetchThreads { home, ticket } => LobbyEvent::ThreadsRead {
                    result: Ok(match &home {
                        ChatHome::Aemorph(id) => chats(id),
                        ChatHome::Home => {
                            serde_json::from_str(&fixture("chat-home-threads.json")).unwrap()
                        }
                        _ => ThreadIndex::default(),
                    }),
                    home,
                    ticket,
                },
                _ => continue,
            };
            next.extend(lobby.apply(event));
        }
        effects = next;
    }
}

/// A lobby that serves aemorphs, after Chat mode showed: the list and each list of chats landed.
pub(in crate::lobby) fn served() -> Lobby {
    let mut lobby = lobby(true);
    let effects = lobby.follow_aemorphs();
    land(&mut lobby, effects);
    lobby
}

fn names(rows: &[AemorphRow]) -> Vec<&str> {
    rows.iter().map(|r| r.name.as_str()).collect()
}

fn titles(rows: &[ThreadRow]) -> Vec<&str> {
    rows.iter().map(|r| r.title.as_str()).collect()
}

#[test]
fn a_lobby_without_aemorphs_asks_for_nothing_and_shows_no_group() {
    let mut lobby = lobby(false);
    assert!(!lobby.serves_aemorphs());
    assert!(lobby.follow_aemorphs().is_empty(), "no read");
    assert_eq!(lobby.aemorph_group(""), AemorphGroup::default());
    assert_eq!(lobby.aemorph_group("plan"), AemorphGroup::default());
    assert_eq!(lobby.chat_place(), ChatPlace::Home);
    assert!(lobby.open_aemorph_page(CALCULUS).is_empty());
    assert_eq!(
        lobby.chat_place(),
        ChatPlace::Home,
        "the page stays the chat home's"
    );
    // A chat of an aemorph is no home that this lobby serves.
    let key = chat_of(CALCULUS, RATIO);
    assert!(lobby.open_thread(&key).is_empty());
    assert_eq!(lobby.composer_refusal(&key), Some(ChatRefusal::NotServed));
    assert!(lobby.new_chat(&key.home, true, NOW).is_none());
}

#[test]
fn chat_mode_reads_the_list_once_and_its_landing_reads_the_chats_of_each_aemorph() {
    let mut lobby = lobby(true);
    let effects = lobby.follow_aemorphs();
    let ticket = effects
        .iter()
        .find_map(|e| match e {
            LobbyEffect::Aemorphs(AemorphEffect::List { ticket }) => Some(*ticket),
            _ => None,
        })
        .expect("one read of the list");
    assert!(
        effects.iter().any(|e| matches!(
            e,
            LobbyEffect::FetchThreads {
                home: ChatHome::Home,
                ..
            }
        )),
        "the chat home's list, for the sidebar: {effects:?}"
    );
    assert!(lobby.follow_aemorphs().is_empty(), "a read on its way");
    let landed = lobby.apply(LobbyEvent::Aemorphs(AemorphEvent::Listed {
        ticket,
        result: Ok(aemorph_list()),
    }));
    let homes: Vec<ChatHome> = landed
        .iter()
        .filter_map(|e| match e {
            LobbyEffect::FetchThreads { home, .. } => Some(home.clone()),
            _ => None,
        })
        .collect();
    let each: Vec<ChatHome> = [CALCULUS, SPANISH, THESIS, OLD]
        .iter()
        .map(|id| ChatHome::Aemorph(id.to_string()))
        .collect();
    assert_eq!(homes, each);
    assert_eq!(lobby.aemorphs().len(), 4);
    assert!(lobby.follow_aemorphs().is_empty(), "read once");
}

#[test]
fn a_new_list_reads_again_only_the_chats_of_an_aemorph_whose_activity_changed() {
    let mut lobby = served();
    let renewed = lobby.renew_threads(&ChatHome::Home);
    let ticket = renewed
        .iter()
        .find_map(|e| match e {
            LobbyEffect::Aemorphs(AemorphEffect::List { ticket }) => Some(*ticket),
            _ => None,
        })
        .expect("the renewal reads the list of aemorphs");
    let mut list = aemorph_list();
    list.aemorphs[1].last = "2026-10-18T09:00:00+00:00".to_string();
    list.aemorphs[1].chats = 3;
    let landed = lobby.apply(LobbyEvent::Aemorphs(AemorphEvent::Listed {
        ticket,
        result: Ok(list),
    }));
    let homes: Vec<&ChatHome> = landed
        .iter()
        .filter_map(|e| match e {
            LobbyEffect::FetchThreads { home, .. } => Some(home),
            _ => None,
        })
        .collect();
    assert_eq!(homes, [&ChatHome::Aemorph(SPANISH.to_string())]);
}

#[test]
fn an_answer_in_a_chat_renews_the_list_of_aemorphs_as_it_renews_the_chat_homes() {
    let mut lobby = served();
    let key = chat_of(CALCULUS, RATIO);
    lobby.open_thread(&key);
    let LobbyStep::Sent { id, effects } = lobby.chat(&key, "And the root test?", NOW) else {
        panic!("the question goes");
    };
    assert!(matches!(
        &effects[0],
        LobbyEffect::ChatStream { key: asked, .. } if *asked == key
    ));
    let answer = ChatAnswer {
        reply: "It works too.".into(),
        ..ChatAnswer::default()
    };
    let effects = lobby.apply(LobbyEvent::ChatStream(ChatStreamEvent::Ended {
        id,
        key: key.clone(),
        end: Ok(StreamEnd::Done(answer)),
    }));
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, LobbyEffect::FetchThreads { home, .. } if *home == key.home))
    );
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, LobbyEffect::Aemorphs(AemorphEffect::List { .. })))
    );
    // A lobby without aemorphs renews the chat home's list as before, and nothing else.
    let mut plain = lobby_without_aemorphs_listed();
    let effects = plain.renew_threads(&ChatHome::Home);
    assert_eq!(effects.len(), 1);
    assert!(matches!(effects[0], LobbyEffect::FetchThreads { .. }));
}

fn lobby_without_aemorphs_listed() -> Lobby {
    let mut lobby = lobby(false);
    let effects = lobby.open_tab(&ChatHome::Home, NOW);
    land(&mut lobby, effects);
    lobby
}

#[test]
fn the_group_puts_a_pinned_aemorph_first_then_orders_by_last_activity() {
    let lobby = served();
    let group = lobby.aemorph_group("");
    assert_eq!(
        names(&group.rows),
        ["Thesis notes", "Calculus II", "Spanish B1"]
    );
    assert!(
        group.rows[0].pinned,
        "the pinned one is at the top, not in Pinned"
    );
    assert_eq!(names(&group.archived), ["Old project ideas"]);
    assert!(group.shows() && group.found.is_empty());
    // The chats of an aemorph, in their order; its archived chat is under the Archived row.
    let calculus = &group.rows[1];
    assert_eq!(
        titles(&calculus.chats),
        [
            "Ratio test practice",
            "Radius of convergence",
            "Plan for the final exam"
        ]
    );
    let archived: Vec<(&str, &str)> = group
        .archived_chats
        .iter()
        .map(|f| (f.row.title.as_str(), f.name.as_str()))
        .collect();
    assert_eq!(archived, [("Old quiz review", "Calculus II")]);
    assert_eq!(group.archived_chats[0].row.key, chat_of(CALCULUS, QUIZ));
    assert_eq!(group.archived_count(), 2);
    // A newer activity moves an aemorph up among the ones that are not pinned.
    let mut lobby = lobby;
    let key = chat_of(SPANISH, "c8e1a2b3d4f50005");
    lobby.open_thread(&key);
    let _ = lobby.chat(&key, "Ten more words?", NOW);
    assert_eq!(
        names(&lobby.aemorph_group("").rows),
        ["Thesis notes", "Spanish B1", "Calculus II"]
    );
}

#[test]
fn a_chat_of_an_aemorph_shows_only_under_its_aemorph() {
    let mut lobby = served();
    let ratio = chat_of(CALCULUS, RATIO);
    let home: Vec<ChatKey> = lobby
        .thread_list(&ChatHome::Home)
        .shown()
        .map(|r| r.key.clone())
        .collect();
    assert!(home.iter().all(|k| k.home == ChatHome::Home));
    // A new chat of an aemorph that this app asked in has its row under its aemorph only.
    let made = lobby
        .new_chat(&ChatHome::Aemorph(SPANISH.into()), true, NOW)
        .expect("a draft");
    let key = made.key().clone();
    assert!(matches!(
        lobby.chat(&key, "Hola?", NOW),
        LobbyStep::Sent { .. }
    ));
    let group = lobby.aemorph_group("");
    let spanish = group
        .rows
        .iter()
        .find(|r| r.id == SPANISH)
        .expect("its row");
    assert!(spanish.chats.iter().any(|r| r.key == key));
    let others = group.rows.iter().filter(|r| r.id != SPANISH);
    assert!(others.flat_map(|r| &r.chats).all(|r| r.key != key));
    let home = lobby.thread_list(&ChatHome::Home);
    let mut everywhere = home.shown().chain(&home.archived);
    assert!(everywhere.all(|r| r.key != key && r.key != ratio));
}

#[test]
fn a_press_on_a_chat_of_an_aemorph_puts_it_on_the_chat_page_and_selects_only_its_row() {
    let mut lobby = served();
    lobby.open_thread(&home_chat(LECTURE));
    assert_eq!(lobby.chat_place(), ChatPlace::Home);
    let key = chat_of(CALCULUS, FINAL);
    let effects = lobby.open_thread(&key);
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, LobbyEffect::FetchChat { key: asked, .. } if *asked == key))
    );
    assert_eq!(lobby.chat_place(), ChatPlace::Chat(CALCULUS.into()));
    assert_eq!(lobby.home_page(), HomePage::Conversation(key.clone()));
    // Only the chat on the page is selected: its row, not the chat home's open one.
    let open: Vec<ChatKey> = lobby
        .aemorph_group("")
        .rows
        .iter()
        .flat_map(|r| r.chats.clone())
        .chain(lobby.thread_list(&ChatHome::Home).shown().cloned())
        .filter(|r| r.open)
        .map(|r| r.key)
        .collect();
    assert_eq!(open, [key]);
    // The page of an aemorph: one read of it, and no row of a chat is selected.
    let read = lobby.open_aemorph_page(SPANISH);
    assert!(matches!(
        read.as_slice(),
        [LobbyEffect::Aemorphs(AemorphEffect::Read { aemorph, .. })] if aemorph == SPANISH
    ));
    assert_eq!(lobby.home_page(), HomePage::Aemorph(SPANISH.into()));
    assert_eq!(lobby.chat_place().aemorph(), Some(SPANISH));
    let group = lobby.aemorph_group("");
    let selected: Vec<&str> = group
        .rows
        .iter()
        .filter(|r| r.selected)
        .map(|r| r.id.as_str())
        .collect();
    assert_eq!(selected, [SPANISH]);
    assert!(group.rows.iter().flat_map(|r| &r.chats).all(|r| !r.open));
    assert!(lobby.open_aemorph_page(SPANISH).is_empty(), "read once");
    // A chat of the chat home brings the page back to it.
    lobby.open_thread(&home_chat(LECTURE));
    assert_eq!(
        lobby.home_page(),
        HomePage::Conversation(home_chat(LECTURE))
    );
}

#[test]
fn new_chat_in_an_aemorph_is_a_draft_of_that_aemorph_on_the_chat_page() {
    let mut lobby = served();
    lobby.open_aemorph_page(CALCULUS);
    let made = lobby
        .new_chat(&ChatHome::Aemorph(CALCULUS.into()), true, NOW)
        .expect("a draft");
    let key = made.key().clone();
    assert_eq!(key.home, ChatHome::Aemorph(CALCULUS.into()));
    assert_eq!(lobby.home_page(), HomePage::Draft(key.clone()));
    assert!(lobby.is_draft(&key));
    // Its first send names the aemorph and the new thread: it makes the chat.
    let LobbyStep::Sent { effects, .. } = lobby.chat(&key, "Start with series.", NOW) else {
        panic!("the first question goes");
    };
    assert!(matches!(
        &effects[0],
        LobbyEffect::ChatStream { key: asked, text, .. } if *asked == key && text == "Start with series."
    ));
}

#[test]
fn a_search_finds_the_chats_of_the_aemorphs_by_title_with_their_aemorph() {
    let lobby = served();
    let group = lobby.aemorph_group("PLAN");
    assert!(group.rows.is_empty() && group.archived.is_empty());
    let found: Vec<(&str, &str)> = group
        .found
        .iter()
        .map(|f| (f.row.title.as_str(), f.name.as_str()))
        .collect();
    assert_eq!(found, [("Plan for the final exam", "Calculus II")]);
    assert_eq!(group.found[0].aemorph, CALCULUS);
    assert!(group.shows());
    // The found chats of an archived aemorph, and found archived chats, are under Archived.
    let group = lobby.aemorph_group("i");
    let archived: Vec<&str> = group
        .archived_chats
        .iter()
        .map(|f| f.row.title.as_str())
        .collect();
    assert_eq!(
        archived,
        [
            "Old quiz review",
            "Ideas for a garden app",
            "Pricing questions"
        ]
    );
    assert!(lobby.aemorph_group("nothing holds this").found.is_empty());
}

#[test]
fn a_chat_of_an_archived_aemorph_and_its_question_chats_have_a_closed_composer() {
    let mut lobby = served();
    let key = chat_of(OLD, "c8e1a2b3d4f50007");
    lobby.open_thread(&key);
    assert_eq!(
        lobby.composer_refusal(&key),
        Some(ChatRefusal::AemorphArchived)
    );
    assert_eq!(
        ChatRefusal::AemorphArchived.words(),
        crate::record::aemorph::ARCHIVED_CLOSED
    );
    assert!(matches!(
        lobby.chat(&key, "More ideas?", NOW),
        LobbyStep::NotSent(_)
    ));
    let question = ChatKey::about(&key, thread("a7e0c3b2d1f40001"));
    assert_eq!(
        lobby.composer_refusal(&question),
        Some(ChatRefusal::AemorphArchived)
    );
    // A chat of an aemorph that is not archived asks.
    assert_eq!(lobby.composer_refusal(&chat_of(CALCULUS, RATIO)), None);
    // The page's composer: closed with its own words, and an empty question does not go.
    assert_eq!(
        lobby.page_refusal(OLD, "More?").as_deref(),
        Some(crate::record::aemorph::PAGE_CLOSED)
    );
    assert_eq!(
        lobby.page_refusal(CALCULUS, "  ").as_deref(),
        Some("The question is empty.")
    );
    assert_eq!(lobby.page_refusal(CALCULUS, "Series?"), None);
    assert_eq!(lobby.page_closed(CALCULUS), None);
    assert!(lobby.page_closed(OLD).is_some());
    assert!(
        super::tests::lobby(false)
            .page_refusal(CALCULUS, "Series?")
            .is_some()
    );
}

#[test]
fn a_chat_of_an_aemorph_has_question_chats_and_a_draft_has_none() {
    let mut lobby = served();
    let key = chat_of(CALCULUS, RATIO);
    lobby.open_thread(&key);
    let home = lobby.about_home(&key).expect("question chats");
    assert_eq!(home, ChatHome::about(&key));
    let effects = lobby.open_tab(&home, NOW);
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, LobbyEffect::FetchThreads { home: asked, .. } if *asked == home))
    );
    let made = lobby
        .new_chat(&ChatHome::Aemorph(CALCULUS.into()), true, NOW)
        .expect("a draft");
    assert_eq!(lobby.about_home(made.key()), None);
}

#[test]
fn a_reply_in_a_chat_of_an_aemorph_that_does_not_show_is_unread() {
    let mut lobby = served();
    let key = chat_of(CALCULUS, RATIO);
    lobby.open_thread(&key);
    let LobbyStep::Sent { id, .. } = lobby.chat(&key, "One more?", NOW) else {
        panic!("the question goes");
    };
    // The page moves to a chat of the chat home before the reply lands.
    lobby.open_thread(&home_chat(LECTURE));
    lobby.apply(LobbyEvent::ChatStream(ChatStreamEvent::Ended {
        id,
        key: key.clone(),
        end: Ok(StreamEnd::Done(ChatAnswer {
            reply: "Yes.".into(),
            ..ChatAnswer::default()
        })),
    }));
    assert_eq!(lobby.thread_mark(&key), Some(MarkKind::Unread));
    lobby.open_thread(&key);
    assert_eq!(lobby.thread_mark(&key), None, "opening it clears the dot");
}
