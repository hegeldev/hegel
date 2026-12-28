package dev.hegel;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import dev.hegel.lowlevel.Abi;
import dev.hegel.lowlevel.Libhegel;
import java.lang.reflect.Method;
import java.util.List;
import org.junit.jupiter.api.Test;

/** Targeted tests closing remaining coverage branches. */
class CoverageTest {
    // --- Abi helpers ---
    @Test
    void fnv1aMatchesKnownVector() {
        // FNV-1a 64-bit of the empty string is the offset basis.
        assertEquals(0xcbf29ce484222325L, Label.of(""));
        assertTrue(Label.COMPOSITE == Label.of("hegel.composite"));
    }

    // --- StringGeneratorHandle and SpecHandle cleanup ---
    @Test
    void handleFreeReleasesThroughItsBinding() {
        FakeLibhegel fake = new FakeLibhegel();
        new StringGeneratorHandle.Free(fake, FakeLibhegel.STRING_GEN).run();
        assertEquals(1, fake.freedStringGenerators);
        new SpecHandle.Free(fake, FakeLibhegel.DATE_OPTIONS, Libhegel::dateOptionsFree).run();
        assertEquals(1, fake.freedDateOptions);
        new SpecHandle.Free(fake, FakeLibhegel.TIMEZONE_SPEC, Libhegel::timezoneSpecFree).run();
        assertEquals(1, fake.freedTimezoneSpecs);
        new SpecHandle.Free(fake, FakeLibhegel.ZONED_SPEC, Libhegel::zonedSpecFree).run();
        assertEquals(1, fake.freedZonedSpecs);
        new SpecHandle.Free(fake, FakeLibhegel.SPAN_SPEC, Libhegel::spanSpecFree).run();
        assertEquals(1, fake.freedSpanSpecs);
    }

    // --- checked exceptions from rules fail the property, wrapped with the cause preserved ---
    @Test
    void checkedExceptionsFromRulesFailTheProperty() {
        class ThrowsChecked {
            @Rule
            void io(TestCase t) throws java.io.IOException {
                throw new java.io.IOException("io failure");
            }
        }
        FakeLibhegel fake = new FakeLibhegel();
        fake.ruleSequence = new long[] {0};
        TestCase tc = fakeTestCase(fake);
        RuntimeException e = assertThrows(RuntimeException.class, () -> Stateful.run(new ThrowsChecked(), tc));
        assertTrue(e.getCause() instanceof java.io.IOException, String.valueOf(e.getCause()));
        // The machine handle is released even when a rule fails.
        assertEquals(1, fake.freedStateMachines);
    }

    // --- HegelTestExtension static helpers ---
    static class Holder {
        @HegelTest(seed = 5)
        void seeded(TestCase tc) {}

        @HegelTest
        void unseeded(TestCase tc) {}

        void plain(TestCase tc) {}

        @HegelTest(
                derandomize = OptBoolean.TRUE,
                phases = {Phase.GENERATE},
                suppressHealthCheck = {HealthCheck.TOO_SLOW},
                backend = Backend.URANDOM,
                nondeterminismStrictness = NondeterminismStrictness.ERROR,
                reportMultipleFailures = OptBoolean.TRUE,
                stopOnFirstFailure = OptBoolean.TRUE,
                showStatistics = OptBoolean.TRUE,
                unboundedChoices = OptBoolean.TRUE,
                verbosity = Verbosity.VERBOSE,
                profile = "ci",
                printBlob = OptBoolean.TRUE,
                reproduceFailure = "blob-xyz",
                name = "custom")
        void configured(TestCase tc) {}

        @HegelTest(
                derandomize = OptBoolean.FALSE,
                printBlob = OptBoolean.FALSE,
                reportMultipleFailures = OptBoolean.FALSE,
                stopOnFirstFailure = OptBoolean.FALSE,
                showStatistics = OptBoolean.FALSE,
                unboundedChoices = OptBoolean.FALSE,
                phases = {},
                database = Database.DISABLED)
        void derandomFalseEmptyPhases(TestCase tc) {}

