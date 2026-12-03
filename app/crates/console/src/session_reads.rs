//! The console's reads on request: one document of the snapshot's `artifacts` (`GET /file`) and
//! one page of the log or the transcript (`GET /history`, only when the snapshot lists
//! `history`). Both stay in memory until the session detaches: the run ends, the brain is gone,
//! or the console serves another session. A reconnect drops only the reads in flight.

use super::{Attempt, Effect, Phase, Session};
use crate::document::ArtifactDocument;
use crate::models::{HistoryCursor, HistoryPage, HistorySource};
use crate::reads::{DocumentKey, DocumentState};
use crate::wire::BrainError;

/// The capability that names `/history`.
const HISTORY: &str = "history";

impl Session {
    /// The key of one artifacts row of the session shown now; `None` before a snapshot.
    fn document_key(&self, document: &ArtifactDocument) -> Option<DocumentKey> {
        let task = &self.snapshot.as_ref()?.task;
        Some(DocumentKey::new(task, document))
    }

    /// Asks for one document of the snapshot's `artifacts`. A document kept for its tip (the
    /// bytes, or the brain's `413`) or on its way sends nothing; any other earlier answer is asked
    /// again. With no live brain attached, the document fails at once and nothing is sent.
    pub fn request_document(&mut self, document: &ArtifactDocument) -> Vec<Effect> {
        let Some(key) = self.document_key(document) else {
            return Vec::new();
        };
        let endpoint = match &self.phase {
            Phase::Attached { endpoint, .. } => endpoint.clone(),
            phase => {
                let why = match phase {
                    Phase::Connecting { .. } | Phase::Reconnecting { .. } => {
                        "the stream is not attached yet"
                    }
                    _ => "no live brain is attached",
                };
                if !self.documents.state(&key).is_kept() {
                    self.documents.fail(&key, why);
                }
                return Vec::new();
            }
        };
        match self.documents.begin(&key) {
            Some(generation) => vec![Effect::FetchDocument {
                endpoint,
                key,
                generation,
            }],
            None => Vec::new(),
        }
    }

    /// Where one document of the session shown now stands.
    pub fn document(&self, document: &ArtifactDocument) -> DocumentState {
        match self.document_key(document) {
            Some(key) => self.documents.state(&key),
            None => DocumentState::Absent,
        }
    }

    /// Asks for one page of the log or the transcript. Nothing is sent unless a live brain is
    /// attached and its snapshot lists `history`. A later request for the same source replaces
    /// the one in flight.
    pub fn request_history(
        &mut self,
        source: HistorySource,
        cursor: HistoryCursor,
        limit: Option<u16>,
    ) -> Vec<Effect> {
        let serves = self.snapshot.as_ref().is_some_and(|s| s.supports(HISTORY));
        let Phase::Attached { endpoint, .. } = &self.phase else {
            return Vec::new();
        };
        if !serves {
            return Vec::new();
        }
        let endpoint = endpoint.clone();
        let ticket = self.next_attempt();
        self.history_wanted.insert(source, ticket);
        vec![Effect::FetchHistory {
            endpoint,
            ticket,
            source,
            cursor,
            limit,
        }]
    }

    /// The latest page of `source`, or why it could not be read; `None` before the first answer.
    pub fn history_page(&self, source: HistorySource) -> Option<&Result<HistoryPage, String>> {
        self.history.get(&source)
    }

    pub(super) fn history_fetched(
        &mut self,
        ticket: Attempt,
        source: HistorySource,
        result: Result<HistoryPage, BrainError>,
    ) -> Vec<Effect> {
        if self.history_wanted.get(&source) == Some(&ticket) {
            self.history_wanted.remove(&source);
            self.history
                .insert(source, result.map_err(|e| e.to_string()));
        }
        Vec::new()
    }

    /// The session detached: every document and page goes, and the answers in flight land in
    /// nothing.
    pub(super) fn drop_reads(&mut self) {
        self.documents.clear();
        self.history.clear();
        self.history_wanted.clear();
    }

    /// A reconnect: the reads in flight are asked again on the next request.
    pub(super) fn forget_reads_in_flight(&mut self) {
        self.documents.forget_loading();
        self.history_wanted.clear();
    }
}

#[cfg(test)]
#[path = "session_reads_tests.rs"]
mod tests;
