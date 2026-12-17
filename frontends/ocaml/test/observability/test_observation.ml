open Hegel
open Hegel.Observation
module Ffi = Hegel_ffi.Ffi

let settings () =
  { (Settings.create ~test_cases:1 ~seed:0 ()) with
    database = Disabled
  ; observability = Disabled
  ; show_statistics = false
  }
;;

let collect_observations run =
  let records = ref [] in
  observe ~f:(fun record -> records := record :: !records) run;
  List.rev !records
;;

let run ?(settings = settings ()) ?database_key body =
  run_hegel_test ~settings ?database_key body
;;

let observe_run ?settings body = collect_observations (fun () -> run ?settings body)

let case_and_summary = function
  | [ Test_case case; Info summary ] -> case, summary
  | _ -> Alcotest.fail "expected one case and a summary"
;;

let observe_case body = fst (case_and_summary (observe_run body))
let contains = Test_helpers.contains_substring
let check message condition = Alcotest.(check bool) message true condition
let always_one = integers ~min_value:1 ~max_value:1 ()
let always_true = booleans ~p:1. ()
let draw_location = { Lexing.dummy_pos with pos_fname = "example.ml"; pos_lnum = 7 }
let draw_integer tc = ignore (draw_silent tc (integers ()) : int)

let cases_only records =
  List.filter_map
    (function
      | Test_case case -> Some case
      | Info _ -> None)
    records
;;

let check_keys label expected fields =
  let sorted = List.sort String.compare in
  Alcotest.(check (list string)) label (sorted expected) (sorted (List.map fst fields))
;;

let check_draws case names =
  check_keys "arguments" names case.arguments;
  check_keys
    "timings"
    ("execute:test" :: "overall:gc" :: List.map (fun name -> "generate:" ^ name) names)
    case.timing;
  List.iter (fun (key, seconds) -> check key (seconds >= 0.)) case.timing
;;

let check_argument case name value = check name (List.assoc name case.arguments = value)
let small_integer = integers ~min_value:0 ~max_value:100 ()

let run_mixed_outcomes settings =
  let property tc =
    let number = draw ~label:"number" tc small_integer in
    assume tc (number <> 0);
    ignore (draw ~label:"pair" tc (tuples2 always_one always_true) : int * bool);
    if number >= 10 then raise Exit
  in
  let settings =
    { settings with
      Settings.test_cases = 12
    ; stop_on_first_failure = false
    ; observability_phases = [ Generate; Shrink ]
    }
  in
  Alcotest.check_raises "failure" Exit (fun () ->
    run ~settings ~database_key:"observed" property)
;;

let observe_mixed_outcomes () =
  collect_observations (fun () -> run_mixed_outcomes (settings ()))
;;

let test_run_identity () =
  let run_once () =
    match List.rev (observe_mixed_outcomes ()) with
    | Info summary :: records ->
      Alcotest.(check string) "summary" "Hegel Statistics" summary.title;
      Alcotest.(check string) "property" "observed" summary.property;
      let check_case = function
        | Test_case case ->
          check
            "same run"
            (case.property = summary.property && case.run_start = summary.run_start)
        | Info _ -> Alcotest.fail "extra summary"
      in
      List.iter check_case records;
      summary.run_start
    | _ -> Alcotest.fail "missing summary"
  in
  let first_start = run_once () in
  check "distinct runs" (first_start <> run_once ())
;;

let test_mixed_outcomes () =
  let observed_cases = cases_only (observe_mixed_outcomes ()) in
  let has_status status = List.exists (fun case -> case.status = status) observed_cases in
  check "passed" (has_status Passed);
  check "gave up" (has_status Gave_up);
  check "failed" (has_status Failed)
;;

