RELEASE_TYPE: minor

This release adds observability, which lets you analyze individual test cases
during or after a run. Hegel records each observed case's arguments, outcome,
events, and a breakdown of how long generation and execution took.

Use `Hegel.observe` to receive test cases and run statistics on the current
thread. `Hegel.observe_all_threads` also observes tests running on other
threads and passes the producing thread's ID to the callback. Both work
with file output disabled.

```ocaml
let print_cases run =
  Hegel.observe run ~f:(function
    | Hegel.Observation.Test_case case -> print_endline case.representation
    | Hegel.Observation.Info _ -> ())
;;
```

Set `observability = Default` or `HEGEL_OBSERVABILITY=default` to write these
records and run statistics to JSON Lines files in `.hegel/observed/`. To write
to another directory, set `HEGEL_OBSERVABILITY` to its path.

Records generated with `[@@deriving hegel_generator]` appear in observations
as JSON objects with named fields. For example, a point printed as
`((x 1) (y 2))` is recorded as `{"x":1,"y":2}`.

Pass `~to_pairs` to `Hegel.make_hash_tables` to record custom tables as JSON
objects with typed values. Existing calls still use the table's S-expression
printer.

By default, Hegel records the generate and target phases. Add `Shrink` to
`observability_phases` or set `HEGEL_OBSERVABILITY_PHASES=generate,target,shrink`
to include shrink attempts. Each reproduced minimal failure gets its own
record. Set `HEGEL_EXPERIMENTAL_OBSERVABILITY_CHOICES=1` to include the
underlying choice sequence and its spans.
