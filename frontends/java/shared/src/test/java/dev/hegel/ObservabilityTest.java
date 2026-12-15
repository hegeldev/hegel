package dev.hegel;

import static dev.hegel.Generators.integers;
import static dev.hegel.Generators.lists;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Map;
import java.util.stream.Stream;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

/**
 * Observation records reach {@link Observability} listeners and the files {@link
 * Settings#observability} names, for the phases {@link Settings#observabilityPhases} selects.
 */
class ObservabilityTest {
    @TempDir
    Path tmp;

    private static Settings quiet() {
        return new Settings().database(Database.disabled()).observability(false);
    }

    private static List<TestCaseObservation> cases(List<Observation> records) {
        List<TestCaseObservation> cases = new ArrayList<>();
        for (Observation record : records) {
            if (record instanceof TestCaseObservation testCase) {
                cases.add(testCase);
            }
        }
        return cases;
    }

    @Test
    void aListenerReceivesEachTestCaseAndThenTheStatistics() {
        List<Observation> records = new ArrayList<>();
        assertFalse(Observability.enabled());
        try (Observability.Registration listening = Observability.observe(records::add)) {
            assertTrue(Observability.enabled());
            Hegel.run(
                    tc -> {
                        tc.draw(integers(), "x");
                        tc.note("a note");
                        tc.event("an event");
                    },
                    quiet().testCases(3).name("observed.property"),
                    Reporter.silent());
        }
        assertFalse(Observability.enabled());
        assertEquals(4, records.size(), records.toString());
        for (TestCaseObservation testCase : cases(records)) {
            assertEquals(TestCaseObservation.Status.PASSED, testCase.status());
            assertEquals("", testCase.statusReason());
            assertTrue(testCase.representation().contains("var x_1 = "), testCase.representation());
            assertTrue(testCase.representation().contains("a note"), testCase.representation());
            assertEquals("generate", testCase.metadata().get("phase"));
            assertEquals(List.of("a note"), testCase.metadata().get("notes"));
            assertTrue(
                    testCase.features().containsKey("an event"),
                    testCase.features().toString());
            assertNull(testCase.coverage());
            assertTrue(testCase.howGenerated().contains("generate"), testCase.howGenerated());
            assertTrue(testCase.runStart() > 0);
            assertTrue(testCase.json().contains("\"type\":\"test_case\""), testCase.json());
            assertThrows(
                    UnsupportedOperationException.class, () -> testCase.timing().put("x", 1.0));
            assertThrows(
                    UnsupportedOperationException.class,
                    () -> testCase.metadata().put("x", 1));
        }
        assertEquals(3, cases(records).size());
        InfoObservation info = assertInstanceOf(InfoObservation.class, records.get(3));
        assertEquals("Hegel Statistics", info.title());
        assertTrue(info.content().contains("passing"), info.content());
        assertEquals(records.get(0).property(), info.property());
        assertEquals(records.get(0).runStart(), info.runStart());
        assertTrue(info.json().contains("\"type\":\"info\""), info.json());
    }

    @Test
    void aFailureIsObservedAgainAsItsMinimalTestCase() {
        List<Observation> records = new ArrayList<>();
        try (Observability.Registration listening = Observability.observe(records::add)) {
            RunReport report = Hegel.run(
                    tc -> {
                        int x = tc.draw(integers().min(0).max(1000), "x");
                        tc.assume(x != 7);
                        if (x > 10) {
                            throw new AssertionError("too big");
                        }
                    },
                    quiet().testCases(200),
                    Reporter.silent());
            assertEquals(RunStatus.FAILED, report.status());
        }
        List<TestCaseObservation> cases = cases(records);
        TestCaseObservation minimal = cases.get(cases.size() - 1);
        assertEquals(TestCaseObservation.Status.FAILED, minimal.status());
        assertEquals("minimal failing test case", minimal.howGenerated());
        assertNull(minimal.metadata().get("phase"));
        assertTrue(minimal.representation().contains("var x_1 = 11;"), minimal.representation());
        assertTrue(minimal.metadata().get("reproduction_blob") instanceof String, minimal.json());
        assertTrue(cases.stream().noneMatch(c -> "shrink".equals(c.metadata().get("phase"))));
    }

    @Test
    void rejectedTestCasesAreObservedAsGivenUp() {
        List<Observation> records = new ArrayList<>();
        try (Observability.Registration listening = Observability.observe(records::add)) {
            Hegel.run(
                    tc -> tc.assume(tc.draw(integers().min(0).max(1)) == 0), quiet().testCases(30), Reporter.silent());
        }
        assertTrue(
                cases(records).stream().anyMatch(c -> c.status() == TestCaseObservation.Status.GAVE_UP),
                records.toString());
    }

