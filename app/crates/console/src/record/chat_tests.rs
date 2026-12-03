use super::*;

/// 2026-10-18 09:05:00 UTC.
const NOW: f64 = 1_792_314_300.0;

fn seat(when: &str, cost: Option<f64>) -> ChatTurn {
    ChatTurn {
        when: when.into(),
        who: "seat".into(),
        text: Some("It reads the tick.".into()),
        cost_usd: cost,
        ..ChatTurn::default()
    }
}

#[test]
fn the_meta_line_names_the_seat_the_local_minute_and_the_cost() {
    let turn = seat("2026-10-18T14:02:31+00:00", Some(0.04));
    assert_eq!(meta(&turn, 0), "Seat · 14:02 · $0.04");
    // In the window's zone, from the wire's UTC.
    assert_eq!(meta(&turn, -4 * 3600), "Seat · 10:02 · $0.04");
    assert_eq!(meta(&turn, 2 * 3600), "Seat · 16:02 · $0.04");
    // A reply before the transcript is read again has no time; a turn may have no cost.
    assert_eq!(meta(&seat("", Some(0.01)), 0), "Seat · $0.01");
    assert_eq!(meta(&seat("not a time", None), 0), "Seat");
    assert_eq!(
        hour_minute("2026-10-18T09:04:12Z", 0).as_deref(),
        Some("09:04")
    );
}

#[test]
fn a_failed_turn_says_why_in_plain_words() {
    assert_eq!(
        failed(Some("timed_out")),
        "No answer: the seat ran out of time."
    );
    assert_eq!(
        failed(Some("no_receipt")),
        "No answer: the seat left no receipt."
    );
    assert_eq!(
        failed(Some("cap_hit")),
        "No answer: the call reached its cost cap."
    );
    assert_eq!(
        failed(Some("refused")),
        "No answer: the seat's call ended in an error."
    );
    assert_eq!(
        failed(Some("shape")),
        "No answer: the seat's answer was not in its shape."
    );
    assert_eq!(
        failed(Some("interrupted")),
        "No answer: the call was interrupted."
    );
    // A reason this client does not know, as the lobby wrote it; none at all.
    assert_eq!(failed(Some("a new reason")), "No answer: a new reason.");
    assert_eq!(failed(Some("ends here.")), "No answer: ends here.");
    assert_eq!(failed(None), "No answer: the seat gave no reply.");
    assert_eq!(failed(Some("  ")), "No answer: the seat gave no reply.");
}

#[test]
fn the_wait_adds_its_time_from_the_tenth_second() {
    assert_eq!(waiting(0.0), "The seat is answering");
    assert_eq!(waiting(9.9), "The seat is answering");
    assert_eq!(waiting(10.0), "The seat is answering · 10 s");
    assert_eq!(waiting(14.7), "The seat is answering · 14 s");
    assert_eq!(waiting(125.0), "The seat is answering · 125 s");
    assert_eq!(ANSWERING, "The seat is answering");
}

#[test]
fn the_spend_line_warns_from_eighty_percent_by_the_spend_level_rule() {
    let line = SpendLine::new(0.42, Some(3.0));
    assert_eq!(line.text, "$0.42 of $3 chat");
    assert_eq!(line.level, SpendLevel::Normal);
    assert!(!line.warns());
    // 79% stays normal; 80% warns and says what is left; 100% is over and still warns.
    let under = SpendLine::new(0.79, Some(1.0));
    assert_eq!(
        (under.text.as_str(), under.level),
        ("$0.79 of $1 chat", SpendLevel::Normal)
    );
    let near = SpendLine::new(2.42, Some(3.0));
    assert_eq!(near.text, "$2.42 of $3 chat · $0.58 left");
    assert_eq!(near.level, SpendLevel::Near);
    assert!(near.warns());
    let at = SpendLine::new(0.8, Some(1.0));
    assert_eq!(at.level, SpendLevel::Near);
    let spent = SpendLine::new(3.0, Some(3.0));
    assert_eq!(spent.text, "$3.00 of $3 chat · $0.00 left");
    assert_eq!(spent.level, SpendLevel::Over);
    assert!(spent.warns());
    let past = SpendLine::new(3.2, Some(3.0));
    assert_eq!(past.text, "$3.20 of $3 chat · $0.00 left");
    // The level is the existing rule, not a second threshold.
    for (spent, cap) in [(0.79, 1.0), (0.8, 1.0), (1.0, 1.0), (2.4, 3.0)] {
        assert_eq!(
            SpendLine::new(spent, Some(cap)).level,
            SpendLevel::of(Some(spent / cap))
        );
    }
    // A cap that is not whole, and no cap at all.
    assert_eq!(SpendLine::new(1.0, Some(2.5)).text, "$1.00 of $2.50 chat");
    assert_eq!(cap_text(3.0), "$3");
    assert_eq!(cap_text(0.5), "$0.50");
    let open = SpendLine::new(0.42, None);
    assert_eq!(
        (open.text.as_str(), open.level),
        ("$0.42 chat", SpendLevel::Normal)
    );
    assert_eq!(SpendLine::new(0.42, Some(0.0)).text, "$0.42 chat");
}

