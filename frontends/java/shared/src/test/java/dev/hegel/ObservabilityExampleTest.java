package dev.hegel;

import static dev.hegel.Generators.integers;
import static dev.hegel.Generators.lists;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Collections;
import java.util.EnumMap;
import java.util.List;
import java.util.Map;
import java.util.stream.Stream;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

/**
 * Observability as a test author uses it. A property that passes says little about what it was
 * tested on; its observations say which inputs it saw, how many it threw away, and where the time
 * went. The first test listens in the test process and asserts on what it heard, and the second
 * writes the same records to files for a tool to read.
 */
class ObservabilityExampleTest {
    /** The property under observation: the largest element of a non-empty list sorts to its end. */
    private static void largestSortsLast(TestCase tc) {
        List<Integer> xs = tc.draw(lists(integers().min(0).max(1000)), "xs");
        tc.assume(!xs.isEmpty());
        tc.event(xs.size() == 1 ? "one element" : "several elements");
        List<Integer> sorted = new ArrayList<>(xs);
        Collections.sort(sorted);
        assertEquals(Collections.max(xs), sorted.get(sorted.size() - 1));
    }

    @Test
    void aListenerShowsWhatThePropertyWasTestedOn() {
        Map<TestCaseObservation.Status, Integer> statuses = new EnumMap<>(TestCaseObservation.Status.class);
        List<Integer> sizes = new ArrayList<>();
        List<String> rejectedAt = new ArrayList<>();
        Map<String, Integer> events = new java.util.TreeMap<>();
        double[] seconds = new double[2];
        List<String> statistics = new ArrayList<>();

        try (Observability.Registration listening = Observability.observe(observation -> {
            if (observation instanceof TestCaseObservation testCase) {
                statuses.merge(testCase.status(), 1, Integer::sum);
                sizes.add(((List<?>) testCase.arguments().get("xs_1")).size());
                testCase.features().keySet().forEach(event -> events.merge(event, 1, Integer::sum));
                seconds[0] += testCase.timing().get("generate:xs_1");
                seconds[1] += testCase.timing().get("execute:test");
                if (testCase.status() == TestCaseObservation.Status.GAVE_UP) {
                    rejectedAt.add((String) testCase.metadata().get("status_reason_location"));
                }
            } else if (observation instanceof InfoObservation info) {
                statistics.add(info.content());
            }
        })) {
            Hegel.test(
                    ObservabilityExampleTest::largestSortsLast,
                    new Settings()
                            .testCases(100)
                            .derandomize(true)
                            .database(Database.disabled())
                            .observability(false));
        }

        String heard = statuses + " sizes " + sizes + " events " + events;
        assertTrue(statuses.get(TestCaseObservation.Status.PASSED) >= 50, heard);
        assertTrue(sizes.stream().anyMatch(size -> size >= 5), heard);
        assertEquals(List.of("one element", "several elements"), List.copyOf(events.keySet()), heard);
        assertEquals(statuses.getOrDefault(TestCaseObservation.Status.GAVE_UP, 0), rejectedAt.size(), heard);
        assertTrue(rejectedAt.stream().allMatch(at -> at.startsWith("ObservabilityExampleTest.java:")), heard);
        assertTrue(seconds[0] >= 0 && seconds[1] >= 0);
        assertEquals(1, statistics.size());
    }

    @Test
    void theSettingWritesTheSameRecordsToFiles(@TempDir Path directory) throws IOException {
        Hegel.test(
                ObservabilityExampleTest::largestSortsLast,
                new Settings()
                        .testCases(20)
                        .derandomize(true)
                        .database(Database.disabled())
                        .observability(directory));

        Path testCases;
        try (Stream<Path> files = Files.list(directory)) {
            testCases = files.filter(file -> file.getFileName().toString().endsWith("_testcases.jsonl"))
                    .findFirst()
                    .orElseThrow();
        }
        List<String> lines = Files.readAllLines(testCases);
        assertTrue(lines.size() >= 20, lines.size() + " records");
        assertTrue(lines.stream().allMatch(line -> line.contains("\"type\":\"test_case\"")));
        assertTrue(lines.stream().anyMatch(line -> line.contains("\"several elements\"")));
    }
}
