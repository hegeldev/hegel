open Hegel
open Hegel.Observation

let check message condition = Alcotest.(check bool) message true condition

let observe_choices () =
  let records = ref [] in
  let drawn_byte = ref 0 in
  let settings =
    { (Settings.create ~test_cases:1 ~seed:0 ()) with
      database = Disabled
    ; observability = Disabled
    }
  in
  observe
    ~f:(fun observation -> records := observation :: !records)
    (fun () ->
       run_hegel_test ~settings (fun tc ->
         ignore (draw tc (integers ~min_value:1 ~max_value:1 ()) : int);
         ignore (draw tc (booleans ()) : bool);
         ignore (draw tc (floats ~min_value:1.5 ~max_value:1.5 ()) : float);
         drawn_byte := Char.code (draw tc (binary ~min_size:1 ~max_size:1 ())).[0]));
  match List.rev !records with
  | [ Test_case case; Info _ ] -> case, !drawn_byte
  | _ -> Alcotest.fail "missing choices"
;;

let base64_of_byte byte =
  let alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/" in
  Printf.sprintf "%c%c==" alphabet.[byte lsr 2] alphabet.[(byte land 3) lsl 4]
;;

let check_choice_spans spans node_count =
  check "recorded spans" (spans <> []);
  List.iter
    (fun span ->
       check
         "span bounds"
         (0 <= span.start && span.start <= span.end_ && span.end_ <= node_count))
    spans
;;

let test_choice_metadata () =
  let case, drawn_byte = observe_choices () in
  let nodes = Option.get case.metadata.choice_nodes in
  check_choice_spans (Option.get case.metadata.choice_spans) (List.length nodes);
  check "unforced" (List.for_all (fun node -> not node.was_forced) nodes);
  match nodes with
  | [ { kind = "integer"; value = Int 1; constraints; _ }
    ; { kind = "boolean"; value = Bool boolean_value; _ }
    ; { kind = "float"; value = Float float_value; _ }
    ; { kind = "bytes"; value = List [ String "bytes"; String encoded_byte ]; _ }
    ] ->
    check "min" (List.assoc "min_value" constraints = Int 1);
    check "max" (List.assoc "max_value" constraints = Int 1);
    check "shrink target" (List.assoc "shrink_towards" constraints = Int 0);
    check "weights" (List.assoc "weights" constraints = Null);
    check
      "boolean"
      (List.assoc "draw_2" case.arguments = String (string_of_bool boolean_value));
    Alcotest.(check (float 0.)) "float" 1.5 float_value;
    Alcotest.(check string) "base64 byte" (base64_of_byte drawn_byte) encoded_byte
  | _ -> Alcotest.fail "unexpected choice sequence"
;;

let () =
  Unix.putenv "HEGEL_EXPERIMENTAL_OBSERVABILITY_CHOICES" "1";
  Alcotest.run
    "hegel-choices"
    [ ( "observations"
      , [ Alcotest.test_case
            "choice nodes and spans describe the draws"
            `Quick
            test_choice_metadata
        ] )
    ]
;;
