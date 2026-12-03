//! The two composers on one line and the panel's seam at its top: a chat that spent nothing yet
//! shows `$0.00` of its home's
//! cap (R34), so the composer of the Chat page and the composer of the question chats beside it
//! stand on one line; and a side panel beside a seam has a hairline on its top edge, out of the
//! flow, so the seam turns the corner under the toolbar.

use super::*;
use crate::scenes::panel_chat;
use crate::scenes::tests::{find, runtime, runtime_at};
use rune::{ElementInfo, Runtime};

/// The operator's window, as the brief measured it, and the window of the scenes.
const SIZES: [(f32, f32); 2] = [(1284.0, 728.0), crate::SIZE];

/// The element keyed `key`.
fn element(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key}"))
}

fn has(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

/// The seam at the leading edge of the panel at `panel`: the hairline one point wide beside it,
/// as tall as it.
fn seam_beside(rt: &Runtime<State>, panel: [f32; 4]) -> ElementInfo {
    let rect = [panel[0] - 1.0, panel[1], 1.0, panel[3]];
    rt.elements()
        .into_iter()
        .find(|e| e.rect == rect)
        .unwrap_or_else(|| panic!("no seam at {rect:?}"))
}

/// The hairline keyed `top` lies on the top edge of the panel keyed `panel`, one point tall, in
/// the colour of the seam beside it; the panel's head still starts at the panel's top, so the
/// hairline takes no room; and assistive technology does not see it.
fn turns_the_corner(rt: &Runtime<State>, panel: &str, head: &str, top: &str) {
    let box_ = element(rt, panel).rect;
    let line = element(rt, top);
    assert_eq!(
        line.rect,
        [box_[0], box_[1], box_[2], 1.0],
        "{top} on {panel}"
    );
    assert_eq!(
        line.fill,
        seam_beside(rt, box_).fill,
        "{top} in the seam's colour"
    );
    assert_eq!(
        element(rt, head).rect[1],
        box_[1],
        "{head} did not move down"
    );
    assert!(
        find(&rt.accessibility_json(), top).is_none(),
        "{top} is hidden"
    );
}

#[test]
fn the_composer_of_the_page_and_the_composer_of_the_panel_stand_on_one_line() {
    // The operator, 2026-12-02: "the chatbars being mismatched looks weird". In
    // `chat-about-empty` the side composer sat 18 points lower (y 631.5 against 613.5 at
    // 1040x680): the question chat had spent nothing, so its foot had no spend line.
    for scene in [chat_about_empty, chat_about_open] {
        for size in SIZES {
            let rt = runtime_at(scene, size);
            let page = element(&rt, "chat-composer-row").rect;
            let side = element(&rt, "about-composer-row").rect;
            assert_eq!(
                (page[1], page[3]),
                (side[1], side[3]),
                "at {size:?}: the page's {page:?}, the panel's {side:?}"
            );
        }
    }
    // Each foot has its spend line; a new question chat shows $0 of the cap of a question chat.
    let rt = runtime(chat_about_empty);
    let side = element(&rt, "about-spend");
    assert_eq!(side.text.as_deref(), Some("$0.00 of $10 chat"));
    let page = element(&rt, "chat-spend");
    assert_eq!(
        side.rect[1], page.rect[1],
        "the two lines stand on one line"
    );
    assert_eq!(side.help, page.help, "the help of a chat of Chat mode");
}

#[test]
fn the_panel_of_question_chats_has_a_hairline_on_its_top_edge() {
    // The seam beside the panel ended at the panel's top, y 48, under a toolbar with no line.
    for scene in [chat_about_empty, chat_about_open] {
        for size in SIZES {
            let rt = runtime_at(scene, size);
            turns_the_corner(&rt, "chat-about", "about-threads-head", "chat-about-top");
        }
    }
}

#[test]
fn the_session_panel_beside_the_flow_has_the_same_hairline_and_no_other_placement_has_it() {
    for size in SIZES {
        let rt = runtime_at(panel_chat, size);
        turns_the_corner(&rt, "side-panel", "panel-head", "panel-top");
    }
    // Over the flow the panel has its own edge; expanded it has no seam beside it.
    let mut rt = runtime_at(panel_chat, (900.0, 680.0));
    assert!(has(&rt, "side-panel") && !has(&rt, "panel-top"));
    rt.update(|s, _| s.toggle_expanded());
    crate::scenes::tests::settle(&mut rt);
    assert!(has(&rt, "side-panel") && !has(&rt, "panel-top"));
    let mut rt = runtime(panel_chat);
    rt.update(|s, _| s.toggle_expanded());
    crate::scenes::tests::settle(&mut rt);
    assert!(has(&rt, "side-panel") && !has(&rt, "panel-top"));
}
