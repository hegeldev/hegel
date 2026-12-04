//! The suspension point between the engine and whoever drives it.
//!
//! The engine ([`crate::native::test_runner`]) is written as async code with
//! exactly one kind of await point: offering a test case's
//! [`DataSource`](crate::backend::DataSource) to its driver via
//! [`CaseExchange::offer`]. The engine future never schedules wakeups — it is
//! only ever resumed by its driver polling it again — so no executor is
//! involved anywhere: drivers poll with a no-op waker on their own thread,
//! one poll per test case (`hegel_next_test_case`) or in a loop to
//! completion (the test-only `drive`).
//!
//! The protocol is strict alternation. Polling the engine future either
//! returns `Ready` (the run is finished) or `Pending`, in which case the
//! engine has stored exactly one offered case in the exchange for the driver
//! to [`take`](CaseExchange::take). The driver must finish that case —
//! everything through `mark_complete` — before polling again: the next poll
//! resumes the engine, which immediately reads the case's outcome off its
//! handle.

use alloc::boxed::Box;
use core::future::Future;
use core::pin::Pin;
use core::task::{Context, Poll};

use crate::backend::DataSource;
use crate::control::{InternalError, hegel_internal_unwrap};
use crate::settings::Phase;
use crate::sys::sync::Mutex;

/// A data source handed across the exchange, one per test case.
pub(crate) type BoxedDataSource = Box<dyn DataSource + Send + Sync>;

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

/// One engine-to-driver handoff slot. See the module docs for the protocol.
pub(crate) struct CaseExchange {
    /// The search phase the run is in, or `None` once the search is over:
    /// the final replay of each failure, or a blob reproduction.
    pub(crate) phase: Mutex<Option<Phase>>,
    /// Set while the engine replays a known failure inside a phase, such as
    /// a shrink verification. The replay's time counts toward the phase.
    replaying: Mutex<bool>,
    /// The shrink pass invocation running, if any.
    /// Whether observability is on. The shrink bookkeeping below costs one
    /// load of this when it is off.
    observing: core::sync::atomic::AtomicBool,
    shrink_step: Mutex<Option<ShrinkStep>>,
    invocations: Mutex<u64>,
    verdict: Mutex<Option<ShrinkVerdict>>,
    pub(crate) statistics: Mutex<Option<Box<crate::observability::statistics::Statistics>>>,
    slot: Mutex<Option<BoxedDataSource>>,
}

impl CaseExchange {
    pub(crate) fn new() -> Self {
        CaseExchange {
            phase: Mutex::new(Some(Phase::Generate)),
            replaying: Mutex::new(false),
            observing: core::sync::atomic::AtomicBool::new(false),
            shrink_step: Mutex::new(None),
            invocations: Mutex::new(0),
            verdict: Mutex::new(None),
            statistics: Mutex::new(None),
            slot: Mutex::new(None),
        }
    }

    /// The phase observability attributes a new test case to, or `None` for
    /// a replay, which is neither recorded nor counted.
    pub(crate) fn observed_phase(&self) -> Option<Phase> {
        if *self.replaying.lock() {
            None
        } else {
            *self.phase.lock()
        }
    }

    pub(crate) fn observe(&self) {
        self.observing
            .store(true, core::sync::atomic::Ordering::Relaxed);
    }

    fn observing(&self) -> bool {
        self.observing.load(core::sync::atomic::Ordering::Relaxed)
    }

    pub(crate) fn shrink_step(&self) -> Option<ShrinkStep> {
        *self.shrink_step.lock()
    }

    /// Start a new invocation of `pass`, returning the step it interrupts for
    /// [`Self::leave_pass`].
    pub(crate) fn enter_pass(
        &self,
        pass: &'static str,
        sweep: crate::native::shrinker::SweepMode,
    ) -> Option<ShrinkStep> {
        if !self.observing() {
            return None;
        }
        let mut invocations = self.invocations.lock();
        *invocations += 1;
        self.shrink_step.lock().replace(ShrinkStep {
            pass,
            sweep,
            invocation: *invocations,
            candidate: 0,
            probe: false,
        })
    }

    pub(crate) fn leave_pass(&self, previous: Option<ShrinkStep>) {
        if !self.observing() {
            return;
        }
        *self.shrink_step.lock() = previous;
    }

    /// Count a candidate of the running pass invocation.
    pub(crate) fn next_candidate(&self, probe: bool) {
        if !self.observing() {
            return;
        }
        if let Some(step) = self.shrink_step.lock().as_mut() {
            step.candidate += 1;
            step.probe = probe;
        }
    }

    /// The running candidate executed. `misaligned` is only called when
    /// observability is on.
    pub(crate) fn executed(&self, misaligned: impl FnOnce() -> bool) {
        if !self.observing() {
            return;
        }
        if let Some(step) = self.shrink_step() {
            *self.verdict.lock() = Some(ShrinkVerdict {
                invocation: step.invocation,
                candidate: step.candidate,
                misaligned: misaligned(),
                accepted: false,
            });
        }
    }