        @HegelTest(database = "/tmp/hdb")
        void customDb(TestCase tc) {}

        @HegelTest(database = Database.DEFAULT_LOCATION)
        void defaultDb(TestCase tc) {}

        @HegelTest(suppressHealthCheck = HealthCheck.NONE)
        void suppressNone(TestCase tc) {}
    }

    @Test
    void hegelTestHelpers() throws Exception {
        Method seeded = Holder.class.getDeclaredMethod("seeded", TestCase.class);
        Method unseeded = Holder.class.getDeclaredMethod("unseeded", TestCase.class);
        Method plain = Holder.class.getDeclaredMethod("plain", TestCase.class);

        assertTrue(HegelTestExtension.isHegelTest(seeded));
        assertFalse(HegelTestExtension.isHegelTest(plain));
        assertFalse(HegelTestExtension.isHegelTest(null));

        assertTrue(HegelTestExtension.isTestCaseParam(TestCase.class));
        assertFalse(HegelTestExtension.isTestCaseParam(String.class));

        Settings withSeed =
                HegelTestExtension.settingsFrom(seeded.getAnnotation(HegelTest.class), seeded, Holder.class);
        assertEquals(5L, withSeed.seed);
        assertTrue(withSeed.hasSeed);

        // Defaults: every engine setting as the default profile resolves it, no blob replay, the
        // class-qualified method name as the property name, and the method as the test location.
        Settings resolved = new Settings();
        Settings noSeed =
                HegelTestExtension.settingsFrom(unseeded.getAnnotation(HegelTest.class), unseeded, Holder.class);
        assertEquals(resolved.hasSeed, noSeed.hasSeed);
        assertEquals(resolved.derandomize, noSeed.derandomize);
        assertEquals(resolved.phasesMask, noSeed.phasesMask);
        assertEquals(resolved.database.kind, noSeed.database.kind);
        assertEquals(resolved.suppressMask, noSeed.suppressMask);
        assertEquals(resolved.backend, noSeed.backend);
        assertEquals(resolved.nondeterminismStrictness, noSeed.nondeterminismStrictness);
        assertEquals(resolved.reportMultipleFailures, noSeed.reportMultipleFailures);
        assertEquals(resolved.stopOnFirstFailure, noSeed.stopOnFirstFailure);
        assertEquals(resolved.showStatistics, noSeed.showStatistics);
        assertEquals(resolved.unboundedChoices, noSeed.unboundedChoices);
        assertEquals(resolved.verbosity, noSeed.verbosity);
        assertEquals(resolved.printBlob, noSeed.printBlob);
        assertEquals(resolved.testCases, noSeed.testCases);
        assertEquals(List.of(), noSeed.reproduceFailure);
        assertTrue(noSeed.annotated);
        assertEquals("dev.hegel.CoverageTest$Holder.unseeded", noSeed.name);
        assertEquals(
                new TestLocation("dev/hegel/CoverageTest.java", 65, "dev.hegel.CoverageTest$Holder", "unseeded"),
                noSeed.testLocation);

        // Fully-configured: derandomize forced on, a single explicit phase, a suppressed check,
        // explicit backend, multi-failure and blob options, and a name override.
        Method configured = Holder.class.getDeclaredMethod("configured", TestCase.class);
        Settings c =
                HegelTestExtension.settingsFrom(configured.getAnnotation(HegelTest.class), configured, Holder.class);
        assertTrue(c.derandomize);
        assertEquals(Phase.GENERATE.bit, c.phasesMask);
        assertEquals(HealthCheck.TOO_SLOW.bit, c.suppressMask);
        assertEquals(Backend.URANDOM, c.backend);
        assertEquals(NondeterminismStrictness.ERROR, c.nondeterminismStrictness);
        assertTrue(c.reportMultipleFailures);
        assertTrue(c.stopOnFirstFailure);
        assertTrue(c.showStatistics);
        assertTrue(c.unboundedChoices);
        assertEquals(Verbosity.VERBOSE, c.verbosity);
        assertEquals(Database.Kind.DISABLED, c.database.kind);
        assertTrue(c.printBlob);
        assertEquals(List.of("blob-xyz"), c.reproduceFailure);
        assertEquals("custom", c.name);

        // derandomize forced off, an explicitly empty phase set (runs nothing — distinct from the
        // all-phases default), and the database disabled.
        Method emptyPhases = Holder.class.getDeclaredMethod("derandomFalseEmptyPhases", TestCase.class);
        Settings e =
                HegelTestExtension.settingsFrom(emptyPhases.getAnnotation(HegelTest.class), emptyPhases, Holder.class);
        assertFalse(e.derandomize);
        assertFalse(e.printBlob);
        assertFalse(e.reportMultipleFailures);
        assertFalse(e.stopOnFirstFailure);
        assertFalse(e.showStatistics);
        assertFalse(e.unboundedChoices);
        assertEquals(0, e.phasesMask);
        assertEquals(Database.Kind.DISABLED, e.database.kind);

        // A custom (compile-time) database path.
        Method customDb = Holder.class.getDeclaredMethod("customDb", TestCase.class);
        Settings d = HegelTestExtension.settingsFrom(customDb.getAnnotation(HegelTest.class), customDb, Holder.class);
        assertEquals(Database.Kind.PATH, d.database.kind);
        assertEquals("/tmp/hdb", d.database.path);

        Method defaultDb = Holder.class.getDeclaredMethod("defaultDb", TestCase.class);
        Settings dd =
                HegelTestExtension.settingsFrom(defaultDb.getAnnotation(HegelTest.class), defaultDb, Holder.class);
        assertEquals(Database.Kind.DEFAULT_LOCATION, dd.database.kind);

        // HealthCheck.NONE suppresses nothing, overriding a profile's suppressions.
        Method suppressNone = Holder.class.getDeclaredMethod("suppressNone", TestCase.class);
        Settings n = HegelTestExtension.settingsFrom(
                suppressNone.getAnnotation(HegelTest.class), suppressNone, Holder.class);
        assertEquals(0, n.suppressMask);

        Settings inherited =
                HegelTestExtension.settingsFrom(unseeded.getAnnotation(HegelTest.class), unseeded, SubHolder.class);
        assertEquals("dev.hegel.CoverageTest$SubHolder.unseeded", inherited.name);
        assertEquals(
                new TestLocation("dev/hegel/CoverageTest.java", 65, "dev.hegel.CoverageTest$SubHolder", "unseeded"),
                inherited.testLocation);
    }

