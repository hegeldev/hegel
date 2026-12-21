//! Receive Hegel's observability records in memory.
//!
//! Each record is one line of JSON, the same format the
//! [`observability`](crate::Settings::observability) setting writes to
//! files: a `"type": "test_case"` record for each observed test case, and a
//! `"type": "info"` record summarising the run when it ends. Which test
//! cases are observed is set by
//! [`observability_phases`](crate::Settings::observability_phases).
//! Listeners receive records whether or not the setting writes files.
//!
//! A listener is registered for as long as the guard its function returns
//! is alive:
//!
//! ```no_run
//! use hegel::generators as gs;
//! use std::sync::{Arc, Mutex};
//!
//! let records = Arc::new(Mutex::new(Vec::new()));
//! let sink = Arc::clone(&records);
//! let _listener = hegel::observability::add_listener(move |record| {
//!     sink.lock().unwrap().push(record.to_string());
//! });
//! hegel::hegel(|tc| {
//!     tc.draw(gs::booleans());
//! });
//! assert!(!records.lock().unwrap().is_empty());
//! ```
//!
//! A run starts observing only if a listener applies to it when it starts,
//! so register the listener before the run. A panic in a listener is
//! printed to stderr and does not affect the run.
//!
//! # Coverage
//!
//! With the `coverage` feature, a binary built with `-C instrument-coverage`
//! (as `cargo llvm-cov` builds it) also records the code each observed test
//! case reached, when the `observability` setting writes files:
//!
//! - Each test case record gets `metadata.coverage`:
//!   - `hit`: how many tracked counters the case moved;
//!   - `new_features`: how many of those moved into a hit-count bucket
//!     (1, 2, 3, 4–7, 8–15, 16–31, 32–127, 128+) no earlier case of the run
//!     reached;
//!   - `new_ids`: up to 16 of them, as `function#counter`.
//! - The run adds two `info` records titled `Hegel Coverage`, one with
//!   `"status": "running"` when it starts and one with `"status":
//!   "finished"` when it ends, so a run with no finished record crashed.
//!   They name the profile the run writes to `<dir>/coverage/` every few
//!   seconds and at its end (merge it with `llvm-profdata merge` and read it
//!   with `llvm-cov`), and the finished one has the totals and up to 50
//!   tracked functions that were linked in but never ran.
//!
//! The tracked functions are those outside hegel and its dependencies, or,
//! when `HEGEL_COVERAGE_FILTER` is set, those whose name contains one of its
//! comma-separated entries. Code built by clang with
//! `-fprofile-instr-generate` is tracked too. When no Rust crate is built
//! with `-C instrument-coverage`, set `HEGEL_COVERAGE_FORCE=1` while building
//! so hegel links against the profile runtime.
//!
//! Counters belong to the process, so a test case's coverage is its own only
//! when no other test runs in the process: run under cargo nextest, which
//! runs each test in its own process, or with `--test-threads=1`. Otherwise
//! hegel warns once and records `"isolation": "shared"`. A process that
//! crashes keeps the records and the profile up to its last checkpoint.

use crate::control::hegel_internal_error;
use crate::ffi::{CTestCase, ListenerHandle};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use std::marker::PhantomData;
use std::panic::Location;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

/// A registered thread-local listener, removed when dropped. Returned by
/// [`add_listener`].
///
/// It is not `Send`: the listener is removed from the thread that
/// registered it.
#[must_use = "the listener is removed when this is dropped"]
pub struct Listener {
    _handle: ListenerHandle,
    _not_send: PhantomData<*const ()>,
}

/// A registered listener for every thread, removed when dropped. Returned
/// by [`add_global_listener`].
#[must_use = "the listener is removed when this is dropped"]
pub struct GlobalListener {
    _handle: ListenerHandle,
}

/// Register `listener` for the records of runs on the current thread.
///
/// `listener` is called on this thread with each record's JSON. A
/// `#[hegel::test]` runs on its test's own thread, so a listener added in
/// the test function sees only that test's records.
pub fn add_listener(listener: impl Fn(&str) + Send + Sync + 'static) -> Listener {
    Listener {
        _handle: ListenerHandle::add(Box::new(move |record, _| listener(record)), false),
        _not_send: PhantomData,
    }
}

/// Register `listener` for the records of runs on every thread.
///
/// `listener` is called on the thread that produced each record, with the
/// record's JSON and an identifier for that thread, so it may run on
/// several threads at once.
pub fn add_global_listener(listener: impl Fn(&str, u64) + Send + Sync + 'static) -> GlobalListener {
    GlobalListener {
        _handle: ListenerHandle::add(Box::new(listener), true),
    }
}

