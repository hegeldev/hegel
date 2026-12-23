package dev.hegel.lowlevel;

import java.nio.file.Path;
import java.time.Duration;
import java.time.Instant;
import java.time.LocalDate;
import java.time.LocalDateTime;
import java.time.LocalTime;
import java.util.Iterator;
import java.util.List;
import java.util.OptionalLong;
import java.util.ServiceLoader;
import java.util.function.Consumer;

/**
 * The libhegel binding surface, as a table of operations: one method per {@code hegel_*} function
 * in {@code hegel.h}.
 *
 * <p>This is the contract between a <em>binding</em> (an implementation over some FFI mechanism)
 * and a <em>frontend</em> (code that drives the engine). Hegel ships two bindings — the Foreign
 * Function and Memory API binding in {@code dev.hegel:hegel} and the JNA binding in {@code
 * dev.hegel:hegel-jna} — each registered as a {@link LibhegelBackend}; {@link #load()} picks up
 * whichever is on the classpath. Frontends may also substitute a fake for tests.
 *
 * <p>Opaque handles ({@code hegel_settings_t*}, {@code hegel_run_t*}, {@code hegel_test_case_t*},
 * {@code hegel_run_result_t*}, {@code hegel_string_generator_t*}, {@code hegel_date_options_t*},
 * {@code hegel_timezone_spec_t*}, {@code hegel_zoned_spec_t*}, {@code hegel_span_spec_t*}, {@code
 * hegel_zone_source_t*}) are
 * passed as raw addresses
 * ({@code long}; {@code 0} is NULL); callers treat them as opaque and never dereference them.
 * Handles are caller-owned: every handle a method returns must be released with its matching
 * {@code *Free} method. A binding keeps one {@code hegel_context_t} per thread internally, so the
 * C API's leading context argument does not appear here; its last error message is read with
 * {@link #lastErrorMessage()}, and a thread releases it with {@link #releaseThreadContext()}.
 *
 * <p>Two calling conventions coexist here, mirroring how a frontend consumes the ABI:
 *
 * <ul>
 *   <li>Per-test-case primitives (draws, spans, collections, pools, state machines, {@code target},
 *       {@code markComplete}) and the string-generator constructors return the raw libhegel return
 *       code ({@link Abi#OK}, {@link Abi#E_STOP_TEST}, {@link Abi#E_ASSUME}, ...); the frontend
 *       translates it and reads {@link #lastErrorMessage()} immediately on a non-OK code.
 *       Out-values are written into caller-supplied one-element arrays only on {@link Abi#OK}
 *       (except where noted).
 *   <li>Infrastructure calls (settings setters and getters, run lifecycle, result readers, frees)
 *       cannot legitimately fail with well-formed arguments, so implementations check the return
 *       code themselves and throw {@link LibhegelException} on an unexpected non-OK code. {@link
 *       #settingsNew} is the exception: the engine resolves the settings profile and the {@code
 *       HEGEL_*} environment variables while constructing the handle, so it follows the first
 *       convention and returns the raw code.
 * </ul>
 *
 * <p>Strings the engine returns are copied out before the method returns, so they remain valid.
 * Implementations are thread-safe; a process needs one instance.
 */
public interface Libhegel {
    /**
     * The output destination {@code hegel_output_stderr}: passed as the {@code output} of {@link
     * #runStart}, {@link #runStartBlob} or {@link #testCaseFromBlob}, a binding hands the engine
     * libhegel's own stderr writer instead of a Java callback. Called directly, it prints the line
     * to {@link System#err}.
     */
    Consumer<String> STDERR = line -> System.err.println(line);

    /**
     * Resolve {@code libhegel} (see {@link LibraryLoader}) and open it with the binding registered
     * on the classpath.
     *
     * @return a binding over the resolved library
     * @throws LibhegelException if no library can be resolved or no binding is registered
     */
    static Libhegel load() {
        return load(LibraryLoader.fromEnvironment().resolve());
    }

    /**
     * Open the shared library at {@code library} with the binding registered on the classpath
     * (through {@link ServiceLoader}). With several registered, the first one found wins.
     *
     * @param library the path of the {@code libhegel} shared object
     * @return a binding over that library
     * @throws LibhegelException if no binding is registered
     */
    static Libhegel load(Path library) {
        return load(library, ServiceLoader.load(LibhegelBackend.class));
    }

    /**
     * Open the shared library at {@code library} with the first of {@code backends}.
     *
     * @param library the path of the {@code libhegel} shared object
     * @param backends candidate bindings, in preference order
     * @return a binding over that library
     * @throws LibhegelException if {@code backends} is empty
     */
    static Libhegel load(Path library, Iterable<? extends LibhegelBackend> backends) {
        Iterator<? extends LibhegelBackend> it = backends.iterator();
        if (!it.hasNext()) {
            throw new LibhegelException("No libhegel binding is registered on the classpath. Add dev.hegel:hegel"
                    + " (FFM, Java 22+) or dev.hegel:hegel-jna (JNA, Java 17+), or register your own"
                    + " dev.hegel.lowlevel.LibhegelBackend service provider.");
        }
        return it.next().open(library);
    }

    // Settings. Setters and getters cannot fail with this binding's inputs; implementations throw
    // on non-OK.

    /**
     * {@code hegel_settings_new}: a handle initialized from the engine's default settings profile
     * (a {@code hegel.toml} in the working directory or an ancestor, {@code HEGEL_DEFAULT_PROFILE},
     * and the shipped {@code development}/{@code ci}/{@code workload} profiles) with the {@code
     * HEGEL_TEST_CASES}, {@code HEGEL_DATABASE}, {@code HEGEL_STATISTICS}, {@code HEGEL_SEED},
     * {@code HEGEL_DERANDOMIZE}, {@code HEGEL_PRINT_BLOB}, {@code HEGEL_NONDETERMINISM_STRICTNESS},
     * {@code HEGEL_STOP_ON_FIRST_FAILURE}, {@code HEGEL_UNBOUNDED_CHOICES}, {@code HEGEL_VERBOSITY},
     * {@code HEGEL_PHASES}, {@code HEGEL_SUPPRESS_HEALTH_CHECK}, {@code
     * HEGEL_REPORT_MULTIPLE_FAILURES} and {@code HEGEL_BACKEND} environment variables applied over
     * it.
     * Returns {@link Abi#E_INVALID_ARG} (with the message in {@link #lastErrorMessage()}) when a
     * {@code hegel.toml} or one of those variables is malformed; {@code out[0]} receives the handle
     * on {@link Abi#OK} and {@code 0} otherwise.
     */
    int settingsNew(long[] out);

    /**
     * {@code hegel_settings_new_for_profile}: a handle initialized from the named profile
     * (reserved, shipped, defined in {@code hegel.toml}, or registered with {@link
     * #settingsRegisterProfile}), with the settings environment variables applied over it. Returns
     * the raw code: {@link Abi#E_INVALID_ARG} (with the message in {@link #lastErrorMessage()}) for
     * an unknown profile or a malformed {@code hegel.toml} or variable; {@code out[0]} receives the
     * handle on {@link Abi#OK} and {@code 0} otherwise.
     */
    int settingsNewForProfile(String name, long[] out);

