//! Stateful (model-based) testing support.
//!
//! State machines are defined using the [`state_machine`](crate::state_machine) attribute macro.
//! Methods annotated with `#[rule]` become rules (actions applied to the state machine) and
//! methods annotated with `#[invariant]` become invariants (checked on the machine's initial
//! and final state, and sampled in between. `#[invariant(always_run)]` opts an invariant out
//! of the sampling: it runs after every rule, for invariants that must observe every
//! intermediate state or that mutate state when checked. `#[invariant(pause_faults = true)]`
//! pauses fault injection while the invariant runs: inside
//! [Antithesis](https://antithesis.com/), the fault injector stands down from just before
//! the invariant's body until just after it, so the check observes the system under test
//! without a fault landing in the middle of it. Outside Antithesis the flag has no effect. The
//! two combine as `#[invariant(always_run, pause_faults = true)]`. `#[rule(weight = w)]`
//! also hints how often a rule should be chosen compared to other rules in its group.
//! This is not a distributional guarantee.
//!
//! Both take a [`TestCase`] parameter and borrow the state machine: rules
//! typically have signature `fn(&mut self, tc: TestCase)` and invariants
//! `fn(&self, tc: TestCase)`, but either kind of method may use `&self` or `&mut self`.
//!
//! To run a state machine, wrap it with [`machine()`] and call [`Machine::run`]
//! inside a Hegel test. By default it runs up to [`DEFAULT_STEP_COUNT`] rules
//! per test case; [`Machine::steps`] changes that.
//!
//! Example:
//! ```rust
//! use hegel::TestCase;
//! use hegel::generators as gs;
//!
//! struct IntegerStack {
//!     stack: Vec<i32>,
//! }
//!
//! #[hegel::state_machine]
//! impl IntegerStack {
//!     #[rule]
//!     fn push(&mut self, tc: TestCase) {
//!         let integers = gs::integers::<i32>;
//!         let element = tc.draw(integers());
//!         self.stack.push(element);
//!     }
//!
//!     #[rule]
//!     fn pop(&mut self, _: TestCase) {
//!         self.stack.pop();
//!     }
//!
//!     #[rule]
//!     fn pop_push(&mut self, tc: TestCase) {
//!         let integers = gs::integers::<i32>;
//!         let element = tc.draw(integers());
//!         let initial = self.stack.clone();
//!         self.stack.push(element);
//!         let popped = self.stack.pop().unwrap();
//!         assert_eq!(popped, element);
//!         assert_eq!(self.stack, initial);
//!     }
//!
//!     #[rule]
//!     fn push_pop(&mut self, tc: TestCase) {
//!         let initial = self.stack.clone();
//!         let element = self.stack.pop();
//!         tc.assume(element.is_some());
//!         let element = element.unwrap();
//!         self.stack.push(element);
//!         assert_eq!(self.stack, initial);
//!     }
//!
//!     #[invariant]
//!     fn len_agrees_with_is_empty(&self, _: TestCase) {
//!         assert_eq!(self.stack.is_empty(), self.stack.len() == 0);
//!     }
//! }
//!
//! #[hegel::test]
//! fn test_integer_stack(tc: TestCase) {
//!     let stack = IntegerStack { stack: Vec::new() };
//!     hegel::stateful::machine(stack).run(tc);
//! }
//! ```
//!
//! # Assumptions in rules
//!
//! A violated assumption inside a rule is not transactional: anything the
//! rule did before the assumption failed has already happened and is not
//! rolled back. Always place assumptions at the start of the rule, before
//! mutating the state machine or the system under test. This applies
//! equally to draws from [`filter`](crate::generators::Generator::filter)ed
//! generators, which reject the rule like a failed assumption when they run
//! out of retries.
//!
//! # Concurrent state machines
//!
//! Concurrent state machines are defined using the
//! [`concurrent_state_machine`](crate::concurrent_state_machine) attribute macro. These work
//! similarly, but the rules are run concurrently from a number of worker threads. See
//! [`Machine::run_concurrent`] for a detailed explanation of the execution model.
//!
//! Example:
//! ```rust
//! use std::sync::Mutex;
//! use std::sync::atomic::{AtomicUsize, Ordering};
//! use hegel::TestCase;
//! use hegel::generators as gs;
//!
//! struct SharedStack {
//!     stack: Mutex<Vec<i32>>,
//!     pushes: AtomicUsize,
//! }
//!
//! #[hegel::concurrent_state_machine]
//! impl SharedStack {
//!     #[rule(groups = ["ops"])]
//!     fn push(&self, tc: TestCase) {
//!         let element = tc.draw(gs::integers::<i32>());
//!         self.stack.lock().unwrap_or_else(|e| e.into_inner()).push(element);
//!         self.pushes.fetch_add(1, Ordering::SeqCst);
//!     }
//!
//!     #[rule(groups = ["ops"])]
//!     fn pop(&self, _: TestCase) {
//!         self.stack.lock().unwrap_or_else(|e| e.into_inner()).pop();
//!     }
//!
//!     #[rule(groups = ["audit"])]
//!     fn audit(&self, tc: TestCase) {
//!         let stack = self.stack.lock().unwrap_or_else(|e| e.into_inner());
//!         tc.note(&format!("stack holds {} elements", stack.len()));
//!     }
//!
//!     #[invariant]
//!     fn never_grows_past_pushes(&self, _: TestCase) {
//!         let len = self.stack.lock().unwrap_or_else(|e| e.into_inner()).len();
//!         assert!(len <= self.pushes.load(Ordering::SeqCst));
//!     }
//! }
//!
//! #[hegel::test]
//! fn test_shared_stack(tc: TestCase) {
//!     let stack = SharedStack {
//!         stack: Mutex::new(Vec::new()),
//!         pushes: AtomicUsize::new(0),
//!     };
//!     hegel::stateful::machine(stack)
//!         .max_concurrency(3)
//!         .run_concurrent(tc);
//! }
//! ```
//!
//! # Hooks
//!
//! Either kind of state machine can also declare callbacks for its
//! [`hooks`], with `#[hook("antithesis:run:setup")]` and
//! `#[hook("antithesis:timeline:setup")]`. They run with `&mut self`
//! before the machine starts (for a concurrent machine, on the main thread
//! before any worker): the run setup callbacks first, then the timeline
//! setup callbacks, each in declaration order.
//! Inside [Antithesis](https://antithesis.com/), Hegel reports setup
//! complete once the run setup callbacks have run, and runs the timeline
//! setup callbacks once Antithesis starts the first rollout, with fault
//! injection paused while they run. Outside Antithesis, where there is
//! one timeline, they run back to back.
//!
//! ```rust
//! use std::sync::atomic::{AtomicU64, Ordering};
//! use hegel::TestCase;
//! use hegel::generators as gs;
//!
//! struct Service {
//!     replica: u8,
//!     requests: AtomicU64,
//! }
//!
//! #[hegel::concurrent_state_machine]
//! impl Service {
//!     #[hook("antithesis:run:setup")]
//!     fn start_service(&mut self, _: TestCase) {
//!         self.requests.store(0, Ordering::SeqCst);
//!     }
//!
//!     #[hook("antithesis:timeline:setup")]
//!     fn pick_replica(&mut self, tc: TestCase) {
//!         self.replica = tc.draw(gs::integers::<u8>().max_value(2));
//!     }
//!
//!     #[rule]
//!     fn request(&self, _: TestCase) {
//!         self.requests.fetch_add(1, Ordering::SeqCst);
//!     }
//! }
//!
//! #[hegel::test]
//! fn test_service(tc: TestCase) {
//!     let service = Service { replica: 0, requests: AtomicU64::new(0) };
//!     hegel::stateful::machine(service).run_concurrent(tc);
//! }
//! ```

use crate::TestCase;
use crate::control::{
    AssumeFailed, InternalError, InvalidArgument, LoopDone, StopTest, hegel_internal_assert,
    raise_control, with_test_context,
};
use crate::ffi::{PoolHandle, StateMachineHandle};
use crate::generators::{
    FILTER_ATTEMPT_LABEL, FILTER_ATTEMPTS, Generator, draw_filtered_and_print_value,
    label_from_name,
};
use crate::run_lifecycle::{self, PanicInfo};
use crate::test_case::raise_for_rc;
use std::cell::RefCell;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::{LazyLock, Mutex, mpsc};

/// The label of the span around each round of rule invocations, grouping
/// every draw the round makes so the shrinker can delete a whole step at
/// once.
static RULE_LABEL: LazyLock<u64> = LazyLock::new(|| label_from_name("hegel.stateful.rule"));

/// The concurrency group a `#[rule]` without a `groups = [...]` argument
/// is assigned to. All unannotated rules share this one group, so a
/// machine with no group annotations is maximally concurrent — and in a
/// machine that mixes annotated and unannotated rules, the unannotated
/// rules never overlap with any named group's rules (see
/// [`ConcurrentStateMachine`]).
pub const ANONYMOUS_GROUP: &str = "<anonymous>";

