//! The scenes of the aemorph page of leg C3, over a lobby that lists `aemorph_keeper` and
//! `aemorph_from`: the sheet of New aemorph from scratch and from a chat, the page with its two
//! texts, its pointers as links, its chats, its changes and the keeper's spend, the memory in its
//! field, a new aemorph while its keeper writes, one change opened, the line under a reply that the
//! keeper changed, and the empty group. From the fixtures `aemorph-keeper.json` (Calculus II with
//! six rows of its log), `aemorph-entry.json` (one entry whole), `aemorph-thesis.json` (a short
//! aemorph with its one change) and the fixtures of the aemorphs' scenes of leg C2. The library's
//! own presses run, with the lobby's answers applied in place: no lobby, no brain, no request. As
//! every scene, each sets the phase and its drivers never start.

use super::aemorphs::{
    CALCULUS, RATIO, THESIS, aemorph_index, aemorph_transcript, chat_of, chats_of, served,
    short_home,
};
use super::live;
use super::modes::{LECTURE, transcript, transcript_of};
use crate::route::Route;
use crate::state::{Dialog, State};
use console::chat_key::{ChatHome, ChatKey, ThreadId};
use console::lobby::{
    AEMORPH_FROM_CAPABILITY, AEMORPH_KEEPER_CAPABILITY, AemorphEffect, AemorphEvent, LobbyEffect,
    LobbyEvent, LobbyStep, StartFrom,
};
use console::models::aemorph::{Aemorph, AemorphEntry, AemorphIndex, AemorphText};
use console::models::chat::ThreadIndex;
use console::record::aemorph::Disclosure;
use rune::TextEdit;
use std::collections::HashMap;
use std::time::Instant;

const KEEPER_PAGE: &str = include_str!("../../console/fixtures/aemorph-keeper.json");
const ENTRY: &str = include_str!("../../console/fixtures/aemorph-entry.json");
const THESIS_FIXTURE: &str = include_str!("../../console/fixtures/aemorph-thesis.json");

/// The id of the aemorph that `aemorph-updating` makes.
pub const PHYSICS: &str = "ae0c3b2d1f400010";
/// What `aemorph-new` and `aemorph-updating` say the new aemorph is about.
pub const PHYSICS_ABOUT: &str =
    "Help me with mechanics: forces, energy and the problems of my weekly sheets.";

/// The capabilities of the aemorphs' scenes, and the keeper's two.
pub fn keeper_served() -> Vec<&'static str> {
    let mut capabilities = served();
    capabilities.extend([AEMORPH_KEEPER_CAPABILITY, AEMORPH_FROM_CAPABILITY]);
    capabilities
}

/// The page of Calculus II with its log: the keeper's fixture.
pub fn calculus_page() -> Aemorph {
    serde_json::from_str(KEEPER_PAGE).unwrap_or_default()
}

/// Entry 6 of Calculus II whole.
pub fn calculus_entry() -> AemorphEntry {
    let whole: serde_json::Value = serde_json::from_str(ENTRY).unwrap_or_default();
    serde_json::from_value(whole["entry"].clone()).unwrap_or_default()
}

/// The page of Thesis notes and its one change whole.
fn thesis() -> (Aemorph, AemorphEntry) {
    let whole: serde_json::Value = serde_json::from_str(THESIS_FIXTURE).unwrap_or_default();
    (
        serde_json::from_value(whole["page"].clone()).unwrap_or_default(),
        serde_json::from_value(whole["entry"].clone()).unwrap_or_default(),
    )
}

/// What the lobby of these scenes answers: the list of aemorphs, each page, each entry.
#[derive(Clone, Default)]
pub(super) struct Reads {
    pub(super) list: AemorphIndex,
    pub(super) pages: HashMap<String, Aemorph>,
    pub(super) entries: HashMap<(String, i64), AemorphEntry>,
}

impl Reads {
    /// The aemorphs of leg C2's scenes, Calculus II with its log and Thesis notes with its one.
    pub(super) fn new() -> Reads {
        let (page, entry) = thesis();
        let mut reads = Reads {
            list: aemorph_index(),
            ..Reads::default()
        };
        reads.pages.insert(CALCULUS.to_string(), calculus_page());
        reads.pages.insert(THESIS.to_string(), page);
        reads
            .entries
            .insert((CALCULUS.to_string(), 6), calculus_entry());
        reads.entries.insert((THESIS.to_string(), 3), entry);
        reads
    }
}

