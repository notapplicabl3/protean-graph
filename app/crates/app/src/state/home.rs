//! Home's seed context beyond the draft (`HomeView.swift`): the workspace a start sends (the
//! default, or a folder chosen through the directory dialog), the projects the Project select
//! offers, and the Last session card, whose memory is asked for once per project while the lobby
//! lists `memory`.

use crate::route::Route;
use crate::state::State;
use console::LobbyPhase;
use console::lobby::SCRATCH_PROJECT;
use console::models::MemoryEntry;
use console::record::last_session::{LastSession, project_name};
use rune::FileDialogOptions;
use serde_json::{Value, json};
use std::path::Path;

/// The Workspace select's first choice: the profile's workspace, or a scratch repository.
pub const DEFAULT_WORKSPACE: &str = "Default workspace";
/// The Workspace select's last choice: the directory dialog.
pub const CHOOSE_FOLDER: &str = "Choose folder…";

/// One memory line as the JSON object `LastSession` reads.
pub fn memory_value(entry: &MemoryEntry) -> Value {
    json!({
        "session": entry.session,
        "when": entry.when,
        "event": entry.event,
        "hold": entry.hold,
        "thought": entry.thought,
        "standing": entry.standing,
        "open": entry.open,
        "decided": entry.decided,
        "delivered": entry.delivered,
        "tick": entry.tick,
        "cost_usd": entry.cost_usd,
    })
}

impl State {
    /// The projects the Project select offers, Scratch last: the lobby's registry where it lists
    /// `projects` and answered, else the sessions' projects (sorted, each once).
    pub fn known_projects(&self) -> Vec<String> {
        let mut names: Vec<String> = match self.lobby.projects() {
            Some(Ok(registry)) if self.lobby.supports("projects") => {
                registry.iter().map(|p| p.name.clone()).collect()
            }
            _ => self
                .lobby
                .index()
                .map(|i| i.sessions.iter().map(|s| s.project.clone()).collect())
                .unwrap_or_default(),
        };
        names.retain(|n| !n.trim().is_empty() && n != SCRATCH_PROJECT);
        names.sort();
        names.dedup();
        names.push(SCRATCH_PROJECT.to_string());
        names
    }

    /// A Project choice: the next start's project (Scratch sends none), and its memory asked for.
    pub fn set_project(&mut self, project: Option<String>) {
        self.home.project = project.filter(|p| !p.is_empty() && p != SCRATCH_PROJECT);
        self.open_select = None;
        self.follow_home();
    }

    /// A Workspace choice: the default, or the directory dialog for a folder. The dialog does
    /// not block; a cancel keeps the folder chosen before.
    pub fn pick_workspace(&mut self, choice: &str, tx: &mut rune::Tx) {
        self.open_select = None;
        if choice == DEFAULT_WORKSPACE {
            self.home.workspace = None;
            return;
        }
        if choice != CHOOSE_FOLDER {
            return;
        }
        let options = FileDialogOptions {
            title: "Choose Workspace".into(),
            directory: self.home.workspace.clone(),
            ..Default::default()
        };
        tx.open_folder(options, |s: &mut State, result, tx| match result {
            Ok(Some(path)) => s.home.workspace = Some(path),
            Ok(None) => {}
            Err(error) => s.toast(
                "Choose folder… is not available".to_string(),
                Some(error.to_string()),
                tx,
            ),
        });
    }

    /// The folder the next start works in, as the select names it.
    pub fn workspace_label(&self) -> String {
        match &self.home.workspace {
            Some(path) => folder_name(path),
            None => DEFAULT_WORKSPACE.to_string(),
        }
    }

    /// On Home, while a lobby answers: the registry asked for once where the lobby lists
    /// `projects`, and the named project's memory once per project where it lists `memory`.
    /// Without a lobby nothing is asked, and the memory is asked again when one answers.
    pub(crate) fn follow_home(&mut self) {
        if *self.lobby.phase() != LobbyPhase::Attached {
            self.home.memory_asked = None;
            return;
        }
        if self.route != Route::Home {
            return;
        }
        if self.lobby.projects().is_none() {
            let effects = self.lobby.fetch_projects();
            self.run_lobby(effects);
        }
        let Some(project) = self.home.project.clone() else {
            return;
        };
        if project_name(&project).is_none() || self.home.memory_asked.as_ref() == Some(&project) {
            return;
        }
        if !self.lobby.supports("memory") {
            return;
        }
        let effects = self.lobby.fetch_memory(&project);
        self.run_lobby(effects);
        self.home.memory_asked = Some(project);
    }

    /// The Last session card's reading for Home's project; `None` for Scratch, a project with no
    /// earlier session, or a memory not fetched.
    pub fn last_session(&self) -> Option<(String, LastSession)> {
        let project = project_name(self.home.project.as_deref()?)?.to_string();
        let entries = self.lobby.memory(&project)?;
        let values: Vec<Value> = entries.iter().map(memory_value).collect();
        let (now, _) = self.now();
        LastSession::new(&values, now).map(|reading| (project, reading))
    }

    /// Whether the card shows its body: open by default, the operator's choice per project.
    pub fn last_session_open(&self, project: &str) -> bool {
        !self.home.last_closed.contains(project)
    }

    /// The card's head: its body shows or hides.
    pub fn toggle_last_session(&mut self, project: &str) {
        if !self.home.last_closed.remove(project) {
            self.home.last_closed.insert(project.to_string());
        }
    }
}

/// A folder's last part, or the path itself when it has none.
fn folder_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}
