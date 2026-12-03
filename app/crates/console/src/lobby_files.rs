//! The operator's files through the lobby: the limits of `GET /files`, each session's list, one
//! attach draft for
//! each composer (`crate::attach`), the removal with its confirmation, a file's bytes for the
//! reader, and Save a copy. Every event goes through the lobby's one `apply`, and nothing here
//! performs IO. Nothing shows, and no press works, unless the lobby lists `files`; a thought's
//! files also need `files` in the session's own capabilities.
//!
//! Each list and each removal is keyed by its `FileStore`: a session's store, which its threads
//! share, or the own store of one thread of the chat home (with `chat_home`). A store's list is
//! read when the Documents tab opens, once when its page shows, and after each upload and each
//! removal. The read replaces the list whole: the app owns no truth.

use super::threads::CHAT_HOME_CAPABILITY;
use super::{CHAT_STREAM_CAPABILITY, ChatRefusal, Lobby, LobbyEffect, LobbyPhase};
use crate::attach::{
    AttachDraft, Composer, DraftEffect, DraftEvent, FilePhase, Payload, ReadFailure, Room,
};
use crate::chat_key::{ChatKey, FileStore};
use crate::controls::PressId;
use crate::document::ArtifactDocument;
use crate::models::Snapshot;
use crate::models::files::{FILES_CAPABILITY, FileEntry, FileIndex, FileLimits};
use crate::reads::{DocumentKey, Generation};
use crate::record::files::{self as words, Capacity, SentChip};
use crate::wire::BrainError;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[path = "lobby_files_think.rs"]
mod think;
pub use think::{follow_attach, send_think};

#[path = "lobby_aemorph_documents.rs"]
mod documents;
pub use documents::{AEMORPH_DOCUMENTS_CAPABILITY, DocumentRemoval, DocumentRow, DocumentsSection};

/// The branch of an operator's file as a reader's document: no git branch can hold a `:`, so it
/// never names a branch of the session. The path is the file's name, the tip its id.
pub const FILES_BRANCH: &str = ":added";

/// What the lobby driver reports for the files.
#[derive(Clone, Debug, PartialEq)]
pub enum FilesEvent {
    /// The answer to `List`.
    Listed {
        store: Option<FileStore>,
        ticket: u64,
        result: Result<FileIndex, BrainError>,
    },
    /// The answer to `Read`.
    Read {
        composer: Composer,
        local: u64,
        result: Result<Payload, ReadFailure>,
    },
    /// The answer to `Upload`.
    Uploaded {
        composer: Composer,
        local: u64,
        result: Result<FileEntry, BrainError>,
    },
    /// The answer to `Remove`.
    Removed {
        store: FileStore,
        id: String,
        result: Result<(), BrainError>,
    },
    /// The answer to `Save`.
    Saved {
        path: PathBuf,
        result: Result<(), String>,
    },
}

/// The IO that the files ask for.
#[derive(Clone, Debug, PartialEq)]
pub enum FilesEffect {
    /// `GET /files?task=`, or `?thread=` for a thread of the chat home; with no store, the
    /// limits only.
    List {
        store: Option<FileStore>,
        ticket: u64,
    },
    /// Read a file from disk: at most `limit` bytes, and one more.
    Read {
        composer: Composer,
        local: u64,
        path: PathBuf,
        limit: u64,
    },
    /// `POST /files?task=&name=` (or `?thread=&name=`), to the composer's store or to the
    /// staging area.
    Upload {
        composer: Composer,
        local: u64,
        name: String,
        bytes: Payload,
    },
    /// `POST /files/remove`: `Lobby::confirm_remove` asks for it, and a draft for its own copy.
    Remove { store: FileStore, id: String },
    /// `GET /files/content?task=&id=`: the bytes for the reader. Its answer is a `Document`.
    Content {
        key: DocumentKey,
        generation: Generation,
    },
    /// Writes a reader's bytes to the path that the save dialog gave.
    Save { path: PathBuf, bytes: Payload },
}

