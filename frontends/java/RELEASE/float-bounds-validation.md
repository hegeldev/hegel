RELEASE_TYPE: patch

This patch fixes `floats()` and `doubles()` to report an invalid-argument error instead of an internal engine error when exclusive bounds with `allowSubnormal(false)` leave no valid float.
