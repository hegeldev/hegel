RELEASE_TYPE: patch

This patch improves the performance of writing observability records to disk. Runs that cross midnight now write all records and the summary under the UTC date the run started.

This patch also reduces the number of test cases executed during shrinking.
