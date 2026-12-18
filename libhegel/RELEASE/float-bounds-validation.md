RELEASE_TYPE: patch

This patch fixes `hegel_generate_float` to return `HEGEL_E_INVALID_ARG` when `smallest_nonzero_magnitude` or exclusive infinite bounds (`exclude_min` on `+inf`, `exclude_max` on `-inf`) leave no valid float.
