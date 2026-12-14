use crate::native::HashMap;
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::string::ToString;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::backend::{DataSource, DataSourceError, Failure, RunError, TestCaseResult};
use crate::native::bignum::BigInt;
use crate::native::core::{
    ChoiceNode, Divergence, EngineError, InterestingOrigin, ManyState, NativeStateMachine,
    NativeTestCase, NativeTestCaseHandle, NativeVariables, RecursionState, Span, Status,
};
use crate::native::draws;

pub struct NativeDataSource {
    inner: NativeTestCaseHandle,
    aborted: AtomicBool,
    draw_nanos: Option<Arc<AtomicU64>>,
}

impl NativeDataSource {
    /// Create a new `NativeDataSource` and return a shared handle to its
    /// stream.
    ///
    /// The handle is the only way the engine reads back per-test-case
    /// state: choice nodes, spans, and the outcome reported by
    /// [`DataSource::mark_complete`].
    pub fn new(ntc: NativeTestCase) -> (Self, NativeTestCaseHandle) {
        let handle: NativeTestCaseHandle = Arc::new(crate::sys::sync::Mutex::new(ntc));
        (Self::from_handle(Arc::clone(&handle)), handle)
    }

    /// Wrap an existing stream handle — used for the root stream (via
    /// [`Self::new`]) and for cloned streams (via
    /// [`DataSource::clone_stream`]). Each wrapper has its own abort latch,
    /// so one stream aborting on overrun doesn't mark its siblings' sources
    /// aborted.
    fn from_handle(handle: NativeTestCaseHandle) -> Self {
        NativeDataSource {
            inner: handle,
            aborted: AtomicBool::new(false),
            draw_nanos: None,
        }
    }

    /// Convenience: extract choice nodes from a handle after a test case.
    ///
    /// Reassembles first, so once the family has concluded every clone node
    /// carries its stream's realized record and the returned sequence is the
    /// self-contained pieced-together choice sequence of the whole family.
    pub fn take_nodes(handle: &NativeTestCaseHandle) -> Vec<ChoiceNode> {
        let mut ntc = handle.lock();
        ntc.reassemble();
        ntc.nodes.clone()
    }

    /// Convenience: extract spans from a handle after a test case.
    pub fn take_spans(handle: &NativeTestCaseHandle) -> Vec<Span> {
        handle.lock().spans.clone().into_vec()
    }

    /// Read the `tc.target()` observations the test body recorded.
    ///
    /// Used by the targeting phase in `test_runner` to read back per-label
    /// scores after a test case completes. Returns a clone without mutating
    /// the shared state: the handle may still be shared with a run-owned
    /// [`crate::HegelTestCase`], so reading it must not perturb it.
    pub fn take_target_observations(handle: &NativeTestCaseHandle) -> HashMap<String, f64> {
        handle.lock().family().target_observations.lock().clone()
    }

    pub fn take_events(handle: &NativeTestCaseHandle) -> Vec<(String, Option<f64>)> {
        handle.lock().family().events.lock().clone()
    }

    /// Where the replay first left its stored counterexample, if it did.
    pub fn take_divergence(handle: &NativeTestCaseHandle) -> Option<Divergence> {
        handle.lock().divergence()
    }

    /// Under a graph walk, the edges the run settled on.
    pub fn take_settled(handle: &NativeTestCaseHandle) -> Vec<(usize, usize)> {
        handle.lock().settled_edges()
    }

    /// Under a graph walk, whether the run ended where the graph ends.
    pub fn take_ended(handle: &NativeTestCaseHandle) -> bool {
        handle.lock().ended_on_end()
    }

