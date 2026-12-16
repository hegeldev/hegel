use alloc::format;
use alloc::string::ToString;
use alloc::vec::Vec;

use super::choices::EngineError;
use crate::antithesis::Lifecycle;

/// Run setup: before Antithesis snapshots the system. Hegel reports setup
/// complete to Antithesis once these callbacks have run.
pub const RUN_SETUP: &str = "antithesis:run:setup";

/// Timeline setup: once Antithesis has started the first rollout, so every
/// timeline runs these callbacks afresh, with faults paused.
pub const TIMELINE_SETUP: &str = "antithesis:timeline:setup";

/// The hooks a state machine may declare callbacks for, by name.
pub const HOOK_NAMES: [&str; 2] = [RUN_SETUP, TIMELINE_SETUP];

/// How far [`Hooks::next`] has got through the declared callbacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Callbacks are still being declared.
    Declaring,
    /// Handing out run setup callbacks; the position of the next.
    RunSetup(usize),
    /// Handing out timeline setup callbacks; the position of the next.
    TimelineSetup(usize),
    /// Every callback handed out.
    Done,
    /// A step failed, so no more callbacks will run.
    Failed,
}

/// A state machine's hook callbacks, and the Antithesis lifecycle steps
/// between them.
#[derive(Debug)]
pub(crate) struct Hooks {
    /// The declaration indices of the run setup callbacks, in order.
    run_setup: Vec<i64>,
    /// The declaration indices of the timeline setup callbacks, in order.
    timeline_setup: Vec<i64>,
    phase: Phase,
}

impl Hooks {
    pub(crate) fn new() -> Hooks {
        Hooks {
            run_setup: Vec::new(),
            timeline_setup: Vec::new(),
            phase: Phase::Declaring,
        }
    }

    /// Declare the callback `name` for the hook `hook` (one of
    /// [`HOOK_NAMES`]): its index is the number of callbacks declared
    /// before it. `name` is for error messages.
    ///
    /// Errors with `InvalidArgument` for an unknown hook name, or once
    /// [`Self::next`] has run.
    pub(crate) fn add(&mut self, hook: &str, name: &str) -> Result<(), EngineError> {
        let index = (self.run_setup.len() + self.timeline_setup.len()) as i64;
        if self.phase != Phase::Declaring {
            return Err(EngineError::InvalidArgument(format!(
                "state machine hook callback {index} ({name}) added after the machine's hooks \
                 began to run"
            )));
        }
        match hook {
            RUN_SETUP => self.run_setup.push(index),
            TIMELINE_SETUP => self.timeline_setup.push(index),
            _ => {
                return Err(EngineError::InvalidArgument(format!(
                    "unknown state machine hook {hook:?} for callback {index} ({name}); the \
                     hooks are {}",
                    HOOK_NAMES.join(", ")
                )));
            }
        }
        Ok(())
    }

    /// Whether every declared callback has been handed out, so the machine
    /// may start. True for a machine that declares none.
    pub(crate) fn finished(&self) -> bool {
        self.phase == Phase::Done || (self.run_setup.is_empty() && self.timeline_setup.is_empty())
    }

    /// The index of the next callback to run, or `None` once every one has
    /// run.
    ///
    /// The run setup callbacks come first, in declaration order. Inside
    /// Antithesis the first call starts watching for rollouts, and once the
    /// run setup callbacks have run it reports setup complete and blocks
    /// until Antithesis starts the first rollout (see
    /// [`Lifecycle::wait_for_first_rollout`]). The timeline setup
    /// callbacks follow, in declaration order, with fault injection paused
    /// from before the first until the call after the last. Without the
    /// rollouts directory, outside Antithesis or under `snouty validate`,
    /// there is one timeline, and the callbacks run back to back.
    ///
    /// Every machine runs its own callbacks, since each has its own model.
    /// Only the first machine in a process runs its run setup callbacks
    /// before the snapshot: a later one runs them inside the timeline, and
    /// Antithesis ignores the setup complete it reports again.
    ///
    /// Any error is final: every later call fails, no callback can be
    /// added, and the machine cannot start.
    pub(crate) fn next(&mut self, lifecycle: &Lifecycle) -> Result<Option<i64>, EngineError> {
        let next = self.advance(lifecycle);
        if next.is_err() {
            self.phase = Phase::Failed;
        }
        next
    }

    fn advance(&mut self, lifecycle: &Lifecycle) -> Result<Option<i64>, EngineError> {
        let fail = EngineError::InvalidArgument;
        loop {
            match self.phase {
                Phase::Declaring if self.finished() => self.phase = Phase::Done,
                Phase::Declaring => {
                    lifecycle
                        .prepare(!self.timeline_setup.is_empty())
                        .map_err(fail)?;
                    self.phase = Phase::RunSetup(0);
                }
                Phase::RunSetup(next) if next < self.run_setup.len() => {
                    self.phase = Phase::RunSetup(next + 1);
                    return Ok(Some(self.run_setup[next]));
                }
                Phase::RunSetup(_) => {
                    lifecycle.setup_complete().map_err(fail)?;
                    lifecycle.wait_for_first_rollout().map_err(fail)?;
                    if !self.timeline_setup.is_empty() {
                        lifecycle.pause_faults().map_err(fail)?;
                    }
                    self.phase = Phase::TimelineSetup(0);
                }
                Phase::TimelineSetup(next) if next < self.timeline_setup.len() => {
                    self.phase = Phase::TimelineSetup(next + 1);
                    return Ok(Some(self.timeline_setup[next]));
                }
                Phase::TimelineSetup(_) => {
                    if self.faults_paused() {
                        lifecycle.unpause_faults().map_err(fail)?;
                    }
                    self.phase = Phase::Done;
                }
                Phase::Done => return Ok(None),
                Phase::Failed => {
                    return Err(fail(
                        "state machine hooks requested after one of their steps failed".to_string(),
                    ));
                }
            }
        }
    }

    /// Resume fault injection if a timeline setup callback was abandoned
    /// with faults paused, such as one that failed.
    pub(crate) fn abandon(&mut self, lifecycle: &Lifecycle) {
        if self.faults_paused() {
            self.phase = Phase::Done;
            let _ = lifecycle.unpause_faults();
        }
    }

    /// Whether fault injection is paused: throughout the timeline setup
    /// phase, when there are timeline setup callbacks.
    fn faults_paused(&self) -> bool {
        matches!(self.phase, Phase::TimelineSetup(_)) && !self.timeline_setup.is_empty()
    }
}

#[cfg(all(test, unix))]
#[path = "../../../tests/embedded/native/hooks_tests.rs"]
pub(crate) mod tests;
