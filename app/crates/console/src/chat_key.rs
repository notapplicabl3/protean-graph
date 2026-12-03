//! One key for a conversation: a home and a thread. The home is a session or the lobby's chat
//! home (threads with
//! no session); the thread is `main` or an id that the client made. Every chat structure of the
//! console is keyed by it: the chat state, the composer, the effects, the stream events, the
//! element keys and the thought key.
//!
//! On the wire, `main` is the thread that a call with no `thread` names (console-api § Chat,
//! Threads), so a call in `main` of a session carries no `thread`: a lobby that does not list
//! `chat_threads` gets the calls of today. A call in the chat home carries `thread` and never
//! `task`. `FileStore` is the same split for the operator's files.
//!
//! A question chat is a thread whose home
//! is "about one chat": `ChatHome::About` holds the key of that chat. The wire names the home by
//! the keys of the chat's own home and then `about` (`ChatHome::wire`), so a chat of a later home
//! (a chat inside an aemorph) and a question chat about it need a new arm in `wire` alone, and no
//! change at a call site. A question chat has no file store of its own: it reads its chat's.
//!
//! A chat of an aemorph is a thread whose
//! home is the aemorph: `ChatHome::Aemorph` holds its id, the wire names it by `aemorph`, and its
//! files are its own store, named by `aemorph` and `thread`. A question chat about such a chat is
//! `ChatHome::About` of it, as for a chat of the chat home: its keys are `aemorph`, `about` and
//! `thread`.

use std::fmt;

/// The thread that a session had before threads: its `chat.jsonl`.
pub const MAIN: &str = "main";
/// The bounds of a client-made id: 8 to 40 characters.
const ID_MIN: usize = 8;
const ID_MAX: usize = 40;

/// Whether `text` is a thread id: `main`, or `^[a-z0-9][a-z0-9-]{7,39}$`.
pub fn is_thread_id(text: &str) -> bool {
    if text == MAIN {
        return true;
    }
    let bytes = text.as_bytes();
    let made = |b: &u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    (ID_MIN..=ID_MAX).contains(&bytes.len())
        && bytes.first().is_some_and(made)
        && bytes.iter().all(|b| made(b) || *b == b'-')
}

/// Whether `text` is an aemorph id: the thread id pattern, and never `main`.
pub fn is_aemorph_id(text: &str) -> bool {
    text != MAIN && is_thread_id(text)
}

/// A thread id that passed `is_thread_id`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ThreadId(String);

impl ThreadId {
    /// The thread `main`.
    pub fn main() -> ThreadId {
        ThreadId(MAIN.to_string())
    }

    /// `text` as a thread id; `None` when it is not one.
    pub fn parse(text: &str) -> Option<ThreadId> {
        is_thread_id(text).then(|| ThreadId(text.to_string()))
    }

    /// A new id for a draft, made from a clock reading (seconds since the epoch) and a count:
    /// twelve hex digits of the milliseconds, then four of the count, so two drafts of one
    /// launch never share an id and an id of an earlier launch is not made again.
    pub fn fresh(now: f64, count: u64) -> ThreadId {
        let millis = (now.max(0.0) * 1000.0) as u64 & 0xffff_ffff_ffff;
        ThreadId(format!("{millis:012x}{:04x}", count & 0xffff))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_main(&self) -> bool {
        self.0 == MAIN
    }
}

impl fmt::Display for ThreadId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Where a thread lives.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ChatHome {
    /// A session's Chat tab (Build): the session id.
    Session(String),
    /// The lobby's chat home (Chat mode, capability `chat_home`): threads with no session.
    Home,
    /// The question chats about one chat (capability `chat_about`): the key of that chat. Its
    /// threads read the chat and never change it.
    About(Box<ChatKey>),
    /// The chats of one aemorph (capability `aemorphs`): the aemorph's id.
    Aemorph(String),
}

impl ChatHome {
    /// The home of the question chats about `chat`.
    pub fn about(chat: &ChatKey) -> ChatHome {
        ChatHome::About(Box::new(chat.clone()))
    }

    /// The session of a session's home; `None` for the chat home, an aemorph and question chats.
    pub fn task(&self) -> Option<&str> {
        match self {
            ChatHome::Session(task) => Some(task),
            ChatHome::Home | ChatHome::About(_) | ChatHome::Aemorph(_) => None,
        }
    }

    /// The aemorph that the home's chats live in: the aemorph of its chats, and for question
    /// chats the aemorph of their chat; `None` for any other home.
    pub fn aemorph(&self) -> Option<&str> {
        match self {
            ChatHome::Aemorph(id) => Some(id),
            ChatHome::About(chat) => chat.home.aemorph(),
            _ => None,
        }
    }

    /// The chat that the question chats of this home ask about; `None` for any other home.
    pub fn about_chat(&self) -> Option<&ChatKey> {
        match self {
            ChatHome::About(chat) => Some(chat),
            _ => None,
        }
    }

