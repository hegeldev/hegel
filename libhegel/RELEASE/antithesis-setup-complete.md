RELEASE_TYPE: patch

This patch adds `hegel_antithesis_setup_complete`, which tells [Antithesis](https://antithesis.com/) that setup is over and, on tenants running Antithesis 69 or later, waits until the first Antithesis rollout starts, which marks the start of the fuzzing campaign. Everything a driver does before the call runs once and is shared by every timeline, and everything after it runs afresh in each timeline. Outside Antithesis the call does nothing, and on older tenants or under `snouty validate` it reports setup complete and returns at once.

Inside Antithesis, every state machine now also re-randomizes its swarm configuration on its first round after Antithesis starts a new rollout, so each branch of a timeline explores new settings.
