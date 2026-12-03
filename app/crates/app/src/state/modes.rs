//! The two modes as the window's state (`console::modes`): the mode that shows, Build's open item,
//! the Chat sidebar's search field, where Build's flow was scrolled, and the remembered state in
//! the settings folder's `modes` file. A change of mode changes the sidebar's list, the main page
//! and the composer's controls; the frame, the sidebar's foot and Settings stay (rule 8). Each
//! mode keeps its place: its open item, its scroll place and its unsent draft (rule 7). The
//! drafts need nothing here: each composer keeps its own text in the state whatever shows.

use crate::route::Route;
use crate::settings;
use crate::state::State;
use console::chat_key::ChatHome;
use console::lobby::HomePage;
use console::modes::{AppMode, BuildItem, Remembered};
use console::record::aemorph::Disclosure;
use rune::{Live, TextEdit, Tx};

/// The scroll view of the session page's flow, on the live page and on a record.
pub const FLOW: &str = "flow";

/// The modes' own state.
pub struct Modes {
    pub mode: AppMode,
    /// Build's open item: Home, the live page or a record. It shows again when Build comes back.
    pub build: Route,
    /// The Chat sidebar's search field: it filters the chats by title.
    pub search: TextEdit,
    /// Where Build's flow was scrolled, as its frames drew it (`El::on_scroll_offset`); a new
    /// Build item starts at the top.
    flow: Live<f32>,
    /// The remembered state as its file last kept it, or as the launch read it.
    written: Option<Remembered>,
    /// Why the file could not be written; one toast says it, once.
    write_error: Option<String>,
    told: bool,
}

impl Default for Modes {
    fn default() -> Modes {
        Modes {
            mode: AppMode::Build,
            build: Route::Live,
            search: TextEdit::new(""),
            flow: Live::new(0.0),
            written: None,
            write_error: None,
            told: false,
        }
    }
}

impl Modes {
    /// Where Build's flow was scrolled, for the view's watch.
    pub fn flow_place(&self) -> &Live<f32> {
        &self.flow
    }
}

/// Build's open item as the file keeps it.
pub fn build_item(route: &Route) -> BuildItem {
    match route {
        Route::Home => BuildItem::Home,
        Route::Record(task) => BuildItem::Record(task.clone()),
        _ => BuildItem::Live,
    }
}

/// The route of a remembered Build item.
pub fn build_route(item: &BuildItem) -> Route {
    match item {
        BuildItem::Home => Route::Home,
        BuildItem::Live => Route::Live,
        BuildItem::Record(task) => Route::Record(task.clone()),
    }
}

impl State {
    /// The mode that shows.
    pub fn mode(&self) -> AppMode {
        self.modes.mode
    }

    /// A route opens: the Chat page is Chat mode, a page of a session or Home is Build mode and
    /// Build's open item, and Settings keeps the mode.
    pub(crate) fn enter_route(&mut self, route: &Route) {
        match route {
            Route::Settings => {}
            Route::Chat => self.modes.mode = AppMode::Chat,
            build => {
                self.modes.mode = AppMode::Build;
                if self.modes.build != *build {
                    self.modes.build = build.clone();
                    self.modes.flow = Live::new(0.0);
                }
            }
        }
    }

    /// A segment of the switch, ⌘1 or ⌘2, or the View menu: the mode's page shows with its
    /// place. The mode that shows already changes nothing, except from Settings, where its page
    /// comes back. The popovers and menus of the mode that goes close.
    pub fn set_mode(&mut self, mode: AppMode, tx: &mut Tx) {
        if self.modes.mode == mode && self.route != Route::Settings {
            return;
        }
        self.close_mode_parts();
        // The transcript that shows next takes its place again, whichever it is.
        self.chat.shown = None;
        match mode {
            AppMode::Build => {
                let route = self.modes.build.clone();
                self.open(route);
                let y = self.modes.flow.get();
                if y > 0.0 {
                    tx.scroll_to_y(FLOW, y);
                }
            }
            AppMode::Chat => {
                self.open(Route::Chat);
                // A new chat takes the focus, as New chat gives it (rule 9).
                if let HomePage::Draft(key) = self.lobby.home_page() {
                    self.chat.draft_mut(&key).focused = true;
                }
            }
        }
        self.follow_place(tx);
        self.follow_modes(tx);
    }

