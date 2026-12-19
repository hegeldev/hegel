# Java frontend

Hegel for Java: the `dev.hegel:hegel`, `dev.hegel:hegel-jna`,
`dev.hegel:hegel-lowlevel` and `dev.hegel:hegel-natives` artifacts on Maven Central. The bindings drive
libhegel, the engine in `../../libhegel`, in-process through its C ABI
(`../../libhegel/include/hegel.h`). Two published frontend artifacts share one
API and one source tree: `dev.hegel:hegel` binds over the Java Foreign Function
& Memory API (FFM, `java.lang.foreign`, Java 22+) and `dev.hegel:hegel-jna`
binds over JNA (Java 17+). Users depend on exactly one. Both depend on a third,
deliberately minimal artifact, `dev.hegel:hegel-lowlevel` (Java 17+): the
binding contract (`Libhegel`, `Abi`, `LibhegelBackend`, `LibraryLoader`) for
people writing their own binding or a from-scratch frontend. It carries no
generators, runner, or printing. Repo-wide conventions are in the root
`AGENTS.md`.

## Commands

```bash
just java::build-libhegel   # cargo-build the engine (release) into the workspace's target/
just java::check-test       # mvn verify: the whole reactor with the 100% coverage gate (JDK 22+)
just java::check-test-jna   # mvn -pl hegel-jna -am verify: what works on JDK 17+ (CI runs 17 and 21)
just java::test             # mvn test, no coverage gate
just java::test-only RunnerTest#happyPathMarksValidAndFreesEverything   # one class or method
just java::check-lint       # spotless (palantir-java-format) check
just java::format           # spotless apply
just java::check-docs       # javadoc with doclint (needs no engine build)
just java::check            # lint + docs + test — what CI runs, less the JNA and other-OS jobs
```

- The test recipes build libhegel first (incremental, so cheap once built).
  Plain `mvn test -Dtest=RunnerTest` works from this directory after
  `just java::build-libhegel`; always run Maven from here, since
  `${maven.multiModuleProjectDirectory}` must be this directory for the
  shared source tree and `.mvn/jvm.config` to be found.
- Building the full reactor needs JDK 22+ (the FFM module);
  `maven.compiler.release` is 22 for `hegel` and 17 for `hegel-lowlevel`,
  `hegel-jna` and the shared tree, so keep shared and lowlevel code
  Java-17-clean. palantir-java-format needs the javac internals
  `.mvn/jvm.config` exports, and does not run on JDK 26 or later, so
  `just java::format` / `check-format` go through `scripts/spotless.py`,
  which runs Spotless on the default JDK when it is 17–25 and otherwise on
  the newest installed one that is (`HEGEL_FORMAT_JAVA_HOME` picks one).
- `scripts/engine.py` is the one place that knows where the engine is
  (`target/release/libhegel_c.{dylib,so}` or `hegel_c.dll` under the
  workspace's `target/` or `CARGO_TARGET_DIR`; `HEGEL_LIBHEGEL_PATH` overrides
  it) and what its version is (`libhegel/Cargo.toml`).

## Engine distribution

The `dev.hegel:hegel-natives` jar bundles the libhegel shared library for every
supported platform as the classpath resources
`native/<os>-<arch>/libhegel.<ext>`, and holds nothing else. Both frontend
artifacts depend on it, so the libraries are published once per release
instead of once per binding (they are nearly all of a release's bytes, and
Maven Central limits how many an organization publishes in a month).
`LibraryLoader` unpacks the host's to a per-user cache at runtime (falling back
to a temp dir), after `$HEGEL_LIBHEGEL_PATH` and the OS's shared-library search
path. The bundled native is the only way end users get the engine; nothing is
downloaded at runtime. Maven Central wants a sources and a javadoc jar of
every jar artifact, so the `release` profile gives `hegel-natives` two that
hold only `hegel-natives/src/placeholder/README.txt`.

Maven stages those resources in the `hegel-natives` module's
`generate-resources` phase by running `scripts/engine.py stage`
(exec-maven-plugin, parent `pom.xml`):

- `-Dhegel.natives.source=local` (the default) stages the in-tree build for the
  host alone, so development, the tests and a local `mvn package` use the
  engine of the checkout through the same bundled-resource path a user gets.
- `-Dhegel.natives.source=release` (what the `release` profile selects) stages
  every platform's library from the GitHub release of the libhegel version in
  `libhegel/Cargo.toml` (tag `libhegel/<version>`), each verified against its
  `.sha256` sidecar and cached under `native/` here (gitignored). It fails the
  build rather than producing a jar without an engine.
- `-Dhegel.natives.skip=true` skips the staging (javadoc needs no engine).

`hegel-lowlevel` bundles nothing either; its build instead generates
`dev.hegel.lowlevel.BuildInfo` (`scripts/engine.py build-info`, into
`target/generated-sources/engine`) from `libhegel/Cargo.toml`, so
`BuildInfo.ENGINE_VERSION`, which `Engine` compares the loaded library's
`hegel_version` against to warn about a mismatched `$HEGEL_LIBHEGEL_PATH`, is
always the engine the bindings were built with. There is no engine version pin
to keep in step in this directory.

## Layout

Multi-module Maven build (`dev.hegel:hegel-parent`, not itself useful to
consumers):

- `hegel-lowlevel/` — a normal Maven module, package `dev.hegel.lowlevel`: the
  public `Libhegel` interface (one method per bound `hegel_*` function; raw
  `long` handles and return codes), `Abi` constants, `LibhegelException`, the
  `LibhegelBackend` SPI and `LibraryLoader`. Tests are fake-only
  (`LibraryLoaderTest`, `LibhegelLoadTest` with a `StubBackend` service
  provider on the test classpath); surefire sets `HEGEL_LIBHEGEL_PATH` to a
  dummy file so `Libhegel.load()` resolves without a bundled native.
- `shared/` — **not a Maven module**: the backend-neutral frontend source tree
  (`src/main/java`, `src/test/java`) compiled into *both* frontend jars via
  build-helper-maven-plugin `add-source`/`add-test-source`. Everything except
  the concrete binding lives here, including `FakeLibhegel` and the whole
  behaviour suite, which therefore runs against both backends.
- `hegel/` — the FFM artifact: `FfmLibhegel` + `FfmBackend` (main),
  `FfmLibhegelTest` + `FfmCoverageTest` (test), and the JPMS
  `module-consumer` invoker IT under `src/it`.
