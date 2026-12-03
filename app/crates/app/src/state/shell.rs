//! The sidebar's own state, as the Swift `Sidebar` keeps it: the Search panel and its query, the
//! Projects disclosure (open by default), and the settings that the Settings page changes (the
//! operator's name, the appearance, the notice switches, the saved brain root), kept in the
//! app's folder. Documents and Open Document… ask for a local file through Rune's file dialog
//! and show it in the Document window.

use crate::route::Route;
use crate::settings::{self, Appearance, Prefs};
use crate::state::State;
use console::BrainRoot;
use console::record::notices::NoticeKind;
use rune::{FileDialogOptions, TextEdit};
use std::path::{Path, PathBuf};

/// The sidebar's panels and the settings.
pub struct Shell {
    pub search_open: bool,
    /// The Search panel's field: empty each time the panel opens.
    pub query: TextEdit,
    pub projects_open: bool,
    /// The Profile's name field; empty shows the default name.
    pub name: TextEdit,
    pub prefs: Prefs,
    /// Where the settings are kept; `None` keeps them in memory only (a test, a scene).
    pub(crate) folder: Option<PathBuf>,
    /// The folder of the last Reveal in Finder, for a test; the Finder opens only in a launch.
    pub(crate) revealed: Option<PathBuf>,
    /// The file of the last Guide press, for a test; the PDF app opens only in a launch.
    pub(crate) guide_opened: Option<PathBuf>,
    /// The session rows' menu, Rename in place and the Archived panel.
    pub rows: crate::state::Rows,
}

impl Default for Shell {
    fn default() -> Shell {
        Shell {
            search_open: false,
            query: TextEdit::new(""),
            projects_open: true,
            name: TextEdit::new(""),
            prefs: Prefs::default(),
            folder: None,
            revealed: None,
            guide_opened: None,
            rows: Default::default(),
        }
    }
}

impl State {
    /// The settings read at launch, and the folder that keeps them; the remembered mode opens
    /// its page, with each mode's item.
    pub fn with_prefs(mut self, folder: Option<PathBuf>) -> State {
        if let Some(folder) = &folder {
            self.shell.prefs = settings::read_prefs(folder);
            self.shell.name = TextEdit::new(self.shell.prefs.name.clone());
            self.restore_modes(settings::read_modes(folder));
        }
        self.shell.folder = folder;
        self
    }

    /// The operator's name as the app shows it.
    pub fn operator_name(&self) -> String {
        settings::display_name(&self.shell.prefs.name)
    }

    /// The name field's edit: the name shows at once, and its file keeps it.
    pub fn set_operator_name(&mut self, tx: &mut rune::Tx) {
        self.shell.prefs.name = self.shell.name.text.trim().to_string();
        if let Some(folder) = self.shell.folder.clone()
            && let Err(error) = settings::write_name(&folder, &self.shell.prefs.name)
        {
            self.toast(
                "The name was not saved".to_string(),
                Some(error.to_string()),
                tx,
            );
        }
    }

    /// Whether the window draws dark, by the appearance setting and the system's.
    pub fn dark(&self, system_dark: bool) -> bool {
        self.shell.prefs.appearance.dark(system_dark)
    }

    /// The Search row: the panel opens with an empty field that has the focus, or closes.
    pub fn toggle_search(&mut self) {
        let open = !self.shell.search_open;
        self.close_shell_panels();
        if open {
            self.shell.search_open = true;
            self.shell.query = TextEdit::new("");
            self.shell.query.focused = true;
        }
    }

    /// Closes the Search panel and the Archived panel. True when one was open.
    pub fn close_shell_panels(&mut self) -> bool {
        let open = self.shell.search_open || self.shell.rows.archived_open;
        self.shell.search_open = false;
        self.shell.rows.archived_open = false;
        self.shell.query.focused = false;
        open
    }

    /// A row of the Search panel: that session's page, and the panel closes.
    pub fn open_found(&mut self, task: &str, live: bool) {
        self.close_shell_panels();
        self.open_row(task, live);
    }

    /// The Projects row: its rows show or hide.
    pub fn toggle_projects(&mut self) {
        self.shell.projects_open = !self.shell.projects_open;
    }

    /// A project's row: Home, with that project for the next start (Scratch sends none).
    pub fn pick_project(&mut self, project: &str) {
        self.home.project = (!project.is_empty()).then(|| project.to_string());
        self.open(Route::Home);
    }

    /// An Appearance segment: the view draws in it at once, and its file keeps it.
    pub fn set_appearance(&mut self, appearance: Appearance, tx: &mut rune::Tx) {
        self.shell.prefs.appearance = appearance;
        if let Some(folder) = self.shell.folder.clone()
            && let Err(error) = settings::write_appearance(&folder, appearance)
        {
            self.toast(
                "The appearance was not saved".to_string(),
                Some(error.to_string()),
                tx,
            );
        }
    }

