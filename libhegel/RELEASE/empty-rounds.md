RELEASE_TYPE: patch

This patch removes the guarantee that swarm testing keeps at least one rule of every concurrency group enabled for each worker. A worker whose swarm draw disables every rule of the current group now runs no rule that round, and `hegel_state_machine_next_rule` reports the join point at once; such a round still counts toward the step count. Previously the last undecided rule of a group was forced enabled, so every round ran at least one rule.
