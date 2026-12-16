mod common;

use common::exec::self_test;
use hegel::generators as gs;
use hegel::observability::{GlobalListener, Listener, add_global_listener, add_listener};
use serde_json::Value;
use std::sync::{Arc, Mutex};

static_assertions::assert_not_impl_any!(Listener: Send, Sync);
static_assertions::assert_impl_all!(GlobalListener: Send, Sync);

fn run_passing_test() {
    hegel::Hegel::new(|tc: hegel::TestCase| {
        tc.draw(gs::booleans());
    })
    .settings(hegel::Settings::new().test_cases(5).database(None))
    .run();
}

fn collect() -> (
    Arc<Mutex<Vec<Value>>>,
    impl Fn(&str) + Send + Sync + 'static,
) {
    let records = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&records);
    let listener = move |record: &str| {
        sink.lock()
            .unwrap()
            .push(serde_json::from_str(record).unwrap());
    };
    (records, listener)
}

fn types(records: &[Value]) -> Vec<&str> {
    records
        .iter()
        .map(|record| record["type"].as_str().unwrap())
        .collect()
}

#[test]
fn test_listener_receives_each_case_and_the_run_summary() {
    let (records, listener) = collect();
    let _listener = add_listener(listener);
    run_passing_test();
    let records = records.lock().unwrap();
    let types = types(&records);
    assert_eq!(types.last(), Some(&"info"), "{types:?}");
    assert!(types[..types.len() - 1].iter().all(|t| *t == "test_case"));
    assert!(types.len() > 1, "{types:?}");
}

#[test]
fn test_dropped_listener_receives_nothing() {
    let (records, listener) = collect();
    drop(add_listener(listener));
    run_passing_test();
    assert!(records.lock().unwrap().is_empty());
}

#[test]
fn test_listener_ignores_runs_on_other_threads() {
    let (records, listener) = collect();
    let _listener = add_listener(listener);
    std::thread::spawn(run_passing_test).join().unwrap();
    assert!(records.lock().unwrap().is_empty());
}

#[test]
fn test_listener_does_not_write_files() {
    let (records, listener) = collect();
    let _listener = add_listener(listener);
    run_passing_test();
    assert!(!records.lock().unwrap().is_empty());
    assert!(!std::path::Path::new(".hegel/observed").exists());
}

/// Fixture for `test_global_listener_receives_runs_on_every_thread`, run
/// via self-exec so no other test's runs reach the process-wide listener.
#[test]
#[ignore = "fixture: run via exec::self_test"]
fn global_listener_fixture() {
    let threads = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&threads);
    let listener = add_global_listener(move |record, thread| {
        let record: Value = serde_json::from_str(record).unwrap();
        if record["type"] == "info" {
            sink.lock().unwrap().push(thread);
        }
    });
    run_passing_test();
    std::thread::spawn(run_passing_test).join().unwrap();
    std::thread::spawn(move || drop(listener)).join().unwrap();
    run_passing_test();
    let threads = threads.lock().unwrap();
    assert_eq!(threads.len(), 2, "{threads:?}");
    assert_ne!(threads[0], threads[1]);
}

#[test]
fn test_global_listener_receives_runs_on_every_thread() {
    self_test("global_listener_fixture").run();
}

/// Fixture for `test_panicking_listener_does_not_fail_the_run`.
#[test]
#[ignore = "fixture: run via exec::self_test"]
fn panicking_listener_fixture() {
    let _listener = add_listener(|_| panic!("listener boom"));
    run_passing_test();
}

#[test]
fn test_panicking_listener_does_not_fail_the_run() {
    let output = self_test("panicking_listener_fixture").run();
    assert!(
        output
            .stderr
            .contains("An observability listener panicked: listener boom"),
        "{}",
        output.stderr
    );
}