/// What the operator must confirm before a removal goes: it deletes the lobby's copy.
#[derive(Clone, Debug, PartialEq)]
pub struct RemoveConfirmation {
    task: String,
    id: String,
    pub title: String,
    pub message: String,
    pub confirm_label: String,
}

impl RemoveConfirmation {
    pub fn task(&self) -> &str {
        &self.task
    }

    pub fn id(&self) -> &str {
        &self.id
    }
}

/// One outcome for a toast: a removal that failed, a copy saved or not.
#[derive(Clone, Debug, PartialEq)]
pub struct FilesNotice {
    pub title: String,
    pub line: Option<String>,
}

/// One store's list as the lobby last gave it.
#[derive(Clone, Debug, Default, PartialEq)]
struct StoreFiles {
    index: Option<FileIndex>,
    read_error: Option<String>,
    /// The read on its way: an older read that lands after it is dropped.
    asked: Option<u64>,
}

/// The files' part of the lobby.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Files {
    limits: Option<FileLimits>,
    limits_asked: Option<u64>,
    lists: HashMap<FileStore, StoreFiles>,
    drafts: HashMap<Composer, AttachDraft>,
    /// The composers whose draft went with a chat that moved, and the composer that has it now:
    /// the answer of a file of the draft that was on its way finds it there.
    moved: HashMap<Composer, Composer>,
    removing: HashSet<(FileStore, String)>,
    confirmation: Option<RemoveConfirmation>,
    notices: Vec<FilesNotice>,
    /// The documents of an aemorph: the removal that waits, the refusal lines.
    documents: documents::Documents,
}

/// An operator's file as a reader's document, by the path that a session's document takes.
pub fn file_document(file: &FileEntry) -> ArtifactDocument {
    ArtifactDocument {
        branch: FILES_BRANCH.to_string(),
        path: file.name.clone(),
        tip: file.id.clone(),
    }
}

/// The document is an operator's file, not a branch's.
pub fn is_operator_file(document: &ArtifactDocument) -> bool {
    document.branch == FILES_BRANCH
}

impl Lobby {
    /// The limits of the latest `GET /files` answer; `None` before one landed.
    pub fn file_limits(&self) -> Option<FileLimits> {
        self.files.limits
    }

    /// The store's files as the lobby last listed them.
    pub fn file_list(&self, store: &FileStore) -> Option<&FileIndex> {
        self.files.lists.get(store)?.index.as_ref()
    }

    /// Why the latest read of the store's list failed; cleared by the next one that lands.
    pub fn file_list_error(&self, store: &FileStore) -> Option<&str> {
        self.files.lists.get(store)?.read_error.as_deref()
    }

    /// The capacity line of the store's files (S85), once the list and the limits are known.
    pub fn file_capacity(&self, store: &FileStore) -> Option<Capacity> {
        Some(Capacity::of(self.file_list(store)?, self.files.limits?))
    }

    /// The draft of a composer, once a file was added to it.
    pub fn draft(&self, composer: &Composer) -> Option<&AttachDraft> {
        self.files.drafts.get(composer)
    }

    /// The chat `from` moved to `to` (a start of an aemorph from it): the draft of its composer,
    /// the chips that were not sent yet, goes with it, and the old key has none.
    pub(super) fn move_draft(&mut self, from: &ChatKey, to: &ChatKey) {
        let (old, new) = (Composer::Chat(from.clone()), Composer::Chat(to.clone()));
        if let Some(draft) = self.files.drafts.remove(&old) {
            self.files.drafts.insert(new.clone(), draft);
        }
        self.files.moved.insert(old, new);
    }

    /// Whether the composer shows its attach press and its draft at all: the lobby lists
    /// `files`; for a thought the session's console does too; for the chat the lobby also lists
    /// `chat_stream`, because only then does its `POST /chat` read `files`, and for a thread of
    /// the chat home `chat_home`, because only then do the file routes take a `thread`.
    pub fn attach_shown(&self, composer: &Composer, session: Option<&Snapshot>) -> bool {
        self.supports(FILES_CAPABILITY)
            && match composer {
                Composer::Thought(task) => {
                    session.is_some_and(|s| s.task == *task && s.supports(FILES_CAPABILITY))
                }
                Composer::Chat(key) => self.chat_takes_files(key),
                Composer::AemorphDocuments(_) => self.serves_documents(),
                _ => true,
            }
    }

