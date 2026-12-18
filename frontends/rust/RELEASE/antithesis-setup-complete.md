RELEASE_TYPE: patch

This patch adds `hegel::antithesis::setup_complete`, which tells [Antithesis](https://antithesis.com/) that setup is over and, on tenants running Antithesis 69 or later, waits until the first Antithesis rollout starts, which marks the start of the fuzzing campaign. Call it from a driver once the system under test is up: everything before it runs once and is shared by every timeline, and everything after it runs afresh in each timeline. Outside Antithesis it does nothing, and a failure to report setup complete is logged to stderr rather than raised.

`hegel::antithesis::with_faults_paused(&tc, f)` runs a closure with fault injection paused, resuming it when the closure returns or panics, for a check that must observe the system under test without a fault landing in the middle of it. The closure gets the test case, so it can draw. Outside Antithesis it just runs the closure.

```rust
let healthy = hegel::antithesis::with_faults_paused(&tc, |tc| cluster.check(tc));
```

Inside Antithesis, every state machine now also re-randomizes its swarm configuration on its first round after Antithesis starts a new rollout.
