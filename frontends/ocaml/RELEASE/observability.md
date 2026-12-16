RELEASE_TYPE: minor

This release adds observability, which lets you analyze individual test cases
after a run. Hegel records each observed case's arguments, outcome, events,
and a breakdown of how long generation and execution took.

Set `observability = Default` or `HEGEL_OBSERVABILITY=default` to write these
records and run statistics to JSON Lines files in `.hegel/observed/`. To write
to another directory, set `HEGEL_OBSERVABILITY` to its path.

By default, Hegel records the generate and target phases. Add `Shrink` to
`observability_phases` or set `HEGEL_OBSERVABILITY_PHASES=generate,target,shrink`
to include shrink attempts. Each reproduced minimal failure gets its own
record. Set `HEGEL_EXPERIMENTAL_OBSERVABILITY_CHOICES=1` to include the
underlying choice sequence and its spans.
