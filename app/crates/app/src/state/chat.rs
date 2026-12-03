//! The Chat tab's own state, by conversation (`console::chat_key::ChatKey`: a home and a thread):
//! the composer's text, whether the transcript shows its bottom, where it was scrolled, and the
//! last question whose outcome the tab followed. So each thread keeps its draft and its place
//! when the operator switches away and back. Two conversations can show at once: the Chat
//! page's chat and the open question chat of its side panel (`state/about.rs`); each has its own
//! keys in the tree (`place`). None of it is truth: the chat is the lobby's
//! (`console::lobby::Chat`). A question goes through `Lobby::chat` or `Lobby::retry_chat`, and a
//! proposed thought through `lobby::send_thought`, which presses `Session::press`. Each one is
//! an operator's press: nothing here sends on its own. The thread presses are in `threads.rs`.

use crate::route::Route;
use crate::state::State;
use crate::theme;
use console::PressId;
use console::chat_key::{ChatHome, ChatKey};
use console::lobby::{self, Chat, HomePage, LobbyStep};
use console::models::ChatTurn;
use console::record::chat::ELAPSED_FROM;
use console::record::panel::SidePanelTab;
use console::record::rendered;
use rune::{Live, TextEdit};
use std::collections::HashMap;

/// The key of the turn at `index` of the transcript: its top is what a landed reply shows.
pub fn turn_key(index: usize) -> String {
    format!("chat-turn-{index}")
}

/// The scroll view of the transcript.
pub const TRANSCRIPT: &str = "chat-transcript";

/// The first part of the element keys of a conversation's views: `about` in the side panel of
/// question chats, `chat` in the Chat tab and on the Chat page. So the two that show at once
/// never share a key.
pub fn place(home: &ChatHome) -> &'static str {
    match home {
        ChatHome::About(_) => "about",
        _ => "chat",
    }
}

/// The key of the turn at `index` of the transcript of `chat`.
pub fn turn_key_of(chat: &ChatKey, index: usize) -> String {
    format!("{}-turn-{index}", place(&chat.home))
}

/// The scroll view of the transcript of `chat`.
pub fn transcript_of(chat: &ChatKey) -> String {
    format!("{}-transcript", place(&chat.home))
}

/// The waiting row of `chat`: a send brings it into view.
fn waiting_of(chat: &ChatKey) -> String {
    format!("{}-waiting", place(&chat.home))
}

/// The tab's choices, by conversation.
#[derive(Default)]
pub struct ChatTab {
    drafts: HashMap<ChatKey, TextEdit>,
    /// Whether the transcript shows its bottom (`El::on_at_bottom`); true until it says.
    at_bottom: HashMap<ChatKey, bool>,
    /// The reply (its turn) whose top the view no longer holds, by conversation: the reader left
    /// the bottom while it streamed, so the reader has the scroll until that reply lands.
    released: HashMap<ChatKey, usize>,
    /// Where each transcript was scrolled, as its frames drew it (`El::on_scroll_offset`).
    places: HashMap<ChatKey, Live<f32>>,
    /// The conversation that the transcript showed when the state last followed it.
    pub(crate) shown: Option<ChatKey>,
    /// The question chat that the side panel's transcript showed when the state last followed it.
    pub(crate) shown_about: Option<ChatKey>,
    /// The question whose outcome the tab took: the text back, the reply's top in view.
    seen: HashMap<ChatKey, PressId>,
    /// Each waiting row's words as the window last drew them, for the once-a-second redraw.
    pub(crate) waited: HashMap<ChatKey, String>,
    /// The thread list, its menus and Rename in place.
    pub threads: super::threads::ThreadsUi,
    /// The side panel of question chats: open for each chat, and its width.
    pub about: console::record::about::QuestionPanels,
}

impl ChatTab {
    /// The composer's text for the conversation `key`.
    pub fn draft(&self, key: &ChatKey) -> TextEdit {
        self.drafts
            .get(key)
            .cloned()
            .unwrap_or_else(|| TextEdit::new(""))
    }

    pub fn draft_mut(&mut self, key: &ChatKey) -> &mut TextEdit {
        self.drafts
            .entry(key.clone())
            .or_insert_with(|| TextEdit::new(""))
    }

