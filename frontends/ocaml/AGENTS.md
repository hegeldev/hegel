# OCaml frontend

Hegel for OCaml: the `hegel`, `ppx_hegel_compat`, `ppx_hegel_generator` and
`ppx_hegel_test` opam packages. The client drives libhegel, the engine in
`../../libhegel`, in-process through its C ABI (`../../libhegel/include/hegel.h`)
via ctypes: there is no subprocess and no wire protocol. Repo-wide conventions
are in the root `AGENTS.md`.

## Commands

```bash
just ocaml::setup            # opam install the dependencies into the current switch (once)
just ocaml::build-libhegel   # cargo-build the engine into the workspace's target/
just ocaml::check-test       # the suite with bisect_ppx against the in-tree engine (fails if < 100%)
just ocaml::check-lint       # dune build @fmt + the generated *.opam files are current + opam lint
just ocaml::format           # dune fmt
just ocaml::check-docs       # odoc, warnings fatal
just ocaml::check            # lint + docs + test — what CI runs, less the compat/smoke/OxCaml jobs
```

- The test recipes build libhegel first (incremental, so cheap once built)
  and export `HEGEL_LIBHEGEL_PATH` pointing at `target/release/libhegel_c.<ext>`
  under the workspace's `target/` (or `CARGO_TARGET_DIR`); an already-set
  `HEGEL_LIBHEGEL_PATH` wins. `scripts/libhegel-path.sh` is the one place
  that knows where the build is. Plain `dune runtest` works too after
  `just ocaml::build-libhegel`: the loader walks up from the working
  directory to the checkout's `target/` (see Native backend).
- `just ocaml::check-test-no-coverage` is the suite without bisect_ppx, for
  switches without the dev-setup dependencies (CI's `compat` and `oxcaml`
  jobs); `HEGEL_SKIP_JANE_TESTS=1` skips the `hegel.jane` suites where the
  `core`/`async` depopts are not installed, `HEGEL_SKIP_EXPECT_TESTS=1` the
  ppx_expect suite, and `HEGEL_CONCURRENT_TESTS=1` opts into the OxCaml
  concurrent suites.

## Tooling

- **OCaml**: 5.2.1 in CI's main jobs; 5.1.1 and 5.5.0 in the `compat` job; the `5.2.0+ox` OxCaml compiler in the `oxcaml` job
- **Build system**: Dune (>= 3.18)
- **Test framework**: Alcotest
- **Code coverage**: bisect_ppx 2.8.3 (enforced at 100% via scripts/check-coverage.py)
- **Formatter**: OCamlFormat 0.29.0 (version pinned in .ocamlformat)
- **Documentation**: odoc
- **Package manager**: opam
- **PPX derivation**: ppxlib (for `[@@deriving hegel_generator]`)

## Releases