    /// The lobby takes files with a question in the conversation `key`. A question chat takes
    /// none: its seat reads the files of its chat.
    fn chat_takes_files(&self, key: &ChatKey) -> bool {
        self.supports(CHAT_STREAM_CAPABILITY)
            && key.home.about_chat().is_none()
            && (key.task().is_some() || self.supports(CHAT_HOME_CAPABILITY))
    }

    /// Why the attach press, the drop and the remove buttons of a composer are off now; `None`
    /// when they work. A closed chat composer turns them off too (S23).
    pub fn attach_refusal(
        &self,
        composer: &Composer,
        session: Option<&Snapshot>,
    ) -> Option<String> {
        if !self.supports(FILES_CAPABILITY) {
            return Some("This brain does not take files.".to_string());
        }
        if self.phase != LobbyPhase::Attached {
            return Some("The lobby is gone. Files return when it answers.".to_string());
        }
        match composer {
            Composer::Thought(task) => {
                let serves = session
                    .is_some_and(|s| s.task == *task && s.live && s.supports(FILES_CAPABILITY));
                if !serves {
                    return Some("This session's brain does not take files.".to_string());
                }
            }
            Composer::Chat(key) => {
                if !self.chat_takes_files(key) {
                    return Some("This brain's chat does not take files.".to_string());
                }
                if let Some(why) = self.composer_refusal(key).filter(ChatRefusal::closes) {
                    return Some(why.words());
                }
            }
            Composer::AemorphDocuments(_) if !self.serves_documents() => {
                return Some(crate::record::aemorph_documents::NOT_SERVED.to_string());
            }
            _ => {}
        }
        self.files
            .limits
            .is_none()
            .then(|| words::NO_LIMITS.to_string())
    }

