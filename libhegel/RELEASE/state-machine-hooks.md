RELEASE_TYPE: patch

This patch adds hooks to state machines: callbacks a frontend declares with `hegel_state_machine_add_hook`, for the hooks `antithesis:run:setup` and `antithesis:timeline:setup`, and runs in the order `hegel_state_machine_next_hook` hands them out before starting the machine.

Inside Antithesis, Hegel reports setup complete once the run setup callbacks have run, then waits for Antithesis to start the first rollout before handing out the timeline setup callbacks, and pauses fault injection while each one runs. A machine with timeline setup callbacks fails to start in an Antithesis that does not report rollouts. After a later rollout, a concurrent machine is much more likely to re-randomize its swarm configuration at the next round.
