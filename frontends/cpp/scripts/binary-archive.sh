#!/usr/bin/env bash
set -euo pipefail

mkdir -p "$1"
output=$(cd "$1" && pwd)
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
case $(uname -m) in
    x86_64) arch=amd64 ;;
    aarch64|arm64) arch=arm64 ;;
    *) echo "Unsupported architecture: $(uname -m)" >&2; exit 1 ;;
esac
cmake -S . -B "$work/build" -DCMAKE_BUILD_TYPE=Release \
    -DHEGEL_BUILD_TESTS=OFF -DCMAKE_INSTALL_LIBDIR=lib
cmake --build "$work/build" --parallel 4
version=$(sed -n 's/^CMAKE_PROJECT_VERSION:STATIC=//p' "$work/build/CMakeCache.txt")
platform=$(uname -s | tr '[:upper:]' '[:lower:]')
name="hegel-cpp-${version:?}-$platform-$arch"
prefix="$work/$name"
cmake --install "$work/build" --prefix "$prefix"
cp README.md LICENSE "$prefix/"
cp "$work/build/_deps/reflectcpp-src/LICENSE" "$prefix/LICENSE.reflect-cpp"
cp -R examples "$prefix/"
if [[ $platform == linux ]]; then
    {
        cmake --version
        "${CXX:-c++}" --version
        dpkg-query -W libc6 libstdc++6
    } > "$prefix/build-versions.txt"
fi
tar -czf "$output/$name.tar.gz" -C "$work" "$name"
cd "$output"
sha256sum "$name.tar.gz" > "$name.tar.gz.sha256"
