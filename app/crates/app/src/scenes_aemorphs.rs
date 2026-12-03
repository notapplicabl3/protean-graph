//! The scenes of the aemorphs in Chat mode, from the fixtures `aemorphs.json` (four aemorphs: one
//! with four chats, one pinned, one archived), `aemorph-chats.json` (the chats of each, written to
//! the contract's keys) and the chat home of the modes' scenes, cut to six chats so that the
//! sidebar shows the whole group; and the library's own presses with the lobby's answers applied
//! in place: no lobby, no brain, no request. As every scene, each sets the phase and its drivers
//! never start.

use super::SCENE_NOW;
use super::about::served as about_served;
use super::live;
use super::modes::{LECTURE, exchange, home_index, transcript, transcript_of};
use crate::route::Route;
use crate::state::State;
use console::chat_key::{ChatHome, ChatKey, ThreadId};
use console::lobby::{
    AEMORPHS_CAPABILITY, AemorphEffect, AemorphEvent, LobbyEffect, LobbyEvent, LobbyStep, MetaPress,
};
use console::models::aemorph::{Aemorph, AemorphIndex, AemorphMeta};
use console::models::chat::ThreadIndex;
use console::models::{ChatLog, ChatTurn};
use console::record::aemorph::Disclosure;
use std::collections::HashMap;
use std::time::Instant;

const AEMORPHS: &str = include_str!("../../console/fixtures/aemorphs.json");
const CHATS: &str = include_str!("../../console/fixtures/aemorph-chats.json");
const ONE: &str = include_str!("../../console/fixtures/aemorph.json");

/// The aemorph with three chats that show and one archived chat.
pub const CALCULUS: &str = "ae0c3b2d1f400001";
/// The aemorph that stays closed.
pub const SPANISH: &str = "ae0c3b2d1f400002";
/// The pinned aemorph.
pub const THESIS: &str = "ae0c3b2d1f400003";
/// The archived aemorph.
pub const OLD: &str = "ae0c3b2d1f400004";
/// The chat of Calculus II with two exchanges.
pub const RATIO: &str = "c8e1a2b3d4f50001";
/// The chat of Calculus II that a search for "plan" finds.
pub const FINAL: &str = "c8e1a2b3d4f50003";
/// A chat of the archived aemorph.
pub const GARDEN: &str = "c8e1a2b3d4f50007";
/// The search of `aemorph-search`.
pub const QUERY: &str = "plan";

/// The chats of the chat home that these scenes keep: one pinned, three loose, two archived.
const KEPT: &[&str] = &[
    "c4a1d0e9b8f70007",
    "c4a1d0e9b8f70001",
    "c4a1d0e9b8f70002",
    LECTURE,
    "c4a1d0e9b8f70008",
    "c4a1d0e9b8f7000b",
];

/// The capabilities of the question chats' scenes, and `aemorphs`.
pub fn served() -> Vec<&'static str> {
    let mut capabilities = about_served();
    capabilities.push(AEMORPHS_CAPABILITY);
    capabilities
}

/// The fixture's list of aemorphs.
pub fn aemorph_index() -> AemorphIndex {
    serde_json::from_str(AEMORPHS).unwrap_or_default()
}

/// The fixture's chats of `aemorph`.
pub fn chats_of(aemorph: &str) -> ThreadIndex {
    let all: HashMap<String, ThreadIndex> = serde_json::from_str(CHATS).unwrap_or_default();
    all.get(aemorph).cloned().unwrap_or_default()
}

/// The chat home of these scenes: six chats of the modes' fixture.
pub fn short_home() -> ThreadIndex {
    let mut index = home_index();
    index.threads.retain(|t| KEPT.contains(&t.id.as_str()));
    index
}

/// The chat `id` of `aemorph`.
pub fn chat_of(aemorph: &str, id: &str) -> ChatKey {
    ChatKey::aemorph(aemorph, ThreadId::parse(id).unwrap_or_else(ThreadId::main))
}

