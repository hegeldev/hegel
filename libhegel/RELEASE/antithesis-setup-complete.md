RELEASE_TYPE: patch

This patch adds `hegel_antithesis_setup_complete`, which tells [Antithesis](https://antithesis.com/) that setup is over and then waits for Antithesis to start the first rollout from the snapshot it takes. Everything a driver does before the call runs once and is shared by every timeline, and everything after it runs afresh in each timeline. Outside Antithesis the call does nothing, and without the `/opt/antithesis/rollouts` directory, as under `snouty validate`, it reports setup complete and returns at once.

Once it has been called, the first round of every state machine in the process after Antithesis starts a new rollout re-randomizes the machine's swarm configuration, so each branch of a timeline explores new settings.
