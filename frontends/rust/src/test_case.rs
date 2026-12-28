use crate::control::{
    AssumeFailed, InternalError, InvalidArgument, LeafBudgetExceeded, LoopDone, StopTest,
    hegel_internal_assert, hegel_internal_error, raise_control,
};
use crate::ffi::CTestCase;
use crate::ffi::sys as hegel_c;
use crate::generators::{Generator, PrintableGenerator};
use crate::observability::{Observation, ObservationJson};
use crate::pretty::{PrettyPrinter, tolerate};
use parking_lot::Mutex;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, Location, catch_unwind, resume_unwind};
use std::sync::Arc;
use std::time::Instant;

#[diagnostic::on_unimplemented(
    message = "The first parameter in a #[composite] generator must have type TestCase.",
    label = "This type does not match `TestCase`."
)]
pub trait __IsTestCase {}
impl __IsTestCase for TestCase {}
pub fn __assert_is_test_case<T: __IsTestCase>() {}

/// Raise an invalid-argument (usage) error carrying `message`.
///
/// The same usage error can be detected either while a test case is running
/// (e.g. an inline `tc.draw(gs::sampled_from(&[]))`, or a bound check inside
/// a draw) or up front, before any run (constructing a generator and
/// validating its arguments eagerly). To read cleanly in both cases:
///
/// - **Inside a test context**, the error unwinds as a typed
///   [`InvalidArgument`] control payload so the lifecycle aborts the run
///   with the message rather than shrinking it as a counterexample.
/// - **Outside any test run**, there is no lifecycle to catch a payload, so
///   the message is panicked directly.
///
/// Either way the user sees only the bare message. Prefer the
/// [`invalid_argument!`] macro, which formats its arguments.
#[track_caller]
pub(crate) fn raise_invalid_argument(message: std::fmt::Arguments<'_>) -> ! {
    if crate::control::currently_in_test_context() {
        raise_control(InvalidArgument(message.to_string()));
    } else {
        panic!("{message}");
    }
}

/// Raise an invalid-argument (usage) error, formatting like [`format!`].
///
/// Use this for every caller-configuration mistake a generator or
/// `tc.target()` detects, in place of a bare `panic!`. See
/// [`raise_invalid_argument`] for how the message is surfaced in and out of a
/// test run.
macro_rules! invalid_argument {
    ($($arg:tt)*) => {
        $crate::test_case::raise_invalid_argument(::std::format_args!($($arg)*))
    };
}
pub(crate) use invalid_argument;

/// Translate a non-`HEGEL_OK` libhegel result code into the matching
/// control-flow unwind. Mirrors the previous `DataSourceError` mapping, but
/// over the C ABI's `hegel_result_t` codes:
///
/// - `HEGEL_E_STOP_TEST` — the engine ran out of data for this case.
/// - `HEGEL_E_ASSUME` — the engine rejected the draw (an assumption failed).
/// - `HEGEL_E_RETRY` — a recursive generation attempt outgrew its leaf
///   budget; unwinds to the `RecursiveGenerator` draw that opened the
///   recursion scope, which discards the attempt and retries.
/// - `HEGEL_E_INVALID_ARG` — a caller-supplied argument (typically a
///   generator argument) was semantically invalid; the diagnostic is read
///   synchronously from this thread's libhegel error context.
/// - `HEGEL_E_ALREADY_COMPLETE` — the test case has finished. Unreachable
///   from a test body (the outcome is reported only after the body returns),
///   so it means a `TestCase` outlived its test — typically moved to a thread
///   that was never joined — and the panic message says so.
/// - anything else — an engine/framework invariant we don't expect on the hot
///   path; treat it as an internal error rather than a shrinkable failure.
///   This includes `HEGEL_E_CONCURRENT_USE`: the frontend never drives one
///   handle from two threads (`clone` forks a fresh handle, `TestCase` is
///   `!Sync`, and `hegel_mark_complete` waits instead of erroring), so it
///   cannot arise here in correct use.
#[track_caller]
pub(crate) fn raise_for_rc(rc: hegel_c::hegel_result_t) -> ! {
    use hegel_c::hegel_result_t::*;
    match rc {
        HEGEL_E_STOP_TEST => raise_control(StopTest),
        HEGEL_E_ASSUME => raise_control(AssumeFailed { location: None }),
        HEGEL_E_RETRY => raise_control(LeafBudgetExceeded),
        HEGEL_E_INVALID_ARG => invalid_argument!("{}", crate::ffi::last_error_string()),
        HEGEL_E_ALREADY_COMPLETE => panic!(
            "this test case has already finished; was the TestCase moved to a \
             thread that outlived the test? Join any thread that draws before \
             the test returns."
        ),
        other => hegel_internal_error!(
            "libhegel returned unexpected code {}: {}",
            other as i32,
            crate::ffi::last_error_string()
        ),
    }
}

pub(crate) struct TestCaseGlobalData {
    /// Whether the engine will use what this test case prints
    /// ([`CTestCase::wants_output`]). When false, drawn values and notes are
    /// not printed at all, so the draw-recording bookkeeping in
    /// [`TestCase::record_named_draw`] (display-name allocation + `Debug`
    /// rendering of the value) is skipped entirely.
    emit: bool,
    /// The case's observability data when the engine records it
    /// ([`CTestCase::wants_observation`]), shared by every handle onto the
    /// case and sent by the lifecycle before the case completes.
    observation: Option<Arc<Mutex<Observation>>>,
}

/// Adds the time since `started` to a draw's timing entry when dropped, so
/// a draw that unwinds still counts the time it spent. Inside a stateful
/// step the time also counts as the step's drawing time, and a rule's draws
/// are timed under the rule's key instead of their own.
struct DrawTimer<'a> {
    observation: &'a Mutex<Observation>,
    key: &'a str,
    step: Option<&'a StepTiming>,
    started: Instant,
}

impl Drop for DrawTimer<'_> {
    fn drop(&mut self) {
        let seconds = self.started.elapsed().as_secs_f64();
        let key = match self.step {
            Some(step) => {
                *step.draw_seconds.lock() += seconds;
                step.rule_key.as_deref().unwrap_or(self.key)
            }
            None => self.key,
        };
        self.observation.lock().add_time(key, seconds);
    }
}

/// The observed stateful step (a rule or an invariant) a [`TestCase`] runs,
/// shared by the step's handle and every handle made from it.
pub(crate) struct StepTiming {
    /// `generate:rule:<name>` for a rule, under which its draws are timed.
    rule_key: Option<String>,
    /// Time the step has spent drawing, which its execution time leaves out.
    draw_seconds: Mutex<f64>,
}

/// Adds an observed step's time, less its drawing time, to its
/// `execute:<kind>:<name>` timing entry when dropped. Returned by
/// [`TestCase::step_child`].
pub(crate) struct StepTimer {
    observation: Arc<Mutex<Observation>>,
    key: String,
    step: Arc<StepTiming>,
    started: Instant,
}

