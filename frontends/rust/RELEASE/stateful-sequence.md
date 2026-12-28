RELEASE_TYPE: patch

This patch adds `Machine::run_sequence` for writing regression tests with concrete actions. It checks every invariant on the initial state and after each action, and shows the actions in failure reports.
