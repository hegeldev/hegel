package dev.hegel;

import dev.hegel.lowlevel.Libhegel;
import dev.hegel.lowlevel.LibhegelException;
import java.math.BigInteger;
import java.time.Duration;
import java.time.Instant;
import java.time.LocalDate;
import java.time.LocalDateTime;
import java.time.LocalTime;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.function.Function;
import java.util.function.IntFunction;
import java.util.function.Supplier;

/**
 * The handle a property test body uses to draw values and steer the engine.
 *
 * <p>An instance is supplied to the test body for each case the engine runs. Draw values with
 * {@link #draw(Generator)}, reject uninteresting inputs with {@link #assume(boolean)}, attach debug
 * context with {@link #note(String)}, and guide the search with {@link #target(double)}.
 *
 * <p>On an execution whose output the engine will use — the final replay of a minimal failing
 * example among them, and every execution of a {@linkplain Verbosity#VERBOSE
 * verbose} run, each top-level {@code draw} is printed as {@code var x_1 = 42;} and each note as its
 * text into the engine's document for the case, which lays out long values over several lines and
 * attributes concurrent workers' lines. The generator prints the value as it draws it (see {@link
 * PrintableGenerator}), so {@code draw} needs a printable generator; {@link #drawSilent} draws from
 * any generator and prints nothing. If the case fails and the engine reports that failure, the
 * run's {@link Reporter} receives the rendered lines and the resulting {@link Failure} carries
 * them, so the counterexample is readable. Each use of a label is numbered in turn ({@code x_1},
 * {@code x_2}, {@code x_3}); unlabelled draws are {@code draw_1}, {@code draw_2}, ...
 *
 * <p>Every draw runs its generator inside a span labelled with the generator's {@link
 * Generator#label() label}, so the engine can shrink the structure a composite generator builds
 * from the parts it draws through {@link #drawSilent} and {@link #drawAndPrint}.
 */
public final class TestCase {
    /** The handle this instance draws through; {@link #repeat} swaps in a block for each repetition. */
    private DataSource source;
    /** What every handle of one test case shares: the capture decision, draw names and draws. */
    private final Shared shared;
    /** The example an explicit test case draws from; {@code null} for a generated one. */
    private final ExplicitDraws explicit;
    /** This handle's printer onto its own print region, fetched on its first printed draw. */
    private PrettyPrinter printer;
    /** The naming scope of this handle's draws, shared with its clones and {@link #repeat}'s repetitions. */
    private Names names;
    /** Whether this is a {@link #block} handle, freed by {@link #endBlock()} unless {@link #pin pinned}. */
    private final boolean scoped;

    private boolean pinned;

    private int drawDepth;
    /** The timing a stateful rule's draws on this handle are added to, in place of each draw's own. */
    private String timingKey;
    /** Seconds this handle's observed draws have taken. */
    private double drawSeconds;

    /**
     * A scope draw names are numbered in: each use of a label is numbered in turn ({@code x_1},
     * {@code x_2}, ...), and an unlabelled draw is {@code draw_N}, counting unlabelled draws only.
     * A test body, its clones and the repetitions of {@link #repeat} share one; each {@link #block}
     * opens a fresh one.
     */
    private static final class Names {
        private final Map<String, Integer> uses = new HashMap<>();

        synchronized String next(String label) {
            String base = label != null ? label : "draw";
            return base + "_" + uses.merge(base, 1, Integer::sum);
        }
    }

    /** The state every handle of one test case shares, whichever thread it is driven from. */
    private static final class Shared {
        /** Whether the engine stamped this execution for capture: its draws are recorded. */
        final boolean captured;
        /** Whether draws and notes are printed to the case's document at all. */
        final boolean emits;

        /** What this case adds to its observation; {@code null} when the engine does not observe it. */
        final CaseObservation observation;

        private final Map<String, Object> draws = new LinkedHashMap<>();
        /** Every clone and pinned block handle opened in the case, kept alive until the case is over. */
        private final List<TestCase> blocks = new ArrayList<>();
        /** The deferred printer regions opened in the case, kept alive until the case is over. */
        final PrettyPrinter.Regions regions = new PrettyPrinter.Regions();

        Shared(boolean captured, boolean emits, CaseObservation observation) {
            this.captured = captured;
            this.emits = emits;
            this.observation = observation;
        }

