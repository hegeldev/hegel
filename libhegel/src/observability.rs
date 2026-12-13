pub(crate) mod statistics;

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

pub(super) fn listeners_enabled() -> bool {
    HAS_LISTENERS.load(Ordering::Acquire)
}

pub(super) fn notify_listeners(line: &str) {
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
static CHOICES: crate::sys::sync::Lazy<bool> = crate::sys::sync::Lazy::new(|| {
    crate::sys::env_var_is_set(c"HEGEL_EXPERIMENTAL_OBSERVABILITY_CHOICES")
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

pub struct EngineObservation {
    record: Value,
    status: Status,
    events: Vec<(String, Option<f64>)>,
    targets: crate::native::HashMap<String, f64>,
    pub(crate) drawtime: f64,
}

pub(crate) fn engine_fields(
    handle: &NativeTestCaseHandle,
    include_choices: bool,
    drawtime: f64,
) -> EngineObservation {
    let targets = NativeDataSource::take_target_observations(handle);
    let events = NativeDataSource::take_events(handle);
    let mut features = Map::new();
    for (label, score) in &targets {
        let key = if label.is_empty() {
            "target".into()
        } else {
            format!("target:{label}")
        };
        features.insert(key, json!(score));
    }
    for (label, value) in &events {
        features.insert(label.clone(), value.map_or(json!(""), Value::from));
    }
    let (status, origin) = handle
        .lock()
        .family()
        .conclusion()
        .unwrap_or((Status::EarlyStop, None));
    let reason = match status {
        Status::EarlyStop => "exceeded maximum test case size",

        _ => "",
    };
    let status_name = match status {
        Status::EarlyStop | Status::Invalid => "gave_up",
        Status::Valid => "passed",
        Status::Interesting => "failed",
    };
    let origin = origin.map(|o| o.0);
    let nodes = if include_choices || status == Status::Interesting {
        NativeDataSource::take_nodes(handle)
    } else {
        Vec::new()
    };
    let blob = if status == Status::Interesting && handle.lock().is_recorded() {
        let choices = nodes.iter().map(|n| n.value()).collect::<Vec<_>>();
        crate::native::blob::encode_failure(&choices)
    } else {
        None
    };
    let record = json!({
        "type": "test_case", "features": features, "status": status_name,
        "status_reason": origin.as_deref().unwrap_or(reason),
        "metadata": {
            "choice_nodes": include_choices.then(||nodes_json(&nodes)),
            "choice_spans": include_choices.then(||spans_json(&NativeDataSource::take_spans(handle))),
            "data_status": status as u8, "interesting_origin": origin, "reproduction_blob": blob
        }
    });
    EngineObservation {
        record,
        status,
        events,
        targets,
        drawtime,
    }
}

#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct HostData {
    pub(crate) status_reason: Option<String>,
    pub(crate) status_reason_location: Option<String>,
    pub(crate) representation: Option<String>,
    #[serde(rename = "sys.argv")]
    pub(crate) argv: Vec<String>,
    pub(crate) imported_at: Option<f64>,
    pub(crate) timing: BTreeMap<String, f64>,
    pub(crate) predicates: BTreeMap<String, PredicateCounts>,
    pub(crate) backend: Map<String, Value>,
}

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PredicateCounts {
    satisfied: u64,
    unsatisfied: u64,
}

pub(crate) struct Case {
    pub host: HostData,
    property: String,
    run_start: f64,
    /// `None` for a replay or a case after the search, which is neither
    /// recorded nor counted.
    phase: Option<Phase>,
    /// Whether this case's phase is recorded. The statistics count every
    /// search case either way.
    pub recorded: bool,
    /// The shrink pass invocation that ran a shrink-phase case.
    shrink: Option<crate::exchange::ShrinkStep>,
    choices: bool,
    pub arguments: Map<String, Value>,
    pub notes: Vec<String>,
    pub record: Value,
    exchange: Option<Arc<CaseExchange>>,
}

impl Case {
    pub fn new(
        phase: Option<Phase>,
        observations: &Observations,
        exchange: Option<Arc<CaseExchange>>,
    ) -> Self {
        Self {
            phase,
            recorded: phase.is_some_and(|p| observations.phases.contains(&p)),
            shrink: exchange
                .as_ref()
                .and_then(|exchange| exchange.shrink_step())
                .filter(|_| phase == Some(Phase::Shrink)),
            host: HostData::default(),
            property: observations.property().into(),
            run_start: observations.start,
            choices: *CHOICES,
            arguments: Map::new(),
            notes: Vec::new(),
            record: Value::Null,
            exchange,
        }
    }

    pub fn finish(&mut self, family: &FamilyShared) {
        let elapsed = family.started.map_or(0.0, |t| t.elapsed().as_secs_f64());
        let observed = family.ds.observation(self.choices);
        let Some(phase) = self.phase else {
            return;
        };
        let mut record = observed.record;
        let (mut host_drawtime, mut other_time) = (None, 0.);
        for (key, &seconds) in &self.host.timing {
            if key.starts_with("generate:") {
                *host_drawtime.get_or_insert(0.) += seconds;
            } else if key != "execute:test" {
                other_time += seconds;
            }
        }
        // Host generation timings already include the engine draws they invoke.
        let drawtime = host_drawtime.unwrap_or(observed.drawtime);
        if let Some(exchange) = self.exchange.as_ref() {
            if let Some(stats) = exchange.statistics.lock().as_mut() {
                stats.record(
                    observed.status,
                    record["metadata"]["interesting_origin"].as_str(),
                    elapsed,
                    drawtime,
                    &observed.events,
                    &observed.targets,
                );
            }
        }
        if !self.recorded {
            return;
        }
        record["arguments"] = Value::Object(
            core::mem::take(&mut self.arguments)
                .into_iter()
                .map(|(k, v)| {
                    (
                        k.strip_prefix("generate:")
                            .map_or(k.clone(), str::to_string),
                        v,
                    )
                })
                .collect(),
        );
        let host = core::mem::take(&mut self.host);
        // Tyche expects the field. No frontend collects coverage.
        record["coverage"] = Value::Null;
        if let Some(reason) = host.status_reason {
            record["status_reason"] = reason.into();
        } else if phase == Phase::Shrink
            && record["metadata"]["data_status"] == Status::EarlyStop as u8
        {
            record["status_reason"] = "exceeded size of current best test case".into();
        } else if record["metadata"]["interesting_origin"].is_null() {
            if let Some(reason) = record["features"]
                .as_object_mut()
                .and_then(|f| f.remove("gave up because"))
            {
                let reason = reason
                    .as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| reason.to_string());
                if !reason.is_empty() {
                    record["status_reason"] = reason.into();
                }
            }
        }
        #[cfg(not(target_family = "wasm"))]
        {
            record["metadata"]["os.getpid()"] = crate::sys::pid().into();
        }
        record["property"] = self.property.as_str().into();
        record["run_start"] = self.run_start.into();
        record["metadata"]["status_reason_location"] = json!(host.status_reason_location);
        record["metadata"]["backend"] = Value::Object(host.backend);
        record["metadata"]["predicates"] = json!(host.predicates);
        record["metadata"]["sys.argv"] = json!(host.argv);
        record["metadata"]["imported_at"] = host
            .imported_at
            .unwrap_or_else(crate::sys::imported_at)
            .into();
        record["metadata"]["notes"] = json!(self.notes);
        record["metadata"]["traceback"] = json!(
            family
                .output
                .failure
                .lock()
                .as_ref()
                .and_then(|f| f.detail.as_deref())
        );
        record["metadata"]["phase"] = phase.name().into();
        if let Some(step) = self.shrink {
            record["metadata"]["shrink"] = json!({
                "pass": step.pass,
                "invocation": step.invocation,
                "sweep": step.sweep.name(),
                "candidate": step.candidate,
                "kind": if step.probe { "probe" } else { "full" },
            });
        }
        record["how_generated"] = format!("during {} phase", phase.name()).into();
        record["representation"] = host
            .representation
            .unwrap_or_else(|| family.output.kept.lock().join("\n"))
            .into();
        // Timing consumers sum labels across cases, so shrink executions
        // contribute their elapsed time to a single label.
        record["timing"] = match phase {
            Phase::Shrink => json!({"shrink": elapsed}),
            _ => {
                let mut timing = host.timing;
                timing
                    .entry("execute:test".into())
                    .or_insert((elapsed - drawtime - other_time).max(0.));
                json!(timing)
            }
        };
        self.record = record;
    }
}

pub(crate) struct Observations {
    pub callback: Output,
    property: Option<String>,
    start: f64,
    /// The directory records are written to, or `None` for no files.
    dir: Option<String>,
    /// Whether this run has created `dir`.
    #[cfg(not(target_family = "wasm"))]
    dir_created: bool,
    phases: Vec<crate::settings::Phase>,
}

impl Observations {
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
            start: crate::sys::unix_seconds(),
            dir: settings
                .inner
                .observability
                .dir()
                .filter(|_| !cfg!(target_family = "wasm"))
                .map(str::to_string),
            #[cfg(not(target_family = "wasm"))]
            dir_created: false,
            phases: settings.inner.observability_phases.clone(),
        }
    }

    pub fn enabled(&self) -> bool {
        self.dir.is_some() || self.callback.has_destination() || listeners_enabled()
    }

    fn property(&self) -> &str {
        self.property.as_deref().unwrap_or("<unknown>")
    }

    /// `verdict` is the shrinker's judgment of the latest shrink execution,
    /// added to the record if the record is that execution's.
    pub fn deliver_case(
        &mut self,
        mut record: Value,
        verdict: Option<crate::exchange::ShrinkVerdict>,
    ) {
        if record.is_null() {
            return;
        }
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

    pub fn finish(&mut self, exchange: &CaseExchange, error: Option<&str>) {
        if self.enabled() {
            let stats = exchange.statistics.lock().take();
            if let Some(stats) = stats {
                let record = json!({"type":"info","title":"Hypothesis Statistics","content":stats.describe(error, crate::sys::Instant::now())});
                self.deliver(record, "info");
            }
        }
    }

    fn deliver(&mut self, mut record: Value, _kind: &str) {
        record["run_start"] = self.start.into();
        record["property"] = json!(self.property());
        let line = record.to_string();
        self.callback.line(&line);
        // Case listeners run at submission so thread-local listeners see their own cases.
        if record["type"] != "test_case" {
            notify_listeners(&line);
        }
        #[cfg(not(target_family = "wasm"))]
        if let Some(dir) = &self.dir {
            let written = write_record(
                dir,
                !self.dir_created,
                crate::sys::unix_seconds(),
                _kind,
                &line,
            );
            if written.is_ok() {
                self.dir_created = true;
            } else {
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
    create: bool,
    seconds: f64,
    kind: &str,
    line: &str,
) -> Result<(), crate::sys::Error> {
    use crate::sys::{fs, sync::Mutex};
    /// The directory and day whose old files were last pruned.
    static LAST_PRUNED: Mutex<Option<(String, i64)>> = Mutex::new(None);
    let day = (seconds as i64).div_euclid(86400);
    let date = |day| {
        let date = crate::native::draws::special::civil_from_days(day);
        format!("{:04}-{:02}-{:02}", date.year, date.month, date.day)
    };
    if create {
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
    fs::append(
        &format!("{dir}/{}_{kind}.jsonl", date(day)),
        format!("{line}\n").as_bytes(),
    )
}

#[cfg(test)]
#[path = "../tests/embedded/observability_tests.rs"]
mod tests;
