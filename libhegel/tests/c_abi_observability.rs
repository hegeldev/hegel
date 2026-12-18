mod common;

use common::{Printed, complete_case, make_settings_no_db, next_case, ok, start};
use hegel_c::hegel_phase_t::*;
use hegel_c::hegel_result_t::*;
use hegel_c::hegel_status_t::*;
use hegel_c::*;
use serde_json::{Value, json};
use std::ptr;

fn normalize_wall_clock(report: &str) -> String {
    let seconds = regex::Regex::new(r"\([0-9]+\.[0-9]{4} seconds\)").unwrap();
    let typical =
        regex::Regex::new(r"Typical runtimes: (?:< 1ms|~ [0-9]+ms|~ [0-9]+-[0-9]+ ms)").unwrap();
    let report = seconds.replace_all(report, "([elapsed] seconds)");
    typical
        .replace_all(&report, "Typical runtimes: [runtime]")
        .into_owned()
}

fn records(status: hegel_status_t, collect: bool) -> Vec<Value> {
    records_for("property", status, collect)
}

fn records_for(property: &str, status: hegel_status_t, collect: bool) -> Vec<Value> {
    records_observing(property, status, collect, None)
}

fn records_observing(
    property: &str,
    status: hegel_status_t,
    collect: bool,
    phases: Option<u32>,
) -> Vec<Value> {
    unsafe {
        let ctx = hegel_context_new();
        let s = make_settings_no_db(ctx);
        if let Some(phases) = phases {
            ok(hegel_settings_set_observability_phases(ctx, s, phases));
        }
        ok(hegel_settings_set_test_location(
            ctx,
            s,
            "observe.rs".into(),
            10,
            "suite".into(),
            property.into(),
        ));
        ok(hegel_settings_set_test_cases(ctx, s, 5));
        ok(hegel_settings_set_seed(ctx, s, 1, true));
        let run = start(ctx, s);
        let printed = Printed::default();
        let (callback, data) = printed.sink();
        assert_eq!(
            hegel_run_set_observability_callback(ctx, ptr::null_mut(), callback, data),
            HEGEL_E_INVALID_HANDLE
        );
        ok(hegel_run_set_observability_callback(
            ctx, run, callback, data,
        ));
        if !collect {
            ok(hegel_run_set_observability_callback(
                ctx,
                run,
                None,
                ptr::null_mut(),
            ));
        }
        assert_eq!(
            hegel_test_case_set_observation_data(ctx, ptr::null_mut(), "{}".into()),
            HEGEL_E_INVALID_HANDLE
        );
        assert_eq!(
            hegel_test_case_set_observation_metadata(ctx, ptr::null_mut(), "{}".into()),
            HEGEL_E_INVALID_HANDLE
        );
        let mut cases = 0;
        loop {
            let tc = next_case(ctx, run);
            if tc.is_null() {
                break;
            }
            assert_eq!(
                hegel_run_set_observability_callback(ctx, run, None, ptr::null_mut()),
                HEGEL_E_INVALID_ARG
            );
            let mut outstanding = ptr::null_mut();
            assert_eq!(
                hegel_next_test_case(ctx, run, &mut outstanding),
                HEGEL_E_NOT_COMPLETE
            );
            let inputs = json!({"generate:x":51.248178375505404, "Draw 1":-0.0, "sequence":cases})
                .to_string();
            let arguments = inputs.as_str().into();
            ok(hegel_test_case_set_observation_data(ctx, tc, "{}".into()));
            ok(hegel_test_case_set_observation_data(ctx, tc, arguments));
            let mut observed = false;
            ok(hegel_test_case_wants_observation(ctx, tc, &mut observed));
            if collect && cases == 0 && phases != Some(0) {
                assert!(observed);
                assert_eq!(
                    hegel_test_case_set_observation_data(ctx, tc, "[]".into()),
                    HEGEL_E_INVALID_ARG
                );
            }
            let metadata = json!({
                "sys.argv": ["workload", "--profile", "team α", "", "--seed=1", "--seed=1"],
                "timing": {"overall:gc": 0.002, "generate:x": 0.003},
                "representation": "property(x=51.248178375505404)\nDraw 1: -0.0",
                "predicates": {"assume(x)": {"satisfied": 1, "unsatisfied": 0}},
                "backend": {"id": 42},
                "imported_at": 1.25,
                "status_reason_location": "example:42",
            })
            .to_string();
            ok(hegel_test_case_set_observation_metadata(
                ctx,
                tc,
                metadata.as_str().into(),
            ));
            if collect && observed {
                for invalid in [
                    "[]",
                    r#"{"sys.argv":"--profile team"}"#,
                    r#"{"sys.argv":[1]}"#,
                    r#"{"timing":{"execute:test":-1.0}}"#,
                ] {
                    assert_eq!(
                        hegel_test_case_set_observation_metadata(ctx, tc, invalid.into()),
                        HEGEL_E_INVALID_ARG
                    );
                }
            }
            let mut boolean = false;
            let draw = hegel_generate_boolean(ctx, tc, 0.5, false, false, &mut boolean);
            let outcome = if draw == HEGEL_OK {
                status
            } else {
                HEGEL_STATUS_OVERRUN
            };
            if draw == HEGEL_OK {
                ok(hegel_event(ctx, tc, "a\"b".into()));
                ok(hegel_event_value(ctx, tc, 2.5, "score".into()));
                ok(hegel_target(ctx, tc, -1.0, "".into()));
                ok(hegel_target(ctx, tc, 4.0, "length".into()));
                ok(hegel_note(ctx, tc, "line one\nline two".into()));
                ok(hegel_note(ctx, tc, "last note".into()));
            }
            if matches!(outcome, HEGEL_STATUS_INTERESTING) {
                ok(hegel_mark_complete(
                    ctx,
                    tc,
                    outcome as u32,
                    &"bug".into(),
                    &"failure".into(),
                    &"trace\nback".into(),
                ));
            } else {
                ok(hegel_mark_complete(
                    ctx,
                    tc,
                    outcome as u32,
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                ));
            }
            cases += 1;
            ok(hegel_test_case_free(ctx, tc));
        }
        assert!(next_case(ctx, run).is_null());
        ok(hegel_run_free(ctx, run));
        ok(hegel_settings_free(ctx, s));
        ok(hegel_context_free(ctx));
        let rows: Vec<Value> = printed
            .take()
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        let generated: Vec<&str> = rows
            .iter()
            .filter_map(|r| r["how_generated"].as_str())
            .collect();
        let count = |how: &str| generated.iter().filter(|&&h| h == how).count();
        if !collect {
            assert!(rows.is_empty());
        } else if matches!(status, HEGEL_STATUS_INTERESTING) {
            assert_eq!(
                count("during generate phase"),
                usize::from(phases.is_none_or(|mask| mask & HEGEL_PHASE_GENERATE as u32 != 0))
            );
            assert_eq!(count("minimal failing test case"), 1);
            assert_eq!(generated.last(), Some(&"minimal failing test case"));
            assert!(generated.len() < cases);
        } else {
            assert_eq!(rows.len(), cases + 1);
        }
        rows
    }
}

