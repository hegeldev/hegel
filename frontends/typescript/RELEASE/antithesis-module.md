RELEASE_TYPE: patch

This patch adds the `antithesis` namespace, for writing an [Antithesis](https://antithesis.com/) driver. `antithesis.setupComplete()` tells Antithesis that setup is over, then, on tenants running Antithesis 69 or later, waits for the first Antithesis rollout, which marks the start of the fuzzing campaign; outside Antithesis it does nothing. `antithesis.withFaultsPaused(tc, f)` runs `f` with fault injection paused, passing it the test case to draw from and returning its result, and resumes faults when `f` returns or throws. When `f` is async, faults stay paused until its promise settles, or until the test case ends if that comes first. Outside Antithesis it just runs `f`.

When a `pauseFaults` invariant fails and resuming faults also fails, the invariant's own failure is now reported, not the resume error.

```ts
hegel.antithesis.setupComplete();

await hegel.testAsync(
  async (tc) => {
    const db = await hegel.antithesis.withFaultsPaused(tc, async (tc) => {
      const db = await connectWithRetry("db:5432");
      const rows = tc.draw(gs.integers({ minValue: 0, maxValue: 10 }));
      for (let key = 0; key < rows; key++) await db.insert(key, tc.draw(gs.text()));
      return db;
    });
    await hegel.stateful.runAsync(tc, databaseMachine, { db });
  },
  { testCases: 1 },
);
```
