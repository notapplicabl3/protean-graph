//! The aemorph page as the window's state (`console::lobby` and
//! `console::record::aemorph_keeper`; rules A7 to A18): the
//! sheet of New aemorph and its fields, the field of each text while it is edited, the log's
//! filter, the press on a pointer and on Show change, and the read again while an aemorph
//! updates. Every press goes through the lobby (`Lobby::submit_start_sheet`, `Lobby::save_text`,
//! `Lobby::restore_text`, `Lobby::toggle_change`); a view calls no wire. No press here spends: the
//! keeper's call follows a question that the operator sent, or a start that the operator pressed.

use crate::route::Route;
use crate::state::{Dialog, State, turn_key_of};
use crate::theme;
use console::chat_key::{ChatKey, ThreadId};
use console::lobby::{LobbyStep, StartFrom};
use console::models::aemorph::AemorphText;
use console::record::pointers;
use rune::{TextEdit, Tx};
use std::collections::{HashMap, HashSet};

/// The key of the section of `text` on the page: a restore scrolls to it.
pub fn text_key(text: AemorphText) -> String {
    format!("aemorph-{}", text.wire())
}

/// The key of the row of entry `n` in the log: Show change scrolls to it.
pub fn change_key(n: i64) -> String {
    format!("aemorph-change-{n}")
}

/// The page's own choices in the window.
#[derive(Default)]
pub struct PageUi {
    /// The two fields of the sheet.
    pub name: TextEdit,
    pub about: TextEdit,
    /// The field of each text that is edited, by aemorph and text.
    fields: HashMap<(String, AemorphText), TextEdit>,
    /// The aemorphs whose log shows each run.
    pub all_runs: HashSet<String>,
    /// A pointer's press waits for its chat's transcript: the chat and the line.
    pub(crate) goto: Option<(ChatKey, i64)>,
    /// Show change waits for the page to draw the row: the aemorph and the entry.
    pub(crate) reveal: Option<(String, i64)>,
    /// The words in the field of Steer, by aemorph (`aemorph_steer.rs`).
    pub(crate) steer: HashMap<String, TextEdit>,
}

impl PageUi {
    /// The field of `text` of `id`.
    pub fn field(&self, id: &str, text: AemorphText) -> TextEdit {
        let key = (id.to_string(), text);
        self.fields
            .get(&key)
            .cloned()
            .unwrap_or_else(|| TextEdit::new(""))
    }

    pub fn field_mut(&mut self, id: &str, text: AemorphText) -> &mut TextEdit {
        self.fields
            .entry((id.to_string(), text))
            .or_insert_with(|| TextEdit::new(""))
    }
}

impl State {
    /// New aemorph (A7): the sheet opens from scratch, its fields empty, the name focused. Three
    /// presses open it: the group's head, the File menu and the empty group's row.
    pub fn open_new_aemorph(&mut self, tx: &mut Tx) {
        self.open_start(StartFrom::Scratch, tx);
    }

    /// Make an aemorph from this chat… (A8): the same sheet, with the chat's title as the name.
    pub fn start_aemorph_from(&mut self, key: &ChatKey, tx: &mut Tx) {
        self.close_thread_menu();
        self.open_start(StartFrom::Chat(key.thread.clone()), tx);
    }

    fn open_start(&mut self, from: StartFrom, tx: &mut Tx) {
        let Some(name) = self.lobby.open_start_sheet(from) else {
            return self.toast(
                "No new aemorph".to_string(),
                Some("This lobby does not start an aemorph here.".to_string()),
                tx,
            );
        };
        let mut field = TextEdit::new(&name);
        field.focused = true;
        self.aemorphs.page.name = field;
        self.aemorphs.page.about = TextEdit::new("");
        self.dialog = Dialog::StartAemorph;
    }

    /// Create aemorph, or Create and move: the sheet's two fields go. A refusal before the send
    /// shows in the sheet's button; the lobby's refusal shows in the sheet, which stays open.
    pub fn submit_start_aemorph(&mut self, tx: &mut Tx) {
        let (name, about) = (
            self.aemorphs.page.name.text.clone(),
            self.aemorphs.page.about.text.clone(),
        );
        match self.lobby.submit_start_sheet(&name, &about) {
            LobbyStep::Sent { effects, .. } => self.run_lobby(effects),
            LobbyStep::NotSent(why) => self.toast("Aemorph not made".to_string(), Some(why), tx),
        }
    }

    /// After an apply: a chat that a start moved takes its composer's words and focus to its new
    /// key, and its aemorph opens in the sidebar, whether or not the sheet was still open; a
    /// start that the sheet made also shows its page, or the chat that moved; a sheet that the
    /// lobby closed closes its dialog.
    pub(crate) fn follow_start_sheet(&mut self, tx: &mut Tx) {
        if self.dialog == Dialog::StartAemorph && self.lobby.start_sheet().is_none() {
            self.dialog = Dialog::Closed;
        }
        if let Some((from, to)) = self.lobby.take_moved() {
            self.chat.move_draft(&from, &to);
            if let Some(id) = to.home.aemorph() {
                self.aemorphs.open.open(id);
            }
            self.follow_place(tx);
            self.follow_modes(tx);
        }
        let Some(started) = self.lobby.take_started() else {
            return;
        };
        if self.route != Route::Chat {
            self.open(Route::Chat);
        }
        self.aemorphs.open.open(&started.aemorph);
        if let Some(moved) = &started.moved {
            self.chat.draft_mut(moved).focused = true;
        }
        self.follow_place(tx);
        self.follow_modes(tx);
    }

