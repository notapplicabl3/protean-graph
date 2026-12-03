//! The Chat tab's thread presses (`console::lobby::threads`): the list as a popover under the
//! header's title, its Archived row, a row's menu and the header's menu (Rename, Pin or Unpin,
//! Archive or Unarchive), Rename in place (the title as a field with its text selected), New
//! chat, and Undo on the notice "Chat archived". Every press goes through the lobby
//! (`Lobby::open_thread`, `Lobby::new_chat`, `Lobby::thread_press`); a view calls no wire.

use crate::route::Route;
use crate::state::State;
use console::chat_key::{ChatHome, ChatKey};
use console::lobby::{LobbyStep, MetaItem, MetaPress, NewChat};
use console::modes::AppMode;
use rune::{PointerPress, TextEdit, Tx};

/// Where an open thread menu sits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MenuPlace {
    /// Under the header's menu press: the open thread's.
    Header,
    /// Under a row's More press in the list, or at the point of a secondary press on the row.
    Row(Option<PointerPress>),
}

/// An open thread menu: its thread and its place.
#[derive(Clone, Debug, PartialEq)]
pub struct ThreadMenu {
    pub key: ChatKey,
    pub place: MenuPlace,
}

/// The list, its menus and Rename in place.
#[derive(Default)]
pub struct ThreadsUi {
    /// The popover of the threads under the header's title.
    pub list_open: bool,
    /// The archived threads show under the list's Archived row.
    pub archived_open: bool,
    /// The popover of the question chats under the side panel's header, and its archived rows.
    pub about_list_open: bool,
    pub about_archived_open: bool,
    /// The archived chats show under the Archived row of the Chat sidebar.
    pub home_archived_open: bool,
    pub menu: Option<ThreadMenu>,
    /// The thread whose title is a field now, in the header or in its row.
    pub renaming: Option<ChatKey>,
    pub rename: TextEdit,
}

impl ThreadsUi {
    /// Whether the archived threads of `home` show under its Archived row: the Chat sidebar's
    /// for the chat home, the popover's for a session or for question chats.
    pub fn archived_shown(&self, home: &ChatHome) -> bool {
        match home {
            ChatHome::Home | ChatHome::Aemorph(_) => self.home_archived_open,
            ChatHome::Session(_) => self.archived_open,
            ChatHome::About(_) => self.about_archived_open,
        }
    }

    /// Whether the popover of `home`'s threads is open: the side panel's for question chats,
    /// else the Chat tab's.
    pub fn list_shown(&self, home: &ChatHome) -> bool {
        match home {
            ChatHome::About(_) => self.about_list_open,
            _ => self.list_open,
        }
    }
}

impl State {
    /// A press on the header's title or its chevron: the list opens under it, or closes. It is
    /// read again as it opens, so its marks are fresh. A press on a title never renames.
    pub fn toggle_thread_list(&mut self) {
        if let Some(home) = self.chat_home() {
            self.toggle_list_of(&home);
        }
    }

    /// The header's title press of `home`: the Chat tab's, or the side panel's of question chats.
    pub fn toggle_list_of(&mut self, home: &ChatHome) {
        let open = !self.chat.threads.list_shown(home);
        self.close_thread_list();
        self.close_thread_menu();
        self.cancel_thread_rename();
        let ui = &mut self.chat.threads;
        match home {
            ChatHome::About(_) => ui.about_list_open = open,
            _ => ui.list_open = open,
        }
        if open {
            let (now, _) = self.now();
            let effects = self.lobby.open_tab(home, now);
            self.run_lobby(effects);
        }
    }

    /// The list's close: Escape, a press outside it, a row. True when it was open. The side
    /// panel's list closes too: one popover is open at a time.
    pub fn close_thread_list(&mut self) -> bool {
        let ui = &mut self.chat.threads;
        let open = ui.list_open || ui.about_list_open;
        ui.list_open = false;
        ui.archived_open = false;
        ui.about_list_open = false;
        ui.about_archived_open = false;
        if self.chat.threads.renaming.is_some() && open {
            self.cancel_thread_rename();
        }
        open
    }

    /// The Archived row of the list, or of the Chat sidebar: the archived threads show under it,
    /// or hide.
    pub fn toggle_thread_archived(&mut self) {
        let ui = &mut self.chat.threads;
        match self.modes.mode {
            AppMode::Chat => ui.home_archived_open = !ui.home_archived_open,
            AppMode::Build => ui.archived_open = !ui.archived_open,
        }
    }

    /// The Archived row of the side panel's list: the archived question chats show, or hide.
    pub fn toggle_about_archived(&mut self) {
        let ui = &mut self.chat.threads;
        ui.about_archived_open = !ui.about_archived_open;
    }

    /// A press on a row, or Return on it: its thread opens, the list closes, and the thread
    /// takes its place and its draft. A chat of the chat home or of an aemorph opens on the Chat
    /// page, and the aemorph of a chat opens to show its row.
    pub fn open_thread(&mut self, key: &ChatKey, tx: &mut Tx) {
        let paged = matches!(key.home, ChatHome::Home | ChatHome::Aemorph(_));
        if paged && self.route != Route::Chat {
            self.open(Route::Chat);
        }
        self.close_aemorph_menu();
        self.show_under_aemorph(key, tx);
        self.close_thread_list();
        let effects = self.lobby.open_thread(key);
        self.run_lobby(effects);
        self.follow_place(tx);
    }

