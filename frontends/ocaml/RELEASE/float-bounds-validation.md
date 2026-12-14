RELEASE_TYPE: patch

This patch fixes `floats` to fail with an invalid-argument error when `~exclude_min:true` on `infinity` or `~exclude_max:true` on `neg_infinity` leaves no valid float.
