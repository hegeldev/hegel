RELEASE_TYPE: patch

This patch updates the `hegeltest-c` engine dependency, which no longer guarantees that swarm testing keeps at least one rule enabled for every round. A round in which the engine's swarm draw has disabled every rule of the current group now runs no rule, and such a round still counts toward the step count, so a test case may run fewer rules than its step count, or none at all. Previously the last undecided rule of a group was forced enabled, so every round ran at least one rule.
