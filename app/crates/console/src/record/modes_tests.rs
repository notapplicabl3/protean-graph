//! The words of the two modes: each segment names its mode and its key, and the heading counts
//! its list.

use super::*;

#[test]
fn each_tooltip_names_the_mode_what_it_holds_and_its_key() {
    assert_eq!(
        tooltip(AppMode::Build),
        "Build: sessions that work on a project. ⌘1"
    );
    assert_eq!(
        tooltip(AppMode::Chat),
        "Chat: chats that belong to no session. ⌘2"
    );
    for mode in AppMode::ALL {
        assert!(tooltip(mode).starts_with(label(mode)));
        assert!(tooltip(mode).ends_with(key(mode)));
    }
}

#[test]
fn the_heading_names_the_list_and_counts_it() {
    assert_eq!(heading(AppMode::Build), "Sessions");
    assert_eq!(heading(AppMode::Chat), "Chats");
    assert_eq!(heading_label(AppMode::Chat, 7), "Chats, 7 chats");
    assert_eq!(heading_label(AppMode::Chat, 1), "Chats, 1 chat");
    assert_eq!(heading_label(AppMode::Build, 0), "Sessions, 0 sessions");
}

#[test]
fn the_unserved_page_is_two_plain_sentences_that_name_the_restart() {
    assert_eq!(UNSERVED.matches(". ").count() + 1, 2, "{UNSERVED}");
    assert!(UNSERVED.contains("Settings > Connections"));
    assert!(!UNSERVED.contains("n't"), "no contraction");
}
