//! The scenes of math inside a line (leg C4): a chat reply with a fraction in the second line of
//! a long sentence, a square and a subscript elsewhere, the sentence of prices, a display formula
//! under them, and a sentence with two formulas in one word; an inline formula wider than the
//! panel, shown as its source; an inline formula that a stream has not closed yet, as its source
//! in plain text; and a thinker's reply in the flow with one inline fraction. Each comes from the
//! conversation's fixtures and the library's own events applied in place: no lobby, no request.

use super::conversation::{REPLIES, live_replies};
use super::math::{PRICES, chat_reply, stream};
use crate::state::State;

/// The fraction that sits in a line, in each scene.
pub const FRACTION: &str = r"\(\frac{a+b}{2}\)";

/// The sentence of the `chat-math-inline` reply: four lines in the chat panel, the square in the
/// first, the fraction in the second and the subscript in the last.
pub const SENTENCE: &str = "A square such as \\(x^2\\) keeps the height of its line, because \
its small two stays in the room of the letters. The mean is \\(\\frac{a+b}{2}\\), and that \
fraction fits in its line too, because the line has room. A subscript such as \\(\\alpha_i\\) \
stays in its line too, and the lines after it have only words.";

/// A sentence with two formulas in one word, three times: no space comes between them.
pub const TOUCHING: &str =
    r"Two formulas in one word both draw: (\(a\),\(b\)), \(f\)(\(x\)) and \(a\)+\(b\)=c.";

/// The `chat-math-inline` reply: the sentence, the prices, the fraction on its own line, and the
/// formulas in one word.
pub fn inline_reply() -> String {
    format!(
        "{SENTENCE}\n\n{PRICES}\n\nOn its own line, the same mean is larger:\n\n\\[ \\frac{{a+b}}{{2}} \\]\n\n{TOUCHING}"
    )
}

/// A formula in a sentence that is wider than the chat panel and narrower than 512 points.
pub const WIDE_INLINE: &str = r"\(a_1 + a_2 + a_3 + a_4 + a_5 + a_6 + a_7 + a_8 + a_9 + a_{10} + a_{11} + a_{12} + a_{13} + a_{14}\)";

/// Formulas in their lines in a chat reply, beside the prices and a display formula.
pub fn chat_math_inline(s: &mut State) {
    chat_reply(s, "Show me math inside a sentence.", &inline_reply());
}

/// An inline formula wider than the panel shows as its source, beside one that fits.
pub fn chat_math_inline_wide(s: &mut State) {
    let reply = format!(
        "The sum {WIDE_INLINE} is wider than the panel, so it shows as its source. \
         The mean {FRACTION} fits, so it sits in its line."
    );
    chat_reply(s, "Write a long sum inside a sentence.", &reply);
}

/// The deltas of the `chat-math-inline-streaming` reply: a closed inline formula, then one whose
/// closer has not come yet.
pub const STREAMED_INLINE: [&str; 2] = [
    "The mean of a and b is \\(\\frac{a+b}{2}\\), halfway between them. ",
    "So the mean of 2 and 6 is \\(\\frac{2+6}",
];

/// A reply that streams: the closed formula sits in its line, and the open one is its source as
/// plain text, with the backslash of its opener.
pub fn chat_math_inline_streaming(s: &mut State) {
    stream(s, &STREAMED_INLINE);
}

/// The thinker's reply in the flow with one inline fraction: the second group's reply.
pub fn flow_math_inline(s: &mut State) {
    let mut value: serde_json::Value = serde_json::from_str(REPLIES).unwrap_or_default();
    let standing = format!(
        "A task wrote `hello.txt` and the grader passed **u-1**. Each newcomer adds lines, and \
         the mean count of lines is {FRACTION} for counts a and b. One choice is open: should the \
         greeting name the project?"
    );
    value["moves"][3]["standing"] = standing.clone().into();
    value["thought"]["standing"] = standing.into();
    live_replies(s, &value.to_string());
}

#[cfg(test)]
#[path = "scenes_math_inline_tests.rs"]
mod tests;
