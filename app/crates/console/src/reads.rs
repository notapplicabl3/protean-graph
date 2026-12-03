//! The documents that a session console or the lobby fetched on request, kept in memory by
//! (task, branch, path, tip): the same four name the same bytes. The bytes and the brain's `413`
//! are kept for the tip. Any other failure is asked again on the next request. Nothing here is
//! written anywhere, and the owner drops it all when it detaches.

use crate::document::ArtifactDocument;
use crate::wire::BrainError;
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::sync::Arc;

/// One document of one session at one tip.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DocumentKey {
    pub task: String,
    pub branch: String,
    pub path: String,
    pub tip: String,
}

impl DocumentKey {
    /// The key of one artifacts row of `task`.
    pub fn new(task: &str, document: &ArtifactDocument) -> DocumentKey {
        DocumentKey {
            task: task.to_string(),
            branch: document.branch.clone(),
            path: document.path.clone(),
            tip: document.tip.clone(),
        }
    }
}

/// Where one document stands.
#[derive(Clone, PartialEq)]
pub enum DocumentState {
    /// Never asked for, or dropped.
    Absent,
    /// Asked for; no answer yet.
    Loading,
    /// The committed bytes, byte-identical.
    Ready(Arc<[u8]>),
    /// The brain's `413`, in its words: the document is over its 24 MiB bound. Kept for the tip.
    TooLarge(String),
    /// Any other refusal, or no answer, in words. The next request asks again.
    Failed(String),
}

impl fmt::Debug for DocumentState {
    /// The bytes as their count, so a debug line never holds a document.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DocumentState::Absent => f.write_str("Absent"),
            DocumentState::Loading => f.write_str("Loading"),
            DocumentState::Ready(bytes) => write!(f, "Ready({} bytes)", bytes.len()),
            DocumentState::TooLarge(why) => f.debug_tuple("TooLarge").field(why).finish(),
            DocumentState::Failed(why) => f.debug_tuple("Failed").field(why).finish(),
        }
    }
}

impl DocumentState {
    /// The answer to one `GET /file`, as a state: `200` is the bytes, `413` too large, anything
    /// else a failure.
    pub fn from_answer(result: Result<Vec<u8>, BrainError>) -> DocumentState {
        match result {
            Ok(bytes) => DocumentState::Ready(Arc::from(bytes)),
            Err(BrainError::Refused { status: 413, error }) => DocumentState::TooLarge(error),
            Err(error) => DocumentState::Failed(error.to_string()),
        }
    }

    /// Kept for the tip: the bytes and the `413`. A request for it sends nothing.
    pub fn is_kept(&self) -> bool {
        matches!(self, DocumentState::Ready(_) | DocumentState::TooLarge(_))
    }
}

/// Which round of the cache a fetch belongs to. An answer from before a drop changes nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Generation(pub u32);

/// How many documents keep their bytes; the one that arrived first goes first. A document is
/// 24 MiB at most, so the cache holds 192 MiB at most.
pub const KEPT_DOCUMENTS: usize = 8;

/// The cache: one state per key. The bytes of at most `KEPT_DOCUMENTS` documents stay; an
/// older one reads `Absent` again, and the next request fetches it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Documents {
    entries: HashMap<DocumentKey, DocumentState>,
    /// The keys whose bytes are kept, oldest first.
    kept: VecDeque<DocumentKey>,
    generation: Generation,
}

impl Documents {
    pub(crate) fn state(&self, key: &DocumentKey) -> DocumentState {
        self.entries
            .get(key)
            .cloned()
            .unwrap_or(DocumentState::Absent)
    }

    /// Starts a fetch of `key` and gives its generation; `None` when the key is kept or loading,
    /// so nothing must go out.
    pub(crate) fn begin(&mut self, key: &DocumentKey) -> Option<Generation> {
        match self.entries.get(key) {
            Some(state) if state.is_kept() || *state == DocumentState::Loading => None,
            _ => {
                self.entries.insert(key.clone(), DocumentState::Loading);
                Some(self.generation)
            }
        }
    }

    /// No fetch could go out, and why.
    pub(crate) fn fail(&mut self, key: &DocumentKey, why: &str) {
        self.entries
            .insert(key.clone(), DocumentState::Failed(why.to_string()));
    }

    /// The answer of a fetch. It lands only on its own loading key, in the current generation.
    pub(crate) fn answer(
        &mut self,
        key: DocumentKey,
        generation: Generation,
        state: DocumentState,
    ) {
        if generation == self.generation && self.entries.get(&key) == Some(&DocumentState::Loading)
        {
            if matches!(state, DocumentState::Ready(_)) {
                self.kept.push_back(key.clone());
            }
            self.entries.insert(key, state);
            while self.kept.len() > KEPT_DOCUMENTS {
                if let Some(oldest) = self.kept.pop_front() {
                    self.entries.remove(&oldest);
                }
            }
        }
    }

    /// Drops every entry; the answers in flight change nothing.
    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.kept.clear();
        self.generation = Generation(self.generation.0.wrapping_add(1));
    }

    /// Drops the fetches in flight and keeps the answers: the next request asks again.
    pub(crate) fn forget_loading(&mut self) {
        self.entries
            .retain(|_, state| *state != DocumentState::Loading);
        self.generation = Generation(self.generation.0.wrapping_add(1));
    }
}

#[cfg(test)]
#[path = "reads_tests.rs"]
mod tests;
