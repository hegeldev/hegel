(** Running under {{:https://antithesis.com/} Antithesis}.

    An Antithesis driver starts the system under test, calls {!setup_complete},
    then does its per-timeline setup, with faults paused so the setup itself is
    not interrupted, and runs its test. Here [Db] stands for the client of a
    database under test, and [Db_machine] for a
    [module%hegel_state_machine] over it:

    {[
    open Hegel

    let rec connect () =
      match Db.connect "db:5432" with
      | db -> db
      | exception Db.Unavailable ->
        Unix.sleepf 0.1;
        connect ()
    ;;

    let () =
      (* Start the system under test: this runs once, before Antithesis
         takes its snapshot. *)
      Antithesis.setup_complete ();
      (* Everything from here runs afresh in every timeline. *)
      main (fun tc ->
        let db =
          Antithesis.with_faults_paused tc (fun tc ->
            (* The database may still be recovering from a healed fault. *)
            let db = connect () in
            let rows = draw tc (integers ~min_value:0 ~max_value:10 ()) in
            for key = 1 to rows do
              Db.insert db ~key ~value:(draw tc (text ()))
            done;
            db)
        in
        Db_machine.run tc ~init:db)
    ;;
    ]} *)

(** [setup_complete ()] tells Antithesis that setup is over, then waits for the
    fuzzing campaign to start. Call it once the system under test is up:
    everything before it runs once and is shared by every timeline, and
    everything after it runs afresh in each timeline.

    On tenants running Antithesis 69 or later this returns once the first
    Antithesis rollout starts, which marks the start of the fuzzing campaign.
    A later call, or one from a process started after the first rollout,
    returns at once. On older tenants, or under [snouty validate], it reports
    setup complete and returns at once. Outside Antithesis it does nothing.

    A failure to report setup complete, or to watch for the first rollout, is
    logged to stderr, and the call returns without waiting.

    Other OCaml threads keep running while it waits. *)
val setup_complete : unit -> unit

(** [with_faults_paused tc f] runs [f tc] with fault injection paused, as for
    per-timeline setup or a check that must observe the system under test
    without a fault landing in the middle of it. [f] gets [tc] to draw from,
    and its result is returned. Faults resume when [f] returns or raises, so
    [f] must finish its work before it returns: a deferred that [f] returns,
    for example, is not awaited under the pause. Outside Antithesis it just
    runs [f].

    Pausing stops new faults and heals ongoing ones, but the system under test
    may still take a while to recover: nodes may be restarting and connections
    retrying. Write [f] to wait for the system to be ready, for example by
    retrying its first request, rather than assuming it already is.

    Raises {!Hegel.Usage_error}, a usage error rather than a failing test case,
    when Antithesis's fault-control program fails to pause faults (then [f]
    does not run) or to resume them. If [f] raises, its exception is re-raised
    with its backtrace, even when resuming faults also fails. *)
val with_faults_paused : Internal.test_case -> (Internal.test_case -> 'a) -> 'a
