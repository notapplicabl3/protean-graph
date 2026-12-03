//! The sidebar's title, pin and archive presses (`console::lobby::meta`): the open row menu
//! (under a row's More button, or at the point of a secondary press), Rename in place (the row's
//! title as a field with the title selected), the Archived panel, and Undo on the notice
//! "Session archived". Every press goes through `Lobby::meta_press`; a view calls no wire.

use crate::state::State;
use console::lobby::{LobbyStep, MetaItem, MetaPress};
use rune::{PointerPress, TextEdit, Tx};

/// A row's open menu: its session, and the point of a secondary press (`None`: under More).
#[derive(Clone, Debug, PartialEq)]
pub struct RowMenu {
    pub task: String,
    pub at: Option<PointerPress>,
}

/// The sidebar's rows: the open menu, Rename in place, the Archived panel.
#[derive(Default)]
pub struct Rows {
    pub menu: Option<RowMenu>,
    /// The session whose title is a field now.
    pub renaming: Option<String>,
    /// The title field of Rename in place.
    pub rename: TextEdit,
    pub archived_open: bool,
}

impl State {
    /// More on a row: its menu opens under the button, or closes.
    pub fn toggle_row_menu(&mut self, task: &str) {
        let open = self
            .shell
            .rows
            .menu
            .as_ref()
            .is_some_and(|m| m.task == task);
        self.close_row_menu();
        if !open && !self.lobby.meta_items(task).is_empty() {
            self.shell.rows.menu = Some(RowMenu {
                task: task.to_string(),
                at: None,
            });
        }
    }

    /// A secondary press on a row (Control-click, the Menu key, Shift-F10): its menu at the
    /// point. Nothing without `meta`.
    pub fn open_row_menu(&mut self, task: &str, at: PointerPress) {
        self.close_row_menu();
        if !self.lobby.meta_items(task).is_empty() {
            self.shell.rows.menu = Some(RowMenu {
                task: task.to_string(),
                at: Some(at),
            });
        }
    }

    /// The menu's close: Escape, a press outside, an item.
    pub fn close_row_menu(&mut self) {
        self.shell.rows.menu = None;
    }

    /// An item of a row's menu or of the File menu: Rename opens the field, the others go.
    pub fn meta_item(&mut self, task: &str, item: MetaItem, tx: &mut Tx) {
        self.close_row_menu();
        match item.press() {
            None => self.start_rename(task),
            Some(press) => self.meta_press(task, press, tx),
        }
    }

    /// One press through the library; a refusal before the send is a toast.
    pub fn meta_press(&mut self, task: &str, press: MetaPress, tx: &mut Tx) {
        let words = press.words();
        match self.lobby.meta_press(task, press) {
            LobbyStep::Sent { effects, .. } => self.run_lobby(effects),
            LobbyStep::NotSent(why) => self.toast(format!("{words} not sent"), Some(why), tx),
        }
    }

    /// Rename (S68): the row's title becomes a field with the title selected and the caret at
    /// its end. The Search and Archived panels close.
    pub fn start_rename(&mut self, task: &str) {
        let Some(title) = self
            .lobby
            .index()
            .and_then(|i| i.sessions.iter().find(|s| s.task == task))
            .map(|s| self.lobby.title_of(s))
        else {
            return;
        };
        self.close_shell_panels();
        self.shell.rows.archived_open = false;
        let mut field = TextEdit::new(title);
        // The selection runs from the start to the caret, which stays at the end.
        field.anchor = 0;
        field.focused = true;
        self.shell.rows.rename = field;
        self.shell.rows.renaming = Some(task.to_string());
    }

    /// Return in the field: the new title goes, and the field closes. A title that shows
    /// already sends nothing; a refusal keeps the field open and says why.
    pub fn commit_rename(&mut self, tx: &mut Tx) {
        let Some(task) = self.shell.rows.renaming.clone() else {
            return;
        };
        let text = self.shell.rows.rename.text.clone();
        let press = MetaPress::Rename(text.clone());
        if self.lobby.renames(&task, &text) {
            if let Some(why) = self.lobby.meta_refusal(&task, &press) {
                return self.toast("Rename not sent".to_string(), Some(why), tx);
            }
            self.meta_press(&task, press, tx);
        }
        self.cancel_rename();
    }

    /// Escape in the field: nothing is sent, and the field closes. Focus goes back to the
    /// sidebar's list (the kit's field returns it there).
    pub fn cancel_rename(&mut self) {
        self.shell.rows.renaming = None;
        self.shell.rows.rename = TextEdit::new("");
    }

    /// The Archived row: the panel of the archived sessions opens under it, or closes.
    pub fn toggle_archived(&mut self) {
        let open = !self.shell.rows.archived_open;
        self.close_shell_panels();
        self.shell.rows.archived_open = open;
    }

    /// A row of the Archived panel: its session's page, and the panel closes.
    pub fn open_archived(&mut self, task: &str, live: bool) {
        self.shell.rows.archived_open = false;
        self.open_row(task, live);
    }

    /// Undo on the notice "Session archived": one Unarchive of its session.
    pub fn undo_archive(&mut self, tx: &mut Tx) {
        match self.lobby.undo_archive() {
            LobbyStep::Sent { effects, .. } => self.run_lobby(effects),
            LobbyStep::NotSent(why) => self.toast("Undo not sent".to_string(), Some(why), tx),
        }
    }

    /// The notice's close: Undo is gone.
    pub fn dismiss_archived(&mut self) {
        self.lobby.dismiss_archived();
    }

    /// After an apply: each answer that changed nothing, once, as a toast in the lobby's
    /// words. A menu or a field whose session left the list closes.
    pub(crate) fn follow_meta(&mut self, tx: &mut Tx) {
        for notice in self.lobby.take_meta_notices() {
            self.toast(notice.title, notice.line, tx);
        }
        let rows = &self.shell.rows;
        let menu_gone = rows
            .menu
            .as_ref()
            .is_some_and(|m| self.lobby.meta_items(&m.task).is_empty());
        let field_gone = rows
            .renaming
            .as_ref()
            .is_some_and(|t| !self.lobby.meta_items(t).contains(&MetaItem::Rename));
        if menu_gone {
            self.close_row_menu();
        }
        if field_gone {
            self.cancel_rename();
        }
    }
}
