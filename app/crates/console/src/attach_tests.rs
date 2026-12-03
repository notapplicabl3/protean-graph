use super::*;
use crate::record::files::FILES_LOADING;

const MB: u64 = 1_000_000;

fn room(files: u64, bytes: u64) -> Option<Room> {
    Some(Room {
        limits: FileLimits {
            max_files: 3,
            max_bytes: 10 * MB,
            file_max_bytes: 4 * MB,
        },
        files,
        bytes,
    })
}

fn bytes(n: usize) -> Payload {
    Payload(vec![7u8; n].into())
}

fn entry(id: &str, name: &str, size: u64, kind: &str) -> FileEntry {
    FileEntry {
        id: id.into(),
        name: name.into(),
        bytes: size,
        kind_text: kind.into(),
        ..FileEntry::default()
    }
}

/// Adds `path` and gives the read's local id; the read asks for the file limit.
fn add(draft: &mut AttachDraft, path: &str, room: Option<Room>) -> u64 {
    let effects = draft.apply(DraftEvent::AddPath(path.into()), room);
    let [
        DraftEffect::Read {
            local,
            path: read,
            limit,
        },
    ] = effects.as_slice()
    else {
        panic!("one read: {effects:?}")
    };
    assert_eq!((read.to_str(), *limit), (Some(path), 4 * MB));
    *local
}

fn phase(draft: &AttachDraft, local: u64) -> FilePhase {
    draft
        .files()
        .iter()
        .find(|f| f.local == local)
        .map(|f| f.phase.clone())
        .expect("the file")
}

fn refused(draft: &AttachDraft, local: u64) -> String {
    match phase(draft, local) {
        FilePhase::Refused(why) => why,
        other => panic!("not refused: {other:?}"),
    }
}

#[test]
fn a_file_is_read_then_sent_then_attached_with_its_id() {
    let mut draft = AttachDraft::default();
    let local = add(&mut draft, "/tmp/a/brief.pdf", room(0, 0));
    assert_eq!(phase(&draft, local), FilePhase::Reading);
    assert_eq!(draft.files()[0].name, "brief.pdf", "the name has no path");
    let effects = draft.apply(
        DraftEvent::Read {
            local,
            result: Ok(bytes(1200)),
        },
        room(0, 0),
    );
    assert_eq!(
        effects,
        [DraftEffect::Upload {
            local,
            name: "brief.pdf".into(),
            bytes: bytes(1200)
        }]
    );
    assert_eq!(phase(&draft, local), FilePhase::Sending { bytes: 1200 });
    let kept = entry("f1", "brief.pdf", 1200, "pdf");
    let effects = draft.apply(
        DraftEvent::Uploaded {
            local,
            result: Ok(kept.clone()),
        },
        room(0, 0),
    );
    assert!(effects.is_empty());
    assert_eq!(phase(&draft, local), FilePhase::Attached(kept));
    assert_eq!(draft.ids(), ["f1"]);
}

#[test]
fn each_local_refusal_has_its_words_and_stays_until_removed() {
    let mut draft = AttachDraft::default();
    // Larger than the file limit: the driver read stops at the limit.
    let big = add(&mut draft, "/x/big.mov", room(0, 0));
    draft.apply(
        DraftEvent::Read {
            local: big,
            result: Err(ReadFailure::Larger(9 * MB)),
        },
        room(0, 0),
    );
    assert_eq!(refused(&draft, big), "big.mov is larger than 4.0 MB.");
    // Empty, and unreadable.
    let blank = add(&mut draft, "/x/blank.txt", room(0, 0));
    draft.apply(
        DraftEvent::Read {
            local: blank,
            result: Ok(bytes(0)),
        },
        room(0, 0),
    );
    assert_eq!(refused(&draft, blank), "blank.txt is empty.");
    let locked = add(&mut draft, "/x/locked.key", room(0, 0));
    draft.apply(
        DraftEvent::Read {
            local: locked,
            result: Err(ReadFailure::Unreadable("permission denied".into())),
        },
        room(0, 0),
    );
    assert_eq!(
        refused(&draft, locked),
        "locked.key could not be read. Try again."
    );
    // The refusals stay as chips; the newest one is the refusal line (S19).
    assert_eq!(draft.files().len(), 3);
    assert_eq!(
        draft.refusal(),
        Some("locked.key could not be read. Try again.")
    );
    assert!(draft.ids().is_empty());
    draft.apply(DraftEvent::Remove { local: locked }, room(0, 0));
    assert_eq!(draft.refusal(), Some("blank.txt is empty."));
    draft.apply(DraftEvent::Remove { local: blank }, room(0, 0));
    draft.apply(DraftEvent::Remove { local: big }, room(0, 0));
    assert!(draft.is_empty() && draft.refusal().is_none());
}

