//! Each menu item makes the same change as its control on the page, and a Run item is on exactly
//! when its control is, on the attached session's own page only.

use super::*;
use crate::scenes::{self, attach, live, thinking};
use crate::state::Dialog;
use crate::views;
use rune::{Env, FileDialogKind, Key, KeyEvent, Mods, Runtime};

fn runtime(scene: fn(&mut State)) -> Runtime<State> {
    let mut state = State::unresolved();
    scene(&mut state);
    let env = Env {
        system_dark: true,
        scale: 2.0,
    };
    let mut rt = Runtime::new(state, views::view, crate::SIZE, env);
    rt.frame(0.0);
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
}

fn click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn disabled(rt: &Runtime<State>, key: &str) -> bool {
    fn find<'a>(v: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
        if v["key"] == key {
            return Some(v);
        }
        v["children"].as_array()?.iter().find_map(|c| find(c, key))
    }
    let tree = rt.accessibility_json();
    let node = find(&tree, key).unwrap_or_else(|| panic!("no node keyed {key}"));
    node["states"]
        .as_array()
        .is_some_and(|s| s.iter().any(|x| x == "disabled"))
}

fn item_of(rt: &Runtime<State>, id: &str) -> Item {
    find(&entries(&rt.state), id).unwrap_or_else(|| panic!("no menu item {id}"))
}

/// Picks the item as the menu does: its action runs as an update.
fn pick(rt: &mut Runtime<State>, id: &str) {
    let action = item_of(rt, id).action;
    rt.update(action);
    settle(rt);
}

fn task(rt: &Runtime<State>) -> String {
    rt.state.page_task().expect("a session page")
}

#[test]
fn each_view_item_makes_the_same_change_as_its_control() {
    for (id, control, tab) in [
        ("view-documents", "tool-documents", SidePanelTab::Documents),
        ("view-context", "tool-context", SidePanelTab::Context),
        ("view-chat", "tool-chat", SidePanelTab::Chat),
    ] {
        let (mut menu, mut page) = (runtime(live), runtime(live));
        assert_eq!(item_of(&menu, id).title, format!("Show {}", tab.title()));
        pick(&mut menu, id);
        click(&mut page, control);
        let t = task(&menu);
        assert_eq!(
            menu.state.page.panel(&t).open(),
            Some(tab),
            "{id} opens its tab"
        );
        assert_eq!(
            menu.state.page.panel(&t),
            page.state.page.panel(&t),
            "{id} as {control}"
        );
        assert_eq!(item_of(&menu, id).title, format!("Hide {}", tab.title()));
        pick(&mut menu, id);
        assert_eq!(
            menu.state.page.panel(&t).open(),
            None,
            "a second pick closes it"
        );
    }
    // Graph and Session, as More ▸ Graph and the Graph's way back.
    let (mut menu, mut page) = (runtime(live), runtime(live));
    pick(&mut menu, "view-graph");
    click(&mut page, "more");
    click(&mut page, "more-graph");
    let t = task(&menu);
    assert!(menu.state.page.graph_shown(&t) && page.state.page.graph_shown(&t));
    assert!(item_of(&menu, "view-graph").checked);
    pick(&mut menu, "view-session");
    click(&mut page, "graph-back");
    assert!(!menu.state.page.graph_shown(&t) && !page.state.page.graph_shown(&t));
    assert!(item_of(&menu, "view-session").checked);
    // Logs, as More ▸ Show logs.
    pick(&mut menu, "view-logs");
    click(&mut page, "more");
    click(&mut page, "more-logs");
    assert!(menu.state.page.logs_open && page.state.page.logs_open);
    assert_eq!(item_of(&menu, "view-logs").title, "Hide Logs");
    // The sidebar, as ⇧⌘B through the window's key handler.
    pick(&mut menu, "view-sidebar");
    let chord = KeyEvent {
        key: Key::Command('b'),
        mods: Mods {
            shift: true,
            logo: true,
            ..Mods::default()
        },
    };
    page.update(move |s, tx| {
        crate::keys::on_key(s, &chord, tx);
    });
    settle(&mut page);
    assert!(!menu.state.sidebar.is_open(), "the item hides the sidebar");
    assert!(!page.state.sidebar.is_open(), "the key hides the sidebar");
    assert_eq!(item_of(&menu, "view-sidebar").title, "Show Sidebar");
}

#[test]
fn the_view_items_are_off_on_home() {
    let rt = runtime(scenes::home);
    for id in [
        "view-documents",
        "view-context",
        "view-chat",
        "view-session",
        "view-graph",
        "view-logs",
    ] {
        assert!(!item_of(&rt, id).enabled, "{id} is off on Home");
    }
    assert!(item_of(&rt, "view-sidebar").enabled);
}