- **Every PR that changes what ships needs a release file here**, as
  `RELEASE/<slug>.md` named after the change: any change to `lib/`, `ppx/`,
  `template/` or `dune-project`. See the root
  `CONTRIBUTING.md` for the format and the semver rules (on 0.x, breaking
  changes are `minor`, everything else `patch`). CI checks this
  (`.github/scripts/release.py check`). Unlike the other components this
  frontend does not release on merge: every release is a pull request to
  opam-repository that a maintainer there reviews, so the release files stay
  in `RELEASE/` on main and `.github/workflows/weekly-release.yml` folds them
  into one release each Monday (or when run by hand: Actions -> "weekly
  release" -> Run workflow). Its `release` job bumps `(version ...)` in
  `dune-project` and the generated `*.opam` files, moves every pending entry
  into `CHANGELOG.md` and tags `frontends/ocaml/<version>`.
  `Hegel.version` is generated from the dune-project version
  (`lib/dune`'s `hegel_version.ml` rule), never edited. Never edit
  `CHANGELOG.md` by hand.
- The `archive` job of that workflow then builds the opam
  source tarball from the tag — the `frontends/ocaml` subtree plus a
  `prebuilt/` directory holding the Linux amd64/arm64 and macOS arm64
  libhegel libraries of the engine version in `libhegel/Cargo.toml`
  (downloaded from that libhegel GitHub release and sha256-verified) and
  `.github/ocaml/prebuilt.dune`, whose rules install the host's library into
  the `libhegel` dune-site — creates a GitHub release on the
  `frontends/ocaml/<version>` tag and attaches the tarball there, and
  `docs` pushes the odoc output to hegel.dev/ocaml. `opam-publish` then runs
  `opam publish` with that tarball, which opens the opam-repository pull
  request. Running the workflow by hand with the tag of an existing release
  only does that last step.
- A libhegel release does not re-release this frontend. It writes
  `RELEASE/libhegel.md` (an engine-bump entry, overwritten by each libhegel
  release), so the next weekly release ships and names the new engine. There is no
  engine version pin in this frontend: the engine it ships is whatever
  `libhegel/Cargo.toml` says at the tag.

## Project Structure

```
lib/                         # Library source
  dune                       # Library build config (bisect_ppx instrumented)
  hegel.ml / hegel.mli.in    # Main module — re-exports the public API
                             #   (the constructors via Generators.Public).
                             #   (.in files are cppo-preprocessed by dune rules
                             #   — `#ifdef OXCAML` compiler compat — into the
                             #   .ml/.mli the library builds from. Most .mli and
                             #   several .ml are .in now: see OxCaml portability)
  compat/                    # Compiler-specific data structures selected by Dune
    locked.mli.in            # Locked: mutex-guarded shared data. dune `select`
    locked.mutex.ml          #   picks locked.capsule.ml (capsule0, OxCaml) or
    locked.capsule.ml        #   locked.mutex.ml (Mutex + value). Core-free.
                             #   locked.capsule.ml is OxCaml syntax and listed in
                             #   .ocamlformat-ignore
    immutable_array.*.ml     # Array on upstream OCaml, Iarray on OxCaml
  ffi/                       # bindings to native libhegel (NOT instrumented)
    ffi.ml.in                # dlopen + 1:1 C-ABI wrappers; settings/run/test_case
                             #   handles; typed draws + string-generator handles;
                             #   events; the pretty-printer document (printer_*,
                             #   test_case_printer, note); the temporal draws,
                             #   formatters, spec handles (one OCaml type per
                             #   C handle kind), zone sources and zone queries,
                             #   which only convert between the C structs and
                             #   temporal_types (narrow fields wrap; enums and
                             #   masks stay ints): the logic is in
                             #   generators_temporal. A zone loader is rooted
                             #   in a table until the engine's release hook
                             #   drops it. free_when_unreachable queues a
                             #   free from a finaliser and free_unreachable
                             #   runs the queue (see Caller-owned handles)
    temporal_types.ml        # records mirroring the C temporal structs field
                             #   for field, one submodule each; Hegel.Temporal
                             #   re-exports the value types among them
    hegel_stubs.c            # direct C stubs for the per-draw and per-test-case
                             #   calls, through dlsym'd function pointers
    loader.ml                # locate libhegel at runtime (env > site > the
                             #   checkout's in-tree target/ build (libhegel_c.<ext>))
  runner/                    # Test execution and configuration
    cli.ml / cli.mli         # Hegel.main: cmdliner flags (--profile applied
                             #   first, through set_default_profile, before the
                             #   caller's settings thunk runs), single_test_case
                             #   (test_cases = 1, Too_slow + Test_cases_too_large
                             #   suppressed, which lifts the choice limit), and
                             #   main (Cmd.eval ~catch:false, then exit).
                             #   Doc-hidden re-export Hegel.Cli for tests
    settings.ml/.mli.in      # Hegel.Settings: the settings record (type t), its
                             #   verbosity/database/phase/health_check/backend enums,
                             #   default ()/from_profile/create materialized from
                             #   the engine's settings profiles (to_ffi/of_ffi)
    internal.ml.in           # Test runner + run lifecycle + typed-draw wrappers on
                             #   top of Hegel_ffi.Ffi; note/print_line/render_sexp
                             #   (engine-side output, see Pretty printing); events
                             #   (cppo → internal.ml)
    antithesis.ml / .mli     # Hegel.Antithesis: setup_complete (the ctypes
                             #   binding releases the runtime lock) and
                             #   with_faults_paused, over Internal's
                             #   with_faults_paused, which pausing invariants
                             #   also use
    io.ml / io.mli           # Hegel.Io + Hegel.Make: the functor over how a body
                             #   returning ['a t] is waited on (run_loop hands the
                             #   engine loop a [wait]). Make's run_hegel_test and
                             #   sequential Stateful wrap each body with [wait] and
                             #   call the existing runners; Hegel itself does not
                             #   use it. Private module, re-exported from hegel.ml
  generators/                # Generators and derivation support
    generators.ml.in              # Re-export shim: include the generators_* modules,
                                  #   plus module Temporal = Generators_temporal
                                  #   (cppo → generators.ml; generators.mli.in likewise)
    generators_core.ml.in         # generator type; draw/draw_silent, map/flat_map/filter,
                                  #   composite, span labels — the discriminated union
    generators_primitives.ml.in   # integers, booleans, floats, text, binary, just, formats
    generators_collections.ml.in  # lists, assoc_lists, hash_tables (+ the table-agnostic
                                  #   make_hash_tables), and the collection protocol
    generators_combinators.ml.in  # sampled_from, one_of, tuples2/3/4
    generators_functions.ml.in    # functions/functions2/functions3: memoized
                                  #   function generators (Claessen's show/shrink,
                                  #   but no trie — the engine shrinks results)
    generators_temporal.ml.in     # Hegel.Temporal: dates/times/datetimes/instants/
                                  #   offsets/zones/zoned_datetimes/durations/spans,
                                  #   a module per value type (text from the
                                  #   engine's hegel_format_*), the marshalling to
                                  #   and from Ffi (saturation, enum codes, tag
                                  #   masks, zone data, callback guards),
                                  #   Zone_source, the process default source and the
                                  #   resolve/offset_at/info queries (cppo → .ml)
    derive.ml                     # Hegel.Derive: scope-resolved names derived code
                                  #   refers to (hegel_generator_int/…/char/list/
                                  #   option + the Sexplib0 sexp_of_* converters)
  stateful/                  # State machines and their worker pools
    stateful.ml.in           # Stateful testing: Pool (shared by both machine kinds),
                             #   Rule (sequential, plain mutating step), Concurrent_rule
                             #   (?groups, portable step taking the worker's ctx),
                             #   Invariant, State_machine + run tc (module M) ~init,
                             #   Concurrent_state_machine (type ctx) +
                             #   run_concurrent ~concurrency ?min/max_concurrency.
                             #   Both runners share run_machine (engine machine,
                             #   initial/final checks, free) and run_rules (one
                             #   worker's rules for a round); the sequential one runs
                             #   inline on tc inside a span, the concurrent one clones
                             #   per worker through Concurrency.spawn_join_n and
                             #   reraise_worker_failure. Spawns nothing itself (see
                             #   Concurrent stateful testing). The doc-hidden
                             #   run_internal/run_concurrent_internal take the lists
                             #   directly and are what the PPX-generated run calls.
                             #   Rule and invariant bodies run on indent-2 block handles
    concurrency.ml.in/.mli.in # Hegel.Concurrency: the capability record
                              #   (spawn_join_n), threads (the default) and, upstream
                              #   only (#ifndef OXCAML), the pooled domains
    concurrency_internal.*.in # Thread and domain pool implementation
  observability/             # Observation records and callbacks
    observability.ml/.mli.in      # Public types and observer registration
    observability_internal.ml.in  # Per-case data collection and decoding
  jane/                      # Optional hegel.jane sublibrary ((optional) in dune).
    hegel_jane.ml/.mli.in    #   Core.Hashtbl hash_tables + pool helpers
    test/                    #   (.mli.in: cppo, the OxCaml portable default)
                             #   instrumented + coverage-gated like lib/ (its own
                             #   test/ dir, gated behind HEGEL_SKIP_JANE_TESTS in
                             #   check-tests-no-coverage since it needs the core
                             #   opam depopt — see justfile)
    async/                   # Optional hegel.jane.async sublibrary (async depopt):
      hegel_jane_async       #   Async_io (run_loop captures the execution context,
        .ml.in/.mli.in, test/#   In_thread.run's the engine loop, and blocks each body
                             #   on the scheduler with the Jane Street bridge's
                             #   block_on + Monitor.extract_exn), Sequential =
                             #   Hegel.Make (Async_io), and Stateful. Under
                             #   #ifdef CONCURRENT, Stateful also has the Async
                             #   concurrent API (Concurrent_rule, run_concurrent,
                             #   Concurrent_pool). Each .in is run through cppo
                             #   with and without -D CONCURRENT; a select on
                             #   concurrent.in_async + await.in_async picks the
                             #   variant and links them only when installed.
                             #   Builds on both compilers; instrumented +
                             #   coverage-gated; the sequential suite is skipped
                             #   with HEGEL_SKIP_JANE_TESTS, the concurrent one
                             #   (OxCaml) needs HEGEL_CONCURRENT_TESTS=1
    concurrent/              # Optional hegel.jane.concurrent sublibrary (OxCaml
      hegel_jane_concurrent  #   only: depends on Jane Street's concurrent; a
        .ml/.mli, test/      #   sibling of hegel.jane, which must keep building
                             #   upstream). of_concurrent wraps a local Concurrent.t
                             #   as a local Hegel.Concurrency.t; the caller opens the
                             #   scope (Concurrent_in_thread.with_blocking, a Parallel
                             #   scheduler). Both files are OxCaml
                             #   syntax (.ocamlformat-ignore). Its test is opt-in
                             #   through HEGEL_CONCURRENT_TESTS=1 (set by the ox CI
                             #   job): dune only allows env variables in an
                             #   executable's enabled_if, and an (optional)
                             #   executable is still requested by the default alias

template/                    # hegel.template ppx: links ppx_template on
                             #   OxCaml; upstream, hegel_template.upstream.ml
                             #   removes the %template markers; a clear error
                             #   on OxCaml without ppx_template. NOT instrumented

ppx/                         # PPX rewriters and derivers
  dune                       # PPX library build configs; a rule generates
                             #   ppx_compat.ml from one variant below
  ppx_hegel_generator.ml     # Deriver: reads type decls, emits generator functions
  ppx_hegel_test.ml          # Expander: rewrites [let%hegel_test name tc = body]
                             # into a plain callable function (no registration,
                             # no runtime library — see Inline Test Integration below)
                             # and [module%hegel_state_machine M = struct .. end]
                             # into that module plus generated rules/invariants/run
                             # from its [@@rule]/[@@invariant] bindings
  ppx_compat_pre-53.ml       # AST compat shim for ppxlib < 0.36 (OCaml < 5.3)
  ppx_compat_post-53.ml      # AST compat shim for ppxlib >= 0.36 (OCaml >= 5.3)
  ppx_compat_oxcaml.ml       # AST compat shim for the OxCaml compiler
  test/                      # PPX E2E tests, package-attributed so opam-repo-ci runs them
    test_ppx_derive.ml       # PPX deriver E2E tests (package ppx_hegel_generator)
    test_ppx_derive_jane.ml  # Deriver + Hegel_jane.Derive tests ((optional)
                             #   executable; run via the justfile jane blocks)
    test_ppx_hegel_test.ml   # ppx_hegel_test expander E2E tests (package ppx_hegel_test)
    expect_tests/            # ppx_expect tests (dev-only, disabled in release profile)
                             # (one of the three is copied to ppx_compat.ml = ppx_hegel_compat lib)

test/                        # Alcotest suites, grouped like lib/
  dune                       # Builds test_hegel, test_lazy_load and test_observation_choices
  test_hegel.ml              # Top-level Alcotest runner
  test_helpers.ml            # Shared utilities and test-only Concurrency capabilities
  ffi/                       # Native library discovery and lazy loading
  generators/                # Generator families, temporal values and legacy dates
  observability/             # Callback and file output, including the separate choices test
  runner/                    # Run lifecycle, configuration, cloning and the CLI
  stateful/                  # State machines and concurrency (cppo for upstream-only domains)

docs/                        # Tutorial and guide documents
  getting-started.md         # Getting Started tutorial (OCaml translation)

examples/                    # Example programs demonstrating the library
  dune                       # Example executables build config
  basic_properties.ml        # Primitive generators: integers, booleans, floats
  collections.ml             # Collections and combinators: lists, filter, map
  real_world.ml              # Real-world scenario: sorted-merge property test
  derived_types.ml           # Derived generators via [@@deriving hegel_generator]
  higher_order.ml            # Function generators: functions/functions2/functions3
  workload.ml                # let%hegel_main binary: a buggy account state machine
                             #   to try the Hegel.main command line on

scripts/
  check-coverage.py          # Parses bisect-ppx-report, enforces 100%
  libhegel-path.sh           # The in-tree libhegel build the justfile points
                             #   the tests at

README.md                    # Project overview, install, quick-start
```

## Architecture Overview

### Native backend (lib/ffi/ffi.ml)

There is no subprocess, socket, or wire protocol. The engine is the native
`libhegel` C library (`../../libhegel`, header `libhegel/include/hegel.h`), called
in-process via ctypes, except for the calls made on every draw or test case (see
Direct C stubs below). `Hegel_ffi.Loader` resolves the shared library at runtime:
`$HEGEL_LIBHEGEL_PATH`, then the `libhegel` dune-site of an installed package
(the opam release tarball bundles the host's library there, see Releases),
then the in-tree cargo build — `target/{release,debug}/libhegel_c.<ext>` (the
name `cargo build -p hegeltest-c` gives the cdylib) under `$CARGO_TARGET_DIR`
or under the nearest ancestor of the working directory that has a `target/`
with one, which is how a test executable finds the checkout it runs in whether
dune runs it from `_build/default/...` or from a `_build/.sandbox/...`
sandbox. Nothing is ever downloaded: a missing engine is a `Failure` telling
the user to build it or set `HEGEL_LIBHEGEL_PATH`. `Hegel_ffi.Ffi` `dlopen`s that path and exposes
thin 1:1 wrappers: settings handles, the run lifecycle (`run_start`,
`next_test_case`, `run_result`, `run_free`), and per-test-case primitives — the
typed draws (`generate_integer`, `generate_boolean`, `generate_float`,
`generate_bytes`, `generate_string` + the `string_generator_*` handle
constructors, the temporal draws `generate_date`/`time`/`datetime`/`timestamp`/
`offset`/`duration`/`span`/`timezone`/`zoned_datetime`/`zoned_datetime_for_zone`
and the `format_*` text functions, `generate_ipv4`/`ipv6`), spans,
collections, pools, state machines (`new_state_machine` takes the per-machine
`~step_count` since libhegel 0.38.0; there is no settings-level step count;
rules and invariants are declared one call at a time with
`state_machine_add_rule` / `state_machine_add_invariant` and sealed with
`state_machine_start`, which returns `max_concurrency`, the worker count;
`state_machine_next_group` returns each round's group and concurrency level),
`target`, `event`/`event_value`, derived handles (`test_case_clone`,
`test_case_block`), the pretty-printer document (`printer_*`,
`test_case_printer`, `note` — see Pretty printing below), `mark_complete`. Strings cross the ABI as `hegel_string_t`
(`{data; len}`, by value; `const hegel_string_t *` where NULL means absent;
libhegel 0.46.0): the `str`/`str_opt` ctypes views build the struct and its
bytes in one buffer, so the struct keeps the bytes alive for the call (ctypes
retains each argument's converted value until the call returns). There is no CBOR: each value is
drawn by a dedicated typed call rather than a schema round-trip (this replaced the
removed `hegel_generate`/CBOR-schema path in libhegel 0.26.0). There is no
engine thread (removed in libhegel 0.30.1): `hegel_next_test_case` runs all
engine work between test cases on the calling thread, so its binding releases
the OCaml runtime lock for the call's duration. The `ffi` library is
deliberately NOT bisect_ppx-instrumented, keeping its
mechanical marshalling out of the 100%-coverage gate (no `[@coverage off]`).

**Direct C stubs.** A ctypes `Foreign` call costs about 160 ns and 260 words of
allocation before libhegel does any work, so the calls made on every draw, test
case or state-machine step bypass it: `generate_integer`/`boolean`/`float`,
`start_span`, `stop_span`, `new_collection`, `collection_more`,
`collection_free`, `next_test_case`, `test_case_wants_output`,
`test_case_wants_detail`, `test_case_wants_observation`, `mark_complete`, `test_case_free`,
`test_case_printer`, `printer_text`, `printer_hard_break`, `printer_free`,
`test_case_set_observation_data`, `test_case_set_observation_metadata`,
`state_machine_next_group`, `state_machine_next_rule`,
`state_machine_rule_rejected`, `state_machine_should_check_invariant`,
`pause_faults`, `unpause_faults` and `generate_string` (with
`owned_string_free`) are `external`s into `lib/ffi/hegel_stubs.c`. Each stub takes the
libhegel function's address (from `Dl.dlsym` on the same library handle, looked up
with the ctypes bindings by `initialize`, so loading stays lazy) and the handles'
raw addresses (`raw_address_of_ptr`, a field read) as unboxed `nativeint`s. Stubs
for a bool, unit or handle result are `[@@noalloc]` and return a negative libhegel
return code on failure (handles are never negative); the integer and float draws,
whose every value is valid, and `generate_string`, which copies the drawn
string into the OCaml heap and frees libhegel's copy, raise `Engine_status rc`
from C instead, and the
wrapper maps either through `error_of_rc`. The rule and group stubs return the
index, `-1000` for `HEGEL_STATE_MACHINE_DONE` (which does not fit an OCaml int),
or a negative return code; `next_group` packs the round's concurrency level above
the group's low 32 bits. The `next_test_case` stub releases the
runtime lock around the engine call. Every stub has a bytecode variant. Move a
call here only if it runs per draw, test case or step; the rest stay on ctypes.

`lib/protocol.ml`, `lib/connection.ml`, `lib/cbor/`, `lib/cbor_helpers.ml`, and
the old Python-subprocess install flow were removed in the native-backend and
typed-draw migrations.

### Dependencies: core-free main library + optional hegel.jane

The `hegel` library depends on the stdlib plus `cmdliner` (`Hegel.main`), `sexplib0` (printer type
`'a -> Sexplib0.Sexp.t`, the same type as `Core.Sexp.t`), `unix` (isatty for
color detection), `threads.posix`, ctypes/ipaddr/dune-site (`yojson` is a test-only dependency of
the PPX test that parses the engine's `sdk.jsonl`). `core`
and `core_unix` are NOT dependencies of the library: `core` is an opam
depopt that gates the `(optional)` sublibrary
`hegel.jane` (`lib/jane/`, module `Hegel_jane`). Anywhere the library needs a
container or renderer a Jane Street type used to provide, the dependency is
refunctionalized — the code takes the operations as closures/parameters, and
each side instantiates them:
- pools: `Int_pool` and `Int_pool_concurrent` share `resolve_pool_draw`. Both use `Pool_table`, with a `Locked` wrapper for concurrent access. An empty pool rejects the draw. Duplicate or missing variable ids raise `Internal_error`.
- hash tables: `make_hash_tables ~of_pairs ~sexp_of_t` ← `hash_tables` (Stdlib.Hashtbl) / `Hegel_jane.hash_tables` (Hashtbl.Poly)
- chars: `make_characters ~of_char ~sexp_of` ← `chars` / `Hegel_jane.chars`. `Core.Char.t = char`, so both sides draw the same value and only the printer differs (`sexp_of_char` vs `Core.Char.sexp_of_t`) — unlike the other refunctionalized pairs, `of_char` is `Fun.id` on both sides, kept only for symmetry with `make_hash_tables`'s `~of_pairs`

`Hegel_jane.dates`/`ofdays`/`times` need no such pairing: they are `map` +
`with_printer` over `Temporal.dates`/`times`/`instants`, converting the plain
`Temporal` records to Core values.

The test suite still links `core`/`core_unix` (test-only dependencies; users
never install them). `core` being an opam depopt is about the
published `hegel` package's dependency footprint for its *users* — a hegel
*developer* running `just check` is still expected to have them installed:
`lib/jane/` is bisect_ppx-instrumented and 100%-coverage-gated like `lib/`
(unlike `ffi`/the PPXes, which stay excluded), with its own `lib/jane/test/`
suite (`test_hegel_jane.ml` Alcotest). `just check-tests` (the coverage-enforcing recipe)
always runs it; `just check-tests-no-coverage` (the `compat`/`oxcaml` CI jobs,
which don't install `core`) skips it via `HEGEL_SKIP_JANE_TESTS=1`
— see the justfile.

### Generator System (generators_core.ml + generators_{primitives,collections,combinators}.ml)

The generator type and combinators (`draw`, `map`, `flat_map`, `composite`, …)
live in `generators_core.ml`; the primitives, collections, and combinators are
split across the sibling `generators_*.ml` files. `generators.ml` is a thin shim
that `include`s all five so they surface as one `Hegel.Generators` module.
The `generators_*` files have no interfaces, so the constructor signatures
(`booleans` … `filter`, plus the `date`/`time` types) and their docs live once,
in the doc-hidden submodule `Generators.Public` (`generators.mli.in`; in
`generators.ml.in` it includes the five files, the top level does `include
Public`, and the signature narrows `Public` to the constructors). `Generators` does `include module type of struct include Public
end`, so odoc lists the constructors on the `Generators` page and never shows
`Public`. `hegel.mli`/`hegel.ml` re-export them unqualified with the same
`include` (inside `hegel.mli`'s doc-hidden block, so they aren't listed
twice), next to the `generator`/`printable`/`unprintable` types, so
`open Hegel` alone is enough — `integers ()` and `Generators.integers ()`
name the same value, and the templated portable instances come along. A new
constructor goes in `Public` only; `Generators` stays the documented reference. Project code prefers the unqualified form
wherever `open Hegel` is already in scope.

Generators are a discriminated union:
- **Leaf** — holds a `draw : test_case -> 'a` closure that performs a single typed engine draw (via one of the `Internal.generate_*` primitives). Calling `map` on a Leaf composes the closure in place (no extra span), since the engine already wraps every primitive draw in its own span.
- **Mapped** — wraps source + transform function (adds a `mapped` span).
- **FlatMapped** — wraps source + a function returning a generator. Evaluated recursively inside a `flat_map` span.
- **Filtered** — wraps source + predicate. Up to `max_filter_attempts` retries before `assume false`; see **Values** for a consuming pool source.
- **CompositeList** — lists of any element core. Uses the collection protocol (with_collection / collection_more) to generate elements one at a time.
- **Composite** — a `generate_fn` thunk run inside a labeled span; used by tuples, one_of, `lists ~unique`, and hash tables (all of which now always drive the collection protocol / draw sub-values directly — there is no schema fast path).
- **Values** — the engine-pool core behind `Stateful.Pool` and `Concurrent_pool`: `{ pool; consume; select : test_case -> filter:(label * predicate) option -> 'a }`, where `select ~filter:None` draws an id from the engine pool and resolves it against the client table. On a consuming pool, `filter` calls `select ~filter:(Some _)`, which runs the attempts itself (`filter_consumed`, given the pool's `size`/`take`/`keep`; the concurrent pool runs the predicate between lock sections): every id an attempt takes stays consumed until the attempts end, then all but the accepted one go back through `hegel_pool_restore` (libhegel 0.45.13), on every exit including a raising predicate, so filtering consumes only the value the test receives. A filter over a filter folds both predicates into one round of attempts (`do_draw_filtered`), as hegel-rust does. `Generators.Int_pool_concurrent` does that under the pool's `Locked`, so the table never disagrees with the engine about which ids exist while workers share it; the sequential `Generators.Int_pool` needs no lock. Both use the private `Pool_table` module and resolve ids with `resolve_pool_draw`. `hash_tables` is refunctionalized at the API level: `make_hash_tables ~of_pairs ~sexp_of_t` is table-agnostic, `hash_tables` closes it over `Stdlib.Hashtbl`, `Hegel_jane.hash_tables` over `Core.Hashtbl.Poly`.
- **Span labels** (libhegel 0.39.0) — a label is an opaque `uint64_t` (OCaml `int64`) identifying the generator that opened a span; the engine treats two spans with the same label as coming from the same generator when it shrinks and mutates, and does nothing else with it. There are no predefined label constants in the ABI any more. `Generators_core.Labels.from_name`/`combine` compute the engine's own hashes (64-bit FNV-1a over the name's bytes / over the labels' little-endian bytes in order — `hegel_label_from_name`/`hegel_label_combine`, pinned equal by `test_labels_match_engine` through the `Ffi.label_*` bindings) so no context is needed at generator construction. Every core stores its `label`, fixed at construction: a `Leaf` from its primitive's name (`leaf ~name:"integers"` → `hegel_ocaml.integers`), and everything built from other generators as `combine [own kind; components' labels…]` (`lists (integers ())` ≠ `lists (text ())`; `map` on a leaf stays a leaf but combines `Labels.mapped` in; `with_printer` leaves the label alone; `Values` is the constant `Labels.pool`). `label_of_core`/`Ppx_internal.label_of` read it back. The deriver emits `combine [fixed_dict|enum_variant; from_name "<type name>"]` so two derived types of the same shape stay distinct. Names are prefixed `hegel_ocaml.` to keep clear of libhegel's own `hegel.<kind>` spans.
- **Function** — a generated function (`functions`/`functions2`/`functions3`). `build ~name` returns a fresh per-test-case memoized function that draws each result from `returns` on first application (memoized on the argument via structural hash/equality — a polymorphic `Stdlib.Hashtbl` — so `sexp_of_arg` is display-only and an omitted one shows `<opaque>` without collapsing the key) and shows applied pairs as `name arg = result` in the print region of a printing case. Only *top-level* applications print — a pair applied at draw depth > 0 (inside a span) is suppressed, like a nested draw. A distinct core so `draw_silent_named` / `draw_named` can thread the draw-site binding name into the function (see the PPX note below); the name threads even when the function is drawn nested. Result draws are wrapped in a span labelled `combine [Labels.function_result; label of returns]`.

### Inline Test Integration (ppx/ppx_hegel_test.ml)

The `ppx_hegel_test` PPX rewrites `let%hegel_test name tc = body` into a
single top-level item: `let name = fun () -> Hegel.run_hegel_test ... (fun tc
-> body)`. That's it — `name` is an ordinary `unit -> unit` value with no
registration, no runtime library, and no side effect at module init. The same
rewriter also handles `module%hegel_state_machine M = struct … end`, the
analogue of hegel-rust's `#[hegel::state_machine] impl`. At expansion time it
collects the bindings marked `[@@rule]` or `[@@invariant]` into appended
`rules` and `invariants` lists (`Rule.create ~name:"<binding>" ~weight
~step:<binding> ()` and the same for `Invariant.create`) plus a
`run ?step_count ?sexp_of_state tc ~init`. A marker's options are a *record*
payload and nothing else — `[@@rule { weight = 2.5 }]`,
`[@@invariant { always_check = true; pause_faults = true }]`, bare `[@@rule]`
for the defaults. `rule_attribute` and `invariant_attribute` spell out one
`Ast_pattern` alternative per field combination, so the fields take either
order and either may be omitted, and a repeated or unknown field is a compile
error. An invariant's `pause_faults` (`Invariant.create ?pause_faults`) makes
`Stateful.run_machine` bracket every run of it with `Internal.pause_faults` /
`Internal.unpause_faults` (`hegel_pause_faults` / `hegel_unpause_faults`, a
hand-written match rather than `Fun.protect` because the invariant callback
is a local closure, so a raising invariant still unpauses). A weight is carried
as the text of a float literal (an int payload gains a `.`) and defaults to
`1.0`. `module%hegel_concurrent_state_machine` does the same with
`Concurrent_rule.create ?groups ~weight ~name ~step ()`, whose `[@@rule]` record
also takes `groups = [ "a"; "b" ]` (which the sequential form rejects): the
concurrency groups the rule belongs to, in whose rounds it all runs; the
engine rejects an empty or repeating list as a `Usage_error`. Its rule bodies take
the worker's context between the test case and the state (`tc ctx state`).
If the module declares `type ctx`, the generated `run ~concurrency
?min_concurrency ?max_concurrency ?step_count ?sexp_of_state tc ~init` makes
the capability required, since no default can supply that context; otherwise
the PPX appends `type ctx = unit` and the `run` defaults `?concurrency` to
`Hegel.Concurrency.threads` (`declares_type`). Both call
`Stateful.run_concurrent_internal`. There
is no registry and no runtime discovery. The generated `run` calls the
doc-hidden `Stateful.run_internal`, which takes the lists directly, because
the expanded module need not declare `type state` and the public
`Stateful.run` takes a `State_machine` module. `sexp_of_state` defaults to
the module's own when it binds one or derives it on `type state`
(`defines_sexp_of_state`). The markers are stripped from the emitted items,
every other item is kept, and a module with no `[@@rule]` is a compile error.
`[@async]` before the name (`let%hegel_test [@async] t tc`,
`module%hegel_state_machine [@async] M`; the trailing `[@@async]` is the same
AST and works too, undocumented) swaps the `Hegel` prefix in every generated
name for `Hegel_jane_async` (`runner_prefix`: `run_hegel_test_ppx`,
`Stateful.Rule.create`/`Invariant.create`/`run_internal`), so bodies return
`unit Deferred.t`. On `module%hegel_concurrent_state_machine` the rules come
from `Hegel_jane_async.Stateful.Concurrent_rule.create` (taking `tc state`, no
context), a declared `type ctx` is ignored, and the one shared concurrent
`run` body calls `Hegel_jane_async.Stateful.run_concurrent_internal` with no
`~concurrency` (the plain form applies `~concurrency` to
`Hegel.Stateful.run_concurrent_internal`). Its tests are the optional
`ppx/test/test_ppx_hegel_test_async.exe`, run from the justfile jane blocks,
and `test_ppx_hegel_test_async_concurrent.exe` (OxCaml, gated with
`HEGEL_CONCURRENT_TESTS=1`).
Marked bodies get the same draw-name injection as a test body, judged at
depth 0. A rule or invariant body runs in its own naming scope each step (see
Pretty printing), so `let n = draw tc g` prints as `n`, not `n_1`. Invariants
take the test case (`inv : test_case -> 'state -> unit`) so they can draw and
note. Hegel
has no test runner of its own and no `(inline_tests (backend ...))` stanza:
the project's own tests wire each `let%hegel_test`-produced function into
whatever test framework the project already uses (see `examples/*.ml`, which
each end with a plain `let () = test_foo (); test_bar (); ...`, and
`ppx/test/test_ppx_derive.ml` / `test_ppx_hegel_test.ml`, which build an
`Alcotest.test_case` list by hand). `dune runtest` then works exactly like it
does for any other test executable in that framework — there is nothing
hegel-specific to integrate.

Within the body the PPX also injects binding names into draws: `let x = draw tc g`
becomes `draw_named ~label:"x" ~repeatable:.. tc g`, and `let x = draw_silent tc g`
becomes `draw_silent_named ~name:"x" tc g`. Both target hidden entry points, keeping
`~repeatable`/`~name` off the public `draw`/`draw_silent` (the `draw`→`draw_named`
precedent). The `~name` is only meaningful for a function generator (`Function` core),
where it labels the shown `x arg = result` pairs; it is ignored for every other
generator, and attaches at the draw site (so it works through an intermediate
`let g = functions ..; let f = draw_silent tc g` binding). Precedence: an explicit
`?name` on `functions` always wins, else the draw-site binding name, else `"function"`.
A function made printable (via `with_printer`) is drawn with
`draw`; `draw_named` threads the label the same way (even when nested) and prints
the usual `x = value` line — the function renders as `<fun>` through its printer —
only at the top level, suppressing it when nested like any other draw.

`let%hegel_main name tc = body` (same rewriter) expands to `let name () =
Hegel.main ~settings:(fun () -> <[@@settings]>) ~test_location (fun tc ->
body)` with the same draw-name injection: the entry point of an executable
that runs exactly one test case per invocation (hegel-rust's
`#[hegel::main]`). The user writes `let () = name ()`. It rejects
`[@@failure_blobs]` (the binary takes `--failure-blob`, and failures print
that form: `Internal.rerun_hint = Command_line`) and `[@async]`. There are no
user-defined flags: an unknown argument is a cmdliner error (exit 124), as in
Rust. `Hegel.main` exits, so `test_cli.ml` and `test_ppx_hegel_test.ml`
re-execute their own binary with `HEGEL_TEST_MAIN_CHILD` set to test it.

Because the PPX only produces a callable and never calls it, a
`let%hegel_test` composes with any test framework: drop the produced
function into `Alcotest.test_case "name" `Quick name`, an OUnit test, a
`let%expect_test` body (see `ppx/test/expect_tests/`), or just call it
directly from `let () = ...`. Nothing about `let%hegel_test` opts a library
into an inline-tests backend or auto-discovery — the user always writes the
`dune runtest`-facing entry point themselves, exactly as they would for a
handwritten property test built on `Hegel.run_hegel_test` directly.

### Type-Directed Derivation (ppx/ + lib/generators/derive.ml)

The `ppx_hegel_generator` PPX deriver synthesizes a printable generator from
type declarations annotated with `[@@deriving hegel_generator]`. It follows
the base_quickcheck conventions:

1. **Naming**: type `t` derives `hegel_generator`; any other type `foo`
   derives `hegel_generator_foo`. `Hegel.draw tc My_module.hegel_generator`
   reads naturally.
2. **Scope resolution**: generated code refers to every type constructor by
   name with the same mangling — `int` → `hegel_generator_int`, `M.t` →
   `M.hegel_generator`, and a parameterized type applies its argument
   generators (`int list` → `hegel_generator_list hegel_generator_int`). The
   PPX holds no primitive table. `Hegel.Derive` supplies the built-in names
   (int, bool, float, string, char, list, option), and `Hegel` includes it,
   so `open Hegel` is enough in a deriving file. A module opened later can
   shadow the names — that is how `Hegel_jane.Derive` swaps in Core flavors.
3. **Always printable**: the deriver also emits `sexp_of_<t>` (it calls
   `Ppx_sexp_conv_expander.Sexp_of.str_type_decl`; ppx_sexp_conv is a build
   dependency of the PPX package, not of user projects) and wraps the
   generator in `with_printer sexp_of_<t>`. Draw with `draw` to print on a
   failing replay, or `draw_silent` to stay silent. Deriving `sexp`/`sexp_of`
   alongside stays legal: the identical `sexp_of_<t>` definitions shadow.
   `[@sexp.opaque]` on a field type is the escape hatch for un-sexpable
   fields. `Hegel.Derive` re-exports the `Sexplib0.Sexp_conv` primitive
   converters because ppx_sexp_conv resolves builtins by unqualified name.
4. **Attributes**: `[@hegel.generator EXPR]` on any type occurrence (record
   field, constructor argument, tuple component) replaces that occurrence's
   generator with `EXPR` — the quickcheck idiom for ranges and custom
   generators. `[@hegel.do_not_generate]` on a variant constructor excludes
   it from generation: its argument types need no generator, the derived
   printer renders them opaque (the deriver injects `[@sexp.opaque]` before
   invoking the sexp expander), and the deriver emits one
   `let _ = fun … -> C …` item per excluded constructor to suppress
   warning 37 (nothing else constructs it).
5. **Type shapes**: records emit a `test_case -> t` thunk wrapped with
   `Generators.composite` (fields drawn in declaration order via nested
   lets); variants pick a constructor index via `sampled_from` (all-nullary
   enums are a bare `sampled_from`; data-carrying variants wrap the index and
   argument draws in an `enum_variant` span); inline-record constructors
   (`Pcstr_record`) construct the record literal directly inside the
   constructor — `C expr` is illegal syntax for an inline record; aliases
   reuse the aliased type's generator expression directly. The
   `Ppx_compat.extract_constr_args`/`map_constr_arg_types` helpers abstract
   the constructor-argument representation across the three toolchains.
6. **`~portable`**: `[@@deriving hegel_generator ~portable]` wraps every
   combinator the deriver emits (`composite`, `composite_with_label`,
   `sampled_from`, `with_printer`, and each applied parameterized generator
   such as `hegel_generator_list`) in `[@mode portable]`, and marks the
   generated `val` portable in a signature
   (`Ppx_compat.portable_value_description`, a no-op off OxCaml). The value
   keeps its name: a portable value also serves nonportable code. A component
   (`M.hegel_generator`, an override) that is not portable is a compile error
   at the use site. A parameterized generator used under `~portable` must be a
   template, as `Hegel.Derive`'s `list`/`option` are. Opt-in, so a user who
   derives without it meets no modes. On upstream OCaml it has no effect:
   the attributes it emits are ignored.
7. **Jane**: `Hegel_jane.Derive` includes `Hegel.Derive`, swaps the char pair
   to the `Core.Char` flavor, and adds wrapper modules (`Date`, `Time_ns`,
   `Time_ns.Span`) that include their Core counterparts plus a
   `hegel_generator`. A field must be typed with the wrapper path (`Date.t`,
   not `Core.Date.t`) — the deriver mangles the path as written, and
   `Core.Date.hegel_generator` does not exist. One
   `open Hegel_jane.Derive` replaces `open Hegel.Derive`.

See `GAPS.md` for the deriver's remaining gaps versus base_quickcheck
(recursion, type parameters, polymorphic variants, …). Note `lib/generators/derive.ml`
previously held qualified runtime helpers (`generate_option`/`generate_list`);
that module was deleted and the filename now hosts `Hegel.Derive`, the
scope-resolution module described above.

**Usage example:**

```ocaml
(* In your dune file, add:
     (preprocess (pps ppx_hegel_generator ppx_hegel_test)) *)

open Hegel

type point = { x : int; y : int } [@@deriving hegel_generator]
type color = Red | Green | Blue [@@deriving hegel_generator]

type entity =
  { name : string
  ; initial : char
  ; level : (int[@hegel.generator integers ~min_value:3 ~max_value:5 ()])
  ; tag : int option
  }
[@@deriving hegel_generator]

(* Derived generators are printable: draw with [draw] to print the value on
   a failing replay, or [draw_silent] to stay silent. *)
let%hegel_test derived_types_smoke tc =
  let p = Hegel.draw tc hegel_generator_point in
  let c = Hegel.draw_silent tc hegel_generator_color in
  let e = Hegel.draw tc hegel_generator_entity in
  ignore (p, c, e)
;;
```

**Supported field types:**
- `int` — the full native `int` range (same default as `integers ()`)
- `bool`, `float` (finite: no NaN, no infinity), `string`, `char` (Latin-1)
- `t list` — engine-driven length via the collection protocol, as `lists`
- `t option` — `Some v` or `None`, as `optional`
- Named types `t` / `M.t` — resolves `hegel_generator_t` / `M.hegel_generator`
  (must be in scope)
- Tuples `(t1 * t2 * ...)` — generates each component in order


### Collection Protocol

`lists` (both plain and `~unique`), `assoc_lists`, and `hash_tables` draw their
elements one at a time through an *engine-managed collection* — libhegel decides
how many elements to produce (there is no whole-collection schema draw):
1. `hegel_new_collection` (min/max size bounds) → a `hegel_collection_t *`
2. `hegel_collection_more` → loop while it returns true, drawing one element per
   true result
3. `hegel_collection_reject` → mark the last element invalid (used to reject
   duplicates under `~unique` and by `assoc_lists`' key check)
4. `hegel_collection_free` → release the handle, exactly once

### Caller-owned handles (libhegel 0.31.0)

Collections, *variable pools*, and *state machines* are opaque caller-owned
handles (`hegel_collection_t *`, `hegel_pool_t *`, `hegel_state_machine_t *`),
not the `int64_t` ids they were before 0.31.0. Each has a matching destructor —
`hegel_collection_free` / `hegel_pool_free` / `hegel_state_machine_free` — and
must be freed exactly once; freeing twice is undefined behaviour. Freeing is
order-independent with respect to the test case and run, and NULL is a safe
no-op. On `HEGEL_E_STOP_TEST` the constructor leaves the out-parameter NULL, so
the `Ffi` wrappers `check_rc` before reading it.

Who owns what in hegel-ocaml:
- collections → `Generators_core.with_collection` (`Fun.protect`, so a
  `Stop_test` mid-draw still frees)
- state machines → `Stateful.run`, the same way
- blocks → `Internal.with_block` (freed with its context when the body
  returns or raises; a hand-written match, not `Fun.protect`, because the
  callback may be a local closure), mirroring hegel-rust's lexically scoped
  `TestCase::child`. So the `tc` a rule or invariant body receives is valid
  only for that step (documented on `Rule.create`/`Invariant.create`).
- variable pools and clones → the test case. `Stateful.Pool.create` and
  `Hegel.clone` are public and have no lexical scope, and user code may
  capture them, so `Internal.new_pool` / `Internal.clone` add the handle to
  the test case's `owned` record (pools, plus `(context, handle)` pairs for
  clones, behind a mutex; a clone or block shares the record with the test
  case it was derived from, like `draw_state`), and `run_case` calls
  `free_owned` once the case is complete — matching the order in hegel-rust's
  own `hegel-c/tests/c_abi_inprocess.rs`, which frees everything before
  `hegel_mark_complete`. `Stateful.Pool.add` takes the calling rule's test
  case and the pool handle is owned by the test case, so a pool created
  inside a rule body keeps working after that step's block is freed. Clones
  and blocks used to be freed by a `Gc.finalise_last` finaliser
  instead; that was a use-after-free, because the compiler treats a record as
  dead after its last field read, so the finaliser could run in the middle of
  an engine call that had just read `tc.context` (a `note` from an invariant
  body segfaulted under a small minor heap).
- the temporal configuration handles (date options; timezone, zoned and
  span specs) and zone sources → the OCaml value that made them: a
  generator's `cell`, a `Zone_source.t` (`Generators_core.zone_source`, a
  record around the handle). They have no lexical scope (a generator or a
  source is an ordinary value, built at module level or anywhere else), so
  the collector decides: `Ffi.free_when_unreachable free value` registers
  `Gc.finalise_last`, and every read of a handle keeps its owner reachable
  until the engine call returns (`with_spec`, `Zone_source.use`, both with
  `Sys.opaque_identity`), which is what the clone finaliser lacked. The
  finaliser never calls the engine. It can run at any allocation, on any
  thread, including one inside ctypes's callback table lock
  (`Ctypes_closure_properties.tables_lock`) or `Ffi`'s loader table lock,
  and freeing a timezone spec or a source handle can drop the last
  reference to a source, whose loader the engine then releases through the
  release hook: a ctypes callback that takes both locks. So the finaliser
  pushes `free` onto a lock-free list (`Ffi.free_later`), and
  `Ffi.free_unreachable` runs the list, with a NULL context, from two
  places: `Ffi.context_new`, which every entry into the engine outside a
  test case starts with (`Zone_source.create` included), and `with_spec`,
  on every draw from a temporal configuration, since a run shares one
  context between all its test cases. A handle is therefore freed at the
  first such call after the collection that found its owner unreachable, on
  whichever thread makes that call, and making a new handle always frees
  the collected ones first, so a loop that builds sources or generators
  does not accumulate them. Who keeps a source reachable: the user's
  value, each generator built from it (the
  `zone_query` in its draw closure, kept across the draw by `with_zones`
  because a draw can call the loader after the generator's last use), and
  the process default (`default_source`). A loader does not: the closure
  given to the engine is rooted until the engine releases it, so it holds
  its source in a `Weak` and looks it up on each call
  (`Zone_source.loader_target`); a strong reference would keep the source,
  its handle and the loader alive for the rest of the process.
  `finalise_last` rather than `finalise` because the latter runs before weak
  pointers are erased, so a loader could resurrect a source whose free is
  already queued. The record's one field is `mutable`, though never
  assigned, so that the block the finaliser is registered on has an identity
  the compiler (flambda 2 on OxCaml) may not unbox and rebuild. The handle
  of `Zone_source.bundled` is the one exception: `Ffi.zone_source_bundled`
  makes it once and it is never freed.

The authority on the ABI is `../../libhegel/include/hegel.h` in this
checkout, not the published reference at <https://hegel.dev/reference/libhegel>.

### Pretty printing (engine-side layout)

All user-visible test output — notes, drawn values, stateful traces — is assembled in libhegel's per-test-case *document*
(`hegel_test_case_printer` / `hegel_note`), which the engine prints itself. `Internal.note` appends verbatim (pre-indented, possibly multi-line)
lines; `Internal.print_line` assembles a draw line from `Text`/`Value`
segments, laying each sexp out engine-side with `Internal.render_sexp`: an
atom is its `Sexp.to_string` escaping (except an atom made by `Internal.raw_text`, which is printed verbatim: `raw_text` records the atom's physical identity in a `Locked` ephemeron table, so the mark survives embedding in a larger sexp and is invisible to everything else; the `Temporal` printers use it), a list is a group — `(`, children
separated by breakable spaces, `)` — so a value that fits the line prints
inline (byte-identical to `Sexp.to_string_hum`; pinned by a test) and one
that doesn't breaks all-or-nothing, one child per line (unlike `pp_hum`'s
fill style), at the document's default width 79. The client never reads the
document back (a test case's printer refuses
`printer_resolve`/`printer_value`, and `mark_complete` seals it). The engine
lays out each part of it as soon as nothing can change it — after a note or
line break in the root region, at state-machine join points, at completion —
and sends it through the run's output callback under Verbose/Debug, keeps it
as the report of the failure for a case it stamped for capture, and drops it
otherwise. The callback is always libhegel's `hegel_output_stderr` (`Ffi.run_start`
passes it; there is no setting for it, and the frontend never passes NULL,
which the engine would treat as no destination), and `run_test` prints the
failure report to stderr itself. A failing case passes
`mark_complete` its origin, a one-line `summary` (`render_summary`:
`Exception: <exn>` cut at its first line break, led by
`file:line:col: ` of the innermost user frame when a backtrace is recorded,
except for `Assert_failure`/`Match_failure`, which carry their own location)
when `wants_output`, and a `detail` (`render_detail`: `Exception: <exn>` plus
the recorded backtrace) when `wants_detail`; the engine prints the summary
after the case's lines in a verbose run and the detail in a debug run.
Observed cases and cases that need detail always request output. The runner
checks `hegel_test_case_wants_output` first. Only cases that request output
get a draw-name table and a call to `hegel_test_case_wants_observation`.
The runner checks `hegel_test_case_wants_detail` only if such a case fails.
`Ffi.mark_complete` raises `Internal_error`
when the engine rejects the call. The engine also prints a verbose run's
"Test case stopped" lines.
Clones write into their own region, anchored where the clone was made, so
concurrent output assembles deterministically regardless of scheduling.
Indentation is engine-side too (libhegel 0.37.10 block handles):
`Internal.with_block tc ~indent f` runs `f` on a handle onto the *same* choice
stream whose print region is a block nested in `tc`'s at the current position,
every line `indent` columns further in, ending with the block; the block is
freed when `f` returns. `Stateful.run` runs each rule's `step` and each invariant body with
`with_block tc ~indent:2` so their draws nest under the `Step N: name` note.
The rule loop is `Stateful.run_rules`, shared by both runners: it pulls rule
indices from the engine until the worker's round ends, notes the heading
(`Step N:` sequentially, `Rule:` concurrently), runs the body on the block,
and on `Assume_rejected` reports the rejection to the engine. It only creates the
block when `should_print tc` holds; a non-printing case runs the body on `tc` itself, since
a block per step costs a native handle and a context, which
measured as 50% more wall time and 20x the major collections on a
200-case x 500-step machine. `print_failure_body` sets the case's printed
lines off with blank lines inside the frame, before the exception. The client prepends no spaces anywhere. Mirroring
hegel-rust's `TestCase::child`, a block starts at span depth 0 and opens a
fresh `draw_state` (a rule's draw names are scoped to that one invocation: a
`[@@rule]` body's `let n = draw ..` prints as `n` in every step, and a
closure defined inside a `let%hegel_test` body — flagged repeatable by the
PPX — as `n_1` in every step), while sharing `owned_pools`; a clone instead
copies the span depth and shares the parent's `draw_state`.
Unlike a clone, a block must not be driven concurrently with its parent.
`Internal.set_worker_index` binds `hegel_test_case_set_worker`:
`run_concurrent` tags each worker's per-round clone so the engine stamps its
lines `[worker N +X.XXXms]`; the sequential `run` runs on `tc` itself and
nothing is stamped.
Flipping the `should_print` gate to always-append (so the engine sees every
case's representation) is the intended future Tyche switch.

### Entry point

The engine runs in-process, so there is no subprocess or session to manage.
The public entry point is `Hegel.run_hegel_test ?settings ?test_location
test_fn` — `Internal.run_hegel_test`, which is `Internal.run_test` with [settings]
defaulting to `Settings.default ()`. The `let%hegel_test` PPX targets the
doc-hidden `Hegel.run_hegel_test_ppx` — a thin wrapper that sets
`~rerun_hint:Attribute` on `Internal.run_hegel_test` — so the PPX-vs-plain
signal never appears on the public `run_hegel_test`. The `[@@failure_blobs ...]` record/replay workflow is
supported: the PPX forwards the listed blobs as `~failure_blobs`, which starts
the run with `hegel_run_start_blob` on the first blob (pair it with
`print_blob = false` to suppress the `rerun with:` line that failing runs
print by default). The engine replays the blob until a replay fails; the run
goes through the same loop and report as a normal run, with no `rerun with:`
line, and a run that passes raises "The failure blob did not reproduce an
error". `run_test ?rerun_hint` (`Argument` | `Attribute` | `Command_line`) picks the
form of the `rerun with:` line; the PPX entry points pass `Attribute`,
`Hegel.main` passes `Command_line`. `hegel_run_start_blob` rejects an undecodable blob with
`HEGEL_E_INVALID_ARG`, so `check_rc` raises `Usage_error`. For persisting and replaying
failing examples across runs, use `database` / `database_key`.

### Test location and Antithesis reporting (libhegel 0.41.1)

The Antithesis integration lives in libhegel, not in hegel-ocaml (the former
`lib/antithesis.ml`, which wrote `sdk.jsonl` itself, was deleted when
libhegel 0.41.1 centralized it). `Hegel.test_location` is
`Internal.test_location` (`function_name`/`file`/`begin_line`, built by the
`let%hegel_test` PPX from the binding's source location). `run_test` hands it
to `build_ffi_settings`, which after `Settings.to_ffi` calls
`Ffi.settings_test_location` (`hegel_settings_set_test_location(file,
begin_line, class_name, function)`) on the handle. The engine's `class_name`
is the "class, module or package enclosing the test"; hegel-ocaml passes
the file path without its extension (`Filename.remove_extension loc.file`)
(`tests/list_tests.ml` → `tests/list_tests`), since the PPX records the file,
not the module path. The directory is kept because two stanzas may each
define a `my_module.ml`, and the engine keys the assertion on this name. Inside Antithesis (`ANTITHESIS_OUTPUT_DIR`) the engine then
appends the SDK-format declaration + verdict lines for every run started from
that handle and for the final blob replay (so a failing run writes two
failing verdicts), identified as `<path>::<function> passes properties`; a
run-level error counts as a failure. Without a location, or outside
Antithesis, nothing is written. The engine re-reads the environment per run,
so `test_client.ml` exercises it in-process with a tempdir (no child process,
unlike `hegel.toml`). Invalid UTF-8 in any string is `HEGEL_E_INVALID_ARG` →
`Usage_error`. The location is per-test identity, not a setting:
`Settings.register_profile` (`to_ffi ~database_key:None`) never sets one, and
`Settings.t` has no field for it.

### Settings (lib/runner/settings.ml)

`Hegel.Settings` is a plain record (`Settings.t`) in the base_quickcheck
`Test.Config.t` style: `Settings.default ()` is the engine's resolved
`default` settings profile, `Settings.create ?test_cases ?seed ()` layers the
two most common overrides (taking `seed` as an `int`), and every other field
is set with OCaml's record update syntax —
`{ (Settings.create ~seed:0 ()) with verbosity = Settings.Verbose }`.
There are deliberately no `with_*` builder functions. The enums (`verbosity`,
`database`, `phase`, `health_check`) live in the same module, so their
constructors are written qualified (`Settings.Disabled`) rather than relying on
type-directed disambiguation. `Internal` does `open Settings` for its own
pattern matches.

Defaults are the engine's (libhegel 0.40.0 settings profiles): there is no
OCaml-side CI detection any more. `Settings.default ()` /
`Settings.from_profile name` call `hegel_settings_new_for_profile` (with the
reserved name `default` for the former) on a throwaway context and read the resolved
handle back field by field through the `hegel_settings_get_*` getters
(`Settings.of_ffi`), the way hegel-rust's `Settings::new` does; that is what
makes `hegel.toml`, `HEGEL_DEFAULT_PROFILE`, `HEGEL_CONFIG`, and the shipped
`ci`/`workload` profiles apply to OCaml runs. `Settings.register_profile` and
`Settings.set_default_profile` wrap the matching engine calls. Going the other
way, `Settings.to_ffi` (what `Internal.build_ffi_settings` calls) sets *every*
field on a fresh handle — including `database` with `NULL` for `Unset` and the
health-check mask even when empty — so the record, not the profile the fresh
handle was resolved from, is authoritative for the run. That includes
`backend` (`Default`/`Urandom`): `default ()` reports the profile's choice
(`urandom` under `workload`) and `to_ffi` writes it back. `print_blob` is a
plain field too: its base value is `true` since libhegel 0.42.0 (before that
the engine's base had it off and hegel-ocaml forced it on client-side), and
the client does the printing (`print_failure_body` gates on
`settings.print_blob`). `nondeterminism_strictness` is
`Settings.Nondeterminism_strictness.t` (`Quiet`/`Warn`/`Error`), in a
submodule because `Settings.Quiet` is already a `verbosity` constructor; the
FFI enum prefixes its constructors (`Ffi.Nondeterminism_quiet` …) for the
same reason. `hegel_settings_new`
can now fail (an unknown default profile, a malformed `hegel.toml`): it raises
`Usage_error` with the engine's diagnostic. `hegel.toml` is loaded once per
process, so `test_client.ml` exercises it in a child process
(`HEGEL_TEST_CONFIG_CHILD`, dispatched at the top of `test_hegel.ml`).

### Test Runner (lib/runner/internal.ml.in)

`run_hegel_test` builds an `Ffi.settings` from the OCaml settings, calls
`Ffi.run_start`, then loops on `Ffi.next_test_case` until it returns `None`. Each
test case handle is wrapped in a `test_case` record and passed to the user's function.
The setters in `build_ffi_settings` (`Settings.to_ffi`) cannot fail: every
`hegel_settings_set_*` returns `HEGEL_OK` (the step count, formerly the only
setting the engine could reject, is now a `Stateful.run ?step_count` argument
validated by `hegel_new_state_machine`); only the initial `hegel_settings_new`
can, on a bad profile configuration, raising `Usage_error`.
Exceptions map to
`Ffi.mark_complete` statuses: VALID, INVALID (`Assume_rejected`),
OVERRUN (`Stop_test`, the engine's stop signal during a primitive), INTERESTING
(any other exception, with a location-derived origin from `extract_origin`).

The engine owns every replay (libhegel 0.44.0): the first-check replays of a
new failure, confirmation under nondeterministic handling, and the
report-time replay of each failure it reports all come out of
`next_test_case` like any other case. There is no client-side final replay,
no `is_final`, and no client flaky check. The engine stamps the executions a
report can be built from and keeps what the newest stamped failing
execution of each origin printed as that failure's output
(`hegel_failure_output`).
The run keeps one failure per origin in `failures`, a table local to
`run_test`: the origin, exception and backtrace to raise. A newer failure
replaces an older one when its case wanted output (`wants_output`) or none is
stored yet, mirroring the engine, so the raised exception is the one the
report shows — when the report-time replay does not fail, the newest failing
execution may be a silent shrink probe. After the loop, each
`Ffi.run_result` failure is printed: its output (`Ffi.failure_output`, when
there is any), `Exception: <exn>` (never the engine's detail: the test runner
shows the raised exception's backtrace itself), `note: <caveat>`
(`hegel_failure_caveat`, only under nondeterministic handling), and
`rerun with:` when the failure has a blob (an unconfirmed failure has none).
A single failure re-raises its stored exception with its backtrace; several
are aggregated into "N failures found!". `?on_failure` runs after the report and
before that raise; `Hegel.main` exits 1 from it (the exit cannot live in the
portable `Internal`), so a binary prints only the report. Run and usage errors
still escape `main` as exceptions, since nothing has printed them. `drive` serves both a normal run and
a `failure_blobs` replay. `run`/`settings` handles are freed in a
`Fun.protect ~finally`.

How a run reacts to nondeterministic behavior is
`Settings.nondeterminism_strictness`: `Quiet` (switch silently, the default),
`Warn` (switch and print the engine's notice), `Error` (abort with the
engine's flaky-test error). The engine switches on observed evidence only — a
replay that does not fail with the same origin, a verdict flip, a
nondeterministic blob or database entry — so a stable origin is essential:
an origin that changes between replays of the same failure makes the engine
switch. `extract_origin` therefore takes the exception constructor plus the
innermost backtrace frame whose function (`Printexc.Slot.name`) is not in
`Stdlib*`, `Camlinternal*`, or a hegel library (`Hegel`, `Hegel_ffi`,
`Hegel_jane*`, matched as `M.` / `M__` prefixes). Hegel's own frames vary with
the print path: `run_rules` calls a rule body from two lines depending on
`should_print`, so a rule that raises from a tail call used to get two
origins. With backtrace recording off the origin is `<Exn> at :0`.

### Concurrent stateful testing (lib/stateful/stateful.ml.in, lib/stateful/concurrency.ml.in)

Two runners share `run_machine` and `run_rules`, mirroring hegel-rust's
`Rule`/`ConcurrentRule` split. Both kinds of rule mutate their state in
place; nothing returns a new state. A sequential `step` is
`test_case -> 'state -> unit`; a concurrent one is
`test_case -> 'ctx -> 'state -> unit`, where `'ctx` is the per-worker
context the capability passes to each body: `Concurrency.t` is `'ctx t` with
`f : 'ctx -> int -> outcome`, `threads` and `domains` are `unit t` passing
`()`, `Concurrent_state_machine` declares `type ctx`, and `run_concurrent`
takes `~concurrency` as required because a `threads` default would pin
`ctx = unit`. The context exists so the system under test can run its own
tasks on the scheduler hegel runs on: `Hegel_jane_concurrent.of_concurrent`
passes each rule `{ context; concurrent }`, the task's scheduler value (a
`Parallel_kernel.t` under a `Parallel` scheduler) and its fresh nested
`Concurrent.t`. Rules never see the round's `Scope.t`: a task detached onto
it that fails raises out of `spawn_join_n` and loses every sibling's
outcome, while nested work through `ctx.concurrent` fails inside its rule's
own outcome (findings from the standalone probe, 2026-09-22).
The sequential `run` (`Rule`, no groups, concurrency fixed at 1) runs each
round inline on `tc` inside a `stateful_rule` span (`stop_span
~discard:rejected`), deterministic and shrinkable, with `Step N: name`
headings and no worker stamps; its rule bodies are ordinary functions, so on
OxCaml they see the state uncontended and plain refs work. The concurrent
`run_concurrent` (`Concurrent_rule` with `?groups`, `?min_concurrency` default
1, `?max_concurrency` default `min_concurrency`; it runs `max_concurrency`
workers, and the engine draws how many are active, possibly redrawing it
between rounds) never runs a rule inline, even at one
worker: each round notes a `Round N: group` header, clones the test case once
per worker, tags the clone with `set_worker_index`, and makes one call to
`concurrency.spawn_join_n ~n ~f`, where `f i` runs `run_rules` for worker
`i` on clone `i` (heading `Rule: name`), returning an `outcome` (`None`, or
the exception with its backtrace; bodies never raise into the capability).
`reraise_worker_failure` picks the highest-precedence failure (usage/internal
error, then overrun, then invalidation, then a test failure; lowest worker
index first), then the invariants run on the main thread. Concurrency does
not make a run nondeterministic by itself (libhegel 0.44.0 removed the
"Concurrent state machine detected" regime and the `HEGEL_E_ASSUME` rejection
of the first `max_concurrency > 1` machine): the engine switches only on
observed evidence, as for any test (see Test Runner), and a concurrent
failure is then confirmed, shrunk, and reported with a blob and a caveat.
The runner spawns no threads or domains itself. `Hegel.Concurrency.t` is a record with that one
field; `run_concurrent` takes it as `~concurrency` (required), and the
generated `run` defaults it to `Concurrency.threads` (one systhread per body
per round: interleaving, no parallelism) only when the module declares no
`type ctx`. One `Pool` serves both kinds; `add` takes the
calling rule's test case because a pool add is a draw on that handle. The
optional `hegel.jane.concurrent` sublibrary (`lib/jane/concurrent/`, OxCaml only) is
the adapter for Jane Street's `Concurrent`: `of_concurrent c` is one
`Concurrent.spawn_join_n c () ~n ~f` call plus `Base.Iarray.to_list`,
returning the record with `exclave_`. Every `Concurrent.t` is handed out
`@ local` and the record captures it, so the capability is local and the run
that receives it is `[@nontail]`; the caller opens the scope
(`Concurrent_in_thread.with_blocking Await.Terminator.unkillable`, or a
`Parallel_scheduler`). A global `Concurrency.t` that opened a
`with_blocking` scope per round did type-check but was dropped by decision:
the caller owns the scope. `concurrent` is an opam depopt. `Concurrency.domains` is upstream-only (`#ifndef OXCAML`): a
pool that each call grows to `min n (recommended_domain_count - 1)` domains
and never shrinks (it holds its domains until exit and OCaml allows only 128,
so a pool sized to the machine left none for other `Domain.spawn`s on a
256-core opam-repo-ci worker; sizing by the first call's `n` alone would pin
a `~min_concurrency:1` run to one domain; the domains tests ask for at most
12 bodies so they do not fill the pool on such a worker), joined at exit, each call using
its own snapshot of the worker array, one job queue per domain, jobs dealt round-robin, each job on its own
systhread inside its domain so bodies stay live however few domains there
are. Results go back as an `outcome list`, not an array, because on OxCaml a
contended array cannot be read. Once any domain has been spawned `Unix.fork`
fails for the rest of the process, so `test_hegel.ml` runs the forking
`loader` suite first. Jane Street's `Concurrent` library is OxCaml-only and
depends on `core`, which is why its adapter is the optional
`hegel.jane.concurrent` sublibrary. See `plan.md` for the OxCaml portability
phase.

### OxCaml portability (cppo, modes, the trust boundary)

Under OxCaml (`#ifdef OXCAML`, set by the `cppo-flags` rule in `lib/dune`
and `lib/ffi/dune`) the library is mode-checked so a concurrent rule body can
be `portable`. Upstream OCaml builds the same sources with the annotations
stripped; every file carrying mode syntax is a cppo `.in`. Macros:
`PORTABLE` = `@@ portable` (field modality), `MODE(m)` = `@ m` (a mode, or a
template's mode variable: `MODE(portable)`, `MODE(m)`), `KIND(k)` = `: k` (on a
type variable or type: `('a KIND(value mod c))`, `t KIND(…)`), `ABSTRACT(a, k)`
= `(type (a : k))` / `(type a)` (a kind-annotated locally abstract type; a
template's instances share one `let … and …` group, so a named `'a` there
would leak the portable instance's kind into the plain one). Each expands to
nothing (or the plain form) upstream, so one copy of the code serves both
compilers; `#ifdef OXCAML … #else` is kept for code that really differs
(`[%call_pos]`, `Concurrency.domains`, the ipaddr launder, `Hashtbl.MakePortable`), `CROSSING` = `: value mod
contended` in the generator files.

Portability is opt-in through `ppx_template` (`let%template`/`val%template`
with `[@@mode m = (nonportable, portable)]`): each combinator that takes a
caller's closure or generator is written once and compiled at both modes, and
a caller picks the portable instance with `(map [@mode portable])`.
`just`/`sampled_from` template the element kind as well
(`[@@mode (m, c) = ((nonportable, uncontended), (portable, contended))]`),
so the plain instance takes any type. ppx_template names the portable
instance `f__portable` (the kind axis adds nothing), so references inside
`(m, c)` templates use `[@mode m]`. The primitives are not templated: they
return `MODE(portable)`. `ppx_template` exists only for OxCaml, and dune allows no
variables in `pps` library names, so the `hegel.template` ppx (`template/`)
`select`s it when installed and otherwise links the generated
`hegel_template.fallback.ml`. Upstream, that is a copy of
`template/hegel_template.upstream.ml`, a rewriter that keeps each `let%template`/`val%template` item and removes the
marker (single items only, not `[%%template]` blocks), and the compiler ignores
the remaining `[@mode]` attributes. On OxCaml, reaching the fallback means
`ppx_template` is missing (it is only a depopt), so the file is an
`[%%ocaml.error]` telling the user to install it. `lib/`, `lib/jane/`, `test/`, and both hegel PPXes list
`hegel.template`, the PPXes so users get `[@mode portable]` without adding
`ppx_template` themselves. cppo still
guards the syntax upstream cannot parse (`@ m`, kind annotations).

- **Interfaces.** `hegel.mli.in`, `generators.mli.in`, `internal.mli.in`,
  `settings.mli.in`, `derive.mli.in`, `ffi.mli.in`, and
  `jane/hegel_jane.mli.in` start with a module-level `@@ portable` default:
  every `val` is portable and the compiler checks each implementation. Core's
  own functions are portable in the `5.2.0+ox` switch, so `hegel_jane.ml`
  needs no annotations of its own, and a type derived under
  `Hegel_jane.Derive` gets a portable printer. `stateful.mli.in` instead puts `sig @@ portable` on the
  `Pool`/`Rule`/`Invariant`/`Concurrent_rule` submodules (`PORTABLE`); the
  runners (`run`, `run_concurrent`, …) stay nonportable since they reference
  `Concurrency.threads`, which uses `Thread.create`.
  `Int_pool_concurrent` is a `module%template` over `(m, c)`: its portable
  instance (`[@mode portable]`, behind `Stateful.Concurrent_pool`) constrains
  its element type to `value mod portable contended` and takes a portable
  `clone`; the bare nonportable one (behind `Hegel_jane_async`'s
  `Concurrent_pool`) takes any element type. It selects its lock with
  `module L = Lock [@mode m]`, where `generators_core.ml.in` defines `Lock`
  per mode: the capsule `Locked` for portable, `Locked.Nonportable` (a mutex;
  in `locked.mutex.ml` just aliases) for nonportable. The sequential
  `Int_pool`/`Pool` constrain nothing.
- **Types that cross.** `Generators_core.core`/`generator` cross contention
  only: a generator holds no mutable state, so a rule body can read one it
  captured, but whether it is portable depends on the closures it was built
  from, which the template instance records. A record built from portable
  fields is portable, so each portable instance is compiler-checked with no
  cast. `Internal.test_case` crosses portability and contention: handles cross (see
  below), `test_aborted`/`draw_depth` are `Atomic.t`, and the first clone or
  pool installs a shared resource list in the `owned` atomic cell. The
  draw-name table and resource list use `Locked.t` (declared `value mod portable contended`
  in `locked.mli.in`; `protect`'s result type must cross since it leaves the
  lock). `Concurrent_rule.t.step` is
  `(test_case -> 'ctx @ local -> 'state @ contended -> unit) @@ portable`, so a
  concurrent rule body is portable, sees its state contended, and gets its
  context local (the adapter's record captures a task-local `Concurrent.t`);
  a rule written as a named function marks that parameter `(ctx @ local)`
  unless the context type crosses locality, as `unit` does. A sequential
  `Rule.t.step` has no modes, which is why the two rule types exist (OxCaml
  has no mode polymorphism to make one step serve both). `run_concurrent`
  takes `init:'state @ portable` and `concurrency:'ctx Concurrency.t @ local`;
  `Concurrency.t`'s field is
  `n:int -> (f:('ctx @ local -> int -> outcome) @ portable -> outcome list @ contended) @ local`
  (a contended array is unreadable, a contended list is not).
- **The trust boundary is `Ffi`, in two places.** (1) Every libhegel handle
  is `type handle = H of unit ptr [@@unboxed]`, declared
  `value mod portable contended` with `[@@unsafe_allow_any_mode_crossing]`
  under OxCaml (the attribute is not allowed on a type alias, hence the
  constructor); `handle_t` is a ctypes `view` so every `ptr void` in a C
  signature converts at the boundary and no wrapper call site changed.
  libhegel's threading contract (hegel.h "Threading") is what makes it true.
  (2) ctypes 0.24.0+ox has no mode annotations, so every binding is
  nonportable; the block at the end of `ffi.ml.in` asserts each exported
  value portable with `Obj.magic_portable`. Laundering `Ctypes` as a module
  does not work: its data values (`Ctypes.int` …) stay contended inside
  portable code. The only other launder is three `ipaddr` functions in
  `generators_combinators.ml.in`.
- **Concurrent core.** `run_concurrent_core` is the concurrent runner with the
  rules and invariants as lists of plain-data records (`Stateful.rule_info`,
  `Stateful.invariant_info`) and two local callbacks from the caller:
  `run_round` (run one round, return one outcome per worker) and
  `check_invariant i tc`. `run_machine` takes those invariant records and
  that `check_invariant`, not invariant closures, because the
  Async runner's invariants wait through the scheduler scope's local
  `Concurrent.t`. Local closures are passed down the step loops, not
  captured, and iteration uses `iteri_local` (`Stdlib.List.iteri` takes a
  global closure). `dispatch_round` is a `let%template` over
  `(m, c) = ((portable, contended), (nonportable, uncontended))` that takes a
  `spawn_join_n` function, not a `Concurrency.t`: templating the record would
  move the bare `Concurrency.t` name to the nonportable instance.
  `run_concurrent_internal` calls `(dispatch_round [@mode portable])
  concurrency.spawn_join_n`; the Async runner calls the bare nonportable one
  with its own `spawn_join_n conc` (`with_scope` + `spawn_onto_initial`,
  bodies waiting on Deferreds under `Monitor.try_with` so a failure stays with
  its worker). `init_worker_tcs` and `run_worker` are exported doc-hidden for
  it.
- **Runner shape.** `run_rules` is the shared rule loop (next rule from the
  engine, heading, block, rejection report), parameterized by a heading
  function, a `~ctx @ local` (`()` sequentially), and a
  `rule : int -> string * (test_case -> 'ctx @ local -> unit)` lookup so it
  serves both rule types; the body closure it hands `with_block` captures the
  local context, which is why `with_block` takes its callback `@ local` and
  frees with a match instead of `Fun.protect`. The `work` function in `run_concurrent_internal`
  is the portable worker body; it captures `rules : Concurrent_rule.t list`
  (a list, not an array: `Array.get` needs an uncontended array), the state
  machine handle, and the `@ portable` state; `dispatch_round` reads its
  clone from a `test_case list`. The capability is passed down to `loop`,
  not captured, so it may be local (`dispatch_round`'s parameter is
  annotated `@ local`, `LOCAL_CONCURRENCY`); `run_machine` does not use
  `Fun.protect` for the same reason, and the `run_machine` call in
  `run_concurrent_internal` is `[@nontail]` (`NONTAIL`) because its callback
  argument captures the local capability.
- **`Locked` under OxCaml** is `Capsule_prim.Data` + `Capsule_blocking_sync.Mutex`
  (`capsule0`, deps `basement` and `sexp_type` only). `protect` goes through
  `Data.iter` and an atomic cell because `Data.extract` wants a unique result,
  and it carries exceptions out before re-raising because raising under
  `with_lock` poisons the mutex (a pool must survive a failing `clone`).
- **Writing portable test/user code.** Inference order matters: a captured
  variable whose type is still a variable when the closure is checked is
  rejected, so annotate (`fun (n : int) -> …`, `fun tc (value : int Atomic.t)`,
  optional parameters `?(max_size : int option)`). Bookkeeping in rule bodies
  is `Atomic`, never `ref`. `Thread.yield`/`Thread.delay` are nonportable;
  use `Domain.cpu_relax`/`Caml_unix.sleepf`. Under `open Core`, `Atomic` is
  Core's and a different type: `module Atomic = Stdlib.Atomic`. A printer
  application is `(printer gen) v`. `Alcotest.fail` inside a rule body is
  nonportable; use `failwith`.
- **Building locally.** `dune build --build-dir _build_ox …` in the
  `5.2.0+ox` switch (delete `_build_ox` afterwards). The ox CI job installs
  `capsule0`, `concurrent`, and `parallel` from `../../.github/ocaml/oxcaml-ci.opam`, in
  the same `opam install` as the with-test deps (a second solver call can
  drop packages the first one installed). ocamlformat cannot parse OxCaml
  syntax: `.in` files are outside `dune fmt`, and `lib/compat/locked.capsule.ml` is
  in `.ocamlformat-ignore`.

## Key Patterns and Conventions

### Documentation

- All public types, functions, exceptions, and constants use `(** ... *)` doc comments for odoc
- `just docs` must build with zero warnings — this is enforced in CI
- Parameter descriptions live inline in the first sentence when names are self-explanatory

### Testing

- Every lib module has a corresponding `test/test_<module>.ml`
- All tests run against the real engine: the in-tree libhegel is dlopen'd
  in-process, so there are no fake engines. An engine divergence is fixed in
  `../../libhegel` (with a `libhegel/RELEASE/<slug>.md`) in the same PR, not worked
  around in the bindings. Some test names carry a historical `_e2e` suffix;
  it no longer signals a different harness
- `test/` must build under `-p hegel` (opam-repo-ci runs it): plain Alcotest
  functions calling `Hegel.run_hegel_test`, no `let%hegel_test`, no PPX beyond
  the `ppx_js_style` linter. White-box tests use the doc-hidden `(**/**)`
  re-export `Hegel.Internal`. Only `Generators`,
  `Stateful`, and the values/types directly under `Hegel` are documented API
- PPX E2E tests live under `ppx/test/`, attributed via `(package ...)` to
  `ppx_hegel_generator` (`test_ppx_derive.ml`) and `ppx_hegel_test`
  (`test_ppx_hegel_test.ml`) so `dune runtest -p <pkg>` runs them; each builds
  its own `Alcotest.test_case` list from the PPX-produced functions, same as
  any other consumer would. `ppx/test/expect_tests/` stays
  package-less and dev-only (`enabled_if (<> %{profile} release)`)
- 100% branch and line coverage is mandatory

### Error Handling

- `Internal.Assume_rejected` — raised by `assume false`; mapped to `mark_complete INVALID`
- `Internal.Stop_test` — raised when the engine signals StopTest (choice exhaustion); mapped to `mark_complete OVERRUN`
- `Hegel_ffi.Ffi.Usage_error` (re-exported as `Hegel.Usage_error`) — raised by `check_rc` on `HEGEL_E_INVALID_ARG`; `run_case` re-raises it untouched (no `mark_complete`, no shrinking), mirroring hegel-rust's `InvalidArgument` unwind. Generators therefore don't duplicate engine-side argument validation

### Typed Draws (no schema)

There is no CBOR schema layer. Each generator draws its value through a dedicated
typed FFI call (`Hegel_ffi.Ffi` / `Internal.generate_*`):
- `integers` → `generate_integer ~min_value ~max_value` (i64 bounds; OCaml native int fits)
- `booleans` → `generate_boolean 0.5 None`
- `floats` → `generate_float ~min_value ~max_value ~allow_nan ~allow_infinity ~exclude_min ~exclude_max ~smallest_nonzero_magnitude` (width 64; unbounded ends are ±infinity)
- `binary` → `generate_bytes ~min_size ~max_size`
- `text` / `characters` → build a text `string_generator` handle (codec / codepoint bounds / categories / include-exclude chars) then `generate_string`; surrogates auto-excluded
- `chars` → `generate_text` fixed to `min_size:max_size:1`, codepoints 0-0xFF (Latin-1), decoded via `String.get_utf_8_uchar` (a codepoint above 127 encodes to 2 UTF-8 bytes, so this can't just index byte 0) into a native `char` via `make_characters ~of_char ~sexp_of`
- `from_regex` / `emails` / `urls` / `domains` → the matching `string_generator_*` handle + `generate_string`
- `Temporal.*` → the temporal draws, each a `Leaf` over the matching `Ffi.generate_*` through `Internal.with_draw` (the stop guard). Each value type is a module (`Temporal.Date`, `Time`, `Datetime`, `Instant`, `Offset`, `Zoned_datetime`, `Duration`, `Span`) with `t`, `to_string` (the engine's `hegel_format_*` text; there is no OCaml formatter), `pp`, `sexp_of_t` (that text as an `Internal.raw_text` atom), `equal`, `compare` and `hegel_generator`; the option enums are polymorphic variants, turned into the engine's codes when the generator is built. `Ffi` is not instrumented, so everything with a branch lives here and is tested: `saturated` (an int outside a narrow C field goes in as the field's maximum, which the engine rejects, instead of wrapping to a valid value), the enum codes and masks, the kind and tag decoding, `Zone_source.raw_data` (zone data as fields to the flat `Temporal_types.Zone_data`), and `guarded`, which turns an exception in an oracle or loader callback into `Ffi.context_set_error` and a failure return, never an unwind into C. The configuration handles (date options; timezone, zoned and span specs) are built on a generator's first draw, validated with the engine's `_validate` call, and kept in the generator's `cell` (a `Locked` option, one per handle), so building a generator never loads libhegel, and an engine rejection (`HEGEL_E_INVALID_ARG` → `Usage_error`) is raised from every draw since a rejected handle is freed, not kept. A cell's handle is freed once the generator is collected, and a zone source's once nothing can reach the source (`Ffi.free_when_unreachable`; see Caller-owned handles for the lifetime rules). `Generators.Private.live_temporal_specs` and `live_zone_sources` count the handles built and not yet freed, for the tests of that, which make an engine call after `Gc.full_major` since that call is what frees. Two argument errors raise at construction: civil plus instant bounds together, and `zoned_datetimes ~zones:(zones …) ~source`. The process default source lives in a `Locked` cell (`None`, meaning the bundled database, until `set_default_zone_source`, which sets the engine's default under the same lock and returns the previous one); a generator reads it once, when it is built (`source_in_effect`), and every engine call is given an explicit source, so the engine's own default is never what decides. `Temporal.zones` stores its `zone_query` (defined in `generators_core`, source included) in the `Leaf`'s `zones` field; `zoned_datetimes` given such a leaf, or no `~zones`, makes one joint engine draw (`hegel_generate_zoned_datetime`), and given any other zone generator draws the name, then the wall time with `hegel_generate_zoned_datetime_for_zone` against `~source` or the default it read at construction, adding a hint about `~source` to the engine's error for a name the source lacks. A zone is its name: there is no zone record and no second query per draw. A loader set with `Zone_source.set_loader` is released when another replaces it, `remove_loader` removes it, or the engine drops the source after its handle and every spec built from it are freed. The engine interns the data of every distinct zone for the life of the process, so the public docs still say to make a source once, outside test bodies. The deprecated string `dates`/`times`/`datetimes` and `make_dates`/`make_times`/`make_datetimes` (`Generators_temporal.Legacy`, included into `Generators.Public`) are `map` + `with_printer` over the `Temporal` generators, formatting exactly as before
- `ip_addresses` → `generate_ipv4`/`generate_ipv6` raw bytes, rendered to strings by the `ipaddr` library (`Ipaddr.V4/V6.{of_octets_exn, to_string}`; RFC 5952 for v6)
- `sampled_from` → `generate_integer 0 (n-1)` then index into the values array
- `just` → a Leaf whose `draw` ignores the engine and returns the constant
- `one_of` / `optional` / tuples / `lists` / `hashmaps` → `Composite`/`CompositeList` cores that draw an index or drive the collection protocol, calling sub-generators' draws directly

`Internal.generate_string` builds a string-generator handle the first time a
parameter set (`string_generator_key`) is drawn from and keeps it, never freed,
in a process-wide table: 64 buckets chosen by `Hashtbl.hash`, each an `Atomic`
list of at most 4 entries. Building a handle costs over 1 µs, mostly in libhegel,
and `draw tc (text ())` creates a new generator value on every draw, so the cache
is keyed by parameters, not by generator value. Lookups take no lock, so
concurrent workers on several domains draw strings in parallel; a `Locked`
`Hashtbl` serialized them and made 4 workers 5× slower. The bucket array is an
`Immutable_array` (a dune `select` like `Locked`: `stdlib_stable`'s `iarray` under
OxCaml, so portable code can read it, and a plain array elsewhere). When a
bucket is full, or the compare-and-set loses a race, the handle is built, drawn
from and freed for that one draw.

### Coverage Rules

- 100% line coverage is mandatory on library code
- `scripts/check-coverage.py` parses `bisect-ppx-report summary` output
- Unreachable engine-contract violations use `failwith "..."` (tested via unit tests on the transform)
- Never add `[@coverage off]` (the OCaml `// nocov`) without explicit human permission
- Only the instrumented `hegel` library and the `hegel.jane` sublibrary are measured; the `hegel_ffi` bindings, examples, and PPX code are not

## Lessons Learned

### PPX Deriver Implementation

1. **PPX generates printable generators**: The deriver emits `sexp_of_<t>`
   (through ppx_sexp_conv's expander library). Records use
   `Ppx_internal.with_record_printer` to render named fields in observations.
   Other declarations and records with custom field-level S-expression
   attributes use `with_printer sexp_of_<t>`. Both yield a `(t, printable) generator` named by
   the quickcheck convention (`hegel_generator` for `t`,
   `hegel_generator_foo` otherwise). A field whose type cannot sexp needs
   `[@sexp.opaque]`; that is the one way bare deriving can fail to compile.
   (Earlier revisions emitted unprintable `<t>_generator` values drawn only
   with `draw_silent`.)

2. **PPX tests need a separate executable**: Because the PPX needs
   `(preprocess (pps ppx_hegel_generator))`, the test file using `[@@deriving hegel_generator]`
   must be in a separate `(test ...)` stanza from the main test suite. Both test
   executables are run by `dune runtest`.

3. **ppxlib.metaquot is essential**: The PPX uses `[%expr ...]` and `[%stri ...]`
   metaquot syntax for readable AST construction. This requires
   `(preprocess (pps ppxlib.metaquot))` in the PPX's own dune file.

4. **Scope resolution replaced runtime helpers**: Generated code resolves
   `list`/`option` (and every primitive) by unqualified name from
   `Hegel.Derive`, so the PPX needs no type table and `Hegel_jane.Derive` can
   shadow the defaults. (The name `Derive` previously held qualified runtime
   helpers; those were deleted once generated code stopped calling them, and
   the name was reused for the scope-resolution module.)

5. **Floats default to finite**: The PPX generates `floats ~allow_nan:false ~allow_infinity:false ()`
   to avoid NaN/infinity in derived types, which would cause issues in most user code.

### Documentation and Polish Stage

7. **Zero odoc warnings is enforced by fatal warnings in the dev profile**: the root
   `dune` file sets `(env (dev (odoc (warnings fatal))))`, so `dune build @doc` (and
   `just check-docs`) fails outright on any odoc warning (e.g. a bad reference), on cold
   and warm builds alike. (By default odoc warnings don't fail the build and dune's cache
   hides them on rebuilds; the recipe used to force a cold build by deleting
   `_build/default/_doc` and failing on any output, but that delete corrupted dune's
   incremental odoc state whenever sources had changed since the last doc build.) All lib
   modules must have
   `(** ... *)` doc comments on every public type, function, constant, and exception.
   References to non-public modules (e.g. `Internal`) must be code spans (`[Internal.note]`),
   not `{!...}` links — the target isn't in the doc tree, so the link can't resolve.

8. **odoc module-level comment must come first**: The module-level `(** ... *)` comment must appear
   before any `open` statements or definitions. odoc picks up only the first doc comment as the
   module doc. Comments placed after the first definition are treated as item-level docs.

9. **README under 200 lines**: The full API reference belongs in odoc comments, not the README.
   README should cover: what it is, installation, a quick-start example, a generator/combinator
   table, mention of the PPX deriver, project layout, and build commands. All API detail goes
   in `just docs` output.

10. **Getting Started tutorial in `docs/getting-started.md`**: Plain Markdown, not an odoc page.
    Reference it from README.md. Translate all Python library examples to idiomatic OCaml, adding
    short notes where the OCaml API differs (no decorator, no `.generate()` method, etc.).

11. **Five example programs cover the full surface area**: `basic_properties.ml` (primitives,
    assume, note), `collections.ml` (lists, map, flat_map, filter, sampled_from, hashmaps),
    `real_world.ml` (sorted-merge property test), `derived_types.ml` (PPX deriver),
    `higher_order.ml` (function generators). Each has a standalone `main`; derived_types needs
    a separate dune stanza with PPX preprocessing.

12. **opam not on PATH in shell spawned by `just`**: The `just` tool starts a fresh shell that
    does not source `.bashrc` or `.profile`, so the recipes `eval $(opam env)` themselves;
    `opam` itself must be on the PATH `just` inherits (CI puts the switch's `bin` there).

### Coverage and bisect_ppx

- **Raise usage errors with a literal `raise`, not a helper.** bisect_ppx marks
  a call in tail position only after it returns (to preserve tail calls), so a
  helper like `let usage_error msg = raise (Ffi.Usage_error msg)` leaves every
  call site uncovered even when tests hit it. `raise` itself is special-cased,
  so generators write `raise (Internal.Usage_error msg)`.

### Good-Taste Audit

13. **OCamlFormat is the authority on doc comment placement**: OCaml has two valid placements for
    documentation comments — before an item (`(** doc *) type t = ...`) or after it
    (`type t = ... (** doc *)`). Both are accepted by odoc. However, **OCamlFormat enforces the
    trailing form** for `type` and `exception` declarations — it will revert any "before" placement
    on format. Trust the formatter; do not fight it. Trailing doc comments after type/exception
    declarations are the OCamlFormat-canonical style.

14. **`_foo` naming convention**: In OCaml, a leading `_` on a name signals "intentionally unused"
    and suppresses the unused-variable warning. Using `_foo` for a module-level binding that IS
    used (e.g. `let _session = ...` that is referenced throughout the module) is misleading and
    confusing. Only use `_foo` or `_` for genuinely unused bindings. The exception is ppxlib's
    `let _deriver = Deriving.add ...` pattern, where the value IS intentionally unused (the
    registration side-effect is what matters). Avoid `_my_foo` — `_deriver` or `_` are cleaner.

15. **`_foo` used immediately after binding is a genuine bad taste**: `let _msg = ...` then
    `let pairs = extract_dict _msg` — where the `_msg` binding is immediately used — is wrong.
    The `_` prefix should only appear on bindings that are structurally required but whose value
    is intentionally discarded. If you access the value, drop the underscore prefix.

16. **Trailing `(** ... *)` docs after `and` declarations in mutually recursive types**: For
    `type t = ... and u = ...`, OCamlFormat places the trailing doc after each `and` clause, not
    before. This is consistent with the single-type case. Do not attempt to restructure these.

### Code Review (Greybeard Pass)

17. **`Option.fold` is idiomatic OCaml for option-with-default-accumulator**: The pattern
    `Option.fold ~none:acc ~some:(fun x -> Some x) opt` is the standard OCaml way to say
    "if Some, replace the accumulator; if None, keep it." Don't replace it with a match — bisect_ppx
    treats `Option.fold` as a single coverage point, but a match creates two branches, one of which
    may be hard to cover in tests.

18. **Shared test helpers belong in `test/test_helpers.ml`**: Any utility function used across
    multiple test modules (e.g. `contains_substring`) should live in a shared helper module listed
    in the dune `(modules ...)` stanza. This avoids copy-paste and ensures consistent behavior.

19. **Or-patterns in match arms for deduplication**: When two match arms do the same thing with
    minor variation, use `(Some (Dead _) | None) as entry -> ...` and dispatch on the bound
    variable inside the arm body. This is cleaner than duplicating the entire block.

20. **`dune-project` license must match the actual LICENSE file**: The `(license ...)` field
    in `dune-project` is propagated to the generated `.opam` file. If these disagree with
    the actual `LICENSE` file, downstream tooling (opam, GitHub license detection) will show
    conflicting information. Always check that the declared license matches the file.
