RELEASE_TYPE: patch

This patch adds `Antithesis`, for writing [Antithesis](https://antithesis.com/) drivers. `Antithesis.SetupComplete()` tells Antithesis that the system under test is up and, on tenants running Antithesis 69 or later, waits for the first rollout, which marks the start of the fuzzing campaign. `Antithesis.WithFaultsPaused(tc, f)` runs `f` with fault injection paused, as for per-timeline setup, and returns its result. Faults resume when `f` returns or throws. Outside Antithesis, `SetupComplete` does nothing and `WithFaultsPaused` just runs `f`, though an explicit test case cannot pause faults. From F#, the same functions are `Antithesis.setupComplete ()` and `Antithesis.withFaultsPaused tc f`.

```csharp
public static void Main()
{
    Antithesis.SetupComplete();
    Property.Test(tc =>
    {
        var db = Antithesis.WithFaultsPaused(tc, tc =>
        {
            var db = Db.Connect("db:5432");
            db.Insert(1, tc.Draw(Generators.Text()));
            return db;
        });
    }, new Settings { TestCases = 1 });
}
```

A pausing invariant (`[Invariant(PauseFaults = true)]`) now also resumes faults when its test case is aborted part-way through the invariant, rather than leaving them paused, and when resuming faults fails after the invariant failed, the invariant's own failure is reported.
