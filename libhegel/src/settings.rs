use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// Health checks that can be suppressed during test execution.
///
/// Health checks detect common issues with test configuration that would
/// otherwise cause tests to run inefficiently or not at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum HealthCheck {
    /// Too many test cases are being filtered out via `assume()`.
    FilterTooMuch,
    /// Test execution is too slow.
    TooSlow,
    /// Generated test cases are too large. Suppressing this check also
    /// removes the per-test-case choice limit (see
    /// [`Settings::unbounded_choices`]).
    TestCasesTooLarge,
    /// The smallest natural input is very large.
    LargeInitialTestCase,
}

impl HealthCheck {
    /// Every health check, in the order `all` expands to.
    pub(crate) const ALL: [HealthCheck; 4] = [
        HealthCheck::FilterTooMuch,
        HealthCheck::TooSlow,
        HealthCheck::TestCasesTooLarge,
        HealthCheck::LargeInitialTestCase,
    ];

    /// The snake_case name vocabulary of the `suppress_health_check`
    /// profile key and the `HEGEL_SUPPRESS_HEALTH_CHECK` variable.
    pub(crate) fn parse(s: &str) -> Option<Self> {
        match s {
            "filter_too_much" => Some(Self::FilterTooMuch),
            "too_slow" => Some(Self::TooSlow),
            "test_cases_too_large" => Some(Self::TestCasesTooLarge),
            "large_initial_test_case" => Some(Self::LargeInitialTestCase),
            _ => None,
        }
    }
}

/// The health-check list vocabulary shared by the `suppress_health_check`
/// profile key, the `HEGEL_SUPPRESS_HEALTH_CHECK` variable and the
/// frontends' `--suppress-health-check` flags: the four snake_case check
/// names, or `all` as the only element. `what` names the source in the
/// error message.
pub(crate) fn parse_health_checks(items: &[&str], what: &str) -> Result<Vec<HealthCheck>, String> {
    if items.contains(&"all") {
        if items.len() != 1 {
            return Err(format!("\"all\" must be the only element of {what}"));
        }
        return Ok(HealthCheck::ALL.to_vec());
    }
    items
        .iter()
        .map(|item| {
            HealthCheck::parse(item).ok_or_else(|| {
                format!(
                    "{what} does not recognise {item:?}. \
                     Known names: all, filter_too_much, too_slow, \
                     test_cases_too_large, large_initial_test_case"
                )
            })
        })
        .collect()
}

/// Controls which phases of the test lifecycle are executed.
///
/// By default, all phases run. Use [`Settings::phases`] to restrict which
/// phases execute — for example, passing only `[Phase::Generate]` disables
/// shrinking, which is useful when you only need to find a counterexample
/// quickly and don't need the minimal one.
///
/// Corresponds to a subset of `hypothesis.Phase` (the `explain` phase is not
/// yet supported in hegel-rust).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Phase {
    /// Run explicit test cases added via `#[hegel::explicit_test_case]`.
    Explicit,
    /// Replay examples from the failure database.
    Reuse,
    /// Generate new random examples.
    Generate,
    /// Use targeting to guide generation toward interesting areas.
    Target,
    /// Shrink failing examples to a minimal counterexample.
    Shrink,
}

impl Phase {
    /// The name vocabulary of the `phases` and `observability_phases`
    /// profile keys and their variables.
    pub(crate) fn parse(s: &str) -> Option<Self> {
        [
            Self::Explicit,
            Self::Reuse,
            Self::Generate,
            Self::Target,
            Self::Shrink,
        ]
        .into_iter()
        .find(|phase| phase.name() == s)
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Explicit => "explicit",
            Self::Reuse => "reuse",
            Self::Generate => "generate",
            Self::Target => "target",
            Self::Shrink => "shrink",
        }
    }
}