#[test]
fn the_count_and_the_bytes_together_count_the_session_and_the_draft() {
    let mut draft = AttachDraft::default();
    // The session holds two files and 7 MB: one more file fits, and 3 MB.
    let one = add(&mut draft, "/x/one.txt", room(2, 7 * MB));
    let effects = draft.apply(DraftEvent::AddPath("/x/two.txt".into()), room(2, 7 * MB));
    assert!(effects.is_empty(), "the count refuses before a read");
    let two = draft.files()[1].local;
    assert_eq!(refused(&draft, two), "You can attach up to 3 files.");
    // A refused file does not count: a third file still cannot come, but the first goes.
    draft.apply(
        DraftEvent::Read {
            local: one,
            result: Ok(bytes(3 * MB as usize)),
        },
        room(2, 7 * MB),
    );
    assert_eq!(
        phase(&draft, one),
        FilePhase::Sending { bytes: 3 * MB },
        "7 MB and 3 MB is the 10 MB limit, not past it"
    );
    let mut other = AttachDraft::default();
    let three = add(&mut other, "/x/three.txt", room(1, 7 * MB));
    other.apply(
        DraftEvent::Read {
            local: three,
            result: Ok(bytes(3 * MB as usize + 1)),
        },
        room(1, 7 * MB),
    );
    assert_eq!(
        refused(&other, three),
        "three.txt does not fit. The files can be up to 10.0 MB together."
    );
}

#[test]
fn a_lobby_refusal_shows_the_lobbys_words_and_no_answer_says_so() {
    let mut draft = AttachDraft::default();
    let full = add(&mut draft, "/x/full.txt", room(0, 0));
    draft.apply(
        DraftEvent::Read {
            local: full,
            result: Ok(bytes(10)),
        },
        room(0, 0),
    );
    draft.apply(
        DraftEvent::Uploaded {
            local: full,
            result: Err(BrainError::Refused {
                status: 409,
                error: "session task-1 has 20 files".into(),
            }),
        },
        room(0, 0),
    );
    assert_eq!(refused(&draft, full), "session task-1 has 20 files");
    let lost = add(&mut draft, "/x/lost.txt", room(0, 0));
    draft.apply(
        DraftEvent::Read {
            local: lost,
            result: Ok(bytes(10)),
        },
        room(0, 0),
    );
    draft.apply(
        DraftEvent::Uploaded {
            local: lost,
            result: Err(BrainError::Transport("closed".into())),
        },
        room(0, 0),
    );
    assert_eq!(
        refused(&draft, lost),
        "lost.txt was not sent: no answer: closed"
    );
}

#[test]
fn send_is_refused_while_a_file_loads_and_allowed_after() {
    let mut draft = AttachDraft::default();
    assert_eq!(draft.send_refusal(), None);
    let local = add(&mut draft, "/x/a.txt", room(0, 0));
    assert_eq!(draft.send_refusal(), Some(FILES_LOADING));
    draft.apply(
        DraftEvent::Read {
            local,
            result: Ok(bytes(5)),
        },
        room(0, 0),
    );
    assert_eq!(draft.send_refusal(), Some("Files are still loading"));
    draft.apply(
        DraftEvent::Uploaded {
            local,
            result: Ok(entry("f1", "a.txt", 5, "text")),
        },
        room(0, 0),
    );
    assert_eq!(draft.send_refusal(), None);
    // A refused file does not hold Send.
    let bad = add(&mut draft, "/x/b.txt", room(0, 0));
    draft.apply(
        DraftEvent::Read {
            local: bad,
            result: Ok(bytes(0)),
        },
        room(0, 0),
    );
    assert_eq!(draft.send_refusal(), None);
}