- `hegel-jna/` — the JNA artifact: `JnaLibhegel` + `JnaBackend` (main),
  `JnaLibhegelTest`.

Each frontend jar registers its backend in
`META-INF/services/dev.hegel.lowlevel.LibhegelBackend`; the shared `Engine`
calls `Libhegel.load(path)`, which finds it via `ServiceLoader` (automatic
modules may use any service, so this also works on the module path — the IT
proves it). The bindings throw `HegelException`, which extends
`dev.hegel.lowlevel.LibhegelException`; the runner aborts on the parent type so
third-party bindings behave the same. IDE caveat: IntelliJ attaches a shared
source root to only one module at a time (duplicate content roots are
unsupported); the Maven CLI is authoritative.

## Architecture

Data crosses the FFI boundary through libhegel's **typed draw functions**
(`hegel_generate_integer`, `hegel_generate_float`, `hegel_generate_string`
through opaque `hegel_string_generator_t` handles, structured
date/time/datetime/timestamp/offset/duration/uuid/ip draws, time zone names,
zoned datetimes and calendar spans through opaque `hegel_date_options_t`,
`hegel_timezone_spec_t`, `hegel_zoned_spec_t` and `hegel_span_spec_t`
handles, `hegel_generate_integer_big` for `BigInteger`s past `long`, …).
Every fallible call takes a per-thread `hegel_context_t*` first argument and
returns a `hegel_result_t`; results come back through out-parameters, and
every handle is caller-owned and explicitly freed.

Layers live in `dev.hegel`; the concrete generator implementations are in the
`dev.hegel.generators` subpackage (one class per generator: `IntegerGenerator`,
`TextGenerator`, `ListGenerator`, `RegexGenerator`, `EmailGenerator`,
`Derive`/`RecordGenerator`, etc.), with the date and time generators and
their enums in `dev.hegel.generators.temporal` (`DateGenerator`,
`DateTimeGenerator`, `ZonedDateTimeGenerator`, `ZoneGenerator`,
`OffsetGenerator`, `SpanGenerator`, `OffsetGranularity`, `Ambiguous`, ...),
named after the factories of the static nested class `Generators.Temporals`
(`dates`, `times`, `datetimes`, `zonedDatetimes`, `instants`, `offsets`,
`zones`, `durations`, `spans`, `tzdbVersion`), the vocabulary every frontend
shares. Options that admit a class of values take the `allow` prefix
(`allowLinks`, `allowLegacy`, like the float generators' `allowNan`). The deprecated top-level `Generators.dates()`, `times()`,
`datetimes()`, `zoneOffsets()`, `zoneIds()` and `durations()` and
`DateTimeGenerator.timezones(...)` are released names kept as delegating
aliases. The public
`Generator`/`TestCase`/`Generators`/`Hegel`/`Stateful` surface stays in
`dev.hegel`.

- **FFI binding** — `dev.hegel.lowlevel.Libhegel` (a public, fakeable,
  backend-neutral interface: opaque handles cross as raw `long` addresses, 0 =
  NULL, so it never mentions any FFI library's types) with one implementation
  per frontend artifact: `FfmLibhegel` (FFM, in `hegel/`) and `JnaLibhegel`
  (JNA, in `hegel-jna/`), each registered as a `LibhegelBackend` service
  provider. `LibraryLoader` (lowlevel) resolves the library (override / OS
  library path / jar-bundled native unpacked to a cache — the natives live in
  the frontend jar, found through the classpath); `Engine` (shared) is the
  process-wide lazy holder of the loaded shared object (with a test hook) — it
  caches only the immutable, thread-safe library, never per-test state. Both
  bindings keep one libhegel error context per thread (read back by
  `lastErrorMessage()`, created on the thread's first call and freed by
  `releaseThreadContext()`, which each concurrent stateful worker calls before
  it exits, or otherwise by a `Cleaner` once the thread has been collected, so
  a user thread drawing through `TestCase.clone` never leaks one), pass
  date/time/datetime/timestamp/duration structs by value (a `Duration`'s
  floored seconds and `[0, 1e9)` nanoseconds are converted to and from the
  engine's same-sign pair) and read the `hegel_zoned_datetime_t`,
  `hegel_timezone_info_t`, `hegel_timezone_offset_t` and
  `hegel_timezone_resolution_t` structs into the `Libhegel` records of those
  names, write `Libhegel.ZoneData` into `hegel_zone_data_t`, pass every
  string as the engine's `hegel_string_t` (`{const char *data; size_t len}`:
  by value for a required string, by nullable pointer where absent is
  meaningful, as a contiguous struct array for name lists; a Java `null`
  crosses as `{NULL, 0}` by value and as NULL by pointer, and strings may
  contain NUL) and read strings back the same way (`readString`/`readStringPtr`
  in FFM, `readString`/`readStringAt` in JNA; `hegel_context_last_error`
  returns the struct by value, so the FFM downcall takes an arena as its
  allocator), copy engine-allocated string/bytes buffers out and free them
  (`hegel_owned_string_free`, `hegel_generate_bytes_result_free`), and bridge
  the per-run output callback (`hegel_output_callback_t`) to a
  `Consumer<String>` — an FFM upcall stub whose arena lives until `runFree`, or
  a JNA `Callback` strongly referenced until `runFree`; a
  `hegel_test_case_from_blob` callback is kept the same way until that handle's
  `testCaseFree`, since the engine prints the replay's output when the test
  case completes. A `null` consumer crosses as a NULL callback, which the
  engine takes as no destination (it prints nothing and renders as at normal
  verbosity); `Reporter.silent()` maps to it. `Libhegel.STDERR` crosses as
  libhegel's `hegel_output_stderr` (FFM looks the symbol up; JNA gets it from
  `hegel_output_stderr_callback`, and a native-born `Callback` passes back as
  the original pointer). In the JNA binding, C
  `bool` crosses as `byte` (JNA's default boolean mapping is a 32-bit int) and
  `size_t` as `long` (the bundled natives are all 64-bit). `Abi` (lowlevel)
  holds the C constants; `Label` (shared) holds the frontend's span labels —
  opaque `u64`s the engine computes (`Label.of` is `hegel_label_from_name`,
  `Label.combine` is `hegel_label_combine`, both through `Engine.real()` so a
  test's fake binding never changes them; the `Label.*` constants are literal
  values, checked against `Label.of` by `LabelTest`, so that nothing touches
  the engine during class initialisation and a missing engine fails the run,
  not the first generator). Every generator has a `label()`:
  leaves use the other frontends' `hegel.<kind>` names (`hegel.integers`,
  `hegel.text`, ...), and a composite combines its kind (`hegel.lists`,
  `hegel.optional`, ...) with its components' labels, computed once per
  instance (`CachedLabel`) and used for the span it draws in. Filter attempts
  open `hegel.filter.attempt` spans and pool draws
  `hegel.pool.values_reusable`/`values_consumed` spans, as in Rust and
  Python. `hegel_settings_set_from_string` (`Libhegel.settingsFromString`)
  backs `Settings.set(key, value)`, Java's way to every setting by its
  `hegel.toml` key, and the options of `Hegel.main`. The engine's
  `hegel_set_unicode_version` has no Java surface (Java reports no Unicode
  version), and neither binding declares `hegel_timezone_spec_set_unknown`,
  `hegel_timezone_spec_set_opaque` (the generators produce `ZoneId`s, which
  must resolve on this JVM) or the `hegel_format_*` functions (they produce
  `java.time` values, which print themselves). The grammar functions are bound
  except `hegel_grammar_placeholder` and `hegel_generate_grammar`: the frontend
  draws every grammar string through a `hegel_grammar_draw_t`, which splices in
  explicit terminals' values engine-side.
- **Observability** — the engine builds and writes the observation records;
  the frontend only chooses where they go. `Settings.observability`
  (`null` = no files, `""` = the engine's default directory, else a directory;
  the vocabulary of `hegel_settings_get_observability`) and
  `observabilityPhasesMask` are resolved and sent back like every other setting,
  so `hegel.toml`, `HEGEL_OBSERVABILITY` and `Settings.set("observability", …)`
  all reach the run. `Observability.observe` / `observeAllThreads` register
  through `Libhegel.addObservabilityCallback` (`hegel_add_observability_callback`:
  the thread-scoped form is tied to the registering thread, and must be removed
  there); each record arrives as its JSON line, which `Observability.decode`
  reads with the package-private `Json` (the frontend has no JSON dependency)
  into a `TestCaseObservation` or `InfoObservation` record. A listener's
  exception goes to its thread's uncaught-exception handler, never back into
  the engine. Both bindings keep listeners in a map keyed by the `user_data`
  they pass, released by the engine's release hook (`liveObservers()` lets the
  tests see it). `Libhegel.runSetObservabilityCallback`
  (`hegel_run_set_observability_callback`, per run, before the first test case)
  is bound for other frontends and not used by this one. For a case the engine
  observes (`hegel_test_case_wants_observation`, read once at case start) the
  runner gives the `TestCase` a `CaseObservation`, shared by every handle of the
  case, and submits it right before `hegel_mark_complete`: the arguments through
  `hegel_test_case_set_observation_data` and the rest through
  `hegel_test_case_set_observation_metadata`. Its contents follow the Python
  frontend. Every top-level draw is an argument under its printed name
  (`x_1`, `draw_1`; a top-level `drawSilent` is `draw_silent`, `draw_silent_2`,
  ...), written by `Json.write` (records, maps, collections, arrays and
  optionals structurally, anything else as its string), and timed as
  `generate:<name>`. `assume`/`reject` count into `predicates` under
  `assume() in <method> (line N)` (the caller, by `StackWalker`), and the call
  that rejects the case travels on the `AssumeRejected` as
  `status_reason_location`. `Stateful` adds `generate:rule:<name>` (selecting the
  rule plus its draws), `execute:rule:<name>` and `execute:invariant:<name>`.
  Timings use `GcTime.clock`, which leaves collection time out, and
  `overall:gc` is the collection time of the case; `ManagementGc` is the only
  class naming `java.management`, so an image without that module reports zero.
  `sys.argv` is `sun.java.command` split on spaces and `imported_at` the time
  `CaseObservation` was loaded. The engine fills in `execute:test`, the failure's
  `status_reason` and the traceback itself. Nothing is collected for a case the
  engine does not observe.