/// The phase list vocabulary shared by the `phases` and
/// `observability_phases` profile keys and their variables. `what` names
/// the source in the error message.
pub(crate) fn parse_phases(items: &[&str], what: &str) -> Result<Vec<Phase>, String> {
    items
        .iter()
        .map(|item| {
            Phase::parse(item).ok_or_else(|| {
                format!(
                    "{what} does not recognise {item:?}. \
                     Known names: explicit, reuse, generate, target, shrink"
                )
            })
        })
        .collect()
}

/// Selects the source of randomness the engine draws from.
///
/// Mirrors Hypothesis's `backend` setting (specifically `backend="hypothesis"`
/// vs `backend="hypothesis-urandom"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Backend {
    /// The default: generate from a seeded pseudo-random generator. Runs are
    /// reproducible from [`Settings::seed`] and shrinking/replay work as usual.
    Default,
    /// Take fresh entropy from outside the process on every draw, instead
    /// of expanding a single PRNG seed.
    ///
    /// This exists for running under [Antithesis](https://antithesis.com/).
    /// Sourcing every choice from its fuzzer hands it control over the
    /// entire test case (rather than just the PRNG seed), so it can steer
    /// and reproduce generation directly. Inside Antithesis (detected from
    /// `ANTITHESIS_OUTPUT_DIR`) each draw asks the fuzzer through its
    /// instrumentation library, `fuzz_get_random` from
    /// `/usr/lib/libvoidstar.so`, the same function Antithesis's SDKs draw
    /// from; when that library cannot be loaded, and everywhere outside
    /// Antithesis, each draw reads `/dev/urandom` instead. The shipped
    /// `workload` settings profile selects this backend.
    ///
    /// The generation algorithm is otherwise unchanged — only the random
    /// source differs. On platforms without `/dev/urandom` (Windows) it falls
    /// back to an OS-seeded PRNG. You almost certainly don't want this backend
    /// unless you are running under Antithesis.
    Urandom,
}

impl Backend {
    /// The vocabulary of the `backend` profile key and the `HEGEL_BACKEND`
    /// variable: `default` or `urandom`.
    pub(crate) fn parse(s: &str) -> Option<Self> {
        match s {
            "default" => Some(Self::Default),
            "urandom" => Some(Self::Urandom),
            _ => None,
        }
    }
}

/// Where engine-emitted output (verbose / debug progress traces, warnings,
/// test-case output) is written.
///
/// The default is stderr. [`Output::callback`] redirects every line to a
/// caller-supplied sink instead — this is what backs the output callback the
/// C ABI's `hegel_run_start` / `hegel_test_case_from_blob` accept, letting
/// embeddings (e.g. a Go `testing.T`) capture engine output in-process — and
/// [`Output::none`] is no destination at all, which the engine can see and
/// produce nothing for. Lines are delivered without a trailing newline, on
/// the thread making the C ABI call that prints them, which need not be the
/// thread that created the sink, so the sink must be `Send + Sync`.
#[derive(Clone)]
pub struct Output {
    sink: Sink,
}

#[derive(Clone)]
enum Sink {
    Stderr,
    Callback(OutputSink),
    None,
}

/// A caller-supplied destination for engine output lines.
type OutputSink = alloc::sync::Arc<dyn Fn(&str) + Send + Sync>;

impl Output {
    /// The default destination: each line is written to stderr.
    pub fn stderr() -> Self {
        Output { sink: Sink::Stderr }
    }

    /// Deliver each line to `sink` instead of stderr.
    pub fn callback(sink: impl Fn(&str) + Send + Sync + 'static) -> Self {
        Output {
            sink: Sink::Callback(alloc::sync::Arc::new(sink)),
        }
    }

    /// No destination: nothing is written, and the engine produces no output
    /// that would only be thrown away.
    pub fn none() -> Self {
        Output { sink: Sink::None }
    }

    /// Whether lines written here go anywhere.
    pub(crate) fn has_destination(&self) -> bool {
        !matches!(self.sink, Sink::None)
    }

