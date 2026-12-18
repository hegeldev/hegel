//! The Antithesis fault-control hook driven through the frontend with
//! `ANTITHESIS_FAULT_CONTROL` really set: a program that fails makes a
//! pausing invariant's run, or `hegel::antithesis`'s fault calls, a usage
//! error, whether the pause or the unpause failed.
//!
//! The variable is process-wide, so it lives in its own test binary, is set
//! once to one script, and the tests take turns, each choosing which flag
//! the script rejects through a sidecar file next to it.

#![cfg(unix)]

mod common;

use common::utils::expect_panic;
use hegel::generators as gs;
use hegel::stateful::machine;
use hegel::{Hegel, Settings, TestCase};
use std::os::unix::fs::PermissionsExt;
use std::sync::{Mutex, MutexGuard, OnceLock};
use tempfile::TempDir;

static DIR: OnceLock<TempDir> = OnceLock::new();
static TURN: Mutex<()> = Mutex::new(());

/// The script `ANTITHESIS_FAULT_CONTROL` names: it appends its argument to
/// `log`, then exits with status 3 when that argument is the flag written to
/// `rejected`, and with 0 otherwise.
const SCRIPT: &str = "#!/bin/sh\necho \"$1\" >> \"$(dirname \"$0\")/log\"\n[ \"$1\" = \"$(cat \"$(dirname \"$0\")/rejected\")\" ] && exit 3\nexit 0\n";

/// Take the turn: install the script and point `ANTITHESIS_FAULT_CONTROL`
/// at it (once), and make it reject `flag`.
fn rejecting(flag: &str) -> MutexGuard<'static, ()> {
    let guard = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let dir = DIR.get_or_init(|| {
        let dir = TempDir::new().unwrap();
        let program = dir.path().join("fault-control");
        std::fs::write(&program, SCRIPT).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        unsafe { std::env::set_var("ANTITHESIS_FAULT_CONTROL", &program) };
        dir
    });
    std::fs::write(dir.path().join("rejected"), flag).unwrap();
    std::fs::write(dir.path().join("log"), "").unwrap();
    guard
}

/// The flags the script has been run with since the turn began.
fn log() -> String {
    std::fs::read_to_string(DIR.get().unwrap().path().join("log")).unwrap()
}

struct Paused;

#[hegel::state_machine]
impl Paused {
    #[rule]
    fn step(&mut self, _tc: TestCase) {}

    #[invariant(pause_faults = true)]
    fn holds(&self, _tc: TestCase) {}
}

fn run_paused_machine() {
    Hegel::new(|tc: TestCase| machine(Paused).run(tc))
        .settings(
            Settings::new()
                .test_cases(5)
                .database(None)
                .derandomize(true),
        )
        .run();
}

#[test]
fn a_failing_pause_is_a_usage_error() {
    let _turn = rejecting("--pause");
    expect_panic(
        run_paused_machine,
        "ANTITHESIS_FAULT_CONTROL=.*/fault-control --pause exited with status 3",
    );
}

#[test]
fn a_failing_unpause_is_a_usage_error() {
    let _turn = rejecting("--unpause");
    expect_panic(
        run_paused_machine,
        "ANTITHESIS_FAULT_CONTROL=.*/fault-control --unpause exited with status 3",
    );
}

fn run_once(body: impl Fn(TestCase) + Send + Sync + 'static) {
    Hegel::new(body)
        .settings(
            Settings::new()
                .test_cases(1)
                .database(None)
                .derandomize(true),
        )
        .run();
}

#[test]
fn with_faults_paused_runs_between_a_pause_and_an_unpause_and_can_draw() {
    let _turn = rejecting("none");
    run_once(|tc: TestCase| {
        let drawn = hegel::antithesis::with_faults_paused(&tc, |tc| {
            assert!(log().ends_with("--pause\n"));
            tc.draw(gs::just(7))
        });
        assert_eq!(drawn, 7);
        assert!(log().ends_with("--pause\n--unpause\n"));
    });
}

#[test]
fn with_faults_paused_unpauses_when_its_closure_panics() {
    let _turn = rejecting("none");
    expect_panic(
        || run_once(|tc: TestCase| hegel::antithesis::with_faults_paused(&tc, |_| panic!("boom"))),
        "boom",
    );
    assert!(log().ends_with("--pause\n--unpause\n"));
}

#[test]
fn a_failing_pause_skips_the_closure() {
    let _turn = rejecting("--pause");
    expect_panic(
        || run_once(|tc: TestCase| hegel::antithesis::with_faults_paused(&tc, |_| unreachable!())),
        "ANTITHESIS_FAULT_CONTROL=.*/fault-control --pause exited with status 3",
    );
}

#[test]
fn a_failing_unpause_after_with_faults_paused_is_a_usage_error() {
    let _turn = rejecting("--unpause");
    expect_panic(
        || run_once(|tc: TestCase| hegel::antithesis::with_faults_paused(&tc, |_| ())),
        "ANTITHESIS_FAULT_CONTROL=.*/fault-control --unpause exited with status 3",
    );
}

#[test]
fn a_panic_in_with_faults_paused_wins_over_a_failing_unpause() {
    let _turn = rejecting("--unpause");
    expect_panic(
        || run_once(|tc: TestCase| hegel::antithesis::with_faults_paused(&tc, |_| panic!("boom"))),
        "boom",
    );
}
