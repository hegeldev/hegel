RELEASE_TYPE: patch

This patch fixes `gs::floats()` to report an invalid-argument error instead of an internal engine error when exclusive bounds with `allow_subnormal = false` leave no valid float, and instead of returning `+inf` or `-inf` when `min_value_exclusive` is `+inf` or `max_value_exclusive` is `-inf`.
