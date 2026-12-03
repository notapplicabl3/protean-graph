//! The Chat tab's words and levels: the scope line in place of
//! the empty state (R42), the meta line of a seat turn (R3), a failed turn (R38), the wait (R8,
//! R9) and what the seat does during it (`chat_web`), the sent thought (R22, R23, R25), the spend
//! line and its 80% level (R34 to R37, the `SpendLevel` rule), the first line when the
//! transcript is at its bound (R50), and the line of the seat's context: the messages left until
//! the cutoff, then the messages cut off. Pure: the time and the zone are arguments.

use crate::models::ChatTurn;
use crate::models::chat::{ToolCall, WEB_FETCH, WEB_SEARCH};
use crate::record::clock;
use crate::record::readouts::SpendLevel;
use crate::record::usd;

/// What the seat can see, and that it acts only through a thought the operator sends (R42).
pub const SCOPE: &str = "The seat reads this session's record and the project's memory. It \
                         changes nothing: it acts only through a thought that you send.";
/// The composer's placeholder and its accessible label (R27).
pub const PLACEHOLDER: &str = "Ask about this session…";
pub const FIELD_LABEL: &str = "Chat message";
/// The waiting row's words (R8), and the reason Send is refused during the wait (R10).
pub const ANSWERING: &str = "The seat is answering";
/// From this many seconds of the wait, the row adds the elapsed time (R9).
pub const ELAPSED_FROM: f64 = 10.0;
/// The accessible labels of the two kinds of turn (R4).
pub const YOU_SAID: &str = "You said";
pub const SEAT_SAID: &str = "Seat said";
/// The proposed thought's press, while it is on its way, and the recovery press (R19, R22, R39).
pub const SEND_THOUGHT: &str = "Send as a thought";
pub const SENDING: &str = "Sending…";
pub const TRY_AGAIN: &str = "Try again";
/// Under the off press of a thought whose session changed before the brain answered.
pub const NO_ANSWER_YET: &str = "No answer yet: the thought may have landed.";
/// The press over the transcript's foot while the reader is not at the newest turn (R15).
pub const JUMP: &str = "Jump to latest";
/// How many turns `GET /chat` serves at most, and the faint first line at that bound (R50).
pub const TURNS_KEPT: usize = 200;
pub const OLDER: &str = "Older turns are not kept.";

/// The action row under a reply (S38 to S43): each action's accessible
/// label and the tooltip that says its effect.
pub const COPY: &str = "Copy";
pub const COPY_HELP: &str = "Copy the whole reply";
pub const ASK_AGAIN: &str = "Ask again";
pub const ASK_AGAIN_HELP: &str = "Ask the same question again as a new exchange: it spends";
pub const EDIT: &str = "Edit";
pub const EDIT_HELP: &str = "Put this question in the field, to change it and send it again";
/// A code block's Copy (S48, S49).
pub const COPY_CODE: &str = "Copy code";
pub const COPY_CODE_HELP: &str = "Copy the code of this block";
/// Why a stream ended with no last line, when the connection gave no reason.
pub const NO_LAST_LINE: &str = "the connection closed before the last line";

/// The words under a reply whose stream broke before its last line (S35):
/// `The reply was cut off: <reason>.`
pub fn cut_off(reason: &str) -> String {
    let reason = reason.trim().trim_end_matches('.');
    let reason = if reason.is_empty() {
        NO_LAST_LINE
    } else {
        reason
    };
    format!("The reply was cut off: {reason}.")
}

/// What Copy copies from a turn (S41): a seat reply's text as the seat wrote it; `None` for the
/// operator's turn and for a seat turn with no words.
pub fn copy_text(turn: &ChatTurn) -> Option<&str> {
    if turn.is_operator() {
        return None;
    }
    turn.text.as_deref().filter(|t| !t.trim().is_empty())
}

/// The first line shows when the transcript holds the bound: older turns, if any, are gone.
pub fn older_shown(turns: usize) -> bool {
    turns >= TURNS_KEPT
}

/// `1 message`, `8 messages`.
fn messages(count: i64) -> String {
    format!("{count} message{}", if count == 1 { "" } else { "s" })
}

