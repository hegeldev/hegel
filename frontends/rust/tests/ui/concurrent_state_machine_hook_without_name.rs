// A #[hook] takes the hook's name as a string literal.

struct Machine;

#[hegel::concurrent_state_machine]
impl Machine {
    #[hook]
    fn setup(&mut self, _: hegel::TestCase) {}

    #[rule]
    fn act(&self, _: hegel::TestCase) {}
}

fn main() {}
