//! The attach draft (S10, S12, S13, S17 to S19, as
//! later rulings change them): the files that one composer holds before its send.
//! Each file has one `FilePhase`, and `AttachDraft::apply` is the one transition. It performs no
//! IO: a file is read from disk and sent on a driver thread, as `DraftEffect` asks. The limits
//! come from the lobby's `GET /files` answer (S20), through `Room`, never from a constant here.
//!
//! A refused file stays as a refused chip until the operator removes it. A send carries the ids
//! of the attached files, and only the brain's acceptance of that send takes them out.
//!
//! A file that the draft's own upload made, that no thought and no turn names, and that the
//! draft no longer holds, is removed from the lobby (`DraftEffect::Remove`): an upload that
//! answers after its chip went, a send that the brain refused after a chip went, and a send with
//! no answer once a newer snapshot shows that its thought did not land. Until then a chip that a
//! send carries, or may have carried, keeps its copy.

use crate::chat_key::{ChatKey, FileStore};
use crate::controls::PressId;
use crate::models::files::{FileEntry, FileKind, FileLimits};
use crate::record::files as words;
use crate::wire::BrainError;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

/// The composer that a draft belongs to.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Composer {
    /// Home's composer: no session exists yet, so its files are staged.
    Home,
    /// A session's thought composer.
    Thought(String),
    /// The composer of one conversation: a thread of a session's Chat tab, or of the chat home.
    Chat(ChatKey),
    /// The Documents tab's add: the files go to the session with no thought.
    Documents(String),
    /// The add of the aemorph page's Documents section: the files go to the documents of the
    /// aemorph with this id, with no send (capability `aemorph_documents`).
    AemorphDocuments(String),
}

impl Composer {
    /// The session of the composer; `None` for Home, whose files are staged, for a thread of
    /// the chat home, which has no session, and for the documents of an aemorph.
    pub fn task(&self) -> Option<&str> {
        match self {
            Composer::Home | Composer::AemorphDocuments(_) => None,
            Composer::Chat(key) => key.task(),
            Composer::Thought(task) | Composer::Documents(task) => Some(task),
        }
    }

    /// The store that the files go to: a session's, a chat home thread's own, or an aemorph's
    /// documents; `None` for Home, whose files are staged.
    pub fn store(&self) -> Option<FileStore> {
        match self {
            Composer::Home => None,
            Composer::Chat(key) => Some(FileStore::of(key)),
            Composer::Thought(task) | Composer::Documents(task) => Some(FileStore::session(task)),
            Composer::AemorphDocuments(id) => Some(FileStore::AemorphDocuments(id.clone())),
        }
    }
}

/// Bytes that cross a thread: cheap to clone, and `Debug` shows their count only.
#[derive(Clone, PartialEq, Eq)]
pub struct Payload(pub Arc<[u8]>);

impl fmt::Debug for Payload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Payload({} bytes)", self.0.len())
    }
}

/// Why a read from disk gave no bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadFailure {
    /// The file has more bytes than the limit: this many, or more.
    Larger(u64),
    /// The file could not be read, and why.
    Unreadable(String),
}

/// Where one file of a draft is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FilePhase {
    /// Read from disk on a driver thread.
    Reading,
    /// Read, and on its way to the lobby, with its size.
    Sending { bytes: u64 },
    /// The lobby keeps it under its id.
    Attached(FileEntry),
    /// Refused, with the reason in words.
    Refused(String),
}

/// One file of a draft: its place in the draft, its name, its phase.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftFile {
    pub local: u64,
    pub name: String,
    pub phase: FilePhase,
}

impl DraftFile {
    /// Read or sent now (S12).
    pub fn is_loading(&self) -> bool {
        matches!(self.phase, FilePhase::Reading | FilePhase::Sending { .. })
    }

    /// The size, once it is known.
    pub fn bytes(&self) -> Option<u64> {
        match &self.phase {
            FilePhase::Sending { bytes } => Some(*bytes),
            FilePhase::Attached(file) => Some(file.bytes),
            _ => None,
        }
    }

    /// The lobby's kind, once the lobby keeps it.
    pub fn kind(&self) -> Option<FileKind> {
        match &self.phase {
            FilePhase::Attached(file) => Some(file.kind()),
            _ => None,
        }
    }

    fn counts(&self) -> bool {
        !matches!(self.phase, FilePhase::Refused(_))
    }
}

/// What the session (or the staging area) holds beside this draft, and the limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    pub limits: FileLimits,
    pub files: u64,
    pub bytes: u64,
}