/// The line over the composer when the chat is near the bound of the seat's message, or past it.
/// The seat reads only the last `turns` messages of a chat (the lobby's count; a question and a
/// reply are one message each). From 80% of that bound, by the `SpendLevel` rule of the spend
/// line (R37): `8 messages left until the cutoff. …`. Past it: `12 messages are cut off. …`.
/// `None` under 80%, and when the lobby gives no count: this client keeps no bound of its own.
pub fn context_line(turns: Option<i64>, left: Option<i64>, cut: Option<i64>) -> Option<String> {
    let (max, left, cut) = (turns.filter(|m| *m > 0)?, left?.max(0), cut?.max(0));
    let last = format!("seat reads only the last {}.", messages(max));
    if cut > 0 {
        let verb = if cut == 1 { "is" } else { "are" };
        return Some(format!("{} {verb} cut off. The {last}", messages(cut)));
    }
    let used = (max - left) as f64 / max as f64;
    (SpendLevel::of(Some(used)) != SpendLevel::Normal).then(|| {
        format!(
            "{} left until the cutoff. After it, the {last}",
            messages(left)
        )
    })
}

/// The waiting row: `The seat is answering`, then `The seat is answering · 14 s` from the tenth
/// second.
pub fn waiting(elapsed: f64) -> String {
    if elapsed < ELAPSED_FROM {
        ANSWERING.to_string()
    } else {
        format!("{ANSWERING} · {} s", elapsed.floor() as i64)
    }
}

/// The words of the seat's tool calls in the waiting row (capability `chat_web`).
pub const SEARCHING: &str = "Searching the web";
pub const READING: &str = "Reading";
pub const A_PAGE: &str = "a page";
pub const USING_A_TOOL: &str = "Using a tool";
/// The most characters of a search's query in its status, with the ellipsis of a cut.
pub const QUERY_CUT: usize = 60;

/// What the seat does now, in place of the waiting row's words: `Searching the web: <query>`,
/// `Reading <host>` (`Reading a page` for an address with no host), else `Using a tool`.
pub fn tool_status(call: &ToolCall) -> String {
    let detail = |value: &Option<String>| value.clone().filter(|v| !v.trim().is_empty());
    match (call.name.as_str(), detail(&call.query), detail(&call.url)) {
        (WEB_SEARCH, Some(query), _) => format!("{SEARCHING}: {}", cut_query(&query)),
        (WEB_FETCH, _, Some(url)) => {
            format!("{READING} {}", host(&url).as_deref().unwrap_or(A_PAGE))
        }
        _ => USING_A_TOOL.to_string(),
    }
}

/// The query on one line, cut after a word with `…` so that it holds `QUERY_CUT` characters at
/// most; one word longer than that is cut inside the word.
fn cut_query(query: &str) -> String {
    let words: Vec<&str> = query.split_whitespace().collect();
    let whole = words.join(" ");
    if whole.chars().count() <= QUERY_CUT {
        return whole;
    }
    let room = QUERY_CUT - 1;
    let mut cut = String::new();
    for word in words {
        let next = cut.chars().count() + usize::from(!cut.is_empty()) + word.chars().count();
        if next > room {
            break;
        }
        if !cut.is_empty() {
            cut.push(' ');
        }
        cut.push_str(word);
    }
    if cut.is_empty() {
        cut = whole.chars().take(room).collect();
    }
    format!("{cut}…")
}

/// The host of a web address and nothing else of it: no scheme, user, port, path, query or
/// fragment, in lower case. `None` when the address names no host: the host must be a name of
/// host characters or a bracketed IPv6 literal, and what follows it must be nothing or a port
/// of digits. A `\` ends the host as a `/` does, so no text of a path can pass as a host.
fn host(url: &str) -> Option<String> {
    let (scheme, rest) = url.trim().split_once("://")?;
    let scheme_ok = scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'));
    let authority = rest.split(['/', '\\', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit_once('@').map_or(authority, |(_, at)| at);
    let (host, port) = match authority.split_once(']') {
        Some((v6, after)) if authority.starts_with('[') => {
            let port = if after.is_empty() {
                ""
            } else {
                after.strip_prefix(':')?
            };
            (&authority[..v6.len() + 1], port)
        }
        _ => authority.split_once(':').unwrap_or((authority, "")),
    };
    let v6 = host.len() > 2
        && host.starts_with('[')
        && host[1..host.len() - 1]
            .chars()
            .all(|c| c.is_ascii_hexdigit() || matches!(c, ':' | '.'));
    let name = !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '.' | '_' | '%'));
    let port_ok = port.chars().all(|c| c.is_ascii_digit());
    (scheme_ok && (v6 || name) && port_ok).then(|| host.to_ascii_lowercase())
}

