use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

const MINIMAL: &str = "minimal failing test case";

#[derive(Deserialize)]
struct RawRecord {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    property: String,
    #[serde(default)]
    run_start: f64,
    #[serde(default)]
    status: String,
    #[serde(default)]
    status_reason: String,
    #[serde(default)]
    representation: String,
    #[serde(default)]
    how_generated: String,
    #[serde(default)]
    features: Map<String, Value>,
    #[serde(default)]
    timing: Map<String, Value>,
    #[serde(default)]
    metadata: Value,
    #[serde(default)]
    coverage: Value,
    #[serde(default)]
    content: String,
}

/// The records of one run of one property, read from observability files.
pub struct Run {
    /// The property's name, as the records give it.
    pub property: String,
    /// When the run started, in seconds since the Unix epoch.
    pub run_start: f64,
    records: Vec<RawRecord>,
    statistics: Option<String>,
}

/// Read every `*_testcases.jsonl` and `*_info.jsonl` file in `dir` and group
/// the records into runs, oldest first.
pub fn load_runs(dir: &Path) -> Result<Vec<Run>, String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
    let mut paths: Vec<_> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name.ends_with("_testcases.jsonl") || name.ends_with("_info.jsonl")
                })
        })
        .collect();
    paths.sort();
    let mut runs: Vec<Run> = Vec::new();
    for path in paths {
        let text = fs::read_to_string(&path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        for (number, line) in text.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let record: RawRecord = serde_json::from_str(line)
                .map_err(|e| format!("{}:{}: {e}", path.display(), number + 1))?;
            let index = match runs.iter().position(|run| {
                run.property == record.property && run.run_start == record.run_start
            }) {
                Some(index) => index,
                None => {
                    runs.push(Run {
                        property: record.property.clone(),
                        run_start: record.run_start,
                        records: Vec::new(),
                        statistics: None,
                    });
                    runs.len() - 1
                }
            };
            match record.kind.as_str() {
                "test_case" => runs[index].records.push(record),
                "info" => runs[index].statistics = Some(record.content),
                _ => {}
            }
        }
    }
    if runs.is_empty() {
        return Err(format!("no observability records in {}", dir.display()));
    }
    runs.sort_by(|a, b| a.run_start.total_cmp(&b.run_start));
    Ok(runs)
}

/// A label and how many test cases had it.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Count {
    /// What was counted.
    pub label: String,
    /// How many test cases.
    pub count: usize,
    /// `count` as a percentage of the run's test cases.
    pub share: f64,
}

/// One failure the run found.
#[derive(Serialize, Clone, Debug)]
pub struct Failure {
    /// Where the test failed, such as `Panic at tests/x.rs:3:5`.
    pub origin: String,
    /// The panic message.
    pub message: String,
    /// The shrunk test case's representation.
    pub minimal: String,
    /// Length of the representation as first found.
    pub found_chars: usize,
    /// Length of the shrunk representation.
    pub minimal_chars: usize,
    /// The blob that replays the shrunk test case.
    pub reproduction_blob: Option<String>,
}

/// Repeated inputs, judged by representation.
#[derive(Serialize, Clone, Debug)]
pub struct Inputs {
    /// Test cases with a non-empty representation.
    pub recorded: usize,
    /// Distinct representations among them.
    pub distinct: usize,
    /// Test cases that repeated an earlier input.
    pub repeats: usize,
    /// `repeats` as a percentage of `recorded`.
    pub repeat_share: f64,
    /// How often the most common input occurred.
    pub max_repeat: usize,
}

/// Percentiles of one timing key, in milliseconds.
#[derive(Serialize, Clone, Debug)]
pub struct Timing {
    /// The timing key, such as `execute:test`.
    pub key: String,
    /// Median.
    pub p50: f64,
    /// 90th percentile.
    pub p90: f64,
    /// 99th percentile.
    pub p99: f64,
    /// Slowest.
    pub max: f64,
    /// Sum over all test cases, in seconds.
    pub total_s: f64,
}

/// Which optional data the records carry.
#[derive(Serialize, Clone, Debug)]
pub struct DataPresent {
    /// Choice spans, which describe shrinking.
    pub choice_spans: bool,
    /// Coverage.
    pub coverage: bool,
    /// Representations for at least half the test cases, enough to judge
    /// repeated inputs.
    pub representations: bool,
}

/// Everything the report says about one run.
#[derive(Serialize, Clone, Debug)]
pub struct Summary {
    /// The property's name.
    pub property: String,
    /// When the run started, in seconds since the Unix epoch.
    pub run_start: f64,
    /// Test cases generated, not counting replays of the shrunk failure.
    pub cases: usize,
    /// Passed test cases.
    pub passed: usize,
    /// Test cases that gave up.
    pub gave_up: usize,
    /// `gave_up` as a percentage of `cases`.
    pub gave_up_share: f64,
    /// `"passed"` or `"failed"`.
    pub outcome: String,
    /// Position of the first failing test case, counting from 1.
    pub first_failure_at: Option<usize>,
    /// The failures, shrunk.
    pub failures: Vec<Failure>,
    /// Reasons given for giving up.
    pub gave_up_reasons: Vec<Count>,
    /// The sets of features the given-up test cases carried.
    pub gave_up_features: Vec<Count>,
    /// Features, most common first.
    pub features: Vec<Count>,
    /// Repeated inputs, if representations were recorded.
    pub inputs: Option<Inputs>,
    /// Timing percentiles per key.
    pub timing: Vec<Timing>,
    /// Which optional data was recorded.
    pub data: DataPresent,
    /// The statistics block hegel printed for the run.
    pub statistics: Option<String>,
}

