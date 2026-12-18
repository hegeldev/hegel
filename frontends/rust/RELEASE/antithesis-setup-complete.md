RELEASE_TYPE: patch

This patch adds `hegel::antithesis::setup_complete`, which tells [Antithesis](https://antithesis.com/) that setup is over and then waits for Antithesis to start the first rollout. A driver starts the system under test, calls it, and then does its per-timeline setup and runs its test:

```rust
#[hegel::main]
fn main(tc: TestCase) {
    start_cluster();
    hegel::antithesis::setup_complete();
    let replica: u8 = tc.draw(gs::integers::<u8>().max_value(2));
    machine(Client::new(replica)).run_concurrent(tc);
}
```

Everything before the call runs once and is shared by every timeline, and everything after it runs afresh in each timeline. Outside Antithesis it does nothing. Once it has been called, the first round of every state machine after Antithesis starts a new rollout re-randomizes its swarm configuration.
