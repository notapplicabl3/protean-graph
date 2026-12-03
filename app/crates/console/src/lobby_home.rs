//! The Chat page of the chat home (Chat mode, capability `chat_home`): what the page shows, from
//! the lobby's state. The app draws the value; nothing here performs IO.
//!
//! - No lobby has answered yet: the page says so, and no composer shows.
//! - The lobby does not list `chat`, `chat_threads` and `chat_home`: the page says that this
//!   lobby does not serve chats, and no composer shows. The Chat segment still works.
//! - The first list of the home has not landed: the page says that it loads.
//! - The open chat is a draft: no row exists, and nothing was sent (New chat, or a first run).
//! - Else the open chat's conversation.
//!
//! With the capability `aemorphs`, the page can also show a chat of an aemorph, a draft in an
//! aemorph, or the page of an aemorph (`ChatPlace`, `lobby_aemorph.rs`).

use super::Lobby;
use super::aemorph::ChatPlace;
use super::chat::CHAT_CAPABILITY;
use super::threads::CHAT_HOME_CAPABILITY;
use crate::chat_key::{ChatHome, ChatKey};

/// What the Chat page shows.
#[derive(Clone, Debug, PartialEq)]
pub enum HomePage {
    /// No lobby has answered yet: no index.
    NoLobby,
    /// The latest index does not list `chat`, `chat_threads` and `chat_home`.
    Unserved,
    /// The first list of the chat home has not landed yet.
    Loading,
    /// The open chat is a draft: no row, no call yet. Its composer takes the first question.
    Draft(ChatKey),
    /// The open chat, with its turns.
    Conversation(ChatKey),
    /// The page of the aemorph with this id.
    Aemorph(String),
}

impl HomePage {
    /// The conversation that the page shows: a draft's or a chat's.
    pub fn key(&self) -> Option<&ChatKey> {
        match self {
            HomePage::Draft(key) | HomePage::Conversation(key) => Some(key),
            _ => None,
        }
    }
}

impl Lobby {
    /// Whether the latest index serves the chat home: `chat`, `chat_threads` and `chat_home`.
    /// A lobby that went away is judged by its last index.
    pub fn serves_chat_home(&self) -> bool {
        self.supports(CHAT_CAPABILITY)
            && self.serves_threads()
            && self.supports(CHAT_HOME_CAPABILITY)
    }

    /// What the Chat page shows now.
    pub fn home_page(&self) -> HomePage {
        if self.index.is_none() {
            return HomePage::NoLobby;
        }
        if !self.serves_chat_home() {
            return HomePage::Unserved;
        }
        let home = match self.chat_place() {
            ChatPlace::Home => ChatHome::Home,
            ChatPlace::Chat(id) => ChatHome::Aemorph(id),
            ChatPlace::Page(id) => return HomePage::Aemorph(id),
        };
        if self.threads_loading(&home) {
            return HomePage::Loading;
        }
        let key = self.open_key(&home);
        if self.is_draft(&key) {
            HomePage::Draft(key)
        } else {
            HomePage::Conversation(key)
        }
    }
}

#[cfg(test)]
#[path = "lobby_home_tests.rs"]
mod tests;
