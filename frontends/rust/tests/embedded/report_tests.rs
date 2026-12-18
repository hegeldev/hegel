use super::*;
use serde_json::json;
use std::fs;
use tempfile::TempDir;

fn case(property: &str, start: f64, status: &str) -> serde_json::Value {
    json!({
        "type": "test_case",
        "property": property,
        "run_start": start,
        "status": status,
        "status_reason": "",
        "representation": "",
        "how_generated": "during generate phase",
        "features": {},
        "timing": {"execute:test": 0.001},
        "metadata": {"choice_spans": null},
        "coverage": null,
    })
}

fn write(dir: &Path, name: &str, records: &[serde_json::Value]) {
    let text: Vec<String> = records.iter().map(|r| r.to_string()).collect();
    fs::write(dir.join(name), text.join("\n") + "\n").unwrap();
}

fn failing_run(start: f64) -> Vec<serde_json::Value> {
    let mut records = Vec::new();
    for i in 0..8 {
        let mut r = case("p", start, "passed");
        r["representation"] = json!(if i < 4 {
            "same".to_string()
        } else {
            format!("input {i}")
        });
        r["features"] = json!({"alter_ok:Discriminant(1)": "", "err:boom": ""});
        records.push(r);
    }
    for _ in 0..2 {
        let mut r = case("p", start, "gave_up");
        r["features"] = json!({"create_failed": ""});
        records.push(r);
    }
    let mut slow = case("p", start, "passed");
    slow["timing"] = json!({"execute:test": 0.5, "note": "x"});
    slow["representation"] = json!("slow");
    records.push(slow);
    let mut found = case("p", start, "failed");
    found["representation"] = json!("a long failing input");
    found["metadata"] = json!({"interesting_origin": "Panic at t.rs:1:1", "choice_spans": [1]});
    records.push(found);
    let mut minimal = case("p", start, "failed");
    minimal["how_generated"] = json!("minimal failing test case");
    minimal["representation"] = json!("short");
    minimal["metadata"] = json!({
        "interesting_origin": "Panic at t.rs:1:1",
        "traceback": "thread 'p' panicked at t.rs:1:1:\nboom",
        "reproduction_blob": "BLOB",
    });
    records.push(minimal);
    records
}

fn passing_run(start: f64) -> Vec<serde_json::Value> {
    let mut records = Vec::new();
    for i in 0..10 {
        let mut r = case("p", start, "passed");
        r["features"] = if i < 9 {
            json!({"err:boom": ""})
        } else {
            json!({})
        };
        records.push(r);
    }
    let mut gave = case("p", start, "gave_up");
    gave["status_reason"] = json!("too big");
    records.push(gave);
    records
}

fn options(detail: Detail, format: Format) -> Options {
    Options {
        detail,
        format,
        templates: None,
    }
}

#[test]
fn load_runs_reports_unreadable_and_empty_directories() {
    let dir = TempDir::new().unwrap();
    assert!(
        load_runs(&dir.path().join("missing"))
            .err()
            .unwrap()
            .starts_with("cannot read")
    );
    fs::write(dir.path().join("other.txt"), "x").unwrap();
    assert!(
        load_runs(dir.path())
            .err()
            .unwrap()
            .starts_with("no observability records")
    );
}

#[test]
fn load_runs_reports_the_line_of_bad_json() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("a_testcases.jsonl"), "\n{bad\n").unwrap();
    assert!(
        load_runs(dir.path())
            .err()
            .unwrap()
            .contains("a_testcases.jsonl:2:")
    );
}

#[test]
fn load_runs_reports_unreadable_files() {
    let dir = TempDir::new().unwrap();
    fs::create_dir(dir.path().join("x_info.jsonl")).unwrap();
    assert!(
        load_runs(dir.path())
            .err()
            .unwrap()
            .starts_with("cannot read")
    );
}

#[test]
fn load_runs_groups_records_into_runs() {
    let dir = TempDir::new().unwrap();
    write(
        dir.path(),
        "d_testcases.jsonl",
        &[
            case("p", 2.0, "passed"),
            case("p", 1.0, "passed"),
            case("q", 1.0, "passed"),
        ],
    );
    write(
        dir.path(),
        "d_info.jsonl",
        &[
            json!({"type": "info", "property": "p", "run_start": 2.0, "content": "stats"}),
            json!({"type": "alert", "property": "p", "run_start": 2.0}),
        ],
    );
    let runs = load_runs(dir.path()).unwrap();
    assert_eq!(runs.len(), 3);
    assert_eq!(runs[2].run_start, 2.0);
    assert_eq!(runs[2].summarise().statistics.as_deref(), Some("stats"));
}

