//! The guide follows the app. The app's half of the guide is the section files in `docs/guide/`.
//! A section names the parts that it is the home of with `\covers{kind}{name}`. These tests
//! compare the markers with the code, in both directions: each scene, document kind, panel tab,
//! notice kind, menu item (Steer… of the aemorph's menu included), thread control, control of the
//! modes, control of the question chats, control of the aemorphs, control of Steer, control of the
//! documents of an aemorph and control of the flow has a home in a section, and no section names
//! a part that is gone. So a change that adds or removes one of these fails here until the guide
//! follows. A change in how a part behaves does not show here: the map's rule covers it
//! (`CLAUDE.md`).
//!
//! A clone without `docs/guide/` or without `scripts/guide.sh` skips each test that reads it: the
//! test returns at once and prints one line that says why.

use crate::menus::{self, Entry};
use crate::settings;
use crate::state::State;
use console::Flavour;
use console::record::notices::NoticeKind;
use console::record::panel::SidePanelTab;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const HOW: &str = "the guide must follow the app: change the section file in docs/guide/ that is \
                   the home of this part, or add one (the rule is in CLAUDE.md)";

fn guide_folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/guide")
}

/// Whether this clone has the guide's folder. Without it, one line says that the test skips.
fn guide_here() -> bool {
    let here = guide_folder().is_dir();
    if !here {
        println!("skipped: this clone has no docs/guide/, so no section file is read");
    }
    here
}

/// The section files, by name: `NN-name.tex`. The preamble's name starts with `_`.
fn sections() -> Vec<(String, String)> {
    let mut files: Vec<(String, String)> = std::fs::read_dir(guide_folder())
        .expect("docs/guide/ exists")
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let name = path.file_name()?.to_str()?.to_string();
            let section = name.ends_with(".tex") && !name.starts_with('_');
            section.then(|| {
                (
                    name,
                    std::fs::read_to_string(&path).expect("a section reads"),
                )
            })
        })
        .collect();
    files.sort();
    files
}

/// Each `\covers{kind}{name}` in `text`.
fn covers(text: &str) -> BTreeSet<(String, String)> {
    let mut found = BTreeSet::new();
    for part in text.split("\\covers{").skip(1) {
        let Some((kind, rest)) = part.split_once("}{") else {
            continue;
        };
        if let Some((name, _)) = rest.split_once('}') {
            found.insert((kind.to_string(), name.to_string()));
        }
    }
    found
}

/// Each kind of part and the names that exist now, read from the code.
fn parts() -> BTreeSet<(String, String)> {
    let mut parts = BTreeSet::new();
    let mut add = |kind: &str, name: &str| parts.insert((kind.to_string(), name.to_string()));
    for (name, _) in crate::scenes::SCENES {
        add("scene", name);
    }
    for (name, _) in crate::viewer::scenes::SCENES {
        add("document", name);
    }
    for tab in SidePanelTab::ALL {
        add("tab", tab.title());
    }
    for kind in NoticeKind::ALL {
        add("notice", kind.name());
    }
    for entry in menus::entries(&State::unresolved()) {
        if let Entry::Item(item) = entry {
            add("menu", item.id);
        }
    }
    // The question chats' item shows only with a lobby that serves them, which a bare state has
    // not.
    add("menu", menus::ABOUT_ITEM);
    // So does New Aemorph…, with a lobby that serves the keeper.
    add("menu", menus::NEW_AEMORPH_ITEM);
    // Steer… is an item of the aemorph's menu, with a lobby that takes a steer.
    add("menu", crate::views::aemorph_steer::STEER_MENU_ITEM);
    for control in crate::views::panel::THREAD_CONTROLS {
        add("control", control);
    }
    for control in crate::views::modes::CONTROLS {
        add("control", control);
    }
    for control in crate::views::chat_about::CONTROLS {
        add("control", control);
    }
    for control in crate::views::aemorphs::CONTROLS {
        add("control", control);
    }
    for control in crate::views::aemorph_log::CONTROLS {
        add("control", control);
    }
    for control in crate::views::aemorph_steer::CONTROLS {
        add("control", control);
    }
    for control in crate::views::aemorph_documents::CONTROLS {
        add("control", control);
    }
    for control in crate::views::flow::CONTROLS {
        add("control", control);
    }
    parts
}

fn marked() -> BTreeSet<(String, String)> {
    sections()
        .iter()
        .flat_map(|(_, body)| covers(body))
        .collect()
}

