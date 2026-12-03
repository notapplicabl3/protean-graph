//! Math inside a line, driven through `rune::Runtime`: a closed inline formula sits in its line in
//! place of its source and the prices stay text; a line with a common formula keeps its height; a formula
//! too wide for the panel and one that a stream has not closed show their source; Copy of a turn
//! and of a drag selection give the source; the thinker's reply draws its fraction in the flow;
//! and, rendered, the bottom of a formula x and of a text x sit on one line.

use super::*;
use crate::scenes::math::{INLINE, PRICES, chat_reply};
use crate::scenes::tests::{click, keys, runtime, settle};
use crate::views;
use rune::{Env, Key, KeyEvent, Mods, Runtime};

/// The texts drawn inside the element keyed `key`, with their paths, in order.
fn texts(rt: &Runtime<State>, key: &str) -> Vec<(String, String)> {
    let inside = format!("/{key}/");
    rt.elements()
        .into_iter()
        .filter(|e| e.path.contains(&inside))
        .filter_map(|e| Some((e.path, e.text?)))
        .collect()
}

/// The drawn text inside `key` that starts with `start`.
fn text_starting(rt: &Runtime<State>, key: &str, start: &str) -> (String, String) {
    texts(rt, key)
        .into_iter()
        .find(|(_, t)| t.starts_with(start))
        .unwrap_or_else(|| panic!("no text starting {start:?} in {key}"))
}

/// The element at `path`.
fn at(rt: &Runtime<State>, path: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.path == path)
        .unwrap_or_else(|| panic!("no element at {path}"))
}

/// Selects bytes `range` of the text at `path`, then Command-C: what the copy puts on the
/// clipboard.
fn copy_selection(rt: &mut Runtime<State>, path: &str, range: std::ops::Range<usize>) -> String {
    let path = path.to_string();
    rt.update(move |_, tx| tx.select_text(path.clone(), range.clone()));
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
fn a_closed_inline_formula_sits_in_its_line_and_the_prices_stay_text() {
    let rt = runtime(chat_math_inline);
    let (path, sentence) = text_starting(&rt, "chat-turn-1-text", "A square such as");
    // Each formula's source is out of the drawn text: its picture sits in its place.
    for source in [r"x^2", r"\frac{a+b}{2}", r"\alpha_i", r"\("] {
        assert!(!sentence.contains(source), "{source} in {sentence:?}");
    }
    assert!(
        sentence.starts_with("A square such as  keeps"),
        "{sentence:?}"
    );
    assert!(sentence.contains("The mean is , and"), "{sentence:?}");
    // The prices are text, and the display formula is set math with its source as its label.
    let all: Vec<String> = texts(&rt, "chat-turn-1-text")
        .into_iter()
        .map(|(_, t)| t)
        .collect();
    assert!(all.iter().any(|t| t == PRICES), "{all:?}");
    let display = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("math-3"))
        .expect("the display formula");
    assert_eq!(display.label.as_deref(), Some(r"\frac{a+b}{2}"));
    assert!(!keys(&rt).iter().any(|k| k.starts_with("math-source-")));
    // Four lines of 20 points: the line of a reply has room for the fraction, so no line grows.
    let tall = at(&rt, &path).rect[3];
    assert!(
        (tall - 4.0 * crate::theme::REPLY_LINE).abs() < 0.01,
        "{tall}"
    );
}

/// A reply of paragraphs of one line, each with one formula that a text on mathematics uses often.
fn common(s: &mut State) {
    let lines = COMMON.map(|formula| format!(r"The term \({formula}\) is here."));
    chat_reply(s, "Show the common forms.", &lines.join("\n\n"));
}

const COMMON: [&str; 8] = [
    r"f(x)",
    r"x^2",
    r"u_{xx}",
    r"\|u\|_{L^2}",
    r"\sqrt{x}",
    r"\bar{u}",
    r"\sum_{n=1}^{\infty} a_n",
    r"\frac{\partial u}{\partial t}",
];

