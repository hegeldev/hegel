RELEASE_TYPE: patch

This patch makes a seed generate the same test cases on every target. The engine's random generator was xoshiro256++ on 64-bit targets but a different generator on 32-bit ones (armhf, i386, Wasm), so a seed reproduced a run only on targets of the same word size. It is now xoshiro256++ everywhere. Seeded runs on 64-bit targets are unchanged; on 32-bit targets a seed now generates different test cases than it did before.

The shrinker's integer and float searches now also step through 64-bit ranges on 32-bit targets, where they were limited to 32 bits, so shrinking reaches the same results there as on 64-bit targets.