    /// Emit one line of output to this destination.
    pub(crate) fn line(&self, line: &str) {
        match &self.sink {
            Sink::Callback(sink) => sink(line),
            Sink::Stderr => crate::sys::stderr_line(line),
            Sink::None => {}
        }
    }
}

impl core::fmt::Debug for Output {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self.sink {
            Sink::Callback(_) => "Output(callback)",
            Sink::Stderr => "Output(stderr)",
            Sink::None => "Output(none)",
        })
    }
}

/// How much the engine says about a run through its output. The frontend
/// reads the level back for the output it produces itself (which test
/// cases it prints, how it reports a failure); the variants describe the
/// engine's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Verbosity {
    /// Nothing at all from the engine.
    Quiet,
    /// The run's notices only: the statistics report, a warning when
    /// shrinking ran out of time, the nondeterminism notice, and where a
    /// blob replay first diverged from its recording.
    Normal,
    /// As normal, plus a line as each phase starts and ends and one as each
    /// test case starts.
    Verbose,
    /// As verbose, plus the engine's own trace: the configuration loaded,
    /// the shrinker's progress and profile, and the replay and
    /// nondeterminism bookkeeping.
    Debug,
}

impl Verbosity {
    /// The vocabulary of the `verbosity` profile key and the
    /// `HEGEL_VERBOSITY` variable: `quiet`, `normal`, `verbose` or `debug`.
    pub(crate) fn parse(s: &str) -> Option<Self> {
        match s {
            "quiet" => Some(Self::Quiet),
            "normal" => Some(Self::Normal),
            "verbose" => Some(Self::Verbose),
            "debug" => Some(Self::Debug),
            _ => None,
        }
    }
}

/// How a run reacts when it detects nondeterministic test behavior — a test
/// whose structure or outcome changes when the same choices are replayed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NondeterminismStrictness {
    /// Switch to nondeterministic handling silently: failures are confirmed
    /// by repeated replay before they are reported or shrunk. The default.
    Quiet,
    /// Switch as under `Quiet`, printing a one-line notice once per run.
    Warn,
    /// Abort the run with a flaky-test / nondeterminism error, for suites
    /// that use determinism as a lint.
    Error,
}

impl NondeterminismStrictness {
    /// The vocabulary shared by the `nondeterminism_strictness` profile key
    /// and the `HEGEL_NONDETERMINISM_STRICTNESS` variable: `quiet`, `warn`
    /// or `error`.
    pub(crate) fn parse(s: &str) -> Option<Self> {
        match s {
            "quiet" => Some(Self::Quiet),
            "warn" => Some(Self::Warn),
            "error" => Some(Self::Error),
            _ => None,
        }
    }
}

/// Configuration for a Hegel test run.
///
/// Use builder methods to customize, then pass to [`Hegel::settings`] or
/// the `settings` parameter of `#[hegel::test]`.
///
/// [`Settings::new`] returns the library's base defaults. Environment
/// policy — the shipped `development`/`ci`/`workload` profiles,
/// `hegel.toml`, and default-profile selection — lives in the profile
/// system ([`crate::profiles`]); `hegel_settings_new` resolves the
/// `default` alias, so C-ABI callers get profile-aware defaults
/// automatically.
#[derive(Debug, Clone)]
pub struct Settings {
    pub(crate) test_cases: u64,
    pub(crate) verbosity: Verbosity,
    pub(crate) output: Output,
    pub(crate) seed: Option<u64>,
    pub(crate) derandomize: bool,
    pub(crate) database: Database,
    pub(crate) suppress_health_check: Vec<HealthCheck>,
    pub(crate) in_antithesis: bool,
    pub(crate) phases: Vec<Phase>,
    /// Where runs write observability records. See
    /// [`Settings::observability`].
    pub(crate) observability: Observability,
    /// The phases whose test cases are observed. See
    /// [`Settings::observability_phases`].
    pub(crate) observability_phases: Vec<Phase>,
    pub(crate) report_multiple_failures: bool,
    /// Whether the generation phase ends once a failure is found. See
    /// [`Settings::stop_on_first_failure`].
    pub(crate) stop_on_first_failure: bool,
    /// Print event statistics (`tc.event()` / `tc.event_value()`
    /// observations from the generation phase) at the end of the run.
    pub(crate) show_statistics: bool,
    /// Whether a failure should print a copy-pasteable reproduction line.
    /// The engine never reads this: the reproduce blob is always attached
    /// to the failure and printing it is the frontend's decision. The field
    /// exists so profiles can carry the choice and frontends can read it
    /// back through the C ABI.
    pub(crate) print_blob: bool,
    pub(crate) backend: Backend,
    /// The path of the `hegel.toml` these settings were resolved against,
    /// `None` when no config file was loaded. A diagnostic stamped by
    /// profile resolution and logged at run start under `Debug` verbosity,
    /// not a setting: no profile or builder touches it.
    pub(crate) config_path: Option<String>,
    /// Whether test cases may make any number of choices. See
    /// [`Settings::unbounded_choices`].
    pub(crate) unbounded_choices: bool,
    pub(crate) nondeterminism_strictness: NondeterminismStrictness,
    /// Test-only: start the run in nondeterministic handling instead of
    /// waiting for a detection flip, so tests exercise the ND machinery
    /// deterministically. Not reachable from any public API.
    pub(crate) nd_force: bool,
}

