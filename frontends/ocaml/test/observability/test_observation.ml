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
let letter = text ~min_size:1 ~max_size:1 ~alphabet:"a" ()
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
    event tc ~label:"seen";
    target tc ~label:"score" ~value:(float_of_int (number mod 5));
    note tc ("number " ^ string_of_int number);
    assume tc (number <> 0);
    ignore (draw ~label:"pair" tc (tuples2 always_one always_true) : int * bool);
    if number >= 10 then raise Exit
  in
  let settings =
    { settings with
      Settings.test_cases = 100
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

let check_generated_case case =
  let number =
    match List.assoc "number" case.arguments with
    | Int value -> value
    | _ -> Alcotest.fail "expected an integer argument"
  in
  let expected =
    if number = 0 then Gave_up else if number >= 10 then Failed else Passed
  in
  check "status follows the generated number" (case.status = expected);
  check_draws case (if number = 0 then [ "number" ] else [ "number"; "pair" ]);
  if number <> 0 then check_argument case "pair" (List [ Int 1; Bool true ]);
  check
    "target score"
    (List.assoc "target:score" case.features = Some (float_of_int (number mod 5)))
;;

let test_mixed_outcomes () =
  let generated =
    observe_mixed_outcomes ()
    |> cases_only
    |> List.filter (fun case -> case.metadata.phase = Some Generate)
  in
  let has_status status = List.exists (fun case -> case.status = status) generated in
  check "passed" (has_status Passed);
  check "gave up" (has_status Gave_up);
  check "failed" (has_status Failed);
  check "continued after first failure" (List.length generated >= 100);
  List.iter check_generated_case generated
;;

let test_saved_observations () =
  Test_helpers.with_tempdir ~prefix:"hegel-observe" ~f:(fun directory ->
    let settings = { (settings ()) with observability = Path directory } in
    let records =
      collect_observations (fun () ->
        run_mixed_outcomes settings;
        run_mixed_outcomes settings)
    in
    Test_observation_files.check_saved_records directory records)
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
       check_argument case "draw_silent_2" (Bool true))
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
  check_argument case "value_2" (Bool true);
  check_argument case "value_3" (Int 1)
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
  check "only None and Some 1" (List.sort_uniq compare values = [ Null; Int 1 ])
;;

let test_optional_fallback_argument () =
  let values =
    observe_run
      ~settings:{ (settings ()) with test_cases = 20 }
      (fun tc -> ignore (draw ~label:"maybe" tc (optional letter) : string option))
    |> cases_only
    |> List.map (fun case -> List.assoc "maybe" case.arguments)
  in
  check "only None and Some a" (List.sort_uniq compare values = [ Null; String "a" ])
;;

let test_nan_argument () =
  let values =
    observe_run
      ~settings:
        { (settings ()) with test_cases = 5; suppress_health_check = [ Filter_too_much ] }
      (fun tc ->
         ignore (draw ~label:"value" tc (filter Float.is_nan (floats ())) : float))
    |> cases_only
    |> List.filter_map (fun case -> List.assoc_opt "value" case.arguments)
  in
  check "some NaN drawn" (values <> []);
  check "NaN is a string" (List.for_all (( = ) (String "nan")) values)
;;

let test_tuple_encoder_positions () =
  let encode generator =
    List.assoc
      "value"
      (observe_case (fun tc -> ignore (draw ~label:"value" tc generator))).arguments
  in
  let a = String "a"
  and one = Int 1 in
  check "second of three" (encode (tuples3 letter always_one letter) = List [ a; one; a ]);
  check "third of three" (encode (tuples3 letter letter always_one) = List [ a; a; one ]);
  check
    "first of four"
    (encode (tuples4 always_one letter letter letter) = List [ one; a; a; a ]);
  check
    "second of four"
    (encode (tuples4 letter always_one letter letter) = List [ a; one; a; a ]);
  check
    "third of four"
    (encode (tuples4 letter letter always_one letter) = List [ a; a; one; a ])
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

let test_nested_function_name () =
  let lookup =
    functions ~sexp_of_arg:Sexplib0.Sexp_conv.sexp_of_int ~returns:always_one ()
    |> with_printer (fun _ -> Sexplib0.Sexp.Atom "lookup")
  in
  let case =
    observe_case (fun tc ->
      let lookup = draw_silent tc (composite (fun tc -> draw tc lookup)) in
      ignore (lookup 42 : int);
      ignore (draw ~loc:draw_location tc always_one : int))
  in
  Alcotest.(check string)
    "nested function application and following draw"
    "draw_1 42 = 1\ndraw_2 @ example.ml:7 = 1"
    case.representation;
  check_draws case [ "draw_silent"; "draw_2" ]
