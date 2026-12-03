//! The documents of an aemorph: the gate (no `aemorph_documents`: no section, no call), the read
//! each time the page opens and after a start, the rows and the empty line, a file on its way, the
//! limit refusal before a send, a lobby refusal on an add and on a removal, the confirmation
//! before a removal with no call before its yes, the read again after an add and after a removal,
//! an archived and an updating aemorph that still take both, and the files of a chat and the
//! composers that do not change. One test runs the four calls through the driver to a fake lobby.

use super::*;
use crate::attach::{Payload, ReadFailure};
use crate::chat_key::{ChatHome, ChatKey, ThreadId};
use crate::lobby::aemorph::tests::{CALCULUS, OLD, THESIS, chat_of, land};
use crate::lobby::aemorph_keeper::tests::page;
use crate::lobby::{
    AEMORPH_FROM_CAPABILITY, AEMORPH_KEEPER_CAPABILITY, AEMORPHS_CAPABILITY, AemorphEffect,
    AemorphEvent, FilesEvent, LobbyEvent,
};
use crate::models::SessionIndex;
use crate::models::aemorph::UPDATING;
use crate::models::files::FileIndex;
use crate::test_support::fixture;
use std::path::PathBuf;
use std::time::Instant;

const RATIO: &str = "c8e1a2b3d4f50001";

/// The capabilities of the keeper's lobby, with `files`, and `aemorph_documents` when `documents`.
fn capabilities(files: bool, documents: bool) -> Vec<String> {
    let mut all = vec![
        "chat",
        "chat_stream",
        "chat_threads",
        "chat_home",
        "chat_about",
        AEMORPHS_CAPABILITY,
        AEMORPH_KEEPER_CAPABILITY,
        AEMORPH_FROM_CAPABILITY,
    ];
    if files {
        all.push(FILES_CAPABILITY);
    }
    if documents {
        all.push(AEMORPH_DOCUMENTS_CAPABILITY);
    }
    all.into_iter().map(str::to_string).collect()
}

/// The list of the documents of the fixture: a PDF, a text file and an image.
fn three() -> FileIndex {
    serde_json::from_str(&fixture("aemorph-documents.json")).expect("the documents fixture")
}

fn empty() -> FileIndex {
    serde_json::from_str(&fixture("files-limits.json")).expect("the limits")
}

/// Small limits: two documents, 15 bytes together, 10 bytes each.
fn small() -> FileIndex {
    FileIndex {
        max_files: 2,
        max_bytes: 15,
        file_max_bytes: 10,
        ..FileIndex::default()
    }
}

/// Each `GET /files` in `effects` lands: with no store the `limits`, with a store `list`. The
/// other effects come back.
fn lists_land(
    lobby: &mut Lobby,
    effects: Vec<LobbyEffect>,
    limits: &FileIndex,
    list: &FileIndex,
) -> Vec<LobbyEffect> {
    let mut rest = Vec::new();
    for effect in effects {
        match effect {
            LobbyEffect::Files(FilesEffect::List { store, ticket }) => {
                let result = Ok(if store.is_some() { list } else { limits }.clone());
                rest.extend(lobby.apply(LobbyEvent::Files(FilesEvent::Listed {
                    store,
                    ticket,
                    result,
                })));
            }
            other => rest.push(other),
        }
    }
    rest
}

/// A lobby of the keeper after Chat mode showed, with `files` and `aemorph_documents` as asked,
/// the limits of `limits` landed.
fn lobby_with(files: bool, documents: bool, limits: &FileIndex) -> Lobby {
    let mut lobby = Lobby::new();
    let effects = lobby.apply(LobbyEvent::Index {
        index: SessionIndex {
            capabilities: capabilities(files, documents),
            ..SessionIndex::default()
        },
        now: Instant::now(),
    });
    let rest = lists_land(&mut lobby, effects, limits, &FileIndex::default());
    land(&mut lobby, rest);
    let effects = lobby.follow_aemorphs();
    land(&mut lobby, effects);
    lobby
}

