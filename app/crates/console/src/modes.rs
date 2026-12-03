//! What the app remembers of its two modes across a restart: the mode that shows (Build or
//! Chat), Build's open item, Chat's open thread, and each aemorph whose chats show under its row,
//! with their text form for one file of the settings folder. The app reads and writes the file;
//! this module gives the value, the parse and the print, and performs no IO.
//!
//! The text has one line for each value, a key and its value, and one `open` line for each open
//! aemorph:
//!
//! ```text
//! mode chat
//! build record task-20261018T090000
//! chat 019a3c4e5f600001
//! open ae0c3b2d1f400001
//! ```
//!
//! A missing file, a missing line, a line that the parse does not know and a value that does not
//! read each give the default of that value, so a file of another build still reads.

use crate::chat_key::{ThreadId, is_aemorph_id};

/// The mode that shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AppMode {
    /// The sessions, their pages and their panels: the console as it was before the modes.
    #[default]
    Build,
    /// The chats of the lobby's chat home: one conversation for each page.
    Chat,
}

impl AppMode {
    pub const ALL: [AppMode; 2] = [AppMode::Build, AppMode::Chat];

    /// The name in the text.
    pub fn name(self) -> &'static str {
        match self {
            AppMode::Build => "build",
            AppMode::Chat => "chat",
        }
    }

    pub fn parse(name: &str) -> Option<AppMode> {
        AppMode::ALL.into_iter().find(|m| m.name() == name.trim())
    }
}

/// Build's open item: Home, the live session's page, or the record of one session.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum BuildItem {
    Home,
    /// The page of the session that `state/current` names: the item of a first launch.
    #[default]
    Live,
    /// The record of one session, by its id. A session id is one path component, with no line
    /// break.
    Record(String),
}

impl BuildItem {
    /// The value in the text: `home`, `live`, or `record <task>`.
    pub fn text(&self) -> String {
        match self {
            BuildItem::Home => "home".to_string(),
            BuildItem::Live => "live".to_string(),
            BuildItem::Record(task) => format!("record {task}"),
        }
    }

    /// The item of a value; `None` for a value that is not one, and for a record with no id.
    pub fn parse(text: &str) -> Option<BuildItem> {
        match text.trim() {
            "home" => Some(BuildItem::Home),
            "live" => Some(BuildItem::Live),
            other => {
                let task = other.strip_prefix("record ")?.trim();
                (!task.is_empty()).then(|| BuildItem::Record(task.to_string()))
            }
        }
    }
}

/// The remembered state of the two modes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Remembered {
    pub mode: AppMode,
    pub build: BuildItem,
    /// Chat's open thread; `None` before the first chat. At the first list of the chat home it
    /// opens when it is listed and not archived (`Lobby::remember_thread`).
    pub chat: Option<ThreadId>,
    /// The aemorphs whose chats show under their row in the sidebar, by id, each once.
    pub open: Vec<String>,
}

impl Remembered {
    /// The state that `text` holds; the default of each value that it does not hold.
    pub fn parse(text: &str) -> Remembered {
        let mut remembered = Remembered::default();
        for line in text.lines() {
            let Some((key, value)) = line.trim().split_once(' ') else {
                continue;
            };
            match key {
                "mode" => remembered.mode = AppMode::parse(value).unwrap_or_default(),
                "build" => remembered.build = BuildItem::parse(value).unwrap_or_default(),
                "chat" => remembered.chat = ThreadId::parse(value.trim()),
                "open" => {
                    let id = value.trim().to_string();
                    if is_aemorph_id(&id) && !remembered.open.contains(&id) {
                        remembered.open.push(id);
                    }
                }
                _ => {}
            }
        }
        remembered
    }

    /// The text of the state, one line for each value; no `chat` line with no thread, and no
    /// `open` line with no open aemorph.
    pub fn print(&self) -> String {
        let mut text = format!("mode {}\nbuild {}\n", self.mode.name(), self.build.text());
        if let Some(thread) = &self.chat {
            text.push_str(&format!("chat {thread}\n"));
        }
        for id in &self.open {
            text.push_str(&format!("open {id}\n"));
        }
        text
    }
}

#[cfg(test)]
#[path = "modes_tests.rs"]
mod tests;
