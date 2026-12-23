# Changelog

## 0.53.10 - 2026-12-23

This patch fixes `hegel_generate_float` to return `HEGEL_E_INVALID_ARG` when `smallest_nonzero_magnitude` or exclusive infinite bounds (`exclude_min` on `+inf`, `exclude_max` on `-inf`) leave no valid float.

## 0.53.9 - 2026-12-23

This patch makes a seed generate the same test cases on every target. The engine's random generator was xoshiro256++ on 64-bit targets but a different generator on 32-bit ones (armhf, i386, Wasm), so a seed reproduced a run only on targets of the same word size. It is now xoshiro256++ everywhere. Seeded runs on 64-bit targets are unchanged; on 32-bit targets a seed now generates different test cases than it did before.

The shrinker's integer and float searches now also step through 64-bit ranges on 32-bit targets, where they were limited to 32 bits, so shrinking reaches the same results there as on 64-bit targets.

## 0.53.8 - 2026-12-19

This patch adds `hegel_antithesis_setup_complete`, which tells [Antithesis](https://antithesis.com/) that setup is over and, on tenants running Antithesis 69 or later, waits until the first Antithesis rollout starts, which marks the start of the fuzzing campaign. Everything a driver does before the call runs once and is shared by every timeline, and everything after it runs afresh in each timeline. Outside Antithesis the call does nothing, and on older tenants or under `snouty validate` it reports setup complete and returns at once.

libhegel now sends its Antithesis events, assertions and setup complete, through libvoidstar's `fuzz_json_data` and `fuzz_flush`, as the Antithesis SDKs do, and falls back to appending them to `$ANTITHESIS_OUTPUT_DIR/sdk.jsonl` when libvoidstar cannot be loaded. A failure to report setup complete is logged rather than raised, as a failure to report an assertion already was.

## 0.53.7 - 2026-12-15

This patch improves the performance of writing observability records to disk. Runs that cross midnight now write all records and the summary under the UTC date the run started.

Hegel also skips more redundant test cases during shrinking and can find smaller integers when the values that trigger a failure fall into separate ranges.

## 0.53.6 - 2026-12-14

This patch adds per-test-case JSON observations and end-of-run statistics.
Turn on the new `observability` setting (`hegel_settings_set_observability`,
`observability = "default"` in `hegel.toml`, or `HEGEL_OBSERVABILITY=1`) to write
dated JSON Lines files under `.hegel/observed/`, or give it a directory
instead (`observability = "records"`, or `HEGEL_OBSERVABILITY=records`) to
write them there. Register a callback with
`hegel_run_set_observability_callback` to receive records in memory.
Use `hegel_add_observability_callback` to listen across runs on the current
thread or all threads. Listeners receive the same records as files and
per-run callbacks, including the shrinker’s verdict when the run advances.

By default the engine records the generate and target phases.
The `observability_phases` setting (`hegel_settings_set_observability_phases`,
or `HEGEL_OBSERVABILITY_PHASES`) takes the same phase names as `phases` to
choose others. Each reproduced final failure gets a separate record with
`how_generated` set to `minimal failing test case` and a null phase, regardless
of the selected phases. It does not count toward the statistics. Other
replays and blob reproductions are excluded.

A shrink-phase record names the shrink pass invocation that ran it in
`metadata.shrink`: the pass, its sweep, an invocation number counting pass
invocations in order, and a candidate number within that invocation. It also
says whether the candidate was a full choice sequence or a prefix the test
extended (`kind`), whether the test's choices drifted from the candidate
(`misaligned`), and whether the shrinker adopted the result (`accepted`).
`hegel_test_case_wants_observation` tells a frontend whether to send a test
case's arguments and optional `generate:<name>` timings.
Cases excluded by the phase filter require no observation data.

Set `HEGEL_EXPERIMENTAL_OBSERVABILITY_CHOICES=1` to include choice nodes
and spans in observed cases. Any other value leaves them disabled.

The printed `show_statistics` report and the final observability summary now
share phase runtimes, case counts, events, nondeterminism replay counts,
shrink results, target scores and the reason the run stopped. A phase reports
time spent drawing data only when every case supplied a draw timing.

## 0.53.5 - 2026-12-08

This patch fixes `show_statistics` so the nondeterministic handling line only appears when the run used nondeterministic handling.

Unsatisfiable run errors now include the test function's name when the frontend supplies a test location.

## 0.53.4 - 2026-12-07

This patch stops the values of span labels from changing what a seed generates ([#127](https://github.com/hegeldev/hegel/issues/127)). When generation mutates a test case by copying one span's choices over another span with the same label, it chose which label to work on in an order that followed the labels' hashes. A frontend derives labels from names, so renaming a type or a composite generator, or in Rust reformatting the body of a `compose!`, gave a seeded run different test cases. The labels are now taken in the order they first appear in the test case.

The test cases a given seed generates change once with this release.

## 0.53.3 - 2026-12-01

This patch fixes a wrong bounds check in `hegel_generate_float` which failed with an internal error on the range `[0.0,-0.0]`. It is now rejected with `HEGEL_E_INVALID_ARG`.

## 0.53.2 - 2026-11-24

This patch makes shrinking run the test function much less often. The mutation shrink pass now gives up on a candidate after five of its random continuations in a row run out of data.

## 0.53.1 - 2026-11-20

This patch sets a lower bound of 1% for the probability of checking a sampled invariant. Previously, the probability was always
1 / step_count, so using a very large step count, such as in Antithesis, meant sampled invariants almost never ran.

## 0.53.0 - 2026-11-19

This release changes the signatures of `hegel_generate_time`, `hegel_generate_datetime` and `hegel_generate_date`. The first two take a `precision` argument, a `hegel_precision_t` from `HEGEL_PRECISION_NANOSECONDS` to `HEGEL_PRECISION_HOURS`, and draw a time of day that is a whole number of those units, so a frontend whose type holds microseconds or milliseconds draws exactly the values it can hold instead of truncating afterwards. `hegel_generate_date` takes a `hegel_date_options_t` handle, which may be NULL, from `hegel_date_options_new`, with `hegel_date_options_set_weekdays` and `hegel_date_options_set_months` restricting the draw to a bit set of weekdays or months (a drawn day is moved to the nearest allowed day inside the bounds rather than rejected, and bounds holding no allowed day are an argument error); release it with `hegel_date_options_free`.

```c
// before
hegel_generate_time(ctx, tc, min, max, &out);
hegel_generate_datetime(ctx, tc, min, max, &out);
hegel_generate_date(ctx, tc, min, max, &out);

// after
hegel_generate_time(ctx, tc, min, max, HEGEL_PRECISION_NANOSECONDS, &out);
hegel_generate_datetime(ctx, tc, min, max, HEGEL_PRECISION_NANOSECONDS, &out);
hegel_generate_date(ctx, tc, min, max, NULL, &out);
```

Passing `HEGEL_PRECISION_NANOSECONDS` and `NULL` draws from the same set of values as before. Which of them a short run reaches has changed: the date and time draws now target the calendar's own interesting values in one draw of twenty on average, so the leap days nearest the bounds, the year boundaries, the 2038 and 2106 overflow days, ISO week 53 and the last nanosecond of a day are reached by a short run.

It also bundles the IANA time zone database and adds draws of every date and time value the frontends had been building for themselves:

`hegel_tzdb_version(ctx, out_version)` reports the IANA release bundled in libhegel, such as `"2026e"`, as a static string. The bundled database is what every zone draw and query reads until a zone source (described at the end of these notes) is set, and it stays the source of the zones' shrink order and feature tags after that.

`hegel_timezone_resolve(ctx, name, civil, out)`, `hegel_timezone_offset_at(ctx, name, timestamp, out)` and `hegel_timezone_info(ctx, name, out)` query the process's default zone source, which is the bundled database unless `hegel_set_default_zone_source` changed it: the first classifies a wall-clock time in a zone as unique, in a gap or in a fold (`hegel_timezone_kind_t`), with the offsets on either side and the instant it resolves to under the usual rule (a gap time read with the pre-transition offset, the earlier instant of a fold); the second reports the offset, DST flag and abbreviation in force at an instant; the third says whether a name is known, which primary zone it resolves to, its shrink rank and its feature tags as `HEGEL_TIMEZONE_TAG_*` bits. Names are matched exactly as the zone source spells them (the bundled database as IANA does), with `Etc/Unknown` as the zone whose offset is unknown. These are queries rather than draws, so a frontend can check a generated value without a capable native date library.

`hegel_generate_timezone(ctx, tc, spec, out_result)` draws a time zone name from a `hegel_timezone_spec_t`, a handle made by `hegel_timezone_spec_new` and released with `hegel_timezone_spec_free`: by default every name of the zone source with links such as `Asia/Calcutta` included and legacy names such as `EST5EDT` excluded, or an explicit list set with `hegel_timezone_spec_set_names`, with `hegel_timezone_spec_set_links`, `hegel_timezone_spec_set_legacy` and `hegel_timezone_spec_set_unknown` switching the link and legacy names and `Etc/Unknown`, and `hegel_timezone_spec_set_opaque` admitting a listed name the zone source lacks as a zone the frontend evaluates itself. The setters can be called in any order: each reports only a bad argument of its own, and `hegel_timezone_spec_validate` reports what a draw from the spec as it stands would reject, such as a listed name the zone source lacks, so a frontend can report a bad generator where it is built rather than at its first draw. Half the draws are uniform over the allowed names and half weighted by the zones' feature tags, so a zone with a rare feature is drawn at a rate a short run reaches. The name is stored in the choice sequence and the database as written, so a saved failure means the same zone on every machine. A name shrinks down the rank ladder `hegel_timezone_info` reports, to `UTC` when it is allowed: real zones with a whole-hour offset and at most a simple daylight-saving rule come first, then the other real zones, then the `Etc/GMT` family and last the legacy names, so a failure shrinks to a zone a reader recognises; a stored name the spec no longer allows replays as the lowest-ranked allowed one.

`hegel_generate_zoned_datetime(ctx, tc, tz_spec, zoned_spec, out_value, out_zone)` draws a zone from a time zone spec and a wall-clock time in it within the bounds of a `hegel_zoned_spec_t`, a handle made by `hegel_zoned_spec_new` and released with `hegel_zoned_spec_free`, reporting in a `hegel_zoned_datetime_t` the civil fields, the offset, whether the wall time is unique, skipped or repeated with the offsets on either side, the fold and the instant. `hegel_zoned_spec_set_civil_bounds` and `hegel_zoned_spec_set_instant_bounds` bound the draw on the wall clock or the instant (a spec given both is an argument error, which `hegel_zoned_spec_validate` and every draw report), `hegel_zoned_spec_set_precision` sets the unit the time of day is counted in, `hegel_zoned_spec_set_imaginary` chooses whether a skipped wall time is reported or moved to the first wall time after the gap, and `hegel_zoned_spec_set_ambiguous` chooses whether a repeated wall time means either instant, decided by a drawn fold, or always the earlier or the later. One draw in twenty on average targets a transition of the zone, so gap times, both folds and the exact boundary instants are reached; a value shrinks down the zone ladder and then toward 2000-01-01T00:00 within the bounds. A drawn zone with no value in the bounds rejects the test case with `HEGEL_E_ASSUME`, and bounds in which no allowed zone has a value are an argument error. Bounds that hold no value at the precision whatever the zone (civil bounds with no wall time at it, or instant bounds with no instant at a precision of a second or finer, such as 1 ns to 999 ns at microseconds) are an argument error that `hegel_zoned_spec_validate` reports too.

`hegel_generate_zoned_datetime_for_zone(ctx, tc, source, name, zoned_spec, out_value)` makes the same draw in a zone the caller names, resolved against `source` or, when that is NULL, the default zone source. It records what `hegel_generate_zoned_datetime` records after its zone, so a frontend that cannot be called back while the engine draws can draw the name with `hegel_generate_timezone`, supply that zone's data, and then draw the value, and a frontend whose user fixed the zone need not build a one-name spec.

`hegel_generate_timestamp(ctx, tc, min, max, precision, out)` draws an instant as a `hegel_timestamp_t` of seconds since the Unix epoch and nanoseconds, within the civil range of years ±999,999, shrinking toward 2000-01-01T00:00:00Z and targeting the Unix epoch, the 32-bit and 64-bit boundaries, the leap-second boundaries and the transitions of every bundled zone.

`hegel_generate_offset(ctx, tc, min_seconds, max_seconds, granularity, allow_unknown, out)` draws a UTC offset as a `hegel_offset_t` within ±25:59:59 that is a whole number of hours, quarter-hours, minutes or seconds (`hegel_offset_granularity_t`), shrinking toward zero and targeting the offsets any bundled zone has ever used, so `+05:45`, `+12:45` and `-00:44:30` appear. With `allow_unknown` the draw can yield the unknown offset (RFC 3339's `-00:00`), reported with `known` false, which shrinks to a known one.

`hegel_generate_duration(ctx, tc, min, max, precision, out)` draws a signed duration as a `hegel_duration_t` of `i64` seconds and nanoseconds of the same sign, shrinking toward zero.

`hegel_generate_span(ctx, tc, spec, out)` draws a calendar span, a `hegel_span_t` with a value for each of years, months, weeks, days, hours, minutes, seconds, milliseconds, microseconds and nanoseconds, from a `hegel_span_spec_t` built with `hegel_span_spec_new`, `hegel_span_spec_set_unit_bounds` for each unit to enable and `hegel_span_spec_set_sign` (in either order, with `hegel_span_spec_validate` reporting a spec no draw could satisfy), which picks one sign for every unit (`HEGEL_SPAN_SIGN_UNIFORM`, as a jiff `Span` or Temporal `Duration`), a sign per unit (`HEGEL_SPAN_SIGN_MIXED`, as a java `Period`) or magnitudes only (`HEGEL_SPAN_SIGN_NONNEGATIVE`); release the spec with `hegel_span_spec_free`. A span shrinks to all zeros.

`hegel_validate_date`, `hegel_validate_time`, `hegel_validate_datetime`, `hegel_validate_timestamp`, `hegel_validate_offset` and `hegel_validate_duration` take the arguments of the draw each is named after, without the test case and the out pointer, and return `HEGEL_E_INVALID_ARG` with the message that draw would report for them, or `HEGEL_OK`. They make no draw, so a frontend can report an invalid bound or precision where a generator is built rather than at its first draw, as the `_validate` functions of the specs do.

`hegel_format_date`, `hegel_format_time`, `hegel_format_datetime`, `hegel_format_timestamp`, `hegel_format_offset`, `hegel_format_duration`, `hegel_format_span` and `hegel_format_zoned_datetime` return the text of a value as a `hegel_owned_string_t`, so a counterexample reads the same from every frontend and no frontend writes the rules again. Dates and times are ISO 8601 (`2024-03-10`, `02:30:00.5`, a year outside 0 to 9999 as `+010000` or `-000001`), a timestamp is its UTC datetime and `Z`, an offset is `+05:30` or `-00:44:30` with `-00:00` for the unknown one, a duration is `PT1H30M5.5S`, a span is `1y 2mo 3d` (`-3d 4h` when every unit is negative, `-3d +4h` when the signs differ), and a zoned datetime is an RFC 9557 string such as `2024-03-10T02:30:00-04:00[America/New_York][gap]`, with `[gap]` or `[fold=N]` appended to a skipped or repeated wall time and `Z[Etc/Unknown]` for the unknown zone. The engine's own diagnostics print the new draws the same way.

It also adds zone sources, so that zone draws and queries can target and classify against the time zone data the code under test uses rather than the bundled copy. `hegel_zone_source_new(ctx, out_source)` makes an empty `hegel_zone_source_t` (and `hegel_zone_source_bundled` a handle on the bundled database), released with `hegel_zone_source_free`. A source takes a zone's data as a TZif file (`hegel_zone_source_add_tzif`), as fields in a `hegel_zone_data_t` (`hegel_zone_source_add_zone`), or from an offset oracle the engine probes over a range of years (`hegel_zone_source_add_oracle`, with a `hegel_zone_oracle_t` of `hegel_zone_offset_fn_t` and `hegel_zone_next_transition_fn_t` callbacks), holding the last offset or inferring a yearly rule beyond them as the caller chooses with `hegel_zone_after_t`. `hegel_zone_source_add_link` adds a link, and `hegel_zone_source_declare` with `hegel_zone_source_set_loader` declares names whose data a `hegel_zone_loader_t` callback supplies the first time a draw or query needs it, so only the zones drawn are loaded. `hegel_zone_source_set_loader` also takes a `hegel_zone_loader_release_t`, which the engine calls exactly once with the loader's `user_data` when it drops the loader (on its replacement or removal, when the last reference to the source goes, or when the call fails), so a frontend can free the loader's state there. `hegel_set_default_zone_source` sets the process-wide default, the bundled database until it is set: a time zone spec reads it when `hegel_timezone_spec_new` creates the spec and keeps that source whatever the default becomes later, and the queries read it at each call. `hegel_timezone_spec_set_source` attaches a source to one spec, overriding the default. `hegel_timezone_resolve_in`, `hegel_timezone_offset_at_in` and `hegel_timezone_info_in` query a given source. A name the bundled catalogue has keeps its flags, tags and rank whatever source supplies its data; a name it lacks is a real zone with the last rank and tags computed from its data. A callback returns an `int32_t`, 0 for success and anything else for failure, with its message set by `hegel_context_set_error`, and the draw, query or upload that called it fails with that message as an argument error. `hegel_zone_source_name_count` and `hegel_zone_source_name` list the names a source knows, the bundled one's included, in ascending byte order. `hegel_zone_source_set_version` and `hegel_zone_source_version` record and read a source's release, which failure output does not report; `hegel_tzdb_version` stays the bundled release. With no source set, every draw and query behaves as it did against the bundled database.

## 0.52.0 - 2026-11-18

This release makes the engine responsible for printing a test case's output, which keeps the memory of a long-running test case flat at every verbosity and lets a verbose run print a state machine round by round.

A test case's document is now printed by the engine, through the output callback of its run (or of `hegel_test_case_from_blob`), as soon as nothing can change it: a verbose run streams it, and a test case stamped for capture keeps it, with its diagnostic, as the report of its failure. Frontends migrate as follows:

- `hegel_test_case_should_capture` is replaced by `hegel_test_case_wants_output`, which says whether the engine will use what the test case prints, and the new `hegel_test_case_wants_detail`, which says whether it will use a failure's full diagnostic. Print draws and notes only when the first is true, and render a stack trace or backtrace only when the second is. A quiet run prints and keeps nothing, but its stamped test cases still want output, so a frontend raising a failure's exception keeps the one from the latest failing test case that wanted output.
- `hegel_mark_complete` takes a failing test case's `summary` and `detail` after its `origin`: `summary` is one line (the error's type and message, the location in the test when known), printed after the test case in a verbose run; `detail` is the complete diagnostic, printed at debug verbosity and kept for the failure report. All three are NULL for any other status. `hegel_mark_complete` now rejects a call that leaves out what the engine needs — a failure without an origin, a summary when output is wanted, a detail when detail is wanted, a summary with a newline, or any of them for a test case that did not fail — and a rejected call completes nothing. It also rejects a call on a clone: only the test case's root handle completes it, so that everything the engine prints for a test case happens on one thread, in order. A clone's completion used to be accepted, the first call from any handle winning.
- Read what each failure's test case printed from the new `hegel_failure_output`, and its detail from the new `hegel_failure_diagnostic`, instead of keeping captures per origin, and show them with the failure.
- A NULL output callback now means no destination: the engine prints nothing and renders as it does at normal verbosity, so verbose and debug cost nothing when nobody would see them, while the failure report keeps its data. Pass the new `hegel_output_stderr` to write to stderr; a host that cannot take a function's address (WebAssembly) gets it from `hegel_output_stderr_callback`.
- `hegel_printer_resolve` and `hegel_printer_value` now refuse a test case's printer; documents from `hegel_printer_new` are unchanged. Completing a test case seals its document.
- A verbose run's "Test case stopped" lines are printed by the engine.
- The output callback of `hegel_run_start` and `hegel_run_start_blob` must stay valid until `hegel_run_free` returns (freeing a run completes a test case still in flight, which may print), and that of `hegel_test_case_from_blob` until the test case completes.
- The WebAssembly module imports a third host function, `hegel_host.stderr_write(ptr, len)` (`hegel_host_stderr_write` in the static archive), which `hegel_output_stderr` writes through: it receives the bytes of each line, the text and its newline possibly in separate calls.
- `hegel_test_case_printer` now refuses a `max_width` different from the document's once the engine has printed part of the test case's output, since the rest would be laid out at a different width.

It also fixes the layout of a line that follows a block ending in a hard break: when that line started with a breakable (or another token whose layout waits for what follows), it could break as if it were still indented by the block.

## 0.51.6 - 2026-11-16

This patch fixes the memory a long-running test case keeps for the output regions of its test-case handles. Every `hegel_test_case_clone` and `hegel_test_case_block` handle opens a region in the test case's document, and these regions were kept until the test case ended, so a concurrent state machine that never stops, such as a `#[hegel::main]` workload in Antithesis, grew without bound. A region that holds no output is now freed when the last handle writing into it is freed.

## 0.51.5 - 2026-11-13

This patch adds `hegel_pause_faults` and `hegel_unpause_faults` to the C ABI. A frontend brackets each stateful invariant declared with `pause_faults` with this pair, so that inside [Antithesis](https://antithesis.com/) no fault lands in the middle of the check. Antithesis names its fault-control program in the `ANTITHESIS_FAULT_CONTROL` environment variable: `hegel_pause_faults` runs that program with `--pause`, `hegel_unpause_faults` runs it with `--unpause`, and each waits for it to exit. When the variable is unset, or names nothing that exists, both calls do nothing, so a test declaring `pause_faults` runs the same outside Antithesis. A program that exists but cannot be run, or exits with a non-zero status, fails the call with `HEGEL_E_INVALID_ARG`, and `hegel_context_last_error` names the program and what went wrong.

## 0.51.4 - 2026-11-13

This patch fixes two cases where a failing test reported a recursive value that was not fully shrunk.

A recursive value whose branches may hold a single child, such as a tree of lists of one or two subtrees, could shrink to a branch of two children when a branch of one was also a failure. And a value found after the engine had abandoned earlier attempts at drawing it, most often one with large collections at every level, could be reported with much of its original data intact, because shrinking spent its whole budget on the abandoned attempts.

## 0.51.3 - 2026-11-13

Internal refactoring of two error paths, with no change in behavior.

## 0.51.2 - 2026-11-13

Internal refactoring.

## 0.51.1 - 2026-11-10

This patch stops a run of a single test case inside Antithesis (detected from `ANTITHESIS_OUTPUT_DIR`), with no database to save a failure to, from recording the choices its test case makes. This is the configuration of a long-running workload, where the record of an hours-long test case grew without bound.

A failure of such a run is now reported from its one execution: it is not shrunk or replayed, the test case is not stamped for capture, and the failure has no reproduce blob.

## 0.51.0 - 2026-11-09

This release lets a long state-machine run explore more than one configuration. Until now a test case drew its value distribution, each worker's set of enabled rules, and its concurrency level once, at the start. A `#[hegel::main]` binary, which runs a single test case, kept that configuration for its whole life. At the start of each round, a state machine now redraws all three with probability 1/50.

To let the concurrency level change between rounds without starting or stopping threads, the meaning of the concurrency values in the C ABI changes:

* `hegel_state_machine_start` now writes `max_concurrency` into `*out_concurrency`. The caller runs that many workers for the whole test case.
* `hegel_state_machine_next_group` takes a new `out_concurrency` parameter, which receives the round's concurrency level. That many workers, chosen by the engine, are handed rules. The others get `HEGEL_STATE_MACHINE_DONE` from `hegel_state_machine_next_rule`.

Before:

```c
hegel_state_machine_next_group(ctx, tc, machine, &group);
```

After:

```c
hegel_state_machine_next_group(ctx, tc, machine, &group, &concurrency);
```

## 0.50.0 - 2026-11-03

This release changes how a state machine is declared through the C ABI to allow rules to belong to multiple concurrency groups.

`hegel_new_state_machine` no longer takes the rules and invariants. It now creates an empty machine, and the caller declares each rule with `hegel_state_machine_add_rule` and each invariant with `hegel_state_machine_add_invariant`. The caller is responsible for calling `hegel_state_machine_start` once all rules and invariants have been declared. Rules and invariants are numbered in declaration order from 0, which is what `hegel_state_machine_next_rule` and `hegel_state_machine_should_check_invariant` use. No rule or invariant may be added after `hegel_state_machine_start`, and no round may be driven before it; both are `HEGEL_E_INVALID_ARG`.

Before:

```c
hegel_new_state_machine(ctx, tc, rule_names, rule_groups, rule_weights, num_rules,
                        invariant_names, invariant_always_check, num_invariants,
                        1, 4, 50, &machine, &concurrency);
```

After:

```c
hegel_new_state_machine(ctx, tc, 1, 4, 50, &machine);
hegel_state_machine_add_rule(ctx, tc, machine, rule_names[0], 1.0, groups, num_groups);
hegel_state_machine_add_invariant(ctx, tc, machine, invariant_names[0], false);
hegel_state_machine_start(ctx, tc, machine, &concurrency);
```

## 0.49.0 - 2026-10-28

This patch adds `HEGEL_MAX_SIZE_DEFAULT`, which a frontend passes as the `max_size` of `hegel_string_generator_text` or `hegel_generate_bytes` when the user gave no maximum, or of `hegel_new_collection` for a collection that builds text or bytes, such as text whose characters come from an arbitrary generator. libhegel then applies its default of 100, or `min_size + 100` when `min_size` is above 100, so every frontend's text and binary generators share one default instead of each hard-coding its own. `UINT64_MAX` still means no upper bound. The sentinel is `UINT64_MAX - 1`, so that value is reserved: a frontend passing a user's explicit maximum should pass `UINT64_MAX` for anything at or above `HEGEL_MAX_SIZE_DEFAULT`, which no allocation could reach anyway.

It also adds `HEGEL_FILTER_ATTEMPTS`, the number of times a filtered generator draws a value before it rejects the test case (3), so that every frontend's `filter` uses the engine's number.

It also adds `hegel_settings_set_from_string`, which sets one setting from its `hegel.toml` key and a value given as text, in the vocabulary `hegel.toml` uses for that key, with these spellings for values that are not strings there: integers as decimal digits, optionally after a `+` (no `_` separators or `0x` prefix), booleans as the `HEGEL_*` environment variables take them, and lists such as `phases` and `suppress_health_check` as comma-separated names. A frontend's command-line interface can pass each flag through it, so every setting is settable from the command line without the frontend knowing each setting's vocabulary. `unbounded_choices` and the database key (`database_key`) are settable this way too; only the test location, which has four parts, still needs `hegel_settings_set_test_location`.

It also moves the splicing of explicit grammar terminals into libhegel. A frontend drawing a grammar string whose explicit terminals take values from the user's own generators now starts a draw with `hegel_grammar_draw_new`, calls `hegel_grammar_draw_next` to learn which terminal needs a value next, draws that value and hands it over with `hegel_grammar_draw_provide`, and reads the finished string with `hegel_grammar_draw_result` once `hegel_grammar_draw_next` returns `HEGEL_E_NOT_FOUND`:

```c
hegel_grammar_draw_t *draw;
hegel_grammar_draw_new(ctx, grammar, 0, &draw);
size_t terminal;
hegel_result_t rc;
while ((rc = hegel_grammar_draw_next(ctx, tc, draw, &terminal)) == HEGEL_OK) {
    /* draw a value for explicit_names[terminal] */
    hegel_grammar_draw_provide(ctx, draw, value);
}
if (rc == HEGEL_E_NOT_FOUND)
    hegel_grammar_draw_result(ctx, draw, &string);
hegel_grammar_draw_free(ctx, draw);
```

libhegel replaces each placeholder marker with its value, keeps the whole string, values included, under the size cap by drawing it again with less room for the grammar's own text when the values overflow it, and rejects the test case after `HEGEL_FILTER_ATTEMPTS` attempts that do not fit, so a frontend no longer reimplements any of this. The draw's `max_size` is read as `hegel_generate_grammar` reads its own: 0 means the grammar's cap, and a cap below the grammar's smallest string or above its cap is read as that. A draw belongs to the choice stream of the test-case handle it is first advanced with: `hegel_grammar_draw_next` accepts that handle and its block handles from `hegel_test_case_block`, returns `HEGEL_E_INVALID_ARG` for a handle on another stream (a clone, or a later test case's handle), and a draw handle used from two threads at once returns `HEGEL_E_CONCURRENT_USE`. `hegel_generate_grammar` and `hegel_grammar_placeholder` still work as before.

The header's list of constructors and their matching frees now includes `hegel_settings_new_for_profile`, `hegel_new_recursion` and the new grammar draw functions, and the documentation of `hegel_stop_span` no longer claims that libhegel retries a discarded span itself: the caller draws again.

It also makes the `unbounded_choices` setting reachable the way the other settings are: profiles in `hegel.toml` accept an `unbounded_choices` key (a boolean), and the `HEGEL_UNBOUNDED_CHOICES` environment variable (`true`, `1` or `yes`, or `false`, `0` or `no`) sets it over the resolved profile. Previously it could only be set through `hegel_settings_set_unbounded_choices` or carried by a registered profile.

It also moves the policy of a frontend's `repeat` loop (run the body as many times as the engine wants, so that a failure shrinks to the fewest repetitions) into libhegel, as four new functions over a `hegel_repeat_t` handle. A frontend starts the loop with `hegel_new_repeat`, asks `hegel_repeat_more` before each repetition whether to run another, tells the engine with `hegel_repeat_failed` when a repetition failed before it lets the failure propagate (a repetition that only fails an assumption is skipped, and needs no call), and releases the handle with `hegel_repeat_free`:

```c
hegel_repeat_t *repeat;
hegel_new_repeat(ctx, tc, &repeat);
bool more;
while (hegel_repeat_more(ctx, tc, repeat, &more) == HEGEL_OK && more) {
    /* note "// Repetition #N", run the body on a block of tc */
    if (/* the body failed */) {
        hegel_repeat_failed(ctx, tc, repeat);
        /* rethrow */
    }
}
hegel_repeat_free(ctx, repeat);
```

The choices the engine makes are the ones the Rust frontend's own loop used to make, so a reproduce blob printed by an earlier release still replays once a frontend switches to these functions.

It also renames the type of the recursion handle in the header from `HegelRecursion` to `hegel_recursion_t`, the name the documentation and every other handle type already used. A C consumer that spelt the type out should replace `HegelRecursion` with `hegel_recursion_t`; the functions are unchanged.

It also publishes `HEGEL_RECURSION_ATTEMPTS`, the number of attempts in a row that `hegel_recursion_leaf` and `hegel_recursion_finish` may discard before the engine rejects the test case (9), which the recursion documentation had left unspecified. The documentation of `HEGEL_HC_LARGE_INITIAL_TEST_CASE` now says that the health check aborts the run, as it does, rather than warns; and the documentation of `hegel_verbosity_t` now describes what libhegel itself prints at each level rather than what a frontend might.

It also adds the environment variables the remaining per-run settings were missing, so that every setting but the per-test `database_key` and `test_location` can be changed for one run without editing the test: `HEGEL_VERBOSITY` (`quiet`, `normal`, `verbose` or `debug`), `HEGEL_BACKEND` (`default` or `urandom`), `HEGEL_REPORT_MULTIPLE_FAILURES` (`true`, `1` or `yes`, or `false`, `0` or `no`), `HEGEL_PHASES` (comma-separated phase names, or `none` for no phases) and `HEGEL_SUPPRESS_HEALTH_CHECK` (comma-separated health check names, `all`, or `none` for no checks). As with the existing variables, each applies over the resolved profile and under the setters, an empty value is ignored, and a malformed value makes `hegel_settings_new` and `hegel_settings_new_for_profile` fail with a message naming the variable.

## 0.48.0 - 2026-10-20

This release makes the string generators follow the host's Unicode version. A binding sets it once with the new `hegel_set_unicode_version`, passing a version number such as `"15.1.0"` (Python's `unicodedata.unidata_version`, say): the General Categories a text alphabet is built from, and the `\w`, `\d` and `\s`, word boundaries and case-insensitive matching of regex and grammar patterns, then follow the Unicode tables of that version rather than the engine's newest. A string drawn for a host whose Unicode is older than the engine's is classified as that host classifies it, where it could previously contain a character the host did not know yet or put in another category. The engine has tables for Unicode 14.0.0 to 17.0.0, the versions of CPython 3.11 to 3.15; the empty string selects its newest tables, which a version newer than them uses too, and a version it has no tables for is an invalid argument. The version is read when a generator or grammar is built, so a binding that never sets it gets the engine's newest tables, as before.

This release also accepts `\z` in regex patterns, the end-of-string anchor Python 3.14 added to `re` as a spelling of `\Z`, and rejects as an invalid argument a float draw whose bounds leave only an infinity while infinities are disallowed (a `min_value` of `inf` or a `max_value` of `-inf`, possibly after stepping an exclusive bound), which used to fail as an internal error.

It also fixes a shrinking regression introduced in 0.46.0. A run that reports a single failure shrinks only the smallest failure it found, but shrinking that failure can run into a different failure with a smaller example than any seen before, and the run then reported that example without shrinking it. Such a failure is now shrunk before it is reported, so the reported failure is minimal again.

## 0.47.2 - 2026-10-19

This patch updates the bug-report link in internal error messages and in the `HEGEL_E_INTERNAL` documentation to point at `https://github.com/hegeldev/hegel/issues`, where Hegel development now lives.

## 0.47.1 - 2026-10-16

This patch adds the `stop_on_first_failure` setting (`hegel_settings_set_stop_on_first_failure` / `hegel_settings_get_stop_on_first_failure`, the `stop_on_first_failure` profile key, the `HEGEL_STOP_ON_FIRST_FAILURE` environment variable; on by default). Turned off, a run uses its whole `test_cases` budget before reporting instead of stopping at the first failure: a failure replayed from the database no longer skips generation, every stored failure is replayed, and failing test cases count against the budget like valid ones, so a test that fails on every input still ends.

Every distinct failure found is persisted to the database either way. With `report_multiple_failures` off, a run that found several failures now shrinks and reports only the smallest of them and persists the rest exactly as found, where it used to shrink every one before reporting one.

## 0.47.0 - 2026-10-16

This release replaces the import callback of `hegel_grammar_new` with a grammar builder. libhegel resolves `%import` paths, and the frontend supplies file contents:

```c
/* before */
hegel_grammar_new(ctx, text, start, max_size, max_depth, alphabet,
                  explicit_names, explicit_len, import_callback, import_data, &grammar);

/* after */
hegel_grammar_builder_t *b;
hegel_grammar_builder_new(ctx, text, &b);
for (size_t i = 0;; i++) {
    hegel_string_t path;
    if (hegel_grammar_builder_file(ctx, b, i, &path) == HEGEL_E_NOT_FOUND)
        break;
    /* read `path`; pass NULL if there is no such file */
    hegel_grammar_builder_provide(ctx, b, i, &file_text);
}
hegel_grammar_new(ctx, b, start, max_size, max_depth, alphabet,
                  explicit_names, explicit_len, &grammar);
hegel_grammar_builder_free(ctx, b);
```

The frontend serves one tree of files, with no search path. Missing files fall back to bundled grammars only for absolute imports: `%import .common.WS` now requires a frontend `common.lark`. File contents must be valid UTF-8; invalid bytes are no longer replaced. See `hegel_grammar_builder_t` for path and fallback rules.

`hegel_grammar_import_t` is removed, and the new `HEGEL_E_NOT_FOUND` result code marks the end of a builder's file list.

## 0.46.0 - 2026-10-16

This release changes ordinary string arguments to borrowed `hegel_string_t` strings passed by value.

Replace a string-pointer call such as `hegel_event(ctx, tc, label)` with:

```c
hegel_string_t label_string = {label, label_len};
hegel_event(ctx, tc, label_string);
```

Release builds and Wasm CI use the current stable Rust compiler, with a required minimum of Rust 1.89. This is because 1.89 introduced an improved Wasm ABI.

## 0.45.13 - 2026-10-15

`hegel_pool_restore(ctx, tc, pool, variable_id)` puts back a variable that a consuming `hegel_pool_generate` removed from the pool, so a frontend can leave the pool as it was when the value drawn with it is thrown away unused, as a filter does with a rejected attempt. A variable that is not a consumed member of the pool is an argument error, and libhegel never puts a variable back on its own.

## 0.45.12 - 2026-10-15

This patch makes the nondeterminism caveat per failure. A run that switched to nondeterministic handling used to attach a caveat to every failure it reported, so a failure that reproduced at every replay was described as "nondeterministic failure, confirmed: failed 20 of 20 replays" because a different failure had made the run nondeterministic. `hegel_failure_caveat` is now `NULL` for a confirmed failure, or one replayed from the database, that was never seen not to reproduce: no replay miss at confirmation, reuse or report time, no verdict change on its input, and no stored nondeterministic state behind it. A failure the run did see pass keeps its caveat quoting that evidence.

## 0.45.11 - 2026-10-15

This patch fixes two skews in generation. Span mutation, which copies one span's values onto another span with the same label, no longer pairs spans whose first draws are of different kinds (such as a `one_of` index and the draw it selects, whose copied values could only collapse to the simplest value) and no longer re-runs a proposal that has already been executed, so a hundred cases over a small finite space now reach every value instead of drawing the all-zero sequence far more often than its share.

Integer ranges too wide for `i128` now draw their ordinary values with the same bit-width shape as narrower ranges, an offset from the shrink target whose magnitude spreads over the range's orders, instead of uniformly over the span; `integers(0, 10**100)` previously produced values above `10**25` about two thirds of the time. Boundary values keep their weight. Seeded runs that draw such integers, or that spend cases on span mutation, generate different values from this version on.

## 0.45.10 - 2026-10-15

This patch makes targeting start much earlier in large runs. Previously the first hill-climbing pass over `hegel_target` scores began only after half of the run's test cases, so a failure that targeting leads to with `test_cases = 10000` was found around case 5,000. Runs of 1,000 test cases or more now start optimising after a short random warm-up and interleave targeting passes with random generation on a fair-share schedule, with a pass firing early whenever random generation raises a best score, so such failures are found within a few hundred cases; smaller runs keep their single pass halfway through.

## 0.45.9 - 2026-10-15

This patch fixes `hegel_run_start_blob` replaying a reproduce blob against a test whose draws have changed. A replay that left the recorded choices (a draw whose kind or bounds no longer fit the recorded choice, or a draw past the end of the recording) used to be continued with fresh draws, so a failure the changed test happened to reach on that input was reported as the blob's failure. A replay now stops at such a divergence and counts as a miss, like a replay that passed, and the next attempt is still made, since a nondeterministic test may draw differently each time. A blob none of whose replays reproduced reports no failure, and one output line names the position, and stream, at which the test's draws left the recording. Database reuse, the report-time final replay, and `hegel_test_case_from_blob` are unchanged.

## 0.45.8 - 2026-10-15

This patch fixes integer shrinking stopping short of the minimum on some values. A bounded integer whose failing values are a sparse set of multiples, such as the multiples of six, could stall at a value none of the shrinker's moves could leave: a search over `0..=100` for a positive multiple of six reported 78 rather than 6 from about one seed in twenty-five. The shrinker now also tries dividing the distance from `shrink_towards` by each of its prime factors, which steps straight from 78 to 6.

## 0.45.7 - 2026-10-14

This patch makes `hegel_string_generator_regex` fail with an invalid-argument error, naming the pattern and the alphabet, when the given alphabet can supply no string matching the pattern (`abc` over `def`, `[^a]` over `a`, `\d` over letters, ...), and likewise for a pattern no string matches at all, such as `(?!)`. Before, the generator was built and every draw from it was rejected, so the run failed the filter-too-much health check or reported the test as unsatisfiable instead of pointing at the mistake.

## 0.45.6 - 2026-10-14

This patch makes verbose output announce every executed test case with `Running test case`, including the first, simplest input of a run and the replays of the reuse phase, which previously appeared under their phase heading with no announcement.

It also removes the Rust syntax from the health check and `Unsatisfiable` messages. They now name the check plainly ("suppress the FilterTooMuch health check with the suppress_health_check setting") and describe rejections as "rejected by assume() or a filter", since the engine does not know which did the rejecting. The `FailedHealthCheck:` and `Unsatisfiable` prefixes are unchanged.

## 0.45.5 - 2026-10-14

This patch adds `hegel_run_result_error_kind`, which reports why a run ended in `HEGEL_RUN_STATUS_ERROR` as a `hegel_run_error_kind_t` (a failed health check, a flaky or nondeterministic test under `error` strictness, an unsatisfiable test, a usage error, or an internal error) and, for a failed health check, which check as its `hegel_health_check_t` value. Bindings previously had to classify run errors by the wording of `hegel_run_result_error`, which a rewording could silently break; the message is unchanged and remains the diagnostic to attach. Either out parameter may be NULL when only the other is wanted.

```c
hegel_run_error_kind_t kind;
uint32_t check;
hegel_run_result_error_kind(ctx, result, &kind, &check);
if (kind == HEGEL_RUN_ERROR_HEALTH_CHECK && check == HEGEL_HC_FILTER_TOO_MUCH) { ... }
```

## 0.45.4 - 2026-10-13

This patch adds grammar-based string generation. `hegel_grammar_new` compiles a grammar written in the syntax of the [Lark](https://lark-parser.readthedocs.io/en/stable/grammar.html) parsing library into a `hegel_grammar_t` handle (freed with `hegel_grammar_free`), taking the start rule, size and depth caps, an alphabet string generator for the regex terminals, the names of the terminals whose values the binding supplies (each occurrence in a drawn string is the placeholder marker `hegel_grammar_placeholder` reports, for the binding to replace with a value of its own), and an import callback through which the binding supplies `%import`ed grammar files (Lark's bundled `common`, `python`, `unicode` and `lark` grammars are built in). `hegel_generate_grammar` then draws a string of the grammar into a `hegel_generate_string_result_t`, as `hegel_generate_string` does, under a cap of the draw's own below the grammar's when the binding passes one (a placeholder marker counts as no characters toward either, so a binding keeps the string with its values spliced in under the user's cap by drawing again under a smaller one), and returns `HEGEL_E_ASSUME` when it gives up on a string that lexes back as its tokens, which rejects the test case.

The engine supports the whole grammar language and generates strings Lark's Earley parser accepts, inserting `%ignore`d terminals where a lexer would skip them and avoiding strings Lark's basic lexer would read differently where the grammar allows; the design is described in the module documentation of `src/native/lark/generate.rs`, and `docs/grammar-strings.md` maps how a grammar string lives in the choice sequence. A grammar string is a single string choice holding the string itself, constrained by the grammar: a replay parses the stored string, replacing one the grammar no longer derives with its simplest string, and the shrinker edits it through its derivation.

Strings drawn from a `hegel_string_generator_regex` generator are now recorded the same way: as one string choice holding the string, constrained by the pattern. A replay keeps a stored string as long as it still matches the pattern, and the shrinker edits it within the pattern instead of re-running the generator, so a `\d` shrinks to `0` rather than to the smallest digit the old choice order happened to reach. Failures saved by earlier versions were recorded as the generator's individual draws and no longer replay through this generator; they are dropped from the database the way any stale entry is. A lookbehind of variable width, such as `(?<=a*)b`, is now rejected as Python's `re` rejects it.

The simplest-string walk for a pattern now compares alternatives and character classes in the shrinker's order (shorter first, then by each character's place in the alphabet's shrink order), instead of taking the first alternative and first character: `(?:bbbb|a)` has the simplest string `a` where it had `bbbb`, so a failure on that pattern now shrinks to `a` instead of stopping at `bbbb`. A grammar's regex terminals get the same simplest strings. These choices are local to each part of the pattern; backreferences, conditionals and assertions can prevent the result from being the smallest matching string overall.

The engine's Unicode tables, which decide what `\w`, `\d`, `\s` and `(?i)` match in regex and grammar strings and which characters a text generator's categories admit, are now Unicode 17.0 (they were 15.1), and case-insensitive matching takes its case mappings from those tables rather than from the Rust toolchain's, so it no longer depends on which Rust version the engine was built with.

A grammar repetition whose elements cannot grow, such as `"a"+`, now draws as many elements as its size budget allows instead of a log-uniform count, so its strings are spread across the size range like a recursive grammar's rather than clustering near the minimum.

## 0.45.3 - 2026-10-13

This patch makes the urandom backend draw its entropy from the Antithesis fuzzer directly when running inside Antithesis. Each draw now calls `fuzz_get_random` from Antithesis's instrumentation library (`/usr/lib/libvoidstar.so`), the function its own SDKs take their randomness from, so the fuzzer sees every draw as a request of its own rather than inferring them from reads of `/dev/urandom`. When the library cannot be loaded, and everywhere outside Antithesis, the backend reads `/dev/urandom` as before; the `HEGEL_BACKEND_URANDOM` setting, the `workload` profile and the `backend = "urandom"` profile key are unchanged.

## 0.45.2 - 2026-10-13

This patch fixes a run whose every test case is rejected ending as passed. A run that generates no valid test case now ends with `Unsatisfiable` (an error result over the C ABI, as for a test that draws no data and rejects its only input), however the health checks are configured: with `filter_too_much` suppressed, a test whose assumptions always fail used to spend its invalid budget and pass; with `test_cases_too_large` suppressed, a test whose every case overran the choice limit did the same.

It also removes the early stop on ten consecutive already-seen rejections, which guessed that the search space was exhausted. The guess was wrong often enough to matter: a test that accepts one of seven equally likely values had its run cut short after about twenty rejections roughly one time in twenty, passing with no valid input when `filter_too_much` was suppressed and failing that health check with a message about the whole search space being filtered when it was not. Generation now runs until the test-case budget or the invalid budget is spent; a small fully-filtered space reports `filter_too_much` at the usual fifty-rejection threshold.

## 0.45.1 - 2026-10-07

This patch lets C callers pass `NULL` with a zero byte length to `hegel_string_generator_regex` to match an empty pattern. A `NULL` string buffer with a nonzero length now returns an invalid argument error.

## 0.45.0 - 2026-10-06

This release changes `hegel_string_generator_regex` to take its pattern as a UTF-8 buffer with an explicit byte length, `const uint8_t *pattern, size_t pattern_len`, in place of a NUL-terminated `const char *`. Python's `re` accepts the NUL character in a pattern, and a NUL-terminated string could not carry it, so bindings had to substitute U+FFFD and the generated strings did not match the pattern. Bindings pass the length at their one call site; the other string-generator constructors are unchanged.

It also fixes four ways the regex generator could produce a string that does not match its pattern as Python's `re` reads it, or reject a string it could have produced:

- Under `(?i)`, characters are now compared the way Python does — by their simple lowercase mapping, plus the extra equivalences of `re._casefix` such as `s` and `ſ` — so `(?i)[^k]` no longer generates the Kelvin sign `K`, `(?i)[^İ]` no longer generates `I`, and `(?i)k` can generate every character Python accepts for it.
- Under `(?a)`, case-insensitivity folds only ASCII letters, so `(?ai)À` generates `À` and never `à`, and `\d`, `\s`, `\w` and `\b` use their ASCII definitions. This also covers bytes patterns, which bindings pass with `(?a)`.
- Under `(?a)`, explicit characters and ranges outside ASCII are kept rather than dropped, so `(?a)[Ï-İ]` and `(?a)[^\x00-\xff]` generate strings instead of rejecting every attempt.
- A repetition whose body the alphabet cannot supply is generated zero times, and an alternation chooses only among the branches the alphabet can supply, instead of rejecting the attempt. `(?-i:Ā)*k` over an alphabet of code points up to 127 generates `k` rather than tripping the filter-too-much health check.

## 0.44.2 - 2026-10-06

This patch adds `hegel_printer_reflow`, which re-lays out a one-line debug representation through a printer's groups and break points. A binding that can only format a value flat — with its language's default debug formatter, such as Rust's `{:?}`, Go's `%#v`, Python's `repr`, JavaScript's `util.inspect` or a Java record's `toString` — passes the result in, and the engine recovers the bracket structure and wraps the value like one printed structurally: `Point { x: 100, y: 200 }` becomes

```text
Point {
    x: 100,
    y: 200 }
```

when it does not fit, and `main.Point{X:100, Y:200}` or `Point(x=100, y=200)` break one field per line aligned past the open delimiter. The grammar is language-agnostic — `(…)`, `[…]` and `{…}` groups with `, ` or `; ` separated items, quoted literals kept whole, and any text glued to an open delimiter kept as the group's prefix — and delimiter text is preserved verbatim, so a representation that fits on one line renders exactly as passed. Text that does not parse as that grammar is emitted verbatim, with newlines honored as hard breaks.

The call takes a `hegel_reflow_options_t` handle (`hegel_reflow_options_new` / `hegel_reflow_options_free`, or NULL for defaults). There are no settable options yet; the handle exists so that options can be added without changing the signature.

## 0.44.1 - 2026-09-28

This patch fixes `hegel_run_start_blob` to reject a blob it cannot decode. 
It now returns `HEGEL_E_INVALID_ARG`, with the message in `hegel_context_last_error`. 
No run is started. Before, it returned `HEGEL_OK`, started a run, and the run ended 
with `HEGEL_RUN_STATUS_ERROR`.

`hegel_run_start` and `hegel_run_start_blob` now also return `HEGEL_E_INVALID_ARG` when
`ANTITHESIS_OUTPUT_DIR` is set to a nonexistent directory. Before, the run started and then
ended with `HEGEL_RUN_STATUS_ERROR`, and a replay of a deterministic blob did not check the
directory at all.

## 0.44.0 - 2026-09-28

This release adds engine-side nondeterministic handling — failures confirmed by repeated replay before being shrunk or persisted, shrinking guarded by a statistical bound on how much reproduction reliability a step can trade away, unconfirmed failures still reported with a caveat — controlled by the new `nondeterminism_strictness` setting (`hegel_settings_set_nondeterminism_strictness` / `hegel_settings_get_nondeterminism_strictness`, the `nondeterminism_strictness` profile key, the `HEGEL_NONDETERMINISM_STRICTNESS` environment variable; quiet by default; error restores the old abort). Three ABI changes for frontends:

- `HEGEL_RUN_STATUS_FAILED_NONDETERMINISTIC` is retired: a failing nondeterministic run reports plain `HEGEL_RUN_STATUS_FAILED`, and its failures carry the new per-failure caveat (`hegel_failure_caveat`) quoting the run's replay evidence; NULL for a deterministic failure.
- The engine now runs every reported failure one final time before the run concludes, with the case stamped via `hegel_test_case_should_capture` (which also stamps each generation-discovered failure's first-check replays, every `hegel_run_start_blob` replay, and, under nondeterministic handling, confirmation batches, database-reuse replays, and generation cases). Clients should capture stamped cases' output per origin and report each failure from the freshest capture instead of replaying its blob after the run.
- `hegel_test_case_is_nondeterministic` is renamed to `hegel_test_case_should_capture`, with no compatibility shim: the stamp marks an execution the client should capture, not a nondeterministic one. Bindings compiled against the old header get a compile-time error on their next header sync.

Concurrent state machines (a concurrency bound above 1) now run under nondeterministic handling instead of a separate regime: creation always succeeds rather than rejecting the run's first test case, the "Concurrent state machine detected" notice is gone, and concurrent failures are confirmed, shrunk, and carry reproduce blobs and caveats like any other nondeterministic failure.

Reproduce blobs for nondeterministic failures use a new self-identifying format carrying the counterexample as a graph of the failing runs merged by their span structure, replayed as one test case; older engines safely reject the new one. The new `hegel_run_start_blob` replays a blob as a run — a nondeterministic blob replays its graph until a replay fails — and is what reproduce-failure features should use; `hegel_test_case_from_blob` still replays both formats as a single attempt.

Detection is earlier: every generation-discovered failure gets a short exact-replay check before shrinking or persistence (a miss switches the run to nondeterministic handling, or aborts under error strictness), and the same realized values concluding with a different outcome are caught as a verdict flip wherever they recur. Runs keep each origin's pre-detection failing sightings and backtrack to the reproduction boundary when detection arrives after shrinking has displaced the incumbent. Version-1 (deterministic) blobs replay with the continuation budget and a retry budget of 4.

## 0.43.7 - 2026-09-25

This patch improves float generation, so tests on floats reach overflow, underflow, cancellation and special-value bugs far more often. Building on the per-case integer mixture from 0.33.1, each test case now draws its own mixture of float categories — range endpoints, values near zero and near `±1`, subnormals, integers and half-integers, magnitudes whose sum or product overflows or underflows, NaN, `±∞`, `±0` and a handful of others — and every float in that case is drawn from it. A case that leans on one category correlates its draws, so `x + y` overflows or `x * y` underflows in a meaningful share of cases rather than almost never.

The default draw now gives every power-of-two scale the range touches an equal share, so a bounded range such as `0.0..=10.0` reaches the tiny magnitudes where cancellation bugs live instead of spending nearly every draw within a factor of a thousand of the top bound. Draws for `f32` are steered toward `f32`'s own landmarks (`f32::MAX`, `2^24`, its subnormals) rather than `f64`'s. Only fresh generation changes: the recorded choice sequence, replay and stored failures are untouched.

This patch also improves shrinking of a size drawn twice — the rows and columns of a square matrix. It is now lowered while the values it governs still vary, so the shrinker reaches the smallest failing square instead of zeroing the values first and stopping at a larger one.

## 0.43.6 - 2026-09-25

This patch improves the performance of text generators that are constructed inside the test body, which is how most tests write them. Building a text generator's alphabet from its codec, codepoint bounds, Unicode categories and included or excluded characters cost more than the draws made from it, and was repeated for every test case; the engine now shares the built alphabet between generators with the same constraints, so a test drawing one short string now runs in about half the instructions per test case.

## 0.43.5 - 2026-09-25

This patch updates the `dashu-int` dependency from 0.4.1 to 0.6.1, picking up correctness fixes and speedups in the arbitrary-precision integer backend behind the shortlex index arithmetic. The `IBig`/`UBig` API surface the engine uses is unchanged; the dependency also drops its `rustversion` build-time dependency.

## 0.43.4 - 2026-09-24

This patch moves the settings environment variables into libhegel, so every language binding reads them the same way rather than each reimplementing them. `hegel_settings_new` and `hegel_settings_new_for_profile` now apply `HEGEL_TEST_CASES`, `HEGEL_DATABASE`, `HEGEL_STATISTICS`, `HEGEL_SEED`, `HEGEL_DERANDOMIZE` and `HEGEL_PRINT_BLOB` over the resolved profile (`base` included) before returning the handle: the variables win over every profile and `hegel.toml`, and the setters called on the handle afterwards win over them. An empty variable is ignored; a malformed one fails the constructor with `HEGEL_E_INVALID_ARG` and a message naming the variable, such as `HEGEL_TEST_CASES must be a positive integer, got "lots"`.

## 0.43.3 - 2026-09-24

This patch makes opening and closing a span cheaper. A span's label is now recorded as the 64-bit value `hegel_start_span` was given rather than as text, and the engine no longer builds a set of structural-coverage labels for every span, which nothing read. A frontend that opens a span around every draw does noticeably less work per draw as a result.

## 0.43.2 - 2026-09-24

This patch improves shrinking in four situations.

Values that must stay equal to each other, such as an element's opening and closing tag, are lowered as a group. The shrinker previously gave up on the whole group when an unrelated draw happened to hold the same number, leaving the pair at `1` or `2` where `0` would do. It now retries the group split by the draws' constraints, and with each member left out in turn.

A list element whose deletion has to be paid for by a draw *after* the list — an index into the list, its declared length, a parity flag, a string with one character per element — is now deleted. The shrinker previously only paired a deletion with a change to the draw before it, so such examples kept dead elements in front of the one that mattered, and different runs of the same test settled on different numbers of them.

Two numbers bound by their product — a duration and a multiplier whose product must overflow, two floats whose difference must overflow — now shrink together. The shrinker raises the later draw to the end of its range, or by a factor of two or ten, while scaling the earlier draw down to keep the product, and then finishes the earlier draw on its own. It previously left such pairs wherever the first draw happened to stall, and could spend its whole improvement budget walking one of them down a step at a time.

An integer whose failing values are sparse multiples, such as every thousandth value, now shrinks to the first multiple. The shrinker's divisions stalled on a prime factor (`61_000` for multiples of `1000`); it now also drops every digit but the trailing zeros, in decimal and in binary.

## 0.43.1 - 2026-09-17

Internal refactoring of the engine's float draw code.

## 0.43.0 - 2026-09-16

This release adds rule weights to state machines. `hegel_new_state_machine` takes a new `rule_weights` parallel to `rule_names`:

```c
// before
hegel_new_state_machine(ctx, tc, rule_names, rule_groups, num_rules, ...);

// after
hegel_new_state_machine(ctx, tc, rule_names, rule_groups, rule_weights, num_rules, ...);
```

Pass `NULL` to keep every rule at the same weight, which is the previous behavior. Otherwise each weight must be finite and positive.

A weight is a hint about how often the engine should hand out a rule relative to the other rules of its concurrency group. It applies only on enabled rules, so relative weight of a rule depends on which other rules are enabled. The weights are not a distributional guarantee.

## 0.42.4 - 2026-09-15

This patch improves shrinking in four situations found by running Hegel against real-world bugs:

- A draw that hides later draws while it is below a threshold (for example `if n(0, 99) < 50 { draw the pick }`) can now be raised straight past the threshold, so a failing example no longer keeps an extra draw around because the draw controlling it would have to grow a long way.
- The randomised final shrink pass now hands each improvement it finds straight back to the deterministic passes instead of continuing to walk the value one step at a time, so failures with many irrelevant draws no longer exhaust the shrink budget before reaching the minimal example.
- A bounded float draw whose failing values exclude zero now shrinks to the simplest non-zero value in its range instead of stopping at an arbitrary tiny value.
- Integer shrinking now also tries dividing the value by 3, 5, 7 and 10, and tries raising one draw to its maximum while lowering another, so failures that only occur at multiples of a round number, or that trade one draw off against another, shrink further.

## 0.42.3 - 2026-09-15

This patch improves shrinking in two situations where the shrinker previously stopped well short of the minimal example.

Two integers that a test pins together (for example a pair that must differ by at most one) shrank one step at a time, alternating between the two, until the shrinker's improvement budget ran out. They are now lowered together, so such a pair reaches its minimum in a handful of steps regardless of how far away it started.

A shorter failing example that requires making one choice *less* simple — switching a `one_of` to a later, shorter alternative whose value must stay non-trivial, or flipping a boolean that replaces a collection with a single draw — was previously unreachable: the pass meant to find it proposed candidates the shrinker rejected before running them. The shrinker now runs those candidates and, when raising a choice changes the shape of the test case, also tries dropping each of the following draws to complete the switch.

## 0.42.2 - 2026-09-14

This patch raises the limit on the number of choices a single test case may make from 8,192 to 2^20 (1,048,576), and adds `hegel_settings_set_unbounded_choices` to remove it. Suppressing the `TestCasesTooLarge` health check removes it too. An unbounded test case's draws never fail with `HEGEL_E_STOP_TEST` for running out of room. The `LargeInitialTestCase` health check now measures against the configured limit rather than the fixed buffer size.

This patch also makes `hegel_pool_add` take constant amortised time. Handing out a fresh identifier used to scan every identifier the test case had already handed out, which made a test case that adds many thousands of values to pools quadratically slow.

## 0.42.1 - 2026-09-14

This patch changes how libhegel releases are tagged and named. A libhegel release is now tagged `libhegel-v<version>` and its GitHub release is titled `libhegel v<version>`, so the prebuilt binaries download from `https://github.com/hegeldev/hegel-rust/releases/download/libhegel-v<version>/<asset>`. The repository's plain `v<version>` tags now belong to the `hegeltest` crate, whose version differs from libhegel's. Earlier libhegel releases keep their `v<version>` tags and also carry `libhegel-v<version>` tags, so existing pins keep working and a binding can use one URL scheme for every version.

## 0.42.0 - 2026-09-14

This release changes the base value of `print_blob` from `false` to `true`, and removes `print_blob = true` from the `ci` profile. 
`hegel_settings_get_print_blob` now returns `true` for a handle from `hegel_settings_new` under `development`, `base`, and `workload`. 
The behavior of `ci` is unchanged.

## 0.41.1 - 2026-09-14

This patch moves the [Antithesis](https://antithesis.com/) integration into libhegel, so every language binding gets it rather than each reimplementing it.

The new `hegel_settings_set_test_location` records where the test under a settings handle lives: its source file and line, the class, module or package enclosing it, and the function name.

```c
hegel_settings_set_test_location(ctx, settings, "tests/list_tests.c", 42, "list_tests", "reversal_is_involutive");
```

Inside Antithesis (detected via `ANTITHESIS_OUTPUT_DIR`), libhegel then writes the verdict of every run started from those settings, and of every test case replayed from a blob with them, to `sdk.jsonl` in the output directory as an `always` assertion in the format Antithesis's SDKs use — identified as `<class_name>::<function> passes properties` — so the property is listed alongside the assertions in the system under test and flagged when it fails. A run that ends in a run-level error (a failed health check, say) is reported as a failure, since it is no verdict on the property. Outside Antithesis, and for settings without a location, nothing is written. Like the database key, the location is per-test identity rather than a setting, and `hegel_settings_register_profile` does not snapshot it.

## 0.41.0 - 2026-09-11

This release changes the numeric values of `hegel_verbosity_t` so that the default, `HEGEL_VERBOSITY_NORMAL`, is 0. A zero-initialized value now selects the default level
([#357](https://github.com/hegeldev/hegel-rust/issues/357)):

```c
/* before */
HEGEL_VERBOSITY_QUIET = 0, HEGEL_VERBOSITY_NORMAL = 1

/* after */
HEGEL_VERBOSITY_NORMAL = 0, HEGEL_VERBOSITY_QUIET = 1
```
RELEASE_TYPE: patch

This patch fixes an engine panic during shrinking. When the span-reordering pass ran against a test case with several groups of same-label sibling spans, and reordering one group produced an improvement that shortened the recorded span list, the pass went on to index the remaining groups with positions from the old, longer list. The run then aborted with `Engine panic: index out of bounds` instead of reporting the shrunk counterexample (re-running the test recovered via the failure database, but the first run's result was lost). Span groups are now re-validated against the current spans after each improvement, and groups that no longer exist are skipped.

## 0.40.0 - 2026-09-11

This release moves settings defaults into named profiles resolved by the engine, so every language binding shares the same `hegel.toml` configuration and default-profile selection.

Two profile names are reserved. `base` is the immutable base settings. `default` is the default profile, the one in effect when nothing names a profile: the strongest set of `hegel_set_default_profile`, `HEGEL_DEFAULT_PROFILE`, and the `default` entry in `hegel.toml`, else the detected environment (`workload` inside Antithesis, `ci` on CI servers), else `development`. Three ordinary profiles ship with the engine: `development` (empty), `ci` (derandomize, database disabled, `too_slow` health check suppressed, print reproduce blobs), and `workload` (database disabled, every health check suppressed). A custom profile without an explicit `extends` extends `default`, skipping candidates already in its chain, so it layers over the environment's profile. The shipped profiles themselves extend `base` and never layer over one another.

- `hegel_settings_new` now resolves the `default` profile and can fail with `HEGEL_E_INVALID_ARG` when a default-profile setting names an unknown profile or a discovered `hegel.toml` is malformed. Callers must check its return code.
- `HEGEL_CONFIG` names the `hegel.toml` to load directly, replacing the upward search from the working directory, for test processes that run outside the source tree. A set `HEGEL_CONFIG` that cannot be read is an error. The config is loaded once per process, and under debug verbosity each run logs which config file was loaded.
- New functions: `hegel_settings_new_for_profile`, `hegel_settings_register_profile`, `hegel_set_default_profile`, `hegel_settings_set_print_blob`, and a `hegel_settings_get_*` getter for every settings field, so frontends can materialize a resolved profile.
- `hegel_settings_set_database(ctx, settings, NULL)` now resets the database to unset, as its documentation already said, instead of leaving the previous value in place.
- The default for `report_multiple_failures` is now `false`, matching the Rust frontend's documented default.
- The shipped `ci` profile sets `print_blob`, so failing runs on CI print a reproduce blob by default.
- Inside Antithesis, health checks are suppressed by the shipped `workload` profile rather than forced off by detection. A `[profiles.workload]` delta can set `suppress_health_check`, and resolving a profile that does not extend `workload` inside Antithesis runs the health checks.

## 0.39.0 - 2026-09-11

This release removes the `hegel_label_t` enum of predefined span labels from `hegel.h`, and with it the idea that a span label means anything. A label is now an opaque `uint64_t` identifying the generator that opened the span: libhegel treats two spans with the same label as coming from the same generator — candidates for swapping, duplicating and reordering when it shrinks and mutates test cases — and does nothing else with it. This is how Hypothesis has always treated labels, and it means a new kind of generator no longer needs a new ABI constant.

Two functions derive labels, so every binding derives them the same way:

```c
uint64_t list_kind, element;
hegel_label_from_name(ctx, "mylib.list", &list_kind);
hegel_label_from_name(ctx, "mylib.integers", &element);
uint64_t parts[2] = {list_kind, element};
uint64_t list_of_integers;
hegel_label_combine(ctx, parts, 2, &list_of_integers);
```

`hegel_label_from_name` is the 64-bit FNV-1a hash of the name's bytes, so a binding may equally compute labels ahead of time. `hegel_label_combine` hashes a sequence of labels into one; passing a generator's own label followed by its components' labels gives `lists(integers())` and `lists(text())` different labels while every `lists(integers())` gets the same one, which is what lets the engine tell them apart.

Bindings that passed `HEGEL_LABEL_*` constants to `hegel_start_span` should replace each with a label derived from a name of their own choosing, prefixed with the binding's name to keep clear of libhegel's `hegel.<kind>` names, and should give each generator built from other generators a label combined from its components'. libhegel's own spans around its draws are now labelled the same way, from names such as `hegel.integer` and `hegel.feature_flag`; nothing about them was ever part of the ABI.

## 0.38.1 - 2026-09-11

This patch adds support for building the raw C ABI as `wasm32-unknown-unknown` for host integrations such as browser TypeScript and Swift. The Wasm build uses host-provided entropy and time, disables filesystem failure persistence and concurrent state machines, and is published as module and static archive release assets. The static archive uses stable C hook symbols.

## 0.38.0 - 2026-09-10

This release makes the stateful step count a per-machine parameter. `hegel_new_state_machine` takes a new `step_count` argument. `hegel_settings_set_stateful_step_count` is removed, and the engine no longer has a default step count. Frontends pass one explicitly (50 is the conventional choice). A `step_count` below 1 is rejected with `HEGEL_E_INVALID_ARG`.

## 0.37.10 - 2026-09-10

This patch adds two functions for shaping a test case's printed output without decorating every line by hand.

`hegel_test_case_block` opens a handle onto the same choice stream as an existing handle whose print region is a block nested in the parent's: every line printed or noted through it — and through the clones and blocks derived from it — is indented a given number of columns further than the parent's lines, and the indentation ends exactly with the block. This is how a binding prints the body of a stateful rule under its `Step 3: add {` heading.

`hegel_test_case_set_worker` attributes a handle's output to a concurrent worker: every line recorded through it from then on, notes and printer lines alike, is prefixed with `[worker N +X.XXXms] `, stamped with the time since the test case started at which the line was recorded. Blocks and clones derived from the handle inherit the attribution.

To make block indentation possible, a line's indentation is now written when the line gets its first content rather than at the newline that started it. Documents without blocks render exactly as before, including the padding of blank lines and of a trailing hard break.

This patch also changes when `hegel_note` appends its text. A note appended while a speculative region is open on the handle's print region — the client is mid-way through printing a drawn value, and the note comes from inside that value's generation — is now held back and appended once the outermost region closes, whether it is committed or aborted. Previously the note's lines were spliced into the value being printed. Notes appended outside a speculative region are unaffected.

## 0.37.9 - 2026-09-10

This patch fixes an encode/decode gap in the Hegel test case format where an encoder would allow a sequence that the decoder rejected ([#477](https://github.com/hegeldev/hegel-rust/issues/477)). This code path was unreachable in normal test execution so this is mostly an internal change.

## 0.37.8 - 2026-09-10

This patch fixes a memory leak in string draws. The engine memoises, per alphabet, which of its built-in constant strings fit that alphabet, and that memo was kept in a process-global table that never dropped entries for freed generators. A caller that built and freed a string generator around every draw grew without bound; the memo now lives with the alphabet and is freed with it ([#434](https://github.com/hegeldev/hegel-rust/issues/434)).

It also makes the engine's mutexes spin instead of futex-parking when built under Miri on Linux, so the test suite runs under current nightly Miri. Behaviour outside Miri is unchanged.

## 0.37.7 - 2026-09-09

The per-round continue draw of stateful test cases now stops with probability 2^-32 per round instead of 2^-16.

## 0.37.6 - 2026-09-09

This patch replaces the engine's data tree with a flat execution cache. Runs get faster — recording overhead on passing workloads drops substantially and stateful shrinking speeds up by about 40% — while the tree's main benefit, serving repeated shrink probes from memory, is kept. Cache memory is bounded at 8 MiB where the tree grew without limit.

Some behaviour moves with it. A test that repeatedly produces the same values but flips between passing and failing is now detected and fails the run as flaky, where the tree silently kept its first conclusion. Exhaustible generation spaces no longer stop the run early: `FilterTooMuch` now fires after a streak of duplicate invalid test cases, and a tiny valid space runs to the normal test-case budget. Recursive generators reach extreme depths somewhat less often.

## 0.37.5 - 2026-09-07

This patch improves how the failure database is maintained. New entries are saved before the entries they supersede are removed, so interrupting a run mid-shrink can no longer lose a failure. A shrink no longer deposits its chain of intermediate improvements into the secondary corpus, and the secondary corpus is capped at 50 entries. An entry whose bytes still serve as another failure's latest save is never deleted.

## 0.37.4 - 2026-09-07

This patch fixes a missed flakiness detection during targeting. A test whose data generation first changed shape during the targeted-search phase was silently ignored and the run carried on. It now fails the run with the usual non-determinism diagnostic, matching every other phase.

## 0.37.3 - 2026-09-07

This patch bounds zlib decompression when decoding a failure blob. A corrupt or hostile `reproduce_failure` blob could previously force an arbitrarily large allocation. Decoding now rejects payloads that inflate past 16 MiB, and the encoder falls back to the uncompressed encoding for anything that large, so every blob it emits still decodes.

## 0.37.2 - 2026-09-07

This patch fixes a crash when shrinking a failure in a flaky test. When re-executing the test produced a shorter run than the failure being shrunk, a deletion pass could panic with an index out of bounds. That shrink attempt is now rejected and shrinking continues.

## 0.37.1 - 2026-09-07

This patch suppresses `TooSlow` by default in CI, matching [Hypothesis's CI profile](https://github.com/HypothesisWorks/hypothesis/blob/13c3785854da056387aeac789300537e501a3c14/hypothesis-python/src/hypothesis/_settings.py#L759-L772). Calls to `hegel_settings_set_suppress_health_check` still replace the default.

## 0.37.0 - 2026-09-07

This release changes `hegel_new_state_machine`: it takes a new
`invariant_always_check` argument, an array of per-invariant flags parallel to
`invariant_names` (NULL for all false).
`hegel_state_machine_should_check_invariant` answers true unconditionally for
a flagged invariant, consuming no entropy, and samples the rest as before.

## 0.36.6 - 2026-09-07

A test that rejects its input via `assume()` without drawing any data can never produce a valid case. The engine now stops after one call and fails the run with `Unsatisfiable`, instead of passing. Over the C ABI this surfaces as an ordinary error result; no signatures or status values change.

## 0.36.5 - 2026-09-07

GitHub releases now include static `libhegel` libraries and `hegel.h` alongside
the existing shared libraries, making the C ABI easier to consume without
building Hegel from source.

## 0.36.4 - 2026-09-07

This patch changes the defaults `hegel_settings_new` picks when running inside Antithesis. The failure database is disabled and every health check is skipped. The notice that a concurrent state machine has made the run nondeterministic is also no longer printed inside Antithesis.

## 0.36.3 - 2026-09-04

This patch adds a new shrink pass that is able to delete regions of the test case where it would previously have got stuck.
You should see improvements in cases where there were previously redundant elements that were "obviously" deletable but that the shrinker was for some reason struggling with.

## 0.36.2 - 2026-09-04

This patch adds a shrink pass that deletes whole spans. The existing
deletion passes only try windows of up to eight choices, so a stateful step
whose rule draws and sampled invariant checks together cost more than that
could never be deleted, and shrunk rule sequences kept redundant steps
([#441](https://github.com/hegeldev/hegel-rust/issues/441)).

## 0.36.1 - 2026-09-04

This patch inverts the per-round decision drawn by `hegel_state_machine_next_group`. We were using a stop signal where we should have been using a continue signal.

## 0.36.0 - 2026-09-02

This release changes `hegel_time_t` from microsecond to nanosecond resolution. The `microsecond` field (in `[0, 999999]`) is now `nanosecond` (in `[0, 999999999]`). `hegel_generate_time` and `hegel_generate_datetime` now also draw whole nanoseconds.

## 0.35.0 - 2026-09-02

This release removes single-test-case mode from the C ABI: the `hegel_mode_t` enum and `hegel_settings_set_mode` are gone, and every run drives the full property-test loop. Frontends that want one test case per invocation should set the test-case budget to 1 with `hegel_settings_set_test_cases` instead. To make that budget useful, a run with a one-case budget now skips the simplest-example probe that opens the generate phase. The single case is randomly generated, at the cost of the `LargeInitialTestCase` health check not running for such runs.

Along with the mode, this release removes the machinery that silently unbounded state machines in single-test-case runs. State machines now always bound their rounds by the `stateful_step_count` setting.

## 0.34.1 - 2026-09-02

This patch adds event statistics: `hegel_event` and `hegel_event_value` record labelled observations on the current test case, and with the new `hegel_settings_set_show_statistics` setting the engine prints a statistics block on the run's output at the end of the run — per label, the fraction of generation-phase test cases the event occurred in, and a distribution summary of numeric observations.

## 0.34.0 - 2026-09-01

This release adds `hegel_state_machine_should_check_invariant`: the engine-side sampling decision for stateful invariant checks, a recorded boolean draw that is true with probability 1/`stateful_step_count`. Frontends call it per invariant at each join point and run their guaranteed initial and final checks unconditionally.

## 0.33.5 - 2026-09-01

This patch fixes a silent size collapse in recursively generated values. The nested-span-depth guard (100) was within reach of legitimate generation — a recursive generator opens several spans per recursion level — and values that crossed it were concluded invalid mid-generation, collapsing typical sizes by roughly 7x for grammars written as a choice over operator arms with tuple-drawn subtrees. The cap is now 1000: far above legitimate depths, still low enough to catch runaway recursion before it overflows the stack.

## 0.33.4 - 2026-09-01

This patch adds a pretty-printing document API to the C ABI, so frontends
can report drawn values through the engine instead of formatting them
by hand.

The engine ships an Oppen-style layout core as a set of building blocks:
`hegel_printer_new` creates a standalone document (configured through a
`hegel_printer_options_t` handle), and `hegel_printer_text`,
`hegel_printer_breakable`, `hegel_printer_begin_group` /
`hegel_printer_end_group`, `hegel_printer_hard_break`,
`hegel_printer_if_break`, `hegel_printer_shift_indent`, and
`hegel_printer_comment` build its content. What gets printed — and in which
language's syntax — is entirely the frontend's choice; the engine only owns
the layout. Two facilities support printing values while generating them:
`hegel_printer_deferred` opens a hole whose content is written later and
spliced in on read, and `hegel_printer_begin_speculative` /
`hegel_printer_commit_speculative` / `hegel_printer_abort_speculative`
buffer output that a rejected draw (a filter retry, a duplicate collection
element) can retract. Reading a document with `hegel_printer_resolve` /
`hegel_printer_value` seals it: open speculative regions are aborted and
later writes on any handle become dead-region errors, so a straggling
writer thread cannot corrupt a rendered report.

Every test case owns one such document, shared by all handles of its
family: `hegel_test_case_printer` fetches a handle onto it and `hegel_note`
appends free-form note lines. Each test-case handle writes into its own
region of the document, and `hegel_test_case_clone` anchors the clone's
region at the point in the parent's output where the clone was made, so
concurrent generation from cloned handles renders deterministically no
matter how the threads interleave.

Frontends that do not use the document API are unaffected.

## 0.33.3 - 2026-08-28

This patch fixes the recursion protocol generating far smaller values than the leaf budget allows. Branch decisions were priced as if every branch had exactly two children, so grammars averaging fewer collapsed to a handful of nodes; and even at a correct price, the induced size distribution keeps its median at a few nodes regardless of the budget. `hegel_new_recursion` now draws a target size for each value from the test case's stream and steers branch decisions toward it, adapting to the arities the branch function actually produces, so typical sizes span the whole leaf budget and unary-only chains spread up to the depth limit.

The protocol gains a new call, `hegel_recursion_finish`, made once a value has been fully generated: it reports `HEGEL_E_RETRY` when the finished value turns out to have been badly mispriced, in which case the client drops the value and regenerates it from the root (at most twice per draw). Clients that never call it keep the previous accept-everything behavior.

## 0.33.2 - 2026-08-27

This patch adds engine support for generating recursively defined data (trees, JSON documents, ...), so every language frontend gets identically distributed recursive values from the same protocol: `hegel_new_recursion` opens a recursive generation scope on a test case, `hegel_recursion_branch` draws each sub-value's leaf-or-branch decision, and `hegel_recursion_leaf` counts each leaf against the scope's budget. The engine owns all of the policy — branch probabilities, the depth limit (which forces the decision as a recorded choice, keeping the choice sequence aligned for the shrinker), and the leaf budget. An attempt that outgrows `max_leaves` reports the new `HEGEL_E_RETRY` result code; the client unwinds it and calls `hegel_recursion_retry`, which discards the attempt's spans and retries with a lower branching probability, concluding the test case invalid when too many attempts in a row fail to fit. Sub-values are expected to be wrapped in spans with the new `HEGEL_LABEL_RECURSIVE` label, which lets the shrinker replace a tree with one of its own subtrees.

## 0.33.1 - 2026-08-26

This patch improves the value distribution of bounded integer generation for large and full-width ranges, so that property tests surface off-by-one, overflow, and sign bugs far more readily.

Drawing an integer from a wide range now chooses between four categories of value — the range endpoints and their inner neighbours (`min`, `max`, `min + 1`, `max - 1`); the curated "interesting" values (zero, ±1, small magnitudes, powers of two, type limits); the diffuse pool of large constants; and the ordinary middle of the range — using a mixture whose weights are drawn afresh for each test case from a Dirichlet distribution (a form of *swarm testing*, after Groce et al., ISSTA 2012). Most test cases stay middle-dominated, so ordinary values remain the common case, while a lumpy minority concentrate on one special category.

Splitting the range endpoints into their own category, and drawing the weights per test case rather than fixing them, is what makes interactions that need *several* operands to be extreme at once reachable. Both operands of an expression drawn in an endpoint-heavy case land on `{min, max, …}` together, so — measured over 20,000 full-width `i64` cases — `x + y` now overflows about 1.4% of the time, where a fixed per-value boundary probability would reach it only at roughly its square. A boundary value appears about 2% of draws (up from about 0.3% before) and a small value about 3% (up from about 0.6%), now clustered in the cases that exercise them rather than spread thinly across every draw.

The special values still shrink toward zero and the simplest endpoints, and narrow ranges are unaffected. Mirrors the boundary-value injection Hypothesis performs (see [#350](https://github.com/hegeldev/hegel-rust/issues/350) and hypothesis#4722).

This patch also fixes the distribution of unbounded width-32 float draws, which previously came out infinite about a third of the time. Finite draws whose magnitude exceeds `f32::MAX` are now remapped into the finite `f32` range instead of rounding to infinity, and out-of-range draws are no longer clamped to `-inf` when a bound is infinite. Large finite `f32` magnitudes (above `f32::MAX / 2`) now appear about 20% of the time instead of essentially never, and infinities about 2%, matching the width-64 shape. The `-inf` clamp fix is width-agnostic: unbounded width-64 draws with NaN or subnormals disallowed previously collapsed a small fraction of draws to `-inf`, and no longer do.

This patch also improves shrinking through a size binding (the `flat_map`-into-collection pattern) for large test cases. When lowering the size value realises a shorter test case, the shrinker now only tries deleting regions of exactly the realised deficit — the candidates that can realign the sequence — instead of every smaller region too, so a single large binding can no longer exhaust the shrinker's stall budget before it reaches a winning candidate.

## 0.33.0 - 2026-08-20

This release replaces the stateful-testing interface with one that also supports concurrent stateful testing.

Every state machine — sequential or concurrent — is now driven by the same round-based protocol. Creating the machine draws the number of workers the caller must run; the owning thread advances rounds on the root test-case handle and checks the machine's invariants at the join points between rounds, while no rule is running:

```c
hegel_new_state_machine(ctx, tc, rule_names, rule_groups, num_rules,
                        invariant_names, num_invariants,
                        min_concurrency, max_concurrency,
                        &machine, &concurrency);
/* spawn `concurrency` worker threads, each holding its own clone handle */

while (true) {
    /* root handle: ask whether to run another round, and for which group */
    hegel_state_machine_next_group(ctx, tc, machine, &group);
    if (group == HEGEL_STATE_MACHINE_DONE) break;

    /* wake every worker, then wait for all of them to finish the round */

    /* the join point: every worker is parked — check the invariants */
}
/* tell the workers to exit */
```

Each worker thread `w`, woken once per round, pulls rules on its own clone handle `tc_w` until the engine signals its join point, then parks until the next round:

```c
while (true) {
    hegel_state_machine_next_rule(ctx, tc_w, machine, w, &rule);
    if (rule == HEGEL_STATE_MACHINE_DONE) break;  /* w's round is over */
    /* apply rules[rule]; if it fails an assumption, report it with
       hegel_state_machine_rule_rejected(ctx, tc_w, machine, w) */
}
```

Each rule is assigned to a concurrency group at machine creation, and for each round the engine draws a random group: only that group's rules are handed out for the round, so rules in the same group may run concurrently with each other and rules in different groups never overlap. A sequential machine is a degenerate case — all-zero `rule_groups`, concurrency bounds `1, 1`, no worker threads at all, and the root handle drives everything: the engine hands out exactly one rule per round, so the two loops collapse into the old rule loop on one thread with a `hegel_state_machine_next_group` call between rules.

This is a breaking C ABI change:

- `hegel_new_state_machine` gains `rule_groups` (group ids parallel to `rule_names`) and `min_concurrency`/`max_concurrency` parameters, plus an `out_concurrency` out-parameter: the engine draws the machine's concurrency level in `[min_concurrency, max_concurrency]` and writes it to `*out_concurrency`. The caller must run exactly that many workers. Passing `min_concurrency == max_concurrency` fixes the level. Groups are identified by arbitrary `int64_t` ids and carry no names: the machine has one concurrency group per distinct value of `rule_groups` (`INT64_MIN` is rejected — it is reserved as the `HEGEL_STATE_MACHINE_DONE` sentinel). Creating the machine now draws from the calling handle's stream, so it can return `HEGEL_E_STOP_TEST`, which the caller should report as an overrun.
- `hegel_state_machine_next_rule` gains a `worker_index` parameter and now hands out rules for one round at a time; the frontend must advance rounds with `hegel_state_machine_next_group` (new), even for sequential machines.
- `hegel_state_machine_rule_rejected` gains the same `worker_index` parameter, and its accounting is per worker: it refers to the rule most recently handed to that worker.
- `HEGEL_STATE_MACHINE_DONE` changes value from `-1` to `INT64_MIN`, so the sentinel sits outside the group-id space callers plausibly use. A frontend that compares `hegel_state_machine_next_rule`'s `out_rule_index` against a hard-coded `-1` instead of the named constant must update.

Creating a state machine with `max_concurrency > 1` declares the run nondeterministic. The engine detects this itself, so frontends have nothing to set up front. A nondeterministic run can't be replayed, so discovery is the only chance to capture. Frontends should check for nondeterminism at test case start, with the new `hegel_test_case_is_nondeterministic`, and capture a nondeterministic case's whole trace — draws, notes, and any failure's diagnostics — while it runs. Only the most recent capture needs to be stored, because the run will end as soon as a failure is found. The engine skips everything that assumes deterministic replay: data-tree recording (and with it novel-prefix generation and the nondeterminism mismatch check), span mutation, the verify and shrink pass (and with it the flakiness check), targeting, and database persistence and reuse.

A failing nondeterministic run reports itself with a new run status, `HEGEL_RUN_STATUS_FAILED_NONDETERMINISTIC` (other `hegel_run_status_t` values are unchanged). Frontends should skip any final replay they normally perform, print no reproducer, and report the bug from what they captured at discovery. A failing single-test-case run still reports plain `HEGEL_RUN_STATUS_FAILED`, since its caller reports from the case's own execution anyway.

The `stateful_step_count` setting now bounds *rounds*. At concurrency 1 each round is exactly one rule and a round whose rule was rejected does not count, so sequential budgets behave as before.

The choice-sequence shape of sequential stateful tests changes as a result (the stop decision moves to the round boundary, and the swarm disabling probability is drawn at machine creation rather than at the first selection), so stored database entries and reproduce blobs for stateful tests are invalidated: stale database entries replay as invalid or overrun and are deleted quietly, while stale blobs fail loudly.

## 0.32.5 - 2026-08-13

This patch improves shrinking for stateful tests that use variable pools. Previously adding a variable to a pool could be hard to remove if other variables in the pool were used after that point. This should no longer be the case.

This patch also fixes shrinking sometimes stopping just short of the simplest failing example. When the randomized escape passes burned through the shrinker's stall budget without progress, the exhausted budget silently discarded every later candidate, so the deterministic passes' final round could no longer normalize the result it was handed. Each scheduling round now starts with a fresh stall budget, so the deterministic passes always get a real final pass over the shrunk example.

## 0.32.4 - 2026-08-13

This patch makes shrinking much cheaper and better at escaping locally-minimal branches: finding the minimal counterexample for a failing test typically takes around 10x fewer test executions, and inputs whose true minimum sits in another `one_of`-style branch reach it more often than before. Individual runs are still randomized, so a particular seed may shrink differently than it used to, but every deterministic benchmark result is unchanged and the branch-escape rate is higher across the board.

## 0.32.3 - 2026-08-11

This patch fixes `hegel_test_case_from_blob` ignoring the `stateful_step_count` setting ([#396](https://github.com/hegeldev/hegel-rust/issues/396)). A stateful counterexample that needed more than 50 steps did not reproduce.

## 0.32.2 - 2026-08-10

This patch improves the generation phase's span mutation. A mutated choice sequence that diverges from its donor's path previously ran out of data and was discarded as an overrun; mutation probes now draw randomly past the end of the spliced choices, so a diverged proposal becomes a complete test case seeded with the mutation. On recursive-generator workloads this turns a substantial fraction of previously wasted probes into productive test cases.

## 0.32.1 - 2026-08-07

This patch fixes a bias in data generation where some choices were made with the wrong probability.
The most visible effect should be the stateful tests should run a full set of steps more often.
Collection sizes may also be affected.

## 0.32.0 - 2026-08-07

This release adds `hegel_state_machine_rule_rejected(ctx, tc, state_machine)`. Frontends are now responsible for calling this when the rule most recently returned by `hegel_state_machine_next_rule` was rejected before it completed.

## 0.31.0 - 2026-08-07

This release replaces the `int64_t` ids for collections, variable pools, and state machines with opaque caller-owned handles, matching how every other libhegel object works. This is a breaking change to the C ABI.

`hegel_new_collection`, `hegel_new_pool`, and `hegel_new_state_machine` now write a handle (`hegel_collection_t*`, `hegel_pool_t*`, `hegel_state_machine_t*`) through their out-parameter instead of an id, and `hegel_collection_more`, `hegel_collection_reject`, `hegel_pool_add`, `hegel_pool_generate`, and `hegel_state_machine_next_rule` take that handle instead of an id (still alongside the test-case handle, whose stream the draws come from — any clone of the creating test case works, as before). Each handle must be released with its new matching free function — `hegel_collection_free`, `hegel_pool_free`, or `hegel_state_machine_free` — exactly once. The handles are independent of the test case and run they were created under, so the frees are safe in any order, including after `hegel_run_free`. A NULL handle is reported as `HEGEL_E_INVALID_HANDLE`, and the ids' `HEGEL_E_INVALID_ARG` "unknown id" errors are gone.

```c
/* before */
int64_t collection;
hegel_new_collection(ctx, tc, 0, 10, &collection);
hegel_collection_more(ctx, tc, collection, &more);

/* after */
hegel_collection_t *collection;
hegel_new_collection(ctx, tc, 0, 10, &collection);
hegel_collection_more(ctx, tc, collection, &more);
hegel_collection_free(ctx, collection);
```

The threading contract is now per object rather than per family. A collection may be driven by at most one thread at a time: concurrent use reports `HEGEL_E_CONCURRENT_USE`, like a test-case handle. Pools and state machines may be shared between clone handles driven from parallel threads; their operations serialize internally. This also removes a hidden serialization point — collection and pool operations from parallel clones previously contended on one family-wide lock even when touching different objects.

Internal refactoring of the engine's choice-sequence representation. Choice constraints and values are now carried as a single paired type, removing a large class of internal panics on impossible constraint/value combinations; the on-disk choice serialization and reproduce-blob formats are unchanged.

libhegel no longer installs a process-global panic hook. Violated internal invariants of the engine (bugs in hegel itself) no longer panic: during a draw they now report `HEGEL_E_INTERNAL` with the bug-report diagnostic in `hegel_context_last_error`, and during the engine's own exploration (generation, mutation, shrinking) they finish the run with a run-level error read back through `hegel_run_result_error` — exactly where a caught engine panic's message went before. Applications that install their own panic hook no longer have libhegel's hook chained in front of it, and unloading libhegel with `dlclose` no longer leaves a dangling hook behind.

Run-scoped client mistakes no longer abort the process either: an embedding that resumes the engine without concluding the offered test case, and a process launched with `ANTITHESIS_OUTPUT_DIR` pointing at a missing directory, now finish the run with a run-level error naming the mistake, read back through `hegel_run_result_error`.

All of the engine's operating-system access — the failure database's file I/O, the monotonic clock behind the shrink deadline and the TooSlow health check, PRNG seeding entropy, `/dev/urandom` reads, environment lookups, and stderr output — now goes through one narrow internal platform layer that talks to the OS directly (raw syscalls on Linux, kernel32/bcryptprimitives on Windows) instead of through `tempfile` and `rand`'s thread-local generator. This removes more of the thread-local state that made unloading libhegel with `dlclose` unsafe. Two observable details change: the failure database writes each value through a uniquely named `<value>.tmp.<pid>.<counter>` sibling file before its atomic same-directory rename (previously a randomly named temporary), and engine stderr output is written straight to the stderr file descriptor, so in-process capture that only intercepts a language runtime's own printing (such as the Rust test harness's output capture) no longer sees it.

The engine's locking now goes through that platform layer too, replacing `parking_lot` and the standard library's locks with a futex-backed mutex and a lock-free lazy initialiser. With those gone, none of libhegel's own code or dependencies registers thread-local storage or thread-exit destructors — the main sources of the crashes seen when a thread that used libhegel outlives a `dlclose` of it.

Unloading libhegel with `dlclose` is now safe: no code path in the library registers a thread-local destructor, an atexit hook, or any other process-global pointer into the library, so nothing is left behind to dangle after unload. The crate is now `#![no_std]`, and a new off-by-default `runtime` cargo feature builds a fully self-contained library that does not link the Rust standard library at all: `cargo build -p hegeltest-c --no-default-features --features runtime` with `RUSTFLAGS="-C panic=abort"` produces a `libhegel` with no thread-local-storage machinery in its dynamic symbol table, no TLS segment, and no dynamic exports outside the `hegel_*` API (CI now verifies all three on a `--release`-profile build). The default build still links the standard library for its allocator and panic support; its engine paths register no thread-local state either, but the standard library's own runtime remains present in the binary, so embedders who want the strongest unload guarantee should use the `runtime` build. The prebuilt `libhegel-<goos>-<goarch>` release assets are still the default (standard-library-linked) build, so for now the `runtime` configuration means building from source.

This release also changes what happens when libhegel itself has a bug. Violated internal engine invariants are reported as `HEGEL_E_INTERNAL` or as run-level errors, as described above; a residual panic that slips past that reporting — which would indicate a further bug in hegel — now aborts the process at the library boundary instead of being caught and converted into the run-level error previously prefixed `"Engine panic:"`. No unwind ever crosses the C ABI, and a corrupted engine can no longer keep handing out results.

## 0.30.5 - 2026-08-04

This patch adds `hegel_settings_set_stateful_step_count`, which sets the target number of steps a stateful test case runs (default 50).

The stateful stop generation decision has changed. Instead of drawing a single per-case step cap up front, `hegel_state_machine_next_rule` makes a per-step stop decision, forced to keep going before the first step and forced to halt once `stateful_step_count` steps have been handed out. Every stateful case therefore runs at least one step and at most `stateful_step_count`.

## 0.30.4 - 2026-08-04

Internal preparation for making the engine core `no_std`-compatible: the engine's hash tables now use `hashbrown` and its floating-point math now goes through the `libm` crate instead of the platform math library, and the unused `crc32fast` dependency is gone. `libm` can round differently from a platform math library in the last bit, so on some platforms fixed-seed runs may generate different values than previous releases. Stored failures are unaffected: database replay is value-based, and seed reproducibility has always been build-specific.

## 0.30.3 - 2026-07-27

This patch simplifies hegeltest-c's build step.

## 0.30.2 - 2026-07-27

This patch fixes an engine panic during shrinking. When the span-reordering pass ran against a test case with several groups of same-label sibling spans, and reordering one group produced an improvement that shortened the recorded span list, the pass went on to index the remaining groups with positions from the old, longer list. The run then aborted with `Engine panic: index out of bounds` instead of reporting the shrunk counterexample (re-running the test recovered via the failure database, but the first run's result was lost). Span groups are now re-validated against the current spans after each improvement, and groups that no longer exist are skipped.

## 0.30.1 - 2026-07-21

This patch removes libhegel's background worker thread. `hegel_run_start` no longer spawns a thread: the engine is suspended inside the run handle, and each `hegel_next_test_case` call runs it on the calling thread until it hands over the next test case. The API is unchanged, but the threading behaviour is simpler:

- Output callbacks are now invoked on whichever thread calls `hegel_next_test_case`, rather than from a separate engine thread.
- Engine work between test cases (generation, mutation, shrinking) now happens inside `hegel_next_test_case`, where the caller previously blocked waiting for the worker to do the same work; total run time is unchanged, minus two thread context switches per test case.
- `hegel_run_start` can no longer fail to spawn a thread, and `hegel_run_free` no longer has a worker to wind down — freeing a run mid-run simply drops the rest of the exploration.

This makes libhegel usable in environments where spawning threads is unavailable or awkward.

## 0.30.0 - 2026-07-20

This release moves control over the lifecycle of stateful tests into the
engine. Frontends no longer draw a step cap up front; instead, they poll for
rules from the engine until they receive a termination signal. This is
necessary groundwork for future work on concurrent stateful testing and better
shrinking.

The signature for requesting the next rule is unchanged, but termination is now
indicated by setting `out_rule_index` to `HEGEL_STATE_MACHINE_DONE`:

```c
hegel_result_t hegel_state_machine_next_rule(hegel_context_t *ctx,
                                             hegel_test_case_t *tc,
                                             int64_t state_machine_id,
                                             int64_t *out_rule_index);
```

## 0.29.0 - 2026-07-13

This release lets a caller redirect engine-emitted output (verbose / debug
progress traces and warnings) to a callback instead of stderr, by choosing the
destination per run or test case at creation
([#355](https://github.com/hegeldev/hegel-rust/issues/355)).

`hegel_run_start` and `hegel_test_case_from_blob` each take a new
`hegel_output_callback_t callback` and `void *user_data` before the
out-parameter. The callback is invoked once per line of output, with
`user_data` passed through verbatim, so a binding can deliver engine output to
its own test logger (say, a Go `testing.T`). A NULL `callback` keeps the
output on stderr.

```c
void deliver(void *user_data, const char *line, size_t len) { ... }

/* before */
hegel_run_start(ctx, settings, &run);
hegel_test_case_from_blob(ctx, settings, blob, &tc);

/* after */
hegel_run_start(ctx, settings, deliver, my_logger, &run);
hegel_test_case_from_blob(ctx, settings, blob, deliver, my_logger, &tc);
```

The destination is fixed when the run or test case is created — the engine
emits from its worker thread, and a run's output starts flowing the instant it
starts, so a per-call setter could not capture it without a race. For a run,
the callback (and whatever `user_data` points to) must stay valid until the run
is freed; for a blob replay, whose only line is emitted during the creating
call, it need not outlive that call. See the header documentation for the full
contract.

## 0.28.0 - 2026-07-08

This release fixes a number of correctness bugs found in a full review of the engine, hardens the C ABI against misuse, and improves generation and shrinking performance.

Breaking C ABI changes:

- `hegel_settings_set_mode`, `hegel_settings_set_backend`, `hegel_settings_set_verbosity`, and `hegel_mark_complete` now take their enum-valued parameter as a validated `uint32_t` instead of the enum type itself. Passing an out-of-range value is now a reportable `HEGEL_E_INVALID_ARG` instead of undefined behavior in the library. C callers passing the enum constants are source-compatible and just need a recompile against the new header.
- `hegel_settings_set_suppress_health_check` now *replaces* the set of suppressed checks on each call, like `hegel_settings_set_phases`, instead of accumulating across calls (which made it impossible to clear a suppression). Callers that relied on accumulation should OR their bits together into a single call.
- `hegel_next_test_case`, `hegel_run_result`, `hegel_test_case_from_blob`, and `hegel_test_case_clone` now check the handle before the out parameter, so passing both as NULL returns `HEGEL_E_INVALID_HANDLE` rather than `HEGEL_E_INVALID_ARG`, consistent with every other function.

Generation fixes:

- Strings generated from regex patterns now actually match patterns using `\b`, `\B`, or `$`/`\Z` in non-final positions (previously the anchors were ignored, so e.g. most strings generated for `\bfoo\b` contained no match), and fullmatch generation no longer emits lookaround assertion bodies into the output. Atomic groups and possessive repeats re-validate their output against the pattern, and `(?i)` negated character classes exclude the full case-folding closure of their members.
- A string generator whose alphabet is empty with `max_size = 0` — a legal configuration whose only value is the empty string — no longer crashes the engine on its first test case.
- Times and datetimes drawn near a bound expressed with chrono's leap-second representation could exceed the bound; such bounds are now rejected up front (except the end-of-day leap second, which remains fully supported).

Shrinking and replay fixes:

- Fixed an engine panic when a shrink pass revisited an integer node whose kind had changed under it mid-pass.
- The pre-shrink verification run now requires the failure to reproduce with the *same* origin. Previously a test that panicked at a different location on replay could be reported under the wrong origin with a reproduction blob that did not reproduce it; it is now correctly reported as a flaky test.
- Several shrink passes are substantially more effective per invocation: the length-redistribution passes can move more than one element at a time, the adaptive deletion pass's leftward walk accumulates across accepted steps, and string truncation binary-searches instead of trying every length.
- The targeting phase no longer corrupts its hill-climbing steps for byte values wider than 128 bits.
- Database replay no longer runs an example twice when it is stored under both the primary and secondary keys, and a stored counterexample that replays with different values no longer skips the shrink phase just because it realised the same length.

Performance: regex `.` and negated-literal draws, string-constant injection, and codepoint lookups no longer rescan their alphabets on every drawn character, and the per-draw choice-configuration clone in the draw hot path is gone.

Diagnostics: test-case handle errors (`HEGEL_E_INVALID_HANDLE`, `HEGEL_E_ALREADY_COMPLETE`, `HEGEL_E_CONCURRENT_USE`) now record a message on the context like every other handle family, and the header documentation has been corrected in several places (the `hegel_pool_generate` empty-pool result is `HEGEL_E_ASSUME` and callers may recover from it like any failed assumption, `hegel_settings_new` defaults are CI-dependent, run handles are single-threaded while settings handles document their share-after-configuring contract, and `hegel_date_t` spans the proleptic year range its draws actually use).

## 0.27.1 - 2026-07-08

This patch tightens argument validation on two C ABI draws so they reject
inconsistent configurations that were previously accepted, matching the checks
the native generator builders already enforce:

- `hegel_generate_float` now returns `HEGEL_E_INVALID_ARG` for `allow_nan=true`
  with a finite `min_value` or `max_value` (which otherwise drew NaN outside the
  stated range), and for `allow_infinity=true` with both bounds finite (a silent
  no-op).
- `hegel_new_collection` now returns `HEGEL_E_INVALID_ARG` when
  `min_size > max_size`, instead of silently accepting the request with undefined
  sizing. Oversized-but-satisfiable requests are still left to the existing
  choice-budget overrun path.

## 0.27.0 - 2026-07-06

This release adds inclusive `min_value` / `max_value` bounds to
`hegel_generate_date`, `hegel_generate_time`, and
`hegel_generate_datetime` (a breaking signature change). Pass
`{1, 1, 1}` / `{9999, 12, 31}` and all-zeros / `{23, 59, 59, 999999}`
for the conventional full ranges.

Dates are proleptic Gregorian with `year` in `[-999999, 999999]` and
draw as a single day offset centred on 2000-01-01 (clamped into range),
mirroring Hypothesis's `DateStrategy`, so bounded dates keep the
2000-01-01 shrink target. Times draw as a single microsecond offset
shrinking toward `min_value`, mirroring `TimeStrategy`; previously they
drew four separate components. Datetimes draw a bounded date, then a
time whose bounds tighten to the endpoint times when the drawn date
lands on a boundary date. Invalid calendar dates, out-of-range time
fields, and inverted bounds are rejected with `HEGEL_E_INVALID_ARG`.

Because the underlying choice sequences changed shape, failure
databases and reproduce blobs from earlier versions will not replay
against these draws.

## 0.26.0 - 2026-07-06

This release replaces the CBOR schema protocol with typed draw functions.
`hegel_generate` — which took a CBOR-encoded schema and returned a
CBOR-encoded value — is gone, along with the entire schema vocabulary.
In its place the ABI now exposes one function per foundational generator:

- `hegel_generate_integer` draws an integer in `[min, max]`, and
  `hegel_generate_integer_big` does the same for bounds beyond `int64_t`
  (two's-complement little-endian byte encodings in and out). The big
  variant sign-fills the output buffer beyond the value's minimal
  encoding, so a caller can read the whole buffer as a fixed-width
  two's-complement integer without doing its own sign extension.
- `hegel_generate_float` takes the full float specification directly:
  width (32 or 64), bounds, NaN/infinity policy, exclusive-bound flags,
  and the smallest nonzero magnitude.
- `hegel_generate_bytes` returns an engine-allocated buffer
  (`hegel_generate_bytes_result_t`) that the caller frees with
  `hegel_generate_bytes_result_free`.
- `hegel_generate_boolean` replaces `hegel_primitive_boolean` (same
  signature). It now draws from the handle's own stream, matching every
  other draw; previously it drew from the family's root stream even on a
  cloned handle.
- String generation goes through opaque `hegel_string_generator_t`
  handles built by typed constructors — `hegel_string_generator_text`
  (codec / codepoint bounds / Unicode categories / include & exclude
  characters), `hegel_string_generator_regex` (with an optional text
  generator as its alphabet), `hegel_string_generator_email`,
  `hegel_string_generator_url`, and `hegel_string_generator_domain`.
  Constructors validate all their parameters immediately, so a bad
  pattern or alphabet is reported at construction rather than mid-draw.
  A generator is immutable after construction, may be shared freely
  across test cases and threads, and is released with
  `hegel_string_generator_free`. `hegel_generate_string` draws through a
  handle and returns an engine-allocated, length-prefixed UTF-8 buffer
  (`hegel_generate_string_result_t`; not NUL-terminated, may contain
  interior NULs) that the caller frees with
  `hegel_generate_string_result_free`.
- `hegel_generate_date`, `hegel_generate_time`, and
  `hegel_generate_datetime` return structured values (`hegel_date_t`,
  `hegel_time_t`, `hegel_datetime_t`) instead of ISO-formatted strings;
  `hegel_generate_uuid` writes the UUID's 16 big-endian bytes (with an
  optional forced RFC 4122 version nibble) and `hegel_generate_ipv4` /
  `hegel_generate_ipv6` write the address's network-order bytes (4 and
  16 respectively).

To migrate a binding, replace each schema construction + `hegel_generate`
call with the corresponding typed call. For example, a bounded integer
draw goes from building `{"type": "integer", "min_value": 0,
"max_value": 100}` as CBOR and decoding the CBOR response to:

```c
int64_t n;
hegel_result_t rc = hegel_generate_integer(ctx, tc, 0, 100, &n);
```

Compound client-side generators (tuples, lists, dictionaries, unions)
should compose the typed draws using the existing span
(`hegel_start_span`/`hegel_stop_span`) and collection
(`hegel_new_collection`/`hegel_collection_more`) primitives, which are
unchanged. New `hegel_label_t` values document the spans the engine now
emits internally around its own draws (`HEGEL_LABEL_REGEX` through
`HEGEL_LABEL_STRING`).

Failure databases and reproduce blobs written by earlier versions will
not replay against generators using the new draw functions (the database
has never been stable across upgrades).

## 0.25.0 - 2026-07-06

This release changes `hegel_test_case_clone` to hand out an *independent
stream* of the test case rather than a view onto the same choice sequence.
A clone still shares the test case's outcome — `hegel_mark_complete` on any
handle completes the whole family, and the choice budget is shared — but it
generates from its own choice sequence, so clones can be driven
concurrently from different threads without perturbing each other, and the
values every stream produces are deterministic under replay and shrink
correctly. Previously concurrent clone draws interleaved into one shared
sequence, which was explicitly non-deterministic.

Each cloned stream is recorded as a single choice in the stream it was
cloned from, so cloning now consumes one choice position on the source
handle, takes the source handle's lock like a draw (it can return
`HEGEL_E_CONCURRENT_USE` on contention), and fails with
`HEGEL_E_ALREADY_COMPLETE` once the test case has completed, where it
previously succeeded and returned a dead handle. Reproduce blobs now encode
the cloned streams' choices alongside their parent's, so blobs from tests
that clone are not readable by older libhegel versions.

Collections, variable pools, and state machines remain shared across the
family — ids from one handle work on any other — but concurrent use of one
such object from two streams makes the affected values scheduling-dependent.

## 0.24.0 - 2026-07-03

This release adds primitives for cloning test-case handles, and clears up the semantics of concurrent use of test cases so that a single test-case handle may not be used concurrently, but clones may. In addition, it changes all of the handle types to be caller-owned and freed by the caller.

This is a breaking change for callers of `hegel_next_test_case`. Previously a run-owned handle was freed by the run, and calling `hegel_test_case_free` on it returned `HEGEL_E_INVALID_HANDLE`; now the caller owns it and must free it.
Run results and failures follow the same caller-owned rule, which is also breaking.
