//! The Guide button: the sidebar's book and Help ▸ Protean Guide open the guide's PDF in the
//! Mac's PDF app, where a search finds a word. `scripts/guide.sh` builds the PDF from the section
//! files in `docs/guide/` (the app's half) and in the brain repository's `docs/guide/` (the
//! brain's half), into the app's own folder. The tests beside this module hold the app's half to
//! the app's parts: each scene, document kind, panel tab, notice kind, menu item and control has a
//! home in a section, and no section names a part that is gone.

use crate::settings;
use crate::state::State;

impl State {
    /// The Guide press: the guide's file opens outside the app. A missing file is a toast that
    /// names it. A test or a scene only notes the file.
    pub fn open_guide(&mut self, tx: &mut rune::Tx) {
        let folder = self.shell.folder.clone().or_else(settings::app_folder);
        let file = match settings::guide_file(folder.as_deref()) {
            Ok(file) => file,
            Err(why) => {
                return self.toast("The guide did not open".to_string(), Some(why), tx);
            }
        };
        self.shell.guide_opened = Some(file.clone());
        if self.scene || cfg!(test) {
            return;
        }
        match std::process::Command::new("/usr/bin/open")
            .arg(&file)
            .spawn()
        {
            // `open` returns at once; a thread waits for it, so it leaves no zombie.
            Ok(mut child) => {
                std::thread::spawn(move || child.wait());
            }
            Err(error) => self.toast(
                "The guide did not open".to_string(),
                Some(error.to_string()),
                tx,
            ),
        }
    }
}

#[cfg(test)]
#[path = "guide_tests.rs"]
mod tests;