#[test]
fn summarise_counts_a_failing_run() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "d_testcases.jsonl", &failing_run(1.0));
    let summary = load_runs(dir.path()).unwrap()[0].summarise();
    assert_eq!(summary.cases, 12);
    assert_eq!(summary.passed, 9);
    assert_eq!(summary.gave_up, 2);
    assert_eq!(summary.outcome, "failed");
    assert_eq!(summary.first_failure_at, Some(12));
    assert_eq!(summary.gave_up_reasons[0].label, "(no reason recorded)");
    assert_eq!(summary.gave_up_features[0].label, "create_failed");
    let failure = &summary.failures[0];
    assert_eq!(failure.message, "boom");
    assert_eq!((failure.found_chars, failure.minimal_chars), (20, 5));
    assert_eq!(failure.reproduction_blob.as_deref(), Some("BLOB"));
    let inputs = summary.inputs.unwrap();
    assert_eq!(
        (
            inputs.recorded,
            inputs.distinct,
            inputs.repeats,
            inputs.max_repeat
        ),
        (10, 7, 3, 4)
    );
    assert!(summary.data.choice_spans);
    assert!(!summary.data.coverage);
    assert_eq!(summary.timing.len(), 1);
    assert_eq!(summary.timing[0].max, 500.0);
}

#[test]
fn summarise_uses_the_found_case_without_a_shrunk_one() {
    let dir = TempDir::new().unwrap();
    let mut found = case("p", 1.0, "failed");
    found["metadata"] = json!({"traceback": "no newline here"});
    found["coverage"] = json!({"f.rs": [1]});
    let mut gave = case("p", 1.0, "gave_up");
    gave["coverage"] = json!("no_coverage_info");
    write(dir.path(), "d_testcases.jsonl", &[found, gave]);
    let summary = load_runs(dir.path()).unwrap()[0].summarise();
    assert_eq!(summary.failures[0].message, "no newline here");
    assert_eq!(summary.failures[0].origin, "");
    assert_eq!(summary.gave_up_features[0].label, "(none)");
    assert!(summary.data.coverage);
    assert!(summary.inputs.is_none());
}

#[test]
fn summarise_handles_an_empty_run() {
    let dir = TempDir::new().unwrap();
    write(
        dir.path(),
        "d_info.jsonl",
        &[json!({"type": "info", "property": "p", "run_start": 1.0, "content": "c"})],
    );
    let summary = load_runs(dir.path()).unwrap()[0].summarise();
    assert_eq!(summary.cases, 0);
    assert_eq!(summary.gave_up_share, 0.0);
}

#[test]
fn report_flags_and_compares_runs_in_one_directory() {
    let dir = TempDir::new().unwrap();
    let mut records = passing_run(1.0);
    records.extend(failing_run(2.0));
    write(dir.path(), "d_testcases.jsonl", &records);
    let report = Report::from_dir(dir.path(), None, &["boom".to_string()]).unwrap();
    let p = &report.properties[0];
    let kinds: Vec<&str> = p.flags.iter().map(|f| f.kind.as_str()).collect();
    assert_eq!(
        kinds[..6],
        ["FAIL", "LOOK", "GAVE_UP", "REPEATS", "LABEL", "SLOW"]
    );
    assert!(kinds[6..].iter().all(|k| *k == "CHANGE"));
    assert!(
        p.flags[2]
            .message
            .contains("all of them carry exactly the features `create_failed`")
    );
    assert_eq!(p.previous.as_ref().unwrap().run_start, 1.0);
    assert!(p.changes.iter().any(|c| c.measure == "gave up"));
    assert_eq!(p.missing, ["Coverage: not recorded."]);
}

#[test]
fn report_uses_the_against_directory_and_orders_failures_first() {
    let dir = TempDir::new().unwrap();
    let earlier = TempDir::new().unwrap();
    let mut records: Vec<_> = passing_run(5.0)
        .into_iter()
        .map(|mut r| {
            r["property"] = json!("a");
            r
        })
        .collect();
    records.extend(failing_run(5.0));
    write(dir.path(), "d_testcases.jsonl", &records);
    write(earlier.path(), "d_testcases.jsonl", &passing_run(1.0));
    let report = Report::from_dir(dir.path(), Some(earlier.path()), &[]).unwrap();
    assert_eq!(report.properties[0].current.property, "p");
    assert!(report.properties[0].previous.is_some());
    assert!(report.properties[1].previous.is_none());
    assert!(report.properties[1].missing[0].starts_with("No previous run"));
    assert!(report.against.is_some());
    assert!(Report::from_dir(dir.path(), Some(&dir.path().join("missing")), &[]).is_err());
}