#[test]
fn observations_include_notes_features_status_and_run_statistics() {
    for (status, name, reason) in [
        (HEGEL_STATUS_VALID, "passed", ""),
        (HEGEL_STATUS_INVALID, "gave_up", ""),
        (
            HEGEL_STATUS_OVERRUN,
            "gave_up",
            "exceeded maximum test case size",
        ),
        (HEGEL_STATUS_INTERESTING, "failed", "bug"),
    ] {
        let rows = records(status, true);
        let infos: Vec<_> = rows.iter().filter(|r| r["type"] == "info").collect();
        assert_eq!(infos.len(), 1);
        let info = infos[0];
        assert_eq!(rows.last(), Some(info));
        let cases: Vec<_> = rows.iter().filter(|r| r["type"] == "test_case").collect();
        assert!(!cases.is_empty());
        assert_eq!(info["title"], "Hegel Statistics");
        assert!(cases.iter().any(|r| r["status"] == name));
        for row in &cases {
            assert_eq!(
                row["arguments"]["x"].as_f64().unwrap().to_bits(),
                51.248178375505404_f64.to_bits()
            );
            assert_eq!(
                row["arguments"]["Draw 1"].as_f64().unwrap().to_bits(),
                (-0.0_f64).to_bits()
            );
            assert_eq!(row["coverage"], Value::Null);
            assert_eq!(
                row["metadata"]["sys.argv"],
                json!([
                    "workload",
                    "--profile",
                    "team α",
                    "",
                    "--seed=1",
                    "--seed=1"
                ])
            );
            assert_eq!(row["metadata"]["imported_at"], 1.25);
            assert_eq!(row["metadata"]["status_reason_location"], "example:42");
            let timing = row["timing"].as_object().unwrap();
            let phase = row["metadata"]["phase"].as_str();
            if phase != Some("shrink") {
                assert_eq!(timing["overall:gc"], 0.002);
                assert_eq!(timing["generate:x"], 0.003);
                assert!(timing["execute:test"].as_f64().unwrap() >= 0.0);
            } else {
                assert_eq!(timing.len(), 1);
                assert!(timing["shrink"].as_f64().unwrap() >= 0.0);
            }
            assert_eq!(row["metadata"]["predicates"]["assume(x)"]["satisfied"], 1);
            assert_eq!(row["metadata"]["backend"]["id"], 42);
            assert_eq!(row["property"], "suite::property");
            assert_eq!(row["run_start"], info["run_start"]);
            assert!(row["run_start"].as_f64().unwrap() > 0.0);
            if row["features"]["score"].is_null() {
                assert_eq!(row["status"], "gave_up");
                continue;
            }
            assert_eq!(row["status"], name);
            assert_eq!(row["status_reason"], reason);
            assert_eq!(
                row["features"],
                json!({"a\"b":"","score":2.5,"target":-1.0,"target:length":4.0})
            );
            assert_eq!(
                row["metadata"]["notes"],
                json!(["line one\nline two", "last note"])
            );
            assert_eq!(
                row["representation"],
                "property(x=51.248178375505404)\nDraw 1: -0.0"
            );
            if matches!(status, HEGEL_STATUS_INTERESTING) {
                assert_eq!(row["metadata"]["traceback"], "trace\nback");
                assert!(row["metadata"]["reproduction_blob"].is_string());
            } else {
                assert_eq!(row["metadata"].get("reproduction_blob"), Some(&Value::Null));
                assert_eq!(row["metadata"].get("traceback"), Some(&Value::Null));
            }
        }
        let expected = match status {
            HEGEL_STATUS_VALID => {
                r#"Statistics (over 5 test cases):
  * a"b: 100.0% of test cases
  * score: count 5, min 2.5, median 2.5, mean 2.50, p90 2.5, max 2.5
  - during generate phase ([elapsed] seconds):
    - Typical runtimes: [runtime], of which ~ 3ms in data generation
    - 5 passing, 0 failing, and 0 invalid test cases

  - Highest target scores:
                  -1  (label="")
                   4  (label="length")
  - Stopped because settings.test_cases=5"#
            }
            HEGEL_STATUS_INVALID => {
                r#"Statistics (over 0 test cases): no events were recorded; record them with tc.event(..) or tc.event_value(..)
  - during generate phase ([elapsed] seconds):
    - Typical runtimes: [runtime], of which ~ 3ms in data generation
    - 0 passing, 0 failing, and 50 invalid test cases

  - Stopped because FailedHealthCheck: FilterTooMuch — it looks like this test is filtering out too many inputs. 50 inputs were rejected by assume() or a filter while only 0 valid inputs were generated. If this is expected, suppress the FilterTooMuch health check with the suppress_health_check setting."#
            }
            HEGEL_STATUS_OVERRUN => {
                r#"Statistics (over 0 test cases): no events were recorded; record them with tc.event(..) or tc.event_value(..)
  - during generate phase ([elapsed] seconds):
    - Typical runtimes: [runtime], of which ~ 3ms in data generation
    - 0 passing, 0 failing, and 1 invalid test cases

  - Stopped because FailedHealthCheck: LargeInitialTestCase — the smallest natural input for this test is very large, which makes it hard to generate and shrink good inputs. Consider reducing the amount of data generated, or introducing small alternatives (e.g. a one_of with an empty option). If this is expected, suppress the LargeInitialTestCase health check with the suppress_health_check setting."#
            }
            HEGEL_STATUS_INTERESTING => {
                r#"Statistics (over 1 test cases):
  * a"b: 100.0% of test cases
  * score: count 1, min 2.5, median 2.5, mean 2.50, p90 2.5, max 2.5
  - during generate phase ([elapsed] seconds):
    - Typical runtimes: [runtime], of which ~ 3ms in data generation
    - 0 passing, 1 failing, and 0 invalid test cases
    - Found 1 distinct error in this phase

  - during shrink phase ([elapsed] seconds):
    - Typical runtimes: [runtime]
    - 0 passing, 1 failing, and 0 invalid test cases
    - Tried 1 shrinks of which 0 were successful

  - Highest target scores:
                  -1  (label="")
                   4  (label="length")
  - Stopped because nothing left to do"#
            }
        };
        assert_eq!(
            normalize_wall_clock(info["content"].as_str().unwrap()),
            expected
        );
    }
}

