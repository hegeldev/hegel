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
    observation.record(&key, ObservationJson::Integer(5));
    let draw = &observation.draws[&key];
    assert_eq!(draw.seconds, 0.25);
    assert_eq!(draw.representation, Some(ObservationJson::Integer(5)));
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

fn json(value: &ObservationJson) -> String {
    let mut out = String::new();
    value.write_to(&mut out);
    out
}

#[test]
fn json_writes_scalars() {
    assert_eq!(json(&ObservationJson::Null), "null");
    assert_eq!(json(&ObservationJson::Bool(true)), "true");
    assert_eq!(
        json(&ObservationJson::String("a\"b".to_string())),
        r#""a\"b""#
    );
    assert_eq!(json(&ObservationJson::Float(1.0)), "1.0");
    assert_eq!(json(&ObservationJson::Float(-0.0)), "-0.0");
    assert_eq!(json(&ObservationJson::Float(1e300)), "1e300");
}

#[test]
fn json_writes_integers_beyond_63_bits_as_floats() {
    let limit = 1i128 << 63;
    assert_eq!(
        json(&ObservationJson::Integer(limit - 1)),
        "9223372036854775807"
    );
    assert_eq!(
        json(&ObservationJson::Integer(-limit + 1)),
        "-9223372036854775807"
    );
    assert_eq!(
        json(&ObservationJson::Integer(limit)),
        "9.223372036854776e18"
    );
    assert_eq!(
        json(&ObservationJson::Integer(-limit)),
        "-9.223372036854776e18"
    );
}

#[test]
fn json_writes_non_finite_floats_as_strings() {
    assert_eq!(json(&ObservationJson::Float(f64::NAN)), r#""NaN""#);
    assert_eq!(json(&ObservationJson::Float(f64::INFINITY)), r#""inf""#);
    assert_eq!(
        json(&ObservationJson::Float(f64::NEG_INFINITY)),
        r#""-inf""#
    );
}

#[test]
fn json_writes_arrays_and_objects_in_order() {
    let value = ObservationJson::Object(vec![
        ("b".to_string(), ObservationJson::Array(vec![])),
        (
            "a".to_string(),
            ObservationJson::Array(vec![ObservationJson::Integer(1), ObservationJson::Null]),
        ),
    ]);
    assert_eq!(json(&value), r#"{"b":[],"a":[1,null]}"#);
}

#[test]
fn object_keys_are_strings_or_json_text() {
    assert_eq!(ObservationJson::String("k".to_string()).into_key(), "k");
    assert_eq!(ObservationJson::Integer(5).into_key(), "5");
    assert_eq!(
        ObservationJson::Array(vec![ObservationJson::Bool(false)]).into_key(),
        "[false]"
    );
}