#[test]
fn run_items_are_on_as_their_controls_and_go_through_the_same_press() {
    let mut rt = runtime(live);
    let pause = item_of(&rt, "run-pause-resume");
    assert_eq!(pause.title, "Pause");
    assert_eq!(pause.enabled, !disabled(&rt, "press-pause"));
    assert!(pause.enabled, "the live scene can pause");
    click(&mut rt, "more");
    assert_eq!(
        item_of(&rt, "run-stop").enabled,
        !disabled(&rt, "press-stop")
    );
    assert_eq!(
        item_of(&rt, "run-close").enabled,
        !disabled(&rt, "press-close")
    );
    click(&mut rt, "more");
    pick(&mut rt, "run-stop");
    assert!(
        matches!(&rt.state.dialog, Dialog::Confirm(c) if c.confirm_label == "Stop"),
        "Stop… opens the same confirmation as its control"
    );
    assert!(
        rt.state.session.pending().is_empty(),
        "nothing goes before Confirm"
    );
    rt.state.cancel();
    pick(&mut rt, "run-pause-resume");
    let pending: Vec<&str> = rt
        .state
        .session
        .pending()
        .iter()
        .map(|p| p.press.operation())
        .collect();
    assert_eq!(pending, ["pause"], "Pause goes through the session's press");
}

#[test]
fn run_items_are_off_when_the_control_is_off_and_away_from_the_live_page() {
    fn closed(s: &mut State) {
        live(s);
        let mut snapshot = thinking();
        snapshot.terminal = Some("stopped".into());
        snapshot.stop_reason = Some("closed".into());
        attach(s, snapshot, &[]);
    }
    let mut rt = runtime(closed);
    click(&mut rt, "more");
    assert!(disabled(&rt, "press-stop"));
    assert!(
        !item_of(&rt, "run-stop").enabled,
        "Stop… is off as its control"
    );
    assert!(!item_of(&rt, "run-close").enabled);
    // Approve is off while nothing is held, as the current card offers none.
    assert!(!item_of(&runtime(live), "run-approve").enabled);
    let held = runtime(scenes::held);
    assert_eq!(
        item_of(&held, "run-approve").enabled,
        !disabled(&held, "press-approve")
    );
    assert!(item_of(&held, "run-approve").enabled);
    // Off the live page every Run item is off, and a pick sends nothing.
    let mut home = runtime(live);
    home.update(|s, _| s.open(Route::Home));
    settle(&mut home);
    for id in ["run-pause-resume", "run-approve", "run-stop", "run-close"] {
        assert!(!item_of(&home, id).enabled, "{id} is off on Home");
    }
    let action = item_of(&home, "run-stop").action;
    home.update(action);
    settle(&mut home);
    assert_eq!(home.state.dialog, Dialog::Closed);
    assert!(home.state.session.pending().is_empty());
}

#[test]
fn file_items_open_home_and_the_file_dialog() {
    let mut rt = runtime(live);
    pick(&mut rt, "file-new-session");
    assert_eq!(rt.state.route, Route::Home);
    assert!(rt.state.home.draft.focused, "the composer has the focus");
    pick(&mut rt, "file-open-document");
    let (kind, _) = rt.file_dialog().expect("the file dialog is open");
    assert_eq!(kind, FileDialogKind::Open);
}

#[test]
fn settings_in_the_app_menu_opens_the_page_as_the_gear_does() {
    let (mut menu, mut page) = (runtime(live), runtime(live));
    let item = item_of(&menu, "app-settings");
    assert_eq!(
        (item.title.as_str(), item.menu, item.key),
        ("Settings…", APP_MENU, Some("cmd+,"))
    );
    pick(&mut menu, "app-settings");
    click(&mut page, "settings-gear");
    assert_eq!(menu.state.route, Route::Settings);
    assert_eq!(menu.state.route, page.state.route);
    // On the page the View items are off, as on Home.
    assert!(!item_of(&menu, "view-logs").enabled);
}

#[test]
fn the_guide_in_the_help_menu_opens_the_file_as_the_book_does() {
    let folder = std::env::temp_dir().join(format!("protean-rune-help-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a scratch folder");
    let file = folder.join(crate::settings::GUIDE_FILE);
    std::fs::write(&file, b"%PDF-1.5").expect("a guide");
    let (mut menu, mut page) = (runtime(live), runtime(live));
    menu.state.shell.folder = Some(folder.clone());
    page.state.shell.folder = Some(folder.clone());
    let item = item_of(&menu, "help-guide");
    assert_eq!(
        (item.title.as_str(), item.menu, item.enabled),
        ("Protean Guide", "Help", true)
    );
    pick(&mut menu, "help-guide");
    click(&mut page, "guide-button");
    assert_eq!(menu.state.shell.guide_opened, Some(file));
    assert_eq!(menu.state.shell.guide_opened, page.state.shell.guide_opened);
    assert!(menu.state.toasts.items().is_empty());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn every_item_has_its_menu_and_a_key_that_parses() {
    let all = entries(&State::unresolved());
    let natives = native(&all);
    assert_eq!(natives.len(), all.len());
    for entry in &all {
        if let Entry::Item(item) = entry {
            assert!([APP_MENU, "File", "Run", "View", "Help"].contains(&item.menu));
            if let Some(key) = item.key {
                assert!(key.parse::<Shortcut>().is_ok(), "{key} parses");
            }
        }
    }
    let ids: Vec<&str> = all
        .iter()
        .filter_map(|e| match e {
            Entry::Item(i) => Some(i.id),
            Entry::Separator(_) => None,
        })
        .collect();
    let mut unique = ids.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), ids.len(), "every id once");
}
