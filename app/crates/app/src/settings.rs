//! The app's own files in the flavour's folder under `~/Library/Application Support/`
//! (`Protean Rune` for Protean Prime, `Protean Dev` for Protean Dev): the saved brain root
//! (`brain-root`; Settings' Choose… writes it, and a launch without `--brain` reads it), the
//! operator's display name (`operator-name`, one line), the appearance (`appearance`: `system`,
//! `dark` or `light`), the notices' master switch (`notices-master`: `on` or `off`) and the
//! notice kinds switched off (`notices-disabled`: one kind name per line, the Swift app's raw
//! values), and the two modes' remembered state (`modes`: the mode, Build's open item and Chat's
//! open chat, one line each, `console::modes::Remembered`). The app writes nothing else, and
//! nothing under the brain root.

use console::BrainRoot;
use console::modes::Remembered;
use console::record::notices::{NoticeKind, NoticeSettings};
use std::path::{Path, PathBuf};

/// The file that holds the saved root.
pub const ROOT_FILE: &str = "brain-root";
/// The file that holds the operator's display name.
pub const NAME_FILE: &str = "operator-name";
/// The file that holds the appearance.
pub const APPEARANCE_FILE: &str = "appearance";
/// The file that holds the notices' master switch.
pub const MASTER_FILE: &str = "notices-master";
/// The file that holds the notice kinds switched off.
pub const NOTICES_FILE: &str = "notices-disabled";
/// The file that holds the remembered mode and each mode's open item.
pub const MODES_FILE: &str = "modes";
/// The guide's file in the app's folder. `scripts/guide.sh` builds it there.
pub const GUIDE_FILE: &str = "Protean Guide.pdf";
/// The display name while the operator has given none.
pub const DEFAULT_NAME: &str = "Operator";

/// The appearance the window draws in: the system's, or dark or light whatever the system says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Appearance {
    #[default]
    System,
    Dark,
    Light,
}

impl Appearance {
    /// The three choices, in the order Settings shows them.
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Dark, Appearance::Light];

    /// The name in its file (the Swift app's raw value).
    pub fn name(self) -> &'static str {
        match self {
            Appearance::System => "system",
            Appearance::Dark => "dark",
            Appearance::Light => "light",
        }
    }

    /// The segment's words.
    pub fn label(self) -> &'static str {
        match self {
            Appearance::System => "System",
            Appearance::Dark => "Dark",
            Appearance::Light => "Light",
        }
    }

    pub fn parse(name: &str) -> Option<Appearance> {
        Appearance::ALL
            .into_iter()
            .find(|a| a.name() == name.trim())
    }

    /// Whether the window draws dark when the system is dark or not.
    pub fn dark(self, system_dark: bool) -> bool {
        match self {
            Appearance::System => system_dark,
            Appearance::Dark => true,
            Appearance::Light => false,
        }
    }
}

/// The settings that Settings changes, as their files keep them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Prefs {
    /// The name as its file keeps it, trimmed; empty while the operator has given none.
    pub name: String,
    pub appearance: Appearance,
    pub notices: NoticeSettings,
    /// The saved root, which a launch without `--brain` uses.
    pub root: Option<PathBuf>,
}

/// The name the app shows: the operator's, or `DEFAULT_NAME` while it is empty.
pub fn display_name(name: &str) -> String {
    match name.trim() {
        "" => DEFAULT_NAME.to_string(),
        name => name.to_string(),
    }
}

/// The app's folder under the home folder.
pub fn app_folder() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    Some(folder_in(&home))
}

/// The app's folder under `home`.
pub fn folder_in(home: &Path) -> PathBuf {
    home.join("Library/Application Support")
        .join(console::Flavour::built().settings_folder())
}

/// The guide's file in `folder`, or why the Guide button cannot open it: the app has no folder,
/// or no build has put the guide there yet.
pub fn guide_file(folder: Option<&Path>) -> Result<PathBuf, String> {
    let Some(folder) = folder else {
        return Err("the app has no settings folder".to_string());
    };
    let file = folder.join(GUIDE_FILE);
    if file.is_file() {
        Ok(file)
    } else {
        Err(format!(
            "{} does not exist; scripts/guide.sh builds it",
            file.display()
        ))
    }
}