let check_saved_lines directory lines suffix kind =
  let saved =
    Sys.readdir directory
    |> Array.to_list
    |> List.filter (String.ends_with ~suffix)
    |> List.sort String.compare
    |> List.concat_map (fun name ->
      In_channel.with_open_bin (Filename.concat directory name) In_channel.input_lines)
  in
  let has_type line =
    Yojson.Safe.Util.member "type" (Yojson.Safe.from_string line) = `String kind
  in
  Alcotest.(check (list string)) kind (List.filter has_type lines) saved
;;

let check_decoded_observation record line =
  let open Yojson.Safe.Util in
  let json = Yojson.Safe.from_string line in
  let run_start = to_number (member "run_start" json) in
  match record with
  | Info summary ->
    check
      "summary"
      (summary.run_start = run_start && member "content" json = `String summary.content)
  | Test_case case ->
    check
      "case"
      (case.run_start = run_start
       && member "representation" json = `String case.representation);
    if case.status <> Gave_up
    then (
      let pair = member "pair" (member "arguments" json) in
      check "JSON pair" (pair = `List [ `String "1"; `String "true" ]);
      check_argument case "pair" (List [ String "1"; String "true" ]))
;;

let test_saved_observations () =
  Test_helpers.with_tempdir ~prefix:"hegel-observe" ~f:(fun directory ->
    let settings = { (settings ()) with observability = Path directory } in
    let raw_lines = ref [] in
    let callback _ line = raw_lines := line :: !raw_lines in
    let records =
      Ffi.with_observer ~all_threads:false ~callback (fun () ->
        collect_observations (fun () ->
          run_mixed_outcomes settings;
          run_mixed_outcomes settings))
    in
    let lines = List.rev !raw_lines in
    check_saved_lines directory lines "_testcases.jsonl" "test_case";
    check_saved_lines directory lines "_info.jsonl" "info";
    List.iter2 check_decoded_observation records lines)
;;

let test_unnamed_draws () =
  let observed_cases =
    observe_run
      ~settings:{ (settings ()) with test_cases = 3 }
      (fun tc ->
         ignore (draw tc (integers ()) : int);
         ignore (draw tc always_true : bool);
         ignore (draw_silent tc (just 42) : int);
         ignore (draw_silent (clone tc) always_true : bool))
    |> cases_only
  in
  Alcotest.(check int) "cases" 3 (List.length observed_cases);
  List.iter
    (fun case ->
       check_draws case [ "draw_1"; "draw_2"; "draw_silent"; "draw_silent_2" ];
       check_argument case "draw_silent" (String "<opaque>");
       check_argument case "draw_silent_2" (String "true"))
    observed_cases
;;

let test_label_collisions () =
  let case =
    observe_case (fun tc ->
      ignore (draw ~label:"value" tc always_one : int);
      ignore (draw ~label:"value_2" tc always_true : bool);
      ignore (draw ~label:"value" tc always_one : int))
  in
  check_draws case [ "value"; "value_2"; "value_3" ];
  check_argument case "value_2" (String "true");
  check_argument case "value_3" (String "1")
;;

let test_argument_encoding generator expected () =
  let case = observe_case (fun tc -> ignore (draw ~label:"value" tc generator)) in
  check_draws case [ "value" ];
  check_argument case "value" expected
;;

let test_optional_argument () =
  let values =
    observe_run
      ~settings:{ (settings ()) with test_cases = 20 }
      (fun tc -> ignore (draw ~label:"maybe" tc (optional always_one) : int option))
    |> cases_only
    |> List.map (fun case -> List.assoc "maybe" case.arguments)
  in
  check "None" (List.mem (List []) values);
  check "Some" (List.mem (List [ String "1" ]) values)
;;

let test_composite_argument () =
  let pair =
    composite (fun tc -> draw tc always_one, draw tc always_true)
    |> with_printer (fun (number, flag) ->
      Sexplib0.Sexp.(List [ Atom (string_of_int number); Atom (string_of_bool flag) ]))
  in
  let case =
    observe_case (fun tc -> ignore (draw_silent_named ~name:"pair" tc pair : int * bool))
  in
  check_draws case [ "pair" ];
  check_argument case "pair" (List [ String "1"; String "true" ])
;;

let test_invalid_utf8_argument () =
  let bytes = with_printer Sexplib0.Sexp_conv.sexp_of_string (just "\255") in
  let case =
    observe_case (fun tc -> ignore (draw_silent_named ~name:"bytes" tc bytes : string))
  in
  check_draws case [ "bytes" ];
  check_argument case "bytes" (String "\\255")
