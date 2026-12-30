RELEASE_TYPE: patch

This patch prevents `clippy::needless_pass_by_value` warnings when state machine rules and invariants take the required `TestCase` argument but only borrow it.
