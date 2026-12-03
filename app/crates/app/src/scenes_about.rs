//! The scenes of the question chats on the Chat page, from the fixture `chat-about-threads.json`
//! (three question chats about the lecture's chat, one archived, written to the contract's keys),
//! the chat home of the modes' scenes, and the library's own presses with the lobby's answers
//! applied in place: no lobby, no brain, no request. As every scene, each sets the phase and its
//! drivers never start.

use super::SCENE_NOW;
use super::modes::{FOURIER, HOME, LECTURE, exchange, home_key, home_over, open_over};
use super::modes::{transcript, transcript_of};
use crate::state::State;
use console::chat_key::{ChatHome, ChatKey, ThreadId};
use console::lobby::{
    CHAT_ABOUT_CAPABILITY, ChatStreamEvent, LobbyEffect, LobbyEvent, LobbyStep, StreamEnd,
};
use console::models::chat::ThreadIndex;
use console::models::{ChatAnswer, ChatLog};

const QUESTIONS: &str = include_str!("../../console/fixtures/chat-about-threads.json");

/// The question chat with two exchanges: the latest one that is not archived.
pub const HARDEST: &str = "a7e0c3b2d1f40001";

/// The capabilities of the chat home, and `chat_about`.
pub fn served() -> Vec<&'static str> {
    let mut capabilities = HOME.to_vec();
    capabilities.push(CHAT_ABOUT_CAPABILITY);
    capabilities
}

/// The fixture's question chats about the lecture's chat.
pub fn about_index() -> ThreadIndex {
    serde_json::from_str(QUESTIONS).unwrap_or_default()
}

/// The question chat `id` about the chat `chat`.
pub fn question(chat: &str, id: &str) -> ChatKey {
    ChatKey::about(
        &home_key(chat),
        ThreadId::parse(id).unwrap_or_else(ThreadId::main),
    )
}

/// The transcript of a question chat in these scenes: the hardest point's two exchanges; any
/// other reads as empty.
fn about_transcript(id: &str) -> ChatLog {
    if id != HARDEST {
        return transcript(Vec::new(), 0.0);
    }
    let mut turns = exchange(
        "Which of the three points is the hardest?",
        "The third point, power series and their radius. It uses the ratio test of the second \
         point, so practise that test first.",
        "08:50:00",
        "08:50:20",
    );
    turns.extend(exchange(
        "How should I practise it?",
        "Start with the last example of the notes. Then find the radius of two series of your \
         own, each with the ratio test.",
        "08:51:20",
        "08:51:40",
    ));
    transcript(turns, 0.03)
}

/// Each read that the state asked for lands: the chat home's list, the question chats of the
/// panel's chat with `questions`, and each transcript.
fn answer(s: &mut State, questions: &ThreadIndex) {
    for _ in 0..8 {
        let effects = std::mem::take(&mut s.lobby_queued);
        if effects.is_empty() {
            return;
        }
        for effect in effects {
            let event = match effect {
                LobbyEffect::FetchThreads { home, ticket } => LobbyEvent::ThreadsRead {
                    result: Ok(match home {
                        ChatHome::About(_) => questions.clone(),
                        _ => super::modes::home_index(),
                    }),
                    home,
                    ticket,
                },
                LobbyEffect::FetchChat { key, ticket } => LobbyEvent::ChatRead {
                    result: Ok(match key.home {
                        ChatHome::About(_) => about_transcript(key.thread.as_str()),
                        _ => transcript_of(key.thread.as_str()),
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

/// The Chat page on the chat `id`, its side panel open with `questions` listed, as the press
/// opens it.
fn panel_over(s: &mut State, id: &str, questions: &ThreadIndex) {
    home_over(s, &served());
    open_over(s, id);
    let chat = home_key(id);
    s.chat.about.toggle(&chat);
    let home = ChatHome::about(&chat);
    let effects = s.lobby.open_tab(&home, SCENE_NOW.0);
    s.lobby_queued.extend(effects);
    answer(s, questions);
    s.lobby.show_about(s.about_shown());
    s.chat.shown_about = Some(s.lobby.open_key(&home));
    s.lobby_queued.clear();
}

/// The panel with one question chat of two exchanges, beside the lecture's chat.
pub fn chat_about_open(s: &mut State) {
    panel_over(s, LECTURE, &about_index());
}

/// The panel on a chat with no question chat yet: its empty state and the composer, with the cap
/// of a question chat that the lobby's list gives.
pub fn chat_about_empty(s: &mut State) {
    let none = ThreadIndex {
        threads: Vec::new(),
        ..about_index()
    };
    panel_over(s, FOURIER, &none);
}

/// The panel's list as a popover: two question chats, and the Archived row open on the third.
pub fn chat_about_list(s: &mut State) {
    panel_over(s, LECTURE, &about_index());
    s.chat.threads.about_list_open = true;
    s.chat.threads.about_archived_open = true;
}

/// A question went from the panel, the panel closed, and the reply landed: the press in the title
/// bar has the dot.
pub fn chat_about_dot(s: &mut State) {
    panel_over(s, LECTURE, &about_index());
    let key = question(LECTURE, HARDEST);
    let asked = s
        .lobby
        .chat(&key, "Which example should I do first?", SCENE_NOW.0 - 30.0);
    s.chat.about.toggle(&home_key(LECTURE));
    s.lobby.show_about(s.about_shown());
    if let LobbyStep::Sent { id, .. } = asked {
        let answer = ChatAnswer {
            reply: "The last example of the notes: it uses each step once.".to_string(),
            cost_usd: Some(0.01),
            chat_usd: 0.04,
            chat_max_usd: Some(3.0),
            ..ChatAnswer::default()
        };
        s.lobby
            .apply(LobbyEvent::ChatStream(ChatStreamEvent::Ended {
                id,
                key,
                end: Ok(StreamEnd::Done(answer)),
            }));
    }
    s.lobby_queued.clear();
}

#[cfg(test)]
#[path = "scenes_about_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "scenes_feet_and_seam_tests.rs"]
mod feet_and_seam_tests;
