//! The lobby's reads on request: one document of any session (`GET /file?task=`), a page of a
//! session's log or transcript (`GET /history?task=`), a project's memory (`GET /memory`) and the
//! project registry (`GET /projects`). A route that a capability names is asked only while the
//! latest index lists that capability: an older lobby is never asked.

use super::{Lobby, LobbyEffect, LobbyPhase, SCRATCH_PROJECT};
use crate::document::ArtifactDocument;
use crate::models::{
    HistoryCursor, HistoryPage, HistorySource, MemoryEntry, MemoryIndex, ProjectEntry, ProjectIndex,
};
use crate::reads::{DocumentKey, DocumentState};
use crate::wire::BrainError;

impl Lobby {
    /// Whether the latest index lists `capability`; false before the first index.
    pub fn supports(&self, capability: &str) -> bool {
        self.index.as_ref().is_some_and(|i| i.supports(capability))
    }

    /// Asks for one document of `task`. A document kept for its tip (the bytes, or the lobby's
    /// `413`) or on its way sends nothing; any other earlier answer is asked again. With no lobby
    /// attached, the document fails at once and nothing is sent.
    pub fn request_document(
        &mut self,
        task: &str,
        document: &ArtifactDocument,
    ) -> Vec<LobbyEffect> {
        let key = DocumentKey::new(task, document);
        if self.phase != LobbyPhase::Attached {
            if !self.documents.state(&key).is_kept() {
                self.documents.fail(&key, "no lobby is attached");
            }
            return Vec::new();
        }
        match self.documents.begin(&key) {
            Some(generation) => vec![LobbyEffect::FetchDocument { key, generation }],
            None => Vec::new(),
        }
    }

    /// Where one document of `task` stands.
    pub fn document(&self, task: &str, document: &ArtifactDocument) -> DocumentState {
        self.documents.state(&DocumentKey::new(task, document))
    }

    /// Asks for one page of a session's log or transcript; nothing unless the index lists
    /// `history`.
    pub fn request_history(
        &self,
        task: &str,
        source: HistorySource,
        cursor: HistoryCursor,
        limit: Option<u16>,
    ) -> Vec<LobbyEffect> {
        if !self.supports("history") {
            return Vec::new();
        }
        vec![LobbyEffect::FetchHistory {
            task: task.to_string(),
            source,
            cursor,
            limit,
        }]
    }

    /// The latest page of one session's `source`, or why it could not be read.
    pub fn history_page(
        &self,
        task: &str,
        source: HistorySource,
    ) -> Option<&Result<HistoryPage, String>> {
        self.pages.get(&(task.to_string(), source))
    }

    /// Asks for the brain's memory of `project`: only while the index lists `memory`, only for
    /// a named project (never the scratch one), and one request at a time per project.
    pub fn fetch_memory(&mut self, project: &str) -> Vec<LobbyEffect> {
        let named = !project.trim().is_empty() && project != SCRATCH_PROJECT;
        if !self.supports("memory") || !named || self.memories_asked.contains(project) {
            return Vec::new();
        }
        self.memories_asked.insert(project.to_string());
        vec![LobbyEffect::FetchMemory {
            project: project.to_string(),
        }]
    }

    /// The earlier sessions on `project`, oldest first, as the lobby last listed them; `None`
    /// until a fetch landed. A failed fetch keeps what was there, as the Swift app does.
    pub fn memory(&self, project: &str) -> Option<&[MemoryEntry]> {
        self.memories.get(project).map(Vec::as_slice)
    }

    pub(super) fn memory_fetched(
        &mut self,
        project: String,
        result: Result<MemoryIndex, BrainError>,
    ) -> Vec<LobbyEffect> {
        self.memories_asked.remove(&project);
        if let Ok(index) = result {
            self.memories.insert(project, index.sessions);
        }
        Vec::new()
    }

    /// Asks for the project registry: only while the index lists `projects`, one request at a
    /// time.
    pub fn fetch_projects(&mut self) -> Vec<LobbyEffect> {
        if !self.supports("projects") || self.projects_asked {
            return Vec::new();
        }
        self.projects_asked = true;
        vec![LobbyEffect::FetchProjects]
    }

    /// The registered projects, sorted by name, or why the lobby could not list them (`operator
    /// profile: …`); `None` before the first answer.
    pub fn projects(&self) -> Option<&Result<Vec<ProjectEntry>, String>> {
        self.projects.as_ref()
    }

    pub(super) fn projects_fetched(
        &mut self,
        result: Result<ProjectIndex, BrainError>,
    ) -> Vec<LobbyEffect> {
        self.projects_asked = false;
        self.projects = Some(result.map(|i| i.projects).map_err(|e| e.to_string()));
        Vec::new()
    }
}

#[cfg(test)]
#[path = "lobby_reads_tests.rs"]
mod tests;
