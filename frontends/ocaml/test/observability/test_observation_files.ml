open Hegel
open Hegel.Observation

let fields encode entries =
  `Assoc (List.map (fun (key, value) -> key, encode value) entries)
;;

let string value = `String value
let strings values = `List (List.map string values)

let optional encode = function
  | Some value -> encode value
  | None -> `Null
;;

let rec argument = function
  | String value -> string value
  | Int value -> `Int value
  | Bool value -> `Bool value
  | List values -> `List (List.map argument values)
  | _ -> Alcotest.fail "unexpected argument in mixed run"
;;

let predicate counts =
  `Assoc [ "satisfied", `Int counts.satisfied; "unsatisfied", `Int counts.unsatisfied ]
;;

let shrink_fields = function
  | None -> []
  | Some (shrink : shrink) ->
    let verdict = optional (fun value -> `Bool value) in
    let kind =
      match shrink.kind with
      | Full -> "full"
      | Probe -> "probe"
    in
    [ ( "shrink"
      , `Assoc
          [ "pass", string shrink.pass
          ; "sweep", string shrink.sweep
          ; "invocation", `Int shrink.invocation
          ; "candidate", `Int shrink.candidate
          ; "kind", string kind
          ; "accepted", verdict shrink.accepted
          ; "misaligned", verdict shrink.misaligned
          ] )
    ]
;;

let metadata_fields (metadata : metadata) =
  let phase phase = string (Settings.phase_to_string phase) in
  if
    metadata.backend <> []
    || metadata.choice_nodes <> None
    || metadata.choice_spans <> None
  then Alcotest.fail "unexpected backend or choices in mixed run";
  `Assoc
    ([ "traceback", optional string metadata.traceback
     ; "reproduction_blob", optional string metadata.reproduction_blob
     ; "notes", strings metadata.notes
     ; "predicates", fields predicate metadata.predicates
     ; "backend", `Assoc []
     ; "sys.argv", strings metadata.sys_argv
     ; "os.getpid()", `Int metadata.os_getpid
     ; "imported_at", `Float metadata.imported_at
     ; "data_status", `Int metadata.data_status
     ; "phase", optional phase metadata.phase
     ; "interesting_origin", optional string metadata.interesting_origin
     ; "status_reason_location", optional string metadata.status_reason_location
     ; "choice_nodes", `Null
     ; "choice_spans", `Null
     ]
     @ shrink_fields metadata.shrink)
;;

let case_fields case =
  let status =
    match case.status with
    | Passed -> "passed"
    | Failed -> "failed"
    | Gave_up -> "gave_up"
  in
  let feature = function
    | None -> string ""
    | Some score -> `Float score
  in
  if case.coverage <> None then Alcotest.fail "unexpected coverage in mixed run";
  `Assoc
    [ "type", string "test_case"
    ; "property", string case.property
    ; "run_start", `Float case.run_start
    ; "status", string status
    ; "status_reason", string case.status_reason
    ; "representation", string case.representation
    ; "arguments", fields argument case.arguments
    ; "how_generated", string case.how_generated
    ; "features", fields feature case.features
    ; "coverage", `Null
    ; "timing", fields (fun seconds -> `Float seconds) case.timing
    ; "metadata", metadata_fields case.metadata
    ]
;;

let summary_fields summary =
  `Assoc
    [ "type", string "info"
    ; "title", string summary.title
    ; "content", string summary.content
    ; "property", string summary.property
    ; "run_start", `Float summary.run_start
    ]
;;

let saved_records directory suffix =
  Sys.readdir directory
  |> Array.to_list
  |> List.filter (String.ends_with ~suffix)
  |> List.sort String.compare
  |> List.concat_map (fun name ->
    In_channel.with_open_bin (Filename.concat directory name) In_channel.input_lines)
  |> List.map Yojson.Safe.from_string
;;

let check_file directory suffix expected =
  let actual = saved_records directory suffix in
  Alcotest.(check int) suffix (List.length expected) (List.length actual);
  let json =
    Alcotest.testable
      (fun formatter json -> Yojson.Safe.pretty_print formatter json)
      Yojson.Safe.equal
  in
  List.iter2 (Alcotest.check json suffix) expected actual
;;

let check_saved_records directory records =
  let cases, summaries =
    List.partition_map
      (function
        | Test_case case -> Either.Left (case_fields case)
        | Info summary -> Either.Right (summary_fields summary))
      records
  in
  Alcotest.(check int) "one summary per run" 2 (List.length summaries);
  check_file directory "_testcases.jsonl" cases;
  check_file directory "_info.jsonl" summaries
;;