    @Test
    void observabilityPhasesSelectsThePhasesObserved() {
        List<Observation> none = new ArrayList<>();
        try (Observability.Registration listening = Observability.observe(none::add)) {
            Hegel.run(tc -> tc.draw(integers()), quiet().testCases(3).observabilityPhases(), Reporter.silent());
        }
        assertEquals(1, none.size(), none.toString());
        assertInstanceOf(InfoObservation.class, none.get(0));

        List<Observation> shrinking = new ArrayList<>();
        try (Observability.Registration listening = Observability.observe(shrinking::add)) {
            Hegel.run(
                    tc -> {
                        if (tc.draw(integers().min(0).max(1000)) > 10) {
                            throw new AssertionError("too big");
                        }
                    },
                    quiet().testCases(200).observabilityPhases(Phase.SHRINK),
                    Reporter.silent());
        }
        List<TestCaseObservation> cases = cases(shrinking);
        assertTrue(cases.size() > 1, shrinking.toString());
        TestCaseObservation shrink = cases.get(0);
        assertEquals("shrink", shrink.metadata().get("phase"));
        assertTrue(shrink.metadata().get("shrink") instanceof Map, shrink.json());
        assertTrue(shrink.timing().containsKey("shrink"), shrink.timing().toString());
        assertTrue(cases.stream().noneMatch(c -> "generate".equals(c.metadata().get("phase"))));
    }

    @Test
    void aClosedListenerReceivesNothingAndClosingAgainDoesNothing() {
        List<Observation> records = new ArrayList<>();
        Observability.Registration listening = Observability.observe(records::add);
        listening.close();
        listening.close();
        assertFalse(Observability.enabled());
        Hegel.run(tc -> tc.draw(integers()), quiet().testCases(1), Reporter.silent());
        assertEquals(List.of(), records);
    }

    @Test
    void aThreadsListenerSeesOnlyItsOwnThreadAndIsClosedThere() throws InterruptedException {
        List<Observation> records = Collections.synchronizedList(new ArrayList<>());
        Observability.Registration listening = Observability.observe(records::add);
        List<Throwable> thrown = new ArrayList<>();
        Thread other = new Thread(() -> {
            Hegel.run(tc -> tc.draw(integers()), quiet().testCases(1), Reporter.silent());
            try {
                listening.close();
            } catch (IllegalStateException e) {
                thrown.add(e);
            }
        });
        other.start();
        other.join();
        assertEquals(List.of(), records);
        assertEquals(1, thrown.size());
        assertTrue(thrown.get(0).getMessage().contains("closed on the thread that registered it"));
        assertTrue(Observability.enabled());
        listening.close();
        assertFalse(Observability.enabled());
    }

    @Test
    void aListenerForEveryThreadSeesRunsOnOtherThreads() throws InterruptedException {
        List<Observation> records = Collections.synchronizedList(new ArrayList<>());
        List<Long> threads = Collections.synchronizedList(new ArrayList<>());
        try (Observability.Registration listening = Observability.observeAllThreads((observation, thread) -> {
            records.add(observation);
            threads.add(thread);
        })) {
            Thread other =
                    new Thread(() -> Hegel.run(tc -> tc.draw(integers()), quiet().testCases(1), Reporter.silent()));
            other.start();
            other.join();
            Hegel.run(tc -> tc.draw(integers()), quiet().testCases(1), Reporter.silent());
        }
        assertEquals(4, records.size(), records.toString());
        assertEquals(threads.get(0), threads.get(1));
        assertEquals(threads.get(2), threads.get(3));
        assertFalse(threads.get(0).equals(threads.get(2)));
    }

    @Test
    void anExceptionFromAListenerGoesToTheThreadsHandlerAndTheRunGoesOn() {
        List<Throwable> uncaught = new ArrayList<>();
        Thread thread = Thread.currentThread();
        Thread.UncaughtExceptionHandler before = thread.getUncaughtExceptionHandler();
        thread.setUncaughtExceptionHandler((t, e) -> uncaught.add(e));
        RunReport report;
        try (Observability.Registration listening = Observability.observe(observation -> {
            throw new IllegalStateException("listener failed");
        })) {
            report = Hegel.run(tc -> tc.draw(integers()), quiet().testCases(2), Reporter.silent());
        } finally {
            thread.setUncaughtExceptionHandler(before);
        }
        assertEquals(RunStatus.PASSED, report.status());
        assertEquals(3, uncaught.size());
        assertEquals("listener failed", uncaught.get(0).getMessage());
    }

