//! The operator's files as the window's state: the open attach menu, the composer under a file
//! drag, and the presses of the attach menu, the File menu, a drop, the chips, the Documents
//! tab and the reader's Save a copy…. None of it is truth: each draft and each list is the
//! library's (`console::lobby`). Every press goes through it (`Lobby::attach_paths`,
//! `Lobby::attach_bytes`, `lobby::send_think`, `Lobby::confirm_remove`, `Lobby::save_copy`), and
//! a file is read, sent and written on a driver thread, never here. The file dialog and the
//! clipboard answer on a later frame, through Rune: a test answers them through the runtime.

use crate::route::Route;
use crate::state::{Dialog, State, file_name};
use console::DocumentState;
use console::attach::{Composer, Payload};
use console::chat_key::FileStore;
use console::lobby::{self, HomePage, LobbyEffect, RemoveConfirmation, is_operator_file};
use console::models::FileEntry;
use console::record::files::{self as words, NOTHING_TO_PASTE};
use console::record::panel::SidePanelTab;
use rune::{ClipboardContent, FileDialogOptions, Tx};
use std::path::PathBuf;

/// The attach press's menu and the drop's highlight.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AttachUi {
    /// The composer whose attach menu is open.
    pub menu: Option<Composer>,
    /// The composer that a drag with files is over now (S4, S5).
    pub drop_over: Option<Composer>,
}

impl State {
    /// The composer of the page: Home's on Home; the open chat's on the Chat page; on a session
    /// page the chat's while the Chat tab shows and its field has the focus, or on a record; else
    /// the thought composer of the live page. A drop on the page and the File menu attach to it.
    pub fn page_composer(&self) -> Option<Composer> {
        if self.route == Route::Home {
            return Some(Composer::Home);
        }
        if self.route == Route::Chat {
            let page = self.lobby.home_page();
            return page.key().map(|key| Composer::Chat(key.clone()));
        }
        let task = self.page_task()?;
        if let Some(chat) = self.chat_key() {
            let record = matches!(self.route, Route::Record(_));
            if record || self.chat.draft(&chat).focused {
                return Some(Composer::Chat(chat));
            }
        }
        (self.route == Route::Live).then_some(Composer::Thought(task))
    }

    /// Why the attach press, the drop and the remove buttons of `composer` are off now.
    pub fn attach_refusal(&self, composer: &Composer) -> Option<String> {
        self.lobby.attach_refusal(composer, self.session.snapshot())
    }

    /// Whether `composer` shows its attach press and its chips at all.
    pub fn attach_shown(&self, composer: &Composer) -> bool {
        self.lobby.attach_shown(composer, self.session.snapshot())
    }

    /// The attach press: its menu opens, or closes.
    pub fn toggle_attach_menu(&mut self, composer: Composer) {
        self.attach.menu = if self.attach.menu.as_ref() == Some(&composer) {
            None
        } else {
            Some(composer)
        };
    }

    /// Add a file…: the file dialog, one file for each press, then the file goes to the draft.
    pub fn add_file(&mut self, composer: Composer, tx: &mut Tx) {
        self.attach.menu = None;
        if let Some(why) = self.attach_refusal(&composer) {
            return self.toast("Files not attached".to_string(), Some(why), tx);
        }
        let options = FileDialogOptions {
            title: "Add a File".into(),
            ..Default::default()
        };
        tx.open_file(options, move |s: &mut State, result, tx| match result {
            Ok(Some(path)) => s.attach_paths(&composer, &[path], tx),
            Ok(None) => {}
            Err(error) => s.toast(
                "Add a file… is not available".to_string(),
                Some(error.to_string()),
                tx,
            ),
        });
    }

    /// Paste from clipboard: an image or the files on the clipboard become attachments. The
    /// clipboard is read off the main thread, and its answer comes on a later frame.
    pub fn paste_files(&mut self, composer: Composer, tx: &mut Tx) {
        self.attach.menu = None;
        if let Some(why) = self.attach_refusal(&composer) {
            return self.toast("Files not attached".to_string(), Some(why), tx);
        }
        tx.read_clipboard(move |s: &mut State, content: &ClipboardContent, tx| {
            s.pasted(&composer, content, tx)
        });
    }

