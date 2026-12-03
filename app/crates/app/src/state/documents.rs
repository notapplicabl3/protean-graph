//! The side panel's documents: a row asks for its bytes (the console while it serves the
//! session, else the lobby), the answer lands through the pump, and the viewer turns the bytes
//! into a `ViewedDocument` once per `DocumentKey`, so a second open does not decode again. Pop
//! out hands the same document to the Document window.

use crate::state::State;
use crate::viewer::{ReaderState, ViewedDocument};
use console::lobby::is_operator_file;
use console::record::current::PageMode;
use console::{ArtifactDocument, DocumentKey, DocumentState};
use std::collections::{HashMap, VecDeque};

/// How many decoded documents stay; the oldest goes first. A PDF keeps its drawn pages (about
/// 10 MB a page), so the limit is small.
pub const DOCUMENT_LIMIT: usize = 6;

/// The documents the reader drew, by key, oldest first, and what Pop out last showed.
#[derive(Default)]
pub struct Docs {
    viewed: HashMap<DocumentKey, ViewedDocument>,
    order: VecDeque<DocumentKey>,
    /// The document Pop out last handed to the Document window.
    pub popped: Option<DocumentKey>,
    /// The local file Open Document… last showed there.
    pub local: Option<std::path::PathBuf>,
}

impl Docs {
    pub fn get(&self, key: &DocumentKey) -> Option<&ViewedDocument> {
        self.viewed.get(key)
    }

    pub fn len(&self) -> usize {
        self.viewed.len()
    }

    pub fn is_empty(&self) -> bool {
        self.viewed.is_empty()
    }

    fn insert(&mut self, key: DocumentKey, doc: ViewedDocument) {
        if self.viewed.insert(key.clone(), doc).is_none() {
            self.order.push_back(key);
        }
        while self.order.len() > DOCUMENT_LIMIT {
            if let Some(old) = self.order.pop_front() {
                self.viewed.remove(&old);
            }
        }
    }
}

/// The name a head shows: the path's last part.
pub fn file_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_string()
}

impl State {
    /// Whether the console serves `task` now: the live page drives it or recovers it. A record,
    /// and the console's last snapshot after its run ended, read through the lobby.
    pub fn console_serves(&self, task: &str) -> bool {
        self.page_mode(task) != PageMode::Record
    }

    /// A Documents row: the reader opens in the panel and the document is asked for. A document
    /// kept or on its way sends nothing (the library's guard).
    pub fn open_document(&mut self, document: ArtifactDocument) {
        let Some(task) = self.page_task() else { return };
        if self.page.document(&task) != Some(&document) {
            self.reader = ReaderState::default();
        }
        self.page.set_document(&task, Some(document.clone()));
        self.ask_document(&task, &document);
        self.follow_documents();
    }

    /// The reader's Retry: the open document is asked for again.
    pub fn retry_document(&mut self) {
        let Some(task) = self.page_task() else { return };
        if let Some(document) = self.page.document(&task).cloned() {
            self.ask_document(&task, &document);
        }
    }

    fn ask_document(&mut self, task: &str, document: &ArtifactDocument) {
        if is_operator_file(document) {
            self.ask_added(task, document);
        } else if self.console_serves(task) {
            let effects = self.session.request_document(document);
            self.run(effects);
        } else {
            let effects = self.lobby.request_document(task, document);
            self.run_lobby(effects);
        }
    }

    /// The reader's Back: the list returns.
    pub fn close_document(&mut self) {
        if let Some(task) = self.page_task() {
            self.page.set_document(&task, None);
        }
    }

    /// Where one document of `task` stands, from the owner that serves it now.
    pub fn document_state(&self, task: &str, document: &ArtifactDocument) -> DocumentState {
        // An operator's file is the lobby's on every page.
        if self.console_serves(task) && !is_operator_file(document) {
            self.session.document(document)
        } else {
            self.lobby.document(task, document)
        }
    }

    /// The decoded document of `task`, once its bytes landed.
    pub fn viewed(&self, task: &str, document: &ArtifactDocument) -> Option<&ViewedDocument> {
        self.docs.get(&DocumentKey::new(task, document))
    }

    /// After an apply: the open document's bytes, once they land, go to the viewer once. With
    /// no viewer (a state built alone) the reader shows the document's title only.
    pub(crate) fn follow_documents(&mut self) {
        let Some(task) = self.page_task() else { return };
        let Some(document) = self.page.document(&task).cloned() else {
            return;
        };
        let key = DocumentKey::new(&task, &document);
        if self.docs.get(&key).is_some() {
            return;
        }
        if let DocumentState::Ready(bytes) = self.document_state(&task, &document) {
            let title = file_name(&document.path);
            let doc = match &self.viewer {
                Some(viewer) => viewer.open(&title, &document.path, bytes),
                None => ViewedDocument::loading(&title, &document.path),
            };
            self.docs.insert(key, doc);
        }
    }

    /// The reader's Pop out: the decoded document goes to the Document window.
    pub fn pop_out(&mut self) {
        let Some(task) = self.page_task() else { return };
        let Some(document) = self.page.document(&task).cloned() else {
            return;
        };
        let key = DocumentKey::new(&task, &document);
        let Some(doc) = self.docs.get(&key).cloned() else {
            return;
        };
        if let Some(window) = &self.document_window {
            window.show(doc);
        }
        self.docs.popped = Some(key);
    }
}