;;

let test_events_and_targets () =
  let case =
    observe_case (fun tc ->
      draw_integer tc;
      event tc ~label:"seen";
      event_value tc ~label:"size" ~value:2.;
      target tc ~label:"score" ~value:3.)
  in
  check "event" (List.assoc "seen" case.features = None);
  check "numeric event" (List.assoc "size" case.features = Some 2.);
  check "target" (List.assoc "target:score" case.features = Some 3.)
;;

let test_process_metadata () =
  let case, summary = case_and_summary (observe_run draw_integer) in
  check "argv" (case.metadata.sys_argv = Array.to_list Sys.argv);
  check "pid" (case.metadata.os_getpid = Unix.getpid ());
  check
    "choices off"
    (case.metadata.choice_nodes = None && case.metadata.choice_spans = None);
  check "timing breakdown" (contains summary.content "in data generation")
;;

let test_draw_and_note_order () =
  let printer_calls = ref 0 in
  let custom_printer _ =
    incr printer_calls;
    Sexplib0.Sexp.Atom "hidden"
  in
  let case =
    observe_case (fun tc ->
      ignore (draw ~loc:draw_location ~label:"number" tc always_one : int);
      note tc "first";
      ignore (draw_silent tc always_true : bool);
      ignore (draw ~loc:draw_location tc (with_printer custom_printer always_one) : int);
      note tc "done")
  in
  Alcotest.(check int) "one printer call" 1 !printer_calls;
  check_argument case "draw_1" (String "hidden");
  Alcotest.(check (list string)) "notes" [ "first"; "done" ] case.metadata.notes;
  Alcotest.(check string)
    "draws and notes"
    "number @ example.ml:7 = 1\nfirst\ndraw_1 @ example.ml:7 = hidden\ndone"
    case.representation
;;

let test_debug_note_output () =
  let output =
    Test_helpers.with_captured_stderr (fun () ->
      observe ~f:ignore (fun () ->
        run
          ~settings:{ (settings ()) with verbosity = Debug }
          (fun tc ->
             draw_integer tc;
             note tc "NOTE_MARKER")))
  in
  let notes =
    String.split_on_char '\n' output
    |> List.filter (fun line -> contains line "NOTE_MARKER")
  in
  Alcotest.(check int) "note printed once" 1 (List.length notes)
;;

let measure_elapsed clock action =
  let before = clock () in
  action ();
  clock () -. before
;;

let test_gc_excluded_from_draw_time () =
  let measure_gc = measure_elapsed Ffi.gc_cumulative_time in
  let draw_gc_time = ref 0.
  and body_gc_time = ref 0.
  and draw_wall_time = ref 0. in
  let collect_during_draw =
    map
      (fun number ->
         draw_gc_time := measure_gc Gc.full_major;
         number)
      always_one
    |> with_printer Sexplib0.Sexp_conv.sexp_of_int
  in
  let case =
    observe_case (fun tc ->
      draw_wall_time
      := measure_elapsed Unix.gettimeofday (fun () ->
           ignore (draw ~label:"number" tc collect_during_draw : int));
      body_gc_time := measure_gc Gc.minor)
  in
  check "both collections measured" (!draw_gc_time > 0. && !body_gc_time > 0.);
  check
    "case GC"
    (List.assoc "overall:gc" case.timing +. 1e-9 >= !draw_gc_time +. !body_gc_time);
  check
    "draw excludes GC"
    (List.assoc "generate:number" case.timing +. !draw_gc_time <= !draw_wall_time +. 1e-6)
;;

let test_nested_silent_draws () =
  let case =
    observe_case (fun tc ->
      let nested_draw =
        map (fun _ -> draw_silent tc always_true) always_one
        |> with_printer Sexplib0.Sexp_conv.sexp_of_bool
      in
      ignore (draw_silent tc nested_draw : bool);
      ignore
        (draw_silent tc (with_printer (fun text -> Sexplib0.Sexp.Atom text) (just "a b"))
         : string))
  in
  check_draws case [ "draw_silent"; "draw_silent_2" ];
  check_argument case "draw_silent" (String "true");
  check_argument case "draw_silent_2" (String "a b")
