# OCaml generator printing

Two generators can draw the same value and print it differently. Capture
the selected printer at each draw, then use its output for both the failure
report and the observation.

## 1. Choose a printer for each draw

### Use the inner generator's printer in `flat_map`

Today [`flat_map`](../frontends/ocaml/lib/generators/generators_core.ml.in)
discards the inner generator's printer. Even a list of integers becomes
unprintable if `flat_map` chooses its length.

The input only selects the inner generator, so the result should inherit
the inner generator's printability `'q` regardless of the input's `'p`.

```ocaml
val flat_map
  :  ('a -> ('b, 'q) generator)
  -> ('a, 'p) generator
  -> ('b, 'q) generator
```

Here `sampled_from` has no printer. Only the list needs one.

```ocaml
let draw_numbers tc =
  let numbers =
    flat_map
      (fun n -> lists (integers ()) ~min_size:n ~max_size:n ())
      (sampled_from [ 2; 4; 8 ])
  in
  draw tc numbers
```

Draw the length silently, call the function once, and draw from the list
generator it returns. If the function returns `just n` instead, `draw`
fails to type-check. Supply a printer or use `draw_silent`.

Tests that annotate the list generator as `unprintable` must change the
annotation to `printable` or let the compiler infer it. An observed
`draw_silent` now records the list in place of `"<opaque>"` and still
omits the draw line.

The signatures omit OxCaml modes. Provide portable and nonportable
versions with the same mode requirements as the corresponding combinators.

### Use a type annotation as a fallback in `let%hegel_test`

`map` can change the type. Supply a printer for the result or use
`draw_silent`.

```ocaml
let keys = map Key.of_int (integers ()) |> with_printer Key.sexp_of_t
```

With `Core` and `Hegel` open, a test can use `ppx_sexp_conv` to print
the result of `Int.of_string`.

```ocaml
let number =
  draw tc (map Int.of_string (just "42") |> with_printer [%sexp_of: int])
```

The proposed [`ppx_hegel_test`](../frontends/ocaml/ppx/ppx_hegel_test.ml)
extension would let the test specify just the result type.

```ocaml
let (number : int) = draw tc (map Int.of_string (just "42"))
```

The PPX runs before type inference, so it needs the explicit `int`.
It passes `number` as the draw label and supplies the built-in integer
renderer as a fallback. The generator's own printer takes precedence,
including when it redacts the value. Unannotated draws and `draw_silent`
stay unchanged.

