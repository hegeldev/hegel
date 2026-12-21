use crate::test_case::TestCase;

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
    /// Generated test cases are too large: they routinely reach the limit
    /// on the number of choices a single test case may make. Suppressing
    /// this check also removes that limit, so a test case can run
    /// indefinitely; see [`Settings::suppress_health_check`].
    TestCasesTooLarge,
    /// The smallest natural input is very large.
    LargeInitialTestCase,
}

impl HealthCheck {
    /// Returns every health check, including any added in later versions of
    /// Hegel.
    ///
    /// Useful for suppressing all health checks at once:
    ///
    /// ```no_run
    /// use hegel::HealthCheck;
    ///
    /// #[hegel::test(suppress_health_check = HealthCheck::all())]
    /// fn my_test(tc: hegel::TestCase) {
    ///     // ...
    /// }
    /// ```
    pub fn all() -> Vec<HealthCheck> {
        vec![
            HealthCheck::FilterTooMuch,
            HealthCheck::TooSlow,
            HealthCheck::TestCasesTooLarge,
            HealthCheck::LargeInitialTestCase,
        ]
    }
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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

/// Controls how much output Hegel produces during test runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Verbosity {
    /// Suppress all output.
    Quiet,
    /// Default output level.
    Normal,
    /// Show more detail about the test run: every test case's drawn
    /// values and notes as it runs, and a one-line summary
    /// (`file:line:col: message`) after each failing one.
    Verbose,
    /// Show protocol-level debug information, and the full panic diagnostic
    /// after each failing test case.
    Debug,
}

/// How a run reacts when it detects nondeterministic test behavior — a test
/// whose structure or outcome changes when the same choices are replayed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum NondeterminismStrictness {
    /// Switch to nondeterministic handling silently: failures are confirmed
    /// by repeated replay before they are shrunk or persisted, and every
    /// report carries a caveat quoting the run's replay evidence. An
    /// unconfirmed failure still fails the run. The default.
    Quiet,
    /// Switch as under quiet, printing a one-line notice once per run.
    Warn,
    /// Abort the run with a flaky-test error, for suites that use determinism
    /// as a lint.
    Error,
}

/// Where a run writes its observability records, for
/// [`Settings::observability`]: a JSON Lines record of each observed test
/// case, in `YYYY-MM-DD_testcases.jsonl`, and the run statistics, in
/// `YYYY-MM-DD_info.jsonl`.
///
/// `Option<String>` converts into it: `None` is [`Observability::Disabled`]
/// and `Some(path)` is [`Observability::Path`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Observability {
    /// Write records to .hegel/observed under the working directory.
    Default,
    /// Write no records. This is the default.
    Disabled,
    /// Write records to this directory, created if it does not exist.
    ///
    /// The path is always a directory, even when it spells one of the
    /// `HEGEL_OBSERVABILITY` keywords: `Path("true")` writes to `./true`,
    /// and `Path("")` writes to the working directory. Such paths read back
    /// with a `./` prefix, so `Path("true")` becomes `Path("./true")`.
    Path(String),
}

impl Observability {
    /// The directory records are written to, or `None` when disabled.
    #[cfg(feature = "coverage")]
    pub(crate) fn dir(&self) -> Option<&str> {
        match self {
            Observability::Default => Some(".hegel/observed"),
            Observability::Disabled => None,
            Observability::Path(path) => Some(path),
        }
    }
}

impl From<Option<String>> for Observability {
    fn from(observability: Option<String>) -> Self {
        match observability {
            None => Observability::Disabled,
            Some(path) => Observability::Path(path),
        }
    }
}