#[test]
fn the_sent_line_the_scope_line_and_the_bound_line() {
    assert_eq!(sent(NOW - 120.0, 0), "Sent as a thought · 09:03");
    assert_eq!(sent(NOW, 3600), "Sent as a thought · 10:05");
    assert_eq!(
        not_sent("no live brain is attached"),
        "Not sent: no live brain is attached"
    );
    assert_eq!(
        unavailable("the session is closed (closed)"),
        "Unavailable: the session is closed (closed)"
    );
    assert_eq!(NO_ANSWER_YET, "No answer yet: the thought may have landed.");
    assert_eq!(
        SCOPE,
        "The seat reads this session's record and the project's memory. It changes nothing: \
         it acts only through a thought that you send."
    );
    assert!(!older_shown(0));
    assert!(!older_shown(199));
    assert!(older_shown(200), "the lobby serves the last 200 turns");
    assert_eq!(OLDER, "Older turns are not kept.");
    assert_eq!(
        (PLACEHOLDER, FIELD_LABEL, YOU_SAID, SEAT_SAID),
        (
            "Ask about this session…",
            "Chat message",
            "You said",
            "Seat said"
        )
    );
    assert_eq!(
        (SEND_THOUGHT, SENDING, TRY_AGAIN, JUMP),
        (
            "Send as a thought",
            "Sending…",
            "Try again",
            "Jump to latest"
        )
    );
}

#[test]
fn the_cut_words_the_copy_text_and_the_actions_words() {
    assert_eq!(
        cut_off("connection reset by peer"),
        "The reply was cut off: connection reset by peer."
    );
    assert_eq!(
        cut_off("timed out."),
        "The reply was cut off: timed out.",
        "one stop"
    );
    assert_eq!(
        cut_off(" "),
        "The reply was cut off: the connection closed before the last line."
    );
    let reply = ChatTurn {
        who: "seat".into(),
        text: Some("**Two** units.\n\n- u-1\n- u-2".into()),
        ..ChatTurn::default()
    };
    assert_eq!(copy_text(&reply), Some("**Two** units.\n\n- u-1\n- u-2"));
    assert_eq!(copy_text(&ChatTurn::operator("Why?")), None);
    let failed = ChatTurn {
        who: "seat".into(),
        error: Some("timed_out".into()),
        ..ChatTurn::default()
    };
    assert_eq!(copy_text(&failed), None);
    assert_eq!((COPY, ASK_AGAIN, EDIT), ("Copy", "Ask again", "Edit"));
    assert!(ASK_AGAIN_HELP.ends_with("it spends"));
}

fn call(name: &str, query: Option<&str>, url: Option<&str>) -> ToolCall {
    ToolCall {
        name: name.into(),
        query: query.map(str::to_string),
        url: url.map(str::to_string),
    }
}

fn reading(url: &str) -> String {
    tool_status(&call(WEB_FETCH, None, Some(url)))
}

#[test]
fn a_tool_call_says_what_the_seat_does() {
    assert_eq!(
        tool_status(&call(WEB_SEARCH, Some("the newest Rust release"), None)),
        "Searching the web: the newest Rust release"
    );
    assert_eq!(reading("https://example.com/"), "Reading example.com");
    // The host and nothing else of the address.
    assert_eq!(reading("https://example.com"), "Reading example.com");
    assert_eq!(
        reading("https://user:secret@Docs.Example.com:8443/a/b.html?q=1#part"),
        "Reading docs.example.com"
    );
    assert_eq!(reading("http://[::1]:8080/x"), "Reading [::1]");
    // An address with no host.
    for url in [
        "https:///path",
        "example.com/page",
        "not an address",
        "mailto:someone@example.com",
        "://example.com",
        "https://exa mple.com/",
        // A user part that holds a path mark: what is left of it is not a host with a port.
        "https://alice:pa/ss@example.com/",
        "https://alice:pa?ss@example.com/",
        "https://alice:pa#ss@example.com/",
        // A port that is not a number, a host with a mark that no host has, text after `]`.
        "https://example.com:80a/",
        "https://exa<mple>.com/",
        "https://[::1]x/",
        "https://[not-v6]/",
    ] {
        assert_eq!(reading(url), "Reading a page", "{url}");
    }
    // A `\` ends the host as a `/` does: the text after it is path.
    assert_eq!(
        reading("https://example.com\\private-text"),
        "Reading example.com"
    );
    assert_eq!(reading("https://example.com:/"), "Reading example.com");
    // A call with no detail: another name, or a search or a read without its query or address.
    for no_detail in [
        call("Read", Some("x"), Some("https://example.com/")),
        call(WEB_SEARCH, None, Some("https://example.com/")),
        call(WEB_SEARCH, Some("   "), None),
        call(WEB_FETCH, Some("x"), None),
        call(WEB_FETCH, None, Some("")),
        ToolCall::default(),
    ] {
        assert_eq!(tool_status(&no_detail), "Using a tool", "{no_detail:?}");
    }
}

