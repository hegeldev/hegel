package dev.hegel;

import dev.hegel.lowlevel.Abi;
import dev.hegel.lowlevel.LibhegelException;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.LinkedBlockingQueue;

/**
 * Stateful (model-based) testing: the engine picks which action runs next and this driver applies
 * it, so failing action sequences shrink like any other generated value.
 *
 * <p>Define a state-machine class whose {@link Rule @Rule} methods are the actions and whose
 * {@link Invariant @Invariant} methods are properties checked before the first action and after
 * each successful one. Both take a single {@link TestCase} parameter. Then run it inside a property
 * test:
 *
 * <pre>{@code
 * class IntegerStack {
 *   private final Deque<Integer> stack = new ArrayDeque<>();
 *
 *   @Rule
 *   void push(TestCase tc) {
 *     stack.push(tc.draw(integers()));
 *   }
 *
 *   @Rule
 *   void pop(TestCase tc) {
 *     tc.assume(!stack.isEmpty());
 *     stack.pop();
 *   }
 *
 *   @Invariant
 *   void sizeIsNonNegative(TestCase tc) {
 *     assertTrue(stack.size() >= 0);
 *   }
 * }
 *
 * @HegelTest
 * void stackBehaves(TestCase tc) {
 *   Stateful.run(new IntegerStack(), tc);
 * }
 * }</pre>
 *
 * <p>Each test case enables a random subset of rules (swarm testing) and runs an engine-chosen
 * number of steps. A rule that fails an assumption is skipped without counting as a step. Invariants
 * are checked on the machine's initial and final state and sampled after rules in between. The
 * step count is the target number of rules per test case, {@link #DEFAULT_STEP_COUNT} unless
 * {@link Options#stepCount} sets another. Mark an invariant {@code @Invariant(alwaysRun = true)}
 * to check it after every rule. Use
 * {@code @Invariant(pauseFaults = true)} to pause fault injection while it runs when the test
 * executes inside <a href="https://antithesis.com/">Antithesis</a> (see {@link
 * Invariant#pauseFaults}). Give a rule that should run more often than the others a {@link
 * Rule#weight() weight}: {@code @Rule(weight = 5)} is offered about five times as often as a plain
 * {@code @Rule}. Use a {@link Pool} to act on previously generated values.
 *
 * <h2>Concurrent machines</h2>
 *
 * <p>To look for concurrency bugs, run the machine with {@link Options#maxConcurrency} above 1:
 *
 * <pre>{@code
 * class Counter {
 *   private final Map<String, Integer> store = new ConcurrentHashMap<>();
 *   private final AtomicInteger increments = new AtomicInteger();
 *   private final ConcurrentPool<String> keys;
 *
 *   Counter(TestCase tc) {
 *     keys = new ConcurrentPool<>(tc);
 *   }
 *
 *   @Rule(groups = "ops")
 *   void register(TestCase tc) {
 *     String key = tc.draw(text().minSize(1).maxSize(3));
 *     store.putIfAbsent(key, 0);
 *     keys.add(tc, key);
 *   }
 *
 *   @Rule(groups = "ops", weight = 3)
 *   void increment(TestCase tc) {
 *     String key = tc.draw(keys.reusable());
 *     store.put(key, store.get(key) + 1); // racy: a lost update
 *     increments.incrementAndGet();
 *   }
 *
 *   @Rule(groups = "audit")
 *   void audit(TestCase tc) {
 *     tc.note("store holds " + store.size() + " keys");
 *   }
 *
 *   @Invariant
 *   void noLostUpdates(TestCase tc) {
 *     int total = store.values().stream().mapToInt(Integer::intValue).sum();
 *     assertEquals(increments.get(), total);
 *   }
 * }
 *
 * @HegelTest
 * void counterUnderContention(TestCase tc) {
 *   Stateful.run(new Counter(tc), tc, Stateful.options().maxConcurrency(4));
 * }
 * }</pre>
 *
 * <p>For each test case the driver runs {@link Options#maxConcurrency} worker threads, and the
 * engine draws a concurrency level between {@link Options#minConcurrency} and {@link
 * Options#maxConcurrency} (weighted toward the maximum): how many of them apply rules. The engine
 * occasionally redraws the level between rounds. Execution proceeds in <em>rounds</em>: the engine
 * picks one {@linkplain Rule#groups() concurrency group} per round, every active worker pulls and
 * applies a few of the rules belonging to that group concurrently, and once every worker has
 * finished the round the sampled invariants run on the driving thread. Rules sharing a group may
 * therefore overlap in time; rules with no group in common never do, and invariants never overlap
 * a rule. A rule listed in several groups takes part in the rounds of each of them. The step count
 * bounds the number of rounds.
 *
 * <p>Rules run concurrently on the same machine object, so any state a rule reads or writes must
 * be safe for concurrent access (atomics, {@code synchronized}, concurrent collections). Each rule
 * receives its worker's own {@link TestCase}: draw only through it, never retain it past the rule
 * or share it with another worker, and use a {@link ConcurrentPool} rather than a {@link Pool} to
 * pass generated values between rules. Invariants receive the driving thread's test case. Rules
 * must not depend on their relative ordering within a round.
 *
 * <p>When a rule fails in some worker, the other workers finish their round before the failure is
 * reported, so a rule that blocks forever hangs the test case as it would sequentially. When
 * several workers fail in the same round the lowest-numbered worker's exception is reported and the
 * others are noted as dropped. The report groups each round's output by worker under the round's
 * header, each line stamped {@code [worker N +X.XXXms]} with the time since the test case started, so
 * it can be read across workers. A concurrency bug that depends on thread scheduling may not
 * reproduce on replay; the engine then confirms it by repeated replay and reports it with a
 * caveat (see {@link Failure#caveat()}).
 */