/// Configuration for a Hegel test run.
///
/// Use builder methods to customize, then pass to [`Hegel::settings`] or
/// the `settings` parameter of `#[hegel::test]`.
///
/// # Profiles
///
/// The values a `Settings` starts from come from a named *profile*,
/// resolved by the engine. Two names are reserved: `base` is the immutable
/// base settings, and `default` is the default profile — the one in effect
/// when nothing names a profile, chosen by [`Settings::set_default_profile`],
/// `HEGEL_DEFAULT_PROFILE`, or the `default` entry in `hegel.toml`, else by
/// the environment (`workload` inside Antithesis, `ci` on a CI server,
/// `development` locally). [`Settings::new`] resolves `default`;
/// [`Settings::from_profile`] resolves a profile by name. Profiles are
/// modified and defined in a `hegel.toml` at the package or workspace root,
/// or registered with [`Settings::register_profile`].
///
/// The [`docs::settings`](crate::docs::settings) page covers the whole
/// system: every setting and the layers it can be set in, the shipped
/// profiles, inheritance, the `hegel.toml` format, and the programmatic
/// API.
#[derive(Debug, Clone)]
pub struct Settings {
    pub(crate) test_cases: u64,
    pub(crate) verbosity: Verbosity,
    pub(crate) nondeterminism_strictness: NondeterminismStrictness,
    pub(crate) seed: Option<u64>,
    pub(crate) derandomize: bool,
    pub(crate) database: Database,
    pub(crate) database_key: Option<String>,
    pub(crate) unbounded_choices: bool,
    pub(crate) suppress_health_check: Vec<HealthCheck>,
    pub(crate) phases: Vec<Phase>,
    pub(crate) observability_phases: Vec<Phase>,
    pub(crate) observability: Observability,
    pub(crate) report_multiple_failures: bool,
    pub(crate) stop_on_first_failure: bool,
    pub(crate) show_statistics: bool,
    pub(crate) print_blob: bool,
    pub(crate) backend: Backend,
}

impl Settings {
    /// Create settings from the `default` profile described in the
    /// [profiles](Settings#profiles) section, with the settings environment
    /// variables (`HEGEL_TEST_CASES`, `HEGEL_SEED`, …; see
    /// [`docs::settings`](crate::docs::settings)) applied over it. Panics
    /// when profile resolution fails: a default-profile setting names an
    /// unknown profile, a `hegel.toml` is malformed, or one of those
    /// variables holds a malformed value.
    pub fn new() -> Self {
        Self::from_resolution(crate::ffi::settings_from_profile(None))
    }

    /// Create settings from the named profile: reserved (`base`,
    /// `default`), shipped (`development`, `ci`, `workload`), defined in
    /// `hegel.toml`, or registered with [`Settings::register_profile`].
    /// Selecting a profile does not change what the default profile is, and
    /// the named profile still implicitly extends `default`, so it layers
    /// over the environment's profile — except `base`, which is always the
    /// plain base settings. The settings environment variables apply over
    /// the result as for [`Settings::new`]. Panics when the profile is
    /// unknown, a `hegel.toml` is malformed, or a variable holds a
    /// malformed value; [`Settings::try_from_profile`] reports the failure
    /// as an `Err` instead.
    pub fn from_profile(name: &str) -> Self {
        Self::from_resolution(Self::try_from_profile(name).map_err(|e| e.message))
    }

    /// [`Settings::from_profile`], reporting resolution failure as an `Err`
    /// carrying the engine's diagnostic instead of panicking.
    pub fn try_from_profile(name: &str) -> Result<Self, ProfileError> {
        crate::ffi::settings_from_profile(Some(name)).map_err(|message| ProfileError { message })
    }

    fn from_resolution(resolution: Result<Self, String>) -> Self {
        resolution.unwrap_or_else(|message| crate::test_case::invalid_argument!("{message}"))
    }

    /// Set the default profile for the whole process: the profile
    /// [`Settings::new`] resolves and profiles without `extends` layer
    /// over. Takes precedence over `HEGEL_DEFAULT_PROFILE` and the
    /// `default` entry in `hegel.toml`; the `--profile` flag of a
    /// `#[hegel::main]` binary calls this. The name is not required to
    /// exist yet. An empty name clears the process override.
    ///
    /// Like [`Settings::register_profile`] this is not retroactive, so it
    /// must run before the tests that should see it; under `cargo test`
    /// prefer the `default` entry in `hegel.toml`.
    ///
    /// Panics when `name` is not a valid profile name.
    pub fn set_default_profile(name: &str) {
        if let Err(message) = crate::ffi::set_default_profile(Some(name)) {
            crate::test_case::invalid_argument!("{message}");
        }
    }