    /**
     * {@code hegel_settings_register_profile}: register a snapshot of handle {@code s} as the
     * profile {@code name}, process-wide. Returns the raw code: {@link Abi#E_INVALID_ARG} for an
     * invalid or reserved name.
     */
    int settingsRegisterProfile(String name, long s);

    /**
     * {@code hegel_set_default_profile}: the profile {@link #settingsNew} resolves from now on, or
     * {@code ""} to clear an earlier call. Returns the raw code: {@link Abi#E_INVALID_ARG} for an
     * invalid name.
     */
    int setDefaultProfile(String name);

    void settingsFree(long s);

    /** {@code hegel_settings_get_test_cases}: the resolved test-case budget. */
    long settingsGetTestCases(long s);

    /** {@code hegel_settings_get_print_blob}: whether the resolved settings print reproduce blobs. */
    boolean settingsGetPrintBlob(long s);

    /**
     * {@code hegel_settings_get_verbosity}: the resolved verbosity, one of the {@code VERBOSITY_*}
     * values of {@link Abi}.
     */
    int settingsGetVerbosity(long s);

    /**
     * {@code hegel_settings_get_suppress_health_check}: the resolved mask of suppressed health
     * checks, a union of the {@code HC_*} values of {@link Abi}.
     */
    int settingsGetSuppressHealthCheck(long s);

    /**
     * {@code hegel_settings_get_nondeterminism_strictness}: the resolved reaction to a
     * nondeterministic test ({@link Abi#NONDETERMINISM_QUIET}, {@link Abi#NONDETERMINISM_WARN} or
     * {@link Abi#NONDETERMINISM_ERROR}).
     */
    int settingsGetNondeterminismStrictness(long s);

    /** {@code hegel_settings_get_phases}: the resolved phases, as a mask of {@code Abi.PHASE_*} bits. */
    int settingsGetPhases(long s);

    /** {@code hegel_settings_get_report_multiple_failures}: whether every distinct failure is reported. */
    boolean settingsGetReportMultipleFailures(long s);

    /**
     * {@code hegel_settings_get_seed}: the fixed seed, the engine's unsigned 64-bit value read as a
     * {@code long}, or empty when none is fixed.
     */
    OptionalLong settingsGetSeed(long s);

    /** {@code hegel_settings_get_derandomize}: whether the resolved settings derandomize. */
    boolean settingsGetDerandomize(long s);

    /**
     * {@code hegel_settings_get_database}: the resolved example database: {@code null} for the
     * default location, {@code ""} for disabled, else the root directory.
     */
    String settingsGetDatabase(long s);

    /**
     * {@code hegel_settings_get_observability}: where the run writes its observation records:
     * {@code null} for nowhere, {@code ""} for the engine's default directory ({@code
     * .hegel/observed}), else the directory.
     */
    String settingsGetObservability(long s);

    /**
     * {@code hegel_settings_get_observability_phases}: the phases whose test cases are observed, as
     * a mask of {@code Abi.PHASE_*} bits.
     */
    int settingsGetObservabilityPhases(long s);

    /** {@code hegel_settings_get_stop_on_first_failure}: whether the run stops at its first failure. */
    boolean settingsGetStopOnFirstFailure(long s);

    /** {@code hegel_settings_get_show_statistics}: whether the run prints its statistics. */
    boolean settingsGetShowStatistics(long s);

    /** {@code hegel_settings_get_unbounded_choices}: whether the per-test-case choice limit is lifted. */
    boolean settingsGetUnboundedChoices(long s);

    /** {@code hegel_settings_get_backend}: the resolved randomness backend (an {@code Abi.BACKEND_*} value). */
    int settingsGetBackend(long s);

    void settingsBackend(long s, int backend);

    void settingsTestCases(long s, long n);

    void settingsVerbosity(long s, int v);

    void settingsSeed(long s, long seed, boolean hasSeed);

    void settingsDerandomize(long s, boolean derandomize);

    void settingsReportMultipleFailures(long s, boolean yes);

    /** {@code hegel_settings_set_stop_on_first_failure}. */
    void settingsStopOnFirstFailure(long s, boolean yes);

    /** {@code hegel_settings_set_show_statistics}. */
    void settingsShowStatistics(long s, boolean yes);

    /** {@code hegel_settings_set_unbounded_choices}. */
    void settingsUnboundedChoices(long s, boolean yes);

    /**
     * {@code hegel_settings_set_test_location}: where the test under these settings lives, which
     * the engine reports its verdict under inside Antithesis.
     */
    void settingsTestLocation(long s, String file, int beginLine, String className, String function);

    /**
     * {@code path == null} selects the default location; {@code ""} disables; otherwise sets the dir.
     */
    void settingsDatabase(long s, String path);

    void settingsDatabaseKey(long s, String key);

    void settingsPhases(long s, int mask);

    /**
     * {@code hegel_settings_set_observability}: where the run writes a JSON Lines record of each
     * observed test case and of its statistics. {@code null} writes no files; {@code ""}, {@code
     * "default"}, {@code "true"} or {@code "1"} selects the engine's default directory; {@code
     * "disabled"}, {@code "false"} or {@code "0"} writes no files; anything else is the directory.
     * Observability callbacks receive records either way.
     */
    void settingsObservability(long s, String observability);

    /**
     * {@code hegel_settings_set_observability_phases}: the phases whose test cases are observed, as
     * a mask of {@code Abi.PHASE_*} bits. Each reproduced final failure is recorded regardless.
     */
    void settingsObservabilityPhases(long s, int mask);

    void settingsSuppressHealthCheck(long s, int mask);

    /** {@code hegel_settings_set_print_blob}: whether to print a reproduce blob per failure. */
    void settingsPrintBlob(long s, boolean yes);

    /**
     * {@code hegel_settings_set_nondeterminism_strictness}: how the run reacts when it detects a
     * test whose structure or outcome changes when the same choices are replayed — one of {@link
     * Abi#NONDETERMINISM_QUIET}, {@link Abi#NONDETERMINISM_WARN} or {@link Abi#NONDETERMINISM_ERROR}.
     */
    void settingsNondeterminismStrictness(long s, int strictness);

    /**
     * {@code hegel_settings_set_from_string}: set one setting from text, using its {@code
     * hegel.toml} key and the value syntax of that key. Returns {@link
     * Abi#E_INVALID_ARG} (with the message in {@link #lastErrorMessage()}) for an unknown key or a
     * value outside its vocabulary, and leaves the settings unchanged.
     */
    int settingsFromString(long s, String key, String value);

    // Run lifecycle.

    /**
     * Start a run. Engine output (progress lines, a verbose run's test-case output and failure
     * summaries, a debug run's failure details and its "Test case stopped" lines) is delivered per
     * line to {@code output}. {@code null} is no destination: the engine prints nothing and renders
     * as at normal verbosity, while the failure report keeps its data; {@link #STDERR} prints to
     * the process's stderr from the engine. The callback stays registered until {@link #runFree},
     * and is invoked on whichever thread makes the libhegel call that emits.
     */
    long runStart(long settings, Consumer<String> output);

