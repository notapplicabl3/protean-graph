//! The sidebar's rows and panels driven through `rune::Runtime`: Search filters as the query is
//! typed and a row opens its session, a project row sets Home's project, Documents asks the file
//! dialog, and the Settings page opens from the gear, the foot's name and ⌘,, changes the kit the
//! view builds, and keeps its choices in the files of a scratch folder.

use super::tests::{click, disabled, keys, runtime, settle};
use super::*;
use crate::attention::{Attention, Link};
use crate::settings::{self, Appearance};
use crate::views;
use console::record::notices::{NoticeGroup, NoticeKind};
use console::record::search;
use rune::{FileDialogKind, Key, KeyEvent, Mods, Runtime};

const NEXT: &str = include_str!("../../console/fixtures/snapshot-thinking-next.json");

fn has(rt: &Runtime<State>, key: &str) -> bool {
    keys(rt).iter().any(|k| k == key)
}

/// The tasks of the Search panel's rows, in their order.
fn found(rt: &Runtime<State>) -> Vec<String> {
    keys(rt)
        .into_iter()
        .filter_map(|k| k.strip_prefix("search-result-").map(str::to_string))
        .collect()
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("protean-rune-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn the_search_panel_filters_as_the_query_is_typed_and_a_row_opens_its_session() {
    let mut rt = runtime(home);
    assert!(!has(&rt, "search-panel"), "the panel starts closed");
    click(&mut rt, "search-row");
    assert!(has(&rt, "search-panel"), "Search opens its panel");
    assert!(rt.state.shell.query.focused, "the field has the focus");
    let sessions = home_index().sessions;
    let all: Vec<String> = sessions.iter().map(|s| s.task.clone()).collect();
    assert_eq!(found(&rt), all, "an empty query lists every session");
    let mut typed = String::new();
    for c in "protean".chars() {
        rt.key(KeyEvent {
            key: Key::Text(c.to_string()),
            mods: Mods::default(),
        });
        settle(&mut rt);
        typed.push(c);
        let want: Vec<String> = search::filter(&sessions, &typed)
            .iter()
            .map(|s| s.task.clone())
            .collect();
        assert_eq!(found(&rt), want, "the rows for {typed:?}");
    }
    assert_eq!(rt.state.shell.query.text, "protean");
    assert_eq!(found(&rt).len(), 2, "two sessions name protean");
    let task = "task-20261020T090000";
    click(&mut rt, &format!("search-result-{task}"));
    assert_eq!(rt.state.route, Route::Record(task.to_string()));
    assert!(!rt.state.shell.search_open, "a row closes the panel");
    assert!(!has(&rt, "search-panel"));
}

#[test]
fn a_query_that_matches_nothing_says_so_and_escape_closes_the_panel() {
    let mut rt = runtime(home);
    click(&mut rt, "search-row");
    for c in "zzz".chars() {
        rt.key(KeyEvent {
            key: Key::Text(c.to_string()),
            mods: Mods::default(),
        });
    }
    settle(&mut rt);
    assert!(found(&rt).is_empty());
    assert!(has(&rt, "search-none"), "the no-match words show");
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert!(!rt.state.shell.search_open, "Escape closes the panel");
}

#[test]
fn a_project_row_sets_homes_project_and_shows_home() {
    let mut rt = runtime(live);
    assert_eq!(rt.state.route, Route::Live);
    assert!(
        has(&rt, "project-row-protean-mac"),
        "Projects is open by default"
    );
    click(&mut rt, "project-row-protean-mac");
    assert_eq!(rt.state.route, Route::Home);
    assert_eq!(rt.state.home.project.as_deref(), Some("protean-mac"));
    click(&mut rt, "project-row-scratch");
    assert_eq!(rt.state.home.project, None, "Scratch sends no project");
    click(&mut rt, "projects-row");
    assert!(
        !has(&rt, "project-row-protean-mac"),
        "Projects closes its rows"
    );
}

#[test]
fn documents_asks_the_file_dialog_and_shows_the_chosen_file() {
    let mut rt = runtime(home);
    click(&mut rt, "documents-row");
    let (kind, options) = rt.file_dialog().expect("the file dialog is open");
    assert_eq!(kind, FileDialogKind::Open);
    assert_eq!(options.title, "Open Document");
    let path = PathBuf::from("/fixture/notes.md");
    rt.resolve_file_dialog(Some(path.clone())).expect("answer");
    settle(&mut rt);
    assert_eq!(rt.state.docs.local, Some(path), "the chosen file is shown");
}

/// The text of the element keyed `key`.
fn text_of(rt: &Runtime<State>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .and_then(|e| e.text)
        .unwrap_or_else(|| panic!("no text keyed {key}"))
}

/// Types `words` into the focused field, one key at a time.
fn type_in(rt: &mut Runtime<State>, words: &str) {
    for c in words.chars() {
        rt.key(KeyEvent {
            key: Key::Text(c.to_string()),
            mods: Mods::default(),
        });
    }
    settle(rt);
}

/// The window's own key handler, as the window calls it for a key no control took.
fn window_key(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    let ev = KeyEvent { key, mods };
    rt.update(move |s, tx| {
        crate::keys::on_key(s, &ev, tx);
    });
    settle(rt);
}

/// Scrolls the page to the element keyed `key`, then presses it, as a person would.
fn click_shown(rt: &mut Runtime<State>, key: &str) {
    let target = key.to_string();
    rt.update(move |_, tx| tx.scroll_into_view(target));
    settle(rt);
    let e = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key}"));
    assert!(
        e.visible[2] > 0.0 && e.visible[3] > 0.0,
        "{key} is in the window after the scroll"
    );
    click(rt, key);
}