    static class SubHolder extends Holder {}

    // --- generators: stale-handle rebuild and IPv6 formatting ---
    @Test
    void cachedStringHandlesAreRebuiltForANewBinding() {
        var emailGen = Generators.emails();
        FakeLibhegel first = new FakeLibhegel();
        drawWith(first, emailGen);
        FakeLibhegel second = new FakeLibhegel();
        second.stringValue = "b@c.d";
        drawWith(second, emailGen); // must rebuild rather than draw through the stale handle
        FakeLibhegel third = new FakeLibhegel();
        third.stringGeneratorEmailRc = Abi.E_INVALID_ARG;
        assertThrows(IllegalArgumentException.class, () -> drawWith(third, emailGen));
    }

    private static <T> T drawWith(FakeLibhegel fake, Generator<T> gen) {
        TestCase tc = new TestCase(new LiveDataSource(fake, FakeLibhegel.TC), false);
        return tc.draw(gen);
    }

    @Test
    void ipv6FormattingCompressesTheLongestZeroRun() {
        assertEquals("::", fmt6(new int[] {0, 0, 0, 0, 0, 0, 0, 0}));
        assertEquals("::1", fmt6(new int[] {0, 0, 0, 0, 0, 0, 0, 1}));
        assertEquals("1::", fmt6(new int[] {1, 0, 0, 0, 0, 0, 0, 0}));
        assertEquals("2001:db8::1", fmt6(new int[] {0x2001, 0xdb8, 0, 0, 0, 0, 0, 1}));
        // A lone zero group is not compressed, and only the longest run collapses (RFC 5952).
        assertEquals("1:0:1:1:1:1:1:1", fmt6(new int[] {1, 0, 1, 1, 1, 1, 1, 1}));
        assertEquals("1:0:1::1:1:1", fmt6(new int[] {1, 0, 1, 0, 0, 1, 1, 1}));
        assertEquals("1:2:3:4:5:6:7:8", fmt6(new int[] {1, 2, 3, 4, 5, 6, 7, 8}));
    }

