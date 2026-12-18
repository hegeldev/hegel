(** Tests for the [@@deriving hegel_generator] PPX.

    These tests exercise the PPX-generated code for:
    - Record types (product types)
    - Variant types (sum types)
    - Type aliases
    - Single-field records
    - Nested derived types
    - Variants with tuple arguments
    - quickcheck-convention naming ([hegel_generator] for [t],
      [hegel_generator_foo] otherwise; [M.t] fields resolve to
      [M.hegel_generator])
    - [char] fields (resolved from [Hegel.Derive], like every primitive)
    - [@hegel.generator] overrides on any type occurrence
    - [@hegel.do_not_generate] on variant constructors
    - always-printable derived generators: the deriver also derives
      [sexp_of_<t>] via ppx_sexp_conv's expander. [[@sexp.opaque]] hides
      fields from both the printer and observations
    - [~portable], which draws the same values as the plain derivation *)

open! Core
open Hegel

(** A record with two primitive fields. *)
type point =
  { x : int
  ; y : int
  }
[@@deriving hegel_generator]

(** A record with three different-typed fields. *)
type person =
  { name : string
  ; age : int
  ; active : bool
  }
[@@deriving hegel_generator]

(** A variant with no-arg constructors. *)
type color =
  | Red
  | Green
  | Blue
[@@deriving hegel_generator]

(** A variant with arguments. *)
type shape =
  | Circle of float
  | Rectangle of int * int
  | Point
[@@deriving hegel_generator]

(** A type alias to int. *)
type score = int [@@deriving hegel_generator]

(** A single-field record. *)
type wrapper = { value : int } [@@deriving hegel_generator]

(** A type with an option field. *)
type maybe_int = { data : int option } [@@deriving hegel_generator]

(** A nested derived type: record containing another derived record. *)
type line_segment =
  { start_pt : point
  ; end_pt : point
  }
[@@deriving hegel_generator]

(** A variant with a tuple argument. *)
type pair_or_single =
  | Pair of int * int
  | Single of int
[@@deriving hegel_generator]

type measured =
  | Dimensions of
      { width : int
      ; height : int
      }
  | Unmeasured
[@@deriving hegel_generator]

(** A type alias to bool. *)
type flag = bool [@@deriving hegel_generator]

(** A type alias to float. *)
type temperature = float [@@deriving hegel_generator]

(** A type alias to string. *)
type label = string [@@deriving hegel_generator]

(** A type with a list field. *)
type int_list_wrapper = { items : int list } [@@deriving hegel_generator]

(** A record with an int field, used to check that derived ints span the full
    native-int range (regression for the old ±2³⁰−1 clamp). *)
type full_range = { n : int } [@@deriving hegel_generator]

type char_and_float =
  { a : char
  ; b : float
  }
[@@deriving hegel_generator]

(** Deriving in a module signature. *)
module Signature_deriving : sig
  type t [@@deriving hegel_generator]
  type named [@@deriving hegel_generator]
end = struct
  type t = { value : int } [@@deriving hegel_generator]
  type named = Named of string [@@deriving hegel_generator]
end

let (_ : (Signature_deriving.t, Hegel.printable) Hegel.generator) =
  Signature_deriving.hegel_generator
;;

let (_ : (Signature_deriving.named, Hegel.printable) Hegel.generator) =
  Signature_deriving.hegel_generator_named
;;

(** A module whose main type is [t]: derives a value named plain
    [hegel_generator] (no [_t] suffix), following the quickcheck convention. *)
module Temperature_reading = struct
  type t = { celsius : float } [@@deriving hegel_generator]
end

(** A record with a qualified [M.t] field: the deriver resolves it to
    [Temperature_reading.hegel_generator]. *)
type weather =
  { reading : Temperature_reading.t
  ; humidity : int
  }
[@@deriving hegel_generator]

(** A record with [Temporal] fields: each value module carries the
    [hegel_generator] and [sexp_of_t] the deriver looks for. *)
type appointment =
  { on : Temporal.Date.t
  ; starts : Temporal.Time.t
  ; booked : Temporal.Instant.t
  ; meeting : Temporal.Zoned_datetime.t
  ; offset : Temporal.Offset.t
  ; length : Temporal.Duration.t
  ; repeats : Temporal.Span.t
  ; reminder : Temporal.Datetime.t
  }
[@@deriving hegel_generator]

(** A record-field override: limit an int to [[3, 5]] by swapping in a custom
    generator (the quickcheck idiom for range-limiting a field). *)