- **Per-case primitives** — `DataSource` is the abstraction generators draw
  against; `LiveDataSource` wraps the engine, translating return codes
  (`StopTest` → OVERRUN, `AssumeRejected` → INVALID, `INVALID_ARG` →
  `InvalidArgument`, an `IllegalArgumentException` with the engine's
  diagnostic, or a plain `IllegalArgumentException` on the engine-less
  `EngineAccess.setup()` case a generator validates its settings through as
  it is built; other negatives → `HegelException`) and short-circuiting once a
  case is aborted. `InvalidArgument` is the usage error of a running test: the
  runner rethrows it, failing the run at once as Rust's `InvalidArgument` does,
  while any other `IllegalArgumentException` the body throws is a failure of
  the property. `TestCase` also carries `event`/`eventValue`, `reject`,
  `drawSilent` (a draw that is neither printed nor recorded), `clone()` (a
  `hegel_test_case_clone` handle sharing the draw-naming scope of the handle
  it clones, freed when the case ends), `setWorker(worker)`
  (`hegel_test_case_set_worker`) and
  `repeat(body)` (a `hegel.collection` of silent draws; each repetition is a
  block noted `// Repetition #N`, with a fresh naming scope, freed when the
  repetition ends; an `assume` failure skips the repetition, and any other
  failure draws a silent boolean before propagating, so the shrinker can tell
  repetitions apart).