    /// New chat (Decision 3): a draft opens, or the open empty draft keeps it; the focus goes to
    /// the composer. Nothing is sent.
    pub fn new_chat(&mut self, tx: &mut Tx) {
        if let Some(home) = self.chat_home() {
            self.new_chat_in(&home, tx);
        }
    }

    /// New chat in `home`: the Chat tab's or the Chat page's, or the side panel's question chats.
    pub fn new_chat_in(&mut self, home: &ChatHome, tx: &mut Tx) {
        let open = self.lobby.open_key(home);
        let empty = self.chat.draft(&open).text.trim().is_empty();
        let (now, _) = self.now();
        let Some(made) = self.lobby.new_chat(home, empty, now) else {
            return;
        };
        self.close_thread_list();
        self.close_thread_menu();
        if let NewChat::Opened(_) = made {
            self.follow_place(tx);
        }
        self.chat.draft_mut(made.key()).focused = true;
    }

    /// The menu press of the header, or the More press of a row: its menu opens, or closes.
    pub fn toggle_thread_menu(&mut self, key: &ChatKey, place: MenuPlace) {
        let open = self
            .chat
            .threads
            .menu
            .as_ref()
            .is_some_and(|m| m.key == *key && m.place == place);
        self.close_thread_menu();
        if !open && !self.lobby.thread_items(key).is_empty() {
            self.chat.threads.menu = Some(ThreadMenu {
                key: key.clone(),
                place,
            });
        }
    }

    /// The menu's close: Escape, a press outside, an item.
    pub fn close_thread_menu(&mut self) {
        self.chat.threads.menu = None;
    }

    /// An item of a thread's menu: Rename opens the field, the others go. A chat of the chat
    /// home or of an aemorph renames in its sidebar row, so a hidden sidebar shows for the field,
    /// and the aemorph of the chat opens to show its row.
    pub fn thread_item(&mut self, key: &ChatKey, item: MetaItem, tx: &mut Tx) {
        self.close_thread_menu();
        let paged = matches!(key.home, ChatHome::Home | ChatHome::Aemorph(_));
        if item == MetaItem::Rename && paged {
            if !self.sidebar.is_open() {
                self.sidebar.toggle();
            }
            self.show_under_aemorph(key, tx);
        }
        match item.press() {
            None => self.start_thread_rename(key),
            Some(press) => self.thread_press(key, press, tx),
        }
    }

    /// One press through the library; a refusal before the send is a toast.
    pub fn thread_press(&mut self, key: &ChatKey, press: MetaPress, tx: &mut Tx) {
        let words = press.words();
        match self.lobby.thread_press(key, press) {
            LobbyStep::Sent { effects, .. } => self.run_lobby(effects),
            LobbyStep::NotSent(why) => self.toast(format!("{words} not sent"), Some(why), tx),
        }
    }

    /// Rename: the thread's title becomes a field with the title selected and the caret at its
    /// end, in the list's row when the list is open, else in the header.
    pub fn start_thread_rename(&mut self, key: &ChatKey) {
        if !self.lobby.thread_items(key).contains(&MetaItem::Rename) {
            return;
        }
        let mut field = TextEdit::new(self.lobby.thread_title(key));
        field.anchor = 0;
        field.focused = true;
        self.chat.threads.rename = field;
        self.chat.threads.renaming = Some(key.clone());
    }

    /// Return in the field: the new title goes, and the field closes. A title that shows
    /// already sends nothing; a refusal keeps the field open and says why.
    pub fn commit_thread_rename(&mut self, tx: &mut Tx) {
        let Some(key) = self.chat.threads.renaming.clone() else {
            return;
        };
        let text = self.chat.threads.rename.text.clone();
        let press = MetaPress::Rename(text.clone());
        if self.lobby.thread_renames(&key, &text) {
            if let Some(why) = self.lobby.thread_refusal(&key, &press) {
                return self.toast("Rename not sent".to_string(), Some(why), tx);
            }
            self.thread_press(&key, press, tx);
        }
        self.cancel_thread_rename();
    }

    /// Escape in the field: nothing is sent, and the field closes.
    pub fn cancel_thread_rename(&mut self) {
        self.chat.threads.renaming = None;
        self.chat.threads.rename = TextEdit::new("");
    }

    /// Undo on the notice "Chat archived": one Unarchive of its thread, which opens again when
    /// it was open.
    pub fn undo_thread_archive(&mut self, tx: &mut Tx) {
        match self.lobby.undo_thread_archive() {
            LobbyStep::Sent { effects, .. } => {
                self.run_lobby(effects);
                self.follow_place(tx);
            }
            LobbyStep::NotSent(why) => self.toast("Undo not sent".to_string(), Some(why), tx),
        }
    }

    /// The notice's close: Undo is gone.
    pub fn dismiss_thread_archived(&mut self) {
        self.lobby.dismiss_thread_archived();
    }

    /// After an apply: each answer that changed nothing, once, as a toast in the lobby's words.
    /// A menu or a field whose thread lost the item closes.
    pub(crate) fn follow_threads(&mut self, tx: &mut Tx) {
        for notice in self.lobby.take_thread_notices() {
            self.toast(notice.title, notice.line, tx);
        }
        let ui = &self.chat.threads;
        let menu_gone = ui
            .menu
            .as_ref()
            .is_some_and(|m| self.lobby.thread_items(&m.key).is_empty());
        let field_gone = ui
            .renaming
            .as_ref()
            .is_some_and(|k| !self.lobby.thread_items(k).contains(&MetaItem::Rename));
        if menu_gone {
            self.close_thread_menu();
        }
        if field_gone {
            self.cancel_thread_rename();
        }
    }
}
