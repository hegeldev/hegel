//! Antithesis integration behaviour, driven end-to-end by re-executing this
//! test binary (`exec::self_test`) with `ANTITHESIS_OUTPUT_DIR` set: the SDK
//! reads the variable at startup and writes `sdk.jsonl` into it, so a real
//! subprocess with a controlled environment is required.

#![cfg(not(windows))]

mod common;

use common::exec::self_test;
use hegel::TestCase;
use hegel::generators as gs;
use std::sync::atomic::{AtomicBool, Ordering};
use tempfile::TempDir;

#[hegel::test]
#[ignore = "fixture: run via exec::self_test"]
fn antithesis_jsonl_fixture(tc: hegel::TestCase) {
    let _ = tc.draw(gs::booleans());
}

/// The source line of the `#[hegel::test]` attribute on the fixture named
/// `fixture`, which the SDK reports as the assertion location's
/// `begin_line`. Scanned from this file's own source so the assertion
/// doesn't break when the file is edited.
fn fixture_begin_line(fixture: &str) -> u64 {
    let lines: Vec<&str> = include_str!("test_antithesis.rs").lines().collect();
    let fn_line = lines
        .iter()
        .position(|l| l.starts_with(&format!("fn {fixture}(")))
        .expect("fixture fn not found in source")
        + 1;
    let attr_line = lines[..fn_line - 1]
        .iter()
        .rposition(|l| l.trim() == "#[hegel::test]")
        .expect("fixture #[hegel::test] attribute not found in source")
        + 1;
    attr_line as u64
}

#[test]
fn test_antithesis_jsonl_written_when_env_set() {
    let output_dir = TempDir::new().unwrap();
    let output_path = output_dir.path().to_str().unwrap().to_string();

    self_test("antithesis_jsonl_fixture")
        .env("ANTITHESIS_OUTPUT_DIR", &output_path)
        .run();

    let jsonl_path = output_dir.path().join("sdk.jsonl");
    assert!(jsonl_path.exists());

    let contents = std::fs::read_to_string(&jsonl_path).unwrap();
    let lines: Vec<&str> = contents.lines().collect();
    assert_eq!(lines.len(), 2, "Got {} lines", lines.len());

    let declaration: serde_json::Value = serde_json::from_str(lines[0]).unwrap();
    let evaluation: serde_json::Value = serde_json::from_str(lines[1]).unwrap();

    let expected_id = "test_antithesis::antithesis_jsonl_fixture passes properties";
    let expected_location = serde_json::json!({
        "function": "antithesis_jsonl_fixture",
        "file": file!(),
        "class": "test_antithesis",
        "begin_line": fixture_begin_line("antithesis_jsonl_fixture"),
        "begin_column": 0,
    });

    assert_eq!(
        declaration,
        serde_json::json!({
            "antithesis_assert": {
                "hit": false,
                "must_hit": true,
                "assert_type": "always",
                "display_type": "Always",
                "condition": false,
                "id": expected_id,
                "message": expected_id,
                "location": expected_location,
            }
        })
    );

    assert_eq!(
        evaluation,
        serde_json::json!({
            "antithesis_assert": {
                "hit": true,
                "must_hit": true,
                "assert_type": "always",
                "display_type": "Always",
                "condition": true,
                "id": expected_id,
                "message": expected_id,
                "location": expected_location,
            }
        })
    );
}

#[hegel::test]
#[ignore = "fixture: run via exec::self_test"]
fn antithesis_failing_jsonl_fixture(tc: hegel::TestCase) {
    let _ = tc.draw(gs::booleans());
    panic!("the property does not hold");
}

/// A failing test is reported to Antithesis exactly once: the run reports
/// its verdict, and the final replay of the counterexample that re-raises
/// the failure does not report a second time.
#[test]
fn test_a_failing_test_reports_its_verdict_once() {
    let output_dir = TempDir::new().unwrap();
    let output_path = output_dir.path().to_str().unwrap().to_string();

    self_test("antithesis_failing_jsonl_fixture")
        .env("ANTITHESIS_OUTPUT_DIR", &output_path)
        .expect_failure("the property does not hold")
        .run();

    let contents = std::fs::read_to_string(output_dir.path().join("sdk.jsonl")).unwrap();
    let events: Vec<serde_json::Value> = contents
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();

    let expected_id = "test_antithesis::antithesis_failing_jsonl_fixture passes properties";
    let expected_location = serde_json::json!({
        "function": "antithesis_failing_jsonl_fixture",
        "file": file!(),
        "class": "test_antithesis",
        "begin_line": fixture_begin_line("antithesis_failing_jsonl_fixture"),
        "begin_column": 0,
    });
    let event = |hit: bool, condition: bool| {
        serde_json::json!({
            "antithesis_assert": {
                "hit": hit,
                "must_hit": true,
                "assert_type": "always",
                "display_type": "Always",
                "condition": condition,
                "id": expected_id,
                "message": expected_id,
                "location": expected_location,
            }
        })
    };
    assert_eq!(
        events,
        [event(false, false), event(true, false)],
        "{contents}"
    );
}

#[hegel::test(test_cases = 1)]
#[ignore = "fixture: run via exec::self_test"]
fn antithesis_single_case_fixture(tc: hegel::TestCase) {
    eprintln!("ran the single case");
    let _ = tc.draw(gs::booleans());
    panic!("the single case fails");
}