/// `14:02` in the window's zone, from a wire time; `None` when it is not one.
pub fn hour_minute(when: &str, offset: i32) -> Option<String> {
    let unix = clock::unix(when)?;
    Some(at(unix, offset))
}

fn at(unix: f64, offset: i32) -> String {
    clock::clock_at(unix, offset)[..5].to_string()
}

/// A seat turn's meta line (R3): `Seat · 14:02 · $0.04`. A part the turn does not have is left
/// out: a reply before the transcript is read again has no time.
pub fn meta(turn: &ChatTurn, offset: i32) -> String {
    let mut parts = vec!["Seat".to_string()];
    parts.extend(hour_minute(&turn.when, offset));
    parts.extend(turn.cost_usd.map(usd));
    parts.join(" · ")
}

/// A failed turn's body (R38): `No answer: the seat ran out of time.` A reason this client does
/// not know shows as the lobby wrote it.
pub fn failed(error: Option<&str>) -> String {
    let reason = error.map(str::trim).filter(|e| !e.is_empty());
    let words = match reason {
        None => "the seat gave no reply",
        Some("timed_out") => "the seat ran out of time",
        Some("no_receipt") => "the seat left no receipt",
        Some("cap_hit") => "the call reached its cost cap",
        Some("refused") => "the seat's call ended in an error",
        Some("shape") => "the seat's answer was not in its shape",
        Some("interrupted") => "the call was interrupted",
        Some(other) => other,
    };
    let stop = if words.ends_with('.') { "" } else { "." };
    format!("No answer: {words}{stop}")
}

/// The plain line in place of the thought's button once the brain took it (R23):
/// `Sent as a thought · 14:03`.
pub fn sent(when: f64, offset: i32) -> String {
    format!("Sent as a thought · {}", at(when, offset))
}

/// The reason under the quote when the send failed (R25).
pub fn not_sent(reason: &str) -> String {
    format!("Not sent: {reason}")
}

/// The reason under a press that is off, as text and not only as its help (R21): the session
/// ended, or this app does not hold it live.
pub fn unavailable(reason: &str) -> String {
    format!("Unavailable: {reason}")
}

/// A cap as the spend line writes it: `$3` when it is whole, else `$2.50`.
pub fn cap_text(cap: f64) -> String {
    if cap.fract() == 0.0 && cap.abs() < 1e12 {
        format!("${}", cap as i64)
    } else {
        usd(cap)
    }
}

/// The spend line under the composer (R34 to R37): its words and its level.
#[derive(Clone, Debug, PartialEq)]
pub struct SpendLine {
    /// `$0.42 of $3 chat`; from 80% of the cap `$2.42 of $3 chat · $0.58 left`.
    pub text: String,
    /// `SpendLevel`'s 80% rule against the cap; `Normal` without a cap.
    pub level: SpendLevel,
}

impl SpendLine {
    pub fn new(spent: f64, cap: Option<f64>) -> SpendLine {
        let Some(cap) = cap.filter(|c| *c > 0.0) else {
            return SpendLine {
                text: format!("{} chat", usd(spent)),
                level: SpendLevel::Normal,
            };
        };
        let level = SpendLevel::of(Some(spent / cap));
        let mut text = format!("{} of {} chat", usd(spent), cap_text(cap));
        if level != SpendLevel::Normal {
            text.push_str(&format!(" · {} left", usd((cap - spent).max(0.0))));
        }
        SpendLine { text, level }
    }

    /// The line shows in the warning hue from 80% of the cap.
    pub fn warns(&self) -> bool {
        self.level != SpendLevel::Normal
    }
}

#[cfg(test)]
#[path = "chat_tests.rs"]
mod tests;