type ranked =
  { name : string
  ; level : (int[@hegel.generator integers ~min_value:3 ~max_value:5 ()])
  }
[@@deriving hegel_generator]

(** A constructor-argument override *)
type aged =
  | Age of (int[@hegel.generator integers ~min_value:18 ~max_value:99 ()])
  | Unknown
[@@deriving hegel_generator]

(** A type with no generator anywhere in scope (and none derivable: it holds a
    function). Excluded constructors must not require one. *)
type ungeneratable = { thunk : unit -> unit }

(** An all-nullary variant with an excluded constructor: the generator samples
    only from the remaining constructors. *)
type compass =
  | North
  | South
  | Broken [@hegel.do_not_generate]
[@@deriving hegel_generator]

(** A data-carrying variant with an excluded constructor whose argument type has
    no generator. [[@hegel.do_not_generate]] implies opaque printing for the
    excluded arguments (the deriver wraps them in [[@sexp.opaque]] before
    invoking ppx_sexp_conv's expander). *)
type task_result =
  | Finished of int
  | Blocked of ungeneratable [@hegel.do_not_generate]
  | Cancelled
[@@deriving hegel_generator]

type printed_point =
  { px : int
  ; py : int
  }
[@@deriving hegel_generator]

type with_opaque =
  { id : int
  ; handle :
      (ungeneratable
      [@sexp.opaque] [@hegel.generator composite (fun _ -> { thunk = Fun.id })])
  }
[@@deriving hegel_generator]

(** Test: derived [int] fields use the same full default range as [integers ()],
    not the old 30-bit clamp. The engine over-weights boundary values
    (empirically ~36% of unbounded draws exceed 2³⁰−1 in magnitude), so 200
    cases see one with near-certainty. *)
let test_int_full_range_e2e () =
  let clamp = 1073741823 in
  let saw_beyond_clamp = ref false in
  Hegel.run_hegel_test
    ~settings:(Hegel.Settings.create ~test_cases:200 ~seed:0 ())
    (fun tc ->
       let r = Hegel.draw_silent tc hegel_generator_full_range in
       if r.n > clamp || r.n < -clamp then saw_beyond_clamp := true);
  assert !saw_beyond_clamp
;;

(** Test: derived temperature (type alias to float) generates floats. *)
let%hegel_test test_temperature_e2e tc =
  let f : temperature = Hegel.draw_silent tc hegel_generator_temperature in
  assert (Float.is_finite f)
[@@settings Hegel.Settings.create ~test_cases:20 ~seed:0 ()]
;;

(** Test: derived color generator covers all constructors. *)
let test_color_e2e () =
  let saw_red = ref false in
  let saw_green = ref false in
  let saw_blue = ref false in
  Hegel.run_hegel_test
    ~settings:(Hegel.Settings.create ~test_cases:50 ~seed:0 ())
    (fun tc ->
       match Hegel.draw_silent tc hegel_generator_color with
       | Red -> saw_red := true
       | Green -> saw_green := true
       | Blue -> saw_blue := true);
  assert !saw_red;
  assert !saw_green;
  assert !saw_blue
;;

(** Test: derived shape generator covers all constructors. *)
let test_shape_e2e () =
  let saw_circle = ref false in
  let saw_rectangle = ref false in
  let saw_point = ref false in
  Hegel.run_hegel_test
    ~settings:(Hegel.Settings.create ~test_cases:50 ~seed:0 ())
    (fun tc ->
       match Hegel.draw_silent tc hegel_generator_shape with
       | Circle f ->
         assert (Float.is_finite f);
         saw_circle := true
       | Rectangle (w, h) ->
         ignore (w, h);
         saw_rectangle := true
       | Point -> saw_point := true);
  assert !saw_circle;
  assert !saw_rectangle;
  assert !saw_point
;;

(** Test: derived maybe_int (option field) generates both Some and None. *)
let test_maybe_int_e2e () =
  let saw_some = ref false in
  let saw_none = ref false in
  Hegel.run_hegel_test
    ~settings:(Hegel.Settings.create ~test_cases:50 ~seed:0 ())
    (fun tc ->
       match (Hegel.draw_silent tc hegel_generator_maybe_int).data with
       | Some _ -> saw_some := true
       | None -> saw_none := true);
  assert !saw_some;
  assert !saw_none
;;

(** Test: derived measured (inline-record constructor, [Pcstr_record]) covers
    both constructors and draws the inline fields. *)
let test_inline_record_e2e () =
  let saw_dimensions = ref false in
  let saw_unmeasured = ref false in
  Hegel.run_hegel_test
    ~settings:(Hegel.Settings.create ~test_cases:50 ~seed:0 ())
    (fun tc ->
       match Hegel.draw_silent tc hegel_generator_measured with
       | Dimensions { width; height } ->
         ignore ((width, height) : int * int);
         saw_dimensions := true
       | Unmeasured -> saw_unmeasured := true);
  assert !saw_dimensions;
  assert !saw_unmeasured
;;

(** Test: derived flag covers both true and false. *)
let test_flag_e2e () =
  let saw_true = ref false in
  let saw_false = ref false in
  Hegel.run_hegel_test
    ~settings:(Hegel.Settings.create ~test_cases:50 ~seed:0 ())
    (fun tc ->
       let b : flag = Hegel.draw_silent tc hegel_generator_flag in
       if b then saw_true := true else saw_false := true);
  assert !saw_true;
  assert !saw_false
;;

(** Test: [Temporal] value types derive, and print as their text. *)
let%hegel_test test_temporal_fields_e2e tc =
  let a = Hegel.draw tc hegel_generator_appointment in
  let printed =
    Sexp.to_string ((Hegel.Generators.printer hegel_generator_appointment) a)
  in
  List.iter
    [ Temporal.Date.to_string a.on
    ; Temporal.Time.to_string a.starts
    ; Temporal.Instant.to_string a.booked
    ; Temporal.Offset.to_string a.offset
    ; Temporal.Duration.to_string a.length
    ; Temporal.Datetime.to_string a.reminder
    ]
    ~f:(fun text -> assert (String.is_substring printed ~substring:text));
  List.iter
    [ Temporal.Zoned_datetime.sexp_of_t a.meeting; Temporal.Span.sexp_of_t a.repeats ]
    ~f:(fun sexp -> assert (String.is_substring printed ~substring:(Sexp.to_string sexp)))
[@@settings Hegel.Settings.create ~test_cases:20 ~seed:0 ()]
;;

(** Test: a [@hegel.generator] field override pins the field to the custom
    generator's distribution — every draw lands in [[3, 5]] *)
let test_field_override_range_e2e () =
  Hegel.run_hegel_test ~settings:(Hegel.Settings.create ~test_cases:200 ()) (fun tc ->
    let r = Hegel.draw_silent tc hegel_generator_ranked in
    assert (r.level >= 3 && r.level <= 5))
;;

(** Test: a [@hegel.generator] override on a constructor argument. *)
let test_constructor_arg_override_e2e () =
  let saw_age = ref false in
  Hegel.run_hegel_test
    ~settings:(Hegel.Settings.create ~test_cases:100 ~seed:0 ())
    (fun tc ->
       match Hegel.draw_silent tc hegel_generator_aged with
       | Age n ->
         assert (n >= 18 && n <= 99);
         saw_age := true
       | Unknown -> ());
  assert !saw_age
;;

(** Test: [@hegel.do_not_generate] on an all-nullary variant — the excluded
    constructor never appears, the others still do. *)
let test_do_not_generate_nullary_e2e () =
  let saw_north = ref false in
  let saw_south = ref false in
  Hegel.run_hegel_test
    ~settings:(Hegel.Settings.create ~test_cases:50 ~seed:0 ())
    (fun tc ->
       match Hegel.draw_silent tc hegel_generator_compass with
       | North -> saw_north := true
       | South -> saw_south := true
       | Broken -> failwith "Broken is marked [@hegel.do_not_generate]");
  assert !saw_north;
  assert !saw_south
;;

(** Test: [@hegel.do_not_generate] on a data-carrying constructor whose argument
    type has no generator — the type still derives (the deriver never references
    [hegel_generator_ungeneratable]) and the constructor never appears. *)
let test_do_not_generate_data_e2e () =
  let saw_finished = ref false in
  let saw_cancelled = ref false in
  Hegel.run_hegel_test
    ~settings:(Hegel.Settings.create ~test_cases:50 ~seed:0 ())
    (fun tc ->
       match Hegel.draw_silent tc hegel_generator_task_result with
       | Finished _ -> saw_finished := true
       | Blocked _ -> failwith "Blocked is marked [@hegel.do_not_generate]"
       | Cancelled -> saw_cancelled := true);
  assert !saw_finished;
  assert !saw_cancelled;
  let blocked_sexp = Sexp.to_string (sexp_of_task_result (Blocked { thunk = Fun.id })) in
  assert (String.is_substring blocked_sexp ~substring:"opaque")
;;

(* The same types derived twice. The type names are the same, so the labels are
   the same, and one seed gives the same draws. *)
module Plain_derived = struct
  type leaf = { a : int } [@@deriving hegel_generator]

  type record =
    { xs : int list
    ; o : string option
    ; l : leaf
    }
  [@@deriving hegel_generator]

  type enum =
    | E1
    | E2
  [@@deriving hegel_generator]

  type variant =
    | V1 of float
    | V2 of int * char
    | V3 of { w : bool }
  [@@deriving hegel_generator]

  type alias = int * bool [@@deriving hegel_generator]
end

module Portable_derived = struct
  type leaf = { a : int } [@@deriving hegel_generator ~portable]

  type record =
    { xs : int list
    ; o : string option
    ; l : leaf
    }
  [@@deriving hegel_generator ~portable]

  type enum =
    | E1
    | E2
  [@@deriving hegel_generator ~portable]

  type variant =
    | V1 of float
    | V2 of int * char
    | V3 of { w : bool }
  [@@deriving hegel_generator ~portable]

  type alias = int * bool [@@deriving hegel_generator ~portable]
end

(** Test: [~portable] draws the same values as the plain derivation. *)
let test_portable_matches_plain_e2e () =
  let collect gen =
    let seen = ref [] in
    Hegel.run_hegel_test
      ~settings:(Hegel.Settings.create ~test_cases:30 ~seed:0 ())
      (fun tc ->
         seen
         := Sexp.to_string ((Hegel.Generators.printer gen) (Hegel.draw_silent tc gen))
            :: !seen);
    List.rev !seen
  in
  let same name plain portable =
    Alcotest.(check (list string)) name (collect plain) (collect portable)
  in
  same
    "record"
    Plain_derived.hegel_generator_record
    Portable_derived.hegel_generator_record;
  same "enum" Plain_derived.hegel_generator_enum Portable_derived.hegel_generator_enum;
  same
    "variant"
    Plain_derived.hegel_generator_variant
    Portable_derived.hegel_generator_variant;
  same "alias" Plain_derived.hegel_generator_alias Portable_derived.hegel_generator_alias
;;

(** Test: bare deriving yields a printable generator *)
let%hegel_test test_printer_e2e tc =
  let p = Hegel.draw tc hegel_generator_printed_point in
  ignore ((p.px, p.py) : int * int);
  Alcotest.(check string)
    "derived printer matches the derived sexp converter"
    (Sexp.to_string (sexp_of_printed_point p))
    (Sexp.to_string ((Hegel.Generators.printer hegel_generator_printed_point) p))
[@@settings Hegel.Settings.create ~test_cases:20 ~seed:0 ()]
;;

(** Test: an [[@sexp.opaque]] field prints as the opaque placeholder while
    [[@hegel.generator]] supplies its values. *)
let%hegel_test test_opaque_field_e2e tc =
  let w = Hegel.draw tc hegel_generator_with_opaque in
  ignore (w.id : int);
  w.handle.thunk ();
  let rendered =
    Sexp.to_string ((Hegel.Generators.printer hegel_generator_with_opaque) w)
  in
  assert (String.is_substring rendered ~substring:"opaque")
[@@settings Hegel.Settings.create ~test_cases:20 ~seed:0 ()]
;;

let observe_draw generator =
  let cases = ref [] in
  let collect = function
    | Observation.Test_case case -> cases := case :: !cases
    | Info _ -> ()
  in
  let settings = Settings.create ~test_cases:1 ~seed:0 () in
  let loc = { Stdlib.Lexing.dummy_pos with pos_fname = "example.ml"; pos_lnum = 7 } in
  let value = ref None in
  observe ~f:collect (fun () ->
    run_hegel_test ~settings (fun tc ->
      value := Some (draw ~loc ~label:"record" tc generator)));
  match !value, !cases with
  | Some value, [ { arguments = [ ("record", argument) ]; representation; _ } ] ->
    let sexp =
      String.chop_prefix_exn representation ~prefix:"record @ example.ml:7 = "
      |> Sexp.of_string
    in
    Alcotest.(check string)
      "unchanged representation"
      (Sexp.to_string (Generators.printer generator value))
      (Sexp.to_string sexp);
    value, argument
  | _ -> Alcotest.fail "expected one record argument"
;;

let test_record_observation () =
  let point, argument = observe_draw hegel_generator_point in
  match argument with
  | Object [ ("x", Int x); ("y", Int y) ] ->
    Alcotest.(check (pair int int)) "coordinates" (point.x, point.y) (x, y)
  | _ -> Alcotest.fail "expected a point with integer coordinates"
;;

let test_nested_record_observation () =
  let record, argument = observe_draw Portable_derived.hegel_generator_record in
  let open Observation in
  let expected =
    Object
      [ "l", Object [ "a", Int record.l.a ]
      ; ( "o"
        , match record.o with
          | None -> Null
          | Some s -> String s )
      ; "xs", List (List.map record.xs ~f:(fun n -> Int n))
      ]
  in
  assert (Poly.equal argument expected)
;;

type credentials =
  { active : bool
  ; level : (int[@hegel.generator just 42])
  ; secret : (int[@sexp.opaque])
  }
[@@deriving hegel_generator ~portable]

let test_override_observation () =
  let value, argument = observe_draw hegel_generator_credentials in
  match argument with
  | Object
      [ ("active", Bool active); ("level", Int level); ("secret", String "<opaque>") ] ->
    assert (Bool.equal value.active active);
    Alcotest.(check int) "custom generator" value.level level
  | _ -> Alcotest.fail "expected the secret to remain opaque"
;;

type account =
  { name : (string[@hegel.generator just "alice"])
  ; password : string [@sexp_drop_if fun _ -> true]
  }
[@@deriving hegel_generator]

let test_omitted_field () =
  match snd (observe_draw hegel_generator_account) with
  | List [ List [ String "name"; String "alice" ] ] -> ()
  | _ -> Alcotest.fail "expected the printer to omit the password"
;;

module Custom = struct
  type t = int

  let sexp_of_t = sexp_of_int
  let hegel_generator = just 7
end

type measurements =
  { first : (int option[@hegel.generator just (Some 1)])
  ; second : (float * bool[@hegel.generator just (1.5, false)])
  ; third : Custom.t
  }
[@@deriving hegel_generator]

let test_composite_fields () =
  match snd (observe_draw hegel_generator_measurements) with
  | Object
      [ ("first", Int 1)
      ; ("second", List [ Float 1.5; Bool false ])
      ; ("third", String "7")
      ] -> ()
  | _ -> Alcotest.fail "expected typed components and the custom field printer"
;;

let () =
  Alcotest.run
    "hegel-ppx-derive"
    [ ( "ppx_derive"
      , [ Alcotest.test_case "derived int full range" `Quick test_int_full_range_e2e
        ; Alcotest.test_case "derived color covers all" `Quick test_color_e2e
        ; Alcotest.test_case "derived shape covers all" `Quick test_shape_e2e
        ; Alcotest.test_case "derived maybe_int (option)" `Quick test_maybe_int_e2e
        ; Alcotest.test_case "derived flag (bool alias)" `Quick test_flag_e2e
        ; Alcotest.test_case
            "derived temperature (float alias)"
            `Quick
            test_temperature_e2e
        ; Alcotest.test_case
            "derived measured (inline record)"
            `Quick
            test_inline_record_e2e
        ; Alcotest.test_case "temporal fields" `Quick test_temporal_fields_e2e
        ; Alcotest.test_case "field override range" `Quick test_field_override_range_e2e
        ; Alcotest.test_case
            "constructor arg override"
            `Quick
            test_constructor_arg_override_e2e
        ; Alcotest.test_case
            "do_not_generate (nullary)"
            `Quick
            test_do_not_generate_nullary_e2e
        ; Alcotest.test_case "do_not_generate (data)" `Quick test_do_not_generate_data_e2e
        ; Alcotest.test_case "record observation" `Quick test_record_observation
        ; Alcotest.test_case
            "nested portable record"
            `Quick
            test_nested_record_observation
        ; Alcotest.test_case
            "field override and opaque data"
            `Quick
            test_override_observation
        ; Alcotest.test_case "omitted record field" `Quick test_omitted_field
        ; Alcotest.test_case "composite fields" `Quick test_composite_fields
        ; Alcotest.test_case "default printer" `Quick test_printer_e2e
        ; Alcotest.test_case "opaque field escape hatch" `Quick test_opaque_field_e2e
        ; Alcotest.test_case
            "portable matches plain"
            `Quick
            test_portable_matches_plain_e2e
        ] )
    ]
;;
