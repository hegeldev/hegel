use super::statistics::Statistics;
use super::*;
use crate::native::HashMap;
use crate::native::core::choices::{BooleanChoice, IntegerChoice};
use crate::native::core::{BytesChoice, FloatChoice, RealizedStream, StringChoice};
use crate::native::intervalsets::IntervalSet;
use alloc::{sync::Arc, vec};

#[test]
fn choice_nodes_preserve_values_constraints_and_spans() {
    let nan = f64::from_bits(0xfff8_0000_0000_1234);
    let string_constraint = StringChoice {
        intervals: Arc::new(IntervalSet::new(vec![(0, 0x10ffff)]).unwrap()),
        min_size: 1,
        max_size: 3,
        constraint: None,
    };
    let span = Span {
        start: 0,
        end: 1,
        label: u64::MAX,
        depth: 0,
        parent: None,
        discarded: true,
    };
    let nodes = vec![
        ChoiceNode::integer(
            IntegerChoice::new(i64::MIN, u64::MAX, 0),
            BigInt::from(u64::MAX),
            false,
        ),
        ChoiceNode::float(
            FloatChoice {
                min_value: f64::NEG_INFINITY,
                max_value: 1.0,
                allow_nan: true,
                allow_infinity: true,
                smallest_nonzero_magnitude: f64::from_bits(1),
            },
            nan,
            true,
        ),
        ChoiceNode::bytes(
            BytesChoice {
                min_size: 0,
                max_size: 16,
            },
            vec![0, 255],
            false,
        ),
        ChoiceNode::string(string_constraint.clone(), vec![0x1f431], false),
        ChoiceNode::string(string_constraint, vec![0xd800], false),
        ChoiceNode::clone_stream(
            Arc::new(RealizedStream::new(
                vec![ChoiceNode::boolean(BooleanChoice { p: 0.25 }, false, true)],
                vec![span],
            )),
            false,
        ),
    ];
    let rows: Vec<Value> =
        serde_json::from_slice(&serde_json::to_vec(&nodes_json(&nodes)).unwrap()).unwrap();
    assert_eq!(
        rows[0],
        json!({
            "type": "integer",
            "value": ["integer", "18446744073709551615"],
            "was_forced": false,
            "constraints": {
                "min_value": ["integer", "-9223372036854775808"],
                "max_value": ["integer", "18446744073709551615"],
                "shrink_towards": 0,
                "weights": null
            }
        })
    );
    assert_eq!(rows[1]["value"], json!(["float", nan.to_bits()]));
    assert_eq!(rows[1]["was_forced"], true);
    assert_eq!(rows[2]["value"], json!(["bytes", "AP8="]));
    assert_eq!(rows[3]["value"], "🐱");
    assert_eq!(rows[4]["value"], json!(["codepoints", [0xd800]]));
    assert_eq!(
        rows[5]["value"][0],
        json!({"type":"boolean","value":false,"constraints":{"p":0.25},"was_forced":true})
    );
    assert_eq!(
        rows[5]["constraints"]["spans"],
        json!([["18446744073709551615", 0, 1, true]])
    );
}

#[test]
fn floating_point_choices_round_trip_through_serialized_records() {
    let constraint = FloatChoice {
        min_value: f64::NEG_INFINITY,
        max_value: f64::INFINITY,
        allow_nan: true,
        allow_infinity: true,
        smallest_nonzero_magnitude: f64::from_bits(1),
    };
    for value in [
        0.0,
        -0.0,
        f64::from_bits(1),
        51.248178375505404,
        f64::MAX,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
        f64::from_bits(0x7ff0000000000001),
    ] {
        let node = ChoiceNode::float(constraint.clone(), value, false);
        let encoded = serde_json::to_vec(&node_json(&node)).unwrap();
        let row: Value = serde_json::from_slice(&encoded).unwrap();
        let decoded = if value.is_finite() {
            row["value"].as_f64().unwrap()
        } else {
            assert_eq!(row["value"][0], "float");
            f64::from_bits(row["value"][1].as_u64().unwrap())
        };
        assert_eq!(decoded.to_bits(), value.to_bits());
    }
}

