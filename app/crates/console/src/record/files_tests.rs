use super::*;
use crate::test_support::fixture;

fn limits() -> FileLimits {
    FileLimits {
        max_files: 20,
        max_bytes: 104_857_600,
        file_max_bytes: 25_165_824,
    }
}

fn list(name: &str) -> FileIndex {
    serde_json::from_str(&fixture(name)).expect("a list")
}

#[test]
fn a_size_reads_in_the_readers_units() {
    assert_eq!(size_text(0), "0 B");
    assert_eq!(size_text(999), "999 B");
    assert_eq!(size_text(2_210), "2.2 KB");
    assert_eq!(size_text(482_133), "482.1 KB");
    assert_eq!(size_text(25_165_824), "25.2 MB");
    assert_eq!(size_text(104_857_600), "104.9 MB");
}

#[test]
fn each_refusal_has_the_words_of_s18_as_the_session_ruled() {
    assert_eq!(
        larger("big.pdf", 25_165_824),
        "big.pdf is larger than 25.2 MB."
    );
    assert_eq!(empty("blank.txt"), "blank.txt is empty.");
    assert_eq!(
        unreadable("locked.key"),
        "locked.key could not be read. Try again."
    );
    assert_eq!(too_many(20), "You can attach up to 20 files.");
    assert_eq!(
        too_large_together("scan.png", 104_857_600),
        "scan.png does not fit. The files can be up to 104.9 MB together."
    );
    assert_eq!(
        not_sent("a.txt", "no answer: closed"),
        "a.txt was not sent: no answer: closed"
    );
    for words in [larger("x", 1), empty("x"), unreadable("x"), too_many(1)] {
        assert!(
            !words.contains("must be one of"),
            "the session's ruling drops the kinds refusal: {words}"
        );
    }
}

#[test]
fn the_tooltip_gives_the_limits_only() {
    assert_eq!(
        tooltip(Some(limits())),
        "Attach files · up to 20 files · 25.2 MB each · 104.9 MB together"
    );
    assert_eq!(
        tooltip(None),
        "Attach files · The lobby has not given its file limits yet."
    );
    assert_eq!(remove_label("brief.pdf"), "Remove brief.pdf");
}

#[test]
fn a_batch_says_loading_then_attached() {
    assert_eq!(batch(0, 0, 0), None);
    assert_eq!(batch(2, 0, 0).as_deref(), Some("Loading 2 files"));
    assert_eq!(batch(1, 1, 0).as_deref(), Some("Loading 1 file"));
    assert_eq!(batch(0, 2, 0).as_deref(), Some("2 files attached"));
    assert_eq!(batch(0, 1, 0).as_deref(), Some("1 file attached"));
    assert_eq!(batch(0, 0, 1).as_deref(), Some("1 file not attached"));
    assert_eq!(
        batch(0, 2, 1).as_deref(),
        Some("2 files attached. 1 file not attached")
    );
}

#[test]
fn the_capacity_line_warns_at_the_80_percent_level_of_spend() {
    let low = Capacity::of(&list("files-list.json"), limits());
    assert_eq!(low.text, "4 of 20 files · 2.4 MB of 104.9 MB");
    assert_eq!(low.level, SpendLevel::Normal);
    assert!(!low.warns());
    // 85% of the bytes: the warning level, though 6 of 20 files is 30%.
    let near = Capacity::of(&list("files-near-limit.json"), limits());
    assert_eq!(near.text, "6 of 20 files · 89.1 MB of 104.9 MB");
    assert_eq!(near.level, SpendLevel::Near);
    assert!(near.warns());
    // The count alone at 80%, and at the limit.
    let count = |n: usize| FileIndex {
        files: vec![FileEntry::default(); n],
        ..FileIndex::default()
    };
    assert_eq!(Capacity::of(&count(16), limits()).level, SpendLevel::Near);
    assert_eq!(Capacity::of(&count(15), limits()).level, SpendLevel::Normal);
    let full = Capacity::of(&count(20), limits());
    assert_eq!(full.level, SpendLevel::Over);
    assert_eq!(full.text, "20 of 20 files · 0 B of 104.9 MB");
}

#[test]
fn the_sent_chips_join_each_id_with_the_list_and_mark_a_removed_file() {
    let index = list("files-list.json");
    let ids: Vec<String> = ["f1", "f4", "f9"].iter().map(|s| s.to_string()).collect();
    let chips = sent_chips(&ids, Some(&index));
    assert_eq!(chips.len(), 3);
    assert_eq!(chips[0], SentChip::Listed(index.files[0].clone()));
    assert_eq!(
        (chips[0].name(), chips[0].facts()),
        ("brief.pdf".to_string(), "PDF · 482.1 KB".to_string())
    );
    assert_eq!(chips[1].facts(), "File · 1.8 MB");
    assert_eq!(chips[2], SentChip::Removed { id: "f9".into() });
    assert_eq!(
        (chips[2].name(), chips[2].facts()),
        ("f9".to_string(), "Removed".to_string())
    );
    // Before the list is read, an id is only an id: not removed.
    let unread = sent_chips(&ids, None);
    assert!(
        unread
            .iter()
            .all(|c| matches!(c, SentChip::Unknown { .. }) && c.facts().is_empty())
    );
    assert_eq!(unread[1].id(), "f4");
}

#[test]
fn a_pasted_image_takes_the_local_time_in_its_name() {
    // 2026-10-18 09:05:00 UTC, in a zone two hours east.
    assert_eq!(
        pasted_name(1_792_314_300.0, 7_200),
        "Pasted image 11.05.00.png"
    );
    assert_eq!(pasted_name(1_792_314_307.9, 0), "Pasted image 09.05.07.png");
}

#[test]
fn a_row_date_is_the_local_day_and_minute() {
    assert_eq!(
        added_when("2026-10-18T09:00:12+00:00", 3_600),
        "2026-10-18 10:00"
    );
    assert_eq!(added_when("yesterday", 0), "yesterday");
    assert_eq!(kind_word(None), "File");
    assert_eq!(kind_word(Some(FileKind::Pdf)), "PDF");
}
