RELEASE_TYPE: patch

This patch adds `?on_observation` to the test runners for receiving case records
and run statistics as JSON. Test and main bindings accept
`[@@on_observation callback]`. Observations include printable named draws, time spent
generating each top-level draw, and the process arguments. `Hegel.Observability.with_listener` can collect records
across multiple runs.