#[test]
fn report_groups_phase_outcomes_and_counts_each_event_once_per_case() {
    let start = crate::sys::Instant::now().unwrap();
    let at = |millis| Some(start + core::time::Duration::from_millis(millis));
    let mut stats = Statistics::new(Some(Phase::Reuse), at(0));
    let targets = HashMap::default();
    stats.record(
        Status::Interesting,
        Some("first"),
        0.003,
        0.002,
        &[],
        &targets,
    );
    stats.enter(Some(Phase::Generate), at(250));
    let events = [("seen".into(), None), ("seen".into(), None)];
    stats.record(Status::Invalid, None, 0.0001, 0., &events, &targets);
    stats.record(
        Status::Interesting,
        Some("second"),
        0.009,
        0.,
        &[],
        &targets,
    );
    stats.enter(Some(Phase::Target), at(1000));
    stats.record(Status::Interesting, Some("third"), 0.009, 0., &[], &targets);
    stats.enter(Some(Phase::Shrink), at(2000));
    stats.record(Status::Interesting, Some("third"), 0.001, 0., &[], &targets);
    stats.shrinks = 1;
    stats.enter(None, at(2500));
    stats.record(Status::Valid, None, 1., 1., &[], &targets);
    assert_eq!(
        stats.describe(None, at(3250)),
        r#"  - during reuse phase (0.2500 seconds):
    - Typical runtimes: ~ 3ms, of which ~ 2ms in data generation
    - 0 passing, 1 failing, and 0 invalid test cases
    - Found 1 distinct error in this phase

  - during generate phase (1.7500 seconds):
    - Typical runtimes: ~ 0-9 ms, of which < 1ms in data generation
    - 0 passing, 2 failing, and 1 invalid test cases
    - Found 2 more distinct errors in this phase
    - Events:
      * 33.33%, seen

  - during shrink phase (0.5000 seconds):
    - Typical runtimes: ~ 1ms, of which < 1ms in data generation
    - 0 passing, 1 failing, and 0 invalid test cases
    - Tried 1 shrinks of which 1 were successful

  - Stopped because nothing left to do"#
    );
}

#[test]
fn typical_runtimes_exclude_the_slowest_and_fastest_five_percent() {
    let mut stats = Statistics::new(Some(Phase::Generate), None);
    for n in (0..=20).rev() {
        stats.record(
            Status::Valid,
            None,
            n as f64 / 1000.,
            0.,
            &[],
            &HashMap::default(),
        );
    }
    assert_eq!(
        stats.describe(None, None),
        r#"  - during generate phase (0.0000 seconds):
    - Typical runtimes: ~ 1-19 ms, of which < 1ms in data generation
    - 21 passing, 0 failing, and 0 invalid test cases

  - Stopped because nothing left to do"#
    );
}

#[test]
fn target_report_uses_the_highest_valid_score_and_quotes_labels() {
    let mut stats = Statistics::new(Some(Phase::Generate), None);
    let mut targets = HashMap::default();
    for (status, value) in [
        (Status::Valid, -1.0),
        (Status::Interesting, 0.000012345678),
        (Status::Valid, 0.00001),
        (Status::Invalid, 123456.),
    ] {
        targets.insert("a'b".into(), value);
        stats.record(status, None, 0., 0., &[], &targets);
    }
    assert_eq!(
        stats.describe(None, None),
        r#"  - during generate phase (0.0000 seconds):
    - Typical runtimes: < 1ms, of which < 1ms in data generation
    - 2 passing, 1 failing, and 1 invalid test cases

  - Highest target score: 0.000012345678  (label="a'b")
  - Stopped because nothing left to do"#
    );
}

#[test]
fn report_orders_multiple_targets_and_reports_the_shrink_limit() {
    let mut stats = Statistics::new(Some(Phase::Shrink), None);
    let mut targets = HashMap::default();
    targets.insert("a'\"\\\n\r\t\u{7f}".into(), 123456.);
    targets.insert("zero".into(), -0.);
    targets.insert("also zero".into(), 0.);
    stats.record(Status::Valid, None, 0., 0., &[], &targets);
    stats.shrinker_finished(0, 0);
    assert_eq!(
        stats.describe(None, None),
        r#"  - during shrink phase (0.0000 seconds):
    - Typical runtimes: < 1ms, of which < 1ms in data generation
    - 1 passing, 0 failing, and 0 invalid test cases
    - Tried 1 shrinks of which 0 were successful

  - Highest target scores:
                   0  (label="also zero")
                  -0  (label="zero")
              123456  (label="a'\"\\\n\r\t\u{7f}")
  - Stopped because shrunk test case 0 times"#
    );
}

#[test]
fn generate_and_target_cases_are_recorded_by_default() {
    let observations = ObservabilityConfig::new(&crate::HegelSettings::from_settings(
        crate::settings::Settings::base(false),
    ));
    for phase in [
        None,
        Some(Phase::Explicit),
        Some(Phase::Reuse),
        Some(Phase::Generate),
        Some(Phase::Target),
        Some(Phase::Shrink),
    ] {
        let recorded =
            TestCaseObservation::new(phase, &observations, Arc::new(CaseExchange::new()))
                .should_record;
        assert_eq!(
            recorded,
            matches!(phase, Some(Phase::Generate | Phase::Target)),
            "{phase:?}"
        );
    }
}

#[test]
fn a_test_without_a_class_is_named_by_its_function() {
    let mut settings = crate::HegelSettings::from_settings(crate::settings::Settings::base(false));
    settings.test_location = Some(crate::antithesis::TestLocation {
        function: "standalone".into(),
        class: String::new(),
        file: "test.rs".into(),
        begin_line: 1,
    });
    assert_eq!(ObservabilityConfig::new(&settings).property(), "standalone");
}