;;

let test_invalid_utf8_argument () =
  let prefix = "café \"quoted\" \\path\n" in
  let bytes =
    with_printer Sexplib0.Sexp_conv.sexp_of_string (just (prefix ^ "\255λ\226\130"))
  in
  let case =
    observe_case (fun tc -> ignore (draw_silent_named ~name:"bytes" tc bytes : string))
  in
  check_draws case [ "bytes" ];
  check_argument case "bytes" (String (prefix ^ "\\255λ\\226\\130"))
;;

let test_events_and_targets () =
  let case =
    observe_case (fun tc ->
      draw_integer tc;
      event tc ~label:"seen";
      event_value tc ~label:"size" ~value:2.;
      target tc ~label:"score" ~value:3.)
  in
  check_keys "features" [ "seen"; "size"; "target:score" ] case.features;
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

let check_duration name ~minimum ~maximum measured =
  if not (minimum -. 1e-6 <= measured && measured <= maximum +. 1e-6)
  then
    Alcotest.failf "%s: expected %g to %g seconds, got %g" name minimum maximum measured
;;

external simulate_gc_pause
  :  major:bool
  -> milliseconds:int
  -> unit
  = "hegel_test_gc_pause"

let check_gc_excluded_from_draw_time () =
  let draw_work = ref 0.
  and draw_elapsed = ref 0. in
  let generate number =
    draw_work := measure_elapsed Unix.gettimeofday (fun () -> Unix.sleepf 0.002);
    simulate_gc_pause ~major:true ~milliseconds:5;
    number
  in
  let generator =
    map generate always_one |> with_printer Sexplib0.Sexp_conv.sexp_of_int
  in
  let started = Unix.gettimeofday () in
  let case =
    observe_case (fun tc ->
      draw_elapsed
      := measure_elapsed Unix.gettimeofday (fun () ->
           ignore (draw ~label:"number" tc generator : int));
      simulate_gc_pause ~major:false ~milliseconds:5)
  in
  let elapsed = Unix.gettimeofday () -. started in
  check_duration
    "GC in draw and body"
    ~minimum:0.010
    ~maximum:(elapsed -. !draw_work)
    (List.assoc "overall:gc" case.timing);
  check_duration
    "draw excluding GC"
    ~minimum:!draw_work
    ~maximum:(!draw_elapsed -. 0.005)
    (List.assoc "generate:number" case.timing)
;;

let test_worker_gc () =
  let step _ () fail =
    simulate_gc_pause ~major:false ~milliseconds:5;
    if fail then raise Exit
  in
  let rule = Stateful.Concurrent_rule.create ~name:"pause" ~step () in
  let test concurrency clock =
    let started = clock () in
    let case =
      observe_case (fun tc ->
        let run ~fail =
          Stateful.run_concurrent_internal
            tc
            ~init:fail
            ~rules:[ rule ]
            ~invariants:[]
            ~concurrency
            ~step_count:1
        in
        run ~fail:false;
        Alcotest.check_raises "worker failure" Exit (fun () -> run ~fail:true))
    in
    check_duration
      "GC in successful and failing workers"
      ~minimum:0.010
      ~maximum:(clock () -. started)
      (List.assoc "overall:gc" case.timing)
  in
  test Test_helpers.sequential_concurrency Ffi.gc_cumulative_time;
  test Concurrency.threads Unix.gettimeofday
;;