fn observations_after_failure_stops_reproducing(
    mut failures: usize,
    strictness: hegel_nondeterminism_strictness_t,
) -> Vec<Value> {
    unsafe {
        let ctx = hegel_context_new();
        let settings = make_settings_no_db(ctx);
        ok(hegel_settings_set_test_cases(ctx, settings, 1));
        ok(hegel_settings_set_phases(
            ctx,
            settings,
            hegel_phase_t::HEGEL_PHASE_GENERATE as u32,
        ));
        ok(hegel_settings_set_stop_on_first_failure(
            ctx, settings, false,
        ));
        ok(hegel_settings_set_nondeterminism_strictness(
            ctx,
            settings,
            strictness as u32,
        ));
        let printed = Printed::default();
        let run = start(ctx, settings);
        let (callback, data) = printed.sink();
        ok(hegel_run_set_observability_callback(
            ctx, run, callback, data,
        ));
        loop {
            let tc = next_case(ctx, run);
            if tc.is_null() {
                break;
            }
            ok(hegel_test_case_set_observation_metadata(
                ctx,
                tc,
                r#"{"timing":{"generate:x":0.0}}"#.into(),
            ));
            let mut value = false;
            ok(hegel_generate_boolean(
                ctx, tc, 0.5, false, false, &mut value,
            ));
            let status = if failures > 0 {
                failures -= 1;
                HEGEL_STATUS_INTERESTING
            } else {
                HEGEL_STATUS_VALID
            };
            ok(common::complete_case(ctx, tc, status as u32, &"bug".into()));
            ok(hegel_test_case_free(ctx, tc));
        }
        ok(hegel_run_free(ctx, run));
        ok(hegel_settings_free(ctx, settings));
        ok(hegel_context_free(ctx));
        printed
            .take()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }
}

#[test]
fn nondeterministic_confirmation_replays_are_not_observed() {
    let rows = observations_after_failure_stops_reproducing(
        1,
        hegel_nondeterminism_strictness_t::HEGEL_NONDETERMINISM_QUIET,
    );
    assert_eq!(rows[0]["metadata"]["phase"], "generate");
    assert_eq!(rows[0]["status"], "failed");
    assert!(
        rows[1..]
            .iter()
            .all(|row| row["metadata"]["phase"] != "confirmation")
    );
}

#[test]
fn statistics_omit_replays_and_report_the_flaky_verdict() {
    let rows = observations_after_failure_stops_reproducing(
        5,
        hegel_nondeterminism_strictness_t::HEGEL_NONDETERMINISM_ERROR,
    );
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["metadata"]["phase"], "generate");
    let row = rows.last().unwrap();
    assert_eq!(row["type"], "info");
    assert_eq!(
        normalize_wall_clock(row["content"].as_str().unwrap()),
        r#"Statistics (over 1 test cases): no events were recorded; record them with tc.event(..) or tc.event_value(..)
  - during generate phase ([elapsed] seconds):
    - Typical runtimes: [runtime], of which < 1ms in data generation
    - 0 passing, 1 failing, and 0 invalid test cases
    - Found 1 distinct error in this phase

  - Stopped because test was flaky"#
    );
}

