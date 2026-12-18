RELEASE_TYPE: patch

This patch fixes `generators::floats()` to report an invalid-argument error instead of an internal engine error when exclusive bounds and `allow_subnormal(false)` leave no valid float.
