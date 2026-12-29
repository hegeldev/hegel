RELEASE_TYPE: patch

This patch makes every state machine running inside [Antithesis](https://antithesis.com/) re-randomize its swarm configuration on its first round after Antithesis starts a new rollout, so each branch of a timeline explores new settings. Replays of a recorded choice sequence, such as shrinking and database replay, are unaffected.