    /// Edit (A11): the text becomes a field that starts from the text now. A field of Steer with
    /// no words closes; one with words holds Edit back.
    pub fn start_text_edit(&mut self, id: &str, text: AemorphText, tx: &mut Tx) {
        let steer = self.aemorphs.page.steer_words(id);
        match self.lobby.start_edit_beside_steer(id, text, &steer) {
            Some(now) => {
                let mut field = TextEdit::new(&now);
                field.focused = true;
                *self.aemorphs.page.field_mut(id, text) = field;
            }
            None => {
                let why = self.lobby.edit_steer_refusal(id, &steer);
                self.toast("Not editable now".to_string(), why, tx);
            }
        }
    }

    /// Cancel: the field closes, and its words go.
    pub fn cancel_text_edit(&mut self, id: &str, text: AemorphText) {
        self.lobby.cancel_edit(id, text);
        *self.aemorphs.page.field_mut(id, text) = TextEdit::new("");
    }

    /// Save: the field's words as the text. The field stays until the lobby takes them.
    pub fn save_text_edit(&mut self, id: &str, text: AemorphText, tx: &mut Tx) {
        let value = self.aemorphs.page.field(id, text).text.clone();
        match self.lobby.save_text(id, text, &value) {
            LobbyStep::Sent { effects, .. } => self.run_lobby(effects),
            LobbyStep::NotSent(why) => self.toast("Not saved".to_string(), Some(why), tx),
        }
    }

    /// Show all runs, or only the changes (A14).
    pub fn toggle_all_runs(&mut self, id: &str) {
        let runs = &mut self.aemorphs.page.all_runs;
        if !runs.remove(id) {
            runs.insert(id.to_string());
        }
    }

    /// A press on a row of the log: its change opens, and the opened one closes (A15).
    pub fn toggle_change(&mut self, id: &str, entry: i64) {
        let effects = self.lobby.toggle_change(id, entry);
        self.run_lobby(effects);
    }

    /// The restore press of an opened change (A16): no dialog, the result as a toast.
    pub fn restore_text(&mut self, id: &str, entry: i64, text: AemorphText, tx: &mut Tx) {
        match self.lobby.restore_text(id, entry, text) {
            LobbyStep::Sent { effects, .. } => self.run_lobby(effects),
            LobbyStep::NotSent(why) => self.toast("Restore not done".to_string(), Some(why), tx),
        }
    }

    /// Show change under a reply (A13): the aemorph's page opens at that entry, opened.
    pub fn show_change(&mut self, id: &str, entry: i64, tx: &mut Tx) {
        self.open_aemorph(id, tx);
        let effects = self.lobby.open_change(id, entry);
        self.run_lobby(effects);
        self.aemorphs.page.reveal = Some((id.to_string(), entry));
    }

    /// A press on a pointer of the memory (A12), or on a row's chat: that chat opens and scrolls
    /// to that message once its transcript is read.
    pub fn open_pointer(&mut self, id: &str, url: &str, tx: &mut Tx) {
        let Some((chat, line)) = pointers::parse_url(url) else {
            return;
        };
        let Some(thread) = ThreadId::parse(&chat) else {
            return;
        };
        let key = ChatKey::aemorph(id, thread);
        self.open_thread(&key, tx);
        self.aemorphs.page.goto = Some((key, line));
        self.follow_goto(tx);
    }

    /// After an apply: the field of Steer of a steer that the lobby took empties; the documents of
    /// the page that shows are read once (`aemorph_documents.rs`); the outcomes of
    /// the restores as toasts; the page scrolls to a text that a restore put back, to the row that
    /// Show change opened, and a chat to the message that a pointer named.
    pub(crate) fn follow_aemorph_page(&mut self, tx: &mut Tx) {
        self.follow_steer();
        self.follow_aemorph_documents();
        for notice in self.lobby.take_keeper_notices() {
            self.toast(notice.title, notice.line, tx);
        }
        if let Some((id, text)) = self.lobby.take_restored()
            && self.lobby.chat_place() == console::lobby::ChatPlace::Page(id)
        {
            tx.scroll_into_view(text_key(text));
        }
        if let Some((id, entry)) = self.aemorphs.page.reveal.clone()
            && self
                .lobby
                .aemorph_page(&id)
                .is_some_and(|a| a.log.iter().any(|r| r.n == entry))
        {
            self.aemorphs.page.reveal = None;
            tx.scroll_into_view(change_key(entry));
        }
        self.follow_goto(tx);
    }

    /// The chat that a pointer named shows its message, once its transcript is read; a message
    /// that the page does not serve leaves the chat where it opened.
    fn follow_goto(&mut self, tx: &mut Tx) {
        let Some((key, line)) = self.aemorphs.page.goto.clone() else {
            return;
        };
        if self.lobby.chat_state(&key).and_then(|c| c.log()).is_none() {
            return;
        }
        self.aemorphs.page.goto = None;
        if let Some(index) = self.lobby.pointer_index(&key, line) {
            self.chat.set_at_bottom(&key, false);
            tx.instant();
            tx.scroll_key_to(turn_key_of(&key, index), theme::S3);
        }
    }

    /// The frame's timer of the aemorphs: while one updates, the lobby reads it again every few
    /// seconds, and the window wakes for the next read. No update, no wake.
    pub(crate) fn tick_aemorphs(&mut self, clock: f64, tx: &mut Tx) {
        let effects = self.lobby.poll_aemorphs(clock);
        self.run_lobby(effects);
        if let Some(due) = self.lobby.poll_due() {
            tx.wake_at(due);
        }
    }
}
