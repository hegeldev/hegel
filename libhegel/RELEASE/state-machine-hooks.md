RELEASE_TYPE: patch

This patch adds hooks to state machines: callbacks a frontend declares with `hegel_state_machine_add_hook`, for the hooks `antithesis:run:setup` and `antithesis:timeline:setup`, and runs in the order `hegel_state_machine_next_hook` hands them out before starting the machine.

Inside Antithesis, Hegel reports setup complete once the run setup callbacks have run, then waits for Antithesis to start the first rollout before handing out the timeline setup callbacks, and pauses fault injection while they run. Without the rollouts directory Antithesis provides from version 69.2, as outside Antithesis or under `snouty validate`, there is one timeline, and the timeline setup callbacks run right after the run setup callbacks. Once a machine with hooks is watching for rollouts, every state machine in the process re-randomizes its swarm configuration on its first round after a new rollout.
