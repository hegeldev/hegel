open Hegel

let scrub output =
  Expect_scrub.scrub_report output
  |> Re.replace_string (Re.Perl.compile_pat "[0-9]+[.][0-9]+ seconds") ~by:"TIME seconds"
  |> Re.replace_string
       (Re.Perl.compile_pat "Typical runtimes: [^\n]+")
       ~by:"Typical runtimes: TIME"
;;

let int_gen = integers ~min_value:0 ~max_value:100 ()

let run ~show_statistics body =
  let settings =
    { (Hegel.Settings.create ~test_cases:5 ~seed:0 ()) with
      database = Settings.Disabled
    ; show_statistics
    }
  in
  Hegel.run_hegel_test ~settings body
;;

let record_events tc =
  let v = draw_silent tc int_gen in
  event tc ~label:"always";
  if v >= 50 then event tc ~label:"big draw";
  event_value tc ~label:"obs" ~value:1.0;
  event_value tc ~label:"obs" ~value:3.0
;;

let%expect_test "no statistics block when show_statistics is off (the default)" =
  run ~show_statistics:false record_events;
  print_string (scrub [%expect.output]);
  [%expect {| |}]
;;

let%expect_test "statistics aggregate events and numeric observations" =
  run ~show_statistics:true record_events;
  print_string (scrub [%expect.output]);
  [%expect
    {|
    Statistics (over 5 test cases):
      * always: 100.0% of test cases
      * big draw: 60.0% of test cases
      * obs: count 10, min 1, median 2, mean 2.00, p90 3, max 3
      - during generate phase (TIME seconds):
        - Typical runtimes: TIME
        - 5 passing, 0 failing, and 0 invalid test cases

      - Stopped because settings.test_cases=5
    |}]
;;

let%expect_test "statistics with no events recorded point at event/event_value" =
  run ~show_statistics:true (fun tc -> ignore (draw_silent tc int_gen : int));
  print_string (scrub [%expect.output]);
  [%expect
    {|
    Statistics (over 5 test cases): no events were recorded; record them with tc.event(..) or tc.event_value(..)
      - during generate phase (TIME seconds):
        - Typical runtimes: TIME
        - 5 passing, 0 failing, and 0 invalid test cases

      - Stopped because settings.test_cases=5
    |}]
;;

let%expect_test "shrink replays are excluded from event statistics" =
  (try
     run ~show_statistics:true (fun tc ->
       let v = draw_silent tc int_gen in
       event_value tc ~label:"v" ~value:(float_of_int v);
       assert (v < 50))
   with
   | _ -> ());
  print_string (scrub [%expect.output]);
  [%expect
    {|
    Statistics (over 2 test cases):
      * v: count 2, min 0, median 39.5, mean 39.50, p90 79, max 79
      - during generate phase (TIME seconds):
        - Typical runtimes: TIME
        - 1 passing, 1 failing, and 0 invalid test cases
        - Found 1 distinct error in this phase

      - during shrink phase (TIME seconds):
        - Typical runtimes: TIME
        - 20 passing, 13 failing, and 18 invalid test cases
        - Tried 51 shrinks of which 10 were successful

      - Stopped because nothing left to do
    --- Failure --------------------------------------------------------------------
    Exception: File "ppx/test/expect_tests/test_statistics.ml", line LINE, characters C1-C2: Assertion failed
    rerun with: ~failure_blobs:[ "<BLOB>" ]
    |}]
;;