fn listed(parts: &[&(String, String)]) -> String {
    parts
        .iter()
        .map(|(kind, name)| format!("\\covers{{{kind}}}{{{name}}}"))
        .collect::<Vec<_>>()
        .join(", ")
}

#[test]
fn each_section_file_is_one_section_with_balanced_braces_and_no_package() {
    if !guide_here() {
        return;
    }
    let files = sections();
    assert!(!files.is_empty(), "docs/guide/ holds no section file");
    for (name, body) in &files {
        let bytes = name.as_bytes();
        assert!(
            bytes.len() > 7
                && bytes[0].is_ascii_digit()
                && bytes[1].is_ascii_digit()
                && bytes[2] == b'-',
            "{name}: a section file is NN-name.tex, and its number gives its place"
        );
        assert!(
            body.starts_with("\\section{"),
            "{name}: the first line is its \\section{{...}}"
        );
        assert_eq!(
            body.matches("\\section{").count(),
            1,
            "{name}: one file holds one section"
        );
        let bare = body.replace("\\{", "").replace("\\}", "");
        assert_eq!(
            bare.matches('{').count(),
            bare.matches('}').count(),
            "{name}: the braces do not balance"
        );
        for banned in [
            "\\usepackage",
            "\\input",
            "\\include",
            "\\newcommand",
            "\\capvalue",
            "``",
        ] {
            assert!(
                !body.contains(banned),
                "{name}: {banned} does not belong in a section of the app's half"
            );
        }
    }
}

#[test]
fn each_part_of_the_app_has_a_home_in_the_guide() {
    if !guide_here() {
        return;
    }
    let (parts, marked) = (parts(), marked());
    let missing: Vec<_> = parts.difference(&marked).collect();
    assert!(
        missing.is_empty(),
        "no section carries {}; {HOW}",
        listed(&missing)
    );
}

#[test]
fn the_guide_names_no_part_that_is_gone() {
    if !guide_here() {
        return;
    }
    let (parts, marked) = (parts(), marked());
    let gone: Vec<_> = marked.difference(&parts).collect();
    assert!(
        gone.is_empty(),
        "the guide still carries {}, and the app has no such part (the kinds are scene, document, \
         tab, notice, menu, control); {HOW}",
        listed(&gone)
    );
}

#[test]
fn the_markers_are_read_from_the_text() {
    let found = covers("\\section{A}\n\\covers{scene}{home}\n\\covers{menu}{view-logs} text");
    let want: BTreeSet<(String, String)> = [("scene", "home"), ("menu", "view-logs")]
        .into_iter()
        .map(|(kind, name)| (kind.to_string(), name.to_string()))
        .collect();
    assert_eq!(found, want);
}

#[test]
fn the_build_script_puts_the_guide_where_each_flavour_looks_for_it() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/guide.sh");
    let Ok(script) = std::fs::read_to_string(&path) else {
        println!("skipped: this clone has no scripts/guide.sh, so the build script is not read");
        return;
    };
    for flavour in [Flavour::Prime, Flavour::Dev] {
        let folder = format!("folder=\"{}\"", flavour.settings_folder());
        assert!(script.contains(&folder), "guide.sh names {folder}");
    }
    let file = format!("/{}\"", settings::GUIDE_FILE);
    assert!(
        script.contains(&file),
        "guide.sh writes {}",
        settings::GUIDE_FILE
    );
    let bundle = include_str!("../../../scripts/bundle.sh");
    assert!(
        bundle.contains("scripts/guide.sh"),
        "bundle.sh builds the guide, so each app build and each promotion renews it"
    );
}

#[test]
fn the_guide_file_is_in_the_app_folder_and_a_missing_one_says_how_to_build_it() {
    let folder =
        std::env::temp_dir().join(format!("protean-rune-guide-file-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a scratch folder");
    let why = settings::guide_file(Some(&folder)).expect_err("no guide yet");
    assert!(
        why.contains(settings::GUIDE_FILE) && why.contains("scripts/guide.sh"),
        "{why}"
    );
    assert_eq!(
        settings::guide_file(None).expect_err("no folder"),
        "the app has no settings folder"
    );
    let file = folder.join(settings::GUIDE_FILE);
    std::fs::write(&file, b"%PDF-1.5").expect("a guide");
    assert_eq!(settings::guide_file(Some(&folder)), Ok(file));
    let _ = std::fs::remove_dir_all(&folder);
}
