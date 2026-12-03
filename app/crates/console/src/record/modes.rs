//! The words of the two modes, Build and Chat: the switch's segments, their tooltips with the
//! keys, the View menu's items, the sidebar's heading over its list, the Chat sidebar's presses
//! and search field, the line of a new chat, and the page of a lobby that does not serve chats.
//! Pure: the counts are arguments.

use crate::modes::AppMode;

/// The switch's accessible name.
pub const SWITCH_LABEL: &str = "Mode";
/// The Chat sidebar's New chat press and its tooltip.
pub const NEW_CHAT_HELP: &str = "Start a new chat. It keeps its own context. (⌘N)";
/// New chat while the lobby does not serve chats, or before its list landed.
pub const NEW_CHAT_OFF: &str = "This lobby does not serve chats.";
/// The search field of the Chat sidebar: it filters the chats by title.
pub const SEARCH: &str = "Search chats";
pub const SEARCH_HELP: &str = "Show only the chats whose title holds these words";
/// The list's accessible name.
pub const LIST: &str = "Chats";
/// The list with no chat, and a search that no title holds.
pub const NO_CHATS: &str = "No chat yet.";
pub const NO_MATCH: &str = "No chat title holds these words.";
/// The one line of a new chat, before its first send (rule 9).
pub const DRAFT_LINE: &str = "Each chat keeps its own context.";
/// The composer's placeholder in a chat of the chat home.
pub const PLACEHOLDER: &str = "Ask anything…";
/// The Chat page's title press: it never renames.
pub const TITLE_HELP: &str = "The title of this chat. Rename is in the menu.";
/// The Chat page of a lobby that lists no `chat_home`: two sentences, and no composer.
pub const UNSERVED: &str = "This lobby does not serve chats. A restart of the lobby in Settings > \
                            Connections loads the new brain.";
/// The Chat page before a lobby answers.
pub const NO_LOBBY: &str = "No lobby answers yet. Your chats show when it answers.";
/// The spend line's tooltip in a chat of the chat home.
pub const SPEND_HELP: &str = "What this chat spent, of its own cap.";
/// A sent chip of a chat of the chat home: it shows its name, its kind and its size, and does
/// not open.
pub const SENT_CHIP_HELP: &str = "A file of this chat. It does not open in the app.";

/// A segment's words, and the View menu item's title.
pub fn label(mode: AppMode) -> &'static str {
    match mode {
        AppMode::Build => "Build",
        AppMode::Chat => "Chat",
    }
}

/// The key that selects the mode, as the tooltip shows it.
pub fn key(mode: AppMode) -> &'static str {
    match mode {
        AppMode::Build => "⌘1",
        AppMode::Chat => "⌘2",
    }
}

/// A segment's tooltip: the mode, what it holds, and its key (rules 2 and 10).
pub fn tooltip(mode: AppMode) -> String {
    let holds = match mode {
        AppMode::Build => "sessions that work on a project",
        AppMode::Chat => "chats that belong to no session",
    };
    format!("{}: {holds}. {}", label(mode), key(mode))
}

/// The sidebar's heading over its list: "Sessions" or "Chats" (rule 1).
pub fn heading(mode: AppMode) -> &'static str {
    match mode {
        AppMode::Build => "Sessions",
        AppMode::Chat => "Chats",
    }
}

/// The heading as assistive technology reads it: the words and the count.
pub fn heading_label(mode: AppMode, count: usize) -> String {
    let one = match mode {
        AppMode::Build => "session",
        AppMode::Chat => "chat",
    };
    let many = if count == 1 { "" } else { "s" };
    format!("{}, {count} {one}{many}", heading(mode))
}

#[cfg(test)]
#[path = "modes_tests.rs"]
mod tests;