    /// Register a complete snapshot of `settings` as the profile `name`,
    /// process-wide, replacing any earlier registration of the same name.
    /// Registering a shipped profile's name replaces that profile; a
    /// `hegel.toml` section for `name` still merges on top of the snapshot.
    ///
    /// Registration is not retroactive (settings values already created
    /// keep their fields), so it must run before the tests that use the
    /// profile. A `#[hegel::main]` binary or an embedding controls that
    /// ordering. Under `cargo test` there is no reliable pre-test hook, so
    /// prefer `hegel.toml` there.
    ///
    /// Panics when `name` is not a valid profile name (ASCII letters,
    /// digits, `-` and `_`) or is one of the reserved names `base` and
    /// `default`.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use hegel::Settings;
    ///
    /// Settings::register_profile("nightly", Settings::from_profile("ci").test_cases(10_000));
    /// ```
    pub fn register_profile(name: &str, settings: Settings) {
        if let Err(message) = crate::ffi::register_profile(name, &settings) {
            crate::test_case::invalid_argument!("{message}");
        }
    }

    /// Select the randomness backend (base value: [`Backend::Default`]; the
    /// shipped `workload` profile selects [`Backend::Urandom`]).
    pub fn backend(mut self, backend: Backend) -> Self {
        self.backend = backend;
        self
    }

    /// Set the number of test cases to run (default: 100).
    ///
    /// The `HEGEL_TEST_CASES` environment variable, when set and non-empty,
    /// changes the value a `Settings` starts from, so a whole suite can be
    /// scaled up (a nightly deep run) or down (a quick smoke pass) without
    /// editing source. A value set here, or via
    /// `#[hegel::test(test_cases = ...)]`, is compiled in and takes
    /// precedence over the variable.
    pub fn test_cases(mut self, n: u64) -> Self {
        self.test_cases = n;
        self
    }

    /// Set the verbosity level.
    pub fn verbosity(mut self, verbosity: Verbosity) -> Self {
        self.verbosity = verbosity;
        self
    }

    /// Set how the run reacts when it detects nondeterministic test behavior
    /// (default: [`NondeterminismStrictness::Quiet`]).
    ///
    /// The `HEGEL_NONDETERMINISM_STRICTNESS` environment variable, when set
    /// and non-empty, changes the value a `Settings` starts from, whatever
    /// the profile says: `quiet`, `warn` or `error`. A value set here takes
    /// precedence over it.
    pub fn nondeterminism_strictness(mut self, strictness: NondeterminismStrictness) -> Self {
        self.nondeterminism_strictness = strictness;
        self
    }

    /// Set a fixed seed for reproducibility, or `None` for random.
    ///
    /// A fixed seed takes precedence over [`derandomize`](Self::derandomize).
    ///
    /// The `HEGEL_SEED` environment variable, when set and non-empty,
    /// changes the seed a `Settings` starts from: an integer is the seed to
    /// use, and the literal value `none` clears one a profile set (matching
    /// the `--seed` CLI flag's vocabulary). A seed set here, or via
    /// `#[hegel::test(seed = ...)]`, takes precedence over the variable.
    pub fn seed(mut self, seed: Option<u64>) -> Self {
        self.seed = seed;
        self
    }

    /// When true, use a fixed seed derived from the test name. Enabled by
    /// the shipped `ci` profile. Has no effect when a fixed
    /// [`seed`](Self::seed) is set.
    ///
    /// The `HEGEL_DERANDOMIZE` environment variable, when set and
    /// non-empty, changes the value a `Settings` starts from, whatever the
    /// profile says: `true`, `1` or `yes` turns it on and `false`, `0` or
    /// `no` turns it off. A value set here takes precedence over it.
    pub fn derandomize(mut self, derandomize: bool) -> Self {
        self.derandomize = derandomize;
        self
    }

    /// Set where failing examples are stored: a [`Database`], or an
    /// `Option<String>` that is the database path, or `None` to disable it.
    /// [`Database::Default`] restores the default database after a profile
    /// disabled it or set a path.
    ///
    /// ```no_run
    /// use hegel::{Database, Settings};
    ///
    /// let off = Settings::new().database(None);
    /// let here = Settings::new().database(Some("target/hegel-db".to_string()));
    /// let default = Settings::from_profile("ci").database(Database::Default);
    /// ```
    ///
    /// The `HEGEL_DATABASE` environment variable, when set and non-empty,
    /// changes the database a `Settings` starts from: the literal value
    /// `disabled` turns the database off (matching the `--database` CLI
    /// flag's keyword), and any other value is used as the database path.
    /// A value set here takes precedence over it.
    pub fn database(mut self, database: impl Into<Database>) -> Self {
        self.database = database.into();
        self
    }