#[test]
fn gave_up_flag_without_a_shared_feature_set() {
    let dir = TempDir::new().unwrap();
    let mut records = passing_run(1.0);
    let mut other = case("p", 1.0, "gave_up");
    other["features"] = json!({"x": ""});
    records.push(other);
    write(dir.path(), "d_testcases.jsonl", &records);
    let report = Report::from_dir(dir.path(), None, &[]).unwrap();
    let flag = report.properties[0]
        .flags
        .iter()
        .find(|f| f.kind == "GAVE_UP")
        .unwrap();
    assert!(!flag.message.contains("all of them"));
    assert!(
        report.properties[0]
            .missing
            .iter()
            .any(|m| m.starts_with("Repeated inputs"))
    );
    assert!(
        report.properties[0]
            .missing
            .iter()
            .any(|m| m.starts_with("Shrink steps"))
    );
}

#[test]
fn renders_every_template_and_json() {
    let dir = TempDir::new().unwrap();
    let mut records = passing_run(1.0);
    records.extend(failing_run(2.0));
    write(dir.path(), "d_testcases.jsonl", &records);
    let report = Report::from_dir(dir.path(), None, &[]).unwrap();
    let brief_md = report
        .render(&options(Detail::Brief, Format::Markdown))
        .unwrap();
    assert!(brief_md.contains("# p · FAILED at test case 12/12"));
    assert!(brief_md.contains("## Since the previous run"));
    let brief_txt = report
        .render(&options(Detail::Brief, Format::Text))
        .unwrap();
    assert!(brief_txt.contains("p: FAILED at test case 12 of 12"));
    let full_md = report
        .render(&options(Detail::Full, Format::Markdown))
        .unwrap();
    assert!(full_md.contains("### Gave up: 2 test cases"));
    let full_txt = report.render(&options(Detail::Full, Format::Text)).unwrap();
    assert!(full_txt.contains("reproduction blob: BLOB"));
    let json = report.render(&options(Detail::Full, Format::Json)).unwrap();
    assert!(json.contains("\"outcome\": \"failed\""));
}

#[test]
fn renders_a_clean_run_and_long_feature_lists() {
    let dir = TempDir::new().unwrap();
    let mut r = case("p", 1.0, "passed");
    let features: serde_json::Map<String, serde_json::Value> =
        (0..30).map(|i| (format!("f{i}"), json!(""))).collect();
    r["features"] = serde_json::Value::Object(features);
    write(dir.path(), "d_testcases.jsonl", &[r]);
    let report = Report::from_dir(dir.path(), None, &[]).unwrap();
    for detail in [Detail::Brief, Detail::Full] {
        for format in [Format::Text, Format::Markdown] {
            let text = report.render(&options(detail, format)).unwrap();
            assert!(text.contains('p'));
        }
    }
    assert!(
        report
            .render(&options(Detail::Full, Format::Text))
            .unwrap()
            .contains("... 5 more")
    );
}

#[test]
fn templates_directory_replaces_only_the_templates_it_holds() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "d_testcases.jsonl", &passing_run(1.0));
    let templates = TempDir::new().unwrap();
    fs::write(
        templates.path().join("brief.md"),
        "{{ report.properties | length }} properties",
    )
    .unwrap();
    fs::write(templates.path().join("full.md"), "{% for x in %}").unwrap();
    fs::create_dir(templates.path().join("brief.txt")).unwrap();
    let report = Report::from_dir(dir.path(), None, &[]).unwrap();
    let mut opts = options(Detail::Brief, Format::Markdown);
    opts.templates = Some(templates.path().to_path_buf());
    assert_eq!(report.render(&opts).unwrap(), "1 properties");
    opts.detail = Detail::Full;
    assert!(
        report
            .render(&opts)
            .unwrap_err()
            .starts_with("template full.md")
    );
    opts.format = Format::Text;
    assert!(report.render(&opts).unwrap().contains("hegel report"));
    opts.detail = Detail::Brief;
    assert!(report.render(&opts).unwrap_err().starts_with("cannot read"));
}

#[test]
fn helpers_format_numbers_and_lines() {
    assert_eq!(group_digits(0), "0");
    assert_eq!(group_digits(1234567), "1,234,567");
    assert_eq!(clip("short", 10), "short");
    assert_eq!(clip("a long line", 4), "a lo…");
    assert_eq!(clip("two\nlines", 10), "two…");
    assert_eq!(clip("", 3), "");
}

fn cli(dir: &Path, args: &[&str], preset: Option<&str>, terminal: bool) -> (String, i32) {
    let mut all = vec![dir.display().to_string()];
    all.extend(args.iter().map(|a| a.to_string()));
    run_cli(&all, preset, None, terminal)
}