#[test]
fn rejected_cases_report_the_supplied_reason_or_the_rejection_event() {
    unsafe {
        let ctx = hegel_context_new();
        let settings = make_settings_no_db(ctx);
        for (metadata, event, expected) in [
            (
                r#"{"status_reason":"discarded by caller"}"#,
                Some(4.5),
                "discarded by caller",
            ),
            ("{}", Some(4.5), "4.5"),
            ("{}", None, ""),
        ] {
            let run = start(ctx, settings);
            let printed = Printed::default();
            let (callback, data) = printed.sink();
            ok(hegel_run_set_observability_callback(
                ctx, run, callback, data,
            ));
            let tc = next_case(ctx, run);
            ok(hegel_test_case_set_observation_metadata(
                ctx,
                tc,
                metadata.into(),
            ));
            if let Some(value) = event {
                ok(hegel_event_value(ctx, tc, value, "gave up because".into()));
            } else {
                ok(hegel_event(ctx, tc, "gave up because".into()));
            }
            ok(hegel_mark_complete(
                ctx,
                tc,
                HEGEL_STATUS_INVALID as u32,
                ptr::null(),
                ptr::null(),
                ptr::null(),
            ));
            ok(hegel_test_case_free(ctx, tc));
            ok(hegel_run_free(ctx, run));
            let row: Value = serde_json::from_str(&printed.take()).unwrap();
            assert_eq!(row["status_reason"], expected);
            assert_eq!(
                row["features"].get("gave up because").is_some(),
                metadata != "{}"
            );
        }
        ok(hegel_settings_free(ctx, settings));
        ok(hegel_context_free(ctx));
    }
}

#[test]
fn independent_callbacks_on_concurrent_runs() {
    std::thread::scope(|scope| {
        for property in ["left", "right"] {
            scope.spawn(move || {
                let rows = records_for(property, HEGEL_STATUS_VALID, true);
                assert!(
                    rows.iter()
                        .all(|r| r["property"] == format!("suite::{property}"))
                );
            });
        }
        scope.spawn(|| records(HEGEL_STATUS_VALID, false));
    });
}