    /**
     * {@code hegel_run_start_blob}: start a run that replays a reproduce blob until a replay fails
     * (under the engine's bounded budget) instead of exploring. Driven exactly like a run from
     * {@link #runStart}: a reproducing replay is the run's failure and a run with no failures
     * means the blob is stale. A blob the engine cannot decode (corrupt, or from an incompatible
     * engine version) fails the call itself with {@code HEGEL_E_INVALID_ARG}, which the binding
     * throws as a {@link LibhegelException} carrying the engine's message; no run is started.
     * {@code output} has the same contract as in {@link #runStart}.
     */
    long runStartBlob(long settings, String blob, Consumer<String> output);

    /**
     * {@code hegel_run_set_observability_callback}: deliver the run's observation records, one
     * JSON object each, to {@code callback}, on the thread that calls {@link #nextTestCase} or
     * {@link #runFree}. Call it before the first {@link #nextTestCase}; {@code null} clears it. The
     * callback stays registered until it is replaced or {@link #runFree}, and must not re-enter
     * the run.
     */
    void runSetObservabilityCallback(long run, Consumer<String> callback);

    /** Receives each observation record as a JSON object and the engine's id of the delivering thread. */
    interface ObservationListener {
        void observe(String record, long threadId);
    }

    /**
     * {@code hegel_add_observability_callback}: deliver the observation records of every run on
     * the calling thread, or on every thread when {@code allThreads} is set, to {@code listener},
     * on the thread that produces them. A listener for every thread may be called concurrently.
     * Returns the registration that {@link #removeObservabilityCallback} takes. {@code release},
     * when not {@code null}, runs once the engine has dropped the registration and its last
     * delivery has finished.
     */
    long addObservabilityCallback(ObservationListener listener, boolean allThreads, Runnable release);

    /**
     * {@code hegel_remove_observability_callback}: remove a registration made by {@link
     * #addObservabilityCallback}. One made for the calling thread alone must be removed on that
     * thread. Removing one that is no longer registered does nothing, and a delivery already in
     * progress may finish afterwards.
     */
    void removeObservabilityCallback(long registration);

    /** The next test-case handle, or {@code 0} once the run is finished. */
    long nextTestCase(long run);

    /** A caller-owned snapshot of the finished run's result; release with {@link #runResultFree}. */
    long runResult(long run);

    void runResultFree(long result);

    void runFree(long run);

    /**
     * Replay a base64 reproduce blob as a standalone test case, in a single attempt. Returns the raw
     * rc ({@link Abi#E_INVALID_ARG} for a corrupt or incompatible blob); on OK, {@code out[0]}
     * receives the caller-owned handle. {@code output} receives what the test case prints and its
     * failure's summary or detail, as in {@link #runStart}; the binding keeps it registered until the handle is
     * released with {@link #testCaseFree}, so free the handle only once the test case is complete.
     * A nondeterministic blob may need several attempts to fail, so reproduce-failure features
     * should prefer {@link #runStartBlob}.
     */
    int testCaseFromBlob(long settings, String blob, Consumer<String> output, long[] out);

    void testCaseFree(long tc);

    /**
     * {@code hegel_test_case_wants_output}: whether the engine will use what this case prints — a
     * verbose run streams it, a case stamped for capture keeps it for its failure's report ({@link
     * #failureOutput}), a {@link #testCaseFromBlob} replay prints it. When true, a failing case
     * must pass a {@code summary} to {@link #markComplete}; when false, printing draws and notes
     * and rendering a summary are wasted work. A quiet run prints and keeps nothing, but
     * its stamped cases still report true, so the latest failing case that reported true is the
     * one whose exception to raise. Read once at case start.
     */
    boolean testCaseWantsOutput(long tc);

    /**
     * {@code hegel_test_case_wants_detail}: whether the engine will use the full diagnostic of
     * this case if it fails — a debug run prints it, a case stamped for capture keeps it for its
     * failure's report ({@link #failureDiagnostic}). When true, a failing case must pass a {@code
     * detail} to {@link #markComplete}; when false, rendering one (a stack trace) is wasted work.
     * True implies {@link #testCaseWantsOutput}. Read once at case start.
     */
    boolean testCaseWantsDetail(long tc);

    /**
     * {@code hegel_test_case_wants_observation}: whether the engine will record this case for
     * observability, so the frontend should collect its arguments for {@link
     * #testCaseSetObservationData} and its timings for {@link #testCaseSetObservationMetadata}.
     * True implies {@link #testCaseWantsOutput}. Read once at case start.
     */
    boolean testCaseWantsObservation(long tc);

    /**
     * {@code hegel_test_case_set_observation_data}: the arguments of this case's observation, a
     * JSON object mapping draw names to values. Call before {@link #markComplete}; each call
     * replaces the last. Does nothing for a case the engine does not observe.
     */
    void testCaseSetObservationData(long tc, String arguments);

    /**
     * {@code hegel_test_case_set_observation_metadata}: the frontend's fields of this case's
     * observation, a JSON object whose keys may be {@code timing} (labels to non-negative seconds:
     * {@code generate:<name>} for a draw), {@code predicates} (labels to {@code satisfied} and
     * {@code unsatisfied} counts), {@code status_reason}, {@code status_reason_location}, {@code
     * representation}, {@code sys.argv}, {@code imported_at} and {@code backend}. Call before
     * {@link #markComplete}; each call replaces the last. Does nothing for a case the engine does
     * not observe.
     */
    void testCaseSetObservationMetadata(long tc, String metadata);

    /**
     * {@code hegel_test_case_clone}: a caller-owned handle onto an independent choice stream of
     * the same test case. The clone shares the case's outcome and budgets (and its collections,
     * pools and state machines, which are family-wide) but draws from its own sequence, so a clone
     * and its source can be driven concurrently from different threads while staying
     * deterministic under replay. Release it with {@link #testCaseFree}.
     *
     * <p>Cloning consumes one choice position on the source stream, so it is a draw: it returns
     * the raw rc — {@link Abi#E_STOP_TEST} when the choice budget is exhausted (as on a replay of
     * a shorter sequence), {@link Abi#E_CONCURRENT_USE} if the source is mid-operation on another
     * thread, {@link Abi#E_ALREADY_COMPLETE} once the case has completed — and on OK writes the
     * handle into {@code out[0]}.
     */
    int testCaseClone(long tc, long[] out);

    /**
     * {@code hegel_test_case_set_worker}: attribute the handle's engine-side output (notes and
     * printer lines) to concurrent worker {@code workerIndex}, which must be non-negative. Blocks
     * and clones derived from the handle afterwards inherit the attribution.
     */
    void testCaseSetWorker(long tc, long workerIndex);

    /**
     * {@code hegel_test_case_block}: a caller-owned handle onto the <em>same</em> choice stream as
     * {@code tc} whose print region is a block nested in {@code tc}'s at the current position, every
     * line of it {@code indent} columns further in. Drawing through it is drawing through {@code tc},
     * so the two must not be driven concurrently. Returns the raw rc and on OK writes the handle into
     * {@code out[0]}; release it with {@link #testCaseFree}.
     */
    int testCaseBlock(long tc, long indent, long[] out);

    /**
     * {@code hegel_note}: append {@code text} to {@code tc}'s print region, each {@code \n}-separated
     * line its own output line. Returns the raw rc ({@link Abi#E_INVALID_HANDLE} once the
     * document has been read).
     */
    int note(long tc, String text);