/// The page of `id` opened, its read of the aemorph and of its documents landed as `list`.
fn on_page(lobby: &mut Lobby, id: &str, list: &FileIndex) {
    let effects = lobby.open_aemorph_page(id);
    let limits = empty();
    let rest = lists_land(lobby, effects, &limits, list);
    for effect in rest {
        if let LobbyEffect::Aemorphs(AemorphEffect::Read { aemorph, ticket }) = effect {
            lobby.apply(LobbyEvent::Aemorphs(AemorphEvent::Read {
                aemorph,
                ticket,
                result: Ok(page()),
            }));
        }
    }
}

/// A lobby that keeps documents, on the page of Calculus II with `list`.
fn documents(list: &FileIndex) -> Lobby {
    let mut lobby = lobby_with(true, true, &empty());
    on_page(&mut lobby, CALCULUS, list);
    lobby
}

fn store(id: &str) -> FileStore {
    FileStore::AemorphDocuments(id.to_string())
}

fn composer(id: &str) -> Composer {
    Composer::AemorphDocuments(id.to_string())
}

/// The stores of the `GET /files` in `effects`.
fn reads(effects: &[LobbyEffect]) -> Vec<Option<FileStore>> {
    effects
        .iter()
        .filter_map(|e| match e {
            LobbyEffect::Files(FilesEffect::List { store, .. }) => Some(store.clone()),
            _ => None,
        })
        .collect()
}

/// Whether `effects` hold any call of the files.
fn any_files(effects: &[LobbyEffect]) -> bool {
    effects.iter().any(|e| matches!(e, LobbyEffect::Files(_)))
}

fn section(lobby: &Lobby, id: &str) -> DocumentsSection {
    lobby.documents_section(id).expect("the section shows")
}

fn names(section: &DocumentsSection) -> Vec<String> {
    section
        .rows
        .iter()
        .map(|r| match r {
            DocumentRow::Kept { file, .. } => file.name.clone(),
            DocumentRow::Adding { name, .. } => format!("adding {name}"),
        })
        .collect()
}

/// Bytes added as a file, read and sent: the effect of its upload.
fn added(lobby: &mut Lobby, id: &str, name: &str, bytes: &[u8]) -> Vec<LobbyEffect> {
    let path = PathBuf::from(format!("/home/operator/{name}"));
    let effects = lobby
        .attach_paths(&composer(id), &[path], None)
        .expect("the add works");
    let Some(LobbyEffect::Files(FilesEffect::Read { local, .. })) = effects.first() else {
        panic!("a read from disk first: {effects:?}");
    };
    lobby.apply(LobbyEvent::Files(FilesEvent::Read {
        composer: composer(id),
        local: *local,
        result: Ok(Payload(bytes.to_vec().into())),
    }))
}

fn kept(id: &str, name: &str, bytes: u64) -> FileEntry {
    FileEntry {
        id: id.into(),
        name: name.into(),
        bytes,
        kind_text: "text".into(),
        ..FileEntry::default()
    }
}

#[test]
fn a_lobby_without_aemorph_documents_shows_no_section_and_asks_for_nothing() {
    for (files, documents) in [(true, false), (false, true), (false, false)] {
        let mut lobby = lobby_with(files, documents, &empty());
        assert!(
            !lobby.serves_documents(),
            "files {files}, documents {documents}"
        );
        let effects = lobby.open_aemorph_page(CALCULUS);
        assert!(!any_files(&effects), "no read of documents: {effects:?}");
        assert_eq!(lobby.documents_section(CALCULUS), None);
        assert!(lobby.follow_documents().is_empty());
        assert!(!lobby.attach_shown(&composer(CALCULUS), None));
        assert!(
            lobby
                .attach_paths(&composer(CALCULUS), &[PathBuf::from("/a.txt")], None)
                .is_err()
        );
        assert!(
            lobby
                .ask_remove_document(CALCULUS, &kept("f1", "a.txt", 5))
                .is_err()
        );
        assert_eq!(lobby.document_removal(), None);
        assert!(
            lobby.open_files(&store(CALCULUS)).is_empty(),
            "no read at all"
        );
    }
}