let test_gc_inside_finalizer () =
  let before_finalizer = ref 0.
  and finalizer_time = ref 0.
  and non_gc_elapsed = ref 0. in
  let nested_gc_time = ref None in
  let finalize () =
    before_finalizer := Ffi.gc_cumulative_time ();
    let started = Ffi.non_gc_time () in
    finalizer_time
    := measure_elapsed Unix.gettimeofday (fun () ->
         Unix.sleepf 0.002;
         nested_gc_time := Some (measure_elapsed Ffi.gc_cumulative_time Gc.minor));
    non_gc_elapsed := Ffi.non_gc_time () -. started
  in
  let case_start = ref 0. in
  let started = Unix.gettimeofday () in
  let case =
    observe_case (fun _ ->
      case_start := Ffi.gc_cumulative_time ();
      Gc.finalise_last finalize (ref 0);
      Gc.full_major ())
  in
  let elapsed = Unix.gettimeofday () -. started in
  Alcotest.(check (option (float 0.)))
    "no separate charge inside the finalizer"
    (Some 0.)
    !nested_gc_time;
  Alcotest.(check (float 0.)) "clock paused throughout finalizer" 0. !non_gc_elapsed;
  let prior_gc = !before_finalizer -. !case_start in
  check_duration
    "case includes the finalizer once"
    ~minimum:(prior_gc +. !finalizer_time)
    ~maximum:elapsed
    (List.assoc "overall:gc" case.timing)
;;

external simulate_interrupted_finalizer
  :  unit
  -> unit
  = "hegel_test_interrupted_finalizer"

let test_gc_after_raising_finalizer () =
  ignore (observe_case (fun _ -> simulate_interrupted_finalizer ()) : test_case);
  check_gc_excluded_from_draw_time ()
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

let test_observed_representation_matches () =
  let shown =
    with_printer (fun n -> Sexplib0.Sexp.Atom ("n" ^ string_of_int n)) small_integer
  in
  let value =
    tuples4
      (lists (optional shown) ~max_size:3 ())
      (assoc_lists letter (tuples2 small_integer always_true) ~max_size:2 ())
      (one_of [ small_integer; shown ])
      (tuples3 (hash_tables small_integer letter ~max_size:2 ()) (floats ()) shown)
  in
  let settings = { (settings ()) with test_cases = 5; verbosity = Verbose } in
  let output ~observed =
    Test_helpers.with_captured_stderr (fun () ->
      let run () =
        run ~settings (fun tc -> ignore (draw ~loc:draw_location ~label:"value" tc value))
      in
      if observed then observe ~f:ignore run else run ())
  in
  let unobserved = output ~observed:false in
  check "draws printed" (contains unobserved "value @ example.ml:7 = ");
  Alcotest.(check string) "same output" unobserved (output ~observed:true)
;;

let test_mixed_printer_calls () =
  let calls = ref 0 in
  let print _ =
    incr calls;
    Sexplib0.Sexp.Atom ("call" ^ string_of_int !calls)
  in
  let pair = tuples2 always_one (with_printer print always_one) in
  let pairs = lists ~min_size:2 ~max_size:2 pair () in
  let case =
    observe_case (fun tc -> ignore (draw ~loc:draw_location ~label:"pairs" tc pairs))
  in
  Alcotest.(check int) "once per element" 2 !calls;
  Alcotest.(check string)
    "printed pairs"
    "pairs @ example.ml:7 = ((1 call1) (1 call2))"
    case.representation;
  check_argument
    case
    "pairs"
    (List [ List [ Int 1; String "call1" ]; List [ Int 1; String "call2" ] ])
;;

let test_table_key_printer_calls () =
  let calls = ref 0 in
  let print _ =
    incr calls;
    Sexplib0.Sexp.List [ Atom "key" ]
  in
  let keys = with_printer print always_one in
  let table = hash_tables ~min_size:1 ~max_size:1 keys always_true () in
  let case = observe_case (fun tc -> ignore (draw_silent tc table)) in
  Alcotest.(check int) "once per key" 1 !calls;
  check_argument case "draw_silent" (Object [ "(key)", Bool true ])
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

let record_kind = function
  | Test_case _ -> "case"
  | Info _ -> "summary"
;;

let test_nested_observer_cleanup () =
  let delivery_order = ref [] in
  let record_delivery observer record =
    delivery_order := (observer, record_kind record) :: !delivery_order
  in
  Alcotest.check_raises "scope exits" Exit (fun () ->
    observe ~f:(record_delivery "outside") (fun () ->
      observe ~f:(record_delivery "inside") (fun () -> run draw_integer);
      run draw_integer;
      raise Exit));
  run draw_integer;
  Alcotest.(check (list (pair string string)))
    "order and removal"
    [ "outside", "case"
    ; "inside", "case"
    ; "outside", "summary"
    ; "inside", "summary"
    ; "outside", "case"
    ; "outside", "summary"
    ]
    (List.rev !delivery_order)
;;