impl Drop for StepTimer {
    fn drop(&mut self) {
        let elapsed = self.started.elapsed().as_secs_f64();
        let seconds = (elapsed - *self.step.draw_seconds.lock()).max(0.0);
        self.observation.lock().add_time(&self.key, seconds);
    }
}

/// The width drawn-value documents are laid out to.
const PRINTER_MAX_WIDTH: u64 = crate::pretty::DEFAULT_MAX_WIDTH;

/// Marks a printed draw as in progress: `printing_depth` is raised for the
/// duration of the enclosing `draw_and_print` call so that a nested
/// `tc.draw` made by a hand-written generator body stays silent, exactly as
/// it does inside a combinator span, instead of re-entering the printer the
/// enclosing draw is already writing its line through. A `tc.note()` made
/// during the draw needs no frontend bookkeeping: the engine holds a note
/// appended while the region's speculative draw is open and appends it once
/// the draw's line is done — whether the draw commits or unwinds (a failed
/// assumption, a budget stop).
struct PrintingDrawScope<'a> {
    tc: &'a TestCase,
}

impl<'a> PrintingDrawScope<'a> {
    fn new(tc: &'a TestCase) -> Self {
        tc.local.borrow_mut().printing_depth += 1;
        PrintingDrawScope { tc }
    }
}

impl Drop for PrintingDrawScope<'_> {
    fn drop(&mut self) {
        self.tc.local.borrow_mut().printing_depth -= 1;
    }
}

#[derive(Default)]
pub(crate) struct DrawState {
    named_draw_counts: HashMap<String, usize>,
    named_draw_repeatable: HashMap<String, bool>,
    allocated_display_names: HashSet<String>,
}

#[derive(Clone)]
pub(crate) struct TestCaseLocalData {
    /// Engine spans currently open on this instance (`start_span` without a
    /// matching `stop_span`). It silences nested named draws.
    span_depth: usize,
    /// Printed draws currently in progress on this instance (see
    /// [`PrintingDrawScope`]).
    printing_depth: usize,
}

/// A handle to the current test case.
///
/// This is passed to `#[hegel::test]` functions and provides methods
/// for drawing values, making assumptions, and recording notes.
///
/// # Example
///
/// ```no_run
/// use hegel::generators as gs;
///
/// #[hegel::test]
/// fn my_test(tc: hegel::TestCase) {
///     let x: i32 = tc.draw(gs::integers());
///     tc.assume(x > 0);
///     tc.note(&format!("x = {}", x));
/// }
/// ```
///
/// # Threading
///
/// `TestCase` is `Send` but not `Sync`. To drive generation from another
/// thread, clone the test case and move the clone. Each clone generates
/// from its own *independent stream* of choices: draws on one clone never
/// perturb the values any other clone (or the original) produces, so
/// several threads can generate concurrently and the test stays fully
/// deterministic — the same seed replays the same values on every stream,
/// failures shrink normally, and the shrunk counterexample replays exactly.
///
/// ```no_run
/// use hegel::generators as gs;
///
/// #[hegel::test]
/// fn my_test(tc: hegel::TestCase) {
///     let tc_worker = tc.clone();
///     let handle = std::thread::spawn(move || {
///         tc_worker.draw(gs::integers::<i32>())
///     });
///     let _b: bool = tc.draw(gs::booleans());
///     let n = handle.join().unwrap();
///     let _ = n;
/// }
/// ```
///
/// Give each clone a worker index with [`set_worker`](TestCase::set_worker)
/// so that a failure report marks which thread printed each line.
///
/// ## What is guaranteed
///
/// Each clone owns its own stream, so a clone may be moved to and driven
/// from another thread freely, concurrently with every other clone. A
/// *single* clone may only be driven by one thread at a time — the backend
/// rejects concurrent use of one handle outright — which is why you `clone`
/// to hand work to a thread rather than sharing one `TestCase` across
/// threads (the type is `!Sync`, so the compiler enforces this too).
///
/// The clones share the test case's *outcome*: the whole family passes,
/// fails, or is rejected as one test case, and the choice budget is shared
/// across all streams. Everything else about generation is per-stream.
///
/// ## What is not guaranteed
///
/// Determinism extends exactly as far as your own code's determinism. If
/// threads race on *your* state — for example, which of two clones first
/// consumes a value from a shared queue — Hegel replays each stream's
/// values faithfully, but your test may still behave differently run to
/// run, and such failures may not reproduce or shrink well.
///
/// Variable pools and engine-managed collections are shared across clones
/// (one created through any clone works on any other). Using one such
/// object from two threads *at the same time* makes the affected draws
/// depend on scheduling order, which brings back the same replay caveat.
///
/// ## Panics inside spawned threads
///
/// If a worker thread panics with an assumption failure or a backend
/// `StopTest`, that panic stays inside the thread's `JoinHandle` until
/// the main thread joins it. The main thread is responsible for
/// propagating (or suppressing) the panic — typically by calling
/// `handle.join().unwrap()`, which resumes the panic on the main thread
/// so Hegel's runner can observe it.
pub struct TestCase {
    global: Arc<TestCaseGlobalData>,
    local: RefCell<TestCaseLocalData>,
    /// This instance's libhegel handle, shared through the `Arc` with the
    /// lifecycle that created it, so a `TestCase` that escapes its test
    /// (moved to a thread that is never joined) keeps the handle alive
    /// rather than dangling — its later draws fail cleanly because the case
    /// has finished. A [`child`](TestCase::child) gets a block handle
    /// (`hegel_test_case_block`) onto the same choice stream with its own
    /// indented print region; [`clone`](TestCase::clone) gets a fresh handle
    /// (`hegel_test_case_clone`) onto an independent stream of the same
    /// test case, so two clones can be driven from different threads
    /// concurrently without perturbing each other's values. The cell is for
    /// [`repeat`](TestCase::repeat), which prints each iteration's body
    /// through a block handle of its own and restores this one after.
    handle: RefCell<Arc<CTestCase>>,
    /// This instance's printer onto its own region of the family document,
    /// fetched on first use. The engine anchors a clone's region when the
    /// clone is made, so where this instance's output appears is fixed even
    /// though the handle is fetched lazily — and since each instance owns
    /// its region outright, no lock is ever held across a draw: concurrent
    /// clones write concurrently, and the document assembles deterministically
    /// by anchor position.
    printer: RefCell<Option<PrettyPrinter>>,
    /// Draw-name bookkeeping for this instance's naming scope, behind a
    /// blocking, non-reentrant mutex that only serialises the frontend's own
    /// accounting (no method holds it while calling back into `TestCase`).
    /// Shared with [`clone`](TestCase::clone) instances (a clone draws for
    /// the same test body, so its names live in the same scope) but fresh
    /// for every [`child`](TestCase::child), which opens a new scope: a
    /// stateful rule's names are scoped to that one invocation.
    draw_state: Arc<Mutex<DrawState>>,
    /// The observed stateful step this instance runs, if any: shared with
    /// its clones and children, which run as part of the same step.
    step: Option<Arc<StepTiming>>,
}