public final class Stateful {
    private Stateful() {}

    /**
     * The step count {@link #run(Object, TestCase)} uses: the conventional choice across Hegel
     * frontends.
     */
    public static final int DEFAULT_STEP_COUNT = 50;

    /** The concurrency group of every {@link Rule @Rule} whose {@link Rule#groups() groups} are empty. */
    public static final String ANONYMOUS_GROUP = "<anonymous>";

    /**
     * How to run a machine: the step count and the concurrency bounds. Immutable; each setter
     * returns a new instance. Start from {@link Stateful#options()}.
     */
    public static final class Options {
        static final Options DEFAULT = new Options(DEFAULT_STEP_COUNT, 1, 1);

        final int stepCount;
        final int minConcurrency;
        final int maxConcurrency;

        private Options(int stepCount, int minConcurrency, int maxConcurrency) {
            this.stepCount = stepCount;
            this.minConcurrency = minConcurrency;
            this.maxConcurrency = maxConcurrency;
        }

        /**
         * The target number of steps per test case: rules for a sequential machine, rounds for a
         * concurrent one. Every test case runs at least one step and at most {@code stepCount};
         * the engine decides when to stop within that budget.
         *
         * @param stepCount the step budget, at least 1
         * @return options with the step count set
         * @throws IllegalArgumentException if {@code stepCount} is less than 1
         */
        public Options stepCount(int stepCount) {
            if (stepCount < 1) {
                throw new IllegalArgumentException("stepCount must be at least 1, got " + stepCount);
            }
            return new Options(stepCount, minConcurrency, maxConcurrency);
        }

        /**
         * The fewest worker threads that apply rules in a round. Defaults to 1.
         *
         * @param minConcurrency the lower concurrency bound, at least 1
         * @return options with the bound set
         * @throws IllegalArgumentException if {@code minConcurrency} is less than 1
         */
        public Options minConcurrency(int minConcurrency) {
            if (minConcurrency < 1) {
                throw new IllegalArgumentException("minConcurrency must be at least 1, got " + minConcurrency);
            }
            return new Options(stepCount, minConcurrency, maxConcurrency);
        }

