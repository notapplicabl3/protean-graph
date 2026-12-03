use super::*;

#[test]
fn each_aemorph_starts_closed_and_a_toggle_opens_and_closes_only_it() {
    let mut open = Disclosure::default();
    assert!(!open.is_open("ae0c3b2d1f400001"));
    open.toggle("ae0c3b2d1f400001");
    assert!(open.is_open("ae0c3b2d1f400001"));
    assert!(!open.is_open("ae0c3b2d1f400002"), "another aemorph stays");
    open.toggle("ae0c3b2d1f400001");
    assert!(!open.is_open("ae0c3b2d1f400001"));
    assert!(open.open("ae0c3b2d1f400002"));
    assert!(!open.open("ae0c3b2d1f400002"), "open twice changes nothing");
    assert!(open.close("ae0c3b2d1f400002"));
    assert!(!open.close("ae0c3b2d1f400002"));
}

#[test]
fn the_ids_round_trip_in_their_order() {
    let mut open = Disclosure::default();
    open.open("ae0c3b2d1f400003");
    open.open("ae0c3b2d1f400001");
    let ids = open.ids();
    assert_eq!(ids, ["ae0c3b2d1f400001", "ae0c3b2d1f400003"]);
    assert_eq!(Disclosure::from_ids(&ids), open);
}

#[test]
fn a_name_has_one_to_fifty_characters_after_its_white_space() {
    assert!(name_fits("Calculus II"));
    assert!(name_fits(&"é".repeat(50)));
    assert!(name_fits("  a  "));
    assert!(!name_fits("   "));
    assert!(!name_fits(""));
    assert!(!name_fits(&"a".repeat(51)));
}

#[test]
fn the_words_name_the_aemorph() {
    assert_eq!(
        disclosure(false, "Calculus II"),
        "Show the chats of Calculus II"
    );
    assert_eq!(
        disclosure(true, "Calculus II"),
        "Hide the chats of Calculus II"
    );
    assert_eq!(new_chat("Calculus II"), "New chat in Calculus II");
    assert_eq!(draft_name("Calculus II"), "In Calculus II");
    assert_eq!(in_aemorph("Calculus II"), "in Calculus II");
    assert_eq!(
        page_placeholder("Calculus II"),
        "Start a new chat in Calculus II…"
    );
}
