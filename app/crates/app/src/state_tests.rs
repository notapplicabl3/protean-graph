use super::*;

#[test]
fn toasts_go_when_due_and_keep_the_newest_three() {
    let mut toasts = Toasts::default();
    for i in 0..4 {
        toasts.push(format!("t{i}"), None, f64::from(i));
    }
    let titles: Vec<&str> = toasts.items().iter().map(|t| t.title.as_str()).collect();
    assert_eq!(titles, ["t1", "t2", "t3"], "the oldest goes first");
    assert!(!toasts.expire(1.0 + TOAST_SECONDS - 0.5));
    assert!(toasts.expire(1.0 + TOAST_SECONDS));
    assert_eq!(toasts.items().len(), 2);
    let id = toasts.items()[0].id;
    toasts.dismiss(id);
    assert_eq!(toasts.items().len(), 1);
}

#[test]
fn the_extend_form_reads_dollars_and_ticks() {
    assert_eq!(
        extend_press("$5", ""),
        Ok(Press::Extend { usd: 5.0, ticks: 0 })
    );
    assert_eq!(
        extend_press(" 2.5 ", "10"),
        Ok(Press::Extend {
            usd: 2.5,
            ticks: 10
        })
    );
    assert_eq!(
        extend_press("", ""),
        Ok(Press::Extend { usd: 0.0, ticks: 0 }),
        "the session refuses zero and says why"
    );
    assert!(extend_press("five", "").is_err());
    assert!(extend_press("", "-3").is_err());
}

#[test]
fn a_state_starts_with_no_io_and_keeps_the_first_read() {
    let state = State::new(BrainRoot::at("/nonexistent/brain"));
    assert!(state.driver.is_none() && state.lobby_driver.is_none());
    assert!(
        matches!(state.queued.as_slice(), [Effect::ReadConsoleFile { .. }]),
        "the session's first read waits for the driver"
    );
    assert_eq!(state.route, Route::Live);
}

#[test]
fn the_saved_root_is_named_only_when_the_next_launch_uses_another_root() {
    let mut s = State::new(BrainRoot::at("/tmp/brain-a"));
    assert_eq!(s.next_launch_root(), None, "no saved root");
    s.shell.prefs.root = Some("/tmp/brain-a".into());
    assert_eq!(
        s.next_launch_root(),
        None,
        "the saved root is this launch's"
    );
    s.shell.prefs.root = Some("/tmp/brain-b".into());
    assert_eq!(s.next_launch_root(), Some("/tmp/brain-b".into()));
    assert_eq!(s.operator_name(), crate::settings::DEFAULT_NAME);
}

#[test]
fn every_press_has_words() {
    assert_eq!(press_words(&Press::Close), "End session");
    assert_eq!(press_words(&Press::Mode(Mode::Hold)), "Mode hold");
    assert_eq!(
        press_words(&Press::Answer {
            id: "q2".into(),
            text: "yes".into()
        }),
        "Answer to q2"
    );
}
