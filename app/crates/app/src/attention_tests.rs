//! The notices to post for fixture snapshots are the library's, once each, none on first sight
//! and none of a kind switched off; a click's route selects the page and the question.

use super::*;
use crate::scenes::{self, snapshot, thinking};
use console::record::notices::NoticeKind;
use rune::{Env, Runtime};

const NEXT: &str = include_str!("../../console/fixtures/snapshot-thinking-next.json");

fn next() -> Snapshot {
    snapshot(NEXT)
}

fn ids(notices: &[Notice]) -> Vec<String> {
    notices.iter().map(|n| n.id.clone()).collect()
}

/// The library's notices for the change from the thinking fixture to the next one.
fn expected(first: &Snapshot, later: &Snapshot) -> Vec<Notice> {
    let mut out = Notice::between(Some(first), later);
    out.extend(Notice::documents(
        &later.task,
        committed(first).as_deref(),
        committed(later).as_deref(),
        &later.moves,
    ));
    let q2 = later
        .questions
        .iter()
        .find(|q| q.id == "q2")
        .expect("the next fixture asks q2");
    out.push(Notice::question(q2, &later.task));
    out
}

#[test]
fn the_notices_for_two_snapshots_are_the_librarys_once_each_and_none_on_first_sight() {
    let (first, later) = (thinking(), next());
    let on = NoticeSettings::default();
    let mut a = Attention::default();
    assert!(
        a.observe(Some(&first), Link::Attached, "", &on).is_empty(),
        "first sight posts nothing, though q1 is open"
    );
    let posted = a.observe(Some(&later), Link::Attached, "", &on);
    let want = expected(&first, &later);
    assert_eq!(posted, want, "the library's notices, in its order");
    let kinds: Vec<NoticeKind> = posted.iter().map(|n| n.kind).collect();
    for kind in [
        NoticeKind::Thought,
        NoticeKind::Explore,
        NoticeKind::Verdict,
        NoticeKind::Question,
    ] {
        assert!(kinds.contains(&kind), "{kind:?} is among them");
    }
    assert!(
        a.observe(Some(&later), Link::Attached, "", &on).is_empty(),
        "the same snapshot again posts nothing"
    );
    // A snapshot that changes nothing the notices read posts nothing either.
    let mut again = later.clone();
    again.cost_usd += 0.1;
    assert!(a.observe(Some(&again), Link::Attached, "", &on).is_empty());
}

#[test]
fn a_notice_switch_off_stops_that_kind_only() {
    let (first, later) = (thinking(), next());
    let mut off = NoticeSettings::default();
    off.set_enabled(false, NoticeKind::Explore);
    let mut a = Attention::default();
    a.observe(Some(&first), Link::Attached, "", &off);
    let posted = a.observe(Some(&later), Link::Attached, "", &off);
    let want: Vec<Notice> = expected(&first, &later)
        .into_iter()
        .filter(|n| n.kind != NoticeKind::Explore)
        .collect();
    assert_eq!(ids(&posted), ids(&want));
    assert!(!posted.iter().any(|n| n.kind == NoticeKind::Explore));
    assert!(posted.iter().any(|n| n.kind == NoticeKind::Verdict));
}

#[test]
fn the_master_switch_off_stops_every_kind_and_on_again_restores_each_kinds_own_choice() {
    let (first, later) = (thinking(), next());
    let mut settings = NoticeSettings::default();
    settings.set_enabled(false, NoticeKind::Explore);
    settings.set_master(false);
    let mut a = Attention::default();
    a.observe(Some(&first), Link::Attached, "", &settings);
    assert!(
        a.observe(Some(&later), Link::Attached, "", &settings)
            .is_empty(),
        "nothing posts with the master off"
    );
    // The same transition with the master on posts each kind as its own switch says.
    settings.set_master(true);
    let mut b = Attention::default();
    b.observe(Some(&first), Link::Attached, "", &settings);
    let posted = b.observe(Some(&later), Link::Attached, "", &settings);
    let want: Vec<Notice> = expected(&first, &later)
        .into_iter()
        .filter(|n| n.kind != NoticeKind::Explore)
        .collect();
    assert_eq!(ids(&posted), ids(&want));
    assert!(!want.is_empty());
}