let test_observer_exception_isolation () =
  let attempted = ref [] in
  let raise_on_record record =
    attempted := record_kind record :: !attempted;
    raise Exit
  in
  let records = observe ~f:raise_on_record (fun () -> observe_run draw_integer) in
  Alcotest.(check (list string))
    "raising observer"
    [ "case"; "summary" ]
    (List.rev !attempted);
  Alcotest.(check (list string))
    "other observer"
    [ "case"; "summary" ]
    (List.map record_kind records)
;;

let test_case_without_draws () =
  let case, summary = case_and_summary (observe_run ignore) in
  check_draws case [];
  check "no generation breakdown" (not (contains summary.content "in data generation"))
;;

let collect_all_threads run =
  let observations : (int * Observation.t) list Atomic.t = Atomic.make [] in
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
  let parent_id = Thread.id (Thread.self ()) in
  let worker_id = ref 0 in
  let local_records, all_records =
    collect_all_threads (fun () ->
      collect_observations (fun () ->
        let worker =
          Thread.create (fun () -> run ~database_key:"worker" draw_integer) ()
        in
        worker_id := Thread.id worker;
        Thread.join worker;
        run ~database_key:"parent" draw_integer))
  in
  let case, summary = case_and_summary local_records in
  check "parent records only" (case.property = "parent" && summary.property = "parent");
  Alcotest.(check (list int))
    "producing threads"
    [ !worker_id; !worker_id; parent_id; parent_id ]
    (List.map fst all_records)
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
  let delivered : string list Atomic.t = Atomic.make [] in
  let record _ observation =
    Atomic.set delivered (record_kind observation :: Atomic.get delivered)
  in
  let pause _ =
    if not (Atomic.exchange entered true) then Semaphore.Binary.acquire resume
  in
  let start () =
    let worker =
      Thread.create (fun () -> observe ~f:pause (fun () -> run draw_integer)) ()
    in
    worker, wait_for (fun () -> Atomic.get entered)
  in
  let worker, ready = observe_all_threads ~f:record start in
  Gc.full_major ();
  Semaphore.Binary.release resume;
  Thread.join worker;
  check "worker reached callback" ready;
  let check_deliveries label =
    Alcotest.(check (list string))
      label
      [ "case"; "summary" ]
      (List.rev (Atomic.get delivered))
  in
  check_deliveries "queued records survive removal";
  observe ~f:ignore (fun () -> run draw_integer);
  check_deliveries "no delivery after removal"
;;

let check_delivery all_records count (property, local_records) =
  let belongs = function
    | Test_case case -> case.property = property
    | Info summary -> summary.property = property
  in
  let expected = List.init count (fun _ -> "case") @ [ "summary" ] in
  Alcotest.(check (list string)) property expected (List.map record_kind local_records);
  check "local ownership" (List.for_all belongs local_records);
  let global = List.filter (fun (_, record) -> belongs record) all_records in
  check "same records in order" (List.map snd global = local_records);
  match List.sort_uniq Int.compare (List.map fst global) with
  | [ thread ] -> thread
  | _ -> Alcotest.fail "expected a single producer for each property"
;;

let test_cross_domain_delivery () =
  let workers = 5
  and test_cases = 10 in
  let registered = Atomic.make 0 in
  let spawn index =
    (Domain.spawn [@alert "-do_not_spawn_domains-unsafe_multidomain"]) (fun () ->
      let database_key = Printf.sprintf "worker-%d" index in
      let records =
        collect_observations (fun () ->
          Atomic.incr registered;
          if not (wait_for (fun () -> Atomic.get registered = workers))
          then failwith "observer timeout";
          run ~settings:{ (settings ()) with test_cases } ~database_key draw_integer)
      in
      database_key, records)
  in
  let local, global =
    collect_all_threads (fun () -> List.init workers spawn |> List.map Domain.join)
  in
  Alcotest.(check int)
    "all observations"
    (workers * (test_cases + 1))
    (List.length global);
  let producers =
    List.map (check_delivery global test_cases) local |> List.sort_uniq Int.compare
  in
  Alcotest.(check int) "distinct producers" workers (List.length producers)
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

let test_filter_attempts () =
  let attempts = ref 0 in
  let reject _ =
    incr attempts;
    false
  in
  let cases =
    rejected_cases (fun tc -> ignore (draw_silent tc (filter reject always_one) : int))
  in
  Alcotest.(check int)
    "three attempts per rejected case"
    (3 * List.length cases)
    !attempts;
  List.iter
    (fun case -> check "no synthetic assumption" (case.metadata.predicates = []))
    cases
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