    private static String fmt6(int[] groups) {
        byte[] b = new byte[16];
        for (int i = 0; i < 8; i++) {
            b[2 * i] = (byte) (groups[i] >> 8);
            b[2 * i + 1] = (byte) groups[i];
        }
        try {
            Method m = Class.forName("dev.hegel.generators.IpAddressGenerator")
                    .getDeclaredMethod("formatV6", byte[].class);
            m.setAccessible(true);
            return (String) m.invoke(null, (Object) b);
        } catch (ReflectiveOperationException t) {
            throw new AssertionError(t);
        }
    }

    // --- Pool bookkeeping against the fake ---
    @Test
    void poolTracksValuesByVariableId() {
        FakeLibhegel fake = new FakeLibhegel();
        TestCase tc = new TestCase(new LiveDataSource(fake, FakeLibhegel.TC), false);
        Pool<String> pool = new Pool<>(tc);
        assertTrue(pool.isEmpty());
        pool.add("first");
        pool.add("second");
        assertEquals(2, pool.size());
        assertEquals("first", tc.draw(pool.reusable())); // fake picks variable id 0
        assertEquals(2, pool.size());
        fake.poolGenerateValue = 1L;
        assertEquals("second", tc.draw(pool.consuming()));
        assertEquals(1, pool.size());
        // Empty pools reject the draw.
        Pool<String> empty = new Pool<>(tc);
        assertThrows(AssumeRejected.class, () -> tc.draw(empty.reusable()));
        assertThrows(AssumeRejected.class, () -> tc.draw(empty.consuming()));
    }

    // --- Stateful driver against the fake ---
    static final class TwoRuleMachine {
        final List<String> applied = new java.util.ArrayList<>();

        @Rule
        void alpha(TestCase tc) {
            applied.add("alpha");
        }

        @Rule
        void beta(TestCase tc) {
            applied.add("beta");
            tc.assume(false); // exercises the rejected-rule path
        }

        int sampledChecks;
        int alwaysChecks;

        @Invariant
        void sampled(TestCase tc) {
            sampledChecks++;
        }

        @Invariant(alwaysRun = true)
        void unsampled(TestCase tc) {
            alwaysChecks++;
        }
    }

    @Test
    void statefulStepCountIsPassedToTheEngineAndValidated() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.ruleSequence = new long[] {0};
        Stateful.run(new TwoRuleMachine(), fakeTestCase(fake), 7);
        assertEquals(7, fake.stateMachineStepCount);