#[test]
fn a_line_with_a_common_formula_is_as_tall_as_a_line_of_words() {
    let rt = runtime(common);
    let heights: Vec<f32> = texts(&rt, "chat-turn-1-text")
        .into_iter()
        .filter(|(_, text)| text.starts_with("The term"))
        .map(|(path, _)| at(&rt, &path).rect[3])
        .collect();
    assert_eq!(heights.len(), COMMON.len(), "one line for each formula");
    for (formula, height) in COMMON.iter().zip(&heights) {
        assert!(
            (height - crate::theme::REPLY_LINE).abs() < 0.01,
            "the line of {formula} is {height} points, and a line of words is {}",
            crate::theme::REPLY_LINE
        );
    }
}

#[test]
fn copy_of_a_turn_gives_the_replys_own_text_with_its_sources() {
    let mut rt = runtime(chat_math_inline);
    click(&mut rt, "chat-copy-1");
    let copied = rt
        .copy_request
        .as_ref()
        .map(|w| w.content().text().to_string());
    assert_eq!(copied, Some(inline_reply()));
}

#[test]
fn a_drag_selection_over_a_formula_copies_its_source_with_its_delimiters() {
    let mut rt = runtime(chat_math_inline);
    let (path, sentence) = text_starting(&rt, "chat-turn-1-text", "A square such as");
    // The whole sentence: each formula in its place, as the reply wrote it.
    assert_eq!(copy_selection(&mut rt, &path, 0..sentence.len()), SENTENCE);
    // Part of it: "mean is , and" holds the fraction.
    let from = sentence.find("mean is").expect("the words");
    let to = from + "mean is , and".len();
    assert_eq!(
        copy_selection(&mut rt, &path, from..to),
        r"mean is \(\frac{a+b}{2}\), and"
    );
    // A selection that ends where the fraction starts holds no formula: the drawn text.
    let end = from + "mean is ".len();
    assert_eq!(copy_selection(&mut rt, &path, from..end), "mean is ");
    // The chat-math reply's inline formula copies the same way, and its prices stay as written.
    let mut rt = runtime(crate::scenes::math::chat_math);
    let (path, line) = text_starting(&rt, "chat-turn-1-text", "An inline formula");
    assert_eq!(
        copy_selection(&mut rt, &path, 0..line.len()),
        format!("An inline formula sits in its line: {INLINE}. {PRICES}")
    );
}

#[test]
fn a_formula_wider_than_the_panel_shows_its_source_and_one_that_fits_sits_in_its_line() {
    let rt = runtime(chat_math_inline_wide);
    let all: Vec<String> = texts(&rt, "chat-turn-1-text")
        .into_iter()
        .map(|(_, t)| t)
        .collect();
    let joined = all.join("\n");
    // The wide one is its written source in the code style (a code span's text); the fraction is
    // out of the text.
    assert!(joined.contains(WIDE_INLINE), "{joined}");
    assert!(!joined.contains(FRACTION), "{joined}");
    assert!(joined.contains("The mean  fits"), "{joined}");
    // It is wider than the panel's column and narrower than 512 points: the column's rule.
    let size = crate::theme::math_size(crate::theme::kit(true).ty.ui);
    let source = WIDE_INLINE
        .trim_start_matches(r"\(")
        .trim_end_matches(r"\)");
    let crate::math::Drawn::Set(wide) = &*crate::math::drawn_inline(source, size, true) else {
        panic!("the wide formula is set");
    };
    let column = console::record::panel::SidePanel::DEFAULT_WIDTH as f32 - 2.0 * crate::theme::S3;
    assert!(
        wide.width > column && wide.width < 512.0,
        "{} points against {column}",
        wide.width
    );
}

/// A reply with an inline formula that the engine refuses, beside one that it sets.
fn broken_inline(s: &mut State) {
    chat_reply(
        s,
        "Show a broken formula in a sentence.",
        r"The broken \(\frac{a}{\) shows its source, and \(x^2\) sits in its line.",
    );
}

