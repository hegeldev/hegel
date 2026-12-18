RELEASE_TYPE: patch

This patch fixes a bug where `gs.deferred` could call a self-referential
definition repeatedly until it hit Python's recursion limit.
