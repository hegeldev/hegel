#!/usr/bin/env bash
set -euo pipefail

if command -v cargo || command -v rustc; then
    echo "The consumer image must be free of Rust tools" >&2
    exit 1
fi
cd /archives
sha256sum --check hegel-cpp-*.tar.gz.sha256
set -- hegel-cpp-*.tar.gz
test "$#" -eq 1
archive=$1
work=$(mktemp -d)
tar -xzf "$archive" -C "$work"
cd "$work"
mv "${archive%.tar.gz}" relocated
for file in README.md LICENSE LICENSE.reflect-cpp build-versions.txt lib/libhegel.a lib/libhegel_c.so; do
    test -s "relocated/$file"
done
export CMAKE_PREFIX_PATH="$work/relocated"
cmake -S relocated/examples/basic -B build -DCMAKE_CXX_COMPILER=g++-13
cmake --build build
ldd build/example | grep -F "libhegel_c.so => $CMAKE_PREFIX_PATH/lib/libhegel_c.so"
./build/example
