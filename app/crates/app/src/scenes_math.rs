//! The scenes of math in a reply: the ten formulas of the math spike as display
//! math in a chat turn, with one inline formula in its line and a sentence of prices; a formula
//! that does not parse; a formula that a stream has not closed yet; a formula wider than the
//! panel; and a thinker's reply in the flow with one formula. Each comes from the conversation's
//! fixtures and the library's own events applied in place: no lobby, no brain, no request.

use super::conversation::{REPLIES, answered_log, ask_streamed, chat_over, delta, live_replies};
use crate::state::State;
use console::models::{ChatLog, ChatTurn};

/// The ten formulas of the math spike, in their order.
pub const FORMULAS: [&str; 10] = [
    r"\frac{a+b}{c-d}",
    r"\sum_{k=1}^{n} k = \frac{n(n+1)}{2}",
    r"\int_{0}^{\infty} e^{-x^2}\,dx = \frac{\sqrt{\pi}}{2}",
    r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}",
    r"\begin{aligned} f(x) &= (x+1)^2 \\ &= x^2 + 2x + 1 \end{aligned}",
    r"\text{for all } x \in \mathbb{R},\ x^2 \geq 0",
    r"\alpha, \beta, \Gamma, \varepsilon, \omega, \nabla \cdot \mathbf{E} = \frac{\rho}{\varepsilon_0}",
    r"\lim_{x \to 0} \frac{\sin x}{x} = 1",
    r"f(x) = \begin{cases} 1 & x \geq 0 \\ 0 & x < 0 \end{cases}",
    r"\left( \sum_{i=1}^{n} x_i \right)^2 \leq n \sum_{i=1}^{n} x_i^2 \quad \mathcal{O}(n \log n)",
];

/// The inline formula of the `chat-math` reply, and its sentence of prices.
pub const INLINE: &str = r"\(e^{i\pi} + 1 = 0\)";
pub const PRICES: &str = "It costs $5 and $10 today.";

/// A formula that does not parse: its group never closes.
pub const BROKEN: &str = r"\frac{a}{";

/// A formula wider than the chat panel, and wider than 1,024 pixels at twice the scale.
pub const WIDE: &str = r"(a_1 + a_2 + a_3 + \cdots + a_n)^2 = a_1^2 + a_2^2 + a_3^2 + \cdots + a_n^2 + 2 \sum_{1 \le i < j \le n} a_i a_j \quad \text{for each } n \ge 1 \text{ and } a_1, \ldots, a_n \in \mathbb{R}";

/// The reply with the ten formulas, each on its own lines: the `\[ \]` and `$$ $$` forms in
/// turn, the aligned rows over three lines.
pub fn ten_reply() -> String {
    let mut out = String::from("The ten formulas, each on its own line:\n\n");
    for (i, formula) in FORMULAS.iter().enumerate() {
        let block = match i {
            4 => format!("$$\n{formula}\n$$"),
            _ if i % 2 == 0 => format!("$${formula}$$"),
            _ => format!("\\[ {formula} \\]"),
        };
        out.push_str(&block);
        out.push_str("\n\n");
    }
    out.push_str(&format!(
        "An inline formula sits in its line: {INLINE}. {PRICES}"
    ));
    out
}

/// The Chat tab with one question and one reply of the seat.
pub(crate) fn chat_reply(s: &mut State, question: &str, reply: &str) {
    let log = ChatLog {
        turns: vec![
            ChatTurn {
                when: "2026-10-18T09:03:10+00:00".to_string(),
                ..ChatTurn::operator(question)
            },
            ChatTurn {
                when: "2026-10-18T09:03:31+00:00".to_string(),
                who: "seat".to_string(),
                text: Some(reply.to_string()),
                cost_usd: Some(0.06),
                ..ChatTurn::default()
            },
        ],
        chat_usd: 0.06,
        chat_max_usd: Some(3.0),
        ..Default::default()
    };
    chat_over(s, log);
}

/// The ten formulas as set math in one chat reply, with an inline formula in its line and a
/// sentence of prices as text.
pub fn chat_math(s: &mut State) {
    chat_reply(s, "Show me the ten formulas.", &ten_reply());
}

/// A formula that does not parse shows its source in the code style, under one that does.
pub fn chat_math_broken(s: &mut State) {
    let reply = format!(
        "This one draws:\n\n$${}$$\n\nThis one does not parse:\n\n\\[{BROKEN}\\]\n\nIts source shows.",
        FORMULAS[1]
    );
    chat_reply(s, "Can you show a broken formula?", &reply);
}

/// The deltas of the `chat-math-streaming` reply: a closed formula, then one still arriving.
pub const STREAMED: [&str; 3] = [
    "The sum of a range:\n\n",
    "$$\\sum_{k=1}^{n} k = \\frac{n(n+1)}{2}$$\n\nAnd the integral:\n\n",
    "$$\n\\int_{0}^{\\infty} e^{-x^2}\\,dx = ",
];

/// A reply that streams: a closed formula is set math, and the formula still arriving shows as
/// its source under it.
pub fn chat_math_streaming(s: &mut State) {
    stream(s, &STREAMED);
}

/// The Chat tab with a question on its way and `deltas` of its reply arrived.
pub(crate) fn stream(s: &mut State, deltas: &[&str]) {
    chat_over(s, answered_log());
    let Some((key, id)) = ask_streamed(s, "What is the sum of the first n numbers?") else {
        return;
    };
    for text in deltas {
        delta(s, &key, id, text);
    }
}

/// A formula wider than the panel, in its own row that scrolls sideways.
pub fn chat_math_wide(s: &mut State) {
    let reply = format!(
        "The square of a sum:\n\n$${WIDE}$$\n\nThe row scrolls sideways, and the text wraps."
    );
    chat_reply(s, "Expand the square of a sum.", &reply);
}

/// The thinker's reply in the flow with one display formula: the second group's reply.
pub fn flow_math(s: &mut State) {
    let mut value: serde_json::Value = serde_json::from_str(REPLIES).unwrap_or_default();
    let standing = format!(
        "A task wrote `hello.txt` and the grader passed **u-1**. When newcomer k adds k lines, \
         the file holds this many lines after n newcomers:\n\n\\[ {} \\]\n\nOne choice is open: \
         should the greeting name the project?",
        FORMULAS[1]
    );
    value["moves"][3]["standing"] = standing.clone().into();
    value["thought"]["standing"] = standing.into();
    live_replies(s, &value.to_string());
}

#[cfg(test)]
#[path = "scenes_math_tests.rs"]
mod tests;
