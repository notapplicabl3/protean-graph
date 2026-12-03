//! The aemorphs of Chat mode as the window's state (`console::lobby::aemorph`,
//! `console::record::aemorph`; rules A1 to A6, A10, A19 and
//! A20): which aemorphs show their chats under their row (kept across a restart in the `modes`
//! file), a row's menu and the page's menu (Rename, Pin or Unpin, Archive or Unarchive), Rename
//! in place in the row, the composer of each aemorph's page, New chat in an aemorph, Undo on the
//! notice "Aemorph archived", and the arrows of the sidebar's tree. Every press goes through the
//! lobby (`Lobby::open_aemorph_page`, `Lobby::new_chat`, `Lobby::aemorph_press`, `Lobby::chat`);
//! a view calls no wire. A question spends: only the operator's Return or Send asks one.

use crate::route::Route;
use crate::state::{MenuPlace, State};
use console::chat_key::{ChatHome, ChatKey};
use console::lobby::{LobbyStep, MetaItem, MetaPress, NewChat};
use console::record::aemorph::Disclosure;
use rune::{Key, KeyEvent, Mods, TextEdit, Tx};
use std::collections::HashMap;

/// An open aemorph menu: its aemorph, and its place (the page's title bar, or a row).
#[derive(Clone, Debug, PartialEq)]
pub struct AemorphMenu {
    pub id: String,
    pub place: MenuPlace,
}

/// The aemorphs' own choices in the window.
#[derive(Default)]
pub struct AemorphUi {
    /// The aemorphs whose chats show under their row.
    pub open: Disclosure,
    pub menu: Option<AemorphMenu>,
    /// The aemorph whose name is a field in its row now.
    pub renaming: Option<String>,
    pub rename: TextEdit,
    /// The composer of each aemorph's page.
    drafts: HashMap<String, TextEdit>,
    /// The page's parts of leg C3: the sheet, the fields of the texts, the log's filter.
    pub page: super::aemorph_page::PageUi,
}

impl AemorphUi {
    /// The text of the composer on the page of `id`.
    pub fn draft(&self, id: &str) -> TextEdit {
        self.drafts
            .get(id)
            .cloned()
            .unwrap_or_else(|| TextEdit::new(""))
    }

    pub fn draft_mut(&mut self, id: &str) -> &mut TextEdit {
        self.drafts
            .entry(id.to_string())
            .or_insert_with(|| TextEdit::new(""))
    }
}

/// One key that the arrows send on: the next row of the list moves the focus.
fn arrow(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        mods: Mods::default(),
    }
}

impl State {
    /// The disclosure mark of an aemorph's row: its chats show under it, or hide. The `modes`
    /// file keeps the choice.
    pub fn toggle_aemorph(&mut self, id: &str, tx: &mut Tx) {
        self.aemorphs.open.toggle(id);
        self.follow_modes(tx);
    }

    /// A press on an aemorph's name, or Return on its row: its page shows on the Chat page.
    pub fn open_aemorph(&mut self, id: &str, tx: &mut Tx) {
        self.close_aemorph_menu();
        self.close_thread_menu();
        if self.route != Route::Chat {
            self.open(Route::Chat);
        }
        let effects = self.lobby.open_aemorph_page(id);
        self.run_lobby(effects);
        self.follow_place(tx);
    }

    /// New chat in the aemorph `id` (A6: the press on its row, ⌘N in it): a draft of the aemorph
    /// on the Chat page, its composer focused, and the aemorph open to show its chats. Nothing is
    /// sent.
    pub fn new_aemorph_chat(&mut self, id: &str, tx: &mut Tx) {
        self.close_aemorph_menu();
        if self.route != Route::Chat {
            self.open(Route::Chat);
        }
        let home = ChatHome::Aemorph(id.to_string());
        let open = self.lobby.open_key(&home);
        let empty = self.chat.draft(&open).text.trim().is_empty();
        let (now, _) = self.now();
        let Some(made) = self.lobby.new_chat(&home, empty, now) else {
            return self.toast(
                "No new chat".to_string(),
                Some("The chats of this aemorph are not loaded yet.".to_string()),
                tx,
            );
        };
        self.aemorphs.open.open(id);
        if let NewChat::Opened(_) = made {
            self.follow_place(tx);
        }
        self.chat.draft_mut(made.key()).focused = true;
        self.follow_modes(tx);
    }