#[test]
fn the_page_reads_its_documents_each_time_it_opens_and_once_after_a_start() {
    let mut lobby = lobby_with(true, true, &empty());
    let effects = lobby.open_aemorph_page(CALCULUS);
    assert_eq!(reads(&effects), [Some(store(CALCULUS))]);
    assert_eq!(
        section(&lobby, CALCULUS).quiet.as_deref(),
        Some(words::READING)
    );
    // A read on its way is not asked again.
    assert!(reads(&lobby.open_aemorph_page(CALCULUS)).is_empty());
    let rest = lists_land(&mut lobby, effects, &empty(), &three());
    drop(rest);
    assert_eq!(section(&lobby, CALCULUS).count, Some(3));
    // Each later open reads again.
    assert_eq!(
        reads(&lobby.open_aemorph_page(CALCULUS)),
        [Some(store(CALCULUS))]
    );
    // The page of a new aemorph shows with no press on its row: the follow reads it once.
    let mut started = lobby_with(true, true, &empty());
    started.aemorphs.place = ChatPlace::Page(THESIS.to_string());
    let effects = started.follow_documents();
    assert_eq!(reads(&effects), [Some(store(THESIS))]);
    lists_land(&mut started, effects, &empty(), &empty());
    assert!(started.follow_documents().is_empty(), "read once");
    // The follow reads nothing on a chat.
    started.aemorphs.place = ChatPlace::Chat(THESIS.to_string());
    assert!(started.follow_documents().is_empty());
}

#[test]
fn each_document_is_a_row_and_a_section_with_none_says_its_quiet_line() {
    let lobby = documents(&three());
    let shown = section(&lobby, CALCULUS);
    assert_eq!(
        names(&shown),
        [
            "Thesis proposal.pdf",
            "Reading list.md",
            "Committee whiteboard.png"
        ]
    );
    assert_eq!(shown.count, Some(3));
    assert_eq!(shown.quiet, None);
    assert_eq!(shown.refusal, None);
    assert_eq!(shown.add_refusal, None);
    let DocumentRow::Kept { file, removing } = &shown.rows[0] else {
        panic!("a kept row")
    };
    assert!(!removing);
    assert_eq!(
        words::facts(file.kind(), file.bytes),
        "PDF · 1.3 MB",
        "its kind and its size"
    );
    let none = documents(&empty());
    let shown = section(&none, CALCULUS);
    assert!(shown.rows.is_empty());
    assert_eq!(shown.count, Some(0));
    assert_eq!(shown.quiet.as_deref(), Some(words::EMPTY));
}

#[test]
fn a_failed_read_says_why_and_a_later_one_keeps_the_rows() {
    let mut lobby = lobby_with(true, true, &empty());
    let effects = lobby.open_aemorph_page(CALCULUS);
    let failed = |lobby: &mut Lobby, effects: Vec<LobbyEffect>| {
        for effect in effects {
            if let LobbyEffect::Files(FilesEffect::List {
                store: Some(store),
                ticket,
            }) = effect
            {
                lobby.apply(LobbyEvent::Files(FilesEvent::Listed {
                    store: Some(store),
                    ticket,
                    result: Err(BrainError::Refused {
                        status: 404,
                        error: format!("no aemorph {CALCULUS}"),
                    }),
                }));
            }
        }
    };
    failed(&mut lobby, effects);
    let shown = section(&lobby, CALCULUS);
    assert!(shown.rows.is_empty());
    assert!(
        shown
            .quiet
            .as_deref()
            .is_some_and(|q| q.starts_with("The documents could not be read:")
                && q.contains(&format!("no aemorph {CALCULUS}")))
    );
    assert_eq!(shown.read_error, None);
    let effects = lobby.open_aemorph_page(CALCULUS);
    lists_land(&mut lobby, effects, &empty(), &three());
    let effects = lobby.open_aemorph_page(CALCULUS);
    failed(&mut lobby, effects);
    let shown = section(&lobby, CALCULUS);
    assert_eq!(shown.rows.len(), 3, "the last read's rows stay");
    assert!(
        shown
            .read_error
            .as_deref()
            .is_some_and(|q| q.starts_with("The documents could not be read again:"))
    );
}

