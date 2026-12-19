mod common;

use common::exec::self_test;
use hegel::generators as gs;

#[test]
fn test_default_runs_100_test_cases() {
    let mut count = 0;

    hegel::hegel(|tc| {
        let _ = tc.draw(gs::integers::<i32>());
        count += 1;
    });

    assert_eq!(count, 100);
}

#[test]
fn test_settings_default_trait() {
    let settings = hegel::Settings::default();
    let mut count = 0;

    hegel::Hegel::new(|tc| {
        let _ = tc.draw(gs::integers::<i32>());
        count += 1;
    })
    .settings(settings)
    .run();

    assert_eq!(count, 100);
}

#[test]
fn test_settings_verbosity() {
    let mut count = 0;

    hegel::Hegel::new(|tc| {
        let _ = tc.draw(gs::integers::<i32>());
        count += 1;
    })
    .settings(
        hegel::Settings::new()
            .verbosity(hegel::Verbosity::Quiet)
            .test_cases(10),
    )
    .run();

    assert_eq!(count, 10);
}

/// Fixture for `test_hegel_test_cases_env_sets_the_starting_value`, run
/// via self-exec with `HEGEL_TEST_CASES=7`: settings that leave
/// `test_cases` to the profile pick the variable's value up.
#[test]
#[ignore = "fixture: run via exec::self_test"]
fn env_test_cases_fixture() {
    let mut count = 0;
    hegel::Hegel::new(|tc| {
        tc.draw(gs::integers::<i32>());
        count += 1;
    })
    .settings(hegel::Settings::new().database(None))
    .run();
    assert_eq!(count, 7);
}

#[test]
fn test_hegel_test_cases_env_sets_the_starting_value() {
    self_test("env_test_cases_fixture")
        .env("HEGEL_TEST_CASES", "7")
        .run();
}

/// Fixture for `test_hegel_test_cases_compiled_in_beats_the_env`, run via
/// self-exec with `HEGEL_TEST_CASES=7`: an explicit `test_cases(100)` is
/// compiled in and keeps its value.
#[test]
#[ignore = "fixture: run via exec::self_test"]
fn env_test_cases_compiled_in_fixture() {
    let mut count = 0;
    hegel::Hegel::new(|tc| {
        tc.draw(gs::integers::<i32>());
        count += 1;
    })
    .settings(hegel::Settings::new().test_cases(100).database(None))
    .run();
    assert_eq!(count, 100);
}

#[test]
fn test_hegel_test_cases_compiled_in_beats_the_env() {
    self_test("env_test_cases_compiled_in_fixture")
        .env("HEGEL_TEST_CASES", "7")
        .run();
}

/// Fixture for `test_hegel_malformed_env_var_fails_settings_creation`, run
/// via self-exec with `HEGEL_TEST_CASES=lots`: creating the settings fails
/// with the engine's message naming the variable.
#[test]
#[ignore = "fixture: run via exec::self_test"]
fn env_malformed_fixture() {
    hegel::Settings::new();
}

