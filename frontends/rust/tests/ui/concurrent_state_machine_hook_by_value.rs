// A hook borrows the model; it cannot consume it.

struct Machine;

#[hegel::concurrent_state_machine]
impl Machine {
    #[hook("antithesis:run:setup")]
    fn setup(self, _: hegel::TestCase) {}

    #[rule]
    fn act(&self, _: hegel::TestCase) {}
}

fn main() {}
