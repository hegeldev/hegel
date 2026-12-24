mod common;

use common::exec::self_test;
use hegel::generators::{self as gs, Generator};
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

fn observed_cases(test: impl FnMut(hegel::TestCase) + 'static) -> Vec<Value> {
    let (records, listener) = collect();
    let _listener = add_listener(listener);
    hegel::Hegel::new(test)
        .settings(
            hegel::Settings::new()
                .test_cases(20)
                .database(None)
                .suppress_health_check(hegel::HealthCheck::all()),
        )
        .run();
    let records = records.lock().unwrap();
    records
        .iter()
        .filter(|record| record["type"] == "test_case")
        .cloned()
        .collect()
}

fn argument_names(case: &Value) -> Vec<&str> {
    case["arguments"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect()
}

#[test]
fn test_observed_case_records_each_draw_and_its_timing() {
    let cases = observed_cases(|tc| {
        tc.draw_named("x", gs::integers::<i32>());
        tc.draw_named("flag", gs::booleans());
    });
    assert!(!cases.is_empty());
    for case in &cases {
        assert_eq!(argument_names(case), ["flag_1", "x_1"], "{case}");
        let x = case["arguments"]["x_1"].as_i64().unwrap();
        let flag = case["arguments"]["flag_1"].as_bool().unwrap();
        assert_eq!(
            case["representation"].as_str().unwrap(),
            format!("let x_1 = {x};\nlet flag_1 = {flag};")
        );
        let timing = case["timing"].as_object().unwrap();
        for key in ["generate:x_1", "generate:flag_1", "execute:test"] {
            assert!(timing[key].as_f64().unwrap() >= 0.0, "{case}");
        }
        assert!(!case["metadata"]["sys.argv"].as_array().unwrap().is_empty());
    }
}

#[test]
fn test_nested_draws_belong_to_the_outer_argument() {
    let cases = observed_cases(|tc| {
        tc.draw_named("xs", gs::vecs(gs::integers::<u8>()).max_size(3));
    });
    for case in &cases {
        assert_eq!(argument_names(case), ["xs_1"], "{case}");
        assert!(case["arguments"]["xs_1"].is_array(), "{case}");
    }
}

#[test]
fn test_a_value_without_json_is_recorded_as_its_printed_text() {
    let cases = observed_cases(|tc| {
        tc.draw_named("x", gs::integers::<u8>().map(|x| x / 2));
        tc.draw_named("xs", gs::vecs(gs::just(1u8)).min_size(1).max_size(1));
    });
    for case in &cases {
        assert!(
            case["arguments"]["x_1"]
                .as_str()
                .unwrap()
                .parse::<u8>()
                .is_ok(),
            "{case}"
        );
        assert_eq!(case["arguments"]["xs_1"], "[1]", "{case}");
    }
}

#[test]
fn test_argument_text_is_escaped_and_keeps_line_breaks() {
    let cases = observed_cases(|tc| {
        tc.draw_named("s", gs::just("a\"b\\c".to_string()));
        tc.draw_named("xs", gs::just(vec![u64::MAX; 8]));
    });
    for case in &cases {
        assert_eq!(case["arguments"]["s_1"], r#""a\"b\\c""#, "{case}");
        assert!(case["arguments"]["xs_1"].as_str().unwrap().contains('\n'));
    }
}

#[test]
fn test_draws_on_a_clone_join_the_case_observation() {
    let cases = observed_cases(|tc| {
        let worker = tc.clone();
        std::thread::spawn(move || {
            worker.draw_named("y", gs::booleans());
        })
        .join()
        .unwrap();
        tc.draw_named("x", gs::booleans());
    });
    for case in &cases {
        assert_eq!(argument_names(case), ["x_1", "y_1"], "{case}");
        let timing = case["timing"].as_object().unwrap();
        assert!(timing.contains_key("generate:y_1"), "{case}");
    }
}

fn rejected(case: &Value) -> bool {
    case["status_reason"] == "failed to satisfy an assumption"
}

#[test]
fn test_assume_counts_each_evaluation_and_locates_the_rejection() {
    let line = line!() + 3;
    let cases = observed_cases(|tc| {
        let keep = tc.draw_named("keep", gs::booleans());
        tc.assume(keep);
    });
    let prefix = format!("{}:{line}:", file!());
    assert!(cases.iter().any(rejected));
    assert!(cases.iter().any(|case| !rejected(case)));
    for case in &cases {
        let keep = case["arguments"]["keep_1"].as_bool().unwrap();
        let predicates = case["metadata"]["predicates"].as_object().unwrap();
        assert_eq!(predicates.len(), 1, "{case}");
        let (label, counts) = predicates.iter().next().unwrap();
        assert!(
            label.starts_with(&format!("assume() at {prefix}")),
            "{case}"
        );
        assert_eq!(counts["satisfied"], u64::from(keep), "{case}");
        assert_eq!(counts["unsatisfied"], u64::from(!keep), "{case}");
        assert_eq!(rejected(case), !keep, "{case}");
        let location = &case["metadata"]["status_reason_location"];
        if keep {
            assert!(location.is_null(), "{case}");
        } else {
            assert!(location.as_str().unwrap().starts_with(&prefix), "{case}");
        }
    }
}

#[test]
fn test_reject_counts_an_unsatisfied_predicate() {
    let cases = observed_cases(|tc| {
        if tc.draw_named("drop", gs::booleans()) {
            tc.reject();
        }
    });
    let dropped: Vec<&Value> = cases.iter().filter(|case| rejected(case)).collect();
    assert!(!dropped.is_empty());
    for case in dropped {
        let predicates = case["metadata"]["predicates"].as_object().unwrap();
        let (label, counts) = predicates.iter().next().unwrap();
        assert!(label.starts_with("reject() at "), "{case}");
        assert_eq!(counts["unsatisfied"], 1, "{case}");
        let location = case["metadata"]["status_reason_location"].as_str().unwrap();
        assert!(label.ends_with(location), "{case}");
    }
}

#[test]
fn test_a_rejection_by_hegel_has_a_reason_but_no_predicate_or_location() {
    let cases = observed_cases(|tc| {
        if tc.draw_named("drop", gs::booleans()) {
            tc.draw_silent(gs::integers::<u8>().filter(|_| false));
        }
    });
    let dropped: Vec<&Value> = cases.iter().filter(|case| rejected(case)).collect();
    assert!(!dropped.is_empty());
    for case in dropped {
        assert!(
            case["metadata"]["status_reason_location"].is_null(),
            "{case}"
        );
        assert_eq!(
            case["metadata"]["predicates"],
            serde_json::json!({}),
            "{case}"
        );
    }
}

#[test]
fn test_every_case_shares_the_import_time() {
    let cases = observed_cases(|tc| {
        tc.draw(gs::booleans());
    });
    let imported_at = cases[0]["metadata"]["imported_at"].as_f64().unwrap();
    assert!(imported_at > 0.0);
    for case in &cases {
        assert_eq!(case["metadata"]["imported_at"], imported_at, "{case}");
    }
}

#[test]
fn test_a_top_level_silent_draw_is_observed() {
    let cases = observed_cases(|tc| {
        tc.draw_silent(gs::integers::<u8>());
        tc.draw_silent(gs::integers::<u8>().map(|x| x / 2));
        tc.draw_silent(gs::vecs(gs::integers::<u8>()).max_size(2));
    });
    for case in &cases {
        assert_eq!(
            argument_names(case),
            ["draw_silent", "draw_silent_3"],
            "{case}"
        );
        assert!(case["arguments"]["draw_silent"].is_u64(), "{case}");
        assert!(case["arguments"]["draw_silent_3"].is_array(), "{case}");
        let timing = case["timing"].as_object().unwrap();
        for key in [
            "generate:draw_silent",
            "generate:draw_silent_2",
            "generate:draw_silent_3",
        ] {
            assert!(timing.contains_key(key), "{case}");
        }
    }
}

#[derive(Default)]
struct Counter {
    value: u64,
}

#[hegel::state_machine]
impl Counter {
    #[rule]
    fn add(&mut self, tc: hegel::TestCase) {
        let step = tc.draw(gs::integers::<u8>());
        self.value += u64::from(step);
    }

    #[invariant]
    fn bounded(&self, tc: hegel::TestCase) {
        let limit = tc.draw(gs::just(u64::MAX));
        assert!(self.value <= limit);
    }
}

struct SharedCounter;

#[hegel::concurrent_state_machine]
impl SharedCounter {
    #[rule]
    fn add(&self, tc: hegel::TestCase) {
        let step = tc.draw(gs::integers::<u8>());
        tc.note(&step.to_string());
    }

    #[invariant]
    fn bounded(&self, _tc: hegel::TestCase) {}
}

fn assert_step_timings(cases: &[Value]) {
    let timing_keys: Vec<&String> = cases
        .iter()
        .flat_map(|case| case["timing"].as_object().unwrap().keys())
        .collect();
    for key in [
        "generate:rule:add",
        "execute:rule:add",
        "execute:invariant:bounded",
    ] {
        assert!(
            timing_keys.iter().any(|k| *k == key),
            "{key} in {timing_keys:?}"
        );
    }
    for case in cases {
        let timing = case["timing"].as_object().unwrap();
        let rule_ran = timing.contains_key("execute:rule:add");
        assert_eq!(timing.contains_key("generate:rule:add"), rule_ran, "{case}");
        assert!(!timing.contains_key("generate:step"), "{case}");
        if rule_ran {
            assert!(!argument_names(case).is_empty(), "{case}");
        }
    }
}

#[test]
fn test_a_state_machine_times_its_rules_and_invariants() {
    let cases = observed_cases(|tc| hegel::stateful::machine(Counter::default()).run(tc));
    assert_step_timings(&cases);
}

#[test]
fn test_a_concurrent_state_machine_times_its_rules_and_invariants() {
    let cases = observed_cases(|tc| {
        hegel::stateful::machine(SharedCounter)
            .max_concurrency(2)
            .run_concurrent(tc)
    });
    assert_step_timings(&cases);
}

#[test]
fn test_each_call_site_is_a_predicate_of_its_own() {
    let cases = observed_cases(|tc| {
        tc.assume(true);
        tc.assume(true);
    });
    for case in &cases {
        let predicates = case["metadata"]["predicates"].as_object().unwrap();
        assert_eq!(predicates.len(), 2, "{case}");
        for counts in predicates.values() {
            assert_eq!(counts["satisfied"], 1, "{case}");
        }
    }
}
