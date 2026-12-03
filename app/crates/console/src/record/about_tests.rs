//! The words of the question chats, and their panel's open state and width.

use super::*;
use crate::chat_key::{ChatHome, ThreadId};

fn chat(id: &str) -> ChatKey {
    ChatKey {
        home: ChatHome::Home,
        thread: ThreadId::parse(id).unwrap(),
    }
}

#[test]
fn the_line_the_empty_state_and_the_placeholder_are_the_records_words() {
    assert_eq!(subject("Lecture notes"), "Questions about: Lecture notes");
    assert_eq!(
        EMPTY,
        "Ask about this chat. Your questions do not add to it."
    );
    assert_eq!(PLACEHOLDER, "Ask about this chat…");
}

#[test]
fn the_press_names_what_it_does_the_dot_and_the_key() {
    assert_eq!(
        press_help(false, false),
        "Show the question chats: ask about this chat, and it does not change. ⌥⌘0"
    );
    assert_eq!(
        press_help(false, true),
        "Show the question chats: ask about this chat, and it does not change. A question \
         chat has an unread reply. ⌥⌘0"
    );
    // An open panel shows its own marks: the press has no dot.
    assert_eq!(press_help(true, true), "Hide the question chats. ⌥⌘0");
    assert_eq!(menu_title(false), "Show Question Chats");
    assert_eq!(menu_title(true), "Hide Question Chats");
}

#[test]
fn the_open_state_stays_for_each_chat() {
    let (a, b) = (chat("c4a1d0e9b8f70001"), chat("c4a1d0e9b8f70002"));
    let mut panels = QuestionPanels::default();
    assert!(
        !panels.is_open(&a) && !panels.is_open(&b),
        "each starts closed"
    );
    panels.toggle(&a);
    assert!(panels.is_open(&a));
    assert!(!panels.is_open(&b), "a toggle of one chat opened another");
    panels.toggle(&b);
    panels.toggle(&a);
    assert!(!panels.is_open(&a));
    assert!(panels.is_open(&b), "a toggle of one chat closed another");
}

#[test]
fn the_width_keeps_the_bounds_of_the_sessions_side_panel() {
    let mut panels = QuestionPanels::default();
    assert_eq!(panels.width(), SidePanel::DEFAULT_WIDTH);
    // The divider is at the panel's leading edge: a drag to the left makes it wider.
    panels.drag(420.0, -100.0);
    assert_eq!(panels.width(), 520.0);
    panels.drag(520.0, 60.0);
    assert_eq!(panels.width(), 460.0);
    panels.drag(460.0, -1000.0);
    assert_eq!(panels.width(), SidePanel::MAX_WIDTH);
    panels.drag(720.0, 1000.0);
    assert_eq!(panels.width(), SidePanel::MIN_WIDTH);
    panels.step(3);
    assert_eq!(panels.width(), 444.0);
    panels.step(-10);
    assert_eq!(panels.width(), SidePanel::MIN_WIDTH);
    panels.set_width(f64::NAN);
    assert_eq!(
        panels.width(),
        SidePanel::MIN_WIDTH,
        "a width that is no number"
    );
}

#[test]
fn the_panel_gives_the_column_its_least_width_and_never_covers_it() {
    let mut panels = QuestionPanels::default();
    panels.set_width(700.0);
    // A wide pane: the panel's own width.
    assert_eq!(panels.shown_width(1400.0), 700.0);
    // The column keeps 360 points while the panel can stay at its least width or more.
    assert_eq!(panels.shown_width(900.0), 540.0);
    // A narrow pane: the panel keeps its least width, and the column gets narrower.
    assert_eq!(panels.shown_width(700.0), SidePanel::MIN_WIDTH);
    // Before the pane is measured: its width.
    assert_eq!(panels.shown_width(0.0), 700.0);
}
