//! Running under [Antithesis](https://antithesis.com/).
//!
//! An Antithesis driver sets up the system under test, calls
//! [`setup_complete`], then does its per-timeline setup and runs its test:
//!
//! ```no_run
//! use hegel::TestCase;
//! use hegel::generators as gs;
//!
//! #[hegel::main]
//! fn main(tc: TestCase) {
//!     // Start the system under test: this runs once, before Antithesis
//!     // takes its snapshot.
//!     hegel::antithesis::setup_complete();
//!     // Everything from here runs afresh in every timeline.
//!     let _replica: u8 = tc.draw(gs::integers::<u8>().max_value(2));
//!     // Run the state machines against the replica.
//! }
//! ```

use crate::TestCase;
use crate::test_case::raise_for_rc;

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
/// # Panics
///
/// When setup complete cannot be reported, or the rollouts directory
/// cannot be watched. Inside a test this is a usage error, not a failing
/// test case.
pub fn setup_complete() {
    if let Err(message) = crate::ffi::antithesis_setup_complete() {
        crate::test_case::invalid_argument!("{message}");
    }
}

/// Run `f` with fault injection paused, as for a check that must observe
/// the system under test without a fault landing in the middle of it.
/// `f` gets `tc` to draw from. Faults resume when `f` returns or panics.
/// Outside Antithesis it just runs `f`.
///
/// ```no_run
/// use hegel::TestCase;
/// use hegel::generators as gs;
///
/// #[hegel::main]
/// fn main(tc: TestCase) {
///     let replica = hegel::antithesis::with_faults_paused(&tc, |tc| {
///         tc.draw(gs::integers::<u8>().max_value(2))
///     });
///     assert!(replica <= 2);
/// }
/// ```
///
/// # Panics
///
/// When Antithesis's fault-control program fails to pause or resume
/// faults, as a usage error rather than a failing test case; if `f` itself
/// panics, its panic wins.
pub fn with_faults_paused<R>(tc: &TestCase, f: impl FnOnce(&TestCase) -> R) -> R {
    let _paused = FaultsPaused::new(tc);
    f(tc)
}

/// Fault injection paused on a test case for the guard's lifetime
/// (`hegel_pause_faults` on creation, `hegel_unpause_faults` on drop), so
/// code that unwinds still unpauses. An engine error from either call
/// surfaces through [`raise_for_rc`], except from a drop while a panic is
/// already unwinding, where that panic wins.
pub(crate) struct FaultsPaused<'a> {
    tc: &'a TestCase,
}

impl<'a> FaultsPaused<'a> {
    pub(crate) fn new(tc: &'a TestCase) -> Self {
        tc.with_ctc(|ctc| ctc.pause_faults())
            .unwrap_or_else(|rc| raise_for_rc(rc));
        FaultsPaused { tc }
    }
}

impl Drop for FaultsPaused<'_> {
    fn drop(&mut self) {
        if let Err(rc) = self.tc.with_ctc(|ctc| ctc.unpause_faults()) {
            if !std::thread::panicking() {
                raise_for_rc(rc);
            }
        }
    }
}