;;

let test_printer_exception_propagates () =
  let broken = with_printer (fun _ -> raise Exit) always_one in
  Alcotest.check_raises "silent printer" Exit (fun () ->
    observe ~f:ignore (fun () -> run (fun tc -> ignore (draw_silent tc broken : int))))
;;

let test_silent_draw_printer_calls () =
  let printer_calls = ref 0 in
  let counted_printer number =
    incr printer_calls;
    Sexplib0.Sexp_conv.sexp_of_int number
  in
  let body tc = ignore (draw_silent tc (with_printer counted_printer always_one) : int) in
  run body;
  let no_phases = { (settings ()) with observability_phases = [] } in
  (match observe_run ~settings:no_phases body with
   | [ Info _ ] -> ()
   | _ -> Alcotest.fail "expected summary only");
  Alcotest.(check int) "no unobserved conversion" 0 !printer_calls;
  check_argument (observe_case body) "draw_silent" (String "1");
  Alcotest.(check int) "one observed conversion" 1 !printer_calls
;;

let test_nested_observer_cleanup () =
  let delivery_order = ref [] in
  let record_delivery observer _ = delivery_order := observer :: !delivery_order in
  Alcotest.check_raises "scope exits" Exit (fun () ->
    observe ~f:(record_delivery "outside") (fun () ->
      observe ~f:(record_delivery "inside") (fun () -> run draw_integer);
      run draw_integer;
      raise Exit));
  run draw_integer;
  Alcotest.(check (list string))
    "order and removal"
    [ "outside"; "inside"; "outside"; "inside"; "outside"; "outside" ]
    (List.rev !delivery_order)
;;

let test_observer_exception_isolation () =
  let records = observe ~f:(fun _ -> raise Exit) (fun () -> observe_run draw_integer) in
  let case, _ = case_and_summary records in
  check "other observer still receives the case" (case.status = Passed)
;;

let test_case_without_draws () =
  let case, summary = case_and_summary (observe_run ignore) in
  check_draws case [];
  check "no generation breakdown" (not (contains summary.content "in data generation"))
;;

let collect_all_threads run =
  let observations : (int64 * Observation.t) list Atomic.t = Atomic.make [] in
  let rec record thread_id observation =
    let previous = Atomic.get observations in
    if
      not
        (Atomic.compare_and_set
           observations
           previous
           ((thread_id, observation) :: previous))
    then record thread_id observation
  in
  let result = observe_all_threads ~f:record run in
  result, List.rev (Atomic.get observations)
;;

let test_thread_local_delivery () =
  let local_records, all_records =
    collect_all_threads (fun () ->
      collect_observations (fun () ->
        Thread.join (Thread.create (fun () -> run draw_integer) ());
        run draw_integer))
  in
  Alcotest.(check int) "local scope" 2 (List.length local_records);
  match List.map fst all_records with
  | [ worker_case; worker_summary; parent_case; parent_summary ] ->
    check "worker delivers both observations" (worker_case = worker_summary);
    check "parent delivers both observations" (parent_case = parent_summary);
    check "distinct threads" (worker_case <> parent_case)
  | _ -> Alcotest.fail "missing all-thread delivery"
;;

let wait_for condition =
  let deadline = Unix.gettimeofday () +. 5. in
  let rec loop () =
    if condition ()
    then true
    else if Unix.gettimeofday () >= deadline
    then false
    else (
      Unix.sleepf 0.001;
      loop ())
  in
  loop ()
;;

let test_removal_during_delivery () =
  let entered = Atomic.make false in
  let resume = Semaphore.Binary.make false in
  let delivered = Atomic.make 0 in
  let pause _ =
    if not (Atomic.exchange entered true) then Semaphore.Binary.acquire resume
  in
  let start () =
    let worker =
      Thread.create (fun () -> observe ~f:pause (fun () -> run draw_integer)) ()
    in
    worker, wait_for (fun () -> Atomic.get entered)
  in
  let worker, ready = observe_all_threads ~f:(fun _ _ -> Atomic.incr delivered) start in
  Gc.full_major ();
  Semaphore.Binary.release resume;
  Thread.join worker;
  check "worker reached callback" ready;
  let count = Atomic.get delivered in
  check "queued callback survives removal" (count > 0);
  observe ~f:ignore (fun () -> run draw_integer);
  Alcotest.(check int) "no delivery after removal" count (Atomic.get delivered)
