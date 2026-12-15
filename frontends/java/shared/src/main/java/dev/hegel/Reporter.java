package dev.hegel;

import java.io.PrintStream;

/**
 * Receives everything a run has to say: engine output, per-case progress, the draws and notes of
 * each minimal counterexample, and the final verdict.
 *
 * <p>Hegel itself never writes to {@code System.out} or {@code System.err}; all output goes through
 * the run's reporter. The default, {@link #printing(PrintStream) Reporter.printing(System.err)},
 * prints the classic report (each top-level draw as {@code var x_1 = 42;}, notes, and reproduce blobs).
 * A frontend built on top of Hegel — another JVM language, a custom test runner — supplies its own
 * implementation to route output through its logging, or {@link #silent()} to consume the {@link
 * RunReport} returned by {@link Hegel#run} instead.
 *
 * <p>Every method has a no-op default, so an implementation overrides only what it needs. Callbacks
 * are invoked on the thread that drives the run, in this order: {@link #runStarted}, then for each
 * case the engine runs {@link #caseStarted} / {@link #caseFinished} (with {@link #engineOutput}
 * lines interleaved as the engine emits them: when the run is {@linkplain Verbosity#VERBOSE
 * verbose}, the case's rendered output just before {@link #caseFinished}); on a
 * failed run {@link #failuresFound}, then for each distinct counterexample the replay of its
 * captured report ({@link #caseStarted} with {@code finalReplay = true}, the {@link #caseOutput}
 * lines rendered on the failing execution the engine stamped for capture, {@link #caseFinished})
 * followed by {@link #failure}; and finally {@link #runFinished}. A reporter is per run: two concurrent runs never
 * share one unless the caller passes the same instance to both.
 */
public interface Reporter {
    /**
     * The run is about to start under {@code settings}.
     *
     * @param settings the run's configuration
     */
    default void runStarted(Settings settings) {}

    /**
     * One line of engine output: progress at higher {@link Verbosity} levels, health-check notices,
     * shrinker traces, and on a {@linkplain Verbosity#VERBOSE verbose} run a one-line summary of
     * each failing case (its exception and the line of the test it was thrown from, after its draws
     * and notes, before {@link #caseFinished}; at {@link Verbosity#DEBUG} its full stack trace
     * instead) and a {@code Test case stopped: ...} line for each case rejected by an assumption or
     * out of data. Lines arrive without a trailing newline.
     *
     * @param line the line
     */
    default void engineOutput(String line) {}

    /**
     * The test body is about to run against a case ({@code finalReplay = false}), or the runner is
     * about to replay the captured output of a counterexample it reports ({@code
     * finalReplay = true}; no body runs).
     *
     * @param finalReplay {@code true} for the replay of a reported counterexample's capture, {@code
     *     false} for a live case
     */
    default void caseStarted(boolean finalReplay) {}

    /**
     * One line of a case's rendered output: its top-level {@link TestCase#draw(Generator, String)
     * draws} as {@code var label_N = value;} (each use of a label numbered in turn: {@code x_1},
     * {@code x_2}, ...; {@code draw_N} for the N-th unlabelled draw), its {@link
     * TestCase#note(String) notes}, and a stateful machine's steps, laid out by the engine — long
     * values broken over several lines, a concurrent worker's lines stamped {@code [worker N
     * +X.XXXms]}. Called for the replay of a reported counterexample's capture, and, when the run's
     * {@link Verbosity} is {@code VERBOSE} or higher, for every explicit example once its body has
     * finished; the engine prints a generated case's output itself, through {@link #engineOutput}.
     * Lines arrive without a trailing newline.
     *
     * @param line the line
     * @param finalReplay as in {@link #caseStarted}
     */
    default void caseOutput(String line, boolean finalReplay) {}

    /**
     * The test body finished against a case and the outcome was reported to the engine, or the
     * replay of a reported counterexample's capture is complete (always {@link
     * CaseOutcome#INTERESTING}).
     *
     * @param outcome how the case concluded
     * @param finalReplay as in {@link #caseStarted}
     */
    default void caseFinished(CaseOutcome outcome, boolean finalReplay) {}

    /**
     * The run's verdict is FAILED. Called once, before the counterexamples are reported.
     *
     * @param count the number of distinct failures (by origin) that will be reported
     */
    default void failuresFound(int count) {}

    /**
     * A counterexample's captured report was replayed.
     *
     * @param failure the failure, carrying the captured exception, draws and output, the engine's
     *     caveat for a nondeterministic failure, and the reproduce blob if there is one
     */
    default void failure(Failure failure) {}

    /**
     * The run is over. Called exactly once per run, last, whether it passed, failed, or errored.
     *
     * @param report the report {@link Hegel#run} is about to return
     */
    default void runFinished(RunReport report) {}

    /**
     * The classic printed report: engine output, each reported draw as {@code var label_N = value;},
     * notes, a header when several distinct failures are reported, a {@code note:} line with the
     * engine's caveat for a nondeterministic failure, and a copy-pasteable reproducer when {@link
     * Settings#printBlob(boolean)} is on and the failure has a blob. Honours {@link
     * Settings#verbosity}: {@link Verbosity#QUIET} prints no draws, notes or caveats at all, {@link
     * Verbosity#VERBOSE} prints draws and notes for every case, and why a case stopped short of
     * its end ({@code Test case stopped: failed assumption}, {@code Test case stopped: out of
     * data}).
     *
     * @param out where to print
     * @return a printing reporter
     */
    static Reporter printing(PrintStream out) {
        return new PrintingReporter(out);
    }

    /**
     * A reporter that ignores everything. Pair it with {@link Hegel#run} to consume the {@link
     * RunReport} programmatically. The run gets no output destination, so the engine renders
     * nothing for it whatever the run's {@link Verbosity}.
     *
     * @return a no-op reporter
     */
    static Reporter silent() {
        return SilentReporter.INSTANCE;
    }
}
