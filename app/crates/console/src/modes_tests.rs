//! The remembered state of the two modes: its text, its round trip, and the default of each value
//! that a file does not hold.

use super::*;

fn thread(id: &str) -> ThreadId {
    ThreadId::parse(id).expect("a thread id")
}

#[test]
fn each_mode_and_each_item_survives_a_round_trip_through_the_text() {
    let mut cases = Vec::new();
    for mode in AppMode::ALL {
        for build in [
            BuildItem::Home,
            BuildItem::Live,
            BuildItem::Record("task-20261018T090000".into()),
            BuildItem::Record("task 1".into()),
        ] {
            for chat in [
                None,
                Some(thread("019a3c4e5f600001")),
                Some(ThreadId::main()),
            ] {
                cases.push(Remembered {
                    mode,
                    build: build.clone(),
                    chat,
                    open: Vec::new(),
                });
            }
        }
    }
    assert_eq!(cases.len(), 24);
    for remembered in cases {
        let text = remembered.print();
        assert_eq!(Remembered::parse(&text), remembered, "{text}");
    }
}

#[test]
fn the_text_has_one_line_for_each_value() {
    let remembered = Remembered {
        mode: AppMode::Chat,
        build: BuildItem::Record("task-20261018T090000".into()),
        chat: Some(thread("019a3c4e5f600001")),
        open: Vec::new(),
    };
    assert_eq!(
        remembered.print(),
        "mode chat\nbuild record task-20261018T090000\nchat 019a3c4e5f600001\n"
    );
    assert_eq!(Remembered::default().print(), "mode build\nbuild live\n");
}

#[test]
fn a_missing_or_unknown_value_reads_as_its_default() {
    // No file: Build, the live page, no chat.
    let empty = Remembered::parse("");
    assert_eq!(empty, Remembered::default());
    assert_eq!(
        (empty.mode, empty.build, empty.chat),
        (AppMode::Build, BuildItem::Live, None)
    );
    // Lines that the parse does not know, and values that do not read, each fall back alone.
    let odd = Remembered::parse(
        "theme dark\nmode chat\nbuild record \nchat Not-An-Id\nwidth\n  build   home  \n",
    );
    assert_eq!(
        odd,
        Remembered {
            mode: AppMode::Chat,
            build: BuildItem::Home,
            chat: None,
            open: Vec::new(),
        }
    );
    assert_eq!(
        Remembered::parse("mode sessions\nbuild page\nchat main\n"),
        Remembered {
            mode: AppMode::Build,
            build: BuildItem::Live,
            chat: Some(ThreadId::main()),
            open: Vec::new(),
        }
    );
}

#[test]
fn the_names_parse_back_and_nothing_else_does() {
    for mode in AppMode::ALL {
        assert_eq!(AppMode::parse(mode.name()), Some(mode));
    }
    assert_eq!(AppMode::parse("Build"), None);
    assert_eq!(BuildItem::parse("record"), None);
    assert_eq!(BuildItem::parse("settings"), None);
    assert_eq!(
        BuildItem::parse(" record  t-1 "),
        Some(BuildItem::Record("t-1".into()))
    );
}

#[test]
fn each_open_aemorph_is_one_line_and_survives_a_round_trip() {
    let remembered = Remembered {
        mode: AppMode::Chat,
        open: vec!["ae0c3b2d1f400001".into(), "ae0c3b2d1f400003".into()],
        ..Remembered::default()
    };
    let text = remembered.print();
    assert_eq!(
        text,
        "mode chat\nbuild live\nopen ae0c3b2d1f400001\nopen ae0c3b2d1f400003\n"
    );
    assert_eq!(Remembered::parse(&text), remembered);
    // A line twice is one aemorph, and a value that is no aemorph id is dropped: `main` too.
    let odd = Remembered::parse(
        "open ae0c3b2d1f400001\nopen ae0c3b2d1f400001\nopen main\nopen Not An Id\nopen\n",
    );
    assert_eq!(odd.open, ["ae0c3b2d1f400001"]);
    // A file of a build before the aemorphs reads with none open, and prints no `open` line.
    let before = Remembered::parse("mode chat\nbuild live\nchat 019a3c4e5f600001\n");
    assert!(before.open.is_empty());
    assert_eq!(
        before.print(),
        "mode chat\nbuild live\nchat 019a3c4e5f600001\n"
    );
}