    @Test
    void aNullListenerIsRejected() {
        assertThrows(NullPointerException.class, () -> Observability.observe(null));
        assertThrows(NullPointerException.class, () -> Observability.observeAllThreads(null));
    }

    private static List<String> names(Path directory) throws IOException {
        if (!Files.exists(directory)) {
            return List.of();
        }
        try (Stream<Path> files = Files.list(directory)) {
            return files.map(f -> f.getFileName().toString().replaceFirst("^[0-9-]+_", ""))
                    .sorted()
                    .toList();
        }
    }

    @Test
    void theSettingWritesTheRecordsToItsDirectory() throws IOException {
        Path directory = tmp.resolve("observed");
        Hegel.run(
                tc -> tc.draw(integers(), "x"),
                new Settings().database(Database.disabled()).testCases(2).observability(directory),
                Reporter.silent());
        assertEquals(List.of("info.jsonl", "testcases.jsonl"), names(directory));
        try (Stream<Path> files = Files.list(directory)) {
            for (Path file : files.toList()) {
                for (String line : Files.readAllLines(file)) {
                    Observation record = Observability.decode(line);
                    assertEquals(line, record.json());
                }
            }
        }

        Path unused = tmp.resolve("unused");
        Hegel.run(
                tc -> tc.draw(integers()),
                new Settings()
                        .database(Database.disabled())
                        .testCases(2)
                        .observability(unused)
                        .observability(false),
                Reporter.silent());
        assertEquals(List.of(), names(unused));
    }

    @Test
    void theSettingIsReachedThroughItsStringFormToo() throws IOException {
        Path directory = tmp.resolve("by-name");
        Settings settings = new Settings()
                .database(Database.disabled())
                .testCases(1)
                .set("observability", directory.toString())
                .set("observability_phases", "generate,shrink");
        assertEquals(directory.toString(), settings.observability);
        assertEquals(Phase.GENERATE.bit | Phase.SHRINK.bit, settings.observabilityPhasesMask);
        Hegel.run(tc -> tc.draw(integers()), settings, Reporter.silent());
        assertEquals(List.of("info.jsonl", "testcases.jsonl"), names(directory));

        assertEquals("", settings.set("observability", "default").observability);
        assertNull(settings.set("observability", "disabled").observability);
        assertThrows(IllegalArgumentException.class, () -> settings.set("observability_phases", "sometimes"));
    }

    @Test
    void theFluentSettingsHoldWhatTheEngineIsSent() {
        Settings settings = quiet();
        assertNull(settings.observability);
        assertEquals(Phase.GENERATE.bit | Phase.TARGET.bit, settings.observabilityPhasesMask);
        assertEquals("", settings.observability(true).observability);
        assertEquals("records", settings.observability(Path.of("records")).observability);
        String here = "." + java.io.File.separator;
        assertEquals(here + "default", settings.observability(Path.of("default")).observability);
        assertEquals(here, settings.observability(Path.of("")).observability);
        assertEquals(0, settings.observabilityPhases().observabilityPhasesMask);
        assertEquals(Phase.SHRINK.bit, settings.observabilityPhases(Phase.SHRINK).observabilityPhasesMask);
        IllegalArgumentException e =
                assertThrows(IllegalArgumentException.class, () -> settings.observability((Path) null));
        assertTrue(e.getMessage().contains("must not be null"), e.getMessage());

        FakeLibhegel fake = new FakeLibhegel();
        Runner.run(
                        fake,
                        Settings.resolved(fake, null)
                                .observability(Path.of("records"))
                                .observabilityPhases(Phase.REUSE),
                        tc -> {},
                        Reporter.silent())
                .throwIfFailed();
        assertEquals("records", fake.observability);
        assertEquals(Phase.REUSE.bit, fake.observabilityPhasesMask);

        FakeLibhegel resolving = new FakeLibhegel();
        resolving.resolvedObservability = "from/profile";
        resolving.resolvedObservabilityPhases = Phase.SHRINK.bit;
        Settings resolved = Settings.resolved(resolving, null);
        assertEquals("from/profile", resolved.observability);
        assertEquals(Phase.SHRINK.bit, resolved.observabilityPhasesMask);
    }

