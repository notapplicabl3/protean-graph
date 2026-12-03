//! The documents of an aemorph (F2.5, F3.1 to F3.3 and A10), with the
//! capability `aemorph_documents`: one store of the operator's files in the aemorph's folder,
//! which each chat of the aemorph reads. The four `/files` routes reach it by `aemorph` with no
//! `thread` (`FileStore::AemorphDocuments`).
//!
//! - The gate: the lobby serves aemorphs and lists `files` and `aemorph_documents`. Without it, no
//!   rule here shows a part or asks for a call.
//! - The read: each time the aemorph page opens (`Lobby::open_aemorph_page`), once when the page
//!   shows and nothing read it yet (a start), and again after each add and each removal.
//! - Add: the files go through the attach draft of `Composer::AemorphDocuments`, which reads them
//!   on a driver thread and refuses a file over a limit of the lobby's `GET /files` before its
//!   send. A file on its way is a row; a refused file leaves the draft at once, and its words
//!   are the section's one refusal line, so the list stays as it was. A file that the lobby kept
//!   joins the list at once, and the list is read again.
//! - Remove: a removal cannot be taken back, so it confirms first (`DocumentRemoval`); no call goes
//!   before the yes. A kept removal takes the row out at once; a refusal shows the lobby's words
//!   on the page. Either way the list is read again.
//! - An archived aemorph and an aemorph that updates still take an add and a removal.
//!
//! Every event goes through the lobby's one `apply`, and nothing here performs IO.

use super::super::{ChatPlace, FilesEffect, Lobby, LobbyEffect, LobbyPhase};
use crate::attach::{Composer, DraftEvent, FilePhase};
use crate::chat_key::FileStore;
use crate::models::files::{FILES_CAPABILITY, FileEntry};
use crate::record::aemorph_documents as words;
use crate::wire::BrainError;
use std::collections::HashMap;

/// The capability of the documents of an aemorph on the `/files` routes.
pub const AEMORPH_DOCUMENTS_CAPABILITY: &str = "aemorph_documents";

/// Why the presses of the section are off while no lobby answers.
const LOBBY_GONE: &str = "The lobby is gone. The documents return when it answers.";

/// A document's removal that waits for the operator's yes: it deletes the lobby's copy, and
/// nothing puts it back.
#[derive(Clone, Debug, PartialEq)]
pub struct DocumentRemoval {
    aemorph: String,
    id: String,
    pub name: String,
    pub title: String,
    pub message: String,
    pub confirm_label: String,
}

impl DocumentRemoval {
    pub fn aemorph(&self) -> &str {
        &self.aemorph
    }

    pub fn id(&self) -> &str {
        &self.id
    }
}

/// One row of the section `Documents`.
#[derive(Clone, Debug, PartialEq)]
pub enum DocumentRow {
    /// A document that the lobby keeps; `removing` while its removal is on its way.
    Kept { file: FileEntry, removing: bool },
    /// A file on its way to the lobby: read from disk, or sent.
    Adding { local: u64, name: String },
}

/// What the section `Documents` of an aemorph shows.
#[derive(Clone, Debug, PartialEq)]
pub struct DocumentsSection {
    /// The documents that the lobby keeps, oldest first, then the files on their way.
    pub rows: Vec<DocumentRow>,
    /// The head's count: the documents that the lobby keeps. `None` before the first list.
    pub count: Option<usize>,
    /// The one quiet line in place of the rows: the first read on its way, its failure, or the
    /// empty line.
    pub quiet: Option<String>,
    /// A later read failed: the rows of the last read stay, and this line says why.
    pub read_error: Option<String>,
    /// The newest refusal of an add or a removal: the composers' words with the lobby's numbers,
    /// or the lobby's own words.
    pub refusal: Option<String>,
    /// Why the add press is off; `None` when it works.
    pub add_refusal: Option<String>,
    /// Why each row's remove press is off; `None` when it works.
    pub remove_refusal: Option<String>,
}

/// The documents' part of the lobby's files.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Documents {
    removal: Option<DocumentRemoval>,
    /// Each aemorph's newest refusal of an add or a removal, until the next add press.
    refusals: HashMap<String, String>,
}