#[test]
fn an_add_shows_its_row_on_its_way_then_the_kept_row_and_reads_the_list_again() {
    let mut lobby = documents(&three());
    let path = PathBuf::from("/home/operator/notes.md");
    let effects = lobby
        .attach_paths(&composer(CALCULUS), std::slice::from_ref(&path), None)
        .expect("the add works");
    let [LobbyEffect::Files(FilesEffect::Read { local, limit, .. })] = effects.as_slice() else {
        panic!("one read from disk: {effects:?}");
    };
    assert_eq!(*limit, 25_165_824, "the lobby's bound for one file");
    let local = *local;
    let row = |lobby: &Lobby| names(&section(lobby, CALCULUS)).last().cloned();
    assert_eq!(row(&lobby).as_deref(), Some("adding notes.md"));
    let effects = lobby.apply(LobbyEvent::Files(FilesEvent::Read {
        composer: composer(CALCULUS),
        local,
        result: Ok(Payload(b"hello".to_vec().into())),
    }));
    let [LobbyEffect::Files(FilesEffect::Upload { composer: to, .. })] = effects.as_slice() else {
        panic!("one upload: {effects:?}");
    };
    assert_eq!(to.store(), Some(store(CALCULUS)));
    assert_eq!(
        row(&lobby).as_deref(),
        Some("adding notes.md"),
        "on its way"
    );
    assert_eq!(section(&lobby, CALCULUS).count, Some(3));
    let effects = lobby.apply(LobbyEvent::Files(FilesEvent::Uploaded {
        composer: composer(CALCULUS),
        local,
        result: Ok(kept("f4", "notes.md", 5)),
    }));
    assert_eq!(reads(&effects), [Some(store(CALCULUS))], "the read again");
    let shown = section(&lobby, CALCULUS);
    assert_eq!(names(&shown).last().map(String::as_str), Some("notes.md"));
    assert_eq!(shown.count, Some(4), "the kept row at once");
    assert!(
        lobby
            .draft(&composer(CALCULUS))
            .is_some_and(|d| d.is_empty())
    );
    assert_eq!(
        lobby.file_list(&store(CALCULUS)).map(|l| l.bytes),
        Some(1_703_040)
    );
}

#[test]
fn a_file_over_a_limit_is_refused_before_its_send_with_the_lobbys_numbers() {
    let mut lobby = lobby_with(true, true, &small());
    on_page(&mut lobby, CALCULUS, &small());
    assert_eq!(lobby.file_limits().map(|l| l.file_max_bytes), Some(10));
    // Larger than one file's bound: refused at the read, before any upload.
    let effects = added(&mut lobby, CALCULUS, "big.txt", &[b'x'; 11]);
    assert!(effects.is_empty(), "no upload: {effects:?}");
    let shown = section(&lobby, CALCULUS);
    assert_eq!(
        shown.refusal.as_deref(),
        Some("big.txt is larger than 10 B.")
    );
    assert!(shown.rows.is_empty(), "the list stays as it was");
    assert_eq!(shown.quiet.as_deref(), Some(words::EMPTY));
    // The read from disk itself refuses a file past the bound.
    let effects = lobby
        .attach_paths(&composer(CALCULUS), &[PathBuf::from("/huge.pdf")], None)
        .expect("the add works");
    let Some(LobbyEffect::Files(FilesEffect::Read { local, .. })) = effects.first() else {
        panic!("a read");
    };
    let none = lobby.apply(LobbyEvent::Files(FilesEvent::Read {
        composer: composer(CALCULUS),
        local: *local,
        result: Err(ReadFailure::Larger(11)),
    }));
    assert!(none.is_empty());
    assert_eq!(
        section(&lobby, CALCULUS).refusal.as_deref(),
        Some("huge.pdf is larger than 10 B.")
    );
    // The documents together, and the count of documents.
    let mut full = lobby_with(true, true, &small());
    let mut two = small();
    two.files = vec![kept("f1", "a.txt", 7), kept("f2", "b.txt", 7)];
    two.bytes = 14;
    on_page(&mut full, CALCULUS, &two);
    let effects = full
        .attach_paths(&composer(CALCULUS), &[PathBuf::from("/c.txt")], None)
        .expect("the press works");
    assert!(effects.is_empty(), "no read: {effects:?}");
    assert_eq!(
        section(&full, CALCULUS).refusal.as_deref(),
        Some("You can attach up to 2 files.")
    );
    let mut one = small();
    one.files = vec![kept("f1", "a.txt", 7)];
    one.bytes = 7;
    let mut together = lobby_with(true, true, &small());
    on_page(&mut together, CALCULUS, &one);
    let effects = added(&mut together, CALCULUS, "c.txt", &[b'x'; 9]);
    assert!(effects.is_empty(), "no upload: {effects:?}");
    assert_eq!(
        section(&together, CALCULUS).refusal.as_deref(),
        Some("c.txt does not fit. The files can be up to 15 B together.")
    );
    assert_eq!(names(&section(&together, CALCULUS)), ["a.txt"]);
}