fn share(count: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        100.0 * count as f64 / total as f64
    }
}

fn counts(map: HashMap<String, usize>, total: usize) -> Vec<Count> {
    let mut rows: Vec<Count> = map
        .into_iter()
        .map(|(label, count)| Count {
            share: share(count, total),
            label,
            count,
        })
        .collect();
    rows.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.label.cmp(&b.label)));
    rows
}

fn quantile(sorted: &[f64], p: f64) -> f64 {
    let index = ((sorted.len() as f64 * p) as usize).min(sorted.len() - 1);
    sorted[index]
}

fn panic_message(metadata: &Value) -> String {
    let traceback = metadata
        .get("traceback")
        .and_then(Value::as_str)
        .unwrap_or("");
    match traceback.split_once('\n') {
        Some((_, rest)) => rest.trim().to_string(),
        None => traceback.trim().to_string(),
    }
}

impl Run {
    /// Summarise the run.
    pub fn summarise(&self) -> Summary {
        let generated: Vec<&RawRecord> = self
            .records
            .iter()
            .filter(|record| record.how_generated != MINIMAL)
            .collect();
        let cases = generated.len();
        let passed = generated.iter().filter(|r| r.status == "passed").count();
        let gave: Vec<&&RawRecord> = generated.iter().filter(|r| r.status == "gave_up").collect();

        let mut features = HashMap::new();
        for record in &generated {
            for label in record.features.keys() {
                *features.entry(label.clone()).or_insert(0) += 1;
            }
        }
        let mut reasons = HashMap::new();
        let mut gave_features = HashMap::new();
        for record in &gave {
            let reason = if record.status_reason.is_empty() {
                "(no reason recorded)".to_string()
            } else {
                record.status_reason.clone()
            };
            *reasons.entry(reason).or_insert(0) += 1;
            let mut labels: Vec<&str> = record.features.keys().map(String::as_str).collect();
            labels.sort_unstable();
            let set = if labels.is_empty() {
                "(none)".to_string()
            } else {
                labels.join(", ")
            };
            *gave_features.entry(set).or_insert(0) += 1;
        }

        let mut seen: HashMap<&str, usize> = HashMap::new();
        for record in &generated {
            if !record.representation.is_empty() {
                *seen.entry(record.representation.as_str()).or_insert(0) += 1;
            }
        }
        let recorded: usize = seen.values().sum();
        let inputs = (recorded > 0 && recorded * 2 >= cases).then(|| Inputs {
            recorded,
            distinct: seen.len(),
            repeats: recorded - seen.len(),
            repeat_share: share(recorded - seen.len(), recorded),
            max_repeat: seen.values().copied().max().unwrap_or(0),
        });

        let mut by_key: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        for record in &self.records {
            for (key, value) in &record.timing {
                if let Some(seconds) = value.as_f64() {
                    by_key.entry(key.clone()).or_default().push(seconds);
                }
            }
        }
        let timing = by_key
            .into_iter()
            .map(|(key, mut values)| {
                values.sort_by(f64::total_cmp);
                Timing {
                    p50: quantile(&values, 0.5) * 1000.0,
                    p90: quantile(&values, 0.9) * 1000.0,
                    p99: quantile(&values, 0.99) * 1000.0,
                    max: values[values.len() - 1] * 1000.0,
                    total_s: values.iter().sum(),
                    key,
                }
            })
            .collect();

        let first_failure_at = generated
            .iter()
            .position(|r| r.status == "failed")
            .map(|i| i + 1);
        let found: Vec<&RawRecord> = generated
            .iter()
            .copied()
            .filter(|r| r.status == "failed")
            .collect();
        let minimal: Vec<&RawRecord> = self
            .records
            .iter()
            .filter(|r| r.status == "failed" && r.how_generated == MINIMAL)
            .collect();
        let shrunk = if minimal.is_empty() { &found } else { &minimal };
        let failures = shrunk
            .iter()
            .map(|record| {
                let origin = record
                    .metadata
                    .get("interesting_origin")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let original = found
                    .iter()
                    .find(|r| {
                        r.metadata.get("interesting_origin")
                            == record.metadata.get("interesting_origin")
                    })
                    .unwrap_or(record);
                Failure {
                    message: panic_message(&record.metadata),
                    minimal: record.representation.clone(),
                    found_chars: original.representation.len(),
                    minimal_chars: record.representation.len(),
                    reproduction_blob: record
                        .metadata
                        .get("reproduction_blob")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    origin,
                }
            })
            .collect::<Vec<_>>();

        Summary {
            property: self.property.clone(),
            run_start: self.run_start,
            cases,
            passed,
            gave_up: gave.len(),
            gave_up_share: share(gave.len(), cases),
            outcome: if failures.is_empty() {
                "passed"
            } else {
                "failed"
            }
            .to_string(),
            first_failure_at,
            failures,
            gave_up_reasons: counts(reasons, gave.len()),
            gave_up_features: counts(gave_features, gave.len()),
            features: counts(features, cases),
            inputs,
            timing,
            data: DataPresent {
                choice_spans: self
                    .records
                    .iter()
                    .any(|r| r.metadata.get("choice_spans").is_some_and(|v| !v.is_null())),
                coverage: self
                    .records
                    .iter()
                    .any(|r| !r.coverage.is_null() && r.coverage != "no_coverage_info"),
                representations: recorded > 0 && recorded * 2 >= cases,
            },
            statistics: self.statistics.clone(),
        }
    }
}