impl Clone for TestCase {
    fn clone(&self) -> Self {
        TestCase {
            global: self.global.clone(),
            local: RefCell::new(self.local.borrow().clone()),
            handle: RefCell::new(Arc::new(self.handle.borrow().clone_handle())),
            printer: RefCell::new(None),
            draw_state: Arc::clone(&self.draw_state),
            step: self.step.clone(),
        }
    }
}

impl std::fmt::Debug for TestCase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TestCase").finish_non_exhaustive()
    }
}

/// A callback invoked for each line of run output — engine progress lines,
/// a test case's printed output and diagnostic (which the engine prints),
/// and the final failure report.
pub(crate) type OutputSink = Arc<dyn Fn(&str) + Send + Sync>;

thread_local! {
    static OUTPUT_OVERRIDE: RefCell<Option<OutputSink>> = const { RefCell::new(None) };
}

/// Install a custom output sink for the duration of `f`, replacing stderr as
/// the destination for all of Hegel's run output. Intended for tests that
/// want to capture what a test run would print.
///
/// A run started while the override is active resolves it once, at start,
/// and routes everything through it for the run's lifetime: the engine's own
/// progress lines, the draw and note output and diagnostics of test cases
/// (including from clones driven on other threads) and their stop reasons,
/// and the final failure report with its reproducer line. Which of those exist at all is still governed by
/// [`Verbosity`](crate::Verbosity); the override only changes where they go.
#[doc(hidden)]
pub fn with_output_override<R>(sink: OutputSink, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<OutputSink>);
    impl Drop for Restore {
        fn drop(&mut self) {
            OUTPUT_OVERRIDE.with(|cell| *cell.borrow_mut() = self.0.take());
        }
    }
    let _restore = Restore(OUTPUT_OVERRIDE.with(|cell| cell.borrow_mut().replace(sink)));
    f()
}

/// Return a clone of the currently-installed output sink, if any. Lets a
/// run's output flow through `with_output_override` so tests can capture it
/// in-process without having to spawn a subprocess.
pub(crate) fn current_output_sink() -> Option<OutputSink> {
    OUTPUT_OVERRIDE.with(|cell| cell.borrow().clone())
}

/// The output destination a run resolved when it started.
///
/// Resolved exactly once, on the thread that starts the run, from the
/// installed override ([`with_output_override`]) — and then carried by the
/// run itself. Everything the run emits later flows through this value,
/// wherever it happens: clones driven on other threads (and a run pulled
/// from a different thread than the one that started it) never see the
/// starting thread's thread-local override, so resolving lazily at emit
/// time would send their output to the wrong place.
#[derive(Clone)]
pub(crate) struct RunOutput {
    sink: Option<OutputSink>,
}

impl RunOutput {
    /// Resolve the destination for a run starting now on this thread: the
    /// installed override if there is one, stderr otherwise.
    pub(crate) fn resolve() -> Self {
        RunOutput {
            sink: current_output_sink(),
        }
    }

    /// The resolved sink, for handing to the engine; `None` means stderr.
    pub(crate) fn sink(&self) -> Option<&OutputSink> {
        self.sink.as_ref()
    }

    /// Emit one line of output (no trailing newline).
    pub(crate) fn line(&self, msg: &str) {
        match &self.sink {
            Some(sink) => sink(msg),
            None => eprintln!("{msg}"),
        }
    }

    /// Emit a pre-rendered, newline-terminated block exactly as it would
    /// appear on stderr; the sink receives it as individual lines.
    pub(crate) fn block(&self, text: &str) {
        match &self.sink {
            Some(sink) => {
                for line in text.trim_end_matches('\n').split('\n') {
                    sink(line);
                }
            }
            None => eprint!("{text}"),
        }
    }
}

impl TestCase {
    /// `emit` is the engine's answer to whether it will use what this test
    /// case prints ([`CTestCase::wants_output`]), read once by the lifecycle
    /// (`run_lifecycle::run_test_case`): drawn values and notes are printed
    /// into the case's document only when it is true, and the engine prints
    /// the document wherever the run's output goes. `observation` collects
    /// the case's observability data when the engine records it.
    pub(crate) fn new(
        handle: Arc<CTestCase>,
        emit: bool,
        observation: Option<Arc<Mutex<Observation>>>,
    ) -> Self {
        TestCase {
            global: Arc::new(TestCaseGlobalData { emit, observation }),
            local: RefCell::new(TestCaseLocalData {
                span_depth: 0,
                printing_depth: 0,
            }),
            handle: RefCell::new(handle),
            printer: RefCell::new(None),
            draw_state: Arc::new(Mutex::new(DrawState::default())),
            step: None,
        }
    }

    /// Acquire this scope's draw-name bookkeeping for the duration of `f`.
    ///
    /// Held briefly around draw-state updates, never around whole user-visible
    /// operations. The mutex is non-reentrant, so `f` must not call any other
    /// method that also acquires it.
    pub(crate) fn with_draw_state<R>(&self, f: impl FnOnce(&mut DrawState) -> R) -> R {
        let mut guard = self.draw_state.lock();
        f(&mut guard)
    }

    /// Draw a value from a generator.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use hegel::generators as gs;
    ///
    /// #[hegel::test]
    /// fn my_test(tc: hegel::TestCase) {
    ///     let x: i32 = tc.draw(gs::integers());
    ///     let s: String = tc.draw(gs::text());
    /// }
    /// ```
    ///
    /// Note: when run inside a `#[hegel::test]`, `draw()` will typically be
    /// rewritten to `__draw_named()` with an appropriate variable name
    /// in order to give better test output.
    ///
    /// Requires a [`PrintableGenerator`] so the drawn value's representation
    /// can be reported with a failing test case; to draw from a plain
    /// [`Generator`], use [`draw_silent`](Self::draw_silent), or make the
    /// generator printable with
    /// [`print_as_debug`](crate::generators::Generator::print_as_debug) or
    /// [`print_with`](crate::generators::Generator::print_with). The
    /// [`pretty`](crate::pretty) module docs explain the printing system and
    /// how to make your own types printable.
    pub fn draw<T>(&self, generator: impl PrintableGenerator<T>) -> T {
        self.__draw_named(generator, "draw", true)
    }

    /// Draw a value from a generator, reporting it under `name`.
    ///
    /// Like [`draw`](Self::draw), but the failing-example line prints as
    /// `let name_N = value;`, numbered per call under that name. Use it in
    /// helper functions: `#[hegel::test]` captures binding names only for
    /// `draw` calls written directly in the test (or rule) body, so a draw
    /// inside a helper otherwise reports as the anonymous `draw_N`. To name
    /// every draw in a helper after its binding instead, mark the helper
    /// [`#[hegel::test_helper]`](macro@crate::test_helper).
    ///
    /// ```no_run
    /// use hegel::generators as gs;
    ///
    /// fn draw_index(tc: &hegel::TestCase, len: usize) -> usize {
    ///     tc.draw_named("index", gs::integers::<usize>().max_value(len - 1))
    /// }
    /// ```
    pub fn draw_named<T>(&self, name: &str, generator: impl PrintableGenerator<T>) -> T {
        self.__draw_named(generator, name, true)
    }