    /// The test case's outcome, reconstructed from its family's write-once
    /// conclusion. Whoever concluded the family first — a draw that overran
    /// or hit a terminal assume, or the body via `mark_complete` — set the
    /// status, and a later report could not change it.
    ///
    /// `Err` if the family never concluded — i.e. the driver resumed the
    /// engine without calling `mark_complete` on a case that didn't conclude
    /// during a draw. That violates the driving contract every client must
    /// uphold (libhegel's `hegel_next_test_case` refuses to resume an
    /// unconcluded run, so its callers can't reach this), reported as a
    /// run-level [`RunError::UsageError`] rather than a panic.
    pub fn take_outcome(handle: &NativeTestCaseHandle) -> Result<TestCaseResult, RunError> {
        let conclusion = handle.lock().family().conclusion();
        let Some((status, origin)) = conclusion else {
            return Err(RunError::UsageError(
                "the test case was never marked complete: every test case the \
                 engine offers must be concluded with mark_complete before the \
                 run is resumed"
                    .to_string(),
            ));
        };
        Ok(match status {
            Status::Valid => TestCaseResult::Valid,
            Status::Invalid => TestCaseResult::Invalid,
            Status::EarlyStop => TestCaseResult::Overrun,
            Status::Interesting => TestCaseResult::Interesting(Failure {
                origin: origin.map(|o| o.0).unwrap_or_default(),
                reproduce_blob: None,
                caveat: None,
            }),
        })
    }

    /// Returns true if a previous request triggered a EngineError abort.
    /// Test-only helper — not part of the `DataSource` interface, so
    /// callers must hold a concrete `&NativeDataSource`.
    #[cfg(test)]
    pub(crate) fn test_aborted(&self) -> bool {
        self.aborted.load(Ordering::Relaxed)
    }

    /// Acquire the test-case state under the abort guard.  Returns
    /// `DataSourceError::StopTest` immediately if a previous call has already
    /// aborted the test case so subsequent draws short-circuit without
    /// touching the stream.
    fn with_ntc<R>(
        &self,
        f: impl FnOnce(&mut NativeTestCase) -> Result<R, EngineError>,
    ) -> Result<R, DataSourceError> {
        if self.aborted.load(Ordering::Relaxed) {
            return Err(self.aborted_error());
        }
        let mut ntc = self.inner.lock();
        let result = if let Some(total) = &self.draw_nanos {
            let start = crate::sys::Instant::now();
            let result = f(&mut ntc);
            if let Some(start) = start {
                total.fetch_add(start.elapsed().as_nanos() as u64, Ordering::Relaxed);
            }
            result
        } else {
            f(&mut ntc)
        };
        result.map_err(|e| match e {
            EngineError::Overrun => {
                self.aborted.store(true, Ordering::Relaxed);
                DataSourceError::StopTest
            }
            EngineError::InvalidTestCase => {
                self.aborted.store(true, Ordering::Relaxed);
                DataSourceError::Assume
            }
            EngineError::AssumeViolation => DataSourceError::Assume,
            EngineError::InvalidArgument(msg) => DataSourceError::InvalidArgument(msg),
            EngineError::Internal(e) => DataSourceError::Internal(e),
        })
    }

    fn aborted_error(&self) -> DataSourceError {
        let status = self.inner.lock().status();
        match status {
            Some(Status::Invalid) => DataSourceError::Assume,
            _ => DataSourceError::StopTest,
        }
    }
}

impl DataSource for NativeDataSource {
    fn generate_integer(
        &self,
        min_value: &BigInt,
        max_value: &BigInt,
    ) -> Result<BigInt, DataSourceError> {
        self.with_ntc(|ntc| draws::generate_integer(ntc, min_value, max_value))
    }

    fn generate_float(
        &self,
        spec: &crate::native::draws::FloatSpec,
    ) -> Result<f64, DataSourceError> {
        self.with_ntc(|ntc| draws::generate_float(ntc, spec))
    }

    fn generate_string(
        &self,
        spec: &crate::native::draws::StringSpec,
    ) -> Result<String, DataSourceError> {
        self.with_ntc(|ntc| draws::generate_string(ntc, spec))
    }

