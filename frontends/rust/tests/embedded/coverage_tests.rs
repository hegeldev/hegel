use super::*;
use crate::generators as gs;
use crate::{Hegel, Settings, TestCase};

fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let pairs: Vec<(String, String)> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    move |key| pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|a| a.to_string()).collect()
}

#[test]
fn isolation_comes_from_nextest_or_one_test_thread() {
    let nextest = env(&[("NEXTEST_EXECUTION_MODE", "process-per-test")]);
    assert_eq!(Isolation::detect(nextest, &[]), Isolation::ProcessPerTest);
    let shared = env(&[("NEXTEST_EXECUTION_MODE", "shared")]);
    assert_eq!(Isolation::detect(shared, &[]), Isolation::Shared);
    assert_eq!(
        Isolation::detect(env(&[]), &args(&["bin", "--test-threads=1"])),
        Isolation::SingleThread
    );
    assert_eq!(
        Isolation::detect(env(&[]), &args(&["bin", "--test-threads", "1"])),
        Isolation::SingleThread
    );
    assert_eq!(
        Isolation::detect(env(&[]), &args(&["bin", "--test-threads"])),
        Isolation::Shared
    );
    assert_eq!(
        Isolation::detect(env(&[("RUST_TEST_THREADS", "1")]), &[]),
        Isolation::SingleThread
    );
    assert_eq!(
        Isolation::detect(
            env(&[("RUST_TEST_THREADS", "1")]),
            &args(&["--test-threads=4"])
        ),
        Isolation::Shared
    );
    assert_eq!(Isolation::detect(env(&[]), &[]), Isolation::Shared);
    assert_eq!(Isolation::ProcessPerTest.name(), "process-per-test");
    assert_eq!(Isolation::SingleThread.name(), "single-thread");
    assert_eq!(Isolation::Shared.name(), "shared");
    warn_if_shared(Isolation::Shared);
    warn_if_shared(Isolation::SingleThread);
}

