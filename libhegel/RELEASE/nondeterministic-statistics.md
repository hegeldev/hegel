RELEASE_TYPE: patch

This patch fixes `show_statistics` so the nondeterministic handling line only appears when the run used nondeterministic handling.

Unsatisfiable run errors now include the test function's name when the frontend supplies a test location.