    /// What the clipboard held: its files, else its image as `Pasted image <HH.MM.SS>.png`.
    pub(crate) fn pasted(&mut self, composer: &Composer, content: &ClipboardContent, tx: &mut Tx) {
        if !content.files().is_empty() {
            let files = content.files().to_vec();
            return self.attach_paths(composer, &files, tx);
        }
        let Some(image) = content.image() else {
            return self.toast(
                "Nothing pasted".to_string(),
                Some(NOTHING_TO_PASTE.to_string()),
                tx,
            );
        };
        let (now, offset) = self.now();
        let name = words::pasted_name(now, offset);
        let bytes = Payload(image.png().to_vec().into());
        let result = self
            .lobby
            .attach_bytes(composer, &name, bytes, self.session.snapshot());
        self.take_attach(result, tx);
    }

    /// Files from disk to `composer`'s draft, through the library.
    pub fn attach_paths(&mut self, composer: &Composer, paths: &[PathBuf], tx: &mut Tx) {
        let result = self
            .lobby
            .attach_paths(composer, paths, self.session.snapshot());
        self.take_attach(result, tx);
    }

    fn take_attach(&mut self, result: Result<Vec<LobbyEffect>, String>, tx: &mut Tx) {
        match result {
            Ok(effects) => self.run_lobby(effects),
            Err(why) => self.toast("Files not attached".to_string(), Some(why), tx),
        }
    }

    /// A drop of files on a composer, on the page or on Home (S3, S7): every file goes to the
    /// composer, and each refusal shows on its chip.
    pub fn drop_files(&mut self, composer: &Composer, paths: &[PathBuf], tx: &mut Tx) {
        self.attach.drop_over = None;
        self.attach_paths(composer, paths, tx);
    }

    /// A drag with files comes over the composer's target, or leaves it (S4, S5).
    pub fn drop_hover(&mut self, composer: &Composer, over: bool) {
        if over {
            self.attach.drop_over = Some(composer.clone());
        } else if self.attach.drop_over.as_ref() == Some(composer) {
            self.attach.drop_over = None;
        }
    }

    /// A chip's remove button. When the last chip goes, the focus returns to the field (S15). A
    /// file that the draft sent and that nothing names is removed from the session too (the
    /// library's rule): the operator's original stays on disk.
    pub fn remove_chip(&mut self, composer: &Composer, local: u64) {
        let effects = self
            .lobby
            .remove_draft_file(composer, local, self.session.snapshot());
        self.run_lobby(effects);
        let empty = self
            .lobby
            .draft(composer)
            .is_none_or(console::attach::AttachDraft::is_empty);
        if !empty {
            return;
        }
        match composer {
            Composer::Home => self.home.draft.focused = true,
            Composer::Thought(_) => self.think.focused = true,
            Composer::Chat(key) => self.chat.draft_mut(key).focused = true,
            Composer::Documents(_) | Composer::AemorphDocuments(_) => {}
        }
    }

    /// The thought composer's Send and Return: the thought with its files, through the library.
    pub fn send_think(&mut self, tx: &mut Tx) {
        self.session.draft = self.think.text.clone();
        let text = self.session.draft.clone();
        let step = lobby::send_think(&mut self.lobby, &mut self.session, &text);
        let press = console::Press::Think {
            text,
            decide: false,
            files: Vec::new(),
        };
        self.take(&press, step, tx);
    }

    /// A row of the Documents tab's Added group or a sent chip: the file opens in the panel's
    /// reader, its bytes asked through the lobby (S22, S82).
    pub fn open_added(&mut self, file: &FileEntry) {
        let Some(task) = self.page_task() else { return };
        self.page
            .panels
            .update(&task, |p| p.show(SidePanelTab::Documents));
        self.open_document(lobby::file_document(file));
    }

