RELEASE_TYPE: patch

Fixes a wrong bounds check in `hegel_generate_float` which failed with an internal error on the range `[0.0,-0.0]`. Now rejected with `HEGEL_E_INVALID_ARG` using the existing `sign_aware_lte` helper