impl Settings {
    /// The library's base defaults. Antithesis detection is the one
    /// environment read: it stamps [`Settings::in_antithesis`], which only
    /// silences the nondeterminism notice and is not settings policy. For
    /// profile-aware construction use the profile system.
    pub fn new() -> Self {
        Self::base(crate::antithesis::antithesis_env_var_set())
    }

    /// The base defaults every profile resolution starts from, with
    /// `in_antithesis` stamped from the caller's detection.
    pub(crate) fn base(in_antithesis: bool) -> Self {
        Self {
            test_cases: 100,
            verbosity: Verbosity::Normal,
            output: Output::stderr(),
            seed: None,
            derandomize: false,
            database: BASE_DATABASE,
            suppress_health_check: Vec::new(),
            in_antithesis,
            phases: vec![
                Phase::Explicit,
                Phase::Reuse,
                Phase::Generate,
                Phase::Target,
                Phase::Shrink,
            ],
            observability: Observability::Disabled,
            observability_phases: vec![Phase::Generate, Phase::Target],
            report_multiple_failures: false,
            stop_on_first_failure: true,
            show_statistics: false,
            print_blob: true,
            backend: Backend::Default,
            config_path: None,
            unbounded_choices: false,
            nondeterminism_strictness: NondeterminismStrictness::Quiet,
            nd_force: false,
        }
    }

    /// Remove the limit on the number of choices a single test case may
    /// make. By default a test case may make
    /// [`BUFFER_SIZE`](crate::native::core::BUFFER_SIZE) (2^20) choices.
    ///
    /// A test case that reaches the limit is concluded as an overrun: the
    /// draw that would exceed it fails, the case is discarded, and enough
    /// overruns trip the [`HealthCheck::TestCasesTooLarge`] and
    /// [`HealthCheck::LargeInitialTestCase`] health checks. Suppressing
    /// `TestCasesTooLarge` removes the limit too. Either way a long-running
    /// test case — a concurrent state machine exercised for hours, say — can
    /// keep drawing indefinitely, at the cost of the memory to record every
    /// choice it makes.
    pub fn unbounded_choices(mut self, unbounded: bool) -> Self {
        self.unbounded_choices = unbounded;
        self
    }

    /// The effective per-test-case choice bound: `usize::MAX` when
    /// [`Settings::unbounded_choices`] is set or
    /// [`HealthCheck::TestCasesTooLarge`] is suppressed, and
    /// [`BUFFER_SIZE`](crate::native::core::BUFFER_SIZE) otherwise.
    pub(crate) fn choice_bound(&self) -> usize {
        if self.unbounded_choices || self.health_check_suppressed(HealthCheck::TestCasesTooLarge) {
            usize::MAX
        } else {
            crate::native::core::BUFFER_SIZE
        }
    }

