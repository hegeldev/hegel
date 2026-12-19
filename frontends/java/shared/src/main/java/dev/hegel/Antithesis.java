package dev.hegel;

import java.util.function.Function;

/**
 * Running under <a href="https://antithesis.com/">Antithesis</a>.
 *
 * <p>An Antithesis driver starts the system under test, calls {@link #setupComplete()}, then does
 * its per-timeline setup inside {@link #withFaultsPaused}, so the setup itself is not interrupted
 * by a fault, and runs its state machines:
 *
 * <pre>{@code
 * public static void main(String[] args) {
 *   // Start the system under test: this runs once, before Antithesis takes its snapshot.
 *   Antithesis.setupComplete();
 *   // Everything from here runs afresh in every timeline.
 *   Hegel.main(args, tc -> {
 *     Db db = Antithesis.withFaultsPaused(tc, t -> {
 *       Db connected = null;
 *       while (connected == null) {
 *         try {
 *           connected = Db.connect("db:5432");
 *         } catch (DbException e) {
 *           // The database may still be recovering from a healed fault.
 *           LockSupport.parkNanos(Duration.ofMillis(100).toNanos());
 *         }
 *       }
 *       int rows = t.draw(integers().min(0).max(10));
 *       for (int key = 0; key < rows; key++) {
 *         connected.insert(key, t.draw(text()));
 *       }
 *       return connected;
 *     });
 *     Stateful.run(new BankMachine(db), tc);
 *   });
 * }
 * }</pre>
 */
public final class Antithesis {
    private Antithesis() {}

    /**
     * Tell Antithesis that setup is over, then wait for the fuzzing campaign to start.
     *
     * <p>On tenants running Antithesis 69 or later this returns once the first Antithesis rollout
     * starts, which marks the start of the fuzzing campaign. A later call, or one from a process
     * started after the first rollout, returns at once. On older tenants, or under {@code snouty
     * validate}, it reports setup complete and returns at once. Outside Antithesis it does nothing.
     *
     * <p>A failure to report setup complete, or to watch for the first rollout, is logged to stderr,
     * and the call returns without waiting.
     */
    public static void setupComplete() {
        Engine.get().antithesisSetupComplete();
    }

    /**
     * Run {@code f} with fault injection paused, as for per-timeline setup or a check that must
     * observe the system under test without a fault landing in the middle of it. {@code f} gets
     * {@code tc} to draw from, and its result is returned. Faults resume when {@code f} returns or
     * throws, so {@code f} must finish its work before it returns: a {@code CompletableFuture} it
     * returns is not awaited under the pause. Outside Antithesis it just runs {@code f}.
     *
     * <p>Pausing stops new faults and heals ongoing ones, but the system under test may still take a
     * while to recover: nodes may be restarting and connections retrying. Write {@code f} to wait for
     * the system to be ready, for example by retrying its first request, rather than assuming it
     * already is.
     *
     * <p>When Antithesis's fault-control program fails to pause faults, {@code f} does not run; when
     * it fails to pause or to resume them, the test fails with a usage error rather than a failing
     * test case. If {@code f} throws, its exception wins, with a failure to resume faults attached to
     * it as suppressed.
     *
     * <p>An explicit test case, from {@link Settings#examples}, cannot pause faults: there {@code
     * withFaultsPaused} throws an {@link IllegalArgumentException} without running {@code f}.
     *
     * @param tc the test case, passed on to {@code f}
     * @param f the work to do while faults are paused
     * @param <T> the type of {@code f}'s result
     * @return what {@code f} returned
     */
    public static <T> T withFaultsPaused(TestCase tc, Function<TestCase, T> f) {
        tc.pauseFaults();
        T result;
        try {
            result = f.apply(tc);
        } catch (Throwable failure) {
            try {
                tc.unpauseFaults();
            } catch (Throwable unpauseFailure) {
                failure.addSuppressed(unpauseFailure);
            }
            throw failure;
        }
        tc.unpauseFaults();
        return result;
    }
}
