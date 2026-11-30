package dev.hegel;

import static dev.hegel.Generators.integers;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.ByteArrayOutputStream;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Deque;
import java.util.List;
import org.junit.jupiter.api.Test;

/** Stateful (model-based) testing against the real engine. */
class StatefulTest {
    /** A correct stack model: rules mutate both the stack and a model list; invariants compare. */
    static final class StackMachine {
        private final Deque<Integer> stack = new ArrayDeque<>();
        private final List<Integer> model = new ArrayList<>();

        @Rule
        void push(TestCase tc) {
            int v = tc.draw(integers());
            stack.push(v);
            model.add(0, v);
        }

        @Rule
        void pop(TestCase tc) {
            tc.assume(!stack.isEmpty());
            assertEquals(model.remove(0), stack.pop());
        }

        @Invariant
        void sizesAgree(TestCase tc) {
            assertEquals(model.size(), stack.size());
        }
    }

    @HegelTest(database = Database.DISABLED)
    void stackMachineHoldsUnderRandomRules(TestCase tc) {
        Stateful.run(new StackMachine(), tc);
    }

    /** A counter whose invariant breaks once it has been incremented past 2. */
    static final class BuggyCounter {
        private int n = 0;

        @Rule
        void increment(TestCase tc) {
            n++;
        }

        @Invariant
        void small(TestCase tc) {
            assertTrue(n <= 2, "counter reached " + n);
        }
    }

    @Test
    void failingInvariantIsFoundAndStepsAreReported() {
        ByteArrayOutputStream buf = new ByteArrayOutputStream();
        PrintStream out = new PrintStream(buf, true, StandardCharsets.UTF_8);
        assertThrows(
                AssertionError.class,
                () -> Runner.run(
                                Engine.get(),
                                new Settings().database(Database.disabled()).seed(11),
                                tc -> Stateful.run(new BuggyCounter(), tc),
                                Reporter.printing(out))
                        .throwIfFailed());
        String output = buf.toString(StandardCharsets.UTF_8);
        assertTrue(output.contains("Step 1: increment"), output);
    }

    /** A counter whose always-run invariant records every intermediate state it observes. */
    static final class ObservedCounter {
        private int n = 0;
        final List<Integer> seen = new ArrayList<>();

        @Rule
        void increment(TestCase tc) {
            n++;
        }

        @Invariant(alwaysRun = true)
        void observe(TestCase tc) {
            seen.add(n);
        }
    }

    @HegelTest(database = Database.DISABLED)
    void alwaysRunInvariantsSeeEveryStep(TestCase tc) {
        // Sampled invariants may skip steps; an always-run one is checked on the initial state,
        // at every join point (after every round, including one in which swarm testing handed
        // out no rule), and again on the final state, so it observes every intermediate count.
        ObservedCounter machine = new ObservedCounter();
        Stateful.run(machine, tc);
        List<Integer> seen = machine.seen;
        assertEquals(0, seen.get(0));
        assertEquals(machine.n, seen.get(seen.size() - 1));
        for (int i = 1; i < seen.size(); i++) {
            int step = seen.get(i) - seen.get(i - 1);
            assertTrue(step == 0 || step == 1, "observed counts " + seen);
        }
    }

    /** A counter whose fault-pausing invariant is checked like any other. */
    static final class PausedCounter {
        private int n = 0;
        int checks;

        @Rule
        void increment(TestCase tc) {
            n++;
        }

        @Invariant(pauseFaults = true, alwaysRun = true)
        void nonNegative(TestCase tc) {
            checks++;
            assertTrue(n >= 0);
        }
    }

    @HegelTest(database = Database.DISABLED)
    void pauseFaultsInvariantsRunAgainstTheEngine(TestCase tc) {
        // Outside Antithesis pausing does nothing, but the live handle must accept the pair
        // around every check: initial state, every join point (at least one per rule run,
        // more when a round ran no rule), final state.
        PausedCounter machine = new PausedCounter();
        Stateful.run(machine, tc);
        assertTrue(machine.checks >= machine.n + 2, machine.checks + " checks for " + machine.n + " rules");
    }

    /** Two rules whose only job is to count, per test case, how often the engine picks each. */
    static final class WeightedMachine {
        final int[] counts;