        /**
         * Record a draw under its printed name, or, when another scope's draw already took that
         * name, under the first of {@code name_2}, {@code name_3}, ... that is free.
         */
        synchronized void record(String name, Object value) {
            if (captured) {
                String key = name;
                for (int n = 2; draws.containsKey(key); n++) {
                    key = name + "_" + n;
                }
                draws.put(key, value);
            }
        }

        synchronized Map<String, Object> draws() {
            return new LinkedHashMap<>(draws);
        }

        synchronized void addBlock(TestCase block) {
            blocks.add(block);
        }

        synchronized List<TestCase> takeBlocks() {
            List<TestCase> taken = new ArrayList<>(blocks);
            blocks.clear();
            return taken;
        }
    }

    TestCase(DataSource source, boolean captured) {
        this(source, captured, captured);
    }

    TestCase(DataSource source, boolean captured, boolean emits) {
        this(source, new Shared(captured, emits, null), null, new Names(), false);
    }

    TestCase(DataSource source, boolean captured, CaseObservation observation) {
        this(source, new Shared(captured, captured, observation), null, new Names(), false);
    }

    private TestCase(DataSource source, Shared shared, ExplicitDraws explicit, Names names, boolean scoped) {
        this.source = source;
        this.shared = shared;
        this.explicit = explicit;
        this.names = names;
        this.scoped = scoped;
    }

    /** A test case whose draws take the values of an explicit example instead of drawing them. */
    static TestCase explicit(ExplicitDraws draws) {
        return new TestCase(ExplicitDraws.noEngine(), new Shared(true, false, null), draws, new Names(), false);
    }

    /**
     * A handle for concurrent worker {@code worker} to draw through for one round of a stateful
     * machine: an independent choice stream of the same case (see {@link DataSource#clone}) whose
     * output the engine stamps {@code [worker N +X.XXXms]} and anchors where the handle was made.
     * Release it with {@link #release()} once the round is over.
     */
    TestCase forWorker(int worker) {
        TestCase handle = new TestCase(source.clone(), shared, null, names, false);
        try {
            handle.setWorker(worker);
        } catch (RuntimeException e) {
            handle.release();
            throw e;
        }
        return handle;
    }

    /**
     * A handle for an indented section of this one's output, such as a stateful rule's body under
     * its heading: it draws from this handle's own choice stream (so the two must not be driven
     * concurrently), everything it prints lands in a block {@code indent} columns further in, and
     * its draws are named in a fresh scope. Free it with {@link #endBlock()} when the section ends.
     */
    TestCase block(long indent) {
        return new TestCase(source.block(indent), shared, null, new Names(), true);
    }

    /**
     * Free a handle from {@link #block} once its section has ended, unless something made in the
     * section keeps drawing through it ({@link #pin()}), in which case it lives until the case is over.
     */
    void endBlock() {
        if (!pinned) {
            release();
        }
    }

    /**
     * Keep this handle alive until the case is over, for an object made through it that draws
     * through it later, such as a {@link Pool}. Only a {@link #block} handle needs it; on any
     * other this does nothing.
     */
    void pin() {
        if (scoped && !pinned) {
            pinned = true;
            shared.addBlock(this);
        }
    }

    /** Free a handle from {@link #clone} or {@link #forWorker}, and its printer. */
    void release() {
        try {
            closePrinter();
        } finally {
            source.release();
        }
    }

    /**
     * Free this root handle's printer, every clone and pinned block handle opened in the case, with
     * their printers, and every deferred printer region. Called once the case is over, however its
     * body ended.
     */
    void releaseAll() {
        try {
            closePrinter();
            for (TestCase block : shared.takeBlocks()) {
                block.release();
            }
        } finally {
            shared.regions.freeAll();
        }
    }

    private void closePrinter() {
        if (printer != null) {
            PrettyPrinter p = printer;
            printer = null;
            p.free();
        }
    }

    /** Whether the engine will use this execution's output. */
    boolean wantsOutput() {
        return shared.captured;
    }

    /**
     * Draw a value from {@code generator}, printing it in the counterexample output. The generator
     * must be a {@link PrintableGenerator}, as every built-in generator is; draw any other with
     * {@link #drawSilent}, or make it printable with {@link Generator#printWith} or {@link
     * Generator#printAsRepr()}.
     *
     * @param generator the printable generator to draw from
     * @param <T> the value type
     * @return the generated value
     * @throws IllegalArgumentException if {@code generator} is not a {@link PrintableGenerator}
     */
    public <T> T draw(Generator<T> generator) {
        return draw(generator, null);
    }