/// What happened to a draft.
#[derive(Clone, Debug, PartialEq)]
pub enum DraftEvent {
    /// The operator added a file from disk: the dialog, a drop, a file on the clipboard.
    AddPath(PathBuf),
    /// The operator added bytes with their name: an image on the clipboard.
    AddBytes { name: String, bytes: Payload },
    /// The driver read a file from disk.
    Read {
        local: u64,
        result: Result<Payload, ReadFailure>,
    },
    /// The lobby answered an upload.
    Uploaded {
        local: u64,
        result: Result<FileEntry, BrainError>,
    },
    /// The operator removed a chip.
    Remove { local: u64 },
    /// A send that carries the attached files went, as this press.
    Sent { press: PressId },
    /// The brain took that send: its files leave the draft.
    Accepted { press: PressId },
    /// The brain did not take it: the files stay. A chip removed meanwhile has its copy removed.
    Declined { press: PressId },
    /// No answer came: the brain may have taken it, and the files stay. `seen` counts the
    /// session's snapshots now (`Session::snapshot_count`).
    NoAnswer { press: PressId, seen: u64 },
    /// A snapshot of the session, the `seen`th, shows whether the thought of a send with no
    /// answer landed with its files.
    Snapshot { seen: u64, landed: bool },
}

/// The IO that a draft asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum DraftEffect {
    /// Read `path` from disk: at most `limit` bytes, and one more to know that it is larger.
    Read {
        local: u64,
        path: PathBuf,
        limit: u64,
    },
    /// `POST /files` with the bytes.
    Upload {
        local: u64,
        name: String,
        bytes: Payload,
    },
    /// The lobby's copy of `id` goes: the draft's own upload made it, nothing names it, and the
    /// draft no longer holds its chip. A staged file of Home has no remove route.
    Remove { id: String },
}

/// The chips that a send carries: each one's place in the draft and its file's id.
type Carried = Vec<(u64, String)>;

/// One composer's files before its send.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AttachDraft {
    files: Vec<DraftFile>,
    next: u64,
    /// The files of the latest batch (S13): the adds since every earlier file settled.
    batch: Vec<u64>,
    /// The send on its way: its press, and the files that it carries.
    sent: Option<(PressId, Carried)>,
    /// The files of a send with no answer, and the count of snapshots then: the thought may
    /// name them until a newer snapshot shows whether it landed.
    unsure: Option<(u64, Carried)>,
    /// The chips whose files a landed thought names: their copies stay.
    kept: Vec<u64>,
}

impl AttachDraft {
    pub fn files(&self) -> &[DraftFile] {
        &self.files
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// A file is read or sent (S12).
    pub fn is_loading(&self) -> bool {
        self.files.iter().any(DraftFile::is_loading)
    }

    /// Why Send is refused now: `Files are still loading` while a file is read or sent.
    pub fn send_refusal(&self) -> Option<&'static str> {
        self.is_loading().then_some(words::FILES_LOADING)
    }

    /// The ids of the attached files, in the draft's order.
    pub fn ids(&self) -> Vec<String> {
        self.attached().map(|f| f.id.clone()).collect()
    }

    /// The attached files.
    pub fn attached(&self) -> impl Iterator<Item = &FileEntry> {
        self.files.iter().filter_map(|f| match &f.phase {
            FilePhase::Attached(file) => Some(file),
            _ => None,
        })
    }

    /// The one refusal line (S19): the newest refused file's reason.
    pub fn refusal(&self) -> Option<&str> {
        self.files.iter().rev().find_map(|f| match &f.phase {
            FilePhase::Refused(why) => Some(why.as_str()),
            _ => None,
        })
    }