#[test]
fn buckets_follow_afl() {
    let bits: Vec<u8> = [0, 1, 2, 3, 4, 7, 8, 15, 16, 31, 32, 127, 128, u64::MAX]
        .iter()
        .map(|&d| bucket(d))
        .collect();
    assert_eq!(bits, [0, 1, 2, 4, 8, 8, 16, 16, 32, 32, 64, 64, 128, 128]);
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn md5_matches_the_reference_vectors() {
    assert_eq!(hex(&md5(b"")), "d41d8cd98f00b204e9800998ecf8427e");
    assert_eq!(hex(&md5(b"abc")), "900150983cd24fb0d6963f7d28e17f72");
    assert_eq!(
        hex(&md5(
            b"12345678901234567890123456789012345678901234567890123456789012345678901234567890"
        )),
        "57edf4a22be3c955ac49da2e2107b67a"
    );
    assert_eq!(name_ref("abc"), 0xb04fd23c98500190);
}

fn chunk(text: &str, compress: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let body = if compress {
        miniz_oxide::deflate::compress_to_vec_zlib(text.as_bytes(), 6)
    } else {
        text.as_bytes().to_vec()
    };
    out.push(text.len() as u8);
    out.push(if compress { body.len() as u8 } else { 0 });
    out.extend(body);
    out
}

#[test]
fn names_sections_hold_raw_and_compressed_chunks() {
    let mut section = chunk("main\x01helper", false);
    section.extend(chunk("_RNvCs0_5crate4func", true));
    section.extend([0, 0]);
    assert_eq!(
        parse_names(&section).unwrap(),
        ["main", "helper", "_RNvCs0_5crate4func"]
    );
    assert_eq!(parse_names(&[]).unwrap(), Vec::<String>::new());
    assert_eq!(parse_names(&[10, 0, b'a']), None);
    assert_eq!(parse_names(&[3, 3, 1, 2, 3]), None);
    assert_eq!(parse_names(&[0x80]), None);
    assert_eq!(parse_names(&[0xff; 11]), None);
}

fn record(name_ref: u64, relative: i64, counters: u32, size: usize, at: usize) -> Vec<u8> {
    let mut out = vec![0u8; size];
    out[0..8].copy_from_slice(&name_ref.to_le_bytes());
    out[16..24].copy_from_slice(&relative.to_le_bytes());
    out[at..at + 4].copy_from_slice(&counters.to_le_bytes());
    out
}

#[test]
fn data_records_point_into_the_counter_section() {
    let data_at = 0x1000;
    let counters_at = 0x2000..0x2000 + 8 * 6;
    let mut data = record(7, 0x1000, 2, 64, 48);
    data.extend(record(9, 0x2010 - 0x1040, 4, 64, 48));
    assert_eq!(
        parse_records(&data, data_at, counters_at.clone()).unwrap(),
        [
            Record {
                name_ref: 7,
                counters: 0..2
            },
            Record {
                name_ref: 9,
                counters: 2..6
            },
        ]
    );
    let old = record(5, 0x1000, 1, 48, 40);
    assert_eq!(
        parse_records(&old, data_at, counters_at.clone()).unwrap(),
        [Record {
            name_ref: 5,
            counters: 0..1
        }]
    );
    let outside = record(7, 0x5000, 2, 64, 48);
    assert_eq!(parse_records(&outside, data_at, counters_at.clone()), None);
    let empty = record(7, 0x1000, 0, 64, 48);
    assert_eq!(parse_records(&empty, data_at, counters_at.clone()), None);
    let unaligned = record(7, 0x1004, 1, 64, 48);
    assert_eq!(
        parse_records(&unaligned, data_at, counters_at.clone()),
        None
    );
    let before = record(7, -0x2000, 1, 64, 48);
    assert_eq!(parse_records(&before, data_at, counters_at.clone()), None);
    assert_eq!(parse_records(&[], data_at, counters_at.clone()), None);
    assert_eq!(parse_records(&[0; 10], data_at, counters_at), None);
}

#[test]
fn names_are_demangled_and_filtered() {
    assert_eq!(demangle("_RNvCs0_5crate4func"), "crate::func");
    assert_eq!(demangle("sqlite3.c;vdbeExec"), "sqlite3.c;vdbeExec");
    assert_eq!(crate_of("hegel::run"), "hegel");
    assert_eq!(
        crate_of("<serde_json::Value as core::fmt::Debug>::fmt"),
        "serde_json"
    );
    assert_eq!(crate_of("<&mine::T>::f"), "mine");
    assert_eq!(crate_of("sqlite3VdbeExec"), "");
    assert!(tracked("mine::f", &[]));
    assert!(tracked("sqlite3VdbeExec", &[]));
    assert!(!tracked("hegel_c::native::run", &[]));
    let filter = parse_filter(Some(" sqlite3 ,, vdbe".to_string()));
    assert_eq!(filter, ["sqlite3", "vdbe"]);
    assert!(tracked("sqlite3VdbeExec", &filter));
    assert!(!tracked("mine::f", &filter));
    assert!(parse_filter(None).is_empty());
}

#[test]
fn functions_pair_records_with_their_names() {
    let names = ["_RNvCs0_5crate4func".to_string(), "c_func".to_string()];
    let records = vec![
        Record {
            name_ref: name_ref("c_func"),
            counters: 0..2,
        },
        Record {
            name_ref: 1,
            counters: 2..3,
        },
        Record {
            name_ref: name_ref("_RNvCs0_5crate4func"),
            counters: 3..4,
        },
    ];
    assert_eq!(
        functions(records, &names),
        [
            Function {
                name: "c_func".into(),
                counters: 0..2
            },
            Function {
                name: "crate::func".into(),
                counters: 3..4
            },
        ]
    );
}

fn tracker() -> Tracker {
    Tracker::new(
        vec![
            Function {
                name: "mine::a".into(),
                counters: 0..2,
            },
            Function {
                name: "hegel::engine".into(),
                counters: 2..3,
            },
            Function {
                name: "mine::b".into(),
                counters: 3..5,
            },
            Function {
                name: "mine::never".into(),
                counters: 5..6,
            },
        ],
        &[],
    )
}

#[test]
fn trackers_count_new_buckets_once() {
    let mut tracker = tracker();
    let mut counters = vec![0u64; 6];
    tracker.before_case(&counters);
    counters[0] = 1;
    counters[2] = 5;
    counters[4] = 3;
    let first = tracker.after_case(&counters);
    assert_eq!(
        first,
        CaseCoverage {
            hit: 2,
            new_features: 2,
            new_ids: vec!["mine::a#0".into(), "mine::b#1".into()],
        }
    );
    assert_eq!(
        first.to_json(),
        r#"{"hit":2,"new_features":2,"new_ids":["mine::a#0","mine::b#1"]}"#
    );
    tracker.before_case(&counters);
    counters[0] = 2;
    counters[4] = 13;
    let second = tracker.after_case(&counters);
    assert_eq!(second.new_features, 1);
    assert_eq!(second.new_ids, ["mine::b#1"]);
    tracker.before_case(&counters);
    counters[0] = 3;
    assert_eq!(tracker.after_case(&counters).new_features, 0);
    assert_eq!(
        tracker.summary(&counters),
        r#""functions":{"tracked":3,"reached":2},"counters":{"tracked":5,"hit":2},"new_features":3,"never_reached":["mine::never"]"#
    );
}

#[test]
fn trackers_list_at_most_sixteen_new_ids() {
    let mut tracker = Tracker::new(
        vec![Function {
            name: "mine::wide".into(),
            counters: 0..40,
        }],
        &[],
    );
    let counters = vec![0u64; 40];
    tracker.before_case(&counters);
    let coverage = tracker.after_case(&vec![1u64; 40]);
    assert_eq!(coverage.new_features, 40);
    assert_eq!(coverage.new_ids.len(), 16);
    assert_eq!(coverage.new_ids[15], "mine::wide#15");
}

#[test]
fn profiles_are_written_through_a_temporary_file() {
    let dir = tempfile::tempdir().unwrap();
    let first = profile_path(dir.path());
    let second = profile_path(dir.path());
    assert_ne!(first, second);
    assert!(first.starts_with(dir.path().join("coverage")));
    write_atomically(&first, b"one").unwrap();
    write_atomically(&first, b"two").unwrap();
    assert_eq!(std::fs::read(&first).unwrap(), b"two");
    let blocked = dir.path().join("file");
    std::fs::write(&blocked, b"").unwrap();
    assert!(write_atomically(&blocked.join("coverage").join("x.profraw"), b"").is_err());
}

fn observed_run(dir: &std::path::Path, cases: u64) {
    Hegel::new(|tc: TestCase| {
        let x = tc.draw(gs::integers::<i32>().min_value(0).max_value(100));
        if x > 50 {
            tc.event("high");
        }
    })
    .settings(
        Settings::new()
            .test_cases(cases)
            .database(None)
            .observability(Some(dir.to_string_lossy().into_owned())),
    )
    .run();
}

fn read_records(dir: &std::path::Path, kind: &str) -> Vec<serde_json::Value> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.to_string_lossy().ends_with(&format!("_{kind}.jsonl")))
        .flat_map(|path| {
            std::fs::read_to_string(path)
                .unwrap()
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect::<Vec<serde_json::Value>>()
        })
        .collect()
}