        FakeLibhegel untouched = new FakeLibhegel();
        IllegalArgumentException e = assertThrows(
                IllegalArgumentException.class, () -> Stateful.run(new TwoRuleMachine(), fakeTestCase(untouched), 0));
        assertTrue(e.getMessage().contains("stepCount"), e.getMessage());
        // Rejected before anything reached the engine.
        assertEquals(-1, untouched.stateMachineStepCount);
    }

    @Test
    void statefulDriverFollowsTheEngineRuleSequence() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.ruleSequence = new long[] {0, 1, 0};
        TwoRuleMachine machine = new TwoRuleMachine();
        TestCase tc = fakeTestCase(fake);
        Stateful.run(machine, tc);
        assertEquals(List.of("alpha", "beta", "alpha"), machine.applied);
        // Registered sequentially: every rule in group 0, exactly one worker.
        assertEquals(List.of("alpha", "beta"), fake.stateMachineRules);
        assertArrayEquals(new long[][] {{0}, {0}}, fake.stateMachineRuleGroups);
        // Every rule declared at the default weight.
        assertArrayEquals(new double[] {1.0, 1.0}, fake.stateMachineRuleWeights);
        assertEquals(1, fake.stateMachineMinConcurrency);
        assertEquals(1, fake.stateMachineMaxConcurrency);
        assertEquals(Stateful.DEFAULT_STEP_COUNT, fake.stateMachineStepCount);
        // Invariants are ordered by name and carry their always-run flags.
        assertEquals(List.of("sampled", "unsampled"), fake.stateMachineInvariants);
        assertArrayEquals(new boolean[] {false, true}, fake.stateMachineAlwaysCheck);
        // beta's failed assumption was reported to the engine, and the machine was released.
        assertEquals(1, fake.rejectedRules);
        assertEquals(1, fake.freedStateMachines);
        // With the fake sampling everything in: initial + 3 join points + final for both.
        assertEquals(5, machine.sampledChecks);
        assertEquals(5, machine.alwaysChecks);
        assertEquals(List.of(0L, 1L, 0L, 1L, 0L, 1L), fake.invariantChecksAsked);
        // Neither invariant asks to pause faults, so the engine is never asked to.
        assertEquals(List.of(), fake.faultEvents);
    }

    /** One plain invariant and one that pauses faults; each marks the fake's event log when it runs. */
    static final class PausingMachine {
        private final FakeLibhegel fake;
        boolean explode;

        PausingMachine(FakeLibhegel fake) {
            this.fake = fake;
        }

        @Rule
        void step(TestCase tc) {}

        @Invariant
        void plain(TestCase tc) {
            fake.faultEvents.add("plain");
        }

        @Invariant(pauseFaults = true)
        void protectedCheck(TestCase tc) {
            fake.faultEvents.add("protected");
            if (explode) {
                throw new AssertionError("protected invariant failed");
            }
        }
    }

    @Test
    void pauseFaultsInvariantsAreBracketedByPauseAndUnpause() {
        // Initial state, one sampled join point (the fake samples everything in) and the final
        // state: every run of the flagged invariant is paused immediately before and unpaused
        // immediately after; the plain invariant runs unbracketed.
        FakeLibhegel fake = new FakeLibhegel();
        fake.ruleSequence = new long[] {0};
        Stateful.run(new PausingMachine(fake), fakeTestCase(fake));
        List<String> joinPoint = List.of("plain", "pause", "protected", "unpause");
        List<String> expected = new java.util.ArrayList<>();
        for (int i = 0; i < 3; i++) {
            expected.addAll(joinPoint);
        }
        assertEquals(expected, fake.faultEvents);
    }

    @Test
    void aThrowingPauseFaultsInvariantStillUnpauses() {
        FakeLibhegel fake = new FakeLibhegel();
        PausingMachine machine = new PausingMachine(fake);
        machine.explode = true;
        AssertionError e = assertThrows(AssertionError.class, () -> Stateful.run(machine, fakeTestCase(fake)));
        assertEquals("protected invariant failed", e.getMessage());
        assertEquals(List.of("plain", "pause", "protected", "unpause"), fake.faultEvents);
        assertEquals(1, fake.freedStateMachines);
    }

    @Test
    void aFailingPauseFaultsInvariantWinsOverAFailingUnpause() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.unpauseFaultsRc = Abi.E_INVALID_HANDLE;
        PausingMachine machine = new PausingMachine(fake);
        machine.explode = true;
        AssertionError e = assertThrows(AssertionError.class, () -> Stateful.run(machine, fakeTestCase(fake)));
        assertEquals("protected invariant failed", e.getMessage());
        assertEquals(1, e.getSuppressed().length);
        assertTrue(e.getSuppressed()[0] instanceof HegelException);
        assertEquals(1, fake.freedStateMachines);
    }

    @Test
    void aPauseFaultsEngineErrorSurfacesFromTheDriver() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.pauseFaultsRc = Abi.E_INVALID_HANDLE;
        PausingMachine machine = new PausingMachine(fake);
        assertThrows(HegelException.class, () -> Stateful.run(machine, fakeTestCase(fake)));
        // The failed pause never ran the invariant, and nothing was unpaused for it.
        assertEquals(List.of("plain"), fake.faultEvents);
        assertEquals(1, fake.freedStateMachines);
    }

    static final class WeightedRules {
        @Rule(weight = 0.5)
        void rare(TestCase tc) {}

        @Rule
        void usual(TestCase tc) {}
    }

    @Test
    void statefulRuleWeightsReachTheEngineInNameOrder() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.ruleSequence = new long[] {1};
        Stateful.run(new WeightedRules(), fakeTestCase(fake));
        assertEquals(List.of("rare", "usual"), fake.stateMachineRules);
        assertArrayEquals(new double[] {0.5, 1.0}, fake.stateMachineRuleWeights);
    }

    @Test
    void statefulDriverHonoursTheEngineSamplingDecision() {
        // When the engine samples an invariant out, only the guaranteed initial and final checks run.
        FakeLibhegel fake = new FakeLibhegel();
        fake.ruleSequence = new long[] {0, 0};
        fake.shouldCheckInvariant = false;
        TwoRuleMachine machine = new TwoRuleMachine();
        Stateful.run(machine, fakeTestCase(fake));
        assertEquals(2, machine.sampledChecks);
        assertEquals(2, machine.alwaysChecks);
        assertEquals(0, fake.rejectedRules);
    }

    static class BaseMachine {
        final List<String> applied = new java.util.ArrayList<>();

        @Rule
        void inherited(TestCase tc) {
            applied.add("inherited");
        }

        @Rule
        void overridden(TestCase tc) {
            applied.add("base");
        }

        @Rule
        void dropped(TestCase tc) {
            applied.add("dropped");
        }

        @Invariant
        void inheritedCheck(TestCase tc) {}
    }

    static final class DerivedMachine extends BaseMachine {
        @Rule
        void own(TestCase tc) {
            applied.add("own");
        }

        @Override
        @Rule
        void overridden(TestCase tc) {
            applied.add("derived");
        }

        @Override
        void dropped(TestCase tc) {
            applied.add("not a rule");
        }

        void helper() {}
    }

    @Test
    void statefulRulesAreDiscoveredOnSuperclasses() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.ruleSequence = new long[] {0, 1, 2};
        DerivedMachine machine = new DerivedMachine();
        Stateful.run(machine, fakeTestCase(fake));
        assertEquals(List.of("inherited", "overridden", "own"), fake.stateMachineRules);
        assertEquals(List.of("inheritedCheck"), fake.stateMachineInvariants);
        assertEquals(List.of("inherited", "derived", "own"), machine.applied);
    }

    static final class Breaking {
        boolean broken;

        @Rule
        void crash(TestCase tc) {
            throw new IllegalStateException("crashed");
        }

        @Rule
        void settle(TestCase tc) {
            broken = true;
        }

        @Invariant
        void intact(TestCase tc) {
            tc.note("checking");
            if (broken) {
                throw new AssertionError("broken");
            }
        }
    }

    @Test
    void statefulFailuresNameTheRuleOrInvariantTheyEscapedFrom() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.ruleSequence = new long[] {0};
        TestCase tc = capturedTestCase(fake);
        assertThrows(IllegalStateException.class, () -> Stateful.run(new Breaking(), tc));
        assertEquals(
                List.of(
                        "Checking invariants on the initial state.",
                        "  checking",
                        "Step 1: crash {",
                        "}",
                        "Rule crash failed:"),
                fake.output());

        FakeLibhegel invariantFake = new FakeLibhegel();
        invariantFake.ruleSequence = new long[] {1};
        TestCase invariantTc = capturedTestCase(invariantFake);
        assertThrows(AssertionError.class, () -> Stateful.run(new Breaking(), invariantTc));
        assertEquals(
                List.of(
                        "Checking invariants on the initial state.",
                        "  checking",
                        "Step 1: settle {",
                        "}",
                        "  checking",
                        "Invariant intact failed:"),
                invariantFake.output());
    }

    static final class Picky {
        @Rule
        void noop(TestCase tc) {}

        @Invariant
        void satisfiable(TestCase tc) {
            tc.assume(false);
        }
    }

    @Test
    void statefulInvariantRejectionIsNotReportedAsAFailure() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.ruleSequence = new long[] {0};
        TestCase tc = capturedTestCase(fake);
        assertThrows(AssumeRejected.class, () -> Stateful.run(new Picky(), tc));
        assertEquals(List.of("Checking invariants on the initial state."), fake.output());
    }

    @Test
    void statefulDriverRethrowsAnEngineLevelRejection() {
        // A draw inside a rule that the engine itself rejects concludes the whole case invalid: the
        // rejection unwinds out of the driver instead of being reported as the rule's own
        // precondition, and the machine handle is still released.
        class Drawing {
            @Rule
            void draw(TestCase t) {
                t.draw(Generators.integers());
            }
        }
        FakeLibhegel fake = new FakeLibhegel();
        fake.ruleSequence = new long[] {0};
        fake.generateIntegerRc = Abi.E_ASSUME;
        TestCase tc = fakeTestCase(fake);
        assertThrows(AssumeRejected.class, () -> Stateful.run(new Drawing(), tc));
        assertEquals(0, fake.rejectedRules);
        assertEquals(1, fake.freedStateMachines);
    }

    @Test
    void statefulDriverRejectsBadMachines() {
        FakeLibhegel fake = new FakeLibhegel();
        TestCase tc = fakeTestCase(fake);
        assertThrows(IllegalArgumentException.class, () -> Stateful.run(new Object(), tc));

        class BadSignature {
            @Rule
            void wrong(int x) {}
        }
        assertThrows(IllegalArgumentException.class, () -> Stateful.run(new BadSignature(), tc));

        class NoParameters {
            @Rule
            void wrong() {}
        }
        assertThrows(IllegalArgumentException.class, () -> Stateful.run(new NoParameters(), tc));

        class Fine {
            @Rule
            void ok(TestCase t) {}
        }
        fake.ruleSequence = new long[] {7}; // above the rule count
        HegelException high = assertThrows(HegelException.class, () -> Stateful.run(new Fine(), tc));
        assertTrue(high.getMessage().contains("out-of-range"), high.getMessage());

        FakeLibhegel negative = new FakeLibhegel();
        negative.ruleSequence = new long[] {-5}; // negative but not the DONE sentinel
        TestCase tc2 = fakeTestCase(negative);
        HegelException low = assertThrows(HegelException.class, () -> Stateful.run(new Fine(), tc2));
        assertTrue(low.getMessage().contains("out-of-range"), low.getMessage());
    }

    private static TestCase fakeTestCase(FakeLibhegel fake) {
        return new TestCase(new LiveDataSource(fake, FakeLibhegel.TC), false);
    }

    private static TestCase capturedTestCase(FakeLibhegel fake) {
        return new TestCase(new LiveDataSource(fake, FakeLibhegel.TC), true);
    }

    @Test
    void statefulRuleFailuresUnwind() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.ruleSequence = new long[] {0};
        class Failing {
            @Rule
            void explode(TestCase t) {
                throw new AssertionError("rule failed");
            }
        }
        TestCase tc = new TestCase(new LiveDataSource(fake, FakeLibhegel.TC), false);
        AssertionError e = assertThrows(AssertionError.class, () -> Stateful.run(new Failing(), tc));
        assertEquals("rule failed", e.getMessage());

        class FailingInvariant {
            @Rule
            void ok(TestCase t) {}

            @Invariant
            void broken(TestCase t) {
                throw new AssertionError("invariant failed");
            }
        }
        FakeLibhegel fake2 = new FakeLibhegel();
        TestCase tc2 = new TestCase(new LiveDataSource(fake2, FakeLibhegel.TC), false);
        assertThrows(AssertionError.class, () -> Stateful.run(new FailingInvariant(), tc2));
    }

    @Test
    void isNullChecksTheAddress() {
        assertTrue(Runner.isNull(0));
        assertFalse(Runner.isNull(FakeLibhegel.TC));
    }
}