#[test]
fn held_work_a_ceiling_and_the_brain_gone_post_once() {
    let on = NoticeSettings::default();
    let mut a = Attention::default();
    let calm = thinking();
    a.observe(Some(&calm), Link::Attached, "", &on);
    let mut held = scenes::held_plan();
    held.task = calm.task.clone();
    let posted = a.observe(Some(&held), Link::Attached, "", &on);
    let work = held.held.clone().expect("held work");
    assert!(posted.contains(&Notice::held(&work, &held.task, 1)));
    let mut stopped = held.clone();
    stopped.terminal = Some("stopped".to_string());
    stopped.stop_reason = Some("cost".to_string());
    let posted = a.observe(Some(&stopped), Link::Attached, "", &on);
    assert!(posted.contains(&Notice::ceiling(&stopped, 1)));
    // Gone while the last snapshot names no end: once per attach.
    let gone = a.observe(Some(&held), Link::Gone, "the stream ended", &on);
    assert_eq!(
        gone,
        [Notice::brain_gone(&held.task, "the stream ended", 1)]
    );
    assert!(a.observe(Some(&held), Link::Gone, "again", &on).is_empty());
}

#[test]
fn the_badge_counts_open_questions_on_the_attached_session() {
    let mut rt = runtime(scenes::question);
    assert_eq!(
        badge(rt.state.session.snapshot(), rt.state.session.phase()),
        "3"
    );
    rt.update(|s, _| scenes::live(s));
    assert_eq!(
        badge(rt.state.session.snapshot(), rt.state.session.phase()),
        "1"
    );
    rt.update(|s, _| scenes::home(s));
    assert_eq!(
        badge(rt.state.session.snapshot(), rt.state.session.phase()),
        "",
        "detached: empty"
    );
}

fn runtime(scene: fn(&mut State)) -> Runtime<State> {
    let mut state = State::unresolved();
    scene(&mut state);
    let env = Env {
        system_dark: true,
        scale: 2.0,
    };
    let mut rt = Runtime::new(state, crate::views::view, crate::SIZE, env);
    rt.frame(0.0);
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
    rt
}

fn click(task: &str, route: &str, extra: &[(&str, &str)]) -> rune_notify::Click {
    let mut info = vec![
        ("task".to_string(), task.to_string()),
        ("route".to_string(), route.to_string()),
    ];
    info.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    rune_notify::Click {
        id: "n".to_string(),
        info,
    }
}

#[test]
fn a_notification_carries_its_route_and_a_click_reads_it_back() {
    let q = scenes::questions();
    let notice = Notice::question(&q.questions[1], &q.task);
    let n = notification(&notice, &q.task);
    let back = rune_notify::Click {
        id: notice.id.clone(),
        info: vec![
            ("question".to_string(), q.questions[1].id.clone()),
            ("route".to_string(), "session".to_string()),
            ("task".to_string(), q.task.clone()),
        ],
    };
    assert_eq!(
        route_of(&back),
        Some((Some(q.task.clone()), notice.route.clone()))
    );
    assert_eq!(
        n,
        notification(&notice, &q.task),
        "built the same each time"
    );
}

#[test]
fn a_clicks_route_selects_the_page_and_the_question() {
    let mut rt = runtime(scenes::question);
    let task = rt.state.session.snapshot().expect("attached").task.clone();
    rt.update(|s, _| s.open(Route::Home));
    let c = click(&task, "session", &[("question", "q2")]);
    rt.update(move |s, tx| s.follow_click(&c, tx));
    assert_eq!(rt.state.route, Route::Live, "the session's own page");
    assert_eq!(
        rt.state.page.requests.selected(&task),
        Some("question:q2"),
        "the card answers q2"
    );
    // A notice about another session opens its record.
    let c = click("task-20261020T090000", "window", &[]);
    rt.update(move |s, tx| s.follow_click(&c, tx));
    assert_eq!(
        rt.state.route,
        Route::Record("task-20261020T090000".to_string())
    );
    // A move's notice shows the flow, not the Graph, with the move's group open.
    let mut rt = runtime(scenes::graph);
    let task = rt.state.session.snapshot().expect("attached").task.clone();
    assert!(rt.state.page.graph_shown(&task));
    let c = click(&task, "flow", &[("move", "m2")]);
    rt.update(move |s, tx| s.follow_click(&c, tx));
    assert_eq!(rt.state.route, Route::Live);
    assert!(!rt.state.page.graph_shown(&task), "the flow shows");
    assert!(
        rt.state.page.move_open(&task, "m2"),
        "the explore's body opens"
    );
}