    /// A Notify switch: off stops new notices of `kind`, and its file keeps the set.
    pub fn set_notice(&mut self, kind: NoticeKind, on: bool, tx: &mut rune::Tx) {
        self.shell.prefs.notices.set_enabled(on, kind);
        if let Some(folder) = self.shell.folder.clone()
            && let Err(error) = settings::write_notices(&folder, &self.shell.prefs.notices)
        {
            self.toast(
                "The notice switches were not saved".to_string(),
                Some(error.to_string()),
                tx,
            );
        }
    }

    /// The notices' master switch: off stops every new notice, and each kind keeps its own
    /// switch. Its file keeps it.
    pub fn set_notices_master(&mut self, on: bool, tx: &mut rune::Tx) {
        self.shell.prefs.notices.set_master(on);
        if let Some(folder) = self.shell.folder.clone()
            && let Err(error) = settings::write_master(&folder, on)
        {
            self.toast(
                "The notifications switch was not saved".to_string(),
                Some(error.to_string()),
                tx,
            );
        }
    }

    /// The Brain section's Choose…: the folder dialog, then the chosen folder as the saved root.
    /// The drivers keep the root of this launch; the saved root is used from the next launch.
    pub fn choose_brain_root(&mut self, tx: &mut rune::Tx) {
        let options = FileDialogOptions {
            title: "Choose Brain Root".into(),
            directory: Some(self.root.path().to_path_buf()),
            ..Default::default()
        };
        tx.open_folder(options, |s: &mut State, result, tx| match result {
            Ok(Some(path)) => s.save_brain_root(path, tx),
            Ok(None) => {}
            Err(error) => s.toast(
                "Choose… is not available".to_string(),
                Some(error.to_string()),
                tx,
            ),
        });
    }

    /// Keeps `path` as the saved root, in the app's folder only.
    fn save_brain_root(&mut self, path: PathBuf, tx: &mut rune::Tx) {
        if let Some(folder) = self.shell.folder.clone()
            && let Err(error) = settings::write_saved(&folder.join(settings::ROOT_FILE), &path)
        {
            return self.toast(
                "The brain root was not saved".to_string(),
                Some(error.to_string()),
                tx,
            );
        }
        self.shell.prefs.root = Some(path);
    }

    /// The saved root, when a launch without `--brain` would use another root than this one.
    pub fn next_launch_root(&self) -> Option<PathBuf> {
        let saved = self.shell.prefs.root.clone()?;
        let next = BrainRoot::resolve(None, Some(saved));
        (next.path() != self.root.path()).then(|| next.path().to_path_buf())
    }

    /// The Brain section's Reveal in Finder: the Finder shows the root of this launch. A test or
    /// a scene only notes the folder.
    pub fn reveal_brain_root(&mut self, tx: &mut rune::Tx) {
        let path = self.root.path().to_path_buf();
        self.shell.revealed = Some(path.clone());
        if self.scene || cfg!(test) {
            return;
        }
        if !path.exists() {
            return self.toast(
                "Reveal in Finder did not open".to_string(),
                Some(format!("{} does not exist", path.display())),
                tx,
            );
        }
        match std::process::Command::new("/usr/bin/open")
            .arg("-R")
            .arg(&path)
            .spawn()
        {
            // `open` returns at once; a thread waits for it, so it leaves no zombie.
            Ok(mut child) => {
                std::thread::spawn(move || child.wait());
            }
            Err(error) => self.toast(
                "Reveal in Finder did not open".to_string(),
                Some(error.to_string()),
                tx,
            ),
        }
    }

    /// The Documents row and File ▸ Open Document…: the file dialog, then the chosen file in the
    /// Document window. The dialog does not block: its answer comes on a later frame.
    pub fn choose_document(&mut self, tx: &mut rune::Tx) {
        self.close_shell_panels();
        let options = FileDialogOptions {
            title: "Open Document".into(),
            ..Default::default()
        };
        tx.open_file(options, |s: &mut State, result, tx| match result {
            Ok(Some(path)) => s.open_local(&path),
            Ok(None) => {}
            Err(error) => s.toast(
                "Open Document… is not available".to_string(),
                Some(error.to_string()),
                tx,
            ),
        });
    }

    /// Shows a local file in the Document window. With no viewer (a state built alone) the path
    /// is only kept.
    pub fn open_local(&mut self, path: &Path) {
        if let (Some(viewer), Some(window)) = (&self.viewer, &self.document_window) {
            window.show(viewer.open_local(path));
        }
        self.docs.local = Some(path.to_path_buf());
    }

    /// The Search panel's Reconnect: the lobby is asked for its sessions now.
    pub fn reconnect_lobby(&mut self) {
        self.run_lobby(vec![console::lobby::LobbyEffect::Repoll]);
    }
}