- **Output** — all of a case's output goes through the engine's per-case
  document: `TestCase.note` is `hegel_note`, and a top-level `draw` prints
  `var name = ` through the handle's `hegel_test_case_printer`, then has the
  generator print the value as it draws it, then `;`, all inside a
  speculative region (committed once the value is drawn, aborted if the draw
  throws; the engine holds back notes made mid-draw until the region closes).
  Printing is the generator's job, modelled on the Rust frontend (`pretty.rs`):
  `PrintableGenerator.doDrawAndPrint(tc, printer)` draws and prints in one step,
  and `TestCase.draw` requires one (`requirePrintable`, an `InvalidArgument`
  checked before anything is drawn, explicit examples included), while
  `drawSilent` takes any `Generator` and calls its silent `doDraw`. A
  non-emitting or nested `draw` still runs the printing path, into
  `PrettyPrinter.noop()`, so an unprintable generator fails on the first case.
  Structural generators (`dev.hegel.generators`) have one body taking a
  nullable printer: `null` on the silent path, where each part is drawn with
  `drawSilent`, and the printer on the printing path, where each part is drawn
  with `TestCase.drawAndPrint` (which raises `drawDepth`, so a `draw` inside a
  generator prints nothing) and so prints itself in place (`Components`).
  Collections, filter attempts and recursion attempts print each attempt in a
  `PrettyPrinter.speculate()` region and commit only the accepted one. Leaf and
  value-producing generators (`ValueGenerator`: the leaves, `map`, `just`,
  `sampledFrom`, the one-argument `composite`; `PoolGenerator` for pool draws)
  draw silently and print the value with `PrettyPrinter.repr`, which renders Java
  syntax — quoted, escaped strings and chars, typed number literals (`42L`,
  `1.5f`, `Double.NaN`, `(short) 1`, `new BigInteger("…")`), enum constants,
  arrays as `new int[] {1, 2}`, collections as `List.of(a, b)` / `Set.of(a)`,
  maps as `Map.of(k, v)`, records as `new Name(x)`, optionals as
  `Optional.of(x)` — as groups with breakables, and hands anything else's
  `toString()` to `hegel_printer_reflow`. `printWith`/`printAsRepr` (`PrintedGenerator`) and
  `MappedGenerator.printAsCall` are the value-printing escape hatches.
  `PrettyPrinter` is public and binds the whole printer ABI (`if_break`, `comment`,
  `shift_indent`, `deferred`, `is_live`, speculation); a write to a dead
  region (`E_INVALID_HANDLE`) or through the no-op or a freed printer is
  ignored. Deferred regions are registered in a `PrettyPrinter.Regions` owned by the
  case (`TestCase.Shared`) or `Document` and freed after the document is read.
  `Document` is a standalone `hegel_printer_new` document with
  `hegel_printer_options_*` for its width. Draw names (`x_1`, `x_2`, `draw_N`)
  are allocated before the draw and numbered Java-side, per naming scope as Rust's `child()` scopes them
  (the engine has no naming); `Failure.draws()` keys stay unique across scopes
  by suffixing a taken name. A draw label containing a newline is an
  `InvalidArgument` before anything is drawn, and an error abandoning a draw's
  speculative region is attached to the body's exception as suppressed rather
  than replacing it. Indented sections
  use `hegel_test_case_block` (`TestCase.block`, a fresh naming scope, freed by
  `endBlock()` when the rule ends unless `pin()`ned by a `Pool` made through
  it, which keeps it until the case ends; a released source rejects further
  use with an `InvalidArgument`), worker attribution is
  `hegel_test_case_set_worker`. The engine owns the document: a case prints
  into it only when `hegel_test_case_wants_output` says the engine will use
  it, the engine prints it through the run's output callback
  (`Reporter.engineOutput`) as a verbose case completes, and keeps the
  reported execution's for `hegel_failure_output`, whose lines the runner
  hands to the `Reporter` (`caseOutput`) and `Failure.output()`. A case's
  document cannot be read back (`PrettyPrinter.read` is for standalone
  documents: `Document` and an explicit example's). Nothing is buffered
  Java-side.
- **Standalone programs** — `Hegel.main` calls `Main.run` and then exits the
  process through `Main.exit`, which tests replace (JaCoCo cannot cover a
  call to `System.exit`). `Main` parses the command
  line and passes each setting option to the engine by name
  (`hegel_settings_set_from_string`). It does this in the `configure` callback
  of `Runner.run`, which runs after `applySettings`, so options override
  `Settings`; the runner then reads the settings back from the handle
  (`Settings.readFrom`) for the run and its reporter. A `Settings` holds
  resolved values, so `--profile` (selected before anything is resolved) only
  reaches a run started without one (`Hegel.main(args, body)`, whose settings
  `Main` resolves after selecting the profile). Tests that exit the process or
  set the default profile run in a child JVM (`MainProcessTest`,
  `MainFixture`).
- **Run loop** — `Runner` builds the settings handle and drives
  `hegel_run_start` → `hegel_next_test_case` → `hegel_mark_complete`. The
  engine owns the *whole* run — generation, shrinking, the replays that confirm
  a failure, and the final replay of every failure it is about to report — so
  the runner never replays anything itself. It reads
  `hegel_test_case_wants_output` and `hegel_test_case_wants_detail` once per
  case. A case whose output is wanted (every case of a verbose run, and the
  engine's stamped executions, quiet runs included) has its `TestCase` print
  its top-level draws and notes into the engine's per-case document (see
  **Output**; `wantsOutput()`) and record its draws as Java values, and if it
  fails it completes with a one-line `summary` (`Runner.summary`:
  `File.java:line: ` of the frame `originOf` picks, then the exception's
  `toString()` cut at its first line plus ` …`). A case whose detail is wanted
  (every case of a debug run, and the stamped executions of a normal or
  verbose one) also passes its stack trace (`Runner.diagnostic`) as the
  `detail`; the trace is rendered only then. A rejected `hegel_mark_complete`
  is a `HegelException`. The engine prints a verbose case's document, then its
  summary (or its detail, at debug verbosity) or a `Test case stopped: …`
  line, through the run's output callback, and keeps the reported execution's
  document and detail for `hegel_failure_output` and
  `hegel_failure_diagnostic`. Every interesting case's exception is kept per
  origin in a capture map (a case whose output was wanted outranks one whose
  output was not, newest wins at equal rank, mirroring the engine's latest
  stamped execution; the discovery of a failure that never fails again is all
  there is for an *unconfirmed* nondeterministic failure). After the loop
  drains,
  `hegel_run_result` yields PASSED, FAILED, or ERROR. On FAILED each distinct
  failure is built from its origin's capture: the rendered lines go to the
  reporter (`caseStarted(true)`, `caseOutput(line, true)` …
  `caseFinished(true)`) and become `Failure.output()`, and
  the `Failure` carries the body's own exception, the reproduce blob
  (`hegel_failure_reproduction_blob`, null for an unconfirmed failure and for a
  blob replay) and the **caveat** (`hegel_failure_caveat`, non-null for a
  failure the run saw fail to reproduce — `Failure.nondeterministic()`; the
  printing reporter prints it as `note: …`), plus the diagnostic the engine
  kept (package-private `Failure.diagnostic()`, which `Hegel.main`'s reporter prints in
  place of the stack trace when present). A failure whose origin has no
  capture is an internal error. `Settings.reproduceFailure(String...)` drives
  the same loop over `hegel_run_start_blob` once per blob (the engine replays
  each until a replay fails, under its budget) and reports every distinct
  failure: none → `DidNotReproduceException` (`Runner.STALE_BLOB`), ERROR →
  the same typed error report as any run, after which the remaining blobs are
  not replayed; a blob the engine cannot
  decode fails `hegel_run_start_blob` itself and surfaces as the binding's
  `HegelException` with the engine's "could not be decoded" message. There is
  no Java-side flaky detection: the engine handles nondeterminism per
  `nondeterminismStrictness` (`NondeterminismStrictness.QUIET`/`WARN`
  confirm-by-replay and report with a caveat; `ERROR` aborts the run with a
  `FlakyTestException`). The runner
  returns a `RunReport` (status, client-side `RunStatistics` counted per
  `mark_complete` — the C ABI has no counter accessor — engine error,
  failures) and never prints: everything goes through the run's `Reporter`
  (`Reporter.printing(System.err)` is the default and reproduces the classic
  output; `Reporter.silent()` for library use). `Hegel.run` returns the
  report; `Hegel.test` = `run` + `RunReport.throwIfFailed()`, which rethrows a
  single failure as-is (checked exceptions included), aggregates several into
  an `AssertionError`, and maps ERROR by `hegel_run_result_error_kind`
  (`RunReport.errorKind()`) to a `HegelRunException`: `HealthCheckFailure`
  (carrying the failed `HealthCheck`), `FlakyTestException`,
  `UnsatisfiableException`, or the base type for usage and internal errors.
  `HegelException` (binding/engine errors) is always thrown, never reported.
  `Settings` is the immutable config; its closed-state setting types live
  alongside it — `Backend` (`AUTO` is the `@HegelTest` default only: leave
  the resolved choice, urandom inside Antithesis / default), `Database`,
  `OptBoolean`, `NondeterminismStrictness` and `Verbosity` (`DEFAULT` =
  the `@HegelTest` default only), `TestLocation` — plus `printBlob` (print a
  copy-pasteable reproducer per failure) and `reproduceFailure` (replay a
  stored blob instead of running the property). A `Settings` holds a value
  for every engine setting: creating one resolves a profile through the
  engine (`hegel_settings_new`, or `hegel_settings_new_for_profile` for
  `Settings.fromProfile`) — `hegel.toml`, a registered profile, the shipped
  `development`/`ci`/`workload` profiles, with the `HEGEL_*` settings
  variables applied over it — and copies every value back through the
  `hegel_settings_get_*` getters (`Settings.resolve`); the fluent methods
  replace values, and `Runner.applySettings` sends every field to a fresh
  handle at run time, so a profile registered or made the default after a
  `Settings` was created does not affect it. String settings (`Settings.set`)
  are the exception: the engine parses them when the run starts, so
  `Runner.run` reads back what the reporters need (`Settings.effective`).
  The frontend never sets a field to a default of its own and never detects
  CI. `Settings.registerProfile` snapshots a resolved handle with
  `hegel_settings_register_profile`; `Settings.setDefaultProfile` calls
  `hegel_set_default_profile`. `@HegelTest` names a test (its database key)
  `<fully.qualified.Class>.<method>`, the class being the test class running
  it (a subclass, for an inherited test), and locates it at the method's file
  and the first line of its body;
  `Hegel.test`/`Hegel.run` locate a test at their caller's frame
  (`Runner.callerLocation`) and send it with `hegel_settings_set_test_location`. There is no Java-side CI detection (the engine's `ci` profile
  covers it). `Libhegel.settingsNew` returns a raw result code because a
  malformed variable or `hegel.toml` fails it with `E_INVALID_ARG` (→
  `IllegalArgumentException`); after applying, the runner reads
  `settingsGetTestCases`/`settingsGetPrintBlob`/`settingsGetNondeterminismStrictness`/
  `settingsGetVerbosity` back and hands the *effective* `Settings` to the
  reporter and the run. `EnvironmentTest` covers the variables and `hegel.toml` through a child
  JVM (`EnvironmentFixture`), since the engine reads its own process
  environment. There is no single-test-case mode; `testCases(1)` is the
  one-case configuration.
- **Generators** — `Generator<T>` (public; `doDraw` is the silent draw) with
  `map`/`filter`/`flatMap`/`printWith`/`printAsRepr`, and
  `PrintableGenerator<T>` (see **Output**). Leaf
  generators call the typed draw bridges on `TestCase` (`generateInteger`,
  `generateFloat`, `generateString`, …); composite generators (collections via
  the engine's `new_collection`/`collection_more` protocol, each collection
  freed with `collectionFree` when its draw ends, `oneOf`, tuples,
  `map`/`filter`/`flatMap`) draw their parts through the test case inside
  labeled spans, mirroring the Rust frontend. String-shaped generators
  (`text`/`characters`/regex/email/url/domain) build a validated
  `hegel_string_generator_t` handle once per configuration and cache it
  (`HandleCache`, rebuilt if a test swaps the `Engine` binding);
  `StringGeneratorHandle` frees the engine allocation via a `Cleaner` when
  unreachable. The date and time generators do the same with the engine's
  configuration handles (`SpecHandle` + `SpecCache`: date options for
  `weekdays`/`months`, a time zone spec for `Temporals.zones()`, a zoned
  spec and a span spec). `LiveDataSource` applies a spec's setters in any
  order, then calls `hegel_timezone_spec_validate`, `hegel_zoned_spec_validate`
  or `hegel_span_spec_validate`; on a failure it reads the error before
  freeing the handle, because freeing clears the context's message. The
  fluent methods of a temporal generator can be called in any order: the
  same calls give the same generator, and the same outcome, however they are
  ordered (`TemporalBuilderOrderTest`). The rule that makes it so: every
  temporal generator's constructor (so every fluent method, each of which
  makes a new generator) validates, through the engine, the settings given
  explicitly so far, with each setting not yet given unconstrained rather
  than at its default; a default is applied, and checked, only at the first
  draw. So settings that cannot work together throw from the call that gives
  the last of them, in any order, and a setting that conflicts only with a
  default, which a later call can still replace, fails the first draw. The
  eager validation goes through `EngineAccess.setup()`, a `TestCase` over
  the process binding with no engine test case behind it: the six
  handle-less generators call `hegel_validate_date`/`_time`/`_datetime`/
  `_timestamp`/`_offset`/`_duration`, which make the checks of the matching
  draw, and the spec-based ones build their spec there. The defaults of
  `times`, `durations`, `offsets` and `spans` are the least constraining
  values, so for them everything is eager. `dates`, `datetimes`, `instants`
  and `zonedDatetimes` default to years 1 to 9999, narrower than the
  engine's range, so their constructors validate with the engine's extreme
  in place of a bound that was not set (`ZonedDateTimeGenerator` sends the
  engine no bounds when none was set, and both kinds when both were, for
  `hegel_zoned_spec_validate` to reject), and `doDraw` checks again with the
  defaults: a `min` beyond the year 9999 with no `max` fails the first draw
  (`Bounds.ordered` says the other bound is the default), and the two work
  in either order. A zone spec has no unconstrained source, so
  `ZoneGenerator` validates its names eagerly only once `source(...)` was
  called (`sourceGiven`), and against the default source at the first draw.
  Its check that the source has a zone the link and legacy flags admit always
  waits for the first draw, since a later `names(...)` makes the flags moot.
  A draw-time argument error is an `InvalidArgument`, which fails the run at
  once;
  `ZonedDateTimeGenerator` builds its zoned spec before it draws a zone, so
  the error does not depend on the zone drawn. Never make a constructor
  check an explicit setting against a default: that makes the order of the
  fluent calls matter. Besides defaults, only what depends on a drawn value
  is left to the draw: a zone of a non-`ZoneGenerator` zones generator that
  the source does not know, and bounds no allowed zone has a value in. The
  Java-side checks that remain are the ones that name Java's parameters
  (bound order, the engine's year range, an empty set, null, a
  `ZoneGenerator` together with `source(...)`).
  A `ZoneGenerator` reads `ZoneSource.getDefault()` when it is created. For
  `ZoneSource.javaTime()` its spec names no zones, so the engine filters the
  source's names by the link and legacy flags; for any other source it names
  the `ZoneId.getAvailableZoneIds()` the source knows (asked through
  `hegel_timezone_info_in`, filtered by the flags in Java, since
  `hegel_timezone_spec_set_names` ignores them), cached per source and flag
  combination on the `ZoneSource`. `ZonedDateTimeGenerator` resolves its zone
  source once, when created: the `ZoneGenerator`'s own source when the zones
  are one (also calling `source(...)` is then an `IllegalArgumentException`),
  else the `source(...)` given, else the default as it was then. With no
  zones or a `ZoneGenerator` it draws zone and wall-clock time in one
  `hegel_generate_zoned_datetime`; with any other zones generator it draws
  the zone from that generator and the wall-clock time with
  `hegel_generate_zoned_datetime_for_zone` against the resolved source, a
  region the source does not know being an `IllegalArgumentException` that
  names it, and a `ZoneOffset` (or a fixed-offset zone the source does not
  list) a plain datetime draw at that offset. The value is built from the
  drawn wall-clock time, zone and fold with the JVM's own rules
  (`ZonedDateTime.ofLocal`), never from the engine's offset: under
  `ZoneSource.javaTime()` a disagreement with the engine's instant is a
  `HegelException` (the engine drew from the same rules), under any other
  source the value means what the JVM says and a wall-clock time the JVM
  skips, or resolves outside instant bounds, is `assume`d away. Mixing
  wall-clock and instant bounds is an `IllegalArgumentException` when the
  second kind is set.
  `Generators.fromLark` (`LarkGenerator`) compiles its grammar once per
  configuration (`TestCase.grammar`: `hegel_grammar_builder_*`, reading each
  `%import`ed file from its `importPath`, then `hegel_grammar_new`; a
  `GrammarHandle` frees it via a `Cleaner`) and draws each string through a
  `hegel_grammar_draw_t` (`LiveDataSource.generateGrammar`): the engine asks for
  each explicit terminal's value in turn, the generator draws it silently from
  the user's generator, and the engine splices the values in, keeps the string
  under the size cap and retries or rejects; nothing about the splicing lives in
  Java. Text and binary generators with no `maxSize` send
  `Abi.MAX_SIZE_DEFAULT` for the engine to apply its default, and `filter` tries
  `Abi.FILTER_ATTEMPTS` (`HEGEL_FILTER_ATTEMPTS`) values. `Generators.recursive` (`RecursiveGenerator`) drives
  `hegel_new_recursion`: the engine decides each node's `recursionBranch`,
  and a leaf over budget (`recursionLeaf` → `E_RETRY`) unwinds the attempt
  with `OverBudget` and retries it. The engine closes a retried attempt's
  open spans itself, so `LiveDataSource` suppresses `stopSpan` while
  unwinding; `recursionFinish` → `E_RETRY` redraws a mispriced value, and
  `recursionRetry` → `E_ASSUME` rejects the case. A filtered consuming pool
  draw (`PoolDraws.drawFiltered`) consumes one value per attempt and gives
  every rejected one back with `hegel_pool_restore`. `Generators` is the
  factory facade.
