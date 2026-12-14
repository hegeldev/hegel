RELEASE_TYPE: patch

This patch fixes `hegel.Draw` with `hegel.Floats[float64]()` (or `float32`) to fail with an invalid-argument diagnostic instead of returning `+Inf` or `-Inf` when `ExcludeMin()` on `+Inf` or `ExcludeMax()` on `-Inf` leaves no valid float.
