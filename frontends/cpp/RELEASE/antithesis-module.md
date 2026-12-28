RELEASE_TYPE: patch

This patch adds `hegel::antithesis` (`<hegel/antithesis.h>`), for drivers that run under [Antithesis](https://antithesis.com/). `setup_complete()` tells Antithesis that setup is over, then, on tenants running Antithesis 69 or later, waits until the first Antithesis rollout starts, which marks the start of the fuzzing campaign; outside Antithesis it does nothing. `with_faults_paused(tc, f)` runs `f(tc)` with fault injection paused and returns what `f` returns, so per-timeline setup is not interrupted by a fault; fault injection resumes when `f` returns or throws. A fault-control program that fails to pause or resume faults throws `std::invalid_argument` as a usage error rather than a failing test case, and this now also applies to stateful invariants declared with `pause_faults`. Before, a failing resume after such an invariant called `std::terminate`.

```cpp
HEGEL_MAIN(driver)(hegel::TestCase& tc) {
    // Start the system under test.
    hegel::antithesis::setup_complete();
    Db db = hegel::antithesis::with_faults_paused(tc, [](hegel::TestCase& tc) {
        Db db = connect_with_retries("db:5432");
        auto rows = tc.draw(gs::integers<int>({.min_value = 0, .max_value = 10}));
        for (int key = 0; key < rows; ++key) {
            db.insert(key, tc.draw(gs::text()));
        }
        return db;
    });
    // Run the state machines against db.
}
```