    /// Draw a value from a generator with a specific name for output.
    ///
    /// When `repeatable` is true, a counter suffix is appended (e.g. `x_1`, `x_2`).
    /// When `repeatable` is false, reusing the same name panics.
    ///
    /// Using the same name with different values of `repeatable` is an error.
    ///
    /// On the final replay of a failing test case, this prints:
    /// - `let name = value;` (when not repeatable)
    /// - `let name_N = value;` (when repeatable)
    ///
    /// Not intended for direct use. This is the target that `#[hegel::test]` rewrites `draw()`
    /// calls to where appropriate.
    pub fn __draw_named<T>(
        &self,
        generator: impl PrintableGenerator<T>,
        name: &str,
        repeatable: bool,
    ) -> T {
        let mid_draw = {
            let local = self.local.borrow();
            local.span_depth > 0 || local.printing_depth > 0
        };
        if mid_draw {
            return self.draw_unobserved(generator);
        }
        let Some(display_name) = self.allocate_display_name(name, repeatable) else {
            return self.draw_unobserved(generator);
        };
        let _printing = PrintingDrawScope::new(self);
        self.with_printer(|printer| {
            let mut speculation = printer.speculate();
            let printer = speculation.printer();
            printer.text(&format!("let {display_name} = "));
            let value = match &self.global.observation {
                None => self.draw_and_print(&generator, printer),
                Some(observation) => {
                    self.observed_draw(&generator, printer, observation, &display_name)
                }
            };
            printer.text(";");
            printer.hard_break();
            speculation.commit();
            value
        })
    }

    /// [`draw_and_print`](Self::draw_and_print) for an observed case: times
    /// the draw and records the value as the draw's argument, as its
    /// generator's JSON or, when the generator gives none, as the
    /// representation it printed inside a region of its own.
    fn observed_draw<T>(
        &self,
        generator: impl PrintableGenerator<T>,
        printer: &mut PrettyPrinter,
        observation: &Mutex<Observation>,
        name: &str,
    ) -> T {
        let key = observation.lock().argument_key(name);
        let timer = DrawTimer {
            observation,
            key: &key,
            step: self.step.as_deref(),
            started: Instant::now(),
        };
        let mut region = printer.speculate();
        let value = self.draw_and_print(&generator, region.printer());
        drop(timer);
        let representation = generator.observation_json(&value).or_else(|| {
            region
                .printer()
                .speculative_value()
                .map(ObservationJson::String)
        });
        region.commit();
        if let Some(representation) = representation {
            observation.lock().record(&key, representation);
        }
        value
    }

    /// Draw a value from a generator without recording it in the output.
    ///
    /// Unlike [`draw`](Self::draw), this accepts any plain [`Generator`] —
    /// no printability required — and will not print the value in the
    /// failing-test summary.
    ///
    /// Like every draw, this runs the generator inside a span labelled with
    /// its [`label`](crate::generators::Generator::label), so a generator
    /// that draws from component generators should draw them through this
    /// (or [`draw_and_print`](Self::draw_and_print)) rather than calling
    /// their `do_draw` directly: that is what groups each component's
    /// choices for the shrinker.
    ///
    /// An observed test case records a silent draw made directly by the
    /// test, not by a generator, as an argument named `draw_silent`, when
    /// its generator gives the value as
    /// [JSON](crate::generators::Generator::observation_json).
    pub fn draw_silent<T>(&self, generator: impl Generator<T>) -> T {
        if let Some(observation) = &self.global.observation {
            let top_level = {
                let local = self.local.borrow();
                local.span_depth == 0 && local.printing_depth == 0
            };
            if top_level {
                return self.observed_silent_draw(generator, observation);
            }
        }
        self.draw_unobserved(generator)
    }

    /// [`draw_silent`](Self::draw_silent) for a top-level draw of an
    /// observed case: times the draw and records its JSON, if any.
    fn observed_silent_draw<T>(
        &self,
        generator: impl Generator<T>,
        observation: &Mutex<Observation>,
    ) -> T {
        let key = observation.lock().argument_key("draw_silent");
        let timer = DrawTimer {
            observation,
            key: &key,
            step: self.step.as_deref(),
            started: Instant::now(),
        };
        let value = self.draw_unobserved(&generator);
        drop(timer);
        if let Some(json) = generator.observation_json(&value) {
            observation.lock().record(&key, json);
        }
        value
    }

    /// Draw from `generator` inside a span labelled with its label, printing
    /// nothing and recording nothing for observability.
    fn draw_unobserved<T>(&self, generator: impl Generator<T>) -> T {
        self.start_span(generator.label());
        let value = generator.do_draw(self);
        self.stop_span(false);
        value
    }

    /// Draw a value from a generator, printing its representation to
    /// `printer` as it is drawn.
    ///
    /// This is how a compositional [`PrintableGenerator`] draws an inner
    /// generator from its own
    /// [`do_draw_and_print`](PrintableGenerator::do_draw_and_print) (and how
    /// [`draw`](Self::draw) runs its argument): routing every inner draw
    /// through this one entry point keeps the printed region of a draw, and
    /// the span grouping its choices for the shrinker (labelled with the
    /// generator's [`label`](crate::generators::Generator::label)), a
    /// framework concern rather than something each generator re-implements.
    ///
    /// A generator that merely forwards to an inner printable generator
    /// without printing or drawing anything itself should call the inner
    /// generator's `do_draw_and_print` directly instead, so the forwarding
    /// layer doesn't register as a second region or span.
    pub fn draw_and_print<T>(
        &self,
        generator: impl PrintableGenerator<T>,
        printer: &mut PrettyPrinter,
    ) -> T {
        self.start_span(generator.label());
        let value = generator.do_draw_and_print(self, printer);
        self.stop_span(false);
        value
    }

    /// Assume a condition is true. If false, reject the current test input.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use hegel::generators as gs;
    ///
    /// #[hegel::test]
    /// fn my_test(tc: hegel::TestCase) {
    ///     let age: u32 = tc.draw(gs::integers());
    ///     tc.assume(age >= 18);
    /// }
    /// ```
    #[track_caller]
    pub fn assume(&self, condition: bool) {
        let location = Location::caller();
        if let Some(observation) = &self.global.observation {
            observation
                .lock()
                .record_predicate("assume", location, condition);
        }
        if !condition {
            raise_control(AssumeFailed {
                location: Some(location),
            });
        }
    }