#[test]
fn missing_draw_time_is_distinct_from_zero() {
    unsafe {
        for (metadata, timed) in [
            (None, false),
            (Some(r#"{"timing":{"execute:test":1}}"#), false),
            (Some(r#"{"timing":{"generate:x":0}}"#), true),
        ] {
            let ctx = hegel_context_new();
            let settings = make_settings_no_db(ctx);
            ok(hegel_settings_set_test_cases(ctx, settings, 1));
            let run = start(ctx, settings);
            let printed = Printed::default();
            let (callback, data) = printed.sink();
            ok(hegel_run_set_observability_callback(
                ctx, run, callback, data,
            ));
            let tc = next_case(ctx, run);
            let mut value = false;
            ok(hegel_generate_boolean(
                ctx, tc, 0.5, false, false, &mut value,
            ));
            if let Some(metadata) = metadata {
                ok(hegel_test_case_set_observation_metadata(
                    ctx,
                    tc,
                    metadata.into(),
                ));
            }
            ok(hegel_mark_complete(
                ctx,
                tc,
                HEGEL_STATUS_VALID as u32,
                ptr::null(),
                ptr::null(),
                ptr::null(),
            ));
            ok(hegel_test_case_free(ctx, tc));
            assert!(next_case(ctx, run).is_null());
            let output = printed.take();
            let mut rows = output
                .lines()
                .map(|line| serde_json::from_str::<Value>(line).unwrap());
            let case = rows.next().unwrap();
            assert_eq!(case["timing"].get("generate:x").is_some(), timed);
            let info = rows.next().unwrap();
            let report = info["content"].as_str().unwrap();
            assert!(report.contains("Typical runtimes:"));
            assert_eq!(report.contains("in data generation"), timed);
            ok(hegel_run_free(ctx, run));
            ok(hegel_settings_free(ctx, settings));
            ok(hegel_context_free(ctx));
        }
    }
}

#[test]
fn final_failure_is_independent_of_search_phases() {
    let rows = records_observing("property", HEGEL_STATUS_INTERESTING, true, Some(0));
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["how_generated"], "minimal failing test case");
    assert_eq!(rows[0]["metadata"]["traceback"], "trace\nback");
    assert_eq!(rows[1]["type"], "info");
    assert!(
        !rows[1]["content"]
            .as_str()
            .unwrap()
            .contains("in data generation")
    );
}

#[test]
fn only_the_selected_phases_are_observed() {
    let rows = records_observing(
        "property",
        HEGEL_STATUS_INTERESTING,
        true,
        Some(HEGEL_PHASE_GENERATE as u32 | HEGEL_PHASE_SHRINK as u32),
    );
    let phases: std::collections::BTreeSet<_> = rows
        .iter()
        .filter_map(|r| r["how_generated"].as_str())
        .collect();
    assert_eq!(
        phases,
        [
            "during generate phase",
            "during shrink phase",
            "minimal failing test case"
        ]
        .into()
    );
    let mut last = (0, 0);
    for row in &rows {
        let step = &row["metadata"]["shrink"];
        if row["metadata"]["phase"] != "shrink" {
            assert!(step.is_null());
            continue;
        }
        assert!(!step["pass"].as_str().unwrap().is_empty());
        assert_eq!(step["sweep"], "fast");
        let at = (
            step["invocation"].as_u64().unwrap(),
            step["candidate"].as_u64().unwrap(),
        );
        assert!(at.0 >= 1 && at.1 >= 1);
        assert!(at > last, "{at:?} after {last:?}");
        last = at;
    }
    assert!(last.0 > 0);
}

#[test]
fn choice_recording_requires_one() {
    const FLAG: &str = "HEGEL_EXPERIMENTAL_OBSERVABILITY_CHOICES";
    const CHILD: &str = "HEGEL_TEST_EXPECT_CHOICES";
    if let Ok(expected) = std::env::var(CHILD) {
        let rows = records(HEGEL_STATUS_VALID, true);
        let metadata = &rows[0]["metadata"];
        for field in ["choice_nodes", "choice_spans"] {
            if expected == "true" {
                assert!(!metadata[field].as_array().unwrap().is_empty());
            } else {
                assert_eq!(metadata.get(field), Some(&Value::Null));
            }
        }
        return;
    }
    for value in [
        None,
        Some(""),
        Some("0"),
        Some("true"),
        Some("01"),
        Some("1 "),
        Some("1"),
    ] {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child
            .args(["--exact", "choice_recording_requires_one"])
            .env(CHILD, (value == Some("1")).to_string())
            .env_remove(FLAG);
        if let Some(value) = value {
            child.env(FLAG, value);
        }
        assert!(child.status().unwrap().success(), "{FLAG}={value:?}");
    }
}

#[test]
fn file_delivery_and_retention() {
    const CHILD: &str = "HEGEL_TEST_OBSERVABILITY_CHILD";
    if let Ok(first) = std::env::var(CHILD) {
        let first = first.parse::<usize>().unwrap();
        std::thread::scope(|scope| {
            for worker in first..first + 4 {
                scope.spawn(move || records_for(&worker.to_string(), HEGEL_STATUS_VALID, false));
            }
        });
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join(".hegel/observed");
    std::fs::create_dir_all(&dir).unwrap();
    let today = jiff::Timestamp::now()
        .to_zoned(jiff::tz::TimeZone::UTC)
        .date();
    let old = format!(
        "{}_testcases.jsonl",
        today.checked_sub(jiff::Span::new().days(9)).unwrap()
    );
    let recent = format!(
        "{}_testcases.jsonl",
        today.checked_sub(jiff::Span::new().days(7)).unwrap()
    );
    for file in [old.as_str(), recent.as_str(), "keep.jsonl"] {
        std::fs::write(dir.join(file), "").unwrap();
    }
    let children = [0, 4].map(|first| {
        std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "file_delivery_and_retention"])
            .current_dir(temp.path())
            .env(CHILD, first.to_string())
            .env("HEGEL_OBSERVABILITY", "1")
            .env("HEGEL_EXPERIMENTAL_OBSERVABILITY_CHOICES", "1")
            .spawn()
            .unwrap()
    });
    for mut child in children {
        assert!(child.wait().unwrap().success());
    }
    assert!(!dir.join(old).exists());
    assert!(dir.join(recent).exists());
    assert!(dir.join("keep.jsonl").exists());
    let mut sequences = std::collections::BTreeMap::<String, Vec<u64>>::new();
    let mut total = 0;
    let mut runs = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let filename = path.file_name().unwrap().to_str().unwrap();
        for line in std::fs::read_to_string(&path).unwrap().lines() {
            let row: Value = serde_json::from_str(line).unwrap();
            if row["type"] == "info" {
                assert!(filename.ends_with("_info.jsonl"));
                runs += 1;
                let report = row["content"].as_str().unwrap();
                for line in report.lines().filter(|l| l.contains(" passing,")) {
                    total += line
                        .trim_start_matches("    - ")
                        .split_whitespace()
                        .next()
                        .unwrap()
                        .parse::<u64>()
                        .unwrap();
                }
            } else {
                assert_eq!(row["status"], "passed");
                assert_eq!(row["metadata"]["choice_nodes"][0]["type"], "boolean");
                assert_eq!(row["coverage"], Value::Null);
                let nodes = row["metadata"]["choice_nodes"].as_array().unwrap();
                let spans = row["metadata"]["choice_spans"].as_array().unwrap();
                assert!(!spans.is_empty());
                for span in spans {
                    let start = span[1].as_u64().unwrap();
                    let end = span[2].as_u64().unwrap();
                    assert!(start <= end && end <= nodes.len() as u64);
                }
                assert!(filename.ends_with("_testcases.jsonl"));
                sequences
                    .entry(row["property"].as_str().unwrap().into())
                    .or_default()
                    .push(row["arguments"]["sequence"].as_u64().unwrap());
            }
        }
    }
    assert_eq!(runs, 8);
    assert_eq!(sequences.len(), 8);
    assert_eq!(
        sequences.values().map(|v| v.len() as u64).sum::<u64>(),
        total
    );
    for worker in 0..8 {
        let sequence = &sequences[&format!("suite::{worker}")];
        assert!(sequence.iter().copied().eq(0..sequence.len() as u64));
    }
}

#[test]
fn freeing_a_run_delivers_only_completed_cases() {
    unsafe {
        let ctx = hegel_context_new();
        let settings = make_settings_no_db(ctx);
        let printed = Printed::default();
        for complete in [false, true] {
            let run = start(ctx, settings);
            let (callback, data) = printed.sink();
            ok(hegel_run_set_observability_callback(
                ctx, run, callback, data,
            ));
            let tc = next_case(ctx, run);
            if complete {
                ok(hegel_mark_complete(
                    ctx,
                    tc,
                    HEGEL_STATUS_VALID as u32,
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                ));
            }
            ok(hegel_run_free(ctx, run));
            ok(hegel_test_case_free(ctx, tc));
            assert_eq!(printed.take().lines().count(), usize::from(complete));
        }
        ok(hegel_settings_free(ctx, settings));
        ok(hegel_context_free(ctx));
    }
}

#[test]
fn the_observability_setting_writes_files_but_not_standalone_replays() {
    const CHILD: &str = "HEGEL_TEST_OBSERVABILITY_REPLAY";
    if let Ok(blob) = std::env::var(CHILD) {
        unsafe {
            let ctx = hegel_context_new();
            let settings = make_settings_no_db(ctx);
            let mut tc = ptr::null_mut();
            ok(hegel_test_case_from_blob(
                ctx,
                settings,
                blob.as_str().into(),
                None,
                ptr::null_mut(),
                &mut tc,
            ));
            let mut wants = true;
            ok(hegel_test_case_wants_observation(ctx, tc, &mut wants));
            assert!(!wants);
            let mut b = false;
            ok(hegel_generate_boolean(ctx, tc, 0.5, false, false, &mut b));
            ok(hegel_mark_complete(
                ctx,
                tc,
                HEGEL_STATUS_VALID as u32,
                ptr::null(),
                ptr::null(),
                ptr::null(),
            ));
            ok(hegel_test_case_free(ctx, tc));
            ok(hegel_settings_free(ctx, settings));
            ok(hegel_context_free(ctx));
        }
        records_for("property", HEGEL_STATUS_VALID, false);
        return;
    }
    let rows = records(HEGEL_STATUS_INTERESTING, true);
    let blob = rows
        .iter()
        .find_map(|r| r["metadata"]["reproduction_blob"].as_str())
        .unwrap();
    for (value, observed, writable) in [
        ("1", ".hegel/observed", true),
        ("records/observed", "records/observed", true),
        ("1", ".hegel/observed", false),
    ] {
        let dir = tempfile::tempdir().unwrap();
        if !writable {
            std::fs::write(dir.path().join(".hegel"), "").unwrap();
        }
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "the_observability_setting_writes_files_but_not_standalone_replays",
                "--nocapture",
            ])
            .current_dir(dir.path())
            .env(CHILD, blob)
            .env("HEGEL_OBSERVABILITY", value)
            .output()
            .unwrap();
        assert!(output.status.success());
        if writable {
            let mut cases = 0;
            for entry in std::fs::read_dir(dir.path().join(observed)).unwrap() {
                let path = entry.unwrap().path();
                for line in std::fs::read_to_string(&path).unwrap().lines() {
                    let row: Value = serde_json::from_str(line).unwrap();
                    assert_eq!(row["property"], "suite::property");
                    if row["type"] == "test_case" {
                        assert_eq!(row["metadata"]["phase"], "generate");
                        cases += 1;
                    }
                }
            }
            assert_eq!(cases, 5);
        } else {
            assert!(
                String::from_utf8(output.stderr)
                    .unwrap()
                    .contains("Failed to append an observability record in .hegel/observed")
            );
        }
    }
}