    /// The note of an attached file of the kind `other`.
    pub fn other_note(&self) -> Option<&'static str> {
        self.attached()
            .any(|f| f.kind() == FileKind::Other)
            .then_some(words::OTHER_NOTE)
    }

    /// The batch status (S13), for the polite live region.
    pub fn status(&self) -> Option<String> {
        let batch = self.files.iter().filter(|f| self.batch.contains(&f.local));
        let (mut loading, mut attached, mut refused) = (0, 0, 0);
        for file in batch {
            match file.phase {
                FilePhase::Reading | FilePhase::Sending { .. } => loading += 1,
                FilePhase::Attached(_) => attached += 1,
                FilePhase::Refused(_) => refused += 1,
            }
        }
        words::batch(loading, attached, refused)
    }

    /// The press of the send on its way, when one carries files of this draft.
    pub fn sent_press(&self) -> Option<PressId> {
        self.sent.as_ref().map(|(press, _)| *press)
    }

    /// The lobby's copy that this draft itself sent, for the chip `local`: an attached file that
    /// no send carries or may have carried. `None` for a file that is read, sent, refused, carried
    /// by a send on its way or by one with no answer, or named by a landed thought.
    pub fn sent_copy(&self, local: u64) -> Option<&FileEntry> {
        match self
            .files
            .iter()
            .find(|f| f.local == local)
            .map(|f| &f.phase)
        {
            Some(FilePhase::Attached(file)) if !self.claims(local) => Some(file),
            _ => None,
        }
    }

    /// The files of a send with no answer, and the count of the session's snapshots when it
    /// ended: a snapshot with a higher count shows whether its thought landed.
    pub fn unanswered(&self) -> Option<(u64, Vec<&str>)> {
        let (seen, chips) = self.unsure.as_ref()?;
        Some((*seen, chips.iter().map(|(_, id)| id.as_str()).collect()))
    }

    /// A send on its way carries the chip, a send with no answer may have, or a landed thought
    /// names its file.
    fn claims(&self, local: u64) -> bool {
        let has = |chips: &Carried| chips.iter().any(|(l, _)| *l == local);
        self.sent.as_ref().is_some_and(|(_, chips)| has(chips))
            || self.unsure.as_ref().is_some_and(|(_, chips)| has(chips))
            || self.kept.contains(&local)
    }

    /// The removals of `chips` whose chip the draft no longer holds and that nothing claims.
    fn orphans(&self, chips: Carried) -> Vec<DraftEffect> {
        chips
            .into_iter()
            .filter(|(local, _)| !self.files.iter().any(|f| f.local == *local))
            .filter(|(local, _)| !self.claims(*local))
            .map(|(_, id)| DraftEffect::Remove { id })
            .collect()
    }

    /// How many files and bytes the draft counts against the limits: every file but a refused
    /// one, its size when known.
    fn counted(&self) -> (u64, u64) {
        self.files
            .iter()
            .filter(|f| f.counts())
            .fold((0, 0), |(n, b), f| (n + 1, b + f.bytes().unwrap_or(0)))
    }

    /// The one transition. `room` is what the session holds beside this draft, with the limits;
    /// `None` before the lobby gave them. It performs no IO.
    pub fn apply(&mut self, event: DraftEvent, room: Option<Room>) -> Vec<DraftEffect> {
        match event {
            DraftEvent::AddPath(path) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.to_string_lossy().into_owned());
                let local = self.add(&name);
                match self.count_refusal(room) {
                    Some(why) => self.set(local, FilePhase::Refused(why)),
                    None => {
                        let limit = room.map_or(0, |r| r.limits.file_max_bytes);
                        return vec![DraftEffect::Read { local, path, limit }];
                    }
                }
            }
            DraftEvent::AddBytes { name, bytes } => {
                let local = self.add(&name);
                if let Some(why) = self.count_refusal(room) {
                    self.set(local, FilePhase::Refused(why));
                } else {
                    return self.check(local, bytes, room);
                }
            }
            DraftEvent::Read { local, result } => {
                if !self.is(local, |p| *p == FilePhase::Reading) {
                    return Vec::new();
                }
                let name = self.name(local);
                match result {
                    Ok(bytes) => return self.check(local, bytes, room),
                    Err(ReadFailure::Larger(_)) => {
                        let limit = room.map_or(0, |r| r.limits.file_max_bytes);
                        self.set(local, FilePhase::Refused(words::larger(&name, limit)));
                    }
                    Err(ReadFailure::Unreadable(_)) => {
                        self.set(local, FilePhase::Refused(words::unreadable(&name)));
                    }
                }
            }
            DraftEvent::Uploaded { local, result } => {
                if !self.is(local, |p| matches!(p, FilePhase::Sending { .. })) {
                    // The chip went while its file was sent: the lobby kept a file that nothing
                    // names, because an id is never used again.
                    let gone = local <= self.next && !self.files.iter().any(|f| f.local == local);
                    return match result {
                        Ok(file) if gone => vec![DraftEffect::Remove { id: file.id }],
                        _ => Vec::new(),
                    };
                }
                let name = self.name(local);
                let phase = match result {
                    Ok(file) => FilePhase::Attached(file),
                    // The lobby's own words: its `409` limits and its `413` (S19).
                    Err(BrainError::Refused { error, .. }) => FilePhase::Refused(error),
                    Err(other) => FilePhase::Refused(words::not_sent(&name, &other.to_string())),
                };
                self.set(local, phase);
            }
            DraftEvent::Remove { local } => {
                self.files.retain(|f| f.local != local);
                self.batch.retain(|l| *l != local);
            }
            DraftEvent::Sent { press } => {
                let carried = self
                    .files
                    .iter()
                    .filter_map(|f| match &f.phase {
                        FilePhase::Attached(file) => Some((f.local, file.id.clone())),
                        _ => None,
                    })
                    .collect();
                self.sent = Some((press, carried));
            }
            DraftEvent::Accepted { press } => {
                if let Some((_, carried)) = self.sent.take_if(|(sent, _)| *sent == press) {
                    let carries = |l: &u64| carried.iter().any(|(c, _)| c == l);
                    self.files.retain(|f| !carries(&f.local));
                    self.batch.retain(|l| !carries(l));
                    // The thought names them: a send with no answer no longer decides for them.
                    if let Some((_, unsure)) = &mut self.unsure {
                        unsure.retain(|(l, _)| !carries(l));
                    }
                }
            }
            DraftEvent::Declined { press } => {
                if let Some((_, carried)) = self.sent.take_if(|(sent, _)| *sent == press) {
                    return self.orphans(carried);
                }
            }
            DraftEvent::NoAnswer { press, seen } => {
                if let Some((_, carried)) = self.sent.take_if(|(sent, _)| *sent == press) {
                    let (_, mut chips) = self.unsure.take().unwrap_or_default();
                    for chip in carried {
                        if !chips.contains(&chip) {
                            chips.push(chip);
                        }
                    }
                    self.unsure = Some((seen, chips));
                }
            }
            DraftEvent::Snapshot { seen, landed } => {
                let newer = |(since, _): &mut (u64, Carried)| seen > *since;
                if let Some((_, chips)) = self.unsure.take_if(newer) {
                    if !landed {
                        return self.orphans(chips);
                    }
                    let held: Vec<u64> = chips
                        .iter()
                        .map(|(l, _)| *l)
                        .filter(|l| self.files.iter().any(|f| f.local == *l))
                        .collect();
                    self.kept.extend(held);
                }
            }
        }
        Vec::new()
    }

    /// A new file, read first. A batch whose files all settled ends here: a new one starts.
    fn add(&mut self, name: &str) -> u64 {
        self.next += 1;
        let local = self.next;
        let settled = !self
            .files
            .iter()
            .any(|f| self.batch.contains(&f.local) && f.is_loading());
        if settled {
            self.batch.clear();
        }
        self.batch.push(local);
        self.files.push(DraftFile {
            local,
            name: name.to_string(),
            phase: FilePhase::Reading,
        });
        local
    }

    /// The count limit, with the new file counted (S17).
    fn count_refusal(&self, room: Option<Room>) -> Option<String> {
        let Some(room) = room else {
            return Some(words::NO_LIMITS.to_string());
        };
        let (files, _) = self.counted();
        (room.files + files > room.limits.max_files).then(|| words::too_many(room.limits.max_files))
    }

    /// The bytes are in hand: the local checks (S17), then the upload.
    fn check(&mut self, local: u64, bytes: Payload, room: Option<Room>) -> Vec<DraftEffect> {
        let name = self.name(local);
        let size = bytes.0.len() as u64;
        let refusal = match room {
            None => Some(words::NO_LIMITS.to_string()),
            Some(room) if size > room.limits.file_max_bytes => {
                Some(words::larger(&name, room.limits.file_max_bytes))
            }
            Some(_) if size == 0 => Some(words::empty(&name)),
            Some(room) => {
                let (_, held) = self.counted();
                (room.bytes + held + size > room.limits.max_bytes)
                    .then(|| words::too_large_together(&name, room.limits.max_bytes))
            }
        };
        if let Some(why) = refusal {
            self.set(local, FilePhase::Refused(why));
            return Vec::new();
        }
        self.set(local, FilePhase::Sending { bytes: size });
        vec![DraftEffect::Upload { local, name, bytes }]
    }

    fn is(&self, local: u64, test: impl Fn(&FilePhase) -> bool) -> bool {
        self.files
            .iter()
            .any(|f| f.local == local && test(&f.phase))
    }

    fn name(&self, local: u64) -> String {
        self.files
            .iter()
            .find(|f| f.local == local)
            .map(|f| f.name.clone())
            .unwrap_or_default()
    }

    fn set(&mut self, local: u64, phase: FilePhase) {
        if let Some(file) = self.files.iter_mut().find(|f| f.local == local) {
            file.phase = phase;
        }
    }
}

#[cfg(test)]
#[path = "attach_tests.rs"]
mod tests;