    /// Reject the current test input unconditionally.
    ///
    /// Equivalent to `assume(false)`, but with a `!` return type so that code
    /// following the call is statically known to be unreachable.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use hegel::generators as gs;
    ///
    /// #[hegel::test]
    /// fn my_test(tc: hegel::TestCase) {
    ///     let n: i32 = tc.draw(gs::integers());
    ///     let positive: u32 = match u32::try_from(n) {
    ///         Ok(v) => v,
    ///         Err(_) => tc.reject(),
    ///     };
    ///     let _ = positive;
    /// }
    /// ```
    #[track_caller]
    pub fn reject(&self) -> ! {
        let location = Location::caller();
        if let Some(observation) = &self.global.observation {
            observation
                .lock()
                .record_predicate("reject", location, false);
        }
        raise_control(AssumeFailed {
            location: Some(location),
        });
    }

    /// Reject the current test input on Hegel's own behalf, as when a
    /// filter runs out of attempts: unlike [`reject`](Self::reject), this
    /// is not an assumption of the test's, so observability counts no
    /// predicate for it.
    pub(crate) fn reject_internal(&self) -> ! {
        raise_control(AssumeFailed { location: None });
    }

    /// Note a message which will be displayed with the reported failing test case.
    ///
    /// At the default verbosity, only prints during the final replay of a
    /// failing test case. At [`Verbose`](crate::Verbosity::Verbose) or
    /// higher, prints on every test case.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use hegel::generators as gs;
    ///
    /// #[hegel::test]
    /// fn my_test(tc: hegel::TestCase) {
    ///     let x: i32 = tc.draw(gs::integers());
    ///     tc.note(&format!("Generated x = {}", x));
    /// }
    /// ```
    pub fn note(&self, message: &str) {
        if !self.global.emit {
            return;
        }
        tolerate(self.with_ctc(|ctc| ctc.note(message)));
    }

    /// Attribute this test case's output to worker `index`.
    ///
    /// Every line it prints from now on, drawn values and notes alike, is
    /// prefixed with `[worker N +X.XXXms]`, the time since the test case
    /// started, so a failure report from several threads shows which
    /// thread printed each line and how their lines interleaved. Clones
    /// made from it afterwards inherit the attribution, and may be given
    /// their own. Call it on the [`clone`](Clone::clone) you hand to each
    /// thread (see [Threading](#threading)).
    ///
    /// # Panics
    ///
    /// Panics with an invalid-argument error if `index` exceeds
    /// `i64::MAX`.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use hegel::generators as gs;
    ///
    /// #[hegel::test]
    /// fn my_test(tc: hegel::TestCase) {
    ///     let handles: Vec<_> = (0..2)
    ///         .map(|i| {
    ///             let worker = tc.clone();
    ///             worker.set_worker(i);
    ///             std::thread::spawn(move || worker.draw(gs::integers::<i32>()))
    ///         })
    ///         .collect();
    ///     for handle in handles {
    ///         handle.join().unwrap();
    ///     }
    /// }
    /// ```
    pub fn set_worker(&self, index: usize) {
        let Ok(index) = i64::try_from(index) else {
            invalid_argument!("set_worker: index {index} is larger than i64::MAX")
        };
        self.with_ctc(|ctc| ctc.set_worker(index));
    }

    /// Record a targeting observation to help the engine find extreme inputs.
    ///
    /// Call this inside a test body to guide generation toward inputs that
    /// maximise `score`. Inside a `#[hegel::test]`, `#[hegel::main]`, or
    /// `#[hegel::standalone_function]` body, `tc.target(expr)` is rewritten
    /// to call [`target_labelled`](Self::target_labelled) with the source
    /// text of `expr` as the label, so different targeting expressions are
    /// tracked separately by default. Outside that rewrite, `tc.target(score)`
    /// uses the empty label.
    ///
    /// Has no effect during replays or if the test case has been aborted.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use hegel::generators as gs;
    ///
    /// #[hegel::test]
    /// fn my_test(tc: hegel::TestCase) {
    ///     let n: u32 = tc.draw(gs::integers::<u32>());
    ///     tc.target(n as f64);
    /// }
    /// ```
    pub fn target(&self, score: f64) {
        self.target_labelled(score, "");
    }

    /// Record a targeting observation under an explicit label.
    ///
    /// The label distinguishes multiple simultaneous targeting goals.
    /// Use this directly when you want a specific label string;
    /// [`target`](Self::target) is the usual entry point and will be
    /// rewritten to call this with the source expression as the label
    /// inside a `#[hegel::test]` body.
    ///
    /// Has no effect during replays or if the test case has been aborted.
    pub fn target_labelled(&self, score: f64, label: impl Into<String>) {
        let label = label.into();
        let outcome = self.with_ctc(|ctc| ctc.target(score, &label));
        if let Err(rc) = outcome {
            raise_for_rc(rc);
        }
    }

    /// Record an event for the end-of-run statistics report.
    ///
    /// With statistics enabled
    /// ([`Settings::show_statistics`](crate::Settings::show_statistics), or
    /// the `HEGEL_STATISTICS` environment variable), the end of the run
    /// reports, per label, the fraction of generation-phase test cases in
    /// which the label was recorded at least once — a quick check that the
    /// interesting situations in a test actually occur. With statistics
    /// off, events cost almost nothing and report nothing.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use hegel::generators as gs;
    ///
    /// #[hegel::test]
    /// fn my_test(tc: hegel::TestCase) {
    ///     let xs: Vec<u8> = tc.draw(gs::vecs(gs::integers()));
    ///     if xs.is_empty() {
    ///         tc.event("empty input");
    ///     }
    /// }
    /// ```
    pub fn event(&self, label: impl AsRef<str>) {
        self.record_event(|ctc| ctc.event(label.as_ref()));
    }

    /// Record a numeric observation under `label` for the end-of-run
    /// statistics report.
    ///
    /// With statistics enabled
    /// ([`Settings::show_statistics`](crate::Settings::show_statistics), or
    /// the `HEGEL_STATISTICS` environment variable), the end of the run
    /// reports, per label, a summary of the observed distribution — count,
    /// min, median, mean, p90, max — over generation-phase test cases, so a test
    /// can check the sizes or shapes it actually exercises. Unlike
    /// [`target`](Self::target), a label may be observed any number of
    /// times per test case, and the observations do not steer generation.
    ///
    /// `value` must be finite.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use hegel::generators as gs;
    ///
    /// #[hegel::test]
    /// fn my_test(tc: hegel::TestCase) {
    ///     let xs: Vec<u8> = tc.draw(gs::vecs(gs::integers()));
    ///     tc.event_value("input length", xs.len() as f64);
    /// }
    /// ```
    pub fn event_value(&self, label: impl AsRef<str>, value: f64) {
        self.record_event(|ctc| ctc.event_value(label.as_ref(), value));
    }

    /// Shared body of [`event`](Self::event) and
    /// [`event_value`](Self::event_value).
    fn record_event(&self, record: impl FnOnce(&CTestCase) -> Result<(), hegel_c::hegel_result_t>) {
        if let Err(rc) = self.with_ctc(record) {
            raise_for_rc(rc);
        }
    }

