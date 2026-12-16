# OCaml observability implementation handoff

## Background

The goal is a mostly faithful port of Hypothesis observability with an idiomatic OCaml API and idiomatic OCaml code implementation. Use Hegel Python as the behavioural reference. Keep Hegel's existing event and nondeterminism reporting, and avoid adding work to ordinary test runs.

## 1. Division of responsibilities

Keep the frontend thin. Libhegel already owns the observation format, delivery and run statistics.

| Responsibility | Owner |
|---|---|
| Observation schema and serialization of complete records | libhegel |
| JSON Lines files, naming, rotation and cleanup | libhegel |
| Phase filtering and callback registration and delivery | libhegel |
| Run statistics and terminal output | libhegel |
| Shrink metadata, acceptance verdicts and minimal failure records | libhegel |
| Choice nodes and spans | libhegel |
| Events, targets, notes and execution status | libhegel |
| Draw names and conversion of drawn values to JSON | OCaml frontend |
| Optional draw timings, assumption predicates and language-specific metadata | OCaml frontend |
| Public observation types, callback API and safe interaction with the OCaml runtime | OCaml frontend |

## 2. Settings

Expose the equivalents of Python's `observability` and `observability_phases` settings alongside the existing `show_statistics` setting.

| Setting | Default | Purpose |
|---|---|---|
| `observability` | Disabled | Select where to write observation files |
| `observability_phases` | Generate and Target | Select which search cases produce individual observations |
| `show_statistics` | False | Print the run statistics |

 OCaml will follow the database setting with variants for disabled output, the default directory and a literal path. Pass keyword paths such as `"true"` to libhegel as `"./true"`.

Bind the existing C functions.

| Setting | Setter | Getter |
|---|---|---|
| File destination | `hegel_settings_set_observability` | `hegel_settings_get_observability` |
| Phase mask | `hegel_settings_set_observability_phases` | `hegel_settings_get_observability_phases` |

Libhegel handles `hegel.toml`, profile inheritance, `HEGEL_OBSERVABILITY`, `HEGEL_OBSERVABILITY_PHASES` and `HEGEL_EXPERIMENTAL_OBSERVABILITY_CHOICES`. Preserve the engine's resolved settings when converting between OCaml and native settings.

**Disabling file output leaves callbacks active.** The engine considers all destinations when deciding whether to observe a case.

## 3. Test case lifecycle

Query `hegel_test_case_wants_observation` once at the beginning of each case. It is the authoritative signal for collecting frontend data. Keep the existing output and diagnostic queries for their respective purposes.

A possible integration in the OCaml runner looks like this.

```ocaml
let observation =
  if Ffi.test_case_wants_observation ctx handle
  then Some (Observation.create ())
  else None
```

Only allocate observation state, convert arguments or time draws when the engine requests an observation. Make sure draws made through child or cloned handles contribute to the same case.

Before `hegel_mark_complete`, submit the collected data using the following functions. Each call replaces the corresponding object, so accumulate data in the frontend and submit each object once per case. Include rejected and failing cases.

`hegel_test_case_set_observation_data` accepts a JSON object mapping draw names to structured values.

```json
{
  "x": 42,
  "xs": [1, 2, 3]
}
```

`hegel_test_case_set_observation_metadata` accepts a JSON object containing optional frontend metadata. Timings are in seconds.

```json
{
  "timing": {
    "generate:x": 0.0002,
    "generate:xs": 0.0014
  },
  "predicates": {
    "assume() at test.ml:42": {
      "satisfied": 1,
      "unsatisfied": 0
    }
  }
}
```

## 4. Draw timings are optional

We initially required a timing whenever the engine made a draw. That rejected legitimate cases because the engine makes choices independently of user-facing generators. A repetition can run without drawing values, and an initial state-machine invariant can fail before the first rule is selected.

The resulting contract is simple.

- Omit draw timing when it is unavailable. A measured zero is a valid sample.
- Never substitute an engine draw time for a missing frontend measurement.
- Use only `hegel_test_case_wants_observation`. The separate `hegel_test_case_wants_draw_time` query was removed.
- Skip observation submission entirely for excluded cases. There is no need for dummy arguments or timing-only JSON.

