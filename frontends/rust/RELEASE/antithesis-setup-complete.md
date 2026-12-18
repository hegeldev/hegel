RELEASE_TYPE: patch

This patch adds `hegel::antithesis::setup_complete`, which tells [Antithesis](https://antithesis.com/) that setup is over and, on tenants running Antithesis 69 or later, waits until the first Antithesis rollout starts, which marks the start of the fuzzing campaign. Call it from a driver once the system under test is up: everything before it runs once and is shared by every timeline, and everything after it runs afresh in each timeline. Outside Antithesis it does nothing.

Inside Antithesis, every state machine now also re-randomizes its swarm configuration on its first round after Antithesis starts a new rollout.
