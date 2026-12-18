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

/// Tell Antithesis that setup is over, then wait for it to start the first
/// rollout from the snapshot it takes.
///
/// Everything before the call runs once and is shared by every timeline;
/// everything after it runs afresh in each timeline, so draw anything that
/// should differ between timelines, such as a client's configuration or
/// which nodes it targets, after it. Calling it again, or from a process
/// started after the snapshot, reports setup complete and returns at once.
///
/// Outside Antithesis it does nothing. Without the rollouts directory
/// Antithesis provides, as under `snouty validate`, it reports setup
/// complete and returns at once.
///
/// Once it has been called, the first round of every state machine in the
/// process after Antithesis starts a new rollout re-randomizes the
/// machine's swarm configuration, so each branch of a timeline explores
/// new settings.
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