        /**
         * The most worker threads a test case runs. Defaults to 1, which runs the machine
         * sequentially on the calling thread; any higher value runs it concurrently (see {@link
         * Stateful}), with the engine drawing the level between the bounds.
         *
         * @param maxConcurrency the upper concurrency bound, at least 1
         * @return options with the bound set
         * @throws IllegalArgumentException if {@code maxConcurrency} is less than 1
         */
        public Options maxConcurrency(int maxConcurrency) {
            if (maxConcurrency < 1) {
                throw new IllegalArgumentException("maxConcurrency must be at least 1, got " + maxConcurrency);
            }
            return new Options(stepCount, minConcurrency, maxConcurrency);
        }

        /**
         * @return the step budget per test case
         */
        public int stepCount() {
            return stepCount;
        }

        /**
         * @return the lower concurrency bound
         */
        public int minConcurrency() {
            return minConcurrency;
        }

        /**
         * @return the upper concurrency bound
         */
        public int maxConcurrency() {
            return maxConcurrency;
        }
    }

    /**
     * The default options: {@link #DEFAULT_STEP_COUNT} steps, sequential.
     *
     * @return the defaults, to refine with the {@link Options} setters
     */
    public static Options options() {
        return Options.DEFAULT;
    }

    /**
     * Run {@code machine}'s rules and invariants under {@code tc} for up to {@link
     * #DEFAULT_STEP_COUNT} steps, sequentially.
     *
     * <p>The machine's {@code @Rule}/{@code @Invariant} methods are discovered reflectively from
     * its class and every superclass, and ordered by name, so rule numbering is stable across
     * JVMs. A method taking a {@code TestCase} hides a method of the same name declared in a
     * superclass, so an override keeps its superclass's annotation only if it repeats it.
     *
     * @param machine the state machine to drive
     * @param tc the current test case
     */
    public static void run(Object machine, TestCase tc) {
        run(machine, tc, Options.DEFAULT);
    }

    /**
     * Run {@code machine}'s rules and invariants under {@code tc} for up to {@code stepCount}
     * steps, sequentially. Equivalent to {@code run(machine, tc, options().stepCount(stepCount))}.
     *
     * @param machine the state machine to drive
     * @param tc the current test case
     * @param stepCount the target number of steps per test case, at least 1
     * @throws IllegalArgumentException if {@code stepCount} is less than 1
     */
    public static void run(Object machine, TestCase tc, int stepCount) {
        run(machine, tc, Options.DEFAULT.stepCount(stepCount));
    }

    /**
     * Run {@code machine}'s rules and invariants under {@code tc} as {@code options} say:
     * sequentially on the calling thread when {@link Options#maxConcurrency} is 1, on worker
     * threads otherwise (see {@link Stateful}).
     *
     * @param machine the state machine to drive
     * @param tc the current test case
     * @param options the step budget and concurrency bounds
     * @throws IllegalArgumentException if the machine has no rules, a rule or invariant has the
     *     wrong signature or an invalid weight, or {@code minConcurrency} exceeds {@code
     *     maxConcurrency}
     */
    public static void run(Object machine, TestCase tc, Options options) {
        if (options.minConcurrency > options.maxConcurrency) {
            throw new IllegalArgumentException("minConcurrency (" + options.minConcurrency
                    + ") must not exceed maxConcurrency (" + options.maxConcurrency + ")");
        }
        List<Method> rules = annotated(machine, Rule.class);
        List<Method> invariants = annotated(machine, Invariant.class);
        if (rules.isEmpty()) {
            throw new IllegalArgumentException(
                    machine.getClass().getName() + " has no @Rule methods; a state machine needs at least one");
        }
        List<String> groupNames = new ArrayList<>();
        long[][] groups = groups(rules, groupNames);
        double[] weights = weights(rules);
        long machineId = tc.newStateMachine(options.minConcurrency, options.maxConcurrency, options.stepCount);
        try {
            for (int i = 0; i < rules.size(); i++) {
                tc.stateMachineAddRule(machineId, rules.get(i).getName(), weights[i], groups[i]);
            }
            for (Method invariant : invariants) {
                tc.stateMachineAddInvariant(
                        machineId,
                        invariant.getName(),
                        invariant.getAnnotation(Invariant.class).alwaysRun());
            }
            int concurrency = tc.stateMachineStart(machineId);
            if (options.maxConcurrency == 1) {
                driveSequential(machine, rules, invariants, tc, machineId);
            } else {
                driveConcurrent(machine, rules, invariants, groupNames, tc, machineId, concurrency);
            }
        } finally {
            tc.stateMachineFree(machineId);
        }
    }

