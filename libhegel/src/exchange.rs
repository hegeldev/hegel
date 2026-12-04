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
use crate::sys::sync::Mutex;

/// A data source handed across the exchange, one per test case.
pub(crate) type BoxedDataSource = Box<dyn DataSource + Send + Sync>;

/// The phase of a run that a test case runs in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum RunPhase {
    Reproduce,
    Reuse,
    Generate,
    Target,
    Shrink,
    Verify,
    Confirmation,
    Backtrack,
    Final,
}

impl RunPhase {
    pub(crate) const ALL: [RunPhase; 9] = [
        RunPhase::Reproduce,
        RunPhase::Reuse,
        RunPhase::Generate,
        RunPhase::Target,
        RunPhase::Shrink,
        RunPhase::Verify,
        RunPhase::Confirmation,
        RunPhase::Backtrack,
        RunPhase::Final,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            RunPhase::Reproduce => "reproduce",
            RunPhase::Reuse => "reuse",
            RunPhase::Generate => "generate",
            RunPhase::Target => "target",
            RunPhase::Shrink => "shrink",
            RunPhase::Verify => "verify",
            RunPhase::Confirmation => "confirmation",
            RunPhase::Backtrack => "backtrack",
            RunPhase::Final => "final",
        }
    }

    /// A phase name `HEGEL_EXPERIMENTAL_OBSERVABILITY_PHASES` accepts. Replay
    /// phases are not accepted because the engine never records them.
    pub(crate) fn parse_observable(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|phase| phase.name() == name && !phase.is_replay())
    }

    /// Whether the phase replays a failure the engine already found.
    pub(crate) fn is_replay(self) -> bool {
        matches!(
            self,
            RunPhase::Verify | RunPhase::Confirmation | RunPhase::Backtrack | RunPhase::Final
        )
    }
}

/// One engine-to-driver handoff slot. See the module docs for the protocol.
pub(crate) struct CaseExchange {
    pub(crate) phase: Mutex<RunPhase>,
    pub(crate) statistics: Mutex<Option<Box<crate::observability::statistics::Statistics>>>,
    slot: Mutex<Option<BoxedDataSource>>,
}

impl CaseExchange {
    pub(crate) fn new() -> Self {
        CaseExchange {
            phase: Mutex::new(RunPhase::Generate),
            statistics: Mutex::new(None),
            slot: Mutex::new(None),
        }
    }

    pub fn set_phase(&self, phase: RunPhase) -> RunPhase {
        let previous = core::mem::replace(&mut *self.phase.lock(), phase);
        if let Some(stats) = self.statistics.lock().as_mut() {
            stats.enter(phase, crate::sys::Instant::now());
        }
        previous
    }

    /// Confirmation and verification can interrupt several phases. Restore the
    /// caller's phase even when the replay returns an error.
    pub fn scoped_phase(&self, phase: RunPhase) -> impl Drop + '_ {
        struct Restore<'a>(&'a CaseExchange, RunPhase);
        impl Drop for Restore<'_> {
            fn drop(&mut self) {
                self.0.set_phase(self.1);
            }
        }
        Restore(self, self.set_phase(phase))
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
