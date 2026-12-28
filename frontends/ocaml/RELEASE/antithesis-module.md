RELEASE_TYPE: patch

This patch adds `Hegel.Antithesis`, for drivers that run under
[Antithesis](https://antithesis.com/).

`Hegel.Antithesis.setup_complete ()` tells Antithesis that setup is over. On
tenants running Antithesis 69 or later it then waits for the first rollout,
which marks the start of the fuzzing campaign. Other OCaml threads keep
running while it waits. Outside Antithesis it does nothing.

`Hegel.Antithesis.with_faults_paused tc f` runs `f tc` with fault injection
paused, so that per-timeline setup is not interrupted, and returns its result.
Faults resume when `f` returns or raises. If the fault-control program fails,
the run raises `Hegel.Usage_error`. Outside Antithesis it just runs `f`.

```ocaml
let () =
  Antithesis.setup_complete ();
  main (fun tc ->
    let db =
      Antithesis.with_faults_paused tc (fun tc ->
        let db = connect_with_retries () in
        for key = 1 to draw tc (integers ~min_value:0 ~max_value:10 ()) do
          Db.insert db ~key ~value:(draw tc (text ()))
        done;
        db)
    in
    Db_machine.run tc ~init:db)
;;
```

Invariants declared with `pause_faults` now pause through the same function.
If such an invariant raises and resuming faults also fails, its exception is
now reported instead of the usage error. Pausing and resuming faults now
release the OCaml runtime lock while the fault-control program runs, so other
domains and threads keep running.