#[test]
fn a_lobby_refusal_of_an_add_shows_its_words_and_the_list_stays() {
    let mut lobby = documents(&three());
    let effects = added(&mut lobby, CALCULUS, "notes.md", b"hello");
    let Some(LobbyEffect::Files(FilesEffect::Upload { local, .. })) = effects.first() else {
        panic!("an upload: {effects:?}");
    };
    let words = format!("aemorph {CALCULUS} has 20 files");
    let effects = lobby.apply(LobbyEvent::Files(FilesEvent::Uploaded {
        composer: composer(CALCULUS),
        local: *local,
        result: Err(BrainError::Refused {
            status: 409,
            error: words.clone(),
        }),
    }));
    assert!(effects.is_empty(), "no read: {effects:?}");
    let shown = section(&lobby, CALCULUS);
    assert_eq!(shown.refusal, Some(words));
    assert_eq!(shown.count, Some(3));
    assert_eq!(shown.rows.len(), 3, "no row of the refused file");
    // The next add press takes the line away.
    lobby.clear_document_refusal(CALCULUS);
    assert_eq!(section(&lobby, CALCULUS).refusal, None);
}

#[test]
fn a_removal_confirms_first_and_sends_nothing_before_the_yes() {
    let mut lobby = documents(&three());
    let file = three().files[1].clone();
    let removal = lobby
        .ask_remove_document(CALCULUS, &file)
        .expect("the confirmation");
    assert_eq!(removal.title, "Remove Reading list.md?");
    assert!(
        removal
            .message
            .contains("Each chat of Calculus II loses Reading list.md.")
    );
    assert!(removal.message.contains("The file on your disk stays."));
    assert_eq!(removal.confirm_label, "Remove");
    assert_eq!((removal.aemorph(), removal.id()), (CALCULUS, "f2"));
    assert_eq!(lobby.document_removal(), Some(&removal));
    assert!(!lobby.is_removing(&store(CALCULUS), "f2"), "no call yet");
    // No: nothing goes.
    lobby.cancel_remove_document();
    assert_eq!(lobby.document_removal(), None);
    assert!(lobby.confirm_remove_document(removal.clone()).is_err());
    // Yes: one removal with `aemorph` and `id`.
    let removal = lobby
        .ask_remove_document(CALCULUS, &file)
        .expect("the confirmation");
    let effects = lobby
        .confirm_remove_document(removal.clone())
        .expect("the removal goes");
    assert_eq!(
        effects,
        [LobbyEffect::Files(FilesEffect::Remove {
            store: store(CALCULUS),
            id: "f2".into()
        })]
    );
    assert_eq!(store(CALCULUS).wire(), [("aemorph", CALCULUS.to_string())]);
    assert!(lobby.confirm_remove_document(removal).is_err(), "once");
    let shown = section(&lobby, CALCULUS);
    assert_eq!(
        shown.rows[1],
        DocumentRow::Kept {
            file: file.clone(),
            removing: true
        }
    );
    assert_eq!(
        lobby.ask_remove_document(CALCULUS, &file),
        Err("Reading list.md is already being removed.".into())
    );
}

#[test]
fn a_kept_removal_takes_the_row_at_once_and_reads_the_list_again() {
    let mut lobby = documents(&three());
    let file = three().files[0].clone();
    let removal = lobby.ask_remove_document(CALCULUS, &file).expect("asked");
    lobby.confirm_remove_document(removal).expect("sent");
    let effects = lobby.apply(LobbyEvent::Files(FilesEvent::Removed {
        store: store(CALCULUS),
        id: "f1".into(),
        result: Ok(()),
    }));
    assert_eq!(reads(&effects), [Some(store(CALCULUS))], "the read again");
    let shown = section(&lobby, CALCULUS);
    assert_eq!(
        names(&shown),
        ["Reading list.md", "Committee whiteboard.png"]
    );
    assert_eq!(shown.count, Some(2));
    assert_eq!(
        lobby.file_list(&store(CALCULUS)).map(|l| l.bytes),
        Some(1_703_035 - 1_284_733)
    );
    assert!(lobby.take_file_notices().is_empty());
}

