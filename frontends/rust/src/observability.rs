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

use crate::ffi::ListenerHandle;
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
