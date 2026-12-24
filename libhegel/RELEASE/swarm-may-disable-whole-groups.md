RELEASE_TYPE: patch

This patch allows the swarm testing logic to disable every rule of a concurrency group. Previously, each worker of a stateful test kept at least one rule of every group enabled.