/// A rule that can be applied to the state machine during testing.
///
/// `weight` is a hint about how often to choose the rule relative to the
/// machine's other rules. It is not a distributional guarantee. This feature
/// is intended for advanced users. We otherwise discourage using it.
/// Every weight must be finite and positive.
pub struct Rule<M: ?Sized> {
    pub name: String,
    pub weight: f64,
    pub apply: fn(&mut M, TestCase),
}

impl<M> Rule<M> {
    /// Create a new rule with a name, a selection weight (1.0 for the
    /// default), and an apply function.
    pub fn new(name: &str, weight: f64, apply: fn(&mut M, TestCase)) -> Self {
        Rule {
            name: name.to_string(),
            weight,
            apply,
        }
    }
}

/// An invariant of a [`StateMachine`], checked on the machine's initial and
/// final state. In between it is sampled at join points, or checked at every
/// one when `always_run` is set. With `pause_faults` set, fault injection is
/// paused for the duration of every check (see
/// [`pause_faults`](Invariant::pause_faults)).
pub struct Invariant<M: ?Sized> {
    pub name: String,
    pub always_run: bool,
    pub pause_faults: bool,
    pub apply: fn(&mut M, TestCase),
}

impl<M> Invariant<M> {
    /// Create a sampled invariant with a name and an apply function.
    pub fn new(name: &str, apply: fn(&mut M, TestCase)) -> Self {
        Invariant {
            name: name.to_string(),
            always_run: false,
            pause_faults: false,
            apply,
        }
    }

    /// Create an invariant that runs after every rule.
    pub fn new_always_run(name: &str, apply: fn(&mut M, TestCase)) -> Self {
        Invariant {
            always_run: true,
            ..Invariant::new(name, apply)
        }
    }

    /// Set whether fault injection is paused while this invariant runs:
    /// inside [Antithesis](https://antithesis.com/), the fault injector is
    /// asked to stand down from just before the invariant's body runs until
    /// just after it returns (or unwinds), so the check observes the system
    /// under test without a fault landing in the middle of it. Outside
    /// Antithesis the flag has no effect. Composes with
    /// [`new_always_run`](Invariant::new_always_run):
    ///
    /// ```rust
    /// use hegel::stateful::Invariant;
    /// # struct Machine;
    /// let invariant: Invariant<Machine> =
    ///     Invariant::new_always_run("consistent", |_, _| {}).pause_faults(true);
    /// assert!(invariant.always_run && invariant.pause_faults);
    /// ```
    pub fn pause_faults(mut self, pause_faults: bool) -> Self {
        self.pause_faults = pause_faults;
        self
    }
}

/// A pool of previously generated values.
///
/// Create one with [`pool()`] and populate it with [`add`](Pool::add). To draw
/// from the pool, use the generators it hands out rather than reading from it
/// directly:
///
/// - [`values_reusable`](Pool::values_reusable) returns a generator over `&T` —
///   drawing from it yields a reference to a value in the pool without removing
///   it.
/// - [`values_consumed`](Pool::values_consumed) returns a generator over `T` —
///   drawing from it removes a value from the pool and yields it by value.
///
/// Both generators are used through [`tc.draw`](TestCase::draw), so the chosen
/// value is recorded in the failing-test replay and the choice shrinks like any
/// other draw. A [`filter`](Generator::filter) on either tries values the
/// engine draws, one at a time, until the predicate accepts one; a consuming
/// draw puts back every value it rejected, so filtering consumes only the
/// value the test receives.
pub struct Pool<T> {
    pool: crate::ffi::PoolHandle,
    tc: TestCase,
    values: HashMap<i64, T>,
}

/// Ask the engine for a variable id from `pool`, consuming it if `consume`.
fn pool_generate(tc: &TestCase, pool: &crate::ffi::PoolHandle, consume: bool) -> i64 {
    match tc.with_ctc(|ctc| ctc.pool_generate(pool, consume)) {
        Ok(id) => id,
        Err(rc) => raise_for_rc(rc),
    }
}

/// The outcome of one attempt of a filtered consuming draw.
enum Attempt<T> {
    Accepted(T),
    Rejected(i64),
}

/// One attempt of a filtered consuming draw from `values`, the pool's map,
/// which the caller has borrowed or locked: consume an engine-chosen id
/// and remove its value if `predicate` accepts it. The attempt is a span
/// of its own, closed as discarded on rejection so the shrinker can remove
/// it. A rejected id stays consumed, and its value stays in the map, until
/// the caller's attempts are over, so no attempt draws it again; see
/// [`finish_filtered`].
fn filtered_attempt<T>(
    tc: &TestCase,
    pool: &crate::ffi::PoolHandle,
    label: u64,
    predicate: &dyn Fn(&T) -> bool,
    values: &mut HashMap<i64, T>,
) -> Result<Attempt<T>, crate::ffi::sys::hegel_result_t> {
    tc.start_span(*FILTER_ATTEMPT_LABEL);
    tc.start_span(label);
    let variable_id = tc.with_ctc(|ctc| ctc.pool_generate(pool, true))?;
    tc.stop_span(false);
    let value = values.get(&variable_id);
    hegel_internal_assert!(value.is_some(), "consumed variable id is not in map");
    if predicate(value.unwrap()) {
        tc.stop_span(false);
        Ok(Attempt::Accepted(values.remove(&variable_id).unwrap()))
    } else {
        tc.stop_span(true);
        Ok(Attempt::Rejected(variable_id))
    }
}

/// End a filtered consuming draw: put back every id its attempts rejected,
/// then yield the accepted value, reject the test case (as if by
/// `assume(false)`, which is what a filter does when its attempts run out)
/// when there is none, or raise the error that cut the attempts short.
fn finish_filtered<T>(
    tc: &TestCase,
    pool: &crate::ffi::PoolHandle,
    rejected: Vec<i64>,
    outcome: Result<Option<T>, crate::ffi::sys::hegel_result_t>,
) -> T {
    for variable_id in rejected {
        if let Err(rc) = tc.with_ctc(|ctc| ctc.pool_restore(pool, variable_id)) {
            raise_for_rc(rc);
        }
    }
    match outcome {
        Ok(Some(value)) => value,
        Ok(None) => {
            tc.assume(false);
            unreachable!()
        }
        Err(rc) => raise_for_rc(rc),
    }
}

impl<T> Pool<T> {
    /// Returns true if no values are in the pool.
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Number of values currently in the pool.
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// Add a value to the pool.
    pub fn add(&mut self, v: T) {
        let variable_id: i64 = match self.tc.with_ctc(|ctc| ctc.pool_add(&self.pool)) {
            Ok(id) => id,
            Err(rc) => raise_for_rc(rc),
        };
        if self.values.contains_key(&variable_id) {
            panic!("unexpected variable id in map"); // nocov
        }
        self.values.insert(variable_id, v);
    }

    /// A generator over references to values in the pool.
    ///
    /// Drawing from it yields a `&T` borrowing a value in the pool, without
    /// removing it. Drawing rejects the current test case (as if by
    /// `assume(false)`) when the pool is empty.
    pub fn values_reusable(&self) -> ValuesReusable<'_, T> {
        ValuesReusable {
            pool: &self.pool,
            values: &self.values,
        }
    }

    /// A generator that consumes values from the pool.
    ///
    /// Drawing from it removes a value from the pool and yields it by value.
    /// Once consumed, that value is never drawn again. Drawing rejects the
    /// current test case (as if by `assume(false)`) when the pool is empty.
    ///
    /// A [`filter`](Generator::filter) on this generator consumes only the
    /// value it yields: each attempt consumes a value, so no attempt draws
    /// the same value twice, and once the attempts are over every rejected
    /// value is back in the pool. Nothing else puts a value back. One that
    /// reaches a rule which then fails an [`assume`](TestCase::assume)
    /// stays consumed, and so does one drawn through another combinator,
    /// such as a [`map`](Generator::map) or a tuple, that a filter around
    /// the combinator rejects.
    pub fn values_consumed(&mut self) -> ValuesConsumed<'_, T> {
        ValuesConsumed {
            pool: &self.pool,
            values: RefCell::new(&mut self.values),
        }
    }
}

/// A generator over references to the values in a [`Pool`].
///
/// Returned by [`Pool::values_reusable`]. Borrows the pool, so the references it
/// produces stay valid for as long as the generator is alive.
pub struct ValuesReusable<'a, T> {
    pool: &'a crate::ffi::PoolHandle,
    values: &'a HashMap<i64, T>,
}

static VALUES_REUSABLE_LABEL: LazyLock<u64> =
    LazyLock::new(|| label_from_name("hegel.pool.values_reusable"));
static VALUES_CONSUMED_LABEL: LazyLock<u64> =
    LazyLock::new(|| label_from_name("hegel.pool.values_consumed"));