    /// Select the randomness backend (default: [`Backend::Default`]; the
    /// shipped `workload` profile selects [`Backend::Urandom`]).
    pub fn backend(mut self, backend: Backend) -> Self {
        self.backend = backend;
        self
    }

    /// Whether `check` should be skipped because the resolved settings
    /// suppress it. The shipped `workload` profile suppresses every check.
    pub(crate) fn health_check_suppressed(&self, check: HealthCheck) -> bool {
        self.suppress_health_check.contains(&check)
    }

    /// Set the number of test cases to run (default: 100).
    pub fn test_cases(mut self, n: u64) -> Self {
        self.test_cases = n;
        self
    }

    /// Set the verbosity level.
    pub fn verbosity(mut self, verbosity: Verbosity) -> Self {
        self.verbosity = verbosity;
        self
    }

    /// Set how the run reacts when it detects nondeterministic test
    /// behavior. Defaults to [`NondeterminismStrictness::Quiet`].
    pub fn nondeterminism_strictness(mut self, strictness: NondeterminismStrictness) -> Self {
        self.nondeterminism_strictness = strictness;
        self
    }

    /// Set where engine-emitted output is written. Defaults to
    /// [`Output::stderr`].
    pub fn output(mut self, output: Output) -> Self {
        self.output = output;
        self
    }

    /// Set a fixed seed for reproducibility, or `None` for random.
    pub fn seed(mut self, seed: Option<u64>) -> Self {
        self.seed = seed;
        self
    }

    /// When true, use a fixed seed derived from the test name. Enabled by default in CI.
    pub fn derandomize(mut self, derandomize: bool) -> Self {
        self.derandomize = derandomize;
        self
    }

    /// Set the database path for storing failing examples, or `None` to disable.
    pub fn database(mut self, database: Option<String>) -> Self {
        self.database = match database {
            None => Database::Disabled,
            Some(path) => Database::Path(path),
        };
        self
    }

    /// Set which test lifecycle phases to run.
    ///
    /// Defaults to all phases: `[Phase::Explicit, Phase::Reuse, Phase::Generate, Phase::Target, Phase::Shrink]`.
    ///
    /// Example — skip shrinking (useful when you only need a witness, not a
    /// minimal counterexample):
    ///
    /// ```ignore
    /// use hegel::{Phase, Settings};
    ///
    /// let s = Settings::new().phases([Phase::Reuse, Phase::Generate]);
    /// ```
    pub fn phases(mut self, phases: impl IntoIterator<Item = Phase>) -> Self {
        self.phases = phases.into_iter().collect();
        self
    }

    /// Write a JSON record of each observed test case to
    /// `YYYY-MM-DD_testcases.jsonl`, and the run statistics to
    /// `YYYY-MM-DD_info.jsonl`, in [`Observability::Default`]'s
    /// `.hegel/observed/` or an [`Observability::Path`] directory. Off by
    /// default. Registered observability callbacks receive records either
    /// way.
    pub fn observability(mut self, observability: Observability) -> Self {
        self.observability = observability;
        self
    }

    /// Set which phases' test cases are observed. Defaults to
    /// `[Phase::Generate, Phase::Target]`. Replays are never observed,
    /// including the final replay of the minimal failing case and a
    /// reproduction from a failure blob. [`Phase::Explicit`] has no effect here.
    pub fn observability_phases(mut self, phases: impl IntoIterator<Item = Phase>) -> Self {
        self.observability_phases = phases.into_iter().collect();
        self
    }

