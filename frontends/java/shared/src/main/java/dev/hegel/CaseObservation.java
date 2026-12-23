package dev.hegel;

import dev.hegel.lowlevel.Libhegel;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * What the frontend adds to the observation of one test case: the values of its top-level draws,
 * how long each took, the outcomes of its {@code assume} calls and where it was rejected. Every
 * handle of the case, on whichever thread, records into the same one.
 */
final class CaseObservation {
    private static final double IMPORTED_AT = System.currentTimeMillis() / 1000.0;
    private static final List<String> ARGV = argv(System.getProperty("sun.java.command"));

    private final Map<String, Object> arguments = new LinkedHashMap<>();
    private final Map<String, Double> timing = new LinkedHashMap<>();
    private final Map<String, Integer> counts = new HashMap<>();
    private final Set<String> keys = new HashSet<>();
    private final Map<String, long[]> predicates = new LinkedHashMap<>();
    private final Map<String, Object> rejection = new LinkedHashMap<>();
    private final double gcStart = GcTime.seconds();

    /** The words of the command that started this JVM: its main class or jar, then its arguments. */
    static List<String> argv(String command) {
        return command == null || command.isEmpty() ? List.of() : List.of(command.split(" "));
    }

    /**
     * The key a draw named {@code name} is recorded and timed under: {@code generate:name}, or
     * {@code generate:name_2}, {@code generate:name_3}, ... once that is taken.
     */
    synchronized String argumentKey(String name) {
        int suffix = counts.getOrDefault(name, 0) + 1;
        String key = suffix == 1 ? "generate:" + name : "generate:" + name + "_" + suffix;
        while (!keys.add(key)) {
            suffix++;
            key = "generate:" + name + "_" + suffix;
        }
        counts.put(name, suffix);
        return key;
    }

    synchronized void addTime(String key, double seconds) {
        timing.merge(key, seconds, Double::sum);
    }

    /** Record the value drawn under {@code key}, as it is now. */
    synchronized void record(String key, Object value) {
        arguments.put(key, new Json.Raw(Json.write(value)));
    }

    /**
     * Count one outcome of the {@code method} call made by the caller of the {@link TestCase}
     * method calling this, and return where that call was made.
     */
    String predicate(String method, boolean satisfied) {
        StackTraceElement caller = StackWalker.getInstance()
                .walk(frames -> frames.skip(2).findFirst())
                .orElseThrow()
                .toStackTraceElement();
        String label = method + "() in " + caller.getMethodName() + " (line " + caller.getLineNumber() + ")";
        synchronized (this) {
            predicates.computeIfAbsent(label, k -> new long[2])[satisfied ? 0 : 1]++;
        }
        return Runner.location(caller);
    }

    /** The case ended on a failed assumption, made at {@code location} if a test's own call made it. */
    synchronized void rejected(String location) {
        rejection.put("status_reason", "failed to satisfy an assumption");
        rejection.put("status_reason_location", location);
    }

    /** Send everything recorded to the engine, before the case is marked complete. */
    synchronized void submit(Libhegel lib, long tc) {
        timing.put("overall:gc", Math.max(0.0, GcTime.seconds() - gcStart));
        Map<String, Object> counted = new LinkedHashMap<>();
        predicates.forEach((label, counts) -> {
            Map<String, Object> entry = new LinkedHashMap<>();
            entry.put("satisfied", counts[0]);
            entry.put("unsatisfied", counts[1]);
            counted.put(label, entry);
        });
        Map<String, Object> metadata = new LinkedHashMap<>();
        metadata.put("sys.argv", new ArrayList<>(ARGV));
        metadata.put("imported_at", IMPORTED_AT);
        metadata.put("timing", timing);
        metadata.put("predicates", counted);
        metadata.putAll(rejection);
        lib.testCaseSetObservationData(tc, Json.write(arguments));
        lib.testCaseSetObservationMetadata(tc, Json.write(metadata));
    }
}