    /**
     * {@code hegel_test_case_printer} with default options: a caller-owned printer onto {@code
     * tc}'s print region. Returns the raw rc and on OK writes the handle into {@code out[0]};
     * release it with {@link #printerFree}.
     */
    int testCasePrinter(long tc, long[] out);

    /**
     * {@code hegel_printer_new} with default options: a caller-owned standalone document, released
     * with {@link #printerFree}.
     */
    long printerNew();

    /**
     * {@code hegel_printer_new}: a caller-owned standalone document laid out per {@code options}
     * (from {@link #printerOptionsNew}; 0 for the defaults), released with {@link #printerFree}.
     */
    long printerNew(long options);

    /**
     * {@code hegel_printer_options_new}: a caller-owned options handle with every option at its
     * default, released with {@link #printerOptionsFree}.
     */
    long printerOptionsNew();

    /**
     * {@code hegel_printer_options_set_max_width}: the line width documents made with {@code
     * options} are laid out to. Returns the raw rc: {@link Abi#E_INVALID_ARG} for a width of 0.
     */
    int printerOptionsSetMaxWidth(long options, long maxWidth);

    /** {@code hegel_printer_options_free}. */
    void printerOptionsFree(long options);

    /** {@code hegel_printer_free}. Freeing never discards document content. */
    void printerFree(long printer);

    /**
     * {@code hegel_printer_text}: unbreakable text, which must not contain newlines. The printer
     * calls return the raw rc: {@link Abi#E_INVALID_HANDLE} once the region is dead.
     */
    int printerText(long printer, String text);

    /** {@code hegel_printer_breakable}: {@code sep} when the enclosing group fits, a line break when not. */
    int printerBreakable(long printer, String sep);

    /** {@code hegel_printer_hard_break}: an unconditional newline. */
    int printerHardBreak(long printer);

    /**
     * {@code hegel_printer_if_break}: {@code text}, which must not contain newlines, only when the
     * innermost open group breaks.
     */
    int printerIfBreak(long printer, String text);

    /**
     * {@code hegel_printer_comment}: attach {@code text}, the comment's full rendered form (such as
     * {@code "  // note"}), to the end of the current line, forcing every open group to break.
     */
    int printerComment(long printer, String text);

    /** {@code hegel_printer_shift_indent}: adjust the indentation of later break points by {@code delta}. */
    int printerShiftIndent(long printer, long delta);

    /** {@code hegel_printer_begin_group}: emit {@code open} and indent break points by {@code indent}. */
    int printerBeginGroup(long printer, long indent, String open);

    /** {@code hegel_printer_end_group}: close the innermost group and emit {@code close}. */
    int printerEndGroup(long printer, String close);

    /**
     * {@code hegel_printer_reflow} with default options: lay out a flat one-line representation
     * (a {@code toString()}) through groups recovered from its brackets.
     */
    int printerReflow(long printer, String text);

    /** {@code hegel_printer_begin_speculative}: buffer later writes until committed or aborted. */
    int printerBeginSpeculative(long printer);

    /** {@code hegel_printer_commit_speculative}: keep the innermost speculative region. */
    int printerCommitSpeculative(long printer);

    /** {@code hegel_printer_abort_speculative}: discard the innermost speculative region. */
    int printerAbortSpeculative(long printer);

    /**
     * {@code hegel_printer_deferred}: open a hole at {@code printer}'s current position. Returns the
     * raw rc ({@link Abi#E_INVALID_HANDLE} for a dead region) and on OK writes a caller-owned handle
     * onto the hole into {@code out[0]}; release it with {@link #printerFree}.
     */
    int printerDeferred(long printer, long[] out);

    /**
     * {@code hegel_printer_is_live}: whether {@code printer} can still be written to. Returns the
     * raw rc and on OK writes the answer into {@code out[0]}.
     */
    int printerIsLive(long printer, boolean[] out);

    /**
     * {@code hegel_printer_resolve}: splice every deferred region (a clone's output) in at its anchor
     * and seal the document, through its root handle. Returns the raw rc: {@link
     * Abi#E_INVALID_ARG} when there is nothing to resolve.
     */
    int printerResolve(long printer);

    /**
     * {@code hegel_printer_value}: read (and seal) the whole document through its root handle.
     * Returns the raw rc and on OK writes the text into {@code out[0]}.
     */
    int printerValue(long printer, String[] out);

    // Per-test-case draws. Each returns the raw rc.
    int generateBoolean(long tc, double p, boolean[] out);

    int generateInteger(long tc, long min, long max, long[] out);

    /**
     * {@code hegel_generate_integer_big}: an integer in {@code [min, max]}, for bounds outside the
     * {@code long} range. The bounds and the result are two's-complement <em>little-endian</em>
     * byte arrays, each non-empty; on OK {@code out[0]} receives the value's minimal encoding.
     */
    int generateIntegerBig(long tc, byte[] min, byte[] max, byte[][] out);

    int generateFloat(
            long tc,
            int width,
            double min,
            double max,
            boolean allowNan,
            boolean allowInfinity,
            boolean excludeMin,
            boolean excludeMax,
            double smallestNonzeroMagnitude,
            double[] out);

    int generateBytes(long tc, long minSize, long maxSize, byte[][] out);

    int generateString(long tc, long generator, String[] out);

    /**
     * {@code hegel_generate_date}: {@code options} is a handle from {@link #dateOptionsNew}, or
     * {@code 0} for every weekday and month.
     */
    int generateDate(long tc, LocalDate min, LocalDate max, long options, LocalDate[] out);

    /** {@code precision} is one of the {@code Abi.PRECISION_*} constants. */
    int generateTime(long tc, LocalTime min, LocalTime max, int precision, LocalTime[] out);

    /** {@code precision} is one of the {@code Abi.PRECISION_*} constants. */
    int generateDatetime(long tc, LocalDateTime min, LocalDateTime max, int precision, LocalDateTime[] out);

    /**
     * {@code hegel_generate_timestamp}: an instant of whole {@code precision} units, as seconds since
     * the epoch and a nanosecond adjustment, which is {@link Instant}'s own model.
     */
    int generateTimestamp(long tc, Instant min, Instant max, int precision, Instant[] out);

    /**
     * {@code hegel_generate_offset}: {@code granularity} is one of the {@code
     * Abi.OFFSET_GRANULARITY_*} constants. On OK the offset in seconds east of UTC is written to
     * {@code outSeconds[0]} and whether it is known to {@code outKnown[0]}; the unknown offset (RFC
     * 3339's {@code -00:00}) is drawn only with {@code allowUnknown} and reads as 0 seconds.
     */
    int generateOffset(
            long tc,
            int minSeconds,
            int maxSeconds,
            int granularity,
            boolean allowUnknown,
            int[] outSeconds,
            boolean[] outKnown);

    /**
     * {@code hegel_generate_duration}: the engine's seconds and nanoseconds share a sign, and a
     * {@link Duration} is normalised on the way in and out, so {@code -1.5s} crosses as {@code {-1,
     * -500000000}}.
     */
    int generateDuration(long tc, Duration min, Duration max, int precision, Duration[] out);

    /**
     * {@code hegel_validate_date}: whether {@link #generateDate} accepts these arguments. This and
     * the other {@code validate} functions draw nothing and need no test case; each returns {@code
     * Abi.OK}, or {@code Abi.E_INVALID_ARG} with the message its draw would report.
     */
    int validateDate(LocalDate min, LocalDate max, long options);