;;

let check_delivery all_records property local_records =
  let case, summary = case_and_summary local_records in
  check "local ownership" (case.property = property && summary.property = property);
  let for_property = function
    | _, Test_case case -> case.property = property
    | _, Info summary -> summary.property = property
  in
  match List.filter for_property all_records with
  | [ (case_thread, case_record); (summary_thread, summary_record) ] ->
    check
      "producer and delivery order"
      (case_thread = summary_thread && [ case_record; summary_record ] = local_records);
    case_thread
  | _ -> Alcotest.fail "expected a global case and summary"
;;

let test_cross_domain_delivery () =
  let registered = Atomic.make 0 in
  let run_local database_key =
    collect_observations (fun () ->
      Atomic.incr registered;
      if not (wait_for (fun () -> Atomic.get registered = 2))
      then failwith "observer timeout";
      run ~database_key draw_integer)
  in
  let (parent_records, worker_records), all_records =
    collect_all_threads (fun () ->
      let worker =
        (Domain.spawn [@alert "-do_not_spawn_domains-unsafe_multidomain"]) (fun () ->
          run_local "worker")
      in
      let parent_records = run_local "parent" in
      parent_records, Domain.join worker)
  in
  check
    "distinct producers"
    (check_delivery all_records "parent" parent_records
     <> check_delivery all_records "worker" worker_records)
;;

let location line = Printf.sprintf "%s:%d" __FILE__ line

let rejected_cases body =
  let settings = { (settings ()) with suppress_health_check = [ Filter_too_much ] } in
  let observed_cases =
    collect_observations (fun () ->
      Test_helpers.expect_unsatisfiable (fun () -> run ~settings body))
    |> cases_only
  in
  check "observed rejected draws" (observed_cases <> []);
  observed_cases
;;

let check_rejection site expected_predicates case =
  check "gave up" (case.status = Gave_up);
  Alcotest.(check (option string))
    "rejection location"
    (Some site)
    case.metadata.status_reason_location;
  check
    "only explicit assumptions counted"
    (case.metadata.predicates = expected_predicates);
  check "no partial argument" (case.arguments = []);
  check_keys
    "interrupted draw timed"
    [ "generate:draw_silent"; "execute:test"; "overall:gc" ]
    case.timing
;;

let test_filter_rejection_location make_generator () =
  let draw_site = ref "" in
  let observed_cases =
    rejected_cases (fun tc ->
      let filtered_generator = filter (fun _ -> false) (make_generator tc) in
      draw_site := location (__LINE__ + 1);
      ignore (draw_silent tc filtered_generator : int))
  in
  List.iter (check_rejection !draw_site []) observed_cases
;;

let consuming_pool_draw tc =
  let pool = Stateful.Pool.create tc in
  Stateful.Pool.add pool tc 1;
  Stateful.Pool.values_consumed pool
;;

let assumption_counts site ~satisfied ~unsatisfied =
  [ "assume() at " ^ site, { satisfied; unsatisfied } ]
;;

let test_assume_in_map () =
  let assumption_site = ref "" in
  let observed_cases =
    rejected_cases (fun tc ->
      let reject value =
        assumption_site := location (__LINE__ + 1);
        assume tc false;
        value
      in
      ignore (draw_silent tc (map reject always_one) : int))
  in
  let expected = assumption_counts !assumption_site ~satisfied:0 ~unsatisfied:1 in
  List.iter (check_rejection !assumption_site expected) observed_cases
;;

