pub(crate) mod shrinking;

use crate::exchange::CaseExchange;
use crate::settings::Phase;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};
use serde_json::{Map, Value, json};

use crate::native::bignum::BigInt;
use crate::native::core::{ChoiceData, ChoiceNode, NativeTestCaseHandle, Span, Status};
use crate::native::data_source::NativeDataSource;
use crate::{FamilyShared, HegelSettings, Output};

type Listener = unsafe extern "C" fn(*mut core::ffi::c_void, crate::hegel_string_t, u64);

struct Registration {
    listener: Listener,
    data: *mut core::ffi::c_void,
    release: crate::hegel_observability_release_t,
    thread: Option<u64>,
}

// SAFETY: registration requires the callback pair and its data to support concurrent delivery and release.
unsafe impl Send for Registration {}
unsafe impl Sync for Registration {}

impl Drop for Registration {
    fn drop(&mut self) {
        if let Some(release) = self.release {
            unsafe { release(self.data) };
        }
    }
}

static LISTENERS: crate::sys::sync::Mutex<Vec<alloc::sync::Arc<Registration>>> =
    crate::sys::sync::Mutex::new(Vec::new());
// Update under the registry lock so disabled runs can check without contending across threads.
static HAS_LISTENERS: AtomicBool = AtomicBool::new(false);

pub(super) fn add(
    listener: Listener,
    data: *mut core::ffi::c_void,
    release: crate::hegel_observability_release_t,
    all_threads: bool,
) {
    let mut listeners = LISTENERS.lock();
    listeners.push(alloc::sync::Arc::new(Registration {
        listener,
        data,
        release,
        thread: (!all_threads).then(crate::sys::thread_id),
    }));
    HAS_LISTENERS.store(true, Ordering::Release);
}

pub(super) fn remove(listener: Listener, data: *mut core::ffi::c_void) {
    let thread = crate::sys::thread_id();
    let mut listeners = LISTENERS.lock();
    let mut take = |scope| {
        let index = listeners.iter().position(|r| {
            core::ptr::fn_addr_eq(r.listener, listener) && r.data == data && r.thread == scope
        })?;
        Some(listeners.remove(index))
    };
    let global = take(None);
    let local = take(Some(thread));
    HAS_LISTENERS.store(!listeners.is_empty(), Ordering::Release);
    // Dropping the last registration calls host code, which may register another listener.
    drop(listeners);
    drop((global, local));
}

fn listeners_enabled() -> bool {
    HAS_LISTENERS.load(Ordering::Acquire)
        && LISTENERS
            .lock()
            .iter()
            .any(|r| r.thread.is_none() || r.thread == Some(crate::sys::thread_id()))
}

fn notify_listeners(line: &str) {
    let thread = crate::sys::thread_id();
    // A callback can remove itself. Keep its data alive until delivery finishes.
    let listeners = LISTENERS.lock().clone();
    for listener in listeners
        .iter()
        .filter(|r| r.thread == Some(thread))
        .chain(listeners.iter().filter(|r| r.thread.is_none()))
    {
        unsafe { (listener.listener)(listener.data, line.into(), thread) };
    }
}

// Read once per process.
static OBSERVABILITY_CHOICES: crate::sys::sync::Lazy<bool> = crate::sys::sync::Lazy::new(|| {
    crate::sys::env_var("HEGEL_EXPERIMENTAL_OBSERVABILITY_CHOICES").as_deref() == Some("1")
});

fn integer(value: &BigInt) -> Value {
    // The wire format tags magnitudes of 2^63 and above, including the smallest signed 64-bit value.
    match i64::try_from(value) {
        Ok(n) if n != i64::MIN => n.into(),
        _ => json!(("integer", value.to_string())),
    }
}

fn float(value: f64) -> Value {
    if value.is_finite() {
        value.into()
    } else {
        // A bit pattern preserves infinities and the payload of each NaN in JSON.
        json!(("float", value.to_bits()))
    }
}

fn nodes_json(nodes: &[ChoiceNode]) -> Value {
    nodes.iter().map(node_json).collect()
}

