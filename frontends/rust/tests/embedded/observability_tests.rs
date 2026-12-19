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
    let key = observation.argument_key("x");
    observation.add_time(&key, 0.25);
    observation.add_time(&key, 0.5);
    assert_eq!(observation.draws[&key].seconds, 0.75);
}

#[test]
fn a_draw_keeps_its_representation_with_its_timing() {
    let mut observation = Observation::default();
    let key = observation.argument_key("x");
    observation.add_time(&key, 0.25);
    observation.record(&key, "5".to_string());
    let draw = &observation.draws[&key];
    assert_eq!(draw.seconds, 0.25);
    assert_eq!(draw.representation.as_deref(), Some("5"));
}

#[test]
#[should_panic(expected = "no observed draw has the key")]
fn timing_a_key_that_was_not_given_out_is_an_internal_error() {
    Observation::default().add_time("generate:x", 0.25);
}

#[test]
fn json_strings_escape_quotes_backslashes_and_control_characters() {
    let mut out = String::new();
    push_json_string(&mut out, "a\"b\\c\nd");
    assert_eq!(out, r#""a\"b\\c\u000ad""#);
}