#[test]
fn a_refused_removal_shows_the_lobbys_words_on_the_page_and_keeps_the_row() {
    let mut lobby = documents(&three());
    let file = three().files[2].clone();
    let removal = lobby.ask_remove_document(CALCULUS, &file).expect("asked");
    lobby.confirm_remove_document(removal).expect("sent");
    let words = format!("aemorph {CALCULUS} has no file f3");
    let effects = lobby.apply(LobbyEvent::Files(FilesEvent::Removed {
        store: store(CALCULUS),
        id: "f3".into(),
        result: Err(BrainError::Refused {
            status: 404,
            error: words.clone(),
        }),
    }));
    assert_eq!(reads(&effects), [Some(store(CALCULUS))], "the read again");
    let shown = section(&lobby, CALCULUS);
    assert_eq!(shown.refusal, Some(words));
    assert_eq!(shown.rows.len(), 3);
    assert!(!lobby.is_removing(&store(CALCULUS), "f3"));
    assert!(
        lobby.take_file_notices().is_empty(),
        "on the page, not a notice"
    );
}

#[test]
fn an_archived_and_an_updating_aemorph_still_take_an_add_and_a_removal() {
    let mut lobby = lobby_with(true, true, &empty());
    on_page(&mut lobby, OLD, &three());
    assert!(lobby.aemorph_summary(OLD).is_some_and(|a| a.archived));
    assert_eq!(section(&lobby, OLD).add_refusal, None);
    assert!(
        lobby
            .attach_paths(&composer(OLD), &[PathBuf::from("/a.txt")], None)
            .is_ok_and(|e| !e.is_empty())
    );
    assert!(lobby.ask_remove_document(OLD, &three().files[0]).is_ok());
    let mut lobby = documents(&three());
    let mut read = page();
    read.state = UPDATING.into();
    let effects = lobby.open_aemorph_page(CALCULUS);
    for effect in effects {
        if let LobbyEffect::Aemorphs(AemorphEffect::Read { aemorph, ticket }) = effect {
            lobby.apply(LobbyEvent::Aemorphs(AemorphEvent::Read {
                aemorph,
                ticket,
                result: Ok(read.clone()),
            }));
        }
    }
    assert!(lobby.aemorph_updating(CALCULUS));
    assert_eq!(section(&lobby, CALCULUS).add_refusal, None);
    assert!(
        lobby
            .attach_paths(&composer(CALCULUS), &[PathBuf::from("/a.txt")], None)
            .is_ok_and(|e| !e.is_empty())
    );
    let removal = lobby.ask_remove_document(CALCULUS, &three().files[0]);
    assert!(removal.is_ok_and(|r| lobby.confirm_remove_document(r).is_ok()));
}

/// The page of `id` opened a second time: the read of its documents is on its way.
fn read_on_its_way(lobby: &mut Lobby, id: &str) -> Vec<LobbyEffect> {
    let effects = lobby.open_aemorph_page(id);
    assert!(reads(&effects).contains(&Some(store(id))), "a read went");
    effects
}

fn lobby_goes(lobby: &mut Lobby) {
    lobby.apply(LobbyEvent::Absent {
        reason: "gone".into(),
        now: Instant::now(),
    });
}

#[test]
fn an_older_read_never_puts_a_removed_row_back_when_no_lobby_answers() {
    let mut lobby = documents(&three());
    let older = read_on_its_way(&mut lobby, CALCULUS);
    let file = three().files[0].clone();
    let removal = lobby.ask_remove_document(CALCULUS, &file).expect("asked");
    lobby.confirm_remove_document(removal).expect("sent");
    lobby_goes(&mut lobby);
    let effects = lobby.apply(LobbyEvent::Files(FilesEvent::Removed {
        store: store(CALCULUS),
        id: "f1".into(),
        result: Ok(()),
    }));
    assert!(
        reads(&effects).is_empty(),
        "no lobby answers: no read again"
    );
    // The read of before the removal lands now, with the three documents.
    lists_land(&mut lobby, older, &empty(), &three());
    assert_eq!(
        names(&section(&lobby, CALCULUS)),
        ["Reading list.md", "Committee whiteboard.png"],
        "the removed row stays out"
    );
}