fn node_json(node: &ChoiceNode) -> Value {
    let (kind, value, constraints) = match &node.data {
        ChoiceData::Boolean(c, v) => ("boolean", json!(v), json!({"p": c.p})),
        ChoiceData::Integer(c, v) => (
            "integer",
            integer(v),
            json!({
                "weights": null, "min_value": integer(&c.min_value()),
                "max_value": integer(&c.max_value()),
                "shrink_towards": integer(&c.shrink_towards())
            }),
        ),
        ChoiceData::Float(c, v) => (
            "float",
            float(*v),
            json!({
                "min_value": float(c.min_value), "max_value": float(c.max_value),
                "allow_nan": c.allow_nan, "allow_infinity": c.allow_infinity,
                "smallest_nonzero_magnitude": c.smallest_nonzero_magnitude
            }),
        ),
        ChoiceData::Bytes(c, v) => (
            "bytes",
            json!(("bytes", crate::native::base64::base64_encode(v))),
            json!({"min_size": c.min_size, "max_size": c.max_size}),
        ),
        ChoiceData::String(c, v) => {
            let value = v
                .iter()
                .map(|&ch| char::from_u32(ch))
                .collect::<Option<String>>();
            (
                "string",
                value.map_or_else(|| json!(("codepoints", v)), Value::from),
                json!({"min_size": c.min_size, "max_size": c.max_size, "intervals": c.intervals.intervals}),
            )
        }
        ChoiceData::Clone(stream) => (
            "clone",
            nodes_json(stream.nodes()),
            json!({"spans": spans_json(stream.spans())}),
        ),
    };
    json!({"type": kind, "value": value, "constraints": constraints, "was_forced": node.was_forced})
}

fn spans_json(spans: &[Span]) -> Value {
    spans
        .iter()
        .map(|s| json!((s.label.to_string(), s.start, s.end, s.discarded)))
        .collect()
}

pub struct EngineObservationData {
    origin: Option<String>,
    handle: NativeTestCaseHandle,
    status: Status,
    events: Vec<(String, Option<f64>)>,
    targets: crate::native::HashMap<String, f64>,
}

pub(crate) fn collect_engine_data(handle: &NativeTestCaseHandle) -> EngineObservationData {
    let targets = NativeDataSource::take_target_observations(handle);
    let events = NativeDataSource::take_events(handle);
    let (status, origin) = handle
        .lock()
        .family()
        .conclusion()
        .unwrap_or((Status::EarlyStop, None));
    let origin = origin.map(|o| o.0);
    EngineObservationData {
        handle: Arc::clone(handle),
        origin,
        status,
        events,
        targets,
    }
}

#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct FrontendObservationData {
    pub(crate) status_reason: Option<String>,
    pub(crate) status_reason_location: Option<String>,
    pub(crate) representation: Option<String>,
    #[serde(rename = "sys.argv")]
    pub(crate) argv: Vec<String>,
    pub(crate) imported_at: Option<f64>,
    pub(crate) timing: BTreeMap<String, f64>,
    pub(crate) predicates: BTreeMap<String, PredicateCounts>,
    pub(crate) backend: Map<String, Value>,
    pub(crate) coverage: Option<Value>,
}

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PredicateCounts {
    satisfied: u64,
    unsatisfied: u64,
}

#[derive(Default)]
pub(crate) struct FinalFailures {
    pub origin: Option<String>,
    pub records: BTreeMap<String, Value>,
}

impl FinalFailures {
    pub fn begin(&mut self, origin: &str) {
        self.records.remove(origin);
        self.origin = Some(origin.into());
    }
}

pub(crate) struct TestCaseObservation {
    pub frontend: FrontendObservationData,
    phase: Option<Phase>,
    /// The shrink pass invocation that ran a shrink-phase case.
    shrink: Option<crate::observability::shrinking::ShrinkStep>,
    include_choices: bool,
    pub arguments: Map<String, Value>,
    pub notes: Vec<String>,
    pub record: Option<Value>,
    exchange: Arc<CaseExchange>,
}

