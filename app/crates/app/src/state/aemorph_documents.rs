//! The documents of an aemorph as the window's state (`console::lobby`, the documents of an
//! aemorph; `console::record::aemorph_documents`): the presses of the section `Documents` on the
//! aemorph page. Add document… opens the file dialog that the composers' attachments use, and
//! each chosen file goes to the library (`Lobby::attach_paths`), which reads and sends it on a
//! driver thread. A row's Remove opens the confirmation, and only its yes sends the removal
//! (`Lobby::confirm_remove_document`). A view calls no wire.

use crate::route::Route;
use crate::state::{Dialog, State};
use console::attach::Composer;
use console::lobby::DocumentRemoval;
use console::models::FileEntry;
use rune::Tx;

impl State {
    /// Add document…: the refusal line of the last add or removal goes, then the file dialog
    /// that the composers use. A refusal before the dialog shows as a toast.
    pub fn add_document(&mut self, id: &str, tx: &mut Tx) {
        self.lobby.clear_document_refusal(id);
        self.add_file(Composer::AemorphDocuments(id.to_string()), tx);
    }

    /// A row's Remove: the confirmation opens, because the removal cannot be taken back.
    pub fn ask_remove_document(&mut self, id: &str, file: &FileEntry, tx: &mut Tx) {
        match self.lobby.ask_remove_document(id, file) {
            Ok(removal) => self.dialog = Dialog::RemoveDocument(removal),
            Err(why) => self.toast("Not removed".to_string(), Some(why), tx),
        }
    }

    /// The confirmation's Remove: `POST /files/remove` once, if the lobby still allows it.
    pub(crate) fn confirm_remove_document(&mut self, removal: DocumentRemoval, tx: &mut Tx) {
        match self.lobby.confirm_remove_document(removal) {
            Ok(effects) => self.run_lobby(effects),
            Err(why) => self.toast("Not removed".to_string(), Some(why), tx),
        }
    }

    /// After an apply: the page of an aemorph that shows reads its documents once, when nothing
    /// read them yet (the page of a new aemorph shows with no press on its row).
    pub(crate) fn follow_aemorph_documents(&mut self) {
        if self.route != Route::Chat {
            return;
        }
        let effects = self.lobby.follow_documents();
        self.run_lobby(effects);
    }
}