When implementing timing, use a monotonic clock. Measure the entire top-level generator call, including calls into libhegel. For a list of integers, time the list generator once. Adding the nested integer draws again would double-count their durations.

### State machines and repetition

We removed `generate:repeat` and `generate:state_machine`. These measured decisions controlled by the engine and offered little guidance to users tuning generators. Their main purpose had been to satisfy the old mandatory timing check.

Where applicable, retain these Hypothesis-style entries.

| Timing key | What it measures |
|---|---|
| `generate:rule:{name}` | Selecting the rule and drawing its arguments |
| `execute:rule:{name}` | Running the rule, excluding its timed draws |
| `execute:invariant:{name}` | Checking the invariant |

### Garbage collection

Python records garbage collection separately under `overall:gc`. Its clock helper retries a reading if cumulative GC time changes while sampling the clock. Otherwise it can subtract a collection that occurred after the clock sample and produce a negative duration.

OCaml need not reproduce Python's GC instrumentation. Supply reliable nonnegative measurements where available. Libhegel still rejects negative durations.

## 5. Statistics

Libhegel uses one report for terminal statistics and the final observability `info` record. The OCaml frontend does not need a separate statistics implementation.

`show_statistics` works without observability or frontend draw timing. The report includes the following information when applicable.

- Phase durations and typical case runtimes
- Passing, failing and invalid case counts
- Distinct failures
- Event frequencies and numeric event distributions
- Shrink attempts and successful shrinks
- Highest target scores
- Nondeterminism measurement replays
- The reason the run stopped

The engine measures elapsed wall-clock time around each case, including frontend execution. Typical runtimes span approximately the 5th to 95th percentiles within each phase.

A statistics row includes a draw-time breakdown only when every contributing case supplied a draw timing. Generation and targeting share a row. If both ran, observing only one leaves the combined row without a draw-time breakdown. This avoids treating missing measurements as zero.

Here is an example with the default observation phases. Shrinking still contributes runtimes and outcomes.

```text
  - during generate phase (0.0009 seconds):
    - Typical runtimes: < 1ms, of which < 1ms in data generation
    - 1 passing, 1 failing, and 0 invalid test cases
    - Found 1 distinct error in this phase

  - during shrink phase (0.0006 seconds):
    - Typical runtimes: < 1ms
    - 10 passing, 7 failing, and 18 invalid test cases
    - Tried 35 shrinks of which 2 were successful
```

### Intentional differences from Hypothesis

Hegel preserves its existing event semantics. Event percentages use passing and failing generation cases, including targeted cases. Rejected cases and shrink attempts do not contribute to that denominator. A bare event counts at most once per case. Numeric events retain every sample, including repeated values within one case.

Hegel also retains nondeterminism replay statistics and allows frontends to omit draw timings.

## 6. Structured arguments

Python records top-level draws in `arguments`, including silent draws. Nested draws do not become separate arguments.

Reuse OCaml's existing draw naming machinery where possible, including PPX-inferred names and repeatable labels. Keep the two representations distinct.

- `arguments` contains structured JSON-compatible values for analysis.
- `representation` contains human-readable output from Hegel's existing printing machinery.

Python converts primitives, collections and recursively structured values, with a pretty-printed fallback for unsupported types. OCaml's type system calls for a different conversion strategy. The generator serialization API remains open. Avoid unsafe runtime inspection of arbitrary OCaml values.

Ensure that values outside JSON's range have safe representations. Python encodes non-finite floats as the strings `"nan"`, `"inf"` and `"-inf"`.

## 7. Shrinking and final failures

The default phase filter excludes individual shrink attempts. Users can include them through `observability_phases`.

When shrink observation is enabled, libhegel supplies the shrink pass name and invocation, candidate number and kind, whether choices became misaligned, and whether the shrinker accepted the candidate. The engine delays delivery until it knows the verdict. Only runs observing shrinking enable this machinery.

A shrink attempt's individual record contains a single `shrink` duration. The engine can still use supplied draw timings in the aggregate shrink statistics.

**Each reproduced minimal failure gets its own observation regardless of the phase filter.** The following fields identify it.

```json
{
  "how_generated": "minimal failing test case",
  "metadata": {
    "phase": null
  }
}
```

