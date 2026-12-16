//! `#[hegel::reproduce_failure]` behaviour. The compile-error cases (the
//! attribute on a bare function or above `#[hegel::test]`) live in
//! `tests/ui/reproduce_failure_*.rs`, where trybuild pins their diagnostics.
//!
//! The end-to-end replay test drives `#[ignore]`d fixture tests in this very
//! binary via `exec::self_test`, passing the captured blob through an
//! environment variable — the attribute argument may be any expression, so
//! the fixture reads it back with `std::env::var`.

use crate::common::exec::{fixture, self_test};
use hegel::TestCase;
use hegel::generators as gs;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A correct-usage attribute compiles (exercising the `#[hegel::test]`
/// wiring that injects `.reproduce_failure(...)`); at runtime an undecodable
/// blob panics with a clear message rather than passing silently.
#[hegel::test]
#[hegel::reproduce_failure("!!! not a blob !!!")]
#[should_panic(expected = "could not be decoded")]
fn test_reproduce_failure_undecodable_blob_panics(tc: TestCase) {
    let x: i32 = tc.draw(gs::integers());
    let _ = x;
}

const BLOB: &str = "!!! not a blob !!!";

/// The blob argument may be any expression, not just a string literal — e.g.
/// a `const`. Here a `const` with a bogus blob compiles and reaches the
/// runtime decode (which then panics: it can't be decoded).
#[hegel::test]
#[hegel::reproduce_failure(BLOB)]
#[should_panic(expected = "could not be decoded")]
fn test_reproduce_failure_accepts_a_const_blob(tc: TestCase) {
    let x: i32 = tc.draw(gs::integers());
    let _ = x;
}

/// `#[hegel::standalone_function]` takes the attribute too.
#[test]
#[should_panic(expected = "could not be decoded")]
fn test_reproduce_failure_below_standalone_function() {
    #[hegel::standalone_function]
    #[hegel::reproduce_failure(BLOB)]
    fn replayed(tc: TestCase) {
        let x: i32 = tc.draw(gs::integers());
        let _ = x;
    }
    replayed();
}

/// So does `#[hegel::main]`: a `#[hegel::main]` failure prints the blob
/// under that attribute's name, and the attribute below `#[hegel::main]`
/// replays it.
#[test]
fn test_reproduce_failure_below_hegel_main_replays_its_failure() {
    let out = fixture(env!("CARGO_BIN_EXE_fixture_main_failing"))
        .env("HEGEL_DEFAULT_PROFILE", "base")
        .args(&["--database", "disabled"])
        .expect_failure("got nonneg")
        .run();
    assert!(
        out.stderr
            .contains("To reproduce this failure, add the attribute below #[hegel::main]:"),
        "stderr:\n{}",
        out.stderr
    );
    let re = regex::Regex::new(r#"reproduce_failure\("([^"]+)"\)"#).unwrap();
    let blob = re
        .captures(&out.stderr)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
        .unwrap_or_else(|| panic!("no reproduce_failure line in output:\n{}", out.stderr));

    fixture(env!("CARGO_BIN_EXE_fixture_main_reproduce"))
        .env("HEGEL_TEST_REPRO_BLOB", &blob)
        .expect_failure("got nonneg")
        .run();
    fixture(env!("CARGO_BIN_EXE_fixture_main_reproduce"))
        .env("HEGEL_TEST_REPRO_BLOB", "!!! not a blob !!!")
        .expect_failure("could not be decoded")
        .run();
}

/// Stage 1 fixture: a failing test with `print_blob = true`, whose output the
/// driver scrapes for the `reproduce_failure("…")` blob.
#[hegel::test(print_blob = true)]
#[ignore = "fixture: run via exec::self_test"]
fn repro_print_blob_fixture(tc: TestCase) {
    let x: i32 = tc.draw(gs::integers());
    assert!(x < 5, "x was {x}");
}

/// Stage 2 fixture: replays the blob passed via `HEGEL_TEST_REPRO_BLOB`.
#[hegel::test]
#[hegel::reproduce_failure(std::env::var("HEGEL_TEST_REPRO_BLOB").unwrap())]
#[ignore = "fixture: run via exec::self_test"]
fn repro_replay_fixture(tc: TestCase) {
    let x: i32 = tc.draw(gs::integers());
    assert!(x < 5, "x was {x}");
}

/// Stage 3 fixture: every stacked attribute replays, so the same blob
/// stacked twice reproduces two failures.
#[hegel::test]
#[hegel::reproduce_failure(std::env::var("HEGEL_TEST_REPRO_BLOB").unwrap())]
#[hegel::reproduce_failure(std::env::var("HEGEL_TEST_REPRO_BLOB").unwrap())]
#[ignore = "fixture: run via exec::self_test"]
fn repro_replay_stacked_fixture(tc: TestCase) {
    let x: i32 = tc.draw(gs::integers());
    assert!(x < 5, "x was {x}");
}

/// Stage 2 fixture with a changed draw shape: a boolean drawn before the
/// recorded integer, then an unconditional failure that a replay continued
/// with fresh draws would report as the blob's.
#[hegel::test]
#[hegel::reproduce_failure(std::env::var("HEGEL_TEST_REPRO_BLOB").unwrap())]
#[ignore = "fixture: run via exec::self_test"]
fn repro_replay_changed_shape_fixture(tc: TestCase) {
    let _: bool = tc.draw(gs::booleans());
    let x: i32 = tc.draw(gs::integers());
    panic!("changed shape reached with x = {x}");
}

static ND_FIXTURE_CALLS: AtomicUsize = AtomicUsize::new(0);

/// Stage 1 nondeterministic fixture: every execution draws the same single
/// choice, so the passing first execution and the failing second are a
/// verdict flake on one fingerprint, flipping the run nondeterministic.
/// From then on the failure reproduces from its choices every time.
#[hegel::test(print_blob = true)]
#[ignore = "fixture: run via exec::self_test"]
fn nd_repro_print_blob_fixture(tc: TestCase) {
    let x: i32 = tc.draw(gs::integers::<i32>().min_value(10).max_value(10));
    if ND_FIXTURE_CALLS.fetch_add(1, Ordering::SeqCst) == 0 {
        return;
    }
    assert!(x < 10, "x was at least ten");
}

/// Stage 2 nondeterministic fixture: replays the v2 blob passed via
/// `HEGEL_TEST_ND_REPRO_BLOB`. Same draw as stage 1 without the
/// first-execution pass, so the single replay reaches the assertion.
#[hegel::test]
#[hegel::reproduce_failure(std::env::var("HEGEL_TEST_ND_REPRO_BLOB").unwrap())]
#[ignore = "fixture: run via exec::self_test"]
fn nd_repro_replay_fixture(tc: TestCase) {
    let x: i32 = tc.draw(gs::integers::<i32>().min_value(10).max_value(10));
    assert!(x < 10, "x was at least ten");
}

/// End-to-end for a nondeterministic run: the failure report carries the
/// confirmation caveat, and its v2 blob replays through
/// `#[hegel::reproduce_failure]`.
#[test]
fn nd_failure_reports_a_caveat_and_a_replayable_v2_blob() {
    let out = self_test("test_reproduce_failure::nd_repro_print_blob_fixture")
        .expect_failure("x was at least ten")
        .run();
    let combined = format!("{}\n{}", out.stdout, out.stderr);
    assert!(
        combined.contains("note: nondeterministic failure"),
        "expected the confirmation caveat in the report:\n{combined}"
    );
    let re = regex::Regex::new(r#"reproduce_failure\("([^"]+)"\)"#).unwrap();
    let blob = re
        .captures(&combined)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
        .unwrap_or_else(|| panic!("no reproduce_failure line in output:\n{combined}"));

    self_test("test_reproduce_failure::nd_repro_replay_fixture")
        .env("HEGEL_TEST_ND_REPRO_BLOB", &blob)
        .expect_failure("x was at least ten")
        .run();
}

/// End-to-end: a failing test prints a reproducer blob; pasting that blob
/// into `#[hegel::reproduce_failure(...)]` deterministically reproduces the
/// same failure.
#[test]
fn test_reproduce_failure_replays_real_counterexample() {
    let out = self_test("test_reproduce_failure::repro_print_blob_fixture")
        .expect_failure("x was")
        .run();

    let combined = format!("{}\n{}", out.stdout, out.stderr);
    let re = regex::Regex::new(r#"reproduce_failure\("([^"]+)"\)"#).unwrap();
    let blob = re
        .captures(&combined)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
        .unwrap_or_else(|| panic!("no reproduce_failure line in output:\n{combined}"));

    self_test("test_reproduce_failure::repro_replay_fixture")
        .env("HEGEL_TEST_REPRO_BLOB", &blob)
        .expect_failure("x was")
        .run();

    let out = self_test("test_reproduce_failure::repro_replay_stacked_fixture")
        .env("HEGEL_TEST_REPRO_BLOB", &blob)
        .expect_failure("Property-based test failed with 2 distinct failures.")
        .run();
    let combined = format!("{}\n{}", out.stdout, out.stderr);
    assert_eq!(
        combined.matches("x was").count(),
        2,
        "expected both replayed failures in the report:\n{combined}"
    );

    let out = self_test("test_reproduce_failure::repro_replay_changed_shape_fixture")
        .env("HEGEL_TEST_REPRO_BLOB", &blob)
        .expect_failure("did not reproduce")
        .run();
    let combined = format!("{}\n{}", out.stdout, out.stderr);
    assert!(
        !combined.contains("changed shape reached"),
        "a replay that left the blob must not be continued into a failure:\n{combined}"
    );
    assert!(
        combined.contains("left the recorded choices at position 0"),
        "expected the engine to name the divergence:\n{combined}"
    );
}