- **Zone sources** — `ZoneSource` (in `generators.temporal`) wraps a
  `hegel_zone_source_t`: `bundled()` (the engine's pinned IANA release),
  `javaTime()` (the default: every `ZoneRulesProvider` name declared, each
  zone's `ZoneRules` uploaded by the loader the first time it is needed)
  or a `builder()` of TZif bytes, `ZoneRules`, oracles, links and declared
  names, whose `build()` uploads the data, so malformed data fails there.
  `Engine` installs `ZoneSource.getDefault()` with
  `hegel_set_default_zone_source` when it loads the library;
  `ZoneSource.setDefault` returns the default it replaced. A source builds
  its handle once per binding (again if a test swaps the binding) and owns it
  through a `SpecHandle`, so the `Cleaner` releases the engine's reference
  once the source is unreachable; code that passes the raw handle to the
  engine keeps the source reachable with `Reference.reachabilityFence`. The
  engine then drops the loader and calls the binding's release callback
  (`hegel_zone_loader_release_t`) with the loader's key, its `user_data`:
  each binding keeps a loader's upcall stub (FFM, in a shared arena of its
  own) or `Callback` (JNA) in a map under that key until then, so a
  `ZoneSource.Loader` and what it captures are collectable afterwards. The
  loader lambda must not capture its `ZoneSource`, or neither would ever be.
  `JavaTimeZones` maps `ZoneRules` onto `hegel_zone_data_t`: the explicit
  transitions, then the two yearly `ZoneOffsetTransitionRule`s as the
  engine's RFC 9636 footer (a day-of-week rule as a month-week-day date
  shifted by whole days, a fixed day as a Julian day, the time moved into
  the offset in force before the transition and kept within ±167 hours),
  preceded by one more transition a second after the last explicit one when
  the rule does not carry on from it (the engine rejects a footer that does
  not continue the last transition). Rules no footer can express, or that
  are not one alternating pair, are expanded into explicit transitions
  through the year 10000 by asking `ZoneRules.getOffset` at every instant
  the offset can change (`java.time` restarts such rules at each year's
  start without reporting a transition), and inferred after. The loader and
  oracle callbacks are FFM upcall stubs or JNA `Callback`s that point the
  binding's per-thread context at the callback's `hegel_context_t*` while
  they run, so binding calls inside report there, and turn a thrown
  exception into `hegel_context_set_error` and a nonzero return
  (`ZoneCallbacks.guard`), keeping the throwable for the thread so the
  `IllegalArgumentException` that reports the failing call carries it as its
  cause (`EngineAccess.argumentError`).
