use super::*;

#[test]
fn a_unit_headline_is_its_summary_else_its_intent_first_sentence() {
    assert_eq!(
        unit_headline("  Adds a greeting.  ", "x"),
        "Adds a greeting."
    );
    assert_eq!(
        unit_headline("", "Create hello.txt. Then commit it."),
        "Create hello.txt."
    );
    assert_eq!(unit_headline("", "Is it here? Look."), "Is it here?");
    assert_eq!(unit_headline("", "first line\nsecond"), "first line");
    let long = "x".repeat(200);
    assert_eq!(first_sentence(&long), format!("{}…", "x".repeat(160)));
    assert_eq!(first_sentence("no end"), "no end");
}

#[test]
fn an_amount_has_two_decimals_and_a_number_must_be_whole() {
    assert_eq!(usd(0.8), "$0.80");
    assert_eq!(usd(25.8), "$25.80");
    assert_eq!(int(&serde_json::json!(4)), Some(4));
    assert_eq!(int(&serde_json::json!(4.0)), Some(4));
    assert_eq!(int(&serde_json::json!(4.5)), None);
    assert_eq!(int(&serde_json::json!(1e300)), None);
    assert_eq!(int(&serde_json::json!("4")), None);
}
