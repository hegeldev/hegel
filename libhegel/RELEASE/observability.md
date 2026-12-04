RELEASE_TYPE: patch

This patch adds per-test-case JSON observations and end-of-run statistics. Set
`HEGEL_EXPERIMENTAL_OBSERVABILITY=1` to write dated JSON Lines files under
`.hegel/observed/`, or register a callback with
`hegel_run_set_observability_callback` to receive records in memory.
Replays of an already-found failure are not recorded, apart from the final
minimal failing case.
