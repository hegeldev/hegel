> [!IMPORTANT]
> We're excited you're checking out Hegel! Hegel is in beta, and we'd love for you to try it and [report any feedback](https://github.com/hegeldev/hegel/issues/new).
>
> As part of our beta, we may make breaking changes if it makes Hegel a better property-based testing library. If that instability bothers you, please check back in a few months for a stable release!
>
> See https://hegel.dev/compatibility for more details.

# Hegel for C++

* [Documentation](https://hegel.dev/cpp)
* [Website](https://hegel.dev)

Hegel is a property-based testing library for C++. Hegel is based on [Hypothesis](https://github.com/hypothesisworks/hypothesis), using [libhegel](https://github.com/hegeldev/hegel/tree/main/libhegel), Hegel's native engine.

## Installation

### Prebuilt packages for Linux

Choose the `linux-amd64` (x86-64) or `linux-arm64` (AArch64) archive and its
`.sha256` file from the same [C++ release](https://github.com/hegeldev/hegel/releases).
The supported build and runtime environment is Ubuntu 24.04 with GCC 13,
the default C++11 ABI of libstdc++6 (GCC 14 runtime), glibc 2.39 and CMake 3.28.
Each archive lists the tool and library versions in `build-versions.txt`.
It includes the static C++ library, reflect-cpp, the matching
shared engine, headers, CMake files and examples.

In a directory containing just the two downloaded files, verify the checksum
before extracting.

```sh
sha256sum --check hegel-cpp-*-linux-*.tar.gz.sha256 &&
  tar -xzf hegel-cpp-*-linux-*.tar.gz
mkdir -p "$HOME/opt"
mv hegel-cpp-*-linux-*/ "$HOME/opt/hegel"
export CMAKE_PREFIX_PATH="$HOME/opt/hegel"
cmake -S "$CMAKE_PREFIX_PATH/examples/basic" -B build -DCMAKE_CXX_COMPILER=g++-13
cmake --build build
./build/example
```

To use Hegel in your own C++20 project, add these lines to `CMakeLists.txt`
after `add_executable`. Replace `your_target` with the name of your executable.

```cmake
find_package(hegel REQUIRED)
target_link_libraries(your_target PRIVATE hegel::hegel)
```

Set `CMAKE_PREFIX_PATH` to the extracted Hegel directory before configuring
your project. By default, CMake records the path to Hegel's shared engine
in the executable so it can find the engine at runtime. If you move Hegel,
update `CMAKE_PREFIX_PATH` and rebuild in a new build directory.

### Build from source

Hegel builds with a C++20 compiler, and a project using it needs C++20 too, unless the library is configured with `-DHEGEL_REFLECTION=OFF`: that drops `hegel::generators::default_generator`, and a C++17 project can then use it.

To install with CMake, add this to your `CMakeLists.txt` (CMake 3.14+ required):

```cmake
include(FetchContent)
FetchContent_Declare(
    hegel
    GIT_REPOSITORY https://github.com/hegeldev/hegel.git
    GIT_TAG frontends/cpp/0.18.10
    SOURCE_SUBDIR frontends/cpp
    GIT_CONFIG lfs.fetchexclude=website
)
FetchContent_MakeAvailable(hegel)

target_link_libraries(your_target PRIVATE hegel::hegel)
```

Older source releases that do not define `hegel::hegel` use `hegel` instead.

The repository also holds the hegel.dev website, whose images and generated
API references are stored in Git LFS. `GIT_CONFIG lfs.fetchexclude=website`
stops a machine with git-lfs installed from downloading them; the build never
needs them.

To fetch a release without git, use its source archive, which holds only the
library and libhegel. The declaration is otherwise the same:

```cmake
set(HEGEL_VERSION 0.18.10)
FetchContent_Declare(
    hegel
    URL https://github.com/hegeldev/hegel/releases/download/frontends/cpp/${HEGEL_VERSION}/hegel-cpp-${HEGEL_VERSION}.tar.gz
    SOURCE_SUBDIR frontends/cpp
)
```

The archive's SHA-256, for `URL_HASH`, is in the `.sha256` file beside it on
the [release](https://github.com/hegeldev/hegel/releases).

The library lives in the [hegeldev/hegel](https://github.com/hegeldev/hegel)
repository next to [libhegel](https://github.com/hegeldev/hegel/tree/main/libhegel),
Hegel's native engine, which the build compiles with `cargo` (a Rust
toolchain from [rustup](https://rustup.rs)) and links. To link a libhegel
built elsewhere instead, so that no Rust toolchain is needed, pass
`-DHEGEL_LIBHEGEL_LIBRARY=/path/to/libhegel_c.<ext>`.
Each [libhegel release](https://github.com/hegeldev/hegel/releases) carries
prebuilt libraries; the [libhegel README](https://github.com/hegeldev/hegel/blob/main/libhegel/README.md)
lists the platforms.

## Quickstart

Here's a quick example of how to write a Hegel test:

```cpp
#include <hegel/hegel.h>
#include <algorithm>
#include <stdexcept>
#include <vector>

namespace gs = hegel::generators;

std::vector<int> my_sort(std::vector<int> ls) {
    std::sort(ls.begin(), ls.end());
    ls.erase(std::unique(ls.begin(), ls.end()), ls.end());
    return ls;
}

HEGEL_TEST(sort_agrees_with_std_sort)(hegel::TestCase& tc) {
    auto vec1 = tc.draw("vec1", gs::vectors(gs::integers<int>()));
    auto vec2 = my_sort(vec1);
    std::sort(vec1.begin(), vec1.end());
    if (vec1 != vec2) {
        throw std::runtime_error("sort mismatch");
    }
}

int main() {
    sort_agrees_with_std_sort();
    return 0;
}
```

`HEGEL_TEST` defines the test as a plain function you can invoke from `main()`
or from any test framework, and names the test in Hegel's example database so
failures found in one run are replayed first in the next. (You can also call
`hegel::test(callback, settings)` directly.)

This test will fail! Hegel will produce a minimal failing test case for us:

```
auto vec1_1 = std::vector<int>{0, 0};

To reproduce this failure, add this line above HEGEL_TEST(sort_agrees_with_std_sort):
    HEGEL_REPRODUCE_FAILURE(sort_agrees_with_std_sort, "AXicY2VgYGBkZOBiZEBhMAAAAd8AIQ==")
```

The report shows the minimal example and how to replay it, and the test's own
exception (`sort mismatch`) propagates out of the test.

Each draw is replayed and printed as a C++ declaration. `tc.draw("vec1", gen)`
names the draw `vec1_1` as above; each use of a name is numbered in turn
(`vec1_1`, `vec1_2`, ...). An unnamed `tc.draw(gen)` prints as
`auto draw_1 = ...;` instead. A value too wide for one line is broken
across lines, one element per line.

The last line replays this exact failure. Put it above the test to rerun the
counterexample instead of generating new cases:

```cpp
HEGEL_REPRODUCE_FAILURE(sort_agrees_with_std_sort, "AXicY2VgYGBkZOBiZEBhMAAAAd8AIQ==")
HEGEL_TEST(sort_agrees_with_std_sort)(hegel::TestCase& tc) {
    // ...
}
```

### How values print

The generator prints the value as it draws it. A container prints each
element as the element's generator prints it, so printing that you choose for
one generator shows inside every value built from it. `tc.draw` needs a
printable generator, `hegel::generators::Generator<T>`. Every built-in
generator of a type with a C++ representation is one. Arithmetic types, enums,
`std::string` and `std::monostate` have one, and so do the standard pairs,
tuples, variants, optionals, vectors, sets, arrays and maps of such types. A
type of your own has one when it has a `void print_to(hegel::Printer&) const`
member or an `operator<<`, or (C++20) is a reflectable aggregate.

A generator that cannot print is an `AnyGenerator<T>`. For example, `map` to
a type with no C++ representation gives one. Make it printable with one of
these:

```cpp
namespace gs = hegel::generators;

// Print each value with your own function.
auto ids = gs::integers<int>({.min_value = 0})
               .print_with([](int id, hegel::Printer& p) {
                   p.text("UserId(" + std::to_string(id) + ")");
               });

// Print a mapped value as a call on the value it was made from:
// `auto key_1 = KeyData::from_ffi(3);`
auto keys = gs::integers<int>()
                .map([](int raw) { return KeyData::from_ffi(raw); })
                .print_as_call("KeyData::from_ffi");
```

`print_as_repr()` prints by the C++ representation, and `tc.draw_silent(gen)`
draws from any generator and prints nothing. A generator of your own
implements `hegel::generators::IPrintableGenerator<T>` and writes its value to
a `hegel::Printer` in `do_draw_and_print`; see the API reference.

A reflectable aggregate is representable even when one of its fields is not.
That field prints as an `<unprintable ...>` placeholder. Give the field's type
a representation, or draw the aggregate with `print_with`.