    /// The shrinker adopted the running candidate. A candidate the execution
    /// cache answered has no verdict to mark.
    pub(crate) fn adopted(&self) {
        if !self.observing() {
            return;
        }
        let step = self.shrink_step();
        if let Some(verdict) = self.verdict.lock().as_mut() {
            if step.is_some_and(|s| {
                (s.invocation, s.candidate) == (verdict.invocation, verdict.candidate)
            }) {
                verdict.accepted = true;
            }
        }
    }

    pub(crate) fn take_verdict(&self) -> Option<ShrinkVerdict> {
        self.verdict.lock().take()
    }

    pub fn set_phase(&self, phase: Option<Phase>) -> Option<Phase> {
        let previous = core::mem::replace(&mut *self.phase.lock(), phase);
        if let Some(stats) = self.statistics.lock().as_mut() {
            stats.enter(phase, crate::sys::Instant::now());
        }
        previous
    }

    /// Restore the caller's phase even when the scope returns an error.
    pub fn scoped_phase(&self, phase: Option<Phase>) -> impl Drop + '_ {
        struct Restore<'a>(&'a CaseExchange, Option<Phase>);
        impl Drop for Restore<'_> {
            fn drop(&mut self) {
                self.0.set_phase(self.1);
            }
        }
        Restore(self, self.set_phase(phase))
    }

    /// Mark the test cases until the guard drops as replays. Restore the
    /// previous state even when the replay returns an error.
    pub fn scoped_replay(&self) -> impl Drop + '_ {
        struct Restore<'a>(&'a CaseExchange, bool);
        impl Drop for Restore<'_> {
            fn drop(&mut self) {
                *self.0.replaying.lock() = self.1;
            }
        }
        Restore(self, core::mem::replace(&mut *self.replaying.lock(), true))
    }

    /// Yield `ds` to the driver. The returned future stores `ds` in the
    /// exchange and suspends; by the alternation protocol it resolves on the
    /// next poll, which the driver performs only once the case is complete.
    pub(crate) fn offer(&self, ds: BoxedDataSource) -> Offer<'_> {
        Offer {
            exchange: self,
            ds: Some(ds),
        }
    }

    /// Take the case the engine just offered. `Err` if the engine suspended
    /// without offering one, which the alternation protocol rules out — a
    /// bug in the engine, surfaced by the driver as a run-level error
    /// instead of a panic.
    pub(crate) fn take(&self) -> Result<BoxedDataSource, InternalError> {
        let taken = self.slot.lock().take();
        Ok(hegel_internal_unwrap!(
            taken,
            "the engine suspended without offering a test case"
        ))
    }
}

impl Default for CaseExchange {
    fn default() -> Self {
        Self::new()
    }
}

/// Future returned by [`CaseExchange::offer`]: stores the data source and
/// returns `Pending` on the first poll, `Ready` on the next.
pub(crate) struct Offer<'a> {
    exchange: &'a CaseExchange,
    ds: Option<BoxedDataSource>,
}

impl Future for Offer<'_> {
    type Output = ();

    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<()> {
        let this = self.get_mut();
        match this.ds.take() {
            Some(ds) => {
                *this.exchange.slot.lock() = Some(ds);
                Poll::Pending
            }
            None => Poll::Ready(()),
        }
    }
}

/// Run an engine future to completion on the calling thread, handing each
/// test case it offers through `exchange` to `run_case`. `run_case` must
/// finish the case — everything through `mark_complete` — before returning,
/// upholding the alternation protocol. Test-only: the C ABI drives the
/// engine future one poll per `hegel_next_test_case` call instead.
#[cfg(any(test, feature = "__bench"))]
pub(crate) fn drive<F: Future>(
    exchange: &CaseExchange,
    fut: F,
    mut run_case: impl FnMut(BoxedDataSource),
) -> F::Output {
    let mut fut = core::pin::pin!(fut);
    let mut cx = Context::from_waker(core::task::Waker::noop());
    loop {
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(out) => return out,
            Poll::Pending => run_case(exchange.take().unwrap()),
        }
    }
}

/// Test helper: run a future that must complete without offering any test
/// case — e.g. a shrinker driven by a synchronous probe.
#[cfg(test)]
pub(crate) fn drive_no_yield<F: Future>(fut: F) -> F::Output {
    let mut fut = core::pin::pin!(fut);
    match fut
        .as_mut()
        .poll(&mut Context::from_waker(core::task::Waker::noop()))
    {
        Poll::Ready(out) => out,
        Poll::Pending => unreachable!("future offered a test case but none was expected"),
    }
}

#[cfg(test)]
#[path = "../tests/embedded/exchange_tests.rs"]
mod tests;