    /**
     * The engine's round-based protocol, driven sequentially: each round the engine picks the
     * current group ({@code next_group}), hands out that round's rules one at a time ({@code
     * next_rule} until the join point), and then samples which invariants to check. The start and
     * end of the machine are unconditional join points where every invariant runs.
     */
    private static void driveSequential(
            Object machine, List<Method> rules, List<Method> invariants, TestCase tc, long machineId) {
        if (!invariants.isEmpty()) {
            tc.note("Checking invariants on the initial state.");
        }
        checkInvariants(machine, invariants, tc, machineId, false);

        int step = 0;
        while (true) {
            tc.startSpan(Label.STATEFUL_RULE);
            if (tc.stateMachineNextGroup(machineId, new long[1]) == Abi.STATE_MACHINE_DONE) {
                tc.stopSpan(false);
                break;
            }
            // At concurrency 1 the engine hands out one rule per round, but that is engine policy,
            // not protocol: pull rules until the join point.
            boolean roundRejected = false;
            while (true) {
                double selecting = tc.observationClock();
                long index = tc.stateMachineNextRule(machineId, 0);
                if (index == Abi.STATE_MACHINE_DONE) {
                    break;
                }
                Method rule = rules.get(ruleIndex(index, rules));
                tc.ruleSelected(rule.getName(), selecting);
                step++;
                tc.note("Step " + step + ": " + rule.getName() + " {");
                TestCase ruleTc = tc.block(2);
                Throwable failure = null;
                try {
                    ruleTc.step(true, rule.getName(), () -> invokeMachineMethod(machine, rule, ruleTc));
                } catch (AssumeRejected e) {
                    if (tc.isAborted()) {
                        // The engine itself concluded the case invalid (e.g. a draw inside the
                        // rule was rejected): the whole body unwinds, as for any failed assumption.
                        throw e;
                    }
                    // The rule's own precondition failed: tell the engine not to count it as a
                    // step, discard the round's span so it retries from before the step, and pull
                    // the next rule.
                    tc.stateMachineRuleRejected(machineId, 0);
                    roundRejected = true;
                    ruleTc.note("Rule stopped early due to violated assumption.");
                } catch (RuntimeException | Error e) {
                    // Everything else — including StopTest, so an out-of-data case is reported as
                    // an overrun instead of returning normally with a half-applied rule — unwinds
                    // through the caller. stopSpan is a no-op when the case is already being torn
                    // down.
                    tc.stopSpan(false);
                    failure = e;
                    throw e;
                } finally {
                    ruleTc.endBlock();
                    tc.note("}");
                    noteFailure(tc, "Rule " + rule.getName() + " failed:", failure);
                }
            }
            tc.stopSpan(roundRejected);
            checkInvariants(machine, invariants, tc, machineId, true);
        }

        if (!invariants.isEmpty()) {
            tc.note("Checking invariants on the final state.");
        }
        checkInvariants(machine, invariants, tc, machineId, false);
    }

