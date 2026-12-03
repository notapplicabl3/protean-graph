//! The words of the chat threads: the header's presses, the draft's title,
//! the list's groups, a row's time of the last activity, the three state marks, the notice "Chat
//! archived" and the closed composer of an archived thread. Pure: the time and the zone are
//! arguments.

use crate::record::clock;

/// The press that starts a draft, and the title of a draft until its first send (Decision 2).
pub const NEW_CHAT: &str = "New chat";
pub const NEW_CHAT_HELP: &str = "Start a new chat in this session. It keeps its own context.";
/// The header's title press and its chevron: they open the list, and never rename (Decision 1).
pub const SHOW_LIST: &str = "Show the chats of this session";
pub const HIDE_LIST: &str = "Hide the chats of this session";
/// The header's menu press.
pub const MENU: &str = "Chat menu";
pub const MENU_HELP: &str = "Rename, pin or archive this chat";
pub const DRAFT_MENU_HELP: &str = "A new chat has its menu after its first question.";
/// A row's More press.
pub const ROW_MENU_HELP: &str = "Rename, pin or archive this chat";
/// The list, its groups and its foot (Decision 4).
pub const LIST: &str = "Chats of this session";
pub const PINNED: &str = "Pinned";
pub const RECENT: &str = "Recent";
pub const ARCHIVED: &str = "Archived";
pub const ARCHIVED_CHATS: &str = "Archived chats";
pub const SHOW_ARCHIVED: &str = "Show the archived chats";
pub const HIDE_ARCHIVED: &str = "Hide the archived chats";
/// While the list loads, and in place of an empty list (Decision 6).
pub const LOADING: &str = "Loading the chats…";
pub const EMPTY: &str = "Each chat keeps its own context. Start one below.";
/// The notice after an archive, with Undo (Decision 7).
pub const CHAT_ARCHIVED: &str = "Chat archived";
/// The reason above the closed composer of an archived thread.
pub const ARCHIVED_CLOSED: &str = "This chat is archived. Unarchive it to ask again.";
/// The rename field's accessible label.
pub const RENAME_LABEL: &str = "Chat title";

/// The longest fallback title, as the lobby cuts the first line of the first question.
const TITLE_CUT: usize = 60;

/// One state mark at a row's trailing edge (Decision 5), each with its own shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkKind {
    /// A spinner: a question waits, or its reply streams.
    Streaming,
    /// A dot: a reply that the operator has not seen. It clears when the thread opens.
    Unread,
    /// A triangle: the last exchange failed.
    Failed,
}

impl MarkKind {
    /// The mark as text for assistive technology and its help.
    pub fn words(self) -> &'static str {
        match self {
            MarkKind::Streaming => "A reply streams",
            MarkKind::Unread => "Unread reply",
            MarkKind::Failed => "Error",
        }
    }
}

/// A thread's title from the first question, as the lobby makes its fallback: the first line
/// with words, cut after a word to at most 60 characters.
pub fn first_line_title(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty());
    let Some(line) = line else {
        return NEW_CHAT.to_string();
    };
    if line.chars().count() <= TITLE_CUT {
        return line.to_string();
    }
    let mut cut = String::new();
    for word in line.split_whitespace() {
        let next = if cut.is_empty() {
            word.chars().count()
        } else {
            cut.chars().count() + 1 + word.chars().count()
        };
        if next > TITLE_CUT {
            break;
        }
        if !cut.is_empty() {
            cut.push(' ');
        }
        cut.push_str(word);
    }
    if cut.is_empty() {
        line.chars().take(TITLE_CUT).collect()
    } else {
        cut
    }
}

/// The chat search: a title holds `query`, trimmed, in any case, as the session search reads
/// its fields (`record::search::matches`). An empty query is in every title.
pub fn title_holds(title: &str, query: &str) -> bool {
    let term = query.trim().to_lowercase();
    term.is_empty() || title.to_lowercase().contains(&term)
}

const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// The time of a row's last activity (seconds since the epoch), in the window's zone: `now`
/// within the minute, `14:02` the same day, `Mon` in the six days before, `Oct 15` the same year,
/// else `2025-10-15`. Nothing for a row with no time.
pub fn row_time(then: Option<f64>, now: f64, offset: i32) -> String {
    let Some(then) = then else {
        return String::new();
    };
    if (0.0..60.0).contains(&(now - then)) {
        return "now".to_string();
    }
    let day = |unix: f64| ((unix + f64::from(offset)) / 86_400.0).floor() as i64;
    let (then_day, today) = (day(then), day(now));
    if then_day >= today {
        return clock::clock_at(then, offset)[..5].to_string();
    }
    if today - then_day < 7 {
        // 1970-01-01 was a Thursday.
        return WEEKDAYS[(then_day + 4).rem_euclid(7) as usize].to_string();
    }
    let date = clock::day_at(then, offset);
    if date[..4] == clock::day_at(now, offset)[..4] {
        let month: usize = date[5..7].parse().unwrap_or(1);
        let mday: u32 = date[8..10].parse().unwrap_or(1);
        return format!("{} {mday}", MONTHS[month.clamp(1, 12) - 1]);
    }
    date
}

#[cfg(test)]
#[path = "threads_tests.rs"]
mod tests;