Final failure replays do not contribute to search statistics. Other replays and blob reproductions are excluded. Follow `hegel_test_case_wants_observation` for these cases as well. The frontend does not need to infer which replay is final.

## 8. Observation callbacks

The C ABI offers a per-run callback and a registry for listeners across runs.

- `hegel_run_set_observability_callback` installs a callback before requesting the first case.
- `hegel_add_observability_callback` registers a listener for the current thread or all threads.
- `hegel_remove_observability_callback` removes a registered listener.

Python supports scoped collection without file output.

```python
records = []

with hegel.observe(records.append):
    test()

# For a run with one observed case
case, summary = records
```

The public API in OCaml remains open. Ideally, it should support using the existing PPX, or
we can extend the PPX to support observability.

### Expect tests and custom reports

For example, a user tuning a generator might want to review a histogram of
values in the expect diff. The callback can update a few counters as cases
arrive. Print the histogram once after the scope returns, while `ppx_expect`
is still capturing output. This requires synchronous delivery through the
final summary for ordinary, same-thread runs.

The following sketch uses the seeded example from
[test_statistics.ml](frontends/ocaml/ppx/test/expect_tests/test_statistics.ml).
The callback API and record patterns are illustrative.

```ocaml
let%expect_test "integer distribution" =
  let bins = Array.make 2 0 in
  let observe = function
    | Test_case { phase = Some Generate; status = Passed; features; _ } ->
      let i = if has_feature features "big draw" then 1 else 0 in
      bins.(i) <- bins.(i) + 1
    | _ -> ()
  in
  Hegel.observe ~f:observe (fun () ->
    run ~show_statistics:false record_events);
  Array.iteri
    (fun i count ->
      let label = if i = 0 then "0-49" else "50-100" in
      Printf.printf "%s | %s (%d)\n" label (String.make count '#') count)
    bins;
  [%expect {|
    0-49 | ## (2)
    50-100 | ### (3)
  |}]
;;
```

Here `record_events` labels draws of at least 50 as `big draw`. The existing
`run` helper fixes the seed, disables the database and runs five cases. Use
fixed bin order and omit timings, timestamps and process IDs from snapshots.
Filtering by phase and status keeps rejections, shrinks, final replays and
summary records out of the histogram. To compare several runs in one expect
test, print and reset the counters on each `info` record instead.

Add a real expect test when the callback API is available. Check that a
second run outside the scope leaves the counters unchanged and that the
observer works with file output and terminal statistics disabled.

### OCaml runtime and ownership

- Callback JSON is borrowed. Copy the bytes before retaining them.
- Do not re-enter or free the delivering run or case from a callback.
- Keep callback data alive through the last delivery, including deliveries in flight during removal. Follow the C ABI's release-hook contract.
- Ensure scoped listeners are removed on both normal return and exceptions.
- Account for OCaml domains and OxCaml when designing callback ownership.

**Audit the existing `[@@noalloc]` stubs before enabling callbacks.** Libhegel can deliver observations during `hegel_next_test_case` and `hegel_run_free`. A path that calls back into allocating OCaml code cannot rely on a no-allocation contract.

One option is to copy records into a C-side buffer and drain it after returning to OCaml. Evaluate how that would preserve delivery order, thread identity and final records on run cleanup.

## 9. Performance principles

- Keep disabled observability cheap.
- Skip argument serialization and timing for unobserved cases.
- Reuse engine-owned information and the shared statistics implementation.
- Keep frontend timings optional.
- Prefer simple, explicit data structures until additional abstractions have a concrete use.

A release-mode C ABI benchmark compared the shared statistics implementation with the previous engine. For a 100-case test drawing one integer per case, median CPU time increased by about 3% with statistics enabled and no events, and by less than 1% with statistics disabled. Output was discarded. These figures describe the engine benchmark only. OCaml callback and serialization costs remain unmeasured.

Any per test case libhegel functions should be bound with cstubs. Overall, reduce allocations per test case as much as possible, and use OxCaml features
when necessary. The existing repo has many uses of OxCaml specific features gated by cppo.

## 10. Reference files

### Engine

