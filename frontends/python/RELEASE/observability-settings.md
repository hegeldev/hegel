RELEASE_TYPE: patch

This patch adds the `observability` and `observability_phases` settings. `observability` is `None` by default, which writes no files. `""` (or `True`) writes a JSON Lines record of each observed test case and the run statistics under `.hegel/observed`, and a directory path writes them there instead. `observability_phases` takes the `Phase` members whose test cases are recorded, `generate` and `target` by default. Each reproduced final failure gets a separate record regardless of the selected phases. Other replays and blob reproductions are excluded.

Use `with hegel.observe(records.append):` to collect frozen dataclasses
for test cases and run summaries across one or more runs. The `arguments` field
contains JSON-compatible values for top-level draws. Values without a structured
conversion use the value's pretty-printed `repr`. The `representation` field uses Hegel's terminal output. Notes are also available in `metadata.notes`.
`metadata.predicates` counts satisfied and unsatisfied assumptions and
explicit rejections at each call site within a test case.

The final statistics record contains the same report printed by
`show_statistics=True`. Every search phase reports runtimes. A phase also
reports time spent drawing data when every case has a draw timing.
