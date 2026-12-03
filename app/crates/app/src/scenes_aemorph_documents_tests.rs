//! The documents of an aemorph driven through `rune::Runtime`: the gate (no section, no read),
//! the section between Memory and Chats with its count and its press, each row with its kind, its
//! size and a Remove that names the document, the empty line, a file on its way, the limit
//! refusal before a send, a lobby refusal on an add and on a removal, the confirmation before a
//! removal with no call before its yes, and the read again at each open, after an add and after a
//! removal. The file dialog never opens: an add lands as the dialog's answer would.

use super::*;
use crate::scenes::aemorph_page::aemorph_page_full;
use crate::scenes::aemorph_steer::aemorph_steer;
use crate::scenes::aemorphs::THESIS;
use crate::scenes::tests::{click, disabled, keys, runtime, settle};
use console::attach::{Composer, Payload, ReadFailure};
use console::chat_key::FileStore;
use console::lobby::{FilesEffect, FilesEvent, LobbyEffect, LobbyEvent};
use console::models::FileEntry;
use console::record::aemorph_documents::{ADDING, EMPTY, REMOVING};
use console::wire::BrainError;
use rune::Runtime;
use std::path::PathBuf;

fn has(rt: &Runtime<State>, key: &str) -> bool {
    keys(rt).iter().any(|k| k == key)
}

/// The text, else the label, of the first element keyed `key`.
fn words(rt: &Runtime<State>, key: &str) -> String {
    let e = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key}"));
    e.text.or(e.label).unwrap_or_default()
}

/// The label of the first element keyed `key`.
fn label(rt: &Runtime<State>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .and_then(|e| e.label)
        .unwrap_or_else(|| panic!("no label keyed {key}"))
}

/// The top edge of the element keyed `key`.
fn top(rt: &Runtime<State>, key: &str) -> f32 {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .map(|e| e.rect[1])
        .unwrap_or_else(|| panic!("no element keyed {key}"))
}

/// The texts of the elements inside the element keyed `key`, joined by a space.
fn texts_in(rt: &Runtime<State>, key: &str) -> String {
    let texts: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| e.path.split('/').any(|part| part == key))
        .filter_map(|e| e.text)
        .collect();
    texts.join(" ")
}

/// The lobby's answer `event` lands as the pump lands it.
fn land(rt: &mut Runtime<State>, event: LobbyEvent) {
    rt.update(move |s, tx| {
        s.apply_lobby(event);
        s.settle(tx);
    });
    settle(rt);
}

/// The effects that the presses queued, and none after.
fn queued(rt: &mut Runtime<State>) -> Vec<LobbyEffect> {
    std::mem::take(&mut rt.state.lobby_queued)
}

fn documents() -> FileStore {
    FileStore::AemorphDocuments(THESIS.to_string())
}

fn composer() -> Composer {
    Composer::AemorphDocuments(THESIS.to_string())
}

/// The reads of the documents among `effects`.
fn reads(effects: &[LobbyEffect]) -> usize {
    effects
        .iter()
        .filter(|e| {
            matches!(e, LobbyEffect::Files(FilesEffect::List { store: Some(s), .. }) if *s == documents())
        })
        .count()
}

/// The removals among `effects`: their store and id.
fn removals(effects: &[LobbyEffect]) -> Vec<(FileStore, String)> {
    effects
        .iter()
        .filter_map(|e| match e {
            LobbyEffect::Files(FilesEffect::Remove { store, id }) => {
                Some((store.clone(), id.clone()))
            }
            _ => None,
        })
        .collect()
}

/// A file from disk as the file dialog's answer gives it: the local id of its read.
fn add(rt: &mut Runtime<State>, name: &str) -> u64 {
    let path = PathBuf::from(format!("/home/operator/{name}"));
    rt.update(move |s, tx| s.attach_paths(&composer(), std::slice::from_ref(&path), tx));
    settle(rt);
    queued(rt)
        .iter()
        .find_map(|e| match e {
            LobbyEffect::Files(FilesEffect::Read { local, .. }) => Some(*local),
            _ => None,
        })
        .expect("a read from disk")
}

/// The yes of the removal of `id`, after its press: the removal that it sends.
fn remove(rt: &mut Runtime<State>, id: &str) -> Vec<(FileStore, String)> {
    click(rt, &format!("aemorph-document-remove-{id}"));
    assert!(matches!(rt.state.dialog, Dialog::RemoveDocument(_)));
    assert!(removals(&queued(rt)).is_empty(), "no call before the yes");
    click(rt, "dialog-confirm");
    removals(&queued(rt))
}