#[test]
fn process_and_thread_listeners_have_independent_lifetimes() {
    use std::ffi::c_void;
    use std::sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    };
    #[derive(Default)]
    struct Listener {
        rows: Mutex<Vec<(u64, String)>>,
        releases: AtomicUsize,
        delivery: Option<std::sync::Barrier>,
    }
    unsafe extern "C" fn listen(data: *mut c_void, record: hegel_string_t, thread: u64) {
        let listener = unsafe { &*data.cast::<Listener>() };
        let bytes = unsafe { std::slice::from_raw_parts(record.data.cast::<u8>(), record.len) };
        let mut rows = listener.rows.lock().unwrap();
        let first = rows.is_empty();
        rows.push((thread, String::from_utf8_lossy(bytes).into_owned()));
        drop(rows);
        if let Some(barrier) = listener.delivery.as_ref().filter(|_| first) {
            barrier.wait();
            barrier.wait();
        }
    }
    unsafe extern "C" fn release(data: *mut c_void) {
        unsafe { &*data.cast::<Listener>() }
            .releases
            .fetch_add(1, Ordering::Relaxed);
    }
    const CHILD: &str = "HEGEL_TEST_OBSERVABILITY_LISTENERS";
    if std::env::var_os(CHILD).is_none() {
        assert!(
            std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "process_and_thread_listeners_have_independent_lifetimes"
                ])
                .env(CHILD, "1")
                .env_remove("HEGEL_OBSERVABILITY")
                .status()
                .unwrap()
                .success()
        );
        return;
    }
    let local = Listener::default();
    let global = Listener::default();
    let address = |listener: &Listener| ptr::from_ref(listener).cast_mut().cast::<c_void>();
    unsafe {
        let ctx = hegel_context_new();
        assert_eq!(
            hegel_add_observability_callback(ctx, None, ptr::null_mut(), false, None),
            HEGEL_E_INVALID_ARG
        );
        ok(hegel_add_observability_callback(
            ctx,
            Some(listen),
            address(&local),
            false,
            Some(release),
        ));
        ok(hegel_add_observability_callback(
            ctx,
            Some(listen),
            address(&global),
            true,
            Some(release),
        ));
        let own = records_for("own", HEGEL_STATUS_VALID, true);
        let other = std::thread::spawn(|| records_for("other", HEGEL_STATUS_VALID, true))
            .join()
            .unwrap();
        let received = |listener: &Listener| {
            listener
                .rows
                .lock()
                .unwrap()
                .iter()
                .map(|(id, row)| (*id, serde_json::from_str::<Value>(row).unwrap()))
                .collect::<Vec<_>>()
        };
        let local_rows = received(&local);
        let global_rows = received(&global);
        let own_id = local_rows[0].0;
        let other_id = global_rows.last().unwrap().0;
        assert_ne!(own_id, other_id);
        let own_records: Vec<_> = own.into_iter().map(|row| (own_id, row)).collect();
        assert_eq!(local_rows, own_records);
        assert_eq!(
            global_rows,
            own_records
                .into_iter()
                .chain(other.into_iter().map(|row| (other_id, row)))
                .collect::<Vec<_>>()
        );
        ok(hegel_remove_observability_callback(
            ctx,
            Some(listen),
            address(&local),
        ));
        ok(hegel_remove_observability_callback(
            ctx,
            Some(listen),
            address(&global),
        ));
        ok(hegel_remove_observability_callback(
            ctx,
            Some(listen),
            address(&global),
        ));
        records_for("removed", HEGEL_STATUS_VALID, true);
        assert_eq!(received(&local), local_rows);
        assert_eq!(received(&global), global_rows);
        assert_eq!(local.releases.load(Ordering::Relaxed), 1);
        assert_eq!(global.releases.load(Ordering::Relaxed), 1);
        let pending = Listener {
            delivery: Some(std::sync::Barrier::new(2)),
            ..Listener::default()
        };
        let barrier = pending.delivery.as_ref().unwrap();
        ok(hegel_add_observability_callback(
            ctx,
            Some(listen),
            address(&pending),
            true,
            Some(release),
        ));
        std::thread::scope(|scope| {
            scope.spawn(|| records(HEGEL_STATUS_VALID, true));
            barrier.wait();
            ok(hegel_remove_observability_callback(
                ctx,
                Some(listen),
                address(&pending),
            ));
            let releases_during_delivery = pending.releases.load(Ordering::Relaxed);
            barrier.wait();
            assert_eq!(releases_during_delivery, 0);
        });
        assert_eq!(pending.releases.load(Ordering::Relaxed), 1);
        assert_eq!(pending.rows.lock().unwrap().len(), 1);
        ok(hegel_context_free(ctx));
    }
}