        WeightedMachine(int[] counts) {
            this.counts = counts;
        }

        @Rule(weight = 20)
        void heavy(TestCase tc) {
            counts[0]++;
        }

        @Rule
        void light(TestCase tc) {
            counts[1]++;
        }
    }

    @Test
    void weightedRulesAreOfferedMoreOften() {
        // Swarm testing disables one of the two rules in many cases, so no aggregate ratio is
        // meaningful; in a case where both ran, the 20:1 hint itself is visible.
        List<int[]> cases = new ArrayList<>();
        Runner.run(
                        Engine.get(),
                        new Settings()
                                .database(Database.disabled())
                                .derandomize(true)
                                .testCases(100),
                        tc -> {
                            int[] counts = new int[2];
                            cases.add(counts);
                            Stateful.run(new WeightedMachine(counts), tc);
                        },
                        Reporter.silent())
                .throwIfFailed();
        StringBuilder seen = new StringBuilder();
        boolean dominated = false;
        for (int[] c : cases) {
            seen.append(c[0]).append(':').append(c[1]).append(' ');
            dominated |= c[1] > 0 && c[0] >= 10 * c[1];
        }
        assertTrue(dominated, "expected a case where both rules ran and the weight-20 rule dominated: " + seen);
    }

    @Test
    void engineRejectsInvalidWeightsItIsHanded() {
        // Stateful validates weights itself; going through the data source directly shows the
        // engine receives the weight (and enforces the same rule).
        IllegalArgumentException e = assertThrows(
                IllegalArgumentException.class,
                () -> Runner.run(
                                Engine.get(),
                                new Settings().database(Database.disabled()).testCases(1),
                                tc -> {
                                    long id = tc.newStateMachine(1, 1, 50);
                                    try {
                                        tc.stateMachineAddRule(id, "r", 0, new long[] {0});
                                    } finally {
                                        tc.stateMachineFree(id);
                                    }
                                },
                                Reporter.silent())
                        .throwIfFailed());
        assertTrue(e.getMessage().toLowerCase().contains("weight"), e.getMessage());
    }

    static final class ZeroWeight {
        @Rule(weight = 0)
        void never(TestCase tc) {}
    }

    static final class NanWeight {
        @Rule(weight = Double.NaN)
        void undefined(TestCase tc) {}
    }

    @HegelTest(database = Database.DISABLED, testCases = 1)
    void nonPositiveOrNonFiniteWeightsAreRejected(TestCase tc) {
        IllegalArgumentException zero =
                assertThrows(IllegalArgumentException.class, () -> Stateful.run(new ZeroWeight(), tc));
        assertTrue(zero.getMessage().contains("never"), zero.getMessage());
        IllegalArgumentException nan =
                assertThrows(IllegalArgumentException.class, () -> Stateful.run(new NanWeight(), tc));
        assertTrue(nan.getMessage().contains("undefined"), nan.getMessage());
    }

    /** Rules act on previously generated values through a {@link Pool}. */
    static final class PoolMachine {
        private final List<Integer> live = new ArrayList<>();
        private Pool<Integer> pool;

        @Rule
        void create(TestCase tc) {
            if (pool == null) {
                pool = new Pool<>(tc);
            }
            int v = tc.draw(integers().min(0).max(100));
            pool.add(v);
            live.add(v);
        }

        @Rule
        void reuse(TestCase tc) {
            tc.assume(pool != null && !pool.isEmpty());
            int v = tc.draw(pool.reusable());
            assertTrue(live.contains(v), "reused a value never created: " + v);
        }

        @Rule
        void consume(TestCase tc) {
            tc.assume(pool != null && !pool.isEmpty());
            int before = pool.size();
            int v = tc.draw(pool.consuming());
            assertTrue(live.remove((Integer) v), "consumed a value never created: " + v);
            assertEquals(before - 1, pool.size());
        }
    }

    @HegelTest(database = Database.DISABLED)
    void poolsHandOutOnlyLiveValues(TestCase tc) {
        // The pool is created against this case's handle inside the first rule, so ids stay valid.
        Stateful.run(new PoolMachine(), tc);
    }
}