    /**
     * Draw a value, naming it {@code label} in the falsifying-example output: {@code var label_1 =
     * ...;} for its first use, {@code label_2} for the second, and so on.
     *
     * @param generator the printable generator to draw from
     * @param label the variable name to show in counterexample output
     * @param <T> the value type
     * @return the generated value
     * @throws IllegalArgumentException if {@code generator} is not a {@link PrintableGenerator}
     */
    public <T> T draw(Generator<T> generator, String label) {
        if (label != null && label.indexOf('\n') >= 0) {
            throw new InvalidArgument("draw label " + PrettyPrinter.quote(label, '"') + " must not contain a newline");
        }
        requirePrintable(generator);
        if (explicit != null) {
            return explicitDraw(label);
        }
        if (drawDepth > 0) {
            return drawAndPrint(generator, PrettyPrinter.noop());
        }
        String name = names.next(label);
        T value = observed(name, () -> drawNamed(generator, name));
        shared.record(name, value);
        return value;
    }

    private <T> T drawNamed(Generator<T> generator, String name) {
        if (!shared.emits) {
            return drawAndPrint(generator, PrettyPrinter.noop());
        }
        PrettyPrinter p = printer();
        try (PrettyPrinter.Speculation speculation = p.speculate()) {
            p.text("var " + name + " = ");
            T value = drawAndPrint(generator, p);
            p.text(";");
            p.hardBreak();
            speculation.commit();
            return value;
        }
    }

    /**
     * Make a top-level draw, and if the case is observed record its value as the argument {@code
     * name} and the time it took.
     */
    private <T> T observed(String name, Supplier<T> draw) {
        CaseObservation observation = shared.observation;
        if (observation == null) {
            return draw.get();
        }
        String key = observation.argumentKey(name);
        double started = GcTime.clock();
        T value;
        try {
            value = draw.get();
        } finally {
            double elapsed = GcTime.since(started);
            observation.addTime(timingKey != null ? timingKey : key, elapsed);
            drawSeconds += elapsed;
        }
        observation.record(key, value);
        return value;
    }

    /**
     * Run a stateful rule or invariant on this handle, its block. In an observed case the time it
     * takes outside its draws is the timing {@code execute:<kind>:<name>}, and a rule's draws are
     * timed together as {@code generate:rule:<name>}.
     */
    void step(boolean rule, String name, Runnable body) {
        CaseObservation observation = shared.observation;
        if (observation == null) {
            body.run();
            return;
        }
        if (rule) {
            timingKey = "generate:rule:" + name;
        }
        double started = GcTime.clock();
        try {
            body.run();
        } finally {
            double elapsed = GcTime.since(started) - drawSeconds;
            observation.addTime("execute:" + (rule ? "rule:" : "invariant:") + name, Math.max(0.0, elapsed));
        }
    }

    /** The reading of the observation clock a stateful rule's selection starts at. */
    double observationClock() {
        return shared.observation == null ? 0.0 : GcTime.clock();
    }

    /** Add the time since {@code started} to the selection of the stateful rule {@code name}. */
    void ruleSelected(String name, double started) {
        if (shared.observation != null) {
            shared.observation.addTime("generate:rule:" + name, GcTime.since(started));
        }
    }

    /** What this case adds to its observation, or {@code null} when the engine does not observe it. */
    CaseObservation observation() {
        return shared.observation;
    }

    /**
     * Draw a value from {@code generator} without printing it: it is neither shown in the
     * counterexample output nor recorded in {@link Failure#draws()}. Any generator can be drawn
     * silently. A top-level silent draw is still an argument of the test case's {@link
     * Observability observation}, named {@code draw_silent}. An explicit {@link Example} has no value for a silent draw, so there it is a usage
     * error.
     *
     * <p>Like every draw, this runs the generator inside a span labelled with its {@link
     * Generator#label() label}, so a generator drawing from component generators should draw them
     * through this (or {@link #drawAndPrint}) rather than calling their {@code doDraw} directly:
     * that is what groups each component's choices for the shrinker.
     *
     * @param generator the generator to draw from
     * @param <T> the value type
     * @return the generated value
     * @throws IllegalArgumentException in an explicit example
     */
    public <T> T drawSilent(Generator<T> generator) {
        if (explicit != null) {
            throw new InvalidExample("drawSilent is not supported in explicit test cases");
        }
        if (drawDepth > 0) {
            return drawUnseen(generator);
        }
        return observed("draw_silent", () -> drawUnseen(generator));
    }

