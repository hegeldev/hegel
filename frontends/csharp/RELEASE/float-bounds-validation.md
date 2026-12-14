RELEASE_TYPE: patch

This patch fixes `Floats()` and `Doubles()` to report an invalid-argument error instead of an internal engine error when exclusive bounds with `AllowSubnormal(false)` leave no valid float.
