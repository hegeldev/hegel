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

use crate::control::hegel_internal_error;
use crate::ffi::{CTestCase, ListenerHandle};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use std::marker::PhantomData;
use std::sync::OnceLock;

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

/// What the frontend contributes to one observed test case: each printed
/// draw's representation and the time spent drawing it, gathered from
/// every handle onto the case and sent once before it completes.
#[derive(Default)]
pub(crate) struct Observation {
    draws: BTreeMap<String, Draw>,
    counts: HashMap<String, usize>,
}

/// One draw's contribution, under the key [`Observation::argument_key`]
/// gave it: its time, and its value once it has been drawn, as its
/// generator's JSON or else as its printed representation.
#[derive(Default)]
struct Draw {
    seconds: f64,
    representation: Option<ObservationJson>,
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

    pub(crate) fn add_time(&mut self, key: &str, seconds: f64) {
        self.draw(key).seconds += seconds;
    }

    pub(crate) fn record(&mut self, key: &str, representation: ObservationJson) {
        self.draw(key).representation = Some(representation);
    }

    fn draw(&mut self, key: &str) -> &mut Draw {
        self.draws
            .get_mut(key)
            .unwrap_or_else(|| hegel_internal_error!("no observed draw has the key {key:?}"))
    }

    /// Hand the collected data to the engine for `tc`'s observation.
    pub(crate) fn submit(&self, tc: &CTestCase) {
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
        metadata.push_str(",\"timing\":{");
        for (i, (key, draw)) in self.draws.iter().enumerate() {
            if i > 0 {
                metadata.push(',');
            }
            push_json_string(&mut metadata, key);
            write!(metadata, ":{}", draw.seconds).unwrap();
        }
        metadata.push_str("}}");

        tc.set_observation_data(&arguments);
        tc.set_observation_metadata(&metadata);
    }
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

fn push_json_string(out: &mut String, s: &str) {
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