    private <T> T drawUnseen(Generator<T> generator) {
        startSpan(generator.label());
        try {
            return generator.doDraw(this);
        } finally {
            stopSpan(false);
        }
    }

    /**
     * Draw a value from {@code generator}, which describes it to {@code printer} as it draws it:
     * how a {@link PrintableGenerator} draws each of its parts, so that the part prints itself in
     * place, inside its own span as {@link #drawSilent} describes. A {@link #draw} made while this
     * one is in progress prints nothing.
     *
     * @param generator the printable generator to draw from
     * @param printer the printer to describe the value to
     * @param <T> the value type
     * @return the generated value
     * @throws IllegalArgumentException if {@code generator} is not a {@link PrintableGenerator}, or
     *     in an explicit example
     */
    public <T> T drawAndPrint(Generator<T> generator, PrettyPrinter printer) {
        PrintableGenerator<T> printable = requirePrintable(generator);
        if (explicit != null) {
            throw new InvalidExample("drawAndPrint is not supported in explicit test cases");
        }
        startSpan(generator.label());
        try {
            return printable.doDrawAndPrint(this, printer);
        } finally {
            stopSpan(false);
        }
    }

    private static <T> PrintableGenerator<T> requirePrintable(Generator<T> generator) {
        if (generator instanceof PrintableGenerator<T> printable) {
            return printable;
        }
        throw unprintable(generator);
    }

    /** @hidden */
    public static IllegalArgumentException unprintable(Generator<?> generator) {
        return new InvalidArgument(generator.getClass().getName()
                + " cannot print the values it draws: implement PrintableGenerator, or make it printable"
                + " with .printWith((value, printer) -> ...) or .printAsRepr(); a map whose input is"
                + " printable can print the call with .printAsCall(\"Type.factory\"); or draw it with"
                + " tc.drawSilent(...)");
    }

    @SuppressWarnings("unchecked")
    private <T> T explicitDraw(String label) {
        String name = names.next(label);
        T value = (T) explicit.take(name);
        shared.record(name, value);
        return value;
    }

    private PrettyPrinter printer() {
        if (printer == null) {
            printer = source.printer(shared.regions);
        }
        return printer;
    }

    /**
     * Reject the current test case unless {@code condition} holds. The engine discards it without
     * counting it against the test-case budget and tries another input.
     *
     * @param condition the precondition that must hold
     */
    public void assume(boolean condition) {
        CaseObservation observation = shared.observation;
        String location = observation == null ? null : observation.predicate("assume", condition);
        if (!condition) {
            throw new AssumeRejected(location);
        }
    }

    /**
     * Reject the current test case unconditionally, as {@code assume(false)} does: this never
     * returns.
     */
    public void reject() {
        CaseObservation observation = shared.observation;
        throw new AssumeRejected(observation == null ? null : observation.predicate("reject", false));
    }

    /**
     * Record a debug message, reported with the counterexample when this case's failure is
     * reported (and on every case under {@link Verbosity#VERBOSE}). A note made while a top-level
     * draw is in progress — from inside a composite generator — is reported after that draw's
     * value, never before it. A message may span several lines.
     *
     * @param message the message to record
     */
    public void note(String message) {
        if (explicit != null) {
            explicit.note(message);
        } else if (shared.emits) {
            source.note(message);
        }
    }

    /**
     * Provide a score for the coverage-guided search; higher is treated as more interesting.
     *
     * @param value the observation
     */
    public void target(double value) {
        target(value, "");
    }

    /**
     * Provide a labelled score for the coverage-guided search.
     *
     * @param value the observation
     * @param label groups observations for multi-objective search
     */
    public void target(double value, String label) {
        source.target(value, label);
    }

    /**
     * Record an event for the end-of-run statistics report. With statistics on ({@link
     * Settings#showStatistics(boolean)}, or the {@code HEGEL_STATISTICS} environment variable), the
     * report shows, per label, the fraction of test cases in which the label was recorded at least
     * once: a quick check that the interesting situations in a test actually occur. With
     * statistics off, events cost almost nothing and report nothing.
     *
     * @param label the event's label
     */
    public void event(String label) {
        source.event(label);
    }

