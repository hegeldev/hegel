/*
 * libhegel — C bindings for Hegel's native property-based testing engine.
 *
 * This header is generated from libhegel/src/lib.rs by cbindgen. Do not
 * edit it directly; re-run `just libhegel::header` after changing the Rust source.
 *
 * libhegel implements the core of property-based testing: generation,
 * shrinking, the example database, and the decision of what to run next. It
 * ships as a shared library (libhegel.so, libhegel.dylib, hegel.dll) with a
 * C ABI.
 *
 * Terminology
 * -----------
 * - Library: the language-specific frontend that calls into libhegel.
 *   Sometimes called the caller below, since from libhegel's point of view
 *   it is whatever is making the calls.
 * - Context: holds the diagnostic message of a failed call. Passed as the
 *   first argument to nearly every function.
 * - Run: the full lifecycle of one property test, including executing many
 *   test cases and shrinking any failures.
 * - Test case: a single execution of the test function and the concrete
 *   values generated for it. Cloning a handle yields more handles onto the
 *   same test case, each with its own choice sequence.
 * - Span: a labeled grouping of draws that tells the shrinker which draws
 *   belong to one unit.
 * - Reproduce blob: a base64 string from which a failure can be replayed
 *   later — a test case's choice sequence or, for a nondeterministic
 *   failure, a self-identifying entry carrying its replay state, replayed
 *   until failure under a bounded budget. It is only guaranteed to
 *   reproduce the failure in the version of Hegel in which it was
 *   generated.
 *
 * Calling convention
 * ------------------
 * Every function takes a hegel_context_t* as its first argument and returns
 * a hegel_result_t code, except for hegel_context_new, which returns a
 * context, and hegel_context_last_error, which returns the message string
 * directly.
 *
 * HEGEL_OK is zero and every error code is negative. Anything else a call
 * produces is written through a trailing out-parameter named out_*.
 *
 * Every function returns HEGEL_E_INVALID_HANDLE when passed a NULL handle
 * (except the *_free functions, where NULL is a no-op) and
 * HEGEL_E_INVALID_ARG when passed any other invalid argument (a NULL
 * out-parameter, inverted bounds, a non-UTF-8 string, and so on). The
 * functions below leave these implicit.
 *
 * UTF-8 strings use hegel_string_t. Ordinary inputs pass it by value;
 * optional inputs use const hegel_string_t* with NULL meaning absent.
 * Borrowed outputs write a descriptor, or a descriptor pointer when
 * optional. Inputs need no NUL terminator; zero length accepts NULL data.
 * Output strings have non-NULL data and a trailing NUL, including empty
 * strings. Lengths exclude the terminator and may include interior NULs.
 * NULL data with nonzero length and lengths above PTRDIFF_MAX are invalid.
 * String arrays contain hegel_string_t elements and take a separate count.
 *
 * A NULL context is always allowed and opts out of error messages. The call
 * still returns its usual error code. A context must not be used
 * concurrently from multiple threads, since each fallible call overwrites
 * the stored message.
 *
 * Ownership
 * ---------
 * Pointers you pass into a libhegel function are always owned by the
 * caller. libhegel reads them during the call and copies whatever it needs
 * to keep, so you may free or reuse the memory as soon as the call returns.
 * Run results own their data and are independent of the run they came from.
 *
 * The following functions are exceptions where libhegel keeps a callback and its
 * user_data after the call returns:
 *
 * - Output callbacks: hegel_run_start and hegel_run_start_blob keep their
 *   callback and user_data until hegel_run_free returns (freeing a run may
 *   complete an in-flight test case and emit output);
 *   hegel_test_case_from_blob keeps them until the test case completes.
 *   See hegel_run_start and hegel_test_case_from_blob.
 * - Observation callbacks: hegel_run_set_observability_callback keeps the
 *   callback and user_data until replaced or the run is freed. A listener
 *   registered with hegel_add_observability_callback retains its data
 *   through removal and any outstanding deliveries.
 * - Zone loaders: a zone source keeps the loader and user_data given to
 *   hegel_zone_source_set_loader for as long as the source keeps the
 *   loader, and hands them back through the release callback once when it
 *   drops the loader; see hegel_zone_source_set_loader.
 *
 * A pointer libhegel passes to a callback (a line given to an output
 * callback, or the context, source and name given to a zone source's
 * loader or oracle) is borrowed for the duration of that callback: do not
 * free it or keep it.
 *
 * Release every pointer returned by these functions with its matching free:
 *
 *     hegel_context_new          ->  hegel_context_free
 *     hegel_settings_new         ->  hegel_settings_free
 *     hegel_settings_new_for_profile  ->  hegel_settings_free
 *     hegel_run_start            ->  hegel_run_free
 *     hegel_run_start_blob       ->  hegel_run_free
 *     hegel_test_case_from_blob  ->  hegel_test_case_free
 *     hegel_next_test_case       ->  hegel_test_case_free
 *     hegel_test_case_clone      ->  hegel_test_case_free
 *     hegel_run_result           ->  hegel_run_result_free
 *     hegel_run_result_failure   ->  hegel_failure_free
 *     hegel_string_generator_*   ->  hegel_string_generator_free
 *     hegel_grammar_builder_new  ->  hegel_grammar_builder_free
 *     hegel_grammar_new          ->  hegel_grammar_free
 *     hegel_grammar_draw_new     ->  hegel_grammar_draw_free
 *     hegel_new_collection       ->  hegel_collection_free
 *     hegel_new_repeat           ->  hegel_repeat_free
 *     hegel_new_pool             ->  hegel_pool_free
 *     hegel_new_recursion        ->  hegel_recursion_free
 *     hegel_new_state_machine    ->  hegel_state_machine_free
 *     hegel_generate_bytes       ->  hegel_generate_bytes_result_free
 *     hegel_generate_string      ->  hegel_owned_string_free
 *     hegel_generate_grammar     ->  hegel_owned_string_free
 *     hegel_grammar_draw_result  ->  hegel_owned_string_free
 *     hegel_generate_timezone    ->  hegel_owned_string_free
 *     hegel_generate_zoned_datetime (out_zone)  ->  hegel_owned_string_free
 *     hegel_format_*             ->  hegel_owned_string_free
 *     hegel_printer_options_new  ->  hegel_printer_options_free
 *     hegel_reflow_options_new   ->  hegel_reflow_options_free
 *     hegel_timezone_spec_new    ->  hegel_timezone_spec_free
 *     hegel_zoned_spec_new       ->  hegel_zoned_spec_free
 *     hegel_zone_source_new      ->  hegel_zone_source_free
 *     hegel_zone_source_bundled  ->  hegel_zone_source_free
 *     hegel_date_options_new     ->  hegel_date_options_free
 *     hegel_span_spec_new        ->  hegel_span_spec_free
 *     hegel_printer_new          ->  hegel_printer_free
 *     hegel_printer_deferred     ->  hegel_printer_free
 *     hegel_test_case_printer    ->  hegel_printer_free
 *     hegel_printer_value        ->  hegel_printer_value_result_free
 *
 * Every other string libhegel hands back is borrowed. The caller
 * must not free it, and it is valid only until a documented point.
 * hegel_context_last_error is invalidated by the next call on that context.
 * The strings of the time zone queries (a version, an abbreviation, a
 * primary name) are static: valid for the life of the process.
 *
 * Threading
 * ---------
 * Each kind of handle has its own threading contract:
 *
 * - A context must not be used concurrently from multiple threads. Each
 *   fallible call overwrites its stored message, so sharing one across
 *   threads is a data race.
 * - A settings handle may be shared across threads once configured, but
 *   each setter call requires exclusive access.
 * - A run handle must only be used from one thread at a time. Calling
 *   hegel_next_test_case, hegel_run_result, or hegel_run_free concurrently
 *   on the same run is undefined behavior.
 * - A test-case handle may be driven by at most one thread at a time.
 *   Concurrent operations on it return HEGEL_E_CONCURRENT_USE. To generate
 *   from several threads, hegel_test_case_clone the handle and give each
 *   thread its own clone.
 * - A grammar draw handle may be used by at most one thread at a time.
 *   Concurrent calls on it return HEGEL_E_CONCURRENT_USE. It belongs to the
 *   test-case handle it is first advanced with: start a new draw for each
 *   test case.
 * - A date options, time zone spec, zoned spec or span spec handle may be
 *   shared across threads once configured: any number of threads may
 *   validate it and draw from it at once, but each setter call (and the
 *   free) requires exclusive access.
 * - A zone source may be used from any number of threads at once,
 *   including adding to it while other threads draw or query. A handle to
 *   it is a reference: hegel_zone_source_free requires that no other
 *   thread is using that handle, not that none is using the source.
 * - hegel_set_default_zone_source may be called from any thread. It
 *   changes what later calls read; a time zone spec keeps the source it
 *   read when it was created.
 * - A zone source's loader is called on whichever thread draws or queries,
 *   possibly on several at once, and its release callback on whichever
 *   thread drops the loader. Both must be safe to call from any thread. A
 *   zone oracle's callbacks are called only on the thread that called
 *   hegel_zone_source_add_oracle, during that call.
 */

#ifndef HEGEL_H
#define HEGEL_H

#include <stddef.h>
#include <stdint.h>
#include <stdbool.h>

/*
 How many times a filtered generator draws a value and tests it before
 rejecting the test case: draw inside a span, close the span discarded
 when the predicate fails, and after this many failures in a row reject
 the test case as a failed assumption does. Every frontend's `filter`
 uses this number, so a filter rejects equally often in every language.
 */
#define HEGEL_FILTER_ATTEMPTS 3

/*
 How many attempts one recursive value (`hegel_new_recursion`) gets
 before libhegel gives up on it: an attempt that outgrows its leaf
 budget is discarded and retried steering toward a smaller value, and
 once this many attempts in a row have failed to fit the test case is
 rejected as a failed assumption is. The limit lives in the engine, so
 a recursive generator gives up equally often in every language.
 */
#define HEGEL_RECURSION_ATTEMPTS 9

/*
 Value written to `*out_rule_index` by `hegel_state_machine_next_rule`
 when the calling worker's round budget is exhausted (stop running rules
 and wait for the next group / join point), and to `*out_group_id` by
 `hegel_state_machine_next_group` when the whole state machine is done
 (run no further rounds), and to `*out_hook_index` by
 `hegel_state_machine_next_hook` once every hook has run.
 */
#define HEGEL_STATE_MACHINE_DONE INT64_MIN

/*
 Pass as the `max_size` of `hegel_string_generator_text`,
 `hegel_generate_bytes` or `hegel_new_collection` when the user gave no
 maximum for text or bytes, for libhegel to
 apply its default: 100, or `min_size + 100` when `min_size` is above
 100. Distinct from `UINT64_MAX`, which means no upper bound.

 The value is reserved: it is never read as an explicit maximum. A
 frontend passing a maximum the user gave must pass `UINT64_MAX` for
 any maximum at or above this one, which no allocation could reach
 anyway, so that the user's size is not taken for "no maximum given".
 */
#define HEGEL_MAX_SIZE_DEFAULT (UINT64_MAX - 1)

/*
 No offset change after 1970.
 */
#define HEGEL_TIMEZONE_TAG_FIXED (1 << 0)

/*
 Every offset after 1970 is a whole number of hours.
 */
#define HEGEL_TIMEZONE_TAG_WHOLE_HOUR (1 << 1)

/*
 Some offset after 1970 has minutes (`+05:30`, `+05:45`).
 */
#define HEGEL_TIMEZONE_TAG_FRACTIONAL (1 << 2)

/*
 Some offset in the zone's history has seconds (local mean time,
 Africa/Monrovia's `-00:44:30` until 1972).
 */
#define HEGEL_TIMEZONE_TAG_SECONDS (1 << 3)

/*
 One annual pair of one-hour transitions.
 */
#define HEGEL_TIMEZONE_TAG_DST (1 << 4)

/*
 Daylight saving of a size other than one hour (Lord Howe's 30 minutes,
 Troll's two hours).
 */
#define HEGEL_TIMEZONE_TAG_DST_OTHER (1 << 5)

/*
 More than two offset changes in some year (Morocco's Ramadan rule).
 */
#define HEGEL_TIMEZONE_TAG_MULTI (1 << 6)

/*
 A change of standard offset (Europe/Moscow in 2011 and 2014).
 */
#define HEGEL_TIMEZONE_TAG_BASE_CHANGE (1 << 7)

/*
 A transition at local midnight (America/Sao_Paulo, Africa/Cairo).
 */
#define HEGEL_TIMEZONE_TAG_MIDNIGHT (1 << 8)

/*
 A gap or fold that spans local midnight (Asia/Pyongyang in 2015).
 */
#define HEGEL_TIMEZONE_TAG_SPANS_MIDNIGHT (1 << 9)

/*
 A skipped or doubled whole day (Pacific/Apia in 2011).
 */
#define HEGEL_TIMEZONE_TAG_WHOLE_DAY (1 << 10)

/*
 A transition that changes the abbreviation or DST flag but not the
 offset (Europe/Lisbon in 1992).
 */
#define HEGEL_TIMEZONE_TAG_SAME_OFFSET (1 << 11)

/*
 The `-00` undefined offset (`Factory`, `Etc/Unknown`).
 */
#define HEGEL_TIMEZONE_TAG_UNDEFINED (1 << 12)

/*
 A link to another zone's data (`Asia/Calcutta`).
 */
#define HEGEL_TIMEZONE_TAG_LINK (1 << 13)

/*
 A legacy name (`EST`, `EST5EDT`), excluded from the default zone set.
 */
#define HEGEL_TIMEZONE_TAG_LEGACY (1 << 14)

/*
 The POSIX-signed `Etc/GMT+5` family, where `+5` means UTC-5.
 */
#define HEGEL_TIMEZONE_TAG_INVERTED_SIGN (1 << 15)

/*
 Result of a libhegel call. See "Calling convention" in the header
 preamble.
 */
typedef enum {
    /*
     Success.
     */
    HEGEL_OK = 0,
    /*
     libhegel has exhausted its choice budget for this test case and wants
     the caller to abort the body and return.
     */
    HEGEL_E_STOP_TEST = -1,
    /*
     An `assume` / `reject` precondition failed. The current test case is
     invalid and should be discarded.
     */
    HEGEL_E_ASSUME = -2,
    /*
     The underlying backend reported an error. See
     `hegel_context_last_error`.
     */
    HEGEL_E_BACKEND = -3,
    /*
     A handle pointer was NULL where it must be non-NULL.
     */
    HEGEL_E_INVALID_HANDLE = -4,
    /*
     An argument other than a handle was invalid.
     */
    HEGEL_E_INVALID_ARG = -5,
    /*
     `hegel_mark_complete` (or a primitive on the same handle) was called
     for a test case that has already been completed.
     */
    HEGEL_E_ALREADY_COMPLETE = -6,
    /*
     Something was read before it was ready: `hegel_next_test_case`
     without first completing the previous test case,
     `hegel_run_result` before the run finished, or
     `hegel_grammar_draw_result` before the string was complete.
     */
    HEGEL_E_NOT_COMPLETE = -7,
    /*
     An internal invariant failed inside libhegel. Should not happen in
     practice. Please file a bug at
     <https://github.com/hegeldev/hegel/issues>.
     */
    HEGEL_E_INTERNAL = -8,
    /*
     A single test-case or grammar draw handle was used from two threads
     at once. Clone a test-case handle instead; start a draw per thread.
     */
    HEGEL_E_CONCURRENT_USE = -9,
    /*
     A recursive generation attempt must be regenerated from the root.
     From `hegel_recursion_leaf`, the attempt exceeded its leaf budget:
     unwind it — drawing nothing further for it — back to where
     `hegel_new_recursion` was called, then call `hegel_recursion_retry`
     to discard it. From `hegel_recursion_finish`, the completed value
     was mispriced and the engine has already discarded it: drop it and
     start again from the root directly.
     */
    HEGEL_E_RETRY = -10,
    /*
     There is nothing at the index asked for, or nothing left:
     `hegel_grammar_builder_file` past the end of the list of files, or
     `hegel_grammar_draw_next` once no explicit terminal is left to
     supply.
     */
    HEGEL_E_NOT_FOUND = -11,
} hegel_result_t;

/*
 How much libhegel says about a run through the output callback of
 `hegel_run_start`. Set via `hegel_settings_set_verbosity`. The setting
 is also the frontend's to read back (`hegel_settings_get_verbosity`)
 for the output it produces itself — which test cases it prints and
 how it reports a failure — so each level names the engine's own
 output and leaves the frontend's to the frontend.
 */
typedef enum {
    /*
     The run's notices only: the statistics report when
     `show_statistics` is on, a warning when shrinking ran out of time,
     the nondeterminism notice under `HEGEL_ND_WARN`, and where a blob
     replay first diverged from its recording. The default.
     */
    HEGEL_VERBOSITY_NORMAL = 0,
    /*
     None of those notices; libhegel emits nothing.
     */
    HEGEL_VERBOSITY_QUIET = 1,
    /*
     As normal, plus a line as each phase starts and ends and one as
     each test case starts.
     */
    HEGEL_VERBOSITY_VERBOSE = 2,
    /*
     As verbose, plus the engine's own trace: the configuration it
     loaded, the shrinker's progress and profile, and the replay and
     nondeterminism bookkeeping.
     */
    HEGEL_VERBOSITY_DEBUG = 3,
} hegel_verbosity_t;

/*
 Which source of randomness the engine draws from. Set via
 `hegel_settings_set_backend`.
 */
typedef enum {
    /*
     Expand a single seeded PRNG (the base setting). Runs are
     reproducible from the seed and shrinking / replay work as usual.
     */
    HEGEL_BACKEND_DEFAULT = 1,
    /*
     Take fresh entropy from outside the process on every draw: inside
     Antithesis, from its fuzzer through `fuzz_get_random` in
     `/usr/lib/libvoidstar.so`; elsewhere, or when that library cannot be
     loaded, from `/dev/urandom`, falling back to an OS-seeded PRNG on
     platforms without it. Intended for running under Antithesis and
     selected by the shipped `workload` profile; you almost certainly
     don't want it otherwise.
     */
    HEGEL_BACKEND_URANDOM = 2,
} hegel_backend_t;

/*
 How a run reacts when it detects nondeterministic test behavior — a test
 whose structure or outcome changes when the same choices are replayed.
 Set via `hegel_settings_set_nondeterminism_strictness`.
 */
typedef enum {
    /*
     Switch to nondeterministic handling silently: failures are confirmed
     by repeated replay before they are reported or shrunk. The default.
     */
    HEGEL_NONDETERMINISM_QUIET = 0,
    /*
     Switch as under quiet, printing a one-line notice once per run.
     */
    HEGEL_NONDETERMINISM_WARN = 1,
    /*
     Abort the run with a flaky-test / nondeterminism error, for suites
     that use determinism as a lint.
     */
    HEGEL_NONDETERMINISM_ERROR = 2,
} hegel_nondeterminism_strictness_t;

/*
 Aggregate outcome of a finished run, read via `hegel_run_result_status`.

 Value 3 (`HEGEL_RUN_STATUS_FAILED_NONDETERMINISTIC`, removed in the
 0.35 ABI break) is retired and must never be reused for a new meaning:
 bindings built against the old header may still compare against it.
 */
typedef enum {
    /*
     The property held across every generated test case.
     */
    HEGEL_RUN_STATUS_PASSED = 0,
    /*
     The property failed. Inspect each distinct counterexample.
     */
    HEGEL_RUN_STATUS_FAILED = 1,
    /*
     The run itself failed — a failed health check, a nondeterminism
     abort under `error` strictness, a violated engine invariant — and
     produced no verdict on the property. There are no failures to
     inspect; read the kind with `hegel_run_result_error_kind` and the
     message with `hegel_run_result_error`.

     A failing nondeterministic run reports plain
     `HEGEL_RUN_STATUS_FAILED`: its failures carry a caveat
     (`hegel_failure_caveat`) and, when confirmed, a reproduce blob. A
     blobless failure is reported from its output
     (`hegel_failure_output`).
     */
    HEGEL_RUN_STATUS_ERROR = 2,
} hegel_run_status_t;

/*
 Why a run ended in `HEGEL_RUN_STATUS_ERROR`, read via
 `hegel_run_result_error_kind`. The message from `hegel_run_result_error`
 is for people; this is for the binding to pick which error to raise
 without parsing it.
 */
typedef enum {
    /*
     The run did not error: its status is not `HEGEL_RUN_STATUS_ERROR`.
     */
    HEGEL_RUN_ERROR_NONE = 0,
    /*
     A health check failed; `hegel_run_result_error_kind` also names
     which one as a `hegel_health_check_t` value.
     */
    HEGEL_RUN_ERROR_HEALTH_CHECK = 1,
    /*
     Under `HEGEL_NONDETERMINISM_ERROR`, the test produced different
     outcomes when replayed on identical data.
     */
    HEGEL_RUN_ERROR_FLAKY = 2,
    /*
     Under `HEGEL_NONDETERMINISM_ERROR`, data generation diverged when
     the same choice sequence was replayed.
     */
    HEGEL_RUN_ERROR_NONDETERMINISTIC = 3,
    /*
     The test's assumptions could not be satisfied: no valid test case
     was ever generated.
     */
    HEGEL_RUN_ERROR_UNSATISFIABLE = 4,
    /*
     The caller misused libhegel at run scope — violated the driving
     contract or launched the process with an invalid configuration. The
     message says what to fix.
     */
    HEGEL_RUN_ERROR_USAGE = 5,
    /*
     A violated internal invariant of libhegel: a bug in Hegel, with the
     bug-report framing in the message.
     */
    HEGEL_RUN_ERROR_INTERNAL = 6,
} hegel_run_error_kind_t;

/*
 How a wall-clock time maps to instants in a time zone; see
 `hegel_timezone_resolve`.
 */
typedef enum {
    /*
     Exactly one instant.
     */
    HEGEL_TIMEZONE_KIND_UNIQUE = 0,
    /*
     None: the clocks skipped it.
     */
    HEGEL_TIMEZONE_KIND_GAP = 1,
    /*
     Two: the clocks repeated it.
     */
    HEGEL_TIMEZONE_KIND_FOLD = 2,
} hegel_timezone_kind_t;

/*
 A phase of the property-test loop, used as a bit flag.

 A bitwise OR of these is passed to `hegel_settings_set_phases`. The
 default is `HEGEL_PHASE_ALL`. Turn a phase off for debugging or replay
 tooling.
 */
typedef enum {
    /*
     Run hard-coded explicit examples (none today, reserved for future use).
     */
    HEGEL_PHASE_EXPLICIT = (1 << 0),
    /*
     Replay counterexamples persisted from previous runs. If a database
     path and database key aren't passed, this phase is a no-op.
     */
    HEGEL_PHASE_REUSE = (1 << 1),
    /*
     Randomly generate fresh test cases up to the `test_cases` budget.
     */
    HEGEL_PHASE_GENERATE = (1 << 2),
    /*
     Optimise toward observed `hegel_target` scores between generation
     rounds: hill-climbing on deterministic runs, a measured race under
     nondeterministic handling.
     */
    HEGEL_PHASE_TARGET = (1 << 3),
    /*
     Shrink discovered failing examples.
     */
    HEGEL_PHASE_SHRINK = (1 << 4),
    /*
     All five phases enabled. The default.
     */
    HEGEL_PHASE_ALL = 31,
} hegel_phase_t;

/*
 A health check, used as a bit flag.

 A bitwise OR of these is passed to
 `hegel_settings_set_suppress_health_check`. The default is all enabled.
 */
typedef enum {
    /*
     Aborts the run if too many draws are rejected by assumptions.
     */
    HEGEL_HC_FILTER_TOO_MUCH = (1 << 0),
    /*
     Aborts the run if individual test cases take too long.
     */
    HEGEL_HC_TOO_SLOW = (1 << 1),
    /*
     Aborts the run if generated values are too large.
     */
    HEGEL_HC_TEST_CASES_TOO_LARGE = (1 << 2),
    /*
     Aborts the run if the first generated test case is already
     disproportionately large.
     */
    HEGEL_HC_LARGE_INITIAL_TEST_CASE = (1 << 3),
} hegel_health_check_t;

/*
 Outcome of a single test case. Passed to `hegel_mark_complete`.
 */
typedef enum {
    /*
     The test body ran to completion without issues.
     */
    HEGEL_STATUS_VALID = 0,
    /*
     An assumption was violated in this test case.
     */
    HEGEL_STATUS_INVALID = 1,
    /*
     libhegel ran out of choice budget mid test case, typically because a
     draw returned `HEGEL_E_STOP_TEST`. Treat the case as inconclusive.
     */
    HEGEL_STATUS_OVERRUN = 2,
    /*
     The property failed and this test case is a counterexample.
     */
    HEGEL_STATUS_INTERESTING = 3,
} hegel_status_t;

/*
 The unit the time part of a drawn time, datetime, zoned datetime,
 timestamp or duration is counted in.
 */
typedef enum {
    HEGEL_PRECISION_NANOSECONDS = 0,
    HEGEL_PRECISION_MICROSECONDS = 1,
    HEGEL_PRECISION_MILLISECONDS = 2,
    HEGEL_PRECISION_SECONDS = 3,
    HEGEL_PRECISION_MINUTES = 4,
    HEGEL_PRECISION_HOURS = 5,
} hegel_precision_t;

/*
 What a zoned datetime draw does with a wall time the clocks skipped;
 see `hegel_zoned_spec_set_imaginary`.
 */
typedef enum {
    /*
     Report it, with kind `HEGEL_TIMEZONE_KIND_GAP`.
     */
    HEGEL_IMAGINARY_ALLOW = 0,
    /*
     Draw another wall time, or move a replayed one past the gap.
     */
    HEGEL_IMAGINARY_AVOID = 1,
} hegel_imaginary_t;

/*
 Which instant a zoned datetime draw means by a wall time the clocks
 repeated; see `hegel_zoned_spec_set_ambiguous`.
 */
typedef enum {
    /*
     Either, decided by a drawn fold.
     */
    HEGEL_AMBIGUOUS_BOTH = 0,
    /*
     The earlier.
     */
    HEGEL_AMBIGUOUS_EARLIER = 1,
    /*
     The later.
     */
    HEGEL_AMBIGUOUS_LATER = 2,
} hegel_ambiguous_t;

/*
 The values a UTC offset draw restricts itself to; see
 `hegel_generate_offset`.
 */
typedef enum {
    HEGEL_OFFSET_GRANULARITY_HOURS = 0,
    HEGEL_OFFSET_GRANULARITY_QUARTER_HOURS = 1,
    HEGEL_OFFSET_GRANULARITY_MINUTES = 2,
    HEGEL_OFFSET_GRANULARITY_SECONDS = 3,
} hegel_offset_granularity_t;

/*
 A unit of a calendar span; see `hegel_span_spec_set_unit_bounds`.
 */
typedef enum {
    HEGEL_SPAN_UNIT_YEARS = 0,
    HEGEL_SPAN_UNIT_MONTHS = 1,
    HEGEL_SPAN_UNIT_WEEKS = 2,
    HEGEL_SPAN_UNIT_DAYS = 3,
    HEGEL_SPAN_UNIT_HOURS = 4,
    HEGEL_SPAN_UNIT_MINUTES = 5,
    HEGEL_SPAN_UNIT_SECONDS = 6,
    HEGEL_SPAN_UNIT_MILLISECONDS = 7,
    HEGEL_SPAN_UNIT_MICROSECONDS = 8,
    HEGEL_SPAN_UNIT_NANOSECONDS = 9,
} hegel_span_unit_t;

/*
 How the signs of a span's units are drawn; see
 `hegel_span_spec_set_sign`.
 */
typedef enum {
    /*
     One sign for every unit.
     */
    HEGEL_SPAN_SIGN_UNIFORM = 0,
    /*
     Each unit signed on its own.
     */
    HEGEL_SPAN_SIGN_MIXED = 1,
    /*
     Magnitudes only.
     */
    HEGEL_SPAN_SIGN_NONNEGATIVE = 2,
} hegel_span_sign_t;

/*
 What a zone has in force after its explicit transitions; see
 `hegel_zone_data_t` and `hegel_zone_oracle_t`.
 */
typedef enum {
    /*
     The last transition's type, or the initial type, for ever.
     */
    HEGEL_ZONE_AFTER_HOLD = 0,
    /*
     The yearly rule in the data's `standard`, `dst`, `dst_start` and
     `dst_end` fields.
     */
    HEGEL_ZONE_AFTER_RULE = 1,
    /*
     A yearly rule inferred from the transitions of the last year the
     data covers and the year before it: none when neither year has a
     transition, daylight saving between the same two types on dates one
     rule names in both years, or else the last type held. Of the rules
     that name both years' dates, the one that also names the dates of
     the most consecutive earlier years (up to 28) is taken, so that a
     rule such as "the last Sunday of March at 01:00" wins over one that
     fits two years by coincidence.
     */
    HEGEL_ZONE_AFTER_INFER = 2,
} hegel_zone_after_t;

/*
 How a `hegel_zone_rule_date_t` names its day (RFC 9636 §3.3.1).
 */
typedef enum {
    /*
     `Jn`: day `day` of the year in `[1, 365]`, never counting February
     29.
     */
    HEGEL_ZONE_RULE_DAY_JULIAN = 0,
    /*
     `n`: day `day` of the year in `[0, 365]`, counting February 29.
     */
    HEGEL_ZONE_RULE_DAY_ZERO_BASED = 1,
    /*
     `Mm.w.d`: weekday `weekday` (0 is Sunday) of week `week` (1 to 5, 5
     meaning the last) of month `month`.
     */
    HEGEL_ZONE_RULE_DAY_MONTH_WEEK_DAY = 2,
} hegel_zone_rule_day_t;