/// A drawn value as JSON, for the arguments of an observed test case: what
/// [`Generator::observation_json`](crate::generators::Generator::observation_json)
/// returns.
#[derive(Clone, Debug, PartialEq)]
pub enum ObservationJson {
    /// `null`.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// An integer. One of magnitude 2^63 or more is written as a float, as
    /// the other Hegel frontends write it.
    Integer(i128),
    /// A float. NaN and the infinities, which JSON has no numbers for, are
    /// written as the strings `"NaN"`, `"inf"` and `"-inf"`.
    Float(f64),
    /// A string.
    String(String),
    /// An array.
    Array(Vec<ObservationJson>),
    /// An object, its entries written in this order.
    Object(Vec<(String, ObservationJson)>),
}

impl ObservationJson {
    /// This value as the key of a JSON object: a string as itself, anything
    /// else as its JSON text.
    pub(crate) fn into_key(self) -> String {
        match self {
            ObservationJson::String(s) => s,
            other => {
                let mut key = String::new();
                other.write_to(&mut key);
                key
            }
        }
    }

    pub(crate) fn write_to(&self, out: &mut String) {
        match self {
            ObservationJson::Null => out.push_str("null"),
            ObservationJson::Bool(b) => write!(out, "{b}").unwrap(),
            ObservationJson::Integer(i) if (-(1i128 << 63) + 1..1i128 << 63).contains(i) => {
                write!(out, "{i}").unwrap();
            }
            ObservationJson::Integer(i) => write!(out, "{:e}", *i as f64).unwrap(),
            ObservationJson::Float(f) if f.is_finite() => write!(out, "{f:?}").unwrap(),
            ObservationJson::Float(f) => push_json_string(out, &format!("{f:?}")),
            ObservationJson::String(s) => push_json_string(out, s),
            ObservationJson::Array(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    item.write_to(out);
                }
                out.push(']');
            }
            ObservationJson::Object(entries) => {
                out.push('{');
                for (i, (key, value)) in entries.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    push_json_string(out, key);
                    out.push(':');
                    value.write_to(out);
                }
                out.push('}');
            }
        }
    }
}

/// What the frontend contributes to one observed test case: each draw's
/// value and the time spent drawing it, the time each stateful step spent,
/// and how each `assume` and `reject` call site went, gathered from every
/// handle onto the case and sent once before it completes.
#[derive(Default)]
pub(crate) struct Observation {
    draws: BTreeMap<String, Draw>,
    counts: HashMap<String, usize>,
    timing: BTreeMap<String, f64>,
    predicates: HashMap<Predicate, PredicateCounts>,
    coverage: Option<String>,
}

/// One draw's contribution, under the key [`Observation::argument_key`]
/// gave it: its time unless a stateful rule claimed it, and its value once
/// it has been drawn, as its generator's JSON or else as its printed
/// representation.
#[derive(Default)]
struct Draw {
    seconds: Option<f64>,
    representation: Option<ObservationJson>,
}