let check_assumptions case rejection expected =
  check "case outcome" (case.status = if Option.is_some rejection then Gave_up else Passed);
  if Option.is_some rejection
  then
    Alcotest.(check string) "reason" "failed to satisfy an assumption" case.status_reason;
  Alcotest.(check (option string))
    "failed assumption"
    rejection
    case.metadata.status_reason_location;
  let sorted = List.sort compare in
  check "counts by call site" (sorted case.metadata.predicates = sorted expected)
;;

let test_engine_rejection_after_rejected_rule () =
  let rule_site = ref "" in
  let step tc first =
    if !first
    then (
      first := false;
      rule_site := location (__LINE__ + 1);
      assume tc false;
      assert false)
  in
  let rules = [ Stateful.Rule.create ~name:"retry" ~step () ] in
  let draw_site = ref "" in
  let cases =
    rejected_cases (fun tc ->
      Stateful.run_internal ~init:(ref true) ~rules ~invariants:[] ~step_count:1 tc;
      let pool = Internal.new_pool tc in
      draw_site := location (__LINE__ + 1);
      ignore (Internal.pool_generate tc ~pool ~consume:false : int))
  in
  let counts = assumption_counts !rule_site ~satisfied:0 ~unsatisfied:1 in
  List.iter (fun case -> check_assumptions case (Some !draw_site) counts) cases
;;

let test_rejection_without_backtrace () =
  let recording = Printexc.backtrace_status () in
  let cases =
    Fun.protect
      ~finally:(fun () -> Printexc.record_backtrace recording)
      (fun () ->
         Printexc.record_backtrace false;
         rejected_cases (fun _ -> raise Assume_rejected))
  in
  List.iter (fun case -> check_assumptions case (Some "<unknown>") []) cases
;;

let test_per_case_assumption_counts () =
  let first_site = ref ""
  and second_site = ref "" in
  let body tc =
    let number = draw ~label:"number" tc (integers ~min_value:0 ~max_value:2 ()) in
    for attempt = 1 to 3 do
      first_site := location (__LINE__ + 1);
      assume tc (attempt < 3 || number <> 0)
    done;
    second_site := location (__LINE__ + 1);
    assume tc (number <> 1);
    note tc "passed"
  in
  let settings = { (settings ()) with test_cases = 3 } in
  let cases = cases_only (observe_run ~settings body) in
  let at number =
    List.find (fun case -> case.arguments = [ "number", Int number ]) cases
  in
  let first = assumption_counts !first_site
  and second = assumption_counts !second_site in
  check_assumptions (at 0) (Some !first_site) (first ~satisfied:2 ~unsatisfied:1);
  let passed_first = first ~satisfied:3 ~unsatisfied:0 in
  check_assumptions
    (at 1)
    (Some !second_site)
    (passed_first @ second ~satisfied:0 ~unsatisfied:1);
  check_assumptions (at 2) None (passed_first @ second ~satisfied:1 ~unsatisfied:0)
;;

let failing_property tc =
  note tc "first";
  let number = draw ~loc:draw_location ~label:"number" tc small_integer in
  note tc ("noted " ^ string_of_int number);
  if number >= 10 then raise Exit
;;

let observe_failing_run
      ?(phases = [ Settings.Generate; Shrink ])
      ?(property = failing_property)
      ()
  =
  let settings = { (settings ()) with test_cases = 20; observability_phases = phases } in
  let records =
    collect_observations (fun () ->
      Alcotest.check_raises "failure" Exit (fun () ->
        run ~settings ~database_key:"fails" property))
  in
  let attempt = function
    | Test_case case -> case
    | Info _ -> Alcotest.fail "extra summary"
  in
  match List.rev records with
  | Info summary :: Test_case final :: attempts ->
    final, summary, List.map attempt attempts
  | _ -> Alcotest.fail "missing minimal failure"
;;

let test_filtered_phase_timings () =
  let final, summary, attempts = observe_failing_run ~phases:[] () in
  check "only final case" (attempts = [] && final.metadata.phase = None);
  check "failed" (final.status = Failed);
  Alcotest.(check string) "origin" "minimal failing test case" final.how_generated;
  check_draws final [ "number" ];
  check_argument final "number" (Int 10);
  let summary_contains = contains summary.content in
  check "generate" (summary_contains "during generate phase");
  check "shrink" (summary_contains "during shrink phase");
  check "no draw breakdown" (not (summary_contains "in data generation"))