    /// Set the key the test's failing examples are stored under in the
    /// database. `#[hegel::test]`, `#[hegel::main]` and
    /// `#[hegel::standalone_function]` key each test by its module path and
    /// name, so a failure found by one run is replayed by the next; set a
    /// key here to keep a test's examples when it is renamed or moved, or
    /// to share them between tests. A run with no key (a [`Hegel`] built
    /// by hand without one) neither stores nor replays examples.
    ///
    /// The key is not part of a profile:
    /// [`register_profile`](Self::register_profile) does not store it, and
    /// a `Settings` resolved from a profile has none.
    pub fn database_key(mut self, key: impl Into<String>) -> Self {
        self.database_key = Some(key.into());
        self
    }

    /// Remove the limit on the number of choices a single test case may
    /// make (default: `false`). By default a test case may make 2^20
    /// (1,048,576) choices: every draw counts as at least one, as does each
    /// element of a collection, each step of a state machine, and each
    /// cloned [`TestCase`](crate::TestCase). A test case that reaches the
    /// limit is stopped and discarded, and enough such test cases fail the
    /// [`HealthCheck::TestCasesTooLarge`] health check. Suppressing that
    /// check removes the limit too.
    ///
    /// Lift the limit for a test case that is meant to run for a long time,
    /// such as a concurrent state machine driven for hours. The engine
    /// records every choice a test case makes, so an unlimited test case's
    /// memory grows with its length.
    ///
    /// ```no_run
    /// use hegel::TestCase;
    /// use hegel::generators as gs;
    ///
    /// #[hegel::test(test_cases = 1, unbounded_choices = true)]
    /// fn soak(tc: TestCase) {
    ///     for _ in 0..5_000_000 {
    ///         let _: u8 = tc.draw(gs::integers());
    ///     }
    /// }
    /// ```
    ///
    /// The `HEGEL_UNBOUNDED_CHOICES` environment variable, when set and
    /// non-empty, changes the value a `Settings` starts from, with the same
    /// vocabulary as `HEGEL_DERANDOMIZE`. A value set here takes precedence
    /// over it.
    pub fn unbounded_choices(mut self, unbounded_choices: bool) -> Self {
        self.unbounded_choices = unbounded_choices;
        self
    }

    /// Set which test lifecycle phases to run.
    ///
    /// Defaults to all phases: `[Phase::Explicit, Phase::Reuse, Phase::Generate, Phase::Target, Phase::Shrink]`.
    ///
    /// Example — skip shrinking (useful when you only need a witness, not a
    /// minimal counterexample):
    ///
    /// ```no_run
    /// use hegel::{Phase, Settings};
    ///
    /// let s = Settings::new().phases([Phase::Reuse, Phase::Generate]);
    /// ```
    pub fn phases(mut self, phases: impl IntoIterator<Item = Phase>) -> Self {
        self.phases = phases.into_iter().collect();
        self
    }

    /// Set which test lifecycle phases' test cases are recorded for
    /// observability.
    ///
    /// Defaults to `[Phase::Generate, Phase::Target]`. This only chooses which
    /// cases are recorded: a phase must also be enabled in [`Settings::phases`]
    /// to produce any cases, and nothing is recorded unless
    /// [`Settings::observability`] is on. [`Phase::Explicit`] has no effect here.
    ///
    /// A reproduced final failure is always recorded, as a separate case with
    /// no phase, whatever this setting says. Other replays and
    /// [`reproduce_failure`](Hegel::reproduce_failure) runs are never recorded.
    ///
    /// The `HEGEL_OBSERVABILITY_PHASES` environment variable sets the default
    /// as comma-separated phase names, like `HEGEL_PHASES`. A value set here
    /// takes precedence over it.
    ///
    /// Example: also record the shrinker's attempts:
    ///
    /// ```no_run
    /// use hegel::{Observability, Phase, Settings};
    ///
    /// let s = Settings::new()
    ///     .observability(Observability::Default)
    ///     .observability_phases([Phase::Generate, Phase::Target, Phase::Shrink]);
    /// ```
    pub fn observability_phases(mut self, phases: impl IntoIterator<Item = Phase>) -> Self {
        self.observability_phases = phases.into_iter().collect();
        self
    }