impl TestCaseObservation {
    pub fn new(
        phase: Option<Phase>,
        observations: &ObservabilityConfig,
        exchange: &Arc<CaseExchange>,
    ) -> Option<Self> {
        if !phase.map_or_else(
            || exchange.is_final_replay(),
            |p| observations.phases.contains(&p),
        ) {
            return None;
        }
        Some(Self {
            phase,
            shrink: if phase == Some(Phase::Shrink) {
                exchange.shrinking.shrink_step()
            } else {
                None
            },
            frontend: FrontendObservationData::default(),
            include_choices: *OBSERVABILITY_CHOICES,
            arguments: Map::new(),
            notes: Vec::new(),
            record: None,
            exchange: Arc::clone(exchange),
        })
    }

    pub fn finish(&mut self, family: &FamilyShared) {
        let elapsed = family.started.map_or(0.0, |t| t.elapsed().as_secs_f64());
        let mut drawtime = None;
        let mut execution_time = elapsed;
        for (key, &seconds) in &self.frontend.timing {
            if key.starts_with("generate:") {
                *drawtime.get_or_insert(0.0) += seconds;
            }
            if key != "execute:test" {
                execution_time -= seconds;
            }
        }
        let observed = family.ds.observation();
        if self.phase.is_none() {
            let Some(origin) = observed.origin.clone() else {
                return;
            };
            if self.exchange.final_failures.lock().origin.as_ref() == Some(&origin) {
                let record = self.make_testcase(family, observed, elapsed, execution_time);
                self.exchange
                    .final_failures
                    .lock()
                    .records
                    .insert(origin, record);
            }
            return;
        }
        if let Some(seconds) = drawtime {
            if let Some(stats) = self.exchange.statistics.lock().as_mut() {
                stats.record_draw_time(seconds);
            }
        }
        self.record = Some(self.make_testcase(family, observed, elapsed, execution_time));
    }

    fn make_testcase(
        &mut self,
        family: &FamilyShared,
        data: EngineObservationData,
        elapsed: f64,
        execution_time: f64,
    ) -> Value {
        let phase = self.phase;
        let frontend = core::mem::take(&mut self.frontend);
        let handle = &data.handle;
        let encode_blob =
            phase.is_some() && data.status == Status::Interesting && handle.lock().is_recorded();
        let nodes = if self.include_choices || encode_blob {
            NativeDataSource::take_nodes(handle)
        } else {
            Vec::new()
        };
        let blob = if encode_blob {
            let choices = nodes.iter().map(|n| n.value()).collect::<Vec<_>>();
            crate::native::blob::encode_failure(&choices)
        } else {
            None
        };
        let mut features = Map::new();
        for (label, score) in &data.targets {
            let key = if label.is_empty() {
                "target".into()
            } else {
                format!("target:{label}")
            };
            features.insert(key, json!(score));
        }
        for (label, value) in &data.events {
            features.insert(label.clone(), value.map_or(json!(""), Value::from));
        }
        let status_name = match data.status {
            Status::EarlyStop | Status::Invalid => "gave_up",
            Status::Valid => "passed",
            Status::Interesting => "failed",
        };
        let reason = frontend
            .status_reason
            .or_else(|| data.origin.clone())
            .unwrap_or_else(|| {
                if phase == Some(Phase::Shrink) && data.status == Status::EarlyStop {
                    return "exceeded size of current best test case".into();
                }
                let reason = features
                    .remove("gave up because")
                    .map(|v| match v {
                        Value::String(s) => s,
                        value => value.to_string(),
                    })
                    .unwrap_or_default();
                if reason.is_empty() && data.status == Status::EarlyStop {
                    "exceeded maximum test case size".into()
                } else {
                    reason
                }
            });
        let arguments: Map<_, _> = core::mem::take(&mut self.arguments)
            .into_iter()
            .map(|(k, v)| {
                (
                    k.strip_prefix("generate:").map(str::to_string).unwrap_or(k),
                    v,
                )
            })
            .collect();
        let timing = match phase {
            Some(Phase::Shrink) => json!({"shrink": elapsed}),
            _ => {
                let mut timing = frontend.timing;
                timing
                    .entry("execute:test".into())
                    .or_insert(execution_time.max(0.));
                json!(timing)
            }
        };
        let mut record = json!({
            "type": "test_case",
            "status": status_name,
            "status_reason": reason,
            "representation": frontend.representation.unwrap_or_else(|| family.output.kept.lock().join("\n")),
            "arguments": arguments,
            "how_generated": phase.map_or_else(|| "minimal failing test case".to_string(), |p| format!("during {} phase", p.name())),
            "features": features,
            "coverage": null,
            "timing": timing,
            "metadata": {
                "traceback": family.output.failure.lock().as_ref().and_then(|f| f.detail.as_deref()),
                "reproduction_blob": blob,
                "notes": self.notes,
                "predicates": frontend.predicates,
                "backend": frontend.backend,
                "sys.argv": frontend.argv,
                "imported_at": frontend.imported_at.unwrap_or_else(crate::sys::imported_at),
                "data_status": data.status as u8,
                "phase": phase.map(Phase::name),
                "interesting_origin": data.origin,
                "status_reason_location": frontend.status_reason_location,
                "choice_nodes": self.include_choices.then(|| nodes_json(&nodes)),
                "choice_spans": self.include_choices.then(|| spans_json(&NativeDataSource::take_spans(handle))),
            }
        });
        if let Some(coverage) = frontend.coverage {
            record["metadata"]["coverage"] = coverage;
        }
        #[cfg(not(target_family = "wasm"))]
        {
            record["metadata"]["os.getpid()"] = crate::sys::pid().into();
        }
        if let Some(step) = self.shrink {
            record["metadata"]["shrink"] = json!({
                "pass": step.pass,
                "invocation": step.invocation,
                "sweep": step.sweep.name(),
                "candidate": step.candidate,
                "kind": if step.probe { "probe" } else { "full" },
            });
        }
        record
    }
}

