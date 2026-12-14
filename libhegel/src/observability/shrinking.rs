use crate::sys::sync::Mutex;
use core::sync::atomic::{AtomicBool, Ordering};

/// The shrink pass invocation a test case belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ShrinkStep {
    pub(crate) pass: &'static str,
    pub(crate) sweep: crate::native::shrinker::SweepMode,
    /// Numbers pass invocations within the run, from 1.
    pub(crate) invocation: u64,
    /// Numbers the candidates the invocation tried, from 1, counting ones the
    /// execution cache answered.
    pub(crate) candidate: u64,
    /// Whether the candidate is a prefix the test extends with random
    /// choices, rather than a full choice sequence.
    pub(crate) probe: bool,
}

/// What the shrinker made of the execution of one candidate, known only after
/// the test case finished.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ShrinkVerdict {
    pub(crate) invocation: u64,
    pub(crate) candidate: u64,
    /// Whether the choices the test made drifted from the candidate's.
    pub(crate) misaligned: bool,
    /// Whether the shrinker adopted the result as its new target.
    pub(crate) accepted: bool,
}

#[derive(Default)]
struct State {
    current: Option<ShrinkStep>,
    invocations: u64,
    verdict: Option<ShrinkVerdict>,
}

pub(crate) struct ShrinkObserver {
    enabled: AtomicBool,
    state: Mutex<State>,
}

impl ShrinkObserver {
    pub(crate) fn new() -> Self {
        Self {
            enabled: AtomicBool::new(false),
            state: Mutex::new(State::default()),
        }
    }

    pub(crate) fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
    }

    fn active(&self) -> Option<crate::sys::sync::MutexGuard<'_, State>> {
        self.enabled
            .load(Ordering::Relaxed)
            .then(|| self.state.lock())
    }

    pub(crate) fn shrink_step(&self) -> Option<ShrinkStep> {
        self.active()?.current
    }

    pub(crate) fn enter_pass(
        &self,
        pass: &'static str,
        sweep: crate::native::shrinker::SweepMode,
    ) -> Option<ShrinkStep> {
        let mut state = self.active()?;
        state.invocations += 1;
        let invocation = state.invocations;
        state.current.replace(ShrinkStep {
            pass,
            sweep,
            invocation,
            candidate: 0,
            probe: false,
        })
    }

    pub(crate) fn leave_pass(&self, previous: Option<ShrinkStep>) {
        if let Some(mut state) = self.active() {
            state.current = previous;
        }
    }

    pub(crate) fn next_candidate(&self, probe: bool) {
        if let Some(mut state) = self.active() {
            if let Some(step) = &mut state.current {
                step.candidate += 1;
                step.probe = probe;
            }
        }
    }

    pub(crate) fn executed(&self, misaligned: impl FnOnce() -> bool) {
        if let Some(mut state) = self.active() {
            if let Some(step) = state.current {
                state.verdict = Some(ShrinkVerdict {
                    invocation: step.invocation,
                    candidate: step.candidate,
                    misaligned: misaligned(),
                    accepted: false,
                });
            }
        }
    }

    pub(crate) fn adopted(&self) {
        if let Some(mut state) = self.active() {
            if let (Some(step), Some(verdict)) = (state.current, &mut state.verdict) {
                if (step.invocation, step.candidate) == (verdict.invocation, verdict.candidate) {
                    verdict.accepted = true;
                }
            }
        }
    }

    pub(crate) fn take_verdict(&self) -> Option<ShrinkVerdict> {
        self.active()?.verdict.take()
    }
}

#[cfg(test)]
#[path = "../../tests/embedded/observability/shrinking_tests.rs"]
mod tests;