/// The transcript of a chat of an aemorph in these scenes: the ratio test's two exchanges; any
/// other chat's one exchange, at the times of its listed first and last turn.
pub(super) fn aemorph_transcript(id: &str) -> ChatLog {
    if id != RATIO {
        let all: HashMap<String, ThreadIndex> = serde_json::from_str(CHATS).unwrap_or_default();
        let listed = all.values().flat_map(|i| &i.threads).find(|t| t.id == id);
        let Some(listed) = listed else {
            return transcript(Vec::new(), 0.0);
        };
        let turns = vec![
            ChatTurn {
                when: listed.created.clone(),
                ..ChatTurn::operator("What did we settle last time?")
            },
            ChatTurn {
                when: listed.last.clone(),
                who: "seat".to_string(),
                text: Some(
                    "We settled the plan: one topic each evening, and a short test on Friday."
                        .to_string(),
                ),
                cost_usd: Some(0.02),
                ..ChatTurn::default()
            },
        ];
        return transcript(turns, 0.02);
    }
    let mut turns = exchange(
        "Does the ratio test settle the series of n!/n^n?",
        "Yes. The ratio of two terms tends to 1/e, which is less than 1, so the series \
         converges.",
        "08:40:00",
        "08:40:20",
    );
    turns.extend(exchange(
        "And the series of 2^n/n^2?",
        "No. The ratio tends to 2, which is more than 1, so the terms grow and the series \
         diverges. This is the same test as in your homework 6.",
        "08:54:40",
        "08:55:00",
    ));
    transcript(turns, 0.05)
}

/// Each read that the state asked for lands, as the driver would answer it, with `list` as the
/// list of aemorphs: a read that an answer asks lands too.
fn answer(s: &mut State, list: &AemorphIndex) {
    for _ in 0..8 {
        let effects = std::mem::take(&mut s.lobby_queued);
        if effects.is_empty() {
            return;
        }
        for effect in effects {
            let event = match effect {
                LobbyEffect::Aemorphs(AemorphEffect::List { ticket }) => {
                    LobbyEvent::Aemorphs(AemorphEvent::Listed {
                        ticket,
                        result: Ok(list.clone()),
                    })
                }
                LobbyEffect::Aemorphs(AemorphEffect::Read { aemorph, ticket }) => {
                    let one: Aemorph = serde_json::from_str(ONE).unwrap_or_default();
                    LobbyEvent::Aemorphs(AemorphEvent::Read {
                        aemorph,
                        ticket,
                        result: Ok(one),
                    })
                }
                LobbyEffect::FetchThreads { home, ticket } => LobbyEvent::ThreadsRead {
                    result: Ok(match &home {
                        ChatHome::Aemorph(id) => chats_of(id),
                        ChatHome::Home => short_home(),
                        _ => ThreadIndex::default(),
                    }),
                    home,
                    ticket,
                },
                LobbyEffect::FetchChat { key, ticket } => LobbyEvent::ChatRead {
                    result: Ok(match key.home {
                        ChatHome::Aemorph(_) => aemorph_transcript(key.thread.as_str()),
                        ChatHome::Home => transcript_of(key.thread.as_str()),
                        _ => transcript(Vec::new(), 0.0),
                    }),
                    key,
                    ticket,
                },
                _ => continue,
            };
            let more = s.lobby.apply(event);
            s.lobby_queued.extend(more);
        }
    }
}

/// The Chat page over a lobby that serves aemorphs, with `list` as their list: Chat mode read
/// the chat home's list, the list of aemorphs and the chats of each; the lecture's chat shows,
/// and Calculus II is open in the sidebar.
fn over(s: &mut State, list: &AemorphIndex) {
    live(s);
    let mut index = s.lobby.index().cloned().unwrap_or_default();
    index
        .capabilities
        .extend(served().iter().map(|c| c.to_string()));
    s.lobby.apply(LobbyEvent::Index {
        index,
        now: Instant::now(),
    });
    s.lobby_queued.clear();
    s.open(Route::Chat);
    let effects = s.lobby.follow_aemorphs();
    s.lobby_queued.extend(effects);
    answer(s, list);
    let effects = s.lobby.open_thread(&ChatKey {
        home: ChatHome::Home,
        thread: ThreadId::parse(LECTURE).unwrap_or_else(ThreadId::main),
    });
    s.lobby_queued.extend(effects);
    answer(s, list);
    s.aemorphs.open = Disclosure::from_ids(&[CALCULUS.to_string()]);
    s.chat.shown = s.chat_key();
    s.lobby_queued.clear();
}

