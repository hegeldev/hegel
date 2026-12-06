RELEASE_TYPE: patch

This patch stops the values of span labels from changing what a seed generates ([#127](https://github.com/hegeldev/hegel/issues/127)). When generation mutates a test case by copying one span's choices over another span with the same label, it chose which label to work on in an order that followed the labels' hashes. A frontend derives labels from names, so renaming a type or a composite generator, or in Rust reformatting the body of a `compose!`, gave a seeded run different test cases. The labels are now taken in the order they first appear in the test case.

The test cases a given seed generates change once with this release.