/// The settings in `folder`: a missing or unreadable file is the default, and a name the app does
/// not know is left out.
pub fn read_prefs(folder: &Path) -> Prefs {
    let text = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap_or_default();
    let appearance = Appearance::parse(&text(APPEARANCE_FILE)).unwrap_or_default();
    let disabled = text(NOTICES_FILE)
        .lines()
        .filter_map(|l| NoticeKind::parse(l.trim()))
        .map(|k| k.name().to_string())
        .collect();
    let name = text(NAME_FILE)
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .to_string();
    Prefs {
        name,
        appearance,
        notices: NoticeSettings {
            master: text(MASTER_FILE).trim() != "off",
            disabled,
        },
        root: read_saved(&folder.join(ROOT_FILE)),
    }
}

fn write_in(folder: &Path, name: &str, text: String) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    std::fs::write(folder.join(name), text)
}

/// Keeps the operator's name, trimmed, as the one line of its file in `folder`.
pub fn write_name(folder: &Path, name: &str) -> std::io::Result<()> {
    write_in(folder, NAME_FILE, format!("{}\n", name.trim()))
}

/// Keeps the notices' master switch as the one line of its file in `folder`.
pub fn write_master(folder: &Path, on: bool) -> std::io::Result<()> {
    write_in(
        folder,
        MASTER_FILE,
        format!("{}\n", if on { "on" } else { "off" }),
    )
}

/// Keeps `appearance` as the one line of its file in `folder`.
pub fn write_appearance(folder: &Path, appearance: Appearance) -> std::io::Result<()> {
    write_in(folder, APPEARANCE_FILE, format!("{}\n", appearance.name()))
}

/// Keeps the kinds switched off, one name per line, in `folder`.
pub fn write_notices(folder: &Path, notices: &NoticeSettings) -> std::io::Result<()> {
    let lines: String = notices.disabled.iter().map(|n| format!("{n}\n")).collect();
    write_in(folder, NOTICES_FILE, lines)
}

/// The remembered state of the two modes in `folder`: a missing or unreadable file, and each
/// value that it does not hold, is the default (Build, the live page, no chat).
pub fn read_modes(folder: &Path) -> Remembered {
    Remembered::parse(&std::fs::read_to_string(folder.join(MODES_FILE)).unwrap_or_default())
}

/// Keeps the remembered state of the two modes in its file in `folder`.
pub fn write_modes(folder: &Path, remembered: &Remembered) -> std::io::Result<()> {
    write_in(folder, MODES_FILE, remembered.print())
}

/// The saved root's file, under the home folder.
pub fn saved_root_file() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    Some(root_file_in(&home))
}

/// The saved root's file under `home`.
pub fn root_file_in(home: &Path) -> PathBuf {
    folder_in(home).join(ROOT_FILE)
}

/// The path after `--brain` in the app's own arguments (the words Rune does not read). A
/// `--brain` without a path is an error.
pub fn brain_arg(args: &[String]) -> Result<Option<PathBuf>, String> {
    let mut words = args.iter().filter(|a| a.as_str() != "--");
    while let Some(word) = words.next() {
        if word == "--brain" {
            return match words.next() {
                Some(path) if !path.is_empty() && !path.starts_with("--") => {
                    Ok(Some(PathBuf::from(path)))
                }
                _ => Err("--brain needs a path".to_string()),
            };
        }
        if let Some(path) = word.strip_prefix("--brain=") {
            return match path {
                "" => Err("--brain needs a path".to_string()),
                path => Ok(Some(PathBuf::from(path))),
            };
        }
    }
    Ok(None)
}

/// The saved root, or `None` when the file is missing or empty.
pub fn read_saved(file: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(file).ok()?;
    let line = text.lines().next()?.trim();
    (!line.is_empty()).then(|| PathBuf::from(line))
}

/// Saves `root` as the one line of `file`.
pub fn write_saved(file: &Path, root: &Path) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(file, format!("{}\n", root.display()))
}

/// A path as the user gave it, made absolute against the working folder. A path that starts
/// with `~` stays as it is: `BrainRoot::resolve` reads it under the home folder.
pub fn absolute(path: &Path) -> PathBuf {
    if path.starts_with("~") {
        return path.to_path_buf();
    }
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The root of this launch from the app's arguments and the saved file: `--brain` wins for this
/// launch only, then the saved path, then the flavour's default root. The flag never writes the
/// saved root, so a look at a scratch root does not send the next plain launch there; only
/// Settings' Choose… changes the saved root.
pub fn startup(args: &[String], file: Option<&Path>) -> Result<BrainRoot, String> {
    let arg = brain_arg(args)?.map(|p| absolute(&p));
    let saved = file.and_then(read_saved);
    Ok(BrainRoot::resolve(arg, saved))
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