    /// Why the composer's send is refused for its files (S12); `None` when they allow it.
    pub fn draft_refusal(&self, composer: &Composer) -> Option<&'static str> {
        self.draft(composer).and_then(AttachDraft::send_refusal)
    }

    /// The ids of the composer's attached files, for its send.
    pub fn draft_ids(&self, composer: &Composer) -> Vec<String> {
        self.draft(composer)
            .map(AttachDraft::ids)
            .unwrap_or_default()
    }

    /// Files from disk (the dialog, a drop, files on the clipboard): each one is read and sent
    /// on a driver thread. A refusal sends nothing.
    pub fn attach_paths(
        &mut self,
        composer: &Composer,
        paths: &[PathBuf],
        session: Option<&Snapshot>,
    ) -> Result<Vec<LobbyEffect>, String> {
        if let Some(why) = self.attach_refusal(composer, session) {
            return Err(why);
        }
        let mut effects = Vec::new();
        for path in paths {
            effects.extend(self.draft_apply(composer, DraftEvent::AddPath(path.clone())));
        }
        Ok(effects)
    }

    /// Bytes with their name (an image on the clipboard): checked, then sent.
    pub fn attach_bytes(
        &mut self,
        composer: &Composer,
        name: &str,
        bytes: Payload,
        session: Option<&Snapshot>,
    ) -> Result<Vec<LobbyEffect>, String> {
        if let Some(why) = self.attach_refusal(composer, session) {
            return Err(why);
        }
        let name = name.to_string();
        Ok(self.draft_apply(composer, DraftEvent::AddBytes { name, bytes }))
    }

    /// A chip's remove button: the file leaves the draft. When the draft itself sent the file to
    /// the session and no thought and no chat turn names it, the lobby removes its copy too, with
    /// no confirmation: the original stays on the operator's disk. A file that a thought or a turn
    /// names, or may name, stays in the session's list. A staged file on Home has no remove
    /// route: it leaves the draft only, and the lobby removes the staged copy after 24 hours.
    pub fn remove_draft_file(
        &mut self,
        composer: &Composer,
        local: u64,
        session: Option<&Snapshot>,
    ) -> Vec<LobbyEffect> {
        let store = match composer {
            Composer::Thought(_) | Composer::Chat(_) => composer.store(),
            Composer::Home | Composer::Documents(_) | Composer::AemorphDocuments(_) => None,
        };
        let copy = store.and_then(|store| {
            let file = self.draft(composer)?.sent_copy(local)?;
            Some((store, file.id.clone()))
        });
        self.draft_apply(composer, DraftEvent::Remove { local });
        let Some((store, id)) = copy else {
            return Vec::new();
        };
        let removes = self.file_named(composer, &id, session) == Some(false)
            && self.phase == LobbyPhase::Attached
            && self.supports(FILES_CAPABILITY)
            && !self.is_removing(&store, &id);
        if !removes {
            return Vec::new();
        }
        self.files.removing.insert((store.clone(), id.clone()));
        vec![LobbyEffect::Files(FilesEffect::Remove { store, id })]
    }

    /// Whether a thought or a chat turn of the composer's store names the file `id`; `None`
    /// when the app cannot know: a thought's draft needs the session's snapshot (the live one,
    /// or its record), a chat's draft the transcript of its own thread as last read. The turns of
    /// every conversation of the store that the app read count: a session's threads share its
    /// files, and a thread of the chat home has its own. A new thread of the chat home has no
    /// turn that can name a file.
    fn file_named(
        &self,
        composer: &Composer,
        id: &str,
        session: Option<&Snapshot>,
    ) -> Option<bool> {
        let store = composer.store()?;
        let snapshot = store.task().and_then(|task| {
            session
                .filter(|s| s.task == task)
                .or_else(|| self.record(task)?.as_ref().ok())
        });
        let known = match (composer, &store) {
            (Composer::Thought(_), _) => snapshot.is_some(),
            (Composer::Chat(key), FileStore::Thread(_) | FileStore::Aemorph(..))
                if self.is_new_thread(key) =>
            {
                true
            }
            (Composer::Chat(key), _) => self.chat_state(key).and_then(super::Chat::log).is_some(),
            (_, FileStore::Session(task)) => self
                .chat_state(&ChatKey::main(task))
                .and_then(super::Chat::log)
                .is_some(),
            (_, FileStore::Thread(_) | FileStore::Aemorph(..) | FileStore::AemorphDocuments(_)) => {
                false
            }
        };
        if !known {
            return None;
        }
        let names = |files: &[String]| files.iter().any(|f| f == id);
        let thought = snapshot.is_some_and(|s| {
            s.thoughts.iter().any(|t| names(&t.files))
                || s.thought.as_ref().is_some_and(|t| names(&t.files))
        });
        let turn = self
            .chats
            .iter()
            .filter(|(key, _)| FileStore::of(key) == store)
            .filter_map(|(_, chat)| chat.log())
            .any(|log| log.turns.iter().any(|t| names(&t.files)));
        Some(thought || turn)
    }

    /// The Documents tab opened on the store (or a page that shows its files): its list is read,
    /// while a lobby that lists `files` answers. A read on its way is not asked again.
    pub fn open_files(&mut self, store: &FileStore) -> Vec<LobbyEffect> {
        if self
            .files
            .lists
            .get(store)
            .is_some_and(|l| l.asked.is_some())
        {
            return Vec::new();
        }
        self.read_files(store)
    }

    /// The page of the store shows: its list is read once, when nothing read it yet, so the sent
    /// chips have their names.
    pub fn follow_files(&mut self, store: &FileStore) -> Vec<LobbyEffect> {
        let read = self
            .files
            .lists
            .get(store)
            .is_some_and(|l| l.index.is_some() || l.read_error.is_some() || l.asked.is_some());
        if read {
            return Vec::new();
        }
        self.read_files(store)
    }

    /// The chips of a sent thought or chat turn of the store, joined with its list (S21).
    pub fn sent_chips(&self, store: &FileStore, ids: &[String]) -> Vec<SentChip> {
        words::sent_chips(ids, self.file_list(store))
    }

    /// A file row's remove press: it confirms first, because it deletes the lobby's copy.
    pub fn ask_remove(
        &mut self,
        task: &str,
        file: &FileEntry,
    ) -> Result<RemoveConfirmation, String> {
        if let Some(why) = self.attach_refusal(&Composer::Documents(task.to_string()), None) {
            return Err(why);
        }
        if self.is_removing(&FileStore::session(task), &file.id) {
            return Err(format!("{} is already being removed", file.name));
        }
        let confirmation = RemoveConfirmation {
            task: task.to_string(),
            id: file.id.clone(),
            title: format!("Remove {}?", file.name),
            message: "The lobby deletes its copy of the file. A thought that named it keeps \
                      its place and shows the file as removed. You cannot undo this."
                .to_string(),
            confirm_label: "Remove".to_string(),
        };
        self.files.confirmation = Some(confirmation.clone());
        Ok(confirmation)
    }

    /// The removal that waits for the operator.
    pub fn remove_confirmation(&self) -> Option<&RemoveConfirmation> {
        self.files.confirmation.as_ref()
    }

    /// The operator confirmed: `POST /files/remove` goes once, if the lobby still allows it.
    pub fn confirm_remove(
        &mut self,
        confirmation: RemoveConfirmation,
    ) -> Result<Vec<LobbyEffect>, String> {
        if self.files.confirmation.as_ref() != Some(&confirmation) {
            return Err("that confirmation is no longer open".to_string());
        }
        self.files.confirmation = None;
        let composer = Composer::Documents(confirmation.task.clone());
        if let Some(why) = self.attach_refusal(&composer, None) {
            return Err(why);
        }
        let (store, id) = (FileStore::Session(confirmation.task), confirmation.id);
        self.files.removing.insert((store.clone(), id.clone()));
        Ok(vec![LobbyEffect::Files(FilesEffect::Remove { store, id })])
    }

    /// Closes the open removal. Nothing is sent.
    pub fn cancel_remove(&mut self) {
        self.files.confirmation = None;
    }

    /// A removal of this file of the store waits for its answer.
    pub fn is_removing(&self, store: &FileStore, id: &str) -> bool {
        self.files
            .removing
            .contains(&(store.clone(), id.to_string()))
    }

    /// Asks for one file's bytes for the reader, by the path of a session's document: the same
    /// cache, its guard and its answer. With no lobby attached it fails at once.
    pub fn request_file(&mut self, task: &str, file: &FileEntry) -> Vec<LobbyEffect> {
        let key = DocumentKey::new(task, &file_document(file));
        if self.phase != LobbyPhase::Attached {
            if !self.documents.state(&key).is_kept() {
                self.documents.fail(&key, "no lobby is attached");
            }
            return Vec::new();
        }
        match self.documents.begin(&key) {
            Some(generation) => vec![LobbyEffect::Files(FilesEffect::Content { key, generation })],
            None => Vec::new(),
        }
    }

    /// Save a copy…: the bytes that the reader holds go to `path`, on a driver thread.
    pub fn save_copy(&mut self, path: &Path, bytes: Payload) -> Vec<LobbyEffect> {
        vec![LobbyEffect::Files(FilesEffect::Save {
            path: path.to_path_buf(),
            bytes,
        })]
    }

    /// The outcomes for a toast since the last call: each shows once.
    pub fn take_file_notices(&mut self) -> Vec<FilesNotice> {
        std::mem::take(&mut self.files.notices)
    }

    /// The index lists `files` and no limits are known: `GET /files` with no task, once.
    pub(super) fn follow_limits(&mut self) -> Vec<LobbyEffect> {
        let wanted = self.files.limits.is_none() && self.files.limits_asked.is_none();
        if !wanted || self.phase != LobbyPhase::Attached || !self.supports(FILES_CAPABILITY) {
            return Vec::new();
        }
        self.presses += 1;
        self.files.limits_asked = Some(self.presses);
        vec![LobbyEffect::Files(FilesEffect::List {
            store: None,
            ticket: self.presses,
        })]
    }

    fn read_files(&mut self, store: &FileStore) -> Vec<LobbyEffect> {
        let home = store.thread().is_some() && !self.supports(CHAT_HOME_CAPABILITY);
        let documents = matches!(store, FileStore::AemorphDocuments(_)) && !self.serves_documents();
        let off = self.phase != LobbyPhase::Attached || !self.supports(FILES_CAPABILITY);
        if off || home || documents {
            return Vec::new();
        }
        self.presses += 1;
        let ticket = self.presses;
        self.files.lists.entry(store.clone()).or_default().asked = Some(ticket);
        vec![LobbyEffect::Files(FilesEffect::List {
            store: Some(store.clone()),
            ticket,
        })]
    }

    /// What the composer's store holds beside its draft, with the limits: the listed files, and
    /// the files of the store's other drafts that the list does not have yet.
    fn room(&self, composer: &Composer) -> Option<Room> {
        let limits = self.files.limits?;
        let Some(store) = composer.store() else {
            return Some(Room {
                limits,
                files: 0,
                bytes: 0,
            });
        };
        let listed = self.file_list(&store);
        let ids: HashSet<&str> = listed
            .map(|l| l.files.iter().map(|f| f.id.as_str()).collect())
            .unwrap_or_default();
        let (mut files, mut bytes) = listed.map_or((0, 0), |l| (l.files.len() as u64, l.bytes));
        for (other, draft) in &self.files.drafts {
            if other.store().as_ref() != Some(&store) {
                continue;
            }
            for file in draft.files() {
                let held = match &file.phase {
                    FilePhase::Attached(entry) => Some(ids.contains(entry.id.as_str())),
                    FilePhase::Reading | FilePhase::Sending { .. } => Some(false),
                    FilePhase::Refused(_) => None,
                };
                let size = file.bytes().unwrap_or(0);
                match (other == composer, held) {
                    // The draft counts its own files: the list's copy of one goes.
                    (true, Some(true)) => {
                        files = files.saturating_sub(1);
                        bytes = bytes.saturating_sub(size);
                    }
                    (false, Some(false)) => {
                        files += 1;
                        bytes += size;
                    }
                    _ => {}
                }
            }
        }
        Some(Room {
            limits,
            files,
            bytes,
        })
    }

    pub(super) fn draft_apply(
        &mut self,
        composer: &Composer,
        event: DraftEvent,
    ) -> Vec<LobbyEffect> {
        let room = self.room(composer);
        // An empty draft stays: its local ids never start again, so a late answer finds no file.
        let draft = self.files.drafts.entry(composer.clone()).or_default();
        let effects = draft.apply(event, room);
        if let Composer::AemorphDocuments(id) = composer {
            self.settle_documents(id);
        }
        effects
            .into_iter()
            .filter_map(|effect| {
                Some(LobbyEffect::Files(match effect {
                    DraftEffect::Read { local, path, limit } => FilesEffect::Read {
                        composer: composer.clone(),
                        local,
                        path,
                        limit,
                    },
                    DraftEffect::Upload { local, name, bytes } => FilesEffect::Upload {
                        composer: composer.clone(),
                        local,
                        name,
                        bytes,
                    },
                    DraftEffect::Remove { id } => return self.remove_copy(composer, id),
                }))
            })
            .collect()
    }

    /// The draft of a session's composer, or of a chat home thread's, asks the lobby to remove
    /// its copy of `id`, with no confirmation: the original stays on the operator's disk. Home
    /// has no remove route.
    fn remove_copy(&mut self, composer: &Composer, id: String) -> Option<LobbyEffect> {
        let store = match composer {
            Composer::Thought(_) | Composer::Chat(_) => composer.store()?,
            Composer::Home | Composer::Documents(_) | Composer::AemorphDocuments(_) => return None,
        };
        let removes = self.phase == LobbyPhase::Attached
            && self.supports(FILES_CAPABILITY)
            && !self.is_removing(&store, &id);
        if !removes {
            return None;
        }
        self.files.removing.insert((store.clone(), id.clone()));
        Some(LobbyEffect::Files(FilesEffect::Remove { store, id }))
    }

    /// One files event, under the lobby's apply.
    pub(super) fn files_apply(&mut self, event: FilesEvent) -> Vec<LobbyEffect> {
        match event {
            FilesEvent::Listed {
                store,
                ticket,
                result,
            } => {
                if let Ok(index) = &result
                    && let Some(limits) = index.limits()
                {
                    self.files.limits = Some(limits);
                }
                match store {
                    None => {
                        if self.files.limits_asked == Some(ticket) {
                            self.files.limits_asked = None;
                        }
                    }
                    Some(store) => {
                        let list = self.files.lists.entry(store).or_default();
                        if list.asked == Some(ticket) {
                            list.asked = None;
                            match result {
                                Ok(index) => {
                                    list.index = Some(index);
                                    list.read_error = None;
                                }
                                Err(error) => list.read_error = Some(error.to_string()),
                            }
                        }
                    }
                }
                Vec::new()
            }
            FilesEvent::Read {
                composer,
                local,
                result,
            } => {
                let composer = self.files.moved.get(&composer).cloned().unwrap_or(composer);
                self.draft_apply(&composer, DraftEvent::Read { local, result })
            }
            FilesEvent::Uploaded {
                composer,
                local,
                result,
            } => {
                let composer = self.files.moved.get(&composer).cloned().unwrap_or(composer);
                let kept = result.as_ref().ok().cloned();
                let mut effects =
                    self.draft_apply(&composer, DraftEvent::Uploaded { local, result });
                if let (Some(file), Some(store)) = (kept, composer.store()) {
                    // The Documents tab's add has no send: the list shows the file now.
                    if matches!(composer, Composer::Documents(_)) {
                        self.draft_apply(&composer, DraftEvent::Remove { local });
                    }
                    // Nor has the add of an aemorph's documents: the file joins the list at once.
                    if matches!(composer, Composer::AemorphDocuments(_)) {
                        self.document_kept(&store, &file);
                        self.draft_apply(&composer, DraftEvent::Remove { local });
                        effects.extend(self.read_changed_documents(&store));
                    } else {
                        effects.extend(self.read_files(&store));
                    }
                }
                effects
            }
            FilesEvent::Removed { store, id, result } => {
                self.files.removing.remove(&(store.clone(), id.clone()));
                if let FileStore::AemorphDocuments(aemorph) = &store {
                    return self.document_removed(aemorph, &store, &id, result);
                }
                if let Err(error) = result {
                    let line = match error {
                        BrainError::Refused { error, .. } => error,
                        other => other.to_string(),
                    };
                    self.files.notices.push(FilesNotice {
                        title: "The file was not removed".to_string(),
                        line: Some(line),
                    });
                }
                self.read_files(&store)
            }
            FilesEvent::Saved { path, result } => {
                self.files.notices.push(match result {
                    Ok(()) => FilesNotice {
                        title: "Saved a copy".to_string(),
                        line: Some(path.display().to_string()),
                    },
                    Err(why) => FilesNotice {
                        title: "The copy was not saved".to_string(),
                        line: Some(why),
                    },
                });
                Vec::new()
            }
        }
    }

    /// The start's answer: the brain took the staged files, or not (S12).
    pub(super) fn home_answered(&mut self, press: PressId, taken: bool) {
        let event = if taken {
            DraftEvent::Accepted { press }
        } else {
            DraftEvent::Declined { press }
        };
        self.draft_apply(&Composer::Home, event);
    }
}

#[cfg(test)]
#[path = "lobby_files_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "lobby_files_remove_tests.rs"]
mod remove_tests;

#[cfg(test)]
#[path = "lobby_files_home_tests.rs"]
mod home_tests;
