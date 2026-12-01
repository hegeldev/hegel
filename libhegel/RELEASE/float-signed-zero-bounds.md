RELEASE_TYPE: patch

This patch fixes a wrong bounds check in `hegel_generate_float` which failed with an internal error on the range `[0.0,-0.0]`. It is now rejected with `HEGEL_E_INVALID_ARG`.