#[test]
fn shrink_records_carry_the_shrinkers_verdict() {
    unsafe extern "C" fn listen(data: *mut core::ffi::c_void, record: hegel_string_t, _: u64) {
        let printed = unsafe { &*data.cast::<Printed>() };
        let (callback, sink) = printed.sink();
        unsafe { callback.unwrap()(sink, record.data, record.len) };
    }

    let rows = unsafe {
        let ctx = hegel_context_new();
        let s = make_settings_no_db(ctx);
        ok(hegel_settings_set_observability_phases(
            ctx,
            s,
            HEGEL_PHASE_SHRINK as u32,
        ));
        ok(hegel_settings_set_seed(ctx, s, 3, true));
        let run = start(ctx, s);
        let printed = Printed::default();
        let (callback, data) = printed.sink();
        ok(hegel_run_set_observability_callback(
            ctx, run, callback, data,
        ));
        let listener = Printed::default();
        let (_, address) = listener.sink();
        ok(hegel_add_observability_callback(
            ctx,
            Some(listen),
            address,
            false,
            None,
        ));
        loop {
            let tc = next_case(ctx, run);
            if tc.is_null() {
                break;
            }
            let mut x = 0;
            let status = if hegel_generate_integer(ctx, tc, 0, 1000, &mut x) != HEGEL_OK {
                HEGEL_STATUS_OVERRUN
            } else if x >= 10 {
                HEGEL_STATUS_INTERESTING
            } else if hegel_generate_integer(ctx, tc, 0, 1000, &mut 0) == HEGEL_E_STOP_TEST {
                HEGEL_STATUS_OVERRUN
            } else {
                HEGEL_STATUS_VALID
            };
            let mut observed = false;
            ok(hegel_test_case_wants_observation(ctx, tc, &mut observed));
            if observed {
                ok(hegel_test_case_set_observation_metadata(
                    ctx,
                    tc,
                    r#"{"timing":{"generate:x":0.001}}"#.into(),
                ));
            }
            let arguments = json!({"x": x}).to_string();
            ok(hegel_test_case_set_observation_data(
                ctx,
                tc,
                arguments.as_str().into(),
            ));
            ok(common::complete_case(ctx, tc, status as u32, &"big".into()));
            ok(hegel_test_case_free(ctx, tc));
        }
        ok(hegel_run_free(ctx, run));
        ok(hegel_settings_free(ctx, s));
        ok(hegel_remove_observability_callback(
            ctx,
            Some(listen),
            address,
        ));
        let output = printed.take();
        assert_eq!(listener.take(), output);
        ok(hegel_context_free(ctx));
        output
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .filter(|row| row["type"] == "test_case")
            .collect::<Vec<_>>()
    };
    let (minimal, rows) = rows.split_last().unwrap();
    assert_eq!(minimal["how_generated"], "minimal failing test case");
    assert_eq!(minimal["status"], "failed");
    assert_eq!(minimal["arguments"]["x"], 10);
    assert!(minimal["metadata"]["phase"].is_null());
    assert!(minimal["metadata"]["shrink"].is_null());
    assert!(minimal["metadata"]["reproduction_blob"].is_string());
    assert!(rows.iter().any(|row| row["status"] == "gave_up"
        && row["status_reason"] == "exceeded size of current best test case"));
    let mut accepted = Vec::new();
    for row in rows {
        let step = &row["metadata"]["shrink"];
        assert!(step["kind"] == "full" || step["kind"] == "probe", "{step}");
        assert!(step["misaligned"].is_boolean(), "{step}");
        if step["accepted"].as_bool().unwrap() {
            assert_eq!(row["status"], "failed");
            accepted.push(row["arguments"]["x"].as_i64().unwrap());
        }
    }
    assert!(!accepted.is_empty());
    assert!(accepted.is_sorted_by(|a, b| a > b), "{accepted:?}");
    assert_eq!(accepted.last(), Some(&10));
}