    /// Run `body` in a loop that should run "logically infinitely" or until
    /// error. Roughly equivalent to a `loop` but with better interaction with
    /// the test runner: the engine decides how many iterations to run, so a
    /// failing loop shrinks to the fewest, and this loop never exits until
    /// the test case completes.
    ///
    /// Each iteration's output is indented under a `// Repetition #N` note.
    /// An iteration that fails an assumption is skipped and the loop goes
    /// on; any other panic fails the test case.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use hegel::generators as gs;
    ///
    /// #[hegel::test]
    /// fn my_test(tc: hegel::TestCase) {
    ///     let mut total: i32 = 0;
    ///     tc.repeat(|| {
    ///         let n: i32 = tc.draw(gs::integers().min_value(0).max_value(10));
    ///         total += n;
    ///         assert!(total >= 0);
    ///     });
    /// }
    /// ```
    pub fn repeat<F: FnMut()>(&self, mut body: F) -> ! {
        let repeat = self.draw_or_raise(|ctc| ctc.new_repeat());
        let mut iteration: u64 = 0;

        while self.draw_or_raise(|ctc| ctc.repeat_more(&repeat)) {
            iteration += 1;
            self.note(&format!("// Repetition #{}", iteration));

            let outer = self.enter_block(2);
            let result = catch_unwind(AssertUnwindSafe(&mut body));
            self.restore_handle(outer);

            match result {
                Ok(()) => {}
                Err(e) if e.downcast_ref::<AssumeFailed>().is_some() => {}
                Err(e)
                    if e.downcast_ref::<StopTest>().is_some()
                        || e.downcast_ref::<InvalidArgument>().is_some()
                        || e.downcast_ref::<InternalError>().is_some() =>
                {
                    resume_unwind(e);
                }
                Err(e) => {
                    self.draw_or_raise(|ctc| ctc.repeat_failed(&repeat));
                    resume_unwind(e);
                }
            }
        }

        raise_control(LoopDone);
    }

    /// An instance for an indented section of this one's output — a
    /// stateful rule or invariant body under its heading. It draws from the
    /// same choice stream through a block handle whose print region is
    /// nested in this instance's at the current position, every line of it
    /// `extra_indent` columns further in, and opens a fresh draw-naming
    /// scope.
    pub(crate) fn child(&self, extra_indent: usize) -> Self {
        let block = self.handle.borrow().block_handle(extra_indent as u64);
        TestCase {
            global: self.global.clone(),
            local: RefCell::new(TestCaseLocalData {
                span_depth: 0,
                printing_depth: 0,
            }),
            handle: RefCell::new(Arc::new(block)),
            printer: RefCell::new(None),
            draw_state: Arc::new(Mutex::new(DrawState::default())),
            step: self.step.clone(),
        }
    }

    /// A [`child`](Self::child) indented two columns to run one stateful
    /// step, `kind` `"rule"` or `"invariant"`. When the case is observed it
    /// also returns a guard timing the step until it is dropped, and a
    /// rule's `selection_seconds`, the time spent choosing it, is added to
    /// `generate:rule:<name>`, where its draws are timed too.
    pub(crate) fn step_child(
        &self,
        kind: &str,
        name: &str,
        selection_seconds: Option<f64>,
    ) -> (TestCase, Option<StepTimer>) {
        let mut child = self.child(2);
        let Some(observation) = &self.global.observation else {
            return (child, None);
        };
        let rule_key = selection_seconds.map(|seconds| {
            let key = format!("generate:rule:{name}");
            observation.lock().add_time(&key, seconds);
            key
        });
        let step = Arc::new(StepTiming {
            rule_key,
            draw_seconds: Mutex::new(0.0),
        });
        child.step = Some(Arc::clone(&step));
        let timer = StepTimer {
            observation: Arc::clone(observation),
            key: format!("execute:{kind}:{name}"),
            step,
            started: Instant::now(),
        };
        (child, Some(timer))
    }

    /// Switch this instance onto a block handle nested `indent` columns in
    /// from its current region, returning the handle to hand back to
    /// [`restore_handle`](Self::restore_handle) afterwards. Lines printed in
    /// between land in the block.
    fn enter_block(&self, indent: usize) -> Arc<CTestCase> {
        let block = Arc::new(self.handle.borrow().block_handle(indent as u64));
        self.restore_handle(block)
    }

    /// Make `handle` this instance's handle again, returning the one it
    /// replaces. The cached printer is dropped: it was onto the old region.
    fn restore_handle(&self, handle: Arc<CTestCase>) -> Arc<CTestCase> {
        *self.printer.borrow_mut() = None;
        std::mem::replace(&mut *self.handle.borrow_mut(), handle)
    }

    /// Run `f` with this instance's printer onto its own region of the
    /// family document, fetching the handle on first use. No lock is
    /// involved: the instance owns its region, concurrent clones each own
    /// theirs, and the engine assembles the regions by anchor position.
    fn with_printer<R>(&self, f: impl FnOnce(&mut PrettyPrinter) -> R) -> R {
        let mut printer = self.printer.borrow_mut();
        let printer = printer.get_or_insert_with(|| {
            PrettyPrinter::from_handle(self.with_ctc(|ctc| ctc.printer(PRINTER_MAX_WIDTH)))
        });
        f(printer)
    }

    /// Validate and count a draw name, returning the allocated display name
    /// when this draw should be recorded (`None` when not emitting).
    fn allocate_display_name(&self, name: &str, repeatable: bool) -> Option<String> {
        let emit = self.global.emit;

        self.with_draw_state(|draw_state| {
            match draw_state.named_draw_repeatable.get(name) {
                Some(&prev) if prev != repeatable => {
                    hegel_internal_error!(
                        "__draw_named: name {:?} used with inconsistent repeatable flag \
                         (was {}, now {})",
                        name,
                        prev,
                        repeatable
                    );
                }
                Some(_) => {}
                None => {
                    draw_state
                        .named_draw_repeatable
                        .insert(name.to_string(), repeatable);
                }
            }

            let current_count = match draw_state.named_draw_counts.get_mut(name) {
                Some(count) => {
                    *count += 1;
                    *count
                }
                None => {
                    draw_state.named_draw_counts.insert(name.to_string(), 1);
                    1
                }
            };

            if !repeatable && current_count > 1 {
                hegel_internal_error!(
                    "__draw_named: name {:?} used more than once but repeatable is false",
                    name
                );
            }

            if !emit {
                return None;
            }

            let display = if repeatable {
                let mut candidate = current_count;
                loop {
                    let name = format!("{}_{}", name, candidate);
                    if draw_state.allocated_display_names.insert(name.clone()) {
                        break name;
                    }
                    candidate += 1;
                }
            } else {
                let name = name.to_string();
                draw_state.allocated_display_names.insert(name.clone());
                name
            };
            Some(display)
        })
    }