- **Explicit examples** — `Settings.examples(Example...)` (or
  `@HegelTest(examples = {"method"})`, naming methods that return an
  `Example` or an `Iterable` of them) runs the body once per example before
  the engine's run, when the resolved phases (`settingsGetPhases`) include
  `EXPLICIT` and no blob is being replayed. The engine is not involved: the
  `TestCase` draws from `ExplicitDraws` (a draw takes the value named for it,
  else the next positional one; a silent draw is a usage error)
  over an `ExplicitDraws.noEngine()` data source that ignores `target`/events
  and rejects the engine primitives (spans, pools, state machines) as a usage
  error, and prints into a standalone `hegel_printer_new` document. `clone`
  shares the example's values, `setWorker` does nothing and `repeat` runs its
  body once, as Rust's `ExplicitTestCase` does. Misfitting examples (a missing value, an unused
  one, a failed assumption, inside `repeat` or not) are
  `IllegalArgumentException`s. Without `reportMultipleFailures`
  (`settingsGetReportMultipleFailures`) the first failing example ends the
  run; with it, every example runs, failures are deduplicated by origin, the
  engine runs too, and its failures with an explicit failure's origin are
  dropped. An explicit failure makes an otherwise PASSED or ERROR run FAILED
  (an ERROR's message and kind stay on the report).
- **Public API** — `Hegel.test`/`Hegel.run`, `TestCase`
  (`draw`/`drawSilent`/`drawAndPrint`/`assume`/`reject`/`note`/`target`/`event`/`eventValue`/`clone`/`setWorker`/`repeat`/`span`),
  `Example`, `Observability` with its `Observation` records,
  `Generator`/`PrintableGenerator`, `PrettyPrinter`/`Document` (the
  printer surface), `Label` (span labels;
  `Label.of(name)` mints labels through the engine), `Reporter`, `RunReport`,
  `Settings.infrastructurePackages` (extra class-name prefixes skipped by
  `Runner.originOf`), the `@HegelTest` annotation + `HegelTestExtension` (a
  JUnit 5 `TestTemplateInvocationContextProvider` that drives the engine loop
  and invokes the user method per case).
- **Stateful testing** — `Stateful.run(machine, tc[, options])` reflects
  `@Rule`/`@Invariant` methods on the machine's class and its superclasses (a
  `TestCase`-taking method hides a same-named one further up, so an override
  must repeat the annotation; sorted by name for determinism) and declares
  them to the engine's builder: `hegel_new_state_machine` takes the
  concurrency bounds and `step_count`, then one `hegel_state_machine_add_rule`
  per rule in name order (so the engine's rule indices are positions in the
  sorted list) and one `hegel_state_machine_add_invariant` per invariant, and
  `hegel_state_machine_start` seals the declaration and reports
  `max_concurrency`, the number of workers to run. `@Rule(groups = {"g", "h"})`
  names become group ids (0.. in
  first-appearance order, one array per rule; a rule with an empty list gets
  `Stateful.ANONYMOUS_GROUP`, so a plain machine is all-zeros; a repeated
  group is left for the engine to reject), `@Rule(weight = w)` becomes the rule's
  weight (validated finite and positive in Java before the machine is created;
  the engine samples proportionally among the *enabled* rules, so weights are
  hints, and tests check them per case, not in aggregate), and
  `Stateful.Options` carries the per-machine `step_count`
  (`Stateful.DEFAULT_STEP_COUNT` = 50; the engine has no default) and the
  concurrency bounds (default `1, 1`). Two drivers share the
  registration and the round protocol — `hegel_state_machine_next_group` opens
  each round on the root handle (or reports `HEGEL_STATE_MACHINE_DONE`, which
  is `INT64_MIN`) and reports the round's concurrency level, which the engine
  occasionally redraws between rounds; `hegel_state_machine_next_rule(worker)`
  hands out the
  round's rules until the worker's join point, a rule that fails its own
  assumption is reported with `hegel_state_machine_rule_rejected(worker)`, and
  at each join point `hegel_state_machine_should_check_invariant` (root
  handle) decides which invariants run — always for
  `@Invariant(alwaysRun = true)`, sampled otherwise; the initial and final
  checks run every invariant unconditionally. An invariant with
  `@Invariant(pauseFaults = true)` runs inside `Antithesis.withFaultsPaused`
  on the driving handle every time it runs; inside Antithesis the engine runs
  the fault-control program for the pause and the unpause, elsewhere both do
  nothing:
  - `maxConcurrency == 1` → the **sequential** driver: everything on the
    calling thread and the root handle as worker 0, one `STATEFUL_RULE` span
    per round (discarded on rejection), each rule's body under a `Step N: rule {`
    note in a `hegel_test_case_block` (indent 2) and closed by a `}` note.
  - `maxConcurrency > 1` → the **concurrent** driver, modelled on the Rust
    frontend's `run_concurrent_machine` (even when the drawn level is 1, so a
    run's output format is uniform). `maxConcurrency` persistent daemon worker
    threads (`hegel-worker-N`) live for the test case, and the engine hands
    `DONE` at once to the workers a round leaves inactive; per round the root
    thread notes `Concurrency level: n` when the level differs from the last
    one noted, then the header
    (`---------------- Round k: group "name" ----------------`),
    makes a **fresh clone per worker** (`hegel_test_case_clone` +
    `hegel_test_case_set_worker`; cloning is a draw and can return
    `E_STOP_TEST` on a replay, hence the raw-rc convention for
    `Libhegel.testCaseClone`), hands each worker its clone through a queue
    (a worker notes `Rule: name {` on it, runs the rule in a block and notes
    `}`), waits for one event per worker (the join point), frees the clones (their
    output stays in the document, anchored where each clone was made and
    stamped `[worker N +X.XXXms]` by the engine; each rule's block names its
    draws in a fresh scope), and resolves the round in the
    Rust frontend's precedence: a control error
    (`LibhegelException`/`InvalidArgument`, or a worker that exited
    without reporting) is rethrown first; then an overrun or an engine-level
    `E_ASSUME` concludes the case, dropping any failures found alongside with
    a `Dropped concurrent failure from worker N` note; otherwise the lowest
    worker's failure is rethrown as-is (its stack trace is the worker's, so
    `originOf` still works) and the rest are noted as dropped. There is no
    cancellation: a failing worker ends its own round and the others finish
    theirs (an overrun aborts the family engine-side anyway). No spans are
    opened in the concurrent path (none of the bindings do; the engine owns
    rule structure). The `Reporter` is only ever called from the driving
    thread: a case's output, worker lines included, is read once its body has
    finished. Workers
    are stopped and joined in a `finally` before any leftover clone is freed.
  The machine handle is freed in a `finally`. Pools are family-wide: every pool
  created on a test case or its clones is freed by the runner when the case
  ends (`DataSource.releasePools`). `Pool<T>` (sequential; bound to
  its creating handle, unsynchronised) and `ConcurrentPool<T>` (one monitor
  across the engine call and the map update; `add(tc, value)` draws through
  the calling rule's handle) track previously generated values over the
  engine's pool primitives so rules can reuse or consume them.
  `LiveDataSource` maps `E_CONCURRENT_USE` to a `HegelException` naming the
  fix (draw through the rule's own `TestCase`, use `ConcurrentPool`).
  `FakeLibhegel.concurrentRounds` scripts per-worker rule queues so the
  driver's join-point layout and every resolution path are tested
  deterministically (`ConcurrentStatefulDriverTest`); `ConcurrentStatefulTest`
  covers the real engine (parallelism, group exclusion, a found lost-update
  race, pools, blobs).
- **Antithesis** — `Antithesis.setupComplete()` is
  `hegel_antithesis_setup_complete` (`Libhegel.antithesisSetupComplete`, void
  like `stateMachineFree`, since the engine always reports success).
  `Antithesis.withFaultsPaused(tc, f)` brackets `f.apply(tc)` with
  `hegel_pause_faults` / `hegel_unpause_faults`: a failed pause skips `f`, the
  unpause runs however `f` ends (`DataSource.unpauseFaults` reaches the engine
  even once the case is aborted), `f`'s exception wins with a failed unpause
  attached as suppressed, and a failing fault-control program is
  `E_INVALID_ARG`, so `LiveDataSource` raises the usage error
  `InvalidArgument`. `AntithesisTest` drives the real fault-control path in a
  child JVM (`AntithesisFixture`) with `ANTITHESIS_OUTPUT_DIR` and
  `ANTITHESIS_FAULT_CONTROL` set to a script that logs its flag.
- **Derivation** — `dev.hegel.generators.Derive` + `RecordGenerator` build
  generators from records, enums, scalars, and generic
  `List`/`Set`/`Optional`/`Map` by reflection.

## Rules

- **Coverage is 100%** instruction and branch coverage, enforced per module by
  JaCoCo in `mvn verify`. Each backend jar carries its own binding-edge tests
  (`FfmLibhegelTest` + `FfmCoverageTest` for FFM, `JnaLibhegelTest` for JNA)
  on top of the shared suites. A few genuinely-unreachable defensive blocks
  are excluded via `@Generated` (JaCoCo ignores `*Generated*`-named
  annotations): the `NoSuchAlgorithmException` for SHA-256, the lookup of the
  FFM callback bridge methods, and the `IllegalAccessException` after
  `setAccessible(true)` succeeded in `Stateful`. Adding one is the Java
  equivalent of `// nocov` and needs the same explicit human permission.
  Everything else is covered by real-engine integration tests plus
  `FakeLibhegel`-driven error-path tests. `scripts/uncovered.py` lists the
  lines a failed gate left uncovered (CI runs it on failure).
- **Never mock the engine for behaviour.** The behaviour suite runs against
  the real libhegel through both backends; `FakeLibhegel` exists only for the
  result-code and error paths the engine cannot be driven into.
- **Engine divergences are fixed in the engine.** When libhegel misbehaves,
  fix it in `../../libhegel` (with a `libhegel/RELEASE/<slug>.md`) in the same
  PR rather than working around it in the bindings.
- **Every PR that changes what ships needs a release file here**, as
  `RELEASE/<slug>.md` named after the change. That means any change to
  `shared/src/main/`, a module's `src/main/` or a `pom.xml`. See
  the root `CONTRIBUTING.md` for the format and the semver rules (on 0.x,
  breaking changes are `minor`, everything else `patch`). CI checks this
  (`.github/scripts/release.py check`). Unlike most components this frontend
  does not release on merge: Maven Central limits how many releases and bytes
  an organization publishes in a month, so the release files stay in
  `RELEASE/` on main and `.github/workflows/weekly-release.yml` folds them
  into one release each Monday (or when run by hand: Actions -> "weekly
  release" -> Run workflow). Its `release` job bumps the version in the
  parent `pom.xml` and each module pom's `<parent>` and the README's install
  snippet (which must name the current version, or the release fails), moves
  every pending entry into `CHANGELOG.md` and tags `frontends/java/<version>`;
  its `java` job publishes the three artifacts to Maven Central
  (`.github/scripts/publish_java.py`: `mvn -P release deploy`, signed with
  the Hegel release key, bundling the libhegel GitHub release's binaries) and
  `java-source-archive` attaches the source archive to a GitHub release on
  the tag. Never edit `CHANGELOG.md` by hand.
- A libhegel release does not re-release this frontend. It writes
  `RELEASE/libhegel.md` (an engine-bump entry, overwritten by each libhegel
  release), so the next weekly release ships and names the new engine.

## Conventions

- Formatting is palantir-java-format through spotless; `just java::format`
  before committing.
- Both frontend modules' tests run with `--enable-native-access=ALL-UNNAMED`
  (the `hegel.argLine` property — FFM needs it on 22+, JNA on 24+ under JEP
  472; the flag is accepted on every supported JDK).
- JaCoCo gotcha: a call to a helper that *always* throws leaves the call
  site's own instructions uncovered (they are attributed to the next probe,
  which never runs), and `throw helper(x)` leaves a dead `athrow`. Make such
  helpers return on some tested path (see `RunReport.unchecked`). Also note
  the test suite lives in `dev.hegel`, so `Runner.originOf` treats test frames
  as infrastructure — origin assertions cannot name a test file.
- The `ConcurrentCounterExample` demonstration is skipped unless
  `-Dhegel.examples=true` is passed; see the README for how to run it.