/// A draft with `f1` attached.
fn attached() -> (AttachDraft, u64) {
    let mut draft = AttachDraft::default();
    let local = add(&mut draft, "/x/a.txt", room(0, 0));
    draft.apply(
        DraftEvent::Read {
            local,
            result: Ok(bytes(5)),
        },
        room(0, 0),
    );
    draft.apply(
        DraftEvent::Uploaded {
            local,
            result: Ok(entry("f1", "a.txt", 5, "text")),
        },
        room(0, 0),
    );
    (draft, local)
}

#[test]
fn the_draft_clears_only_when_the_brain_takes_the_send() {
    let (mut draft, _) = attached();
    draft.apply(DraftEvent::Sent { press: PressId(4) }, room(0, 0));
    assert_eq!(draft.sent_press(), Some(PressId(4)));
    // A file added while the send is on its way is not part of it.
    let later = add(&mut draft, "/x/later.txt", room(0, 0));
    // Another press's answer changes nothing.
    draft.apply(DraftEvent::Accepted { press: PressId(5) }, room(0, 0));
    assert_eq!(draft.ids(), ["f1"]);
    // A refusal keeps the files, and the send can go again.
    draft.apply(DraftEvent::Declined { press: PressId(4) }, room(0, 0));
    assert_eq!(
        (draft.ids(), draft.sent_press()),
        (vec!["f1".to_string()], None)
    );
    draft.apply(DraftEvent::Sent { press: PressId(6) }, room(0, 0));
    draft.apply(DraftEvent::Accepted { press: PressId(6) }, room(0, 0));
    assert!(draft.ids().is_empty(), "the taken files leave the draft");
    assert_eq!(draft.files().len(), 1);
    assert_eq!(phase(&draft, later), FilePhase::Reading);
}

#[test]
fn an_answer_for_a_removed_file_changes_nothing() {
    let mut draft = AttachDraft::default();
    let local = add(&mut draft, "/x/a.txt", room(0, 0));
    draft.apply(DraftEvent::Remove { local }, room(0, 0));
    let effects = draft.apply(
        DraftEvent::Read {
            local,
            result: Ok(bytes(5)),
        },
        room(0, 0),
    );
    assert!(effects.is_empty() && draft.is_empty());
    // A new file gets a new local id.
    let next = add(&mut draft, "/x/b.txt", room(0, 0));
    assert_ne!(next, local);
}

#[test]
fn bytes_from_the_clipboard_are_checked_and_sent_at_once() {
    let mut draft = AttachDraft::default();
    let effects = draft.apply(
        DraftEvent::AddBytes {
            name: "Pasted image 09.05.00.png".into(),
            bytes: bytes(64),
        },
        room(0, 0),
    );
    let [
        DraftEffect::Upload {
            name, bytes: sent, ..
        },
    ] = effects.as_slice()
    else {
        panic!("one upload: {effects:?}")
    };
    assert_eq!(
        (name.as_str(), sent.0.len()),
        ("Pasted image 09.05.00.png", 64)
    );
    assert!(draft.is_loading());
}

#[test]
fn with_no_limits_a_file_is_refused_in_words() {
    let mut draft = AttachDraft::default();
    let effects = draft.apply(DraftEvent::AddPath("/x/a.txt".into()), None);
    assert!(effects.is_empty());
    assert_eq!(
        refused(&draft, draft.files()[0].local),
        "The lobby has not given its file limits yet."
    );
}