let test_per_case_assumption_counts () =
  let assumption_site = ref "" in
  let body tc =
    draw_integer tc;
    let should_pass = !assumption_site <> "" in
    assumption_site := location (__LINE__ + 1);
    assume tc should_pass;
    ignore (draw_silent tc (optional always_one) : int option)
  in
  match observe_run body with
  | [ Test_case rejected; Test_case passed; Info _ ] ->
    let counts = assumption_counts !assumption_site in
    check "invalid" (rejected.status = Gave_up);
    Alcotest.(check string)
      "reason"
      "failed to satisfy an assumption"
      rejected.status_reason;
    check
      "failure location"
      (rejected.metadata.status_reason_location = Some !assumption_site);
    check "no stale rejection" (passed.metadata.status_reason_location = None);
    check "unsatisfied" (rejected.metadata.predicates = counts ~satisfied:0 ~unsatisfied:1);
    check "satisfied" (passed.metadata.predicates = counts ~satisfied:1 ~unsatisfied:0)
  | _ -> Alcotest.fail "missing rejection"
;;

let observe_failing_run ?(phases = [ Settings.Generate; Shrink ]) () =
  let settings = { (settings ()) with test_cases = 20; observability_phases = phases } in
  let fail tc =
    note tc "first";
    let number = draw ~loc:draw_location ~label:"number" tc small_integer in
    note tc ("noted " ^ string_of_int number);
    if number >= 10 then raise Exit
  in
  let records =
    collect_observations (fun () ->
      Alcotest.check_raises "failure" Exit (fun () ->
        run ~settings ~database_key:"fails" fail))
  in
  match List.rev records with
  | Info summary :: Test_case final :: attempts -> final, summary, cases_only attempts
  | _ -> Alcotest.fail "missing minimal failure"
;;

let test_filtered_phase_timings () =
  let final, summary, attempts = observe_failing_run ~phases:[] () in
  check "only final case" (attempts = [] && final.metadata.phase = None);
  check_draws final [ "number" ];
  let summary_contains = contains summary.content in
  check "generate" (summary_contains "during generate phase");
  check "shrink" (summary_contains "during shrink phase");
  check "no draw breakdown" (not (summary_contains "in data generation"))
;;

let test_minimal_failure () =
  let final, _, _ = observe_failing_run () in
  check "failed" (final.status = Failed && final.metadata.phase = None);
  Alcotest.(check string) "origin" "minimal failing test case" final.how_generated;
  check_draws final [ "number" ];
  check_argument final "number" (String "10");
  check "traceback" (contains (Option.get final.metadata.traceback) "Exit")
;;

let test_notes_during_shrinking () =
  let final, _, attempts = observe_failing_run () in
  List.iter
    (fun case ->
       if case.status <> Gave_up
       then (
         let number =
           match case.arguments with
           | [ ("number", String number) ] -> number
           | _ -> Alcotest.fail "missing number"
         in
         Alcotest.(check (list string))
           "notes"
           [ "first"; "noted " ^ number ]
           case.metadata.notes;
         Alcotest.(check string)
           "notes around draw"
           (Printf.sprintf "first\nnumber @ example.ml:7 = %s\nnoted %s" number number)
           case.representation))
    (final :: attempts)
;;

let test_failure_reproduction_blobs () =
  let final, _, attempts = observe_failing_run () in
  List.iter
    (fun (case : Observation.test_case) ->
       check "property" (case.property = "fails");
       check "no extra features" (case.features = [] && case.coverage = None);
       if case.status = Failed
       then (
         check "exception" (contains case.status_reason "Exit");
         check "reproduction blob" (Option.get case.metadata.reproduction_blob <> "")))
    (final :: attempts)
;;

let test_generation_and_shrink_timings () =
  let _, _, attempts = observe_failing_run () in
  check
    "generation observed"
    (List.exists (fun case -> case.metadata.phase = Some Generate) attempts);
  List.iter
    (fun case ->
       match case.metadata.phase with
       | Some Shrink -> check_keys "shrink timing" [ "shrink" ] case.timing
       | Some Generate -> check_draws case [ "number" ]
       | _ -> Alcotest.fail "unexpected phase")
    attempts
;;