    /// The chat `from` moved to `to` (a start of an aemorph from it): the composer's words and
    /// its focus go with it, and the old key has none.
    pub(crate) fn move_draft(&mut self, from: &ChatKey, to: &ChatKey) {
        if let Some(draft) = self.drafts.remove(from) {
            self.drafts.insert(to.clone(), draft);
        }
    }

    /// Replaces the text and keeps the focus where it is (R30).
    fn set_draft(&mut self, key: &ChatKey, text: &str) {
        let draft = self.draft_mut(key);
        let focused = draft.focused;
        *draft = TextEdit::new(text);
        draft.focused = focused;
    }

    pub fn at_bottom(&self, key: &ChatKey) -> bool {
        self.at_bottom.get(key).copied().unwrap_or(true)
    }

    pub fn set_at_bottom(&mut self, key: &ChatKey, at: bool) {
        self.at_bottom.insert(key.clone(), at);
    }

    /// Whether the reader took the scroll while the reply at turn `index` streamed.
    fn released(&self, key: &ChatKey, index: usize) -> bool {
        self.released.get(key) == Some(&index)
    }

    /// Where the transcript of `key` was scrolled, once it drew: its live value for the view.
    pub fn place(&self, key: &ChatKey) -> Option<&Live<f32>> {
        self.places.get(key)
    }
}

impl State {
    /// The session whose Chat tab shows now: the page's, while its panel is on Chat.
    pub fn chat_task(&self) -> Option<String> {
        let task = self.page_task()?;
        let shown = !self.page.graph_shown(&task)
            && self.page.panel(&task).open() == Some(SidePanelTab::Chat);
        shown.then_some(task)
    }

    /// The home whose conversation shows now: on the Chat page (Chat mode) the chat home, or the
    /// aemorph of the chat that shows, and none on the page of an aemorph; else the page's
    /// session while its panel is on Chat. The side panel's question chats are `about_shown`.
    pub(crate) fn chat_home(&self) -> Option<ChatHome> {
        if self.route == Route::Chat {
            return match self.lobby.home_page() {
                HomePage::Aemorph(_) => None,
                page => Some(page.key().map_or(ChatHome::Home, |k| k.home.clone())),
            };
        }
        self.chat_task().map(ChatHome::Session)
    }

    /// The conversation that shows now: the open chat of the chat home on the Chat page; the
    /// open thread of the page's session in its Chat tab, or `main` where the lobby does not list
    /// `chat_threads`.
    pub fn chat_key(&self) -> Option<ChatKey> {
        let home = self.chat_home()?;
        Some(self.lobby.open_key(&home))
    }

    /// The tab opened (a toggle, a tab in the head, a page with the tab open), or the Chat page:
    /// its thread list and the open thread's transcript are read, while a lobby that lists `chat`
    /// answers.
    pub(crate) fn open_chat(&mut self) {
        if let Some(home) = self.chat_home() {
            let (now, _) = self.now();
            let effects = self.lobby.open_tab(&home, now);
            self.run_lobby(effects);
        }
    }

    /// Return and Send: the composer's text as one question. It spends: only this press, Try
    /// again and nothing else sends one. The text clears when it goes and the focus stays (R30);
    /// the question and the waiting row come into view (R13).
    pub fn send_chat(&mut self, key: &ChatKey, tx: &mut rune::Tx) {
        let text = self.chat.draft(key).text.clone();
        let (now, _) = self.now();
        match self.lobby.chat(key, &text, now) {
            LobbyStep::Sent { effects, .. } => {
                self.run_lobby(effects);
                self.chat.set_draft(key, "");
                tx.scroll_into_view(waiting_of(key));
            }
            LobbyStep::NotSent(why) => self.toast("Question not sent".to_string(), Some(why), tx),
        }
    }

    /// Try again: the question of the last seat turn when it failed, again, as a new exchange
    /// (R39).
    pub fn retry_chat(&mut self, key: &ChatKey, tx: &mut rune::Tx) {
        let (now, _) = self.now();
        match self.lobby.retry_chat(key, now) {
            LobbyStep::Sent { effects, .. } => {
                self.run_lobby(effects);
                tx.scroll_into_view(waiting_of(key));
            }
            LobbyStep::NotSent(why) => self.toast("Question not sent".to_string(), Some(why), tx),
        }
    }

