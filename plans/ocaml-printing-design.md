# OCaml generator printing

When a generator selects a branch, use that branch's printer for the value
it draws. Capture the choice during generation and share one representation
between the failure report and observability.

## 1. Propagate the inner generator's printer through `flat_map`

Today [`flat_map`](../frontends/ocaml/lib/generators/generators_core.ml.in)
discards the inner generator's printer. Hegel can print a list of integers,
but choosing its length with `flat_map` makes it unprintable.

Return the inner generator's printability `'q`. The input's printability
`'p` is independent because the input only selects the next generator.
The signatures omit OxCaml modes. Provide portable and nonportable versions
with the same mode requirements as the corresponding combinators.

```ocaml
val flat_map
  :  ('a -> ('b, 'q) generator)
  -> ('a, 'p) generator
  -> ('b, 'q) generator
```

This lets a test draw the list directly, even if the length has no printer.

```ocaml
let draw_numbers tc =
  let numbers =
    flat_map
      (fun n -> lists (integers ()) ~min_size:n ~max_size:n ())
      (sampled_from [ 2; 4; 8 ])
  in
  draw tc numbers
```

Draw the length silently, call the function once, and use the resulting
list generator for both the draw and its representation. If the function
returns `just n` instead, `draw` rejects the result at compile time. The
caller must supply a printer or use `draw_silent`.

If a test explicitly annotates that list generator as `unprintable`, change
the annotation to `printable` or let the compiler infer it. An observed
`draw_silent` will now record the list where it previously recorded
`"<opaque>"`. It still produces no draw line.

`map` can change the type, so its input printer may be unable to print the
result. Attach a printer for the result or use `draw_silent`.

```ocaml
let keys = map Key.of_int (integers ()) |> with_printer Key.sexp_of_t
```

## 2. Share one representation across output formats

Combinators currently build S-expression and Yojson trees for observed
draws. To add OCaml syntax without duplicating formatting logic across
combinators, have each built-in or derived generator produce one private
`Value.t` when output is needed. Keep the public `Observation.value` type
and JSONL schema unchanged.

| Drawn value | S-expression | OCaml expression | JSON argument |
|---|---|---|---|
| A point | `((x 1) (y 2))` | `{ x = 1; y = 2 }` | `{"x":1,"y":2}` |
| A string | `42` | `"42"` | `"42"` |
| A pair | `(42 true)` | `(42, true)` | `[42,true]` |
| An optional integer | `(42)` | `Some 42` | `42` |
| An absent value | `()` | `None` | `null` |

### Public API

Add `with_string_printer` for verbatim text, including OCaml expressions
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

Callers never construct `Value.t`. As with `with_printer`, the last printer
attached to a generator wins.

### Display format and printer precedence

The per-test setting `print_format` defaults to `Sexp`. A test can opt into
OCaml syntax for built-in and derived printers.

```ocaml
let settings = { (Settings.create ()) with print_format = Ocaml }
```

Both `with_printer` and `with_string_printer` override the setting.

| Printer source | `Sexp` display | `Ocaml` display | JSON argument |
|---|---|---|---|
| Built-in or derived | Existing printer conventions | OCaml syntax where supported | Existing typed encoding |
| `with_printer` | User S-expression | User S-expression | Atoms become strings and lists become arrays |
| `with_string_printer` | Verbatim text | Verbatim text | String containing the text |
| Unprintable silent draw | No draw line | No draw line | `"<opaque>"` |

If the element printer is `Printf.sprintf "%dms"`, the list displays as
`(3ms 5ms)` under `Sexp` and `[3ms; 5ms]` under `Ocaml`. Both produce
`["3ms","5ms"]` in JSON. A printer on the list itself controls the entire
list.

The setting affects failure reports, verbose output, stateful traces,
function applications, and the observation's `representation`. It leaves
`arguments`, generation, and shrinking unchanged.

