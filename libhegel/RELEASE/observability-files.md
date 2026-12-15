RELEASE_TYPE: patch

This patch improves the performance of writing observability records to disk. Runs that cross midnight now write all records and the summary under the UTC date the run started.

Hegel also skips more redundant test cases during shrinking and can find smaller integers when the values that trigger a failure fall into separate ranges.