impl<'a, T> Generator<&'a T> for ValuesReusable<'a, T> {
    fn label(&self) -> u64 {
        *VALUES_REUSABLE_LABEL
    }

    fn do_draw(&self, tc: &TestCase) -> &'a T {
        tc.assume(!self.values.is_empty());
        let variable_id = pool_generate(tc, self.pool, false);
        self.values.get(&variable_id).unwrap()
    }
}

impl<'a, T: std::fmt::Debug> crate::generators::PrintableGenerator<&'a T>
    for ValuesReusable<'a, T>
{
    fn do_draw_and_print(&self, tc: &TestCase, printer: &mut crate::PrettyPrinter) -> &'a T {
        crate::generators::draw_and_print_value(self, tc, printer)
    }
}

/// A generator that consumes values from a [`Pool`], removing each value it
/// yields.
///
/// Returned by [`Pool::values_consumed`]. Borrows the pool mutably; the inner
/// [`RefCell`] is what lets it remove a value during a draw, which only has
/// shared access to the generator.
pub struct ValuesConsumed<'a, T> {
    pool: &'a crate::ffi::PoolHandle,
    values: RefCell<&'a mut HashMap<i64, T>>,
}

impl<T> Generator<T> for ValuesConsumed<'_, T> {
    fn label(&self) -> u64 {
        *VALUES_CONSUMED_LABEL
    }

    fn do_draw(&self, tc: &TestCase) -> T {
        tc.assume(!self.values.borrow().is_empty());
        let variable_id = pool_generate(tc, self.pool, true);
        self.values.borrow_mut().remove(&variable_id).unwrap()
    }

    /// The attempts stop early once every value left in the map has been
    /// rejected, since the engine has nothing more to draw.
    fn do_draw_filtered(&self, tc: &TestCase, predicate: &dyn Fn(&T) -> bool) -> T {
        let mut rejected = Vec::new();
        let mut outcome = Ok(None);
        for _ in 0..FILTER_ATTEMPTS {
            let mut values = self.values.borrow_mut();
            if values.len() == rejected.len() {
                break;
            }
            match filtered_attempt(tc, self.pool, self.label(), predicate, &mut values) {
                Ok(Attempt::Accepted(value)) => {
                    outcome = Ok(Some(value));
                    break;
                }
                Ok(Attempt::Rejected(variable_id)) => rejected.push(variable_id),
                Err(rc) => {
                    outcome = Err(rc);
                    break;
                }
            }
        }
        finish_filtered(tc, self.pool, rejected, outcome)
    }
}

impl<T: std::fmt::Debug> crate::generators::PrintableGenerator<T> for ValuesConsumed<'_, T> {
    fn do_draw_and_print(&self, tc: &TestCase, printer: &mut crate::PrettyPrinter) -> T {
        crate::generators::draw_and_print_value(self, tc, printer)
    }

    fn do_draw_filtered_and_print(
        &self,
        tc: &TestCase,
        predicate: &dyn Fn(&T) -> bool,
        printer: &mut crate::PrettyPrinter,
    ) -> T {
        draw_filtered_and_print_value(self, tc, predicate, printer)
    }
}

/// Create a new value pool for stateful tests.
pub fn pool<T>(tc: &TestCase) -> Pool<T> {
    let pool = match tc.with_ctc(|ctc| ctc.new_pool()) {
        Ok(handle) => handle,
        Err(rc) => raise_for_rc(rc), // nocov
    };
    Pool {
        pool,
        tc: tc.clone(),
        values: HashMap::new(),
    }
}

/// A pool of previously generated values that [`Machine::run_concurrent`]'s worker
/// threads may share.
///
/// The concurrent counterpart of [`Pool`], designed for `&self` access from
/// rules: create one with [`concurrent_pool()`], store it in the model, and
/// call [`add`](ConcurrentPool::add) / draw from
/// [`values_reusable`](ConcurrentPool::values_reusable) /
/// [`values_consumed`](ConcurrentPool::values_consumed) from any worker.
/// `ConcurrentPool<T>` is `Sync` whenever `T: Send`, so a model holding one
/// satisfies [`Machine::run_concurrent`]'s `Sync` bound.
///
/// The engine performs each pool draw's empty check, selection, and
/// consumption atomically, so concurrent workers cannot double-consume a
/// value or race the emptiness check — exactly one worker receives each
/// consumed value. The accepted trade-off is that a shared pool couples the
/// workers' streams: which value a draw resolves to (and whether it rejects
/// as empty) depends on what other workers have added or consumed in the
/// meantime. When that coupling makes replays diverge, the engine observes
/// it and switches the run into nondeterministic handling.
pub struct ConcurrentPool<T> {
    handle: PoolHandle,
    values: Mutex<HashMap<i64, T>>,
}

impl<T> ConcurrentPool<T> {
    /// Acquire the pool's map, recovering from poisoning: a panic can
    /// unwind while the guard is held (canonically a `Clone` impl panicking
    /// inside a reusable draw, which must clone under the lock), and
    /// letting that one panic turn every later pool operation on every
    /// worker into a `PoisonError` panic would bury the real failure under
    /// fake ones. Recovery is sound because no panic point sits between map
    /// mutations: a panicking clone reads the map without modifying it, and
    /// `add` inserts with an engine-issued id in a single operation, so the
    /// guarded map is consistent whenever the guard is droppable.
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<i64, T>> {
        self.values.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Returns true if no values are in the pool.
    pub fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }

    /// Number of values currently in the pool.
    pub fn len(&self) -> usize {
        self.lock().len()
    }

    /// Add a value to the pool. `tc` is the calling worker's test case.
    ///
    /// The pool's lock is held across the engine registration and the map
    /// insert, keeping the frontend map in lockstep with the engine's pool
    /// state: without this, a concurrent consumer could be handed a
    /// variable id whose value hasn't been inserted yet.
    pub fn add(&self, tc: &TestCase, v: T) {
        let mut values = self.lock();
        match tc.with_ctc(|ctc| ctc.pool_add(&self.handle)) {
            Ok(variable_id) => {
                let previous = values.insert(variable_id, v);
                hegel_internal_assert!(previous.is_none(), "unexpected variable id in map");
            }
            Err(rc) => {
                drop(values);
                raise_for_rc(rc)
            }
        }
    }

    /// A generator over copies of the values in the pool.
    ///
    /// Drawing from it yields a *clone* of a value in the pool, without
    /// removing it — another worker may consume the referenced value at any
    /// moment, so references cannot safely escape the pool's lock; store
    /// `Arc<T>` in the pool if cloning is expensive. Drawing rejects the
    /// current test case (as if by `assume(false)`) when the pool is empty.
    pub fn values_reusable(&self) -> ConcurrentValuesReusable<'_, T> {
        ConcurrentValuesReusable { pool: self }
    }

    /// A generator that consumes values from the pool.
    ///
    /// Drawing from it removes a value from the pool and yields it by
    /// value; the engine consumes the id atomically, so exactly one worker
    /// receives each value. Drawing rejects the current test case (as if by
    /// `assume(false)`) when the pool is empty.
    ///
    /// A [`filter`](Generator::filter) on this generator consumes only the
    /// value it yields, exactly as for [`Pool::values_consumed`]: the
    /// values an attempt rejects are back in the pool once the attempts
    /// are over, and until then no worker can draw them.
    pub fn values_consumed(&self) -> ConcurrentValuesConsumed<'_, T> {
        ConcurrentValuesConsumed { pool: self }
    }
}

/// A generator over cloned values in a [`ConcurrentPool`]. Returned by
/// [`ConcurrentPool::values_reusable`].
pub struct ConcurrentValuesReusable<'a, T> {
    pool: &'a ConcurrentPool<T>,
}

impl<T: Clone> Generator<T> for ConcurrentValuesReusable<'_, T> {
    fn do_draw(&self, tc: &TestCase) -> T {
        let values = self.pool.lock();
        match tc.with_ctc(|ctc| ctc.pool_generate(&self.pool.handle, false)) {
            Ok(variable_id) => values.get(&variable_id).unwrap().clone(),
            Err(rc) => {
                drop(values);
                raise_for_rc(rc)
            }
        }
    }
}

impl<T: Clone + std::fmt::Debug> crate::generators::PrintableGenerator<T>
    for ConcurrentValuesReusable<'_, T>
{
    fn do_draw_and_print(&self, tc: &TestCase, printer: &mut crate::PrettyPrinter) -> T {
        crate::generators::draw_and_print_value(self, tc, printer)
    }
}

/// A generator that consumes values from a [`ConcurrentPool`], removing
/// each value it yields. Returned by [`ConcurrentPool::values_consumed`].
pub struct ConcurrentValuesConsumed<'a, T> {
    pool: &'a ConcurrentPool<T>,
}

