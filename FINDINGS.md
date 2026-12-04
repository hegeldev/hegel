# RFC-0002 observability gaps

The engine supports opt-in streaming of completed property cases to a callback or local JSON Lines files. Ordinary cases already carry their property, start time, status, reason, events, target scores, and timing. The engine also emits a human-readable statistics report at run completion. The largest remaining pieces are a machine-readable run summary, shrink diagnostics, and stateful traces. [RFC-0002 at the reviewed revision](https://github.com/hegeldev/internal-rfcs/blob/d3e6b2aeeb089762b2e248cf69b1492458dc8f77/0002-libhegel-observability.md)

## Run summary

The final statistics record carries `run_start`. It reports the reuse, generate and shrink phases. Replays are not counted in any phase, and the final replay and blob reproductions run outside every phase, so they appear nowhere in it. Its text combines invalid cases and overruns. [Run driver](libhegel/src/lib.rs) · [Statistics formatter](libhegel/src/observability/statistics.rs)

The machine-readable summary needs the final verdict, total elapsed time, shrink-search time, capture-completed flag, and separate counts of valid, failing, invalid, and overrun executions. Count every execution of the property once, including confirmation, verification, and final replay. Cache hits add no executions. Keep verification and final replay outside shrink-search time. The current phase durations do the opposite for verification: see [Decisions](#decisions-from-the-observability-settings-work).

## Shrink diagnostics

With debug profiling enabled, the deterministic shrinker counts property calls, accepted improvements, misalignments, and deletions per named pass. The detailed capture still needs records for each stage, pass, sweep, and probe, with elapsed time, time spent executing the property, and the origin and probe IDs linking cases to the search. [Pass accounting](libhegel/src/native/shrinker/scheduling.rs)

Distinguish a pass step from a candidate probe and from an execution. A cached probe can run the property zero times, and confirmation can run it several times. Record decisions and rejection reasons, executions spent on rejected or interrupted probes, overruns, and the time of the last improvement. The acceptance case from issue #98 is to identify the pass with the most overruns and measure how long it continued after its last improvement. [RFC counting rules](https://github.com/hegeldev/internal-rfcs/blob/d3e6b2aeeb089762b2e248cf69b1492458dc8f77/0002-libhegel-observability.md#rules-for-counting)

## Nondeterminism handling

Observability no longer tells replays apart. Shrink verification, the initial failure checks, evidence batches and backtracking all run under one replay flag (`CaseExchange::scoped_replay`). Their cases are neither recorded nor counted, and their time counts toward the phase they interrupt. Backtracking only happens under nondeterminism handling: one call runs inside shrinking and two run at report time, inside the untimed final replay. Case timings cover property executions, and the run statistics include engine work between executions in each phase. Terminal statistics also report how many measurement replays ran and how many failed across all purposes. Observability still lacks those combined measurement totals, the intended origin of each replay, and the confirmation verdict per origin. [Terminal measurement counts](libhegel/src/native/events.rs) · [Confirmation and final replay](libhegel/docs/nondeterminism.md)

### Final replay

The final replay phase totals count any failing execution, including one that fails at a different origin. To tell whether the minimized example reproduced the intended failure, record the following per origin. [Final replay implementation](libhegel/src/native/test_runner.rs)

- Record the attempt number of the first matching failure and whether it came from the stored example or fresh generation. Record when the attempt budget ran out without a match.
- Count property executions and elapsed time separately for stored-example replay, fresh generation, confirmation, backtracking, and any further shrinking.
- Record whether a replay miss triggered nondeterminism handling or a flaky verdict. When a diagnostic is displayed, identify whether it came from final replay or an earlier confirmation.

Replay stops at the first matching failure. “Reproduced on attempt 4” describes the work it took. Using that result alone to estimate a 25% failure probability would ignore the stopping rule. Across runs, measure first-attempt reproducibility by dividing the number of stored examples that reproduced the intended origin on their first attempt by the number of stored examples that received a first attempt. Count each example once per run, including those that exhausted their budget.

## Case records and identity

The current files use the property and run-start timestamp to group records. Add versioned `metadata.hegel` with a run ID, case ordinal, exact outcome, elapsed time, and execution purpose. Use the same run ID in companion records. The engine dropped its separate replay phases (verify, confirmation, backtrack, final), so an execution-purpose field would need the replay kind passed to `scoped_replay` again. Link each shrink execution to its probe, and provide an entry point for explicit examples run outside the engine. Preserve repeated event values in order while keeping scalar summaries in `features`. Today a later value for the same event label overwrites the earlier one in the emitted case. [Case serialization](libhegel/src/observability.rs)

## Stateful traces

The engine already selects rules and decides when to check invariants. Collection still needs machine identities within each case, declarations including rules that never ran, and an ordered trace of selections, precondition skips, body entries, and outcomes. For each invariant, record reached sampling opportunities, selections, and calls by check kind. Frontends need to report when bodies start and finish and whether they fail, reject, or are interrupted. [State-machine API](libhegel/include/hegel.h)

For concurrent cases, record workers, rounds, time intervals, peak active bodies, time with at least two active bodies, and partial intervals. Deliver one case record for the whole property execution after its workers have joined or unwound, even if the property ran multiple machines.

## Configuration and frontend support

Provide `summary`, `cases`, and `detailed` capture levels across frontends, with summary-only capture as the enabled default. Native capture writes cases and statistics into shared daily files in the directory the `observability` setting names, `.hegel/observed/` by default, and prunes files older than eight days in each directory it writes to. The engine has the `observability` and `observability_phases` settings on every engine surface, and the Python frontend binds both. The other frontends do not yet. Add unique names for parallel runs, and separate opt-in for rendering inputs and failure diagnostics. Expose host-supplied sinks in browser frontends and check that frontends report equivalent outcomes and events. The engine reads the file, coverage, and choice flags on first use and caches them for the process. Callback registration remains dynamic. [Current capture interface](libhegel/include/hegel.h)

## Capture overhead

The OCaml frontend measures top-level draws in elapsed wall time. A GC pause during a draw contributes to its `generate:<name>` duration. The frontend does not measure `overall:gc`, so a consumer cannot recover GC-exclusive draw time from the record.

With observability and terminal statistics disabled, a one-case release run on arm64 macOS took about 15 ns longer than the pre-port engine (`3f1fcd1fc`), a median difference of 0.65% across 12 paired measurements after warm-up. Caching the environment flags saved about 154 ns at run creation. The engine still captures the start time and property identity so a callback attached after run creation can report both. [Run initialization](libhegel/src/observability.rs)

The RFC still calls for measuring summary and detailed capture with recording enabled, especially during shrinking, where recording time consumes part of the wall-clock budget. [RFC overhead discussion](https://github.com/hegeldev/internal-rfcs/blob/d3e6b2aeeb089762b2e248cf69b1492458dc8f77/0002-libhegel-observability.md)

## Tooling and verification

Publish the case and companion schemas, field reference, and example files. Validate captures against the Hegel schema and Tyche's parser. Exercise an ordinary round-trip property across generation and replay and reproduce the issue #98 shrink profile. Prototype the viewer with ordinary, sequential stateful, and concurrent cases. Viewer release timing, generated-only capture, aggregate-only stateful counts, and cross-case machine identity remain open in the draft. [RFC rollout](https://github.com/hegeldev/internal-rfcs/blob/d3e6b2aeeb089762b2e248cf69b1492458dc8f77/0002-libhegel-observability.md#rollout-and-verification)

## Decisions from the observability settings work

- **Turning it on.** Hypothesis 6.170.28 has no observability setting: it writes files when `HYPOTHESIS_EXPERIMENTAL_OBSERVABILITY` is set at import, and it treats any registered callback as "on". Hegel instead has an `observability` setting shaped like `database` with the default flipped. It is disabled by default. `default` (or `true` or `1`) writes to `.hegel/observed/`, `disabled` writes nothing, and any other string is the directory. That vocabulary applies to `hegel.toml` (a string), `hegel_settings_set_from_string` and `HEGEL_OBSERVABILITY`. The C setter takes a string like `hegel_settings_set_database`: `NULL` resets it to the default (off), `""` means `.hegel/observed/`, and anything else is a path. The setting only controls files. Callbacks receive records whenever they are registered.
- **Which phases.** `observability_phases` (`HEGEL_OBSERVABILITY_PHASES`, the `hegel_phase_t` bits in C) takes the same names as `phases` and defaults to generate and target. A case outside the selected phases still counts in the statistics, but the frontend is told not to send its arguments or coverage (`hegel_test_case_wants_observation`).
- **No replays in the records.** Shrink verification, confirmation, backtracking, the final replay of the minimal failing case, and blob reproductions are never recorded. Replays repeat a choice sequence the engine already ran, so recording them made generators look like they produced duplicates. Reproduce is not a phase in `phases`, so it is not selectable either. A reproduction is one stored blob and says nothing about the generators.
- **Replay time belongs to its phase.** This follows Hypothesis, whose phase duration is the wall clock of the phase minus nested phases. A replay's cases are not counted, but its time stays in the phase it interrupted, so a shrink phase's duration includes its verification replays. The final replay and blob reproductions run after the search and are in no phase's time.
- **One phase vocabulary.** The engine tracks `Option<settings::Phase>` plus a replay flag instead of a separate `RunPhase` enum. `None` means the search is over (the final replay, or a blob reproduction). `CaseExchange::observed_phase` returns `None` while replaying. The flag names what the engine is doing, and the observability code decides what that means, so recording replays later would change one function instead of every call site.
- **One per-case query.** `hegel_observability_enabled`, a port of Hypothesis's `observability_enabled()`, was removed. It answered for the whole process (any listener, or `HEGEL_OBSERVABILITY` set), so it missed an `observability` set by a profile or setter and ignored `observability_phases`. A frontend now asks `hegel_test_case_wants_observation` for each case it would print. The OCaml frontend does this through its allocation-free test-case flag stub, so it no longer times draws or renders arguments for cases the engine will not record, such as shrink cases under the default phases. It also dropped its public `Observability.enabled`.
- **`HEGEL_EXPERIMENTAL_OBSERVABILITY_CHOICES`** adds `metadata.choice_nodes` and `metadata.choice_spans` to each record. The engine owns that data and recording it costs engine work, so the variable stays.
- **No `NOCOVER`.** Hypothesis's `HYPOTHESIS_EXPERIMENTAL_OBSERVABILITY_NOCOVER` exists because Hypothesis collects coverage itself with `sys.settrace`, and the variable skips that cost. libhegel never collects coverage: a frontend passes it through `hegel_test_case_set_observation_data`, and the engine only validates it and copies it into the record for Tyche. A libhegel `NOCOVER` could only discard coverage the frontend had already paid for, and turning on files is the `observability` setting's job, so it was removed.
- **No coverage parameter.** The engine never used coverage beyond copying it into the record for Tyche, and no frontend supplied it once the OCaml passthrough went, so `hegel_test_case_set_observation_data` takes only `arguments` and records carry `"coverage": null`. Coverage has to be measured per test case to mean anything, which few frontends can do cheaply. If one can, a separate `hegel_test_case_set_observation_coverage` would add it without breaking the ABI.