#[test]
fn test_hegel_malformed_env_var_fails_settings_creation() {
    self_test("env_malformed_fixture")
        .env("HEGEL_TEST_CASES", "lots")
        .expect_failure(r#"HEGEL_TEST_CASES must be a positive integer, got "lots""#)
        .run();
}

/// Fixture for the `test_hegel_*_env_sets_the_starting_value` tests below,
/// run via self-exec: prints the settings the `default` profile resolves to
/// under whatever variables the parent set, so the parent can read each
/// resolved field back.
#[test]
#[ignore = "fixture: run via exec::self_test"]
fn env_resolved_settings_fixture() {
    println!("SETTINGS:{:?}", hegel::Settings::new());
}

fn resolved_settings_with(vars: &[(&str, &str)]) -> String {
    let mut cmd = self_test("env_resolved_settings_fixture");
    for (key, value) in vars {
        cmd = cmd.env(key, value);
    }
    let output = cmd.run();
    let line = output
        .stdout
        .lines()
        .find(|line| line.starts_with("SETTINGS:"))
        .unwrap_or_else(|| panic!("no settings line in {}", output.stdout));
    line.to_string()
}

#[test]
fn test_hegel_verbosity_env_sets_the_starting_value() {
    let settings = resolved_settings_with(&[("HEGEL_VERBOSITY", "quiet")]);
    assert!(settings.contains("verbosity: Quiet"), "{settings}");
}

#[test]
fn test_hegel_backend_env_sets_the_starting_value() {
    let settings = resolved_settings_with(&[("HEGEL_BACKEND", "urandom")]);
    assert!(settings.contains("backend: Urandom"), "{settings}");
}

#[test]
fn test_hegel_report_multiple_failures_env_sets_the_starting_value() {
    let settings = resolved_settings_with(&[("HEGEL_REPORT_MULTIPLE_FAILURES", "yes")]);
    assert!(
        settings.contains("report_multiple_failures: true"),
        "{settings}"
    );
}

#[test]
fn test_hegel_phases_env_sets_the_starting_value() {
    let settings = resolved_settings_with(&[("HEGEL_PHASES", "explicit,generate")]);
    assert!(
        settings.contains("phases: [Explicit, Generate]"),
        "{settings}"
    );
    let settings = resolved_settings_with(&[("HEGEL_PHASES", "none")]);
    assert!(settings.contains("phases: []"), "{settings}");
}

#[test]
fn test_hegel_suppress_health_check_env_sets_the_starting_value() {
    let settings =
        resolved_settings_with(&[("HEGEL_SUPPRESS_HEALTH_CHECK", "too_slow,filter_too_much")]);
    assert!(
        settings.contains("suppress_health_check: [FilterTooMuch, TooSlow]"),
        "{settings}"
    );
    let settings = resolved_settings_with(&[("HEGEL_SUPPRESS_HEALTH_CHECK", "all")]);
    assert!(
        settings.contains(
            "suppress_health_check: [FilterTooMuch, TooSlow, TestCasesTooLarge, LargeInitialTestCase]"
        ),
        "{settings}"
    );
}

#[test]
fn test_hegel_malformed_list_env_var_fails_settings_creation() {
    self_test("env_resolved_settings_fixture")
        .env("HEGEL_PHASES", "generate,explain")
        .expect_failure(r#"HEGEL_PHASES does not recognise "explain""#)
        .run();
    self_test("env_resolved_settings_fixture")
        .env("HEGEL_SUPPRESS_HEALTH_CHECK", "all,too_slow")
        .expect_failure(r#""all" must be the only element of HEGEL_SUPPRESS_HEALTH_CHECK"#)
        .run();
    self_test("env_resolved_settings_fixture")
        .env("HEGEL_VERBOSITY", "loud")
        .expect_failure(r#"HEGEL_VERBOSITY must be quiet, normal, verbose or debug, got "loud""#)
        .run();
}

fn run_failing_test_with_default_database(key: &str) {
    let result = std::panic::catch_unwind(|| {
        hegel::Hegel::new(|tc: hegel::TestCase| {
            tc.draw(gs::integers::<i32>());
            panic!("stored failure");
        })
        .__database_key(key.to_string())
        .settings(hegel::Settings::new().test_cases(1))
        .run();
    });
    assert!(result.is_err());
}

/// Fixture for `test_hegel_database_env_relocates_database`, run via
/// self-exec with `HEGEL_DATABASE=env-relocated-db`: the failing example
/// must be stored under that directory instead of the default `.hegel/`.
#[test]
#[ignore = "fixture: run via exec::self_test"]
fn env_database_path_fixture() {
    run_failing_test_with_default_database("env_database_path_fixture");
    assert!(std::path::Path::new("env-relocated-db").is_dir());
}

#[test]
fn test_hegel_database_env_relocates_database() {
    self_test("env_database_path_fixture")
        .env("HEGEL_DATABASE", "env-relocated-db")
        .run();
}

/// Fixture for `test_hegel_database_env_disables_database`, run via
/// self-exec with `HEGEL_DATABASE=disabled`: no default `.hegel/` database
/// may be created even though the settings leave the database unset.
#[test]
#[ignore = "fixture: run via exec::self_test"]
fn env_database_disabled_fixture() {
    run_failing_test_with_default_database("env_database_disabled_fixture");
    assert!(!std::path::Path::new(".hegel").exists());
}

#[test]
fn test_hegel_database_env_disables_database() {
    self_test("env_database_disabled_fixture")
        .env("HEGEL_DATABASE", "disabled")
        .run();
}

#[test]
fn test_hegel_observability_env_sets_the_starting_value() {
    let settings = resolved_settings_with(&[("HEGEL_OBSERVABILITY", "records")]);
    assert!(
        settings.contains("observability: Path(\"records\")"),
        "{settings}"
    );
    let settings = resolved_settings_with(&[("HEGEL_OBSERVABILITY", "1")]);
    assert!(settings.contains("observability: Default"), "{settings}");
    let settings = resolved_settings_with(&[("HEGEL_OBSERVABILITY", "disabled")]);
    assert!(settings.contains("observability: Disabled"), "{settings}");
}

#[test]
fn test_hegel_observability_phases_env_sets_the_starting_value() {
    let settings = resolved_settings_with(&[("HEGEL_OBSERVABILITY_PHASES", "reuse,shrink")]);
    assert!(
        settings.contains("observability_phases: [Reuse, Shrink]"),
        "{settings}"
    );
}

fn run_passing_test(settings: hegel::Settings) {
    hegel::Hegel::new(|tc: hegel::TestCase| {
        tc.draw(gs::booleans());
    })
    .settings(settings.test_cases(5).database(None))
    .run();
}

fn assert_observability_records_in(dir: &str) {
    let names: Vec<String> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("no observability directory {dir}: {e}"))
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    for suffix in ["_testcases.jsonl", "_info.jsonl"] {
        assert!(
            names.iter().any(|name| name.ends_with(suffix)),
            "no *{suffix} in {dir}: {names:?}"
        );
    }
}

/// Fixture for `test_hegel_observability_env_writes_records`, run via
/// self-exec with `HEGEL_OBSERVABILITY=env-observed`: the run must write its
/// records there although the settings never set `observability`.
#[test]
#[ignore = "fixture: run via exec::self_test"]
fn env_observability_path_fixture() {
    run_passing_test(hegel::Settings::new());
    assert_observability_records_in("env-observed");
}

#[test]
fn test_hegel_observability_env_writes_records() {
    self_test("env_observability_path_fixture")
        .env("HEGEL_OBSERVABILITY", "env-observed")
        .run();
}

#[test]
fn test_observability_setting_writes_records() {
    run_passing_test(hegel::Settings::new().observability(Some("builder-observed".to_string())));
    assert_observability_records_in("builder-observed");
}

#[test]
fn test_observability_path_spelling_a_keyword_writes_to_that_directory() {
    run_passing_test(hegel::Settings::new().observability(Some("true".to_string())));
    assert_observability_records_in("true");
}

fn print_draws(settings: hegel::Settings) {
    hegel::Hegel::new(|tc| {
        println!("DRAW:{}", tc.draw(gs::integers::<u64>()));
    })
    .settings(settings.test_cases(32).database(None))
    .run();
}

/// Fixture for `test_hegel_seed_env_replaces_the_derived_seed`, run via
/// self-exec: prints the sequence a derandomized test with no fixed seed
/// draws, so the parent can tell whether `HEGEL_SEED` replaced the seed.
#[test]
#[ignore = "fixture: run via exec::self_test"]
fn env_seed_fixture() {
    print_draws(hegel::Settings::new().derandomize(true));
}

/// Fixture for `test_hegel_seed_compiled_in_beats_the_env`, run via
/// self-exec: prints the sequence a compiled-in seed of 4242 draws, which
/// `HEGEL_SEED` must leave alone.
#[test]
#[ignore = "fixture: run via exec::self_test"]
fn env_seed_compiled_in_fixture() {
    print_draws(hegel::Settings::new().seed(Some(4242)).derandomize(false));
}

fn seed_fixture_draws(fixture: &str, seed: Option<&str>) -> Vec<String> {
    let mut cmd = self_test(fixture).env_remove("HEGEL_SEED");
    if let Some(seed) = seed {
        cmd = cmd.env("HEGEL_SEED", seed);
    }
    cmd.run()
        .stdout
        .lines()
        .filter(|line| line.starts_with("DRAW:"))
        .map(str::to_string)
        .collect()
}

#[test]
fn test_hegel_seed_env_replaces_the_derived_seed() {
    let derived = seed_fixture_draws("env_seed_fixture", None);
    let seven = seed_fixture_draws("env_seed_fixture", Some("7"));
    let seven_again = seed_fixture_draws("env_seed_fixture", Some("7"));
    let nine = seed_fixture_draws("env_seed_fixture", Some("9"));
    assert_eq!(seven.len(), 32);
    assert_eq!(seven, seven_again);
    assert_ne!(seven, derived);
    assert_ne!(seven, nine);
}

#[test]
fn test_hegel_seed_compiled_in_beats_the_env() {
    let compiled_in = seed_fixture_draws("env_seed_compiled_in_fixture", None);
    let seven = seed_fixture_draws("env_seed_compiled_in_fixture", Some("7"));
    assert_eq!(compiled_in.len(), 32);
    assert_eq!(seven, compiled_in);
}

fn failing_property_with(settings: hegel::Settings) {
    hegel::Hegel::new(|tc: hegel::TestCase| {
        let n = tc.draw(gs::integers::<u8>().min_value(1));
        assert_eq!(n, 0);
    })
    .settings(settings.test_cases(1).derandomize(true).database(None))
    .run();
}

/// Fixture for `test_hegel_print_blob_env_turns_the_reproducer_off`, run
/// via self-exec: a failing property whose settings leave `print_blob` to
/// the profile, where it is on, so `HEGEL_PRINT_BLOB=false` is the only
/// thing that can remove the reproducer line from its output.
#[test]
#[ignore = "fixture: run via exec::self_test"]
fn env_print_blob_fixture() {
    failing_property_with(hegel::Settings::new());
}

/// Fixture for `test_hegel_print_blob_compiled_in_beats_the_env`, run via
/// self-exec: the same failing property with `print_blob` turned off in
/// its settings, which `HEGEL_PRINT_BLOB=true` must not turn back on.
#[test]
#[ignore = "fixture: run via exec::self_test"]
fn env_print_blob_compiled_in_fixture() {
    failing_property_with(hegel::Settings::new().print_blob(false));
}

const REPRODUCER_LINE: &str = r#"\.reproduce_failure\("[A-Za-z0-9+/=_-]+"\)"#;

fn assert_no_reproducer_line(output: &common::exec::RunOutput) {
    assert!(
        !output.stderr.contains("reproduce_failure("),
        "unexpected reproducer line:\n{}",
        output.stderr
    );
}

#[test]
fn test_hegel_print_blob_env_turns_the_reproducer_off() {
    self_test("env_print_blob_fixture")
        .env_remove("HEGEL_PRINT_BLOB")
        .expect_failure(REPRODUCER_LINE)
        .run();
    let without = self_test("env_print_blob_fixture")
        .env("HEGEL_PRINT_BLOB", "false")
        .expect_failure("assertion `left == right` failed")
        .run();
    assert_no_reproducer_line(&without);
}

/// Fixture for `test_hegel_nondeterminism_strictness_env_makes_flakiness_an_error`,
/// run via self-exec: a nondeterministic property whose settings leave
/// `nondeterminism_strictness` to the profile, where it is quiet, so
/// `HEGEL_NONDETERMINISM_STRICTNESS=error` is the only thing that can
/// make it abort.
#[test]
#[ignore = "fixture: run via exec::self_test"]
fn env_nondeterminism_strictness_fixture() {
    let mut counter = 0;
    hegel::Hegel::new(|tc: hegel::TestCase| {
        tc.draw(gs::integers::<i32>().min_value(counter));
        counter += 1;
    })
    .settings(hegel::Settings::new().database(None))
    .run();
}

#[test]
fn test_hegel_nondeterminism_strictness_env_makes_flakiness_an_error() {
    self_test("env_nondeterminism_strictness_fixture")
        .env_remove("HEGEL_NONDETERMINISM_STRICTNESS")
        .run();
    self_test("env_nondeterminism_strictness_fixture")
        .env("HEGEL_NONDETERMINISM_STRICTNESS", "error")
        .expect_failure("Your data generation is non-deterministic")
        .run();
}

/// Fixture for `test_hegel_stop_on_first_failure_env_runs_the_whole_budget`,
/// run via self-exec: a property failing on every odd input whose settings
/// leave `stop_on_first_failure` to the profile, where it is on, so
/// `HEGEL_STOP_ON_FIRST_FAILURE=false` is the only thing that can make the
/// run use its whole budget. Every executed case prints a marker line.
#[test]
#[ignore = "fixture: run via exec::self_test"]
fn env_stop_on_first_failure_fixture() {
    hegel::Hegel::new(|tc: hegel::TestCase| {
        let n = tc.draw(gs::integers::<u8>());
        eprintln!("STOP_ON_FIRST_FAILURE_CASE");
        assert!(n % 2 == 0, "odd input: {n}");
    })
    .settings(
        hegel::Settings::new()
            .test_cases(50)
            .phases([hegel::Phase::Generate])
            .derandomize(true)
            .database(None),
    )
    .run();
}

#[test]
fn test_hegel_stop_on_first_failure_env_runs_the_whole_budget() {
    let cases = |output: &common::exec::RunOutput| {
        output.stderr.matches("STOP_ON_FIRST_FAILURE_CASE").count()
    };
    let stopped = self_test("env_stop_on_first_failure_fixture")
        .env_remove("HEGEL_STOP_ON_FIRST_FAILURE")
        .expect_failure("odd input")
        .run();
    assert!(
        cases(&stopped) < 50,
        "expected the run to stop at the first failure, ran {} cases",
        cases(&stopped)
    );
    let whole = self_test("env_stop_on_first_failure_fixture")
        .env("HEGEL_STOP_ON_FIRST_FAILURE", "false")
        .expect_failure("odd input")
        .run();
    assert!(
        cases(&whole) > 50,
        "expected the run to use its whole budget, ran {} cases",
        cases(&whole)
    );
}

#[test]
fn test_hegel_print_blob_compiled_in_beats_the_env() {
    let with = self_test("env_print_blob_compiled_in_fixture")
        .env("HEGEL_PRINT_BLOB", "true")
        .expect_failure("assertion `left == right` failed")
        .run();
    assert_no_reproducer_line(&with);
}

#[test]
fn test_settings_verbosity_debug() {
    let mut count = 0;

    hegel::Hegel::new(|tc| {
        let _ = tc.draw(gs::booleans());
        count += 1;
    })
    .settings(
        hegel::Settings::new()
            .verbosity(hegel::Verbosity::Debug)
            .test_cases(1),
    )
    .run();

    assert_eq!(count, 1);
}

#[hegel::test(test_cases = 1, unbounded_choices = true)]
fn test_macro_accepts_unbounded_choices(tc: hegel::TestCase) {
    tc.draw(gs::booleans());
}
