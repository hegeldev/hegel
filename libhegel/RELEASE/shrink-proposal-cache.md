RELEASE_TYPE: patch

This patch makes shrinking run the test function less often. A shrink candidate that ran out of data, or that the test read differently from how it was proposed, is now remembered, so proposing it again no longer runs the test.