    /// Suppress one or more health checks so they do not cause test failure.
    ///
    /// Health checks detect common issues like excessive filtering or slow
    /// tests. Use this to suppress specific checks when they are expected.
    /// Replaces any previously configured suppressions, like [`Settings::phases`].
    ///
    /// # Example
    ///
    /// ```ignore
    /// use hegel::{HealthCheck, Verbosity};
    /// use hegel::generators as gs;
    ///
    /// #[hegel::test(suppress_health_check = [HealthCheck::FilterTooMuch, HealthCheck::TooSlow])]
    /// fn my_test(tc: hegel::TestCase) {
    ///     let n: i32 = tc.draw(gs::integers());
    ///     tc.assume(n > 0);
    /// }
    /// ```
    pub fn suppress_health_check(mut self, checks: impl IntoIterator<Item = HealthCheck>) -> Self {
        self.suppress_health_check = checks.into_iter().collect();
        self
    }

    /// Control whether multi-bug runs report every distinct failing example
    /// or collapse to just the first one.
    ///
    /// When `true`, each distinct origin Hegel finds is surfaced as its own
    /// diagnostic, and the final report gives the count of distinct
    /// failures. When `false` (the default), Hegel collapses a multi-bug run
    /// to one example — several superficially-distinct failures often share
    /// a root cause, and the extra reports are just noise.
    ///
    /// Maps to Hypothesis's `report_multiple_bugs` setting.
    pub fn report_multiple_failures(mut self, report_multiple_failures: bool) -> Self {
        self.report_multiple_failures = report_multiple_failures;
        self
    }

    /// Control whether finding a failure ends the generation phase.
    ///
    /// When `true` (the default), Hegel stops generating once it has found
    /// a failure (after a short window to surface other distinct failures
    /// when [`Settings::report_multiple_failures`] is on) and moves on to
    /// shrinking and reporting it. When `false`, the run goes on to use its
    /// whole `test_cases` budget before reporting, whatever it finds along
    /// the way: a database replay that reproduces a failure no longer
    /// skips generation, and every stored failure is replayed.
    ///
    /// Every distinct failure found is persisted to the database either
    /// way. What is shrunk and reported follows
    /// [`Settings::report_multiple_failures`]: when that is `false` only
    /// the smallest failure found is shrunk and reported, and the rest are
    /// persisted as found.
    pub fn stop_on_first_failure(mut self, stop_on_first_failure: bool) -> Self {
        self.stop_on_first_failure = stop_on_first_failure;
        self
    }

    /// Whether a failure should print a copy-pasteable reproduction line for
    /// its counterexample (default: `false`). The reproduce blob is always
    /// attached to the failure; the engine never reads this field — it
    /// carries the printing choice for profiles and frontends.
    pub fn print_blob(mut self, print_blob: bool) -> Self {
        self.print_blob = print_blob;
        self
    }

    /// Print event statistics (`tc.event()` / `tc.event_value()`
    /// observations from the generation phase) on the run's output at the
    /// end of the run. Defaults to off.
    pub fn show_statistics(mut self, show_statistics: bool) -> Self {
        self.show_statistics = show_statistics;
        self
    }