    /// Run `f` with this instance's own libhegel handle.
    ///
    /// Each `TestCase` instance owns its handle, so there is no shared lock to
    /// take here: libhegel serialises a single handle against concurrent use
    /// itself (returning `HEGEL_E_CONCURRENT_USE`), and clones each carry their
    /// own handle and lock.
    pub(crate) fn with_ctc<R>(&self, f: impl FnOnce(&CTestCase) -> R) -> R {
        f(&self.handle.borrow())
    }

    /// The number of currently-open spans on this instance. Lets a generator
    /// that catches an unwind mid-draw (e.g. `recursive()` abandoning an
    /// oversized attempt) discard exactly the spans the unwound draw left
    /// open.
    pub(crate) fn open_span_depth(&self) -> usize {
        self.local.borrow().span_depth
    }

    /// Reset this instance's open-span count to `depth` after the engine has
    /// discarded the spans above it (e.g. `hegel_recursion_retry` closing an
    /// abandoned attempt's spans engine-side).
    pub(crate) fn reset_open_spans_to(&self, depth: usize) {
        let mut local = self.local.borrow_mut();
        hegel_internal_assert!(local.span_depth >= depth);
        local.span_depth = depth;
    }

    /// Open a span labelled `label` (see
    /// [`Generator::label`](crate::generators::Generator::label)) grouping
    /// the draws made until the matching [`stop_span`](Self::stop_span).
    /// Every draw already runs inside a span labelled with its generator's
    /// label, so a generator only needs this for spans it must close with
    /// `discard = true` (a rejected attempt, say).
    #[doc(hidden)]
    pub fn start_span(&self, label: u64) {
        self.local.borrow_mut().span_depth += 1;
        if let Err(rc) = self.with_ctc(|ctc| ctc.start_span(label)) {
            let mut local = self.local.borrow_mut();
            hegel_internal_assert!(local.span_depth > 0);
            local.span_depth -= 1;
            drop(local);
            raise_for_rc(rc);
        }
    }

    #[doc(hidden)]
    pub fn stop_span(&self, discard: bool) {
        {
            let mut local = self.local.borrow_mut();
            hegel_internal_assert!(local.span_depth > 0);
            local.span_depth -= 1;
        }
        if let Err(rc) = self.with_ctc(|ctc| ctc.stop_span(discard)) {
            raise_for_rc(rc);
        }
    }
}

impl TestCase {
    /// Run a draw against this instance's libhegel handle, raising the
    /// appropriate control-flow payload on failure.
    fn draw_or_raise<T>(
        &self,
        f: impl FnOnce(&CTestCase) -> Result<T, hegel_c::hegel_result_t>,
    ) -> T {
        self.with_ctc(f).unwrap_or_else(|rc| raise_for_rc(rc))
    }

    /// Draw an integer in `[min_value, max_value]` (both within `i64`).
    pub(crate) fn generate_integer_i64(&self, min_value: i64, max_value: i64) -> i64 {
        self.draw_or_raise(|ctc| ctc.generate_integer(min_value, max_value))
    }

    /// Draw an integer with bounds given as two's-complement little-endian
    /// byte encodings, returning the value's encoding sign-extended to 17
    /// bytes.
    pub(crate) fn generate_integer_le17(&self, min_value: &[u8], max_value: &[u8]) -> [u8; 17] {
        self.draw_or_raise(|ctc| ctc.generate_integer_big(min_value, max_value))
    }

    /// Draw a float according to the full libhegel spec.
    pub(crate) fn generate_float(
        &self,
        width: u32,
        min_value: f64,
        max_value: f64,
        allow_nan: bool,
        allow_infinity: bool,
        exclude_min: bool,
        exclude_max: bool,
        smallest_nonzero_magnitude: f64,
    ) -> f64 {
        self.draw_or_raise(|ctc| {
            ctc.generate_float(
                width,
                min_value,
                max_value,
                allow_nan,
                allow_infinity,
                exclude_min,
                exclude_max,
                smallest_nonzero_magnitude,
            )
        })
    }

    /// Draw a boolean that is `true` with probability `p`.
    pub(crate) fn generate_boolean(&self, p: f64) -> bool {
        self.draw_or_raise(|ctc| ctc.generate_boolean(p))
    }

    /// Draw a byte string with length in `[min_size, max_size]`.
    pub(crate) fn generate_bytes(&self, min_size: u64, max_size: u64) -> Vec<u8> {
        self.draw_or_raise(|ctc| ctc.generate_bytes(min_size, max_size))
    }

    /// Draw a string described by a prebuilt libhegel string generator.
    pub(crate) fn generate_string(&self, generator: &crate::ffi::StringGenerator) -> String {
        self.draw_or_raise(|ctc| ctc.generate_string(generator))
    }

    /// Draw a string of the grammar described by a prebuilt libhegel grammar.
    pub(crate) fn generate_grammar(&self, grammar: &crate::ffi::Grammar, max_size: u64) -> String {
        self.draw_or_raise(|ctc| ctc.generate_grammar(grammar, max_size))
    }

    /// Advance a grammar draw to the explicit terminal whose value is due
    /// next, or `None` once its string is complete.
    pub(crate) fn grammar_draw_next(&self, draw: &crate::ffi::GrammarDraw<'_>) -> Option<usize> {
        self.draw_or_raise(|ctc| ctc.grammar_draw_next(draw))
    }

    /// Draw a Gregorian calendar date in `[min, max]` on the weekdays and
    /// in the months `options` allows (every one for `None`).
    pub(crate) fn generate_date(
        &self,
        min: hegel_c::hegel_date_t,
        max: hegel_c::hegel_date_t,
        options: Option<&crate::ffi::DateOptions>,
    ) -> hegel_c::hegel_date_t {
        self.draw_or_raise(|ctc| ctc.generate_date(min, max, options))
    }

    /// Draw a time of day in `[min, max]` at the `hegel_precision_t`
    /// `precision`.
    pub(crate) fn generate_time(
        &self,
        min: hegel_c::hegel_time_t,
        max: hegel_c::hegel_time_t,
        precision: u32,
    ) -> hegel_c::hegel_time_t {
        self.draw_or_raise(|ctc| ctc.generate_time(min, max, precision))
    }

    /// Draw a naive datetime in `[min, max]` at the `hegel_precision_t`
    /// `precision`.
    pub(crate) fn generate_datetime(
        &self,
        min: hegel_c::hegel_datetime_t,
        max: hegel_c::hegel_datetime_t,
        precision: u32,
    ) -> hegel_c::hegel_datetime_t {
        self.draw_or_raise(|ctc| ctc.generate_datetime(min, max, precision))
    }

    /// Draw an instant in `[min, max]` at the `hegel_precision_t`
    /// `precision`.
    pub(crate) fn generate_timestamp(
        &self,
        min: hegel_c::hegel_timestamp_t,
        max: hegel_c::hegel_timestamp_t,
        precision: u32,
    ) -> hegel_c::hegel_timestamp_t {
        self.draw_or_raise(|ctc| ctc.generate_timestamp(min, max, precision))
    }