/// A single test case inside Antithesis is not recorded, so its failure is
/// reported from its one execution, as the panic's site and message, with
/// nothing to shrink, replay or print a reproduce blob from.
#[test]
fn test_a_single_test_case_in_antithesis_runs_once_and_reports_its_failure() {
    let output_dir = TempDir::new().unwrap();
    let output = self_test("antithesis_single_case_fixture")
        .env("ANTITHESIS_OUTPUT_DIR", output_dir.path().to_str().unwrap())
        .expect_failure("the single case fails")
        .run();
    let stderr = &output.stderr;
    assert_eq!(stderr.matches("ran the single case").count(), 1, "{stderr}");
    assert!(
        stderr.contains("test_antithesis.rs") && stderr.contains("Panic at "),
        "{stderr}"
    );
    assert!(!stderr.contains("reproduce_failure"), "{stderr}");
}

/// Outside Antithesis the same single test case is recorded: its failure
/// is replayed and reported with a reproduce blob.
#[test]
fn test_a_single_test_case_outside_antithesis_is_replayed() {
    let output = self_test("antithesis_single_case_fixture")
        .expect_failure("the single case fails")
        .run();
    let stderr = &output.stderr;
    assert!(
        stderr.matches("ran the single case").count() > 1,
        "{stderr}"
    );
    assert!(stderr.contains("reproduce_failure"), "{stderr}");
}

#[test]
#[ignore = "fixture: run via exec::self_test"]
fn antithesis_plain_run_fixture() {
    hegel::Hegel::new(|tc| {
        let _: bool = tc.draw(gs::booleans());
    })
    .settings(hegel::Settings::new().database(None))
    .run();
}

/// `ANTITHESIS_OUTPUT_DIR` pointing at a nonexistent path is a launch
/// configuration error, reported as a `RunError` panic.
#[test]
fn test_nonexistent_antithesis_output_dir_panics() {
    self_test("antithesis_plain_run_fixture")
        .env("ANTITHESIS_OUTPUT_DIR", "/nonexistent/antithesis-output")
        .expect_failure("RunError: hegel_run_start: Expected ANTITHESIS_OUTPUT_DIR=/nonexistent/antithesis-output to exist")
        .run();
}

/// Filters out every input. Outside Antithesis this trips the
/// `FilterTooMuch` health check; inside Antithesis the `workload` profile
/// suppresses every health check, so the run spends its invalid budget and
/// then fails as Unsatisfiable, which is not a health check.
#[hegel::test]
#[ignore = "fixture: run via exec::self_test"]
fn antithesis_filter_everything_fixture(tc: hegel::TestCase) {
    let _: u8 = tc.draw(gs::integers());
    tc.assume(false);
}

#[test]
fn test_health_checks_are_disabled_in_antithesis() {
    let output_dir = TempDir::new().unwrap();
    self_test("antithesis_filter_everything_fixture")
        .env("ANTITHESIS_OUTPUT_DIR", output_dir.path().to_str().unwrap())
        .expect_failure("Unsatisfiable")
        .run();
}

#[test]
fn test_health_checks_run_in_antithesis_under_a_profile_that_does_not_extend_antithesis() {
    let output_dir = TempDir::new().unwrap();
    self_test("antithesis_filter_everything_fixture")
        .env("ANTITHESIS_OUTPUT_DIR", output_dir.path().to_str().unwrap())
        .env("HEGEL_DEFAULT_PROFILE", "base")
        .expect_failure("FailedHealthCheck: FilterTooMuch")
        .run();
}

#[test]
fn test_health_checks_still_run_outside_antithesis() {
    self_test("antithesis_filter_everything_fixture")
        .env_remove("ANTITHESIS_OUTPUT_DIR")
        .expect_failure("FailedHealthCheck: FilterTooMuch")
        .run();
}

static FLAKY_ONCE: AtomicBool = AtomicBool::new(false);

/// A failure that reproduces on no replay: the first-interesting check
/// misses, the run flips into nondeterministic handling and, under `warn`
/// strictness, prints the notice — except inside Antithesis, which is
/// deterministic and owns reproduction.
#[hegel::test(nondeterminism_strictness = hegel::NondeterminismStrictness::Warn)]
#[ignore = "fixture: run via exec::self_test"]
fn antithesis_nondeterminism_notice_fixture(tc: TestCase) {
    let _ = tc.draw(gs::booleans());
    if !FLAKY_ONCE.swap(true, Ordering::SeqCst) {
        panic!("flaky once");
    }
}

#[test]
fn test_nondeterminism_notice_is_not_printed_in_antithesis() {
    let output_dir = TempDir::new().unwrap();
    let out = self_test("antithesis_nondeterminism_notice_fixture")
        .env("ANTITHESIS_OUTPUT_DIR", output_dir.path().to_str().unwrap())
        .expect_failure("unconfirmed failure")
        .run();
    let text = format!("{}\n{}", out.stdout, out.stderr);
    assert!(
        !text.contains("Nondeterministic test behavior detected"),
        "Antithesis is deterministic and owns reproduction:\n{text}"
    );
}

#[test]
fn test_nondeterminism_notice_is_printed_outside_antithesis() {
    let out = self_test("antithesis_nondeterminism_notice_fixture")
        .env_remove("ANTITHESIS_OUTPUT_DIR")
        .expect_failure("unconfirmed failure")
        .run();
    let text = format!("{}\n{}", out.stdout, out.stderr);
    assert!(
        text.contains("Nondeterministic test behavior detected"),
        "the notice must still appear outside Antithesis:\n{text}"
    );
}

#[test]
fn setup_complete_returns_outside_antithesis() {
    hegel::antithesis::setup_complete();
}
