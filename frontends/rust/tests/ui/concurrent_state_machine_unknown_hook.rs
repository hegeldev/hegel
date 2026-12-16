// A #[hook] names one of the hooks in hegel::stateful::hooks.

struct Machine;

#[hegel::concurrent_state_machine]
impl Machine {
    #[hook("antithesis:run:teardown")]
    fn setup(&mut self, _: hegel::TestCase) {}

    #[rule]
    fn act(&self, _: hegel::TestCase) {}
}

fn main() {}