    /** {@code hegel_validate_time}: whether {@link #generateTime} accepts these arguments. */
    int validateTime(LocalTime min, LocalTime max, int precision);

    /** {@code hegel_validate_datetime}: whether {@link #generateDatetime} accepts these arguments. */
    int validateDatetime(LocalDateTime min, LocalDateTime max, int precision);

    /** {@code hegel_validate_timestamp}: whether {@link #generateTimestamp} accepts these arguments. */
    int validateTimestamp(Instant min, Instant max, int precision);

    /** {@code hegel_validate_offset}: whether {@link #generateOffset} accepts these arguments. */
    int validateOffset(int minSeconds, int maxSeconds, int granularity, boolean allowUnknown);

    /** {@code hegel_validate_duration}: whether {@link #generateDuration} accepts these arguments. */
    int validateDuration(Duration min, Duration max, int precision);

    /**
     * {@code hegel_generate_timezone}: on OK the drawn IANA name, copied out of the engine's owned
     * string, is written to {@code out[0]}.
     */
    int generateTimezone(long tc, long spec, String[] out);

    /** A drawn zoned datetime: {@code hegel_zoned_datetime_t} plus the zone name the draw reports. */
    record ZonedDatetime(
            String zone,
            LocalDateTime civil,
            int offsetSeconds,
            boolean offsetKnown,
            boolean fold,
            int kind,
            int offsetBefore,
            int offsetAfter,
            Instant timestamp) {}

    /** {@code hegel_generate_zoned_datetime}: on OK the value is written to {@code out[0]}. */
    int generateZonedDatetime(long tc, long tzSpec, long zonedSpec, ZonedDatetime[] out);

    /**
     * {@code hegel_generate_zoned_datetime_for_zone}: a zoned datetime in the zone {@code name} of
     * {@code source} (or with {@code 0} of the process's default zone source as it is at this
     * call), recording no choice for the zone. A name the source does not know is {@link
     * Abi#E_INVALID_ARG}; a zone with no value in the bounds is {@link Abi#E_ASSUME}. On OK the
     * value, whose zone is {@code name}, is written to {@code out[0]}.
     */
    int generateZonedDatetimeForZone(long tc, long source, String name, long zonedSpec, ZonedDatetime[] out);

    /**
     * {@code hegel_generate_span}: on OK the ten unit values of the {@code hegel_span_t}, years
     * first and nanoseconds last ({@code Abi.SPAN_UNIT_*} order), are written to {@code out10}.
     */
    int generateSpan(long tc, long spec, long[] out10);

    // Date options, time zone specs, zoned specs and span specs. Constructors write the new handle
    // (0 on failure) and return the raw rc; a setter that can reject its argument returns the raw rc
    // (INVALID_ARG leaves the spec as it was) and checks that argument alone; the *Validate calls
    // return the raw rc of the checks that involve several settings, which a draw makes too; the
    // frees and the setters that cannot fail follow the infrastructure convention.
    int dateOptionsNew(long[] out);

    void dateOptionsFree(long options);

    /** {@code mask} has bit 0 for Monday through bit 6 for Sunday. */
    int dateOptionsSetWeekdays(long options, int mask);

    /** {@code mask} has bit 0 for January through bit 11 for December. */
    int dateOptionsSetMonths(long options, int mask);

    int timezoneSpecNew(long[] out);

    void timezoneSpecFree(long spec);

    /**
     * {@code hegel_timezone_spec_set_names}: each name exactly as the spec's zone source spells it.
     * Whether the source knows them is checked by {@link #timezoneSpecValidate} and the first draw.
     */
    int timezoneSpecSetNames(long spec, List<String> names);

    void timezoneSpecSetLinks(long spec, boolean links);

    void timezoneSpecSetLegacy(long spec, boolean legacy);

    /**
     * {@code hegel_timezone_spec_validate}: read the source's names and build the set of allowed
     * ones, as the first draw would. {@link Abi#E_INVALID_ARG} for a listed name the source lacks,
     * for a spec that allows no name and for a loader that fails.
     */
    int timezoneSpecValidate(long spec);

    int zonedSpecNew(long[] out);

    void zonedSpecFree(long spec);

    int zonedSpecSetCivilBounds(long spec, LocalDateTime min, LocalDateTime max);

    int zonedSpecSetInstantBounds(long spec, Instant min, Instant max);

    int zonedSpecSetPrecision(long spec, int precision);

    /** {@code imaginary} is {@code Abi.IMAGINARY_ALLOW} or {@code Abi.IMAGINARY_AVOID}. */
    int zonedSpecSetImaginary(long spec, int imaginary);

    /** {@code ambiguous} is one of the {@code Abi.AMBIGUOUS_*} constants. */
    int zonedSpecSetAmbiguous(long spec, int ambiguous);

    /**
     * {@code hegel_zoned_spec_validate}: {@link Abi#E_INVALID_ARG} for a spec given both civil and
     * instant bounds, or whose civil bounds hold no value at its precision.
     */
    int zonedSpecValidate(long spec);

    int spanSpecNew(long[] out);

    void spanSpecFree(long spec);

    /** {@code unit} is one of the {@code Abi.SPAN_UNIT_*} constants. */
    int spanSpecSetUnitBounds(long spec, int unit, long min, long max);

    /** {@code sign} is one of the {@code Abi.SPAN_SIGN_*} constants. */
    int spanSpecSetSign(long spec, int sign);

    /** {@code hegel_span_spec_validate}: {@link Abi#E_INVALID_ARG} for bounds the sign policy excludes. */
    int spanSpecValidate(long spec);

    /**
     * {@code hegel_timezone_spec_set_source}: draw from, and evaluate with, the zone source {@code
     * source} (a handle from {@link #zoneSourceNew} or {@link #zoneSourceBundled}), or with {@code
     * 0} the process's default source as it is now. The source is not read here.
     */
    int timezoneSpecSetSource(long spec, long source);

    /**
     * What {@code hegel_timezone_info_in} knows about a name: whether the source knows it, the
     * primary zone it resolves to ({@code ""} when not known), whether it is a link, its shrink
     * rank and its {@code Abi.TIMEZONE_TAG_*} bits.
     */
    record TimezoneInfo(boolean known, String primaryName, boolean link, int rank, int tags) {}

    /**
     * {@code hegel_timezone_info_in}: a query of {@code source}, or with {@code 0} of the process's
     * default zone source, never a draw. An unknown name reports {@code known} false; a source
     * whose loader fails returns {@link Abi#E_INVALID_ARG}. On OK the description is written to
     * {@code out[0]}.
     */
    int timezoneInfo(long source, String name, TimezoneInfo[] out);

    /** {@code hegel_timezone_offset_t}: the offset in force at an instant. */
    record TimezoneOffset(int offsetSeconds, boolean offsetKnown, boolean isDst, String abbreviation) {}

    /**
     * {@code hegel_timezone_offset_at_in}: the offset {@code name} has in force at {@code instant}
     * in {@code source}, or with {@code 0} the process's default zone source. On OK the offset is
     * written to {@code out[0]}.
     */
    int timezoneOffsetAt(long source, String name, Instant instant, TimezoneOffset[] out);

