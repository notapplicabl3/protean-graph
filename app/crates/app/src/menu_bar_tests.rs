//! The status item's face: the tick and the counted spend while attached, the phase otherwise,
//! the status words and the open questions; a scene and a bare process make no status item.

use super::*;
use crate::scenes;
use console::record::readouts::counted_spend;

fn state(scene: fn(&mut State)) -> State {
    let mut s = State::unresolved();
    scene(&mut s);
    s
}

#[test]
fn attached_the_title_is_the_tick_and_the_counted_spend() {
    let s = state(scenes::question);
    let snapshot = s.session.snapshot().expect("attached");
    let f = face(Some(snapshot), s.session.phase());
    assert_eq!(
        f.title,
        format!("Tick {} · {}", snapshot.tick, usd(counted_spend(snapshot)))
    );
    let status = Status::of_snapshot(Some(snapshot), s.session.phase());
    assert_eq!(
        f.lines,
        [
            format!("{} · {}", status.label, status.explanation),
            "3 open question(s)".to_string()
        ]
    );
}

#[test]
fn detached_the_title_is_the_phase_and_no_count_shows_without_a_question() {
    let s = state(scenes::home);
    let f = face(s.session.snapshot(), s.session.phase());
    assert_eq!(f.title, "Protean: no brain live");
    assert_eq!(f.lines.len(), 1, "the status words only");
    assert!(!f.lines.iter().any(|l| l.contains("open question")));
}

#[test]
fn a_scene_and_a_bare_process_make_no_status_item() {
    let mut s = state(scenes::live);
    s.sync_menu_bar();
    assert!(s.menu_bar.is_none());
}