    /**
     * The same protocol driven by worker threads, mirroring hegel-rust's concurrent runner. The
     * calling thread owns the root handle: it advances rounds, clones a fresh per-round handle for
     * each worker right after the round's header (so the engine anchors the round's lines under
     * it, each stamped with its worker), waits for every worker to report, resolves the round's
     * outcome and samples the invariants. Workers persist for the whole test case and only ever touch their own handle.
     * No spans are opened: the engine owns rule structure through {@code next_rule} / {@code
     * rule_rejected}, and a round's draws are spread over several streams.
     */
    private static void driveConcurrent(
            Object machine,
            List<Method> rules,
            List<Method> invariants,
            List<String> groupNames,
            TestCase tc,
            long machineId,
            int concurrency) {
        if (!invariants.isEmpty()) {
            tc.note("Checking invariants on the initial state.");
        }
        checkInvariants(machine, invariants, tc, machineId, false);

        Worker[] workers = new Worker[concurrency];
        for (int w = 0; w < concurrency; w++) {
            workers[w] = new Worker(w, machine, rules, machineId, tc);
        }
        List<TestCase> handles = new ArrayList<>();
        try {
            for (Worker worker : workers) {
                worker.thread.start();
            }
            int round = 0;
            long notedLevel = 0;
            long[] level = new long[1];
            while (true) {
                long group = tc.stateMachineNextGroup(machineId, level);
                if (group == Abi.STATE_MACHINE_DONE) {
                    break;
                }
                round++;
                if (level[0] != notedLevel) {
                    tc.note("Concurrency level: " + level[0]);
                    notedLevel = level[0];
                }
                tc.note("---------------- Round " + round + ": group \"" + groupNames.get((int) group)
                        + "\" ----------------");
                for (Worker worker : workers) {
                    handles.add(tc.forWorker(worker.index));
                }
                for (int w = 0; w < concurrency; w++) {
                    workers[w].inbox.add(handles.get(w));
                }
                WorkerEvent[] events = new WorkerEvent[concurrency];
                for (int w = 0; w < concurrency; w++) {
                    events[w] = workers[w].await();
                }
                for (TestCase handle : handles) {
                    handle.release();
                }
                handles.clear();
                resolveRound(events, tc);
                checkInvariants(machine, invariants, tc, machineId, true);
            }
            if (!invariants.isEmpty()) {
                tc.note("Checking invariants on the final state.");
            }
            checkInvariants(machine, invariants, tc, machineId, false);
        } finally {
            // Stop the workers first: a handle may only be released once its worker is done.
            for (Worker worker : workers) {
                worker.stop();
            }
            for (TestCase handle : handles) {
                handle.release();
            }
        }
    }

    /**
     * Judge a finished round from its workers' events, in hegel-rust's precedence: a binding or
     * usage error (or a worker that died without reporting) is rethrown first; then an overrun or
     * an engine-level rejection concludes the whole case, dropping any failures found alongside
     * (an abandoned rule can leave the machine's locks and state inconsistent, so those are not
     * trustworthy); otherwise the lowest-numbered failing worker's exception is rethrown as-is and
     * the rest are noted as dropped.
     */
    private static void resolveRound(WorkerEvent[] events, TestCase tc) {
        for (WorkerEvent event : events) {
            if (event.kind == WorkerEvent.Kind.CONTROL) {
                throw event.error;
            }
        }
        boolean overrun = false;
        boolean invalid = false;
        for (WorkerEvent event : events) {
            overrun |= event.kind == WorkerEvent.Kind.OVERRUN;
            invalid |= event.kind == WorkerEvent.Kind.INVALID;
        }
        Throwable winner = null;
        for (int w = 0; w < events.length; w++) {
            WorkerEvent event = events[w];
            if (event.kind != WorkerEvent.Kind.FAILED) {
                continue;
            }
            if (overrun || invalid || winner != null) {
                tc.note("Dropped concurrent failure from worker " + w + ": " + event.failure);
            } else {
                winner = event.failure;
            }
        }
        if (overrun) {
            throw new StopTest();
        }
        if (invalid) {
            throw new AssumeRejected();
        }
        if (winner instanceof Error error) {
            throw error;
        }
        if (winner != null) {
            throw (RuntimeException) winner;
        }
    }