    /// Set where observability records are written: an [`Observability`], or
    /// an `Option<String>` that is the directory, or `None` to write none.
    /// Defaults to [`Observability::Disabled`].
    ///
    /// Which test cases are recorded is set by
    /// [`Settings::observability_phases`].
    ///
    /// ```no_run
    /// use hegel::{Observability, Settings};
    ///
    /// let default = Settings::new().observability(Observability::Default);
    /// let here = Settings::new().observability(Some("target/hegel-observed".to_string()));
    /// let off = Settings::new().observability(None);
    /// ```
    ///
    /// The `HEGEL_OBSERVABILITY` environment variable, when set and non-empty,
    /// changes the value a `Settings` starts from: `default`, `true` or `1` is
    /// [`Observability::Default`], `disabled`, `false` or `0` is
    /// [`Observability::Disabled`], and any other value is used as the
    /// directory. A value set here takes precedence over it.
    pub fn observability(mut self, observability: impl Into<Observability>) -> Self {
        self.observability = observability.into();
        self
    }

    /// Print a copy-pasteable `#[hegel::reproduce_failure("…")]` line for the
    /// counterexample when a test fails. Defaults to `true`: on CI, with the
    /// database disabled, the blob is the way to reproduce a failure locally.
    ///
    /// The reproduce blob is always *attached* to a failure that has one, and
    /// this setting only controls whether it is printed to the failure
    /// output. A failure without a blob — an unconfirmed nondeterministic
    /// failure reported caveat-only, or one reproduced from a blob replay —
    /// prints no reproducer line. Has effect only on the native backend.
    ///
    /// The `HEGEL_PRINT_BLOB` environment variable, when set and non-empty,
    /// changes the value a `Settings` starts from: `true`, `1` or `yes`
    /// turns it on and `false`, `0` or `no` turns it off, so the reproducer
    /// line can be turned on or off for one run without editing the test.
    /// A value set here takes precedence over it.
    pub fn print_blob(mut self, print_blob: bool) -> Self {
        self.print_blob = print_blob;
        self
    }

    /// Suppress one or more health checks so they do not cause test failure.
    ///
    /// Health checks detect common issues like excessive filtering or slow
    /// tests. Use this to suppress specific checks when they are expected.
    /// Replaces any previously configured suppressions, like [`Settings::phases`].
    ///
    /// Suppressing [`HealthCheck::TestCasesTooLarge`] also removes the limit
    /// on the number of choices a single test case may make, as
    /// [`Settings::unbounded_choices`] does.
    ///
    /// # Example
    ///
    /// ```no_run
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

    /// Returns `true` if the given phase is enabled in these settings.
    pub fn has_phase(&self, phase: Phase) -> bool {
        self.phases.contains(&phase)
    }

    /// Print event statistics at the end of the run (default: off): for
    /// each label recorded with [`TestCase::event`](crate::TestCase::event),
    /// the fraction of generation-phase test cases it occurred in, and for
    /// each label recorded with
    /// [`TestCase::event_value`](crate::TestCase::event_value), a summary of
    /// the observed distribution.
    ///
    /// The `HEGEL_STATISTICS` environment variable, when set to anything
    /// but `"0"` or the empty string, turns this on in the settings a
    /// `Settings` starts from, without editing source. A value set here
    /// takes precedence over it.
    pub fn show_statistics(mut self, show_statistics: bool) -> Self {
        self.show_statistics = show_statistics;
        self
    }

    /// The settings a `#[hegel::main]` binary runs with: one test case, with
    /// the `TooSlow` and `TestCasesTooLarge` health checks suppressed, since
    /// both measure how valid test cases accumulate over a run and a run of
    /// one has nothing to measure. Suppressing `TestCasesTooLarge` also
    /// removes the choice limit, which suits a binary's one test case: it is
    /// typically meant to run for a long time.
    pub(crate) fn for_single_test_case(mut self) -> Self {
        self.test_cases = 1;
        for check in [HealthCheck::TooSlow, HealthCheck::TestCasesTooLarge] {
            if !self.suppress_health_check.contains(&check) {
                self.suppress_health_check.push(check);
            }
        }
        self
    }

