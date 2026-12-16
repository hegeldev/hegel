RELEASE_TYPE: patch

This patch adds hooks to concurrent state machines. A method annotated `#[hook("antithesis:run:setup")]` or `#[hook("antithesis:timeline:setup")]` runs on the main thread, with `&mut self`, before the machine starts:

```rust
#[hegel::concurrent_state_machine]
impl Service {
    #[hook("antithesis:run:setup")]
    fn start_service(&mut self, _: TestCase) { /* ... */ }

    #[hook("antithesis:timeline:setup")]
    fn reseed(&mut self, tc: TestCase) {
        self.seed = tc.draw(gs::integers::<u64>());
    }
}
```

Inside [Antithesis](https://antithesis.com/), Hegel reports setup complete once the run setup callbacks have run, so their effects are shared by every timeline, and runs the timeline setup callbacks once each timeline starts, with fault injection paused. Outside Antithesis the callbacks run back to back. `ConcurrentStateMachine::hooks` and `ConcurrentHook` declare them without the macro.
