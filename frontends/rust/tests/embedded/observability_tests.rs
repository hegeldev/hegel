use super::*;

#[test]
fn argument_keys_are_unique_across_naming_scopes() {
    let mut observation = Observation::default();
    assert_eq!(observation.argument_key("x"), "generate:x");
    assert_eq!(observation.argument_key("x_2"), "generate:x_2");
    assert_eq!(observation.argument_key("x"), "generate:x_3");
    assert_eq!(observation.argument_key("x"), "generate:x_4");
}

#[test]
fn timing_accumulates_per_key() {
    let mut observation = Observation::default();
    observation.add_time("generate:x", 0.25);
    observation.add_time("generate:x", 0.5);
    assert_eq!(observation.timing["generate:x"], 0.75);
}

#[test]
fn json_strings_escape_quotes_backslashes_and_control_characters() {
    let mut out = String::new();
    push_json_string(&mut out, "a\"b\\c\nd");
    assert_eq!(out, r#""a\"b\\c\u000ad""#);
}