    fn generate_grammar(
        &self,
        spec: &crate::native::lark::generate::GrammarSpec,
        max_size: Option<u64>,
    ) -> Result<String, DataSourceError> {
        self.with_ntc(|ntc| crate::native::lark::generate::generate_grammar(ntc, spec, max_size))
    }

    fn grammar_draw_next(
        &self,
        draw: &mut crate::native::lark::grammar_draw::GrammarDraw,
    ) -> Result<Option<usize>, DataSourceError> {
        self.with_ntc(|ntc| draw.next(ntc))
    }

    fn generate_date(
        &self,
        min: crate::native::draws::special::Date,
        max: crate::native::draws::special::Date,
        options: &crate::native::draws::special::DateOptions,
    ) -> Result<crate::native::draws::special::Date, DataSourceError> {
        self.with_ntc(|ntc| crate::native::draws::special::generate_date(ntc, min, max, options))
    }

    fn generate_time(
        &self,
        min: crate::native::draws::special::Time,
        max: crate::native::draws::special::Time,
        precision: crate::native::draws::special::Precision,
    ) -> Result<crate::native::draws::special::Time, DataSourceError> {
        self.with_ntc(|ntc| crate::native::draws::special::generate_time(ntc, min, max, precision))
    }

    fn generate_datetime(
        &self,
        min: crate::native::draws::special::DateTime,
        max: crate::native::draws::special::DateTime,
        precision: crate::native::draws::special::Precision,
    ) -> Result<crate::native::draws::special::DateTime, DataSourceError> {
        self.with_ntc(|ntc| {
            crate::native::draws::special::generate_datetime(ntc, min, max, precision)
        })
    }

    fn generate_timestamp(
        &self,
        min: crate::native::timezone::Timestamp,
        max: crate::native::timezone::Timestamp,
        precision: crate::native::draws::special::Precision,
    ) -> Result<crate::native::timezone::Timestamp, DataSourceError> {
        self.with_ntc(|ntc| {
            crate::native::draws::scalar::generate_timestamp(ntc, min, max, precision)
        })
    }

    fn generate_offset(
        &self,
        min_seconds: i32,
        max_seconds: i32,
        granularity: crate::native::draws::scalar::Granularity,
        allow_unknown: bool,
    ) -> Result<crate::native::draws::scalar::UtcOffset, DataSourceError> {
        self.with_ntc(|ntc| {
            crate::native::draws::scalar::generate_offset(
                ntc,
                min_seconds,
                max_seconds,
                granularity,
                allow_unknown,
            )
        })
    }

    fn generate_duration(
        &self,
        min: crate::native::draws::scalar::Duration,
        max: crate::native::draws::scalar::Duration,
        precision: crate::native::draws::special::Precision,
    ) -> Result<crate::native::draws::scalar::Duration, DataSourceError> {
        self.with_ntc(|ntc| {
            crate::native::draws::scalar::generate_duration(ntc, min, max, precision)
        })
    }

    fn generate_span(
        &self,
        spec: &crate::native::draws::scalar::SpanSpec,
    ) -> Result<crate::native::draws::scalar::Span, DataSourceError> {
        self.with_ntc(|ntc| crate::native::draws::scalar::generate_span(ntc, spec))
    }

    fn generate_timezone(
        &self,
        spec: &crate::native::draws::timezone::TimeZoneSpec,
    ) -> Result<String, DataSourceError> {
        self.with_ntc(|ntc| crate::native::draws::timezone::generate_timezone(ntc, spec))
    }

    fn generate_zoned_datetime(
        &self,
        tz: &crate::native::draws::timezone::TimeZoneSpec,
        spec: &crate::native::draws::zoned::ZonedSpec,
    ) -> Result<crate::native::draws::zoned::ZonedDateTime, DataSourceError> {
        self.with_ntc(|ntc| crate::native::draws::zoned::generate_zoned_datetime(ntc, tz, spec))
    }

