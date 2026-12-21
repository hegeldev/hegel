//! Running under [Antithesis](https://antithesis.com/).
//!
//! An Antithesis driver sets up the system under test, calls
//! [`setup_complete`], then does its per-timeline setup, with faults
//! paused so the setup itself is not interrupted, and runs its test:
//!
//! ```no_run
//! use hegel::TestCase;
//! use hegel::generators as gs;
//! # struct Db;
//! # impl Db {
//! #     fn connect(_addr: &str) -> Result<Db, ()> { Ok(Db) }
//! #     fn insert(&self, _key: u64, _value: &str) -> Result<(), ()> { Ok(()) }
//! # }
//!
//! #[hegel::main]
//! fn main(tc: TestCase) {
//!     // Start the system under test: this runs once, before Antithesis
//!     // takes its snapshot.
//!     hegel::antithesis::setup_complete();
//!     // Everything from here runs afresh in every timeline.
//!     let db = hegel::antithesis::with_faults_paused(&tc, |tc| {
//!         let db = Db::connect("db:5432").unwrap();
//!         for key in 0..tc.draw(gs::integers::<u64>().max_value(10)) {
//!             db.insert(key, &tc.draw(gs::text())).unwrap();
//!         }
//!         db
//!     });
//!     // Run the state machines against `db`.
//! }
//! ```

use crate::TestCase;
use crate::test_case::raise_for_rc;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

/// Tell Antithesis that setup is over, then wait for the fuzzing campaign
/// to start.
///
/// On tenants running Antithesis 69 or later this returns once the first
/// Antithesis rollout starts, which marks the start of the fuzzing
/// campaign. A later call, or one from a process started after the first
/// rollout, returns at once. On older tenants, or under `snouty validate`,
/// it reports setup complete and returns at once. Outside Antithesis it
/// does nothing.
///
/// A failure to report setup complete, or to watch for the first rollout,
/// is logged to stderr, and the call returns without waiting.
pub fn setup_complete() {
    crate::ffi::antithesis_setup_complete();
}

/// Run `f` with fault injection paused, as for per-timeline setup or a
/// check that must observe the system under test without a fault landing
/// in the middle of it. `f` gets `tc` to draw from. Faults resume when `f`
/// returns or panics. Outside Antithesis it just runs `f`.
///
/// Pausing stops new faults and heals ongoing ones, but the system under
/// test may still take a while to recover: nodes may be restarting and
/// connections retrying. Write `f` to wait for the system to be ready, for
/// example by retrying its first request, rather than assuming it already
/// is.
///
/// ```no_run
/// use hegel::TestCase;
/// use hegel::generators as gs;
/// use std::time::Duration;
/// # struct Db;
/// # impl Db {
/// #     fn connect(_addr: &str) -> Result<Db, ()> { Ok(Db) }
/// #     fn insert(&self, _key: u64, _value: &str) -> Result<(), ()> { Ok(()) }
/// # }
///
/// #[hegel::main]
/// fn main(tc: TestCase) {
///     let db = hegel::antithesis::with_faults_paused(&tc, |tc| {
///         // The database may still be recovering from a healed fault.
///         let db = loop {
///             match Db::connect("db:5432") {
///                 Ok(db) => break db,
///                 Err(_) => std::thread::sleep(Duration::from_millis(100)),
///             }
///         };
///         for key in 0..tc.draw(gs::integers::<u64>().max_value(10)) {
///             db.insert(key, &tc.draw(gs::text())).unwrap();
///         }
///         db
///     });
///     // Run the state machines against `db`.
/// }
/// ```
///
/// # Panics
///
/// When Antithesis's fault-control program fails to pause or resume
/// faults, as a usage error rather than a failing test case; if `f` itself
/// panics, its panic wins.
pub fn with_faults_paused<R>(tc: &TestCase, f: impl FnOnce(&TestCase) -> R) -> R {
    tc.with_ctc(|ctc| ctc.pause_faults())
        .unwrap_or_else(|rc| raise_for_rc(rc));
    let result = catch_unwind(AssertUnwindSafe(|| f(tc)));
    let unpaused = tc.with_ctc(|ctc| ctc.unpause_faults());
    let result = result.unwrap_or_else(|panic| resume_unwind(panic));
    unpaused.unwrap_or_else(|rc| raise_for_rc(rc));
    result
}
