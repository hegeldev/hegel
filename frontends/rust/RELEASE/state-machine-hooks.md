RELEASE_TYPE: patch

This patch adds hooks to state machines. In a `#[hegel::state_machine]` or `#[hegel::concurrent_state_machine]`, a method annotated `#[hook("antithesis:run:setup")]` or `#[hook("antithesis:timeline:setup")]` runs with `&mut self` before the machine starts, and on the main thread before any worker of a concurrent machine:

```rust
#[hegel::concurrent_state_machine]
impl Service {
    #[hook("antithesis:run:setup")]
    fn start_service(&mut self, _: TestCase) { /* ... */ }

    #[hook("antithesis:timeline:setup")]
    fn pick_replica(&mut self, tc: TestCase) {
        self.replica = tc.draw(gs::integers::<u8>().max_value(2));
    }
}
```

Inside [Antithesis](https://antithesis.com/), Hegel reports setup complete once the run setup callbacks have run, so their effects are shared by every timeline, and runs the timeline setup callbacks once each timeline starts, with fault injection paused. Outside Antithesis, where there is one timeline, the callbacks run back to back. `StateMachine::hooks`, `ConcurrentStateMachine::hooks` and `Hook` declare them without the macros.