    @Test
    void registrationsGoThroughTheBindingInUse() {
        FakeLibhegel fake = new FakeLibhegel();
        Engine.setForTesting(fake);
        try {
            List<Observation> records = new ArrayList<>();
            Observability.Registration listening = Observability.observe(records::add);
            assertEquals(1, fake.observers.size());
            fake.observers
                    .get(1L)
                    .observe(
                            "{\"type\":\"info\",\"title\":\"t\",\"content\":\"c\",\"property\":\"p\",\"run_start\":1.5}",
                            9);
            assertEquals(
                    List.of(new InfoObservation(
                            "p", 1.5, "t", "c", records.get(0).json())),
                    records);
            listening.close();
            assertEquals(List.of(1L), fake.removedObservers);
            assertEquals(Map.of(), fake.observers);
        } finally {
            Engine.reset();
        }
    }

    private static List<TestCaseObservation> observe(java.util.function.Consumer<TestCase> body, Settings settings) {
        List<Observation> records = new ArrayList<>();
        try (Observability.Registration listening = Observability.observe(records::add)) {
            Hegel.run(body, settings, Reporter.silent());
        }
        return cases(records);
    }

    record Point(int x, List<String> tags) {}

    @Test
    void topLevelDrawsAreTheArgumentsAndAreTimed() {
        List<TestCaseObservation> cases = observe(
                tc -> {
                    int x = tc.draw(integers().min(3).max(3), "x");
                    tc.draw(Generators.booleans());
                    tc.drawSilent(Generators.just(new Point(x, List.of("a\ud800"))));
                    tc.drawSilent(Generators.just("quiet"));
                    tc.draw(lists(integers().min(1).max(1)).minSize(2).maxSize(2), "x");
                    tc.assume(x == 3);
                },
                quiet().testCases(2));
        assertEquals(2, cases.size());
        TestCaseObservation observed = cases.get(0);
        Map<String, Object> arguments = observed.arguments();
        assertEquals(java.util.Set.of("x_1", "draw_1", "draw_silent", "draw_silent_2", "x_2"), arguments.keySet());
        assertEquals(3L, arguments.get("x_1"));
        assertTrue(arguments.get("draw_1") instanceof Boolean);
        assertEquals(Map.of("x", 3L, "tags", List.of("a�")), arguments.get("draw_silent"));
        assertEquals("quiet", arguments.get("draw_silent_2"));
        assertEquals(List.of(1L, 1L), arguments.get("x_2"));

        Map<String, Double> timing = observed.timing();
        assertEquals(
                java.util.Set.of(
                        "generate:x_1",
                        "generate:draw_1",
                        "generate:draw_silent",
                        "generate:draw_silent_2",
                        "generate:x_2",
                        "overall:gc",
                        "execute:test"),
                timing.keySet());
        assertTrue(timing.values().stream().allMatch(seconds -> seconds >= 0), timing.toString());

        Map<String, Object> metadata = observed.metadata();
        assertTrue(metadata.get("sys.argv") instanceof List, observed.json());
        assertTrue(((Number) metadata.get("imported_at")).doubleValue() > 1.0e9, observed.json());
        assertEquals(cases.get(1).metadata().get("imported_at"), metadata.get("imported_at"));
        Map<?, ?> predicates = (Map<?, ?>) metadata.get("predicates");
        assertEquals(1, predicates.size(), observed.json());
        String label = (String) predicates.keySet().iterator().next();
        assertTrue(label.matches("assume\\(\\) in lambda\\$\\S+ \\(line \\d+\\)"), label);
        assertEquals(Map.of("satisfied", 1L, "unsatisfied", 0L), predicates.get(label));
        assertNull(metadata.get("status_reason_location"));
    }

    @Test
    void aFailedAssumptionIsTheReasonACaseGaveUp() {
        TestCaseObservation assumed =
                observe(tc -> tc.assume(false), quiet().testCases(1)).get(0);
        assertEquals(TestCaseObservation.Status.GAVE_UP, assumed.status());
        assertEquals("failed to satisfy an assumption", assumed.statusReason());
        String location = (String) assumed.metadata().get("status_reason_location");
        assertTrue(location.matches("ObservabilityTest\\.java:\\d+"), location);
        Map<?, ?> predicates = (Map<?, ?>) assumed.metadata().get("predicates");
        assertEquals(
                Map.of("satisfied", 0L, "unsatisfied", 1L),
                predicates.values().iterator().next());

        TestCaseObservation rejected =
                observe(TestCase::reject, quiet().testCases(1)).get(0);
        assertEquals("failed to satisfy an assumption", rejected.statusReason());
        Map<?, ?> rejections = (Map<?, ?>) rejected.metadata().get("predicates");
        assertTrue(((String) rejections.keySet().iterator().next()).startsWith("reject() in "), rejected.json());

        TestCaseObservation filtered = observe(
                        tc -> tc.draw(integers().filter(x -> false)),
                        quiet().testCases(1).suppressHealthCheck(HealthCheck.FILTER_TOO_MUCH))
                .get(0);
        assertEquals("failed to satisfy an assumption", filtered.statusReason());
        assertNull(filtered.metadata().get("status_reason_location"));
        assertEquals(Map.of(), filtered.metadata().get("predicates"));
    }

