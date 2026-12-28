RELEASE_TYPE: patch

This patch fixes what a seed generates for a test case driven through clones (`hegel_test_case_clone`) that draw dates, times, datetimes, timestamps, offsets, durations or zoned datetimes. The rate at which those draws target their interesting values is one per test case, but it was drawn by whichever clone made the first such draw, from that clone's own random stream. The values of every clone therefore depended on which clone drew first, and with clones driven from threads a seed no longer fixed the test cases a run generates. The rate is now drawn with the test case's integer and float generation parameters, before any clone exists.

The test cases a given seed generates change once with this release. Stored database entries and reproduce blobs replay as before.
