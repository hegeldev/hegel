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
         ignore (draw tc (integers ~min_value:max_int ~max_value:max_int ()) : int);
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

let check_integer_constraints constraints =
  let expected =
    [ "min_value", Int max_int
    ; "max_value", Int max_int
    ; "shrink_towards", Int 0
    ; "weights", Null
    ]
  in
  check "integer constraints" (List.sort compare constraints = List.sort compare expected)
;;

let test_choice_metadata () =
  let case, drawn_byte = observe_choices () in
  let nodes = Option.get case.metadata.choice_nodes in
  check_choice_spans (Option.get case.metadata.choice_spans) (List.length nodes);
  check "unforced" (List.for_all (fun node -> not node.was_forced) nodes);
  match nodes with
  | [ { kind = "integer"; value = Int integer; constraints; _ }
    ; { kind = "boolean"; value = Bool boolean_value; _ }
    ; { kind = "float"; value = Float float_value; _ }
    ; { kind = "bytes"; value = List [ String "bytes"; String encoded_byte ]; _ }
    ] ->
    Alcotest.(check int) "largest OCaml integer" max_int integer;
    check_integer_constraints constraints;
    check
      "integer argument"
      (List.assoc "draw_1" case.arguments = String (string_of_int integer));
    check
      "boolean"
      (List.assoc "draw_2" case.arguments = String (string_of_bool boolean_value));
    Alcotest.(check (float 0.)) "float" 1.5 float_value;
    check "float argument" (List.assoc "draw_3" case.arguments = String "1.5");
    let byte = String.make 1 (Char.chr drawn_byte) in
    let argument = if String.is_valid_utf_8 byte then byte else String.escaped byte in
    check "byte argument" (List.assoc "draw_4" case.arguments = String argument);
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