    /// Return or Send in the composer of the page of `id`: a new chat of the aemorph with this
    /// first question. It spends: only this press sends it. The Chat page then shows the new
    /// chat, which waits for its reply under its aemorph.
    pub fn send_page_chat(&mut self, id: &str, tx: &mut Tx) {
        let text = self.aemorphs.draft(id).text.clone();
        if let Some(why) = self.lobby.page_refusal(id, &text) {
            return self.toast("Question not sent".to_string(), Some(why), tx);
        }
        let home = ChatHome::Aemorph(id.to_string());
        let (now, _) = self.now();
        // An open draft of the aemorph with words of its own keeps them: the question goes in a
        // new draft.
        let open = self.lobby.open_key(&home);
        let empty = self.chat.draft(&open).text.trim().is_empty();
        let Some(made) = self.lobby.new_chat(&home, empty, now) else {
            return self.toast(
                "Question not sent".to_string(),
                Some("The chats of this aemorph are not loaded yet.".to_string()),
                tx,
            );
        };
        let key = made.key().clone();
        *self.chat.draft_mut(&key) = TextEdit::new(&text);
        self.chat.draft_mut(&key).focused = true;
        self.send_chat(&key, tx);
        if self.chat.draft(&key).text.is_empty() {
            // The question went: the page's composer is empty again.
            *self.aemorphs.draft_mut(id) = TextEdit::new("");
        }
        self.aemorphs.open.open(id);
        self.follow_place(tx);
        self.follow_modes(tx);
    }

    /// Right arrow on an aemorph's row (A20): a closed aemorph opens, and the focus stays; an
    /// open one moves the focus to its first chat. True when it took the key.
    pub fn aemorph_right(&mut self, id: &str, chats: usize, tx: &mut Tx) -> bool {
        if self.aemorphs.open.open(id) {
            self.follow_modes(tx);
        } else if chats > 0 {
            tx.send_key(arrow(Key::Down));
        }
        true
    }

    /// Left arrow on an aemorph's row: an open aemorph closes. A closed one passes the key on.
    pub fn aemorph_left(&mut self, id: &str, tx: &mut Tx) -> bool {
        let closed = self.aemorphs.open.close(id);
        if closed {
            self.follow_modes(tx);
        }
        closed
    }

    /// Left arrow on the chat at `index` under its aemorph: the focus moves to the aemorph's row.
    pub fn chat_left(&mut self, index: usize, tx: &mut Tx) -> bool {
        for _ in 0..=index {
            tx.send_key(arrow(Key::Up));
        }
        true
    }

    /// The menu press of an aemorph: its menu opens, or closes.
    pub fn toggle_aemorph_menu(&mut self, id: &str, place: MenuPlace) {
        let open = self
            .aemorphs
            .menu
            .as_ref()
            .is_some_and(|m| m.id == id && same(m.place, place));
        self.close_aemorph_menu();
        self.close_thread_menu();
        if !open && !self.lobby.aemorph_items(id).is_empty() {
            let id = id.to_string();
            self.aemorphs.menu = Some(AemorphMenu { id, place });
        }
    }

    /// The menu's close: Escape, a press outside, an item.
    pub fn close_aemorph_menu(&mut self) {
        self.aemorphs.menu = None;
    }

    /// An item of an aemorph's menu: Rename opens the field in its row, the others go. A hidden
    /// sidebar shows for the field.
    pub fn aemorph_item(&mut self, id: &str, item: MetaItem, tx: &mut Tx) {
        self.close_aemorph_menu();
        match item.press() {
            None => {
                if !self.sidebar.is_open() {
                    self.sidebar.toggle();
                }
                self.start_aemorph_rename(id);
            }
            Some(press) => self.aemorph_press(id, press, tx),
        }
    }

