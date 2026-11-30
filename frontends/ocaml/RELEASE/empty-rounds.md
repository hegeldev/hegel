RELEASE_TYPE: patch

This patch updates the bundled libhegel engine, whose swarm testing may now disable every rule for a round, so a test case can run fewer rules than its step count, or none at all, and fixes an invariant failure losing its backtrace when its violation was printed, which could leave the reported counterexample less shrunk than the one found or, under `nondeterminism_strictness = Error`, report it as flaky.
