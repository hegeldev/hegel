RELEASE_TYPE: minor

This release adds `dev.hegel.Antithesis`, for drivers that run under [Antithesis](https://antithesis.com/). `Antithesis.setupComplete()` tells Antithesis that setup is over, then waits for the fuzzing campaign to start: on tenants running Antithesis 69 or later it returns once the first Antithesis rollout starts, and on older tenants it returns at once. `Antithesis.withFaultsPaused(tc, f)` runs `f` with fault injection paused, passing it the test case so it can draw, and returns its result. Faults resume however `f` ends, and a fault-control program that fails is a usage error. Outside Antithesis, `setupComplete` does nothing and `withFaultsPaused` just runs `f`.

```java
Antithesis.setupComplete();
Hegel.main(args, tc -> {
    Db db = Antithesis.withFaultsPaused(tc, t -> {
        Db connected = Db.connectRetrying("db:5432");
        int rows = t.draw(integers().min(0).max(10));
        for (int key = 0; key < rows; key++) {
            connected.insert(key, t.draw(text()));
        }
        return connected;
    });
    Stateful.run(new BankMachine(db), tc);
});
```

An `@Invariant(pauseFaults = true)` now runs through `withFaultsPaused`, so it resumes faults even when a draw inside it overruns, and its own failure is no longer replaced by a failure to resume faults. `dev.hegel.lowlevel.Libhegel` gains `antithesisSetupComplete`. This is the breaking part of the release: an implementation of `Libhegel` outside this repository has to add it.