let test_accepted_shrink () =
  let final, _, shrinks_newest_first = observe_failing_run ~phases:[ Shrink ] () in
  List.iter
    (fun case ->
       check "only shrinks" (case.metadata.phase = Some Shrink);
       check_keys "shrink timing" [ "shrink" ] case.timing;
       let shrink = Option.get case.metadata.shrink in
       check "pass" (shrink.pass <> "" && shrink.invocation > 0 && shrink.candidate > 0);
       check "misalignment" (Option.is_some shrink.misaligned))
    shrinks_newest_first;
  let accepted case = (Option.get case.metadata.shrink).accepted = Some true in
  match List.find_opt accepted shrinks_newest_first with
  | Some case ->
    check "last accepted arguments" (case.arguments = final.arguments);
    check "last accepted notes" (case.metadata.notes = final.metadata.notes)
  | None -> Alcotest.fail "no accepted shrink"
;;

module Machine = struct
  type state = unit

  let step tc () =
    ignore (draw ~loc:draw_location ~label:"shown" tc always_one : int);
    ignore (draw_silent_named ~name:"silent" tc always_true : bool)
  ;;

  let rules = [ Stateful.Rule.create ~name:"step" ~step () ]
  let invariants = [ Stateful.Invariant.create ~name:"ok" ~inv:(fun _ () -> ()) () ]
end

let observe_state_machine () =
  let settings = { (settings ()) with test_cases = 10; verbosity = Verbose } in
  let body tc = Stateful.run tc (module Machine) ~init:() ~step_count:3 in
  let observed_cases = ref [] in
  let output =
    Test_helpers.with_captured_stderr (fun () ->
      observed_cases := cases_only (observe_run ~settings body))
  in
  let passed = List.filter (fun case -> case.status = Passed) !observed_cases in
  check "passed cases" (passed <> []);
  passed, output
;;

let test_stateful_representation () =
  let observed_cases, output = observe_state_machine () in
  List.iter
    (fun case ->
       check "step heading" (contains case.representation "Step 1: step");
       check "visible draw" (contains case.representation "shown @ example.ml:7 = 1");
       check "silent draw" (not (contains case.representation "silent"));
       check "verbose output" (contains output case.representation);
       check_argument case "shown" (String "1");
       check_argument case "silent" (String "true"))
    observed_cases
;;

let test_rule_and_invariant_timings () =
  let observed_cases, _ = observe_state_machine () in
  let expected =
    [ "generate:rule:step"
    ; "execute:rule:step"
    ; "execute:invariant:ok"
    ; "execute:test"
    ; "overall:gc"
    ]
  in
  List.iter (fun case -> check_keys "rule timings" expected case.timing) observed_cases
;;

let test_initial_invariant_failure () =
  let module Failing_machine = struct
    include Machine

    let invariants =
      [ Stateful.Invariant.create ~name:"initial" ~inv:(fun _ () -> raise Exit) () ]
    ;;
  end
  in
  let records =
    collect_observations (fun () ->
      Alcotest.check_raises "initial invariant" Exit (fun () ->
        run (fun tc -> Stateful.run tc (module Failing_machine) ~init:())))
  in
  match records with
  | Test_case case :: _ ->
    check "initial invariant" (List.mem_assoc "execute:invariant:initial" case.timing);
    check
      "no generation"
      (not
         (List.exists
            (fun (name, _) -> String.starts_with ~prefix:"generate:" name)
            case.timing))
  | _ -> Alcotest.fail "missing failing invariant"
;;

let complete_case_and_free_run context =
  let ffi_settings = Settings.to_ffi context (settings ()) ~database_key:None in
  let run =
    Fun.protect
      ~finally:(fun () -> Ffi.settings_free context ffi_settings)
      (fun () -> Ffi.run_start context ffi_settings)
  in
  Fun.protect
    ~finally:(fun () -> Ffi.run_free context run)
    (fun () ->
       let case_handle = Option.get (Ffi.next_test_case context run) in
       Fun.protect
         ~finally:(fun () -> Ffi.test_case_free context case_handle)
         (fun () ->
            Ffi.test_case_set_observation_metadata
              context
              case_handle
              {|{"timing":{"generate:number":0},"backend":{"custom":{"data":[true,null,1.5,9223372036854775807]}}}|};
            Ffi.mark_complete
              context
              case_handle
              Ffi.Valid
              ~origin:None
              ~summary:None
              ~detail:None))
;;

