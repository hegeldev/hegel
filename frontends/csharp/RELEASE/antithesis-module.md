RELEASE_TYPE: patch

This patch adds `Antithesis`, for writing [Antithesis](https://antithesis.com/) drivers. `Antithesis.SetupComplete()` tells Antithesis that the system under test is up and waits for the fuzzing campaign to start, and `Antithesis.WithFaultsPaused(tc, f)` runs `f` with fault injection paused, as for per-timeline setup, and returns its result. Faults resume when `f` returns or throws. Outside Antithesis, `SetupComplete` does nothing and `WithFaultsPaused` just runs `f`. From F#, the same functions are `Antithesis.setupComplete ()` and `Antithesis.withFaultsPaused tc f`.

```csharp
Antithesis.SetupComplete();
var db = Antithesis.WithFaultsPaused(tc, tc =>
{
    var db = Db.Connect("db:5432");
    db.Insert(1, tc.Draw(Generators.Text()));
    return db;
});
```

A pausing invariant (`[Invariant(PauseFaults = true)]`) now also resumes faults when its test case is aborted part-way through the invariant, rather than leaving them paused.
