//! Question chats (rules Q1 to Q9), with the capability `chat_about`: threads
//! that ask about one chat of the chat home, read it, and never change it. They are the threads
//! of the home `ChatHome::About(chat)`, so the list, the open thread, a draft, the marks, Rename,
//! Pin and Archive are the rules of `lobby_threads.rs`, and a question is the chat seat's call of
//! `lobby_chat.rs`, one in flight for each conversation. What is their own is here:
//!
//! - The gate: the lobby lists `chat`, `chat_threads`, `chat_home` and `chat_about`, and the chat
//!   is a chat of the chat home or of an aemorph that is not a draft: a draft has nothing to ask
//!   about.
//! - What shows: the app says which question chats are on screen (`show_about`). A reply that
//!   lands in a question chat that is not on screen is unread, and its chat holds the dot
//!   (`about_unread`) until that question chat shows.
//! - An archived chat: its question chats are read, and their composer is closed.
//! - No file: a question chat takes no file, and its composer has no attach press.
//!
//! Nothing here performs IO.

use super::Lobby;
use crate::chat_key::{ChatHome, ChatKey};

/// The capability of `about` on the chat routes: the lobby serves question chats.
pub const CHAT_ABOUT_CAPABILITY: &str = "chat_about";

impl Lobby {
    /// Whether the latest index serves question chats: `chat`, `chat_threads`, `chat_home` and
    /// `chat_about`. A lobby that went away is judged by its last index.
    pub fn serves_about(&self) -> bool {
        self.serves_chat_home() && self.supports(CHAT_ABOUT_CAPABILITY)
    }

    /// The home of the question chats about `chat` when the chat can have them: the lobby serves
    /// them, and `chat` is a chat of the chat home or of an aemorph that is not a draft. `None`
    /// else: the Chat page then shows no press, no menu item and no panel for them.
    pub fn about_home(&self, chat: &ChatKey) -> Option<ChatHome> {
        let home = ChatHome::about(chat);
        let has = self.serves_about()
            && matches!(chat.home, ChatHome::Home | ChatHome::Aemorph(_))
            && !self.is_draft(chat)
            && self.serves_home(&home);
        has.then_some(home)
    }

    /// The app says which question chats show now: the home of the side panel on screen, or
    /// none. When a home comes into view, the dot of its open question chat clears.
    pub fn show_about(&mut self, home: Option<ChatHome>) {
        if self.threads.about_shown == home {
            return;
        }
        if let Some(home) = &home {
            self.seen_open(home);
        }
        self.threads.about_shown = home;
    }

    /// Whether the conversation `key` is in view: the open thread of its home, for a question
    /// chat of the home that shows now, and for a chat of Chat mode of the home that the Chat
    /// page shows.
    pub(super) fn in_view(&self, key: &ChatKey) -> bool {
        let shown = match &key.home {
            ChatHome::About(_) => self.threads.about_shown.as_ref() == Some(&key.home),
            home => self.home_shown(home),
        };
        shown && self.open_key(&key.home) == *key
    }

    /// A question chat about `chat` has a reply that the operator has not seen: the dot on the
    /// press of the Chat page's title bar while the panel is closed.
    pub fn about_unread(&self, chat: &ChatKey) -> bool {
        self.about_home(chat)
            .is_some_and(|home| self.has_unread(&home))
    }

    /// The chat that the question chat `key` asks about is archived: the question chat is read,
    /// and its composer closes, as the lobby refuses a send (`409 "chat <id> is archived"`).
    pub fn about_archived(&self, key: &ChatKey) -> bool {
        key.home
            .about_chat()
            .is_some_and(|chat| self.is_archived(chat))
    }
}

#[cfg(test)]
#[path = "lobby_about_tests.rs"]
mod tests;
