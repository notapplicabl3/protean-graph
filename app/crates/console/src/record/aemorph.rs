//! The aemorphs in Chat mode (rules A1 to A6, A10, A19 and A20): their
//! words, and which aemorphs show their chats under their row in the sidebar. The app keeps that
//! open state across a restart, in the `modes` file of the settings folder
//! (`modes::Remembered::open`). Pure: the names and the ids are arguments.

use std::collections::BTreeSet;

/// The sidebar group of the aemorphs (A1), and its accessible name.
pub const GROUP: &str = "Aemorphs";
/// The longest name of an aemorph, in characters, after its outer white space is removed.
pub const NAME_LIMIT: usize = 50;
/// The notice after an archive, with Undo (A19).
pub const AEMORPH_ARCHIVED: &str = "Aemorph archived";
/// The menu press of an aemorph, on its row and in the title bar of its page.
pub const MENU: &str = "Aemorph menu";
pub const MENU_HELP: &str = "Rename, pin or archive this aemorph";
/// The rename field's accessible label.
pub const RENAME_LABEL: &str = "Aemorph name";
/// The reason above the closed composer of a chat of an archived aemorph, and of a question
/// chat about such a chat.
pub const ARCHIVED_CLOSED: &str = "This aemorph is archived. Unarchive it to ask again.";
/// The reason above the closed composer of the page of an archived aemorph.
pub const PAGE_CLOSED: &str = "This aemorph is archived. Unarchive it to start a chat.";
/// The one line of a new chat of an aemorph, before its first send.
pub const DRAFT_LINE: &str = "A new chat of this aemorph starts with its instructions and memory.";
/// The section of the page that lists the chats of the aemorph, and its empty state.
pub const CHATS: &str = "Chats";
pub const NO_CHATS: &str = "No chat yet. Ask a first question above.";
/// The page while the list of aemorphs loads, and when the lobby lists no such aemorph.
pub const LOADING: &str = "Loading the aemorph…";
pub const GONE: &str = "The lobby does not list this aemorph.";
/// The rename refusal of a name that is empty or too long.
pub const NAME_REFUSED: &str = "the name must have 1 to 50 characters";

/// The sheet of New aemorph (leg C3; A7 and A8): its two titles, its two fields, its two
/// confirm presses, and the line of a start from a chat.
pub const SHEET_TITLE: &str = "New aemorph";
pub const SHEET_FROM_TITLE: &str = "New aemorph from a chat";
pub const NAME_FIELD: &str = "Name";
pub const ABOUT_FIELD: &str = "What is this aemorph about?";
pub const ABOUT_HELP: &str =
    "The keeper writes the first instructions from this text. You can edit them later.";
pub const CREATE: &str = "Create aemorph";
pub const CREATE_AND_MOVE: &str = "Create and move";
pub const MOVES: &str = "This chat moves into the new aemorph.";
/// The press that opens the sheet: on the group's head and as the empty group's one row; and its
/// item in the File menu.
pub const NEW_AEMORPH: &str = "New aemorph…";
pub const NEW_AEMORPH_HELP: &str = "Make a new aemorph: a name, and what it is about";
pub const NEW_AEMORPH_MENU: &str = "New Aemorph…";
/// The item of a chat's menu that opens the sheet from that chat (A8).
pub const FROM_CHAT: &str = "Make an aemorph from this chat…";

/// The disclosure mark's label and tooltip: it shows or hides the chats of `name`.
pub fn disclosure(open: bool, name: &str) -> String {
    let does = if open { "Hide" } else { "Show" };
    format!("{does} the chats of {name}")
}

/// The press that starts a new chat in `name`: its label.
pub fn new_chat(name: &str) -> String {
    format!("New chat in {name}")
}

/// Its tooltip.
pub fn new_chat_help(name: &str) -> String {
    format!("Start a new chat in {name}. It starts with the instructions and memory of {name}.")
}

/// The tooltip of an aemorph's row: a press opens its page.
pub fn row_help(name: &str) -> String {
    format!("Open the page of {name}")
}

/// The line above the composer of a new chat of `name`, before its first send.
pub fn draft_name(name: &str) -> String {
    format!("In {name}")
}

/// Its tooltip.
pub fn draft_name_help(name: &str) -> String {
    format!("Your first question makes this chat in {name}.")
}

/// The press in the title bar of a chat of `name`: its label.
pub fn crumb(name: &str) -> String {
    format!("In the aemorph {name}")
}

/// The placeholder of the composer on the page of `name`.
pub fn page_placeholder(name: &str) -> String {
    format!("Start a new chat in {name}…")
}

/// A row that names its aemorph (a search result, an archived chat): the words that follow the
/// title.
pub fn in_aemorph(name: &str) -> String {
    format!("in {name}")
}

/// Whether `name` is a name that the lobby takes: 1 to 50 characters once its outer white space
/// is removed.
pub fn name_fits(name: &str) -> bool {
    (1..=NAME_LIMIT).contains(&name.trim().chars().count())
}

/// The aemorphs whose chats show under their row in the sidebar. Each aemorph starts closed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Disclosure {
    open: BTreeSet<String>,
}

impl Disclosure {
    /// The open state that the `modes` file kept.
    pub fn from_ids(ids: &[String]) -> Disclosure {
        Disclosure {
            open: ids.iter().cloned().collect(),
        }
    }

    pub fn is_open(&self, id: &str) -> bool {
        self.open.contains(id)
    }

    /// The disclosure mark: the chats of `id` show, or hide.
    pub fn toggle(&mut self, id: &str) {
        if !self.open.remove(id) {
            self.open.insert(id.to_string());
        }
    }

    /// The chats of `id` show. True when that changed.
    pub fn open(&mut self, id: &str) -> bool {
        self.open.insert(id.to_string())
    }

    /// The chats of `id` hide. True when that changed.
    pub fn close(&mut self, id: &str) -> bool {
        self.open.remove(id)
    }

    /// The open aemorphs, in the order of their ids, as the `modes` file keeps them.
    pub fn ids(&self) -> Vec<String> {
        self.open.iter().cloned().collect()
    }
}

#[cfg(test)]
#[path = "aemorph_tests.rs"]
mod tests;
