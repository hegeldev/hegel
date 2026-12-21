RELEASE_TYPE: patch

This patch adds the `observability` and `observability_phases` settings. `Settings::observability` takes the new `Observability` type (or an `Option<String>` directory) and writes a JSON Lines record of each observed test case, plus the run statistics, to `.hegel/observed` or a directory of your choice. `Settings::observability_phases` chooses which phases' test cases are recorded, `Phase::Generate` and `Phase::Target` by default.

Both settings can also be set in `hegel.toml` and through the `HEGEL_OBSERVABILITY` and `HEGEL_OBSERVABILITY_PHASES` environment variables, which a `Settings` value previously ignored.

The new `hegel::observability` module delivers the same records in memory. `add_listener` registers a closure for runs on the current thread and `add_global_listener` one for runs on every thread; each returns a guard that removes the listener when dropped. Listeners receive records whether or not the `observability` setting writes files.

Each observed test case's record now lists its printed draws under `arguments`, keyed by the name the draw is printed under, and times each draw under `generate:<name>` in `timing`. Draws made through a clone of the test case, including from other threads, are recorded with the rest of the case.

A draw's argument is JSON when its generator can describe the value: integers, floats, booleans, strings, and the collections, tuples and optionals built from them, so `{"x": 5, "xs": [1, 2]}`. Other values, such as those from `map`, are recorded as their printed representation (`{"point": "Point { x: 1, y: 2 }"}`). A custom generator can describe its values by implementing the new `Generator::observation_json` method, which returns a `hegel::observability::ObservationJson`.