;;

let fail_on_nonzero tc =
  let first = draw ~loc:draw_location ~label:"first" tc (integers ()) in
  ignore (draw ~loc:draw_location ~label:"second" tc (integers ()) : int);
  if first <> 0 then raise Exit
;;

let test_minimal_failure () =
  let final, _, attempts = observe_failing_run ~property:fail_on_nonzero () in
  check "failed" (final.status = Failed && final.metadata.phase = None);
  check_draws final [ "first"; "second" ];
  check_argument final "first" (Int 1);
  check_argument final "second" (Int 0);
  Alcotest.(check string)
    "minimal example"
    "first @ example.ml:7 = 1\nsecond @ example.ml:7 = 0"
    final.representation;
  let traceback = Option.get final.metadata.traceback in
  check "exception in traceback" (contains traceback "Exit");
  check "failing function in traceback" (contains traceback "fail_on_nonzero");
  let failures = List.rev attempts |> List.filter (fun case -> case.status = Failed) in
  check_draws (List.hd failures) [ "first"; "second" ]
;;

let test_notes_during_shrinking () =
  let final, _, attempts = observe_failing_run () in
  List.iter
    (fun case ->
       if case.status <> Gave_up
       then (
         let number =
           match case.arguments with
           | [ ("number", Int number) ] -> string_of_int number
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
  let failures = List.filter (fun case -> case.status = Failed) attempts in
  check "failing search attempts" (failures <> []);
  List.iter
    (fun (case : Observation.test_case) ->
       check "property" (case.property = "fails");
       check "no extra features" (case.features = [] && case.coverage = None);
       check "exception" (contains case.status_reason "Exit");
       let blob = Option.get case.metadata.reproduction_blob in
       let replayed = ref None in
       let replay tc =
         let number = draw tc small_integer in
         replayed := Some number;
         if number >= 10 then raise Exit
       in
       Alcotest.check_raises "reproduced failure" Exit (fun () ->
         run_hegel_test ~settings:(settings ()) ~failure_blobs:[ blob ] replay);
       check_argument case "number" (Int (Option.get !replayed)))
    (final :: failures)
;;

let test_generation_and_shrink_timings () =
  let _, summary, attempts = observe_failing_run () in
  let breakdowns =
    String.split_on_char '\n' summary.content
    |> List.filter (fun line -> contains line "in data generation")
  in
  Alcotest.(check int) "generate and shrink breakdowns" 2 (List.length breakdowns);
  check
    "shrink observed"
    (List.exists (fun case -> case.metadata.phase = Some Shrink) attempts);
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
    check "minimal arguments" (case.arguments = [ "number", Int 10 ]);
    check "minimal notes" (case.metadata.notes = [ "first"; "noted 10" ]);
    check "last accepted arguments" (case.arguments = final.arguments);
    check "last accepted notes" (case.metadata.notes = final.metadata.notes)
  | None -> Alcotest.fail "no accepted shrink"
;;

module Machine = struct
  type state = (string * int) list ref

  let amount = integers ~min_value:1 ~max_value:5 ()

  let increment tc steps =
    let value = draw ~loc:draw_location ~label:"amount" tc amount in
    steps := ("increment", value) :: !steps
  ;;

  let decrement tc steps =
    let value = draw_silent_named ~name:"amount" tc amount in
    steps := ("decrement", value) :: !steps
  ;;

  let rules =
    [ Stateful.Rule.create ~name:"increment" ~step:increment ()
    ; Stateful.Rule.create ~name:"decrement" ~step:decrement ()
    ]
  ;;

  let limits _ steps = assert (List.length !steps <= 5)
  let invariants = [ Stateful.Invariant.create ~name:"limits" ~inv:limits () ]
end

let observe_state_machine () =
  let settings = { (settings ()) with test_cases = 20; verbosity = Verbose } in
  let histories = ref [] in
  let body tc =
    let steps = ref [] in
    Stateful.run tc (module Machine) ~init:steps ~step_count:5;
    histories := List.rev !steps :: !histories
  in
  let cases = ref [] in
  let output =
    Test_helpers.with_captured_stderr (fun () ->
      cases := cases_only (observe_run ~settings body))
  in
  let passed = List.filter (fun case -> case.status = Passed) !cases in
  Alcotest.(check int) "all cases observed" settings.test_cases (List.length passed);
  List.combine passed (List.rev !histories), output
;;

let check_step case index (rule, amount) =
  let key = if index = 0 then "amount" else "amount_" ^ string_of_int (index + 1) in
  check_argument case key (Int amount);
  let heading = Printf.sprintf "Step %d: %s" (index + 1) rule in
  if rule = "increment"
  then Printf.sprintf "%s\n  amount @ example.ml:7 = %d" heading amount
  else heading
;;

let test_stateful_representation () =
  let cases, output = observe_state_machine () in
  List.iter
    (fun (case, steps) ->
       Alcotest.(check int)
         "one argument per step"
         (List.length steps)
         (List.length case.arguments);
       let expected = List.mapi (check_step case) steps |> String.concat "\n" in
       Alcotest.(check string)
         "only visible draws are printed"
         expected
         case.representation;
       check "verbose output" (contains output case.representation))
    cases
;;

let test_rule_and_invariant_timings () =
  let cases, _ = observe_state_machine () in
  let rules steps = List.map fst steps |> List.sort_uniq String.compare in
  check
    "both rules in one case"
    (List.exists (fun (_, steps) -> List.length (rules steps) = 2) cases);
  let timings rule = [ "generate:rule:" ^ rule; "execute:rule:" ^ rule ] in
  List.iter
    (fun (case, steps) ->
       let expected =
         [ "execute:invariant:limits"; "execute:test"; "overall:gc" ]
         @ List.concat_map timings (rules steps)
       in
       check_keys "timings for executed rules" expected case.timing)
    cases
;;

let test_initial_invariant_failure () =
  let module Failing_machine = struct
    include Machine

    let invariants =
      [ Stateful.Invariant.create ~name:"initial" ~inv:(fun _ _ -> raise Exit) () ]
    ;;
  end
  in
  let records =
    collect_observations (fun () ->
      Alcotest.check_raises "initial invariant" Exit (fun () ->
        run (fun tc -> Stateful.run tc (module Failing_machine) ~init:(ref []))))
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
  let to_pairs table = List.of_seq (Hashtbl.to_seq table) in
  let custom_table =
    make_hash_tables
      ~of_pairs:(fun pairs -> Hashtbl.of_seq (List.to_seq pairs))
      ~sexp_of_t:(fun key value table ->
        let open Sexplib0.Sexp_conv in
        sexp_of_list (sexp_of_pair key value) (to_pairs table))
      ~min_size:1
      ~max_size:1
  in
  let pair = List [ Int 1; Bool true ] in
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
          (List [ Int 1; Int 1 ]) )
    ; "tuple argument", test_argument_encoding (tuples2 always_one always_true) pair
    ; ( "table argument"
      , test_argument_encoding
          (hash_tables ~min_size:1 ~max_size:1 always_one always_true ())
          (Object [ "1", Bool true ]) )
    ; ( "list elements without an encoder use their printer"
      , test_argument_encoding
          (lists ~min_size:1 ~max_size:1 letter ())
          (List [ String "a" ]) )
    ; ( "tuple components without encoders use their printers"
      , test_argument_encoding (tuples2 letter letter) (List [ String "a"; String "a" ]) )
    ; ( "triple argument"
      , test_argument_encoding
          (tuples3 always_one letter always_true)
          (List [ Int 1; String "a"; Bool true ]) )
    ; ( "triple of printed components"
      , test_argument_encoding
          (tuples3 letter letter letter)
          (List [ String "a"; String "a"; String "a" ]) )
    ; ( "quadruple argument"
      , test_argument_encoding
          (tuples4 letter letter letter always_one)
          (List [ String "a"; String "a"; String "a"; Int 1 ]) )
    ; ( "quadruple of printed components"
      , test_argument_encoding
          (tuples4 letter letter letter letter)
          (List [ String "a"; String "a"; String "a"; String "a" ]) )
    ; ( "association list argument"
      , test_argument_encoding
          (assoc_lists ~min_size:1 ~max_size:1 letter always_one ())
          (List [ List [ String "a"; Int 1 ] ]) )
    ; ( "association list of printed pairs"
      , test_argument_encoding
          (assoc_lists ~min_size:1 ~max_size:1 letter letter ())
          (List [ List [ String "a"; String "a" ] ]) )
    ; ( "string-keyed table argument"
      , test_argument_encoding
          (hash_tables ~min_size:1 ~max_size:1 letter always_one ())
          (Object [ "a", Int 1 ]) )
    ; ( "custom table defaults to its printer"
      , test_argument_encoding
          (custom_table always_one always_true ())
          (List [ List [ String "1"; String "true" ] ]) )
    ; ( "custom table with to_pairs preserves typed values"
      , test_argument_encoding
          (custom_table ~to_pairs always_one always_true ())
          (Object [ "1", Bool true ]) )
    ; "one_of argument", test_argument_encoding (one_of [ always_one ]) (Int 1)
    ; ( "one_of of printed branches"
      , test_argument_encoding (one_of [ letter ]) (String "a") )
    ; ( "positive infinity"
      , test_argument_encoding
          (floats ~min_value:infinity ~max_value:infinity ~allow_infinity:true ())
          (String "inf") )
    ; ( "negative infinity"
      , test_argument_encoding
          (floats ~min_value:neg_infinity ~max_value:neg_infinity ~allow_infinity:true ())
          (String "-inf") )
    ; ( "float argument"
      , test_argument_encoding (floats ~min_value:1.5 ~max_value:1.5 ()) (Float 1.5) )
    ; ( "zone argument"
      , test_argument_encoding (Temporal.zones ~names:[ "UTC" ] ()) (String "UTC") )
    ; ( "text argument uses the custom printer"
      , test_argument_encoding custom_text (String "custom") )
    ; ( "nonfinite floats are strings"
      , test_argument_encoding
          (with_printer
             Sexplib0.Sexp_conv.(sexp_of_list sexp_of_float)
             (just [ nan; infinity; neg_infinity ]))
          (List [ String "NAN"; String "INF"; String "-INF" ]) )
    ; "optional arguments are null or the value", test_optional_argument
    ; "NaN arguments are strings", test_nan_argument
    ; "any typed tuple component gives the tuple an encoder", test_tuple_encoder_positions
    ; ( "optional values without an encoder use their printer"
      , test_optional_fallback_argument )
    ; "composite draws record only the outer value", test_composite_argument
    ; "nested functions keep their draw names", test_nested_function_name
    ; "only invalid UTF-8 bytes are escaped", test_invalid_utf8_argument
    ; "events and targets appear in features", test_events_and_targets
    ; "process metadata and statistics", test_process_metadata
    ; "draws and notes keep their order", test_draw_and_note_order
    ; "debug output prints each note once", test_debug_note_output
    ; "draw time excludes garbage collection", check_gc_excluded_from_draw_time
    ; "GC on a state machine worker counts once", test_worker_gc
    ; "GC inside a finalizer counts once", test_gc_inside_finalizer
    ; "GC timing recovers after a finalizer raises", test_gc_after_raising_finalizer
    ; "nested silent draws record the outer value", test_nested_silent_draws
    ; "observed draws print the same representation", test_observed_representation_matches
    ; "mixed tuples print each component once", test_mixed_printer_calls
    ; "table keys are printed once", test_table_key_printer_calls
    ; "printer exceptions propagate", test_printer_exception_propagates
    ; "silent printer only runs when observed", test_silent_draw_printer_calls
    ; "nested observers are removed on exit", test_nested_observer_cleanup
    ; "one observer raising leaves others active", test_observer_exception_isolation
    ; "no draw timings without draws", test_case_without_draws
    ; "removal preserves pending callbacks", test_removal_during_delivery
    ; "domains receive their own observations", test_cross_domain_delivery
    ; "local observers ignore other threads", test_thread_local_delivery
    ; "filters retry three times per case", test_filter_attempts
    ; ( "filter rejection points to the draw"
      , test_filter_rejection_location (fun _ -> always_one) )
    ; ( "nested filter rejection points to the draw"
      , test_filter_rejection_location (fun _ -> filter (fun _ -> true) always_one) )
    ; ( "mapped sample rejection points to the draw"
      , test_filter_rejection_location (fun _ -> map Fun.id (sampled_from [ 0; 1; 2 ])) )
    ; ( "consuming pool rejection points to the draw"
      , test_filter_rejection_location consuming_pool_draw )
    ; "assume inside map reports its own location", test_assume_in_map
    ; "engine rejection after a rejected rule", test_engine_rejection_after_rejected_rule
    ; "rejection without a backtrace", test_rejection_without_backtrace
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
