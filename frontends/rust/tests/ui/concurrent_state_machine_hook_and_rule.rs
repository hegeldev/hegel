// A method is a hook or a rule, not both.

struct Machine;

#[hegel::concurrent_state_machine]
impl Machine {
    #[hook("antithesis:run:setup")]
    #[rule]
    fn act(&self, _: hegel::TestCase) {}
}

fn main() {}