    /// Draw a UTC offset in `[min_seconds, max_seconds]` at the
    /// `hegel_offset_granularity_t` `granularity`, or the unknown offset
    /// when `allow_unknown`.
    pub(crate) fn generate_offset(
        &self,
        min_seconds: i32,
        max_seconds: i32,
        granularity: u32,
        allow_unknown: bool,
    ) -> hegel_c::hegel_offset_t {
        self.draw_or_raise(|ctc| {
            ctc.generate_offset(min_seconds, max_seconds, granularity, allow_unknown)
        })
    }

    /// Draw a duration in `[min, max]` at the `hegel_precision_t`
    /// `precision`.
    pub(crate) fn generate_duration(
        &self,
        min: hegel_c::hegel_duration_t,
        max: hegel_c::hegel_duration_t,
        precision: u32,
    ) -> hegel_c::hegel_duration_t {
        self.draw_or_raise(|ctc| ctc.generate_duration(min, max, precision))
    }

    /// Draw a calendar span within a prebuilt libhegel span spec.
    pub(crate) fn generate_span(&self, spec: &crate::ffi::SpanSpec) -> hegel_c::hegel_span_t {
        self.draw_or_raise(|ctc| ctc.generate_span(spec))
    }

    /// Draw a time zone name a prebuilt libhegel time zone spec allows.
    pub(crate) fn generate_timezone(&self, spec: &crate::ffi::TimeZoneSpec) -> String {
        self.draw_or_raise(|ctc| ctc.generate_timezone(spec))
    }

    /// Draw a zoned datetime in a zone `tz_spec` allows within
    /// `zoned_spec`'s bounds, with the zone's name.
    pub(crate) fn generate_zoned_datetime(
        &self,
        tz_spec: &crate::ffi::TimeZoneSpec,
        zoned_spec: &crate::ffi::ZonedSpec,
    ) -> (hegel_c::hegel_zoned_datetime_t, String) {
        self.draw_or_raise(|ctc| ctc.generate_zoned_datetime(tz_spec, zoned_spec))
    }

    /// Draw a zoned datetime within `zoned_spec`'s bounds in the zone
    /// `name` of `source`. `Err` carries the engine's diagnostic for a
    /// name the source does not know or fails to load.
    pub(crate) fn generate_zoned_datetime_for_zone(
        &self,
        source: &crate::ffi::ZoneSourceHandle,
        name: &str,
        zoned_spec: &crate::ffi::ZonedSpec,
    ) -> Result<hegel_c::hegel_zoned_datetime_t, String> {
        self.with_ctc(|ctc| ctc.generate_zoned_datetime_for_zone(source, name, zoned_spec))
            .map_err(|rc| match rc {
                hegel_c::hegel_result_t::HEGEL_E_INVALID_ARG => crate::ffi::last_error_string(),
                rc => raise_for_rc(rc),
            })
    }

    /// Draw a UUID's 16 big-endian bytes, optionally forcing the version.
    pub(crate) fn generate_uuid(&self, version: Option<u8>) -> [u8; 16] {
        self.draw_or_raise(|ctc| ctc.generate_uuid(version))
    }

    /// Draw an IPv4 address.
    pub(crate) fn generate_ipv4(&self) -> std::net::Ipv4Addr {
        self.draw_or_raise(|ctc| ctc.generate_ipv4())
    }

    /// Draw an IPv6 address.
    pub(crate) fn generate_ipv6(&self) -> std::net::Ipv6Addr {
        self.draw_or_raise(|ctc| ctc.generate_ipv6())
    }
}

/// Uses the backend to determine collection sizing.
///
/// The backend-side collection object is created lazily on the first call to
/// [`more()`](Collection::more).
pub struct Collection<'a> {
    tc: &'a TestCase,
    min_size: usize,
    max_size: Option<usize>,
    handle: Option<crate::ffi::CollectionHandle>,
    finished: bool,
}

impl<'a> Collection<'a> {
    /// Create a new backend-managed collection.
    pub fn new(tc: &'a TestCase, min_size: usize, max_size: Option<usize>) -> Self {
        Collection {
            tc,
            min_size,
            max_size,
            handle: None,
            finished: false,
        }
    }

    fn ensure_initialized(&mut self) {
        if self.handle.is_none() {
            let result = self.tc.with_ctc(|ctc| {
                ctc.new_collection(self.min_size as u64, self.max_size.map(|m| m as u64))
            });
            let handle = match result {
                Ok(handle) => handle,
                Err(rc) => raise_for_rc(rc), // nocov
            };
            self.handle = Some(handle);
        }
    }

    /// Ask the backend whether to produce another element.
    pub fn more(&mut self) -> bool {
        if self.finished {
            return false;
        }
        self.ensure_initialized();
        let handle = self.handle.as_ref().unwrap();
        let result = match self.tc.with_ctc(|ctc| ctc.collection_more(handle)) {
            Ok(b) => b,
            Err(rc) => {
                self.finished = true;
                raise_for_rc(rc);
            }
        };
        if !result {
            self.finished = true;
        }
        result
    }

    /// Reject the last element (don't count it towards the size budget).
    pub fn reject(&mut self, why: Option<&str>) {
        if self.finished {
            return;
        }
        self.ensure_initialized();
        let handle = self.handle.as_ref().unwrap();
        let _ = self.tc.with_ctc(|ctc| ctc.collection_reject(handle, why));
    }
}

#[cfg(test)]
#[path = "../tests/embedded/test_case_tests.rs"]
mod tests;

/// The conventional full ranges for the structured draws: years 1..=9999
/// (what Hypothesis's `dates()` spans) and the whole nanosecond-resolution
/// day.
pub(crate) mod full_ranges {
    use crate::ffi::sys as hegel_c;

    pub(crate) const MIN_DATE: hegel_c::hegel_date_t = hegel_c::hegel_date_t {
        year: 1,
        month: 1,
        day: 1,
    };
    pub(crate) const MAX_DATE: hegel_c::hegel_date_t = hegel_c::hegel_date_t {
        year: 9999,
        month: 12,
        day: 31,
    };
    pub(crate) const MIDNIGHT: hegel_c::hegel_time_t = hegel_c::hegel_time_t {
        hour: 0,
        minute: 0,
        second: 0,
        nanosecond: 0,
    };
    pub(crate) const LAST_NANOSECOND: hegel_c::hegel_time_t = hegel_c::hegel_time_t {
        hour: 23,
        minute: 59,
        second: 59,
        nanosecond: 999_999_999,
    };
    pub(crate) const MIN_DATETIME: hegel_c::hegel_datetime_t = hegel_c::hegel_datetime_t {
        date: MIN_DATE,
        time: MIDNIGHT,
    };
    pub(crate) const MAX_DATETIME: hegel_c::hegel_datetime_t = hegel_c::hegel_datetime_t {
        date: MAX_DATE,
        time: LAST_NANOSECOND,
    };
}
