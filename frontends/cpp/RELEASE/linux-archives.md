RELEASE_TYPE: patch

This release adds prebuilt C++20 packages for Linux amd64 and arm64.
Each archive includes the matching engine and a CMake package. Set
`CMAKE_PREFIX_PATH` to the extracted directory and use `find_package(hegel REQUIRED)`
to link against `hegel::hegel` without installing Rust.