/*
 Opaque handle to an engine-managed variable-length collection.

 Created by `hegel_new_collection` on a test case; driven by
 `hegel_collection_more` / `hegel_collection_reject` through any handle of
 the *same* test-case family (the root or any clone) — the continue/stop
 decisions are drawn from whichever handle makes the call. A collection
 must not be used from two threads at once: the operations take an
 internal non-blocking lock and return `HEGEL_E_CONCURRENT_USE` on
 contention.

 The handle is independent of the test case and run it was created under:
 free it with `hegel_collection_free` exactly once, at any point — before
 or after the test case or run is freed, in any order relative to other
 frees.
 */
typedef struct hegel_collection_t hegel_collection_t;

/*
 Opaque error-reporting context: holds the diagnostic message of a failed
 call. Passed as the first argument to nearly every function.
 */
typedef struct hegel_context_t hegel_context_t;

/*
 The weekday and month masks of a date draw

 Build one with `hegel_date_options_new`, whose defaults allow every
 weekday and every month, change it with the `hegel_date_options_set_*`
 setters and free it with `hegel_date_options_free`. Options may be
 drawn from by any number of test cases and threads once configured;
 each setter call requires exclusive access.
 */
typedef struct hegel_date_options_t hegel_date_options_t;

/*
 One distinct interesting test case surfaced by the run.
 `hegel_run_result_failure` writes a caller-owned run result.
 Reading strings within the run result via `hegel_failure_origin` /
 `_reproduction_blob` returns borrowed strings that stay valid until
 the memory is released with `hegel_failure_free`. The snapshot is
 independent of the result and run it came from.

 A failure carries the origin `libhegel` grouped on and the reproduce blob.
 The diagnostic comes from the stamped final-replay capture; the blob is
 for reproducing the failure later via `hegel_run_start_blob`.
 */
typedef struct hegel_failure_t hegel_failure_t;

/*
 A grammar to draw strings of

 Build one with `hegel_grammar_new` from a `hegel_grammar_builder_t`; the
 grammar is checked and compiled at construction. A grammar is immutable
 after construction and may be shared freely across test cases and
 threads. Free it with `hegel_grammar_free` once no draws will use it
 again.
 */
typedef struct hegel_grammar_t hegel_grammar_t;

/*
 A grammar and its imported files, gathered before compilation.

 Create with `hegel_grammar_builder_new`, then supply each requested file:

 ```c
 for (size_t i = 0;; i++) {
     hegel_string_t path;
     if (hegel_grammar_builder_file(ctx, b, i, &path) == HEGEL_E_NOT_FOUND)
         break;
     hegel_grammar_builder_provide(ctx, b, i, &text);  // or NULL
 }
 ```

 The list grows as files are provided. Once all are supplied, compile
 with `hegel_grammar_new` and free with `hegel_grammar_builder_free`.

 Paths: a path is slash-separated and relative, and ends in `.lark`.
 `%import a.b.X` needs `a/b.lark`. A relative `%import .c.X` in
 `x/y.lark` needs `x/c.lark`. The root grammar sits at the top level.
 Every component of a path is a Lark name (`[_a-zA-Z][_a-zA-Z0-9]*`),
 excluding empty components, `.`, `..`, backslashes and NULs.

 Each path is requested once. Cycles are errors, identified by file path.

 The frontend serves one tree of files, with no search path. A missing
 file falls back to the bundled grammar at that path (`common.lark`,
 `lark.lark`, `python.lark` or `unicode.lark`) only when all imports of
 it are absolute. Relative imports require a frontend file.
 */
typedef struct hegel_grammar_builder_t hegel_grammar_builder_t;

/*
 Opaque handle to one draw of a grammar string whose explicit terminals
 take values the caller draws: libhegel draws the string, and the
 caller supplies a value for each occurrence of an explicit terminal,
 which libhegel splices in where the terminal's placeholder marker
 stood.

 Create one with `hegel_grammar_draw_new` for each string to draw, then
 loop:

 ```c
 size_t terminal;
 hegel_result_t rc;
 while ((rc = hegel_grammar_draw_next(ctx, tc, draw, &terminal)) == HEGEL_OK) {
     // draw a value for explicit_names[terminal] from tc
     hegel_grammar_draw_provide(ctx, draw, value);
 }
 if (rc == HEGEL_E_NOT_FOUND)
     hegel_grammar_draw_result(ctx, draw, &string);
 hegel_grammar_draw_free(ctx, draw);
 ```

 The values count toward the draw's size cap like the grammar's own
 characters. When they push the string over it, libhegel discards the
 attempt and draws the string again, with less of the cap for the
 grammar's own text, and `hegel_grammar_draw_next` asks for values for
 the new string's terminals from the start. After `HEGEL_FILTER_ATTEMPTS`
 attempts that do not fit, it rejects the test case. The values are
 beyond the lexing checks libhegel makes on the rest of the string: it
 is the caller's part to draw values that read as the terminal where
 they land.

 A draw belongs to the choice stream of the test-case handle it is
 first advanced with: `hegel_grammar_draw_next` accepts that handle and
 any handle sharing its stream (such as a block handle from
 `hegel_test_case_block`), and returns `HEGEL_E_INVALID_ARG` for a
 handle on another stream, such as a clone from `hegel_test_case_clone`
 or a handle for a later test case, so start a new draw for each test
 case. Draw each value it asks for from that same test case too.

 A draw handle may be used by at most one thread at a time. Concurrent
 calls on it return `HEGEL_E_CONCURRENT_USE`.

 The handle keeps what it needs of the grammar alive, so the grammar
 may be freed first. Free the handle with `hegel_grammar_draw_free`
 exactly once.
 */
typedef struct hegel_grammar_draw_t hegel_grammar_draw_t;

/*
 Opaque handle to an engine-managed *variable pool* for stateful testing.

 Created by `hegel_new_pool` on a test case; driven by `hegel_pool_add` /
 `hegel_pool_generate` through any handle of the *same* test-case family
 (the root or any clone) — the draw comes from whichever handle makes the
 call. Unlike a collection, a pool may legitimately be shared between
 clone handles driven from parallel threads: it holds an internal lock,
 so concurrent operations serialize instead of erroring. (Which variable
 a concurrent draw picks then depends on scheduling order, with the usual
 replay caveat for racy tests.)

 The handle is independent of the test case and run it was created under:
 free it with `hegel_pool_free` exactly once, at any point — before or
 after the test case or run is freed, in any order relative to other
 frees.
 */
typedef struct hegel_pool_t hegel_pool_t;

/*
 A pretty-printer document.

 Built from three primitives: `hegel_printer_text` emits unbreakable text,
 `hegel_printer_breakable` marks a point that renders as a separator if the
 enclosing group fits on one line and as a newline plus indentation if it
 does not, and `hegel_printer_begin_group` / `hegel_printer_end_group`
 delimit the groups those decisions are made over. Breaking is
 all-or-nothing per group, decided outermost groups first. The engine only
 provides the layout machinery; what gets printed — and in which language's
 syntax — is entirely the client's choice. A client that can only format a
 value flat — with its language's default debug formatter — hands the
 result to `hegel_printer_reflow`, which recovers the bracket structure
 and emits it through those same primitives.

 Two facilities support printing values *while generating them*:
 `hegel_printer_deferred` opens a hole whose content is written later
 (while the test body runs) and spliced in by `hegel_printer_resolve`, and
 `hegel_printer_begin_speculative` buffers output that a rejected draw
 (a filter retry, a failed assumption) can retract.

 Create a standalone document with `hegel_printer_new`, or fetch a handle
 onto a test-case handle's region of the family document with
 `hegel_test_case_printer`.

 # Ownership and concurrency

 A printer handle addresses one *region* of a document — the document
 body for a root handle, or a hole for a handle from
 `hegel_printer_deferred`. Handles follow the test-case handles' model: a
 handle may move between threads, but belongs to one thread at a time —
 concurrent operations on the *same* handle return
 `HEGEL_E_CONCURRENT_USE`. To print from several threads, give each
 thread its own region: `hegel_printer_deferred` opens a hole at the
 handle's current position, and content written into it from any thread,
 on any schedule, renders at that anchor point — so concurrent output is
 deterministic, and two handles never interleave within one region.

 Every handle — including those returned by `hegel_printer_deferred` —
 must be released with `hegel_printer_free`.
 */
typedef struct hegel_printer_t hegel_printer_t;

/*
 Options for constructing a pretty-printer document.

 Construct with `hegel_printer_options_new`, configure via the
 `hegel_printer_options_set_*` functions, pass to `hegel_printer_new` /
 `hegel_test_case_printer`, and free with `hegel_printer_options_free`.
 Every option has a default, and a NULL options pointer means "all
 defaults", so callers that are happy with the defaults never construct
 one. New options are added as new setters, never by changing existing
 signatures.

 An options handle only parameterizes construction: it is read during the
 construction call and may be freed (or reconfigured and reused)
 immediately afterwards.
 */
typedef struct hegel_printer_options_t hegel_printer_options_t;

/*
 Opaque handle to an engine-managed *recursive generation scope*: the
 leaf budget and retry bookkeeping for one draw of a recursively defined
 value (a tree, a document, ...).

 Created by `hegel_new_recursion` on a test case, once per recursive
 value drawn; driven by `hegel_recursion_branch` / `hegel_recursion_leaf`
 / `hegel_recursion_retry` / `hegel_recursion_finish` through any handle
 of the *same* test-case family (the root or any clone) — decisions are
 drawn from whichever handle makes the call. Like a pool, the scope holds
 an internal lock, so clone handles driven from parallel threads share
 the leaf budget safely.

 The protocol, for one sub-value (starting with the root at depth 0):
 call `hegel_recursion_branch`; on `true` invoke the user's branch
 function, drawing each of its sub-values at `depth + 1` with this same
 protocol; on `false` call `hegel_recursion_leaf` and then draw one leaf.
 When `hegel_recursion_leaf` returns `HEGEL_E_RETRY` the attempt has
 outgrown the leaf budget: unwind out of the user's generators without
 drawing anything further, call `hegel_recursion_retry`, and on `HEGEL_OK`
 start the whole value again from the root. Once the root sub-value has
 finished, call `hegel_recursion_finish`: `HEGEL_OK` accepts the value,
 while `HEGEL_E_RETRY` means the engine discarded the attempt as
 mispriced — drop the value and start again from the root (without
 calling `hegel_recursion_retry`). All policy — the branch probabilities
 and their adaptation to the branch arities actually produced, the depth
 and leaf limits, and when to give up — lives in the engine, so recursive
 values are identically distributed in every language frontend.

 The handle is independent of the test case and run it was created under:
 free it with `hegel_recursion_free` exactly once, at any point — before
 or after the test case or run is freed, in any order relative to other
 frees.
 */
typedef struct hegel_recursion_t hegel_recursion_t;

/*
 Options for `hegel_printer_reflow`.

 Construct with `hegel_reflow_options_new` and free with
 `hegel_reflow_options_free`. There are no settable options yet; the
 handle exists so that reflow calls have somewhere to take them when they
 arrive, without changing any signature. Every option will have a
 default, and a NULL options pointer means "all defaults".
 */
typedef struct hegel_reflow_options_t hegel_reflow_options_t;

/*
 Opaque handle to an engine-managed *repeat loop*: a test body that runs
 again and again, each run an *iteration*, for as long as libhegel wants
 another one. It is what a frontend's `repeat` is made of, so that every
 language runs the same number of iterations from the same choices and
 shrinks a failing loop the same way.

 Created by `hegel_new_repeat` on a test case; driven by
 `hegel_repeat_more` / `hegel_repeat_failed` through any handle of the
 *same* test-case family (the root or any clone) — the decisions are
 drawn from whichever handle makes the call. A loop must not be used from
 two threads at once: the operations take an internal non-blocking lock
 and return `HEGEL_E_CONCURRENT_USE` on contention.

 The protocol: call `hegel_repeat_more`; on `true` run the body once,
 then call `hegel_repeat_more` again. An iteration that ends on a failed
 assumption is simply over — the loop goes on, and the iteration still
 counts. An iteration that ends on any other failure ends the loop: call
 `hegel_repeat_failed`, then complete the test case as interesting. On
 `false` the loop is over and the body must not run again; what the
 caller does then (typically end the test case as valid) is its own. The
 caller prints each iteration's heading and indents its output itself;
 libhegel prints nothing.

 The handle is independent of the test case and run it was created under:
 free it with `hegel_repeat_free` exactly once, at any point — before or
 after the test case or run is freed, in any order relative to other
 frees.
 */
typedef struct hegel_repeat_t hegel_repeat_t;

/*
 In-flight property-test run.

 The caller starts a run, repeatedly asks for the next test case, reports
 its outcome, and reads the run result after all test cases have been
 run.

 The run handle owns the suspended run loop as a future, and each
 `hegel_next_test_case` call resumes it on the calling thread until it
 returns the next test case or finishes.
 */
typedef struct hegel_run_t hegel_run_t;

/*
 A run result is the outcome of a finished run, returned as a
 caller-owned copy. It stays valid after `hegel_run_free`, and is
 released separately.

 A failed run produced counterexamples to the property. An errored run
 produced no verdict on the property at all, so it has no failures to
 inspect. A run errors on a failed health check, a nondeterminism
 mismatch under `error` strictness (the other strictness levels handle
 the nondeterminism instead), or a violated internal invariant of
 libhegel.
 */
typedef struct hegel_run_result_t hegel_run_result_t;

/*
 A settings handle is built up with setters, handed to `hegel_run_start`,
 and then freed. Settings can be reused across runs.

 A configured handle may be shared across threads, but do not call setters
 concurrently on the same handle, or concurrently with
 `hegel_settings_get_database` reads of it.
 */
typedef struct hegel_settings_t hegel_settings_t;

/*
 The bounds and sign policy of a calendar span draw

 Build one with `hegel_span_spec_new`, which enables no unit and draws
 one sign for every unit; enable units with
 `hegel_span_spec_set_unit_bounds`, set the policy with
 `hegel_span_spec_set_sign`, check it with `hegel_span_spec_validate`
 and free it with `hegel_span_spec_free`.

 The setters may be called in any order: each checks only its own
 arguments. What depends on several settings together (whether the sign
 policy admits a value within the units' bounds, whether any unit is
 enabled) is checked by `hegel_span_spec_validate` and by every draw. A
 frontend calls `hegel_span_spec_validate` when it builds its
 generator, after the setters, to report a bad configuration there
 rather than at the first draw.

 A spec may be validated and drawn from by any number of test cases and
 threads at once; each setter call requires exclusive access.
 */
typedef struct hegel_span_spec_t hegel_span_spec_t;

/*
 Opaque handle to an engine-owned *state machine* for stateful
 (rule-based) testing, sequential or concurrent.

 Created by `hegel_new_state_machine` on a test case, declared with
 `hegel_state_machine_add_rule` / `hegel_state_machine_add_invariant`,
 sealed by `hegel_state_machine_start`, and driven by
 `hegel_state_machine_next_group` / `hegel_state_machine_next_rule` /
 `hegel_state_machine_rule_rejected` through any handle of the *same*
 test-case family (the root or any clone) — each choice is drawn from
 whichever handle makes the call. The machine holds an internal lock, so
 concurrent use from two clone handles serializes instead of erroring.

 The handle is independent of the test case and run it was created under:
 free it with `hegel_state_machine_free` exactly once, at any point —
 before or after the test case or run is freed, in any order relative to
 other frees.
 */
typedef struct hegel_state_machine_t hegel_state_machine_t;

/*
 Specification of a string draw

 Build one with a `hegel_string_generator_*` constructor (text, regex,
 email, url, domain). Every parameter is validated at construction.
 A generator is immutable after construction and may be shared freely
 across test cases and threads. Free it with
 `hegel_string_generator_free` once no draws will use it again.
 */
typedef struct hegel_string_generator_t hegel_string_generator_t;

/*
 A test-case handle is what a test body draws from. The caller drives it
 with the per-test-case primitives, concludes it with
 `hegel_mark_complete`, and releases it with `hegel_test_case_free`.

 A test case is a single execution of the test function and the concrete
 values generated for it. Cloning a handle yields more handles onto the
 same test case, each with its own choice sequence.
 */
typedef struct hegel_test_case_t hegel_test_case_t;

/*
 The allowed names of a time zone draw

 Build one with `hegel_timezone_spec_new`, which allows every name of
 the process's default zone source (the bundled database unless
 `hegel_set_default_zone_source` set another) with link names in and
 legacy names out, change it with the `hegel_timezone_spec_set_*`
 setters, check it with `hegel_timezone_spec_validate`, and free it with
 `hegel_timezone_spec_free` once no draws will use it again.

 The setters may be called in any order: each checks only its own
 argument. What depends on several settings together (an explicit name
 the source lacks when opaque names are not accepted, a set with no
 name at all) is checked once, by `hegel_timezone_spec_validate` or by
 the first draw after the last setter, and that is also when the
 source's names are read and the source is asked about each (which may
 call its loader). A frontend calls `hegel_timezone_spec_validate` when
 it builds its generator, after the setters, to report a bad
 configuration there rather than at the first draw.

 A spec may be validated and drawn from by any number of test cases and
 threads at once; each setter call requires exclusive access.
 */
typedef struct hegel_timezone_spec_t hegel_timezone_spec_t;

/*
 A source of time zone data

 The zone data the time zone and zoned datetime draws and the
 `hegel_timezone_*` queries classify, target and resolve against: the
 database the code under test uses, rather than the one bundled in
 libhegel. Build an empty source with `hegel_zone_source_new`, fill it
 with `hegel_zone_source_add_*`, `hegel_zone_source_declare` and
 `hegel_zone_source_set_loader`, and free it with
 `hegel_zone_source_free`; `hegel_zone_source_bundled` gives a handle to
 the bundled database. Make it the process's default with
 `hegel_set_default_zone_source`, or attach it to one time zone spec with
 `hegel_timezone_spec_set_source`. Freeing a handle does not invalidate
 the default or a spec using the source, which keep it alive.

 A source may be used by any number of threads, including while it is
 being filled; a spec reads the names a source knows when the spec is
 first validated or drawn from, so add or declare names before then.
 Data added for a name replaces what the source had for it.

 Zone data is never freed. The engine keeps one copy of each distinct
 zone (its name, types, transitions and rule) ever added to any source,
 and of each distinct version and primary-name string, for the life of
 the process, which is what lets it hand their strings out as static
 ones. Freeing a source releases its table of names and its loader, not
 the zones. Adding the same data again costs nothing; a program that
 keeps adding zones that differ (an oracle probed over ever-changing
 ranges, say) grows without bound.
 */
typedef struct hegel_zone_source_t hegel_zone_source_t;

/*
 The bounds and policies of a zoned datetime draw

 Build one with `hegel_zoned_spec_new`, whose defaults are the whole
 civil range of years `[-999999, 999999]` on the wall clock, nanosecond
 precision, gap times allowed and both folds drawn; change it with the
 `hegel_zoned_spec_set_*` setters, check it with
 `hegel_zoned_spec_validate` and free it with `hegel_zoned_spec_free`.

 The setters may be called in any order: each checks only its own
 arguments. What depends on several settings together (bounds of both
 kinds, bounds that hold no value at the precision) is checked by
 `hegel_zoned_spec_validate` and by every draw. A frontend calls
 `hegel_zoned_spec_validate` when it builds its generator, after the
 setters, to report a bad configuration there rather than at the first
 draw.

 A spec may be validated and drawn from by any number of test cases and
 threads at once; each setter call requires exclusive access.
 */
typedef struct hegel_zoned_spec_t hegel_zoned_spec_t;

/*
 Per-line output callback, passed to `hegel_run_start` /
 `hegel_test_case_from_blob` (see there for the full contract). `user_data`
 is the pointer supplied alongside the callback; `line` is one line of
 engine output, NUL-terminated UTF-8 of `len` bytes (not counting the
 terminator) without a trailing newline, valid only for the duration of
 the call.
 */
typedef void (*hegel_output_callback_t)(void *user_data, const char *line, size_t len);

/*
 A UTF-8 string view. Ownership is documented by each function.
 `len` counts bytes. Inputs need no NUL
 terminator; zero length accepts any pointer, including NULL. Output
 strings have non-NULL data and a trailing NUL, including empty strings.
 `len` excludes the terminator. Interior NUL bytes are preserved; use
 `len` to read the complete string.
 Optional strings use a nullable pointer to this type: NULL means absent,
 and a pointer to an empty string means present and empty. The caller
 keeps input bytes alive for the call. Output bytes borrow their
 documented owner, unless the function explicitly transfers ownership.
 */
typedef struct {
    const char *data;
    size_t len;
} hegel_string_t;

/*
 Receives a borrowed observation and the identity of its delivery thread.
 */
typedef void (*hegel_observability_callback_t)(void *user_data,
                                               hegel_string_t record,
                                               uint64_t thread_id);

/*
 Releases the data of one registration after its last delivery finishes.
 */
typedef void (*hegel_observability_release_t)(void *user_data);

/*
 An engine-allocated byte buffer returned by `hegel_generate_bytes`.

 The caller owns the buffer and must release it with
 `hegel_generate_bytes_result_free` (freeing through any other allocator
 is undefined behaviour). `data` is never NULL after a successful draw,
 even for `len == 0`.
 */
typedef struct {
    uint8_t *data;
    size_t len;
} hegel_generate_bytes_result_t;

/*
 An owned UTF-8 string allocated by libhegel. Only strings explicitly
 returned with ownership may be released with `hegel_owned_string_free`.

 `data` points to `len` bytes of UTF-8 followed by a NUL terminator.
 Interior NUL bytes are preserved (the drawn alphabet can include
 U+0000), so use `len` to read the complete string. The caller owns the
 buffer and must release it with
 `hegel_owned_string_free` (freeing through any other allocator
 is undefined behaviour). `data` is never NULL after a successful draw,
 even for `len == 0`.
 */
typedef hegel_string_t hegel_owned_string_t;

/*
 A drawn proleptic Gregorian calendar date: `year` in
 `[-999999, 999999]` (bounded by the range passed to
 `hegel_generate_date`), `month` in `[1, 12]`, `day` in
 `[1, days-in-month]`.
 */
typedef struct {
    int32_t year;
    uint8_t month;
    uint8_t day;
} hegel_date_t;

/*
 A drawn time of day: `hour` in `[0, 23]`, `minute` and `second` in
 `[0, 59]`, `nanosecond` in `[0, 999999999]`.
 */
typedef struct {
    uint8_t hour;
    uint8_t minute;
    uint8_t second;
    uint32_t nanosecond;
} hegel_time_t;

/*
 A drawn naive datetime (a date plus a time of day, no timezone).
 */
typedef struct {
    hegel_date_t date;
    hegel_time_t time;
} hegel_datetime_t;

/*
 An engine-allocated string buffer returned by `hegel_printer_value`.

 `data` points to `len` bytes of UTF-8 followed by a NUL terminator.
 Interior NUL bytes are preserved, so use `len` to read the complete
 string. The caller owns the buffer and must release it with
 `hegel_printer_value_result_free` (freeing through any other allocator is
 undefined behaviour). `data` is never NULL after a successful call, even
 for `len == 0`.
 */
typedef struct {
    char *data;
    size_t len;
} hegel_printer_value_result_t;

/*
 An instant: `second`s since the Unix epoch and a `nanosecond` in
 `[0, 999999999]` counted forward from that second, so -1.5 s is
 `{-2, 500000000}`. (A `hegel_duration_t` splits differently: its two
 fields share a sign, so -1.5 s is `{-1, -500000000}`.)
 */
typedef struct {
    int64_t second;
    uint32_t nanosecond;
} hegel_timestamp_t;

/*
 A wall-clock time resolved against a time zone by
 `hegel_timezone_resolve`.
 */
typedef struct {
    /*
     A `hegel_timezone_kind_t`, 32 bits wide.
     */
    hegel_timezone_kind_t kind;
    /*
     For a gap or fold, the offsets (seconds east of UT) in force before
     and after the transition; both equal to `offset_seconds` otherwise.
     */
    int32_t offset_before;
    int32_t offset_after;
    /*
     The offset in force at `timestamp`: for a gap `offset_after`, since
     the resolved instant lies after the transition.
     */
    int32_t offset_seconds;
    /*
     False only for `Etc/Unknown`, whose offset is unknown and reported
     as 0.
     */
    bool offset_known;
    /*
     The resolved instant under the rule every library's default agrees
     on: the unique one; for a gap the wall time read with
     `offset_before`, which shifts it forward by the gap's length; for a
     fold the earlier instant (the later is `timestamp + offset_before -
     offset_after`).
     */
    hegel_timestamp_t timestamp;
} hegel_timezone_resolution_t;

/*
 The offset in force at an instant, from `hegel_timezone_offset_at`.
 */
typedef struct {
    /*
     Seconds east of UT; 0 when not `offset_known`.
     */
    int32_t offset_seconds;
    /*
     False only for `Etc/Unknown`.
     */
    bool offset_known;
    /*
     The tz database's DST flag for the local time type, informational
     only: the main and rearguard data disagree on it for zones with
     negative DST such as Europe/Dublin.
     */
    bool is_dst;
    /*
     The abbreviation in force, such as `"EST"` or `"+0530"`, as a
     static string valid for the program's lifetime; `"-00"` for
     `Etc/Unknown`.
     */
    hegel_string_t abbreviation;
} hegel_timezone_offset_t;

/*
 What a zone source knows about a time zone name, from
 `hegel_timezone_info` (the process's default zone source) or
 `hegel_timezone_info_in` (a given one).
 */
typedef struct {
    /*
     Whether the name is one the source knows or `Etc/Unknown`; the
     other fields are zero when it is not.
     */
    bool known;
    /*
     The name of the zone whose data applies: the link target for a link
     name, the name itself otherwise. A static string valid for the
     program's lifetime, or empty when not `known`.
     */
    hegel_string_t primary_name;
    /*
     Whether the name is a link to `primary_name`.
     */
    bool is_link;
    /*
     The name's position on the shrink ladder: `UTC` is 0 and every
     name of the bundled catalogue has its own rank; a name the
     catalogue lacks reports the rank after all of those, and
     `Etc/Unknown` reports `UINT16_MAX`.
     */
    uint16_t rank;
    /*
     The zone's feature tags, a bitwise OR of the `HEGEL_TIMEZONE_TAG_*`
     constants.
     */
    uint32_t tags;
} hegel_timezone_info_t;

/*
 A local time type: an offset, its DST flag and its abbreviation.
 */
typedef struct {
    /*
     Seconds east of UT, less than two days in magnitude.
     */
    int32_t utoff;
    /*
     Informational: reported by `hegel_timezone_offset_at`, never used
     to classify.
     */
    bool is_dst;
    /*
     Such as `"EST"`; no NUL bytes.
     */
    hegel_string_t abbreviation;
} hegel_zone_type_t;

/*
 An explicit transition: from `instant` (Unix seconds) on, `local_type`
 is in force.
 */
typedef struct {
    int64_t instant;
    hegel_zone_type_t local_type;
} hegel_zone_transition_t;

/*
 When a yearly rule's transition happens: `time` seconds (within ±167
 hours) after local midnight of the day `kind` and its fields name, in
 the offset in force before the transition.
 */
typedef struct {
    /*
     A `hegel_zone_rule_day_t`, 32 bits wide.
     */
    uint32_t kind;
    /*
     The day of the year, for the Julian and zero-based forms.
     */
    uint16_t day;
    /*
     For the month form: the month in `[1, 12]`.
     */
    uint8_t month;
    /*
     For the month form: the week in `[1, 5]`, 5 meaning the last.
     */
    uint8_t week;
    /*
     For the month form: the weekday in `[0, 6]`, 0 being Sunday, as
     in a POSIX TZ string. (The weekday mask of
     `hegel_date_options_set_weekdays` counts differently: its bit 0 is
     Monday.)
     */
    uint8_t weekday;
    int32_t time;
} hegel_zone_rule_date_t;

/*
 A zone's data, given as fields: the TZif model of RFC 9636.
 */
typedef struct {
    /*
     The type in force before the first transition.
     */
    hegel_zone_type_t initial;
    /*
     `transition_count` transitions, strictly ascending by instant; may
     be NULL when the count is 0.
     */
    const hegel_zone_transition_t *transitions;
    size_t transition_count;
    /*
     A `hegel_zone_after_t`, 32 bits wide.
     */
    uint32_t after;
    /*
     For `HEGEL_ZONE_AFTER_RULE`: the standard type, and when `has_dst`
     the daylight type in force from `dst_start` to `dst_end` each year.
     */
    hegel_zone_type_t standard;
    bool has_dst;
    hegel_zone_type_t dst;
    hegel_zone_rule_date_t dst_start;
    hegel_zone_rule_date_t dst_end;
    /*
     For `HEGEL_ZONE_AFTER_INFER`: the last year the transitions cover,
     in `[-999999, 999999]`.
     */
    int32_t last_year;
} hegel_zone_data_t;

/*
 The local time type in force at `instant` (Unix seconds), written to
 `*out_type`; see `hegel_zone_oracle_t`. The abbreviation's bytes must
 stay valid until the oracle is next called or
 `hegel_zone_source_add_oracle` returns.

 Returns 0 for success. Any other value fails the probe, and
 `hegel_zone_source_add_oracle` then returns `HEGEL_E_INVALID_ARG` with
 the message the callback set on `ctx` (with `hegel_context_set_error`,
 or by a libhegel call that failed), or the value returned when it set
 none. The return type is a plain `int32_t`, not `hegel_result_t`, so
 that no value a callback returns is invalid.
 */
typedef int32_t (*hegel_zone_offset_fn_t)(void *user_data,
                                          hegel_context_t *ctx,
                                          int64_t instant,
                                          hegel_zone_type_t *out_type);

/*
 The first instant after `after` at which the type in force changes,
 written to `*out_instant` with `*out_found` set, or `*out_found` left
 false when it never changes again; see `hegel_zone_oracle_t`. Returns
 as `hegel_zone_offset_fn_t` does: 0 for success, any other value to
 fail the probe.
 */
typedef int32_t (*hegel_zone_next_transition_fn_t)(void *user_data,
                                                   hegel_context_t *ctx,
                                                   int64_t after,
                                                   bool *out_found,
                                                   int64_t *out_instant);

