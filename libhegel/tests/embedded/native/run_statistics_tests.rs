use super::*;
use alloc::string::ToString;
use alloc::vec;

fn event(label: &str) -> (String, Option<f64>) {
    (label.to_string(), None)
}

fn value(label: &str, v: f64) -> (String, Option<f64>) {
    (label.to_string(), Some(v))
}

#[test]
fn no_events_renders_a_pointer_at_the_recording_api() {
    let mut stats = RunStatistics::default();
    stats.record_events(&[]);
    stats.record_events(&[]);
    let lines = stats.event_lines(false);
    assert_eq!(lines.len(), 1);
    assert!(lines[0].contains("over 2 test cases"));
    assert!(lines[0].contains("no events were recorded"));
}

#[test]
fn bare_events_report_the_fraction_of_cases_deduplicated_within_a_case() {
    let mut stats = RunStatistics::default();
    stats.record_events(&[event("hit"), event("hit"), event("other")]);
    stats.record_events(&[event("hit")]);
    stats.record_events(&[]);
    stats.record_events(&[]);
    let lines = stats.event_lines(false);
    assert_eq!(lines[0], "Statistics (over 4 test cases):");
    assert_eq!(lines[1], "  * hit: 50.0% of test cases");
    assert_eq!(lines[2], "  * other: 25.0% of test cases");
}

#[test]
fn numeric_observations_report_a_distribution_summary() {
    let mut stats = RunStatistics::default();
    stats.record_events(&[value("size", 1.0), value("size", 3.0)]);
    stats.record_events(&[value("size", 2.0), value("size", 10.0)]);
    let lines = stats.event_lines(false);
    assert_eq!(lines.len(), 2);
    assert_eq!(
        lines[1],
        "  * size: count 4, min 1, median 2.5, mean 4.00, p90 10, max 10"
    );
}

#[test]
fn odd_count_median_is_the_middle_observation() {
    let mut stats = RunStatistics::default();
    stats.record_events(&[value("n", 5.0), value("n", 1.0), value("n", 2.0)]);
    let lines = stats.event_lines(false);
    assert_eq!(
        lines[1],
        "  * n: count 3, min 1, median 2, mean 2.67, p90 5, max 5"
    );
}

#[test]
fn bare_and_numeric_events_render_in_label_order() {
    let mut stats = RunStatistics::default();
    stats.record_events(&[value("a-value", 7.0), event("z-event"), event("a-event")]);
    let lines = stats.event_lines(false);
    assert_eq!(
        lines,
        vec![
            "Statistics (over 1 test cases):".to_string(),
            "  * a-event: 100.0% of test cases".to_string(),
            "  * z-event: 100.0% of test cases".to_string(),
            "  * a-value: count 1, min 7, median 7, mean 7.00, p90 7, max 7".to_string(),
        ]
    );
}

#[test]
fn p90_is_the_nearest_rank_below_an_outlying_maximum() {
    let mut stats = RunStatistics::default();
    let observations: Vec<(String, Option<f64>)> = (1..=9)
        .map(|n| value("n", n as f64))
        .chain([value("n", 100.0)])
        .collect();
    stats.record_events(&observations);
    let lines = stats.event_lines(false);
    assert_eq!(
        lines[1],
        "  * n: count 10, min 1, median 5.5, mean 14.50, p90 9, max 100"
    );
}

#[test]
fn measurement_replays_render_one_statistics_line() {
    let mut stats = RunStatistics::default();
    stats.record_measurement(true);
    stats.record_measurement(false);
    stats.record_measurement(true);
    let lines = stats.event_lines(true);
    assert_eq!(
        lines.last().unwrap(),
        "  * nondeterministic handling: measurement replays 3, failing 2"
    );
    stats.record_events(&[value("n", 1.0)]);
    let lines = stats.event_lines(true);
    assert_eq!(
        lines.last().unwrap(),
        "  * nondeterministic handling: measurement replays 3, failing 2"
    );
}

#[test]
fn a_run_without_measurement_replays_renders_no_measurement_line() {
    let stats = RunStatistics::default();
    assert!(
        !stats
            .event_lines(true)
            .iter()
            .any(|l| l.contains("measurement"))
    );
}