    /**
     * Record a numeric observation under {@code label} for the end-of-run statistics report. With
     * statistics on, the report shows, per label, a summary of the observed distribution (count,
     * min, median, mean, p90, max). Unlike {@link #target(double, String)}, a label may be observed
     * any number of times per test case, and observations do not steer generation.
     *
     * @param label the observation's label
     * @param value the observation; must be finite
     */
    public void eventValue(String label, double value) {
        source.eventValue(label, value);
    }

    /**
     * A handle for drawing from another thread: an independent stream of choices of this same test
     * case. Draws on one handle never perturb the values another produces, so several threads can
     * generate concurrently and the test stays deterministic: the same seed replays the same values
     * on every stream, and failures shrink and replay normally. A single handle must only be driven
     * by one thread at a time, so clone one per thread. The clone's draws are named in sequence
     * with this handle's, and what it prints appears where the clone was made, however the threads
     * are scheduled; {@link #setWorker} stamps its lines with a worker index.
     *
     * <p>The clones share the test case's outcome: an exception on a clone's thread is a failure
     * only once the test body rethrows it, typically by joining the thread. Clones are released
     * when the test case ends. Cloning is itself a draw.
     *
     * <p>In an explicit {@link Example}, the clone draws the example's values, in sequence with
     * this handle's draws.
     *
     * @return the cloned handle
     */
    @Override
    public TestCase clone() {
        if (explicit != null) {
            return new TestCase(source, shared, explicit, names, false);
        }
        TestCase clone = new TestCase(source.clone(), shared, null, names, false);
        shared.addBlock(clone);
        return clone;
    }

    /**
     * Attribute this handle's output from now on to concurrent worker {@code worker}: each line it
     * prints, and each line of the blocks and clones made from it after the call, is prefixed with
     * {@code [worker N +X.XXXms]}, the worker index and the time since the test case started. When
     * several threads each draw from their own {@link #clone}, give each clone a worker index so
     * the output says which thread printed what. In an explicit {@link Example}, which has no
     * output to attribute, this does nothing.
     *
     * @param worker the worker index to attribute this handle's output to
     */
    public void setWorker(int worker) {
        if (worker < 0) {
            throw new InvalidArgument("setWorker: worker must be >= 0, got " + worker);
        }
        if (explicit != null) {
            return;
        }
        source.setWorker(worker);
    }

    /** @hidden */
    public static IllegalArgumentException invalidArgument(String message) {
        return new InvalidArgument(message);
    }

    /**
     * Run {@code body} over and over until the engine decides the test case is long enough, then end
     * the test case: it never returns normally. Use it for tests that are logically infinite loops,
     * such as driving a system with a stream of random operations, with better shrinking than a
     * hand-written loop: the engine can delete individual repetitions. Each repetition is introduced
     * in the output by a {@code // Repetition #N} note, with its own output indented under it. A
     * repetition that fails an {@link #assume assumption} is skipped; any other exception ends the
     * test case.
     *
     * @param body one repetition, drawing through this test case
     */
    public void repeat(Runnable body) {
        if (explicit != null) {
            note("// Repetition #1");
            body.run();
            throw new LoopDone();
        }
        long id = source.newRepeat();
        try {
            long repetition = 0;
            while (source.repeatMore(id)) {
                repetition++;
                note("// Repetition #" + repetition);
                repeatOnce(id, body);
            }
        } finally {
            source.repeatFree(id);
        }
        throw new LoopDone();
    }

    private void repeatOnce(long id, Runnable body) {
        Throwable failure;
        DataSource outer = source;
        DataSource block = outer.block(2);
        swapSource(block);
        try {
            body.run();
            return;
        } catch (Throwable e) {
            failure = e;
        } finally {
            swapSource(outer);
            block.release();
        }
        if (failure instanceof AssumeRejected && !isAborted()) {
            return;
        }
        if (!isControl(failure)) {
            source.repeatFailed(id);
        }
        throw rethrow(failure);
    }

    private static boolean isControl(Throwable e) {
        return e instanceof StopTest
                || e instanceof AssumeRejected
                || e instanceof LoopDone
                || e instanceof InvalidArgument
                || e instanceof LibhegelException;
    }

