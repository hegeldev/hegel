RELEASE_TYPE: patch

This patch adds the `hegel.dev/go/hegel/antithesis` package, for workloads that run under [Antithesis](https://antithesis.com/).

`antithesis.SetupComplete()` tells Antithesis that the system under test is up. On tenants running Antithesis 69 or later it then waits for the first rollout, which marks the start of the fuzzing campaign. `antithesis.WithFaultsPaused(tc, f)` runs `f` with fault injection paused, for per-timeline setup or a check that must not be interrupted by a fault, and resumes faults when `f` returns or panics. `f` gets the test case, so it can draw. Outside Antithesis, `SetupComplete` does nothing and `WithFaultsPaused` just runs `f`.

```go
func main() {
	// Start the system under test.
	antithesis.SetupComplete()
	hegel.Workload(func(tc hegel.TestCase) {
		db := antithesis.WithFaultsPaused(tc, func(tc hegel.TestCase) *DB {
			db := connectWithRetry("db:5432")
			for key := range hegel.Draw(tc, hegel.Integers(0, 10)) {
				db.Insert(key, hegel.Draw(tc, hegel.Text()))
			}
			return db
		})
		hegel.RunStateful(tc, &Machine{db: db})
	})
}
```