    /** What a worker reports at the end of a round. */
    private static final class WorkerEvent {
        enum Kind {
            /** The worker's rule stream is exhausted. */
            DONE,
            /** A binding or usage error, or the worker died: {@link #error} is rethrown verbatim. */
            CONTROL,
            /** The engine's choice budget ran out ({@link StopTest}). */
            OVERRUN,
            /** The engine concluded the case invalid ({@link AssumeRejected} outside a rule's own precondition). */
            INVALID,
            /** A rule threw: {@link #failure} is the property's failure. */
            FAILED
        }

        static final WorkerEvent DONE = new WorkerEvent(Kind.DONE, null, null);
        static final WorkerEvent OVERRUN = new WorkerEvent(Kind.OVERRUN, null, null);
        static final WorkerEvent INVALID = new WorkerEvent(Kind.INVALID, null, null);

        final Kind kind;
        final RuntimeException error;
        /** A {@link RuntimeException} or an {@link Error}: {@link #invokeMachineMethod} wraps everything else. */
        final Throwable failure;

        WorkerEvent(Kind kind, RuntimeException error, Throwable failure) {
            this.kind = kind;
            this.error = error;
            this.failure = failure;
        }

        static WorkerEvent control(RuntimeException error) {
            return new WorkerEvent(Kind.CONTROL, error, null);
        }

        static WorkerEvent failed(Throwable failure) {
            return new WorkerEvent(Kind.FAILED, null, failure);
        }
    }

    /**
     * A worker thread: per round it receives a handle through its inbox, pulls and applies rules
     * on it until the engine signals its join point, and reports one event through its outbox.
     * Whatever happens, it reports — a worker that exits its loop leaves a control error behind —
     * so the driving thread never waits forever on a live queue.
     */
    private static final class Worker {
        /** Inbox sentinel: the test case is over, exit. */
        private static final Object STOP = new Object();

        final int index;
        final Thread thread;
        final BlockingQueue<Object> inbox = new LinkedBlockingQueue<>();
        final BlockingQueue<WorkerEvent> outbox = new LinkedBlockingQueue<>();
        private final Object machine;
        private final List<Method> rules;
        private final long machineId;
        /** The root handle, through which the thread releases its engine context on exit. */
        private final TestCase root;

        Worker(int index, Object machine, List<Method> rules, long machineId, TestCase root) {
            this.index = index;
            this.machine = machine;
            this.rules = rules;
            this.machineId = machineId;
            this.root = root;
            this.thread = new Thread(this::loop, "hegel-worker-" + index);
            this.thread.setDaemon(true);
        }

        private void loop() {
            try {
                while (true) {
                    Object command = inbox.take();
                    if (command == STOP) {
                        return;
                    }
                    outbox.add(runRound((TestCase) command));
                }
            } catch (InterruptedException e) {
                // Interrupted between rounds (a rule set the flag): fall through and report it.
                Thread.currentThread().interrupt();
            } finally {
                // Whatever ended the loop, leave an event behind so the driver never waits forever.
                outbox.add(WorkerEvent.control(new HegelException(
                        "internal error: concurrent worker " + index + " exited without reporting its round")));
                root.releaseThreadContext();
            }
        }