/// Home with the Settings page open and its files in `folder`.
fn settings_in(folder: &Path) -> Runtime<State> {
    let mut rt = runtime(home);
    rt.state.shell.folder = Some(folder.to_path_buf());
    click(&mut rt, "settings-gear");
    assert!(has(&rt, "settings-page"));
    rt
}

fn gear_fill(rt: &Runtime<State>) -> f32 {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("settings-gear"))
        .map(|e| e.fill.a)
        .expect("the gear")
}

#[test]
fn the_book_at_the_foot_opens_the_guide_and_a_missing_guide_is_a_toast_that_names_the_file() {
    let folder = scratch("guide-book");
    std::fs::create_dir_all(&folder).expect("a scratch folder");
    let mut rt = runtime(home);
    rt.state.shell.folder = Some(folder.clone());
    // No build has put the guide there yet: nothing opens, and the toast says how to build it.
    click(&mut rt, "guide-button");
    assert_eq!(rt.state.shell.guide_opened, None);
    let toast = rt.state.toasts.items().last().expect("a toast").clone();
    assert_eq!(toast.title, "The guide did not open");
    let line = toast.line.expect("the reason");
    assert!(
        line.contains(settings::GUIDE_FILE) && line.contains("scripts/guide.sh"),
        "{line}"
    );
    // With the file there, the press opens it; a test opens no PDF app.
    let file = folder.join(settings::GUIDE_FILE);
    std::fs::write(&file, b"%PDF-1.5").expect("a guide");
    click(&mut rt, "guide-button");
    assert_eq!(rt.state.shell.guide_opened, Some(file));
    assert_eq!(
        rt.state.route,
        Route::Home,
        "the press leaves the page as it is"
    );
    // The book is on every page, beside the gear.
    for scene in [live as fn(&mut State), settings, no_brain] {
        assert!(has(&runtime(scene), "guide-button"));
    }
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_gear_the_name_line_and_command_comma_each_open_the_settings_page() {
    let mut rt = runtime(live);
    let resting = gear_fill(&rt);
    click(&mut rt, "settings-gear");
    assert_eq!(rt.state.route, Route::Settings, "the gear opens the page");
    assert!(has(&rt, "settings-page") && !has(&rt, "flow"));
    assert_eq!(rt.state.route.title(&rt.state), "Settings");
    assert!(
        gear_fill(&rt) > resting,
        "the gear shows selected while the page shows"
    );
    // Any sidebar row leaves the page as it leaves any page.
    click(&mut rt, "home-row");
    assert_eq!(rt.state.route, Route::Home);
    assert_eq!(gear_fill(&rt), resting);

    let mut rt = runtime(live);
    click(&mut rt, "lobby-phase");
    assert_eq!(rt.state.route, Route::Settings, "the name's line opens it");
    let task = rt.state.session.snapshot().expect("attached").task.clone();
    click(&mut rt, &format!("session-{task}"));
    assert_eq!(rt.state.route, Route::Live, "a session row leaves it");

    let mut rt = runtime(search);
    assert!(rt.state.shell.search_open);
    let mods = Mods {
        logo: true,
        ..Mods::default()
    };
    window_key(&mut rt, Key::Command(','), mods);
    assert_eq!(rt.state.route, Route::Settings, "⌘, opens it");
    assert!(!rt.state.shell.search_open, "the Search panel closes");
    assert!(!has(&rt, "settings-panel") && !has(&rt, "settings-scrim"));
    // Escape on the page leaves it where it is.
    window_key(&mut rt, Key::Escape, Mods::default());
    assert_eq!(rt.state.route, Route::Settings);
}

#[test]
fn the_six_section_headers_show_in_order_and_about_is_last() {
    let rt = runtime(settings);
    let mut titles: Vec<(f32, String)> = rt
        .elements()
        .into_iter()
        .filter(|e| e.key.as_deref() == Some("settings-section-title"))
        .map(|e| (e.rect[1], e.text.unwrap_or_default()))
        .collect();
    titles.sort_by(|a, b| a.0.total_cmp(&b.0));
    let words: Vec<&str> = titles.iter().map(|t| t.1.as_str()).collect();
    assert_eq!(words, crate::views::settings::SECTIONS);
    assert_eq!(
        words,
        [
            "Profile",
            "Appearance",
            "Notifications",
            "Brain",
            "Connections",
            "About"
        ]
    );
    let groups: Vec<String> = NoticeGroup::ALL
        .iter()
        .map(|g| format!("notice-group-{}", g.name()))
        .collect();
    for (key, kinds) in groups.iter().zip(NoticeGroup::ALL.map(|g| g.kinds())) {
        assert!(has(&rt, key), "the {key} group shows");
        for kind in kinds {
            assert!(has(&rt, &format!("notice-switch-{}", kind.name())));
        }
    }
    assert_eq!(
        text_of(&rt, "about-version"),
        format!("Version {}", env!("CARGO_PKG_VERSION"))
    );
    assert!(
        !has(&rt, "settings-save"),
        "no Save button: each change applies"
    );
}

#[test]
fn a_typed_name_shows_in_the_foot_and_its_file_keeps_it() {
    let folder = scratch("name");
    let mut rt = settings_in(&folder);
    assert_eq!(text_of(&rt, "operator-name"), settings::DEFAULT_NAME);
    click(&mut rt, "profile-name");
    type_in(&mut rt, "A. Tester");
    assert_eq!(rt.state.shell.name.text, "A. Tester");
    assert_eq!(
        text_of(&rt, "operator-name"),
        "A. Tester",
        "the foot shows it"
    );
    assert_eq!(
        std::fs::read_to_string(folder.join(settings::NAME_FILE)).expect("read"),
        "A. Tester\n"
    );
    let later = State::unresolved().with_prefs(Some(folder.clone()));
    assert_eq!(later.operator_name(), "A. Tester");
    assert_eq!(
        later.shell.name.text, "A. Tester",
        "the field shows it again"
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_master_switch_off_disables_the_ten_kinds_and_stops_notices() {
    let folder = scratch("master");
    let mut rt = settings_in(&folder);
    click(&mut rt, "notice-switch-verdict");
    assert!(!rt.state.shell.prefs.notices.chosen(NoticeKind::Verdict));
    for kind in NoticeKind::ALL {
        assert!(!disabled(&rt, &format!("notice-switch-{}", kind.name())));
    }
    click(&mut rt, "notices-master");
    assert!(!rt.state.shell.prefs.notices.master);
    assert!(
        has(&rt, "notices-off"),
        "one line says why the kinds are off"
    );
    for kind in NoticeKind::ALL {
        let key = format!("notice-switch-{}", kind.name());
        assert!(disabled(&rt, &key), "{key} shows disabled");
        assert!(!rt.state.shell.prefs.notices.enabled(kind));
    }
    // A press on a disabled switch changes nothing.
    click(&mut rt, "notice-switch-question");
    assert!(rt.state.shell.prefs.notices.chosen(NoticeKind::Question));
    // The notices read the state's settings: with the master off nothing posts.
    let (first, later) = (thinking(), snapshot(NEXT));
    let mut a = Attention::default();
    a.observe(
        Some(&first),
        Link::Attached,
        "",
        &rt.state.shell.prefs.notices,
    );
    assert!(
        a.observe(
            Some(&later),
            Link::Attached,
            "",
            &rt.state.shell.prefs.notices
        )
        .is_empty(),
        "the master off stops every notice"
    );
    let file = |name: &str| std::fs::read_to_string(folder.join(name)).expect("read");
    assert_eq!(file(settings::MASTER_FILE), "off\n");
    // On again: each kind is as its own switch left it, and a later launch reads both files.
    click(&mut rt, "notices-master");
    assert_eq!(file(settings::MASTER_FILE), "on\n");
    assert!(!disabled(&rt, "notice-switch-question"));
    let back = State::unresolved().with_prefs(Some(folder.clone()));
    assert!(back.shell.prefs.notices.master);
    assert!(!back.shell.prefs.notices.enabled(NoticeKind::Verdict));
    assert!(back.shell.prefs.notices.enabled(NoticeKind::Question));
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn choose_saves_the_folder_as_the_saved_root_used_from_the_next_launch() {
    let folder = scratch("root");
    let mut rt = settings_in(&folder);
    let this_launch = rt.state.root.path().to_path_buf();
    assert_eq!(
        text_of(&rt, "brain-root"),
        this_launch.display().to_string()
    );
    assert!(!has(&rt, "brain-next"));
    click_shown(&mut rt, "brain-choose");
    let (kind, options) = rt.file_dialog().expect("the folder dialog is open");
    assert_eq!(kind, FileDialogKind::Folder);
    assert_eq!(options.title, "Choose Brain Root");
    let chosen = folder.join("chosen-brain");
    rt.resolve_file_dialog(Some(chosen.clone()))
        .expect("answer");
    settle(&mut rt);
    assert_eq!(
        std::fs::read_to_string(folder.join(settings::ROOT_FILE)).expect("read"),
        format!("{}\n", chosen.display()),
        "the saved root's file in the app's folder"
    );
    assert_eq!(
        rt.state.root.path(),
        this_launch,
        "the drivers keep this root"
    );
    assert_eq!(
        text_of(&rt, "brain-next"),
        format!("Used from the next launch: {}", chosen.display())
    );
    assert_eq!(
        settings::startup(&[], Some(&folder.join(settings::ROOT_FILE)))
            .expect("startup")
            .path(),
        chosen,
        "the next plain launch reads it"
    );
    // Reveal in Finder names this launch's root; a test opens no Finder.
    click_shown(&mut rt, "brain-reveal");
    assert_eq!(rt.state.shell.revealed, Some(this_launch));
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_connections_rows_show_a_state_and_reconnect_asks_the_lobby_again() {
    let mut rt = runtime(no_brain);
    click(&mut rt, "settings-gear");
    let lobby = text_of(&rt, "lobby-state");
    assert!(lobby.starts_with("no lobby · "), "{lobby}");
    let console = text_of(&rt, "console-state");
    assert!(console.starts_with("Disconnected"), "{console}");
    for words in [&lobby, &console] {
        assert!(!words.contains("127.0.0.1") && !words.contains("token"));
    }
    assert!(!disabled(&rt, "connections-reconnect"));
    rt.state.lobby_queued.clear();
    click_shown(&mut rt, "connections-reconnect");
    assert!(
        rt.state
            .lobby_queued
            .iter()
            .any(|e| matches!(e, console::lobby::LobbyEffect::Repoll)),
        "Reconnect polls the lobby"
    );
    // With a lobby that answers, Reconnect is off and says why.
    let mut rt = runtime(settings);
    assert!(disabled(&rt, "connections-reconnect"));
    assert!(text_of(&rt, "lobby-state").starts_with("lobby connected"));
    click(&mut rt, "settings-gear");
    assert_eq!(rt.state.route, Route::Settings);
}

#[test]
fn a_state_built_for_a_test_or_a_scene_keeps_its_settings_in_memory() {
    assert_eq!(State::unresolved().shell.folder, None);
    for (name, scene) in SCENES {
        let mut s = State::unresolved();
        scene(&mut s);
        assert_eq!(s.shell.folder, None, "{name} writes no file");
    }
}

#[test]
fn the_appearance_choice_changes_the_kit_and_is_read_back_from_its_file() {
    let folder = scratch("appearance");
    let mut rt = runtime(home);
    rt.state.shell.folder = Some(folder.clone());
    click(&mut rt, "settings-gear");
    assert!(has(&rt, "settings-page"), "the gear opens Settings");
    // System follows the system's appearance.
    assert!(views::kit(&rt.state, true).dark);
    assert!(!views::kit(&rt.state, false).dark);
    click(&mut rt, "appearance/segment1");
    assert_eq!(rt.state.shell.prefs.appearance, Appearance::Dark);
    assert!(views::kit(&rt.state, false).dark, "Dark draws dark always");
    assert_eq!(settings::read_prefs(&folder).appearance, Appearance::Dark);
    click(&mut rt, "appearance/segment2");
    assert!(
        !views::kit(&rt.state, true).dark,
        "Light draws light always"
    );
    assert_eq!(settings::read_prefs(&folder).appearance, Appearance::Light);
    click(&mut rt, "appearance/segment0");
    assert!(views::kit(&rt.state, true).dark);
    assert!(!views::kit(&rt.state, false).dark);
    assert_eq!(settings::read_prefs(&folder).appearance, Appearance::System);
    // A notice switch keeps the set in its own file; a later launch reads both back.
    click(&mut rt, "notice-switch-explore");
    assert!(!rt.state.shell.prefs.notices.enabled(NoticeKind::Explore));
    let later = State::unresolved().with_prefs(Some(folder.clone()));
    assert_eq!(later.shell.prefs.appearance, Appearance::System);
    assert!(!later.shell.prefs.notices.enabled(NoticeKind::Explore));
    assert!(later.shell.prefs.notices.enabled(NoticeKind::Question));
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_lobby_row_has_start_stop_and_restart_each_on_from_the_lobby_process() {
    use console::lobby_process::ProcessEffect;
    let mut rt = runtime(settings);
    // The scene: a lobby answers, and the scene's root has no lobby program.
    assert!(disabled(&rt, "lobby-start"));
    assert!(!disabled(&rt, "lobby-stop"));
    assert!(disabled(&rt, "lobby-restart"));
    let help = |rt: &Runtime<State>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .and_then(|e| e.help)
            .unwrap_or_default()
    };
    assert!(help(&rt, "lobby-start").contains("A lobby answers"));
    assert!(help(&rt, "lobby-restart").contains("No lobby program"));
    assert!(text_of(&rt, "lobby-process").contains("No lobby program"));
    // Stop goes at once, with no dialog. A state built for a test has no process driver: the
    // stop waits in the queue, and no process gets a signal.
    rt.state.process_queued.clear();
    click_shown(&mut rt, "lobby-stop");
    assert_eq!(rt.state.dialog, crate::state::Dialog::Closed);
    assert_eq!(rt.state.process_queued, vec![ProcessEffect::Stop]);
    assert!(rt.state.process_driver.is_none());
    assert!(disabled(&rt, "lobby-stop"), "the stop is on its way");
    assert_eq!(text_of(&rt, "lobby-process"), "The app stops the lobby.");
}

#[test]
fn a_root_with_a_lobby_program_asks_for_one_start_at_the_first_lookup_and_no_more() {
    use console::lobby_process::{ProcessEffect, ProcessPhase};
    let tree = scratch("lobby-start");
    let root = tree.join("repo/brain/protean");
    std::fs::create_dir_all(root.join("state")).expect("the root");
    std::fs::create_dir_all(tree.join("repo/.venv/bin")).expect("the venv");
    std::fs::write(tree.join("repo/.venv/bin/protean"), "#!/bin/sh\n").expect("the program");
    let mut state = State::new(console::BrainRoot::at(&root));
    let absent = || console::LobbyEvent::Absent {
        reason: "no lobby.json: run protean lobby".into(),
        now: std::time::Instant::now(),
    };
    state.look_lobby(&absent());
    let spawns = |s: &State| {
        s.process_queued
            .iter()
            .filter(|e| matches!(e, ProcessEffect::Spawn { .. }))
            .count()
    };
    assert_eq!(spawns(&state), 1, "one start at the first lookup");
    assert!(matches!(
        state.process.phase(),
        ProcessPhase::Starting { .. }
    ));
    assert!(state.process_driver.is_none(), "a test starts no process");
    for _ in 0..3 {
        state.look_lobby(&absent());
    }
    assert_eq!(spawns(&state), 1, "no second start");
    let _ = std::fs::remove_dir_all(&tree);
}