let test_delivery_on_run_free () =
  match
    collect_observations (fun () -> Internal.with_context complete_case_and_free_run)
  with
  | [ Test_case case ] ->
    check "zero time" (List.assoc "generate:number" case.timing = 0.);
    check
      "backend values retain their types"
      (List.assoc "custom" case.metadata.backend
       = Object
           [ "data", List [ Bool true; Null; Float 1.5; Intlit "9223372036854775807" ] ])
  | _ -> Alcotest.fail "run_free did not deliver the completed case"
;;

let tests =
  let pair = List [ String "1"; String "true" ] in
  let custom_text =
    text ~max_size:0 () |> with_printer (fun _ -> Sexplib0.Sexp.Atom "custom")
  in
  List.map
    (fun (name, test) -> Alcotest.test_case name `Quick test)
    [ "cases and summary share a run timestamp", test_run_identity
    ; "one run reports all three outcomes", test_mixed_outcomes
    ; "saved JSON Lines match callbacks", test_saved_observations
    ; "unnamed draws reset per case", test_unnamed_draws
    ; "duplicate labels skip occupied suffixes", test_label_collisions
    ; ( "list argument"
      , test_argument_encoding
          (lists ~min_size:2 ~max_size:2 always_one ())
          (List [ String "1"; String "1" ]) )
    ; "tuple argument", test_argument_encoding (tuples2 always_one always_true) pair
    ; ( "table argument"
      , test_argument_encoding
          (hash_tables ~min_size:1 ~max_size:1 always_one always_true ())
          (List [ pair ]) )
    ; ( "float argument"
      , test_argument_encoding (floats ~min_value:1.5 ~max_value:1.5 ()) (String "1.5") )
    ; ( "zone argument"
      , test_argument_encoding (Temporal.zones ~names:[ "UTC" ] ()) (String "UTC") )
    ; ( "text argument uses the custom printer"
      , test_argument_encoding custom_text (String "custom") )
    ; "optional arguments distinguish None and Some", test_optional_argument
    ; "composite draws record only the outer value", test_composite_argument
    ; "invalid UTF-8 bytes are escaped", test_invalid_utf8_argument
    ; "events and targets appear in features", test_events_and_targets
    ; "process metadata and statistics", test_process_metadata
    ; "draws and notes keep their order", test_draw_and_note_order
    ; "debug output prints each note once", test_debug_note_output
    ; "draw time excludes garbage collection", test_gc_excluded_from_draw_time
    ; "nested silent draws record the outer value", test_nested_silent_draws
    ; "printer exceptions propagate", test_printer_exception_propagates
    ; "silent printer only runs when observed", test_silent_draw_printer_calls
    ; "nested observers are removed on exit", test_nested_observer_cleanup
    ; "one observer raising leaves others active", test_observer_exception_isolation
    ; "no draw timings without draws", test_case_without_draws
    ; "removal preserves pending callbacks", test_removal_during_delivery
    ; "domains receive their own observations", test_cross_domain_delivery
    ; "local observers ignore other threads", test_thread_local_delivery
    ; ( "filter rejection points to the draw"
      , test_filter_rejection_location (fun _ -> always_one) )
    ; ( "nested filter rejection points to the draw"
      , test_filter_rejection_location (fun _ -> filter (fun _ -> true) always_one) )
    ; ( "consuming pool rejection points to the draw"
      , test_filter_rejection_location consuming_pool_draw )
    ; "assume inside map reports its own location", test_assume_in_map
    ; "assumption counts reset per case", test_per_case_assumption_counts
    ; "filtered phases omit draw timings", test_filtered_phase_timings
    ; "final case records the minimal failure", test_minimal_failure
    ; "notes follow each shrink candidate", test_notes_during_shrinking
    ; "each failure has a reproduction blob", test_failure_reproduction_blobs
    ; "generation and shrinking use distinct timings", test_generation_and_shrink_timings
    ; "last accepted shrink matches the final case", test_accepted_shrink
    ; "stateful output hides silent draws", test_stateful_representation
    ; "rules and invariants have separate timings", test_rule_and_invariant_timings
    ; "initial failure has no generation time", test_initial_invariant_failure
    ; "freeing a run delivers its completed case", test_delivery_on_run_free
    ]
;;