    /// Apply the settings environment variables, read through `env`, over
    /// these settings: `HEGEL_TEST_CASES`, `HEGEL_DATABASE`,
    /// `HEGEL_STATISTICS`, `HEGEL_SEED`, `HEGEL_DERANDOMIZE`,
    /// `HEGEL_PRINT_BLOB`, `HEGEL_STOP_ON_FIRST_FAILURE`,
    /// `HEGEL_UNBOUNDED_CHOICES`, `HEGEL_REPORT_MULTIPLE_FAILURES`,
    /// `HEGEL_NONDETERMINISM_STRICTNESS`, `HEGEL_VERBOSITY`,
    /// `HEGEL_BACKEND`, `HEGEL_PHASES`, `HEGEL_SUPPRESS_HEALTH_CHECK`,
    /// `HEGEL_OBSERVABILITY` and `HEGEL_OBSERVABILITY_PHASES`.
    /// Each takes its `hegel.toml` key's vocabulary, with the two lists
    /// given as comma-separated names or `none` for the empty list. Profile
    /// resolution calls this last, so the
    /// variables win over every profile and `hegel.toml`, while a setter
    /// called on the resulting handle still wins over them. An unset or
    /// empty variable leaves its setting alone; a malformed one is an
    /// error whose message names the variable.
    pub(crate) fn with_env_overrides_from(
        mut self,
        env: impl Fn(&str) -> Option<String>,
    ) -> Result<Self, String> {
        if let Some(value) = env_value(&env, "HEGEL_TEST_CASES") {
            match value.parse::<u64>() {
                Ok(n) if n > 0 => self.test_cases = n,
                _ => {
                    return Err(format!(
                        "HEGEL_TEST_CASES must be a positive integer, got {value:?}"
                    ));
                }
            }
        }
        if let Some(value) = env_value(&env, "HEGEL_DATABASE") {
            self.database = if value == "disabled" {
                Database::Disabled
            } else {
                Database::Path(value)
            };
        }
        if let Some(value) = env_value(&env, "HEGEL_STATISTICS") {
            if value != "0" {
                self.show_statistics = true;
            }
        }
        if let Some(value) = env_value(&env, "HEGEL_SEED") {
            self.seed = if value == "none" {
                None
            } else {
                match value.parse::<u64>() {
                    Ok(n) => Some(n),
                    Err(_) => {
                        return Err(format!(
                            "HEGEL_SEED must be an integer or 'none', got {value:?}"
                        ));
                    }
                }
            };
        }
        if let Some(b) = env_bool(&env, "HEGEL_DERANDOMIZE")? {
            self.derandomize = b;
        }
        if let Some(b) = env_bool(&env, "HEGEL_PRINT_BLOB")? {
            self.print_blob = b;
        }
        if let Some(b) = env_bool(&env, "HEGEL_STOP_ON_FIRST_FAILURE")? {
            self.stop_on_first_failure = b;
        }
        if let Some(b) = env_bool(&env, "HEGEL_UNBOUNDED_CHOICES")? {
            self.unbounded_choices = b;
        }
        if let Some(value) = env_value(&env, "HEGEL_OBSERVABILITY") {
            self.observability = Observability::parse(&value);
        }
        if let Some(b) = env_bool(&env, "HEGEL_REPORT_MULTIPLE_FAILURES")? {
            self.report_multiple_failures = b;
        }
        if let Some(value) = env_value(&env, "HEGEL_NONDETERMINISM_STRICTNESS") {
            self.nondeterminism_strictness = match NondeterminismStrictness::parse(&value) {
                Some(s) => s,
                None => {
                    return Err(format!(
                        "HEGEL_NONDETERMINISM_STRICTNESS must be quiet, warn or error, got {value:?}"
                    ));
                }
            };
        }
        if let Some(value) = env_value(&env, "HEGEL_VERBOSITY") {
            self.verbosity = match Verbosity::parse(&value) {
                Some(v) => v,
                None => {
                    return Err(format!(
                        "HEGEL_VERBOSITY must be quiet, normal, verbose or debug, got {value:?}"
                    ));
                }
            };
        }
        if let Some(value) = env_value(&env, "HEGEL_BACKEND") {
            self.backend = match Backend::parse(&value) {
                Some(b) => b,
                None => {
                    return Err(format!(
                        "HEGEL_BACKEND must be default or urandom, got {value:?}"
                    ));
                }
            };
        }
        if let Some(items) = env_list(&env, "HEGEL_PHASES") {
            let items: Vec<&str> = items.iter().map(String::as_str).collect();
            self.phases = parse_phases(&items, "HEGEL_PHASES")?;
        }
        if let Some(items) = env_list(&env, "HEGEL_SUPPRESS_HEALTH_CHECK") {
            let items: Vec<&str> = items.iter().map(String::as_str).collect();
            self.suppress_health_check =
                parse_health_checks(&items, "HEGEL_SUPPRESS_HEALTH_CHECK")?;
        }
        if let Some(items) = env_list(&env, "HEGEL_OBSERVABILITY_PHASES") {
            let items: Vec<&str> = items.iter().map(String::as_str).collect();
            self.observability_phases = parse_phases(&items, "HEGEL_OBSERVABILITY_PHASES")?;
        }
        Ok(self)
    }
}

