//! Math in a reply driven through `rune::Runtime`: the ten formulas as set math with their
//! sources as labels, the inline formula as its source and the prices as text, Copy with the
//! LaTeX source, a broken formula as its source, a formula that a stream has not closed yet as its
//! source until its closer comes, a wide formula in its sideways row, and the flow's reply.

use super::*;
use crate::scenes::tests::{click, find, keys, runtime, settle};
use rune::Runtime;

fn has(rt: &Runtime<State>, key: &str) -> bool {
    keys(rt).iter().any(|k| k == key)
}

/// The element keyed `key`.
fn element(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element keyed {key}"))
}

/// The text of each element inside the element keyed `key`, in order.
fn drawn(rt: &Runtime<State>, key: &str) -> Vec<String> {
    let inside = format!("/{key}/");
    rt.elements()
        .into_iter()
        .filter(|e| e.path.contains(&inside))
        .filter_map(|e| e.text)
        .collect()
}

/// The keys of the formulas drawn as set math inside the element keyed `key`.
fn set_math(rt: &Runtime<State>, key: &str) -> Vec<String> {
    let inside = format!("/{key}/");
    rt.elements()
        .into_iter()
        .filter(|e| e.path.contains(&inside) && e.role == "image")
        .filter_map(|e| e.key)
        .collect()
}

#[test]
fn the_ten_formulas_are_set_math_with_their_sources_as_labels() {
    let mut rt = runtime(chat_math);
    let formulas = set_math(&rt, "chat-turn-1-text");
    let want: Vec<String> = (0..10).map(|n| format!("math-{n}")).collect();
    assert_eq!(formulas, want, "ten formulas, in order");
    for (n, source) in FORMULAS.iter().enumerate() {
        let e = element(&rt, &format!("math-{n}"));
        assert_eq!(e.label.as_deref(), Some(*source), "formula {n}");
        assert!(
            e.rect[2] > 4.0 && e.rect[3] > 4.0,
            "formula {n}: {:?}",
            e.rect
        );
    }
    let tree = rt.accessibility_json();
    let node = find(&tree, "math-6").expect("formula 6 in the tree");
    assert_eq!(node["name"], FORMULAS[6]);
    assert!(
        !keys(&rt).iter().any(|k| k.starts_with("math-source-")),
        "each formula draws"
    );
    // The inline formula sits in its line, in place of its source (leg C4); the prices are text.
    let all = drawn(&rt, "chat-turn-1-text").join("\n");
    assert!(!all.contains(INLINE), "the inline source is drawn: {all}");
    assert!(all.contains("its line: . It costs"), "in its line: {all}");
    assert!(all.contains(PRICES), "the prices as text: {all}");
    // Copy copies the reply with its LaTeX source.
    click(&mut rt, "chat-copy-1");
    let copied = rt
        .copy_request
        .as_ref()
        .map(|w| w.content().text().to_string());
    assert_eq!(copied, Some(ten_reply()));
}

#[test]
fn a_formula_that_does_not_parse_shows_its_source_in_the_code_style() {
    let rt = runtime(chat_math_broken);
    assert_eq!(set_math(&rt, "chat-turn-1-text"), ["math-0"]);
    assert!(!has(&rt, "math-1"));
    assert_eq!(
        element(&rt, "math-source-1-text").text.as_deref(),
        Some(format!("\\[{}\\]", BROKEN).as_str())
    );
    assert_eq!(
        element(&rt, "math-source-1").help.as_deref(),
        Some(console::record::math::NOT_DRAWN)
    );
}

#[test]
fn a_formula_still_arriving_shows_its_source_until_its_closer_comes() {
    let rt = runtime(chat_math_streaming);
    assert!(has(&rt, "chat-running"), "the reply streams");
    assert_eq!(set_math(&rt, "chat-turn-9-text"), ["math-0"]);
    assert_eq!(
        element(&rt, "math-source-1-text").text.as_deref(),
        Some("$$\n\\int_{0}^{\\infty} e^{-x^2}\\,dx =")
    );
    assert_eq!(
        element(&rt, "math-source-1").help.as_deref(),
        Some(console::record::math::ARRIVING)
    );
    // The closer arrives: the formula is set math.
    fn closed(s: &mut State) {
        let mut deltas = STREAMED.to_vec();
        deltas.push("\\frac{\\sqrt{\\pi}}{2}\n$$\n");
        stream(s, &deltas);
    }
    let rt = runtime(closed);
    assert_eq!(set_math(&rt, "chat-turn-9-text"), ["math-0", "math-1"]);
    assert!(!has(&rt, "math-source-1"));
}

#[test]
fn a_wide_formula_scrolls_sideways_in_its_own_row() {
    let mut rt = runtime(chat_math_wide);
    let row = element(&rt, "math-row-0");
    let formula = element(&rt, "math-0");
    let turn = element(&rt, "chat-turn-1-text");
    assert!(
        formula.rect[2] > turn.rect[2],
        "wider than the column: {:?} in {:?}",
        formula.rect,
        turn.rect
    );
    assert!(
        row.rect[2] <= turn.rect[2] + 0.5,
        "the row keeps the column's width"
    );
    // Its tiles are its children, each under 1,024 pixels a side at the scale of two.
    let inside = format!("{}/", formula.path);
    let tiles: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| e.path.starts_with(&inside))
        .collect();
    assert!(tiles.len() > 1, "cut into tiles");
    for tile in &tiles {
        assert!(tile.rect[2] * 2.0 < 1024.0 && tile.rect[3] * 2.0 < 1024.0);
    }
    // A scroll moves the formula and not the text around it.
    let text_before = element(&rt, "chat-turn-1-text").rect;
    let (x, y) = rt.find("math-row-0").expect("the row");
    rt.wheel_xy(x, y, -200.0, 0.0);
    settle(&mut rt);
    let moved = element(&rt, "math-0").rect;
    assert!(
        moved[0] < formula.rect[0],
        "{moved:?} after {:?}",
        formula.rect
    );
    assert_eq!(element(&rt, "chat-turn-1-text").rect, text_before);
}

#[test]
fn the_thinkers_reply_in_the_flow_draws_its_formula() {
    let rt = runtime(flow_math);
    assert_eq!(set_math(&rt, "reply-g1-text"), ["math-0"]);
    assert_eq!(element(&rt, "math-0").label.as_deref(), Some(FORMULAS[1]));
    let all = drawn(&rt, "reply-g1-text").join("\n");
    assert!(all.contains("One choice is open"), "{all}");
}
