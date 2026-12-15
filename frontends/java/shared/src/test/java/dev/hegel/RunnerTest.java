package dev.hegel;

import static dev.hegel.Generators.integers;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import dev.hegel.lowlevel.Abi;
import java.io.ByteArrayOutputStream;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.List;
import java.util.Optional;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.Consumer;
import org.junit.jupiter.api.Test;

/** Covers {@link Runner} branches with a fake binding (no engine). */
class RunnerTest {

    private static PrintStream capture(ByteArrayOutputStream buf) {
        return new PrintStream(buf, true, StandardCharsets.UTF_8);
    }

    /** The captured output with platform line endings normalised, so multi-line assertions hold on Windows. */
    private static String normalizedOutput(ByteArrayOutputStream buf) {
        return buf.toString(StandardCharsets.UTF_8).replace("\r\n", "\n");
    }

    private static void run(FakeLibhegel fake, Settings s, Consumer<TestCase> body) {
        Runner.run(fake, s, body, Reporter.printing(capture(new ByteArrayOutputStream())))
                .throwIfFailed();
    }

    @Test
    void happyPathMarksValidAndFreesEverything() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.caseCount = 3;
        run(fake, new Settings().database(Database.disabled()), tc -> tc.draw(integers()));
        assertEquals(List.of(Abi.STATUS_VALID, Abi.STATUS_VALID, Abi.STATUS_VALID), fake.markedStatuses);
        assertEquals(3, fake.freedTestCases);
        assertTrue(fake.runFreed);
        assertTrue(fake.runResultFreed);
        assertTrue(fake.settingsFreed);
    }

    @Test
    void runStartFailurePropagatesAndFreesSettings() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.runStartFails = true;
        fake.lastError = "no start";
        HegelException e = assertThrows(HegelException.class, () -> run(fake, new Settings(), tc -> {}));
        assertTrue(e.getMessage().contains("no start"));
        assertTrue(fake.settingsFreed);
    }

    @Test
    void nextTestCaseFailurePropagates() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.nextTestCaseFails = true;
        fake.lastError = "explode";
        HegelException e = assertThrows(
                HegelException.class, () -> run(fake, new Settings().database(Database.disabled()), tc -> {}));
        assertTrue(e.getMessage().contains("explode"));
        assertTrue(fake.runFreed);
    }

    @Test
    void markCompleteErrorThrowsAndStillFreesTheCase() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.markCompleteRc = Abi.E_ALREADY_COMPLETE;
        assertThrows(HegelException.class, () -> run(fake, new Settings().database(Database.disabled()), tc -> {}));
        assertEquals(1, fake.freedTestCases);
    }

    @Test
    void assumeMapsToInvalid() {
        FakeLibhegel fake = new FakeLibhegel();
        run(fake, new Settings().database(Database.disabled()), tc -> tc.assume(false));
        assertEquals(List.of(Abi.STATUS_INVALID), fake.markedStatuses);
    }

    @Test
    void stopTestMapsToOverrun() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.generateIntegerRc = Abi.E_STOP_TEST;
        run(fake, new Settings().database(Database.disabled()), tc -> tc.draw(integers()));
        assertEquals(List.of(Abi.STATUS_OVERRUN), fake.markedStatuses);
    }

    @Test
    void assertionFailureMapsToInterestingAndRecordsOrigin() {
        FakeLibhegel fake = new FakeLibhegel();
        run(fake, new Settings().database(Database.disabled()), tc -> {
            throw new AssertionError("nope");
        });
        assertEquals(List.of(Abi.STATUS_INTERESTING), fake.markedStatuses);
        assertTrue(fake.markedOrigins.get(0) != null);
    }

    @Test
    void failingCasesCompleteWithTheSummaryAndDetailTheEngineWants() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.caseCount = 4;
        fake.wantsOutputSequence = new boolean[] {false, true, true, true};
        fake.wantsDetailSequence = new boolean[] {false, false, true, false};
        AtomicInteger calls = new AtomicInteger();
        AssertionError err = new AssertionError("nope");
        Runner.run(
                fake,
                new Settings().database(Database.disabled()),
                tc -> {
                    if (calls.incrementAndGet() != 2) {
                        throw err;
                    }
                },
                Reporter.silent());
        assertEquals(
                List.of(Abi.STATUS_INTERESTING, Abi.STATUS_VALID, Abi.STATUS_INTERESTING, Abi.STATUS_INTERESTING),
                fake.markedStatuses);
        String summary = Runner.summary(err, List.of());
        assertEquals(Arrays.asList(null, null, summary, summary), fake.markedSummaries);
        assertTrue(summary.endsWith(": java.lang.AssertionError: nope"), summary);
        String detail = Runner.diagnostic(err);
        assertEquals(Arrays.asList(null, null, detail, null), fake.markedDetails);
        assertTrue(detail.startsWith("java.lang.AssertionError: nope"), detail);
        assertTrue(detail.contains("\tat "), detail);
    }

    @Test
    void summaryIsOneLineLedByTheUserFrame() {
        AssertionError err = new AssertionError("first\r\nsecond\nthird");
        err.setStackTrace(new StackTraceElement[] {
            new StackTraceElement("dev.hegel.Runner", "run", "Runner.java", 1),
            new StackTraceElement("com.example.SortTest", "sorts", "SortTest.java", 23),
        });
        assertEquals("SortTest.java:23: java.lang.AssertionError: first …", Runner.summary(err, List.of()));
    }

    @Test
    void summaryNamesTheFrameItCanAndOmitsAMissingOne() {
        IllegalStateException noFile = new IllegalStateException("x");
        noFile.setStackTrace(new StackTraceElement[] {new StackTraceElement("com.example.T", "m", null, -1)});
        assertEquals("com.example.T: java.lang.IllegalStateException: x", Runner.summary(noFile, List.of()));
        IllegalStateException noLine = new IllegalStateException("x");
        noLine.setStackTrace(new StackTraceElement[] {new StackTraceElement("com.example.T", "m", "T.java", -1)});
        assertEquals("T.java: java.lang.IllegalStateException: x", Runner.summary(noLine, List.of()));
        IllegalStateException noFrame = new IllegalStateException("x");
        noFrame.setStackTrace(new StackTraceElement[0]);
        assertEquals("java.lang.IllegalStateException: x", Runner.summary(noFrame, List.of()));
    }

    @Test
    void summaryFallsBackToTheTypeForAnEmptyRendering() {
        class Blank extends RuntimeException {
            private final String text;

            Blank(String text) {
                this.text = text;
                setStackTrace(new StackTraceElement[0]);
            }

            @Override
            public String toString() {
                return text;
            }
        }
        assertEquals(Blank.class.getName(), Runner.summary(new Blank(null), List.of()));
        assertEquals(Blank.class.getName(), Runner.summary(new Blank(" "), List.of()));
    }

    @Test
    void aSilentReporterGivesTheEngineNoDestination() {
        FakeLibhegel fake = new FakeLibhegel();
        Runner.run(fake, new Settings().database(Database.disabled()), tc -> {}, Reporter.silent());
        assertNull(fake.output);
        Runner.run(fake, new Settings().database(Database.disabled()), tc -> {}, new Reporter() {});
        assertNotNull(fake.output);
    }

    @Test
    void hegelExceptionFromBodyPropagates() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.generateBooleanRc = Abi.E_BACKEND;
        assertThrows(
                HegelException.class,
                () -> run(fake, new Settings().database(Database.disabled()), tc -> tc.draw(Generators.booleans())));
        // The case was not marked complete; run_free drains it, but the handle was still freed.
        assertTrue(fake.markedStatuses.isEmpty());
        assertEquals(1, fake.freedTestCases);
    }

    @Test
    void failedRunReplaysTheBlobAndRethrowsTheOriginalException() {
        // The default (report_multiple_failures off) surfaces the body's own exception instance —
        // no "Property-based test failed with ..." wrapper — so the stack trace and type are the user's. Covers both an
        // Error (e.g. an assertion failure) and a RuntimeException.
        AssertionError err = new AssertionError("boom-error");
        assertSame(
                err,
                assertThrows(
                        AssertionError.class,
                        () -> runFailing(tc -> {
                            throw err;
                        })));
        IllegalStateException rt = new IllegalStateException("boom-rt");
        assertSame(
                rt,
                assertThrows(
                        IllegalStateException.class,
                        () -> runFailing(tc -> {
                            throw rt;
                        })));
    }

    /** Drive a run whose result is FAILED with one blob, replaying {@code body}. */
    private static FakeLibhegel runFailing(Consumer<TestCase> body) {
        FakeLibhegel fake = new FakeLibhegel();
        fake.runStatus = Abi.RUN_STATUS_FAILED;
        fake.failureBlobs.add("blob-1");
        run(fake, new Settings().database(Database.disabled()), body);
        return fake;
    }

    @Test
    void failuresAreReportedFromTheCaptureWithoutAClientReplay() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.runStatus = Abi.RUN_STATUS_FAILED;
        fake.failureBlobs.add("blob-xyz");
        assertThrows(
                AssertionError.class,
                () -> run(fake, new Settings().database(Database.disabled()), tc -> {
                    throw new AssertionError("always");
                }));
        // The engine owns every replay: nothing is replayed from the blob client-side.
        assertTrue(fake.replayedBlobs.isEmpty());
        assertNull(fake.startedBlob);
        assertEquals(1, fake.freedTestCases);
    }

    @Test
    void failureWithoutACapturedExecutionIsAnInternalError() {
        // The engine reports a failure whose origin never failed in this process: a plumbing bug.
        FakeLibhegel fake = new FakeLibhegel();
        fake.runStatus = Abi.RUN_STATUS_FAILED;
        fake.failureBlobs.add("blob-1");
        fake.failureOrigins.add("AssertionError at Elsewhere.java:1");
        HegelException e = assertThrows(
                HegelException.class, () -> run(fake, new Settings().database(Database.disabled()), tc -> {}));
        assertTrue(e.getMessage().contains("no captured failing execution"), e.getMessage());
        assertTrue(e.getMessage().contains("Elsewhere.java:1"), e.getMessage());
    }

    @Test
    void casesWhoseOutputIsUnwantedKeepOnlyTheirException() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.wantsOutputSequence = new boolean[] {false};
        fake.runStatus = Abi.RUN_STATUS_FAILED;
        fake.failureBlobs.add("blob-1");
        ByteArrayOutputStream buf = new ByteArrayOutputStream();
        AssertionError err = new AssertionError("always");
        RunReport report = Runner.run(
                fake,
                new Settings().database(Database.disabled()).printBlob(false),
                tc -> {
                    tc.draw(integers(), "x");
                    tc.note("unseen");
                    throw err;
                },
                Reporter.printing(capture(buf)));
        assertSame(err, report.failures().get(0).exception());
        assertTrue(report.failures().get(0).draws().isEmpty());
        assertTrue(report.failures().get(0).output().isEmpty());
        assertEquals("", normalizedOutput(buf));
    }

    @Test
    void multipleFailuresAggregateWithSuppressedOriginals() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.caseCount = 2; // one case per distinct bug
        fake.runStatus = Abi.RUN_STATUS_FAILED;
        fake.failureBlobs.add("blob-1");
        fake.failureBlobs.add("blob-2");
        AtomicInteger replay = new AtomicInteger();
        ByteArrayOutputStream buf = new ByteArrayOutputStream();
        AssertionError e = assertThrows(
                AssertionError.class,
                () -> Runner.run(
                                fake,
                                new Settings().database(Database.disabled()).reportMultipleFailures(true),
                                tc -> {
                                    if (replay.incrementAndGet() % 2 == 1) {
                                        throw new AssertionError("bug one");
                                    }
                                    throw new IllegalStateException("bug two");
                                },
                                Reporter.printing(capture(buf)))
                        .throwIfFailed());
        assertTrue(e.getMessage().startsWith("Property-based test failed with 2 distinct failures."), e.getMessage());
        assertTrue(e.getMessage().contains("bug one"), e.getMessage());
        assertTrue(e.getMessage().contains("bug two"), e.getMessage());
        assertEquals(2, e.getSuppressed().length);
        assertTrue(normalizedOutput(buf).contains("2 distinct failures"), normalizedOutput(buf));
    }

    @Test
    void quietMultipleFailuresPrintNoHeaderOrSeparators() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.caseCount = 2;
        fake.runStatus = Abi.RUN_STATUS_FAILED;
        fake.failureBlobs.add("blob-1");
        fake.failureBlobs.add("blob-2");
        AtomicInteger replay = new AtomicInteger();
        ByteArrayOutputStream buf = new ByteArrayOutputStream();
        assertThrows(
                AssertionError.class,
                () -> Runner.run(
                                fake,
                                new Settings()
                                        .database(Database.disabled())
                                        .reportMultipleFailures(true)
                                        .printBlob(false)
                                        .verbosity(Verbosity.QUIET),
                                tc -> {
                                    if (replay.incrementAndGet() % 2 == 1) {
                                        throw new AssertionError("bug one");
                                    }
                                    throw new IllegalStateException("bug two");
                                },
                                Reporter.printing(capture(buf)))
                        .throwIfFailed());
        assertEquals("", normalizedOutput(buf));
    }

    @Test
    void aggregateMessageHandlesNullExceptionMessages() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.caseCount = 2;
        fake.runStatus = Abi.RUN_STATUS_FAILED;
        fake.failureBlobs.add("blob-1");
        fake.failureBlobs.add("blob-2");
        AtomicInteger calls = new AtomicInteger();
        AssertionError e = assertThrows(
                AssertionError.class,
                () -> run(fake, new Settings(), tc -> {
                    if (calls.incrementAndGet() == 1) {
                        throw new IllegalStateException(); // null message
                    }
                    throw new UnsupportedOperationException(); // null message
                }));
        assertTrue(e.getMessage().contains(IllegalStateException.class.getName()), e.getMessage());
        assertTrue(e.getMessage().contains(UnsupportedOperationException.class.getName()), e.getMessage());
    }

    @Test
    void printBlobPrintsTheReproducerLine() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.runStatus = Abi.RUN_STATUS_FAILED;
        fake.failureBlobs.add("blob-b64");
        ByteArrayOutputStream buf = new ByteArrayOutputStream();
        assertThrows(
                AssertionError.class,
                () -> Runner.run(
                                fake,
                                new Settings().database(Database.disabled()).printBlob(true),
                                tc -> {
                                    throw new AssertionError("always");
                                },
                                Reporter.printing(capture(buf)))
                        .throwIfFailed());
        String out = normalizedOutput(buf);
        assertTrue(
                out.contains("To reproduce this failure, call this on the test's Settings:\n"
                        + "    .reproduceFailure(\"blob-b64\")"),
                out);
    }

    @Test
    void anAnnotatedTestIsToldToReplayThroughItsAnnotation() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.runStatus = Abi.RUN_STATUS_FAILED;
        fake.failureBlobs.add("blob-b64");
        ByteArrayOutputStream buf = new ByteArrayOutputStream();
        Runner.run(
                fake,
                new Settings().database(Database.disabled()).printBlob(true).annotated(),
                tc -> {
                    throw new AssertionError("always");
                },
                Reporter.printing(capture(buf)));
        String out = normalizedOutput(buf);
        assertTrue(
                out.contains("To reproduce this failure, add this to the test's @HegelTest annotation:\n"
                        + "    reproduceFailure = \"blob-b64\""),
                out);
    }

    @Test
    void healthCheckErrorSurfacesAsHealthCheckFailure() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.runStatus = Abi.RUN_STATUS_ERROR;
        fake.runError = "FailedHealthCheck: FilterTooMuch — too many rejected";
        fake.runErrorKind = Abi.RUN_ERROR_HEALTH_CHECK;
        fake.runErrorHealthCheck = Abi.HC_FILTER_TOO_MUCH;
        HealthCheckFailure e = assertThrows(
                HealthCheckFailure.class,
                () -> run(fake, new Settings().database(Database.disabled()), tc -> tc.assume(false)));
        assertTrue(e.getMessage().contains("FilterTooMuch"), e.getMessage());
    }

    @Test
    void otherRunErrorsSurfaceAsHegelException() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.runStatus = Abi.RUN_STATUS_ERROR;
        fake.runError = "engine exploded";
        HegelException e = assertThrows(
                HegelException.class, () -> run(fake, new Settings().database(Database.disabled()), tc -> {}));
        assertEquals("engine exploded", e.getMessage());
    }

    @Test
    void nullRunErrorBecomesEmptyMessage() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.runStatus = Abi.RUN_STATUS_ERROR;
        fake.runError = null;
        HegelException e = assertThrows(
                HegelException.class, () -> run(fake, new Settings().database(Database.disabled()), tc -> {}));
        assertEquals("", e.getMessage());
    }

    @Test
    void reproduceFailureStartsABlobRun() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.runStatus = Abi.RUN_STATUS_FAILED;
        fake.failureBlobs.add(null);
        IllegalStateException err = new IllegalStateException("reproduced");
        assertSame(
                err,
                assertThrows(
                        IllegalStateException.class,
                        () -> run(fake, new Settings().reproduceFailure("stored-blob"), tc -> {
                            throw err;
                        })));
        assertEquals("stored-blob", fake.startedBlob);
        assertTrue(fake.replayedBlobs.isEmpty());
        assertTrue(fake.runFreed);
        assertTrue(fake.settingsFreed);
    }

    @Test
    void reproduceFailureReportsAStaleBlob() {
        // The engine's blob run passed: none of its replays failed.
        FakeLibhegel fake = new FakeLibhegel();
        DidNotReproduceException e = assertThrows(
                DidNotReproduceException.class,
                () -> run(fake, new Settings().reproduceFailure("stale", "staler"), tc -> {}));
        assertEquals(Runner.STALE_BLOB, e.getMessage());
        assertEquals(List.of("stale", "staler"), fake.startedBlobs);
    }

    @Test
    void reproduceFailureReplaysEveryBlobAndReportsEveryFailure() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.runStatusQueue.addAll(List.of(Abi.RUN_STATUS_FAILED, Abi.RUN_STATUS_PASSED, Abi.RUN_STATUS_FAILED));
        fake.failureBlobs.add(null);
        int[] calls = {0};
        RunReport report = Runner.run(
                fake,
                new Settings().reproduceFailure("a", "b", "c"),
                tc -> {
                    if (++calls[0] == 1) {
                        throw new IllegalStateException("first");
                    }
                    if (calls[0] == 3) {
                        throw new AssertionError("third");
                    }
                },
                Reporter.silent());
        assertEquals(List.of("a", "b", "c"), fake.startedBlobs);
        assertEquals(RunStatus.FAILED, report.status());
        assertEquals(2, report.failures().size());
        assertInstanceOf(IllegalStateException.class, report.failures().get(0).exception());
        assertInstanceOf(AssertionError.class, report.failures().get(1).exception());
    }

    @Test
    void anErroredReplayAfterAReproducedFailureStillReportsTheFailure() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.runStatusQueue.addAll(List.of(Abi.RUN_STATUS_FAILED, Abi.RUN_STATUS_ERROR, Abi.RUN_STATUS_FAILED));
        fake.runError = "health check failed";
        fake.runErrorKind = Abi.RUN_ERROR_HEALTH_CHECK;
        fake.runErrorHealthCheck = Abi.HC_FILTER_TOO_MUCH;
        fake.failureBlobs.add(null);
        RunReport report = Runner.run(
                fake,
                new Settings().reproduceFailure("a", "b", "c"),
                tc -> {
                    throw new IllegalStateException("always");
                },
                Reporter.silent());
        assertEquals(List.of("a", "b"), fake.startedBlobs);
        assertEquals(RunStatus.FAILED, report.status());
        assertEquals(1, report.failures().size());
        assertEquals(Optional.of(HealthCheck.FILTER_TOO_MUCH), report.failedHealthCheck());
    }

    @Test
    void reproduceFailureSurfacesAnErroredReplay() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.runStatus = Abi.RUN_STATUS_ERROR;
        fake.runError = "health check failed";
        fake.runErrorKind = Abi.RUN_ERROR_HEALTH_CHECK;
        fake.runErrorHealthCheck = Abi.HC_FILTER_TOO_MUCH;
        HealthCheckFailure e = assertThrows(
                HealthCheckFailure.class, () -> run(fake, new Settings().reproduceFailure("???"), tc -> {}));
        assertEquals("health check failed", e.getMessage());
        assertEquals(Optional.of(HealthCheck.FILTER_TOO_MUCH), e.healthCheck());
    }

    @Test
    void nondeterminismStrictnessIsAlwaysSent() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.resolvedStrictness = Abi.NONDETERMINISM_ERROR;
        run(fake, Settings.resolved(fake, null).database(Database.disabled()), tc -> {});
        assertEquals(Integer.valueOf(Abi.NONDETERMINISM_ERROR), fake.strictness);
        run(
                fake,
                new Settings().database(Database.disabled()).nondeterminismStrictness(NondeterminismStrictness.WARN),
                tc -> {});
        assertEquals(Integer.valueOf(Abi.NONDETERMINISM_WARN), fake.strictness);
    }

    @Test
    void resolvedStrictnessIsReadFromTheEngine() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.resolvedStrictness = Abi.NONDETERMINISM_ERROR;
        assertEquals(NondeterminismStrictness.ERROR, Settings.resolved(fake, null).nondeterminismStrictness);
        assertEquals(
                NondeterminismStrictness.QUIET, Settings.resolved(new FakeLibhegel(), null).nondeterminismStrictness);
        Settings[] seen = new Settings[1];
        Reporter reporter = new Reporter() {
            @Override
            public void runStarted(Settings settings) {
                seen[0] = settings;
            }
        };
        Runner.run(
                fake,
                new Settings().database(Database.disabled()),
                tc -> {},
                reporter,
                s -> fake.settingsVerbosity(s, Abi.VERBOSITY_QUIET));
        assertEquals(Verbosity.QUIET, seen[0].verbosity);

        FakeLibhegel unknown = new FakeLibhegel();
        unknown.resolvedStrictness = 99;
        HegelException e = assertThrows(HegelException.class, () -> Settings.resolved(unknown, null));
        assertTrue(e.getMessage().contains("99"), e.getMessage());

        FakeLibhegel unknownVerbosity = new FakeLibhegel();
        e = assertThrows(
                HegelException.class,
                () -> Runner.run(
                        unknownVerbosity,
                        new Settings().database(Database.disabled()),
                        tc -> {},
                        reporter,
                        s -> unknownVerbosity.settingsVerbosity(s, 98)));
        assertTrue(e.getMessage().contains("hegel_verbosity_t value 98"), e.getMessage());
    }

    @Test
    void theResolvedBackendIsSentUnlessReplaced() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.resolvedBackend = Abi.BACKEND_URANDOM;
        Settings resolved = Settings.resolved(fake, null);
        assertEquals(Backend.URANDOM, resolved.backend);
        run(fake, resolved, tc -> {});
        assertEquals(Abi.BACKEND_URANDOM, fake.backendCode);
        FakeLibhegel explicit = new FakeLibhegel();
        run(explicit, new Settings().backend(Backend.DEFAULT), tc -> {});
        assertEquals(Abi.BACKEND_DEFAULT, explicit.backendCode);

        FakeLibhegel unknown = new FakeLibhegel();
        unknown.resolvedBackend = 99;
        HegelException e = assertThrows(HegelException.class, () -> Settings.resolved(unknown, null));
        assertTrue(e.getMessage().contains("99"), e.getMessage());
    }

    @Test
    void theAnnotationSentinelsAreRejected() {
        assertThrows(IllegalArgumentException.class, () -> new Settings().backend(Backend.AUTO));
        assertThrows(IllegalArgumentException.class, () -> new Settings().verbosity(Verbosity.DEFAULT));
        assertThrows(
                IllegalArgumentException.class,
                () -> new Settings().nondeterminismStrictness(NondeterminismStrictness.DEFAULT));
    }

    @Test
    void settingsBranchesAllApplied() {
        FakeLibhegel fake = new FakeLibhegel();
        Settings s = new Settings()
                .testCases(10)
                .seed(7)
                .derandomize(true)
                .reportMultipleFailures(false)
                .backend(Backend.URANDOM)
                .suppressHealthCheck(HealthCheck.FILTER_TOO_MUCH, HealthCheck.TOO_SLOW)
                .phases(Phase.GENERATE, Phase.SHRINK)
                .verbosity(Verbosity.VERBOSE)
                .database(Database.path("/tmp/hegel-db"))
                .name("myTest");
        run(fake, s, tc -> {});
        assertEquals(List.of(Abi.STATUS_VALID), fake.markedStatuses);
        assertEquals(Phase.GENERATE.bit | Phase.SHRINK.bit, fake.phasesMask);
        assertEquals(HealthCheck.FILTER_TOO_MUCH.bit | HealthCheck.TOO_SLOW.bit, fake.suppressMask);
        assertEquals(Abi.BACKEND_URANDOM, fake.backendCode);
        assertEquals("/tmp/hegel-db", fake.databasePath);
        assertEquals("myTest", fake.databaseKey);
    }

    @Test
    void suppressingNoHealthChecksIsSentAndReplacesEarlierSuppressions() {
        FakeLibhegel resolved = new FakeLibhegel();
        resolved.resolvedSuppressMask = Abi.HC_TOO_SLOW;
        run(resolved, Settings.resolved(resolved, null), tc -> {});
        assertEquals(Abi.HC_TOO_SLOW, resolved.suppressMask);

        FakeLibhegel none = new FakeLibhegel();
        run(none, new Settings().suppressHealthCheck(HealthCheck.TOO_SLOW).suppressHealthCheck(), tc -> {});
        assertEquals(0, none.suppressMask);
    }

    @Test
    void databaseDisabledAndCiDefaults() {
        // A disabled database still sends the key: the engine derives the derandomized seed from it.
        FakeLibhegel disabled = new FakeLibhegel();
        run(disabled, new Settings().database(Database.disabled()).name("d"), tc -> {});
        assertEquals("", disabled.databasePath);
        assertEquals("d", disabled.databaseKey);

        FakeLibhegel defaultLocation = new FakeLibhegel();
        run(defaultLocation, new Settings().database(Database.defaultLocation()), tc -> {});
        assertNull(defaultLocation.databasePath);

        // What the settings resolved from the engine's profile (which disables the database and
        // derandomizes in CI) is sent back as it was read. A name derives a key.
        FakeLibhegel named = new FakeLibhegel();
        named.resolvedDatabase = "";
        named.resolvedDerandomize = true;
        named.resolvedTestCases = 7;
        Runner.run(
                named,
                Settings.resolved(named, null).name("t"),
                tc -> {},
                Reporter.printing(capture(new ByteArrayOutputStream())));
        assertEquals("", named.databasePath);
        assertEquals(Boolean.TRUE, named.derandomize);
        assertEquals(Long.valueOf(7), named.testCases);
        assertEquals("t", named.databaseKey);
    }

    @Test
    void settingsConstructionFailuresAreTranslated() {
        // The engine applies the HEGEL_* variables and hegel.toml while constructing the handle: a
        // malformed one is the caller's mistake, anything else is an engine error.
        FakeLibhegel malformed = new FakeLibhegel();
        malformed.settingsNewForProfileRc = Abi.E_INVALID_ARG;
        malformed.lastError = "HEGEL_TEST_CASES must be a positive integer, got \"lots\"";
        IllegalArgumentException e =
                assertThrows(IllegalArgumentException.class, () -> run(malformed, new Settings(), tc -> {}));
        assertEquals(malformed.lastError, e.getMessage());
        assertTrue(!malformed.settingsFreed);

        FakeLibhegel broken = new FakeLibhegel();
        broken.settingsNewForProfileRc = Abi.E_INTERNAL;
        HegelException h = assertThrows(HegelException.class, () -> run(broken, new Settings(), tc -> {}));
        assertTrue(h.getMessage().contains("hegel_settings_new_for_profile"), h.getMessage());
    }

    @Test
    void reportersSeeTheEngineResolvedSettings() {
        Settings[] seen = new Settings[1];
        Reporter recording = new Reporter() {
            @Override
            public void runStarted(Settings settings) {
                seen[0] = settings;
            }
        };
        // The values the engine resolved (profile + HEGEL_* variables) are reported.
        FakeLibhegel fromEngine = new FakeLibhegel();
        fromEngine.resolvedTestCases = 250;
        fromEngine.resolvedPrintBlob = true;
        Runner.run(fromEngine, Settings.resolved(fromEngine, null), tc -> {}, recording);
        assertEquals(250L, seen[0].testCases);
        assertTrue(seen[0].printBlob);

        // Explicit: the caller's values win, and the test-case budget reaches the engine.
        FakeLibhegel explicit = new FakeLibhegel();
        explicit.resolvedPrintBlob = true;
        Runner.run(explicit, new Settings().testCases(3).printBlob(false), tc -> {}, recording);
        assertEquals(Long.valueOf(3), explicit.testCases);
        assertEquals(Boolean.FALSE, explicit.printBlob);
        assertEquals(3L, seen[0].testCases);
        assertFalse(seen[0].printBlob);
    }

    @Test
    void originFallsBackToClassNameWithoutUserFrame() {
        Throwable t = new RuntimeException("x");
        t.setStackTrace(new StackTraceElement[] {});
        assertEquals(RuntimeException.class.getName(), Runner.originOf(t, List.of()));
    }

    @Test
    void infrastructurePackagesAreSkippedWhenLocatingTheOrigin() {
        RuntimeException t = new RuntimeException("x");
        t.setStackTrace(new StackTraceElement[] {
            new StackTraceElement("my.infra.Glue", "call", "Glue.java", 5),
            new StackTraceElement("com.example.Body", "prop", "Body.java", 42),
        });
        assertEquals("RuntimeException at Glue.java:5", Runner.originOf(t, List.of()));
        assertEquals("RuntimeException at Body.java:42", Runner.originOf(t, List.of("my.infra.")));

        // The setting reaches the origin handed to the engine.
        FakeLibhegel fake = new FakeLibhegel();
        run(fake, new Settings().database(Database.disabled()).infrastructurePackages("my.infra."), tc -> {
            throw t;
        });
        assertEquals(List.of("RuntimeException at Body.java:42"), fake.markedOrigins);
    }

    @Test
    void caveatIsPrintedAndABloblessFailurePrintsNoReproducer() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.runStatus = Abi.RUN_STATUS_FAILED;
        fake.failureBlobs.add(null);
        fake.failureCaveats.add("nondeterministic failure, unconfirmed: failed 0 of 20 replays");
        ByteArrayOutputStream buf = new ByteArrayOutputStream();
        RunReport report = Runner.run(
                fake,
                new Settings().database(Database.disabled()).printBlob(true),
                tc -> {
                    tc.draw(integers().min(0), "x");
                    throw new AssertionError("sometimes");
                },
                Reporter.printing(capture(buf)));
        assertTrue(report.failures().get(0).nondeterministic());
        String out = normalizedOutput(buf);
        assertEquals("var x_1 = 0;\nnote: nondeterministic failure, unconfirmed: failed 0 of 20 replays\n", out);
    }

    @Test
    void quietRunsPrintNoCaveat() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.runStatus = Abi.RUN_STATUS_FAILED;
        fake.failureBlobs.add("nd-blob");
        fake.failureCaveats.add("nondeterministic failure, confirmed: failed 9 of 20 replays");
        ByteArrayOutputStream buf = new ByteArrayOutputStream();
        Runner.run(
                fake,
                new Settings().database(Database.disabled()).printBlob(true).verbosity(Verbosity.QUIET),
                tc -> {
                    throw new AssertionError("sometimes");
                },
                Reporter.printing(capture(buf)));
        String out = normalizedOutput(buf);
        assertTrue(!out.contains("note:"), out);
        assertTrue(out.contains(".reproduceFailure(\"nd-blob\")"), out);
    }
}
