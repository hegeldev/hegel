RELEASE_TYPE: patch

This patch adds `hegel_run_add_observation_info`, which adds a frontend's own `info` record, with a title and JSON content, to a run's observations at any point of the run. Observation metadata from `hegel_test_case_set_observation_metadata` also accepts a `coverage` value, which the engine writes to the record's `metadata.coverage`.