        /** Pull and apply rules on {@code wtc} until the engine ends this worker's round. */
        private WorkerEvent runRound(TestCase wtc) {
            try {
                while (true) {
                    double selecting = wtc.observationClock();
                    long index = wtc.stateMachineNextRule(machineId, this.index);
                    if (index == Abi.STATE_MACHINE_DONE) {
                        return WorkerEvent.DONE;
                    }
                    Method rule = rules.get(ruleIndex(index, rules));
                    wtc.ruleSelected(rule.getName(), selecting);
                    wtc.note("Rule: " + rule.getName() + " {");
                    TestCase ruleTc = wtc.block(2);
                    Throwable failure = null;
                    try {
                        ruleTc.step(true, rule.getName(), () -> invokeMachineMethod(machine, rule, ruleTc));
                    } catch (AssumeRejected e) {
                        if (wtc.isAborted()) {
                            // The engine concluded the case invalid inside the rule, not the
                            // rule's own precondition: classified below.
                            throw e;
                        }
                        // The engine does not count the slot; the next next_rule retries it.
                        wtc.stateMachineRuleRejected(machineId, this.index);
                        ruleTc.note("Rule stopped early due to violated assumption.");
                    } catch (RuntimeException | Error e) {
                        failure = e;
                        throw e;
                    } finally {
                        ruleTc.endBlock();
                        wtc.note("}");
                        noteFailure(wtc, "Rule " + rule.getName() + " failed:", failure);
                    }
                }
            } catch (AssumeRejected e) {
                return WorkerEvent.INVALID;
            } catch (StopTest e) {
                return WorkerEvent.OVERRUN;
            } catch (LibhegelException | InvalidArgument e) {
                return WorkerEvent.control(e);
            } catch (Throwable e) {
                return WorkerEvent.failed(e);
            }
        }

        /** Block until this worker reports its round. */
        WorkerEvent await() {
            try {
                return outbox.take();
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                throw new HegelException("interrupted while waiting for concurrent worker " + index, e);
            }
        }

        /** Tell the worker the test case is over and wait for it to exit. */
        void stop() {
            inbox.add(STOP);
            boolean interrupted = false;
            while (true) {
                try {
                    thread.join();
                    break;
                } catch (InterruptedException e) {
                    interrupted = true;
                }
            }
            if (interrupted) {
                Thread.currentThread().interrupt();
            }
        }
    }

    /**
     * Run the invariants at a join point: all of them, or only those the engine samples in. An
     * invariant declared with {@link Invariant#pauseFaults} is bracketed by {@code
     * hegel_pause_faults} / {@code hegel_unpause_faults}, the unpause in a {@code finally} so a
     * failing invariant resumes fault injection too.
     */
    private static void checkInvariants(
            Object machine, List<Method> invariants, TestCase tc, long machineId, boolean sampled) {
        for (int i = 0; i < invariants.size(); i++) {
            if (sampled && !tc.stateMachineShouldCheckInvariant(machineId, i)) {
                continue;
            }
            Method invariant = invariants.get(i);
            if (!invariant.getAnnotation(Invariant.class).pauseFaults()) {
                checkInvariant(machine, invariant, tc);
                continue;
            }
            tc.pauseFaults();
            try {
                checkInvariant(machine, invariant, tc);
            } finally {
                tc.unpauseFaults();
            }
        }
    }

    /** Run one invariant in a block of its own, naming it if it fails. */
    private static void checkInvariant(Object machine, Method invariant, TestCase tc) {
        TestCase invariantTc = tc.block(2);
        Throwable failure = null;
        try {
            invariantTc.step(false, invariant.getName(), () -> invokeMachineMethod(machine, invariant, invariantTc));
        } catch (RuntimeException | Error e) {
            failure = e;
            throw e;
        } finally {
            invariantTc.endBlock();
            noteFailure(tc, "Invariant " + invariant.getName() + " failed:", failure);
        }
    }

    /**
     * Name the rule or invariant a failure escaped from, right before the failure's own report. A
     * rejected assumption or exhausted data is not a failure of the method, so it gets no trailer.
     */
    private static void noteFailure(TestCase tc, String trailer, Throwable failure) {
        if (failure != null && !(failure instanceof AssumeRejected) && !(failure instanceof StopTest)) {
            tc.note(trailer);
        }
    }

    private static int ruleIndex(long index, List<Method> rules) {
        if (index < 0 || index >= rules.size()) {
            throw new HegelException("internal error: state machine chose out-of-range rule index " + index);
        }
        return (int) index;
    }