/*
 An offset oracle: a library that answers lookups but does not expose
 its zone data, probed into explicit transitions over the years
 `first_year` to `last_year`.

 With `next_transition` the probe asks for each transition in turn;
 without it, it samples `offset_at` once a day and bisects each change to
 the second, which misses a pair of changes less than a day apart.
 Before `first_year` the type at its start holds; after `last_year`,
 `after` decides: `HEGEL_ZONE_AFTER_HOLD` holds the last type (as
 chrono-tz does after its table ends) and `HEGEL_ZONE_AFTER_INFER`
 infers a yearly rule from the last two years as that value describes
 (closer for a library that applies the IANA rule for ever, such as
 `Temporal` and `Intl`), for which the range must span two years at
 least.
 */
typedef struct {
    /*
     Required.
     */
    hegel_zone_offset_fn_t offset_at;
    /*
     Optional; NULL to sample instead.
     */
    hegel_zone_next_transition_fn_t next_transition;
    /*
     Passed to both callbacks.
     */
    void *user_data;
    int32_t first_year;
    int32_t last_year;
    /*
     `HEGEL_ZONE_AFTER_HOLD` or `HEGEL_ZONE_AFTER_INFER`, 32 bits wide.
     */
    uint32_t after;
} hegel_zone_oracle_t;

/*
 Supplies a zone source's data for a name the first time a draw or a
 query needs it: called with the `user_data` given to
 `hegel_zone_source_set_loader`, a fresh context, the source and the
 name, it adds that name's zone (or a link) with the
 `hegel_zone_source_add_*` functions, or adds nothing when it does not
 know the name.

 - `source` is borrowed: it is valid only until the loader returns, and
   the loader must not free it or keep it. (To use the source later,
   keep the handle `hegel_zone_source_new` returned.)
 - `name`'s bytes are valid only until the loader returns.
 - It is called from whichever thread draws or queries, so it must be
   safe to call from any thread, possibly concurrently, and more than
   once for one name when threads race.
 - The engine holds no lock of the source during the call, so the loader
   may call any `hegel_zone_source_*` function on `source`. When a draw
   needs the data, the call happens inside that draw, with the test
   case's state locked: the loader must not draw from or otherwise use a
   `hegel_test_case_t`, and must not wait for a thread that does.

 Returns 0 for success (whether or not it added anything). Any other
 value fails the draw or query with `HEGEL_E_INVALID_ARG`, carrying the
 message the loader set on `ctx` (with `hegel_context_set_error`, or by
 a libhegel call that failed), or the value returned when it set none.
 The return type is a plain `int32_t`, not `hegel_result_t`, so that no
 value a callback returns is invalid.
 */
typedef int32_t (*hegel_zone_loader_t)(void *user_data,
                                       hegel_context_t *ctx,
                                       hegel_zone_source_t *source,
                                       hegel_string_t name);

/*
 Releases what a zone source's loader keeps alive: called with the
 `user_data` given to `hegel_zone_source_set_loader`, once, when the
 engine drops that loader. See `hegel_zone_source_set_loader`.
 */
typedef void (*hegel_zone_loader_release_t)(void *user_data);

/*
 A drawn zoned datetime: the wall-clock time `civil` in the zone the
 draw reports or was given, resolved as `hegel_timezone_resolve_in`
 resolves it against the zone source drawn from.
 */
typedef struct {
    hegel_datetime_t civil;
    /*
     The offset in force at `timestamp`; 0 when not `offset_known`.
     */
    int32_t offset_seconds;
    /*
     False for `Etc/Unknown` and for an opaque zone.
     */
    bool offset_known;
    /*
     Which instant of a repeated wall time the value means (the later
     when set); false for a unique or skipped wall time.
     */
    bool fold;
    /*
     A `hegel_timezone_kind_t`, 32 bits wide.
     */
    hegel_timezone_kind_t kind;
    /*
     For a gap or fold, the offsets before and after the transition;
     both `offset_seconds` otherwise.
     */
    int32_t offset_before;
    int32_t offset_after;
    /*
     The resolved instant: the unique one, the one `fold` picks, or for
     a gap the wall time read with `offset_before`.
     */
    hegel_timestamp_t timestamp;
} hegel_zoned_datetime_t;

/*
 A drawn UTC offset: `seconds` east of UT, 0 when not `known`.
 */
typedef struct {
    int32_t seconds;
    bool known;
} hegel_offset_t;

/*
 A duration: `seconds` plus `nanoseconds` of the same sign, the latter
 within ±999999999, so -1.5 s is `{-1, -500000000}`. (A
 `hegel_timestamp_t` splits differently: its `nanosecond` counts forward
 from the second, so -1.5 s is `{-2, 500000000}`.)
 */
typedef struct {
    int64_t seconds;
    int32_t nanoseconds;
} hegel_duration_t;

/*
 A calendar span: one value per unit, 0 for a unit the spec that drew
 it did not enable.
 */
typedef struct {
    int64_t years;
    int64_t months;
    int64_t weeks;
    int64_t days;
    int64_t hours;
    int64_t minutes;
    int64_t seconds;
    int64_t milliseconds;
    int64_t microseconds;
    int64_t nanoseconds;
} hegel_span_t;