impl<T> Generator<T> for ConcurrentValuesConsumed<'_, T> {
    fn do_draw(&self, tc: &TestCase) -> T {
        let mut values = self.pool.lock();
        match tc.with_ctc(|ctc| ctc.pool_generate(&self.pool.handle, true)) {
            Ok(variable_id) => values.remove(&variable_id).unwrap(),
            Err(rc) => {
                drop(values);
                raise_for_rc(rc)
            }
        }
    }

    /// Each attempt holds the pool's lock from the engine draw to the map
    /// lookup, as `do_draw` does, and the predicate runs under it. The
    /// early stop counts the map, which other workers' attempts may still
    /// hold rejected values in, so an attempt can find the engine's pool
    /// empty; that ends the draw the way an empty pool ends any other.
    fn do_draw_filtered(&self, tc: &TestCase, predicate: &dyn Fn(&T) -> bool) -> T {
        let mut rejected = Vec::new();
        let mut outcome = Ok(None);
        for _ in 0..FILTER_ATTEMPTS {
            let mut values = self.pool.lock();
            if values.len() == rejected.len() {
                break;
            }
            match filtered_attempt(tc, &self.pool.handle, self.label(), predicate, &mut values) {
                Ok(Attempt::Accepted(value)) => {
                    outcome = Ok(Some(value));
                    break;
                }
                Ok(Attempt::Rejected(variable_id)) => rejected.push(variable_id),
                Err(rc) => {
                    outcome = Err(rc);
                    break;
                }
            }
        }
        finish_filtered(tc, &self.pool.handle, rejected, outcome)
    }
}

impl<T: std::fmt::Debug> crate::generators::PrintableGenerator<T>
    for ConcurrentValuesConsumed<'_, T>
{
    fn do_draw_and_print(&self, tc: &TestCase, printer: &mut crate::PrettyPrinter) -> T {
        crate::generators::draw_and_print_value(self, tc, printer)
    }

    fn do_draw_filtered_and_print(
        &self,
        tc: &TestCase,
        predicate: &dyn Fn(&T) -> bool,
        printer: &mut crate::PrettyPrinter,
    ) -> T {
        draw_filtered_and_print_value(self, tc, predicate, printer)
    }
}

/// Create a new value pool for concurrent stateful tests. See
/// [`ConcurrentPool`].
pub fn concurrent_pool<T>(tc: &TestCase) -> ConcurrentPool<T> {
    let handle = match tc.with_ctc(|ctc| ctc.new_pool()) {
        Ok(handle) => handle,
        Err(rc) => raise_for_rc(rc),
    };
    ConcurrentPool {
        handle,
        values: Mutex::new(HashMap::new()),
    }
}

/// The names of the hooks a [`StateMachine`] or [`ConcurrentStateMachine`]
/// may declare callbacks for, with `#[hook(...)]` or a [`Hook`].
pub mod hooks {
    /// Run setup: runs once when the machine starts, before anything is
    /// drawn for it. Inside [Antithesis](https://antithesis.com/), Hegel
    /// reports setup complete once these callbacks have run, so they run
    /// before Antithesis snapshots the system, and their effects are shared
    /// by every timeline. Every machine runs its own callbacks, so only the
    /// first machine with hooks in a process runs them before the snapshot;
    /// later ones run them inside the timeline.
    pub const ANTITHESIS_RUN_SETUP: &str = "antithesis:run:setup";

    /// Timeline setup: inside Antithesis, runs once Antithesis has started
    /// the first rollout, so every timeline runs these callbacks afresh,
    /// with fault injection paused. Draw anything that should differ
    /// between timelines here, such as a client's configuration or which
    /// nodes it targets. Outside Antithesis, where there is one timeline,
    /// these callbacks run right after the run setup callbacks.
    pub const ANTITHESIS_TIMELINE_SETUP: &str = "antithesis:timeline:setup";
}

/// A callback for one of a state machine's
/// [`hooks`], run before the machine's first
/// invariant check and, for a [`ConcurrentStateMachine`], on the main thread
/// before any worker starts. It takes the model mutably, since nothing else
/// holds it yet. A machine's callbacks run in declaration order: every
/// `antithesis:run:setup` callback, then every `antithesis:timeline:setup`
/// callback. A callback that panics fails the test case; one that rejects
/// (a failed assumption) rejects the whole test case.
pub struct Hook<M: ?Sized> {
    pub hook: String,
    pub name: String,
    pub apply: fn(&mut M, TestCase),
}

impl<M> Hook<M> {
    /// Create a callback named `name` for the hook `hook`, one of the
    /// [`hooks`] names. The engine rejects any
    /// other name when the machine runs.
    pub fn new(hook: &str, name: &str, apply: fn(&mut M, TestCase)) -> Self {
        Hook {
            hook: hook.to_string(),
            name: name.to_string(),
            apply,
        }
    }
}

/// Trait for defining a stateful test.
///
/// Implement this to define the rules (actions) and invariants (assertions)
/// of your state machine. Use `#[hegel::state_machine]` for a more
/// ergonomic way to define state machines.
pub trait StateMachine {
    /// The rules (actions) that can be applied to this state machine.
    fn rules(&self) -> Vec<Rule<Self>>;
    /// Invariants: checked on the machine's initial and final state, and
    /// sampled after rules in between with probability
    /// `max(0.01, 1 / step_count)` each — except invariants whose
    /// [`always_run`](Invariant::always_run) flag is set, which run after
    /// every rule. Fault injection is paused around every check of an
    /// invariant whose [`pause_faults`](Invariant::pause_faults) flag is
    /// set.
    fn invariants(&self) -> Vec<Invariant<Self>>;
    /// Callbacks for the machine's [`hooks`], run
    /// before the initial invariant check; none by default.
    fn hooks(&self) -> Vec<Hook<Self>> {
        Vec::new()
    }
}

/// Note which rule or invariant an unwind escaped from, so the failure
/// report names it right before the panic diagnostic. Control unwinds (a
/// rejected assumption, exhausted data) are not failures of the named
/// method, so they get no trailer.
fn note_panic_trailer(tc: &TestCase, e: &(dyn std::any::Any + Send), trailer: &str) {
    if e.downcast_ref::<AssumeFailed>().is_none() && e.downcast_ref::<StopTest>().is_none() {
        tc.note(trailer);
    }
}

/// Fault injection paused on a test case for the guard's lifetime
/// (`hegel_pause_faults` on creation, `hegel_unpause_faults` on drop), so
/// an invariant body that unwinds still unpauses. An engine error from
/// either call surfaces through [`raise_for_rc`]; from the drop of an
/// already unwinding invariant that aborts the process, which is acceptable
/// for an error the engine only reports for a dead handle.
struct FaultsPaused<'a> {
    tc: &'a TestCase,
}

impl<'a> FaultsPaused<'a> {
    fn new(tc: &'a TestCase) -> Self {
        tc.with_ctc(|ctc| ctc.pause_faults())
            .unwrap_or_else(|rc| raise_for_rc(rc));
        FaultsPaused { tc }
    }
}

impl Drop for FaultsPaused<'_> {
    fn drop(&mut self) {
        self.tc
            .with_ctc(|ctc| ctc.unpause_faults())
            .unwrap_or_else(|rc| raise_for_rc(rc));
    }
}

/// Run an invariant body, with fault injection paused around it when the
/// invariant asks for that (see [`Invariant::pause_faults`]).
fn apply_invariant(tc: &TestCase, pause_faults: bool, body: impl FnOnce()) {
    let _paused = pause_faults.then(|| FaultsPaused::new(tc));
    body();
}

/// Run invariants at a join point. With a machine, each invariant runs only
/// when the engine says to (see [`machine_should_check_invariant`]: always
/// for an always-run invariant, per the sampling draw otherwise); with
/// `None` — the guaranteed checks of the machine's initial and final state —
/// every invariant runs.
fn check_invariants<M: StateMachine>(
    m: &mut M,
    invariants: &[Invariant<M>],
    tc: &TestCase,
    machine: Option<&StateMachineHandle>,
) {
    for (index, invariant) in invariants.iter().enumerate() {
        if let Some(machine) = machine {
            if !machine_should_check_invariant(tc, machine, index as i64) {
                continue;
            }
        }
        let inv_tc = tc.child(2); // nocov
        let body = || apply_invariant(tc, invariant.pause_faults, || (invariant.apply)(m, inv_tc));
        if let Err(e) = catch_unwind(AssertUnwindSafe(body)) {
            note_panic_trailer(
                tc,
                e.as_ref(),
                &format!("Invariant {} failed:", invariant.name),
            );
            resume_unwind(e);
        }
    }
}

/// Ask the engine whether the machine should run another round, and which
/// concurrency group and concurrency level are current for it.
///
/// The start of the test case counts as a join point, so both runners call
/// this *before* running any rules: the machine has no current group until
/// the first call draws one (the engine rejects a rule request made before
/// it), and the first call is also what draws the test case's round cap.
/// Since the cap is at least 1, the first call of a fresh machine always
/// starts a round; `None` only ever follows earlier rounds.
fn machine_next_group(tc: &TestCase, machine: &StateMachineHandle) -> Option<(usize, i64)> {
    match tc.with_ctc(|ctc| ctc.state_machine_next_group(machine)) {
        Ok(round) => round.map(|(group, concurrency)| (group as usize, concurrency)),
        Err(rc) => raise_for_rc(rc),
    }
}

