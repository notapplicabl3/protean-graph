//! The spacing of the aemorph screens: the count of the
//! Aemorphs head where each count is, with its plus over it under the pointer and with the
//! keyboard focus (A1); one right edge for the head of each section of the page; and one gap
//! between two paragraphs for the two texts of the page.

use super::*;
use crate::scenes::aemorph_steer::aemorph_steer;
use crate::scenes::tests::{click, runtime, settle};
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};

/// The right edge of an element.
fn end(e: &ElementInfo) -> f32 {
    e.rect[0] + e.rect[2]
}

/// The element keyed `key` whose path holds `inside`.
fn element(rt: &Runtime<State>, inside: &str, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.path.contains(inside) && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no {key} in {inside}"))
}

/// The count of the head of the group `group` (`pinned`, `aemorphs`, `recent`).
fn count_of(rt: &Runtime<State>, group: &str) -> ElementInfo {
    let head = format!("chat-threads-group-{group}");
    rt.elements()
        .into_iter()
        .find(|e| {
            e.path.contains(&head)
                && e.text
                    .as_deref()
                    .is_some_and(|t| !t.is_empty() && t.chars().all(|c| c.is_ascii_digit()))
        })
        .unwrap_or_else(|| panic!("no count in {head}"))
}

fn key(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt);
}

#[test]
fn the_count_of_the_aemorphs_head_sits_where_each_count_sits() {
    // The operator, 2026-12-01: "some of the spacing stuff here looks weird". The head kept its
    // plus in its flow: its count ended at 170, 27 points left of the count of Pinned and of
    // Recent (197). A1: the plus shows on hover.
    let mut rt = runtime(aemorph_page_full);
    let (aemorphs, recent) = (count_of(&rt, "aemorphs"), count_of(&rt, "recent"));
    assert_eq!(end(&aemorphs), end(&recent), "{aemorphs:?} {recent:?}");
    assert_eq!(end(&aemorphs), end(&count_of(&rt, "pinned")));
    let head = "chat-threads-group-aemorphs";
    let shown = |rt: &Runtime<State>| {
        (
            element(rt, head, "aemorph-group-new").opacity,
            count_of(rt, "aemorphs").opacity,
        )
    };
    assert_eq!(shown(&rt), (0.0, 1.0), "at rest the count, not the plus");
    // Under the pointer the plus shows over the count's place, and the count gives way.
    let face = element(&rt, "chat-home-list", head).rect;
    rt.pointer_move(face[0] + face[2] / 2.0, face[1] + face[3] / 2.0);
    settle(&mut rt);
    assert_eq!(shown(&rt), (1.0, 0.0));
    let plus = element(&rt, head, "aemorph-group-new");
    assert_eq!(
        end(&plus),
        end(&aemorphs),
        "the plus ends where the count ends"
    );
    // A press on it under the pointer opens the sheet.
    click(&mut rt, "aemorph-group-new");
    assert_eq!(rt.state.dialog, Dialog::StartAemorph);
}

#[test]
fn the_keyboard_reaches_the_plus_of_the_aemorphs_head_and_it_shows_there() {
    let mut rt = runtime(aemorph_page_full);
    rt.pointer_move(600.0, 640.0);
    settle(&mut rt);
    // Tab reaches the list at its selected row; in the list, the arrows rove to the plus.
    let in_list = |rt: &Runtime<State>| {
        rt.elements()
            .iter()
            .any(|e| e.focused && e.path.contains("chat-home-list"))
    };
    let mut steps = 0;
    while !in_list(&rt) {
        key(&mut rt, Key::Tab);
        steps += 1;
        assert!(steps < 80, "Tab never reaches the list");
    }
    while !element(&rt, "chat-home-list", "aemorph-group-new").focused {
        key(&mut rt, Key::Up);
        steps += 1;
        assert!(steps < 100, "the arrows never reach the plus");
    }
    let head = "chat-threads-group-aemorphs";
    assert_eq!(
        (
            element(&rt, head, "aemorph-group-new").opacity,
            count_of(&rt, "aemorphs").opacity
        ),
        (1.0, 0.0),
        "the keyboard focus shows the plus over the count"
    );
    key(&mut rt, Key::Enter);
    assert_eq!(rt.state.dialog, Dialog::StartAemorph);
}

/// The label of the press keyed `key`, and the column of the page.
fn label_and_column(rt: &Runtime<State>, key: &str) -> (ElementInfo, ElementInfo) {
    (
        element(rt, key, "label"),
        element(rt, "aemorph-inset", "aemorph-column"),
    )
}

#[test]
fn the_last_press_of_each_head_ends_its_label_at_the_columns_edge() {
    // The column ends at 988, with the count of Chats and the texts; the label of Edit ended at
    // 978, inside the press's padding. One right edge for the head of each section.
    let mut rt = runtime(aemorph_page_full);
    for press in [
        "aemorph-instructions-edit",
        "aemorph-memory-edit",
        "aemorph-changes-all",
    ] {
        let (label, column) = label_and_column(&rt, press);
        assert_eq!(end(&label), end(&column), "{press}: {label:?} {column:?}");
    }
    // The press keeps its ground: its hit area reaches past the column, and a press there works.
    let column = end(&element(&rt, "aemorph-inset", "aemorph-column"));
    let edit = element(&rt, "aemorph-memory", "aemorph-memory-edit").rect;
    assert!(edit[0] + edit[2] > column, "{edit:?} {column}");
    rt.pointer_down(column + 4.0, edit[1] + edit[3] / 2.0);
    rt.pointer_up(column + 4.0, edit[1] + edit[3] / 2.0);
    settle(&mut rt);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("aemorph-memory-field"))
    );
    // With Steer: Edit is last; while the instructions are edited, Steer is.
    let mut rt = runtime(aemorph_steer);
    rt.update(|s, _| s.cancel_steer(CALCULUS));
    settle(&mut rt);
    let (edit, column) = label_and_column(&rt, "aemorph-instructions-edit");
    assert_eq!(end(&edit), end(&column));
    let (steer, _) = label_and_column(&rt, "aemorph-steer");
    assert!(end(&steer) < edit.rect[0], "Steer sits before Edit");
    click(&mut rt, "aemorph-instructions-edit");
    let (steer, column) = label_and_column(&rt, "aemorph-steer");
    assert_eq!(end(&steer), end(&column));
}