    /** Rethrow {@code t} as-is: an unchecked exception is returned for the caller to throw. */
    @SuppressWarnings("unchecked")
    private static <T extends Throwable> RuntimeException rethrow(Throwable t) throws T {
        if (t instanceof RuntimeException) {
            return (RuntimeException) t;
        }
        throw (T) t;
    }

    /** Make {@code next} this instance's handle, closing the printer onto the one it replaces. */
    private void swapSource(DataSource next) {
        closePrinter();
        source = next;
    }

    // --- engine primitives used by generators in dev.hegel.generators (public for cross-package
    // access; not part of the user-facing API) ---

    /** @hidden */
    public boolean generateBoolean(double p) {
        return source.generateBoolean(p);
    }

    /** @hidden */
    public long generateInteger(long min, long max) {
        return source.generateInteger(min, max);
    }

    /** @hidden */
    public BigInteger generateIntegerBig(BigInteger min, BigInteger max) {
        return source.generateIntegerBig(min, max);
    }

    /** @hidden */
    public double generateFloat(
            int width,
            double min,
            double max,
            boolean allowNan,
            boolean allowInfinity,
            boolean excludeMin,
            boolean excludeMax,
            double smallestNonzeroMagnitude) {
        return source.generateFloat(
                width, min, max, allowNan, allowInfinity, excludeMin, excludeMax, smallestNonzeroMagnitude);
    }

    /** @hidden */
    public byte[] generateBytes(long minSize, long maxSize) {
        return source.generateBytes(minSize, maxSize);
    }

    /** @hidden */
    public String generateString(StringGeneratorHandle generator) {
        return source.generateString(generator);
    }

    /** @hidden */
    public LocalDate generateDate(LocalDate min, LocalDate max, SpecHandle options) {
        return source.generateDate(min, max, options);
    }

    /** @hidden */
    public LocalTime generateTime(LocalTime min, LocalTime max, int precision) {
        return source.generateTime(min, max, precision);
    }

    /** @hidden */
    public LocalDateTime generateDatetime(LocalDateTime min, LocalDateTime max, int precision) {
        return source.generateDatetime(min, max, precision);
    }

    /** @hidden */
    public Instant generateTimestamp(Instant min, Instant max, int precision) {
        return source.generateTimestamp(min, max, precision);
    }

    /** @hidden */
    public int generateOffset(int minSeconds, int maxSeconds, int granularity) {
        return source.generateOffset(minSeconds, maxSeconds, granularity);
    }

    /** @hidden */
    public Duration generateDuration(Duration min, Duration max, int precision) {
        return source.generateDuration(min, max, precision);
    }

    /** @hidden */
    public void validateDate(LocalDate min, LocalDate max, SpecHandle options) {
        source.validateDate(min, max, options);
    }

    /** @hidden */
    public void validateTime(LocalTime min, LocalTime max, int precision) {
        source.validateTime(min, max, precision);
    }

    /** @hidden */
    public void validateDatetime(LocalDateTime min, LocalDateTime max, int precision) {
        source.validateDatetime(min, max, precision);
    }

    /** @hidden */
    public void validateTimestamp(Instant min, Instant max, int precision) {
        source.validateTimestamp(min, max, precision);
    }

    /** @hidden */
    public void validateOffset(int minSeconds, int maxSeconds, int granularity) {
        source.validateOffset(minSeconds, maxSeconds, granularity);
    }

    /** @hidden */
    public void validateDuration(Duration min, Duration max, int precision) {
        source.validateDuration(min, max, precision);
    }

    /** @hidden */
    public String generateTimezone(SpecHandle spec) {
        return source.generateTimezone(spec);
    }

    /** @hidden */
    public Libhegel.ZonedDatetime generateZonedDatetime(SpecHandle tzSpec, SpecHandle zonedSpec) {
        return source.generateZonedDatetime(tzSpec, zonedSpec);
    }

    /** @hidden */
    public Libhegel.ZonedDatetime generateZonedDatetimeForZone(long zoneSource, String name, SpecHandle zonedSpec) {
        return source.generateZonedDatetimeForZone(zoneSource, name, zonedSpec);
    }

    /** @hidden */
    public long[] generateSpan(SpecHandle spec) {
        return source.generateSpan(spec);
    }