    /// Control whether multi-bug runs report every distinct failing example
    /// or collapse to just the first one.
    ///
    /// When `true`, each distinct origin Hegel finds is surfaced as its own
    /// diagnostic, and the final panic message reports the count of distinct
    /// failures.  When `false` (the default), Hegel collapses a multi-bug run
    /// to one example — several superficially-distinct failures often share a
    /// root cause, and the extra reports are just noise.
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
    /// the way: a database replay that reproduces a failure no longer skips
    /// generation, and every stored failure is replayed. Failing test cases
    /// then count against the budget like valid ones, so a test that fails
    /// on every input still ends.
    ///
    /// Every distinct failure found is persisted to the database either
    /// way. What is shrunk and reported follows
    /// [`Settings::report_multiple_failures`]: when that is `false` only
    /// the smallest failure found is shrunk and reported, and the rest are
    /// persisted as found.
    ///
    /// The `HEGEL_STOP_ON_FIRST_FAILURE` environment variable, when set and
    /// non-empty, changes the value a `Settings` starts from, with the same
    /// vocabulary as `HEGEL_DERANDOMIZE`. A value set here takes precedence
    /// over it.
    pub fn stop_on_first_failure(mut self, stop_on_first_failure: bool) -> Self {
        self.stop_on_first_failure = stop_on_first_failure;
        self
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self::new()
    }
}

/// Where a run stores failing examples, for [`Settings::database`].
///
/// `Option<String>` converts into it: `None` is [`Database::Disabled`] and
/// `Some(path)` is [`Database::Path`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Database {
    /// The default database, `.hegel/examples` under the working directory.
    Default,
    /// No database: failing examples are neither stored nor replayed.
    Disabled,
    /// A database rooted at this directory, created if it does not exist.
    Path(String),
}

impl From<Option<String>> for Database {
    fn from(database: Option<String>) -> Self {
        match database {
            None => Database::Disabled,
            Some(path) => Database::Path(path),
        }
    }
}

/// Why [`Settings::try_from_profile`] could not resolve a profile: the name
/// is unknown, or a `hegel.toml` is malformed. The `Display` impl carries
/// the engine's diagnostic.
#[derive(Debug, Clone)]
pub struct ProfileError {
    pub(crate) message: String,
}

impl std::fmt::Display for ProfileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ProfileError {}

#[doc(hidden)]
pub fn hegel<F>(test_fn: F)
where
    F: FnMut(TestCase),
{
    Hegel::new(test_fn).run();
}

/// Where a test is defined, as the `#[hegel::test]` and `#[hegel::main]`
/// macros record it: passed to the engine, which reports the test's verdict
/// against it when running under [Antithesis](https://antithesis.com/).
#[doc(hidden)]
pub struct TestLocation {
    pub function: String,
    pub file: String,
    pub class: String,
    pub begin_line: u32,
}

#[doc(hidden)]
pub struct Hegel<F> {
    test_fn: F,
    database_key: Option<String>,
    test_location: Option<TestLocation>,
    settings: Settings,
    reproduce_failures: Vec<String>,
    reproduce_attribute: Option<&'static str>,
    single_test_case: bool,
    explicit_run: Option<crate::ExplicitRun>,
}