    /**
     * {@code hegel_timezone_resolution_t}: how a wall-clock time resolves in a zone. {@code kind}
     * is one of the {@code Abi.TIMEZONE_KIND_*} constants.
     */
    record TimezoneResolution(
            int kind, int offsetBefore, int offsetAfter, int offsetSeconds, boolean offsetKnown, Instant timestamp) {}

    /**
     * {@code hegel_timezone_resolve_in}: classify {@code civil} in {@code name} and resolve it to an
     * instant, against {@code source} or with {@code 0} the process's default zone source. On OK
     * the resolution is written to {@code out[0]}.
     */
    int timezoneResolve(long source, String name, LocalDateTime civil, TimezoneResolution[] out);

    // Zone sources. Constructors write the new handle (0 on failure) and return the raw rc; so do
    // the calls that add data, which reject malformed data with INVALID_ARG. The free,
    // zoneSourceVersion and setDefaultZoneSource follow the infrastructure convention.

    /** {@code hegel_zone_type_t}: a local time type, as seconds east of UT, a DST flag and an abbreviation. */
    record ZoneType(int utoff, boolean isDst, String abbreviation) {}

    /** {@code hegel_zone_transition_t}: from {@code instant} (Unix seconds) on, {@code type} is in force. */
    record ZoneTransition(long instant, ZoneType type) {}

    /**
     * {@code hegel_zone_rule_date_t}: when a yearly rule's transition happens. {@code kind} is one
     * of the {@code Abi.ZONE_RULE_DAY_*} constants; {@code time} is in seconds after local midnight
     * of the named day, in the offset in force before the transition.
     */
    record ZoneRuleDate(int kind, int day, int month, int week, int weekday, int time) {}

    /**
     * {@code hegel_zone_data_t}: a zone's data as fields. {@code after} is one of the {@code
     * Abi.ZONE_AFTER_*} constants; {@code standard}, {@code hasDst}, {@code dst}, {@code dstStart}
     * and {@code dstEnd} are read for {@link Abi#ZONE_AFTER_RULE} and {@code lastYear} for {@link
     * Abi#ZONE_AFTER_INFER}, but none may be null.
     */
    record ZoneData(
            ZoneType initial,
            List<ZoneTransition> transitions,
            int after,
            ZoneType standard,
            boolean hasDst,
            ZoneType dst,
            ZoneRuleDate dstStart,
            ZoneRuleDate dstEnd,
            int lastYear) {}

    /**
     * {@code hegel_zone_loader_t}: adds the data of {@code name} to {@code source} (a handle valid
     * for the call only, never freed) with the {@code zoneSourceAdd*} methods, or adds nothing for
     * a name it does not know. Called on whichever thread draws or queries, during that call; the
     * binding's calls made from it report to the context libhegel passed the loader. Throwing fails
     * the draw or query with the exception's message.
     */
    @FunctionalInterface
    interface ZoneLoader {
        void load(long source, String name);
    }

    /** {@code hegel_zone_offset_fn_t}: the type in force at {@code instant} (Unix seconds); throwing fails the probe. */
    @FunctionalInterface
    interface ZoneOffsetOracle {
        ZoneType typeAt(long instant);
    }

    /**
     * {@code hegel_zone_next_transition_fn_t}: the first instant after {@code after} at which the
     * type in force changes, or empty when it never changes again; throwing fails the probe.
     */
    @FunctionalInterface
    interface ZoneTransitionOracle {
        OptionalLong nextTransition(long after);
    }

    /** {@code hegel_zone_source_new}: an empty source; on OK {@code out[0]} receives the handle. */
    int zoneSourceNew(long[] out);

    /** {@code hegel_zone_source_bundled}: a handle on the engine's bundled database. */
    int zoneSourceBundled(long[] out);

    /** {@code hegel_zone_source_free}: the source lives on while it is the default or a spec's. */
    void zoneSourceFree(long source);

    /** {@code hegel_zone_source_add_tzif}: add {@code name} from the contents of a TZif file. */
    int zoneSourceAddTzif(long source, String name, byte[] tzif);

    /** {@code hegel_zone_source_add_zone}: add {@code name} from its data as fields. */
    int zoneSourceAddZone(long source, String name, ZoneData data);

    /**
     * {@code hegel_zone_source_add_oracle}: add {@code name} by probing {@code typeAt} (and {@code
     * nextTransition}, or with {@code null} by sampling daily) over the years {@code firstYear} to
     * {@code lastYear}; {@code after} is {@link Abi#ZONE_AFTER_HOLD} or {@link
     * Abi#ZONE_AFTER_INFER}. The oracles are called on this thread during the call only.
     */
    int zoneSourceAddOracle(
            long source,
            String name,
            ZoneOffsetOracle typeAt,
            ZoneTransitionOracle nextTransition,
            int firstYear,
            int lastYear,
            int after);

    /** {@code hegel_zone_source_add_link}: make {@code name} a link to {@code target}. */
    int zoneSourceAddLink(long source, String name, String target);

    /** {@code hegel_zone_source_declare}: names the source knows whose data comes later. */
    int zoneSourceDeclare(long source, List<String> names);

    /**
     * {@code hegel_zone_source_set_loader}: {@code loader} supplies the data of a name the first
     * time a draw or query needs it; {@code null} removes it. The binding keeps the loader
     * reachable until the engine drops it (when another loader replaces it, when the last
     * reference to the source goes, or before this call returns when it fails) and then calls
     * {@code release}, exactly once and on whichever thread the engine drops it on; {@code release}
     * may be {@code null}, and is ignored with a {@code null} loader.
     */
    int zoneSourceSetLoader(long source, ZoneLoader loader, Runnable release);

    /** {@code hegel_zone_source_set_version}: record which release of its database a source holds. */
    int zoneSourceSetVersion(long source, String version);

    /** {@code hegel_zone_source_version}: the release a source holds, or {@code ""} when none was recorded. */
    String zoneSourceVersion(long source);

    /**
     * {@code hegel_set_default_zone_source}: the source specs built from now on draw from and the
     * queries given {@code 0} ask; {@code 0} restores the bundled database.
     */
    void setDefaultZoneSource(long source);

    /** On OK writes the UUID's 16 big-endian bytes into {@code out16}. */
    int generateUuid(long tc, int version, boolean hasVersion, byte[] out16);

    /** On OK writes the address's 4 network-order bytes into {@code out4}. */
    int generateIpv4(long tc, byte[] out4);

    /** On OK writes the address's 16 network-order bytes into {@code out16}. */
    int generateIpv6(long tc, byte[] out16);

    // String-generator handles. Constructors return the raw rc (INVALID_ARG for a configuration
    // that is rejected, e.g. an empty alphabet with max_size > 0); handles are released with
    // stringGeneratorFree.
    int stringGeneratorText(
            long minSize,
            long maxSize,
            String codec,
            long minCodepoint,
            long maxCodepoint,
            List<String> categories,
            List<String> excludeCategories,
            String includeCharacters,
            String excludeCharacters,
            long[] out);

    /**
     * {@code hegel_string_generator_regex}. The pattern crosses as a length-delimited UTF-8 buffer,
     * so it may contain the NUL character, which Python's {@code re} accepts.
     */
    int stringGeneratorRegex(String pattern, boolean fullmatch, long alphabet, long[] out);

