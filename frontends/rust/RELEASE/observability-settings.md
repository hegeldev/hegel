RELEASE_TYPE: patch

This patch adds the `observability` and `observability_phases` settings. `Settings::observability` takes the new `Observability` type (or an `Option<String>` directory) and writes a JSON Lines record of each observed test case, plus the run statistics, to `.hegel/observed` or a directory of your choice. `Settings::observability_phases` chooses which phases' test cases are recorded, `Phase::Generate` and `Phase::Target` by default.

Both settings can also be set in `hegel.toml` and through the `HEGEL_OBSERVABILITY` and `HEGEL_OBSERVABILITY_PHASES` environment variables, which a `Settings` value previously ignored.