#ifdef __cplusplus
extern "C" {
#endif // __cplusplus

/*
 An output callback that writes each line to the process's stderr (in a
 WebAssembly host, the `hegel_host.stderr_write` import). Pass it, with
 NULL `user_data`, to `hegel_run_start`, `hegel_run_start_blob` or
 `hegel_test_case_from_blob` to print there; a NULL callback is no
 destination.

 # Safety
 `line` must point to `len` readable bytes.
 */
void hegel_output_stderr(void *_user_data, const char *line, size_t len);

/*
 Returns `hegel_output_stderr` as a callback value, for a host that
 cannot take the address of an exported function itself (a WebAssembly
 host, where a callback is an index into the module's own function
 table).
 */
hegel_output_callback_t hegel_output_stderr_callback(void);

/*
 Returns a new error reporting context initialized with an empty message.
 Never returns NULL. Must be freed with `hegel_context_free`.
 */
hegel_context_t *hegel_context_new(void);

/*
 Parameters:
 `ctx`: The context being freed. No-op when called with NULL.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_context_free(hegel_context_t *ctx);

/*
 Parameters:
 `ctx`: The context to read.

 Returns the most recent error message recorded on `ctx`, or the empty
 string if the most recent call taking `ctx` succeeded or `ctx` is NULL.
 The string borrows the context's internal buffer and is invalidated by
 the next call taking the same context.
 */
hegel_string_t hegel_context_last_error(const hegel_context_t *ctx);

/*
 Parameters:
 `out_settings`: Receives a handle initialized from the default settings
   profile.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` when profile resolution
 fails: a default-profile setting names an unknown profile, or a
 `hegel.toml` is malformed. Read the message with
 `hegel_context_last_error`.

 A profile is a named settings delta. Two names are reserved: `base` is
 the immutable base settings (100 test cases, all phases enabled, normal
 verbosity, no seed, the disk database under `.hegel/`), and `default`
 is the default profile, the one in effect when nothing names a profile:
 the strongest set of `hegel_set_default_profile`, the
 `HEGEL_DEFAULT_PROFILE` environment variable, and the top-level
 `default = "<profile>"` entry in `hegel.toml`, else the detected
 environment (`workload` inside Antithesis, detected via
 `ANTITHESIS_OUTPUT_DIR`, or `ci` on a CI server, detected via `CI`,
 `GITHUB_ACTIONS`, and similar variables), else `development`. This
 function resolves `default`.

 Three ordinary profiles ship with libhegel: `development` (the base
 settings, unchanged — what local runs get), `ci` (derandomization on,
 database disabled, the `too_slow` health check suppressed), and
 `workload` (database disabled, every health check suppressed). A custom profile without an explicit `extends` extends
 `default`, skipping any candidate already in its chain, so it sits on
 `ci` when resolved on a CI server and on `development` locally. The
 shipped profiles themselves extend `base` and never layer over one
 another. Extending or selecting `base` pins the plain base settings.

 Profiles are modified and defined in a `hegel.toml` found in the current
 directory or the nearest ancestor, and registered programmatically with
 `hegel_settings_register_profile`; use `hegel_settings_new_for_profile`
 to resolve one by name.

 Whichever profile a handle starts from, `base` included, the settings
 environment variables are applied over it before the handle is
 returned, so they win over every profile and `hegel.toml` while the
 setters called on the handle afterwards win over them:

 - `HEGEL_TEST_CASES`: a positive integer, the `test_cases` value.
 - `HEGEL_DATABASE`: `disabled` turns the database off; any other value
   is its path.
 - `HEGEL_STATISTICS`: anything but `0` turns `show_statistics` on.
 - `HEGEL_SEED`: an integer fixes the seed; `none` clears one.
 - `HEGEL_DERANDOMIZE`, `HEGEL_PRINT_BLOB`,
   `HEGEL_STOP_ON_FIRST_FAILURE`, `HEGEL_UNBOUNDED_CHOICES` and
   `HEGEL_REPORT_MULTIPLE_FAILURES`: `true`, `1` or `yes`, or `false`,
   `0` or `no`.
 - `HEGEL_NONDETERMINISM_STRICTNESS`: `quiet`, `warn` or `error`, the
   `nondeterminism_strictness` value.
 - `HEGEL_VERBOSITY`: `quiet`, `normal`, `verbose` or `debug`, the
   `verbosity` value.
 - `HEGEL_BACKEND`: `default` or `urandom`, the `backend` value.
 - `HEGEL_PHASES`: the `phases` value as comma-separated phase names
   (`explicit`, `reuse`, `generate`, `target`, `shrink`), or `none` for
   no phases.
 - `HEGEL_SUPPRESS_HEALTH_CHECK`: the `suppress_health_check` value as
   comma-separated check names (`filter_too_much`, `too_slow`,
   `test_cases_too_large`, `large_initial_test_case`), `all` for every
   check, or `none` for no checks.
 - `HEGEL_OBSERVABILITY`: `default`, `true` or `1` writes observability
   records to `.hegel/observed/`; `disabled`, `false` or `0` writes none;
   any other value is the directory to write them to.
 - `HEGEL_OBSERVABILITY_PHASES`: the `observability_phases` value as
   comma-separated phase names, as for `HEGEL_PHASES`.

 An empty variable is ignored. A malformed one makes this function (and
 `hegel_settings_new_for_profile`) fail with `HEGEL_E_INVALID_ARG` and a
 message naming the variable.
 */
hegel_result_t hegel_settings_new(hegel_context_t *ctx,
                                  hegel_settings_t **out_settings);

/*
 Parameters:
 `name`: The profile to resolve: reserved (`base`, `default`), shipped
   (`development`, `ci`, `workload`), defined in `hegel.toml`, or
   registered with `hegel_settings_register_profile`.
 `out_settings`: Receives a handle initialized from that profile.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` when the profile is unknown,
 a `hegel.toml` is malformed, or a settings environment variable is
 malformed. Read the message with `hegel_context_last_error`.

 Selecting a profile by name does not change what the default profile is:
 the named profile still implicitly extends `default` (see
 `hegel_settings_new`), so it layers over the environment's profile —
 except `base`, which is always the plain base settings. The settings
 environment variables listed under `hegel_settings_new` apply to the
 result either way.
 */
hegel_result_t hegel_settings_new_for_profile(hegel_context_t *ctx,
                                              hegel_string_t name,
                                              hegel_settings_t **out_settings);

/*
 Parameters:
 `s`: The handle to free. Safe to call with NULL.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_free(hegel_context_t *ctx, hegel_settings_t *s);

/*
 Parameters:
 `backend`: A `hegel_backend_t` value selecting the source of
   randomness.

 Returns `HEGEL_OK`.

 The enum-valued setters take `uint32_t` rather than the enum type so
 that an out-of-range value is an error instead of undefined behavior.
 */
hegel_result_t hegel_settings_set_backend(hegel_context_t *ctx,
                                          hegel_settings_t *s,
                                          uint32_t backend);

/*
 Parameters:
 `n`: Maximum number of valid test cases to run before declaring the
   property held. 100 by default. Cases rejected by an assumption do not
   count against this budget.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_set_test_cases(hegel_context_t *ctx, hegel_settings_t *s, uint64_t n);

/*
 Parameters:
 `v`: Controls the output verbosity. See `hegel_verbosity_t`.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_set_verbosity(hegel_context_t *ctx, hegel_settings_t *s, uint32_t v);

/*
 Parameters:
 `strictness`: How the run reacts when it detects nondeterministic test
   behavior. See `hegel_nondeterminism_strictness_t`.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_set_nondeterminism_strictness(hegel_context_t *ctx,
                                                            hegel_settings_t *s,
                                                            uint32_t strictness);

/*
 Parameters:
 `seed`: The RNG seed to initialize generation with.
 `has_seed`: When `false` (the default), libhegel picks a fresh random
   seed at run start.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_set_seed(hegel_context_t *ctx,
                                       hegel_settings_t *s,
                                       uint64_t seed,
                                       bool has_seed);

/*
 Parameters:
 `derandomize`: Derive the seed from a stable hash of the database key
   instead of fresh randomness when no explicit seed is set.

 Returns `HEGEL_OK`.

 Useful in CI, where you want repeated runs of one test to be
 deterministic but different tests to still see different inputs.
 */
hegel_result_t hegel_settings_set_derandomize(hegel_context_t *ctx,
                                              hegel_settings_t *s,
                                              bool derandomize);

/*
 Parameters:
 `yes`: When `true`, libhegel keeps generating after the first failure
   to surface additional distinct bugs. Failures from different locations
   in the program are considered distinct bugs. The final result lists
   all of them. When `false`, the run stops after the first failing
   example.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_set_report_multiple_failures(hegel_context_t *ctx,
                                                           hegel_settings_t *s,
                                                           bool yes);

/*
 Parameters:
 `yes`: When `true` (the default), libhegel stops generating once it has
   found a failure and moves on to shrinking and reporting it. When
   `false`, the run uses its whole `test_cases` budget before reporting,
   whatever it finds along the way: a database replay that reproduces a
   failure no longer skips generation, and every stored failure is
   replayed. Every distinct failure found is persisted either way; with
   `report_multiple_failures` off only the smallest is shrunk and
   reported.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_set_stop_on_first_failure(hegel_context_t *ctx,
                                                        hegel_settings_t *s,
                                                        bool yes);

/*
 Parameters:
 `yes`: When `true`, libhegel prints a statistics block on the run's
   output at the end of the run. It reports phase durations, typical
   runtimes, outcomes, shrink attempts, target scores, nondeterminism
   measurements and the stop reason. Draw times are included for phases
   where every case supplied draw timings. For each label recorded with
   `hegel_event`, it reports the fraction of passing or failing generation cases it
   occurred in, and for each label recorded with `hegel_event_value`, a
   distribution summary of the observed values. Defaults to off.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_set_show_statistics(hegel_context_t *ctx,
                                                  hegel_settings_t *s,
                                                  bool yes);

/*
 Parameters:
 `yes`: When `true`, a test case may make any number of choices (draws,
   spans, collection and clone steps). By default a test case is
   concluded as an overrun once it has made 2^20 choices: the draw that
   would exceed the limit returns `HEGEL_E_STOP_TEST`, and the frontend
   reports the case with `HEGEL_STATUS_OVERRUN`. Suppressing the
   `TestCasesTooLarge` health check (see
   `hegel_settings_set_suppress_health_check`) removes the limit too. A
   long-running test case — a concurrent state machine driven for hours,
   say — needs it removed; the cost is the memory to record every choice
   it makes.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_set_unbounded_choices(hegel_context_t *ctx,
                                                    hegel_settings_t *s,
                                                    bool yes);

/*
 Parameters:
 `database`: NULL sets it to the default: `./.hegel/examples/`, including
   resetting a value the handle already carries. `""` disables the
   database entirely. Discovered failures will not be stored. Anything
   else is used as the database root directory. The directory will be
   created if it does not already exist.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_set_database(hegel_context_t *ctx,
                                           hegel_settings_t *s,
                                           const hegel_string_t *database);

/*
 Parameters:
 `key`: Scopes stored and replayed examples. NULL clears it (the
   default).

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_set_database_key(hegel_context_t *ctx,
                                               hegel_settings_t *s,
                                               const hegel_string_t *key);

/*
 Parameters:
 `file`: The source file the test is defined in.
 `begin_line`: The line in `file` where the test's definition begins.
 `class_name`: The class, module or package enclosing the test function.
 `function`: The name of the test function.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` if any string is absent or
 not valid UTF-8.

 Records where the test under these settings lives. Inside
 [Antithesis](https://antithesis.com/) (detected via
 `ANTITHESIS_OUTPUT_DIR`), libhegel then reports the verdict of every run
 started from these settings, and of every test case replayed from a blob
 with them, as one `always` assertion in the SDK format Antithesis
 collects — identified as `<class_name>::<function> passes properties` and
 located at `file:begin_line` — so the property is listed alongside the
 assertions in the system under test and flagged when it fails. The
 function name also appears in unsatisfiable run errors, and the location
 identifies the property in observations. Like the database key, the
 location is per-test identity rather than a setting:
 `hegel_settings_register_profile` does not snapshot it.
 Each call replaces the previous location.
 */
hegel_result_t hegel_settings_set_test_location(hegel_context_t *ctx,
                                                hegel_settings_t *s,
                                                hegel_string_t file,
                                                uint32_t begin_line,
                                                hegel_string_t class_name,
                                                hegel_string_t function);

/*
 Parameters:
 `phases`: A bitwise OR of `hegel_phase_t` values to toggle phases. The
   default is `HEGEL_PHASE_ALL`.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_set_phases(hegel_context_t *ctx,
                                         hegel_settings_t *s,
                                         uint32_t phases);

/*
 Parameters:
 `observability`: Where to write a JSON record of each observed test case,
   in `YYYY-MM-DD_testcases.jsonl`, and the run statistics, in
   `YYYY-MM-DD_info.jsonl`. It takes the `observability` vocabulary of
   `hegel.toml` and `HEGEL_OBSERVABILITY`: `"disabled"`, `"false"` or
   `"0"` writes no files; `"default"`, `"true"`, `"1"` or `""` writes to
   `./.hegel/observed/`; anything else is used as the directory, which
   will be created if it does not already exist. NULL sets it to the
   default, writing no files, including resetting a value the handle
   already carries. Observability callbacks receive records either way.

 Files are named for the UTC date, one JSON object per line. The first
 write each day removes files in the directory more than eight days old.
 Browser builds write no files. Set
 `HEGEL_EXPERIMENTAL_OBSERVABILITY_CHOICES=1` to include choice nodes and
 spans in observed cases. The engine reads it once per process.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` if `observability` is not
 valid UTF-8.
 */
hegel_result_t hegel_settings_set_observability(hegel_context_t *ctx,
                                                hegel_settings_t *s,
                                                const hegel_string_t *observability);

/*
 Parameters:
 `phases`: A bitwise OR of `hegel_phase_t` values naming the phases whose
   test cases are observed. The default is `HEGEL_PHASE_GENERATE |
   HEGEL_PHASE_TARGET`. `HEGEL_PHASE_EXPLICIT` has no effect here.
   Each reproduced final failure is recorded separately regardless of
   this mask. Other replays and blob reproductions are excluded.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_set_observability_phases(hegel_context_t *ctx,
                                                       hegel_settings_t *s,
                                                       uint32_t phases);

/*
 Parameters:
 `checks`: A bitwise OR of `hegel_health_check_t` values naming the
   checks to toggle. Each call overwrites the previous suppressions.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_set_suppress_health_check(hegel_context_t *ctx,
                                                        hegel_settings_t *s,
                                                        uint32_t checks);

/*
 Parameters:
 `yes`: When `true`, a failure should be reported with a copy-pasteable
   reproduction line for its counterexample. Defaults to `true`. libhegel
   itself never acts on this
   value — the reproduce blob is always attached to the failure and
   printing it is the caller's decision — but carrying it in the settings
   lets profiles configure it for every Hegel library.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_set_print_blob(hegel_context_t *ctx, hegel_settings_t *s, bool yes);

/*
 Set one setting from text, as a command line gives it: what the
 settings' other setters do, under the names and with the values a
 `hegel.toml` profile uses. A value is text rather than TOML, so it is
 read with the spellings below, not by the `hegel.toml` parser. A frontend's
 command-line interface passes each flag through, so every setting is
 settable from it without the frontend knowing the vocabulary.

 Parameters:
 `key`: The setting's `hegel.toml` key: `test_cases`, `seed`,
   `derandomize`, `database`, `verbosity`, `phases`,
   `suppress_health_check`, `report_multiple_failures`,
   `stop_on_first_failure`, `show_statistics`, `print_blob`, `backend`,
   `nondeterminism_strictness`, `unbounded_choices`; or, though
   `hegel.toml` has no key for it, `database_key` (what
   `hegel_settings_set_database_key` sets). The test location is the one
   setting this does not reach: it has four parts, so set it with
   `hegel_settings_set_test_location`.
 `value`: The value, in that key's `hegel.toml` vocabulary (`database`
   takes a path, `disabled`, or `default` for the default location;
   `database_key` takes the key itself, and only
   `hegel_settings_set_database_key` clears it), with these spellings
   for values that are not strings there:
   - an integer (`test_cases`, `seed`) as decimal digits, optionally
     after a `+`, with no `_` separators, `0x` prefix or surrounding
     whitespace; `seed` also takes `none`, which unsets it;
   - a boolean as `true`, `1`, `yes`, `false`, `0` or `no`, as the
     `HEGEL_*` environment variables take it;
   - a list (`phases`, `suppress_health_check`) as its names separated
     by commas, whitespace around each name ignored, with the empty
     string for none; `suppress_health_check`
     also takes `all`.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for an unknown key or a
 value outside its vocabulary, with a message naming the key and what
 it accepts. On error the settings are unchanged.
 */
hegel_result_t hegel_settings_set_from_string(hegel_context_t *ctx,
                                              hegel_settings_t *s,
                                              hegel_string_t key,
                                              hegel_string_t value);

/*
 Parameters:
 `name`: The profile name to register: ASCII letters, digits, `-` and
   `_` only. The reserved names `base` and `default` are rejected.
 `settings`: The settings to snapshot. The caller keeps ownership; the
   handle's database key is not part of the snapshot.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for an invalid or reserved
 name.

 Registers a complete snapshot of `settings` as the profile `name`,
 process-wide, replacing any earlier registration of the same name.
 Registering a shipped name replaces that profile wholesale. A
 `hegel.toml` section for `name` still merges over the snapshot, and may
 not set `extends` on it. Registration is not retroactive: settings
 handles already created keep their values.
 */
hegel_result_t hegel_settings_register_profile(hegel_context_t *ctx,
                                               hegel_string_t name,
                                               const hegel_settings_t *settings);

/*
 Parameters:
 `version`: The Unicode version the string generators follow, as a
   version number like `"15.1.0"`: the host language's (Python's
   `unicodedata.unidata_version`, Go's `unicode.Version`), so that a
   text generator's category constraints, and the character classes
   (`\w`, `\d`, `\s`), word boundaries and case-insensitive matching
   of regex and grammar patterns, follow the host's tables rather than
   the engine's newest: a character the host does not know yet is in no
   category, and one it classifies differently is in the category it
   says. Empty for the engine's own tables, the newest it has (Unicode
   17.0.0; versions back to 14.0.0 are supported); a newer version uses
   those too, as the nearest the engine has.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for a string that is not
 UTF-8 or not a version number, or a version the engine has no tables
 for.

 Sets the version for the whole process. It is read when a generator
 (`hegel_string_generator_text`, `hegel_string_generator_regex`,
 `hegel_grammar_new`) is built, so generators built earlier keep the
 version they were built with; a binding sets it once, at startup.
 */
hegel_result_t hegel_set_unicode_version(hegel_context_t *ctx, hegel_string_t version);

/*
 Parameters:
 `name`: The profile the `default` alias should resolve to, or an empty string to
   clear an earlier call. The name is not required to exist yet; naming
   the `default` alias itself is rejected.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for an invalid name.

 Sets the default settings profile for the whole process, taking
 precedence over `HEGEL_DEFAULT_PROFILE`, the `default` entry in
 `hegel.toml`, and environment detection (see `hegel_settings_new`). Like
 registration it is not retroactive: settings handles already created
 keep their values.
 */
hegel_result_t hegel_set_default_profile(hegel_context_t *ctx, hegel_string_t name);

/*
 Parameters:
 `out`: Receives the configured number of test cases.

 Returns `HEGEL_OK`.

 The `hegel_settings_get_*` functions read a settings handle back — for
 example one resolved from a profile by `hegel_settings_new` — so a
 Hegel library can present the effective configuration. Each takes a
 `const` handle and one out parameter, and fails with
 `HEGEL_E_INVALID_HANDLE` / `HEGEL_E_INVALID_ARG` on a null handle or out
 pointer.
 */
hegel_result_t hegel_settings_get_test_cases(hegel_context_t *ctx,
                                             const hegel_settings_t *s,
                                             uint64_t *out);

/*
 Parameters:
 `out`: Receives the configured verbosity.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_get_verbosity(hegel_context_t *ctx,
                                            const hegel_settings_t *s,
                                            hegel_verbosity_t *out);

/*
 Parameters:
 `out_seed`: Receives the configured seed when one is set, else 0.
 `out_has_seed`: Receives whether a seed is set.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_get_seed(hegel_context_t *ctx,
                                       const hegel_settings_t *s,
                                       uint64_t *out_seed,
                                       bool *out_has_seed);

/*
 Parameters:
 `out`: Receives whether derandomization is enabled.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_get_derandomize(hegel_context_t *ctx,
                                              const hegel_settings_t *s,
                                              bool *out);

/*
 Parameters:
 `out_database`: Receives NULL for the default database, a pointer to an
   empty string for disabled, or a pointer to the root directory string.
   The string borrows the handle and stays valid until
   the next `hegel_settings_set_database` call on it, the next
   `hegel_settings_set_from_string` call on it that sets `database`, or
   `hegel_settings_free`.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_get_database(hegel_context_t *ctx,
                                           const hegel_settings_t *s,
                                           const hegel_string_t **out_database);

/*
 Parameters:
 `out`: Receives the enabled phases as a bitwise OR of `hegel_phase_t`
   values.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_get_phases(hegel_context_t *ctx,
                                         const hegel_settings_t *s,
                                         uint32_t *out);

/*
 Parameters:
 `out`: Receives NULL when no files are written, a pointer to an empty
   string for `./.hegel/observed/`, or a pointer to the directory string.
   The string borrows the handle and stays valid until the next
   `hegel_settings_set_observability` call on it, the next
   `hegel_settings_set_from_string` call on it that sets `observability`,
   or `hegel_settings_free`.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_get_observability(hegel_context_t *ctx,
                                                const hegel_settings_t *s,
                                                const hegel_string_t **out);

/*
 Parameters:
 `out`: Receives the observed phases as a bitwise OR of `hegel_phase_t`
   values.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_get_observability_phases(hegel_context_t *ctx,
                                                       const hegel_settings_t *s,
                                                       uint32_t *out);

/*
 Parameters:
 `out`: Receives the suppressed health checks as a bitwise OR of
   `hegel_health_check_t` values, as resolved from the profile and any
   `hegel_settings_set_suppress_health_check` call.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_get_suppress_health_check(hegel_context_t *ctx,
                                                        const hegel_settings_t *s,
                                                        uint32_t *out);

/*
 Parameters:
 `out`: Receives whether multi-bug reporting is enabled.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_get_report_multiple_failures(hegel_context_t *ctx,
                                                           const hegel_settings_t *s,
                                                           bool *out);

/*
 Parameters:
 `out`: Receives whether generation stops at the first failure found.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_get_stop_on_first_failure(hegel_context_t *ctx,
                                                        const hegel_settings_t *s,
                                                        bool *out);

/*
 Parameters:
 `out`: Receives whether the statistics block is enabled.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_get_show_statistics(hegel_context_t *ctx,
                                                  const hegel_settings_t *s,
                                                  bool *out);

/*
 Parameters:
 `out`: Receives whether test cases may make any number of choices (see
   `hegel_settings_set_unbounded_choices`).

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_get_unbounded_choices(hegel_context_t *ctx,
                                                    const hegel_settings_t *s,
                                                    bool *out);

/*
 Parameters:
 `out`: Receives whether reproduction lines should be printed. See
   `hegel_settings_set_print_blob`.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_get_print_blob(hegel_context_t *ctx,
                                             const hegel_settings_t *s,
                                             bool *out);

/*
 Parameters:
 `out`: Receives the configured backend.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_get_backend(hegel_context_t *ctx,
                                          const hegel_settings_t *s,
                                          hegel_backend_t *out);

/*
 Parameters:
 `out`: Receives the configured nondeterminism strictness.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_settings_get_nondeterminism_strictness(hegel_context_t *ctx,
                                                            const hegel_settings_t *s,
                                                            hegel_nondeterminism_strictness_t *out);

/*
 Parameters:
 `settings`: The settings for this run. The caller can free the
   settings after passing them in since libhegel copies the memory.
 `callback`: Where libhegel's output for this run goes. NULL is no
   destination: nothing is printed, and the engine produces only what
   the failure report needs. Pass `hegel_output_stderr` for stderr.
 `user_data`: Passed through to `callback` verbatim. Ignored when
   `callback` is NULL.
 `out_run`: Receives the run handle.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` when `ANTITHESIS_OUTPUT_DIR`
 is a directory that does not exist; read the message with
 `hegel_context_last_error`.

 This only sets up the run. No test case is generated until the first
 `hegel_next_test_case` call. libhegel emits from inside its own calls
 on the run and its test cases — `hegel_next_test_case`, and a verbose
 run's test-case output from the calls that print, join a state
 machine's workers, or complete the test case — so the callback is
 invoked on whichever thread makes them, and must not call back into
 libhegel on the same run. It must stay valid until `hegel_run_free`
 returns: freeing a run completes a test case still in flight, which may
 print.
 */
hegel_result_t hegel_run_start(hegel_context_t *ctx,
                               const hegel_settings_t *settings,
                               hegel_output_callback_t callback,
                               void *user_data,
                               hegel_run_t **out_run);

/*
 Like `hegel_run_start`, but the run replays a reproduce blob instead of
 exploring. Both blob kinds replay exactly until a replay fails, under a
 bounded budget: a deterministic blob replays its choices up to 4 times,
 a nondeterministic blob replays its stored timelines up to the budget
 database reuse uses. A replay that leaves the recorded choices — a draw
 whose kind or bounds do not fit the recorded choice, or a draw past the
 end of the recording — ends there as a miss rather than continuing with
 fresh draws, and the next replay is still made; a blob none of whose
 replays reproduced reports no failure, with an output line naming where
 the test's draws left the recording. The caller drives the run exactly
 like `hegel_run_start`: a reproducing replay is the run's failure (with
 its caveat for a nondeterministic blob, and no reproduce blob — the
 caller already holds it), and a run with no failures means the blob did
 not reproduce.

 Parameters: as `hegel_run_start`, plus
 `blob`: A base64 blob from `hegel_failure_reproduction_blob`.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for a blob that is not
 valid (corrupt, non-UTF-8, or from an incompatible Hegel version) or when
 `ANTITHESIS_OUTPUT_DIR` names a directory that does not exist.
 */
hegel_result_t hegel_run_start_blob(hegel_context_t *ctx,
                                    const hegel_settings_t *settings,
                                    hegel_string_t blob,
                                    hegel_output_callback_t callback,
                                    void *user_data,
                                    hegel_run_t **out_run);

/*
 Register a listener for observations on this thread, or on every thread
 when `all_threads` is true. Multiple registrations receive independent
 deliveries, in registration order within each scope. Thread-local listeners
 run first. The callback and release function must support concurrent use
 on their delivery threads. Without a release function, the caller keeps
 user_data valid through removal and any in-flight deliveries.
 Callbacks must not re-enter or free the run or case delivering the record.
 */
hegel_result_t hegel_add_observability_callback(hegel_context_t *ctx,
                                                hegel_observability_callback_t callback,
                                                void *user_data,
                                                bool all_threads,
                                                hegel_observability_release_t release);

/*
 Remove the first matching callback and data pair in each of the current
 thread and all-thread scopes. Removing an absent listener has no effect.
 A delivery already in progress may finish after removal.
 */
hegel_result_t hegel_remove_observability_callback(hegel_context_t *ctx,
                                                   hegel_observability_callback_t callback,
                                                   void *user_data);

/*
 Register a run-scoped JSON observation callback before requesting the first
 case. Pass NULL to clear it. Records are delivered during
 `hegel_next_test_case`, or when freeing a run after completing a case,
 on the calling thread. Each record is UTF-8 JSON
 borrowed for the duration of the callback. Keep user_data valid until
 the run is freed or the callback is replaced. Do not re-enter the run.
 Listeners and file output receive the same record format. Group records
 by `property` and `run_start`. The latter is measured in seconds since
 the Unix epoch on native builds and by the host monotonic clock in browsers.
 Each `test_case` record includes a status (`passed`, `failed`, or
 `gave_up`), timing in seconds, phase, printed values, notes, events,
 and target scores. Failures can include diagnostics and a
 `metadata.reproduction_blob` accepted by `hegel_run_start_blob`.
 `metadata.phase` is the phase the case ran in. The engine records cases
 from the run's `observability_phases` (see
 `hegel_settings_set_observability_phases`). Each reproduced final failure
 also gets a record with `how_generated` set to `minimal failing test case`
 and a null phase. These records do not count toward search statistics.
 Other replays and blob reproductions are excluded.
 A shrink case has one timing entry, `shrink`, the time
 from handoff to completion. The phase durations in the run statistics
 include engine work between cases, and cover every phase, recorded or not.
 After the last case, an `info` record summarizes phase durations and
 outcomes, generation event frequencies,
 successful shrinks, best target scores, and the reason the run stopped.
 */
hegel_result_t hegel_run_set_observability_callback(hegel_context_t *ctx,
                                                    hegel_run_t *run,
                                                    hegel_output_callback_t callback,
                                                    void *user_data);

/*
 Parameters:
 `out_test_case`: Receives a handle for the next test case, or NULL
   once the run is finished.

 Returns `HEGEL_OK`, including at normal completion, where
 `*out_test_case` is NULL and you should call `hegel_run_result`.
 `HEGEL_E_NOT_COMPLETE` if the previous test case was not marked
 complete.

 The handle is owned by the caller and must be released with
 `hegel_test_case_free`.
 */
hegel_result_t hegel_next_test_case(hegel_context_t *ctx,
                                    hegel_run_t *run,
                                    hegel_test_case_t **out_test_case);

/*
 Parameters:
 `out_result`: Receives a caller-owned copy of the finished run's
   result.

 Returns `HEGEL_OK`, or `HEGEL_E_NOT_COMPLETE` if the run hasn't finished
 yet.

 Each call produces a copy, freed separately. It stays valid after
 `hegel_run_free`.
 */
hegel_result_t hegel_run_result(hegel_context_t *ctx,
                                hegel_run_t *run,
                                hegel_run_result_t **out_result);

/*
 Parameters:
 `r`: The run result to free and the strings read off it. Safe to call
   with NULL.

 Returns `HEGEL_OK`.

 Must be called exactly once per run result.
 */
hegel_result_t hegel_run_result_free(hegel_context_t *ctx, hegel_run_result_t *r);

/*
 Parameters:
 `run`: The run to free. Safe to call with NULL.

 Returns `HEGEL_OK`.

 If the caller exited its loop early, any in-flight test case is marked
 complete and the rest of the exploration is dropped.
 */
hegel_result_t hegel_run_free(hegel_context_t *ctx, hegel_run_t *run);

/*
 A library uses a reproduce blob to replay a counterexample: it reruns
 the minimal failing test case so it can display the drawn values and
 re-raise the test's own failure.

 There is no run handle and no run loop involved. The caller drives the
 returned test case with the usual per-test-case primitives, concludes it
 with `hegel_mark_complete`, and decides for itself whether the blob
 reproduced the failure (the property failed again) or is stale/flaky (it
 passed). A nondeterministic blob replays here as a single attempt,
 continued with fresh draws from the blob's stored seed where the test's
 draws leave its stored timelines — its stored timelines may need
 several tries to fail, so prefer `hegel_run_start_blob`, which replays
 until a replay fails and, unlike this attempt, replays exactly.

 Parameters:
 `blob`: A base64 blob from `hegel_failure_reproduction_blob`.
 `callback` / `user_data`: Where this replay's output goes — what the
   test case prints, and its diagnostic — with the same contract as
   `hegel_run_start`. It must stay valid until the test case completes.
 `out_test_case`: Receives a caller-owned test-case handle. Released
   like any other with `hegel_test_case_free`.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for a blob that is not
 valid (corrupt, non-UTF-8, or from an incompatible Hegel version).

 A blob whose choices no longer match the caller's generators returns
 `HEGEL_E_STOP_TEST` from the draw that overruns.
 */
hegel_result_t hegel_test_case_from_blob(hegel_context_t *ctx,
                                         const hegel_settings_t *s,
                                         hegel_string_t blob,
                                         hegel_output_callback_t callback,
                                         void *user_data,
                                         hegel_test_case_t **out_test_case);

/*
 Parameters:
 `tc`: Any test-case handle. Safe to call with NULL.

 Returns `HEGEL_OK`.

 Each handle holds one reference to the shared test case. The underlying
 data source is released once the last reference is gone. Each handle
 must be freed exactly once. A run-owned test case still needs
 `hegel_mark_complete` from one of its handles before the run can
 advance, so make every test case complete before freeing your last
 handle to it.
 */
hegel_result_t hegel_test_case_free(hegel_context_t *ctx, hegel_test_case_t *tc);

/*
 Writes into `*out_wants_output` whether the engine will use what this
 test case prints: a verbose run streams it, a test case stamped for
 capture keeps it for the failure report (`hegel_failure_output`), and a
 `hegel_test_case_from_blob` replay streams it to its callback. When it
 is false, printing draws and notes is wasted work, and so is rendering
 a failure's diagnostic. Read it once at case start.

 Every observed case requests output. Otherwise a quiet run
 prints and keeps nothing, but a test case it stamps still
 reports true: it is the execution the failure report represents.

 The engine guarantees that each failure it reports is the last test case
 of that origin it runs, and that this test case reports true. So a
 frontend raising a failure's own exception keeps, per origin, the one
 from the latest failing test case that reported true, and it is the one
 the report describes.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for a NULL
 `out_wants_output`.
 */
hegel_result_t hegel_test_case_wants_output(hegel_context_t *ctx,
                                            const hegel_test_case_t *tc,
                                            bool *out_wants_output);

/*
 Writes into `*out_wants_detail` whether the engine will use the full
 diagnostic of this test case if it fails: at debug verbosity it is
 printed after the test case's output, and for a test case stamped for
 capture it is kept for the failure report (`hegel_failure_diagnostic`).
 It is true for every test case of a debug run, and in a normal or
 verbose run for the test cases stamped for capture. The engine also
 requests the diagnostic for each observed case. When it is true, a failing test case must pass a `detail` to
 `hegel_mark_complete`; when it is false, rendering one (a stack trace, a
 backtrace) is wasted work. True implies `hegel_test_case_wants_output`.
 Read it once at case start.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for a NULL
 `out_wants_detail`.
 */
hegel_result_t hegel_test_case_wants_detail(hegel_context_t *ctx,
                                            const hegel_test_case_t *tc,
                                            bool *out_wants_detail);

/*
 Writes into `*out_wants_observation` whether the engine will record this
 test case for observability, so the frontend should collect its
 arguments for `hegel_test_case_set_observation_data`. Frontends may
 also supply `generate:<name>` timings through
 `hegel_test_case_set_observation_metadata`. The result depends on the
 run's `observability` and `observability_phases` settings and on the
 registered observability callbacks. True implies
 `hegel_test_case_wants_output`. Read it once at case start.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for a NULL
 `out_wants_observation`.
 */
hegel_result_t hegel_test_case_wants_observation(hegel_context_t *ctx,
                                                 const hegel_test_case_t *tc,
                                                 bool *out_wants_observation);

/*
 Parameters:
 `out_test_case`: Receives a new handle onto an independent stream of
   the same test case.

 Returns `HEGEL_OK`, `HEGEL_E_CONCURRENT_USE` if another thread is
 mid-operation on the source handle, `HEGEL_E_ALREADY_COMPLETE` once the
 test case has completed.

 The clone shares the test case's outcome and budgets but generates from
 its own choice sequence, so a clone and its source can be driven
 concurrently from different threads while staying deterministic under
 replay. Collections, pools, and state machines remain shared across all
 handles to the test case, but do not use shared objects from two streams
 since it makes tests flaky (and a *collection* used from two threads at
 once reports `HEGEL_E_CONCURRENT_USE`; see `hegel_collection_t`).
 */
hegel_result_t hegel_test_case_clone(hegel_context_t *ctx,
                                     const hegel_test_case_t *tc,
                                     hegel_test_case_t **out_test_case);

/*
 Parameters:
 `indent`: How many columns further than `tc`'s own lines every line of
   the block is indented.
 `out_test_case`: Receives a new handle onto the *same* choice stream as
   `tc`.

 Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `tc`, and
 `HEGEL_E_INVALID_ARG` for a NULL `out_test_case`.

 A block handle is how a client prints an indented section under a
 heading — the body of a stateful rule under its `Step 3: add {` line, the
 body of a repeated section — without touching every line itself. Its
 print region (see `hegel_test_case_printer`) is a block nested in `tc`'s
 region at the current position: everything printed or noted through the
 handle, and through the clones and blocks derived from it, lands there,
 each line indented `indent` columns further than `tc`'s lines (blocks
 nest, and their indentation adds up). The indentation is applied to a
 line when it gets its first content, so it covers the continuation lines
 of a value broken across lines too, and it ends exactly with the block:
 a line `tc` writes after the block's last one is back at `tc`'s
 indentation. It is independent of the break-point indentation
 `hegel_printer_begin_group` / `hegel_printer_shift_indent` manage.

 Unlike a clone, a block handle draws from `tc`'s own choice sequence:
 drawing through it and through `tc` are the same thing, so the two must
 not be driven concurrently (give a thread a clone instead). It shares
 everything else with `tc` — outcome, budgets, worker attribution as of
 its creation — and is released with `hegel_test_case_free` like any
 other handle. If `tc`'s region is dead (the document was read), the
 block shares the dead region and its prints are no-ops.
 */
hegel_result_t hegel_test_case_block(hegel_context_t *ctx,
                                     const hegel_test_case_t *tc,
                                     uint64_t indent,
                                     hegel_test_case_t **out_test_case);

/*
 Attribute this handle's output to concurrent worker `worker_index`:
 every line recorded from now on through the handle — `hegel_note` lines,
 and lines started through a printer fetched from it with
 `hegel_test_case_printer`, before or after this call — is prefixed with
 `[worker N +X.XXXms] `, where `X.XXX` is the time since the test case
 started at which the line was recorded. Blocks and clones derived from
 the handle after this call inherit the attribution (a worker's rule
 bodies and their clones print as that worker's), and may be attributed
 afresh on their own. Lines a group breaks across are stamped on their
 first line only.

 This is the attribution a concurrent stateful runner gives the clone it
 hands each worker thread (see `hegel_state_machine_next_rule`), so the
 report can be read across workers: regions order a worker's lines
 together, and the offsets say how they interleaved in time.

 Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `tc`, and
 `HEGEL_E_INVALID_ARG` for a negative `worker_index`.
 */
hegel_result_t hegel_test_case_set_worker(hegel_context_t *ctx,
                                          const hegel_test_case_t *tc,
                                          int64_t worker_index);

/*
 A span groups a set of draws so the shrinker can treat them as a unit.
 Libraries should wrap each compound generator in a span.

 Parameters:
 `label`: Identifies the generator that opened the span. Labels have no
   meaning beyond identity: libhegel treats two spans with the same label
   as coming from the same generator, and so as candidates for swapping,
   duplicating and reordering with each other, and does nothing else with
   them. Any value is valid as long as the same generator always uses the
   same label; derive labels with `hegel_label_from_name` and
   `hegel_label_combine` (or the same hashes computed ahead of time)
   rather than numbering them by hand, so that generators with the same
   shape but different components — a list of integers and a list of
   strings, say — get different labels. libhegel opens spans around its
   own draws with labels derived from names of the form `hegel.<kind>`.

 Returns `HEGEL_OK`.

 Pair with exactly one `hegel_stop_span` call.
 */
hegel_result_t hegel_start_span(hegel_context_t *ctx, hegel_test_case_t *tc, uint64_t label);

/*
 Parameters:
 `discard`: Pass `true` to mark the span rejected (e.g. a `filter`
   predicate didn't hold, and the caller is about to draw again), so
   the shrinker knows its draws did not contribute to the value and can
   delete them.

 Returns `HEGEL_OK`.

 Closes the most recently opened span.
 */
hegel_result_t hegel_stop_span(hegel_context_t *ctx, hegel_test_case_t *tc, bool discard);

/*
 The span label for a generator identified by a name: the 64-bit FNV-1a
 hash of the name's bytes. Use it for the label of a generator with no
 component generators (`hegel_label_from_name("mylib.integers")`), and
 for the first argument of `hegel_label_combine` for one that has
 components. A name only has to be stable and unique to its generator; a
 prefix naming the library keeps it clear of libhegel's own `hegel.<kind>`
 names and of other libraries'.

 Parameters:
 `name`: A string. Hashed as bytes, so any encoding
   works as long as the generator always uses the same one.
 `out_label`: Receives the label.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` on a malformed `name` or
 NULL `out_label`.
 */
hegel_result_t hegel_label_from_name(hegel_context_t *ctx,
                                     hegel_string_t name,
                                     uint64_t *out_label);

/*
 The span label for a generator built from other generators: a hash of
 the given labels, in order. Pass the generator's own label (from
 `hegel_label_from_name`) first and its components' labels after it, so
 that `lists(integers())` and `lists(text())` get different labels while
 every `lists(integers())` gets the same one. Combining is
 order-sensitive, and combining a single label does not return it
 unchanged.

 Parameters:
 `labels`: `len` labels. May be NULL when `len` is 0.
 `out_label`: Receives the combined label.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` on a NULL `labels` with a
 non-zero `len` or a NULL `out_label`.
 */
hegel_result_t hegel_label_combine(hegel_context_t *ctx,
                                   const uint64_t *labels,
                                   size_t len,
                                   uint64_t *out_label);

/*
 For variable-length values, libhegel decides how many elements to
 produce. The caller loops on `hegel_collection_more`, drawing one
 element per returned `true`.

 Parameters:
 `min_size` / `max_size`: Inclusive size bounds. Pass `UINT64_MAX` as
   `max_size` for no upper bound, or `HEGEL_MAX_SIZE_DEFAULT` for the
   default maximum of text and bytes, for a collection that builds one
   (such as text over an arbitrary alphabet).
 `out_collection`: Receives a caller-owned handle to pass to the calls
   below (through any handle of the same test-case family). Release it
   with `hegel_collection_free` exactly once.

 Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`.
 */
hegel_result_t hegel_new_collection(hegel_context_t *ctx,
                                    hegel_test_case_t *tc,
                                    uint64_t min_size,
                                    uint64_t max_size,
                                    hegel_collection_t **out_collection);

/*
 Parameters:
 `out_more`: Receives whether libhegel wants another element, drawn from
   `tc`'s stream. Call in a loop until it is `false` and draw the next
   element in each loop iteration.

 Returns `HEGEL_OK`, `HEGEL_E_STOP_TEST`, or `HEGEL_E_CONCURRENT_USE`
 when another thread is mid-operation on the collection.
 */
hegel_result_t hegel_collection_more(hegel_context_t *ctx,
                                     hegel_test_case_t *tc,
                                     hegel_collection_t *collection,
                                     bool *out_more);

/*
 Parameters:
 `why`: Optional human-readable rejection reason (NULL means absent).
   Validated but currently unused, reserved for future rejection
   diagnostics.

 Returns `HEGEL_OK`, `HEGEL_E_STOP_TEST`, or `HEGEL_E_CONCURRENT_USE`
 when another thread is mid-operation on the collection.

 Tells libhegel the last element it produced is invalid.
 */
hegel_result_t hegel_collection_reject(hegel_context_t *ctx,
                                       hegel_test_case_t *tc,
                                       hegel_collection_t *collection,
                                       const hegel_string_t *why);

/*
 Release a collection handle from `hegel_new_collection`. Safe to call
 with NULL (a no-op that returns `HEGEL_OK`), and safe at any point in any
 order relative to freeing the test case or the run. Each handle must be
 freed exactly once; freeing the same handle twice is undefined behaviour.
 */
hegel_result_t hegel_collection_free(hegel_context_t *ctx, hegel_collection_t *collection);

/*
 Start a repeat loop: libhegel decides how many times the body runs, so
 that the count shrinks like the length of a collection. Draws the
 loop's minimum number of iterations from `tc`'s stream, so it must be
 called at the point in the draw sequence where the loop begins. See
 `hegel_repeat_t` for the protocol.

 Parameters:
 `out_repeat`: Receives a caller-owned handle to pass to the calls below
   (through any handle of the same test-case family). Release it with
   `hegel_repeat_free` exactly once.

 Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`.
 */
hegel_result_t hegel_new_repeat(hegel_context_t *ctx,
                                hegel_test_case_t *tc,
                                hegel_repeat_t **out_repeat);

/*
 Parameters:
 `out_more`: Receives whether libhegel wants another iteration, drawn
   from `tc`'s stream. Call before each iteration and run the body only
   on `true`; on `false` the loop is over.

 Returns `HEGEL_OK`, `HEGEL_E_STOP_TEST`, or `HEGEL_E_CONCURRENT_USE`
 when another thread is mid-operation on the loop.
 */
hegel_result_t hegel_repeat_more(hegel_context_t *ctx,
                                 hegel_test_case_t *tc,
                                 hegel_repeat_t *repeat,
                                 bool *out_more);

/*
 Tells libhegel the iteration just run failed — the body raised anything
 other than a failed assumption — and so ends the loop. Call it before
 completing the test case as interesting: it draws from `tc`'s stream
 what marks the failing iteration, so that the shrinker can tell the
 iterations before the failure from the one that failed.

 Returns `HEGEL_OK`, `HEGEL_E_STOP_TEST`, or `HEGEL_E_CONCURRENT_USE`
 when another thread is mid-operation on the loop.
 */
hegel_result_t hegel_repeat_failed(hegel_context_t *ctx,
                                   hegel_test_case_t *tc,
                                   hegel_repeat_t *repeat);

/*
 Release a repeat handle from `hegel_new_repeat`. Safe to call with NULL
 (a no-op that returns `HEGEL_OK`), and safe at any point in any order
 relative to freeing the test case or the run. Each handle must be freed
 exactly once; freeing the same handle twice is undefined behaviour.
 */
hegel_result_t hegel_repeat_free(hegel_context_t *ctx, hegel_repeat_t *repeat);

/*
 Open a recursive generation scope: libhegel decides where the value
 branches, where it bottoms out in leaves, and when an attempt has grown
 too large and must be retried. See `hegel_recursion_t` for the protocol.
 Draws the scope's target size from `tc`'s stream (when `max_leaves` is
 at least 2), so it must be called at the point in the draw sequence
 where the recursive value begins.

 Parameters:
 `max_depth`: Branches nest at most this deep; sub-values at this depth
   are always leaves, so 0 generates only leaves.
 `max_leaves`: The most leaves one generated value may contain. Each
   value steers toward a target size drawn from this range. Attempts
   that outgrow the budget are discarded and retried steering toward a
   smaller target, and the test case is rejected as invalid (as a failed
   assumption is) once `HEGEL_RECURSION_ATTEMPTS` attempts in a row fail
   to fit.
 `out_recursion`: Receives a caller-owned handle to pass to the calls
   below (through any handle of the same test-case family). Release it
   with `hegel_recursion_free` exactly once.

 Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`.
 */
hegel_result_t hegel_new_recursion(hegel_context_t *ctx,
                                   hegel_test_case_t *tc,
                                   uint64_t max_depth,
                                   uint64_t max_leaves,
                                   hegel_recursion_t **out_recursion);

/*
 Parameters:
 `depth`: The nesting depth of the sub-value about to be drawn: 0 for the
   root, and one more than the enclosing branch for its sub-values.
 `out_branch`: Receives the leaf-or-branch decision, drawn from `tc`'s
   stream: `true` means invoke the branch function, `false` means the
   sub-value is a leaf (call `hegel_recursion_leaf`, then draw it).

 Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`.
 */
hegel_result_t hegel_recursion_branch(hegel_context_t *ctx,
                                      hegel_test_case_t *tc,
                                      hegel_recursion_t *recursion,
                                      uint64_t depth,
                                      bool *out_branch);

/*
 Count one leaf against the current attempt's budget. Call immediately
 before drawing each leaf value.

 Returns `HEGEL_OK` (draw the leaf), `HEGEL_E_RETRY` (the attempt has
 outgrown `max_leaves`: unwind it without drawing anything further and
 call `hegel_recursion_retry`), or `HEGEL_E_STOP_TEST`.
 */
hegel_result_t hegel_recursion_leaf(hegel_context_t *ctx,
                                    hegel_test_case_t *tc,
                                    hegel_recursion_t *recursion);

/*
 Discard a generation attempt that returned `HEGEL_E_RETRY`: the spans it
 left open are closed and marked discarded, its leaf budget is reset, and
 the next attempt uses a lower branching probability. Call only after
 unwinding out of the user's generators, from the stack depth at which
 `hegel_new_recursion` was called.

 Returns `HEGEL_OK` (start the value again from the root),
 `HEGEL_E_ASSUME` (attempts exhausted: the test case has been concluded
 invalid, abort the body as for any failed assumption), or
 `HEGEL_E_STOP_TEST`.
 */
hegel_result_t hegel_recursion_retry(hegel_context_t *ctx,
                                     hegel_test_case_t *tc,
                                     hegel_recursion_t *recursion);

/*
 Report that the recursive value has finished generating: its root
 sub-value (and therefore the whole tree) is complete. The engine checks
 the branch pricing the attempt started from against the branch arities
 it actually produced.

 Returns `HEGEL_OK` (the value is accepted — use it),
 `HEGEL_E_RETRY` (the attempt was mispriced and has been discarded, its
 spans closed as discarded: drop the value and start again from the
 root, *without* calling `hegel_recursion_retry`), or
 `HEGEL_E_STOP_TEST`.
 */
hegel_result_t hegel_recursion_finish(hegel_context_t *ctx,
                                      hegel_test_case_t *tc,
                                      hegel_recursion_t *recursion);

/*
 Release a recursion handle from `hegel_new_recursion`. Safe to call with
 NULL (a no-op that returns `HEGEL_OK`), and safe at any point in any
 order relative to freeing the test case or the run. Each handle must be
 freed exactly once; freeing the same handle twice is undefined behaviour.
 */
hegel_result_t hegel_recursion_free(hegel_context_t *ctx, hegel_recursion_t *recursion);

/*
 A pool tracks a set of variable ids libhegel can draw from and shrink
 over. It is mostly used for stateful testing, where a rule needs to act
 on some previously generated value. The caller keeps its own mapping
 from variable id to the value it generated.

 Parameters:
 `out_pool`: Receives a caller-owned handle to pass to the calls below
   (through any handle of the same test-case family). Release it with
   `hegel_pool_free` exactly once.

 Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`.
 */
hegel_result_t hegel_new_pool(hegel_context_t *ctx, hegel_test_case_t *tc, hegel_pool_t **out_pool);

/*
 Parameters:
 `out_variable_id`: Receives a fresh variable id, which the caller
   associates with the value it just generated.

 The id is drawn from `tc`'s stream and recorded in the choice sequence
 by value, so it stays stable while the test case shrinks: deleting an
 earlier addition never renumbers the survivors.

 Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`.
 */
hegel_result_t hegel_pool_add(hegel_context_t *ctx,
                              hegel_test_case_t *tc,
                              hegel_pool_t *pool,
                              int64_t *out_variable_id);

/*
 Draws a variable from the pool, letting libhegel choose (and shrink)
 which previously added variable to reuse. The choice is drawn from
 `tc`'s stream and recorded as the chosen variable id itself, not as an
 index into the pool's current contents, so shrinking away other
 additions never changes which variable a recorded choice refers to.

 Parameters:
 `consume`: When `true` the drawn variable is removed from the pool, and
   stays removed unless `hegel_pool_restore` puts it back. When `false`
   it is not removed.
 `out_variable_id`: Receives the variable id libhegel chose.

 Returns `HEGEL_OK`, `HEGEL_E_STOP_TEST`, or `HEGEL_E_ASSUME` if the pool
 has no variables — treat it like any other failed assumption.
 */
hegel_result_t hegel_pool_generate(hegel_context_t *ctx,
                                   hegel_test_case_t *tc,
                                   hegel_pool_t *pool,
                                   bool consume,
                                   int64_t *out_variable_id);

/*
 Puts back the variable `variable_id`, which a consuming
 `hegel_pool_generate` removed from the pool, so it can be drawn again.
 Call it when the value drawn with that consuming draw is being thrown
 away unused, as a filter does with a rejected attempt, so the pool is
 left as if the draw had never happened. Any handle of the test-case
 family may put back a variable, whichever handle consumed it. libhegel
 never puts a variable back of its own accord, so a consumed variable
 stays consumed until this is called for it.

 Parameters:
 `variable_id`: The id a consuming `hegel_pool_generate` returned.

 Returns `HEGEL_OK`, `HEGEL_E_STOP_TEST`, or `HEGEL_E_INVALID_ARG` when
 `variable_id` is not a consumed variable of the pool.
 */
hegel_result_t hegel_pool_restore(hegel_context_t *ctx,
                                  hegel_test_case_t *tc,
                                  hegel_pool_t *pool,
                                  int64_t variable_id);

/*
 Release a pool handle from `hegel_new_pool`. Safe to call with NULL (a
 no-op that returns `HEGEL_OK`), and safe at any point in any order
 relative to freeing the test case or the run, provided no pool operation
 is still in flight on another thread. Each handle must be freed exactly
 once; freeing the same handle twice is undefined behaviour.
 */
hegel_result_t hegel_pool_free(hegel_context_t *ctx, hegel_pool_t *pool);

/*
 Create an empty *state machine* for engine-owned stateful (rule-based)
 testing, sequential or concurrent, with its concurrency bounds and step
 count. The machine is built in three steps: this call, then one
 `hegel_state_machine_add_rule` per rule and one
 `hegel_state_machine_add_invariant` per invariant, then
 `hegel_state_machine_start`, which seals the declaration and draws the
 concurrency level. Only then may rounds be driven.

 The caller runs `max_concurrency` workers (typically worker threads),
 as reported by `hegel_state_machine_start`. The engine draws the
 machine's concurrency level — how many of those workers pull rules —
 in `[min_concurrency, max_concurrency]` when the machine starts and may
 redraw it between rounds; `hegel_state_machine_next_group` reports it.
 The engine owns the distribution, which is weighted toward `max_concurrency`
 (concurrency bugs need concurrency) rather than shrink-biased toward the
 minimum. Pass `min_concurrency == max_concurrency` to fix the level
 without consuming entropy — `1, 1` for a sequential machine.
 `step_count` is the target number of counted rounds the machine runs per
 test case: every case runs at least one round and at most `step_count`
 (at concurrency 1, where a round is one rule, that is at most
 `step_count` completed rules), and each sampled invariant is checked with
 probability `max(0.01, 1 / step_count)` per join point. The engine has no default;
 frontends typically use 50.

 The engine owns rule selection — including swarm testing, where each
 worker enables a random subset of rules (at least one per group) and
 selection draws only from that subset, with probability proportional
 to the rules' weights among the enabled rules of the current group. A
 rule's realized frequency therefore depends on which other rules its
 worker has enabled: the weights are a guide, not a guarantee. The
 caller drives execution in rounds: on the root test-case handle it asks
 `hegel_state_machine_next_group` whether another round should run, then
 each worker asks `hegel_state_machine_next_rule` which rule to run and
 applies it, until that call signals the join point. Rules in the same
 group may run concurrently; rules that share no group never overlap.

 Concurrency alone does not mark the run nondeterministic: a properly
 serialized concurrent machine can fail deterministically, so the engine
 watches the run's observed behavior — verdict flips, replay misses —
 exactly as it does for any other test, and switches into
 nondeterministic handling (or aborts, under `error` strictness) only
 when those observations fire.

 On success writes a caller-owned handle into `*out_state_machine` —
 pass it to the `hegel_state_machine_*` calls (through any handle of the
 same test-case family) and release it with `hegel_state_machine_free`
 exactly once — and returns `HEGEL_OK`. Returns `HEGEL_E_STOP_TEST` when
 the engine's choice budget is exhausted (the caller should abort the
 body and call `hegel_mark_complete` with `HEGEL_STATUS_OVERRUN`).
 Returns `HEGEL_E_INVALID_ARG` if `min_concurrency < 1`,
 `max_concurrency < min_concurrency`, or `step_count < 1`.
 */
hegel_result_t hegel_new_state_machine(hegel_context_t *ctx,
                                       hegel_test_case_t *tc,
                                       int64_t min_concurrency,
                                       int64_t max_concurrency,
                                       int64_t step_count,
                                       hegel_state_machine_t **out_state_machine);

/*
 Declare the next rule of a state machine that has not started: the
 rule's index — the value `hegel_state_machine_next_rule` later hands
 out for it — is the number of rules declared before it, so rules are
 numbered in declaration order from 0. `name` is a UTF-8 name used in
 diagnostics. `weight` is the rule's selection weight relative to the
 other rules of whichever group is current, a finite, strictly positive
 double (1.0 for an unweighted rule). `groups` is an array of
 `num_groups` concurrency-group ids the rule belongs to: at least one,
 with no duplicates. Group ids are arbitrary (any value except
 `HEGEL_STATE_MACHINE_DONE`, which `hegel_state_machine_next_group`
 reserves as its termination sentinel): the machine has one concurrency
 group per distinct id across every declared rule, and a rule listed in
 several groups is handed out in each of their rounds.

 Returns `HEGEL_OK`; `HEGEL_E_INVALID_ARG` if the machine has already
 started, `name` is null or not UTF-8, `weight` is not finite and
 positive, `num_groups` is zero, `groups` is null, or an entry of
 `groups` is `HEGEL_STATE_MACHINE_DONE` or repeated; or
 `HEGEL_E_STOP_TEST` once the engine's choice budget is exhausted.
 */
hegel_result_t hegel_state_machine_add_rule(hegel_context_t *ctx,
                                            hegel_test_case_t *tc,
                                            hegel_state_machine_t *state_machine,
                                            hegel_string_t name,
                                            double weight,
                                            const int64_t *groups,
                                            size_t num_groups);

/*
 Declare the next invariant of a state machine that has not started: the
 invariant's index — the value `hegel_state_machine_should_check_invariant`
 takes for it — is the number of invariants declared before it, so
 invariants are numbered in declaration order from 0. `name` is a UTF-8
 name used in diagnostics. With `always_check`,
 `hegel_state_machine_should_check_invariant` answers true for the
 invariant unconditionally; otherwise it samples.

 Returns `HEGEL_OK`; `HEGEL_E_INVALID_ARG` if the machine has already
 started or `name` is null or not UTF-8; or `HEGEL_E_STOP_TEST` once the
 engine's choice budget is exhausted.
 */
hegel_result_t hegel_state_machine_add_invariant(hegel_context_t *ctx,
                                                 hegel_test_case_t *tc,
                                                 hegel_state_machine_t *state_machine,
                                                 hegel_string_t name,
                                                 bool always_check);

/*
 Declare a callback for one of a state machine's hooks, before the
 machine's hooks begin to run. `hook` names the hook:

 - `antithesis:run:setup` callbacks run first. Inside Antithesis, Hegel
   then reports setup complete, so they run once, before Antithesis
   snapshots the system.
 - `antithesis:timeline:setup` callbacks run once Antithesis has started
   the first rollout, so every timeline runs them afresh, each with
   fault injection paused. Re-randomize anything that should differ
   between timelines here.

 The callback's index — the value `hegel_state_machine_next_hook` later
 hands out for it — is the number of hooks declared before it, so hooks
 are numbered in declaration order from 0 across both kinds. `name` is a
 UTF-8 name for the callback, used in error messages.

 Returns `HEGEL_OK`; `HEGEL_E_INVALID_ARG` if `hook` is not one of the
 hook names, `hook` or `name` is null or not UTF-8, or the machine's
 hooks have begun to run or it has started.
 */
hegel_result_t hegel_state_machine_add_hook(hegel_context_t *ctx,
                                            hegel_test_case_t *tc,
                                            hegel_state_machine_t *state_machine,
                                            hegel_string_t hook,
                                            hegel_string_t name);

/*
 Write the index of the state machine's next hook callback to run into
 `*out_hook_index`, or `HEGEL_STATE_MACHINE_DONE` once every declared
 callback has run. Call it on the root test-case handle after declaring
 the machine, running each callback it hands out, until it reports
 `HEGEL_STATE_MACHINE_DONE`; then call `hegel_state_machine_start`. A
 machine with hooks cannot start before that.

 The `antithesis:run:setup` callbacks come first, then the
 `antithesis:timeline:setup` callbacks, each kind in declaration order.
 The engine owns everything between them. Inside Antithesis:

 - The first call starts watching `/opt/antithesis/rollouts` for
   rollouts.
 - After the last run setup callback, the call reports setup complete to
   Antithesis and blocks until Antithesis starts the first rollout:
   Antithesis sets the modification time of
   `/opt/antithesis/rollouts/new` to 0 at boot and touches the file at
   the start of every rollout, so the call blocks while that time is 0.
   A process started after the snapshot finds it already touched and
   does not block.
   Release any runtime lock (Python's GIL, OCaml's domain lock) around
   it.
 - Fault injection is paused from the call that hands out the first
   timeline setup callback until the call after the last, or until the
   machine is freed if a callback fails.

 Without `/opt/antithesis/rollouts`, outside Antithesis or under
 `snouty validate`, there is one timeline: the callbacks are handed out
 back to back, with a warning inside Antithesis when timeline setup
 callbacks are declared (Antithesis provides the directory from version
 69.2). Any error is final: later calls fail too. Draws nothing.

 Returns `HEGEL_OK`; `HEGEL_E_INVALID_ARG` if `out_hook_index` is null,
 the machine has started, or an Antithesis step fails
 (`hegel_context_last_error` says which).
 */
hegel_result_t hegel_state_machine_next_hook(hegel_context_t *ctx,
                                             hegel_test_case_t *tc,
                                             hegel_state_machine_t *state_machine,
                                             int64_t *out_hook_index);

/*
 Seal a state machine's declared rules and invariants and draw its
 concurrency level, writing `max_concurrency` into `*out_concurrency`: the
 caller must run exactly that many workers, indexed `0 .. concurrency`,
 for the whole test case. `hegel_state_machine_next_group` reports how
 many of them are active each round. No rule
 or invariant may be added afterwards, and no round may be driven
 before. Starting draws from the calling handle's stream: the
 concurrency level and each worker's swarm parameters are decided here,
 up front, so the machine is fully constructed before any rule is
 requested.

 Returns `HEGEL_OK`; `HEGEL_E_INVALID_ARG` if no rule was declared,
 the machine was already started, `out_concurrency` is null, or the
 machine declares hooks and `hegel_state_machine_next_hook` has not yet
 reported that every one has run; or
 `HEGEL_E_STOP_TEST` when the engine's choice budget is exhausted (the
 caller should abort the body and call `hegel_mark_complete` with
 `HEGEL_STATUS_OVERRUN`).
 */
hegel_result_t hegel_state_machine_start(hegel_context_t *ctx,
                                         hegel_test_case_t *tc,
                                         hegel_state_machine_t *state_machine,
                                         int64_t *out_concurrency);

/*
 Start the machine's next round: make the per-round stop decision (a
 recorded boolean draw with a small stop probability, bounded by the
 machine's `step_count`) and, if the test case continues, draw
 which concurrency group is current for the round. Writes the current
 group's id (as passed to `hegel_state_machine_add_rule`) into
 `*out_group_id` when a new round has begun and the workers should pull
 rules again — the id identifies the round's group, e.g. for trace
 output — or `HEGEL_STATE_MACHINE_DONE` (`INT64_MIN`) to indicate
 termination of the whole state machine. (`hegel_state_machine_add_rule`
 rejects `HEGEL_STATE_MACHINE_DONE` as a group id so it stays
 unambiguous here.)

 When a new round has begun, also writes the round's concurrency level
 into `*out_concurrency`: that many workers, chosen by the engine, are
 handed rules this round, and the rest get `HEGEL_STATE_MACHINE_DONE`
 from `hegel_state_machine_next_rule`. Each round redraws, with
 probability 1/50, the level, the active workers, every
 worker's swarm parameters, and the test case's value distribution. On
 the first round after Antithesis starts a new rollout, it always
 redraws, once a machine with hooks in the process watches for rollouts.

 Call this on the root test-case handle (the handle used for
 hegel_new_state_machine) at every join point — after each worker's
 `hegel_state_machine_next_rule` stream is exhausted — including before the
 first rule is requested. This applies to sequential machines too: the
 frontend must advance the group when the rule stream is exhausted, even
 though there is only a single group.

 `state_machine` must be a handle returned by `hegel_new_state_machine`
 on this test-case family, started with `hegel_state_machine_start`
 (`HEGEL_E_INVALID_ARG` otherwise). Returns `HEGEL_E_STOP_TEST` when the
 engine's choice budget is exhausted (the caller should abort the body
 and call `hegel_mark_complete` with `HEGEL_STATUS_OVERRUN`).
 */
hegel_result_t hegel_state_machine_next_group(hegel_context_t *ctx,
                                              hegel_test_case_t *tc,
                                              hegel_state_machine_t *state_machine,
                                              int64_t *out_group_id,
                                              int64_t *out_concurrency);

/*
 Draw the index of the next rule for worker `worker_index` to run this
 round, letting the engine choose the rule sequence. The returned index
 is always a rule belonging to the current concurrency group (see
 `hegel_state_machine_next_group`). Swarm testing is applied per worker:
 a random subset of rules is enabled (at least one per group) on the
 worker's first selection and selection is restricted to that subset
 until the machine re-randomizes (see `hegel_state_machine_next_group`).

 `tc` may be any handle of the machine's test-case family: the machine's
 state is family-wide, and the handle only determines which choice
 stream the selection draws land in. At concurrency 1, it's safe to use
 the root handle for everything. At concurrency > 1, each worker should
 draw from its own `hegel_test_case_clone` handle (a single handle may
 be driven by at most one thread at a time), cloned once before the
 first round and kept for the whole test case, while the root handle
 stays with whoever drives `hegel_state_machine_next_group`.

 `worker_index` identifies the calling worker and must satisfy
 `0 <= worker_index < concurrency` (the value `hegel_state_machine_start`
 wrote to `*out_concurrency`). A worker left out of the round's active
 set gets `HEGEL_STATE_MACHINE_DONE` without drawing anything;
 an index rather than the handle identifies the worker because a single
 OS thread could hold multiple test-case clones. Draws consult only
 per-worker and per-clone state, so draws on one worker don't affect
 draws on another.

 Writes `HEGEL_STATE_MACHINE_DONE` (`INT64_MIN`) into `*out_rule_index`
 when the worker's round budget is exhausted: stop running rules and wait
 for the next group / join point.

 `state_machine` must be a handle returned by `hegel_new_state_machine`
 on this test-case family, started with `hegel_state_machine_start`
 (`HEGEL_E_INVALID_ARG` otherwise). Returns `HEGEL_E_STOP_TEST` when the
 engine's choice budget is exhausted (the caller should abort the body
 and call `hegel_mark_complete` with `HEGEL_STATUS_OVERRUN`).
 */
hegel_result_t hegel_state_machine_next_rule(hegel_context_t *ctx,
                                             hegel_test_case_t *tc,
                                             hegel_state_machine_t *state_machine,
                                             int64_t worker_index,
                                             int64_t *out_rule_index);

/*
 Report that the rule most recently returned by
 `hegel_state_machine_next_rule` to worker `worker_index` was rejected:
 an assumption failed before the rule completed, so it should not count
 toward libhegel's budget for the test case. At concurrency 1 the
 current round then does not count toward the step budget; at
 concurrency > 1 the rule does not advance the worker's per-round
 continue/stop decision, so the worker's next
 `hegel_state_machine_next_rule` call retries the slot.

 `worker_index` must satisfy `0 <= worker_index < concurrency`, exactly
 as for `hegel_state_machine_next_rule`.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` when the worker has no
 outstanding rule — no rule has been returned to it this round, its
 current rule was already reported as rejected, or it has already pulled
 another rule.
 */
hegel_result_t hegel_state_machine_rule_rejected(hegel_context_t *ctx,
                                                 hegel_test_case_t *tc,
                                                 hegel_state_machine_t *state_machine,
                                                 int64_t worker_index);

/*
 Decide whether the caller should run invariant `invariant_index` at the
 current join point, writing the decision into `*out_should_check`: true
 unconditionally (consuming no entropy) for an invariant declared with
 `always_check` set, otherwise a
 recorded boolean draw that is true with probability `max(0.01, 1 / step_count)`
 (the machine's creation-time step count). The caller owns the machine's guaranteed
 invariant checks — its initial state, and its final state once
 `hegel_state_machine_next_group` signals termination — and should run
 those unconditionally, without calling this.

 `invariant_index` identifies the invariant by its declaration order
 (`hegel_state_machine_add_invariant`). Call once per invariant per join
 point, from the same handle that makes the
 `hegel_state_machine_next_group` calls.

 Returns `HEGEL_OK`, `HEGEL_E_INVALID_ARG` when `invariant_index` is
 outside the machine's declared invariants, the machine has not
 started, or `out_should_check` is
 null, or `HEGEL_E_STOP_TEST` when the engine's choice budget is
 exhausted (the caller should abort the body and call
 `hegel_mark_complete` with `HEGEL_STATUS_OVERRUN`).
 */
hegel_result_t hegel_state_machine_should_check_invariant(hegel_context_t *ctx,
                                                          hegel_test_case_t *tc,
                                                          hegel_state_machine_t *state_machine,
                                                          int64_t invariant_index,
                                                          bool *out_should_check);

/*
 Pause fault injection for the duration of a check on this test case:
 inside [Antithesis](https://antithesis.com/), ask the fuzzer to stop
 injecting faults until the matching `hegel_unpause_faults` on the same
 handle. Frontends bracket each stateful invariant declared with
 `pause_faults` with this pair, so the invariant observes the system under
 test without a fault landing in the middle of the check.

 Antithesis names its fault-control program in the
 `ANTITHESIS_FAULT_CONTROL` environment variable; this runs that program
 with `--pause` and waits for it. When the variable is unset, or names
 nothing that exists, nothing happens and the call succeeds, so a test
 declaring `pause_faults` runs the same outside Antithesis.

 Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `tc`, or
 `HEGEL_E_INVALID_ARG` when the program exists but could not be run or
 exited with a non-zero status; `hegel_context_last_error` then names the
 program and what went wrong.
 */
hegel_result_t hegel_pause_faults(hegel_context_t *ctx, hegel_test_case_t *tc);

/*
 Resume fault injection paused by `hegel_pause_faults` on this test case,
 by running the `ANTITHESIS_FAULT_CONTROL` program with `--unpause`. Like
 pausing, does nothing when the variable is unset or names nothing that
 exists.

 Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `tc`, or
 `HEGEL_E_INVALID_ARG` when the program exists but could not be run or
 exited with a non-zero status; `hegel_context_last_error` then names the
 program and what went wrong.
 */
hegel_result_t hegel_unpause_faults(hegel_context_t *ctx, hegel_test_case_t *tc);

/*
 Release a state-machine handle from `hegel_new_state_machine`. Safe to
 call with NULL (a no-op that returns `HEGEL_OK`), and safe at any point
 in any order relative to freeing the test case or the run. Each handle
 must be freed exactly once; freeing the same handle twice is undefined
 behaviour.
 */
hegel_result_t hegel_state_machine_free(hegel_context_t *ctx, hegel_state_machine_t *state_machine);

/*
 Parameters:
 `p`: Probability of drawing `true`. Must be in `[0.0, 1.0]`; `p = 0.0`
   always yields `false` and `p = 1.0` always yields `true` without
   consuming entropy.
 `forced` / `has_forced`: When `has_forced` is set, the result is
   forced to `forced`.

 Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`.
 */
hegel_result_t hegel_generate_boolean(hegel_context_t *ctx,
                                      hegel_test_case_t *tc,
                                      double p,
                                      bool forced,
                                      bool has_forced,
                                      bool *out_value);

/*
 Parameters:
 `min_value` / `max_value`: Inclusive bounds. Both required.

 Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`.
 */
hegel_result_t hegel_generate_integer(hegel_context_t *ctx,
                                      hegel_test_case_t *tc,
                                      int64_t min_value,
                                      int64_t max_value,
                                      int64_t *out_value);

/*
 Parameters:
 `min_value` / `max_value`: Inclusive bounds as two's-complement
   little-endian signed byte buffers. Both required and must be
   non-empty.
 `out_value`: Receives the drawn value's two's-complement little-endian
   bytes. libhegel sign-fills the rest of the buffer up to
   `out_value_cap`, so reading the whole buffer as a fixed-width integer
   also yields the drawn value with no sign extension needed.
 `out_value_len`: Receives the value's minimal length. Passing
   `out_value_cap >= max(min_value_len, max_value_len)` always succeeds.

 Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`.

 Use this for bounds outside the `int64_t` range; otherwise prefer
 `hegel_generate_integer`.
 */
hegel_result_t hegel_generate_integer_big(hegel_context_t *ctx,
                                          hegel_test_case_t *tc,
                                          const uint8_t *min_value,
                                          size_t min_value_len,
                                          const uint8_t *max_value,
                                          size_t max_value_len,
                                          uint8_t *out_value,
                                          size_t out_value_cap,
                                          size_t *out_value_len);

/*
 Parameters:
 `width`: 32 or 64. 32 bit bounds must be exactly representable as
   `float`, and finite 32 bit results are exactly representable as
   `float`.
 `min_value` / `max_value`: Inclusive bounds. Pass `-INFINITY` /
   `INFINITY` for unbounded ends.
 `allow_nan`: NaN is drawn only when this is set.
 `allow_infinity`: Infinities are drawn only when this is set and the
   corresponding endpoint is unbounded.
 `exclude_min` / `exclude_max`: Make the corresponding bound exclusive
   by stepping it to the next representable value at the requested width.
 `smallest_nonzero_magnitude`: Nonzero magnitudes below this are never
   drawn. Must be positive and finite; pass `5e-324` (width 64) or the
   smallest `float` subnormal (width 32) for no restriction.

 Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`.
 */
hegel_result_t hegel_generate_float(hegel_context_t *ctx,
                                    hegel_test_case_t *tc,
                                    uint32_t width,
                                    double min_value,
                                    double max_value,
                                    bool allow_nan,
                                    bool allow_infinity,
                                    bool exclude_min,
                                    bool exclude_max,
                                    double smallest_nonzero_magnitude,
                                    double *out_value);

/*
 Parameters:
 `min_size` / `max_size`: Inclusive length bounds. Pass
   `HEGEL_MAX_SIZE_DEFAULT` as `max_size` for the default maximum, or
   `UINT64_MAX` for no upper bound.
 `out_result`: Receives a libhegel-allocated
   `{uint8_t *data; size_t len;}` the caller owns. `data` is never NULL
   after a successful draw. Release with
   `hegel_generate_bytes_result_free`.

 Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`.
 */
hegel_result_t hegel_generate_bytes(hegel_context_t *ctx,
                                    hegel_test_case_t *tc,
                                    uint64_t min_size,
                                    uint64_t max_size,
                                    hegel_generate_bytes_result_t *out_result);

/*
 Parameters:
 `result`: Released and reset to `{NULL, 0}`. Safe to call with NULL or
   an already-freed (zeroed) struct.

 Returns `HEGEL_OK`.

 Freeing the buffer any other way is undefined behavior.
 */
hegel_result_t hegel_generate_bytes_result_free(hegel_context_t *ctx,
                                                hegel_generate_bytes_result_t *result);

/*
 Parameters:
 `min_size` / `max_size`: Inclusive length bounds, in characters. Pass
   `HEGEL_MAX_SIZE_DEFAULT` as `max_size` for the default maximum, or
   `UINT64_MAX` for no upper bound.
 `codec`: The alphabet's starting range: `"ascii"`, `"latin-1"` /
   `"iso-8859-1"`, or `"utf-8"` / NULL for Unicode.
 `min_codepoint` / `max_codepoint`: Intersected with the codec's range.
   Pass `0` and `UINT32_MAX` for no constraint. Surrogates are always
   removed.
 `categories`: Restricts to the union of the named Unicode general
   categories. NULL means no restriction. A non-NULL empty list means an
   empty alphabet.
 `exclude_categories`: Removes the named categories.
 `include_characters` / `exclude_characters`: UTF-8 strings
   of individual characters. Characters in
   `include_characters` are included first, then characters in
   `exclude_characters` are removed.

 The category constraints follow the Unicode version set with
 `hegel_set_unicode_version`, read when the generator is built.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for constraints that leave
 no characters while `max_size > 0`.
 */
hegel_result_t hegel_string_generator_text(hegel_context_t *ctx,
                                           uint64_t min_size,
                                           uint64_t max_size,
                                           const hegel_string_t *codec,
                                           uint32_t min_codepoint,
                                           uint32_t max_codepoint,
                                           const hegel_string_t *categories,
                                           size_t categories_len,
                                           const hegel_string_t *exclude_categories,
                                           size_t exclude_categories_len,
                                           hegel_string_t include_characters,
                                           hegel_string_t exclude_characters,
                                           hegel_string_generator_t **out_generator);

/*
 Parameters:
 `pattern`: Borrowed UTF-8 string of
   the pattern to match, in Python `re` syntax. Length-delimited so the
   pattern may contain the NUL character, which `re` accepts.
 `fullmatch`: When true, the whole string must match the pattern.
   Otherwise, the match may be padded on either side.
 `alphabet`: Optional (NULL for none). Must be a text generator. Every
   character of the string, padding included, is one of its characters.

 The pattern's character classes (`\w`, `\d`, `\s`), word boundaries
 and case-insensitive matching follow the Unicode version set with
 `hegel_set_unicode_version`, read when the generator is built.

 A string drawn from the generator is recorded as one string choice the
 pattern constrains, replayed as long as it still matches and shrunk
 within the pattern.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for an invalid string
 buffer, a pattern that does not parse, or an alphabet that is not a
 text generator.
 */
hegel_result_t hegel_string_generator_regex(hegel_context_t *ctx,
                                            hegel_string_t pattern,
                                            bool fullmatch,
                                            const hegel_string_generator_t *alphabet,
                                            hegel_string_generator_t **out_generator);

/*
 Returns `HEGEL_OK`. Produces RFC 5321/5322 addresses like
 `alice@example.com`.
 */
hegel_result_t hegel_string_generator_email(hegel_context_t *ctx,
                                            hegel_string_generator_t **out_generator);

/*
 Returns `HEGEL_OK`. Produces RFC 3986 `http`/`https` URLs.
 */
hegel_result_t hegel_string_generator_url(hegel_context_t *ctx,
                                          hegel_string_generator_t **out_generator);

/*
 Parameters:
 `max_length`: Total length of the fully-qualified domain name, in
   `4..=255`.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for a `max_length` that
 leaves no eligible top-level domains.
 */
hegel_result_t hegel_string_generator_domain(hegel_context_t *ctx,
                                             uint64_t max_length,
                                             hegel_string_generator_t **out_generator);

/*
 Parameters:
 `generator`: The generator to release. Safe to call with NULL.

 Returns `HEGEL_OK`.

 Each generator must be freed exactly once, and only after every draw
 using it has completed.
 */
hegel_result_t hegel_string_generator_free(hegel_context_t *ctx,
                                           hegel_string_generator_t *generator);

/*
 Parameters:
 `generator`: A generator built by one of the constructors above.
 `out_result`: Receives a libhegel-allocated
   `hegel_owned_string_t` the caller owns. A NUL terminator follows
   the `len` bytes. The drawn alphabet can include U+0000, so use `len`
   to read the complete string. Release with
   `hegel_owned_string_free`.

 Returns `HEGEL_OK`, `HEGEL_E_STOP_TEST`, or `HEGEL_E_ASSUME` when the
 draw rejected itself (for example an email exceeding the RFC length
 cap).
 */
hegel_result_t hegel_generate_string(hegel_context_t *ctx,
                                     hegel_test_case_t *tc,
                                     const hegel_string_generator_t *generator,
                                     hegel_owned_string_t *out_result);

/*
 Parameters:
 `result`: An owned string returned by libhegel, released and reset to
   `{NULL, 0}`. Safe to call with NULL or an already-freed (zeroed) struct.
   Borrowed strings must not be passed to this function.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_owned_string_free(hegel_context_t *ctx, hegel_owned_string_t *result);

/*
 Start gathering a grammar written in Lark's syntax (see
 <https://lark-parser.readthedocs.io/en/stable/grammar.html>) and the
 files its `%import`s need. See `hegel_grammar_builder_t`.

 Parameters:
 `text`: The grammar, as a UTF-8 string.
 `out_builder`: Receives the builder handle.

 Returns `HEGEL_OK`; `HEGEL_E_INVALID_ARG` for text that is not UTF-8,
 that does not parse, or whose imports nest too deeply.
 */
hegel_result_t hegel_grammar_builder_new(hegel_context_t *ctx,
                                         hegel_string_t text,
                                         hegel_grammar_builder_t **out_builder);

/*
 The `index`th file the grammar needs, counting from 0.

 Parameters:
 `builder`: The builder.
 `index`: Which file.
 `out_path`: Receives the file's path (see `hegel_grammar_builder_t`)
   as a borrowed string. The builder owns it, and it stays valid until
   the builder is freed.

 Returns `HEGEL_OK`; `HEGEL_E_NOT_FOUND` when `index` is past the end of
 the list, which grows as files are provided; `HEGEL_E_INVALID_HANDLE`
 for a NULL builder; `HEGEL_E_INVALID_ARG` for a NULL out parameter.
 */
hegel_result_t hegel_grammar_builder_file(hegel_context_t *ctx,
                                          const hegel_grammar_builder_t *builder,
                                          size_t index,
                                          hegel_string_t *out_path);

/*
 Supply the `index`th file the grammar needs. The text is copied and
 parsed, and the files it imports that are not on the list yet join the
 end of it.

 Parameters:
 `builder`: The builder.
 `index`: Which file, as numbered by `hegel_grammar_builder_file`.
 `text`: UTF-8 file contents, or NULL for a missing file (see
   `hegel_grammar_builder_t` for fallback rules). A pointer to an empty
   `hegel_string_t` represents an existing empty file.

 Returns `HEGEL_OK`; `HEGEL_E_INVALID_HANDLE` for a NULL builder;
 `HEGEL_E_INVALID_ARG` for an `index` past the end of the list or of a
 file already provided, text that is not UTF-8 or does not parse,
 imports that nest too deeply, a NULL `text` for a path with no bundled
 grammar or that a relative import names, or text that relatively
 imports a file the bundled grammar already stood in for. On error the
 file stays unprovided.
 */
hegel_result_t hegel_grammar_builder_provide(hegel_context_t *ctx,
                                             hegel_grammar_builder_t *builder,
                                             size_t index,
                                             const hegel_string_t *text);

/*
 Parameters:
 `builder`: The builder to release. Safe to call with NULL.

 Returns `HEGEL_OK`.

 Each builder must be freed exactly once. The paths
 `hegel_grammar_builder_file` gave are invalid afterwards; grammars
 built from it are not affected.
 */
hegel_result_t hegel_grammar_builder_free(hegel_context_t *ctx, hegel_grammar_builder_t *builder);

/*
 Compile a grammar gathered by a `hegel_grammar_builder_t` into a
 generator of the strings it accepts, drawn with `hegel_generate_grammar`.

 Parameters:
 `builder`: The grammar and its files, all provided. The builder is
   only read: the caller still frees it, and can build more grammars
   from it.
 `start`: The rule whose strings to generate, or NULL for `start`.
 `max_size`: The most characters a string may have, or 0 for the default
   of 8192. Must not be below the shortest string the start rule can
   produce, nor above 1048576. A placeholder marker counts as no
   characters: what the caller puts in for it is the caller's to fit,
   with the `max_size` of `hegel_generate_grammar`.
 `max_depth`: How deeply rules may nest, or 0 for the default of 200.
   Must not be below the shallowest nesting the start rule can produce,
   nor above 500.
 `alphabet`: Optional (NULL for none). Must be a text generator; every
   character a terminal's pattern draws is one of its characters, so a
   character class, wildcard or literal outside it is never drawn.
 `explicit_names`, `explicit_len`: `explicit_len` terminals whose values
   the caller supplies. Every terminal the grammar `%declare`s must be
   named; a terminal with a pattern may be named to override it. Draw
   strings with these terminals' values filled in through
   `hegel_grammar_draw_t`; in a string from `hegel_generate_grammar`,
   each occurrence of such a terminal is a placeholder marker (see
   `hegel_grammar_placeholder`).
 `out_grammar`: Receives the grammar handle.

 The terminals' patterns follow the Unicode version set with
 `hegel_set_unicode_version`, read when the grammar is built, as
 `hegel_string_generator_regex` patterns do.

 Returns `HEGEL_OK`; `HEGEL_E_INVALID_HANDLE` for a NULL builder;
 `HEGEL_E_INVALID_ARG` with a message describing what is wrong with the
 grammar or the options: a file not yet provided, an undefined symbol, a
 rule that can never produce a finite string, a `%declare`d terminal not
 named in `explicit_names`, or a cap below the smallest string.
 */
hegel_result_t hegel_grammar_new(hegel_context_t *ctx,
                                 const hegel_grammar_builder_t *builder,
                                 const hegel_string_t *start,
                                 uint64_t max_size,
                                 uint32_t max_depth,
                                 const hegel_string_generator_t *alphabet,
                                 const hegel_string_t *explicit_names,
                                 size_t explicit_len,
                                 hegel_grammar_t **out_grammar);

/*
 Parameters:
 `grammar`: The grammar to release. Safe to call with NULL.

 Returns `HEGEL_OK`.

 Each grammar must be freed exactly once, and only after every draw
 using it has completed.
 */
hegel_result_t hegel_grammar_free(hegel_context_t *ctx, hegel_grammar_t *grammar);

/*
 The marker standing for each value of the explicit terminal `name` in
 the strings `hegel_generate_grammar` draws of `grammar`:
 `<<EXPLICIT_<name>_<noise>>>`, with `<noise>` fixed hexadecimal, for
 the caller to replace, in order, with values of its own.

 Parameters:
 `grammar`: A grammar built by `hegel_grammar_new`.
 `name`: The terminal's name, as given in `explicit_names`.
 `out_marker`: Receives a string the grammar owns, valid
   until the grammar is freed.

 Returns `HEGEL_OK`; `HEGEL_E_INVALID_HANDLE` for a NULL grammar;
 `HEGEL_E_INVALID_ARG` for a malformed `name` or NULL `out_marker`, a `name` that
 is not valid UTF-8, or one that is not an explicit terminal of the
 grammar.
 */
hegel_result_t hegel_grammar_placeholder(hegel_context_t *ctx,
                                         const hegel_grammar_t *grammar,
                                         hegel_string_t name,
                                         hegel_string_t *out_marker);

/*
 Draw a string of a grammar: a string the grammar's start rule accepts,
 aiming at a length drawn up to the size cap, as many as 8192
 characters by default, with each explicit terminal standing as its
 placeholder marker (see `hegel_grammar_placeholder`). To have the
 markers replaced by values the caller draws, use
 `hegel_grammar_draw_t` instead. The string is
 one choice of the test case, holding the string itself: a replay
 checks a stored string by parsing it (one the grammar does not derive
 is replaced by the grammar's simplest string), and the shrinker edits
 it through its derivation.

 Parameters:
 `grammar`: A grammar built by `hegel_grammar_new`.
 `max_size`: A cap on this draw's characters, placeholder markers
   counting as none, or 0 for the grammar's own cap. One below the
   grammar's smallest string, or above its cap, is read as that.
 `out_result`: Receives a libhegel-allocated UTF-8 buffer with a trailing
   NUL outside its reported length. Release with
   `hegel_owned_string_free`.

 Returns `HEGEL_OK`, `HEGEL_E_STOP_TEST`, or `HEGEL_E_ASSUME`, which
 rejects the test case, when the draw could not produce a string that
 lexes back as the grammar's tokens within the work a draw is allowed,
 or when a replayed string is over this draw's `max_size`. Returns
 `HEGEL_E_INVALID_ARG` when no string of the grammar can be generated
 at all (none fits the size cap or the work limit, or lexes back as
 its tokens; the context's last error says which rule), and
 `HEGEL_E_INVALID_HANDLE` or `HEGEL_E_INVALID_ARG` for a null handle
 or out parameter.
 */
hegel_result_t hegel_generate_grammar(hegel_context_t *ctx,
                                      hegel_test_case_t *tc,
                                      const hegel_grammar_t *grammar,
                                      uint64_t max_size,
                                      hegel_owned_string_t *out_result);

/*
 Start a draw of a string of `grammar` whose explicit terminals take
 values the caller supplies. See `hegel_grammar_draw_t`. Nothing is
 drawn until `hegel_grammar_draw_next`.

 Parameters:
 `grammar`: A grammar built by `hegel_grammar_new`. The draw does not
   need it to stay alive.
 `max_size`: The most characters the string may have, the values the
   caller supplies included, or 0 for the grammar's own cap. As in
   `hegel_generate_grammar`, one below the grammar's smallest string,
   or above its cap, is read as that.
 `out_draw`: Receives a caller-owned handle. Release it with
   `hegel_grammar_draw_free`.

 Returns `HEGEL_OK`; `HEGEL_E_INVALID_HANDLE` when `grammar` is NULL;
 or `HEGEL_E_INVALID_ARG` when `out_draw` is NULL.
 */
hegel_result_t hegel_grammar_draw_new(hegel_context_t *ctx,
                                      const hegel_grammar_t *grammar,
                                      uint64_t max_size,
                                      hegel_grammar_draw_t **out_draw);

/*
 Advance a grammar draw to the next explicit terminal that needs a
 value, drawing the string from `tc` when an attempt starts. `tc` must
 be the test case every earlier call on this draw was given.

 Parameters:
 `out_terminal`: Receives, on `HEGEL_OK`, the index in the
   `explicit_names` given to `hegel_grammar_new` of the terminal whose
   value is due. Supply it with `hegel_grammar_draw_provide` before
   calling this again.

 Returns `HEGEL_OK` when a value is due; `HEGEL_E_NOT_FOUND` when no
 terminal is left and the string is complete (read it with
 `hegel_grammar_draw_result`); `HEGEL_E_ASSUME` when the values
 overflowed the size cap `HEGEL_FILTER_ATTEMPTS` times in a row, or the
 grammar draw itself rejected the test case (see
 `hegel_generate_grammar`), and the test case has been concluded
 invalid; `HEGEL_E_STOP_TEST`; `HEGEL_E_INVALID_ARG` when a value is
 still due or `tc` is not on the stream of the handle the draw was
 first advanced with;
 or `HEGEL_E_CONCURRENT_USE` when `tc` or `draw` is in use on another
 thread.
 */
hegel_result_t hegel_grammar_draw_next(hegel_context_t *ctx,
                                       hegel_test_case_t *tc,
                                       hegel_grammar_draw_t *draw,
                                       size_t *out_terminal);

/*
 Supply the value of the explicit terminal `hegel_grammar_draw_next`
 asked for. The value is copied.

 Parameters:
 `value`: The terminal's value, as UTF-8.

 Returns `HEGEL_OK`; `HEGEL_E_INVALID_ARG` for a value that is not
 valid UTF-8 or when no value is due; or `HEGEL_E_CONCURRENT_USE` when
 `draw` is in use on another thread.
 */
hegel_result_t hegel_grammar_draw_provide(hegel_context_t *ctx,
                                          hegel_grammar_draw_t *draw,
                                          hegel_string_t value);

/*
 The string a grammar draw produced, once `hegel_grammar_draw_next` has
 returned `HEGEL_E_NOT_FOUND`: the grammar's string with each explicit
 terminal's placeholder marker replaced by the value supplied for it.

 Parameters:
 `out_result`: Receives a libhegel-allocated UTF-8 buffer with a
   trailing NUL outside its reported length. Release with
   `hegel_owned_string_free`.

 Returns `HEGEL_OK`; `HEGEL_E_NOT_COMPLETE` when the string is not
 complete yet; or `HEGEL_E_CONCURRENT_USE` when `draw` is in use on
 another thread.
 */
hegel_result_t hegel_grammar_draw_result(hegel_context_t *ctx,
                                         const hegel_grammar_draw_t *draw,
                                         hegel_owned_string_t *out_result);

/*
 Parameters:
 `draw`: The grammar draw to release. Safe to call with NULL.

 Returns `HEGEL_OK`.

 Each draw handle must be freed exactly once.
 */
hegel_result_t hegel_grammar_draw_free(hegel_context_t *ctx, hegel_grammar_draw_t *draw);

/*
 Create date options allowing every weekday and every month.

 On success writes a caller-owned handle into `*out_options` (release
 with `hegel_date_options_free`) and returns `HEGEL_OK`. Returns
 `HEGEL_E_INVALID_ARG` for a NULL `out_options`.
 */
hegel_result_t hegel_date_options_new(hegel_context_t *ctx, hegel_date_options_t **out_options);

/*
 Free options previously returned by `hegel_date_options_new`. Safe to
 call with NULL (a no-op that returns `HEGEL_OK`).
 */
hegel_result_t hegel_date_options_free(hegel_context_t *ctx, hegel_date_options_t *options);

/*
 Restrict the draw to the weekdays in `mask`.

 Parameters:
 `mask`: A bit set with bit 0 for Monday through bit 6 for Sunday, at
   least one bit set and none above bit 6. (A zone rule's
   `hegel_zone_rule_date_t.weekday` counts differently, from 0 for
   Sunday, as the tz database does.)

 Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `options`, or
 `HEGEL_E_INVALID_ARG` for an empty or out-of-range mask.
 */
hegel_result_t hegel_date_options_set_weekdays(hegel_context_t *ctx,
                                               hegel_date_options_t *options,
                                               uint32_t mask);

/*
 Restrict the draw to the months in `mask`.

 Parameters:
 `mask`: A bit set with bit 0 for January through bit 11 for December,
   at least one bit set and none above bit 11.

 Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `options`, or
 `HEGEL_E_INVALID_ARG` for an empty or out-of-range mask.
 */
hegel_result_t hegel_date_options_set_months(hegel_context_t *ctx,
                                             hegel_date_options_t *options,
                                             uint32_t mask);

/*
 Parameters:
 `min_value` / `max_value`: Inclusive bounds, as proleptic Gregorian
   dates with `year` in `[-999999, 999999]`. Pass `{1, 1, 1}` and
   `{9999, 12, 31}` for the full range.
 `options`: Weekday and month masks built by `hegel_date_options_new`,
   or NULL for every weekday and month. A drawn day outside the masks
   is moved to the nearest allowed day inside the bounds (toward
   2000-01-01 on a tie) rather than rejected.

 Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`, or `HEGEL_E_INVALID_ARG`
 when no date in the bounds falls on an allowed weekday and month.

 Shrinks toward 2000-01-01 or the nearest bound when that is out of
 range, or the nearest allowed day to either. One draw in twenty on
 average targets an interesting date in the bounds: a bound, the
 nearest leap day or year boundary, the epoch, the 32-bit and 64-bit
 boundaries, the Gregorian cutover, the century rules or a library's
 edge.
 */
hegel_result_t hegel_generate_date(hegel_context_t *ctx,
                                   hegel_test_case_t *tc,
                                   hegel_date_t min_value,
                                   hegel_date_t max_value,
                                   const hegel_date_options_t *options,
                                   hegel_date_t *out_value);

/*
 Parameters:
 `min_value` / `max_value`: Inclusive bounds. Pass all-zeros and
   `{23, 59, 59, 999999999}` for the full day.
 `precision`: A `hegel_precision_t` value; the drawn time is a whole
   number of these units.

 Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`, or `HEGEL_E_INVALID_ARG`
 for an unknown precision or bounds holding no value at it.

 Shrinks toward `min_value`, the representable time closest to
 midnight at the precision. One draw in twenty on average targets an
 interesting time in the bounds: a bound, midnight, noon, the last
 second, the hours and half-hours transitions use or a fractional
 second of a common precision.
 */
hegel_result_t hegel_generate_time(hegel_context_t *ctx,
                                   hegel_test_case_t *tc,
                                   hegel_time_t min_value,
                                   hegel_time_t max_value,
                                   uint32_t precision,
                                   hegel_time_t *out_value);

/*
 Parameters:
 `min_value` / `max_value`: Inclusive bounds on a naive datetime (no
   timezone).
 `precision`: A `hegel_precision_t` value; the drawn time of day is a
   whole number of these units.

 Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`, or `HEGEL_E_INVALID_ARG`
 for an unknown precision or bounds holding no value at it.

 Shrinks toward 2000-01-01T00:00:00 or the nearest bound when that is out
 of range, targeting the same dates and times as `hegel_generate_date`
 and `hegel_generate_time`.
 */
hegel_result_t hegel_generate_datetime(hegel_context_t *ctx,
                                       hegel_test_case_t *tc,
                                       hegel_datetime_t min_value,
                                       hegel_datetime_t max_value,
                                       uint32_t precision,
                                       hegel_datetime_t *out_value);

/*
 Check the arguments of a `hegel_generate_date` call without drawing,
 so that a frontend can report a bad generator where it is built
 rather than at its first draw.

 Parameters:
 `min_value` / `max_value` / `options`: As for `hegel_generate_date`;
   `options` may be NULL.

 Returns `HEGEL_OK` when `hegel_generate_date` accepts these arguments,
 and otherwise `HEGEL_E_INVALID_ARG` with the message that draw would
 report: for a bound that is not a valid date, for inverted bounds, and
 for bounds in which no date falls on an allowed weekday and month.

 This and the other `hegel_validate_*` functions make the checks their
 draws make and no others, record nothing and need no test case.
 Calling one is optional: the draw checks its arguments either way.
 */
hegel_result_t hegel_validate_date(hegel_context_t *ctx,
                                   hegel_date_t min_value,
                                   hegel_date_t max_value,
                                   const hegel_date_options_t *options);

/*
 Check the arguments of a `hegel_generate_time` call without drawing;
 see `hegel_validate_date`.

 Parameters:
 `min_value` / `max_value` / `precision`: As for `hegel_generate_time`.

 Returns `HEGEL_OK` when `hegel_generate_time` accepts these arguments,
 and otherwise `HEGEL_E_INVALID_ARG` with the message that draw would
 report: for a bound that is not a valid time, for inverted bounds, for
 an unknown precision (reported under this function's name) and for
 bounds holding no value at the precision.
 */
hegel_result_t hegel_validate_time(hegel_context_t *ctx,
                                   hegel_time_t min_value,
                                   hegel_time_t max_value,
                                   uint32_t precision);

/*
 Check the arguments of a `hegel_generate_datetime` call without
 drawing; see `hegel_validate_date`.

 Parameters:
 `min_value` / `max_value` / `precision`: As for
   `hegel_generate_datetime`.

 Returns `HEGEL_OK` when `hegel_generate_datetime` accepts these
 arguments, and otherwise `HEGEL_E_INVALID_ARG` with the message that
 draw would report: for a bound whose date or time is not valid, for
 inverted bounds, for an unknown precision (reported under this
 function's name) and for bounds holding no value at the precision.
 */
hegel_result_t hegel_validate_datetime(hegel_context_t *ctx,
                                       hegel_datetime_t min_value,
                                       hegel_datetime_t max_value,
                                       uint32_t precision);

/*
 Parameters:
 `version` / `has_version`: When `has_version` is set, the RFC 4122
   version nibble is forced to `version` (0..=15, conventionally 1..=5)
   and the variant nibble to the RFC 4122 variant. Without a version the
   128 bits are uniform, except that the nil UUID is never produced.
 `out_bytes`: Receives 16 big-endian bytes.

 Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`.
 */
hegel_result_t hegel_generate_uuid(hegel_context_t *ctx,
                                   hegel_test_case_t *tc,
                                   uint8_t version,
                                   bool has_version,
                                   uint8_t *out_bytes);

/*
 Parameters:
 `out_bytes`: Receives the address's 4 network-order bytes.

 Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`.
 */
hegel_result_t hegel_generate_ipv4(hegel_context_t *ctx, hegel_test_case_t *tc, uint8_t *out_bytes);

/*
 Parameters:
 `out_bytes`: Receives the address's 16 network-order bytes.

 Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`.
 */
hegel_result_t hegel_generate_ipv6(hegel_context_t *ctx, hegel_test_case_t *tc, uint8_t *out_bytes);

/*
 Parameters:
 `value`: A numeric observation. Must be finite. Higher is "more
   interesting." libhegel biases later test cases toward inputs that
   produced higher observations under the same label.
 `label`: A present UTF-8 string. Each label may be recorded at most
   once per test case.

 Returns `HEGEL_OK`.

 Has no effect unless `HEGEL_PHASE_TARGET` is enabled.
 */
hegel_result_t hegel_target(hegel_context_t *ctx,
                            hegel_test_case_t *tc,
                            double value,
                            hegel_string_t label);

/*
 Supply frontend-owned data for the current test case's observation.
 `arguments` is a JSON object mapping argument or draw names to values.
 Call before marking the case complete. Each call replaces the arguments
 previously supplied for this case. When the case is not observed,
 returns success without parsing `arguments`.
 */
hegel_result_t hegel_test_case_set_observation_data(hegel_context_t *ctx,
                                                    hegel_test_case_t *tc,
                                                    hegel_string_t arguments);

/*
 Supply frontend fields for the current observation. See `hegel_test_case_wants_observation`.
 Supply `sys.argv` as the host's ordered array of argument strings,
 including empty arguments. It defaults to an empty array. Supply the
 frontend import time in seconds as `imported_at`. It defaults to the
 timestamp of the first observation that needs the fallback, shared across runs.

 `representation`, `status_reason`, and `status_reason_location` are
 strings. `timing` maps labels to nonnegative seconds. Use `generate:<name>`
 for a draw and `execute:test` for time spent in the test body.
 `predicates` maps labels to objects with unsigned `satisfied` and
 `unsatisfied` counts. `backend` is a JSON object.
 Call before marking the case complete. Each successful call replaces the
 previous metadata. Unknown fields are rejected. The engine skips parsing
 metadata for unobserved cases.
 */
hegel_result_t hegel_test_case_set_observation_metadata(hegel_context_t *ctx,
                                                        hegel_test_case_t *tc,
                                                        hegel_string_t metadata);

/*
 Record an event for the current test case, for the end-of-run
 statistics report: the report shows, per label, the fraction of
 generation-phase test cases in which the label was recorded at least
 once. The report prints only when the `show_statistics` setting is on
 (`hegel_settings_set_show_statistics`); without it events cost almost
 nothing and report nothing.

 Parameters:
 `label`: A present UTF-8 string.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` on a null / non-UTF-8
 label.
 */
hegel_result_t hegel_event(hegel_context_t *ctx, hegel_test_case_t *tc, hegel_string_t label);

/*
 Record a numeric observation under `label` for the current test case,
 for the end-of-run statistics report: the report shows, per label, a
 summary of the observed distribution (count, min, median, mean, p90,
 max) over generation-phase test cases. The report prints only when the
 `show_statistics` setting is on
 (`hegel_settings_set_show_statistics`); without it observations cost
 almost nothing and report nothing.

 Parameters:
 `value`: The observation. Must be finite.
 `label`: A present UTF-8 string. Unlike `hegel_target`, a label may be
   observed any number of times per test case.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` on a null / non-UTF-8
 label or a non-finite value.
 */
hegel_result_t hegel_event_value(hegel_context_t *ctx,
                                 hegel_test_case_t *tc,
                                 double value,
                                 hegel_string_t label);

/*
 Create a printer-options handle with every option at its default
 (`max_width` 79).

 On success writes a caller-owned handle into `*out_options` (release with
 `hegel_printer_options_free`) and returns `HEGEL_OK`. Returns
 `HEGEL_E_INVALID_ARG` for a NULL `out_options`.
 */
hegel_result_t hegel_printer_options_new(hegel_context_t *ctx,
                                         hegel_printer_options_t **out_options);

/*
 Free an options handle previously returned by `hegel_printer_options_new`.
 Safe to call with NULL (a no-op that returns `HEGEL_OK`).
 */
hegel_result_t hegel_printer_options_free(hegel_context_t *ctx, hegel_printer_options_t *options);

/*
 Set the line width documents constructed with these options are laid out
 to: lines stay within `max_width` characters where the group structure
 allows it. The default is 79.

 Returns `HEGEL_E_INVALID_HANDLE` for a NULL `options` and
 `HEGEL_E_INVALID_ARG` for a `max_width` of 0 (a document cannot lay
 anything out inside zero columns).
 */
hegel_result_t hegel_printer_options_set_max_width(hegel_context_t *ctx,
                                                   hegel_printer_options_t *options,
                                                   uint64_t max_width);

/*
 Create a standalone pretty-printer document laid out per `options`
 (NULL for all defaults; see `hegel_printer_options_t`).

 On success writes a caller-owned handle into `*out_printer` (release with
 `hegel_printer_free`) and returns `HEGEL_OK`. Returns
 `HEGEL_E_INVALID_ARG` for a NULL `out_printer`.
 */
hegel_result_t hegel_printer_new(hegel_context_t *ctx,
                                 const hegel_printer_options_t *options,
                                 hegel_printer_t **out_printer);

/*
 Release a printer handle (from `hegel_printer_new`,
 `hegel_printer_deferred`, or `hegel_test_case_printer`). Safe to call
 with NULL (a no-op that returns `HEGEL_OK`). Freeing a handle never
 discards document content — a deferred slot's content stays spliced in —
 it only releases this reference to the shared document.
 */
hegel_result_t hegel_printer_free(hegel_context_t *ctx, hegel_printer_t *printer);

/*
 Emit the UTF-8 string `text` only if the innermost group open at
 this point renders broken; a group that fits on one line renders nothing
 here. The text never counts toward width (measurement uses the flat
 form, which is empty).

 This is how a layout expresses text that only the multi-line form needs
 — e.g. Go's mandatory trailing comma before a composite literal's
 closing brace: emit each element, then
 `hegel_printer_if_break(",")` and an empty `hegel_printer_breakable`
 before the `hegel_printer_end_group` that closes the literal.

 The text must not contain newlines. Errors as `hegel_printer_text`.
 */
hegel_result_t hegel_printer_if_break(hegel_context_t *ctx,
                                      hegel_printer_t *printer,
                                      hegel_string_t text);

/*
 Emit the UTF-8 string `text` as literal, unbreakable text.

 The text must not contain newlines: express line structure with
 `hegel_printer_hard_break` (or breakable points) so column accounting
 stays correct. Returns `HEGEL_E_INVALID_HANDLE` — with a diagnostic in
 `hegel_context_last_error` — for a NULL `printer` or a handle whose
 deferred slot is already dead, and `HEGEL_E_INVALID_ARG` for non-UTF-8
 or newline-containing text.
 */
hegel_result_t hegel_printer_text(hegel_context_t *ctx,
                                  hegel_printer_t *printer,
                                  hegel_string_t text);

/*
 Emit a potential break point: renders as the given separator if the
 enclosing group fits on one line, and as a newline plus the current
 indentation if the group breaks.

 `sep` follows the same rules as `hegel_printer_text` (UTF-8, no
 newlines), and errors are reported the same way.
 */
hegel_result_t hegel_printer_breakable(hegel_context_t *ctx,
                                       hegel_printer_t *printer,
                                       hegel_string_t sep);

/*
 Attach a comment to the line currently being written: the text is
 emitted verbatim at the end of that line, every group open at this
 position is forced to break — a comment poisons the rest of its line, so
 nothing else may share it — and the text contributes nothing to width
 accounting. A comment-forced group also breaks before its closing text,
 so a trailing delimiter is not annotated by a comment on the group's last
 element.

 The engine stores the text verbatim: pass the full rendered form of the
 comment, in the comment syntax of the language being printed (e.g.
 `"  // like this"` or `"  (* like this *)"`), including any separating
 whitespace.

 `text` follows the same rules as `hegel_printer_text` (UTF-8, no
 newlines), and errors are reported the same way.
 */
hegel_result_t hegel_printer_comment(hegel_context_t *ctx,
                                     hegel_printer_t *printer,
                                     hegel_string_t text);

/*
 Emit an unconditional newline followed by the current indentation.

 Returns `HEGEL_E_INVALID_HANDLE` for a NULL `printer` or a handle whose
 deferred slot is already dead.
 */
hegel_result_t hegel_printer_hard_break(hegel_context_t *ctx, hegel_printer_t *printer);

/*
 Open a group: emit `open` (same rules as `hegel_printer_text`), then
 increase the indentation applied by subsequent break points by `indent`.
 Whether to break is decided per group — a group either fits on the
 current line or every one of its break points becomes a newline.

 Errors as `hegel_printer_text`.
 */
hegel_result_t hegel_printer_begin_group(hegel_context_t *ctx,
                                         hegel_printer_t *printer,
                                         uint64_t indent,
                                         hegel_string_t open);

/*
 Close the innermost group: undo the indentation its
 `hegel_printer_begin_group` added, then emit `close` (same rules as
 `hegel_printer_text`).

 Errors as `hegel_printer_text`; closing with no group open is
 `HEGEL_E_INVALID_ARG` (reported by `hegel_printer_resolve` instead when
 the unbalanced close was recorded into a deferred session).
 */
hegel_result_t hegel_printer_end_group(hegel_context_t *ctx,
                                       hegel_printer_t *printer,
                                       hegel_string_t close);

/*
 Adjust the indentation applied by subsequent break points by `delta`
 (may be negative to undo an earlier shift).

 Returns `HEGEL_E_INVALID_HANDLE` for a NULL `printer` or a handle whose
 deferred slot is already dead.
 */
hegel_result_t hegel_printer_shift_indent(hegel_context_t *ctx,
                                          hegel_printer_t *printer,
                                          int64_t delta);

/*
 Create a reflow-options handle with every option at its default.

 On success writes a caller-owned handle into `*out_options` (release with
 `hegel_reflow_options_free`) and returns `HEGEL_OK`. Returns
 `HEGEL_E_INVALID_ARG` for a NULL `out_options`.
 */
hegel_result_t hegel_reflow_options_new(hegel_context_t *ctx, hegel_reflow_options_t **out_options);

/*
 Free an options handle previously returned by `hegel_reflow_options_new`.
 Safe to call with NULL (a no-op that returns `HEGEL_OK`).
 */
hegel_result_t hegel_reflow_options_free(hegel_context_t *ctx, hegel_reflow_options_t *options);

/*
 Re-emit a one-line debug representation — the UTF-8 string `text`
 — through the printer's groups and break points, so a value the client
 can only format flat (Rust's `{:?}`, Go's `%#v`, Python's `repr`,
 JavaScript's `util.inspect`, Java's `toString`, …) wraps like one printed
 structurally.

 The representation is parsed with a language-agnostic grammar: items
 separated by `, ` or `; ` inside `(…)`, `[…]` and `{…}` groups, with
 quoted literals (`"…"`, `'…'`, backslash escapes) kept whole and any text
 glued to an open delimiter (`Some(`, `main.Point{`, `Point {`) treated as
 the group's prefix. Delimiter text is preserved verbatim, so a
 representation that fits on one line renders exactly as passed. Each
 group lays out inline when it fits and one item per line when it does
 not: a group whose open delimiter is followed by a space (`Point { x: 1 }`,
 `{ a: 1 }`) in block style, indented four columns, and any other group
 aligned just past its open delimiter. Text that does not parse as that
 grammar (a hand-written formatter can produce anything), or that nests
 more than 64 groups deep, is emitted verbatim; unlike `hegel_printer_text`
 this call accepts newlines, honoring each as a hard break.

 `options` may be NULL for defaults (see `hegel_reflow_options_t`).
 Returns `HEGEL_E_INVALID_HANDLE` for a NULL `printer` or a handle whose
 deferred slot is already dead, and `HEGEL_E_INVALID_ARG` for non-UTF-8
 text.
 */
hegel_result_t hegel_printer_reflow(hegel_context_t *ctx,
                                    hegel_printer_t *printer,
                                    const hegel_reflow_options_t *options,
                                    hegel_string_t text);

/*
 Open a deferred hole at the handle's current position and write a
 caller-owned handle for it into `*out_printer` (release with
 `hegel_printer_free`).

 Content written through the returned handle — at any later point, e.g.
 while the test body runs — is spliced in at the hole's position when
 `hegel_printer_resolve` runs on the document's root handle, with
 line-breaking behaving exactly as if it had been printed inline. After
 resolve the slot is dead and writes to it return
 `HEGEL_E_INVALID_HANDLE`; use `hegel_printer_is_live` to probe. Holes
 nest: calling this on a deferred handle opens a hole inside that slot.

 Returns `HEGEL_E_INVALID_HANDLE` for a NULL `printer` or a dead slot
 handle and `HEGEL_E_INVALID_ARG` for a NULL `out_printer`.
 */
hegel_result_t hegel_printer_deferred(hegel_context_t *ctx,
                                      hegel_printer_t *printer,
                                      hegel_printer_t **out_printer);

/*
 Open a speculative region on this handle: subsequent writes through it
 buffer until `hegel_printer_commit_speculative` emits them or
 `hegel_printer_abort_speculative` discards them. Regions nest. This is
 how draw-time printing survives rejection: print each attempt inside a
 region, commit on acceptance, abort on rejection.

 Returns `HEGEL_E_INVALID_HANDLE` for a NULL `printer` or a dead slot
 handle.
 */
hegel_result_t hegel_printer_begin_speculative(hegel_context_t *ctx, hegel_printer_t *printer);

/*
 Close the innermost speculative region on this handle, keeping its
 content.

 Returns `HEGEL_E_INVALID_HANDLE` for a NULL `printer` or a dead slot
 handle and `HEGEL_E_INVALID_ARG` — with a diagnostic — when no region is
 open.
 */
hegel_result_t hegel_printer_commit_speculative(hegel_context_t *ctx, hegel_printer_t *printer);

/*
 Close the innermost speculative region on this handle, discarding its
 content. Deferred slots opened inside the region die with it.

 Returns `HEGEL_E_INVALID_HANDLE` for a NULL `printer` or a dead slot
 handle and `HEGEL_E_INVALID_ARG` — with a diagnostic — when no region is
 open.
 */
hegel_result_t hegel_printer_abort_speculative(hegel_context_t *ctx, hegel_printer_t *printer);

/*
 Splice every deferred hole's content in at its position and seal the
 document. Must be called on the document's root handle (from
 `hegel_printer_new` / `hegel_test_case_printer`). Sealing ends all
 writing: every slot dies, a speculative region still open on any target —
 a straggler thread caught mid-draw — is aborted (uncommitted content was
 never part of the document), and every later write on any handle reports
 `HEGEL_E_INVALID_HANDLE` like any other dead region, so a straggler's
 late writes are harmless to tolerate.

 Returns `HEGEL_E_INVALID_HANDLE` for a NULL `printer`, and
 `HEGEL_E_INVALID_ARG` — with a diagnostic — when called on a deferred
 handle, with no deferred session outstanding, or when a recorded
 `hegel_printer_end_group` turns out to be unbalanced at replay.
 */
hegel_result_t hegel_printer_resolve(hegel_context_t *ctx, hegel_printer_t *printer);

/*
 Write whether this handle can still be written to into `*out_live`:
 `true` for a root handle, and for a deferred handle whose session has not
 yet been resolved or aborted.

 Returns `HEGEL_E_INVALID_HANDLE` for a NULL `printer` and
 `HEGEL_E_INVALID_ARG` for a NULL `out_live`.
 */
hegel_result_t hegel_printer_is_live(hegel_context_t *ctx,
                                     hegel_printer_t *printer,
                                     bool *out_live);

/*
 Read everything printed to the document, flushing pending break points.
 Must be called on the document's root handle. Reading seals the document
 exactly like `hegel_printer_resolve` does: open speculative regions on
 any target are aborted and every later write on any handle reports
 `HEGEL_E_INVALID_HANDLE`. Reading again is fine and returns the same
 document.

 On success fills `*out_result` with an engine-allocated UTF-8 buffer the
 caller owns (release with `hegel_printer_value_result_free`) and returns
 `HEGEL_OK`. Returns `HEGEL_E_INVALID_HANDLE` for a NULL `printer`, and
 `HEGEL_E_INVALID_ARG` — with a diagnostic — for a NULL `out_result`, a
 deferred handle, or an unresolved deferred session (call
 `hegel_printer_resolve` first).
 */
hegel_result_t hegel_printer_value(hegel_context_t *ctx,
                                   hegel_printer_t *printer,
                                   hegel_printer_value_result_t *out_result);

/*
 Release a buffer returned by `hegel_printer_value` and reset the struct
 to `{NULL, 0}`. Safe to call with a NULL `result` or an already-freed
 (zeroed) struct — both are no-ops that return `HEGEL_OK`.
 */
hegel_result_t hegel_printer_value_result_free(hegel_context_t *ctx,
                                               hegel_printer_value_result_t *result);

/*
 Fetch a handle onto this test-case handle's *print region* of the family
 document, writing a caller-owned handle into `*out_printer` (release
 with `hegel_printer_free`; the document itself lives as long as any
 handle or the family).

 The family document exists from the family's creation. Each test-case
 handle owns one region of it: the root handle's region is the document
 body, and a `hegel_test_case_clone` handle's region is a hole opened in
 its parent's region at the moment the clone was made. Regions make
 concurrent printing deterministic: a clone's output appears at its
 anchor point — where the clone was created — however the threads that
 produced it were scheduled, and two handles never interleave within one
 region. The engine prints the document, wherever
 `hegel_test_case_wants_output` says it goes, as it becomes final; it
 cannot be read back through the handle (`hegel_printer_resolve` and
 `hegel_printer_value` refuse), and completing the test case seals it.

 `options` may be NULL for defaults (see `hegel_printer_options_t`). The
 first call that explicitly configures `max_width` fixes the document's
 width; later calls may restate it, but a *different* explicit width is
 an error — the width of the shared document cannot be two things.
 Content printed before the width is configured (`hegel_note` never
 configures it) renders at the configured width. The engine prints each
 part of the document as soon as nothing can change it any more, and
 once it has printed any, the width is fixed: configuring a different one
 is an error too.

 Returns `HEGEL_E_INVALID_HANDLE` for a NULL `tc` and
 `HEGEL_E_INVALID_ARG` — with a diagnostic — for a NULL `out_printer` or a
 width conflict.
 */
hegel_result_t hegel_test_case_printer(hegel_context_t *ctx,
                                       hegel_test_case_t *tc,
                                       const hegel_printer_options_t *options,
                                       hegel_printer_t **out_printer);

/*
 Append the UTF-8 string `text` to this test-case
 handle's print region (see `hegel_test_case_printer` for the region
 model). Each `\n`-separated line of the note becomes its own output
 line, so notes may contain newlines. Notes and drawn values from *one
 handle* appear in the order they were appended; a clone's notes appear
 in the clone's region.

 A note appended while a speculative region is open on the handle's
 region — the client is mid-way through printing a drawn value, and the
 note comes from inside that value's generation — is held back rather
 than spliced into the value's line, and appended once the outermost
 region closes, whether it is committed or aborted. Held notes are lost
 if the document is read first (the writer was a straggler).

 Notes never configure the document's width; they render at whatever
 width ends up configured (default 79).

 Returns `HEGEL_E_INVALID_HANDLE` for a NULL `tc` or a handle whose
 region is dead (the document was already read), and
 `HEGEL_E_INVALID_ARG` — with a diagnostic — for invalid string buffers.
 */
hegel_result_t hegel_note(hegel_context_t *ctx, hegel_test_case_t *tc, hegel_string_t text);

/*
 Parameters:
 `status`: A `hegel_status_t` value describing how the test case ended.
 `origin`: Identifies the bug. libhegel groups failures by their origin:
   two failures with identical origins are the same bug and get shrunk
   together, and each new origin is a new bug. Pass a stable value, such
   as the location of the failing assertion. Required for
   `HEGEL_STATUS_INTERESTING`; NULL otherwise.
 `summary`: The failure in one line, without newlines: the error's type
   and message, a message spanning several lines cut at its first line and
   followed by ` …`. Include the location in the user's test when it is
   known, for example leading with it as a compiler diagnostic does:
   `tests/baseline.rs:16:5: x too big: 331`. Printed after the test case's
   output in a verbose run. Required for `HEGEL_STATUS_INTERESTING` when
   `hegel_test_case_wants_output` is true; may be NULL otherwise.
 `detail`: The complete diagnostic as the frontend's language would print
   the error on its own — message included, stack trace or backtrace where
   there is one. Standalone: the engine never prints it together with
   `summary`. Printed after the test case's output at debug verbosity and
   kept for the failure report (`hegel_failure_diagnostic`). Required for
   `HEGEL_STATUS_INTERESTING` when `hegel_test_case_wants_detail` is true;
   may be NULL otherwise. A frontend with nothing beyond the summary
   passes the error's full message.

 `tc` must be the test case's root handle — the one `hegel_next_test_case`,
 `hegel_test_case_from_blob` or `hegel_run_start_blob` handed out — never a
 clone: a frontend whose concurrent workers fail hands the failure to the
 root's thread, which completes the test case once its workers are done.
 Only completing from that thread keeps everything the engine prints for
 the test case on one thread and in document order.

 Returns `HEGEL_OK`; `HEGEL_E_ALREADY_COMPLETE` if called twice; or
 `HEGEL_E_INVALID_ARG`, with a diagnostic naming the argument, when:
 - `tc` is a clone;
 - the status is not `HEGEL_STATUS_INTERESTING` and any of `origin`,
   `summary`, `detail` is non-NULL;
 - the status is `HEGEL_STATUS_INTERESTING` and `origin` is NULL or empty;
 - `summary` is NULL or empty while it is required, or contains a newline;
 - `detail` is NULL or empty while it is required;
 - a string is not valid UTF-8, or the status is unknown.

 A rejected call completes nothing: the test case stays in flight, so
 `hegel_next_test_case` returns `HEGEL_E_NOT_COMPLETE` until a valid call
 completes it. The arguments are validated before anything else, also
 when the engine has already completed the test case on its own (for
 example after the choice budget ran out).

 Completion applies to the whole test case, clones included. This
 function never returns `HEGEL_E_CONCURRENT_USE`: if another thread is
 mid-operation on the handle it waits, then completes. Completing seals the test case's
 document: everything the test case prints must be printed before.

 What the engine prints of a failure, after the test case's own output:
 nothing in a quiet or normal run; `summary` in a verbose run; `detail` at
 debug verbosity. The failure report carries the output of the test case
 the run reports (`hegel_failure_output`) and its `detail`
 (`hegel_failure_diagnostic`).
 */
hegel_result_t hegel_mark_complete(hegel_context_t *ctx,
                                   hegel_test_case_t *tc,
                                   uint32_t status,
                                   const hegel_string_t *origin,
                                   const hegel_string_t *summary,
                                   const hegel_string_t *detail);

/*
 Parameters:
 `out_status`: Receives `HEGEL_RUN_STATUS_PASSED`,
   `HEGEL_RUN_STATUS_FAILED`, or `HEGEL_RUN_STATUS_ERROR`.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_run_result_status(hegel_context_t *ctx,
                                       const hegel_run_result_t *r,
                                       hegel_run_status_t *out_status);

/*
 Parameters:
 `out_error`: Receives the run-level error message when the run
   errored — a failed health check, a nondeterministic test, a violated
   engine invariant — or NULL when it completed normally. Owned by the
   run result and valid until `hegel_run_result_free`. The message is
   for people; classify the error with `hegel_run_result_error_kind`
   rather than by its wording, which may change between releases.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_run_result_error(hegel_context_t *ctx,
                                      const hegel_run_result_t *r,
                                      const hegel_string_t **out_error);

/*
 Parameters:
 `out_kind`: Receives why the run errored, or `HEGEL_RUN_ERROR_NONE`
   when its status is not `HEGEL_RUN_STATUS_ERROR`. May be NULL when the
   caller only wants the health check.
 `out_health_check`: Receives the `hegel_health_check_t` value of the
   check that failed when the kind is `HEGEL_RUN_ERROR_HEALTH_CHECK`, or
   0 for every other kind. May be NULL when the caller only wants the
   kind.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` when both out parameters
 are NULL.

 Use this to choose which error to raise for an errored run; the message
 from `hegel_run_result_error` is the diagnostic to attach to it.
 */
hegel_result_t hegel_run_result_error_kind(hegel_context_t *ctx,
                                           const hegel_run_result_t *r,
                                           hegel_run_error_kind_t *out_kind,
                                           uint32_t *out_health_check);

/*
 Parameters:
 `out_count`: Receives the number of distinct failures, by origin, that
   the run surfaced.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_run_result_failure_count(hegel_context_t *ctx,
                                              const hegel_run_result_t *r,
                                              size_t *out_count);

/*
 Parameters:
 `index`: 0-based; must be less than the failure count.
 `out_failure`: Receives a caller-owned copy of the failure.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_run_result_failure(hegel_context_t *ctx,
                                        const hegel_run_result_t *r,
                                        size_t index,
                                        hegel_failure_t **out_failure);

/*
 Parameters:
 `f`: The failure to free and the strings read off it. Safe to call
   with NULL.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_failure_free(hegel_context_t *ctx, hegel_failure_t *f);

/*
 Parameters:
 `out_origin`: Receives the origin string the shrinker grouped this
   bug's probes under. Valid until `hegel_failure_free`.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_failure_origin(hegel_context_t *ctx,
                                    const hegel_failure_t *f,
                                    hegel_string_t *out_origin);

/*
 Parameters:
 `out_blob`: Receives a base64 reproduce blob — the minimal
   counterexample's choice sequence, or for a nondeterministic failure a
   self-identifying entry carrying its replay state (timeline pool) — or
   NULL if libhegel produced none for this failure. Valid until
   `hegel_failure_free`.

 Returns `HEGEL_OK`.

 A choice-sequence blob can be replayed later via
 `hegel_test_case_from_blob` to reproduce the test case exactly; a
 nondeterministic state blob is replayed until failure under a bounded
 budget via `hegel_run_start_blob`, which handles both kinds. A blob is
 only guaranteed to reproduce the failure in the version of Hegel in
 which it was generated.
 */
hegel_result_t hegel_failure_reproduction_blob(hegel_context_t *ctx,
                                               const hegel_failure_t *f,
                                               const hegel_string_t **out_blob);

/*
 Parameters:
 `out_caveat`: Receives the failure's confirmation caveat — its
   standing under the run's nondeterministic handling, quoting the
   run's own replay evidence — or NULL for a deterministic failure.
   Valid until `hegel_failure_free`. Print it alongside the failure
   report so the reader sees how reliably the failure reproduced.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_failure_caveat(hegel_context_t *ctx,
                                    const hegel_failure_t *f,
                                    const hegel_string_t **out_caveat);

/*
 Parameters:
 `out_output`: Receives what the failing test case printed — its drawn
   values and notes — lines separated by `\n` (empty when it printed
   nothing), or NULL when no execution of the failure was stamped for
   capture (or the run was quiet). Borrowed from `f`.

 Returns `HEGEL_OK`.

 This is what to show with the failure: attach it to the error the
 frontend raises, or print it before raising, followed by the diagnostic
 (`hegel_failure_diagnostic`) unless raising the error shows it already.
 */
hegel_result_t hegel_failure_output(hegel_context_t *ctx,
                                    const hegel_failure_t *f,
                                    const hegel_string_t **out_output);

/*
 Parameters:
 `out_diagnostic`: Receives the `detail` the execution reported by
   `hegel_failure_output` passed to `hegel_mark_complete`, or NULL when
   there is no such execution (none was stamped for capture, or the run
   was quiet). Borrowed from `f`.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_failure_diagnostic(hegel_context_t *ctx,
                                        const hegel_failure_t *f,
                                        const hegel_string_t **out_diagnostic);

/*
 Parameters:
 `out_version`: Receives libhegel's version string, e.g. `"0.14.12"`.
   The pointer is static and valid for the program's lifetime.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_version(hegel_context_t *ctx, hegel_string_t *out_version);

/*
 Parameters:
 `out_version`: Receives the IANA release of the time zone database
   bundled in libhegel, e.g. `"2026e"`, as a static string valid for the
   program's lifetime.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for a NULL `out_version`.
 */
hegel_result_t hegel_tzdb_version(hegel_context_t *ctx, hegel_string_t *out_version);

/*
 Classify a wall-clock time against a time zone and resolve it to an
 instant. A query, not a draw: it lets a frontend without a capable
 native date library check a generated value, and makes libhegel's
 evaluator testable from every binding.

 Parameters:
 `name`: A time zone name the process's default zone source knows,
   exactly as it spells it (for the bundled database, as the IANA
   database spells it, link names included), or `Etc/Unknown`, the zone
   with a known instant and an unknown offset, in which the civil time
   is read as UTC.
 `civil`: A valid naive datetime (see `hegel_generate_datetime`).
 `out`: Receives the classification, the offsets and the resolved
   instant; see `hegel_timezone_resolution_t`.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for an unknown name, an
 invalid datetime, or a wall time whose instant in the zone lies
 outside the timestamp range (within an offset's width of the civil
 range's ends). `hegel_timezone_resolve_in` asks a given source.
 */
hegel_result_t hegel_timezone_resolve(hegel_context_t *ctx,
                                      hegel_string_t name,
                                      hegel_datetime_t civil,
                                      hegel_timezone_resolution_t *out);

/*
 `hegel_timezone_resolve` against the zone data of `source`, or of the
 process's default zone source when `source` is NULL. A name whose data
 the source has not loaded is loaded through its loader; a loader's
 failure, or a declared name with no loader to supply it, is
 `HEGEL_E_INVALID_ARG`.
 */
hegel_result_t hegel_timezone_resolve_in(hegel_context_t *ctx,
                                         const hegel_zone_source_t *source,
                                         hegel_string_t name,
                                         hegel_datetime_t civil,
                                         hegel_timezone_resolution_t *out);

/*
 The offset a time zone has in force at an instant.

 Parameters:
 `name`: As for `hegel_timezone_resolve`.
 `timestamp`: The instant; `second` must fall in the civil range of
   `hegel_generate_datetime`, years `[-999999, 999999]`, and `nanosecond`
   must be at most 999999999.
 `out`: Receives the offset, its DST flag and abbreviation; see
   `hegel_timezone_offset_t`.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for an unknown name or an
 out-of-range timestamp. `hegel_timezone_offset_at_in` asks a given
 source.
 */
hegel_result_t hegel_timezone_offset_at(hegel_context_t *ctx,
                                        hegel_string_t name,
                                        hegel_timestamp_t timestamp,
                                        hegel_timezone_offset_t *out);

/*
 `hegel_timezone_offset_at` against the zone data of `source`, or of the
 process's default zone source when `source` is NULL, loading data as
 `hegel_timezone_resolve_in` does.
 */
hegel_result_t hegel_timezone_offset_at_in(hegel_context_t *ctx,
                                           const hegel_zone_source_t *source,
                                           hegel_string_t name,
                                           hegel_timestamp_t timestamp,
                                           hegel_timezone_offset_t *out);

/*
 What the process's default zone source knows about a time zone name.

 Parameters:
 `name`: Any string; an unknown name is not an error but reports
   `known` false.
 `out`: Receives the description; see `hegel_timezone_info_t`.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for a NULL `out`, a
 `name` that is not UTF-8, or a failure to load the name's data (see
 `hegel_timezone_info_in`, which asks a given source).
 */
hegel_result_t hegel_timezone_info(hegel_context_t *ctx,
                                   hegel_string_t name,
                                   hegel_timezone_info_t *out);

/*
 `hegel_timezone_info` for the names of `source`, or of the process's
 default zone source when `source` is NULL: a name is known when the
 source knows it. A name the bundled catalogue has reports the
 catalogue's primary name, link flag, rank and tags; one it lacks
 reports the source's link target, the rank after every catalogued
 name, and the tags of its data (loaded through the source's loader
 when the source has one and not the data) and of its spelling, which
 never makes it legacy.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` when loading the name's
 data fails.
 */
hegel_result_t hegel_timezone_info_in(hegel_context_t *ctx,
                                      const hegel_zone_source_t *source,
                                      hegel_string_t name,
                                      hegel_timezone_info_t *out);

/*
 Create an empty zone source.

 On success writes a caller-owned handle into `*out_source` (release
 with `hegel_zone_source_free`) and returns `HEGEL_OK`. Returns
 `HEGEL_E_INVALID_ARG` for a NULL `out_source`.
 */
hegel_result_t hegel_zone_source_new(hegel_context_t *ctx, hegel_zone_source_t **out_source);

/*
 Get a handle to the bundled time zone database as a zone source, for
 attaching to a spec when the process's default is another source. It
 cannot be changed.

 On success writes a caller-owned handle into `*out_source` (release
 with `hegel_zone_source_free`) and returns `HEGEL_OK`. Returns
 `HEGEL_E_INVALID_ARG` for a NULL `out_source`.
 */
hegel_result_t hegel_zone_source_bundled(hegel_context_t *ctx, hegel_zone_source_t **out_source);

/*
 Free a handle returned by `hegel_zone_source_new` or
 `hegel_zone_source_bundled`. The source lives on while it is the
 process's default or attached to a spec. Safe to call with NULL (a
 no-op that returns `HEGEL_OK`).
 */
hegel_result_t hegel_zone_source_free(hegel_context_t *ctx, hegel_zone_source_t *source);

/*
 Add a zone to a source from a TZif file (RFC 9636, version 2 or later),
 such as one under `/usr/share/zoneinfo`.

 Parameters:
 `name`: The name the zone is drawn and queried by; not empty, without
   NUL bytes and not `Etc/Unknown`.
 `bytes`, `len`: The file's contents. Its 64-bit block and its footer
   (the POSIX TZ string giving the rule after the last transition) are
   read; the version 1 block and leap-second records are skipped.

 Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `source`, or
 `HEGEL_E_INVALID_ARG` for a malformed file, an offset of two days or
 more, a bad name, NULL `bytes` with a nonzero `len`, or the bundled
 source.
 */
hegel_result_t hegel_zone_source_add_tzif(hegel_context_t *ctx,
                                          hegel_zone_source_t *source,
                                          hegel_string_t name,
                                          const uint8_t *bytes,
                                          size_t len);

/*
 Add a zone to a source from its data given as fields.

 Parameters:
 `name`: As for `hegel_zone_source_add_tzif`.
 `data`: The zone's data; see `hegel_zone_data_t`. Read during the call
   only.

 A rule whose daylight type is its standard type (the same offset, flag
 and abbreviation) changes nothing and is read as the standard type
 alone.

 Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `source`, or
 `HEGEL_E_INVALID_ARG` for a NULL `data`, transitions out of order, an
 offset of two days or more, a field out of range, a rule that does not
 have the last transition's type in force at that transition, a string
 that is not UTF-8 or holds a NUL byte, a bad name, or the bundled
 source.
 */
hegel_result_t hegel_zone_source_add_zone(hegel_context_t *ctx,
                                          hegel_zone_source_t *source,
                                          hegel_string_t name,
                                          const hegel_zone_data_t *data);

/*
 Add a zone to a source by probing an offset oracle; see
 `hegel_zone_oracle_t`. The callbacks are called on this thread during
 the call only.

 Parameters:
 `name`: As for `hegel_zone_source_add_tzif`.
 `oracle`: The callbacks and the probe range.

 Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `source`, or
 `HEGEL_E_INVALID_ARG` for a NULL `oracle` or `offset_at`, a probe range
 out of order or outside `[-999999, 999999]`, an unknown `after`, a
 callback that fails (returns a value other than 0) or answers an
 invalid type, a next transition that is not later than the instant
 asked about, more than 100000 transitions (found, or reported by
 `next_transition` whether or not the type changes at them), a bad
 name, or the bundled source.
 */
hegel_result_t hegel_zone_source_add_oracle(hegel_context_t *ctx,
                                            hegel_zone_source_t *source,
                                            hegel_string_t name,
                                            const hegel_zone_oracle_t *oracle);

/*
 Make a name of a source a link to another name of it, whose data then
 applies to both. The target need not have data, or be known, yet.

 Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `source`, or
 `HEGEL_E_INVALID_ARG` for a bad name, a link to itself, or the bundled
 source.
 */
hegel_result_t hegel_zone_source_add_link(hegel_context_t *ctx,
                                          hegel_zone_source_t *source,
                                          hegel_string_t name,
                                          hegel_string_t target);

/*
 Declare names a source knows whose data comes later: from its loader
 the first time a draw or query needs it, or, without a loader, from an
 `hegel_zone_source_add_*` call the frontend makes before drawing a zoned
 datetime in that zone. A name the source already has keeps what it has.

 Without callbacks (the Wasm build), a frontend declares every name,
 draws a name with `hegel_generate_timezone` from a spec using the
 source (which needs no data), adds that zone's data, and then draws the
 datetime in that zone with `hegel_generate_zoned_datetime_for_zone`.
 The two draws record the zone node and then the datetime nodes, the
 sequence `hegel_generate_zoned_datetime` records in one, except that
 each is wrapped in its own span.

 Parameters:
 `names`, `len`: `len` names, each as for `hegel_zone_source_add_tzif`.

 Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `source`, or
 `HEGEL_E_INVALID_ARG` for a bad or NULL name, or the bundled source,
 which leaves the source as it was.
 */
hegel_result_t hegel_zone_source_declare(hegel_context_t *ctx,
                                         hegel_zone_source_t *source,
                                         const hegel_string_t *names,
                                         size_t len);

/*
 Set the loader a zone source asks for the data of a name it lacks
 (see `hegel_zone_loader_t`), or with a NULL `loader` remove it. A
 declared name, and an undeclared one a spec's explicit list or a query
 names, is loaded the first time it is needed; a name the loader adds
 nothing for is known to be unknown from then on.

 Parameters:
 `loader`: The loader, or NULL for none.
 `user_data`: Passed to every call of `loader` and to `release`. The
   source keeps it (and `loader`) past this call, for as long as it
   keeps the loader.
 `release`: NULL, or a callback that frees what `user_data` keeps
   alive. With a non-NULL `loader`, the engine calls `release(user_data)`
   exactly once, when it drops the loader: when a later
   `hegel_zone_source_set_loader` on the source replaces or removes it,
   when the last reference to the source goes away (its handles freed,
   no spec using it, and not the process's default), or before this call
   returns when this call fails. It is never called while a call of
   `loader` is in flight, so it may run later than the event that
   dropped the loader, and on whichever thread finished last: it must be
   safe to call from any thread, and like the loader it must not use a
   `hegel_test_case_t`. A source that is still the process's default
   when the process exits is never released. With a NULL `loader`,
   `user_data` and `release` are ignored.

 Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `source`, or
 `HEGEL_E_INVALID_ARG` for the bundled source.
 */
hegel_result_t hegel_zone_source_set_loader(hegel_context_t *ctx,
                                            hegel_zone_source_t *source,
                                            hegel_zone_loader_t loader,
                                            void *user_data,
                                            hegel_zone_loader_release_t release);

/*
 Record which release of its database a source holds, such as the
 `tzdata` package's `IANA_VERSION`. Failure output does not report it.

 Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `source`, or
 `HEGEL_E_INVALID_ARG` for a string that is not UTF-8 or holds a NUL
 byte, or the bundled source.
 */
hegel_result_t hegel_zone_source_set_version(hegel_context_t *ctx,
                                             hegel_zone_source_t *source,
                                             hegel_string_t version);

/*
 Parameters:
 `out_version`: Receives the release of a zone source's database: for
   the bundled source the bundled release (as `hegel_tzdb_version`), for
   another what `hegel_zone_source_set_version` recorded, or an empty
   string when nothing was. A string valid for the program's lifetime.

 Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `source`, or
 `HEGEL_E_INVALID_ARG` for a NULL `out_version`.
 */
hegel_result_t hegel_zone_source_version(hegel_context_t *ctx,
                                         const hegel_zone_source_t *source,
                                         hegel_string_t *out_version);

/*
 Parameters:
 `out_count`: Receives how many names the source knows: for the bundled
   source every name of the bundled database, links and legacy names
   included; for another every name it was given data for or had
   declared. Read the names with `hegel_zone_source_name`, and what each
   is with `hegel_timezone_info_in`.

 Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `source`, or
 `HEGEL_E_INVALID_ARG` for a NULL `out_count`.
 */
hegel_result_t hegel_zone_source_name_count(hegel_context_t *ctx,
                                            const hegel_zone_source_t *source,
                                            size_t *out_count);

/*
 Parameters:
 `index`: Which of the source's names, from 0 to one less than
   `hegel_zone_source_name_count` reports. The names are in ascending
   byte order, so an index stands for the same name until the source's
   names change.
 `out_name`: Receives the name, as a string valid for the program's
   lifetime.

 Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `source`, or
 `HEGEL_E_INVALID_ARG` for a NULL `out_name` or an `index` past the
 source's last name.
 */
hegel_result_t hegel_zone_source_name(hegel_context_t *ctx,
                                      const hegel_zone_source_t *source,
                                      size_t index,
                                      hegel_string_t *out_name);

/*
 Set the process-wide default zone source: the one a time zone spec
 reads when `hegel_timezone_spec_new` creates it or
 `hegel_timezone_spec_set_source` resets it to NULL, and the one
 `hegel_timezone_resolve`, `hegel_timezone_offset_at`,
 `hegel_timezone_info`, their `_in` forms given a NULL source and
 `hegel_generate_zoned_datetime_for_zone` given a NULL source ask at the
 time of the call. Until a frontend sets one it is the bundled database;
 NULL restores it. A frontend sets its standard library's database once,
 at startup; specs created earlier keep the source they read.

 Returns `HEGEL_OK`.
 */
hegel_result_t hegel_set_default_zone_source(hegel_context_t *ctx,
                                             const hegel_zone_source_t *source);

/*
 Set the message a callback reports through the context libhegel passed
 it (a zone source's loader or oracle), for the error libhegel raises
 when the callback returns a failure code.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for a message that is not
 UTF-8.
 */
hegel_result_t hegel_context_set_error(hegel_context_t *ctx, hegel_string_t message);

/*
 Create a time zone spec allowing every name of the process's default
 zone source, with link names such as `Asia/Calcutta` included, legacy
 names such as `EST5EDT` excluded and `Etc/Unknown` excluded. The spec
 reads which source is the default now, and keeps it whatever
 `hegel_set_default_zone_source` does later; it reads that source's
 names when it is first validated or drawn from.

 On success writes a caller-owned handle into `*out_spec` (release with
 `hegel_timezone_spec_free`) and returns `HEGEL_OK`. Returns
 `HEGEL_E_INVALID_ARG` for a NULL `out_spec`. It cannot otherwise fail:
 it does not read the source's names or call its loader.
 */
hegel_result_t hegel_timezone_spec_new(hegel_context_t *ctx, hegel_timezone_spec_t **out_spec);

/*
 Free a spec previously returned by `hegel_timezone_spec_new`. Safe to
 call with NULL (a no-op that returns `HEGEL_OK`).
 */
hegel_result_t hegel_timezone_spec_free(hegel_context_t *ctx, hegel_timezone_spec_t *spec);

/*
 Restrict the draw to an explicit list of names.

 Parameters:
 `names`, `len`: `len` names, each exactly as the spec's zone source
   spells it (the bundled database as IANA does), or `Etc/Unknown`. The
   link and legacy flags do not apply to an explicit list. Whether the
   source knows each name is checked when the spec is validated or
   first drawn from, not here: a name it lacks is then an argument
   error unless `hegel_timezone_spec_set_opaque` accepted it.

 Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `spec`, or
 `HEGEL_E_INVALID_ARG` for an empty list or a NULL or non-UTF-8 name,
 which leaves the spec as it was.
 */
hegel_result_t hegel_timezone_spec_set_names(hegel_context_t *ctx,
                                             hegel_timezone_spec_t *spec,
                                             const hegel_string_t *names,
                                             size_t len);

/*
 Whether the default set includes link names such as `Asia/Calcutta`
 (on by default).

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_HANDLE` for a NULL `spec`.
 */
hegel_result_t hegel_timezone_spec_set_links(hegel_context_t *ctx,
                                             hegel_timezone_spec_t *spec,
                                             bool links);

/*
 Whether the default set includes legacy names such as `EST5EDT` and
 `US/Eastern` (off by default).

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_HANDLE` for a NULL `spec`.
 */
hegel_result_t hegel_timezone_spec_set_legacy(hegel_context_t *ctx,
                                              hegel_timezone_spec_t *spec,
                                              bool legacy);

/*
 Whether `Etc/Unknown`, the zone with a known instant and an unknown
 offset, is drawn (off by default).

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_HANDLE` for a NULL `spec`.
 */
hegel_result_t hegel_timezone_spec_set_unknown(hegel_context_t *ctx,
                                               hegel_timezone_spec_t *spec,
                                               bool unknown);

/*
 Whether a name in an explicit list that the spec's zone source lacks
 is accepted as an opaque zone (off by default): one the frontend's own
 database knows, drawn like any other name but evaluated like
 `Etc/Unknown`, with its civil time read as UTC and an unknown offset.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_HANDLE` for a NULL `spec`.
 Turning it off while the explicit list holds a name the source lacks
 is reported when the spec is next validated or drawn from.
 */
hegel_result_t hegel_timezone_spec_set_opaque(hegel_context_t *ctx,
                                              hegel_timezone_spec_t *spec,
                                              bool opaque);

/*
 Draw from, and evaluate with the zone data of, a zone source rather
 than the process's default: the names it knows, filtered by the link
 and legacy flags or intersected with an explicit list, with each name's
 data loaded from the source when a zoned datetime is drawn in it.

 Parameters:
 `source`: The source, which the spec keeps alive; NULL for the
   process's default zone source as it is now.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_HANDLE` for a NULL `spec`. The
 source is not read here: a name of the spec's explicit list that it
 lacks, a source whose names leave nothing to draw and a failure to
 load a name's data are reported when the spec is next validated or
 drawn from.
 */
hegel_result_t hegel_timezone_spec_set_source(hegel_context_t *ctx,
                                              hegel_timezone_spec_t *spec,
                                              const hegel_zone_source_t *source);

/*
 Check a time zone spec's settings against each other and against its
 zone source, as the first draw from it would: read the source's names
 (calling its loader for a name whose data it needs to describe) and
 build the set of allowed names. A spec that validates keeps what it
 built until a setter is next called, so draws from it do not read the
 source's names again; one that does not is checked again by the next
 call or draw.

 Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `spec`, or
 `HEGEL_E_INVALID_ARG` when the explicit list holds a name the source
 lacks and opaque names are not accepted, when no name is allowed (the
 source has none that the link and legacy flags admit), or when the
 source's loader fails.
 */
hegel_result_t hegel_timezone_spec_validate(hegel_context_t *ctx,
                                            const hegel_timezone_spec_t *spec);

/*
 Draw a time zone name allowed by `spec`.

 Parameters:
 `spec`: A spec built by `hegel_timezone_spec_new`.
 `out_result`: Receives the name as a libhegel-allocated
   `hegel_owned_string_t`; release with `hegel_owned_string_free`.

 Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`, or `HEGEL_E_INVALID_ARG`
 for a spec `hegel_timezone_spec_validate` rejects, which a spec that
 has not been validated since its last setter reports here.

 Half the draws are uniform over the allowed names and half weighted by
 the zones' feature tags, so that zones with a rare feature are drawn
 at a rate a short run reaches. Shrinks down the rank ladder
 `hegel_timezone_info_in` reports for the spec's source, to `UTC` when
 it is allowed.
 */
hegel_result_t hegel_generate_timezone(hegel_context_t *ctx,
                                       hegel_test_case_t *tc,
                                       const hegel_timezone_spec_t *spec,
                                       hegel_owned_string_t *out_result);

/*
 Create a zoned datetime spec with every option at its default (see
 `hegel_zoned_spec_t`).

 On success writes a caller-owned handle into `*out_spec` (release with
 `hegel_zoned_spec_free`) and returns `HEGEL_OK`. Returns
 `HEGEL_E_INVALID_ARG` for a NULL `out_spec`.
 */
hegel_result_t hegel_zoned_spec_new(hegel_context_t *ctx, hegel_zoned_spec_t **out_spec);

/*
 Free a spec previously returned by `hegel_zoned_spec_new`. Safe to
 call with NULL (a no-op that returns `HEGEL_OK`).
 */
hegel_result_t hegel_zoned_spec_free(hegel_context_t *ctx, hegel_zoned_spec_t *spec);

/*
 Bound the draw on the wall clock of whatever zone is drawn. A spec is
 bounded on the wall clock or on the instant, not both: one given both
 kinds of bounds fails validation, and so does one whose civil bounds
 hold no value at its precision.

 Parameters:
 `min_value` / `max_value`: Inclusive bounds on the civil datetime, as
   for `hegel_generate_datetime`.

 Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `spec`, or
 `HEGEL_E_INVALID_ARG` for invalid or inverted bounds, which leaves the
 spec as it was.
 */
hegel_result_t hegel_zoned_spec_set_civil_bounds(hegel_context_t *ctx,
                                                 hegel_zoned_spec_t *spec,
                                                 hegel_datetime_t min_value,
                                                 hegel_datetime_t max_value);

/*
 Bound the draw on the instant. A spec is bounded on the wall clock or
 on the instant, not both: one given both kinds of bounds fails
 validation.

 Parameters:
 `min_value` / `max_value`: Inclusive bounds on the instant, each with
   `second` in the civil range of years `[-999999, 999999]` and
   `nanosecond` at most 999999999.

 Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `spec`, or
 `HEGEL_E_INVALID_ARG` for invalid or inverted bounds, which leaves the
 spec as it was.

 Whether the bounds hold a value at the spec's precision is checked
 where it can be. At a precision of a second or finer it is the same in
 every zone, since every UTC offset is a whole number of seconds: a
 spec whose bounds hold no instant that is a whole number of units
 (`{0, 1}` to `{0, 999}` at microseconds, say) fails validation. At
 minutes and hours it depends on the drawn zone's offset: a draw whose
 zone has no value rejects the test case, and one for which no allowed
 zone has any fails with `HEGEL_E_INVALID_ARG`.

 The bounds become a wall-clock window in the drawn zone, clamped to
 the civil range; when that window holds no value at the precision, or
 spans at most a day and lies within two days of a transition, the draw
 picks the instant directly from the values in the bounds (the wall
 times at the precision of each stretch of constant offset, the repeat
 the ambiguous policy excludes left out, and the skipped wall times of
 a gap included unless avoided) and reports it. Otherwise a wall time
 whose instant falls outside the bounds (a fold on the wrong side of a
 bound) rejects the test case, which can only happen within one
 transition's width of a bound.
 */
hegel_result_t hegel_zoned_spec_set_instant_bounds(hegel_context_t *ctx,
                                                   hegel_zoned_spec_t *spec,
                                                   hegel_timestamp_t min_value,
                                                   hegel_timestamp_t max_value);

/*
 Set the unit the time part is counted in.

 Parameters:
 `precision`: A `hegel_precision_t` value; the drawn time of day is a
   whole number of these units, and shrinks toward midnight in them.

 Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `spec`, or
 `HEGEL_E_INVALID_ARG` for an unknown precision. A precision at which
 the spec's civil bounds hold no value fails validation, and so does a
 precision of a second or finer at which its instant bounds hold none;
 see `hegel_zoned_spec_set_instant_bounds`.
 */
hegel_result_t hegel_zoned_spec_set_precision(hegel_context_t *ctx,
                                              hegel_zoned_spec_t *spec,
                                              uint32_t precision);

/*
 Set what the draw does with a wall time the clocks skipped.

 Parameters:
 `imaginary`: A `hegel_imaginary_t` value. Under
   `HEGEL_IMAGINARY_ALLOW` (the default) such a time is reported with
   kind `HEGEL_TIMEZONE_KIND_GAP`, both offsets and the instant it
   resolves to with the pre-transition offset; under
   `HEGEL_IMAGINARY_AVOID` the draw redraws such a time while generating,
   and a replayed or shrunk value that lands in a gap (or one on a day
   the clocks skipped entirely) is moved to the first wall time after
   the gap, or when that lies past the bounds to the last wall time
   before it, as a transform of the drawn value; when neither lies
   within the bounds, which then lie within the gap, the zone has no
   value in the bounds (see `hegel_generate_zoned_datetime`).

 Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `spec`, or
 `HEGEL_E_INVALID_ARG` for an unknown policy.
 */
hegel_result_t hegel_zoned_spec_set_imaginary(hegel_context_t *ctx,
                                              hegel_zoned_spec_t *spec,
                                              uint32_t imaginary);

/*
 Set which instant the draw means by a wall time the clocks repeated.

 Parameters:
 `ambiguous`: A `hegel_ambiguous_t` value. Under `HEGEL_AMBIGUOUS_BOTH`
   (the default) a fold is drawn, shrinking to the earlier instant;
   under `HEGEL_AMBIGUOUS_EARLIER` or `HEGEL_AMBIGUOUS_LATER` that
   instant is meant and no fold is drawn.

 Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `spec`, or
 `HEGEL_E_INVALID_ARG` for an unknown policy.
 */
hegel_result_t hegel_zoned_spec_set_ambiguous(hegel_context_t *ctx,
                                              hegel_zoned_spec_t *spec,
                                              uint32_t ambiguous);

/*
 Check a zoned datetime spec's settings against each other, as every
 draw from it does.

 Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `spec`, or
 `HEGEL_E_INVALID_ARG` when the spec was given both civil bounds and
 instant bounds, when its civil bounds hold no value at its precision,
 or when its instant bounds hold none at a precision of a second or
 finer. Instant bounds at a precision of minutes or hours are not
 checked here, since whether they hold a value depends on the zone
 drawn; see `hegel_zoned_spec_set_instant_bounds`.
 */
hegel_result_t hegel_zoned_spec_validate(hegel_context_t *ctx, const hegel_zoned_spec_t *spec);

/*
 Draw a zoned datetime in a zone allowed by `tz_spec` within
 `zoned_spec`'s bounds.

 Parameters:
 `tz_spec`: A spec built by `hegel_timezone_spec_new`.
 `zoned_spec`: A spec built by `hegel_zoned_spec_new`.
 `out_value`: Receives the value; see `hegel_zoned_datetime_t`.
 `out_zone`: Receives the zone name as a libhegel-allocated
   `hegel_owned_string_t`; release with `hegel_owned_string_free`.

 Returns:
 - `HEGEL_OK` with the value written.
 - `HEGEL_E_STOP_TEST` as any draw does.
 - `HEGEL_E_ASSUME`, rejecting the test case, when the drawn zone has
   no value in the bounds but another allowed zone does (instant
   bounds holding no wall time of that zone at a precision of minutes
   or hours, civil bounds whose instants in that zone all lie outside
   the range of `hegel_timestamp_t`, or under `HEGEL_IMAGINARY_AVOID`
   bounds that lie within a gap of that zone), or when the drawn wall
   time's instant falls outside instant bounds (a fold on the wrong
   side of a bound). As after any `HEGEL_E_ASSUME`, the frontend
   abandons the test case.
 - `HEGEL_E_INVALID_ARG` for a spec `hegel_timezone_spec_validate` or
   `hegel_zoned_spec_validate` rejects, for bounds in which no allowed
   zone has a value, for a drawn name the source declared but has no
   data for and no loader to ask, and for a loader that fails or
   supplies no data for a declared name.
 - `HEGEL_E_INVALID_HANDLE` for a NULL spec.

 The draw is a zone, then a wall-clock time within the bounds in that
 zone, then the fold when the wall time is ambiguous. One draw in
 twenty on average targets a transition of the zone or one of the
 instants every zone targets (the Unix epoch, 2000-01-01, the 32-bit
 boundaries, the leap-second boundaries and jiff's extremes), drawing
 within a second, an hour or a day of it, which is how gap times, both
 folds and the exact boundary instants are reached. A frontend builds
 its native value from `civil`, the zone name and `fold`, or for a gap
 from `timestamp`, rather than from the offsets, so that a newer
 database on its side changes what a value means but never makes it
 invalid. Shrinks down the zone ladder, then toward 2000-01-01T00:00
 within the bounds, preferring a unique wall time to a repeated one.
 */
hegel_result_t hegel_generate_zoned_datetime(hegel_context_t *ctx,
                                             hegel_test_case_t *tc,
                                             const hegel_timezone_spec_t *tz_spec,
                                             const hegel_zoned_spec_t *zoned_spec,
                                             hegel_zoned_datetime_t *out_value,
                                             hegel_owned_string_t *out_zone);

/*
 Draw a zoned datetime within `zoned_spec`'s bounds in a zone the
 caller names, for a frontend that chose the zone some other way (from
 a generator of its own, say): the draw `hegel_generate_zoned_datetime`
 makes once it has drawn its zone. It records the choices that draw
 records after the zone (the wall-clock time and, when the wall time is
 ambiguous, the fold) and no choice for the zone, so the caller's own
 draw of the name is what replays and shrinks it.

 Parameters:
 `source`: The zone source `name` is resolved against, or NULL for the
   process's default zone source as it is at this call.
 `name`: A name the source knows, exactly as it spells it, or
   `Etc/Unknown`, in which the civil time is read as UTC with an
   unknown offset. The name's data is loaded through the source's
   loader if the source does not have it yet.
 `zoned_spec`: A spec built by `hegel_zoned_spec_new`.
 `out_value`: Receives the value; see `hegel_zoned_datetime_t`. The
   zone is `name`.

 Returns:
 - `HEGEL_OK` with the value written.
 - `HEGEL_E_STOP_TEST` as any draw does.
 - `HEGEL_E_ASSUME`, rejecting the test case, when the zone has no
   value in the bounds (instant bounds holding no wall time of the
   zone at a precision of minutes or hours, civil bounds whose
   instants in the zone all lie outside the range of
   `hegel_timestamp_t`, or under `HEGEL_IMAGINARY_AVOID` bounds that
   lie within a gap of the zone), or when the drawn wall time's
   instant falls outside instant bounds. It is never an argument error
   for this zone to have no value where another might, since the
   engine cannot see what other zones the caller might have named.
 - `HEGEL_E_INVALID_ARG` for a name the source does not know (the
   message names it; it is never drawn as an opaque zone), a name that
   is not UTF-8, a spec `hegel_zoned_spec_validate` rejects, a NULL
   `out_value`, a name the source declared but has no data for and no
   loader to ask, and a loader that fails or supplies no data.
 - `HEGEL_E_INVALID_HANDLE` for a NULL `zoned_spec`.

 Targets and shrinks as `hegel_generate_zoned_datetime` does within one
 zone.
 */
hegel_result_t hegel_generate_zoned_datetime_for_zone(hegel_context_t *ctx,
                                                      hegel_test_case_t *tc,
                                                      const hegel_zone_source_t *source,
                                                      hegel_string_t name,
                                                      const hegel_zoned_spec_t *zoned_spec,
                                                      hegel_zoned_datetime_t *out_value);

/*
 Draw an instant in `[min_value, max_value]`.

 Parameters:
 `min_value` / `max_value`: Inclusive bounds, each with `second` in the
   civil range of years `[-999999, 999999]` and `nanosecond` at most
   999999999.
 `precision`: A `hegel_precision_t` value; the drawn instant is a whole
   number of these units since the epoch.

 Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`, or `HEGEL_E_INVALID_ARG`
 for invalid or inverted bounds, an unknown precision or bounds holding
 no value at it.

 Shrinks toward 2000-01-01T00:00:00Z, or the nearest bound when that is
 out of range. One draw in twenty on average targets an interesting
 instant in the bounds: a bound, the Unix epoch and its neighbours,
 2000-01-01, the 32-bit and 64-bit second and nanosecond boundaries,
 the leap-second boundaries, the leap days of the century rules, jiff's
 extremes or a transition of any bundled time zone.
 */
hegel_result_t hegel_generate_timestamp(hegel_context_t *ctx,
                                        hegel_test_case_t *tc,
                                        hegel_timestamp_t min_value,
                                        hegel_timestamp_t max_value,
                                        uint32_t precision,
                                        hegel_timestamp_t *out_value);

/*
 Check the arguments of a `hegel_generate_timestamp` call without
 drawing; see `hegel_validate_date`.

 Parameters:
 `min_value` / `max_value` / `precision`: As for
   `hegel_generate_timestamp`.

 Returns `HEGEL_OK` when `hegel_generate_timestamp` accepts these
 arguments, and otherwise `HEGEL_E_INVALID_ARG` with the message that
 draw would report: for a bound outside the civil range or with an
 invalid nanosecond, for inverted bounds, for an unknown precision
 (reported under this function's name) and for bounds holding no value
 at the precision.
 */
hegel_result_t hegel_validate_timestamp(hegel_context_t *ctx,
                                        hegel_timestamp_t min_value,
                                        hegel_timestamp_t max_value,
                                        uint32_t precision);

/*
 Draw a UTC offset in `[min_seconds, max_seconds]`.

 Parameters:
 `min_seconds` / `max_seconds`: Inclusive bounds in seconds east of
   UT, each within ±93599 (25:59:59).
 `granularity`: A `hegel_offset_granularity_t` value; the drawn offset
   is a whole number of hours, quarter-hours, minutes or seconds.
 `allow_unknown`: Whether the draw may yield the unknown offset (RFC
   3339's `-00:00`), reported with `known` false and `seconds` 0.

 Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`, or `HEGEL_E_INVALID_ARG`
 for out-of-range or inverted bounds, an unknown granularity or bounds
 holding no offset at it.

 Shrinks to a known offset, then toward 0 or the nearest bound. One
 draw in twenty on average targets an offset any bundled time zone has
 ever used, or one of the limits ±01:00, ±18:00, ±23:59:59, ±25:59:59
 and ±00:00:01, when it lies in the bounds at the granularity.
 */
hegel_result_t hegel_generate_offset(hegel_context_t *ctx,
                                     hegel_test_case_t *tc,
                                     int32_t min_seconds,
                                     int32_t max_seconds,
                                     uint32_t granularity,
                                     bool allow_unknown,
                                     hegel_offset_t *out_value);

/*
 Check the arguments of a `hegel_generate_offset` call without
 drawing; see `hegel_validate_date`.

 Parameters:
 `min_seconds` / `max_seconds` / `granularity` / `allow_unknown`: As
   for `hegel_generate_offset`. `allow_unknown` has no invalid value
   and is taken so that the two calls take the same arguments.

 Returns `HEGEL_OK` when `hegel_generate_offset` accepts these
 arguments, and otherwise `HEGEL_E_INVALID_ARG` with the message that
 draw would report: for a bound outside ±93599, for inverted bounds,
 for an unknown granularity (reported under this function's name) and
 for bounds holding no offset at the granularity.
 */
hegel_result_t hegel_validate_offset(hegel_context_t *ctx,
                                     int32_t min_seconds,
                                     int32_t max_seconds,
                                     uint32_t granularity,
                                     bool allow_unknown);

/*
 Draw a duration in `[min_value, max_value]`.

 Parameters:
 `min_value` / `max_value`: Inclusive bounds, each a valid
   `hegel_duration_t`.
 `precision`: A `hegel_precision_t` value; the drawn duration is a
   whole number of these units.

 Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`, or `HEGEL_E_INVALID_ARG`
 for invalid or inverted bounds, an unknown precision or bounds holding
 no value at it.

 Shrinks toward zero, or the nearest bound when that is out of range.
 One draw in twenty on average targets a bound or a duration of one
 unit, second, minute, hour, 23, 24, 25 or 36 hours, week or year, or
 the i32 seconds or i64 nanoseconds limit, of either sign, when it lies
 in the bounds at the precision.
 */
hegel_result_t hegel_generate_duration(hegel_context_t *ctx,
                                       hegel_test_case_t *tc,
                                       hegel_duration_t min_value,
                                       hegel_duration_t max_value,
                                       uint32_t precision,
                                       hegel_duration_t *out_value);

/*
 Check the arguments of a `hegel_generate_duration` call without
 drawing; see `hegel_validate_date`.

 Parameters:
 `min_value` / `max_value` / `precision`: As for
   `hegel_generate_duration`.

 Returns `HEGEL_OK` when `hegel_generate_duration` accepts these
 arguments, and otherwise `HEGEL_E_INVALID_ARG` with the message that
 draw would report: for a bound that is not a valid duration, for
 inverted bounds, for an unknown precision (reported under this
 function's name) and for bounds holding no value at the precision.
 */
hegel_result_t hegel_validate_duration(hegel_context_t *ctx,
                                       hegel_duration_t min_value,
                                       hegel_duration_t max_value,
                                       uint32_t precision);

/*
 Create a span spec with no unit enabled and the uniform sign policy.

 On success writes a caller-owned handle into `*out_spec` (release with
 `hegel_span_spec_free`) and returns `HEGEL_OK`. Returns
 `HEGEL_E_INVALID_ARG` for a NULL `out_spec`.
 */
hegel_result_t hegel_span_spec_new(hegel_context_t *ctx, hegel_span_spec_t **out_spec);

/*
 Free a spec previously returned by `hegel_span_spec_new`. Safe to call
 with NULL (a no-op that returns `HEGEL_OK`).
 */
hegel_result_t hegel_span_spec_free(hegel_context_t *ctx, hegel_span_spec_t *spec);

/*
 Enable `unit` with the inclusive bounds `[min_value, max_value]` on
 its signed value.

 Parameters:
 `unit`: A `hegel_span_unit_t` value.
 `min_value` / `max_value`: Inclusive bounds on the unit's value. Under
   the uniform sign policy a negative span draws each unit's magnitude
   within `[max(-max_value, 0), -min_value]` and a non-negative one
   within `[max(min_value, 0), max_value]`.

 Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `spec`, or
 `HEGEL_E_INVALID_ARG` for an unknown unit or inverted bounds, which
 leaves the spec as it was. Whether the sign policy admits the bounds
 (a negative `min_value` under the nonnegative policy, bounds that
 leave the uniform policy no common sign) is checked at validation,
 since the policy may be set afterwards.
 */
hegel_result_t hegel_span_spec_set_unit_bounds(hegel_context_t *ctx,
                                               hegel_span_spec_t *spec,
                                               uint32_t unit,
                                               int64_t min_value,
                                               int64_t max_value);

/*
 Set how the signs of the units are drawn.

 Parameters:
 `sign`: A `hegel_span_sign_t` value. Under `HEGEL_SPAN_SIGN_UNIFORM`
   (the default) every unit has the one drawn sign, as a jiff `Span` or
   Temporal `Duration` does; under `HEGEL_SPAN_SIGN_MIXED` each unit is
   signed on its own, as a java `Period` is; under
   `HEGEL_SPAN_SIGN_NONNEGATIVE` only magnitudes are drawn and every
   enabled unit's `min_value` must be at least 0.

 Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `spec`, or
 `HEGEL_E_INVALID_ARG` for an unknown policy. Whether the enabled
 units' bounds admit the policy is checked at validation.
 */
hegel_result_t hegel_span_spec_set_sign(hegel_context_t *ctx,
                                        hegel_span_spec_t *spec,
                                        uint32_t sign);

/*
 Check a span spec's settings against each other, as every draw from
 it does.

 Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `spec`, or
 `HEGEL_E_INVALID_ARG` when no unit is enabled, when a unit's
 `min_value` is negative under the nonnegative sign policy, or when the
 units' bounds leave the uniform policy no sign every unit admits.
 */
hegel_result_t hegel_span_spec_validate(hegel_context_t *ctx, const hegel_span_spec_t *spec);

/*
 Draw a calendar span within `spec`'s bounds.

 Parameters:
 `spec`: A spec built by `hegel_span_spec_new` with at least one unit
   enabled.

 Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`, or `HEGEL_E_INVALID_ARG`
 for a spec `hegel_span_spec_validate` rejects.

 The draw is the sign, when the policy is uniform and a span of either
 sign other than zero lies in the bounds, then one value per enabled
 unit, largest unit first.
 Shrinks to the zero span, or the nearest value to it in each unit's
 bounds.
 */
hegel_result_t hegel_generate_span(hegel_context_t *ctx,
                                   hegel_test_case_t *tc,
                                   const hegel_span_spec_t *spec,
                                   hegel_span_t *out_value);

/*
 The canonical text of a date: `YYYY-MM-DD`, the year four digits from
 0 to 9999 and otherwise a sign and at least six digits (ISO 8601's
 expanded year). `{2024, 3, 10}` is `2024-03-10`, `{10000, 1, 1}` is
 `+010000-01-01` and `{-1, 12, 31}` is `-000001-12-31`.

 This and the other `hegel_format_*` functions give the text every
 frontend prints its own temporal value types as, so that a value reads
 the same in every language. They never fail on a value: a field
 outside its documented range is printed as it stands.

 Parameters:
 `out`: Receives the text as a libhegel-allocated
   `hegel_owned_string_t`; release with `hegel_owned_string_free`.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for a NULL `out`.
 */
hegel_result_t hegel_format_date(hegel_context_t *ctx,
                                 hegel_date_t value,
                                 hegel_owned_string_t *out);

/*
 The canonical text of a time of day: `HH:MM:SS`, followed when the
 nanosecond is not zero by `.` and its nine digits without trailing
 zeros. `{2, 30, 0, 0}` is `02:30:00` and `{2, 30, 0, 500000000}` is
 `02:30:00.5`.

 Parameters and return codes are as for `hegel_format_date`.
 */
hegel_result_t hegel_format_time(hegel_context_t *ctx,
                                 hegel_time_t value,
                                 hegel_owned_string_t *out);

/*
 The canonical text of a naive datetime: the date as
 `hegel_format_date` gives it, `T`, and the time as `hegel_format_time`
 gives it, such as `2024-03-10T02:30:00`.

 Parameters and return codes are as for `hegel_format_date`.
 */
hegel_result_t hegel_format_datetime(hegel_context_t *ctx,
                                     hegel_datetime_t value,
                                     hegel_owned_string_t *out);

/*
 The canonical text of an instant: its UTC datetime as
 `hegel_format_datetime` gives it, and `Z`. `{946684800, 0}` is
 `2000-01-01T00:00:00Z` and `{-2, 500000000}` (-1.5 s) is
 `1969-12-31T23:59:58.5Z`. Any `second` is printed, with a year of as
 many digits as it needs.

 Parameters and return codes are as for `hegel_format_date`.
 */
hegel_result_t hegel_format_timestamp(hegel_context_t *ctx,
                                      hegel_timestamp_t value,
                                      hegel_owned_string_t *out);

/*
 The canonical text of a UTC offset: `+HH:MM` or `-HH:MM`, followed by
 `:SS` when the seconds are not zero, and `-00:00` (RFC 3339's unknown
 offset) when `known` is false. `{19800, true}` is `+05:30`,
 `{-2670, true}` is `-00:44:30`, `{0, true}` is `+00:00` and
 `{0, false}` is `-00:00`.

 Parameters and return codes are as for `hegel_format_date`.
 */
hegel_result_t hegel_format_offset(hegel_context_t *ctx,
                                   hegel_offset_t value,
                                   hegel_owned_string_t *out);

/*
 The canonical text of a duration: ISO 8601's `PT` form in hours,
 minutes and seconds, each present when it is not zero, the seconds
 carrying the fraction without trailing zeros, with a leading `-` when
 the duration is negative and `PT0S` for zero. `{5405, 500000000}` is
 `PT1H30M5.5S`, `{0, -500000000}` is `-PT0.5S` and `{86400, 0}` is
 `PT24H`: there is no day unit, since a duration is an exact number of
 seconds.

 Parameters and return codes are as for `hegel_format_date`.
 */
hegel_result_t hegel_format_duration(hegel_context_t *ctx,
                                     hegel_duration_t value,
                                     hegel_owned_string_t *out);

/*
 The canonical text of a calendar span: its units that are not zero,
 largest first, each the count and the unit's suffix (`y`, `mo`, `w`,
 `d`, `h`, `m`, `s`, `ms`, `µs`, `ns`), separated by single spaces, and
 `0s` for the zero span. The text is UTF-8: the microsecond suffix is
 U+00B5 MICRO SIGN and `s`.

 The signs are written so that two different spans never print the
 same. A span with no negative unit has none: `1y 2mo 3d`. A span with
 no positive unit has one leading `-` that applies to every unit:
 `-3d 4h` is -3 days and -4 hours. A span with units of both signs
 writes a `+` or `-` on every unit: `-3d +4h` is -3 days and +4 hours,
 and `+1y -2mo` is 1 year and -2 months.

 Parameters:
 `value`: The span, read during the call only.
 `out`: As for `hegel_format_date`.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for a NULL `value` or
 `out`.
 */
hegel_result_t hegel_format_span(hegel_context_t *ctx,
                                 const hegel_span_t *value,
                                 hegel_owned_string_t *out);

/*
 The canonical text of a zoned datetime, in the form of RFC 9557: the
 civil datetime as `hegel_format_datetime` gives it; the offset as
 `hegel_format_offset` gives it, except that in the zone `Etc/Unknown`
 it is `Z`; the zone name in brackets; and, for a wall time the clocks
 skipped, `[gap]`, or for one they repeated `[fold=0]` (the earlier
 instant) or `[fold=1]` (the later). For example
 `2024-03-10T01:30:00-05:00[America/New_York]`,
 `2024-03-10T02:30:00-04:00[America/New_York][gap]`,
 `2024-11-03T01:30:00-05:00[America/New_York][fold=1]`,
 `2000-01-01T00:00:00Z[Etc/Unknown]` and, for an opaque zone, whose
 offset is not known, `2000-01-01T00:00:00-00:00[Mars/Base]`.

 Parameters:
 `value`: The value, read during the call only. Its `civil`,
   `offset_seconds`, `offset_known`, `fold` and `kind` are what is
   printed.
 `zone`: The zone name, as the draw reported it or was given it.
 `out`: As for `hegel_format_date`.

 Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for a NULL `value` or
 `out`, a `zone` that is not UTF-8, or a `kind` that is not a
 `hegel_timezone_kind_t`.
 */
hegel_result_t hegel_format_zoned_datetime(hegel_context_t *ctx,
                                           const hegel_zoned_datetime_t *value,
                                           hegel_string_t zone,
                                           hegel_owned_string_t *out);

#ifdef __cplusplus
}  // extern "C"
#endif  // __cplusplus

#endif  /* HEGEL_H */
