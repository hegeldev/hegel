package dev.hegel;

import java.util.function.LongSupplier;
import java.util.function.Supplier;

/**
 * The time this JVM has spent collecting garbage, for an observation's {@code overall:gc} timing
 * and for timings that leave collection out. A runtime image without the {@code java.management}
 * module reports none.
 */
final class GcTime {
    private static final LongSupplier MILLIS = load(() -> ManagementGc.millis());

    private GcTime() {}

    /** The supplier {@code management} makes, or one of zero when its classes cannot be linked. */
    static LongSupplier load(Supplier<LongSupplier> management) {
        try {
            return management.get();
        } catch (LinkageError e) {
            return () -> 0L;
        }
    }

    /** Seconds spent collecting garbage since the JVM started. */
    static double seconds() {
        return MILLIS.getAsLong() / 1000.0;
    }

    /** A clock, in seconds, that does not advance while garbage is collected. */
    static double clock() {
        return System.nanoTime() / 1e9 - seconds();
    }

    /** Seconds on {@link #clock} since {@code started}, never negative. */
    static double since(double started) {
        return Math.max(0.0, clock() - started);
    }
}
