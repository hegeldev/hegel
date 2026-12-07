# Hegel for Python compared with Hypothesis

This page records how Hegel for Python differs from Hypothesis 6.168, as a
reference for porting tests. Hegel's API is modelled on Hypothesis's, but
matching Hypothesis is not a goal: the differences below are not a to-do list.
[`tests/hypothesis_port`](https://github.com/hegeldev/hegel/tree/main/frontends/python/tests/hypothesis_port)
is Hypothesis's own test suite ported to the Hegel API, asserting what Hegel
does, with a note per file of what was dropped.

## Same job, different shape

| Hypothesis | Hegel | Notes |
| --- | --- | --- |
| `@given(st.integers())` on `def test(x)` | `@hegel.test` on `def test(tc)`, `x = tc.draw(gs.integers())` | Draws happen in the body; names come from the assignment. |
| `strategies` | `generators` | `map`, `filter`, `flat_map`, `one_of`/`\|` and `composite` exist in both. |
| `@st.composite` with `draw` first | `@hegel.composite` with the test case first | The body draws with `tc.draw`. |
| `assume`, `note`, `event`, `target` as functions | `tc.assume`, `tc.note`, `tc.event`, `tc.target` | The test case is explicit rather than thread-local. |
| `data()` | the test case itself | Interactive draws are the normal way to draw. |
| `@example(...)` | `@hegel.explicit_test_case(...)` | Positional values feed draws in order; keywords match draw names. |
| `@reproduce_failure(version, blob)` | `@hegel.reproduce_failure(blob)` | The blob is Hegel's, printed when `print_blob` is on. |
| `@settings(...)`, profiles | `@hegel.test(...)` keywords, `hegel.Settings` profiles | `max_examples` is `test_cases`, `report_multiple_bugs` is `report_multiple_failures`, `database=None` is `database=""`. Engine profiles `development`, `ci` and `workload` exist. |
| `RuleBasedStateMachine`, `Bundle` | `hegel.StateMachine`, `hegel.Machine`, `hegel.Pool` | Rules take the test case and draw their own arguments; a precondition is `tc.assume` at the top of a rule. |
| `find(strategy, condition)` | none; write a test | A test whose failure is finding the value gets it shrunk. |
| `dictionaries`, `fixed_dictionaries` | `dicts`, `fixed_dicts` | |
| `dates`, `times`, `datetimes`, `timedeltas`, `timezones`, `timezone_keys` | `gs.temporal.dates`, `times`, `datetimes`, `durations`, `zones`, `zone_names` | The date and time generators share their names with every Hegel frontend; the `timezones=` argument of `times()` and `datetimes()` is `zones=`. `gs.dates`, `gs.times`, `gs.datetimes`, `gs.timedeltas` and `gs.timezones` remain as deprecated aliases. |
| `from_regex(pattern)` matches anywhere | `gs.from_regex(pattern)` matches the whole string | Hegel defaults to `fullmatch=True`, as the Rust library does. |
| `hypothesis.extra.lark.from_lark(Lark(grammar))` | `gs.from_lark(grammar)` | Takes the grammar's text, not a `lark.Lark` object, and does not need Lark installed. `explicit` and `alphabet` are as in Hypothesis; `max_size`, `max_depth` and `import_path` are Hegel's. |
| `is_hypothesis_test(f)`, `f.hypothesis.inner_test` | `f.is_hegel_test`, `f.hegel_inner_test` | |
| `InvalidArgument`, `Unsatisfiable`, `FailedHealthCheck`, `DidNotReproduce`, `StopTest` | the same names in `hegel` | `InvalidArgument` is not a `TypeError` subclass. |
| `Flaky` and its subclasses | `hegel.Flaky` | Only under `nondeterminism_strictness="error"`; see below. |
| `MultipleFailures` (deprecated for a plain `BaseExceptionGroup`) | `hegel.MultipleFailures` | An `ExceptionGroup`. |
| `UnsatisfiedAssumption` | `hegel.AssumeFailed` | A `BaseException`. |
| `HealthCheck.data_too_large`, `HealthCheck.large_base_example` | `HealthCheck.test_cases_too_large`, `HealthCheck.large_initial_test_case` | |

## Hegel has, Hypothesis lacks

- Concurrent stateful testing: `max_concurrency > 1` runs rules from several
  threads in engine-scheduled rounds, with per-worker output attribution.
- `tc.repeat(body)`: engine-sized repetition of a block of a test.
- Drawing from several threads in one test case: `tc.clone()` gives each
  thread a `TestCase` of its own, drawing from an independent choice stream
  that still shrinks and replays, and `set_worker(i)` attributes its output
  to a numbered worker. See {doc}`../how-to/threads`.
- Nondeterministic-run handling: when a test's behaviour changes under
  replay (a concurrent machine, say), the engine confirms each failure by
  repeated replay and reports it with a caveat describing how reliably it
  reproduced. `nondeterminism_strictness` makes that silent (the default), a
  one-line notice, or a `Flaky` error, which is Hypothesis's behaviour.
- Date and time generators and options every Hegel frontend shares, in
  `gs.temporal`: `dates()` takes `weekdays` and `months`, `times()`,
  `datetimes()` and `durations()` a `precision` (the `timespec` names of
  `isoformat`), `datetimes()` an `ambiguous` policy for repeated wall times,
  `zone_names()` and `zones()` a `names` list, and all four zoned
  generators a `source` of time zone data. `zoned_datetimes()` draws
  only aware datetimes, `instants()` moments in time as UTC datetimes,
  `offsets()` fixed `datetime.timezone` offsets at a `granularity`, and
  `spans()` calendar spans (`gs.temporal.Span`, such as "1 month and 2
  days") that `timedelta` cannot represent.
- An engine shared with the Rust, Go, TypeScript and other bindings, so the
  example database and reproduce blobs behave the same everywhere.

## Hypothesis has, Hegel for Python does not

- `deadline`: Hegel has no per-test-case time limit. `HealthCheck.too_slow`
  only fails a run whose first ten valid test cases take more than 30
  seconds in all.
- The health checks `function_scoped_fixture`, `nested_given` (a Hegel test
  called from inside another is an `InvalidArgument` instead) and
  `differing_executors`.
- `find()`, `.example()`, `@seed` (set `seed` in the settings instead),
  `register_random` and the per-test-case seeding of the global `random`.
- The strategies `shared`, `runner`, `slices`, `functions`, `randoms`,
  `random_module`, `decimals`, `fractions`, `complex_numbers`, and
  `floats(width=16)`.
- `@precondition`, `@initialize`, `consumes`, `multiple` and `Bundle`
  semantics for state machines, `stateful_step_count` and a minimum step
  count, and `MachineClass.TestCase`. A pool shrinks toward the first value
  added, where a bundle prefers the most recent.
- The key/value example database API (`save`/`fetch`/`move`, `.pareto` and
  secondary keys, `ReadOnlyDatabase`, `InMemoryExampleDatabase`): Hegel's
  database is an opaque directory, `database=""` disables it, and
  `Phase.reuse` replays it.
- `Phase.explain` (the explain phase's comments on which parts of an input
  matter), `settings.backend` providers other than Hegel's own
  (`crosshair`, ...), `fuzz_one_input`, and observability callbacks. The
  `observability` setting writes the observability files that
  `HYPOTHESIS_EXPERIMENTAL_OBSERVABILITY` turns on in Hypothesis.
- The `hypothesis.extra` packages (numpy, pandas, django, pytz, dateutil,
  redis, ...) other than lark, which `gs.from_lark` covers, the ghostwriter, the CLI and `hypothesis.statistics`.
- `from_type` of most of what Hypothesis's type lookup covers beyond value
  types, generics, enums, dataclasses, TypedDicts, protocols' registered
  implementations and annotated constructors: builtins without annotations
  (exceptions, `range`, `slice`, ...), typing special forms such as
  `Callable[...]` and `Final`, and forward references found in caller
  frames. Recursive types are resolved eagerly rather than deferred, and a
  `Protocol` with no resolvable subclass is `ResolutionFailed` when the
  generator is built rather than a `TypeError` when drawn.
  `characters(codec=...)` beyond ascii, latin-1 and utf-8.
- Lambda source in reprs: a filtered or mapped generator reprs with the
  function's `__name__`, so `<lambda>` rather than the lambda's text.
- Strategy objects cached by argument: two calls of `gs.integers()` are two
  objects.
- Empty-strategy detection (`is_empty`): `nothing()` only rejects when it is
  drawn, so `lists(nothing())` can reject test cases rather than always
  giving `[]`, `lists(nothing(), min_size=1)` is not an error when built,
  and an empty registration for `from_type` is not detected.
- The pytest plugin's `--hypothesis-*` options and statistics in the terminal
  summary; Hegel's plugin has `--hegel-profile`, `--hegel-setting`,
  `--hegel-seed`, `--hegel-verbosity`, `--hegel-derandomize` and
  `--hegel-database`.

## Different because the engine behaves differently

- The failing example is printed as `name = value` lines rather than a call,
  verbose output says `Running test case` rather than `Trying example`, and
  the drawn values and `note()` lines form one document that the binding
  renders after the final replay, in draw order, so they do not interleave
  with anything the test itself prints to stdout. See "Output format" below.
- Reproduce blobs are opaque engine blobs, printed as
  `@hegel.reproduce_failure("...")`. No `@seed(...)` hint is printed, and no
  `Highest target score` line.
- `target()` steers generation, but the engine begins targeting only after a
  warm-up (a short one in runs of a thousand cases or more), so a
  target-driven failure can take more test cases to find than in Hypothesis.
- By default a failure that does not reproduce on replay is confirmed by
  repeated replay and reported with a caveat, rather than aborting the run
  as `Flaky`; non-deterministic data generation is reported as a run error.
  A failure that reproduces only once is dropped once another failure is
  confirmed.
- A finite search space is not detected as exhausted early; the engine runs
  up to `test_cases` and does not suppress duplicate inputs. There is no
  shrinking time limit.
- Shrinking differs in places: Hegel does not rewrite a `sampled_from` branch
  of a `one_of` into the wide branch (Hypothesis's widening pass, which Hegel
  will not adopt).
- A skipped test ends the run before anything is saved to the database.
- Generator arguments are validated when the generator is built, not when
  the test runs.
- `zone_names()` and `zones()` draw the names `zoneinfo` can load, as
  Hypothesis does, but the `posix/` and `right/` variants are never
  generated (there is no `allow_prefix`), and legacy names such as
  `EST5EDT` are excluded unless `allow_legacy=True`. A name shrinks down a ladder
  from `UTC` through the zones with a whole-hour offset and a simple
  daylight-saving rule, not alphabetically; the ladder comes from Hegel's
  own copy of the IANA database, so it is the same on every machine.
- `datetimes()` and `zoned_datetimes()` draw the wall-clock time and the time zone in one engine
  draw, against the transitions `zoneinfo` itself reads (see
  `ZoneSource`), so `fold` is set only when the wall time is repeated and a
  skipped wall time is drawn deliberately rather than by luck; `times()` never sets
  `fold`. A `tzinfo` that is not a `zoneinfo.ZoneInfo` with a key (pytz,
  dateutil, a fixed `datetime.timezone`) is drawn without the targeting of
  its transitions: with naive bounds it gets the drawn wall-clock time
  attached, as Hypothesis attaches it, and `fold` set where the `tzinfo`
  says the wall time is repeated; with aware bounds a moment is drawn and
  converted to it.
- `durations()` shrink toward zero as a whole, so the simplest negative
  delta is a microsecond below zero rather than a whole day.
- `from_regex` depends on the engine's regex generator rather than Python's
  `re`. A pattern
  that can match nothing over its alphabet is rejected when the generator is
  built, as in Hypothesis, but with Hegel's wording.
- A `deferred` definition that only refers back to itself abandons the test
  case as too large once its draws nest close to Python's recursion limit (so
  a test drawing nothing else fails a health check), where Hypothesis detects
  the empty strategy up front.
- A test whose every input is rejected fails the `filter_too_much` health
  check, where Hypothesis raises `Unsatisfiable` once it detects that a
  finite space is exhausted; with that check suppressed, Hegel raises
  `Unsatisfiable` too.
- `Pool.values_consumed()` removes a value from the pool as soon as it is
  drawn, so a rule rejected by `tc.assume` after drawing one loses it, where
  a Hypothesis `consumes(bundle)` would keep it. A `.filter` on the consumed
  values consumes only the value it yields.

## Output format

Hegel prints a failing input as the draws it made, one per line, and attaches
the same text to the exception as a note:

```
xs = [0, 0]
```

Hypothesis prints the test call, `test_f(xs=[0, 0])`.