/// An `assume` or `reject` call site: the method's name and where it was
/// called.
type Predicate = (&'static str, &'static Location<'static>);

#[derive(Default)]
struct PredicateCounts {
    satisfied: u64,
    unsatisfied: u64,
}

impl Observation {
    /// A key for a draw displayed as `name`, unique across the whole test
    /// case: draws in different naming scopes may share a display name.
    pub(crate) fn argument_key(&mut self, name: &str) -> String {
        let mut suffix = self.counts.get(name).copied().unwrap_or(0) + 1;
        let mut key = if suffix == 1 {
            format!("generate:{name}")
        } else {
            format!("generate:{name}_{suffix}")
        };
        while self.draws.contains_key(&key) {
            suffix += 1;
            key = format!("generate:{name}_{suffix}");
        }
        match self.counts.get_mut(name) {
            Some(count) => *count = suffix,
            None => {
                self.counts.insert(name.to_string(), suffix);
            }
        }
        self.draws.insert(key.clone(), Draw::default());
        key
    }

    /// Add `seconds` to the timing entry `key`: a draw's key, or a key of
    /// its own such as a stateful rule's.
    pub(crate) fn add_time(&mut self, key: &str, seconds: f64) {
        match self.draws.get_mut(key) {
            Some(draw) => *draw.seconds.get_or_insert(0.0) += seconds,
            None => *self.timing.entry(key.to_string()).or_insert(0.0) += seconds,
        }
    }

    /// Count one evaluation of the `method` call at `location`.
    pub(crate) fn record_predicate(
        &mut self,
        method: &'static str,
        location: &'static Location<'static>,
        satisfied: bool,
    ) {
        let counts = self.predicates.entry((method, location)).or_default();
        if satisfied {
            counts.satisfied += 1;
        } else {
            counts.unsatisfied += 1;
        }
    }

    pub(crate) fn record(&mut self, key: &str, representation: ObservationJson) {
        self.draw(key).representation = Some(representation);
    }

    fn draw(&mut self, key: &str) -> &mut Draw {
        self.draws
            .get_mut(key)
            .unwrap_or_else(|| hegel_internal_error!("no observed draw has the key {key:?}"))
    }

    #[cfg(feature = "coverage")]
    pub(crate) fn set_coverage(&mut self, coverage: String) {
        self.coverage = Some(coverage);
    }

    /// Hand the collected data to the engine for `tc`'s observation.
    /// `rejection` is `Some` when the case was rejected, holding where the
    /// assumption failed when that is known.
    pub(crate) fn submit(
        &self,
        tc: &CTestCase,
        rejection: Option<Option<&'static Location<'static>>>,
    ) {
        let mut arguments = String::from("{");
        let printed = self
            .draws
            .iter()
            .filter_map(|(key, draw)| Some((key, draw.representation.as_ref()?)));
        for (i, (key, representation)) in printed.enumerate() {
            if i > 0 {
                arguments.push(',');
            }
            push_json_string(&mut arguments, key);
            arguments.push(':');
            representation.write_to(&mut arguments);
        }
        arguments.push('}');

        let mut metadata = String::from("{\"sys.argv\":");
        metadata.push_str(sys_argv_json());
        write!(metadata, ",\"imported_at\":{}", imported_at()).unwrap();
        if let Some(location) = rejection {
            metadata.push_str(",\"status_reason\":\"failed to satisfy an assumption\"");
            if let Some(location) = location {
                metadata.push_str(",\"status_reason_location\":");
                push_json_string(&mut metadata, &location.to_string());
            }
        }
        metadata.push_str(",\"timing\":{");
        let draw_timing = self
            .draws
            .iter()
            .filter_map(|(key, draw)| Some((key, draw.seconds?)));
        let timing = draw_timing.chain(self.timing.iter().map(|(key, seconds)| (key, *seconds)));
        for (i, (key, seconds)) in timing.enumerate() {
            if i > 0 {
                metadata.push(',');
            }
            push_json_string(&mut metadata, key);
            write!(metadata, ":{seconds}").unwrap();
        }
        metadata.push_str("},\"predicates\":{");
        for (i, ((method, location), counts)) in self.predicates.iter().enumerate() {
            if i > 0 {
                metadata.push(',');
            }
            push_json_string(&mut metadata, &format!("{method}() at {location}"));
            write!(
                metadata,
                ":{{\"satisfied\":{},\"unsatisfied\":{}}}",
                counts.satisfied, counts.unsatisfied
            )
            .unwrap();
        }
        metadata.push('}');
        if let Some(coverage) = &self.coverage {
            write!(metadata, ",\"coverage\":{coverage}").unwrap();
        }
        metadata.push('}');

        tc.set_observation_data(&arguments);
        tc.set_observation_metadata(&metadata);
    }
}

/// When Hegel was first used in this process, in seconds since the Unix
/// epoch: the counterpart of the time another frontend's module was
/// imported. Each run reads it as it starts.
pub(crate) fn imported_at() -> f64 {
    static IMPORTED_AT: OnceLock<f64> = OnceLock::new();
    *IMPORTED_AT.get_or_init(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0.0, |since| since.as_secs_f64())
    })
}

/// The process's arguments as a JSON array, built on first use: they do not
/// change while it runs.
fn sys_argv_json() -> &'static str {
    static SYS_ARGV: OnceLock<String> = OnceLock::new();
    SYS_ARGV.get_or_init(|| {
        let mut json = String::from("[");
        for (i, arg) in std::env::args_os().enumerate() {
            if i > 0 {
                json.push(',');
            }
            push_json_string(&mut json, &arg.to_string_lossy());
        }
        json.push(']');
        json
    })
}

pub(crate) fn push_json_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => write!(out, "\\u{:04x}", c as u32).unwrap(),
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
#[path = "../tests/embedded/observability_tests.rs"]
mod tests;
