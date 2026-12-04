RELEASE_TYPE: patch

This patch adds per-test-case JSON observations and end-of-run statistics.
Turn on the new `observability` setting (`hegel_settings_set_observability`,
`observability = "default"` in `hegel.toml`, or `HEGEL_OBSERVABILITY=1`) to write
dated JSON Lines files under `.hegel/observed/`, or give it a directory
instead (`observability = "records"`, or `HEGEL_OBSERVABILITY=records`) to
write them there. Register a callback with
`hegel_run_set_observability_callback` to receive records in memory.

By default only test cases from the generate and target phases are recorded.
The `observability_phases` setting (`hegel_settings_set_observability_phases`,
or `HEGEL_OBSERVABILITY_PHASES`) takes the same phase names as `phases` to
choose others. Replays of a failure, including the final replay of the minimal
failing case and a reproduction from a failure blob, are never recorded.
`hegel_test_case_wants_observation` tells a frontend whether to send a test
case's arguments and coverage.