/// Ask the engine for the next rule worker `worker_index` should run this round;
/// `None` once the thread's round budget is exhausted (the join point).
fn machine_next_rule(
    tc: &TestCase,
    machine: &StateMachineHandle,
    worker_index: i64,
) -> Option<i64> {
    match tc.with_ctc(|ctc| ctc.state_machine_next_rule(machine, worker_index)) {
        Ok(next) => next,
        Err(rc) => raise_for_rc(rc),
    }
}

/// Report that the rule most recently handed to worker `worker_index` was
/// rejected (a violated assumption), so the engine does not count it toward
/// the test case's budget.
fn machine_rule_rejected(tc: &TestCase, machine: &StateMachineHandle, worker_index: i64) {
    if let Err(rc) = tc.with_ctc(|ctc| ctc.state_machine_rule_rejected(machine, worker_index)) {
        raise_for_rc(rc);
    }
}

/// Ask the engine whether invariant `invariant_index` should run at the
/// current join point — true unconditionally for an invariant registered
/// always-run, otherwise a recorded draw that is true with probability
/// `max(0.01, 1 / step_count)`, making a sampled invariant's expected sampled
/// runs per test case one regardless of step count.
fn machine_should_check_invariant(
    tc: &TestCase,
    machine: &StateMachineHandle,
    invariant_index: i64,
) -> bool {
    match tc.with_ctc(|ctc| ctc.state_machine_should_check_invariant(machine, invariant_index)) {
        Ok(should_check) => should_check,
        Err(rc) => raise_for_rc(rc),
    }
}

/// The step count a fresh [`Machine`] uses: the target number of rules
/// (rounds, for a concurrent machine) per test case.
pub const DEFAULT_STEP_COUNT: i64 = 50;

/// A state machine model paired with the configuration for running it: the
/// step count and, for concurrent machines, the concurrency bounds. Wrap the
/// model with [`machine()`] (or [`Machine::new`]), adjust the configuration
/// with the builder methods, and finish with [`Machine::run`] for a
/// [`StateMachine`] or [`Machine::run_concurrent`] for a
/// [`ConcurrentStateMachine`].
///
/// The concurrency bounds default to 1 and exist only for concurrent models:
/// [`Machine::min_concurrency`] and [`Machine::max_concurrency`] are defined
/// when `M: ConcurrentStateMachine`, so a sequential machine cannot be given
/// bounds it would ignore.
///
/// # Example
///
/// ```no_run
/// use hegel::TestCase;
/// use hegel::stateful::machine;
///
/// struct Counter {
///     value: u32,
/// }
///
/// #[hegel::state_machine]
/// impl Counter {
///     #[rule]
///     fn increment(&mut self, _: TestCase) {
///         self.value += 1;
///     }
/// }
///
/// #[hegel::test]
/// fn test_counter(tc: TestCase) {
///     machine(Counter { value: 0 }).steps(200).run(tc);
/// }
/// ```
#[derive(Clone, Debug)]
pub struct Machine<M> {
    model: M,
    step_count: i64,
    min_concurrency: i64,
    max_concurrency: i64,
}

/// Shorthand for [`Machine::new`]: wrap `model` with the default step count
/// and concurrency bounds, ready for the builder methods.
pub fn machine<M>(model: M) -> Machine<M> {
    Machine::new(model)
}

impl<M> Machine<M> {
    /// Wrap `model` with the defaults: [`DEFAULT_STEP_COUNT`] steps and a
    /// minimum and maximum concurrency of 1.
    pub fn new(model: M) -> Self {
        Machine {
            model,
            step_count: DEFAULT_STEP_COUNT,
            min_concurrency: 1,
            max_concurrency: 1,
        }
    }

    /// Set the target number of steps per test case: every case runs at
    /// least one step and at most `step_count`. For a sequential machine a
    /// step is one completed rule (rules that stop on a violated assumption
    /// do not count); for a concurrent machine it is one round. Each sampled
    /// invariant runs after any given step with probability
    /// `max(0.01, 1 / step_count)`. Most test cases run the full `step_count`; the
    /// shrinker is free to shorten a failing one. The count must be at least
    /// 1, or the run fails with a usage error.
    pub fn steps(mut self, step_count: i64) -> Self {
        self.step_count = step_count;
        self
    }
}

impl<M: StateMachine> Machine<M> {
    /// Execute a stateful test by repeatedly applying random rules and checking invariants.
    ///
    /// A sequential machine is the special case of the engine's concurrent
    /// state-machine protocol with a single group and concurrency 1: the engine
    /// hands out exactly one rule per round, so the join points where sampled
    /// invariant checks may run fall after each rule. Invariants run in full on
    /// the machine's initial and final state; in between, each invariant runs at
    /// a join point only when the engine's sampling draw (probability
    /// `max(0.01, 1 / step_count)`) says to, except always-run
    /// invariants (`#[invariant(always_run)]`), which run at every join point.
    /// Every check of an invariant declared `#[invariant(pause_faults = true)]`
    /// runs with fault injection paused. One consequence of the
    /// join-point timing: a sampled check can land after a rule that stopped on
    /// a violated assumption (rules are expected to reject before mutating the
    /// model, and nothing restores model state on rejection anyway).
    ///
    /// Each test case runs at least one rule and at most this machine's step
    /// count ([`Self::steps`]).
    pub fn run(self, tc: TestCase) {
        run_sequential(self.model, tc, self.step_count)
    }
}

impl<M: ConcurrentStateMachine + Sync> Machine<M> {
    /// Set the minimum number of worker threads [`Self::run_concurrent`]
    /// uses (default 1). The level is drawn per test case in
    /// `[min_concurrency, max_concurrency]`, weighted toward the maximum
    /// (concurrency bugs need concurrency); set both bounds equal for a
    /// fixed level. The bounds must satisfy
    /// `1 <= min_concurrency <= max_concurrency`, or the run fails with a
    /// usage error. Only concurrent models have concurrency bounds: this
    /// method exists when `M: ConcurrentStateMachine`, so a sequential
    /// machine cannot be given bounds it would ignore.
    pub fn min_concurrency(mut self, min_concurrency: i64) -> Self {
        self.min_concurrency = min_concurrency;
        self
    }

    /// Set the maximum number of worker threads [`Self::run_concurrent`]
    /// uses (default 1); see [`Self::min_concurrency`].
    pub fn max_concurrency(mut self, max_concurrency: i64) -> Self {
        self.max_concurrency = max_concurrency;
        self
    }

    /// Execute a concurrent stateful test. Execution proceeds in *rounds*. For
    /// each round, the engine picks a random concurrency group; every worker
    /// thread then runs a short (possibly empty) random sequence of rules from
    /// that group — and only that group — concurrently with the other workers. Rules in the same
    /// group may overlap each other, rules in different groups never
    /// overlap, and a rule in several groups takes part in the rounds of
    /// each. Once every worker has finished its rules for the round, the
    /// main thread runs the invariants the engine's sampling draws select
    /// (probability `max(0.01, 1 / step_count)` each, and always-run invariants
    /// unconditionally); every invariant runs in full on the machine's initial
    /// and final state, and an invariant declared
    /// `#[invariant(pause_faults = true)]` runs each check with fault
    /// injection paused. Each test case runs at most this machine's step count
    /// ([`Self::steps`]) rounds.
    ///
    /// Each test case runs [`Self::max_concurrency`] worker threads. The
    /// concurrency level, how many of them run rules, is drawn when the
    /// state machine is created, within this machine's concurrency bounds
    /// ([`Self::min_concurrency`] and [`Self::max_concurrency`], both 1 by
    /// default) and weighted toward the maximum (concurrency bugs need
    /// concurrency), and may be redrawn between rounds; set equal bounds for
    /// a fixed level.
    ///
    /// # Nondeterminism
    ///
    /// Concurrency bugs are usually nondeterministic — thread scheduling is
    /// outside Hegel's control — but concurrency alone does not mark the run
    /// nondeterministic: a properly serialized machine can fail
    /// deterministically, and the engine watches observed behavior (verdict
    /// flips, replay misses) exactly as for any other test. Once a divergence
    /// is observed, the run switches into nondeterministic handling: failures
    /// are confirmed by repeated replay before they are shrunk or persisted;
    /// each report carries a caveat quoting that replay evidence, plus a
    /// reproduce blob when confirmed. An unconfirmed failure still fails the
    /// run, caveated.
    ///
    /// # Abandoned rules and lock poisoning
    ///
    /// A rule abandoned mid-execution by a rejected assumption or a failed draw
    /// can poison any lock `std::sync::Mutex` it was holding. To avoid this,
    /// perform all draws upfront within each rule.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use std::sync::Mutex;
    /// use hegel::TestCase;
    /// use hegel::stateful::machine;
    ///
    /// struct CounterTest {
    ///     counter: Mutex<i64>,
    /// }
    ///
    /// #[hegel::concurrent_state_machine]
    /// impl CounterTest {
    ///     #[rule(groups = ["write"])]
    ///     fn increment(&self, _: TestCase) {
    ///         *self.counter.lock().unwrap_or_else(|e| e.into_inner()) += 1;
    ///     }
    ///
    ///     #[rule(groups = ["read"])]
    ///     fn read(&self, _: TestCase) {
    ///         let _ = *self.counter.lock().unwrap_or_else(|e| e.into_inner());
    ///     }
    ///
    ///     #[invariant]
    ///     fn non_negative(&self, _: TestCase) {
    ///         assert!(*self.counter.lock().unwrap_or_else(|e| e.into_inner()) >= 0);
    ///     }
    /// }
    ///
    /// #[hegel::test]
    /// fn test_counter(tc: TestCase) {
    ///     let m = CounterTest { counter: Mutex::new(0) };
    ///     machine(m).max_concurrency(3).run_concurrent(tc);
    /// }
    /// ```
    pub fn run_concurrent(self, tc: TestCase) {
        run_concurrent_machine(
            self.model,
            tc,
            self.min_concurrency,
            self.max_concurrency,
            self.step_count,
        )
    }
}