    /// The keys that name the home on the wire, in their order: `task` for a session, none for
    /// the chat home, `aemorph` for an aemorph, and for question chats the keys of their chat's
    /// home, then `about` with the chat's id. A request adds `thread` after them.
    pub fn wire(&self) -> Vec<(&'static str, String)> {
        match self {
            ChatHome::Session(task) => vec![("task", task.clone())],
            ChatHome::Home => Vec::new(),
            ChatHome::Aemorph(id) => vec![("aemorph", id.clone())],
            ChatHome::About(chat) => {
                let mut keys = chat.home.wire();
                keys.push(("about", chat.thread.to_string()));
                keys
            }
        }
    }

    /// A short form for an element key: the session id, `home`, `aemorph-` and its id, or
    /// `about-` and the chat's.
    pub fn slug(&self) -> String {
        match self {
            ChatHome::Session(task) => task.clone(),
            ChatHome::Home => "home".to_string(),
            ChatHome::Aemorph(id) => format!("aemorph-{id}"),
            ChatHome::About(chat) => format!("about-{}", chat.slug()),
        }
    }
}

/// One conversation: a home and a thread.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ChatKey {
    pub home: ChatHome,
    pub thread: ThreadId,
}

impl ChatKey {
    /// The thread `main` of a session: the chat of a lobby that does not list `chat_threads`.
    pub fn main(task: &str) -> ChatKey {
        ChatKey::session(task, ThreadId::main())
    }

    pub fn session(task: &str, thread: ThreadId) -> ChatKey {
        ChatKey {
            home: ChatHome::Session(task.to_string()),
            thread,
        }
    }

    /// The question chat `thread` about `chat`.
    pub fn about(chat: &ChatKey, thread: ThreadId) -> ChatKey {
        ChatKey {
            home: ChatHome::about(chat),
            thread,
        }
    }

    /// The chat `thread` of the aemorph `aemorph`.
    pub fn aemorph(aemorph: &str, thread: ThreadId) -> ChatKey {
        ChatKey {
            home: ChatHome::Aemorph(aemorph.to_string()),
            thread,
        }
    }

    /// The session of the key; `None` for a thread of the chat home.
    pub fn task(&self) -> Option<&str> {
        self.home.task()
    }

    /// The thread that the wire names: `None` for `main` of a session, which a call with no
    /// `thread` names; always the id for the chat home and for a question chat, whose calls have
    /// no `task`.
    pub fn wire_thread(&self) -> Option<&str> {
        match self.home {
            ChatHome::Session(_) if self.thread.is_main() => None,
            _ => Some(self.thread.as_str()),
        }
    }

    /// The conversation's part of an element key: `<home>-<thread>`.
    pub fn slug(&self) -> String {
        format!("{}-{}", self.home.slug(), self.thread)
    }
}

/// Where the lobby keeps an operator's file (console-api § Files): a session's store, which
/// each thread of the session shares, or the own store of one thread of the chat home. A file
/// of one store is never visible to another.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FileStore {
    /// A session's store: the wire names it by `task` and no `thread`.
    Session(String),
    /// One thread of the chat home: the wire names it by `thread` and no `task`.
    Thread(ThreadId),
    /// One chat of an aemorph: the wire names it by `aemorph` and `thread`, and no `task`.
    Aemorph(String, ThreadId),
    /// The documents of an aemorph (capability `aemorph_documents`): the wire names it by
    /// `aemorph` alone, with no `thread` and no `task`.
    AemorphDocuments(String),
}

impl FileStore {
    pub fn session(task: &str) -> FileStore {
        FileStore::Session(task.to_string())
    }

    /// The store of a conversation's files: its session's, or its own thread's in the chat home.
    /// A question chat has none of its own: the store of the chat that it asks about.
    pub fn of(key: &ChatKey) -> FileStore {
        match &key.home {
            ChatHome::Session(task) => FileStore::Session(task.clone()),
            ChatHome::Home => FileStore::Thread(key.thread.clone()),
            ChatHome::Aemorph(id) => FileStore::Aemorph(id.clone(), key.thread.clone()),
            ChatHome::About(chat) => FileStore::of(chat),
        }
    }

    /// The session of a session's store; `None` for a thread of the chat home or an aemorph.
    pub fn task(&self) -> Option<&str> {
        match self {
            FileStore::Session(task) => Some(task),
            FileStore::Thread(_) | FileStore::Aemorph(..) | FileStore::AemorphDocuments(_) => None,
        }
    }

    /// The thread of the store of a chat home's thread or of an aemorph's chat; `None` for a
    /// session's and for the documents of an aemorph.
    pub fn thread(&self) -> Option<&ThreadId> {
        match self {
            FileStore::Session(_) | FileStore::AemorphDocuments(_) => None,
            FileStore::Thread(thread) | FileStore::Aemorph(_, thread) => Some(thread),
        }
    }

    /// The keys that name the store on the wire, in their order: `task`; `thread`; `aemorph`
    /// and `thread`; or `aemorph` alone for the documents of an aemorph.
    pub fn wire(&self) -> Vec<(&'static str, String)> {
        match self {
            FileStore::Session(task) => vec![("task", task.clone())],
            FileStore::Thread(thread) => vec![("thread", thread.to_string())],
            FileStore::Aemorph(id, thread) => {
                vec![("aemorph", id.clone()), ("thread", thread.to_string())]
            }
            FileStore::AemorphDocuments(id) => vec![("aemorph", id.clone())],
        }
    }
}

#[cfg(test)]
#[path = "chat_key_tests.rs"]
mod tests;
