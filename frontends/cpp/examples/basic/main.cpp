#include <algorithm>
#include <hegel/hegel.h>
#include <stdexcept>

namespace gs = hegel::generators;

int main() {
    hegel::test([](hegel::TestCase& tc) {
        auto original = tc.draw(gs::vectors(gs::integers<int>()));
        auto values = original;
        std::reverse(values.begin(), values.end());
        std::reverse(values.begin(), values.end());
        if (values != original) {
            throw std::runtime_error("double reversal changed the vector");
        }
    });
}
