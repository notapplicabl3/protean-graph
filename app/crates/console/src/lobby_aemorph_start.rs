//! The two ways to start an aemorph (rules A7 to A9): one sheet, from scratch or from a chat of
//! the chat home. From scratch it needs the keeper (`aemorph_keeper`); from a chat also
//! `aemorph_from`. The sheet is one phase: open, then its create on its way. A refusal or a move
//! that failed puts the lobby's words in the sheet, which stays open. After a start the new
//! aemorph's page shows; after a start from a chat, the moved chat shows under it, and the chat
//! home's list no longer has it. Nothing here performs IO.

use super::aemorph::{AemorphEffect, ChatPlace};
use super::{Lobby, LobbyEffect, LobbyStep};
use crate::chat_key::{ChatHome, ChatKey, ThreadId};
use crate::controls::PressId;
use crate::models::aemorph::Aemorph;
use crate::record::aemorph::NAME_LIMIT;
use crate::wire::BrainError;

/// Where a start comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartFrom {
    /// New aemorph: a name and what it is about.
    Scratch,
    /// Make an aemorph from this chat: the chat of the chat home moves into it.
    Chat(ThreadId),
}

/// Where the sheet is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SheetPhase {
    /// The fields take words; Create sends.
    Open,
    /// The create is on its way.
    Sending(PressId),
}

/// The open sheet of New aemorph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartSheet {
    pub from: StartFrom,
    pub phase: SheetPhase,
    /// Why the lobby refused the last create, in its words: the sheet stays open with it.
    pub refusal: Option<String>,
}

/// The latest start that the sheet made: the new aemorph, and the chat that moved into it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Started {
    pub aemorph: String,
    pub moved: Option<ChatKey>,
}

/// The name that the sheet proposes for an aemorph from a chat titled `title`: the title, cut
/// after a word to at most 50 characters with an ellipsis.
pub fn proposed_name(title: &str) -> String {
    let title = title.trim();
    if title.chars().count() <= NAME_LIMIT {
        return title.to_string();
    }
    let room: String = title.chars().take(NAME_LIMIT - 1).collect();
    let cut = match room.rfind(char::is_whitespace) {
        Some(at) if at > 0 => room[..at].trim_end().to_string(),
        _ => room,
    };
    format!("{cut}…")
}

impl Lobby {
    /// Whether "Make an aemorph from this chat…" shows in the menu of `key`: a chat of the chat
    /// home with a turn, and a lobby that takes a start from a chat.
    pub fn can_start_from(&self, key: &ChatKey) -> bool {
        self.serves_aemorph_from()
            && key.home == ChatHome::Home
            && self.thread_summary(key).is_some_and(|t| t.turns > 0)
    }

    /// The sheet opens, from scratch or from a chat. The name that it proposes: empty from
    /// scratch, the chat's title from a chat. `None`, and no sheet, when the lobby does not take
    /// that start.
    pub fn open_start_sheet(&mut self, from: StartFrom) -> Option<String> {
        let name = match &from {
            StartFrom::Scratch if self.serves_keeper() => String::new(),
            StartFrom::Chat(thread) => {
                let key = ChatKey {
                    home: ChatHome::Home,
                    thread: thread.clone(),
                };
                if !self.can_start_from(&key) {
                    return None;
                }
                proposed_name(&self.thread_title(&key))
            }
            StartFrom::Scratch => return None,
        };
        self.aemorphs.sheet = Some(StartSheet {
            from,
            phase: SheetPhase::Open,
            refusal: None,
        });
        Some(name)
    }

    /// The open sheet; `None` when it is closed.
    pub fn start_sheet(&self) -> Option<&StartSheet> {
        self.aemorphs.sheet.as_ref()
    }

    /// Cancel, Escape, the close press: the sheet closes. A create on its way still lands.
    pub fn close_start_sheet(&mut self) {
        self.aemorphs.sheet = None;
    }

    /// Why the sheet's create of `name` about `about` cannot go now; `None` when it can. The
    /// lobby still checks each.
    pub fn sheet_refusal(&self, name: &str, about: &str) -> Option<String> {
        let sheet = self.aemorphs.sheet.as_ref()?;
        if matches!(sheet.phase, SheetPhase::Sending(_)) {
            return Some("The aemorph is on its way.".to_string());
        }
        if let StartFrom::Chat(thread) = &sheet.from {
            let key = ChatKey {
                home: ChatHome::Home,
                thread: thread.clone(),
            };
            if !self.serves_aemorph_from() {
                return Some("This lobby does not start an aemorph from a chat.".to_string());
            }
            if self.chat_state(&key).is_some_and(super::Chat::is_asking) {
                return Some("A question in this chat waits for its answer.".to_string());
            }
        } else if !self.serves_keeper() {
            return Some("This lobby does not start aemorphs.".to_string());
        }
        self.create_refusal(name, about).map(|why| {
            let mut chars = why.chars();
            let first = chars.next().map(|c| c.to_uppercase().collect::<String>());
            format!("{}{}.", first.unwrap_or_default(), chars.as_str())
        })
    }