    int stringGeneratorEmail(long[] out);

    int stringGeneratorUrl(long[] out);

    int stringGeneratorDomain(long maxLength, long[] out);

    void stringGeneratorFree(long generator);

    /**
     * {@code hegel_grammar_builder_new}: start gathering a grammar in Lark's syntax and the files
     * its {@code %import}s need. Returns the raw rc ({@link Abi#E_INVALID_ARG} for a grammar that
     * does not parse); {@code out[0]} receives the handle on {@link Abi#OK} and {@code 0}
     * otherwise. Release it with {@link #grammarBuilderFree}.
     */
    int grammarBuilderNew(String text, long[] out);

    /**
     * {@code hegel_grammar_builder_file}: the path of the {@code index}-th file the grammar needs.
     * Returns the raw rc: {@link Abi#E_NOT_FOUND} past the end of the list, which grows as files
     * are provided. {@code outPath[0]} receives the path on {@link Abi#OK} and {@code null}
     * otherwise.
     */
    int grammarBuilderFile(long builder, long index, String[] outPath);

    /**
     * {@code hegel_grammar_builder_provide}: supply the {@code index}-th file's text, or {@code
     * null} for a missing file. Returns the raw rc ({@link Abi#E_INVALID_ARG} for text that does
     * not parse, or a missing file with no bundled grammar to stand in for it).
     */
    int grammarBuilderProvide(long builder, long index, String text);

    /** {@code hegel_grammar_builder_free}. {@code 0} is a no-op. */
    void grammarBuilderFree(long builder);

    /**
     * {@code hegel_grammar_new}: compile the gathered grammar. {@code start} is the rule to
     * generate ({@code null} for {@code start}), {@code maxSize} and {@code maxDepth} take the
     * engine's defaults at {@code 0}, {@code alphabet} is a text generator handle or {@code 0}, and
     * {@code explicitNames} are the terminals whose values the caller supplies through a grammar
     * draw. Returns the raw rc ({@link Abi#E_INVALID_ARG} with the engine's description of what
     * is wrong); {@code out[0]} receives the handle on {@link Abi#OK} and {@code 0} otherwise.
     * Release it with {@link #grammarFree} once no draw uses it.
     */
    int grammarNew(
            long builder,
            String start,
            long maxSize,
            int maxDepth,
            long alphabet,
            List<String> explicitNames,
            long[] out);

    /** {@code hegel_grammar_free}. {@code 0} is a no-op. */
    void grammarFree(long grammar);

    /**
     * {@code hegel_grammar_draw_new}: start a draw of a string of {@code grammar} of at most
     * {@code maxSize} characters, the explicit terminals' values included ({@code 0} for the
     * grammar's own cap). The handle borrows the grammar; release it with {@link
     * #grammarDrawFree}.
     */
    long grammarDrawNew(long grammar, long maxSize);

    /**
     * {@code hegel_grammar_draw_next}: advance the draw, drawing from {@code tc}. Returns the raw
     * rc: {@link Abi#OK} when a value is due for the explicit terminal whose index {@code
     * outTerminal[0]} receives, {@link Abi#E_NOT_FOUND} when the string is complete, or the
     * test-case codes a draw returns ({@link Abi#E_ASSUME}, {@link Abi#E_STOP_TEST}, ...).
     */
    int grammarDrawNext(long tc, long draw, long[] outTerminal);

    /** {@code hegel_grammar_draw_provide}: the value of the terminal last asked for. Returns the raw rc. */
    int grammarDrawProvide(long draw, String value);

    /**
     * {@code hegel_grammar_draw_result}: the finished string, once {@link #grammarDrawNext} has
     * returned {@link Abi#E_NOT_FOUND}. Returns the raw rc ({@link Abi#E_NOT_COMPLETE} before
     * then); on OK {@code out[0]} receives the string.
     */
    int grammarDrawResult(long draw, String[] out);

    /** {@code hegel_grammar_draw_free}. {@code 0} is a no-op. */
    void grammarDrawFree(long draw);

    // Structure: spans, collections, pools, state machines. Each returns the raw rc.
    int startSpan(long tc, long label);

    int stopSpan(long tc, boolean discard);

    int newCollection(long tc, long minSize, long maxSize, long[] outId);

    int collectionMore(long tc, long id, boolean[] outMore);

    int collectionReject(long tc, long id, String why);

    /**
     * {@code hegel_collection_free}: release a collection handle from {@link #newCollection}. The
     * handle is independent of its test case and run, so this is safe at any point, including after
     * the case was concluded; each handle must be freed exactly once. {@code 0} is a no-op.
     */
    void collectionFree(long id);

    /**
     * {@code hegel_new_repeat}: start the engine-driven loop behind {@code TestCase.repeat} on
     * {@code tc}, writing its handle to {@code outId}; release it with {@link #repeatFree}.
     */
    int newRepeat(long tc, long[] outId);

    /** {@code hegel_repeat_more}: whether the engine wants another repetition of the loop. */
    int repeatMore(long tc, long id, boolean[] outMore);

    /**
     * {@code hegel_repeat_failed}: report that the repetition just run failed, before the failure
     * propagates out of the loop.
     */
    int repeatFailed(long tc, long id);

    /**
     * {@code hegel_repeat_free}: release a repeat handle from {@link #newRepeat}. The handle is
     * independent of its test case and run, so this is safe at any point; each handle must be freed
     * exactly once. {@code 0} is a no-op.
     */
    void repeatFree(long id);

    int newPool(long tc, long[] outId);

    int poolAdd(long tc, long poolId, long[] outVariableId);

    int poolGenerate(long tc, long poolId, boolean consume, long[] outVariableId);

    /**
     * {@code hegel_pool_restore}: put back {@code variableId}, which a consuming {@link
     * #poolGenerate} removed, so it can be drawn again. Returns {@link Abi#E_INVALID_ARG} when it
     * is not a consumed variable of the pool.
     */
    int poolRestore(long tc, long poolId, long variableId);

    /**
     * {@code hegel_pool_free}: release a pool handle from {@link #newPool}. Safe at any point
     * relative to freeing the test case or the run, provided no pool operation is in flight on
     * another thread; each handle must be freed exactly once. {@code 0} is a no-op.
     */
    void poolFree(long poolId);

    /**
     * {@code hegel_new_state_machine}: an empty machine with its concurrency bounds and step count.
     * Declare its rules and invariants with {@link #stateMachineAddRule} and {@link
     * #stateMachineAddInvariant}, then seal them with {@link #stateMachineStart}. The engine draws
     * the concurrency level in {@code [minConcurrency, maxConcurrency]} when the machine starts and
     * may redraw it between rounds; pass {@code 1, 1} for a sequential machine. {@code stepCount}
     * is the target number of counted rounds per test case (at least 1; the engine has no default,
     * and 50 is the conventional choice).
     */
    int newStateMachine(long tc, long minConcurrency, long maxConcurrency, long stepCount, long[] outId);

    /**
     * {@code hegel_state_machine_add_rule}: declares the next rule, whose index is the number of
     * rules declared before it. {@code weight} is its selection weight relative to the other
     * enabled rules of the current group, finite and strictly positive ({@code 1.0} for an
     * unweighted rule); {@code groups} lists the ids of the concurrency groups it belongs to — at
     * least one, distinct, any value but {@link Abi#STATE_MACHINE_DONE}.
     */
    int stateMachineAddRule(long tc, long stateMachineId, String name, double weight, long[] groups);