/// The lobby's answer to a read of Calculus II lands with `page`.
fn read_lands(rt: &mut Runtime<State>, page: Aemorph) {
    let effects = rt.state.lobby.open_aemorph_page(CALCULUS);
    let ticket = effects.iter().find_map(|e| match e {
        LobbyEffect::Aemorphs(AemorphEffect::Read { ticket, .. }) => Some(*ticket),
        _ => None,
    });
    let event = LobbyEvent::Aemorphs(AemorphEvent::Read {
        aemorph: CALCULUS.into(),
        ticket: ticket.expect("a read"),
        result: Ok(page),
    });
    rt.update(move |s, tx| {
        s.apply_lobby(event);
        s.settle(tx);
    });
    settle(rt);
}

/// The texts inside the element keyed `key`, top to bottom: the paragraphs that it draws.
fn paragraphs_in(rt: &Runtime<State>, key: &str) -> Vec<ElementInfo> {
    let mut found: Vec<ElementInfo> = rt
        .elements()
        .into_iter()
        .filter(|e| e.path.split('/').any(|part| part == key) && e.text.is_some())
        .collect();
    found.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    found
}

/// The space between the bottom of one paragraph and the top of the next.
fn gap(above: &ElementInfo, below: &ElementInfo) -> f32 {
    below.rect[1] - (above.rect[1] + above.rect[3])
}

const INSTRUCTIONS: &str = "Help me with Calculus II.\nGive a short worked example first.\n\n\
                            Ask one question at a time.";

#[test]
fn the_instructions_have_the_gap_of_the_memory_between_two_paragraphs() {
    // The instructions kept their line breaks: an empty line was a whole line of space between
    // two paragraphs, wider than the memory's gap of markdown.
    let mut rt = runtime(aemorph_page_full);
    let mut page = calculus_page();
    page.instructions = INSTRUCTIONS.into();
    page.memory = "Focus: power series.\n\nThe final exam is on Friday.".into();
    read_lands(&mut rt, page);
    let shown = paragraphs_in(&rt, "aemorph-instructions-text");
    let texts: Vec<&str> = shown.iter().filter_map(|e| e.text.as_deref()).collect();
    assert_eq!(
        texts,
        [
            "Help me with Calculus II.\nGive a short worked example first.",
            "Ask one question at a time."
        ],
        "an empty line starts a paragraph; a single line break stays in one"
    );
    let memory = paragraphs_in(&rt, "aemorph-memory-text");
    assert_eq!(memory.len(), 2, "{memory:?}");
    assert_eq!(gap(&shown[0], &shown[1]), gap(&memory[0], &memory[1]));
    // A single line break keeps its line: the first paragraph is two lines of the second.
    assert_eq!(shown[0].rect[3], 2.0 * shown[1].rect[3]);
}

/// Selects the text at `path` (or each text of its group with `all`), then ⌘C: what the copy
/// puts on the clipboard.
fn copied(rt: &mut Runtime<State>, path: &str, range: Option<std::ops::Range<usize>>) -> String {
    let path = path.to_string();
    rt.update(move |_, tx| match &range {
        Some(range) => tx.select_text(path.clone(), range.clone()),
        None => tx.select_all_text(path.clone()),
    });
    settle(rt);
    rt.copy_request = None;
    rt.key(KeyEvent {
        key: Key::Command('c'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    settle(rt);
    rt.copy_request
        .as_ref()
        .map(|w| w.content().text().to_string())
        .unwrap_or_default()
}

#[test]
fn a_selection_and_copy_of_the_instructions_give_the_text_as_it_is_stored() {
    let mut rt = runtime(aemorph_page_full);
    let stored = format!("\n{INSTRUCTIONS}\n\n\n");
    let mut page = calculus_page();
    page.instructions = stored.clone();
    read_lands(&mut rt, page);
    let shown = paragraphs_in(&rt, "aemorph-instructions-text");
    assert_eq!(shown.len(), 2);
    // ⌘A in the text selects each paragraph: the copy is the text as stored.
    let first = shown[0].path.clone();
    assert_eq!(copied(&mut rt, &first, Some(0..4)), "Help");
    let all = copied(&mut rt, "aemorph-instructions-text", None);
    assert_eq!(all, stored);
    // No markdown is read: the text is the words as written.
    let mut page = calculus_page();
    page.instructions = "**Not bold**\n\n- not a list".into();
    read_lands(&mut rt, page);
    let texts: Vec<String> = paragraphs_in(&rt, "aemorph-instructions-text")
        .into_iter()
        .filter_map(|e| e.text)
        .collect();
    assert_eq!(texts, ["**Not bold**", "- not a list"]);
}
