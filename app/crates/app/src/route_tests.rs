use super::*;
use crate::scenes;
use console::lobby::LobbyEffect;

#[test]
fn one_line_takes_the_first_line_with_text() {
    assert_eq!(one_line("\n  first\nsecond", "task"), "first");
    assert_eq!(one_line("   ", "task-1"), "task-1");
}

#[test]
fn a_record_row_asks_the_lobby_for_the_record_and_a_page() {
    let mut s = State::unresolved();
    scenes::home(&mut s);
    s.open_row("task-20261020T090000", false);
    assert_eq!(s.route, Route::Record("task-20261020T090000".into()));
    let asked: Vec<&str> = s
        .lobby_queued
        .iter()
        .map(|e| match e {
            LobbyEffect::FetchRecord { .. } => "record",
            LobbyEffect::FetchHistory { .. } => "history",
            _ => "other",
        })
        .collect();
    assert_eq!(asked, ["record", "history"], "the index lists history");
    s.open_row("task-x", true);
    assert_eq!(s.route, Route::Live, "the live row opens the session page");
}

#[test]
fn new_session_opens_home_with_the_composer_focused() {
    let mut s = State::unresolved();
    scenes::live(&mut s);
    s.new_session();
    assert_eq!(s.route, Route::Home);
    assert!(s.home.draft.focused);
    assert_eq!(Route::Home.title(&s), "Home");
}

#[test]
fn the_title_follows_the_route() {
    let mut s = State::unresolved();
    scenes::live(&mut s);
    assert_eq!(Route::Live.title(&s), "dry scenario: think");
    scenes::record(&mut s);
    let Route::Record(task) = s.route.clone() else {
        panic!("the record scene opens a record")
    };
    assert_eq!(s.route.title(&s), "dry scenario: think");
    assert_eq!(Route::Record("task-nobody".into()).title(&s), "task-nobody");
    assert_eq!(task, "task-20261018T090000");
    assert_eq!(Route::Settings.title(&s), "Settings");
}

#[test]
fn settings_opens_in_the_main_pane_with_no_session_and_closes_the_search_panel() {
    let mut s = State::unresolved();
    scenes::live(&mut s);
    s.toggle_search();
    s.open_settings();
    assert_eq!(s.route, Route::Settings);
    assert!(!s.shell.search_open);
    assert_eq!(s.page_task(), None, "Settings shows no session");
    s.open_row("task-x", true);
    assert_eq!(s.route, Route::Live, "a row leaves Settings");
}