    /// One press through the library; a refusal before the send is a toast.
    pub fn aemorph_press(&mut self, id: &str, press: MetaPress, tx: &mut Tx) {
        let words = press.words();
        match self.lobby.aemorph_press(id, press) {
            LobbyStep::Sent { effects, .. } => self.run_lobby(effects),
            LobbyStep::NotSent(why) => self.toast(format!("{words} not sent"), Some(why), tx),
        }
    }

    /// Rename: the aemorph's name becomes a field in its row, with the name selected.
    pub fn start_aemorph_rename(&mut self, id: &str) {
        if !self.lobby.aemorph_items(id).contains(&MetaItem::Rename) {
            return;
        }
        let mut field = TextEdit::new(self.lobby.aemorph_name(id));
        field.anchor = 0;
        field.focused = true;
        self.aemorphs.rename = field;
        self.aemorphs.renaming = Some(id.to_string());
    }

    /// Return in the field: the new name goes, and the field closes. The name that shows already
    /// sends nothing; a refusal keeps the field open and says why.
    pub fn commit_aemorph_rename(&mut self, tx: &mut Tx) {
        let Some(id) = self.aemorphs.renaming.clone() else {
            return;
        };
        let text = self.aemorphs.rename.text.clone();
        let press = MetaPress::Rename(text.clone());
        if self.lobby.aemorph_renames(&id, &text) {
            if let Some(why) = self.lobby.aemorph_refusal(&id, &press) {
                return self.toast("Rename not sent".to_string(), Some(why), tx);
            }
            self.aemorph_press(&id, press, tx);
        }
        self.cancel_aemorph_rename();
    }

    /// Escape in the field: nothing is sent, and the field closes.
    pub fn cancel_aemorph_rename(&mut self) {
        self.aemorphs.renaming = None;
        self.aemorphs.rename = TextEdit::new("");
    }

    /// Undo on the notice "Aemorph archived": one Unarchive of its aemorph.
    pub fn undo_aemorph_archive(&mut self, tx: &mut Tx) {
        match self.lobby.undo_aemorph_archive() {
            LobbyStep::Sent { effects, .. } => self.run_lobby(effects),
            LobbyStep::NotSent(why) => self.toast("Undo not sent".to_string(), Some(why), tx),
        }
    }

    /// The notice's close: Undo is gone.
    pub fn dismiss_aemorph_archived(&mut self) {
        self.lobby.dismiss_aemorph_archived();
    }

    /// After an apply: each answer that changed nothing, once, as a toast in the lobby's words.
    /// A menu or a field whose aemorph lost the item closes.
    pub(crate) fn follow_aemorph_ui(&mut self, tx: &mut Tx) {
        for notice in self.lobby.take_aemorph_notices() {
            self.toast(notice.title, notice.line, tx);
        }
        let ui = &self.aemorphs;
        let menu_gone = ui
            .menu
            .as_ref()
            .is_some_and(|m| self.lobby.aemorph_items(&m.id).is_empty());
        let field_gone = ui
            .renaming
            .as_ref()
            .is_some_and(|id| !self.lobby.aemorph_items(id).contains(&MetaItem::Rename));
        if menu_gone {
            self.close_aemorph_menu();
        }
        if field_gone {
            self.cancel_aemorph_rename();
        }
    }

    /// The aemorph that the selection is in on the Chat page: its page or one of its chats.
    pub fn selected_aemorph(&self) -> Option<String> {
        let place = self.lobby.chat_place();
        let id = place.aemorph().filter(|_| self.route == Route::Chat)?;
        Some(id.to_string())
    }

    /// A press on a chat of an aemorph: the aemorph opens to show its row.
    pub(crate) fn show_under_aemorph(&mut self, key: &ChatKey, tx: &mut Tx) {
        if let ChatHome::Aemorph(id) = &key.home
            && self.aemorphs.open.open(id)
        {
            self.follow_modes(tx);
        }
    }
}

/// Two menu places of one kind: the title bar, or a row.
fn same(a: MenuPlace, b: MenuPlace) -> bool {
    matches!(
        (a, b),
        (MenuPlace::Header, MenuPlace::Header) | (MenuPlace::Row(_), MenuPlace::Row(_))
    )
}
