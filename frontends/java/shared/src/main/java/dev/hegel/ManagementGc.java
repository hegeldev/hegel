package dev.hegel;

import java.lang.management.GarbageCollectorMXBean;
import java.lang.management.ManagementFactory;
import java.util.List;
import java.util.function.LongSupplier;

/** The only class that names {@code java.management}, so {@link GcTime} can do without the module. */
final class ManagementGc {
    private ManagementGc() {}

    /** A supplier of the milliseconds every collector of this JVM has spent collecting. */
    static LongSupplier millis() {
        List<GarbageCollectorMXBean> collectors = ManagementFactory.getGarbageCollectorMXBeans();
        return () -> {
            long total = 0;
            for (GarbageCollectorMXBean collector : collectors) {
                total += Math.max(0, collector.getCollectionTime());
            }
            return total;
        };
    }
}
