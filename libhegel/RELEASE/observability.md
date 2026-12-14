RELEASE_TYPE: patch

This patch adds per-test-case JSON observations and end-of-run statistics.
Turn on the new `observability` setting (`hegel_settings_set_observability`,
`observability = "default"` in `hegel.toml`, or `HEGEL_OBSERVABILITY=1`) to write
dated JSON Lines files under `.hegel/observed/`, or give it a directory
instead (`observability = "records"`, or `HEGEL_OBSERVABILITY=records`) to
write them there. Register a callback with
`hegel_run_set_observability_callback` to receive records in memory.
Use `hegel_add_observability_callback` to listen across runs on the current
thread or all threads. Listeners receive the same records as files and
per-run callbacks, including the shrinker’s verdict when the run advances.

By default the engine records the generate and target phases.
The `observability_phases` setting (`hegel_settings_set_observability_phases`,
or `HEGEL_OBSERVABILITY_PHASES`) takes the same phase names as `phases` to
choose others. Each reproduced final failure gets a separate record with
`how_generated` set to `minimal failing test case` and a null phase, regardless
of the selected phases. It does not count toward the statistics. Other
replays and blob reproductions are excluded.

A shrink-phase record names the shrink pass invocation that ran it in
`metadata.shrink`: the pass, its sweep, an invocation number counting pass
invocations in order, and a candidate number within that invocation. It also
says whether the candidate was a full choice sequence or a prefix the test
extended (`kind`), whether the test's choices drifted from the candidate
(`misaligned`), and whether the shrinker adopted the result (`accepted`).
`hegel_test_case_wants_observation` tells a frontend whether to send a test
case's arguments. When `hegel_test_case_wants_draw_time` is true, frontends
must supply `generate:<name>` timings even for filtered phases. Completing
a case that drew values without timing returns `HEGEL_E_INVALID_ARG`.

Set `HEGEL_EXPERIMENTAL_OBSERVABILITY_CHOICES=1` to include choice nodes
and spans in observed cases. Any other value leaves them disabled.

The printed `show_statistics` report and the final observability summary now
share phase runtimes, case counts, events, nondeterminism replay counts,
shrink results, target scores and the reason the run stopped. Observability
also adds time spent drawing data to the runtime breakdown.
