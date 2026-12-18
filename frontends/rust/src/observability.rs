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

use crate::ffi::{CTestCase, ListenerHandle};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write;
use std::marker::PhantomData;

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

/// What the frontend contributes to one observed test case: each printed
/// draw's representation and the time spent drawing it, gathered from
/// every handle onto the case and sent once before it completes.
#[derive(Default)]
pub(crate) struct Observation {
    arguments: BTreeMap<String, String>,
    timing: BTreeMap<String, f64>,
    counts: HashMap<String, usize>,
    keys: HashSet<String>,
    coverage: Option<String>,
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
        while self.keys.contains(&key) {
            suffix += 1;
            key = format!("generate:{name}_{suffix}");
        }
        self.counts.insert(name.to_string(), suffix);
        self.keys.insert(key.clone());
        key
    }

    pub(crate) fn add_time(&mut self, key: &str, seconds: f64) {
        *self.timing.entry(key.to_string()).or_insert(0.0) += seconds;
    }

    #[cfg(feature = "coverage")]
    pub(crate) fn set_coverage(&mut self, coverage: String) {
        self.coverage = Some(coverage);
    }

    pub(crate) fn record(&mut self, key: String, representation: String) {
        self.arguments.insert(key, representation);
    }

    /// Hand the collected data to the engine for `tc`'s observation.
    pub(crate) fn submit(&self, tc: &CTestCase) {
        let mut arguments = String::from("{");
        for (i, (key, representation)) in self.arguments.iter().enumerate() {
            if i > 0 {
                arguments.push(',');
            }
            push_json_string(&mut arguments, key);
            arguments.push(':');
            push_json_string(&mut arguments, representation);
        }
        arguments.push('}');

        let mut metadata = String::from("{\"sys.argv\":[");
        for (i, arg) in std::env::args_os().enumerate() {
            if i > 0 {
                metadata.push(',');
            }
            push_json_string(&mut metadata, &arg.to_string_lossy());
        }
        metadata.push_str("],\"timing\":{");
        for (i, (key, seconds)) in self.timing.iter().enumerate() {
            if i > 0 {
                metadata.push(',');
            }
            push_json_string(&mut metadata, key);
            write!(metadata, ":{seconds}").unwrap();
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