#[test]
fn an_inline_formula_that_the_engine_refuses_shows_its_source_in_the_code_style() {
    let rt = runtime(broken_inline);
    let (_, line) = text_starting(&rt, "chat-turn-1-text", "The broken");
    assert!(
        line.contains(r"\(\frac{a}{\)"),
        "the written source: {line:?}"
    );
    assert!(line.contains("and  sits in its line."), "{line:?}");
}

/// A finished reply with an opener and a closer that are not part of a formula.
fn unmatched(s: &mut State) {
    chat_reply(
        s,
        "Write a lone opener.",
        r"A lone \(x + 1 stays as written, and so does a lone \] here.",
    );
}

#[test]
fn an_opener_or_a_closer_with_no_partner_shows_its_backslash() {
    let mut rt = runtime(unmatched);
    let (_, line) = text_starting(&rt, "chat-turn-1-text", "A lone");
    assert_eq!(
        line,
        r"A lone \(x + 1 stays as written, and so does a lone \] here."
    );
    // Copy of the turn gives the reply's own text.
    click(&mut rt, "chat-copy-1");
    let copied = rt
        .copy_request
        .as_ref()
        .map(|w| w.content().text().to_string());
    assert_eq!(
        copied.as_deref(),
        Some(r"A lone \(x + 1 stays as written, and so does a lone \] here.")
    );
}

#[test]
fn an_inline_formula_still_arriving_is_plain_text_until_it_closes() {
    let rt = runtime(chat_math_inline_streaming);
    assert!(
        keys(&rt).iter().any(|k| k == "chat-running"),
        "the reply streams"
    );
    let joined: String = texts(&rt, "chat-turn-9-text")
        .into_iter()
        .map(|(_, t)| t)
        .collect::<Vec<_>>()
        .join("\n");
    // The closed fraction sits in its line; the open one is its source as plain text, with the
    // backslash of its opener.
    assert!(
        joined.contains("The mean of a and b is , halfway"),
        "{joined}"
    );
    assert!(joined.contains(r"is \(\frac{2+6}"), "{joined}");
    // Its closer comes: both sit in their lines.
    fn closed(s: &mut State) {
        let mut deltas = STREAMED_INLINE.to_vec();
        deltas.push("{2}\\) = 4.");
        stream(s, &deltas);
    }
    let rt = runtime(closed);
    let joined: String = texts(&rt, "chat-turn-9-text")
        .into_iter()
        .map(|(_, t)| t)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(joined.contains("of 2 and 6 is  = 4."), "{joined}");
    assert!(!joined.contains(r"\frac"), "{joined}");
}

#[test]
fn the_thinkers_reply_in_the_flow_sets_its_fraction_in_its_line() {
    let rt = runtime(flow_math_inline);
    let (_, line) = text_starting(&rt, "reply-g1-text", "A task wrote");
    assert!(line.contains("lines is  for counts"), "{line:?}");
    assert!(!line.contains(r"\frac"), "{line:?}");
}

/// A reply with a formula x between two words of x, for the baseline's measure.
fn baseline(s: &mut State) {
    chat_reply(s, "Write x in a line.", r"xxx \(x\) xxx");
}