#[test]
fn report_groups_phase_outcomes_and_counts_each_event_once_per_case() {
    let start = crate::sys::Instant::now().unwrap();
    let at = |millis| Some(start + core::time::Duration::from_millis(millis));
    let mut stats = RunStatistics::new(Some(Phase::Reuse), at(0));
    let targets = HashMap::default();
    stats.record_draw_time(0.002);
    stats.record(
        Status::Interesting,
        Some("first"),
        0.003,
        Some(&[]),
        &targets,
    );
    stats.enter(Some(Phase::Generate), at(250));
    let events = [("seen".into(), None), ("seen".into(), None)];
    stats.record_draw_time(0.);
    stats.record(Status::Invalid, None, 0.0001, Some(&events), &targets);
    stats.record_draw_time(0.);
    stats.record(
        Status::Interesting,
        Some("second"),
        0.009,
        Some(&events),
        &targets,
    );
    stats.enter(Some(Phase::Target), at(1000));
    stats.record_draw_time(0.);
    stats.record(
        Status::Interesting,
        Some("third"),
        0.009,
        Some(&[]),
        &targets,
    );
    stats.enter(Some(Phase::Shrink), at(2000));
    stats.record_draw_time(0.);
    stats.record(
        Status::Interesting,
        Some("third"),
        0.001,
        Some(&[]),
        &targets,
    );
    stats.shrinks = 1;
    stats.enter(None, at(2500));
    stats.record_draw_time(1.);
    stats.record(Status::Valid, None, 1., Some(&[]), &targets);
    assert_eq!(
        stats.describe(None, at(3250)),
        r#"Statistics (over 2 test cases):
  * seen: 50.0% of test cases
  - during reuse phase (0.2500 seconds):
    - Typical runtimes: ~ 3ms, of which ~ 2ms in data generation
    - 0 passing, 1 failing, and 0 invalid test cases
    - Found 1 distinct error in this phase

  - during generate phase (1.7500 seconds):
    - Typical runtimes: ~ 0-9 ms, of which < 1ms in data generation
    - 0 passing, 2 failing, and 1 invalid test cases
    - Found 2 more distinct errors in this phase

  - during shrink phase (0.5000 seconds):
    - Typical runtimes: ~ 1ms, of which < 1ms in data generation
    - 0 passing, 1 failing, and 0 invalid test cases
    - Tried 1 shrinks of which 1 were successful

  - Stopped because nothing left to do"#
    );
}

#[test]
fn typical_runtimes_exclude_the_slowest_and_fastest_five_percent() {
    let mut stats = RunStatistics::new(Some(Phase::Generate), None);
    for n in (0..=20).rev() {
        stats.record_draw_time(0.);
        stats.record(
            Status::Valid,
            None,
            n as f64 / 1000.,
            Some(&[]),
            &HashMap::default(),
        );
    }
    assert_eq!(
        stats.describe(None, None),
        r#"Statistics (over 21 test cases): no events were recorded; record them with tc.event(..) or tc.event_value(..)
  - during generate phase (0.0000 seconds):
    - Typical runtimes: ~ 1-19 ms, of which < 1ms in data generation
    - 21 passing, 0 failing, and 0 invalid test cases

  - Stopped because nothing left to do"#
    );
}

#[test]
fn target_report_uses_the_highest_valid_score_and_quotes_labels() {
    let mut stats = RunStatistics::new(Some(Phase::Generate), None);
    let mut targets = HashMap::default();
    for (status, value) in [
        (Status::Valid, -1.0),
        (Status::Interesting, 0.000012345678),
        (Status::Valid, 0.00001),
        (Status::Invalid, 123456.),
    ] {
        targets.insert("a'b".into(), value);
        stats.record_draw_time(0.);
        stats.record(status, None, 0., Some(&[]), &targets);
    }
    assert_eq!(
        stats.describe(None, None),
        r#"Statistics (over 3 test cases): no events were recorded; record them with tc.event(..) or tc.event_value(..)
  - during generate phase (0.0000 seconds):
    - Typical runtimes: < 1ms, of which < 1ms in data generation
    - 2 passing, 1 failing, and 1 invalid test cases

  - Highest target score: 0.000012345678  (label="a'b")
  - Stopped because nothing left to do"#
    );
}

#[test]
fn report_orders_multiple_targets_and_reports_the_shrink_limit() {
    let mut stats = RunStatistics::new(Some(Phase::Shrink), None);
    let mut targets = HashMap::default();
    targets.insert("a'\"\\\n\r\t\u{7f}".into(), 123456.);
    targets.insert("zero".into(), -0.);
    targets.insert("also zero".into(), 0.);
    stats.record_draw_time(0.);
    stats.record(Status::Valid, None, 0., Some(&[]), &targets);
    stats.shrinker_finished(0, 0);
    assert_eq!(
        stats.describe(None, None),
        r#"Statistics (over 0 test cases): no events were recorded; record them with tc.event(..) or tc.event_value(..)
  - during shrink phase (0.0000 seconds):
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
fn measurement_during_targeting_does_not_dilute_event_percentages() {
    let mut stats = RunStatistics::new(Some(Phase::Target), None);
    stats.record(
        Status::Valid,
        None,
        0.,
        Some(&[event("seen")]),
        &HashMap::default(),
    );
    stats.record(Status::Valid, None, 0., None, &HashMap::default());
    assert_eq!(
        stats.event_lines(false)[1],
        "  * seen: 100.0% of test cases"
    );
}

#[test]
fn partial_target_and_generate_timings_are_not_reported() {
    let mut stats = RunStatistics::new(Some(Phase::Generate), None);
    stats.record_draw_time(0.002);
    stats.record(Status::Valid, None, 0.003, Some(&[]), &HashMap::default());
    stats.enter(Some(Phase::Target), None);
    stats.record(Status::Valid, None, 0.004, Some(&[]), &HashMap::default());
    let report = stats.describe(None, None);
    assert!(report.contains("2 passing"));
    assert!(report.contains("Typical runtimes: ~ 3-4 ms"));
    assert!(!report.contains("in data generation"));
}
