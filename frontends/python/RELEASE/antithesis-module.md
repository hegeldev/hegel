RELEASE_TYPE: patch

This patch adds the `hegel.antithesis` module, for writing [Antithesis](https://antithesis.com/) drivers.

`hegel.antithesis.setup_complete()` tells Antithesis that setup is over, then waits for the fuzzing campaign to start. Outside Antithesis it does nothing. `hegel.antithesis.with_faults_paused(tc, f)` runs `f(tc)` with fault injection paused and returns its result, so that per-timeline setup, or a check, can run without a fault landing in the middle of it. Faults resume when `f` returns or raises, and outside Antithesis it just runs `f`.

```python
def seed(tc):
    db = connect_with_retries("db:5432")
    for key in range(tc.draw(gs.integers(0, 10))):
        db.insert(key, tc.draw(gs.text()))
    return db


@hegel.main
def workload(tc):
    db = hegel.antithesis.with_faults_paused(tc, seed)
    ...
```
