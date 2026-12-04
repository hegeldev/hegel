RELEASE_TYPE: patch

This patch adds per-test-case JSON observations and end-of-run statistics. Set
`HEGEL_EXPERIMENTAL_OBSERVABILITY=1` to write dated JSON Lines files under
`.hegel/observed/`, or register a callback with
`hegel_run_set_observability_callback` to receive records in memory.
Only test cases from the generate and target phases are recorded by default and the final minimal failing case. `HEGEL_EXPERIMENTAL_OBSERVABILITY_PHASES` is a comma-separated list of phases (such as `generate,shrink`) setting which phases output observability data. Replays of an
already-found failure are never recorded.