Both forms display `42`. The S-expression printer records the JSON string
`"42"`. The built-in renderer records the number `42`, just as it does
for the [`level` field](../frontends/ocaml/ppx/test/test_ppx_derive.ml#L533)
whose generator is `just 42`.

## 2. Share one representation across output formats

Combinators currently build separate S-expression and Yojson trees for
observed draws. When output is needed, have built-in and derived generators
produce one private `Value.t`. Render it as an S-expression, OCaml code,
or JSON. The public `Observation.value` type and JSONL schema stay the same.

| Drawn value | S-expression | OCaml expression | JSON argument |
|---|---|---|---|
| A point | `((x 1) (y 2))` | `{ x = 1; y = 2 }` | `{"x":1,"y":2}` |
| A string | `42` | `"42"` | `"42"` |
| A pair | `(42 true)` | `(42, true)` | `[42,true]` |
| An optional integer | `(42)` | `Some 42` | `42` |
| An absent value | `()` | `None` | `null` |

### Public API

Use `with_string_printer` for literal text, including OCaml expressions
and diagnostics such as durations in milliseconds.

```ocaml
val with_string_printer
  :  ('a -> string)
  -> ('a, 'p) generator
  -> ('a, printable) generator

val ocaml_printer : ('a, printable) generator -> 'a -> string
```

```ocaml
type point = { x : int; y : int }

let point_generator =
  map (fun (x, y) -> { x; y }) (tuples2 (integers ()) (integers ()))
  |> with_string_printer (fun p ->
    Printf.sprintf "{ x = %d; y = %d }" p.x p.y)
```

Callers never construct `Value.t`. The last printer attached to a generator
wins.

### Display format and printer precedence

The per-test setting `print_format` defaults to `Sexp`. To display built-in
and derived values in OCaml syntax, set it to `Ocaml`.

```ocaml
let settings = { (Settings.create ()) with print_format = Ocaml }
```

| Printer source | `Sexp` display | `Ocaml` display | JSON argument |
|---|---|---|---|
| Built-in or derived | Existing printer conventions | OCaml syntax where supported | Existing typed encoding |
| `with_printer` | User S-expression | User S-expression | Atoms become strings and lists become arrays |
| `with_string_printer` | Verbatim text | Verbatim text | String containing the text |
| Unprintable silent draw | No draw line | No draw line | `"<opaque>"` |

With `Printf.sprintf "%dms"` as the element printer, a list displays as
`(3ms 5ms)` under `Sexp` and `[3ms; 5ms]` under `Ocaml`. Both encode as
`["3ms","5ms"]`. A list printer bypasses the element printers.

`print_format` controls failure reports, verbose output, stateful traces,
function applications, and the observation's `representation`. It leaves
`arguments`, generation, and shrinking unchanged.

The standalone accessors ignore the setting. `Generators.printer` returns
an S-expression and wraps verbatim text in one atom. `ocaml_printer`
returns the `Ocaml` rendering. Both receive a value without its draw history.

- For `one_of`, use the first branch before any draw and the last selected
  branch afterwards. Reports and observations must use the branch selected
  for each draw.
- For `flat_map`, the value alone cannot identify the inner generator.
  Return `<opaque>` unless the caller attached a result printer.

Quote strings and characters and respect OCaml precedence so users can
paste values into regression tests. Functions, opaque values, and custom
output may prevent a draw from compiling. Hegel displays verbatim text
without parsing, evaluating, quoting, or parenthesizing it.

### Capture the selected printer during generation

These branches both draw `255`.

```ocaml
let decimal = integers ~min_value:255 ~max_value:255 ()
let hex = with_printer (fun n -> Sexplib0.Sexp.Atom (Printf.sprintf "0x%x" n)) decimal
let items = lists (one_of [ decimal; hex ]) ~min_size:4 ~max_size:4 ()
```

If only the last draw selects `hex`, the report should show
`(255 255 255 0xff)` and the JSON argument should be `[255,255,255,"0xff"]`.
Today [`one_of`](../frontends/ocaml/lib/generators/generators_combinators.ml.in)
remembers only the last index, so it prints `(0xff 0xff 0xff 0xff)` and
encodes all four entries as strings.

The [generator-driven approach](frontend-consistency-design.md#6-printing)
on `origin/DRMacIver/consistency-ocaml` at `d286c27dc` passes the engine
printer to the branch `one_of` selects. Lists print each element as they
draw it. The engine discards the text if it rejects the draw.

Capture each element's representation at that same point. Build cheap
nodes such as `Value.Int` immediately. Defer user printers until the outer
draw succeeds because discarding text cannot undo side effects or exceptions.

Reuse the branch's `Printer.doc` layout rules for built-in OCaml output.
Groups and break points let the engine wrap long lists. The `atomic` flag
tells a constructor when to add parentheses, as in `Some (-3)`.
Keep `with_string_printer` literal. A public document API and regions
that can be filled after a draw are separate work.

### Internal representation

Tuples and lists both encode as JSON arrays. `Value.t` distinguishes them
so the OCaml printer can choose the right delimiters.

```ocaml
module Value : sig
  type t =
    | Unit
    | Bool of bool
    | Int of int
    | Float of float
    | Char of char
    | String of string
    | Option of t option
    | List of t list
    | Array of t array
    | Tuple of t list
    | Record of (string * t) list
    | Constructor of string * t list
    | Table of (t * t) list
    | Sexp of Sexplib0.Sexp.t
    | Verbatim of string
    | Opaque

  val to_sexp : t -> Sexplib0.Sexp.t
  val to_ocaml : t -> string
  val to_json : t -> Yojson.Safe.t
end
```

`Sexp` and `Verbatim` preserve custom formatting inside larger values.

- `Sexp` stores the tree from `with_printer`. Converting it to `String`
  and `List` nodes could turn `(x 1)` into `["x"; "1"]` in OCaml mode.
  Reusing the tree preserves temporal printers' raw atoms and avoids a
  copy in `to_sexp`.
- `Verbatim "42"` displays as `42` in both modes. `String "42"` displays
  as `"42"` in OCaml mode. Both encode as JSON strings. `Int 42` encodes
  as a number.
- `Value.Opaque` carries no data, so renderers cannot recover redacted fields.

### Building a representation

`repr` renders a supplied value. Structural generators also capture the
choices they make during a draw.

```ocaml
type pending =
  | Ready of Value.t
  | Later of (unit -> Value.t)

type 'a capture =
  | From_value
  | Structural of (test_case -> 'a * pending)

type ('a, 'p) generator =
  | Opaque : 'a core -> ('a, unprintable) generator
  | Printable :
      { core : 'a core
      ; repr : 'a -> Value.t
      ; capture : 'a capture
      }
      -> ('a, printable) generator
  | Dependent :
      { core : 'a core
      ; draw_inner : test_case -> 'a * pending
      }
      -> ('a, 'p) generator

let core_of : type a p. (a, p) generator -> a core = function
  | Opaque core | Printable { core; _ } | Dependent { core; _ } -> core

let repr : type a. (a, printable) generator -> a -> Value.t = function
  | Printable { repr; _ } -> repr
  | Dependent _ -> fun _ -> Value.Opaque

let with_printer sexp_of gen =
  Printable
    { core = core_of gen
    ; repr = (fun x -> Value.Sexp (sexp_of x))
    ; capture = From_value
    }

let with_string_printer show gen =
  Printable
    { core = core_of gen
    ; repr = (fun x -> Value.Verbatim (show x))
    ; capture = From_value
    }

let printer gen x = Value.to_sexp (repr gen x)
let ocaml_printer gen x = Value.to_ocaml (repr gen x)
```

`flat_map` uses `Dependent` because the input determines the inner
generator. `draw_inner` captures its result even for nested `flat_map`
calls. A result printer attached with `with_printer` bypasses inner printing.

`From_value` skips child capture and defers the printer until the draw
succeeds. Built-in leaves can return `Ready (Value.Int n)` directly after
`Internal.generate_integer`.

`Structural` draws and captures in one pass. Share choice, span, and retry
logic with the ordinary draw path so each value is drawn once.

| Generator | What the parent keeps |
|---|---|
| `one_of` | The selected branch's pending result for this occurrence. |
| `flat_map` | The selected inner generator's result. |
| Lists, tuples, options, derived records | Each child's result in element or field order. Finish each child once when assembling the parent. |
| `filter`, unique lists, tables | Only accepted results. Compare original values or keys for uniqueness. Discard pending work on retry or exception. |
| `map`, `just`, `sampled_from`, user composites | Use the result printer or the annotation fallback. With neither, use `Value.Opaque`. Suppress inner output. |

The [deriver](../frontends/ocaml/ppx/ppx_hegel_generator.ml) captures each
field as it draws it and evaluates each generator override once. For
`{ x = 1; y = 2 }` it builds
`Value.Record [ "x", Value.Int 1; "y", Value.Int 2 ]`. Skip capture for
omitted or redacted fields. Fall back to the derived `sexp_of` only when
a field lacks a printer. An explicit `Value.Opaque` stays opaque.

Continue to emit `sexp_of_t` and keep constructors private behind abstract
helpers in `Ppx_internal`. Preserve the JSON fallback for variants and
custom record shapes. Never infer a type from an atom such as `"42"`.

### Rendering a draw

Before drawing, the runner checks whether it needs display text or an
observation argument. An observed silent draw needs only the argument.
Nested values contribute to their parent without creating separate draw
lines or observation entries.

```ocaml
let finish = function Ready value -> value | Later build -> build ()

let draw_captured : type a p. test_case -> (a, p) generator -> a * pending =
  fun tc gen ->
  match gen with
  | Opaque core -> do_draw core tc, Ready Value.Opaque
  | Dependent { draw_inner; _ } -> draw_inner tc
  | Printable { capture = Structural draw; _ } -> draw tc
  | Printable { core; repr; capture = From_value } ->
    let x = do_draw core tc in
    x, Later (fun () -> repr x)

let draw_for_output tc gen ~display ~observe ~emit ~record_argument =
  if not (display || observe) then do_draw (core_of gen) tc
  else (
    let x, pending = draw_captured tc gen in
    let value = finish pending in
    if display then emit value;
    if observe then record_argument (Value.to_json value);
    x)
```

The sketch omits naming, timing, and exception handling. Preserve function
draw names on both paths. Stop the generation timer after `draw_captured`,
then call `finish` once inside the printer exception handler. This counts
capture time toward generation and excludes user printers, layout, and
JSON encoding.

- Follow Sexplib conventions. Encode records as lists of field pairs.
  Deriving `sexp_of` on `Value.t` would expose constructors such as `Int`.
- Share OCaml formatting rules between the string accessor and the engine's
  pretty printer so the engine can wrap lines without reparsing text.
- Encode records and tables as JSON objects. Preserve hash-table key rules,
  option encoding, non-finite float spellings, and invalid UTF-8 handling.
  Start with Yojson and benchmark writing directly to a buffer.

Discard the representation after rendering. Once all consumers use it,
remove the output GADT (`Sexp_only` and `Observed`) and the format
branches in combinators.

### Validation and performance

A prototype against `a57992302` ran the list example on OCaml 5.2.0 and
OxCaml 5.4.0+ox with seed 42. Of 50 lists, 40 used both branches.
The current renderer misprinted all 40. Per-element capture matched the
branch trace and JSON types for all 50. Rejecting every first attempt
produced 38 mixed lists in another 50 cases, again with no mismatches.
Choice nodes and spans matched the baseline in both runs. An observed
silent draw preserved the argument. A whole-list override skipped all
element printers. The prototype omitted the fast path for disabled output
and did not measure performance.

Compile the shipped examples and portable PPX overrides on both compilers.
Check that `draw` accepts a printable inner `flat_map` result and rejects
an unprintable one even when the input is printable. For both `number`
bindings, check the draw label, display text, and JSON types. Verify that
an annotation preserves an explicit printer. Without either, `draw` must
reject the mapped generator.

Compare failure snapshots, callback arguments, and JSONL for nested
records, redacted fields, silent draws, and mixed branch printers. Test
both custom printers on elements and whole containers under both formats.
Switching formats must preserve JSON arguments. Check that printers run
once per rendered value and that exceptions propagate. For `map`, check
that the printer receives the result. Compile sample OCaml expressions at their
expected types and compare the results with the originals. Include
negative numbers and nested constructors to catch missing parentheses.

Use the current typed record renderer as the baseline. Compared with the
earlier S-expression fallback, it cut isolated rendering time by about
12% to 14% for a point with two integers and 19% for a record with two
points and a boolean. It allocated 30 and 101 extra OCaml heap words,
respectively. End-to-end timing differences were smaller.

Repeat the paired benchmarks for an integer, a point, and the nested record.
Measure wall time and heap words per case with observability off, with a
callback, and with JSONL written to disk. GC counters exclude native
allocations and OxCaml local arenas. Time ordinary printing and observed
rendering separately. Include generator construction because a capture
field costs space even when unused. Before switching renderers, verify
that draws with observability off incur no extra allocations and that
record rendering retains its speedup.
