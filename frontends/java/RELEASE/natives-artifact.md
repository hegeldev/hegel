RELEASE_TYPE: patch

This release moves the bundled libhegel engine out of the `dev.hegel:hegel` and `dev.hegel:hegel-jna` jars into a new artifact, `dev.hegel:hegel-natives`, which both depend on. Each release previously published the engine for every platform twice, once in each jar.

Nothing changes for a build that depends on `dev.hegel:hegel` or `dev.hegel:hegel-jna`: Maven and Gradle fetch `hegel-natives` as a transitive dependency. A build that copies the Hegel jar by hand, or excludes transitive dependencies, must now include `hegel-natives` as well, or set `HEGEL_LIBHEGEL_PATH`.