/// Each read that the state asked for lands, as the driver would answer it from `reads`; a read
/// that an answer asks lands too.
pub(super) fn answer(s: &mut State, reads: &Reads) {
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
                        result: Ok(reads.list.clone()),
                    })
                }
                LobbyEffect::Aemorphs(AemorphEffect::Read { aemorph, ticket }) => {
                    let page = reads.pages.get(&aemorph).cloned().unwrap_or_default();
                    LobbyEvent::Aemorphs(AemorphEvent::Read {
                        aemorph,
                        ticket,
                        result: Ok(page),
                    })
                }
                LobbyEffect::Aemorphs(AemorphEffect::Entry {
                    aemorph,
                    entry,
                    ticket,
                }) => {
                    let whole = reads.entries.get(&(aemorph.clone(), entry));
                    LobbyEvent::Aemorphs(AemorphEvent::EntryRead {
                        result: Ok(whole.cloned().unwrap_or_default()),
                        aemorph,
                        entry,
                        ticket,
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
                        ChatHome::Aemorph(_) => console::models::ChatLog {
                            first_line: Some(1),
                            ..aemorph_transcript(key.thread.as_str())
                        },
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

/// The Chat page over a lobby that serves the keeper, with `reads`: Chat mode read the chat
/// home's list, the list of aemorphs and the chats of each; the lecture's chat shows, and
/// Calculus II is open in the sidebar.
pub(super) fn over(s: &mut State, reads: &Reads) {
    live(s);
    let mut index = s.lobby.index().cloned().unwrap_or_default();
    index
        .capabilities
        .extend(keeper_served().iter().map(|c| c.to_string()));
    s.lobby.apply(LobbyEvent::Index {
        index,
        now: Instant::now(),
    });
    s.lobby_queued.clear();
    s.open(Route::Chat);
    let effects = s.lobby.follow_aemorphs();
    s.lobby_queued.extend(effects);
    answer(s, reads);
    let effects = s.lobby.open_thread(&ChatKey {
        home: ChatHome::Home,
        thread: ThreadId::parse(LECTURE).unwrap_or_else(ThreadId::main),
    });
    s.lobby_queued.extend(effects);
    answer(s, reads);
    s.aemorphs.open = Disclosure::from_ids(&[CALCULUS.to_string()]);
    s.chat.shown = s.chat_key();
    s.lobby_queued.clear();
}

/// The page of `id` opens as a press on its name opens it: its read lands, and the chats that
/// its pointers name.
pub(super) fn page_of(s: &mut State, id: &str, reads: &Reads) {
    let effects = s.lobby.open_aemorph_page(id);
    s.lobby_queued.extend(effects);
    answer(s, reads);
    let effects = s.lobby.follow_aemorphs();
    s.lobby_queued.extend(effects);
    answer(s, reads);
    s.chat.shown = s.chat_key();
    s.lobby_queued.clear();
}

/// The sheet of New aemorph from scratch, its two fields filled, over the lecture's chat.
pub fn aemorph_new(s: &mut State) {
    over(s, &Reads::new());
    s.lobby.open_start_sheet(StartFrom::Scratch);
    s.aemorphs.page.name = TextEdit::new("Physics");
    let mut about = TextEdit::new(PHYSICS_ABOUT);
    about.focused = true;
    s.aemorphs.page.about = about;
    s.dialog = Dialog::StartAemorph;
}

/// The sheet from the lecture's chat (its menu's "Make an aemorph from this chat…"): the chat's
/// title as the name, the line that says the chat moves, and Create and move.
pub fn aemorph_from_chat(s: &mut State) {
    over(s, &Reads::new());
    let thread = ThreadId::parse(LECTURE).unwrap_or_else(ThreadId::main);
    let name = s
        .lobby
        .open_start_sheet(StartFrom::Chat(thread))
        .unwrap_or_default();
    s.aemorphs.page.name = TextEdit::new(&name);
    let mut about = TextEdit::new("Notes and questions on the lectures of this term.");
    about.focused = true;
    s.aemorphs.page.about = about;
    s.dialog = Dialog::StartAemorph;
}

/// The page of Calculus II whole: its instructions, its memory with three pointers as links, its
/// chats, four changes and the keeper's spend.
pub fn aemorph_page_full(s: &mut State) {
    let reads = Reads::new();
    over(s, &reads);
    page_of(s, CALCULUS, &reads);
}

/// The memory of Calculus II in its field, near its bound of 12,000 characters.
pub fn aemorph_editing(s: &mut State) {
    let reads = Reads::new();
    over(s, &reads);
    page_of(s, CALCULUS, &reads);
    if s.lobby.start_edit(CALCULUS, AemorphText::Memory).is_some() {
        let mut field = TextEdit::new(near_bound());
        field.focused = true;
        *s.aemorphs.page.field_mut(CALCULUS, AemorphText::Memory) = field;
    }
}

/// A memory of 11,800 to 12,000 characters: the fixture's, then a line for each week.
pub fn near_bound() -> String {
    let mut memory = calculus_page().memory;
    let mut week = 1;
    while memory.chars().count() < 11_800 {
        memory.push_str(&format!(
            "- Week {week}: one worked series, the test that settles it, and the mistake to avoid.\n"
        ));
        week += 1;
    }
    memory
}

/// A new aemorph while its keeper writes: the page of Physics after its create, its state
/// updating and its log the start entry alone; the mark beside its name and at its row's end.
pub fn aemorph_updating(s: &mut State) {
    let mut reads = Reads::new();
    over(s, &reads);
    let made: Aemorph = serde_json::from_value(serde_json::json!({
        "id": PHYSICS, "name": "Physics", "pinned": false, "archived": false,
        "created": "2026-10-18T09:04:40+00:00", "last": "2026-10-18T09:04:40+00:00",
        "chats": 0, "state": "updating", "about": PHYSICS_ABOUT, "instructions": PHYSICS_ABOUT,
        "memory": "", "bounds": {"instructions": 6000, "memory": 12000}, "keeper_usd": 0.0,
        "log": [{"n": 1, "when": "2026-10-18T09:04:40+00:00", "who": "operator", "kind": "start",
                 "changed": ["instructions"]}],
    }))
    .unwrap_or_default();
    reads.list.aemorphs.insert(0, made.summary());
    reads.pages.insert(PHYSICS.to_string(), made.clone());
    s.lobby.open_start_sheet(StartFrom::Scratch);
    if let LobbyStep::Sent { id, .. } = s.lobby.submit_start_sheet("Physics", PHYSICS_ABOUT) {
        let effects = s.lobby.apply(LobbyEvent::Aemorphs(AemorphEvent::Created {
            id,
            result: Ok(made),
        }));
        s.lobby_queued.extend(effects);
        answer(s, &reads);
    }
    if let Some(started) = s.lobby.take_started() {
        s.aemorphs.open = Disclosure::from_ids(&[CALCULUS.to_string(), started.aemorph]);
    }
    s.chat.shown = s.chat_key();
    s.lobby_queued.clear();
}

/// One change opened: the page of Thesis notes, its newest row open on the memory's two sides
/// with their marks, and the press that restores the memory of before.
pub fn aemorph_change(s: &mut State) {
    let reads = Reads::new();
    over(s, &reads);
    page_of(s, THESIS, &reads);
    let effects = s.lobby.open_change(THESIS, 3);
    s.lobby_queued.extend(effects);
    answer(s, &reads);
    s.lobby_queued.clear();
}

/// A chat of Calculus II on the Chat page: under its second reply, the line that the keeper
/// changed the memory, with Show change; the first reply changed nothing and has none.
pub fn aemorph_chat_updated(s: &mut State) {
    let reads = Reads::new();
    over(s, &reads);
    let effects = s.lobby.open_thread(&chat_of(CALCULUS, RATIO));
    s.lobby_queued.extend(effects);
    answer(s, &reads);
    let effects = s.lobby.follow_aemorphs();
    s.lobby_queued.extend(effects);
    answer(s, &reads);
    s.chat.shown = s.chat_key();
    s.lobby_queued.clear();
}

/// The lobby lists no aemorph: the group shows with its one row, "New aemorph…".
pub fn aemorph_empty_group(s: &mut State) {
    let reads = Reads {
        list: AemorphIndex::default(),
        ..Reads::new()
    };
    over(s, &reads);
    s.aemorphs.open = Disclosure::default();
}

#[cfg(test)]
#[path = "scenes_aemorph_page_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "scenes_aemorph_spacing_tests.rs"]
mod spacing_tests;
