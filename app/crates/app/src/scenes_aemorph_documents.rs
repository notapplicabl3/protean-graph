//! The scenes of the documents of an aemorph, over a lobby that lists `files` and
//! `aemorph_documents` with the keeper's
//! capabilities and Steer's: the page of Thesis notes with three documents (a PDF, a text file
//! and an image), the page with none and its quiet line, and the confirmation of a removal over
//! the page. From the fixtures `aemorph-documents.json` and `files-limits.json`, and the fixtures
//! of the aemorph page's scenes. The library's own presses run, with the lobby's answers applied
//! in place: no lobby, no brain, no request, and no file dialog. As every scene, each sets the
//! phase and its drivers never start.

use super::aemorph_page::{Reads, answer};
use super::aemorph_steer::{over_steer, steer_reads};
use super::aemorphs::THESIS;
use crate::state::{Dialog, State};
use console::lobby::{
    AEMORPH_DOCUMENTS_CAPABILITY, FilesEffect, FilesEvent, LobbyEffect, LobbyEvent,
};
use console::models::files::{FILES_CAPABILITY, FileIndex};
use std::time::Instant;

const DOCUMENTS: &str = include_str!("../../console/fixtures/aemorph-documents.json");
const LIMITS: &str = include_str!("../../console/fixtures/files-limits.json");

/// The three documents of Thesis notes: a PDF, a text file and an image.
pub fn three_documents() -> FileIndex {
    serde_json::from_str(DOCUMENTS).unwrap_or_default()
}

/// The lobby's limits, with no document.
pub fn no_documents() -> FileIndex {
    serde_json::from_str(LIMITS).unwrap_or_default()
}

/// Each read of the files that the state asked for lands: the limits with no store, `documents`
/// for the documents of an aemorph. The other reads land as the aemorph page's scenes answer
/// them.
fn answer_files(s: &mut State, reads: &Reads, documents: &FileIndex) {
    for _ in 0..8 {
        let mut rest = Vec::new();
        let mut landed = false;
        for effect in std::mem::take(&mut s.lobby_queued) {
            match effect {
                LobbyEffect::Files(FilesEffect::List { store, ticket }) => {
                    let list = match store {
                        Some(_) => documents.clone(),
                        None => no_documents(),
                    };
                    let more = s.lobby.apply(LobbyEvent::Files(FilesEvent::Listed {
                        store,
                        ticket,
                        result: Ok(list),
                    }));
                    rest.extend(more);
                    landed = true;
                }
                other => rest.push(other),
            }
        }
        s.lobby_queued = rest;
        answer(s, reads);
        if !landed && s.lobby_queued.is_empty() {
            return;
        }
    }
}

/// The page of Thesis notes over a lobby that keeps documents, its documents read as
/// `documents`.
fn thesis_with(s: &mut State, documents: &FileIndex) {
    let reads = steer_reads();
    over_steer(s, &reads);
    let mut index = s.lobby.index().cloned().unwrap_or_default();
    index.capabilities.extend([
        FILES_CAPABILITY.to_string(),
        AEMORPH_DOCUMENTS_CAPABILITY.to_string(),
    ]);
    let effects = s.lobby.apply(LobbyEvent::Index {
        index,
        now: Instant::now(),
    });
    s.lobby_queued.extend(effects);
    answer_files(s, &reads, documents);
    // The page opens as a press on its name opens it (`page_of`), with its documents' read.
    let effects = s.lobby.open_aemorph_page(THESIS);
    s.lobby_queued.extend(effects);
    answer_files(s, &reads, documents);
    let effects = s.lobby.follow_aemorphs();
    s.lobby_queued.extend(effects);
    answer_files(s, &reads, documents);
    s.chat.shown = s.chat_key();
    s.lobby_queued.clear();
}

/// The page of Thesis notes with its three documents: a PDF, a text file and an image, each with
/// its kind, its size and Remove.
pub fn aemorph_documents(s: &mut State) {
    thesis_with(s, &three_documents());
}

/// The page of Thesis notes with no document: the section's quiet line.
pub fn aemorph_documents_empty(s: &mut State) {
    thesis_with(s, &no_documents());
}

/// The confirmation of the removal of the reading list, over the page with its three documents.
pub fn aemorph_document_remove(s: &mut State) {
    let documents = three_documents();
    thesis_with(s, &documents);
    if let Some(file) = documents.files.get(1)
        && let Ok(removal) = s.lobby.ask_remove_document(THESIS, file)
    {
        s.dialog = Dialog::RemoveDocument(removal);
    }
}

#[cfg(test)]
#[path = "scenes_aemorph_documents_tests.rs"]
mod tests;