    /**
     * {@code hegel_state_machine_add_invariant}: declares the next invariant, whose index is the
     * number of invariants declared before it; {@code alwaysCheck} makes {@link
     * #stateMachineShouldCheckInvariant} answer true for it unconditionally.
     */
    int stateMachineAddInvariant(long tc, long stateMachineId, String name, boolean alwaysCheck);

    /**
     * {@code hegel_state_machine_start}: seals the declared rules and invariants and writes {@code
     * maxConcurrency}, the number of workers to run for the whole test case, into {@code
     * outConcurrency}.
     */
    int stateMachineStart(long tc, long stateMachineId, long[] outConcurrency);

    /**
     * The id of the group current for the new round, or {@link Abi#STATE_MACHINE_DONE}. On a new
     * round {@code outConcurrency[0]} receives the round's concurrency level: how many workers the
     * engine hands rules to.
     */
    int stateMachineNextGroup(long tc, long stateMachineId, long[] outGroupId, long[] outConcurrency);

    /** {@code outRuleIndex[0]} receives the rule index, or {@link Abi#STATE_MACHINE_DONE}. */
    int stateMachineNextRule(long tc, long stateMachineId, long workerIndex, long[] outRuleIndex);

    int stateMachineRuleRejected(long tc, long stateMachineId, long workerIndex);

    int stateMachineShouldCheckInvariant(long tc, long stateMachineId, long invariantIndex, boolean[] outShouldCheck);

    /** {@code hegel_state_machine_free}: the handle is independent of its test case and run. */
    void stateMachineFree(long stateMachineId);

    /** {@code hegel_new_recursion}: {@code out[0]} receives the handle, freed with {@link #recursionFree}. */
    int newRecursion(long tc, long maxDepth, long maxLeaves, long[] out);

    /** {@code hegel_recursion_branch}: whether the sub-value at {@code depth} is a branch. */
    int recursionBranch(long tc, long recursion, long depth, boolean[] outBranch);

    /** {@code hegel_recursion_leaf}: {@link Abi#E_RETRY} when the attempt outgrew its budget. */
    int recursionLeaf(long tc, long recursion);

    /** {@code hegel_recursion_retry}: {@link Abi#E_ASSUME} when the attempts are exhausted. */
    int recursionRetry(long tc, long recursion);

    /** {@code hegel_recursion_finish}: {@link Abi#E_RETRY} when the attempt was mispriced. */
    int recursionFinish(long tc, long recursion);

    /** {@code hegel_recursion_free}: safe at any point; each handle is freed exactly once. {@code 0} is a no-op. */
    void recursionFree(long recursion);

    /**
     * {@code hegel_pause_faults}: pause fault injection on this test case until the matching
     * {@link #unpauseFaults}. Inside Antithesis this asks the fuzzer to stop injecting faults for
     * the duration of a stateful invariant; elsewhere it only validates the handle.
     */
    int pauseFaults(long tc);

    /** {@code hegel_unpause_faults}: resume fault injection paused by {@link #pauseFaults}. */
    int unpauseFaults(long tc);

    /**
     * {@code hegel_antithesis_setup_complete}: tell Antithesis that setup is over, then wait for the
     * first rollout. Does nothing outside Antithesis. The engine always reports success.
     */
    void antithesisSetupComplete();

    int target(long tc, double value, String label);

    /** {@code hegel_event}: record {@code label} for the end-of-run statistics report. */
    int event(long tc, String label);

    /** {@code hegel_event_value}: record a finite numeric observation under {@code label}. */
    int eventValue(long tc, double value, String label);

    /**
     * {@code hegel_mark_complete}: complete the case with {@code status}. For {@link
     * Abi#STATUS_INTERESTING}, {@code origin} identifies the bug (failures with equal origins are
     * shrunk together), {@code summary} is the failure in one line without newlines (required when
     * {@link #testCaseWantsOutput}; printed after the case in a verbose run), and {@code detail} is
     * the complete diagnostic, stack trace included (required when {@link #testCaseWantsDetail};
     * printed at debug verbosity and kept for {@link #failureDiagnostic}). All three are {@code
     * null} for any other status. Returns the raw rc: {@link Abi#E_INVALID_ARG}, with the
     * argument named in {@link #lastErrorMessage()}, for a call that leaves out what the engine
     * needs, which completes nothing.
     */
    int markComplete(long tc, int status, String origin, String summary, String detail);

    // Results.
    int runResultStatus(long result);

    /** The run-level error message, or {@code null} when the run completed normally. */
    String runResultError(long result);

    /**
     * {@code hegel_run_result_error_kind}: why the run errored, one of the {@code Abi.RUN_ERROR_*}
     * values ({@link Abi#RUN_ERROR_NONE} unless its status is {@link Abi#RUN_STATUS_ERROR}). For
     * {@link Abi#RUN_ERROR_HEALTH_CHECK}, {@code outHealthCheck[0]} receives the {@code Abi.HC_*}
     * bit of the check that failed; for every other kind it receives {@code 0}.
     */
    int runResultErrorKind(long result, int[] outHealthCheck);

    long runResultFailureCount(long result);

    /**
     * The reproduce blob of the {@code index}-th distinct failure, or {@code null} if libhegel
     * produced none for it.
     */
    String failureBlob(long result, long index);

    /** The origin string the shrinker grouped the {@code index}-th distinct failure under. */
    String failureOrigin(long result, long index);

    /**
     * {@code hegel_failure_caveat}: the {@code index}-th distinct failure's confirmation caveat — its
     * standing under the run's nondeterministic handling, quoting the run's replay evidence — or
     * {@code null} for a deterministic failure.
     */
    String failureCaveat(long result, long index);

    /** {@code hegel_label_from_name}: the span label for a generator identified by {@code name}. */
    long labelFromName(String name);

    /** {@code hegel_label_combine}: the span label for a generator built from {@code labels}, in order. */
    long labelCombine(long[] labels);

    /**
     * {@code hegel_failure_output}: what the {@code index}-th distinct failure's latest failing
     * execution stamped for capture printed into the engine's document, lines joined with {@code
     * \n} ({@code ""} when it printed nothing), or {@code null} when no such execution failed there
     * (or the run was quiet).
     */
    String failureOutput(long result, long index);

    /**
     * {@code hegel_failure_diagnostic}: the {@code detail} the execution {@link #failureOutput}
     * reports passed to {@link #markComplete}, or {@code null} when there is no such execution.
     */
    String failureDiagnostic(long result, long index);

    // Diagnostics.
    String lastErrorMessage();

    /**
     * {@code hegel_context_free} on the calling thread's error context, if it has one. A binding
     * creates a context lazily for each thread that calls into the engine, and must free it once
     * the thread has ended even if the thread never calls this, since user threads draw through
     * {@code TestCase} forks without knowing about contexts. A thread that is about to end may call
     * this to free its context at once rather than when the thread is collected. A later call on
     * the same thread creates a fresh context.
     */
    void releaseThreadContext();

    String version();

    /** {@code hegel_tzdb_version}: the IANA release of the time zone database bundled in the engine. */
    String tzdbVersion();
}