#[test]
fn an_older_read_never_drops_a_kept_row_when_no_lobby_answers() {
    let mut lobby = documents(&three());
    let effects = added(&mut lobby, CALCULUS, "notes.md", b"hello");
    let [LobbyEffect::Files(FilesEffect::Upload { local, .. })] = effects.as_slice() else {
        panic!("one upload: {effects:?}");
    };
    let local = *local;
    let older = read_on_its_way(&mut lobby, CALCULUS);
    lobby_goes(&mut lobby);
    let effects = lobby.apply(LobbyEvent::Files(FilesEvent::Uploaded {
        composer: composer(CALCULUS),
        local,
        result: Ok(kept("f4", "notes.md", 5)),
    }));
    assert!(
        reads(&effects).is_empty(),
        "no lobby answers: no read again"
    );
    // The read of before the add lands now, with the three documents.
    lists_land(&mut lobby, older, &empty(), &three());
    let shown = section(&lobby, CALCULUS);
    assert_eq!(names(&shown).last().map(String::as_str), Some("notes.md"));
    assert_eq!(shown.count, Some(4), "the kept row stays");
}

#[test]
fn the_presses_are_off_while_no_lobby_answers() {
    let mut lobby = documents(&three());
    lobby.apply(LobbyEvent::Absent {
        reason: "gone".into(),
        now: Instant::now(),
    });
    let shown = section(&lobby, CALCULUS);
    assert!(shown.add_refusal.is_some());
    assert_eq!(shown.rows.len(), 3, "the last list stays");
    assert!(
        lobby
            .ask_remove_document(CALCULUS, &three().files[0])
            .is_err()
    );
}

#[test]
fn the_files_of_a_chat_and_the_composers_do_not_change() {
    let mut lobby = documents(&three());
    let chat = chat_of(CALCULUS, RATIO);
    let chat_store = FileStore::of(&chat);
    assert_eq!(
        chat_store,
        FileStore::Aemorph(CALCULUS.into(), ThreadId::parse(RATIO).unwrap())
    );
    assert_eq!(
        chat_store.wire(),
        [
            ("aemorph", CALCULUS.to_string()),
            ("thread", RATIO.to_string())
        ]
    );
    assert_ne!(chat_store, store(CALCULUS));
    assert_eq!(
        lobby.file_list(&chat_store),
        None,
        "the documents are not its files"
    );
    // The composers keep their stores.
    assert_eq!(
        Composer::Chat(chat.clone()).store(),
        Some(chat_store.clone())
    );
    assert_eq!(
        Composer::Documents("task-1".into()).store(),
        Some(FileStore::session("task-1"))
    );
    let home = ChatKey {
        home: ChatHome::Home,
        thread: ThreadId::parse(RATIO).unwrap(),
    };
    assert_eq!(FileStore::of(&home).wire(), [("thread", RATIO.to_string())]);
    assert_eq!(composer(CALCULUS).task(), None);
    // A chat's refused chip stays on its chip; only the documents move a refusal to the line.
    let _ = lobby.open_thread(&chat);
    let effects = lobby
        .attach_bytes(
            &Composer::Chat(chat.clone()),
            "empty.txt",
            Payload(Vec::new().into()),
            None,
        )
        .expect("the attach works");
    assert!(effects.is_empty());
    let draft = lobby
        .draft(&Composer::Chat(chat.clone()))
        .expect("the chat's draft");
    assert_eq!(draft.refusal(), Some("empty.txt is empty."));
    assert_eq!(section(&lobby, CALCULUS).refusal, None);
    // A chat's refused removal is still a notice, not the section's line.
    lobby.apply(LobbyEvent::Files(FilesEvent::Removed {
        store: chat_store,
        id: "f9".into(),
        result: Err(BrainError::Refused {
            status: 404,
            error: "no file".into(),
        }),
    }));
    assert_eq!(lobby.take_file_notices().len(), 1);
    assert_eq!(section(&lobby, CALCULUS).refusal, None);
}

