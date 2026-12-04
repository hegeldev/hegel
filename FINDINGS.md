# RFC-0002 observability gaps

The engine supports opt-in streaming of completed property cases to a callback or local JSON Lines files. Ordinary cases already carry their property, start time, status, reason, events, target scores, and timing. The engine also emits a human-readable statistics report at run completion. The largest remaining pieces are a machine-readable run summary, shrink diagnostics, and stateful traces. [RFC-0002 at the reviewed revision](https://github.com/hegeldev/internal-rfcs/blob/d3e6b2aeeb089762b2e248cf69b1492458dc8f77/0002-libhegel-observability.md)

## Run summary

The final statistics record carries `run_start` and counts final replay executions in a separate phase. Its text combines invalid cases and overruns. [Run driver](libhegel/src/lib.rs) · [Statistics formatter](libhegel/src/observability/statistics.rs)

The machine-readable summary needs the final verdict, total elapsed time, shrink-search time, capture-completed flag, and separate counts of valid, failing, invalid, and overrun executions. Count every execution of the property once, including confirmation, verification, and final replay. Cache hits add no executions. Keep verification and final replay outside shrink-search time.

## Shrink diagnostics

With debug profiling enabled, the deterministic shrinker counts property calls, accepted improvements, misalignments, and deletions per named pass. The detailed capture still needs records for each stage, pass, sweep, and probe, with elapsed time, time spent executing the property, and the origin and probe IDs linking cases to the search. [Pass accounting](libhegel/src/native/shrinker/scheduling.rs)

Distinguish a pass step from a candidate probe and from an execution. A cached probe can run the property zero times, and confirmation can run it several times. Record decisions and rejection reasons, executions spent on rejected or interrupted probes, overruns, and the time of the last improvement. The acceptance case from issue #98 is to identify the pass with the most overruns and measure how long it continued after its last improvement. [RFC counting rules](https://github.com/hegeldev/internal-rfcs/blob/d3e6b2aeeb089762b2e248cf69b1492458dc8f77/0002-libhegel-observability.md#rules-for-counting)

## Nondeterminism handling

Observability identifies the initial failure checks and subsequent evidence batches as confirmation. Pre-shrink verification, shrinking, backtracking, and final replay have their own timings. Case timings cover property executions, and the run statistics include engine work between executions in each phase. Terminal statistics also report how many measurement replays ran and how many failed across all purposes. Observability still lacks those combined measurement totals, the intended origin of each replay, and the confirmation verdict per origin. [Terminal measurement counts](libhegel/src/native/events.rs) · [Confirmation and final replay](libhegel/docs/nondeterminism.md)

### Final replay

The final replay phase totals count any failing execution, including one that fails at a different origin. To tell whether the minimized example reproduced the intended failure, record the following per origin. [Final replay implementation](libhegel/src/native/test_runner.rs)

- Record the attempt number of the first matching failure and whether it came from the stored example or fresh generation. Record when the attempt budget ran out without a match.
- Count property executions and elapsed time separately for stored-example replay, fresh generation, confirmation, backtracking, and any further shrinking.
- Record whether a replay miss triggered nondeterminism handling or a flaky verdict. When a diagnostic is displayed, identify whether it came from final replay or an earlier confirmation.

Replay stops at the first matching failure. “Reproduced on attempt 4” describes the work it took. Using that result alone to estimate a 25% failure probability would ignore the stopping rule. Across runs, measure first-attempt reproducibility by dividing the number of stored examples that reproduced the intended origin on their first attempt by the number of stored examples that received a first attempt. Count each example once per run, including those that exhausted their budget.

## Case records and identity

The current files use the property and run-start timestamp to group records. Add versioned `metadata.hegel` with a run ID, case ordinal, exact outcome, elapsed time, and execution purpose. Use the same run ID in companion records. Carry the existing phase distinctions into the execution-purpose field, link each shrink execution to its probe, and provide an entry point for explicit examples run outside the engine. Preserve repeated event values in order while keeping scalar summaries in `features`. Today a later value for the same event label overwrites the earlier one in the emitted case. [Case serialization](libhegel/src/observability.rs)

## Stateful traces

The engine already selects rules and decides when to check invariants. Collection still needs machine identities within each case, declarations including rules that never ran, and an ordered trace of selections, precondition skips, body entries, and outcomes. For each invariant, record reached sampling opportunities, selections, and calls by check kind. Frontends need to report when bodies start and finish and whether they fail, reject, or are interrupted. [State-machine API](libhegel/include/hegel.h)

For concurrent cases, record workers, rounds, time intervals, peak active bodies, time with at least two active bodies, and partial intervals. Deliver one case record for the whole property execution after its workers have joined or unwound, even if the property ran multiple machines.

## Configuration and frontend support

Provide `summary`, `cases`, and `detailed` capture levels across frontends, with summary-only capture as the enabled default. Native capture currently writes cases and statistics into shared daily files under `.hegel/observed/`. Add the configurable destination, profile settings and precedence, unique names for parallel runs, and separate opt-in for rendering inputs and failure diagnostics. Expose host-supplied sinks in browser frontends and check that frontends report equivalent outcomes and events. The engine reads the file, coverage, and choice flags on first use and caches them for the process. Callback registration remains dynamic. [Current capture interface](libhegel/include/hegel.h)

## Capture overhead

The OCaml frontend measures top-level draws in elapsed wall time. A GC pause during a draw contributes to its `generate:<name>` duration. The frontend does not measure `overall:gc`, so a consumer cannot recover GC-exclusive draw time from the record.

With observability and terminal statistics disabled, a one-case release run on arm64 macOS took about 15 ns longer than the pre-port engine (`3f1fcd1fc`), a median difference of 0.65% across 12 paired measurements after warm-up. Caching the environment flags saved about 154 ns at run creation. The engine still captures the start time and property identity so a callback attached after run creation can report both. [Run initialization](libhegel/src/observability.rs)

The RFC still calls for measuring summary and detailed capture with recording enabled, especially during shrinking, where recording time consumes part of the wall-clock budget. [RFC overhead discussion](https://github.com/hegeldev/internal-rfcs/blob/d3e6b2aeeb089762b2e248cf69b1492458dc8f77/0002-libhegel-observability.md)

## Tooling and verification

Publish the case and companion schemas, field reference, and example files. Validate captures against the Hegel schema and Tyche's parser. Exercise an ordinary round-trip property across generation and replay and reproduce the issue #98 shrink profile. Prototype the viewer with ordinary, sequential stateful, and concurrent cases. Viewer release timing, generated-only capture, aggregate-only stateful counts, and cross-case machine identity remain open in the draft. [RFC rollout](https://github.com/hegeldev/internal-rfcs/blob/d3e6b2aeeb089762b2e248cf69b1492458dc8f77/0002-libhegel-observability.md#rollout-and-verification)
