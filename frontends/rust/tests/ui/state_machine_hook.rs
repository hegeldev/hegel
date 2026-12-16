// Hooks belong to concurrent state machines only.

struct Machine;

#[hegel::state_machine]
impl Machine {
    #[hook("antithesis:run:setup")]
    fn setup(&mut self, _: hegel::TestCase) {}

    #[rule]
    fn act(&mut self, _: hegel::TestCase) {}
}

fn main() {}
