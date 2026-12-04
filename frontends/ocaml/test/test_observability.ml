open Hegel
module Json = Yojson.Basic
module Fields = Json.Util

let settings () =
  { (Settings.create ~test_cases:2 ~seed:42 ()) with
    database = Disabled
  ; verbosity = Quiet
  }
;;

let run ?on_observation body =
  run_hegel_test ~settings:(settings ()) ~database_key:"observed" ?on_observation body
;;

let int_gen = integers ~min_value:1 ~max_value:1000 ()
let draw_value tc = ignore (draw ~label:"x" tc int_gen : int)

let check_json label expected actual =
  Alcotest.(check string) label (Json.to_string expected) (Json.to_string actual)
;;

let records_and_overrides () =
  let rows = ref [] in
  let send line = rows := Json.from_string line :: !rows in
  run ~on_observation:send (fun tc ->
    let n = draw ~label:"x" tc int_gen in
    event tc ~label:"cache hit";
    event_value tc ~label:"depth" ~value:1.;
    event_value tc ~label:"depth" ~value:3.;
    note tc (string_of_int n));
  let cases, info =
    List.partition
      (fun r -> Fields.member "type" r = `String "test_case")
      (List.rev !rows)
  in
  Alcotest.(check int) "two cases" 2 (List.length cases);
  let report = Fields.to_string (Fields.member "content" (List.hd info)) in
  Alcotest.(check bool)
    "final event value counted per case"
    true
    (Test_helpers.contains_substring report "100.00%, depth: 3.0");
  List.iter
    (fun row ->
       let field name = Fields.member name row in
       check_json "property" (`String "observed") (field "property");
       let features = field "features" in
       check_json "flag event" (`String "") (Fields.member "cache hit" features);
       check_json "last event value" (`Float 3.) (Fields.member "depth" features);
       let notes = Fields.member "notes" (field "metadata") in
       check_json
         "draw agrees with the test body"
         (List.hd (Fields.to_list notes))
         (Fields.member "x" (field "arguments"));
       check_json
         "argv"
         (`List (Array.to_list (Array.map (fun s -> `String s) Sys.argv)))
         (Fields.member "sys.argv" (field "metadata")))
    cases;
  rows := [];
  let body tc =
    Observability.set_data tc ~arguments:"{\"custom\":17}";
    Observability.set_metadata
      tc
      "{\"sys.argv\":[\"alternate\",\"\"],\"representation\":\"custom\"}";
    draw_value tc
  in
  run ~on_observation:send body;
  let first = List.hd (List.rev !rows) in
  check_json
    "custom arguments"
    (`Assoc [ "custom", `Int 17 ])
    (Fields.member "arguments" first);
  check_json "coverage" `Null (Fields.member "coverage" first);
  check_json "representation" (`String "custom") (Fields.member "representation" first);
  run body
;;

let top_level_draw_times () =
  let rows = ref [] in
  let on_observation line =
    let row = Json.from_string line in
    if Fields.member "type" row = `String "test_case" then rows := row :: !rows
  in
  let delayed =
    composite (fun tc ->
      Unix.sleepf 0.005;
      draw ~label:"inside" tc int_gen)
  in
  let interrupted = composite (fun _ -> raise Exit) in
  run ~on_observation (fun tc ->
    (try ignore (draw_silent_named ~name:"interrupted" tc interrupted : int) with
     | Exit -> ());
    ignore (draw_silent tc int_gen : int);
    for _ = 1 to 2 do
      ignore (draw_silent_named ~name:"twice" tc delayed : int)
    done);
  Alcotest.(check int) "observed cases" 2 (List.length !rows);
  List.iter
    (fun row ->
       let timing = Fields.member "timing" row in
       Alcotest.(check (list string))
         "only outer draws, including the interrupted draw"
         [ "execute:test"
         ; "generate:interrupted"
         ; "generate:twice"
         ; "generate:unlabeled_1"
         ]
         (List.sort String.compare (Fields.keys timing));
       Alcotest.(check bool)
         "both calls contribute their generator time"
         true
         (Fields.to_number (Fields.member "generate:twice" timing) >= 0.010);
       check_json
         "silent draws stay out of arguments"
         (`Assoc [])
         (Fields.member "arguments" row))
    !rows
