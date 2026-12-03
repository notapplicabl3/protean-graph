//! The side panel of question chats on the Chat page (rules Q1,
//! Q2 and Q8): which chat can have it, whether it shows, its three ways to open and close (the
//! title-bar press, View ▸ Show Question Chats, ⌥⌘0), and the divider's drag. The panel's open
//! state for each chat and its width are the library's (`console::record::about`); the gate, the
//! list and the dot are the lobby's (`console::lobby::about`). A question goes through
//! `State::send_chat` as each chat's question does: only the operator's press sends one.

use crate::route::Route;
use crate::state::State;
use console::chat_key::{ChatHome, ChatKey};
use rune::{Drag, Phase, Tx};

impl State {
    /// The chat of the Chat page when it can have question chats: the lobby lists `chat_about`
    /// (with `chat`, `chat_threads` and `chat_home`), and the chat is not a draft. `None` off the
    /// Chat page: then no press, no menu item and no key acts.
    pub fn about_chat(&self) -> Option<ChatKey> {
        if self.route != Route::Chat {
            return None;
        }
        let page = self.lobby.home_page();
        let chat = page.key()?;
        self.lobby.about_home(chat).map(|_| chat.clone())
    }

    /// The question chats that show now: the home of the side panel of the Chat page's chat,
    /// while that panel is open.
    pub fn about_shown(&self) -> Option<ChatHome> {
        let chat = self.about_chat()?;
        self.chat
            .about
            .is_open(&chat)
            .then(|| ChatHome::about(&chat))
    }

    /// The press in the title bar, View ▸ Show Question Chats or ⌥⌘0: the panel of the page's
    /// chat opens or closes, and the other chats' panels stay as they are. An opening reads the
    /// list of the chat's question chats and the open one's transcript. False, and nothing
    /// changes, where the page's chat can have no question chats.
    pub fn toggle_about(&mut self, tx: &mut Tx) -> bool {
        let Some(chat) = self.about_chat() else {
            return false;
        };
        self.close_thread_list();
        self.close_thread_menu();
        self.chat.about.toggle(&chat);
        if self.chat.about.is_open(&chat) {
            let (now, _) = self.now();
            let effects = self.lobby.open_tab(&ChatHome::about(&chat), now);
            self.run_lobby(effects);
        }
        let shown = self.about_shown();
        self.lobby.show_about(shown);
        self.follow_place(tx);
        true
    }

    /// The divider between the reading column and the panel: a drag to the left makes the panel
    /// wider. A cancelled drag puts the width back.
    pub fn drag_about(&mut self, d: &mut Drag, tx: &mut Tx) {
        let panels = &mut self.chat.about;
        match d.phase {
            Phase::Down => d.data = panels.width() as f32,
            Phase::Move => {
                tx.instant();
                panels.drag(f64::from(d.data), f64::from(d.dx));
            }
            Phase::Up if d.cancelled() => panels.set_width(f64::from(d.data)),
            Phase::Up => {}
        }
    }
}