    fn generate_zoned_datetime_in(
        &self,
        name: &str,
        zone: crate::native::timezone::TimeZone,
        spec: &crate::native::draws::zoned::ZonedSpec,
    ) -> Result<crate::native::draws::zoned::ZonedDateTime, DataSourceError> {
        self.with_ntc(|ntc| {
            crate::native::draws::zoned::generate_zoned_datetime_in(ntc, name, zone, spec)
        })
    }

    fn generate_uuid(&self, version: Option<u8>) -> Result<[u8; 16], DataSourceError> {
        self.with_ntc(|ntc| crate::native::draws::special::generate_uuid(ntc, version))
    }

    fn generate_ipv4(&self) -> Result<core::net::Ipv4Addr, DataSourceError> {
        self.with_ntc(crate::native::draws::special::generate_ipv4)
    }

    fn generate_ipv6(&self) -> Result<core::net::Ipv6Addr, DataSourceError> {
        self.with_ntc(crate::native::draws::special::generate_ipv6)
    }

    fn generate_bytes(&self, min_size: usize, max_size: usize) -> Result<Vec<u8>, DataSourceError> {
        self.with_ntc(|ntc| draws::generate_bytes(ntc, min_size, max_size))
    }

    fn start_span(&self, label: u64) -> Result<(), DataSourceError> {
        self.with_ntc(|ntc| {
            ntc.start_span(label);
            Ok(())
        })
    }

    fn stop_span(&self, discard: bool) -> Result<(), DataSourceError> {
        self.with_ntc(|ntc| {
            ntc.stop_span(discard);
            Ok(())
        })
    }

    fn clone_stream(&self) -> Result<Box<dyn DataSource + Send + Sync>, DataSourceError> {
        self.with_ntc(|ntc| ntc.clone_stream()).map(|handle| {
            let mut source = NativeDataSource::from_handle(handle);
            source.draw_nanos.clone_from(&self.draw_nanos);
            Box::new(source) as Box<dyn DataSource + Send + Sync>
        })
    }

    fn new_collection(
        &self,
        min_size: u64,
        max_size: Option<u64>,
    ) -> Result<ManyState, DataSourceError> {
        self.with_ntc(|_| {
            let min_size = usize::try_from(min_size).unwrap_or(usize::MAX);
            let max_size = max_size.map(|n| usize::try_from(n).unwrap_or(usize::MAX));
            Ok(ManyState::new(min_size, max_size))
        })
    }

    fn collection_more(&self, state: &mut ManyState) -> Result<bool, DataSourceError> {
        self.with_ntc(|ntc| draws::many_more(ntc, state))
    }

    fn collection_reject(
        &self,
        state: &mut ManyState,
        _why: Option<&str>,
    ) -> Result<(), DataSourceError> {
        self.with_ntc(|ntc| draws::many_reject(ntc, state))
    }

    fn new_recursion(
        &self,
        max_depth: u64,
        max_leaves: u64,
    ) -> Result<RecursionState, DataSourceError> {
        self.with_ntc(|ntc| draws::new_recursion_state(ntc, max_depth, max_leaves))
    }

    fn recursion_branch(
        &self,
        state: &mut RecursionState,
        depth: u64,
    ) -> Result<bool, DataSourceError> {
        self.with_ntc(|ntc| draws::recursion_branch(ntc, state, depth))
    }

    fn recursion_leaf(&self, state: &mut RecursionState) -> Result<bool, DataSourceError> {
        self.with_ntc(|_| Ok(state.count_leaf()))
    }

    fn recursion_retry(&self, state: &mut RecursionState) -> Result<(), DataSourceError> {
        self.with_ntc(|ntc| draws::recursion_retry(ntc, state))
    }

    fn recursion_finish(&self, state: &mut RecursionState) -> Result<bool, DataSourceError> {
        self.with_ntc(|ntc| draws::recursion_finish(ntc, state))
    }