#[test]
fn cli_picks_a_preset() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "d_testcases.jsonl", &failing_run(1.0));
    assert!(
        cli(dir.path(), &[], None, true)
            .0
            .starts_with("hegel report")
    );
    assert!(cli(dir.path(), &[], None, false).0.starts_with("# p"));
    assert!(
        cli(dir.path(), &[], Some("human"), false)
            .0
            .starts_with("hegel report")
    );
    assert!(
        cli(dir.path(), &["--agent"], Some("human"), true)
            .0
            .starts_with("# p")
    );
    assert!(
        cli(dir.path(), &["--human"], None, false)
            .0
            .starts_with("hegel report")
    );
    assert!(
        cli(dir.path(), &["--full"], Some("agent"), true)
            .0
            .starts_with("# Hegel report")
    );
    assert!(
        cli(dir.path(), &["--brief", "--format", "text"], None, true)
            .0
            .starts_with("p: FAILED")
    );
    assert!(
        cli(dir.path(), &["--format", "json"], None, true)
            .0
            .starts_with('{')
    );
    assert!(
        cli(
            dir.path(),
            &["--format", "md", "--look", "boom"],
            None,
            true
        )
        .0
        .contains("LOOK")
    );
    assert!(
        cli(dir.path(), &["--format", "txt"], None, true)
            .0
            .starts_with("hegel report")
    );
    assert!(
        cli(dir.path(), &["--format", "markdown"], None, false)
            .0
            .starts_with("# p")
    );
}

#[test]
fn cli_reads_templates_and_against() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "d_testcases.jsonl", &failing_run(2.0));
    let earlier = TempDir::new().unwrap();
    write(earlier.path(), "d_testcases.jsonl", &passing_run(1.0));
    let templates = TempDir::new().unwrap();
    fs::write(templates.path().join("brief.md"), "custom").unwrap();
    let (text, code) = cli(
        dir.path(),
        &[
            "--agent",
            "--templates",
            &templates.path().display().to_string(),
        ],
        None,
        true,
    );
    assert_eq!((text.as_str(), code), ("custom", 0));
    let args = vec![dir.path().display().to_string(), "--agent".to_string()];
    assert_eq!(
        run_cli(&args, None, Some(templates.path().to_path_buf()), true).0,
        "custom"
    );
    let (text, code) = cli(
        dir.path(),
        &[
            "--agent",
            "--against",
            &earlier.path().display().to_string(),
        ],
        None,
        true,
    );
    assert_eq!(code, 0);
    assert!(text.contains("Since the previous run"));
}

#[test]
fn cli_reports_usage_and_errors() {
    let dir = TempDir::new().unwrap();
    let (help, code) = run_cli(&["--help".to_string()], None, None, true);
    assert_eq!(code, 0);
    assert!(help.starts_with("usage: hegel-report"));
    for (args, message) in [
        (vec!["--format"], "--format needs a value"),
        (vec!["--format", "yaml"], "unknown format `yaml`"),
        (vec!["--bogus"], "unknown option `--bogus`"),
        (vec!["a", "b"], "unexpected argument `b`"),
    ] {
        let args: Vec<String> = args.into_iter().map(String::from).collect();
        let (text, code) = run_cli(&args, None, None, true);
        assert_eq!(code, 2);
        assert!(text.contains(message), "{text}");
    }
    let (text, code) = cli(&dir.path().join("missing"), &[], None, true);
    assert_eq!(code, 2);
    assert!(text.starts_with("hegel-report: cannot read"));
}

#[test]
fn template_render_errors_name_the_template() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "d_testcases.jsonl", &passing_run(1.0));
    let templates = TempDir::new().unwrap();
    fs::write(templates.path().join("brief.md"), "{{ 1 | clip }}").unwrap();
    let report = Report::from_dir(dir.path(), None, &[]).unwrap();
    let mut opts = options(Detail::Brief, Format::Markdown);
    opts.templates = Some(templates.path().to_path_buf());
    assert!(
        report
            .render(&opts)
            .unwrap_err()
            .starts_with("template brief.md")
    );
}

#[test]
fn compares_runs_that_never_gave_up_and_recorded_coverage() {
    let dir = TempDir::new().unwrap();
    let mut records = Vec::new();
    for start in [1.0, 2.0] {
        let mut r = case("p", start, "passed");
        r["coverage"] = json!({"src/lib.rs": [1, 2]});
        records.push(r);
    }
    write(dir.path(), "d_testcases.jsonl", &records);
    let report = Report::from_dir(dir.path(), None, &[]).unwrap();
    let property = &report.properties[0];
    assert!(property.changes.iter().all(|c| c.measure != "gave up"));
    assert!(property.missing.iter().all(|m| !m.starts_with("Coverage")));
}
