# Ported Hypothesis test suite

These tests are ported from Hypothesis's own test suite
(`hypothesis-python/tests` at Hypothesis 6.168.5) and run against the `hegel`
API: `@given(st.integers())` on `def test(x)` becomes `@hegel.test` on
`def test(tc)` with `x = tc.draw(gs.integers())`, and so on.

Conventions:

- Tests of Hypothesis internals (`hypothesis.internal.*`, conjecture, the
  shrinker, the database backend, ghostwriter, extras) and of
  features Hegel does not have (`deadline`, `find`, `.example()`, `@seed`,
  `shared`, `randoms`, `Bundle`-specific stateful features, ...) are not
  ported; each file notes what was dropped from the original and why.
- Matching Hypothesis is not a goal. A test of behaviour Hegel has but does
  differently is rewritten to assert what Hegel does, or dropped (with a note)
  when the behaviour is Hypothesis-specific, such as its message wording. Only
  genuine engine bugs found this way are opened as issues against the
  repository.
- `common/` holds the helpers the tests share: `debug.minimal` and friends
  search a generator by running a Hegel test, and `utils.capture_out` collects
  Hegel's output.

`just python::check-coverage` includes these ports except for tests marked
`slow`. The full check and CI run those separately with `just python::check-slow`.
Use `just python::check-hypothesis-port` to run the ports alone.
