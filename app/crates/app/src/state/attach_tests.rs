//! The attach state without a window: the page's composer, the drop's hover, the menu's
//! toggle. The presses through a window are in `scenes_files_tests.rs`.

use super::*;
use crate::scenes;
use console::chat_key::ChatKey;

fn state(scene: fn(&mut State)) -> State {
    let mut s = State::unresolved();
    scene(&mut s);
    s
}

#[test]
fn the_page_composer_follows_the_route_and_the_chat_tab() {
    let s = state(scenes::home);
    assert_eq!(s.page_composer(), Some(Composer::Home));
    let mut s = state(scenes::live);
    let task = s.page_task().expect("a page");
    assert_eq!(s.page_composer(), Some(Composer::Thought(task.clone())));
    s.toggle_panel(SidePanelTab::Chat);
    assert_eq!(
        s.page_composer(),
        Some(Composer::Thought(task.clone())),
        "the chat's field has no focus"
    );
    let chat = ChatKey::main(&task);
    s.chat.draft_mut(&chat).focused = true;
    assert_eq!(s.page_composer(), Some(Composer::Chat(chat)));
    let s = state(scenes::record);
    assert_eq!(s.page_composer(), None, "a record has no thought composer");
    let s = state(scenes::settings);
    assert_eq!(s.page_composer(), None);
}

#[test]
fn a_hover_that_leaves_another_target_keeps_the_new_one() {
    let mut s = state(scenes::live);
    let (thought, chat) = (
        Composer::Thought("t".into()),
        Composer::Chat(ChatKey::main("t")),
    );
    s.drop_hover(&thought, true);
    s.drop_hover(&chat, true);
    s.drop_hover(&thought, false);
    assert_eq!(s.attach.drop_over, Some(chat.clone()));
    s.drop_hover(&chat, false);
    assert_eq!(s.attach.drop_over, None);
}

#[test]
fn the_attach_press_opens_and_closes_its_menu() {
    let mut s = state(scenes::home);
    s.toggle_attach_menu(Composer::Home);
    assert_eq!(s.attach.menu, Some(Composer::Home));
    s.toggle_attach_menu(Composer::Home);
    assert_eq!(s.attach.menu, None);
    assert!(
        !s.attach_shown(&Composer::Home),
        "the home scene's lobby lists no files"
    );
    assert_eq!(
        s.attach_refusal(&Composer::Home).as_deref(),
        Some("This brain does not take files.")
    );
}