    /** @hidden */
    public SpecHandle dateOptions(int weekdayMask, int monthMask) {
        return source.dateOptions(weekdayMask, monthMask);
    }

    /** @hidden */
    public SpecHandle timezoneSpec(List<String> names, boolean links, boolean legacy, long zoneSource) {
        return source.timezoneSpec(names, links, legacy, zoneSource);
    }

    /** @hidden */
    public SpecHandle zonedSpec(
            LocalDateTime civilMin,
            LocalDateTime civilMax,
            Instant instantMin,
            Instant instantMax,
            int precision,
            int imaginary,
            int ambiguous) {
        return source.zonedSpec(civilMin, civilMax, instantMin, instantMax, precision, imaginary, ambiguous);
    }

    /** @hidden */
    public SpecHandle spanSpec(int[] units, long[] mins, long[] maxs, int sign) {
        return source.spanSpec(units, mins, maxs, sign);
    }

    /** @hidden */
    public boolean ownsSpec(SpecHandle spec) {
        return source.ownsSpec(spec);
    }

    /** @hidden */
    public Libhegel.TimezoneInfo timezoneInfo(long zoneSource, String name) {
        return source.timezoneInfo(zoneSource, name);
    }

    /** @hidden */
    public Libhegel binding() {
        return source.binding();
    }

    /** @hidden */
    public UUID generateUuid(Integer version) {
        return source.generateUuid(version);
    }

    /** @hidden */
    public byte[] generateIpv4() {
        return source.generateIpv4();
    }

    /** @hidden */
    public byte[] generateIpv6() {
        return source.generateIpv6();
    }

    /** @hidden */
    public StringGeneratorHandle textGenerator(
            long minSize,
            long maxSize,
            String codec,
            long minCodepoint,
            long maxCodepoint,
            List<String> categories,
            List<String> excludeCategories,
            String includeCharacters,
            String excludeCharacters) {
        return source.textGenerator(
                minSize,
                maxSize,
                codec,
                minCodepoint,
                maxCodepoint,
                categories,
                excludeCategories,
                includeCharacters,
                excludeCharacters);
    }

    /** @hidden */
    public StringGeneratorHandle regexGenerator(String pattern, boolean fullmatch, StringGeneratorHandle alphabet) {
        return source.regexGenerator(pattern, fullmatch, alphabet);
    }

    /** @hidden */
    public StringGeneratorHandle emailGenerator() {
        return source.emailGenerator();
    }

    /** @hidden */
    public StringGeneratorHandle urlGenerator() {
        return source.urlGenerator();
    }

    /** @hidden */
    public StringGeneratorHandle domainGenerator(long maxLength) {
        return source.domainGenerator(maxLength);
    }

    /** @hidden */
    public boolean ownsStringGenerator(StringGeneratorHandle generator) {
        return source.ownsStringGenerator(generator);
    }

    /** @hidden */
    public GrammarHandle grammar(
            String text,
            String start,
            long maxSize,
            int maxDepth,
            StringGeneratorHandle alphabet,
            List<String> explicitNames,
            Function<String, String> files) {
        return source.grammar(text, start, maxSize, maxDepth, alphabet, explicitNames, files);
    }

    /** @hidden */
    public String generateGrammar(GrammarHandle grammar, IntFunction<String> terminal) {
        return source.generateGrammar(grammar, terminal);
    }

    /** @hidden */
    public boolean ownsGrammar(GrammarHandle grammar) {
        return source.ownsGrammar(grammar);
    }

    /**
     * Run {@code body} inside a labelled span: open the span, run {@code body}, and close the span
     * whether or not the body completes. Every draw already runs its generator in a span of its
     * own, so a generator needs this only for a group of draws that is not a generator of its own;
     * {@link Label} lists the engine's structural labels and {@link Label#of(String)} mints custom
     * ones. A span is part of a draw in progress: a {@link #draw} made inside one prints nothing
     * and is not recorded, as a draw made inside a generator's draw is not.
     *
     * @param label the span's label
     * @param body the draws making up the value
     * @param <T> the value type
     * @return the body's result
     */
    public <T> T span(long label, Supplier<T> body) {
        startSpan(label);
        try {
            return body.get();
        } finally {
            stopSpan(false);
        }
    }