pub(crate) struct ObservabilityConfig {
    pub callback: Output,
    property: Option<String>,
    start: f64,
    /// The directory records are written to, or `None` for no files.
    dir: Option<String>,
    #[cfg(not(target_family = "wasm"))]
    testcase_file: Option<crate::sys::fs::AppendFile>,
    phases: Vec<crate::settings::Phase>,
}

impl ObservabilityConfig {
    pub fn new(settings: &HegelSettings) -> Self {
        let property = settings
            .test_location
            .as_ref()
            .map(|loc| {
                if loc.class.is_empty() {
                    loc.function.clone()
                } else {
                    format!("{}::{}", loc.class, loc.function)
                }
            })
            .or_else(|| settings.database_key.clone());
        Self {
            callback: Output::none(),
            property,
            start: crate::sys::timestamp(),
            dir: settings
                .inner
                .observability
                .dir()
                .filter(|_| !cfg!(target_family = "wasm"))
                .map(str::to_string),
            #[cfg(not(target_family = "wasm"))]
            testcase_file: None,
            phases: settings.inner.observability_phases.clone(),
        }
    }

    pub fn enabled(&self) -> bool {
        self.dir.is_some() || self.callback.has_destination() || listeners_enabled()
    }

    pub fn observes_shrinking(&self) -> bool {
        self.phases.contains(&Phase::Shrink)
    }

    fn property(&self) -> &str {
        self.property.as_deref().unwrap_or("<unknown>")
    }

    /// `verdict` is the shrinker's judgment of the latest shrink execution,
    /// added to the record if the record is that execution's.
    pub fn deliver_case(
        &mut self,
        mut record: Value,
        verdict: Option<crate::observability::shrinking::ShrinkVerdict>,
    ) {
        let step = record
            .get_mut("metadata")
            .and_then(|metadata| metadata.get_mut("shrink"));
        if let (Some(step), Some(verdict)) = (step, verdict) {
            if step["invocation"] == verdict.invocation && step["candidate"] == verdict.candidate {
                step["misaligned"] = verdict.misaligned.into();
                step["accepted"] = verdict.accepted.into();
            }
        }
        self.deliver(record, "testcases");
    }