#[test]
fn a_lobby_without_aemorph_documents_draws_no_section_and_reads_none() {
    for scene in [aemorph_page_full as fn(&mut State), aemorph_steer] {
        let mut rt = runtime(scene);
        assert!(!rt.state.lobby.serves_documents());
        assert!(!has(&rt, "aemorph-documents"));
        assert!(!has(&rt, "aemorph-documents-add"));
        let id = rt.state.lobby.aemorphs()[0].id.clone();
        rt.update(move |s, tx| s.open_aemorph(&id, tx));
        let effects = queued(&mut rt);
        assert!(
            !effects.iter().any(|e| matches!(e, LobbyEffect::Files(_))),
            "no call of the files: {effects:?}"
        );
    }
}

#[test]
fn the_section_sits_after_memory_and_before_chats_with_its_count_and_its_press() {
    let rt = runtime(aemorph_documents);
    assert!(rt.state.lobby.serves_documents());
    let (memory, section, chats) = (
        top(&rt, "aemorph-memory"),
        top(&rt, "aemorph-documents"),
        top(&rt, "aemorph-page-chats"),
    );
    assert!(
        memory < section && section < chats,
        "{memory} {section} {chats}"
    );
    assert_eq!(words(&rt, "aemorph-documents-count"), "3");
    assert_eq!(label(&rt, "aemorph-documents-add"), "Add document…");
    assert!(!disabled(&rt, "aemorph-documents-add"));
    assert!(!has(&rt, "aemorph-documents-refusal"));
}

#[test]
fn each_document_is_a_row_with_its_kind_its_size_and_a_remove_that_names_it() {
    let rt = runtime(aemorph_documents);
    assert_eq!(
        label(&rt, "aemorph-document-f1"),
        "Thesis proposal.pdf, PDF · 1.3 MB"
    );
    assert_eq!(
        label(&rt, "aemorph-document-f2"),
        "Reading list.md, Text · 6.2 KB"
    );
    assert_eq!(
        label(&rt, "aemorph-document-f3"),
        "Committee whiteboard.png, Image · 412.1 KB"
    );
    let row = texts_in(&rt, "aemorph-document-f1");
    assert!(
        row.contains("Thesis proposal.pdf") && row.contains("PDF · 1.3 MB"),
        "{row}"
    );
    assert!(row.contains("Remove"), "the press's words: {row}");
    assert_eq!(
        label(&rt, "aemorph-document-remove-f2"),
        "Remove Reading list.md…"
    );
    assert!(!has(&rt, "aemorph-documents-empty"));
}

#[test]
fn a_section_with_no_document_says_its_quiet_line() {
    let rt = runtime(aemorph_documents_empty);
    assert_eq!(words(&rt, "aemorph-documents-empty"), EMPTY);
    assert_eq!(words(&rt, "aemorph-documents-count"), "0");
    assert!(
        !keys(&rt)
            .iter()
            .any(|k| k.starts_with("aemorph-document-f"))
    );
}

#[test]
fn the_confirmation_names_the_document_and_its_cancel_sends_nothing() {
    let mut rt = runtime(aemorph_document_remove);
    assert!(has(&rt, "remove-document-dialog"));
    let said = words(&rt, "remove-document-words");
    assert!(
        said.contains("Each chat of Thesis notes loses Reading list.md."),
        "{said}"
    );
    assert!(said.contains("The file on your disk stays."), "{said}");
    queued(&mut rt);
    click(&mut rt, "dialog-cancel");
    assert_eq!(rt.state.dialog, Dialog::Closed);
    assert_eq!(rt.state.lobby.document_removal(), None);
    assert!(
        removals(&queued(&mut rt)).is_empty(),
        "Cancel sends nothing"
    );
}

#[test]
fn a_removal_goes_once_after_its_yes_and_its_row_goes_with_a_read_again() {
    let mut rt = runtime(aemorph_documents);
    queued(&mut rt);
    let sent = remove(&mut rt, "f2");
    assert_eq!(sent, [(documents(), "f2".to_string())]);
    assert_eq!(
        label(&rt, "aemorph-document-f2"),
        "Removing Reading list.md"
    );
    assert!(texts_in(&rt, "aemorph-document-f2").contains(REMOVING));
    assert!(!has(&rt, "aemorph-document-remove-f2"), "no second press");
    land(
        &mut rt,
        LobbyEvent::Files(FilesEvent::Removed {
            store: documents(),
            id: "f2".into(),
            result: Ok(()),
        }),
    );
    assert!(!has(&rt, "aemorph-document-f2"), "the row goes");
    assert_eq!(words(&rt, "aemorph-documents-count"), "2");
    assert_eq!(reads(&queued(&mut rt)), 1, "the read again after a removal");
}