/// A fake lobby that keeps documents: the index, the aemorphs, one page, and the file routes.
fn documents_lobby() -> crate::test_support::FakeServer {
    use crate::test_support::{FakeServer, respond};
    FakeServer::start(|request, stream| {
        let route = request.path.split('?').next().unwrap_or_default();
        let answer = match (request.method.as_str(), route) {
            ("GET", "/sessions") => serde_json::json!({
                "current": null,
                "sessions": [],
                "capabilities": capabilities(true, true),
            })
            .to_string(),
            ("GET", "/aemorphs") => fixture("aemorphs.json"),
            ("GET", "/aemorph") => fixture("aemorph-keeper.json"),
            ("GET", "/chat/threads") => r#"{"threads": []}"#.to_string(),
            ("POST", "/files") => {
                r#"{"file": {"id": "f4", "name": "notes.md", "bytes": 5, "kind": "text"}}"#
                    .to_string()
            }
            ("GET", "/files") => fixture("files-limits.json"),
            ("POST", "/files/remove") => r#"{"removed": {"id": "f4", "when": "w"}}"#.to_string(),
            _ => r#"{"ok": false, "error": "unknown"}"#.to_string(),
        };
        respond(stream, 200, &answer)
    })
}

#[test]
fn the_four_calls_of_the_documents_go_through_the_driver_with_aemorph_and_no_thread() {
    use crate::brain::BrainRoot;
    use crate::driver::{LobbyDriver, LobbyTiming};
    use crate::test_support::{live_pid, temp_root, write_lobby};
    use std::time::Duration;
    let server = documents_lobby();
    let dir = temp_root("aemorph-documents");
    write_lobby(&dir, "127.0.0.1", server.port, live_pid(), "tok-SECRET");
    let timing = LobbyTiming {
        poll: Duration::from_secs(60),
        absent_poll: Duration::from_millis(20),
    };
    let mut driver = LobbyDriver::with_timing(BrainRoot::at(&dir), Box::new(|| {}), timing);
    let mut lobby = Lobby::new();
    let pump = |driver: &mut LobbyDriver, lobby: &mut Lobby, done: &dyn Fn(&Lobby) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !done(lobby) && Instant::now() < deadline {
            driver.pump(lobby);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(done(lobby), "the lobby did not get there in time");
    };
    driver.start();
    pump(&mut driver, &mut lobby, &|l| {
        l.serves_documents() && l.file_limits().is_some()
    });
    let effects = lobby.follow_aemorphs();
    driver.run(effects);
    pump(&mut driver, &mut lobby, &|l| {
        l.aemorph_summary(CALCULUS).is_some()
    });
    let effects = lobby.open_aemorph_page(CALCULUS);
    driver.run(effects);
    pump(&mut driver, &mut lobby, &|l| {
        l.documents_section(CALCULUS)
            .is_some_and(|s| s.count == Some(0))
    });
    let effects = lobby
        .attach_bytes(
            &composer(CALCULUS),
            "notes.md",
            Payload(b"hello".to_vec().into()),
            None,
        )
        .expect("the add works");
    driver.run(effects);
    pump(&mut driver, &mut lobby, &|l| {
        l.draft(&composer(CALCULUS)).is_some_and(|d| d.is_empty())
    });
    let removal = lobby
        .ask_remove_document(CALCULUS, &kept("f4", "notes.md", 5))
        .expect("asked");
    let effects = lobby.confirm_remove_document(removal).expect("sent");
    driver.run(effects);
    pump(&mut driver, &mut lobby, &|l| {
        !l.is_removing(&store(CALCULUS), "f4")
    });
    driver.stop();
    let requests: Vec<_> = server
        .requests()
        .into_iter()
        .filter(|r| r.path.starts_with("/files") && r.path != "/files")
        .collect();
    let routes: Vec<String> = requests
        .iter()
        .map(|r| format!("{} {}", r.method, r.path))
        .collect();
    assert!(routes.contains(&format!("GET /files?aemorph={CALCULUS}")));
    assert!(routes.contains(&format!("POST /files?aemorph={CALCULUS}&name=notes.md")));
    assert!(routes.contains(&"POST /files/remove".to_string()));
    for request in &requests {
        assert!(!request.path.contains("thread="), "{}", request.path);
        assert!(!request.path.contains("task="), "{}", request.path);
    }
    let remove = requests
        .iter()
        .find(|r| r.path == "/files/remove")
        .expect("the removal");
    let body: serde_json::Value = serde_json::from_slice(&remove.body).expect("json");
    assert_eq!(body, serde_json::json!({"aemorph": CALCULUS, "id": "f4"}));
}