/// One rule as declared to the engine: its name, selection weight, and the
/// ids of the concurrency groups it belongs to.
struct RuleSpec<'a> {
    name: &'a str,
    weight: f64,
    groups: Vec<i64>,
}

/// Build and start an engine state machine: create it with the bounds and
/// step count, declare every rule, invariant and hook in order (so the
/// engine's indices are positions in `rules`, `invariants` and `hooks`),
/// run the hooks on `m`, and start it. Returns the machine and the number
/// of workers to run.
#[allow(clippy::too_many_arguments)]
fn register_machine<M: ?Sized>(
    tc: &TestCase,
    m: &mut M,
    rules: &[RuleSpec<'_>],
    invariants: &[(&str, bool)],
    hooks: &[Hook<M>],
    min_concurrency: i64,
    max_concurrency: i64,
    step_count: i64,
) -> (StateMachineHandle, i64) {
    let machine = match tc
        .with_ctc(|ctc| ctc.new_state_machine(min_concurrency, max_concurrency, step_count))
    {
        Ok(handle) => handle,
        Err(rc) => raise_for_rc(rc),
    };
    let declare = |declared: Result<(), crate::ffi::sys::hegel_result_t>| {
        if let Err(rc) = declared {
            raise_for_rc(rc);
        }
    };
    for rule in rules {
        declare(tc.with_ctc(|ctc| {
            ctc.state_machine_add_rule(&machine, rule.name, rule.weight, &rule.groups)
        }));
    }
    for &(name, always_check) in invariants {
        declare(tc.with_ctc(|ctc| ctc.state_machine_add_invariant(&machine, name, always_check)));
    }
    for hook in hooks {
        declare(tc.with_ctc(|ctc| ctc.state_machine_add_hook(&machine, &hook.hook, &hook.name)));
    }
    run_hooks(m, hooks, tc, &machine);
    match tc.with_ctc(|ctc| ctc.state_machine_start(&machine)) {
        Ok(concurrency) => (machine, concurrency),
        Err(rc) => raise_for_rc(rc),
    }
}

/// Run each hook callback as the engine hands it out, until every one has
/// run. The engine owns what happens between them: inside Antithesis it
/// reports setup complete after the run setup hooks, waits for the first
/// rollout, and pauses faults around the timeline setup hooks.
fn run_hooks<M: ?Sized>(m: &mut M, hooks: &[Hook<M>], tc: &TestCase, machine: &StateMachineHandle) {
    loop {
        let index = match tc.with_ctc(|ctc| ctc.state_machine_next_hook(machine)) {
            Ok(Some(index)) => index,
            Ok(None) => return,
            Err(rc) => raise_for_rc(rc),
        };
        hegel_internal_assert!(
            (0..hooks.len() as i64).contains(&index),
            "state_machine_next_hook returned out-of-range hook index {index}"
        );
        let hook = &hooks[index as usize];
        tc.note(&format!("Hook {} {} {{", hook.hook, hook.name));
        let hook_tc = tc.child(2);
        let result = catch_unwind(AssertUnwindSafe(|| (hook.apply)(m, hook_tc)));
        tc.note("}");
        if let Err(e) = result {
            note_panic_trailer(
                tc,
                e.as_ref(),
                &format!("Hook {} {} failed:", hook.hook, hook.name),
            );
            resume_unwind(e);
        }
    }
}

fn run_sequential<M: StateMachine>(mut m: M, tc: TestCase, step_count: i64) {
    let rules = m.rules();
    let rule_specs: Vec<RuleSpec<'_>> = rules
        .iter()
        .map(|r| RuleSpec {
            name: r.name.as_str(),
            weight: r.weight,
            groups: vec![0],
        })
        .collect();
    let invariants = m.invariants();
    let invariant_specs: Vec<(&str, bool)> = invariants
        .iter()
        .map(|r| (r.name.as_str(), r.always_run))
        .collect();
    let hooks = m.hooks();
    let (machine, _) = register_machine(
        &tc,
        &mut m,
        &rule_specs,
        &invariant_specs,
        &hooks,
        1,
        1,
        step_count,
    );

    if !invariants.is_empty() {
        tc.note("Checking invariants on the initial state.");
    }
    check_invariants(&mut m, &invariants, &tc, None);

    let mut steps_attempted: i64 = 0;

    loop {
        tc.start_span(*RULE_LABEL);
        if machine_next_group(&tc, &machine).is_none() {
            tc.stop_span(false);
            break;
        }
        // The engine hands out one rule per round at concurrency 1, but
        // that is engine policy, not protocol: pull rules until the join
        // point.
        let mut round_rejected = false;
        while let Some(rule_index) = machine_next_rule(&tc, &machine, 0) {
            hegel_internal_assert!(
                (0..rules.len() as i64).contains(&rule_index),
                "state_machine_next_rule returned out-of-range rule index {rule_index}"
            );
            let rule = &rules[rule_index as usize];
            tc.note(&format!("Step {}: {} {{", steps_attempted + 1, rule.name));

            let rule_tc = tc.child(2);
            let thunk = || (rule.apply)(&mut m, rule_tc);
            let result = catch_unwind(AssertUnwindSafe(thunk));

            steps_attempted += 1;
            match result {
                Ok(()) => tc.note("}"),
                Err(e) if e.downcast_ref::<AssumeFailed>().is_some() => {
                    machine_rule_rejected(&tc, &machine, 0);
                    round_rejected = true;
                    tc.child(2)
                        .note("Rule stopped early due to violated assumption.");
                    tc.note("}");
                }
                // Everything else — including StopTest, so an out-of-data
                // case is reported as an overrun instead of returning
                // normally with a half-applied rule — unwinds through the
                // caller.
                Err(e) => {
                    tc.note("}");
                    note_panic_trailer(&tc, e.as_ref(), &format!("Rule {} failed:", rule.name));
                    tc.stop_span(false);
                    resume_unwind(e)
                }
            };
        }
        tc.stop_span(round_rejected);

        check_invariants(&mut m, &invariants, &tc, Some(&machine));
    }

    if !invariants.is_empty() {
        tc.note("Checking invariants on the final state.");
    }
    check_invariants(&mut m, &invariants, &tc, None);
}

/// A rule of a [`ConcurrentStateMachine`]: an action worker threads may
/// apply to the shared model during concurrent stateful testing.
///
/// Unlike a sequential [`Rule`], the apply function takes `&M`: the model is
/// shared by reference across the worker threads, so any mutable model
/// state needs interior mutability. `groups` names the concurrency groups
/// the rule belongs to — at least one, with no repeats; rules in the same
/// group may run concurrently with each other, rules in different groups
/// never overlap, and a rule in several groups runs whenever any of them is
/// current (see [`ConcurrentStateMachine`]). `weight` is a hint about how
/// often to choose the rule relative to the machine's other rules. It is not a
/// distributional guarantee. This feature is intended for advanced users. We
/// otherwise discourage using it. Every weight must be finite and positive.
pub struct ConcurrentRule<M: ?Sized> {
    pub name: String,
    pub groups: Vec<String>,
    pub weight: f64,
    pub apply: fn(&M, TestCase),
}

impl<M> ConcurrentRule<M> {
    /// Create a new rule with a name, its concurrency groups, a selection
    /// weight, and an apply function. The rule is handed out whenever any
    /// of `groups` is the current group, so it may overlap the rules of
    /// each. The engine rejects an empty `groups` and a repeated group
    /// when the machine runs. Pass `&[ANONYMOUS_GROUP]` for a rule without
    /// a group annotation (see [`ANONYMOUS_GROUP`]).
    pub fn new(name: &str, groups: &[&str], weight: f64, apply: fn(&M, TestCase)) -> Self {
        ConcurrentRule {
            name: name.to_string(),
            groups: groups.iter().map(|group| group.to_string()).collect(),
            weight,
            apply,
        }
    }
}

/// An invariant of a [`ConcurrentStateMachine`], checked on the main thread
/// at join points — between rounds of concurrent rule execution, while all
/// worker threads are parked. It is sampled there, or checked at every join
/// point when `always_run` is set. With `pause_faults` set, fault injection
/// is paused for the duration of every check (see
/// [`pause_faults`](ConcurrentInvariant::pause_faults)).
pub struct ConcurrentInvariant<M: ?Sized> {
    pub name: String,
    pub always_run: bool,
    pub pause_faults: bool,
    pub apply: fn(&M, TestCase),
}

impl<M> ConcurrentInvariant<M> {
    /// Create a sampled invariant with a name and an apply function.
    pub fn new(name: &str, apply: fn(&M, TestCase)) -> Self {
        ConcurrentInvariant {
            name: name.to_string(),
            always_run: false,
            pause_faults: false,
            apply,
        }
    }

    /// Create an invariant that runs at every join point.
    pub fn new_always_run(name: &str, apply: fn(&M, TestCase)) -> Self {
        ConcurrentInvariant {
            always_run: true,
            ..ConcurrentInvariant::new(name, apply)
        }
    }

    /// Set whether fault injection is paused while this invariant runs:
    /// inside [Antithesis](https://antithesis.com/), the fault injector is
    /// asked to stand down from just before the invariant's body runs until
    /// just after it returns (or unwinds), so the check observes the system
    /// under test without a fault landing in the middle of it. Outside
    /// Antithesis the flag has no effect. Composes with
    /// [`new_always_run`](ConcurrentInvariant::new_always_run):
    ///
    /// ```rust
    /// use hegel::stateful::ConcurrentInvariant;
    /// # struct Machine;
    /// let invariant: ConcurrentInvariant<Machine> =
    ///     ConcurrentInvariant::new("consistent", |_, _| {}).pause_faults(true);
    /// assert!(!invariant.always_run && invariant.pause_faults);
    /// ```
    pub fn pause_faults(mut self, pause_faults: bool) -> Self {
        self.pause_faults = pause_faults;
        self
    }
}

/// Trait for defining a concurrent stateful test.
///
/// Implement this to define the rules (actions), their concurrency-group
/// assignments, and the invariants of a model whose rules may run
/// *concurrently* against the system under test. Use
/// `#[hegel::concurrent_state_machine]` for a more ergonomic way to define
/// concurrent state machines, and [`Machine::run_concurrent`] to run one.
///
/// # Groups
///
/// At any moment exactly one group is *current*, and only rules belonging
/// to the current group are handed out — so rules in the same group may run
/// concurrently with each other, rules in different groups never overlap,
/// and the current group changes only at the join points between rounds.
///
/// A rule may belong to several groups, and then runs whenever any of them
/// is current. That is how to say that a rule may overlap two sets of rules
/// which must not overlap each other: a `read` in both a `"write"` group
/// and a `"flush"` group runs alongside writes and alongside flushes, while
/// writes and flushes never run together. Groups still cannot express
/// asymmetric overlap ("put may overlap get but not delete"); that
/// expressiveness limit is deliberate.
///
/// A rule without a group annotation is assigned to a single shared
/// anonymous group ([`ANONYMOUS_GROUP`]), so an unannotated machine is
/// maximally concurrent: any rule may overlap with any other, and naming
/// groups is how overlap gets *restricted*. **In a machine that mixes
/// annotated and unannotated rules, the unannotated rules form their own
/// group and therefore never overlap with any named group's rules** — do
/// not read "no group" as "unconstrained"; it is exactly backwards there.
pub trait ConcurrentStateMachine {
    /// The rules (actions) that worker threads may apply to this state
    /// machine, each with its concurrency-group assignment.
    fn rules(&self) -> Vec<ConcurrentRule<Self>>;
    /// Invariants, run on the main thread while the worker threads are
    /// parked: checked on the machine's initial and final state, and
    /// sampled at the join points in between with probability
    /// `max(0.01, 1 / step_count)` each — except invariants whose
    /// [`always_run`](ConcurrentInvariant::always_run) flag is set, which
    /// run at every join point. Fault injection is paused around every
    /// check of an invariant whose
    /// [`pause_faults`](ConcurrentInvariant::pause_faults) flag is set.
    fn invariants(&self) -> Vec<ConcurrentInvariant<Self>>;
    /// Callbacks for the machine's [`hooks`], run
    /// before the machine starts; none by default.
    fn hooks(&self) -> Vec<Hook<Self>> {
        Vec::new()
    }
}

/// Concurrent counterpart of [`check_invariants`]: engine-decided per
/// invariant when given a machine, a guaranteed full sweep with `None`.
fn check_concurrent_invariants<M: ConcurrentStateMachine + ?Sized>(
    m: &M,
    invariants: &[ConcurrentInvariant<M>],
    tc: &TestCase,
    machine: Option<&StateMachineHandle>,
) {
    for (index, invariant) in invariants.iter().enumerate() {
        if let Some(machine) = machine {
            if !machine_should_check_invariant(tc, machine, index as i64) {
                continue;
            }
        }
        let inv_tc = tc.child(2);
        let body = || apply_invariant(tc, invariant.pause_faults, || (invariant.apply)(m, inv_tc));
        if let Err(e) = catch_unwind(AssertUnwindSafe(body)) {
            note_panic_trailer(
                tc,
                e.as_ref(),
                &format!("Invariant {} failed:", invariant.name),
            );
            resume_unwind(e);
        }
    }
}

/// What a worker reports back to the main thread at the end of its round.
enum WorkerEvent {
    /// The rule stream was exhausted normally.
    RoundDone,
    /// An `AssumeFailed` raised by a control draw (`next_rule`) — the
    /// engine concluded the family invalid mid-round (e.g. span nesting
    /// past its limit), so the whole case is invalid. A rule body's own
    /// `AssumeFailed` never reaches the main thread as this event:
    /// [`run_worker_round`] intercepts it (a rejected rule just ends early)
    /// and moves on to the next rule.
    Invalid,
    /// The family's choice budget is exhausted (`StopTest`): the whole case
    /// is an overrun.
    Overrun,
    /// A run-aborting control payload (`InternalError`, `InvalidArgument`)
    /// or a `LoopDone`, ferried verbatim for the main thread to re-raise.
    ControlPayload(Box<dyn std::any::Any + Send>),
    /// A real panic, with the worker-side capture to re-install on the main
    /// thread.
    Panicked {
        payload: Box<dyn std::any::Any + Send>,
        info: Option<PanicInfo>,
    },
    /// Synthesized by the main thread when a worker exited without
    /// reporting: never constructed by workers.
    Died,
}

/// Classify an unwind caught inside a worker as the event it ferries to
/// the main thread.
fn classify_worker_unwind(e: Box<dyn std::any::Any + Send>) -> WorkerEvent {
    if e.downcast_ref::<AssumeFailed>().is_some() {
        return WorkerEvent::Invalid;
    }
    if e.downcast_ref::<StopTest>().is_some() {
        return WorkerEvent::Overrun;
    }
    if e.downcast_ref::<InvalidArgument>().is_some()
        || e.downcast_ref::<InternalError>().is_some()
        || e.downcast_ref::<LoopDone>().is_some()
    {
        return WorkerEvent::ControlPayload(e);
    }
    WorkerEvent::Panicked {
        payload: e,
        info: run_lifecycle::take_panic_info(),
    }
}

/// One worker's round: pull rules for `worker` until the engine signals the
/// join point or something terminal happens. Every unwind source — the
/// `next_rule` control draws included — runs under `catch_unwind`, so no
/// unwind ever escapes the worker thread: a worker that died without
/// reporting would leave the main thread parked forever waiting for its
/// event.
fn run_worker_round<M: ConcurrentStateMachine + ?Sized>(
    worker: usize,
    tc: &TestCase,
    m: &M,
    rules: &[ConcurrentRule<M>],
    machine: &StateMachineHandle,
) -> WorkerEvent {
    loop {
        let next = catch_unwind(AssertUnwindSafe(|| {
            let next = machine_next_rule(tc, machine, worker as i64);
            if let Some(rule_index) = next {
                hegel_internal_assert!(
                    (0..rules.len() as i64).contains(&rule_index),
                    "state_machine_next_rule returned out-of-range rule index {rule_index}"
                );
            }
            next
        }));
        let rule_index = match next {
            Ok(Some(rule_index)) => rule_index,
            Ok(None) => return WorkerEvent::RoundDone,
            Err(e) => return classify_worker_unwind(e),
        };

        let rule = &rules[rule_index as usize];
        tc.note(&format!("Rule: {} {{", rule.name));
        let rule_tc = tc.child(2);
        let result = catch_unwind(AssertUnwindSafe(|| (rule.apply)(m, rule_tc)));
        match result {
            Ok(()) => tc.note("}"),
            Err(e) => match classify_worker_unwind(e) {
                WorkerEvent::Invalid => {
                    let rejected = catch_unwind(AssertUnwindSafe(|| {
                        machine_rule_rejected(tc, machine, worker as i64);
                    }));
                    if let Err(e) = rejected {
                        tc.note("}");
                        return classify_worker_unwind(e);
                    }
                    tc.child(2)
                        .note("Rule stopped early due to violated assumption.");
                    tc.note("}");
                }
                event => {
                    tc.note("}");
                    if matches!(event, WorkerEvent::Panicked { .. }) {
                        tc.note(&format!("Rule {} failed:", rule.name));
                    }
                    return event;
                }
            },
        }
    }
}

/// A worker thread's whole-test-case loop: enter the test context (the
/// panic hook captures nothing on a thread outside it, and internal errors
/// must raise catchably), mirror the main thread's backtrace-capture
/// setting, then run one round per `rounds` message until the channel
/// closes.
///
/// Each `rounds` message carries a fresh [`TestCase`] clone made by the
/// main thread right after it noted the round's header, so the clone's
/// print region — where everything this worker draws or notes during the
/// round lands — is anchored under the header that labels the round.
/// Cloning once per worker up front would instead pool a worker's output
/// across all rounds at its single anchor, detaching the headers from the
/// rounds they label. The clone is attributed to this worker, so the engine
/// stamps each of its lines `[worker N +X.XXXms] `.
///
/// The closed channel is what terminates workers: the main thread holds
/// the senders as locals of its `thread::scope` body, so *any* exit from
/// that body — the normal end of the test case or an unwind from a join
/// point (a panicking invariant, an invariant's `AssumeFailed`, a draw
/// that exhausts the budget) — drops them, wakes the parked workers, and
/// lets the scope's implicit join complete instead of hanging.
fn worker_loop<M: ConcurrentStateMachine + ?Sized>(
    worker: usize,
    m: &M,
    rules: &[ConcurrentRule<M>],
    machine: &StateMachineHandle,
    capture_backtraces: bool,
    rounds: mpsc::Receiver<TestCase>,
    events: mpsc::Sender<WorkerEvent>,
) {
    run_lifecycle::set_backtrace_capture(capture_backtraces);
    with_test_context(|| {
        while let Ok(tc) = rounds.recv() {
            let event = run_worker_round(worker, &tc, m, rules, machine);
            if events.send(event).is_err() {
                break;
            }
        }
    });
}

fn run_concurrent_machine<M: ConcurrentStateMachine + Sync>(
    mut m: M,
    tc: TestCase,
    min_concurrency: i64,
    max_concurrency: i64,
    step_count: i64,
) {
    let rules = m.rules();
    let invariants = m.invariants();
    let hooks = m.hooks();
    let mut group_names: Vec<&str> = Vec::new();
    let mut rule_specs: Vec<RuleSpec<'_>> = Vec::with_capacity(rules.len());
    for rule in &rules {
        let groups = rule
            .groups
            .iter()
            .map(|group| {
                let index = group_names
                    .iter()
                    .position(|name| name == group)
                    .unwrap_or_else(|| {
                        group_names.push(group.as_str());
                        group_names.len() - 1
                    });
                index as i64
            })
            .collect();
        rule_specs.push(RuleSpec {
            name: rule.name.as_str(),
            weight: rule.weight,
            groups,
        });
    }
    let invariant_specs: Vec<(&str, bool)> = invariants
        .iter()
        .map(|r| (r.name.as_str(), r.always_run))
        .collect();

    let (machine, concurrency) = register_machine(
        &tc,
        &mut m,
        &rule_specs,
        &invariant_specs,
        &hooks,
        min_concurrency,
        max_concurrency,
        step_count,
    );
    if !invariants.is_empty() {
        tc.note("Checking invariants on the initial state.");
    }
    check_concurrent_invariants(&m, &invariants, &tc, None);

    let capture_backtraces = run_lifecycle::backtrace_capture_enabled();
    let concurrency = concurrency as usize;
    let m = &m;
    let rules = &rules;
    let machine = &machine;

    std::thread::scope(|scope| {
        let mut round_txs: Vec<mpsc::Sender<TestCase>> = Vec::with_capacity(concurrency);
        let mut event_rxs: Vec<mpsc::Receiver<WorkerEvent>> = Vec::with_capacity(concurrency);
        for worker in 0..concurrency {
            let (round_tx, round_rx) = mpsc::channel();
            let (event_tx, event_rx) = mpsc::channel();
            round_txs.push(round_tx);
            event_rxs.push(event_rx);
            scope.spawn(move || {
                worker_loop(
                    worker,
                    m,
                    rules,
                    machine,
                    capture_backtraces,
                    round_rx,
                    event_tx,
                );
            });
        }

        let mut round = 0u64;
        let mut noted_level = None;
        while let Some((group, level)) = machine_next_group(&tc, machine) {
            hegel_internal_assert!(
                group < group_names.len(),
                "state_machine_next_group returned unknown group id {group}"
            );
            round += 1;
            if noted_level != Some(level) {
                tc.note(&format!("Concurrency level: {level}"));
                noted_level = Some(level);
            }
            tc.note(&format!(
                "---------------- Round {round}: group {:?} ----------------",
                group_names[group]
            ));

            for (worker, tx) in round_txs.iter().enumerate() {
                let worker_tc = tc.clone();
                worker_tc.set_worker(worker);
                let _ = tx.send(worker_tc);
            }
            let events: Vec<WorkerEvent> = event_rxs
                .iter()
                .map(|rx| rx.recv().unwrap_or(WorkerEvent::Died))
                .collect();

            resolve_round(events, &tc);

            check_concurrent_invariants(m, &invariants, &tc, Some(machine));
        }

        if !invariants.is_empty() {
            tc.note("Checking invariants on the final state.");
        }
        check_concurrent_invariants(m, &invariants, &tc, None);
    });
}

/// Classify one round's worker events and, for a terminal round, re-raise
/// on the main thread. Precedence: **control payloads win over overrun, and
/// overrun wins over panic** — a control payload signals a framework or
/// usage bug that must not be masked, and a panic that co-occurs with an
/// engine-side family conclusion (overrun, invalid) is not trustworthy: the
/// concluding draw abandoned a rule mid-execution, and that abandonment's
/// side effects (canonically a poisoned model lock) can induce panics in
/// other workers that no real schedule of the user's rules could produce.
/// Misclassification costs are asymmetric, too: a dropped genuine panic
/// merely discards this case and resurfaces in a later one, while a
/// reported fake panic halts the run with a false bug. Dropped panics are
/// noted into the case's output, so they stay visible wherever that
/// output is shown. Among several panics, the lowest worker index wins.
fn resolve_round(events: Vec<WorkerEvent>, tc: &TestCase) {
    struct WorkerPanic {
        worker: usize,
        payload: Box<dyn std::any::Any + Send>,
        info: Option<PanicInfo>,
    }

    let mut control: Option<Box<dyn std::any::Any + Send>> = None;
    let mut saw_overrun = false;
    let mut saw_invalid = false;
    let mut panics: Vec<WorkerPanic> = Vec::new();
    for (worker, event) in events.into_iter().enumerate() {
        match event {
            WorkerEvent::RoundDone => {}
            WorkerEvent::Invalid => saw_invalid = true,
            WorkerEvent::Overrun => saw_overrun = true,
            WorkerEvent::ControlPayload(payload) => {
                if control.is_none() {
                    control = Some(payload);
                }
            }
            WorkerEvent::Panicked { payload, info } => panics.push(WorkerPanic {
                worker,
                payload,
                info,
            }),
            WorkerEvent::Died => {
                if control.is_none() {
                    control = Some(Box::new(InternalError(format!(
                        "Internal error in hegel: concurrent stateful worker {worker} exited \
                         without reporting an outcome. This is a bug in hegel itself; please \
                         report it at https://github.com/hegeldev/hegel/issues"
                    ))));
                }
            }
        }
    }

    let note_dropped = |dropped: &[WorkerPanic]| {
        for p in dropped {
            let location = p
                .info
                .as_ref()
                .map_or("<unknown>", |(_, _, location, _)| location.as_str());
            tc.note(&format!(
                "Dropped concurrent panic from worker {} at {}: {}",
                p.worker,
                location,
                run_lifecycle::panic_message(&p.payload)
            ));
        }
    };

    if let Some(payload) = control {
        resume_unwind(payload);
    }
    if saw_overrun || saw_invalid {
        note_dropped(&panics);
        if saw_overrun {
            raise_control(StopTest);
        }
        raise_control(AssumeFailed);
    }
    if !panics.is_empty() {
        note_dropped(&panics[1..]);
        let winner = panics.remove(0);
        if let Some(info) = winner.info {
            run_lifecycle::install_panic_info(info);
        }
        resume_unwind(winner.payload);
    }
}

#[cfg(test)]
#[path = "../tests/embedded/stateful_tests.rs"]
mod tests;