impl<F> Hegel<F>
where
    F: FnMut(TestCase),
{
    /// Create a new test builder with default settings.
    pub fn new(test_fn: F) -> Self {
        Self {
            test_fn,
            database_key: None,
            settings: Settings::new(),
            test_location: None,
            reproduce_failures: Vec::new(),
            reproduce_attribute: None,
            single_test_case: false,
            explicit_run: None,
        }
    }

    /// Override the default settings.
    pub fn settings(mut self, settings: Settings) -> Self {
        self.settings = settings;
        self
    }

    #[doc(hidden)]
    pub fn __database_key(mut self, key: String) -> Self {
        self.database_key = Some(key);
        self
    }

    /// Run exactly one test case, the behavior of `#[hegel::main]` binaries.
    /// Applied in [`run`](Self::run) over whatever the settings say, so
    /// neither `test_cases` nor `HEGEL_TEST_CASES` (which only sets the
    /// value a [`Settings`] starts from) can undo it. Also suppresses
    /// [`HealthCheck::TooSlow`] and [`HealthCheck::TestCasesTooLarge`]: both
    /// judge how a run accumulates valid test cases, which is meaningless
    /// for a run of one.
    #[doc(hidden)]
    pub fn __single_test_case(mut self) -> Self {
        self.single_test_case = true;
        self
    }

    /// The attribute macro that built this run (`"#[hegel::test]"`,
    /// `"#[hegel::main]"` or `"#[hegel::standalone_function]"`), which a
    /// failure's reproducer line tells the user to put
    /// `#[hegel::reproduce_failure]` below. Without it, the line points at
    /// [`reproduce_failure`](Self::reproduce_failure) on this builder.
    #[doc(hidden)]
    pub fn __reproduce_attribute(mut self, attribute: &'static str) -> Self {
        self.reproduce_attribute = Some(attribute);
        self
    }

    #[doc(hidden)]
    pub fn test_location(mut self, location: TestLocation) -> Self {
        self.test_location = Some(location);
        self
    }

    /// The explicit phase the attribute macro has already run (see
    /// [`ExplicitRun`](crate::ExplicitRun)): the failures it collected under
    /// [`report_multiple_failures`](Settings::report_multiple_failures) are
    /// reported by [`run`](Self::run) together with the generated phases'.
    #[doc(hidden)]
    pub fn __explicit_run(mut self, run: crate::ExplicitRun) -> Self {
        self.explicit_run = Some(run);
        self
    }

    /// Replay a failing example from a base64 failure blob instead of
    /// generating fresh test cases.
    ///
    /// A failure blob encodes a counterexample: the choice sequence of a
    /// deterministic failure, or the counterexample graph of a
    /// nondeterministic one. A native failure prints one while
    /// [`print_blob`](Settings::print_blob) is true. When set,
    /// [`run`](Self::run) replays the blob — a deterministic blob up to four
    /// times, each attempt free to draw fresh values past the recorded
    /// choices, stopping at the first failure; a nondeterministic blob's
    /// graph until a replay fails, under a replay budget — bypassing
    /// generation and shrinking, so you can reproduce a CI failure locally.
    ///
    /// Calling this more than once replays every blob given, in order, and
    /// reports every failure they reproduce, as a run reports several
    /// distinct failures. Stacked `#[hegel::reproduce_failure]` attributes
    /// lower to repeated calls here. A blob that no longer reproduces its
    /// failure is not an error while another blob does; if none does, the
    /// run panics saying so.
    pub fn reproduce_failure(mut self, blob: impl Into<String>) -> Self {
        self.reproduce_failures.push(blob.into());
        self
    }

    /// Run the property-based tests.
    ///
    /// # Panics
    ///
    /// When a test case fails, this panics with the failing test's own panic
    /// payload, or, when [`report_multiple_failures`](Settings::report_multiple_failures)
    /// finds several distinct failures, with a message counting them.
    ///
    /// When the run errors instead of finding a failure, it panics with a
    /// `String` whose start names the kind of error, so a test (or
    /// `#[should_panic(expected = ...)]`) can tell them apart:
    ///
    /// - `FailedHealthCheck: <check>`: a health check failed, naming the
    ///   [`HealthCheck`] variant, for example
    ///   `FailedHealthCheck: FilterTooMuch`. Suppress it with
    ///   [`Settings::suppress_health_check`] if the behaviour is intended.
    /// - `Flaky`: under [`NondeterminismStrictness::Error`], the test
    ///   behaved nondeterministically: replaying the same input gave a
    ///   different outcome or drew different data.
    /// - `Unsatisfiable`: no valid test case could be generated, because
    ///   every input was rejected by [`TestCase::assume`](crate::TestCase::assume)
    ///   or a filter.
    /// - `RunError`: any other error the engine reports for the run.
    ///
    /// The rest of the message is the engine's explanation.
    ///
    /// A usage error that a test case hits while it runs, such as a
    /// generator built with invalid bounds, stops the run at once and
    /// panics with its own message alone, for example
    /// `Cannot have max_value < min_value`. A bug that Hegel detects in
    /// itself panics with a message starting `Internal error in hegel`.
    pub fn run(self) {
        crate::observability::imported_at();
        let mut settings = self.settings;
        if self.single_test_case {
            settings = settings.for_single_test_case();
        }
        if !self.reproduce_failures.is_empty() {
            crate::run_lifecycle::drive_blob_replay(
                self.test_fn,
                &settings,
                self.database_key.as_deref(),
                &self.reproduce_failures,
                self.test_location.as_ref(),
                self.reproduce_attribute,
            );
            return;
        }

        crate::run_lifecycle::drive(
            self.test_fn,
            &settings,
            self.database_key.as_deref(),
            self.test_location.as_ref(),
            self.reproduce_attribute,
            self.explicit_run
                .map(crate::ExplicitRun::into_failures)
                .unwrap_or_default(),
        );
    }
}

#[cfg(test)]
#[path = "../tests/embedded/runner_tests.rs"]
mod tests;