    pub fn finish(
        &mut self,
        exchange: &CaseExchange,
        failures: &[crate::HegelFailure],
        error: Option<&str>,
    ) {
        if self.enabled() {
            let mut records = core::mem::take(&mut exchange.final_failures.lock().records);
            for failure in failures {
                if let Some(mut record) = records.remove(failure.origin.as_str()) {
                    record["metadata"]["reproduction_blob"] = serde_json::json!(
                        failure
                            .reproduce_blob
                            .as_ref()
                            .map(crate::StoredString::as_str)
                    );
                    self.deliver(record, "testcases");
                }
            }

            let stats = exchange.statistics.lock().take();
            if let Some(mut stats) = stats {
                let content = stats
                    .printed
                    .take()
                    .unwrap_or_else(|| stats.describe(error, crate::sys::Instant::now()));
                let record = json!({"type":"info","title":"Hegel Statistics","content":content});
                self.deliver(record, "info");
            }
            #[cfg(not(target_family = "wasm"))]
            {
                self.testcase_file = None;
            }
        }
    }

    /// Write a frontend's run-level `info` record, titled `title`.
    pub fn deliver_info(&mut self, title: &str, content: Value) {
        if self.enabled() {
            self.deliver(
                json!({"type":"info","title":title,"content":content}),
                "info",
            );
        }
    }

    fn deliver(&mut self, mut record: Value, _kind: &str) {
        record["run_start"] = self.start.into();
        record["property"] = json!(self.property());
        let line = record.to_string();
        self.callback.line(&line);
        if HAS_LISTENERS.load(Ordering::Acquire) {
            notify_listeners(&line);
        }
        #[cfg(not(target_family = "wasm"))]
        if let Some(dir) = &self.dir {
            let written = write_record(dir, &mut self.testcase_file, self.start, _kind, line);
            if written.is_err() {
                self.testcase_file = None;
                crate::sys::stderr_line(&format!(
                    "Failed to append an observability record in {dir}"
                ));
                self.dir = None;
            }
        }
    }
}

#[cfg(not(target_family = "wasm"))]
fn write_record(
    dir: &str,
    testcase_file: &mut Option<crate::sys::fs::AppendFile>,
    run_start: f64,
    kind: &str,
    mut line: String,
) -> Result<(), crate::sys::Error> {
    use crate::sys::{fs, sync::Mutex};
    /// The directory and day whose old files were last pruned.
    static LAST_PRUNED: Mutex<Option<(String, i64)>> = Mutex::new(None);
    line.push('\n');
    if kind == "testcases" {
        if let Some(file) = testcase_file {
            return file.append(line.as_bytes());
        }
    }
    let day = (run_start as i64).div_euclid(86400);
    let date = |day| {
        let date = crate::native::draws::special::civil_from_days(day);
        format!("{:04}-{:02}-{:02}", date.year, date.month, date.day)
    };
    if testcase_file.is_none() {
        fs::create_dir_all(dir)?;
    }
    let prune = {
        let mut last_pruned = LAST_PRUNED.lock();
        let stale = last_pruned
            .as_ref()
            .is_none_or(|(d, last)| d != dir || *last != day);
        if stale {
            *last_pruned = Some((dir.to_string(), day));
        }
        stale
    };
    if prune {
        let cutoff = date(day - 8);
        for name in fs::read_dir(dir)? {
            if let Some(prefix) = name
                .strip_suffix("_testcases.jsonl")
                .or_else(|| name.strip_suffix("_info.jsonl"))
            {
                if prefix.len() == 10
                    && prefix.bytes().enumerate().all(|(i, b)| {
                        if i == 4 || i == 7 {
                            b == b'-'
                        } else {
                            b.is_ascii_digit()
                        }
                    })
                    && prefix < cutoff.as_str()
                {
                    let _ = fs::remove_file(&format!("{dir}/{name}"));
                }
            }
        }
    }
    let path = format!("{dir}/{}_{kind}.jsonl", date(day));
    if kind == "info" {
        return fs::append(&path, line.as_bytes());
    }
    testcase_file
        .insert(fs::AppendFile::open(&path)?)
        .append(line.as_bytes())
}

#[cfg(test)]
#[path = "../tests/embedded/observability_tests.rs"]
mod tests;
