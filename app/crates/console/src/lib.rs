//! The Protean console client library. The brain owns truth; this crate follows it.
//!
//! - `brain`: the brain root, `state/current`, and the two endpoint files.
//! - `flavour`: Protean Prime or Protean Dev, and the four values that follow from it.
//! - `wire`: the session console and the lobby over HTTP, and the stream line by line.
//! - `models`: the snapshot, the session index and the events, read leniently.
//! - `session`: one session console as a state machine (`Session::apply`).
//! - `controls`: when a press is enabled, and which presses need a confirmation.
//! - `lobby`: the lobby as state (`Lobby::apply`), the chat seat of each session, and the
//!   sidebar's grouping.
//! - `attach`: one composer's attach draft (`AttachDraft::apply`): the files before a send.
//! - `chat_key`: one key for a conversation, a home and a thread; and the store of a file.
//! - `modes`: what the app remembers of its two modes across a restart, and its text.
//! - `lobby_process`: the root's lobby process (`LobbyProcess::apply`): start, stop, restart.
//! - `restart`: Restart session (`Restart::apply`): Stop, then the lobby's resume.
//! - `document`: what a document is and how it reads (kind, text, sheets), and the artifacts.
//! - `reads`: the documents fetched on request, kept by (task, branch, path, tip).
//! - `driver`: the effects of both machines on background threads.
//!
//! The library logs nothing and prints nothing. The token stays in memory, and goes only into
//! the `Authorization` header.

pub mod attach;
pub mod brain;
pub mod chat_key;
pub mod controls;
pub mod document;
pub mod driver;
pub mod flavour;
pub mod lobby;
pub mod lobby_process;
pub mod models;
pub mod modes;
pub mod reads;
pub mod record;
pub mod restart;
pub mod session;
pub mod status;
pub mod wire;

#[cfg(test)]
mod test_support;

#[cfg(test)]
mod size_tests;

pub use brain::BrainRoot;
pub use brain::ConsoleEndpoint;
pub use brain::ConsoleLookup;
pub use brain::EndpointError;
pub use brain::LobbyCommand;
pub use brain::LobbyEndpoint;
pub use controls::Answered;
pub use controls::Checked;
pub use controls::Cleared;
pub use controls::Confirmation;
pub use controls::Pending;
pub use controls::Press;
pub use controls::PressId;
pub use controls::PressOutcome;
pub use document::ArtifactDocument;
pub use document::Artifacts;
pub use document::Document;
pub use document::DocumentKind;
pub use driver::Driver;
pub use driver::LobbyDriver;
pub use flavour::Flavour;
pub use lobby::Lobby;
pub use lobby::LobbyEvent;
pub use lobby::LobbyPhase;
pub use lobby::SidebarGroup;
pub use lobby::group_by_project;
pub use lobby_process::LobbyProcess;
pub use lobby_process::ProcessPhase;
pub use lobby_process::ProcessPress;
pub use models::Event;
pub use models::Landed;
pub use models::MemoryEntry;
pub use models::Mode;
pub use models::ProjectEntry;
pub use models::SessionIndex;
pub use models::SessionSummary;
pub use models::Snapshot;
pub use reads::DocumentKey;
pub use reads::DocumentState;
pub use session::Effect;
pub use session::EventItem;
pub use session::Phase;
pub use session::Session;
pub use session::SessionEvent;
pub use status::Status;
pub use wire::BrainError;
pub use wire::ConsoleClient;
pub use wire::LobbyClient;
pub use wire::StartRequest;
pub use wire::StreamLine;