impl Lobby {
    /// Whether the lobby keeps documents for an aemorph: it serves aemorphs, and it lists
    /// `files` and `aemorph_documents`. A lobby that went away is judged by its last index.
    pub fn serves_documents(&self) -> bool {
        self.serves_aemorphs()
            && self.supports(FILES_CAPABILITY)
            && self.supports(AEMORPH_DOCUMENTS_CAPABILITY)
    }

    /// Why the presses of the section are off for a reason that is not a limit; `None` when
    /// they work. An archive mark and a keeper do not stop them.
    fn documents_off(&self) -> Option<String> {
        if !self.serves_documents() {
            return Some(words::NOT_SERVED.to_string());
        }
        (self.phase != LobbyPhase::Attached).then(|| LOBBY_GONE.to_string())
    }

    /// The section `Documents` of the aemorph `id`; `None` without the gate.
    pub fn documents_section(&self, id: &str) -> Option<DocumentsSection> {
        if !self.serves_documents() {
            return None;
        }
        let store = FileStore::AemorphDocuments(id.to_string());
        let composer = Composer::AemorphDocuments(id.to_string());
        let list = self.file_list(&store);
        let error = self.file_list_error(&store);
        let mut rows: Vec<DocumentRow> = list
            .map(|l| {
                l.files
                    .iter()
                    .map(|file| DocumentRow::Kept {
                        removing: self.is_removing(&store, &file.id),
                        file: file.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let adding = self.draft(&composer).into_iter().flat_map(|d| d.files());
        rows.extend(
            adding
                .filter(|f| f.is_loading())
                .map(|f| DocumentRow::Adding {
                    local: f.local,
                    name: f.name.clone(),
                }),
        );
        let quiet = match (list, error) {
            (None, Some(why)) => Some(words::read_failed(why)),
            (None, None) => Some(words::READING.to_string()),
            (Some(_), _) if rows.is_empty() => Some(words::EMPTY.to_string()),
            (Some(_), _) => None,
        };
        Some(DocumentsSection {
            count: list.map(|l| l.files.len()),
            read_error: error
                .filter(|_| list.is_some())
                .map(words::read_again_failed),
            refusal: self.files.documents.refusals.get(id).cloned(),
            add_refusal: self.attach_refusal(&composer, None),
            remove_refusal: self.documents_off(),
            rows,
            quiet,
        })
    }

    /// The aemorph page of `id` opened: its documents are read, unless a read is on its way.
    /// Nothing without the gate.
    pub(in crate::lobby) fn open_documents(&mut self, id: &str) -> Vec<LobbyEffect> {
        if !self.serves_documents() {
            return Vec::new();
        }
        self.open_files(&FileStore::AemorphDocuments(id.to_string()))
    }

    /// The page of an aemorph shows (also after a start, which opens no page by a press): its
    /// documents are read once, when nothing read them yet.
    pub fn follow_documents(&mut self) -> Vec<LobbyEffect> {
        match self.chat_place() {
            ChatPlace::Page(id) if self.serves_documents() => {
                self.follow_files(&FileStore::AemorphDocuments(id))
            }
            _ => Vec::new(),
        }
    }

    /// The add press: the refusal line of the last add or removal goes. The file dialog follows.
    pub fn clear_document_refusal(&mut self, id: &str) {
        self.files.documents.refusals.remove(id);
    }

    /// A row's remove press: the confirmation, because the removal cannot be taken back.
    pub fn ask_remove_document(
        &mut self,
        id: &str,
        file: &FileEntry,
    ) -> Result<DocumentRemoval, String> {
        if let Some(why) = self.documents_off() {
            return Err(why);
        }
        let store = FileStore::AemorphDocuments(id.to_string());
        if self.is_removing(&store, &file.id) {
            return Err(words::already_removing(&file.name));
        }
        let removal = DocumentRemoval {
            aemorph: id.to_string(),
            id: file.id.clone(),
            name: file.name.clone(),
            title: words::confirm_title(&file.name),
            message: words::confirm_message(&file.name, &self.aemorph_name(id)),
            confirm_label: words::CONFIRM.to_string(),
        };
        self.files.documents.removal = Some(removal.clone());
        Ok(removal)
    }

    /// The removal that waits for the operator's yes.
    pub fn document_removal(&self) -> Option<&DocumentRemoval> {
        self.files.documents.removal.as_ref()
    }

    /// The operator's yes: `POST /files/remove` with `aemorph` and `id` goes once, if the lobby
    /// still allows it.
    pub fn confirm_remove_document(
        &mut self,
        removal: DocumentRemoval,
    ) -> Result<Vec<LobbyEffect>, String> {
        if self.files.documents.removal.as_ref() != Some(&removal) {
            return Err("that confirmation is no longer open".to_string());
        }
        self.files.documents.removal = None;
        if let Some(why) = self.documents_off() {
            return Err(why);
        }
        let store = FileStore::AemorphDocuments(removal.aemorph);
        if self.is_removing(&store, &removal.id) {
            return Err(words::already_removing(&removal.name));
        }
        self.files
            .removing
            .insert((store.clone(), removal.id.clone()));
        Ok(vec![LobbyEffect::Files(FilesEffect::Remove {
            store,
            id: removal.id,
        })])
    }

    /// The operator's no: nothing is sent.
    pub fn cancel_remove_document(&mut self) {
        self.files.documents.removal = None;
    }

    /// After each event of the draft of the documents of `id`: a refused file leaves the draft,
    /// and its words are the section's refusal line, so the list stays as it was.
    pub(super) fn settle_documents(&mut self, id: &str) {
        let composer = Composer::AemorphDocuments(id.to_string());
        let Some(draft) = self.files.drafts.get_mut(&composer) else {
            return;
        };
        let refused: Vec<(u64, String)> = draft
            .files()
            .iter()
            .filter_map(|f| match &f.phase {
                FilePhase::Refused(why) => Some((f.local, why.clone())),
                _ => None,
            })
            .collect();
        for (local, _) in &refused {
            draft.apply(DraftEvent::Remove { local: *local }, None);
        }
        if let Some((_, why)) = refused.into_iter().last() {
            self.files.documents.refusals.insert(id.to_string(), why);
        }
    }

    /// The lobby kept a document of `store`: it joins the list at once, before the read again
    /// lands, so its row does not go and come back.
    pub(super) fn document_kept(&mut self, store: &FileStore, file: &FileEntry) {
        let Some(list) = self.files.lists.get_mut(store) else {
            return;
        };
        let Some(index) = list.index.as_mut() else {
            return;
        };
        if index.file(&file.id).is_none() {
            index.files.push(file.clone());
            index.bytes = index.bytes.saturating_add(file.bytes);
        }
    }

    /// The read again after a change that this app made to the list at once. When no read can
    /// go (no lobby answers), a read on its way is older than the change: its answer is dropped,
    /// so it never puts a removed row back and never drops a kept row.
    pub(super) fn read_changed_documents(&mut self, store: &FileStore) -> Vec<LobbyEffect> {
        let effects = self.read_files(store);
        if effects.is_empty()
            && let Some(list) = self.files.lists.get_mut(store)
        {
            list.asked = None;
        }
        effects
    }

    /// The answer of a removal of a document of the aemorph `id`: a kept removal takes the row
    /// out at once; a refusal shows the lobby's words on the page, and no notice. The list is
    /// read again.
    pub(super) fn document_removed(
        &mut self,
        id: &str,
        store: &FileStore,
        file: &str,
        result: Result<(), BrainError>,
    ) -> Vec<LobbyEffect> {
        match result {
            Ok(()) => {
                let index = self
                    .files
                    .lists
                    .get_mut(store)
                    .and_then(|l| l.index.as_mut());
                if let Some(index) = index
                    && let Some(at) = index.files.iter().position(|f| f.id == file)
                {
                    let gone = index.files.remove(at);
                    index.bytes = index.bytes.saturating_sub(gone.bytes);
                }
                self.read_changed_documents(store)
            }
            Err(error) => {
                let line = match error {
                    BrainError::Refused { error, .. } => error,
                    other => other.to_string(),
                };
                self.files.documents.refusals.insert(id.to_string(), line);
                self.read_files(store)
            }
        }
    }
}

#[cfg(test)]
#[path = "lobby_aemorph_documents_tests.rs"]
mod tests;
