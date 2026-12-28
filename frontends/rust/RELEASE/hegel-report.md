RELEASE_TYPE: minor

This release adds the `report` feature and its `hegel-report` binary. The binary summarises the records that the `observability` setting writes, from `.hegel/observed` or a directory you name. The summary covers what the run found, why test cases gave up, the features the generator produced, repeated inputs and timing. If an earlier run is in the same directory or in an `--against` directory, the report also shows what changed since that run.

`--agent` gives a short markdown summary and `--human` a full text report. `--brief`, `--full` and `--format text|md|json` choose the detail and format directly. You can also set the preset with the `HEGEL_REPORT` environment variable. The text and markdown layouts are minijinja templates. A directory given with `--templates` or `HEGEL_REPORT_TEMPLATES` overrides any of them.
