# Python frontend

Hegel for Python: the `hegeltest` package on PyPI, imported as `hegel`. The engine in `../../libhegel` is compiled into a pyo3 extension module, `hegel._native` (`src/*.rs`, the `hegel-python` crate, a member of the root Cargo workspace); the Python package lives in `python/hegel/`, and `tests/hypothesis_port/` is Hypothesis's own test suite ported to the Hegel API (see its README for the conventions). Repo-wide conventions are in the root `AGENTS.md`.

## Commands

```bash
just python::setup                  # create .venv (uv) and build the extension (maturin develop)
just python::build                  # rebuild the extension (every test recipe does this first)
just python::test tests/test_x.py   # run some tests (pytest arguments pass through)
just python::format                 # ruff format + fix (cargo fmt runs from the root justfile)
just python::docs                   # build the documentation site (Sphinx, warnings are errors)
just python::check                  # everything CI checks for this frontend
```

`just python::check` runs `check-lint` (ruff, mypy), `check-coverage` and `check-slow`. Every recipe that imports `hegel` (`test`, `check-tests`, `check-coverage`, `check-slow`, `check-hypothesis-port`, `docs`) first runs `build` (`maturin develop --uv`, incremental), so it never tests an extension built from older `src/` or libhegel; a bare `uv run pytest` does not. `cargo fmt`, `cargo clippy` and `just check-release-script` cover the Rust half from the root. Plain cargo commands run from this directory use the interpreter in `.venv` (see `.cargo/config.toml`), so run `just python::setup` first.

## Rules

- **Coverage is 100%.** `just python::check-coverage` requires full line and branch coverage of `python/hegel` from `tests/`, including the ported Hypothesis suite. Tests marked `slow` run separately without coverage in `just python::check-slow`. Cover new code with tests, and restructure code that seems unreachable so that it is not (see the `coverage` skill). Never add a `# nocov` or any other coverage exclusion without explicit human permission, as the root `AGENTS.md` says. Code that only some Python versions reach is marked `# unreachable on py3.X`, which excludes it only when `check-coverage` runs on 3.X; that marker is a coverage exclusion too, and needs the same permission.
- **Matching Hypothesis is not a goal.** The API is modelled on Hypothesis's, but where Hegel behaves differently that is not a bug: don't add workarounds, xfails or engine changes to bring it in line. The ported suite (`tests/hypothesis_port/`) asserts what Hegel does, and drops tests of behaviour Hegel doesn't share.
- **Engine divergences are not worked around.** When libhegel behaves differently from what Python's `re` would do, open an issue against this repository and mark the affected test `xfail` (strict, so it flags when the engine is fixed), instead of papering over it in the bindings. The fix belongs in the engine, which lives in this repository: fix it in `../../libhegel` (with a `libhegel/RELEASE/<slug>.md`) and remove the xfail in the same PR, closing the issue.
- **Every PR that changes what ships needs a release file here**, as `RELEASE/<slug>.md` named after the change. That means any change to `src/`, `python/hegel/`, `Cargo.toml` or `pyproject.toml`. See the root `CONTRIBUTING.md` for the format and the semver rules (on 0.x, breaking changes are `minor`, everything else `patch`). CI checks this (`.github/scripts/release.py check`); on merge to main the release job bumps the version, moves the text into `CHANGELOG.md`, tags `frontends/python/<version>`, builds wheels for Linux (x86-64, ARM64), Apple-silicon macOS and Windows (x86-64, ARM64) plus an sdist, and publishes them to PyPI. A libhegel release re-releases this frontend too, with an auto-generated engine-bump entry unless the PR writes a release file here.
- **The documentation is in `docs/`**, a Sphinx site in MyST Markdown (the autodoc pages in `docs/reference/` are reStructuredText) published on Read the Docs from `.readthedocs.yaml`. The API reference is generated from the docstrings, which are reStructuredText. A change to user-facing behaviour updates the docstrings and any page describing it, and the examples in the pages are ones that have been run.
- **The version lives in `Cargo.toml` only.** `pyproject.toml` declares it dynamic (maturin reads Cargo.toml) and `hegel.__version__` reads the installed metadata. Don't edit it by hand; the release job does.
- **The engine is always the in-tree libhegel.** There is no pin to bump: `Cargo.toml` depends on `../../libhegel` by path, and the sdist bundles it.

## Gotchas

- The crate has no Rust tests and is excluded from the Rust coverage and minimal-versions runs; its tests are the pytest suite, which exercises every binding.
- The default profile of both test suites (`tests/conftest.py`, `tests/hypothesis_port/conftest.py`) suppresses the `too_slow` health check, as the engine's `ci` profile does: it measures wall-clock time, so a stalled CI runner trips it on a test that did nothing slow. A test of `too_slow` itself enables it with `suppress_health_check=()`.
- `_native.pyi` is the type stub for the extension; keep it in step with `src/` or mypy's view of the package drifts.
- The extension is built with `pyo3/extension-module` only through maturin (`pyproject.toml`); plain `cargo test`/`cargo clippy` link against the interpreter instead, which is why `cargo test --workspace --all-features` excludes this crate.