/// The bottom row with ink, in pixels at 2x, of each run of columns with ink (a word or a formula)
/// in the box `rect` (points) of an RGBA frame `width` pixels wide: ink is a pixel whose
/// luminance moved half way or more from the box's background to the brightest or darkest pixel.
fn bottom_rows(rgba: &[u8], width: u32, rect: [f32; 4]) -> Vec<(u32, u32)> {
    let lum = |x: u32, y: u32| {
        let i = ((y * width + x) * 4) as usize;
        0.2126 * f32::from(rgba[i])
            + 0.7152 * f32::from(rgba[i + 1])
            + 0.0722 * f32::from(rgba[i + 2])
    };
    let (x0, y0) = ((rect[0] * 2.0) as u32, (rect[1] * 2.0) as u32);
    let (x1, y1) = (
        ((rect[0] + rect[2]) * 2.0) as u32,
        ((rect[1] + rect[3]) * 2.0) as u32,
    );
    let page = lum(x0, y0);
    let far = (y0..y1)
        .flat_map(|y| (x0..x1).map(move |x| (x, y)))
        .map(|(x, y)| (lum(x, y) - page).abs())
        .fold(0.0f32, f32::max);
    let ink = |x: u32, y: u32| (lum(x, y) - page).abs() >= far * 0.5;
    let inked: Vec<u32> = (x0..x1).filter(|&x| (y0..y1).any(|y| ink(x, y))).collect();
    // Runs of columns with ink, apart by four pixels or more.
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for x in inked {
        match runs.last_mut() {
            Some(run) if x - run.1 < 4 => run.1 = x,
            _ => runs.push((x, x)),
        }
    }
    runs.into_iter()
        .map(|(a, b)| {
            let bottom = (y0..y1)
                .rev()
                .find(|&y| (a..=b).any(|x| ink(x, y)))
                .unwrap_or(0);
            (a, bottom)
        })
        .collect()
}

#[test]
fn the_bottom_of_a_formula_x_and_of_a_text_x_sit_on_one_line() {
    for dark in [true, false] {
        let mut state = State::unresolved();
        baseline(&mut state);
        let size = crate::SIZE;
        let env = Env {
            system_dark: dark,
            scale: 2.0,
        };
        let mut rt = Runtime::new(state, views::view, size, env);
        rt.frame(0.0);
        settle(&mut rt);
        let (path, line) = text_starting(&rt, "chat-turn-1-text", "xxx");
        assert_eq!(line, "xxx  xxx", "the formula's source is out of the line");
        let rect = at(&rt, &path).rect;
        let gpu = rune::render::Gpu::headless();
        let mut renderer = rune::render::Renderer::new(&gpu.device, rune::render::OFFSCREEN_FORMAT);
        let (w, h) = ((size.0 * 2.0) as u32, (size.1 * 2.0) as u32);
        let target = rune::render::Offscreen::new(&gpu.device, w, h);
        renderer.prepare(
            &gpu.device,
            &gpu.queue,
            &mut rt.text.atlas,
            &rt.instances,
            (w, h),
        );
        renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        renderer.draw(&mut encoder, &target.view, [0.0; 4]);
        target.copy(&mut encoder);
        renderer.submit(&gpu.queue, encoder);
        let rgba = target.read(&gpu.device);
        let runs = bottom_rows(&rgba, w, rect);
        assert_eq!(runs.len(), 3, "xxx, the formula and xxx: {runs:?}");
        let (text, formula, after) = (runs[0].1, runs[1].1, runs[2].1);
        println!(
            "INLINE_BASELINE {}: bottom ink row (2x px) text {text}, formula {formula}, text after {after}",
            if dark { "dark" } else { "light" }
        );
        assert_eq!(text, after, "the two words share a baseline");
        assert!(
            text.abs_diff(formula) <= 2,
            "within 1 point at 2x: text {text}, formula {formula}"
        );
    }
}

/// The scene `scene` drawn headless at twice the scale in the theme `dark`: the runtime and the
/// frame's RGBA pixels, `width` pixels a row.
fn drawn(scene: fn(&mut State), dark: bool) -> (Runtime<State>, Vec<u8>, u32) {
    let mut state = State::unresolved();
    scene(&mut state);
    let size = crate::SIZE;
    let env = Env {
        system_dark: dark,
        scale: 2.0,
    };
    let mut rt = Runtime::new(state, views::view, size, env);
    rt.frame(0.0);
    settle(&mut rt);
    let gpu = rune::render::Gpu::headless();
    let mut renderer = rune::render::Renderer::new(&gpu.device, rune::render::OFFSCREEN_FORMAT);
    let (w, h) = ((size.0 * 2.0) as u32, (size.1 * 2.0) as u32);
    let target = rune::render::Offscreen::new(&gpu.device, w, h);
    renderer.prepare(
        &gpu.device,
        &gpu.queue,
        &mut rt.text.atlas,
        &rt.instances,
        (w, h),
    );
    renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    renderer.draw(&mut encoder, &target.view, [0.0; 4]);
    target.copy(&mut encoder);
    renderer.submit(&gpu.queue, encoder);
    let rgba = target.read(&gpu.device);
    (rt, rgba, w)
}