#[test]
fn observed_runs_record_coverage_when_instrumented() {
    let dir = tempfile::tempdir().unwrap();
    observed_run(dir.path(), 20);
    let info = read_records(dir.path(), "info");
    let coverage: Vec<&serde_json::Value> = info
        .iter()
        .filter(|r| r["title"] == "Hegel Coverage")
        .collect();
    let cases = read_records(dir.path(), "testcases");
    if !runtime::available() {
        assert!(coverage.is_empty());
        assert!(
            cases
                .iter()
                .all(|r| r["metadata"].get("coverage").is_none())
        );
        return;
    }
    assert_eq!(coverage.len(), 2);
    assert_eq!(coverage[0]["content"]["status"], "running");
    let finished = &coverage[1]["content"];
    assert_eq!(finished["status"], "finished");
    assert!(finished["checkpoints"].as_u64().unwrap() >= 1);
    let profile = std::path::Path::new(finished["profraw"].as_str().unwrap());
    assert!(std::fs::metadata(profile).unwrap().len() > 0);
    let generated: Vec<&serde_json::Value> = cases
        .iter()
        .filter(|r| r["how_generated"] == "during generate phase")
        .collect();
    assert!(!generated.is_empty());
    assert!(
        generated
            .iter()
            .all(|r| r["metadata"]["coverage"]["hit"].is_u64())
    );
}

#[test]
fn unobserved_runs_collect_nothing() {
    assert!(after_case().is_none());
    before_case();
    let _active = activate(None);
    before_case();
    assert!(after_case().is_none());
}

#[test]
fn checkpoints_follow_cases_and_time() {
    let dir = tempfile::tempdir().unwrap();
    let mut coverage = RunCoverage {
        tracker: tracker(),
        filter: vec!["mine".into(), "yours".into()],
        isolation: Isolation::Shared,
        profile: profile_path(dir.path()),
        cases: CHECKPOINT_CASES - 1,
        checkpoints: 0,
        last_checkpoint: Instant::now(),
        counters: Vec::new(),
    };
    coverage.tracker = Tracker::new(Vec::new(), &[]);
    coverage.before_case();
    coverage.after_case();
    assert_eq!(coverage.checkpoints, 1);
    coverage.last_checkpoint = Instant::now() - CHECKPOINT_INTERVAL;
    coverage.before_case();
    coverage.after_case();
    assert_eq!(coverage.checkpoints, 2);
    coverage.before_case();
    coverage.after_case();
    assert_eq!(coverage.checkpoints, 2);
    assert_eq!(
        coverage.record("running", None),
        format!(
            r#"{{"status":"running","profraw":"{}","isolation":"shared","filter":["mine","yours"]}}"#,
            coverage.profile.display()
        )
    );
}
