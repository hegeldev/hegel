package dev.hegel;

import dev.hegel.lowlevel.Libhegel;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.Locale;
import java.util.Map;
import java.util.Objects;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.BiConsumer;
import java.util.function.Consumer;

/**
 * Receive a run's {@link Observation observations} in Java, without writing files: a record of
 * each observed test case, then one of the run's statistics.
 *
 * <pre>{@code
 * List<Observation> records = new ArrayList<>();
 * try (var listening = Observability.observe(records::add)) {
 *     Hegel.test(tc -> tc.draw(integers(), "x"), new Settings().testCases(1));
 * }
 * // records: one TestCaseObservation, then one InfoObservation
 * }</pre>
 *
 * <p>A listener receives the test cases of the phases {@link Settings#observabilityPhases} names
 * and the final replay of each reported failure, whether or not {@link
 * Settings#observability(boolean)} also writes them to files. An exception a listener throws does
 * not disturb the run: it goes to the uncaught-exception handler of the thread it was thrown on.
 */
public final class Observability {
    private Observability() {}

    private static final AtomicInteger LISTENERS = new AtomicInteger();

    /** A listener's registration, which {@link #close()} ends. */
    public interface Registration extends AutoCloseable {
        /**
         * Stop the listener. A record being delivered when this is called may still arrive.
         * Closing a registration again does nothing.
         *
         * @throws IllegalStateException for a listener registered with {@link #observe} when
         *     called from another thread than the one that registered it
         */
        @Override
        void close();
    }

    /**
     * Listen to the runs of the calling thread until the registration is closed, which must happen
     * on this thread too. {@code listener} is called on this thread, during the run.
     *
     * @param listener receives each observation
     * @return the registration to close
     */
    public static Registration observe(Consumer<Observation> listener) {
        Objects.requireNonNull(listener, "listener");
        Thread owner = Thread.currentThread();
        return register((observation, threadId) -> listener.accept(observation), false, owner);
    }

    /**
     * Listen to the runs of every thread until the registration is closed. {@code listener} is
     * called on the thread running the test case, so it may be called from several threads at
     * once, with the observation and the engine's identifier for that thread.
     *
     * @param listener receives each observation and the identifier of the thread it came from
     * @return the registration to close
     */
    public static Registration observeAllThreads(BiConsumer<Observation, Long> listener) {
        Objects.requireNonNull(listener, "listener");
        return register(listener, true, null);
    }

    /**
     * Whether any listener is registered, on any thread.
     *
     * @return whether a listener is registered
     */
    public static boolean enabled() {
        return LISTENERS.get() > 0;
    }

    private static Registration register(BiConsumer<Observation, Long> listener, boolean allThreads, Thread owner) {
        Libhegel lib = Engine.get();
        long key = lib.addObservabilityCallback(
                (record, threadId) -> deliver(listener, record, threadId), allThreads, null);
        LISTENERS.incrementAndGet();
        AtomicBoolean closed = new AtomicBoolean();
        return () -> {
            if (owner != null && owner != Thread.currentThread()) {
                throw new IllegalStateException(
                        "a listener registered with Observability.observe must be closed on the thread that registered it");
            }
            if (closed.compareAndSet(false, true)) {
                lib.removeObservabilityCallback(key);
                LISTENERS.decrementAndGet();
            }
        };
    }

    private static void deliver(BiConsumer<Observation, Long> listener, String record, long threadId) {
        try {
            listener.accept(decode(record), threadId);
        } catch (Throwable t) {
            Thread thread = Thread.currentThread();
            thread.getUncaughtExceptionHandler().uncaughtException(thread, t);
        }
    }

    /** The observation the JSON object {@code json} describes. */
    @SuppressWarnings("unchecked")
    static Observation decode(String json) {
        Map<String, Object> record = (Map<String, Object>) Json.parse(json);
        String property = (String) record.get("property");
        double runStart = ((Number) record.get("run_start")).doubleValue();
        if (record.get("type").equals("info")) {
            return new InfoObservation(
                    property, runStart, (String) record.get("title"), (String) record.get("content"), json);
        }
        Map<String, Double> timing = new LinkedHashMap<>();
        ((Map<String, Object>) record.get("timing"))
                .forEach((part, seconds) -> timing.put(part, ((Number) seconds).doubleValue()));
        return new TestCaseObservation(
                property,
                runStart,
                TestCaseObservation.Status.valueOf(((String) record.get("status")).toUpperCase(Locale.ROOT)),
                (String) record.get("status_reason"),
                (String) record.get("representation"),
                (Map<String, Object>) record.get("arguments"),
                (String) record.get("how_generated"),
                (Map<String, Object>) record.get("features"),
                (Map<String, Object>) record.get("coverage"),
                Collections.unmodifiableMap(timing),
                (Map<String, Object>) record.get("metadata"),
                json);
    }
}