    /// The popovers, menus and fields of the mode that goes: the Chat tab's list, a thread's
    /// menu, an aemorph's menu, Rename in place, the Search and Archived panels, the attach menu,
    /// More and Spend.
    fn close_mode_parts(&mut self) {
        self.close_thread_list();
        self.close_thread_menu();
        self.cancel_thread_rename();
        self.close_aemorph_menu();
        self.cancel_aemorph_rename();
        self.close_shell_panels();
        self.cancel_rename();
        self.close_row_menu();
        self.attach.menu = None;
        self.page.tool = None;
    }

    /// ⌘N and File ▸ New: New session in Build, New chat in Chat: in the aemorph of the
    /// selection when the Chat page shows its page or one of its chats (A6), else in the chat
    /// home.
    pub fn new_item(&mut self, tx: &mut Tx) {
        match (self.modes.mode, self.selected_aemorph()) {
            (AppMode::Build, _) => self.new_session(),
            (AppMode::Chat, Some(id)) => self.new_aemorph_chat(&id, tx),
            (AppMode::Chat, None) => self.new_home_chat(tx),
        }
    }

    /// The Chat sidebar's New chat and ⌘N in Chat: the Chat page with a new draft of the chat
    /// home, its composer focused (rule 9). Nothing is sent.
    pub fn new_home_chat(&mut self, tx: &mut Tx) {
        if self.route != Route::Chat {
            self.open(Route::Chat);
        }
        self.new_chat_in(&ChatHome::Home, tx);
        if let HomePage::Draft(key) = self.lobby.home_page() {
            self.chat.draft_mut(&key).focused = true;
        }
    }

    /// The remembered state now: the mode, Build's item, Chat's open chat of the chat home, and
    /// each aemorph whose chats show. A draft, a chat of an aemorph, an aemorph's page, and a
    /// chat home whose list has not landed keep the chat of before.
    pub fn remembered(&self) -> Remembered {
        let chat = match self.lobby.home_page() {
            HomePage::Conversation(key) if key.home == ChatHome::Home => Some(key.thread),
            _ => self.modes.written.as_ref().and_then(|r| r.chat.clone()),
        };
        Remembered {
            mode: self.modes.mode,
            build: build_item(&self.modes.build),
            chat,
            open: self.aemorphs.open.ids(),
        }
    }

    /// At launch: the remembered state from the settings folder. The mode's page opens, Build
    /// keeps its item, and the chat home opens its remembered chat at its first list when the
    /// list has it and it is not archived.
    pub(crate) fn restore_modes(&mut self, remembered: Remembered) {
        if let Some(thread) = remembered.chat.clone() {
            self.lobby.remember_thread(&ChatHome::Home, thread);
        }
        self.aemorphs.open = Disclosure::from_ids(&remembered.open);
        let build = build_route(&remembered.build);
        self.enter_route(&build);
        let route = match remembered.mode {
            AppMode::Build => build,
            AppMode::Chat => Route::Chat,
        };
        self.open(route);
        self.modes.written = Some(remembered);
    }

    /// After each change: the file keeps the remembered state when it changed. A write that
    /// fails is said once, as a toast, and is not tried again until the state changes.
    pub(crate) fn follow_modes(&mut self, tx: &mut Tx) {
        let now = self.remembered();
        if self.modes.written.as_ref() != Some(&now) {
            if let Some(folder) = self.shell.folder.clone()
                && let Err(error) = settings::write_modes(&folder, &now)
            {
                self.modes.write_error = Some(error.to_string());
            }
            self.modes.written = Some(now);
        }
        if !self.modes.told
            && let Some(why) = self.modes.write_error.clone()
        {
            self.modes.told = true;
            self.toast("The mode was not remembered".to_string(), Some(why), tx);
        }
    }
}

#[cfg(test)]
#[path = "modes_tests.rs"]
mod tests;
