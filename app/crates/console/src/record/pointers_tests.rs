//! The pointers of a memory: found in order, only in their own form, made links with their
//! chat's title, and read back from a link's address.

use super::*;

const MEMORY: &str = "Focus: series.\n- n!/n^n converges: [[c8e1a2b3d4f50001#2]]\n- see \
                      [[c8e1a2b3d4f50002#14]] and [[not a pointer]] and [[c8e1a2b3d4f50003#0]]";

#[test]
fn each_pointer_is_found_with_its_chat_its_line_and_its_place() {
    let found = pointers(MEMORY);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].chat, "c8e1a2b3d4f50001");
    assert_eq!(found[0].line, 2);
    assert_eq!(
        &MEMORY[found[0].start..found[0].end],
        "[[c8e1a2b3d4f50001#2]]"
    );
    assert_eq!(
        (found[1].chat.as_str(), found[1].line),
        ("c8e1a2b3d4f50002", 14)
    );
    // A line of 0, a text that is not an id, and an open pair are no pointer.
    assert!(pointers("[[c8e1a2b3d4f50001#x]] [[c8e1a2b3d4f50001#]] [[main#3]] [[").is_empty());
}

#[test]
fn a_pointer_with_words_is_a_link_and_one_without_stays_its_text() {
    let markdown = linked(MEMORY, |p| {
        (p.chat == "c8e1a2b3d4f50001").then(|| "Ratio test [practice]".to_string())
    });
    assert!(markdown.contains(
        "- n!/n^n converges: [Ratio test \\[practice\\]](aemorph-pointer:c8e1a2b3d4f50001#2)"
    ));
    assert!(
        markdown.contains("- see [[c8e1a2b3d4f50002#14]] and [[not a pointer]]"),
        "{markdown}"
    );
    assert_eq!(linked("no pointer here", |_| None), "no pointer here");
}

#[test]
fn a_link_address_reads_back_as_its_chat_and_line() {
    let address = url("c8e1a2b3d4f50001", 4);
    assert_eq!(address, "aemorph-pointer:c8e1a2b3d4f50001#4");
    assert_eq!(
        parse_url(&address),
        Some(("c8e1a2b3d4f50001".to_string(), 4))
    );
    assert_eq!(parse_url("https://example.com/#4"), None);
    assert_eq!(parse_url("aemorph-pointer:c8e1a2b3d4f50001#0"), None);
}