#[test]
fn two_formulas_in_one_word_both_draw_with_ink() {
    for dark in [true, false] {
        let (rt, rgba, width) = drawn(chat_math_inline, dark);
        let (path, line) = text_starting(&rt, "chat-turn-1-text", "Two formulas");
        // Each formula's source is out of the drawn text: a picture sits in each place.
        assert_eq!(line, "Two formulas in one word both draw: (,), () and +=c.");
        // The paragraph in pixels at 2x, as the frame's draws are placed.
        let rect = at(&rt, &path).rect.map(|v| v * 2.0);
        let inside = |r: &[f32; 4]| {
            let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
            x >= rect[0] && x <= rect[0] + rect[2] && y >= rect[1] && y <= rect[1] + rect[3]
        };
        // The frame draws one picture for each of the six formulas, inside the paragraph, each
        // in its own place.
        let mut pictures: Vec<[f32; 4]> = rt
            .instances
            .iter()
            .filter(|i| i.params[1] == rune::render::KIND_IMAGE)
            .map(|i| i.rect)
            .filter(inside)
            .collect();
        pictures.sort_by(|a, b| a[0].total_cmp(&b[0]));
        assert_eq!(pictures.len(), 6, "{pictures:?}");
        for pair in pictures.windows(2) {
            assert!(pair[0][0] + pair[0][2] <= pair[1][0], "{pictures:?}");
        }
        // Each picture has ink: a pixel that moved half way or more from the page to the
        // paragraph's strongest ink.
        let lum = |x: u32, y: u32| {
            let i = ((y * width + x) * 4) as usize;
            0.2126 * f32::from(rgba[i])
                + 0.7152 * f32::from(rgba[i + 1])
                + 0.0722 * f32::from(rgba[i + 2])
        };
        let pixels = |r: [f32; 4]| {
            let (x0, y0) = (r[0] as u32, r[1] as u32);
            let (x1, y1) = ((r[0] + r[2]) as u32, (r[1] + r[3]) as u32);
            (y0..y1).flat_map(move |y| (x0..x1).map(move |x| (x, y)))
        };
        let page = lum(rect[0] as u32, rect[1] as u32);
        let far = pixels(rect)
            .map(|(x, y)| (lum(x, y) - page).abs())
            .fold(0.0f32, f32::max);
        assert!(far > 64.0, "the paragraph has ink: {far}");
        for picture in &pictures {
            let ink = pixels(*picture)
                .filter(|&(x, y)| (lum(x, y) - page).abs() >= far * 0.5)
                .count();
            println!(
                "TOUCHING {}: picture at {picture:?} has {ink} ink pixels",
                if dark { "dark" } else { "light" }
            );
            assert!(ink >= 10, "{picture:?} has {ink} ink pixels");
        }
    }
}

/// The node of the accessibility tree whose name starts with `start`.
fn named<'a>(v: &'a serde_json::Value, start: &str) -> Option<&'a serde_json::Value> {
    if v["name"].as_str().is_some_and(|n| n.starts_with(start)) {
        return Some(v);
    }
    v["children"]
        .as_array()?
        .iter()
        .find_map(|c| named(c, start))
}

#[test]
fn the_paragraphs_accessible_name_holds_each_formulas_source_in_its_place() {
    let rt = runtime(chat_math_inline);
    let tree = rt.accessibility_json();
    let node = named(&tree, "A square such as").expect("the sentence's node");
    let name = node["name"].as_str().unwrap_or_default();
    println!("SENTENCE_NAME {name:?}");
    assert!(
        name.starts_with(r"A square such as x^2 keeps")
            && name.contains(r"The mean is \frac{a+b}{2}, and"),
        "{name:?}"
    );
}

