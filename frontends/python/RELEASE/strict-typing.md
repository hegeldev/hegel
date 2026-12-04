RELEASE_TYPE: patch

This patch tightens the type annotations across `hegel` and `hegel.generators` so strict type checkers (`mypy --strict`, `pyright` in strict mode) preserve types through generators, combinators, decorators, and stateful pools:

- `Generator[T]` is now covariant in `T`, `nothing()` returns `Generator[Never]`, and `Generator.filter()` accepts predicates returning any truthy value (such as `str.strip`).
- `Generator.__or__`, `one_of()`, `sampled_from()`, `dicts()`, `fixed_dicts()`, `tuples()`, `lists(unique_by=...)`, `iterables(unique_by=...)`, `from_regex()`, `ip_addresses()`, `from_type()`, and `builds()` now preserve element, key/value, tuple, and return types instead of collapsing to `Any`.
- `@hegel.composite`, `@hegel.test`, `@hegel.main`, `@hegel.rule`, `@hegel.invariant`, `Machine.rule()`, and `Machine.invariant()` now preserve parameter and function signatures.
- `Pool` and `ConcurrentPool` are now generic (`Pool[T]`, `ConcurrentPool[T]`), and `TestCase.reject()` is annotated as `NoReturn`.