/// The value of `key` in `env`, unless it is unset or empty: an empty
/// settings variable counts as unset.
fn env_value(env: impl Fn(&str) -> Option<String>, key: &str) -> Option<String> {
    env(key).filter(|value| !value.is_empty())
}

/// The list-valued settings variable `key`: `None` when unset or empty, the
/// empty list for `none`, and otherwise its comma-separated elements with
/// the whitespace around each trimmed.
fn env_list(env: impl Fn(&str) -> Option<String>, key: &str) -> Option<Vec<String>> {
    let value = env_value(env, key)?;
    if value == "none" {
        return Some(Vec::new());
    }
    Some(value.split(',').map(|item| item.trim().into()).collect())
}

/// The boolean vocabulary of the settings environment variables and the
/// `#[hegel::main]` flags: `true`, `1`, `yes` and `false`, `0`, `no`.
pub(crate) fn parse_bool(s: &str) -> Option<bool> {
    match s {
        "true" | "1" | "yes" => Some(true),
        "false" | "0" | "no" => Some(false),
        _ => None,
    }
}

/// The boolean settings variable `key`: `None` when unset or empty, an
/// error naming the variable when it is outside [`parse_bool`]'s
/// vocabulary.
fn env_bool(env: impl Fn(&str) -> Option<String>, key: &str) -> Result<Option<bool>, String> {
    match env_value(env, key) {
        None => Ok(None),
        Some(value) => match parse_bool(&value) {
            Some(b) => Ok(Some(b)),
            None => Err(format!("{key} must be true or false, got {value:?}")),
        },
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self::new()
    }
}

/// Where a run writes observability records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Observability {
    /// Write no files.
    Disabled,
    /// Write to `.hegel/observed/`.
    Default,
    /// Write to this directory.
    Path(String),
}

impl Observability {
    /// The `observability` vocabulary, the `database` one with the default
    /// flipped: `disabled` (or `false` or `0`) for no files, `default` (or
    /// `true` or `1`) for `.hegel/observed/`, or any other string as the
    /// directory.
    pub(crate) fn parse(s: &str) -> Self {
        match s {
            "disabled" | "false" | "0" => Self::Disabled,
            "default" | "true" | "1" => Self::Default,
            path => Self::Path(path.into()),
        }
    }

    /// The directory to write to, or `None` when disabled.
    pub(crate) fn dir(&self) -> Option<&str> {
        match self {
            Self::Disabled => None,
            Self::Default => Some(".hegel/observed"),
            Self::Path(path) => Some(path),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Database {
    Unset,
    Disabled,
    Path(String),
}

/// The database in the base settings: the default disk database, except on
/// WebAssembly, which has no filesystem to keep one in.
const BASE_DATABASE: Database = if cfg!(target_family = "wasm") {
    Database::Disabled
} else {
    Database::Unset
};

pub(crate) fn is_in_ci_from(env: impl Fn(&str) -> Option<String>) -> bool {
    const CI_VARS: &[(&str, Option<&str>)] = &[
        ("CI", None),
        ("TF_BUILD", Some("true")),
        ("BUILDKITE", Some("true")),
        ("CIRCLECI", Some("true")),
        ("CIRRUS_CI", Some("true")),
        ("CODEBUILD_BUILD_ID", None),
        ("GITHUB_ACTIONS", Some("true")),
        ("GITLAB_CI", None),
        ("HEROKU_TEST_RUN_ID", None),
        ("TEAMCITY_VERSION", None),
        ("bamboo.buildKey", None),
    ];

    CI_VARS.iter().any(|(key, value)| match value {
        None => env(key).is_some(),
        Some(expected) => env(key).as_deref() == Some(expected),
    })
}

#[cfg(test)]
#[path = "../tests/embedded/settings_tests.rs"]
mod tests;