#[test]
fn the_batch_status_and_the_note_of_a_file_of_kind_other() {
    let mut draft = AttachDraft::default();
    let a = add(&mut draft, "/x/a.step", room(0, 0));
    let b = add(&mut draft, "/x/b.txt", room(0, 0));
    assert_eq!(draft.status().as_deref(), Some("Loading 2 files"));
    for (local, kind) in [(a, "other"), (b, "text")] {
        draft.apply(
            DraftEvent::Read {
                local,
                result: Ok(bytes(5)),
            },
            room(0, 0),
        );
        draft.apply(
            DraftEvent::Uploaded {
                local,
                result: Ok(entry(&format!("f{local}"), "x", 5, kind)),
            },
            room(0, 0),
        );
    }
    assert_eq!(draft.status().as_deref(), Some("2 files attached"));
    assert_eq!(
        draft.other_note(),
        Some("The chat seat cannot read this kind of file.")
    );
    // A new add after the batch settled starts a new batch.
    add(&mut draft, "/x/c.txt", room(0, 0));
    assert_eq!(draft.status().as_deref(), Some("Loading 1 file"));
    draft.apply(DraftEvent::Remove { local: a }, room(0, 0));
    assert_eq!(draft.other_note(), None);
}

#[test]
fn a_payload_prints_its_count_and_never_its_bytes() {
    let payload = Payload(b"SECRET bytes".to_vec().into());
    let text = format!("{payload:?}");
    assert_eq!(text, "Payload(12 bytes)");
    assert_eq!(Composer::Thought("t".into()).task(), Some("t"));
    assert_eq!(Composer::Home.task(), None);
}

/// One more file of the draft, attached as `id`: its local id.
fn attach_another(draft: &mut AttachDraft, id: &str) -> u64 {
    let local = add(draft, &format!("/x/{id}.txt"), room(0, 0));
    let read = Ok(bytes(5));
    draft.apply(
        DraftEvent::Read {
            local,
            result: read,
        },
        room(0, 0),
    );
    let result = Ok(entry(id, "a.txt", 5, "text"));
    draft.apply(DraftEvent::Uploaded { local, result }, room(0, 0));
    local
}

#[test]
fn a_send_with_no_answer_holds_its_copies_until_a_newer_snapshot_shows_whether_it_landed() {
    let none: Vec<DraftEffect> = Vec::new();
    let (mut draft, first) = attached();
    let second = attach_another(&mut draft, "f2");
    draft.apply(DraftEvent::Sent { press: PressId(1) }, room(0, 0));
    let seen = 3;
    draft.apply(
        DraftEvent::NoAnswer {
            press: PressId(1),
            seen,
        },
        room(0, 0),
    );
    assert_eq!(draft.unanswered(), Some((3, vec!["f1", "f2"])));
    assert_eq!(draft.ids(), ["f1", "f2"], "the chips stay");
    assert_eq!(draft.sent_copy(first), None, "the thought may name f1");
    // A second send carries them again; the operator removes f2 and the brain refuses the send:
    // f2 waits for the fate of the first send.
    draft.apply(DraftEvent::Sent { press: PressId(2) }, room(0, 0));
    draft.apply(DraftEvent::Remove { local: second }, room(0, 0));
    let declined = draft.apply(DraftEvent::Declined { press: PressId(2) }, room(0, 0));
    assert_eq!(declined, none);
    // A snapshot that is not newer says nothing; a newer one that shows the thought keeps both.
    let old = DraftEvent::Snapshot {
        seen,
        landed: false,
    };
    assert_eq!(draft.apply(old, room(0, 0)), none);
    assert!(draft.unanswered().is_some());
    let landed = DraftEvent::Snapshot {
        seen: 4,
        landed: true,
    };
    assert_eq!(draft.apply(landed, room(0, 0)), none);
    assert_eq!(draft.unanswered(), None);
    assert_eq!(draft.sent_copy(first), None, "the landed thought names f1");
    // Not landed: the chip that went has its copy removed, and the chip that stays is free.
    let (mut draft, first) = attached();
    let second = attach_another(&mut draft, "f2");
    draft.apply(DraftEvent::Sent { press: PressId(1) }, room(0, 0));
    draft.apply(
        DraftEvent::NoAnswer {
            press: PressId(1),
            seen,
        },
        room(0, 0),
    );
    draft.apply(DraftEvent::Remove { local: second }, room(0, 0));
    let shown = DraftEvent::Snapshot {
        seen: 4,
        landed: false,
    };
    assert_eq!(
        draft.apply(shown, room(0, 0)),
        [DraftEffect::Remove { id: "f2".into() }]
    );
    assert!(
        draft.sent_copy(first).is_some(),
        "f1 is the draft's own again"
    );
    // Two sends with no answer: the later count decides, for the files of both.
    let (mut draft, _) = attached();
    draft.apply(DraftEvent::Sent { press: PressId(1) }, room(0, 0));
    draft.apply(
        DraftEvent::NoAnswer {
            press: PressId(1),
            seen,
        },
        room(0, 0),
    );
    attach_another(&mut draft, "f2");
    draft.apply(DraftEvent::Sent { press: PressId(2) }, room(0, 0));
    draft.apply(
        DraftEvent::NoAnswer {
            press: PressId(2),
            seen: 5,
        },
        room(0, 0),
    );
    assert_eq!(draft.unanswered(), Some((5, vec!["f1", "f2"])));
    // A later send that the brain takes names its files: no older send can remove them.
    let (mut draft, _) = attached();
    draft.apply(DraftEvent::Sent { press: PressId(1) }, room(0, 0));
    draft.apply(
        DraftEvent::NoAnswer {
            press: PressId(1),
            seen,
        },
        room(0, 0),
    );
    draft.apply(DraftEvent::Sent { press: PressId(2) }, room(0, 0));
    draft.apply(DraftEvent::Accepted { press: PressId(2) }, room(0, 0));
    assert!(draft.is_empty());
    let shown = DraftEvent::Snapshot {
        seen: 4,
        landed: false,
    };
    assert_eq!(draft.apply(shown, room(0, 0)), none);
}