;;

exception Observer_failed

let exception_cleanup () =
  let seen = ref 0 in
  (match
     run
       ~on_observation:(fun _ ->
         incr seen;
         raise Observer_failed)
       draw_value
   with
   | () -> Alcotest.fail "callback exception lost"
   | exception Observer_failed -> ());
  Alcotest.(check int) "no callback after exception" 1 !seen;
  run draw_value
;;

exception Property_failed

let blob_replay () =
  let observe failure_blobs =
    let rows = ref [] in
    let on_observation line = rows := Json.from_string line :: !rows in
    let body tc =
      draw_value tc;
      raise Property_failed
    in
    (match run_hegel_test ~settings:(settings ()) ~failure_blobs ~on_observation body with
     | exception Property_failed -> ()
     | () -> Alcotest.fail "expected property failure");
    List.rev !rows
  in
  let blob =
    List.find_map
      (fun row ->
         Fields.to_string_option
           (Fields.member "reproduction_blob" (Fields.member "metadata" row)))
      (List.filter
         (fun row -> Fields.member "type" row = `String "test_case")
         (observe []))
    |> Option.get
  in
  Alcotest.(check int)
    "replays are not observed by default"
    0
    (List.length
       (List.filter
          (fun row -> Fields.member "type" row = `String "test_case")
          (observe [ blob ])))
;;

let listener_scopes () =
  let ids = Hashtbl.create 4 in
  let local = ref 0 in
  let count ~thread_id line =
    if Fields.member "type" (Json.from_string line) = `String "test_case"
    then
      Hashtbl.replace
        ids
        thread_id
        (1 + Option.value ~default:0 (Hashtbl.find_opt ids thread_id))
  in
  Observability.with_listener ~all_threads:true ~on_observation:count (fun drain ->
    Observability.with_listener
      ~on_observation:(fun ~thread_id:_ _ -> incr local)
      (fun _ ->
         run draw_value;
         let t = Thread.create (fun () -> run draw_value) () in
         Thread.join t);
    drain ();
    Alcotest.(check int) "two emitting threads" 2 (Hashtbl.length ids));
  Alcotest.(check int) "only this thread's cases and summary" 3 !local;
  Hashtbl.iter (fun _ n -> Alcotest.(check int) "cases per thread" 2 n) ids;
  run draw_value;
  Alcotest.(check int) "listener removed" 3 !local
;;

let child () =
  run
    ~on_observation:(fun line ->
      let row = Json.from_string line in
      if Fields.member "type" row = `String "test_case"
      then (
        let argv = Fields.member "sys.argv" (Fields.member "metadata" row) in
        check_json
          "invalid argument bytes"
          (`List [ `String "bad\xef\xbf\xbd"; `String "" ])
          argv))
    (fun _ -> ())
;;

let argv_bytes () =
  let exe = Sys.executable_name in
  let env = Array.append (Unix.environment ()) [| "HEGEL_TEST_OBSERVATION_CHILD=1" |] in
  let pid =
    Unix.create_process_env exe [| "bad\xff"; "" |] env Unix.stdin Unix.stdout Unix.stderr
  in
  Alcotest.(check bool) "child succeeded" true (snd (Unix.waitpid [] pid) = Unix.WEXITED 0)
;;

let tests =
  [ Alcotest.test_case "records and overrides" `Quick records_and_overrides
  ; Alcotest.test_case "top-level draw times" `Quick top_level_draw_times
  ; Alcotest.test_case "callback exception" `Quick exception_cleanup
  ; Alcotest.test_case "blob replay" `Quick blob_replay
  ; Alcotest.test_case "listener scopes" `Quick listener_scopes
  ; Alcotest.test_case "argument encoding" `Quick argv_bytes
  ]
;;
