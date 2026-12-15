package dev.hegel.generators.temporal;

import dev.hegel.EngineAccess;
import dev.hegel.TestCase;
import dev.hegel.generators.ValueGenerator;
import java.time.ZoneOffset;

/**
 * Generates {@link ZoneOffset} values (fixed UTC offsets) within an inclusive {@code [min, max]}
 * range.
 *
 * <p>The default range is the whole legal {@code ZoneOffset} span ({@code -18:00} to {@code
 * +18:00}) at one-second granularity; narrow it with the fluent {@link #min(ZoneOffset)} / {@link
 * #max(ZoneOffset)} methods, and make every drawn offset a whole number of hours, quarter-hours or
 * minutes with {@link #granularity(OffsetGranularity)}. Values shrink toward {@link ZoneOffset#UTC}. One
 * draw in twenty on average targets an offset some time zone has used, so {@code +05:45} and
 * {@code -00:44:30} appear, or a limit such as {@code +18:00} or {@code -00:00:01}.
 */
public final class OffsetGenerator extends ValueGenerator<ZoneOffset> {
    private final int minSeconds;
    private final int maxSeconds;
    private final OffsetGranularity granularity;

    public OffsetGenerator() {
        this(ZoneOffset.MIN, ZoneOffset.MAX);
    }

    /**
     * @param min the inclusive lower bound
     * @param max the inclusive upper bound
     */
    public OffsetGenerator(ZoneOffset min, ZoneOffset max) {
        this(min.getTotalSeconds(), max.getTotalSeconds(), OffsetGranularity.SECONDS);
    }

    private OffsetGenerator(int minSeconds, int maxSeconds, OffsetGranularity granularity) {
        if (minSeconds > maxSeconds) {
            throw new IllegalArgumentException("offsets: min (" + minSeconds + "s) > max (" + maxSeconds + "s)");
        }
        this.minSeconds = minSeconds;
        this.maxSeconds = maxSeconds;
        this.granularity = granularity;
        EngineAccess.setup().validateOffset(minSeconds, maxSeconds, granularity.engineValue);
    }

    /**
     * @param min the inclusive lower bound
     * @return a copy with the lower bound set
     */
    public OffsetGenerator min(ZoneOffset min) {
        return new OffsetGenerator(min.getTotalSeconds(), maxSeconds, granularity);
    }

    /**
     * @param max the inclusive upper bound
     * @return a copy with the upper bound set
     */
    public OffsetGenerator max(ZoneOffset max) {
        return new OffsetGenerator(minSeconds, max.getTotalSeconds(), granularity);
    }

    /**
     * Draw only offsets that are a whole number of {@code granularity} units ({@link
     * OffsetGranularity#SECONDS} by default). Bounds holding no such offset are rejected with an {@link
     * IllegalArgumentException}.
     *
     * @param granularity the unit every drawn offset is a whole number of
     * @return a copy with the granularity set
     */
    public OffsetGenerator granularity(OffsetGranularity granularity) {
        return new OffsetGenerator(minSeconds, maxSeconds, granularity);
    }

    /** @hidden */
    @Override
    public ZoneOffset doDraw(TestCase tc) {
        return ZoneOffset.ofTotalSeconds(tc.generateOffset(minSeconds, maxSeconds, granularity.engineValue));
    }
}