    /// Create aemorph, or Create and move: `POST /aemorphs`, with `from` for a start from a chat.
    /// The operator's press is the go.
    pub fn submit_start_sheet(&mut self, name: &str, about: &str) -> LobbyStep {
        if let Some(why) = self.sheet_refusal(name, about) {
            return LobbyStep::NotSent(why);
        }
        let Some(sheet) = self.aemorphs.sheet.clone() else {
            return LobbyStep::NotSent("The sheet is closed.".to_string());
        };
        self.presses += 1;
        let id = PressId(self.presses);
        self.aemorphs.creating = Some(id);
        let (name, about) = (name.trim().to_string(), about.to_string());
        let effect = match sheet.from.clone() {
            StartFrom::Scratch => AemorphEffect::Create { id, name, about },
            StartFrom::Chat(from) => AemorphEffect::CreateFrom {
                id,
                name,
                about,
                from,
            },
        };
        self.aemorphs.sheet = Some(StartSheet {
            phase: SheetPhase::Sending(id),
            refusal: None,
            ..sheet
        });
        LobbyStep::Sent {
            id,
            effects: vec![LobbyEffect::Aemorphs(effect)],
        }
    }

    /// The latest start that the sheet made, once: the app opens it in the sidebar.
    pub fn take_started(&mut self) -> Option<Started> {
        self.aemorphs.started.take()
    }

    /// The latest chat that a start moved, from its old key to its new key, once, whether or not
    /// the sheet was still open: the app moves the composer's words and focus with it.
    pub fn take_moved(&mut self) -> Option<(ChatKey, ChatKey)> {
        self.aemorphs.moved.take()
    }

    /// The answer of the sheet's create `id` (A9): the sheet closes, and the new aemorph's page
    /// shows; from a chat, the moved chat shows under it and leaves the chat home's list. A
    /// refusal or a failed move keeps the sheet open with the lobby's words. A move lands also
    /// when the sheet closed while the create was on its way (`moved_chat`); only the sheet and
    /// the place that the page shows depend on the open sheet.
    pub(super) fn start_answered(
        &mut self,
        id: PressId,
        result: &Result<Aemorph, BrainError>,
    ) -> Vec<LobbyEffect> {
        let sheet = (self.aemorphs.sheet.clone()).filter(|s| s.phase == SheetPhase::Sending(id));
        let made = match (result, sheet.clone()) {
            (Ok(made), _) => made,
            (Err(error), Some(sheet)) => {
                let words = match error {
                    BrainError::Refused { error, .. } => error.clone(),
                    other => other.to_string(),
                };
                self.aemorphs.sheet = Some(StartSheet {
                    phase: SheetPhase::Open,
                    refusal: Some(words),
                    ..sheet
                });
                return Vec::new();
            }
            (Err(_), None) => return Vec::new(),
        };
        // The chat that moved: the answer names it; the sheet's chat when the answer does not.
        let from = match sheet.as_ref().map(|s| &s.from) {
            Some(StartFrom::Chat(thread)) => Some(thread.clone()),
            _ => None,
        };
        let thread = made.moved.as_deref().and_then(ThreadId::parse).or(from);
        let Some(sheet) = sheet else {
            // The sheet closed while the create was on its way: the move still lands.
            return match thread {
                Some(thread) => self.moved_chat(made, thread, false),
                None => Vec::new(),
            };
        };
        self.aemorphs.sheet = None;
        self.aemorphs
            .pages
            .insert(made.id.clone(), Ok(made.clone()));
        let (effects, moved) = match (sheet.from, thread) {
            (StartFrom::Chat(_), Some(thread)) => {
                let effects = self.moved_chat(made, thread.clone(), true);
                (effects, Some(ChatKey::aemorph(&made.id, thread)))
            }
            _ => {
                self.aemorphs.place = ChatPlace::Page(made.id.clone());
                // Its list of chats, so that its page's composer can start a chat at once.
                (self.read_threads(&ChatHome::Aemorph(made.id.clone())), None)
            }
        };
        self.aemorphs.started = Some(Started {
            aemorph: made.id.clone(),
            moved,
        });
        effects
    }

    /// The chat `thread` of the chat home moved into the new aemorph `made`: it leaves the chat
    /// home's list and is the open chat of the aemorph (`chat_moved`), its attach draft goes with
    /// it, and the app learns the move once (`take_moved`). The page shows the moved chat at its
    /// new key when the sheet was open (`follow`), and when it showed that chat at its old place.
    fn moved_chat(&mut self, made: &Aemorph, thread: ThreadId, follow: bool) -> Vec<LobbyEffect> {
        let from = ChatKey {
            home: ChatHome::Home,
            thread: thread.clone(),
        };
        let to = ChatKey::aemorph(&made.id, thread);
        let shown = self.chat_place() == ChatPlace::Home && self.open_key(&ChatHome::Home) == from;
        let effects = self.chat_moved(&from, &made.id);
        self.move_draft(&from, &to);
        if follow || shown {
            self.aemorphs.place = ChatPlace::Chat(made.id.clone());
        }
        self.aemorphs.moved = Some((from, to));
        effects
    }
}

#[cfg(test)]
#[path = "lobby_aemorph_start_tests.rs"]
mod tests;