    /// Send as a thought: the reply's proposed thought to the live session, once (R20, R24).
    pub fn send_chat_thought(&mut self, key: &ChatKey, turn: &ChatTurn, tx: &mut rune::Tx) {
        match lobby::send_thought(&mut self.lobby, &mut self.session, key, turn) {
            Ok(effects) => self.run(effects),
            Err(why) => self.toast("Thought not sent".to_string(), Some(why), tx),
        }
    }

    /// Ask again (S42): the newest reply's question again, as a new exchange through the path of
    /// Try again. It spends: only this press sends it.
    pub fn ask_again(&mut self, key: &ChatKey, tx: &mut rune::Tx) {
        let (now, _) = self.now();
        match self.lobby.ask_again(key, now) {
            LobbyStep::Sent { effects, .. } => {
                self.run_lobby(effects);
                tx.scroll_into_view(waiting_of(key));
            }
            LobbyStep::NotSent(why) => self.toast("Question not sent".to_string(), Some(why), tx),
        }
    }

    /// Edit (S43): the newest question's words go to the composer, which takes the focus. No
    /// turn changes, and nothing is sent.
    pub fn edit_chat(&mut self, key: &ChatKey) {
        let Some((_, text)) = self.lobby.chat_state(key).and_then(|c| c.edit()) else {
            return;
        };
        let draft = self.chat.draft_mut(key);
        *draft = TextEdit::new(&text);
        draft.focused = true;
    }

    /// Copy on a reply (S41): its text to the clipboard and "Reply copied" as a toast; "Reply
    /// failed to copy" when there is no text to copy.
    pub fn copy_reply(&mut self, text: Option<&str>, tx: &mut rune::Tx) {
        match text.filter(|t| !t.trim().is_empty()) {
            Some(text) => {
                tx.copy(text);
                self.toast(rendered::REPLY_COPIED.to_string(), None, tx);
            }
            None => self.toast(rendered::REPLY_NOT_COPIED.to_string(), None, tx),
        }
    }

    /// Copy on a code block (S49): its code, and "Code copied".
    pub fn copy_code(&mut self, code: &str, tx: &mut rune::Tx) {
        tx.copy(code);
        self.toast(rendered::CODE_COPIED.to_string(), None, tx);
    }

    /// A press on a link in a reply (S56): an `http` or `https` link opens in the default browser;
    /// any other opens nothing.
    pub fn open_link(&mut self, url: &str, tx: &mut rune::Tx) {
        if !rendered::link_opens(url) {
            return;
        }
        if let Err(why) = tx.open_url(url) {
            self.toast("Link not opened".to_string(), Some(why.to_string()), tx);
        }
    }

    /// The transcript of `key` says whether it shows its bottom (`El::on_at_bottom`). When it
    /// leaves the bottom while a reply streams, the reader has the scroll for that reply: no
    /// later chunk and no landing moves the view back to the reply's top.
    pub fn transcript_at_bottom(&mut self, key: &ChatKey, at: bool) {
        self.chat.set_at_bottom(key, at);
        if at {
            return;
        }
        let streaming = self.lobby.chat_state(key).and_then(|c| c.streaming());
        if let Some((index, _)) = streaming {
            self.chat.released.insert(key.clone(), index);
        }
    }

    /// Jump to latest: the transcript glides to its end, and the press goes (R16).
    pub fn jump_to_latest(&mut self, key: &ChatKey, tx: &mut rune::Tx) {
        self.chat.set_at_bottom(key, true);
        tx.scroll_to_bottom(transcript_of(key));
    }

    /// After a session event: a proposed thought on its way follows the brain's answer. True
    /// when one changed.
    pub(crate) fn follow_chat_thoughts(&mut self) -> bool {
        let (now, _) = self.now();
        lobby::follow_thoughts(&mut self.lobby, &self.session, now)
    }

    /// The homes whose conversations show now: the Chat tab's or the Chat page's, then the side
    /// panel's question chats.
    pub(crate) fn shown_homes(&self) -> Vec<ChatHome> {
        self.chat_home()
            .into_iter()
            .chain(self.about_shown())
            .collect()
    }

