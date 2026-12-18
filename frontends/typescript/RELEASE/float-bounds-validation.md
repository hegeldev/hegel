RELEASE_TYPE: patch

This patch fixes `gs.floats()` to report an invalid-argument error instead of an internal engine error when exclusive bounds with `allowSubnormal: false` leave no valid float, and instead of returning `Infinity` or `-Infinity` for `minValueExclusive: Infinity` or `maxValueExclusive: -Infinity`.