    /// The bytes of an operator's file for the reader: always the lobby's.
    pub(crate) fn ask_added(&mut self, task: &str, document: &console::ArtifactDocument) {
        let file = FileEntry {
            id: document.tip.clone(),
            name: document.path.clone(),
            ..FileEntry::default()
        };
        let effects = self.lobby.request_file(task, &file);
        self.run_lobby(effects);
    }

    /// A row's remove press: the confirmation opens, because it deletes the lobby's copy.
    pub fn ask_remove_file(&mut self, file: &FileEntry, tx: &mut Tx) {
        let Some(task) = self.page_task() else { return };
        match self.lobby.ask_remove(&task, file) {
            Ok(confirmation) => self.dialog = Dialog::RemoveFile(confirmation),
            Err(why) => self.toast("Not removed".to_string(), Some(why), tx),
        }
    }

    /// The removal's Confirm: `POST /files/remove` once, if the lobby still allows it.
    pub(crate) fn confirm_remove_file(&mut self, confirmation: RemoveConfirmation, tx: &mut Tx) {
        match self.lobby.confirm_remove(confirmation) {
            Ok(effects) => self.run_lobby(effects),
            Err(why) => self.toast("Not removed".to_string(), Some(why), tx),
        }
    }

    /// The reader's Save a copy…: the save dialog, then the bytes that the reader holds go to
    /// the chosen path on a driver thread (`Lobby::save_copy`). A failure shows its reason.
    pub fn save_copy(&mut self, tx: &mut Tx) {
        let Some(task) = self.page_task() else { return };
        let Some(document) = self.page.document(&task).cloned() else {
            return;
        };
        let DocumentState::Ready(bytes) = self.document_state(&task, &document) else {
            return self.toast(
                "No copy saved".to_string(),
                Some("The document is not read yet.".to_string()),
                tx,
            );
        };
        let options = FileDialogOptions {
            title: "Save a Copy".into(),
            file_name: Some(file_name(&document.path)),
            ..Default::default()
        };
        tx.save_file(options, move |s: &mut State, result, tx| match result {
            Ok(Some(path)) => {
                let effects = s.lobby.save_copy(&path, Payload(bytes));
                s.run_lobby(effects);
            }
            Ok(None) => {}
            Err(error) => s.toast(
                "Save a copy… is not available".to_string(),
                Some(error.to_string()),
                tx,
            ),
        });
    }

    /// The Documents tab opened: the session's list is read again.
    pub(crate) fn open_documents(&mut self) {
        let Some(task) = self.page_task() else { return };
        let open = !self.page.graph_shown(&task)
            && self.page.panel(&task).open() == Some(SidePanelTab::Documents);
        if open {
            let effects = self.lobby.open_files(&FileStore::session(&task));
            self.run_lobby(effects);
        }
    }

    /// After each pump: the page's list is read once (the sent chips have their names), and
    /// each outcome of a removal or a copy shows once as a toast.
    pub(crate) fn follow_files(&mut self, tx: &mut Tx) {
        if let Some(task) = self.page_task() {
            let effects = self.lobby.follow_files(&FileStore::session(&task));
            self.run_lobby(effects);
        }
        // The Chat page's chat: its own store, read once (a draft has no sent chip).
        if self.route == Route::Chat
            && let HomePage::Conversation(key) = self.lobby.home_page()
        {
            let effects = self.lobby.follow_files(&FileStore::of(&key));
            self.run_lobby(effects);
        }
        for notice in self.lobby.take_file_notices() {
            self.toast(notice.title, notice.line, tx);
        }
    }

    /// Whether the panel's reader shows an operator's file.
    pub fn reader_shows_added(&self, task: &str) -> bool {
        self.page.document(task).is_some_and(is_operator_file)
    }
}

#[cfg(test)]
#[path = "attach_tests.rs"]
mod tests;