    /// After each pump, for each conversation that shows: the lobby learns which question chats
    /// show; each thread list and each transcript is read once when nothing read it yet; a thread
    /// that came into view takes its place; a question that no turn holds goes back to an empty
    /// composer; a reply that landed under a reader at the bottom shows its top, not its end
    /// (R14).
    pub(crate) fn follow_chat(&mut self, tx: &mut rune::Tx) {
        // Chat mode reads the list of aemorphs and the chat home's list once, for the sidebar.
        if self.route == Route::Chat {
            let effects = self.lobby.follow_aemorphs();
            self.run_lobby(effects);
        }
        let about = self.about_shown();
        self.lobby.show_about(about);
        let homes = self.shown_homes();
        let (now, _) = self.now();
        for home in &homes {
            let effects = self.lobby.follow_tab(home, now);
            self.run_lobby(effects);
        }
        self.follow_place(tx);
        self.follow_threads(tx);
        for home in &homes {
            let key = self.lobby.open_key(home);
            self.follow_outcome(&key, tx);
        }
    }

    /// The conversation `key` shows: its streaming reply's top, its question that no turn holds,
    /// and its landed reply's top.
    fn follow_outcome(&mut self, key: &ChatKey, tx: &mut rune::Tx) {
        let Some(state) = self.lobby.chat_state(key) else {
            return;
        };
        // While the reply streams, a reader at the bottom sees its top: the view never follows
        // its end (S29). Once the reply passes the view, or the reader scrolls, the reader is
        // not at the bottom: from then on the reader has the scroll, also back at the end (R15).
        if let Some((index, _)) = state.streaming()
            && self.chat.at_bottom(key)
            && !self.chat.released(key, index)
        {
            // The text so far takes its height in this commit: no typing animation (S37).
            tx.instant();
            tx.scroll_key_to(turn_key_of(key, index), theme::S3);
        }
        let Some((id, outcome)) = state.last_outcome() else {
            return;
        };
        if self.chat.seen.get(key) == Some(&id) {
            return;
        }
        let unsent = outcome.unsent().map(str::to_string);
        let reply = state.reply_index();
        self.chat.seen.insert(key.clone(), id);
        if let Some(text) = unsent
            && self.chat.draft(key).text.is_empty()
        {
            self.chat.set_draft(key, &text);
        }
        if let Some(index) = reply
            && self.chat.at_bottom(key)
            && !self.chat.released(key, index)
        {
            // The reply's row takes its height in this commit, so its top lands where asked.
            tx.instant();
            tx.scroll_key_to(turn_key_of(key, index), theme::S3);
        }
    }

    /// The frame's timer for the waiting rows (R9): while a question of a conversation that
    /// shows waits, one wake a second, and a redraw when its words change. No wait, no wake.
    pub(crate) fn tick_chat(&mut self, clock: f64, tx: &mut rune::Tx) -> bool {
        let (now, _) = self.now();
        let mut waited = HashMap::new();
        let mut changed = false;
        for home in self.shown_homes() {
            let key = self.lobby.open_key(&home);
            let Some(since) = self.lobby.chat_state(&key).and_then(Chat::waiting_since) else {
                continue;
            };
            let words = console::record::chat::waiting(now - since);
            changed |= self.chat.waited.get(&key) != Some(&words) && now - since >= ELAPSED_FROM;
            waited.insert(key, words);
        }
        if !waited.is_empty() {
            tx.wake_at(clock + 1.0);
        }
        self.chat.waited = waited;
        changed
    }

    /// A transcript shows another conversation than it showed (a press on a row, New chat, the
    /// first list, an archive, the side panel's opening): the thread that comes into view takes
    /// the place where it was scrolled, unless it was at its bottom, where a transcript opens.
    pub(crate) fn follow_place(&mut self, tx: &mut rune::Tx) {
        let main = self.chat_key();
        if main != self.chat.shown {
            self.chat.shown = main.clone();
            if let Some(key) = main {
                self.restore_place(&key, tx);
            }
        }
        let side = self.about_shown().map(|home| self.lobby.open_key(&home));
        if side != self.chat.shown_about {
            self.chat.shown_about = side.clone();
            if let Some(key) = side {
                self.restore_place(&key, tx);
            }
        }
    }

    /// The transcript of `key` takes the place where it was scrolled.
    fn restore_place(&mut self, key: &ChatKey, tx: &mut rune::Tx) {
        let place = self
            .chat
            .places
            .entry(key.clone())
            .or_insert_with(|| Live::new(0.0));
        let y = place.get();
        if !self.chat.at_bottom(key) {
            tx.scroll_to_y(transcript_of(key), y);
        }
    }
}