/// A sum of nearly the chat panel's column: a plain paragraph's line holds it, and the line of a
/// nested list item or of a block quote does not.
const NEAR: &str =
    r"\(x_1 + x_2 + x_3 + x_4 + x_5 + x_6 + x_7 + x_8 + x_9 + x_{10} + x_{11} + x_{12}\)";

/// A reply with the near sum and a small formula, each in a paragraph, a nested list item and a
/// block quote.
fn nested(s: &mut State) {
    let reply = format!(
        "The sum {NEAR} fits the column.\n\n- A list:\n  - The sum {NEAR} in a nested item.\n\n\
         > The sum {NEAR} in a quote.\n\nA small \\(x^2\\) in a paragraph.\n\n- A list:\n  - A \
         small \\(x^2\\) in a nested item.\n\n> A small \\(x^2\\) in a quote."
    );
    chat_reply(s, "Write a long sum in a list and in a quote.", &reply);
}

#[test]
fn a_formula_wider_than_the_line_of_its_list_item_or_quote_shows_its_source() {
    // The sum is narrower than the panel's column, and wider than a quote's line in it.
    let size = crate::theme::math_size(crate::theme::kit(true).ty.ui);
    let source = NEAR.trim_start_matches(r"\(").trim_end_matches(r"\)");
    let crate::math::Drawn::Set(near) = &*crate::math::drawn_inline(source, size, true) else {
        panic!("the sum is set");
    };
    let column = console::record::panel::SidePanel::DEFAULT_WIDTH as f32 - 2.0 * crate::theme::S3;
    let quote = console::record::math::QUOTE_INSET;
    assert!(
        near.width <= column && near.width > column - quote,
        "{} points against {column}",
        near.width
    );
    let rt = runtime(nested);
    let all: Vec<String> = texts(&rt, "chat-turn-1-text")
        .into_iter()
        .map(|(_, t)| t)
        .collect();
    let line = |start: &str, end: &str| {
        all.iter()
            .find(|t| t.starts_with(start) && t.ends_with(end))
            .unwrap_or_else(|| panic!("no text {start:?} … {end:?} in {all:?}"))
            .clone()
    };
    // In a plain paragraph the sum is drawn: its source is out of the text.
    assert_eq!(
        line("The sum", "fits the column."),
        "The sum  fits the column."
    );
    // In a nested list item and in a quote its line is narrower: the source in the code style.
    for end in ["in a nested item.", "in a quote."] {
        let shown = line("The sum", end);
        assert!(shown.contains(NEAR), "{shown:?}");
    }
    // A small formula is drawn in all three.
    for end in ["in a paragraph.", "in a nested item.", "in a quote."] {
        assert_eq!(line("A small", end), format!("A small  {end}"));
    }
}

/// A reply with a plain paragraph, a nested list and a block quote.
fn indents(s: &mut State) {
    chat_reply(
        s,
        "Show the indents.",
        "Top line.\n\n- One\n  - Two\n\n> Quote line.",
    );
}

/// The rule's indents are the kit's: the kit keeps its values private, so this measures them in
/// a drawn reply. Each block's text is narrower than a plain paragraph's by its indent.
#[test]
fn the_indents_that_the_rule_mirrors_are_the_kits() {
    use console::record::math::{LIST_INDENT, QUOTE_INSET};
    let rt = runtime(indents);
    let rect = |start: &str| at(&rt, &text_starting(&rt, "chat-turn-1-text", start).0).rect;
    let top = rect("Top line");
    for (start, indent) in [
        ("One", LIST_INDENT),
        ("Two", 2.0 * LIST_INDENT),
        ("Quote line", QUOTE_INSET),
    ] {
        let r = rect(start);
        println!(
            "INDENT {start}: x {} (top {}), width {} (top {})",
            r[0], top[0], r[2], top[2]
        );
        assert_eq!(r[0] - top[0], indent, "{start} starts at its indent");
        assert_eq!(top[2] - r[2], indent, "{start} is narrower by its indent");
    }
}
