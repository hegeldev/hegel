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