The accessors ignore the setting. `Generators.printer` returns an
S-expression, wrapping verbatim text in one atom. `ocaml_printer` returns
the `Ocaml` rendering of a supplied value. Neither accessor receives a draw
history. Preserve `one_of`'s existing fallback for these calls (first branch
before a draw, last selected branch afterwards). Never use that shared
state for reports or observations.

For `flat_map`, the finished value alone cannot identify the inner generator.
Standalone accessors return `<opaque>` unless the caller attached a result
printer. During a draw, Hegel uses the selected generator's printer.

To make values reusable in regression tests, quote strings and characters
and respect OCaml precedence. Functions, opaque values, and custom output
may prevent a draw from compiling as OCaml. Hegel displays verbatim text
without parsing, evaluating, quoting, or parenthesizing it.

### Capture the selected printer during generation

Consider two branches that always return the same integer.

```ocaml
let decimal = integers ~min_value:255 ~max_value:255 ()
let hex = with_printer (fun n -> Sexplib0.Sexp.Atom (Printf.sprintf "0x%x" n)) decimal
let items = lists (one_of [ decimal; hex ]) ~min_size:4 ~max_size:4 ()
```

If only the last draw selects `hex`, the report should show
`(255 255 255 0xff)` and the JSON argument should be `[255,255,255,"0xff"]`.
Today [`one_of`](../frontends/ocaml/lib/generators/generators_combinators.ml.in)
remembers only the last index. The whole list prints as `(0xff 0xff 0xff 0xff)`
and all four JSON entries are strings. The four identical integers carry
no information about which branch produced each one.

