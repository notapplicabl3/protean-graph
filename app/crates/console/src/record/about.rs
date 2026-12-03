//! The question chats on the Chat page (rules Q1 to Q9): their words, and the side panel's own state.
//! The panel's open state is kept for each chat in this run of the app (Q2), and its width is the
//! width that the operator dragged, between the least and the most width of the session's side
//! panel (`record::panel::SidePanel`). The panel always sits beside the reading column and never
//! covers it (Q1). Pure: the pane's width, the drag and the chat are arguments.

use crate::chat_key::ChatKey;
use crate::record::panel::SidePanel;
use std::collections::HashSet;

/// The panel's accessible name, and the title-bar press's label.
pub const PANEL: &str = "Question chats";
/// The key that opens and closes the panel, as the tooltip and the View menu show it (Q2).
pub const KEY: &str = "⌥⌘0";
/// The line under the panel's header (Q4) starts with these words, then the chat's title.
pub const SUBJECT: &str = "Questions about: ";
/// The empty state of a question chat (Q4).
pub const EMPTY: &str = "Ask about this chat. Your questions do not add to it.";
/// The side composer's placeholder (Q5).
pub const PLACEHOLDER: &str = "Ask about this chat…";
/// The header's words where they name the question chats and not a session's chats.
pub const NEW_CHAT_HELP: &str = "Start a new question chat about this chat. It keeps its own \
                                 context.";
pub const SHOW_LIST: &str = "Show the question chats of this chat";
pub const HIDE_LIST: &str = "Hide the question chats of this chat";
pub const LIST: &str = "Question chats of this chat";
/// The divider between the reading column and the panel.
pub const DIVIDER: &str = "Resize the question chats";
pub const DIVIDER_HELP: &str = "Drag to make the question chats wider or narrower";
/// The reason above the closed side composer while the chat is archived (the gate).
pub const CHAT_ARCHIVED: &str = "This chat is archived. Unarchive it to ask about it.";
/// The words of the unread dot on the title-bar press, for assistive technology (Q8).
pub const UNREAD: &str = "A question chat has an unread reply";

/// Points that one step of assistive technology changes the width by.
const STEP: f64 = 8.0;

/// The line under the header: the chat that the question chats read.
pub fn subject(title: &str) -> String {
    format!("{SUBJECT}{title}")
}

/// The title-bar press's tooltip: what it does now, the dot's words, and the key.
pub fn press_help(open: bool, unread: bool) -> String {
    let does = if open {
        "Hide the question chats"
    } else {
        "Show the question chats: ask about this chat, and it does not change"
    };
    let dot = if unread && !open {
        format!(". {UNREAD}")
    } else {
        String::new()
    };
    format!("{does}{dot}. {KEY}")
}

/// The View menu's item: "Show Question Chats" or "Hide Question Chats".
pub fn menu_title(open: bool) -> &'static str {
    if open {
        "Hide Question Chats"
    } else {
        "Show Question Chats"
    }
}

/// The question chats' panel of each chat in this run: open or closed, and the one width.
#[derive(Clone, Debug, PartialEq)]
pub struct QuestionPanels {
    open: HashSet<ChatKey>,
    width: f64,
}

impl Default for QuestionPanels {
    fn default() -> QuestionPanels {
        QuestionPanels {
            open: HashSet::new(),
            width: SidePanel::DEFAULT_WIDTH,
        }
    }
}

impl QuestionPanels {
    /// Whether the panel of `chat` is open. Each chat starts closed.
    pub fn is_open(&self, chat: &ChatKey) -> bool {
        self.open.contains(chat)
    }

    /// The press, the menu item or the key: the panel of `chat` opens, or closes. Another chat's
    /// panel does not change.
    pub fn toggle(&mut self, chat: &ChatKey) {
        if !self.open.remove(chat) {
            self.open.insert(chat.clone());
        }
    }

    /// The width that the operator dragged, the same for each chat.
    pub fn width(&self) -> f64 {
        self.width
    }

    /// A width, kept between the least and the most width of the session's side panel.
    pub fn set_width(&mut self, width: f64) {
        if width.is_finite() {
            self.width = SidePanel::clamp(width);
        }
    }

    /// A drag of the divider at the panel's leading edge: `from` is the width at the press, and
    /// `dx` how far the pointer went to the right. A drag to the left makes the panel wider.
    pub fn drag(&mut self, from: f64, dx: f64) {
        self.set_width(from - dx);
    }

    /// One increment or decrement of assistive technology: `steps` of 8 points, wider for a
    /// positive count.
    pub fn step(&mut self, steps: i32) {
        self.set_width(self.width + f64::from(steps) * STEP);
    }

    /// The width that the panel draws in a pane `pane` wide: its width, less what the reading
    /// column needs to keep `SidePanel::COLUMN_MIN`, never under the least width. It never goes
    /// over the column: in a narrow pane the column gets narrower. Its width until the pane is
    /// measured.
    pub fn shown_width(&self, pane: f64) -> f64 {
        if pane <= 0.0 {
            return self.width;
        }
        let room = SidePanel::MIN_WIDTH.max(pane - SidePanel::COLUMN_MIN);
        self.width.min(room)
    }
}

#[cfg(test)]
#[path = "about_tests.rs"]
mod tests;