    fn new_state_machine(
        &self,
        min_concurrency: i64,
        max_concurrency: i64,
        step_count: i64,
    ) -> Result<NativeStateMachine, DataSourceError> {
        if min_concurrency < 1 || max_concurrency < min_concurrency {
            return Err(DataSourceError::InvalidArgument(format!(
                "state machine concurrency bounds must satisfy 1 <= min <= max, \
                 got [{min_concurrency}, {max_concurrency}]"
            )));
        }
        #[cfg(target_family = "wasm")]
        if max_concurrency > 1 {
            return Err(DataSourceError::InvalidArgument(
                "concurrent state machines are not supported in the WebAssembly build".to_string(),
            ));
        }
        if step_count < 1 {
            return Err(DataSourceError::InvalidArgument(format!(
                "state machine step count must be at least 1, got {step_count}"
            )));
        }
        self.with_ntc(|_| NativeStateMachine::new(min_concurrency, max_concurrency, step_count))
    }

    fn state_machine_add_rule(
        &self,
        machine: &mut NativeStateMachine,
        name: &str,
        weight: f64,
        groups: Vec<i64>,
    ) -> Result<(), DataSourceError> {
        let rule = machine.rule_count();
        if !(weight.is_finite() && weight > 0.0) {
            return Err(DataSourceError::InvalidArgument(format!(
                "rule weights must be finite and positive, but rule {rule} ({name}) has weight \
                 {weight}"
            )));
        }
        if groups.is_empty() {
            return Err(DataSourceError::InvalidArgument(format!(
                "a rule must belong to at least one group, but rule {rule} ({name}) has none"
            )));
        }
        if let Some((_, id)) = groups
            .iter()
            .enumerate()
            .find(|(i, id)| groups[..*i].contains(id))
        {
            return Err(DataSourceError::InvalidArgument(format!(
                "a rule's groups must be distinct, but rule {rule} ({name}) lists group {id} twice"
            )));
        }
        self.with_ntc(|_| machine.add_rule(weight, &groups))
    }

    fn state_machine_add_invariant(
        &self,
        machine: &mut NativeStateMachine,
        _name: &str,
        always_check: bool,
    ) -> Result<(), DataSourceError> {
        self.with_ntc(|_| machine.add_invariant(always_check))
    }

    fn state_machine_start(
        &self,
        machine: &mut NativeStateMachine,
    ) -> Result<i64, DataSourceError> {
        if machine.rule_count() == 0 {
            return Err(DataSourceError::InvalidArgument(
                "cannot start a state machine with no rules".to_string(),
            ));
        }
        self.with_ntc(|ntc| machine.start(ntc))
    }

    fn state_machine_next_group(
        &self,
        machine: &mut NativeStateMachine,
    ) -> Result<Option<i64>, DataSourceError> {
        self.with_ntc(|ntc| machine.next_group(ntc))
    }

    fn state_machine_next_rule(
        &self,
        machine: &mut NativeStateMachine,
        worker_index: i64,
    ) -> Result<Option<i64>, DataSourceError> {
        self.with_ntc(|ntc| machine.next_rule(ntc, worker_index))
    }

    fn state_machine_rule_rejected(
        &self,
        machine: &mut NativeStateMachine,
        worker_index: i64,
    ) -> Result<(), DataSourceError> {
        self.with_ntc(|_ntc| machine.rule_rejected(worker_index))
    }

    fn state_machine_should_check_invariant(
        &self,
        machine: &mut NativeStateMachine,
        invariant_index: i64,
    ) -> Result<bool, DataSourceError> {
        self.with_ntc(|ntc| machine.should_check_invariant(ntc, invariant_index))
    }

    fn generate_boolean(&self, p: f64, forced: Option<bool>) -> Result<bool, DataSourceError> {
        self.with_ntc(|ntc| draws::generate_boolean(ntc, p, forced))
    }