#[test]
fn a_refused_removal_shows_the_lobbys_words_and_keeps_the_row() {
    let mut rt = runtime(aemorph_documents);
    queued(&mut rt);
    remove(&mut rt, "f3");
    let refused = format!("aemorph {THESIS} has no file f3");
    land(
        &mut rt,
        LobbyEvent::Files(FilesEvent::Removed {
            store: documents(),
            id: "f3".into(),
            result: Err(BrainError::Refused {
                status: 404,
                error: refused.clone(),
            }),
        }),
    );
    assert_eq!(words(&rt, "aemorph-documents-refusal"), refused);
    assert!(has(&rt, "aemorph-document-remove-f3"), "the row stays");
    assert!(
        rt.state.toasts.items().is_empty(),
        "on the page, not a toast"
    );
}

#[test]
fn an_add_shows_its_row_on_its_way_then_the_kept_row_and_reads_again() {
    let mut rt = runtime(aemorph_documents);
    queued(&mut rt);
    let local = add(&mut rt, "notes.md");
    let row = format!("aemorph-document-adding-{local}");
    assert_eq!(label(&rt, &row), "Adding notes.md");
    assert!(texts_in(&rt, &row).contains(ADDING));
    land(
        &mut rt,
        LobbyEvent::Files(FilesEvent::Read {
            composer: composer(),
            local,
            result: Ok(Payload(b"hello".to_vec().into())),
        }),
    );
    let uploads = queued(&mut rt)
        .into_iter()
        .filter(|e| matches!(e, LobbyEffect::Files(FilesEffect::Upload { .. })))
        .count();
    assert_eq!(uploads, 1);
    assert!(has(&rt, &row), "still on its way");
    let kept = FileEntry {
        id: "f4".into(),
        name: "notes.md".into(),
        bytes: 5,
        kind_text: "text".into(),
        ..FileEntry::default()
    };
    land(
        &mut rt,
        LobbyEvent::Files(FilesEvent::Uploaded {
            composer: composer(),
            local,
            result: Ok(kept),
        }),
    );
    assert!(!has(&rt, &row));
    assert_eq!(label(&rt, "aemorph-document-f4"), "notes.md, Text · 5 B");
    assert_eq!(words(&rt, "aemorph-documents-count"), "4");
    assert_eq!(reads(&queued(&mut rt)), 1, "the read again after an add");
}

#[test]
fn a_file_over_the_lobbys_bound_is_refused_before_its_send() {
    let mut rt = runtime(aemorph_documents);
    queued(&mut rt);
    let local = add(&mut rt, "lecture.mov");
    land(
        &mut rt,
        LobbyEvent::Files(FilesEvent::Read {
            composer: composer(),
            local,
            result: Err(ReadFailure::Larger(30_000_000)),
        }),
    );
    assert!(queued(&mut rt).is_empty(), "no upload");
    assert_eq!(
        words(&rt, "aemorph-documents-refusal"),
        "lecture.mov is larger than 25.2 MB."
    );
    assert!(!has(&rt, &format!("aemorph-document-adding-{local}")));
    assert_eq!(words(&rt, "aemorph-documents-count"), "3", "the list stays");
}

#[test]
fn a_lobby_refusal_of_an_add_shows_its_words_and_the_list_stays() {
    let mut rt = runtime(aemorph_documents);
    queued(&mut rt);
    let local = add(&mut rt, "notes.md");
    land(
        &mut rt,
        LobbyEvent::Files(FilesEvent::Read {
            composer: composer(),
            local,
            result: Ok(Payload(b"hello".to_vec().into())),
        }),
    );
    queued(&mut rt);
    let refused = format!("aemorph {THESIS} has 20 files");
    land(
        &mut rt,
        LobbyEvent::Files(FilesEvent::Uploaded {
            composer: composer(),
            local,
            result: Err(BrainError::Refused {
                status: 409,
                error: refused.clone(),
            }),
        }),
    );
    assert_eq!(words(&rt, "aemorph-documents-refusal"), refused);
    assert_eq!(words(&rt, "aemorph-documents-count"), "3");
    assert!(!has(&rt, &format!("aemorph-document-adding-{local}")));
    assert_eq!(reads(&queued(&mut rt)), 0);
}

#[test]
fn the_page_reads_its_documents_each_time_it_opens() {
    let mut rt = runtime(aemorph_documents);
    queued(&mut rt);
    rt.update(|s, tx| s.open_aemorph(THESIS, tx));
    assert_eq!(reads(&queued(&mut rt)), 1);
}

#[test]
fn the_presses_are_off_while_no_lobby_answers() {
    let mut rt = runtime(aemorph_documents);
    land(
        &mut rt,
        LobbyEvent::Absent {
            reason: "gone".into(),
            now: std::time::Instant::now(),
        },
    );
    assert!(disabled(&rt, "aemorph-documents-add"));
    assert!(disabled(&rt, "aemorph-document-remove-f1"));
    assert_eq!(
        words(&rt, "aemorph-documents-count"),
        "3",
        "the last list stays"
    );
}