    /**
     * Invoke a rule/invariant method, unwrapping reflection's exception wrapper so the method's own
     * exception propagates. A checked exception (which a rule may declare but this driver cannot
     * rethrow as-is) fails the property wrapped in a {@link RuntimeException} carrying it as cause.
     */
    private static void invokeMachineMethod(Object machine, Method method, TestCase tc) {
        try {
            invokeAccessible(machine, method, tc);
        } catch (InvocationTargetException e) {
            Throwable cause = e.getCause();
            if (cause instanceof Error error) {
                throw error;
            }
            if (cause instanceof RuntimeException runtime) {
                throw runtime;
            }
            throw new RuntimeException(cause);
        }
    }

    @Generated // IllegalAccessException is unreachable: annotated() made every machine method accessible.
    private static void invokeAccessible(Object machine, Method method, TestCase tc) throws InvocationTargetException {
        try {
            method.invoke(machine, tc);
        } catch (IllegalAccessException e) {
            throw new HegelException("failed to invoke " + method + "; is it accessible?", e);
        }
    }

    /**
     * The {@code kind}-annotated methods of the machine's class and its superclasses, ordered by
     * name. A method taking a {@code TestCase} hides any method of the same name declared further up
     * the hierarchy, annotated or not, so an override without the annotation removes the rule.
     */
    private static List<Method> annotated(Object machine, Class<? extends java.lang.annotation.Annotation> kind) {
        List<Method> methods = new ArrayList<>();
        Set<String> seen = new HashSet<>();
        for (Class<?> c = machine.getClass(); c != Object.class; c = c.getSuperclass()) {
            for (Method m : c.getDeclaredMethods()) {
                boolean takesTestCase = m.getParameterCount() == 1 && m.getParameterTypes()[0] == TestCase.class;
                if (!m.isAnnotationPresent(kind)) {
                    if (takesTestCase) {
                        seen.add(m.getName());
                    }
                    continue;
                }
                if (!takesTestCase) {
                    throw new IllegalArgumentException(
                            "@" + kind.getSimpleName() + " method " + m + " must take a single TestCase parameter");
                }
                if (seen.add(m.getName())) {
                    m.setAccessible(true);
                    methods.add(m);
                }
            }
        }
        // getDeclaredMethods order is unspecified; sort so rule numbering is deterministic.
        methods.sort(Comparator.comparing(Method::getName));
        return methods;
    }

    /**
     * The rules' concurrency-group ids, parallel to {@code rules}: distinct group names numbered
     * from 0 in first-appearance order, appended to {@code groupNames} so the id indexes it. A rule
     * with no groups gets the anonymous group, so a sequential machine's rules land in one group,
     * id 0. A repeated name maps to the same id twice; the engine rejects that.
     */
    private static long[][] groups(List<Method> rules, List<String> groupNames) {
        long[][] ids = new long[rules.size()][];
        for (int i = 0; i < ids.length; i++) {
            String[] names = rules.get(i).getAnnotation(Rule.class).groups();
            if (names.length == 0) {
                names = new String[] {ANONYMOUS_GROUP};
            }
            ids[i] = new long[names.length];
            for (int j = 0; j < names.length; j++) {
                int id = groupNames.indexOf(names[j]);
                if (id < 0) {
                    id = groupNames.size();
                    groupNames.add(names[j]);
                }
                ids[i][j] = id;
            }
        }
        return ids;
    }

    /** The rules' selection weights, parallel to {@code rules}, validated before anything reaches the engine. */
    private static double[] weights(List<Method> rules) {
        double[] weights = new double[rules.size()];
        for (int i = 0; i < weights.length; i++) {
            Method rule = rules.get(i);
            double w = rule.getAnnotation(Rule.class).weight();
            if (!(Double.isFinite(w) && w > 0)) {
                throw new IllegalArgumentException(
                        "@Rule weight of " + rule.getName() + " must be finite and positive, got " + w);
            }
            weights[i] = w;
        }
        return weights;
    }
}