Follow the [generator-driven approach](frontend-consistency-design.md#6-printing)
from `origin/DRMacIver/consistency-ocaml` at `d286c27dc`. There, `one_of`
passes the engine printer to the selected branch. Lists print each element
as they draw it. The engine discards speculative output on rejection.

For observability, capture each element's representation at the same
point. Keep it local to that draw so display and JSON see the same choices.
Build cheap nodes such as `Value.Int` immediately. Defer user printers
until the outer draw succeeds. Discarding speculative text cannot undo
a printer's side effects or exceptions.

The branch's `Printer.doc` describes layout. Groups and break points let
the engine wrap a long list. The `atomic` flag tells a constructor when
to add parentheses, as in `Some (-3)`. Reuse these rules for built-in OCaml
output. Keep `with_string_printer` literal. A public document API and
regions that can be filled after a draw are separate work.

### Internal representation

Tuples and lists both encode as JSON arrays. `Value.t` keeps them distinct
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

`Sexp` and `Verbatim` store the output of user-supplied printers. Keeping
these tags on each value lets `print_format` control a list's delimiters
while each element keeps its custom formatting.

- `Sexp` keeps the tree from `with_printer` intact. Converting it to `String`
  and `List` nodes could turn `(x 1)` into `["x"; "1"]` in OCaml mode.
  Reusing the tree preserves temporal printers' raw atoms and avoids a copy
  in `to_sexp`.
- `Verbatim "42"` displays as `42` in both modes. `String "42"` displays as
  `"42"` in OCaml mode. Both encode as JSON strings. `Int 42` encodes as a
  number.
- `Value.Opaque` carries no data, so renderers cannot recover redacted fields.

### Building a representation

Keep `repr` for callers supplying a finished value. Structural generators
also capture how they drew that value. This sketch omits OxCaml modes.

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

`flat_map` constructs `Dependent` because it cannot inspect the inner
generator until it draws the input. Its public signature ties the result's
printability to the inner generator. `draw_inner` captures that generator's
result, including for nested `flat_map` calls. An explicit `with_printer`
on the result bypasses inner printing.

`From_value` draws with child capture off and defers the printer for the
finished value. An override on a whole list therefore skips every element
printer. Built-in leaves can return `Ready (Value.Int n)` directly after
`Internal.generate_integer`.

`Structural` draws and captures in one pass. Share choice, span, and retry
logic with the ordinary draw path. Never draw a value twice.

| Generator | What the parent keeps |
|---|---|
| `one_of` | The selected branch's pending result for this occurrence. |
| `flat_map` | The selected inner generator's result. |
| Lists, tuples, options, derived records | Each child's result in element or field order. Finish each child once when assembling the parent. |
| `filter`, unique lists, tables | Only accepted results. Compare original values or keys for uniqueness. Discard pending work on retry or exception. |
| `map`, `just`, `sampled_from`, user composites | The explicit printer for the final value, or `Value.Opaque`. Suppress inner output. |

The PPX captures each field at its draw site, evaluating a generator override
once. For `{ x = 1; y = 2 }` it builds
`Value.Record [ "x", Value.Int 1; "y", Value.Int 2 ]`. Skip capture for
omitted or redacted fields. Only a missing field printer permits the
derived `sexp_of` fallback. An explicit `Value.Opaque` stays opaque.

### Rendering a draw

The runner decides whether to capture before drawing. An observed silent
draw needs an argument but no display. Nested components contribute to
their parent without creating separate draw lines or observation entries.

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
draw names on both paths. Stop the generation timer after `draw_captured`
and call `finish` once inside the printer exception handler. Capture costs
count toward generation time. User printers, layout, and JSON encoding stay
outside it.

- Follow Sexplib conventions. Encode a record as a list of field pairs.
  Deriving `sexp_of` on `Value.t` would expose constructors such as `Int`.
- Share OCaml formatting rules between the string accessor and the engine's
  pretty printer so the engine can wrap lines without reparsing text.
- Encode records and tables as JSON objects. Preserve hash-table key rules,
  option encoding, non-finite float spellings, and invalid UTF-8 handling.
  Start with Yojson and benchmark writing directly to a buffer. The runner
  can discard the representation after rendering.

The [deriver](../frontends/ocaml/ppx/ppx_hegel_generator.ml) must still emit
`sexp_of_t` and respect overrides, redaction, and field omissions. Use
abstract helpers in `Ppx_internal` to keep constructors private.
Preserve the JSON fallback for variants and custom record shapes. Never
infer a type from an atom such as `"42"`.

Once all consumers share the representation, remove the output GADT
(`Sexp_only` and `Observed`) and the format branches in combinators.

### Validation and performance

A scratch prototype against `a57992302` ran the list example on OCaml 5.2.0
and OxCaml 5.4.0+ox with seed 42. Of 50 lists, 40 used both branches. The
current renderer misprinted all 40. Per-element capture matched the branch
trace for all 50 lists, including JSON types. Rejecting every first attempt
gave 38 mixed lists in another 50 cases, again with no mismatches under
capture. Choice nodes and spans matched the baseline in both runs.
An observed silent draw preserved the argument. A whole-list override
skipped all element printers. The probe did not measure performance or
implement the fast path for disabled output.

Compile the shipped examples and portable PPX overrides on OCaml and
OxCaml. Check that `draw` accepts a printable inner `flat_map` result and
rejects an unprintable one, even when the input is printable. Verify that
`map` passes the mapped value to the result printer exactly once per
rendered draw. Test negative numbers and nested constructors for correct
parentheses.

Compare failure snapshots, callback arguments, and JSONL for nested records,
redacted fields, silent draws, and containers with mixed branch printers.

Test both custom printers in both formats, on elements and whole containers.
Check that switching formats preserves JSON arguments. Verify one printer
call per rendered value and check that exceptions propagate. Compile sample
OCaml expressions at their expected types and compare the results with the
original values.

Use the current typed record renderer as the baseline. Compared with the
earlier S-expression fallback, it reduced isolated rendering time by about
12% to 14% for a point with two integers and 19% for a record with two
points and a boolean. It allocated 30 and 101 extra OCaml heap words,
respectively. End-to-end timing differences were smaller.

Repeat the paired benchmarks for an integer, a point, and the nested record.
Measure wall time and heap words per case with observability off, with a
callback, and with JSONL written to disk. GC counters exclude native
allocations and OxCaml local arenas. Time ordinary printing and observed
rendering separately. Check generator construction too. A capture field
costs space even when unused. Before switching renderers, verify that draws
with observability off incur no extra allocations and that record rendering
retains its speedup.