| File | Purpose |
|---|---|
| [libhegel/include/hegel.h](libhegel/include/hegel.h) | Authoritative C ABI and ownership contracts |
| [libhegel/src/observability.rs](libhegel/src/observability.rs) | Observation construction, configuration and delivery |
| [libhegel/src/observability/shrinking.rs](libhegel/src/observability/shrinking.rs) | Shrink observation metadata |
| [libhegel/src/native/run_statistics.rs](libhegel/src/native/run_statistics.rs) | Shared statistics implementation |
| [libhegel/tests/c_abi_observability.rs](libhegel/tests/c_abi_observability.rs) | Expected ABI behaviour |

### Python reference implementation

| File | Purpose |
|---|---|
| [observability.py](frontends/python/python/hegel/observability.py) | Public observation types and callbacks |
| [_observability.py](frontends/python/python/hegel/_observability.py) | Internal observation collection and serialization |
| [runner.py](frontends/python/python/hegel/runner.py) | Test case lifecycle integration |
| [test_case.py](frontends/python/python/hegel/test_case.py) | Draw observation and timing |
| [stateful.py](frontends/python/python/hegel/stateful.py) | Rule and invariant timing |
| [test_observability.py](frontends/python/tests/hypothesis_port/cover/test_observability.py) | Ported Hypothesis observability tests |
| [observability.md](frontends/python/docs/reference/observability.md) | User-facing behavioural reference |
| [schema_observations.json](frontends/python/docs/reference/schema_observations.json) | Machine-readable observation schema |

### OCaml integration points

| File | Purpose |
|---|---|
| [AGENTS.md](frontends/ocaml/AGENTS.md) | OCaml implementation conventions and compatibility requirements |
| [ffi.ml.in](frontends/ocaml/lib/ffi/ffi.ml.in) | Bindings and native stubs |
| [ffi.mli.in](frontends/ocaml/lib/ffi/ffi.mli.in) | Internal FFI interface |
| [hegel_stubs.c](frontends/ocaml/lib/ffi/hegel_stubs.c) | Direct C stubs |
| [settings.ml](frontends/ocaml/lib/runner/settings.ml) | Settings conversion and resolution |
| [internal.ml.in](frontends/ocaml/lib/runner/internal.ml.in) | Test case lifecycle near line 945 |
| [generators_core.ml.in](frontends/ocaml/lib/generators/generators_core.ml.in) | Draw handling near line 666 |
| [hegel.mli.in](frontends/ocaml/lib/hegel.mli.in) | Public API |
| [test_statistics.ml](frontends/ocaml/ppx/test/expect_tests/test_statistics.ml) | Existing statistics snapshots |

## 11. Suggested implementation order

1. Bind the observability settings and verify file output.
2. Integrate `hegel_test_case_wants_observation` into the case lifecycle.
3. Implement structured argument collection and serialization.
4. Add public observation types and scoped callbacks. Verify runner integration with Alcotest, the existing PPX and a custom histogram in a `ppx_expect` test.
5. Add optional top-level draw timing.
6. Add assumption predicates and state-machine metadata where appropriate.
7. Port relevant Python tests. Cover disabled observability, callbacks without files, phase filtering, final failures, missing versus zero timings, and callback cleanup.
8. Update documentation and release notes. The observability page should be a near copy of the corresponding Hegel Python page, no extra LLM wording.

Read the [repository conventions](AGENTS.md) and [OCaml instructions](frontends/ocaml/AGENTS.md) before editing. Run `just ocaml::check` for lint, documentation, tests and 100% coverage. Check compatibility with the supported OCaml versions and OxCaml separately.

The branch already has an [OCaml release entry](frontends/ocaml/RELEASE/observability.md) for expanded statistics output. If the implementation ships in the same PR, extend that entry. A separate PR needs its own release file.

## 12. Open design questions

- How should generators expose structured JSON conversion?
- Should the public observation API use typed variants, JSON-backed records or a combination?
- How should callback delivery work safely across OCaml domains?
- Can OCaml reliably account for garbage collection separately?
- How should concurrent draw timings account for overlapping workers? Summing durations can exceed the elapsed wall-clock time.

Use Python as the behavioural reference while choosing OCaml-specific solutions to these questions.