#[test]
fn an_upload_that_answers_after_its_chip_went_asks_for_the_removal_of_its_copy() {
    let mut draft = AttachDraft::default();
    let local = add(&mut draft, "/x/a.txt", room(0, 0));
    let read = Ok(bytes(5));
    draft.apply(
        DraftEvent::Read {
            local,
            result: read,
        },
        room(0, 0),
    );
    draft.apply(DraftEvent::Remove { local }, room(0, 0));
    let result = Ok(entry("f1", "a.txt", 5, "text"));
    let effects = draft.apply(DraftEvent::Uploaded { local, result }, room(0, 0));
    assert_eq!(effects, [DraftEffect::Remove { id: "f1".into() }]);
    assert!(draft.is_empty(), "the chip does not come back");
    // A refusal kept nothing, and a local that the draft never gave is no chip of it.
    let refused = Err(BrainError::Transport("closed".into()));
    let effects = draft.apply(
        DraftEvent::Uploaded {
            local,
            result: refused,
        },
        room(0, 0),
    );
    assert!(effects.is_empty());
    let result = Ok(entry("f9", "b.txt", 5, "text"));
    let effects = draft.apply(DraftEvent::Uploaded { local: 99, result }, room(0, 0));
    assert!(effects.is_empty());
}

#[test]
fn a_composers_store_is_its_sessions_or_its_chat_home_threads_and_home_stages() {
    use crate::chat_key::{ChatHome, ThreadId};
    let thread = ThreadId::parse("abcdefgh").unwrap();
    assert_eq!(Composer::Home.store(), None, "Home's files are staged");
    for composer in [
        Composer::Thought("t1".into()),
        Composer::Documents("t1".into()),
        Composer::Chat(ChatKey::main("t1")),
        Composer::Chat(ChatKey::session("t1", thread.clone())),
    ] {
        assert_eq!(
            composer.store(),
            Some(FileStore::session("t1")),
            "{composer:?}"
        );
        assert_eq!(composer.task(), Some("t1"));
    }
    let home = Composer::Chat(ChatKey {
        home: ChatHome::Home,
        thread: thread.clone(),
    });
    assert_eq!(home.store(), Some(FileStore::Thread(thread)));
    assert_eq!(
        home.task(),
        None,
        "a thread of the chat home has no session"
    );
}