    @Test
    void aFailingCaseKeepsTheArgumentsItDrew() {
        List<TestCaseObservation> cases = observe(
                tc -> {
                    tc.draw(integers().min(5).max(5), "x");
                    throw new AssertionError("always");
                },
                quiet().testCases(1));
        TestCaseObservation minimal = cases.get(cases.size() - 1);
        assertEquals(TestCaseObservation.Status.FAILED, minimal.status());
        assertEquals(Map.of("x_1", 5L), minimal.arguments());
        assertTrue(minimal.statusReason().startsWith("AssertionError at "), minimal.json());
        assertTrue(((String) minimal.metadata().get("traceback")).contains("always"), minimal.json());
    }

    static final class Counter {
        int n;

        @Rule
        void add(TestCase tc) {
            n += tc.draw(integers().min(1).max(2), "by");
        }

        @Invariant
        void positive(TestCase tc) {
            assertTrue(n >= 0);
        }
    }

    private static java.util.Set<String> timings(List<TestCaseObservation> cases) {
        java.util.Set<String> keys = new java.util.TreeSet<>();
        cases.forEach(observed -> keys.addAll(observed.timing().keySet()));
        return keys;
    }

    @Test
    void statefulStepsAreTimedByRuleAndInvariant() {
        java.util.Set<String> expected = java.util.Set.of(
                "generate:rule:add", "execute:rule:add", "execute:invariant:positive", "overall:gc", "execute:test");
        List<TestCaseObservation> sequential = observe(tc -> Stateful.run(new Counter(), tc, 3), quiet().testCases(10));
        assertEquals(expected, timings(sequential));
        java.util.Set<String> drawn = new java.util.TreeSet<>();
        sequential.forEach(observed -> drawn.addAll(observed.arguments().keySet()));
        assertTrue(drawn.contains("by_1") && drawn.contains("by_1_2"), drawn.toString());

        List<TestCaseObservation> concurrent = observe(
                tc -> Stateful.run(
                        new Counter(),
                        tc,
                        Stateful.options().stepCount(4).minConcurrency(2).maxConcurrency(2)),
                quiet().testCases(10));
        assertEquals(expected, timings(concurrent));
    }

    @Test
    void argumentKeysNeverRepeat() {
        CaseObservation observation = new CaseObservation();
        assertEquals("generate:x", observation.argumentKey("x"));
        assertEquals("generate:x_2", observation.argumentKey("x_2"));
        assertEquals("generate:x_3", observation.argumentKey("x"));
        assertEquals("generate:x_4", observation.argumentKey("x"));
    }

    @Test
    void theCommandLineIsSplitIntoItsWords() {
        assertEquals(List.of(), CaseObservation.argv(null));
        assertEquals(List.of(), CaseObservation.argv(""));
        assertEquals(List.of("app.Main", "--fast", "7"), CaseObservation.argv("app.Main --fast 7"));
    }

    @Test
    void garbageCollectionTimeIsZeroWithoutTheManagementModule() {
        assertEquals(
                0L,
                GcTime.load(() -> {
                            throw new NoClassDefFoundError("java/lang/management/ManagementFactory");
                        })
                        .getAsLong());
        assertTrue(GcTime.seconds() >= 0);
        assertTrue(GcTime.since(GcTime.clock() + 60) == 0.0);
    }

    @Test
    void anObservedCaseSendsItsDataBeforeItIsCompleted() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.wantsObservation = true;
        Runner.run(fake, Settings.resolved(fake, null), tc -> tc.assume(true), Reporter.silent())
                .throwIfFailed();
        assertEquals(fake.markedStatuses.size(), fake.observationData.size());
        assertEquals("{}", fake.observationData.get(0));
        Map<?, ?> metadata = (Map<?, ?>) Json.parse(fake.observationMetadata.get(0));
        assertEquals(List.of("sys.argv", "imported_at", "timing", "predicates"), List.copyOf(metadata.keySet()));
    }
}
