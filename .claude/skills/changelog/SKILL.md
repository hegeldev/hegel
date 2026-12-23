---
name: changelog
description: "Changelog style guide for writing release files (<component>/RELEASE/<slug>.md). Use when creating or reviewing a release file, writing changelog entries, or preparing a PR that needs release notes."
---

# Changelog Style Guide

This guide describes the style for writing release files in the Hegel monorepo: `<component>/RELEASE/<slug>.md`, one per pull request, named after the change (`frontends/rust/RELEASE/pool-iter.md`). The old single `<component>/RELEASE.md` conflicts between pull requests in the merge queue and is refused by CI. The style is modeled on the [Hypothesis changelog](https://hypothesis.readthedocs.io/en/latest/changes.html).

## Which release file to write

Each separately versioned component has its own `RELEASE/` directory and changelog:

- **`frontends/rust/RELEASE/<slug>.md`** feeds `frontends/rust/CHANGELOG.md` and documents changes to the Rust frontend (the `hegeltest` and `hegeltest-macros` crates).
- **`frontends/python/RELEASE/<slug>.md`** feeds `frontends/python/CHANGELOG.md` and documents changes to the Python frontend (the `hegeltest` package on PyPI, imported as `hegel`). Code examples there are Python, with `gs.` for `hegel.generators`.
- **`frontends/typescript/RELEASE/<slug>.md`** feeds `frontends/typescript/CHANGELOG.md` and documents changes to the TypeScript frontend (the `@hegeldev/hegel` package on npm). Code examples there are TypeScript, with `gs.` for `@hegeldev/hegel/generators`.
- **`frontends/cpp/RELEASE/<slug>.md`** feeds `frontends/cpp/CHANGELOG.md` and documents changes to the C++ frontend (the `hegel` CMake library). Code examples there are C++, with `gs::` for `hegel::generators`.
- **`frontends/java/RELEASE/<slug>.md`** feeds `frontends/java/CHANGELOG.md` and documents changes to the Java frontend (the `dev.hegel:hegel`, `dev.hegel:hegel-jna` and `dev.hegel:hegel-lowlevel` artifacts on Maven Central). Code examples there are Java, with the static factories of `dev.hegel.Generators`.
- **`frontends/ocaml/RELEASE/<slug>.md`** feeds `frontends/ocaml/CHANGELOG.md` and documents changes to the OCaml frontend (the `hegel` opam package and its `ppx_hegel_generator` / `ppx_hegel_test` PPXes). Code examples there are OCaml, with `open Hegel` in scope (`integers ()`, `Stateful.run`, `let%hegel_test`).
- **`frontends/go/RELEASE/<slug>.md`** feeds `frontends/go/CHANGELOG.md` and documents changes to the Go frontend (the `hegel.dev/go/hegel` module). Code examples there are Go, using the package as `hegel` (`hegel.Draw(ht, hegel.Integers(0, 100))`).
- **`libhegel/RELEASE/<slug>.md`** feeds `libhegel/CHANGELOG.md` and documents changes to the libhegel engine and its C ABI (`hegeltest-c`).

Write the file for each component your change affects; a PR affecting several writes one in each, in the same format, and a PR writes one file per component (several pending files for one component, from different PRs, are combined into one release with the largest `RELEASE_TYPE` among them). The components carry **independent version numbers**: a change can be breaking for one without being breaking for another (a breaking C ABI change is a `minor` bump for libhegel but, for a frontend, only a `patch` to rebuild and republish against the new engine). Each release file picks its own `RELEASE_TYPE` for its own component's version. Each release is tagged separately as `<path>/<version>` — `frontends/rust/<version>`, `frontends/python/<version>`, `frontends/typescript/<version>`, `frontends/cpp/<version>`, `frontends/java/<version>`, `frontends/ocaml/<version>`, `frontends/go/v<version>` (Go module versions carry a `v`) and `libhegel/<version>`; the libhegel tag gets a GitHub release (titled `libhegel v<version>`, carrying the binaries), so its release file's body is also that release's notes, the OCaml tag gets one carrying the opam source tarball, with the OCaml release file's body as its notes, and the Go tag gets one (titled `Hegel for Go v<version>`) with the Go release file's body as its notes.

Every frontend ships the engine (`hegeltest` pins `hegeltest-c` exactly; the Python wheels compile libhegel in; the npm platform packages, the Java jars, the opam tarball and the Go module's release commit carry the libhegel binaries; the C++ build compiles the in-tree libhegel), so every libhegel release drags every frontend along with at least a patch bump to rebuild and republish. That rebuild is just an engine bump — not a user-facing frontend change — so it does not need a frontend release file: when a PR ships a `libhegel/RELEASE/<slug>.md` and no frontend one, the release process auto-generates the frontend entry ("This release updates the `hegeltest-c` dependency to (the new libhegel version)." for Rust, "This release updates the bundled libhegel engine to (the new libhegel version)." for Python, TypeScript, C++, Java, OCaml and Go). The OCaml and Java frontends release weekly rather than on merge, so for them the generated entry is a release file, `frontends/<frontend>/RELEASE/libhegel.md`, that waits for the Monday release with the rest.

**Whether to rely on that autogenerated entry or write a real frontend release file is a judgment call — it cannot be checked automatically; you (or the user) have to decide by looking at what the change actually does.** If the PR makes any user-facing change to a frontend (an engine fix that changes what a Python test observes counts), write a real release file for that frontend describing it rather than leaning on the autogenerated engine-bump line. If the frontend only picks up the new engine, leave its file out and let the entry autogenerate.

The CI check (`release.py check`) is only a backstop for the mechanical cases, not the arbiter of that judgment: it requires a `libhegel/RELEASE/<slug>.md` when `libhegel/src/` changes, and a frontend's release file when that frontend's shipped code changes (`frontends/rust/src/` or `frontends/rust/macros/`; `frontends/python/src/`, `frontends/python/python/hegel/`, its `Cargo.toml` or `pyproject.toml`; `frontends/typescript/src/` or its `package.json`; `frontends/cpp/src/`, `frontends/cpp/include/`, `frontends/cpp/cmake/` or its `CMakeLists.txt`; the Java frontend's `shared/src/main/`, a module's `src/main/` or any of its `pom.xml` files; `frontends/ocaml/lib/`, `ppx/`, `template/` or its `dune-project`; anything under `frontends/go/`, since a Go module ships every file in its directory, tests and docs included) *without* an accompanying libhegel release file in the same PR (where there would be no entry to autogenerate from); a libhegel release file that is already on main from another PR does not count. When libhegel is releasing, it leaves the autogenerate-or-not choice to you. A pull request that should not release at all, such as a test-only change to the Go frontend, can carry the `skip release` label instead of a release file.

## Choosing `RELEASE_TYPE`

Every component is currently zerover (`0.x.y`), so the usual semver mapping does **not** apply. While we are pre-1.0:

- **`patch`** — Bug fixes, internal changes, **and new features / non-breaking API additions**. The default choice.
- **`minor`** — **Breaking changes only.** Any change that requires users to update their code (renamed/removed APIs, changed signatures, behavior changes that could break downstream tests) is a minor bump.
- **`major`** — Not used while we are zerover. Reserve for the eventual 1.0 and beyond.

If you find yourself reaching for `minor` because the change feels "big," check whether it actually breaks any caller. A large new feature that adds API surface without removing or changing existing behavior is still a `patch`.

## Opening sentence pattern

Every entry should open with a sentence that signals the scope and nature of the change:

- **Patch (fixes, improvements, new features):** Start with `"This patch ..."`
- **Minor (breaking changes):** Start with `"This release ..."` and explain migration
- **Tiny internal-only changes:** A bare sentence is fine — `"Internal refactoring."` or `"Clean up some internal code."`

The opening verb should tell the reader what *kind* of change this is:

| Change type | RELEASE_TYPE | Opening pattern |
|---|---|---|
| Bug fix | `patch` | `"This patch fixes ..."` or `"Fix ..."` |
| New feature | `patch` | `"This patch adds ..."` |
| Improvement | `patch` | `"This patch improves ..."` |
| Performance | `patch` | `"This patch improves the performance of ..."` or `"Optimize ..."` |
| Deprecation | `minor` | `"This release deprecates ..."` |
| Breaking change | `minor` | `"This release changes ..."` (then explain migration) |
| Internal-only | `patch` | `"Internal refactoring."` / `"Refactor some internals."` / `"Clean up some internal code."` |

## Describe the user impact, not the implementation

Bad: `"Refactored the shrinker's pass scheduling to skip dormant passes."`

Good: `"This patch improves the performance of shrinking, particularly for tests that are slow to run. Shrinking now spends less time re-running simplification passes that have stopped making progress."`

For **bug fixes**, describe the bug (what went wrong from the user's perspective), not just "fixed a bug":

Bad: `"Fix bug in failure database replay."`

Good: `"Fix failure database replay. Failures saved in the database are now correctly replayed at the start of the next run, instead of being silently skipped."`

## Length calibration

- **Internal-only changes:** 1 sentence. (`"Refactor some internals."`)
- **Simple bug fixes:** 1-3 sentences. Describe the bug and what changed.
- **New features:** 1-2 short paragraphs. Describe what it does and why it's useful.
- **Breaking changes / API changes:** Multiple paragraphs. Include before/after code examples and migration guidance.

Don't pad entries. If a change can be described in one sentence, use one sentence.

## Code examples

Include fenced code blocks for:
- New API features (show usage)
- Breaking changes (show before/after)
- Anything where seeing the code is clearer than describing it

Don't include code blocks for bug fixes or internal changes.

## References

- Reference GitHub issues when relevant: `([#123](https://github.com/hegeldev/hegel/issues/123))`
- Reference previous versions when building on prior work
- Reference related libraries/specs when relevant

## Tone

- Third person, present tense for describing behavior
- Professional but conversational — be direct, not formal
- Honest about uncertainty: `"This should improve performance"`, `"We expect this to..."`, `"In some cases this may..."`
- It's okay to briefly explain *why* a change was made if the motivation isn't obvious

## Things to avoid

- No emojis
- No bullet lists for single-topic entries (use them for multi-topic entries like API cleanups)
- No commit hashes or PR numbers in the text (issue numbers are fine)
- Don't describe the implementation when you can describe the effect
- Don't use vague language like `"various improvements"` — be specific about what changed
- Don't add marketing language or hype

## Examples

**Good patch (bug fix):**
```
RELEASE_TYPE: patch

This patch fixes `generators::hashsets` generating duplicate elements in rare cases when the element generator had a very small output space.
```

**Good patch (internal):**
```
RELEASE_TYPE: patch

Internal refactoring of the failure database code.
```

**Good patch (new feature):**
```
RELEASE_TYPE: patch

This patch adds support for `HealthCheck`. A health check is a proactive error raised by Hegel when we detect your test is likely to have degraded testing power or performance. For example, `FilterTooMuch` is raised when too many test cases are filtered out by the rejection sampling of `.filter()` or `assume()`.

Health checks can be suppressed with the new `suppress_health_check` setting.
```

**Good minor (breaking change):**
```
RELEASE_TYPE: minor

This release changes `self` in `#[invariant]` from an immutable reference to a mutable reference:

\```rust
# before
fn my_invariant(&self, ...) {}

# after
fn my_invariant(&mut self, ...) {}
\```

This will require updating your invariant signatures, but should be strictly more expressive.
```