/// The chat `key` opens as a press on its row opens it, with its transcript.
fn open_chat(s: &mut State, key: &ChatKey) {
    let effects = s.lobby.open_thread(key);
    s.lobby_queued.extend(effects);
    answer(s, &aemorph_index());
    s.chat.shown = s.chat_key();
    s.lobby_queued.clear();
}

/// Chat mode with three aemorphs in the sidebar: Calculus II open on its three chats, Spanish B1
/// closed, Thesis notes pinned at the top of the group; the loose chats under them, the
/// lecture's chat on the page.
pub fn aemorph_sidebar(s: &mut State) {
    over(s, &aemorph_index());
}

/// A chat of Calculus II on the Chat page: its row selected under its open aemorph, the title
/// bar with the aemorph's name.
pub fn aemorph_chat(s: &mut State) {
    over(s, &aemorph_index());
    open_chat(s, &chat_of(CALCULUS, RATIO));
}

/// A new chat in Calculus II before its first send: the aemorph's name over its composer.
pub fn aemorph_draft(s: &mut State) {
    over(s, &aemorph_index());
    let home = ChatHome::Aemorph(CALCULUS.to_string());
    if let Some(made) = s.lobby.new_chat(&home, true, SCENE_NOW.0) {
        s.chat.draft_mut(made.key()).focused = true;
    }
    s.chat.shown = s.chat_key();
    s.lobby_queued.clear();
}

/// The page of Calculus II: its name and menu in the title bar, the composer of a new chat, and
/// the section Chats.
pub fn aemorph_page(s: &mut State) {
    over(s, &aemorph_index());
    let effects = s.lobby.open_aemorph_page(CALCULUS);
    s.lobby_queued.extend(effects);
    answer(s, &aemorph_index());
    s.chat.shown = s.chat_key();
    s.lobby_queued.clear();
}

/// The lobby answered an Archive of Old project ideas: the notice "Aemorph archived" with Undo,
/// the Archived row open on the aemorph with its chats, the archived chat of Calculus II and the
/// archived chats of the chat home; a chat of the archived aemorph on the page, its composer
/// closed with the reason.
pub fn aemorph_archived(s: &mut State) {
    let mut list = aemorph_index();
    for aemorph in &mut list.aemorphs {
        aemorph.archived = false;
    }
    over(s, &list);
    if let LobbyStep::Sent { id, .. } = s.lobby.aemorph_press(OLD, MetaPress::Archive) {
        s.lobby.apply(LobbyEvent::Aemorphs(AemorphEvent::MetaSet {
            id,
            aemorph: OLD.to_string(),
            result: Ok(AemorphMeta {
                name: "Old project ideas".to_string(),
                pinned: false,
                archived: true,
            }),
        }));
    }
    s.lobby_queued.clear();
    open_chat(s, &chat_of(OLD, GARDEN));
    s.aemorphs.open = Disclosure::from_ids(&[OLD.to_string()]);
    s.chat.threads.home_archived_open = true;
}

/// A search for "plan": the pinned chat of the chat home, the chat of Calculus II that the
/// search finds with its aemorph's name, and the archived chat under the Archived row.
pub fn aemorph_search(s: &mut State) {
    over(s, &aemorph_index());
    let mut field = rune::TextEdit::new(QUERY);
    field.focused = true;
    s.modes.search = field;
}

#[cfg(test)]
#[path = "scenes_aemorphs_tests.rs"]
mod tests;
