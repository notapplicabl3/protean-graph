use crate::scenes;
use crate::state::State;

#[test]
fn a_scene_and_a_bare_binary_never_set_the_badge() {
    let mut s = State::unresolved();
    scenes::question(&mut s);
    s.sync_dock();
    assert_eq!(s.dock_badge, None, "a scene sets nothing");
    let mut bare = State::unresolved();
    bare.sync_dock();
    assert_eq!(
        bare.dock_badge, None,
        "a process outside a bundle sets nothing"
    );
}