#[test]
fn printed_and_observed_statistics_share_one_report() {
    unsafe {
        for observe in [false, true] {
            let ctx = hegel_context_new();
            let settings = make_settings_no_db(ctx);
            ok(hegel_settings_set_test_cases(ctx, settings, 1));
            ok(hegel_settings_set_show_statistics(ctx, settings, true));
            let output = Printed::default();
            let (callback, data) = output.sink();
            let run = common::start_with_output(ctx, settings, callback, data);
            let observations = Printed::default();
            if observe {
                let (callback, data) = observations.sink();
                ok(hegel_run_set_observability_callback(
                    ctx, run, callback, data,
                ));
            }
            let tc = next_case(ctx, run);
            let mut observed = false;
            ok(hegel_test_case_wants_observation(ctx, tc, &mut observed));
            assert_eq!(observed, observe);
            let mut b = false;
            ok(hegel_generate_boolean(ctx, tc, 0.5, false, false, &mut b));
            for value in [1., 3.] {
                ok(hegel_event(ctx, tc, "seen".into()));
                ok(hegel_event_value(ctx, tc, value, "size".into()));
            }
            ok(hegel_target(ctx, tc, 4., "best".into()));
            if observe {
                ok(hegel_test_case_set_observation_metadata(
                    ctx,
                    tc,
                    r#"{"timing":{"generate:x":0.003}}"#.into(),
                ));
            }
            ok(hegel_mark_complete(
                ctx,
                tc,
                HEGEL_STATUS_VALID as u32,
                ptr::null(),
                ptr::null(),
                ptr::null(),
            ));
            ok(hegel_test_case_free(ctx, tc));
            assert!(next_case(ctx, run).is_null());
            let report = output.take();
            assert!(report.contains("seen: 100.0% of test cases"));
            assert!(report.contains("size: count 2, min 1, median 2, mean 2.00"));
            assert!(report.contains("Typical runtimes:"));
            assert!(report.contains("Highest target score: 4"));
            assert_eq!(report.contains("in data generation"), observe);
            if observe {
                let info: Value =
                    serde_json::from_str(observations.take().lines().last().unwrap()).unwrap();
                assert_eq!(info["content"], report.trim_end());
            }
            ok(hegel_run_free(ctx, run));
            ok(hegel_settings_free(ctx, settings));
            ok(hegel_context_free(ctx));
        }
    }
}

#[test]
fn frontends_add_info_records_and_case_coverage() {
    unsafe {
        let ctx = hegel_context_new();
        let s = make_settings_no_db(ctx);
        ok(hegel_settings_set_test_location(
            ctx,
            s,
            "observe.rs".into(),
            10,
            "suite".into(),
            "covered".into(),
        ));
        ok(hegel_settings_set_test_cases(ctx, s, 2));
        let run = start(ctx, s);
        let printed = Printed::default();
        let (callback, data) = printed.sink();
        ok(hegel_run_set_observability_callback(
            ctx, run, callback, data,
        ));
        assert_eq!(
            hegel_run_add_observation_info(ctx, ptr::null_mut(), "t".into(), "{}".into()),
            HEGEL_E_INVALID_HANDLE
        );
        assert_eq!(
            hegel_run_add_observation_info(ctx, run, "t".into(), "{".into()),
            HEGEL_E_INVALID_ARG
        );
        assert_eq!(
            hegel_run_add_observation_info(
                ctx,
                run,
                hegel_string_t {
                    data: [0xffu8].as_ptr().cast(),
                    len: 1
                },
                "{}".into()
            ),
            HEGEL_E_INVALID_ARG
        );
        ok(hegel_run_add_observation_info(
            ctx,
            run,
            "Hegel Coverage".into(),
            r#"{"status":"running"}"#.into(),
        ));
        loop {
            let tc = next_case(ctx, run);
            if tc.is_null() {
                break;
            }
            ok(hegel_test_case_set_observation_metadata(
                ctx,
                tc,
                r#"{"coverage":{"new_features":3}}"#.into(),
            ));
            ok(complete_case(
                ctx,
                tc,
                HEGEL_STATUS_VALID as u32,
                ptr::null(),
            ));
            ok(hegel_test_case_free(ctx, tc));
        }
        ok(hegel_run_add_observation_info(
            ctx,
            run,
            "Hegel Coverage".into(),
            r#"{"status":"finished"}"#.into(),
        ));
        ok(hegel_run_free(ctx, run));
        ok(hegel_settings_free(ctx, s));
        ok(hegel_context_free(ctx));
        let rows: Vec<Value> = printed
            .take()
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        let coverage: Vec<&Value> = rows
            .iter()
            .filter(|r| r["title"] == "Hegel Coverage")
            .collect();
        assert_eq!(coverage.len(), 2);
        assert_eq!(coverage[0]["content"], json!({"status": "running"}));
        assert_eq!(coverage[1]["content"], json!({"status": "finished"}));
        assert_eq!(coverage[1]["property"], "suite::covered");
        assert!(coverage[1]["run_start"].is_f64());
        let cases: Vec<&Value> = rows.iter().filter(|r| r["type"] == "test_case").collect();
        assert!(!cases.is_empty());
        assert!(
            cases
                .iter()
                .all(|r| r["metadata"]["coverage"] == json!({"new_features": 3}))
        );
    }
}

#[test]
fn info_records_are_dropped_when_nothing_observes_the_run() {
    unsafe {
        let ctx = hegel_context_new();
        let s = make_settings_no_db(ctx);
        let run = start(ctx, s);
        ok(hegel_run_add_observation_info(
            ctx,
            run,
            "Hegel Coverage".into(),
            "{}".into(),
        ));
        ok(hegel_run_free(ctx, run));
        ok(hegel_settings_free(ctx, s));
        ok(hegel_context_free(ctx));
    }
}