    fn new_pool(&self) -> Result<NativeVariables, DataSourceError> {
        self.with_ntc(|_| Ok(NativeVariables::new()))
    }

    fn pool_add(&self, pool: &mut NativeVariables) -> Result<i64, DataSourceError> {
        self.with_ntc(|ntc| {
            let variable_id = draws::fresh_id(ntc)?;
            pool.add(variable_id);
            Ok(variable_id)
        })
    }

    fn pool_generate(
        &self,
        pool: &mut NativeVariables,
        consume: bool,
    ) -> Result<i64, DataSourceError> {
        self.with_ntc(|ntc| {
            let active = pool.active();
            if active.is_empty() {
                return Err(EngineError::AssumeViolation);
            }
            let variable_id = draws::choose_from(ntc, &active)?;
            if consume {
                pool.consume(variable_id);
            }
            Ok(variable_id)
        })
    }

    fn pool_restore(
        &self,
        pool: &mut NativeVariables,
        variable_id: i64,
    ) -> Result<(), DataSourceError> {
        self.with_ntc(|_| {
            if pool.restore(variable_id) {
                Ok(())
            } else {
                Err(EngineError::InvalidArgument(format!(
                    "pool_restore called with variable {variable_id}, which is not a \
                     consumed variable of the pool"
                )))
            }
        })
    }

    fn target_observation(&self, score: f64, label: &str) -> Result<(), DataSourceError> {
        if !score.is_finite() {
            return Err(DataSourceError::InvalidArgument(format!(
                "tc.target({score}, label={label:?}) requires a finite score; \
                 got non-finite value"
            )));
        }
        let family = Arc::clone(self.inner.lock().family());
        let mut observations = family.target_observations.lock();
        if observations.contains_key(label) {
            return Err(DataSourceError::InvalidArgument(format!(
                "tc.target({score}, label={label:?}) would overwrite previous \
                 tc.target(_, label={label:?}); each label can be observed at \
                 most once per test case"
            )));
        }
        observations.insert(label.to_string(), score);
        Ok(())
    }

    fn event_observation(&self, label: &str, value: Option<f64>) -> Result<(), DataSourceError> {
        if let Some(v) = value {
            if !v.is_finite() {
                return Err(DataSourceError::InvalidArgument(format!(
                    "tc.event_value({label:?}, {v}) requires a finite value; \
                     got non-finite value"
                )));
            }
        }
        let family = Arc::clone(self.inner.lock().family());
        let mut events = family.events.lock();
        events.push((label.to_string(), value));
        Ok(())
    }

    fn enable_draw_timing(&mut self) {
        self.draw_nanos = Some(Arc::new(AtomicU64::new(0)));
    }

    fn observation(&self, choices: bool) -> crate::observability::EngineObservationData {
        let nanos = self
            .draw_nanos
            .as_ref()
            .map_or(0, |v| v.load(Ordering::Relaxed));
        crate::observability::collect_engine_data(
            &self.inner,
            choices,
            core::time::Duration::from_nanos(nanos).as_secs_f64(),
        )
    }

    fn should_capture(&self) -> bool {
        self.inner.lock().should_capture()
    }

    fn mark_complete(&self, result: &TestCaseResult) {
        let mut ntc = self.inner.lock();
        let (status, origin) = match result {
            TestCaseResult::Valid => (Status::Valid, None),
            TestCaseResult::Invalid => (Status::Invalid, None),
            TestCaseResult::Overrun => (Status::EarlyStop, None),
            TestCaseResult::Interesting(failure) => (
                Status::Interesting,
                Some(InterestingOrigin(failure.origin.clone())),
            ),
        };
        ntc.conclude(status, origin);
    }
}

#[cfg(test)]
#[path = "../../tests/embedded/native/data_source_tests.rs"]
mod tests;