    /**
     * Open a labelled span. Every {@code startSpan} must be matched by a {@link #stopSpan(boolean)}
     * on every exit path, including exceptional ones; prefer {@link #span(long, Supplier)}, which
     * handles that.
     *
     * @param label the span's label (see {@link Label})
     */
    public void startSpan(long label) {
        source.startSpan(label);
        drawDepth++;
    }

    /**
     * Close the innermost open span. Passing {@code discard = true} tells the engine the span's
     * draws were rejected (for example, a filtered value that failed its predicate) and will be
     * retried. A no-op once the case has been concluded by the engine, so span-closing {@code
     * finally} blocks are safe while a case unwinds.
     *
     * @param discard whether the span's draws were rejected
     */
    public void stopSpan(boolean discard) {
        drawDepth = Math.max(0, drawDepth - 1);
        source.stopSpan(discard);
    }

    /** @hidden */
    public long newCollection(long minSize, long maxSize) {
        return source.newCollection(minSize, maxSize);
    }

    /** @hidden */
    public boolean collectionMore(long id) {
        return source.collectionMore(id);
    }

    /** @hidden */
    public void collectionReject(long id, String why) {
        source.collectionReject(id, why);
    }

    /** @hidden */
    public void collectionFree(long id) {
        source.collectionFree(id);
    }

    /** @hidden */
    public long newRecursion(long maxDepth, long maxLeaves) {
        return source.newRecursion(maxDepth, maxLeaves);
    }

    /** @hidden */
    public boolean recursionBranch(long recursion, long depth) {
        return source.recursionBranch(recursion, depth);
    }

    /** @hidden */
    public boolean recursionLeaf(long recursion) {
        return source.recursionLeaf(recursion);
    }

    /** @hidden */
    public void recursionRetry(long recursion) {
        source.recursionRetry(recursion);
    }

    /** @hidden */
    public boolean recursionFinish(long recursion) {
        return source.recursionFinish(recursion);
    }

    /** @hidden */
    public void recursionFree(long recursion) {
        source.recursionFree(recursion);
    }

    // --- stateful-testing primitives, used by Stateful and Pool in this package ---

    long newPool() {
        return source.newPool();
    }

    long poolAdd(long poolId) {
        return source.poolAdd(poolId);
    }

    long poolGenerate(long poolId, boolean consume) {
        return source.poolGenerate(poolId, consume);
    }

    void poolRestore(long poolId, long variableId) {
        source.poolRestore(poolId, variableId);
    }

    long newStateMachine(long minConcurrency, long maxConcurrency, int stepCount) {
        return source.newStateMachine(minConcurrency, maxConcurrency, stepCount);
    }

    void stateMachineAddRule(long stateMachineId, String name, double weight, long[] groups) {
        source.stateMachineAddRule(stateMachineId, name, weight, groups);
    }

    void stateMachineAddInvariant(long stateMachineId, String name, boolean alwaysCheck) {
        source.stateMachineAddInvariant(stateMachineId, name, alwaysCheck);
    }

    int stateMachineStart(long stateMachineId) {
        return source.stateMachineStart(stateMachineId);
    }

    long stateMachineNextGroup(long stateMachineId, long[] outConcurrency) {
        return source.stateMachineNextGroup(stateMachineId, outConcurrency);
    }

    long stateMachineNextRule(long stateMachineId, long workerIndex) {
        return source.stateMachineNextRule(stateMachineId, workerIndex);
    }

    void stateMachineRuleRejected(long stateMachineId, long workerIndex) {
        source.stateMachineRuleRejected(stateMachineId, workerIndex);
    }

    boolean stateMachineShouldCheckInvariant(long stateMachineId, long invariantIndex) {
        return source.stateMachineShouldCheckInvariant(stateMachineId, invariantIndex);
    }

    void stateMachineFree(long stateMachineId) {
        source.stateMachineFree(stateMachineId);
    }

    /** Release the calling thread's engine error context, before the thread exits. */
    void releaseThreadContext() {
        source.releaseThreadContext();
    }

    void pauseFaults() {
        source.pauseFaults();
    }

    void unpauseFaults() {
        source.unpauseFaults();
    }

    /** Whether the engine has concluded this case (overrun or invalid), so its body must unwind. */
    boolean isAborted() {
        return source.isAborted();
    }

    /** The top-level draws recorded on an execution whose output was wanted, in draw order. */
    Map<String, Object> draws() {
        return shared.draws();
    }
}
