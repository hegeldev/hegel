open Hegel

type tree =
  | Leaf of int
  | Fork of tree * tree

let rec sexp_of_tree = function
  | Leaf n -> Sexplib0.Sexp.Atom (string_of_int n)
  | Fork (left, right) -> Sexplib0.Sexp.List [ sexp_of_tree left; sexp_of_tree right ]
;;

let trees =
  let branch = booleans () in
  let values = integers ~min_value:0 ~max_value:99 () in
  let rec generate tc depth =
    if depth = 0 || not (draw_silent tc branch)
    then Leaf (draw_silent tc values)
    else (
      let left = generate tc (depth - 1) in
      Fork (left, generate tc (depth - 1)))
  in
  with_printer sexp_of_tree (composite (fun tc -> generate tc 5))
;;

let rec mirror = function
  | Leaf _ as leaf -> leaf
  | Fork (left, right) -> Fork (mirror right, mirror left)
;;

let rec leaves = function
  | Leaf n -> [ n ]
  | Fork (left, right) -> leaves left @ leaves right
;;

let%hegel_test mirror_reverses_leaves tc =
  let tree = draw tc trees in
  let values = leaves tree in
  event_value tc ~label:"leaves" ~value:(float_of_int (List.length values));
  assert (leaves (mirror tree) = List.rev values)
[@@settings Settings.create ~test_cases:10 ()]
;;

let%hegel_test at_most_two_leaves tc =
  let tree = draw tc trees in
  let count = List.length (leaves tree) in
  event_value tc ~label:"leaves" ~value:(float_of_int count);
  assert (count <= 2)
(* Start from generation on each run so the shrinking is visible. *)
[@@settings { (Settings.create ~test_cases:10 ()) with database = Disabled }]
;;

let () =
  let fail = ref false in
  Arg.parse
    [ "--fail", Arg.Set fail, "Run the false leaf-count property to demonstrate shrinking"
    ]
    (fun arg -> raise (Arg.Bad ("Unexpected argument: " ^ arg)))
    "binary_tree [--fail]";
  if !fail then at_most_two_leaves () else mirror_reverses_leaves ()
;;
