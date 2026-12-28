open! Core

let fault_control_env = "ANTITHESIS_FAULT_CONTROL"

let script =
  "#!/bin/sh\n\
   echo \"$1\" >> \"$(dirname \"$0\")/log\"\n\
   [ \"$1\" = \"$(cat \"$(dirname \"$0\")/rejected\")\" ] && exit 3\n\
   exit 0\n"
;;

(* Run [f] with [ANTITHESIS_FAULT_CONTROL] naming a script that appends its
   argument to a log and exits with status 3 when that argument is [rejecting],
   restoring the previous value afterwards. [f] gets a thunk reading the log. *)
let with_fault_control ~rejecting f =
  Test_helpers.with_tempdir ~prefix:"hegel-fault-control" ~f:(fun dir ->
    let program = Filename.concat dir "fault-control" in
    Out_channel.write_all program ~data:script;
    Core_unix.chmod program ~perm:0o755;
    Out_channel.write_all (Filename.concat dir "rejected") ~data:rejecting;
    Out_channel.write_all (Filename.concat dir "log") ~data:"";
    let prev = Sys.getenv fault_control_env in
    Core_unix.putenv ~key:fault_control_env ~data:program;
    Exn.protect
      ~finally:(fun () ->
        match prev with
        | Some v -> Core_unix.putenv ~key:fault_control_env ~data:v
        | None -> Test_helpers.unsetenv fault_control_env)
      ~f:(fun () -> f (fun () -> In_channel.read_all (Filename.concat dir "log"))))
;;

let run_once body =
  Hegel.run_hegel_test
    ~settings:
      { (Hegel.Settings.create ~test_cases:1 ()) with
        database = Hegel.Settings.Disabled
      ; derandomize = true
      }
    body
;;

let check_log log expected =
  let log = log () in
  Alcotest.(check bool)
    (Printf.sprintf "log %S ends with %S" log expected)
    true
    (String.is_suffix log ~suffix:expected)
;;

let expect_usage_error run expected =
  match run () with
  | () -> Alcotest.fail "expected Usage_error"
  | exception Hegel.Usage_error message ->
    Alcotest.(check bool)
      (Printf.sprintf "%S names the failing program" message)
      true
      (String.is_substring message ~substring:expected)
;;

let test_setup_complete_returns_outside_antithesis () = Hegel.Antithesis.setup_complete ()

let test_runs_between_a_pause_and_an_unpause () =
  with_fault_control ~rejecting:"none" (fun log ->
    run_once (fun tc ->
      let drawn =
        Hegel.Antithesis.with_faults_paused tc (fun tc ->
          check_log log "--pause\n";
          Hegel.draw tc (Hegel.integers ~min_value:7 ~max_value:7 ()))
      in
      Alcotest.(check int) "drawn" 7 drawn;
      check_log log "--pause\n--unpause\n"))
;;

let test_a_failing_pause_is_a_usage_error () =
  with_fault_control ~rejecting:"--pause" (fun log ->
    let ran = ref false in
    expect_usage_error
      (fun () ->
         run_once (fun tc ->
           Hegel.Antithesis.with_faults_paused tc (fun _ -> ran := true)))
      "fault-control --pause exited with status 3";
    Alcotest.(check bool) "callback not run" false !ran;
    Alcotest.(check string) "only the pause ran" "--pause\n" (log ()))
;;

let test_a_failing_unpause_is_a_usage_error () =
  with_fault_control ~rejecting:"--unpause" (fun _ ->
    expect_usage_error
      (fun () -> run_once (fun tc -> Hegel.Antithesis.with_faults_paused tc ignore))
      "fault-control --unpause exited with status 3")
;;

let test_the_callback_exception_wins_over_a_failing_unpause () =
  with_fault_control ~rejecting:"--unpause" (fun log ->
    (match
       run_once (fun tc ->
         Hegel.Antithesis.with_faults_paused tc (fun _ -> failwith "boom"))
     with
     | () -> Alcotest.fail "expected the callback's exception"
     | exception Failure message -> Alcotest.(check string) "exception" "boom" message);
    check_log log "--pause\n--unpause\n")
;;

let test_a_rejected_callback_still_unpauses () =
  with_fault_control ~rejecting:"none" (fun log ->
    let ran = ref 0 in
    run_once (fun tc ->
      Hegel.Antithesis.with_faults_paused tc (fun tc ->
        incr ran;
        ignore (Hegel.draw tc (Hegel.booleans ()) : bool);
        Hegel.assume tc (!ran > 1)));
    Alcotest.(check bool) "the first callback was rejected" true (!ran > 1);
    Alcotest.(check string)
      "every pause is unpaused"
      (String.concat (List.init !ran ~f:(fun _ -> "--pause\n--unpause\n")))
      (log ()))
;;

let test_a_failing_invariant_wins_over_a_failing_unpause () =
  let module S = Hegel.Stateful in
  with_fault_control ~rejecting:"--unpause" (fun log ->
    (match
       run_once (fun tc ->
         let module Machine = struct
           type state = unit

           let rules = [ S.Rule.create ~name:"step" ~step:(fun _ () -> ()) () ]

           let invariants =
             [ S.Invariant.create
                 ~name:"broken"
                 ~inv:(fun _ () -> failwith "invariant broken")
                 ~pause_faults:true
                 ()
             ]
           ;;
         end
         in
         S.run tc (module Machine) ~init:())
     with
     | () -> Alcotest.fail "expected the invariant's exception"
     | exception Failure message ->
       Alcotest.(check string) "exception" "invariant broken" message);
    check_log log "--pause\n--unpause\n")
;;

let test_a_failing_pause_fails_a_pausing_invariant () =
  let module S = Hegel.Stateful in
  with_fault_control ~rejecting:"--pause" (fun _ ->
    expect_usage_error
      (fun () ->
         run_once (fun tc ->
           let module Machine = struct
             type state = unit

             let rules = [ S.Rule.create ~name:"step" ~step:(fun _ () -> ()) () ]

             let invariants =
               [ S.Invariant.create
                   ~name:"holds"
                   ~inv:(fun _ () -> ())
                   ~pause_faults:true
                   ()
               ]
             ;;
           end
           in
           S.run tc (module Machine) ~init:()))
      "fault-control --pause exited with status 3")
;;

let tests =
  [ Alcotest.test_case
      "setup_complete returns outside Antithesis"
      `Quick
      test_setup_complete_returns_outside_antithesis
  ; Alcotest.test_case
      "with_faults_paused runs between a pause and an unpause"
      `Quick
      test_runs_between_a_pause_and_an_unpause
  ; Alcotest.test_case
      "a failing pause is a usage error"
      `Quick
      test_a_failing_pause_is_a_usage_error
  ; Alcotest.test_case
      "a failing unpause is a usage error"
      `Quick
      test_a_failing_unpause_is_a_usage_error
  ; Alcotest.test_case
      "the callback's exception wins over a failing unpause"
      `Quick
      test_the_callback_exception_wins_over_a_failing_unpause
  ; Alcotest.test_case
      "a rejected callback still unpauses"
      `Quick
      test_a_rejected_callback_still_unpauses
  ; Alcotest.test_case
      "a failing invariant wins over a failing unpause"
      `Quick
      test_a_failing_invariant_wins_over_a_failing_unpause
  ; Alcotest.test_case
      "a pausing invariant fails on a failing pause"
      `Quick
      test_a_failing_pause_fails_a_pausing_invariant
  ]
;;
