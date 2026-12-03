use super::*;

fn kinds(text: &str) -> Vec<BlockKind> {
    blocks(text).into_iter().map(|b| b.kind).collect()
}

#[test]
fn the_four_heads_read_as_four_paragraphs_without_their_marks() {
    let summary = "**Delivered.** The parser reads the new flag.\n\n**Where.** `src/cli.py` adds the flag; `tests/test_cli.py` checks it.\n\n**Unplanned, landed.** The thinker renamed one helper alone.\n\n**Open.** q1 waits on the operator.";
    let parsed = blocks(summary);
    assert_eq!(parsed.len(), 4);
    assert!(parsed.iter().all(|b| b.kind == BlockKind::Paragraph));
    assert_eq!(
        parsed[1].plain,
        "Where. src/cli.py adds the flag; tests/test_cli.py checks it."
    );
    assert_eq!(
        parsed[1].text,
        "**Where.** `src/cli.py` adds the flag; `tests/test_cli.py` checks it."
    );
}

#[test]
fn headings_lists_quotes_code_and_rules_are_their_own_blocks() {
    let text = "## Delivered\n\n- The lobby serves `/memory`.\n- Home shows the newest line.\n\n1. one\n2. two\n   - inner\n\n> a quote\n> goes on\n\n```rust\nlet x = 1;\n```\n\n---\nplain *words*\nand more";
    let parsed = blocks(text);
    assert_eq!(
        parsed.iter().map(|b| b.kind.clone()).collect::<Vec<_>>(),
        vec![
            BlockKind::Heading(2),
            BlockKind::ListItem {
                ordered: false,
                ordinal: 1,
                depth: 1
            },
            BlockKind::ListItem {
                ordered: false,
                ordinal: 2,
                depth: 1
            },
            BlockKind::ListItem {
                ordered: true,
                ordinal: 1,
                depth: 1
            },
            BlockKind::ListItem {
                ordered: true,
                ordinal: 2,
                depth: 1
            },
            BlockKind::ListItem {
                ordered: false,
                ordinal: 1,
                depth: 2
            },
            BlockKind::Quote,
            BlockKind::Code {
                language: Some("rust".into())
            },
            BlockKind::Rule,
            BlockKind::Paragraph,
        ]
    );
    assert_eq!(parsed[1].plain, "The lobby serves /memory.");
    assert_eq!(parsed[6].plain, "a quote goes on");
    assert_eq!(parsed[7].text, "let x = 1;");
    assert_eq!(parsed[9].plain, "plain words and more");
}

#[test]
fn inline_marks_go_and_text_stays() {
    assert_eq!(
        plain("a [link](https://x.y) and ![an image](i.png)"),
        "a link and an image"
    );
    assert_eq!(
        plain("2 * 3 and snake_case_name"),
        "2 * 3 and snake_case_name"
    );
    assert_eq!(plain("_emphasis_ and __strong__"), "emphasis and strong");
    assert_eq!(plain(r"\*not emphasis\*"), "*not emphasis*");
    assert_eq!(plain("an `unclosed code"), "an `unclosed code");
    assert!(kinds("   \n\n").is_empty());
    assert_eq!(kinds("#hashtag"), vec![BlockKind::Paragraph]);
}