#[test]
fn a_long_query_is_cut_after_a_word_to_sixty_characters_with_its_ellipsis() {
    let search = |query: &str| tool_status(&call(WEB_SEARCH, Some(query), None));
    let query_of = |status: String| {
        status
            .strip_prefix("Searching the web: ")
            .expect("a search")
            .to_string()
    };
    // Sixty characters stay whole.
    let sixty = "a".repeat(10) + &" bcdefghij".repeat(5);
    assert_eq!(sixty.chars().count(), QUERY_CUT);
    assert_eq!(query_of(search(&sixty)), sixty);
    // A longer query is cut after a word, and the ellipsis says so.
    let long = "the newest Rust release and each change in the standard library since the last one";
    let cut = query_of(search(long));
    assert_eq!(
        cut,
        "the newest Rust release and each change in the standard…"
    );
    assert!(cut.chars().count() <= QUERY_CUT);
    let words = cut.trim_end_matches('…');
    assert!(long.starts_with(words) && long[words.len()..].starts_with(' '));
    // One line: each run of white space is one space.
    assert_eq!(
        query_of(search("  Rust\n1.91\t release  ")),
        "Rust 1.91 release"
    );
    // One word longer than the cut is cut inside the word.
    let word = "x".repeat(80);
    let cut = query_of(search(&word));
    assert_eq!(cut, format!("{}…", "x".repeat(QUERY_CUT - 1)));
    // A character of more than one byte counts as one.
    let wide = "é".repeat(70);
    assert_eq!(query_of(search(&wide)).chars().count(), QUERY_CUT);
}

#[test]
fn the_context_line_counts_the_messages_left_from_80_percent_and_then_the_messages_cut_off() {
    let line = |left, cut| context_line(Some(50), Some(left), Some(cut));
    // Under 80% of the bound, no line: 39 of 50 messages are in the seat's message.
    assert_eq!(line(50, 0), None);
    assert_eq!(line(11, 0), None);
    // From 80% (R37's rule): how many messages the chat takes before the cutoff.
    assert_eq!(
        line(10, 0).as_deref(),
        Some(
            "10 messages left until the cutoff. After it, the seat reads only the last 50 messages."
        )
    );
    assert_eq!(
        line(1, 0).as_deref(),
        Some(
            "1 message left until the cutoff. After it, the seat reads only the last 50 messages."
        )
    );
    assert_eq!(
        line(0, 0).as_deref(),
        Some(
            "0 messages left until the cutoff. After it, the seat reads only the last 50 messages."
        )
    );
    // Past the bound: how many messages the seat does not read.
    assert_eq!(
        line(0, 1).as_deref(),
        Some("1 message is cut off. The seat reads only the last 50 messages.")
    );
    assert_eq!(
        line(0, 12).as_deref(),
        Some("12 messages are cut off. The seat reads only the last 50 messages.")
    );
    // The bound is the lobby's, not this client's.
    assert_eq!(context_line(Some(20), Some(5), Some(0)), None);
    assert_eq!(
        context_line(Some(20), Some(4), Some(0)).as_deref(),
        Some(
            "4 messages left until the cutoff. After it, the seat reads only the last 20 messages."
        )
    );
}

#[test]
fn a_lobby_that_gives_no_count_gets_no_context_line() {
    assert_eq!(context_line(None, None, None), None);
    assert_eq!(context_line(None, Some(0), Some(12)), None);
    assert_eq!(context_line(Some(50), None, Some(12)), None);
    assert_eq!(context_line(Some(50), Some(0), None), None);
    assert_eq!(context_line(Some(0), Some(0), Some(0)), None);
    assert_eq!(context_line(Some(-5), Some(0), Some(3)), None);
}
